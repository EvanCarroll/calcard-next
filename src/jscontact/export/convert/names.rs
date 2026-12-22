/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The Name, with its full name and its components (RFC 9555, Section
//! 2.5.5), the nicknames and how to speak to the entity (Sections 2.5.6 and
//! 2.5.7).

use super::{
    super::{JsValue, State},
    components::Components,
    named::{common, convert_common, set_text, text},
};
use crate::jscontact::jcard::value_from_jcard;
use crate::json::{Key, Value};
use crate::{
    common::IanaType,
    jscontact::{JSContactId, JSContactKind, JSContactProperty, structured::Structured},
    vcard::{VCardEntry, VCardParameter, VCardPhonetic, VCardProperty, ValueType},
};

impl<'x, I, B> State<'x, I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Converts "name" to FN and N. A Name without a full name gets an FN
    /// derived from its components.
    pub(super) fn convert_name(&mut self, name: JsValue<'x, I, B>) {
        let name_property = JSContactProperty::Name::<I>.to_cow();
        let path = [name_property.as_ref()];
        let is_localized = self.language.is_some();
        let mut params = Vec::new();
        let mut components = Components::new(Structured::Name);
        let mut is_ordered = None;

        for (key, value) in name.into_expanded_object() {
            let converted = match key {
                Key::Property(JSContactProperty::Components) => {
                    let record = self.has_localizations && !is_localized;
                    let read = components.read(
                        value,
                        is_localized.then_some(self.name_positions.as_slice()),
                        record,
                    );
                    if record {
                        self.name_positions = read.positions;
                    }
                    if let Some(value) = read.unconverted {
                        self.insert_jsprop_at(&path, &[key.to_cow().as_ref()], value);
                    }
                    for (index, member, value) in read.unknown {
                        self.insert_jsprop_at(
                            &path,
                            &[
                                key.to_cow().as_ref(),
                                index.to_string().as_str(),
                                member.to_cow().as_ref(),
                            ],
                            value,
                        );
                    }
                    Ok(())
                }
                Key::Property(JSContactProperty::Full) => text(value).map(|text| {
                    self.has_fn = true;
                    self.insert_vcard(
                        &[JSContactProperty::Name, JSContactProperty::Full],
                        VCardEntry::new(VCardProperty::Fn).with_value(text),
                    );
                }),
                Key::Property(JSContactProperty::SortAs) if matches!(value, Value::Object(_)) => {
                    params.extend(self.convert_name_sort_as(&path, &key, value));
                    Ok(())
                }
                Key::Property(JSContactProperty::PhoneticSystem) => {
                    IanaType::<VCardPhonetic, String>::try_from(value)
                        .map(|system| params.push(VCardParameter::phonetic(system)))
                }
                Key::Property(JSContactProperty::PhoneticScript) => {
                    text(value).map(|script| params.push(VCardParameter::script(script)))
                }
                Key::Property(JSContactProperty::DefaultSeparator) => {
                    text(value).map(|separator| components.set_default_separator(separator))
                }
                Key::Property(JSContactProperty::IsOrdered) => {
                    is_ordered = Some(value);
                    Ok(())
                }
                _ => Err(value),
            };
            if let Err(value) = converted {
                self.insert_jsprop_at(&path, &[key.to_cow().as_ref()], value);
            }
        }

        if !self.has_fn {
            let full = components.joined();
            if !full.is_empty() {
                self.insert_vcard(
                    &[JSContactProperty::Name, JSContactProperty::Full],
                    VCardEntry::new(VCardProperty::Fn)
                        .with_param(VCardParameter::derived(true))
                        .with_value(full),
                );
                self.has_fn = true;
            }
        }

        let has_entry = !components.is_empty() || !params.is_empty();
        let is_ordered = self.insert_order(&path, &components, is_ordered, has_entry);
        if has_entry {
            let (jscomps, values) = components.into_values();
            params.extend(jscomps);
            self.insert_vcard(
                &[JSContactProperty::Name, JSContactProperty::Components],
                VCardEntry::new(VCardProperty::N)
                    .with_params(params)
                    .with_values(values),
            );
            if let Some(entry) = self.vcard.entries.last_mut() {
                Components::keep_one_jscomps(entry, is_ordered);
            }
        }
    }

    /// Converts the "sortAs" of a Name to SORT-AS: the surname and then the
    /// given name. The other kinds are carried as JSPROP, and so is a given
    /// name without a surname.
    fn convert_name_sort_as(
        &mut self,
        path: &[&str],
        key: &super::super::JsKey<'x, I>,
        sort_as: JsValue<'x, I, B>,
    ) -> Option<VCardParameter> {
        let mut surname = None;
        let mut given = None;

        for (kind, value) in sort_as.into_expanded_object() {
            let converted = match kind {
                Key::Property(JSContactProperty::SortAsKind(JSContactKind::Surname)) => {
                    text(value).map(|text| surname = Some(text))
                }
                Key::Property(JSContactProperty::SortAsKind(JSContactKind::Given)) => {
                    text(value).map(|text| given = Some(text))
                }
                _ => Err(value),
            };
            if let Err(value) = converted {
                self.insert_jsprop_at(
                    path,
                    &[key.to_cow().as_ref(), kind.to_cow().as_ref()],
                    value,
                );
            }
        }

        match (surname, given) {
            (Some(surname), Some(given)) => {
                Some(VCardParameter::sort_as(format!("{surname},{given}")))
            }
            (Some(surname), None) => Some(VCardParameter::sort_as(surname)),
            // The first name that SORT-AS lists is the surname.
            (None, Some(given)) => {
                self.insert_jsprop_at(
                    path,
                    &[
                        key.to_cow().as_ref(),
                        JSContactProperty::SortAsKind::<I>(JSContactKind::Given)
                            .to_cow()
                            .as_ref(),
                    ],
                    Value::Str(given.into()),
                );
                None
            }
            (None, None) => None,
        }
    }

    /// Converts "speakToAs" to GRAMGENDER and PRONOUNS.
    pub(super) fn convert_speak_to_as(&mut self, speak_to_as: JsValue<'x, I, B>) {
        let property = JSContactProperty::SpeakToAs::<I>.to_cow();

        for (key, value) in speak_to_as.into_expanded_object() {
            match key {
                Key::Property(JSContactProperty::GrammaticalGender) => {
                    let gender = match value {
                        Value::Str(_) | Value::Element(_) => {
                            value_from_jcard(value, &ValueType::GramGender)
                        }
                        value => Err(value),
                    };
                    match gender {
                        Ok(gender) => self.insert_vcard(
                            &[
                                JSContactProperty::SpeakToAs,
                                JSContactProperty::GrammaticalGender,
                            ],
                            VCardEntry::new(VCardProperty::Gramgender).with_value(gender),
                        ),
                        Err(value) => {
                            self.insert_jsprop(&[property.as_ref(), key.to_cow().as_ref()], value)
                        }
                    }
                }
                Key::Property(JSContactProperty::Pronouns)
                    if matches!(value, Value::Object(_) | Value::Null) =>
                {
                    self.convert_named(
                        &[JSContactProperty::SpeakToAs, JSContactProperty::Pronouns],
                        value,
                        |_| Some(VCardEntry::new(VCardProperty::Pronouns)),
                        |_, entry, _, key, value| match key {
                            Key::Property(JSContactProperty::Pronouns) => set_text(entry, value),
                            _ => convert_common(entry, common::PREF, key, value),
                        },
                    )
                }
                _ => self.insert_jsprop(&[property.as_ref(), key.to_cow().as_ref()], value),
            }
        }
    }

    /// Converts "nicknames" to NICKNAME.
    pub(super) fn convert_nicknames(&mut self, nicknames: JsValue<'x, I, B>) {
        self.convert_named(
            &[JSContactProperty::Nicknames],
            nicknames,
            |_| Some(VCardEntry::new(VCardProperty::Nickname)),
            |_, entry, _, key, value| match key {
                Key::Property(JSContactProperty::Name) => set_text(entry, value),
                _ => convert_common(entry, common::PREF | common::CONTEXTS, key, value),
            },
        );
    }
}
