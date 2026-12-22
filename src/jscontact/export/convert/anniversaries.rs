/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The Anniversaries (RFC 9555, Section 2.8.1): the date to BDAY, DEATHDATE
//! or ANNIVERSARY, and the place of a birth or a death to BIRTHPLACE or
//! DEATHPLACE.

use super::{
    super::{
        JsValue, State,
        values::{convert_anniversary, map_kind, unconverted_date_members},
    },
    named::text,
};
use crate::json::{Key, Value};
use crate::{
    jscontact::{JSContactId, JSContactKind, JSContactProperty},
    vcard::{VCardEntry, VCardParameter, VCardProperty, VCardValue, VCardValueType},
};

impl<'x, I, B> State<'x, I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Converts "anniversaries". One that has no property, by its kind or,
    /// in a localization, by that of the Anniversary it patches, is carried
    /// as JSPROP.
    pub(super) fn convert_anniversaries(&mut self, anniversaries: JsValue<'x, I, B>) {
        let property = JSContactProperty::Anniversaries::<I>.to_cow();
        let is_localized = self.language.is_some();

        for (name, anniversary) in anniversaries.into_expanded_object() {
            let id = name.to_cow();
            let path = [property.as_ref(), id.as_ref()];

            let properties = map_kind(
                &anniversary,
                [
                    (
                        JSContactKind::Birth,
                        (VCardProperty::Bday, Some(VCardProperty::Birthplace)),
                    ),
                    (
                        JSContactKind::Death,
                        (VCardProperty::Deathdate, Some(VCardProperty::Deathplace)),
                    ),
                    (JSContactKind::Wedding, (VCardProperty::Anniversary, None)),
                ],
            )
            .or_else(|| {
                is_localized
                    .then(|| self.places.get(id.as_ref()).cloned())
                    .flatten()
            })
            // An anniversary whose date does not convert is kept whole: a
            // date alone has no kind. A localization patches one that has a
            // kind.
            .filter(|_| {
                is_localized
                    || anniversary
                        .as_object_and_get(&Key::Property(JSContactProperty::Date))
                        .is_none_or(|date| convert_anniversary(date).is_some())
            });
            let Some((date_property, mut place_property)) = properties else {
                self.insert_jsprop(&path, anniversary);
                continue;
            };

            let mut date = None;
            let mut place = None;

            for (key, value) in anniversary.into_expanded_object() {
                match key {
                    Key::Property(JSContactProperty::Kind) => {}
                    Key::Property(JSContactProperty::Date)
                        if let Some(converted) = convert_anniversary(&value) =>
                    {
                        date = Some(converted);
                        for (member, value) in unconverted_date_members(value) {
                            self.insert_jsprop_at(
                                &path,
                                &[key.to_cow().as_ref(), member.to_cow().as_ref()],
                                value,
                            );
                        }
                    }
                    Key::Property(JSContactProperty::Place)
                        if place_property.is_some()
                            && value.is_object_and_contains_any_key(&[
                                Key::Property(JSContactProperty::Full),
                                Key::Property(JSContactProperty::Coordinates),
                            ]) =>
                    {
                        if self.has_localizations && !is_localized {
                            self.places
                                .entry(id.as_ref().to_string())
                                .or_insert_with(|| (date_property.clone(), place_property.clone()));
                        }
                        let member = key.to_cow();
                        let place_path = [path[0], path[1], member.as_ref()];
                        place = self.convert_place(&place_path, value, &mut place_property);
                    }
                    _ => self.insert_jsprop_at(&path, &[key.to_cow().as_ref()], value),
                }
            }

            if let Some(place) = place {
                self.insert_vcard_member(
                    &[JSContactProperty::Anniversaries],
                    JSContactProperty::Place,
                    place.with_param(VCardParameter::prop_id(id.as_ref().to_string())),
                );
            }

            if let Some((date, calscale)) = date {
                let mut entry = VCardEntry::new(date_property);
                if let Some(calscale) = calscale {
                    entry.params.push(VCardParameter::calscale(calscale));
                }
                drop(id);
                self.insert_vcard_member(
                    &[JSContactProperty::Anniversaries],
                    JSContactProperty::Date,
                    entry
                        .with_param(VCardParameter::prop_id(name.into_string()))
                        .with_value(VCardValue::PartialDateTime(date)),
                );
            }
        }
    }

    /// Converts the "place" of an Anniversary to the entry of
    /// `place_property`, which is taken: its full address as text or else
    /// its coordinates as a URI, whichever is first. The other members are
    /// carried as JSPROP.
    fn convert_place(
        &mut self,
        path: &[&str],
        place: JsValue<'x, I, B>,
        place_property: &mut Option<VCardProperty>,
    ) -> Option<VCardEntry> {
        let mut entry = None;

        for (key, value) in place.into_expanded_object() {
            let is_uri = match key {
                Key::Property(JSContactProperty::Full) => false,
                Key::Property(JSContactProperty::Coordinates) => true,
                _ => {
                    self.insert_jsprop_at(path, &[key.to_cow().as_ref()], value);
                    continue;
                }
            };
            let text = match text(value) {
                Ok(text) if place_property.is_some() => text,
                Ok(text) => {
                    self.insert_jsprop_at(path, &[key.to_cow().as_ref()], Value::Str(text.into()));
                    continue;
                }
                Err(value) => {
                    self.insert_jsprop_at(path, &[key.to_cow().as_ref()], value);
                    continue;
                }
            };
            if let Some(property) = place_property.take() {
                let place = VCardEntry::new(property).with_value(text);
                entry = Some(if is_uri {
                    place.with_param(VCardParameter::value(VCardValueType::Uri))
                } else {
                    place
                });
            }
        }

        entry
    }
}
