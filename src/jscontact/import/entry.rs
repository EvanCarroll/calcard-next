/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The vCard entry being converted, and the JSContact values its vCard
//! values convert to.

use super::JsValue;
use crate::json::{JsonPointer, Key, Map, Value};
use crate::{
    common::IanaString,
    jscontact::{JSContactId, JSContactProperty, JSContactType, JSContactValue},
    vcard::{VCardEntry, VCardValue},
};
use std::borrow::Cow;

#[derive(Debug, Clone)]
pub(super) struct EntryState {
    pub(super) entry: VCardEntry,
    /// Whether the entry converted to a JSContact property.
    converted: bool,
    /// The pointer of that property, when `vCard/convertedProperties` has
    /// something to record for it.
    converted_to: Option<String>,
    /// Whether the name of the vCard property cannot be told from the
    /// JSContact property, and is recorded with its parameters.
    map_name: bool,
    /// Whether the conversion records what does not convert.
    keep_unconverted: bool,
    /// The entry as it was, if the conversion may have to leave it as one
    /// that did not convert after it took it apart.
    original: Option<Box<VCardEntry>>,
}

impl EntryState {
    pub(super) fn new(entry: VCardEntry, keep_unconverted: bool) -> Self {
        Self {
            entry,
            converted: false,
            converted_to: None,
            map_name: false,
            keep_unconverted,
            original: None,
        }
    }

    /// Keeps a copy of the entry as it is, for [`EntryState::reject`] to
    /// put back.
    pub(super) fn keep_original(&mut self) {
        self.original = Some(Box::new(self.entry.clone()));
    }

    /// Whether a copy of the entry is kept.
    pub(super) fn has_original(&self) -> bool {
        self.original.is_some()
    }

    /// Leaves the entry as one that did not convert, as it was when
    /// [`EntryState::keep_original`] was called.
    pub(super) fn reject(&mut self) {
        if let Some(original) = self.original.take() {
            self.entry = *original;
        }
        self.converted = false;
        self.converted_to = None;
    }

    /// Records that the entry converted to the property at `pointer`.
    ///
    /// Call this once the parameters that convert are taken out of the
    /// entry: the pointer is only built if the entry has something left for
    /// `vCard/convertedProperties`.
    pub(super) fn set_converted_to(&mut self, pointer: &[&str]) {
        self.converted = true;
        self.converted_to = (self.keep_unconverted
            && (self.map_name || !self.entry.params.is_empty() || self.entry.group.is_some()))
        .then(|| JsonPointer::<JSContactProperty<String>>::encode(pointer));
    }

    /// As [`EntryState::set_converted_to`], for a property whose vCard name
    /// is recorded as well.
    pub(super) fn set_converted_to_named(&mut self, pointer: &[&str]) {
        self.map_name = true;
        self.set_converted_to(pointer);
    }

    pub(super) fn is_converted(&self) -> bool {
        self.converted
    }

    /// The pointer of the property the entry converted to, and whether the
    /// name of the entry is recorded with it.
    pub(super) fn take_converted_to(&mut self) -> Option<(String, bool)> {
        self.converted_to
            .take()
            .map(|pointer| (pointer, self.map_name))
    }

    /// Takes the first value as a JSContact string, if it is text.
    pub(super) fn take_text<I: JSContactId, B: JSContactId>(&mut self) -> Option<JsValue<I, B>> {
        self.take_string().map(Into::into)
    }

