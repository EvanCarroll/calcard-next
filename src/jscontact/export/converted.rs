/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The `vCard/convertedProperties` of a Card (RFC 9555, Section 2.15.2):
//! the name and the parameters to restore on the vCard property that each
//! JSContact property converts back to. The records are looked up in a
//! [`ConvertedIndex`], by the pointer of the property.

use super::{JsKey, JsValue, State, values::find_text_param};
use crate::json::{JsonPointer, JsonPointerItem, Key, Value};
use crate::{
    common::{
        IanaParse,
        jcal::{
            converted::{ConvertedIndex, Part, PointerKey, pointer_key},
            decode::add_jcal_params,
        },
    },
    jscontact::{JSContactId, JSContactProperty},
    vcard::{VCardEntry, VCardParameter, VCardParameterName, VCardParameterValue, VCardProperty},
};
use std::collections::HashMap;

/// The converted properties, each by the keys of its pointer. The pointer
/// of a property in a localization is flattened: `localizations`, the
/// language, and then the keys of the pointer that the PatchObject sets.
pub(super) type ConvertedProperties<'x, I, B> =
    ConvertedIndex<JsKey<'static, I>, JsValue<'x, I, B>>;

/// The parts of the pointer of a record: in the localization of `language`
/// if there is one, the properties of `location`, the `id` of the object
/// there, and its `member`.
fn parts<'a, I: JSContactId>(
    localizations: &'a JSContactProperty<I>,
    language: Option<&'a str>,
    location: &'a [JSContactProperty<I>],
    id: Option<&'a str>,
    member: Option<&'a JSContactProperty<I>>,
) -> impl Iterator<Item = Part<'a, JSContactProperty<I>>> + Clone {
    language
        .map(|language| [Part::Property(localizations), Part::Text(language)])
        .into_iter()
        .flatten()
        .chain(location.iter().map(Part::Property))
        .chain(id.map(Part::Text))
        .chain(member.map(Part::Property))
}

