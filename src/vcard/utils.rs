/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use super::{VCardEntry, VCardParameterName, VCardProperty, VCardValue, VCardVersion};
use crate::{
    common::{
        CalendarScale, IanaString, IanaType, PartialDateTime,
        writer::{write_bytes, write_jscomps},
    },
    vcard::{
        Jscomp, VCardLevel, VCardParameterValue, VCardPhonetic, VCardType, VCardValueType,
        media_type::media_type_from_legacy,
    },
};
use std::borrow::Cow;

// What reads a card without changing it is the same for the native types and
// for their archived forms, and is written once for both.
macro_rules! impl_accessors {
    () => {
        impl Card {
            pub fn uid(&self) -> Option<&str> {
                self.property(&VCardProperty::Uid)
                    .and_then(|e| e.values.first())
                    .and_then(|v| v.as_text())
            }

            pub fn property(&self, prop: &VCardProperty) -> Option<&Entry> {
                self.entries.iter().find(|entry| &entry.name == prop)
            }

            pub fn properties<'x, 'y: 'x>(
                &'x self,
                prop: &'y VCardProperty,
            ) -> impl Iterator<Item = &'x Entry> + 'x {
                self.entries.iter().filter(move |entry| &entry.name == prop)
            }

            pub fn version(&self) -> Option<VCardVersion> {
                self.entries
                    .iter()
                    .find(|e| e.name == VCardProperty::Version)
                    .and_then(|e| {
                        e.values
                            .first()
                            .and_then(|v| v.as_text())
                            .and_then(VCardVersion::try_parse)
                    })
            }

            pub fn size(&self) -> usize {
                self.entries.iter().map(|e| e.size()).sum()
            }
        }

        impl Entry {
            #[inline]
            pub fn parameters(
                &self,
                prop: &VCardParameterName,
            ) -> impl Iterator<Item = &ParamValue> {
                self.params.iter().filter_map(move |param| {
                    if &param.name == prop {
                        Some(&param.value)
                    } else {
                        None
                    }
                })
            }

            pub fn language(&self) -> Option<&str> {
                self.parameters(&VCardParameterName::Language)
                    .find_map(|v| v.as_text())
            }

            pub fn alt_id(&self) -> Option<&str> {
                self.parameters(&VCardParameterName::Altid)
                    .find_map(|v| v.as_text())
            }

            pub fn prop_id(&self) -> Option<&str> {
                self.parameters(&VCardParameterName::PropId)
                    .find_map(|v| v.as_text())
            }

            pub fn phonetic_system(&self) -> Option<IanaType<&Phonetic, &str>> {
                self.parameters(&VCardParameterName::Phonetic)
                    .find_map(|v| v.as_phonetic())
            }

            pub fn phonetic_script(&self) -> Option<&str> {
                self.parameters(&VCardParameterName::Script)
                    .find_map(|v| v.as_text())
            }

            pub fn size(&self) -> usize {
                self.group.as_ref().map_or(0, |g| g.len())
                    + self.name.as_str().len()
                    + self.params.iter().map(|p| p.size()).sum::<usize>()
                    + self.values.iter().map(|v| v.size()).sum::<usize>()
            }
        }

        impl Value {
            pub fn as_text(&self) -> Option<&str> {
                match self {
                    Value::Text(v) => Some(v.as_str()),
                    Value::Sex(v) => Some(v.as_str()),
                    Value::GramGender(v) => Some(v.as_str()),
                    Value::Kind(v) => Some(v.as_str()),
                    Value::Component(v) => v.first().map(|s| s.as_str()),
                    Value::Integer(_)
                    | Value::Float(_)
                    | Value::Boolean(_)
                    | Value::PartialDateTime(_)
                    | Value::Binary(_) => None,
                }
            }

            pub fn as_integer(&self) -> Option<i64> {
                match self {
                    Value::Integer(i) => Some((*i).into()),
                    _ => None,
                }
            }

            pub fn as_float(&self) -> Option<f64> {
                match self {
                    Value::Float(f) => Some((*f).into()),
                    _ => None,
                }
            }

            pub fn as_boolean(&self) -> Option<bool> {
                match self {
                    Value::Boolean(b) => Some(*b),
                    _ => None,
                }
            }

            pub fn as_partial_date_time(&self) -> Option<&DateTime> {
                match self {
                    Value::PartialDateTime(dt) => Some(dt),
                    _ => None,
                }
            }

            pub fn as_binary(&self) -> Option<&DataValue> {
                match self {
                    Value::Binary(d) => Some(d),
                    _ => None,
                }
            }

            pub fn size(&self) -> usize {
                match self {
                    Value::Text(v) => v.len(),
                    Value::Sex(v) => v.as_str().len(),
                    Value::GramGender(v) => v.as_str().len(),
                    Value::Kind(v) => v.as_str().len(),
                    Value::Component(v) => v.iter().map(|s| s.len()).sum::<usize>(),
                    Value::Integer(_) => std::mem::size_of::<i64>(),
                    Value::Float(_) => std::mem::size_of::<f64>(),
                    Value::Boolean(_) => std::mem::size_of::<bool>(),
                    Value::PartialDateTime(_) => std::mem::size_of::<PartialDateTime>(),
                    Value::Binary(d) => {
                        d.content_type.as_ref().map_or(0, |ct| ct.len()) + d.data.len()
                    }
                }
            }
        }

        impl DataValue {
            /// The data as a `data:` URI.
            pub fn to_unwrapped_string(&self) -> String {
                use std::fmt::Write;
                let media_type = self.content_type.as_deref().unwrap_or_default();
                let mut out =
                    String::with_capacity(self.data.len().div_ceil(3) * 4 + media_type.len() + 13);
                let _ = write!(&mut out, "data:{media_type};base64,");
                let _ = write_bytes(&mut out, &self.data);
                out
            }
        }

        impl ParamValue {
            pub fn as_text(&self) -> Option<&str> {
                match self {
                    ParamValue::Text(v) => Some(v.as_str()),
                    ParamValue::ValueType(v) => Some(v.as_str()),
                    ParamValue::Type(v) => Some(v.as_str()),
                    ParamValue::Calscale(v) => Some(v.as_str()),
                    ParamValue::Level(v) => Some(v.as_str()),
                    ParamValue::Phonetic(v) => Some(v.as_str()),
                    ParamValue::Jscomps(_)
                    | ParamValue::Integer(_)
                    | ParamValue::Timestamp(_)
                    | ParamValue::Bool(_)
                    | ParamValue::Null => None,
                }
            }

            pub fn as_phonetic(&self) -> Option<IanaType<&Phonetic, &str>> {
                match self {
                    ParamValue::Phonetic(v) => Some(IanaType::Iana(v)),
                    ParamValue::Text(v) => Some(IanaType::Other(v.as_str())),
                    _ => None,
                }
            }

            pub fn as_calscale(&self) -> Option<IanaType<&Scale, &str>> {
                match self {
                    ParamValue::Calscale(v) => Some(IanaType::Iana(v)),
                    ParamValue::Text(v) => Some(IanaType::Other(v.as_str())),
                    _ => None,
                }
            }

            pub fn as_level(&self) -> Option<IanaType<&Level, &str>> {
                match self {
                    ParamValue::Level(v) => Some(IanaType::Iana(v)),
                    ParamValue::Text(v) => Some(IanaType::Other(v.as_str())),
                    _ => None,
                }
            }

            pub fn as_type(&self) -> Option<IanaType<&Type, &str>> {
                match self {
                    ParamValue::Type(v) => Some(IanaType::Iana(v)),
                    ParamValue::Text(v) => Some(IanaType::Other(v.as_str())),
                    _ => None,
                }
            }

            pub fn as_value_type(&self) -> Option<IanaType<&ValueKind, &str>> {
                match self {
                    ParamValue::ValueType(v) => Some(IanaType::Iana(v)),
                    ParamValue::Text(v) => Some(IanaType::Other(v.as_str())),
                    _ => None,
                }
            }

            pub fn as_bool(&self) -> Option<IanaType<bool, &str>> {
                match self {
                    ParamValue::Bool(b) => Some(IanaType::Iana(*b)),
                    ParamValue::Text(v) => Some(IanaType::Other(v.as_str())),
                    _ => None,
                }
            }

            pub fn as_integer(&self) -> Option<IanaType<u32, &str>> {
                match self {
                    ParamValue::Integer(i) => Some(IanaType::Iana((*i).into())),
                    ParamValue::Text(v) => Some(IanaType::Other(v.as_str())),
                    _ => None,
                }
            }

            pub fn as_timestamp(&self) -> Option<IanaType<i64, &str>> {
                match self {
                    ParamValue::Timestamp(t) => Some(IanaType::Iana((*t).into())),
                    ParamValue::Text(v) => Some(IanaType::Other(v.as_str())),
                    _ => None,
                }
            }

            pub fn size(&self) -> usize {
                match self {
                    ParamValue::Text(v) => v.len(),
                    ParamValue::ValueType(v) => v.as_str().len(),
                    ParamValue::Type(v) => v.as_str().len(),
                    ParamValue::Calscale(v) => v.as_str().len(),
                    ParamValue::Level(v) => v.as_str().len(),
                    ParamValue::Phonetic(v) => v.as_str().len(),
                    ParamValue::Jscomps(v) => v.iter().map(|j| j.size()).sum::<usize>(),
                    ParamValue::Integer(_) => std::mem::size_of::<u32>(),
                    ParamValue::Timestamp(_) => std::mem::size_of::<i64>(),
                    ParamValue::Bool(_) => std::mem::size_of::<bool>(),
                    ParamValue::Null => 0,
                }
            }
        }

        impl Param {
            pub fn size(&self) -> usize {
                self.name.as_str().len() + self.value.size()
            }
        }

        impl JscompValue {
            pub fn size(&self) -> usize {
                match self {
                    JscompValue::Entry { .. } => std::mem::size_of::<Jscomp>(),
                    JscompValue::Separator(value) => value.len(),
                }
            }
        }
    };
}

