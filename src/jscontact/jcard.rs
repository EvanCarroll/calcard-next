/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! jCard (RFC 7095): what a vCard property, its parameters and its values
//! are in the `vCard` property of a Card (RFC 9555, Section 2.15). The
//! reading and writing itself is in [`crate::common::jcal`], shared with
//! jCal.

use crate::{
    common::{
        CalendarScale, IanaParse, IanaString, IanaType, PartialDateTime,
        jcal::{JCalEntry, JCalParam, JCalValues, ParamValue},
        jsprop::JsProp,
        parser::{Boolean, Integer, Timestamp},
        writer::write_jscomps,
    },
    icalendar::Uri,
    jscontact::{JSContactId, JSContactProperty, JSContactValue},
    json::Value,
    vcard::{
        VCardEntry, VCardGramGender, VCardKind, VCardLevel, VCardParameter, VCardParameterName,
        VCardParameterValue, VCardPhonetic, VCardProperty, VCardSex, VCardType, VCardValue,
        VCardValueType, ValueType, parser::parse_jscomps,
    },
};
use std::borrow::Cow;

impl JCalEntry for VCardEntry {
    type ParamName = VCardParameterName;
    type Param = VCardParameter;
    type Value = VCardValue;
    type ValueType = VCardValueType;
    type ReadAs = ValueType;

    fn with_jcal_name(name: &str) -> Self {
        VCardEntry::new(
            VCardProperty::parse(name.as_bytes())
                .unwrap_or_else(|| VCardProperty::Other(name.to_ascii_uppercase())),
        )
    }

    fn jcal_name(&self) -> &str {
        self.name.as_str()
    }

    fn parse_param_name(name: &str) -> Option<VCardParameterName> {
        VCardParameterName::try_parse(name.as_bytes())
    }

    fn param_name_text(name: VCardParameterName) -> Cow<'static, str> {
        name.into_string()
    }

    fn value_param_name() -> VCardParameterName {
        VCardParameterName::Value
    }

    fn default_value_type(&self) -> VCardValueType {
        self.name.default_types().0.unwrap_vcard()
    }

    fn read_as(&self, value_type: &IanaType<VCardValueType, String>) -> (ValueType, bool) {
        let (default_type, _) = self.name.default_types();
        let read_as = value_type
            .iana()
            .map(|value_type| ValueType::Vcard(*value_type))
            .unwrap_or(default_type);
        let is_default = read_as == default_type;
        (read_as, is_default)
    }

    /// The `group` parameter is the group of the entry (RFC 7095, Section
    /// 7.1).
    fn add_param(&mut self, name: &VCardParameterName, value: ParamValue<'_>) {
        if matches!(name, VCardParameterName::Group) {
            self.group = Some(value.into_string().into_owned());
            return;
        }
        // Next to the other values of the parameter, so the writer joins
        // them, as in TYPE=HOME,DOM.
        let parameter = VCardParameter {
            name: name.clone(),
            value: param_from_jcard(name, value),
        };
        match self.params.iter().rposition(|param| &param.name == name) {
            Some(last) => self.params.insert(last + 1, parameter),
            None => self.params.push(parameter),
        }
    }

    fn add_other_param(&mut self, name: String, value: String) {
        self.params.push(VCardParameter {
            name: VCardParameterName::Other(name),
            value: value.into(),
        });
    }

    fn add_value_type(&mut self, value_type: IanaType<VCardValueType, String>) {
        self.params.push(VCardParameter::value(value_type));
    }

    fn has_jcal_params(&self) -> bool {
        !self.params.is_empty() || self.group.is_some()
    }

    fn take_params(&mut self) -> Vec<VCardParameter> {
        std::mem::take(&mut self.params)
    }

    fn take_group(&mut self) -> Option<(VCardParameterName, String)> {
        self.group
            .take()
            .map(|group| (VCardParameterName::Group, group))
    }

    fn set_values(&mut self, values: Vec<VCardValue>) {
        self.values = values;
    }

    fn into_values(self) -> Vec<VCardValue> {
        self.values
    }
}

