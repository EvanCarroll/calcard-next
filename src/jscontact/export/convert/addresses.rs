/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The Addresses (RFC 9555, Section 2.6.1): each to ADR, with its time zone
//! and its coordinates as parameters, or as the TZ and GEO properties they
//! were converted from.

use super::{
    super::{JsValue, State},
    components::Components,
    named::{common, convert_common, text},
};
use crate::json::Key;
use crate::{
    common::{IanaType, timezone::Tz},
    jscontact::{JSContactId, JSContactProperty, structured::Structured},
    vcard::{VCardEntry, VCardParameter, VCardPhonetic, VCardProperty, VCardValue},
};
use std::str::FromStr;

impl<'x, I, B> State<'x, I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Converts "addresses" to ADR.
    pub(super) fn convert_addresses(&mut self, addresses: JsValue<'x, I, B>) {
        let property = JSContactProperty::Addresses::<I>.to_cow();
        let is_localized = self.language.is_some();

        for (name, address) in addresses.into_expanded_object() {
            let id = name.to_cow();
            let path = [property.as_ref(), id.as_ref()];
            let mut entry = VCardEntry::new(VCardProperty::Adr);
            let mut components = Components::new(Structured::Address);
            let mut is_ordered = None;
            let mut timezone = None;
            let mut coordinates = None;

            for (key, value) in address.into_expanded_object() {
                let converted = match key {
                    Key::Property(JSContactProperty::Components) => {
                        let record = self.has_localizations && !is_localized;
                        let localized = is_localized.then(|| {
                            self.address_positions
                                .get(id.as_ref())
                                .map(Vec::as_slice)
                                .unwrap_or_default()
                        });
                        let read = components.read(value, localized, record);
                        if record {
                            self.address_positions
                                .insert(id.as_ref().to_string(), read.positions);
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
                    Key::Property(JSContactProperty::Full) => {
                        text(value).map(|full| entry.params.push(VCardParameter::label(full)))
                    }
                    Key::Property(JSContactProperty::Coordinates) => {
                        text(value).map(|text| coordinates = Some(text))
                    }
                    Key::Property(JSContactProperty::TimeZone) => {
                        text(value).map(|text| timezone = Some(text))
                    }
                    Key::Property(JSContactProperty::CountryCode) => {
                        text(value).map(|code| entry.params.push(VCardParameter::cc(code)))
                    }
                    Key::Property(JSContactProperty::PhoneticSystem) => {
                        IanaType::<VCardPhonetic, String>::try_from(value)
                            .map(|system| entry.params.push(VCardParameter::phonetic(system)))
                    }
                    Key::Property(JSContactProperty::PhoneticScript) => {
                        text(value).map(|script| entry.params.push(VCardParameter::script(script)))
                    }
                    Key::Property(JSContactProperty::DefaultSeparator) => {
                        text(value).map(|separator| components.set_default_separator(separator))
                    }
                    Key::Property(JSContactProperty::IsOrdered) => {
                        is_ordered = Some(value);
                        Ok(())
                    }
                    _ => convert_common(&mut entry, common::PREF | common::CONTEXTS, &key, value),
                };
                if let Err(value) = converted {
                    self.insert_jsprop_at(&path, &[key.to_cow().as_ref()], value);
                }
            }

            // A time zone or coordinates that were a property of their own
            // are one again, and otherwise a parameter of the address.
            if let Some(timezone) = timezone {
                if self.has_converted_member(
                    &JSContactProperty::Addresses,
                    &id,
                    &JSContactProperty::TimeZone,
                ) {
                    self.insert_vcard_of(
                        &[JSContactProperty::Addresses],
                        &id,
                        JSContactProperty::TimeZone,
                        VCardEntry::new(VCardProperty::Tz).with_value(
                            Tz::from_str(&timezone)
                                .map(|tz| VCardValue::PartialDateTime(tz.offset_parts()))
                                .unwrap_or_else(|_| VCardValue::Text(timezone)),
                        ),
                    );
                } else {
                    entry.params.push(VCardParameter::tz(timezone));
                }
            }
            if let Some(coordinates) = coordinates {
                if self.has_converted_member(
                    &JSContactProperty::Addresses,
                    &id,
                    &JSContactProperty::Coordinates,
                ) {
                    self.insert_vcard_of(
                        &[JSContactProperty::Addresses],
                        &id,
                        JSContactProperty::Coordinates,
                        VCardEntry::new(VCardProperty::Geo).with_value(coordinates),
                    );
                } else {
                    entry.params.push(VCardParameter::geo(coordinates));
                }
            }

            let has_entry = !components.is_empty() || !entry.params.is_empty();
            let is_ordered = self.insert_order(&path, &components, is_ordered, has_entry);
            if has_entry {
                entry.params.push(VCardParameter::prop_id(id.into_owned()));
                let (jscomps, values) = components.into_values();
                entry.params.extend(jscomps);
                entry.values = values;
                self.insert_vcard_member(
                    &[JSContactProperty::Addresses],
                    JSContactProperty::Components,
                    entry,
                );
                if let Some(entry) = self.vcard.entries.last_mut() {
                    Components::keep_one_jscomps(entry, is_ordered);
                }
            }
        }
    }
}