crate::common::iana::for_both_families!(vcard, impl_accessors);

impl VCardEntry {
    pub(crate) fn normalize_legacy_media_type(&mut self) {
        if self
            .values
            .iter()
            .any(|value| matches!(value, VCardValue::Binary(data) if data.content_type.is_none()))
        {
            let property = self.name.as_str();
            let media_type =
                self.params
                    .iter()
                    .find_map(|param| match (&param.name, &param.value) {
                        (VCardParameterName::Mediatype, VCardParameterValue::Text(text)) => {
                            Some(Cow::Owned(text.to_ascii_lowercase()))
                        }
                        (VCardParameterName::Type, VCardParameterValue::Text(text)) => {
                            media_type_from_legacy(property, text)
                        }
                        _ => None,
                    });

            if let Some(media_type) = media_type {
                for value in &mut self.values {
                    if let VCardValue::Binary(data) = value
                        && data.content_type.is_none()
                    {
                        data.content_type = Some(media_type.to_string());
                    }
                }
            }
        }
    }
}

impl VCardValue {
    pub fn into_text(self) -> Option<Cow<'static, str>> {
        match self {
            VCardValue::Text(s) => Some(Cow::Owned(s)),
            VCardValue::Sex(v) => Some(Cow::Borrowed(v.as_str())),
            VCardValue::GramGender(v) => Some(Cow::Borrowed(v.as_str())),
            VCardValue::Kind(v) => Some(Cow::Borrowed(v.as_str())),
            VCardValue::Component(v) => Some(Cow::Owned(v.join(","))),
            VCardValue::Integer(_)
            | VCardValue::Float(_)
            | VCardValue::Boolean(_)
            | VCardValue::PartialDateTime(_)
            | VCardValue::Binary(_) => None,
        }
    }

    pub fn into_uri(self) -> Option<String> {
        match self {
            VCardValue::Binary(v) => Some(v.to_unwrapped_string()),
            VCardValue::Text(v) => Some(v),
            _ => None,
        }
    }
}

