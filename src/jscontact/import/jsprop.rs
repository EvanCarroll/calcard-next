/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! JSPROP (RFC 9555, Section 3.2.1): JSContact properties that had no vCard
//! counterpart, each as JSON with the pointer to where it belongs. They are
//! set on the Card once the other entries have built it.

use super::{JsValue, entry::EntryState, state::State};
use crate::json::{JsonPointer, JsonPointerItem, Key, Map, Value};
use crate::{
    common::{jcal::encode::entry_to_jcal, jsprop::apply_jsprops, jstype},
    jscontact::{JSContactId, JSContactProperty, JSContactValue, validate::ContactSchema},
    vcard::{
        VCardEntry, VCardParameter, VCardParameterName, VCardParameterValue, VCardProperty,
        VCardValue,
    },
};

/// A JSPROP entry to set on the Card.
pub(super) struct Patch<I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    pointer: JsonPointer<JSContactProperty<I>>,
    value: JsValue<I, B>,
    /// The entry, and its position in the ordered vCard, to keep if it
    /// cannot be set.
    entry: VCardEntry,
    position: usize,
}

/// The most JSPROP entries that are tried one after the other when the Card
/// is not valid with all of them.
const MAX_RETRIED: usize = 64;

/// Where a JSPROP entry sets its value, and the value.
type PointerAndValue<I, B> = (JsonPointer<JSContactProperty<I>>, JsValue<I, B>);

/// The pointer and the value of a JSPROP entry, if it has a pointer and its
/// value is JSON.
fn pointer_and_value<I, B>(entry: &VCardEntry) -> Option<PointerAndValue<I, B>>
where
    I: JSContactId,
    B: JSContactId,
{
    let Some(VCardParameter {
        name: VCardParameterName::Jsptr,
        value: VCardParameterValue::Text(pointer),
    }) = entry.params.first()
    else {
        return None;
    };
    // A JSPROP value is any JSON value, not a Card.
    let Some(VCardValue::Text(text)) = entry.values.first() else {
        return None;
    };
    let value = Value::<JSContactProperty<I>, JSContactValue<I, B>>::parse_json(text).ok()?;
    let pointer = JsonPointer::parse(pointer);

    // The value of an `@type` set on its own is the name of a type, as it is
    // where the JSON of its object is parsed.
    let value = match value {
        Value::Str(name)
            if matches!(
                pointer.last(),
                Some(JsonPointerItem::Key(Key::Property(JSContactProperty::Type)))
            ) =>
        {
            name.parse()
                .map(|typ| Value::Element(JSContactValue::Type(typ)))
                .unwrap_or(Value::Str(name))
        }
        value => value,
    };
    Some((pointer, value.into_owned()))
}

impl<I, B> State<I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Takes a JSPROP `entry` to set on the Card later, at the `position`
    /// of the entry in the ordered vCard. Returns whether it was taken: an
    /// entry that has no pointer or whose value is not JSON is not.
    pub(super) fn convert_jsprop(&mut self, position: usize, entry: &mut EntryState) -> bool {
        let Some((pointer, value)) = pointer_and_value(&entry.entry) else {
            return false;
        };
        self.patches.push(Patch {
            pointer,
            value,
            entry: std::mem::replace(&mut entry.entry, VCardEntry::new(VCardProperty::Jsprop)),
            position,
        });
        true
    }

    /// Sets the JSPROP values on the `card`.
    ///
    /// One that cannot be set, because something that is no object is in
    /// its way, is left as an entry that did not convert. So is one with
    /// which the `@type` of an object would not fit its position (RFC 9553,
    /// Section 1.3.4): the Card stays one that converts back.
    pub(super) fn apply_patches(&mut self, card: &mut JsValue<I, B>) {
        let patches = std::mem::take(&mut self.patches);
        if patches.is_empty() {
            return;
        }

        let mut entries = Vec::with_capacity(patches.len());
        let mut values = Vec::with_capacity(patches.len());
        for patch in patches {
            values.push((patch.pointer, patch.value));
            entries.push((patch.entry, patch.position));
        }
        let outcomes = apply_jsprops(
            card,
            values,
            |card| jstype::validate::<ContactSchema<I, B>>(card).is_ok(),
            MAX_RETRIED,
        );

        for ((entry, position), outcome) in entries.into_iter().zip(outcomes) {
            if outcome.is_err() {
                self.keep_patch(card, position, entry);
            }
        }
    }

    /// Keeps a JSPROP `entry` that was not set on the `card` in its
    /// `vCard/properties`, and reports it.
    fn keep_patch(&mut self, card: &mut JsValue<I, B>, position: usize, entry: VCardEntry) {
        self.report_unconverted(position, &entry);
        if !self.include_vcard_parameters {
            return;
        }

        let Value::Object(card) = card else {
            return;
        };
        let Value::Object(vcard) = card.insert_or_get_mut(
            Key::Property(JSContactProperty::VCard),
            Value::Object(Map::from(Vec::new())),
        ) else {
            return;
        };
        if let Value::Array(properties) = vcard.insert_or_get_mut(
            Key::Property(JSContactProperty::Properties),
            Value::Array(Vec::new()),
        ) {
            properties.push(entry_to_jcal(entry));
        }
    }
}