/// The keys of the pointer that is a key of `convertedProperties`. A key
/// with an escaped `/`, such as an id that is a URI, is one key, except the
/// pointer that a localization sets, which is the third key of its pointer:
/// its keys follow those of `localizations` and the language.
fn pointer_keys<I: JSContactId>(pointer: JsKey<'_, I>) -> Vec<JsKey<'static, I>> {
    let pointer = match pointer {
        Key::Property(JSContactProperty::Pointer(pointer)) => pointer,
        _ => JsonPointer::parse(pointer.to_cow().as_ref()),
    };

    let mut keys = Vec::with_capacity(4);
    for item in pointer.into_iter() {
        let is_patch = keys.len() == 2
            && matches!(
                keys.first(),
                Some(Key::Property(JSContactProperty::Localizations))
            );
        let patch = match item {
            JsonPointerItem::Key(Key::Property(JSContactProperty::Pointer(patch))) if is_patch => {
                patch
            }
            JsonPointerItem::Key(Key::Borrowed(patch)) if is_patch => JsonPointer::parse(patch),
            JsonPointerItem::Key(Key::Owned(patch)) if is_patch => JsonPointer::parse(&patch),
            item => {
                keys.extend(pointer_key(item));
                continue;
            }
        };
        keys.extend(patch.into_iter().filter_map(pointer_key));
    }
    keys
}

/// The identifier of the object that an entry was converted from.
fn object_id(entry: &VCardEntry) -> Option<&str> {
    if matches!(entry.name, VCardProperty::Member | VCardProperty::Related) {
        entry.values.first().and_then(|v| v.as_text())
    } else {
        entry.prop_id()
    }
}

impl<'x, I, B> State<'x, I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Adds the members of a `convertedProperties` object.
    pub(super) fn read_converted(&mut self, converted_properties: JsValue<'x, I, B>) {
        self.converted
            .extend(
                converted_properties
                    .into_expanded_object()
                    .map(|(pointer, value)| {
                        // A null is nothing to restore.
                        let value = (!matches!(value, Value::Null)).then_some(value);
                        (pointer_keys(pointer), value)
                    }),
            );
    }

    /// The Titles that a group relates to an Organization, by their keys.
    pub(super) fn titles_of_organizations(&self) -> impl Iterator<Item = String> {
        // By group: the key of its title, and whether it has an organization.
        let mut groups: HashMap<String, (String, bool)> = HashMap::new();
        for (keys, value) in self.converted.iter() {
            let Some(value) = value else {
                continue;
            };
            match (keys.first(), keys.get(1), keys.get(2)) {
                (
                    Some(Key::Property(JSContactProperty::Titles)),
                    Some(title),
                    Some(Key::Property(JSContactProperty::Name)),
                ) => {
                    if let Some(group) = find_text_param(value, "group") {
                        groups.entry(group.into_owned()).or_default().0 =
                            title.to_cow().into_owned();
                    }
                }
                (Some(Key::Property(JSContactProperty::Organizations)), ..) => {
                    if let Some(group) = find_text_param(value, "group") {
                        groups.entry(group.into_owned()).or_default().1 = true;
                    }
                }
                _ => {}
            }
        }
        groups
            .into_values()
            .filter_map(|(title, has_organization)| has_organization.then_some(title))
    }

    /// Whether there is a record for the `member` of the object `id` of
    /// `property`.
    pub(super) fn has_converted_member(
        &self,
        property: &JSContactProperty<I>,
        id: &str,
        member: &JSContactProperty<I>,
    ) -> bool {
        self.converted.has(parts(
            &JSContactProperty::Localizations,
            None,
            std::slice::from_ref(property),
            Some(id),
            Some(member),
        ))
    }

    /// Adds `entry`, converted from the property or the object at
    /// `location`, to the vCard, with what the converted properties record
    /// for it and, in a localization, its language. An entry with a PROP-ID
    /// is for the object with that key at `location`; a MEMBER or RELATED
    /// is for the one whose key is its value.
    pub(super) fn insert_vcard(&mut self, location: &[JSContactProperty<I>], entry: VCardEntry) {
        self.insert_converted(location, None, None, entry);
    }

    /// As [`State::insert_vcard`], for an entry converted from the `member`
    /// of the object that the PROP-ID of the entry names at `location`.
    pub(super) fn insert_vcard_member(
        &mut self,
        location: &[JSContactProperty<I>],
        member: JSContactProperty<I>,
        entry: VCardEntry,
    ) {
        self.insert_converted(location, None, Some(member), entry);
    }

    /// As [`State::insert_vcard`], for an entry without a PROP-ID that is
    /// converted from the `member` of the object `id` at `location`.
    pub(super) fn insert_vcard_of(
        &mut self,
        location: &[JSContactProperty<I>],
        id: &str,
        member: JSContactProperty<I>,
        entry: VCardEntry,
    ) {
        self.insert_converted(location, Some(id), Some(member), entry);
    }

    fn insert_converted(
        &mut self,
        location: &[JSContactProperty<I>],
        id: Option<&str>,
        member: Option<JSContactProperty<I>>,
        mut entry: VCardEntry,
    ) {
        if !self.converted.is_exhausted() {
            let localizations = JSContactProperty::Localizations;
            let label = JSContactProperty::Label;

            // A label that was an X-ABLabel entry is one again.
            if id.is_none()
                && let Some(position) = entry.params.iter().position(|param| {
                    matches!(
                        (&param.name, &param.value),
                        (VCardParameterName::Label, VCardParameterValue::Text(_))
                    )
                })
                && let Some(property) = location.first()
                && let Some(id) = object_id(&entry)
                && self.has_converted_member(property, id, &label)
            {
                let id = id.to_string();
                let text = entry.params.swap_remove(position).value.into_text();
                self.insert_vcard_of(
                    std::slice::from_ref(property),
                    &id,
                    label.clone(),
                    VCardEntry::new(VCardProperty::Other("X-ABLabel".into()))
                        .with_value(text.into_owned()),
                );
            }

            // The record of an object is that of the member that holds its
            // value, whichever that is. Its label is an entry of its own.
            let is_object = member.is_none();
            let id = id.or_else(|| object_id(&entry));
            let converted = self.converted.take_under(
                parts(
                    &localizations,
                    self.language.as_deref(),
                    location,
                    id,
                    member.as_ref(),
                ),
                |rest| {
                    is_object && id.is_some() && matches!(rest, [key] if key.is_property(&label))
                },
            );
            if let Some(converted) = converted {
                entry.restore_converted(converted);
            }
        }

        if let Some(lang) = &self.language {
            entry.params.push(VCardParameter::language(lang.clone()));
        }

        self.vcard.entries.push(entry);
    }
}

impl VCardEntry {
    /// Restores the name and the parameters that a converted property
    /// records.
    fn restore_converted<I, B>(&mut self, props: JsValue<'_, I, B>)
    where
        I: JSContactId,
        B: JSContactId,
    {
        for (key, value) in props.into_expanded_object() {
            match key {
                Key::Property(JSContactProperty::Name) => {
                    if let Some(name) = value.into_string() {
                        self.name = VCardProperty::parse(name.as_bytes())
                            .unwrap_or(VCardProperty::Other(name.to_ascii_uppercase()));
                    }
                }
                Key::Property(JSContactProperty::Parameters) => {
                    add_jcal_params(self, value);
                }
                _ => {}
            }
        }
    }
}