impl VCardParameterValue {
    pub fn into_text(self) -> Cow<'static, str> {
        match self {
            VCardParameterValue::Text(s) => Cow::Owned(s),
            VCardParameterValue::ValueType(v) => Cow::Borrowed(v.as_str()),
            VCardParameterValue::Type(v) => Cow::Borrowed(v.as_str()),
            VCardParameterValue::Calscale(v) => Cow::Borrowed(v.as_str()),
            VCardParameterValue::Level(v) => Cow::Borrowed(v.as_str()),
            VCardParameterValue::Phonetic(v) => Cow::Borrowed(v.as_str()),
            VCardParameterValue::Jscomps(v) => {
                let mut jscomps = String::new();
                let _ = write_jscomps(&mut jscomps, &v);
                Cow::Owned(jscomps)
            }
            VCardParameterValue::Integer(i) => Cow::Owned(i.to_string()),
            VCardParameterValue::Timestamp(t) => Cow::Owned(t.to_string()),
            VCardParameterValue::Bool(b) => Cow::Borrowed(if b { "true" } else { "false" }),
            VCardParameterValue::Null => Cow::Borrowed(""),
        }
    }

    pub fn into_phonetic(self) -> Option<IanaType<VCardPhonetic, String>> {
        match self {
            VCardParameterValue::Phonetic(v) => Some(IanaType::Iana(v)),
            VCardParameterValue::Text(v) => Some(IanaType::Other(v)),
            _ => None,
        }
    }

    pub fn into_calscale(self) -> Option<IanaType<CalendarScale, String>> {
        match self {
            VCardParameterValue::Calscale(v) => Some(IanaType::Iana(v)),
            VCardParameterValue::Text(v) => Some(IanaType::Other(v)),
            _ => None,
        }
    }

    pub fn into_level(self) -> Option<IanaType<VCardLevel, String>> {
        match self {
            VCardParameterValue::Level(v) => Some(IanaType::Iana(v)),
            VCardParameterValue::Text(v) => Some(IanaType::Other(v)),
            _ => None,
        }
    }

    pub fn into_type(self) -> Option<IanaType<VCardType, String>> {
        match self {
            VCardParameterValue::Type(v) => Some(IanaType::Iana(v)),
            VCardParameterValue::Text(v) => Some(IanaType::Other(v)),
            _ => None,
        }
    }

    pub fn into_value_type(self) -> Option<IanaType<VCardValueType, String>> {
        match self {
            VCardParameterValue::ValueType(v) => Some(IanaType::Iana(v)),
            VCardParameterValue::Text(v) => Some(IanaType::Other(v)),
            _ => None,
        }
    }

    pub fn into_timestamp(self) -> Option<IanaType<i64, String>> {
        match self {
            VCardParameterValue::Timestamp(t) => Some(IanaType::Iana(t)),
            VCardParameterValue::Text(v) => Some(IanaType::Other(v)),
            _ => None,
        }
    }

    pub fn into_jscomps(self) -> Option<Vec<Jscomp>> {
        match self {
            VCardParameterValue::Jscomps(v) => Some(v),
            _ => None,
        }
    }
}