impl<I: JSContactId, B: JSContactId> JCalValues<JSContactProperty<I>, JSContactValue<I, B>>
    for VCardEntry
{
    fn read_value<'x>(
        value: Value<'x, JSContactProperty<I>, JSContactValue<I, B>>,
        read_as: &ValueType,
    ) -> Result<VCardValue, Value<'x, JSContactProperty<I>, JSContactValue<I, B>>> {
        value_from_jcard(value, read_as)
    }

    fn write_value(
        value: VCardValue,
        value_type: Option<&IanaType<VCardValueType, String>>,
    ) -> Value<'static, JSContactProperty<I>, JSContactValue<I, B>> {
        match value {
            VCardValue::Text(v) => Value::Str(v.into()),
            VCardValue::Component(v) => Value::Str(v.join(",").into()),
            VCardValue::Integer(v) => Value::Number(v.into()),
            VCardValue::Float(v) => Value::Number(v.into()),
            VCardValue::Boolean(v) => Value::Bool(v),
            VCardValue::PartialDateTime(v) => {
                let mut out = String::new();
                let _ = v.format_as_vcard(
                    &mut out,
                    value_type
                        .and_then(|v| v.iana())
                        .unwrap_or(if v.has_date() && v.has_time() {
                            &VCardValueType::Timestamp
                        } else {
                            &VCardValueType::DateAndOrTime
                        }),
                );
                Value::Str(out.into())
            }
            VCardValue::Binary(v) => Value::Str(v.to_unwrapped_string().into()),
            VCardValue::Sex(v) => Value::Str(v.as_str().into()),
            VCardValue::GramGender(v) => Value::Str(v.as_str().into()),
            VCardValue::Kind(v) => Value::Str(v.as_str().into()),
        }
    }

    fn write_param(
        param: VCardParameter,
    ) -> JCalParam<Self, JSContactProperty<I>, JSContactValue<I, B>> {
        let value = match &param.name {
            VCardParameterName::Value => {
                return JCalParam::ValueType(param.value.into_value_type());
            }
            VCardParameterName::Created => {
                let Some(IanaType::Iana(timestamp)) = param.value.into_timestamp() else {
                    return JCalParam::Omitted;
                };

                Value::Element(JSContactValue::Timestamp(timestamp))
            }
            VCardParameterName::Jscomps => {
                let Some(v) = param.value.into_jscomps() else {
                    return JCalParam::Omitted;
                };
                let mut jscomps = String::new();
                let _ = write_jscomps(&mut jscomps, &v);
                Value::Str(jscomps.into())
            }
            // The GROUP parameter (Section 7.1 of [RFC7095]) does not
            // convert to JSContact. It exclusively is for use in jCard
            // and MUST NOT be set in a vCard.
            VCardParameterName::Group => return JCalParam::Omitted,
            VCardParameterName::Other(name) if name.eq_ignore_ascii_case("group") => {
                return JCalParam::Omitted;
            }
            _ => Value::Str(param.value.into_text()),
        };
        JCalParam::Value(param.name, value)
    }
}

impl JsProp for VCardEntry {
    fn jsprop(pointer: String, json: String) -> Self {
        VCardEntry::new(VCardProperty::Jsprop)
            .with_param(VCardParameter::jsptr(pointer))
            .with_value(json)
    }

    fn jsptr(&self) -> Option<&str> {
        if self.name != VCardProperty::Jsprop {
            return None;
        }
        self.params
            .iter()
            .find_map(|param| match (&param.name, &param.value) {
                (VCardParameterName::Jsptr, VCardParameterValue::Text(jsptr)) => {
                    Some(jsptr.as_str())
                }
                _ => None,
            })
    }
}

/// The value of the vCard parameter `name`: in the type of the
/// parameter if it is a value of it, or else as text.
fn param_from_jcard(name: &VCardParameterName, value: ParamValue<'_>) -> VCardParameterValue {
    /// What `parse` reads in the text of `value`, or the text.
    fn parsed<T>(
        value: ParamValue<'_>,
        parse: impl FnOnce(&[u8]) -> Option<T>,
        param: impl FnOnce(T) -> VCardParameterValue,
    ) -> VCardParameterValue {
        value.parsed(parse, param, VCardParameterValue::Text)
    }

    match name {
        VCardParameterName::Value => {
            parsed(value, VCardValueType::parse, VCardParameterValue::ValueType)
        }
        VCardParameterName::Pref | VCardParameterName::Index => match value.into_number() {
            Ok(n) => VCardParameterValue::Integer(n),
            Err(value) => VCardParameterValue::Text(value.into_string().into_owned()),
        },
        VCardParameterName::Calscale => {
            parsed(value, CalendarScale::parse, VCardParameterValue::Calscale)
        }
        VCardParameterName::Phonetic => {
            parsed(value, VCardPhonetic::parse, VCardParameterValue::Phonetic)
        }
        VCardParameterName::Level => parsed(value, VCardLevel::parse, VCardParameterValue::Level),
        VCardParameterName::Created => parsed(value, Timestamp::parse, |v| {
            VCardParameterValue::Timestamp(v.0)
        }),
        VCardParameterName::Derived => {
            parsed(value, Boolean::parse, |v| VCardParameterValue::Bool(v.0))
        }
        VCardParameterName::Type => parsed(value, VCardType::parse, VCardParameterValue::Type),
        VCardParameterName::Jscomps => {
            VCardParameterValue::Jscomps(parse_jscomps(value.into_string().as_ref()))
        }
        _ => VCardParameterValue::Text(value.into_string().into_owned()),
    }
}

