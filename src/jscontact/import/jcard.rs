/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! What does not convert to JSContact, kept in the `vCard` property of the
//! Card in jCard form (RFC 9555, Section 2.15): the parameters and names of
//! converted properties in `convertedProperties`, and whole properties in
//! `properties`.

use super::{JsValue, entry::EntryState};
use crate::json::{Key, Map, Value};
use crate::{
    common::jcal::recorder::Recorder,
    jscontact::{JSContactId, JSContactProperty, JSContactValue},
    vcard::VCardEntry,
};

/// What the `vCard` property of the Card records.
pub(super) struct Unconverted<I, B>(
    Recorder<VCardEntry, JSContactProperty<I>, JSContactValue<I, B>>,
)
where
    I: JSContactId,
    B: JSContactId;

impl<I, B> Default for Unconverted<I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    fn default() -> Self {
        Self(Recorder::default())
    }
}

impl<I, B> Unconverted<I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Records what is left of an entry after its conversion: its remaining
    /// parameters if it converted, or the whole entry if it did not.
    pub(super) fn record(&mut self, mut entry: EntryState) {
        if !entry.is_converted() {
            self.0.record_unconverted(entry.entry);
        } else if let Some((converted_to, map_name)) = entry.take_converted_to() {
            self.0.record_converted(converted_to, entry.entry, map_name);
        }
    }

    /// The `vCard` property, or `None` if there is nothing to record.
    pub(super) fn take_value(&mut self) -> Option<JsValue<I, B>> {
        let (converted_properties, properties) = self
            .0
            .take_parts(JSContactProperty::Parameters, JSContactProperty::Name);
        let mut vcard_obj = Map::from(Vec::new());
        if let Some(converted_properties) = converted_properties {
            vcard_obj.insert_unchecked(
                Key::Property(JSContactProperty::ConvertedProperties),
                Value::Object(converted_properties),
            );
        }
        if let Some(properties) = properties {
            vcard_obj.insert_unchecked(
                Key::Property(JSContactProperty::Properties),
                Value::Array(properties),
            );
        }

        (!vcard_obj.is_empty()).then_some(Value::Object(vcard_obj))
    }
}
