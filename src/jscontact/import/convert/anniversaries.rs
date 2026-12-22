/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! BIRTHPLACE and DEATHPLACE: the "place" of the Anniversary that BDAY or
//! DEATHDATE converts to (RFC 9555, Section 2.5.1). The dates themselves
//! convert as the other objects with an identifier do.

use super::{
    super::{JsValue, entry::EntryState, state::State},
    named::kind_property,
};
use crate::json::{Key, Map, Value};
use crate::{
    common::jsprop::with_object,
    jscontact::{JSContactId, JSContactKind, JSContactProperty},
    vcard::{VCardParameter, VCardParameterName, VCardProperty, VCardValue, VCardValueType},
};

impl<I, B> State<I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// The place of a birth or a death: the "full" address, or the
    /// "coordinates" for a `geo:` URI. In a language other than the default
    /// it localizes the place converted from an entry of its property.
    ///
    /// The place is a property of the Anniversary that BDAY or DEATHDATE
    /// converts to, which the order of the entries puts first. An
    /// Anniversary must have a date, so without one there is nothing to put
    /// the place in, and it is not converted.
    pub(super) fn convert_place(&mut self, entry: &mut EntryState) {
        let is_birth = entry.entry.name == VCardProperty::Birthplace;
        let (_, kind) = kind_property::<I, B>(if is_birth {
            JSContactKind::Birth
        } else {
            JSContactKind::Death
        });
        let Some(anniversary) = self.first_anniversary(&kind) else {
            return;
        };

        // Only text and GEO can be mapped
        let is_geo = matches!(entry.entry.values.first(), Some(VCardValue::Text(uri)) if uri.starts_with("geo:"));
        if !is_geo && entry.entry.is_type(&VCardValueType::Uri) {
            return;
        }
        let Some(text) = entry.take_text() else {
            return;
        };
        if is_geo {
            // The "coordinates" property implies VALUE=URI.
            entry
                .entry
                .params
                .retain(|param| param.name != VCardParameterName::Value);
        }

        let mut params = self.extract_params(
            entry,
            &[VCardParameterName::Language, VCardParameterName::PropId],
        );
        let prop_id = params.prop_id.take();
        let alt_id = params.alt_id.take();

        // A localization patches the place of an entry of this property;
        // the place itself is set on the anniversary of the date.
        let patch_prop = if params.language.is_some() {
            &entry.entry.name
        } else if is_birth {
            &VCardProperty::Bday
        } else {
            &VCardProperty::Deathdate
        };
        let patch_id = prop_id
            .as_deref()
            .filter(|prop_id| self.prop_ids.contains(patch_prop, prop_id))
            .or_else(|| {
                self.prop_ids
                    .find(patch_prop, entry.entry.group.as_deref(), alt_id.as_deref())
            });
        let anniversaries = JSContactProperty::Anniversaries::<I>.to_cow();
        let place = JSContactProperty::Place::<I>.to_cow();

        match (params.language.take(), patch_id) {
            (Some(lang), Some(patch_id)) => {
                let path = format!(
                    "{anniversaries}/{patch_id}/{place}/{}",
                    JSContactProperty::Full::<I>.to_cow()
                );
                if self.localizations.contains(&lang, &path) {
                    entry.reject();
                    return;
                }
                entry.set_converted_to(&[
                    JSContactProperty::Localizations::<I>.to_cow().as_ref(),
                    lang.as_str(),
                    path.as_str(),
                ]);
                self.localizations.language(lang).push(path, text);
            }
            (language, patch_id) => {
                if let Some(language) = language {
                    entry.entry.params.push(VCardParameter::language(language));
                }
                let property = if is_geo {
                    JSContactProperty::Coordinates
                } else {
                    JSContactProperty::Full
                };
                let property_name = property.to_cow();
                let value = Value::Object(Map::from(vec![(Key::Property(property), text)]));

                // The anniversary the place refers to, or else the first
                // one of its kind.
                let patch_id = with_object(
                    self.entries.insert_or_get_mut(
                        Key::Property(JSContactProperty::Anniversaries),
                        Value::new_object(),
                    ),
                    |objects| {
                        let patch_id = patch_id
                            .filter(|patch_id| {
                                objects
                                    .get(&Key::Borrowed(patch_id))
                                    .is_some_and(|anniversary| anniversary.is_object())
                            })
                            .map_or(anniversary, |patch_id| patch_id.to_string());
                        if let Some(Value::Object(anniversary)) =
                            objects.get_mut(&Key::Borrowed(patch_id.as_str()))
                        {
                            anniversary.insert(Key::Property(JSContactProperty::Place), value);
                        }
                        patch_id
                    },
                );

                entry.set_converted_to(&[
                    anniversaries.as_ref(),
                    patch_id.as_ref(),
                    place.as_ref(),
                    property_name.as_ref(),
                ]);
                self.prop_ids.track(
                    &entry.entry,
                    JSContactProperty::Anniversaries,
                    alt_id,
                    patch_id,
                );
            }
        }
    }

    /// The key of the first Anniversary with the "kind" `kind`.
    fn first_anniversary(&self, kind: &JsValue<I, B>) -> Option<String> {
        self.entries
            .get(&Key::Property(JSContactProperty::Anniversaries))
            .and_then(|anniversaries| anniversaries.as_object())
            .and_then(|anniversaries| {
                anniversaries.iter().find(|(_, anniversary)| {
                    anniversary.as_object().is_some_and(|anniversary| {
                        anniversary
                            .get(&Key::Property(JSContactProperty::Kind))
                            .is_some_and(|value| value == kind)
                    })
                })
            })
            .map(|(id, _)| id.to_cow().into_owned())
    }
}