/// The vCard value of a jCard value that is read as `value_type`, or the
/// value if it has none.
pub(super) fn value_from_jcard<'x, I, B>(
    value: Value<'x, JSContactProperty<I>, JSContactValue<I, B>>,
    value_type: &'_ ValueType,
) -> Result<VCardValue, Value<'x, JSContactProperty<I>, JSContactValue<I, B>>>
where
    I: JSContactId,
    B: JSContactId,
{
    match value {
        Value::Element(e) => match e {
            JSContactValue::Timestamp(t) => Ok(VCardValue::PartialDateTime(
                PartialDateTime::from_utc_timestamp(t),
            )),
            JSContactValue::GrammaticalGender(g) => Ok(VCardValue::GramGender(g.into())),
            JSContactValue::Kind(k) => VCardKind::try_from(k)
                .map(VCardValue::Kind)
                .map_err(|k| Value::Element(JSContactValue::Kind(k))),
            JSContactValue::Level(_)
            | JSContactValue::Type(_)
            | JSContactValue::Relation(_)
            | JSContactValue::PhoneticSystem(_)
            | JSContactValue::CalendarScale(_)
            | JSContactValue::BlobId(_)
            | JSContactValue::Id(_)
            | JSContactValue::IdReference(_) => Err(Value::Element(e)),
        },
        Value::Str(s) => {
            match value_type {
                ValueType::Kind => {
                    if let Some(kind) = VCardKind::parse(s.as_ref().as_bytes()) {
                        return Ok(VCardValue::Kind(kind));
                    }
                }
                ValueType::Sex => {
                    if let Some(sex) = VCardSex::parse(s.as_ref().as_bytes()) {
                        return Ok(VCardValue::Sex(sex));
                    }
                }
                ValueType::GramGender => {
                    if let Some(gender) = VCardGramGender::parse(s.as_ref().as_bytes()) {
                        return Ok(VCardValue::GramGender(gender));
                    }
                }
                ValueType::Vcard(typ) => match typ {
                    VCardValueType::Boolean => {
                        if s.eq_ignore_ascii_case("true") {
                            return Ok(VCardValue::Boolean(true));
                        } else if s.eq_ignore_ascii_case("false") {
                            return Ok(VCardValue::Boolean(false));
                        }
                    }
                    VCardValueType::Date => {
                        let mut dt = PartialDateTime::default();
                        dt.parse_vcard_date(&mut s.as_ref().as_bytes().iter().peekable());
                        if !dt.is_null() {
                            return Ok(VCardValue::PartialDateTime(dt));
                        }
                    }
                    VCardValueType::DateAndOrTime => {
                        let mut dt = PartialDateTime::default();
                        dt.parse_vcard_date_and_or_time(
                            &mut s.as_ref().as_bytes().iter().peekable(),
                        );
                        if !dt.is_null() {
                            return Ok(VCardValue::PartialDateTime(dt));
                        }
                    }
                    VCardValueType::DateTime => {
                        let mut dt = PartialDateTime::default();
                        dt.parse_vcard_date_time(&mut s.as_ref().as_bytes().iter().peekable());
                        if !dt.is_null() {
                            return Ok(VCardValue::PartialDateTime(dt));
                        }
                    }
                    VCardValueType::Time => {
                        let mut dt = PartialDateTime::default();
                        dt.parse_vcard_time(&mut s.as_ref().as_bytes().iter().peekable(), false);
                        if !dt.is_null() {
                            return Ok(VCardValue::PartialDateTime(dt));
                        }
                    }
                    VCardValueType::Timestamp => {
                        let mut dt = PartialDateTime::default();
                        if dt.parse_timestamp(&mut s.as_ref().as_bytes().iter().peekable(), true) {
                            return Ok(VCardValue::PartialDateTime(dt));
                        }
                    }
                    VCardValueType::UtcOffset => {
                        let mut dt = PartialDateTime::default();
                        dt.parse_zone(&mut s.as_ref().as_bytes().iter().peekable());
                        if !dt.is_null() {
                            return Ok(VCardValue::PartialDateTime(dt));
                        }
                    }
                    VCardValueType::Float => {
                        if let Ok(float) = s.as_ref().parse::<f64>() {
                            return Ok(VCardValue::Float(float));
                        }
                    }
                    VCardValueType::Integer => {
                        if let Some(integer) = Integer::parse(s.as_ref().as_bytes()) {
                            return Ok(VCardValue::Integer(integer.0));
                        }
                    }
                    VCardValueType::Uri => {
                        return Ok(match Uri::parse(s) {
                            Uri::Data(data) => VCardValue::Binary(data),
                            Uri::Location(text) => VCardValue::Text(text),
                        });
                    }
                    VCardValueType::LanguageTag | VCardValueType::Text => (),
                },
            }

            Ok(VCardValue::Text(s.into_owned()))
        }
        Value::Bool(b) => Ok(VCardValue::Boolean(b)),
        Value::Number(n) => match n.try_cast_to_i64() {
            Ok(i) => Ok(VCardValue::Integer(i)),
            Err(f) => Ok(VCardValue::Float(f)),
        },
        value => Err(value),
    }
}