    /// Takes the first value as text, if it is. The values after it are
    /// dropped. Values that are not text stay in the entry.
    pub(super) fn take_string(&mut self) -> Option<Cow<'static, str>> {
        self.take_first(|value| match value {
            VCardValue::Text(v) => Ok(Cow::Owned(v)),
            VCardValue::Component(v) => Ok(Cow::Owned(v.join(","))),
            VCardValue::Binary(data) => Ok(Cow::Owned(data.to_unwrapped_string())),
            VCardValue::Sex(v) => Ok(v.as_str().into()),
            VCardValue::GramGender(v) => Ok(v.as_str().into()),
            VCardValue::Kind(v) => Ok(v.as_str().into()),
            other => Err(other),
        })
    }

    pub(super) fn text_parts_borrowed(&self) -> impl Iterator<Item = &str> + '_ {
        self.entry.values.iter().filter_map(|value| value.as_text())
    }

    /// Takes the first value as a Card "kind".
    pub(super) fn take_kind<I: JSContactId, B: JSContactId>(&mut self) -> Option<JsValue<I, B>> {
        self.take_first(|value| match value {
            VCardValue::Kind(v) => Ok(Value::Element(JSContactValue::Kind(v.into()))),
            other => text_value(other),
        })
    }

    /// Takes the first value as a "grammaticalGender".
    pub(super) fn take_gram_gender<I: JSContactId, B: JSContactId>(
        &mut self,
    ) -> Option<JsValue<I, B>> {
        self.take_first(|value| match value {
            VCardValue::GramGender(v) => {
                Ok(Value::Element(JSContactValue::GrammaticalGender(v.into())))
            }
            other => text_value(other),
        })
    }

    /// Takes the first value as a "timeZone".
    pub(super) fn take_tz<I: JSContactId, B: JSContactId>(&mut self) -> Option<JsValue<I, B>> {
        self.take_first(|value| match value {
            VCardValue::PartialDateTime(v) if v.has_zone() => {
                let hour = v.tz_hour.unwrap_or_default();

                Ok(Value::Str(
                    if hour != 0 {
                        format!("Etc/GMT{}{}", if v.tz_minus { "+" } else { "-" }, hour)
                    } else {
                        "Etc/UTC".to_string()
                    }
                    .into(),
                ))
            }
            other => text_value(other),
        })
    }

    /// The first value as a timestamp, if it is a complete date and time.
    pub(super) fn timestamp<I: JSContactId, B: JSContactId>(&self) -> Option<JsValue<I, B>> {
        match self.entry.values.first() {
            Some(VCardValue::PartialDateTime(dt)) => dt
                .to_timestamp()
                .map(|timestamp| Value::Element(JSContactValue::Timestamp(timestamp))),
            _ => None,
        }
    }

    /// The first value as the "date" of an Anniversary: a Timestamp, or
    /// else a PartialDate.
    pub(super) fn anniversary<I: JSContactId, B: JSContactId>(&self) -> Option<JsValue<I, B>> {
        let Some(VCardValue::PartialDateTime(dt)) = self.entry.values.first() else {
            return None;
        };
        let typed = |typ| {
            (
                Key::Property(JSContactProperty::Type),
                Value::Element(JSContactValue::Type(typ)),
            )
        };

        if let Some(timestamp) = dt.to_timestamp() {
            Some(Value::Object(Map::from(vec![
                typed(JSContactType::Timestamp),
                (
                    Key::Property(JSContactProperty::Utc),
                    Value::Element(JSContactValue::Timestamp(timestamp)),
                ),
            ])))
        } else if dt.day.is_some() || dt.month.is_some() || dt.year.is_some() {
            let mut props = Map::from(vec![typed(JSContactType::PartialDate)]);
            for (property, part) in [
                (JSContactProperty::Year, dt.year.map(u64::from)),
                (JSContactProperty::Month, dt.month.map(u64::from)),
                (JSContactProperty::Day, dt.day.map(u64::from)),
            ] {
                if let Some(part) = part {
                    props.insert_unchecked(Key::Property(property), Value::Number(part.into()));
                }
            }
            Some(Value::Object(props))
        } else {
            None
        }
    }

    /// The language of the entry, unless it is the default one of the card,
    /// which is in lower case. Language tags are compared without regard to
    /// case (RFC 5646, Section 2.1.1).
    pub(super) fn non_default_language(&self, default_language: Option<&str>) -> Option<&str> {
        self.entry.language().filter(|lang| {
            !default_language.is_some_and(|default| default.eq_ignore_ascii_case(lang))
        })
    }

    /// Takes the values out of the entry and converts the first with
    /// `convert`, dropping the rest. If the first does not convert, the
    /// values are put back.
    fn take_first<T>(
        &mut self,
        convert: impl FnOnce(VCardValue) -> Result<T, VCardValue>,
    ) -> Option<T> {
        let mut values = std::mem::take(&mut self.entry.values).into_iter();
        match convert(values.next()?) {
            Ok(value) => Some(value),
            Err(other) => {
                self.entry.values.push(other);
                self.entry.values.extend(values);
                None
            }
        }
    }
}

/// A text value as a JSContact string.
fn text_value<I: JSContactId, B: JSContactId>(
    value: VCardValue,
) -> Result<JsValue<I, B>, VCardValue> {
    match value {
        VCardValue::Text(v) => Ok(Value::Str(v.into())),
        VCardValue::Component(v) => Ok(Value::Str(v.join(",").into())),
        other => Err(other),
    }
}
