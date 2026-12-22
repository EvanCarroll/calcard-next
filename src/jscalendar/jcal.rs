/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! jCal (RFC 7265): what an iCalendar property, its parameters and its
//! values are in the `iCalendar` property of a JSCalendar object. The
//! reading and writing itself is in [`crate::common::jcal`], shared with
//! jCard.

use crate::{
    Parser,
    common::{
        CalendarScale, Data, IanaParse, IanaString, IanaType, LinkRelation, PartialDateTime,
        jcal::{JCalEntry, JCalParam, JCalValues, ParamValue},
        jsprop::JsProp,
        parser::{Boolean, Integer},
    },
    icalendar::*,
    jscalendar::{JSCalendarId, JSCalendarProperty, JSCalendarValue},
    json::Value,
};
use std::borrow::Cow;

impl JCalEntry for ICalendarEntry {
    type ParamName = ICalendarParameterName;
    type Param = ICalendarParameter;
    type Value = ICalendarValue;
    type ValueType = ICalendarValueType;
    type ReadAs = ValueType;

    fn with_jcal_name(name: &str) -> Self {
        ICalendarEntry::new(
            ICalendarProperty::parse(name.as_bytes())
                .unwrap_or_else(|| ICalendarProperty::Other(name.to_ascii_uppercase())),
        )
    }

    fn jcal_name(&self) -> &str {
        self.name.as_str()
    }

    fn parse_param_name(name: &str) -> Option<ICalendarParameterName> {
        ICalendarParameterName::try_parse(name.as_bytes())
    }

    fn param_name_text(name: ICalendarParameterName) -> Cow<'static, str> {
        name.into_string()
    }

    fn value_param_name() -> ICalendarParameterName {
        ICalendarParameterName::Value
    }

    fn default_value_type(&self) -> ICalendarValueType {
        self.name.default_types().0.unwrap_ical()
    }

    fn read_as(&self, value_type: &IanaType<ICalendarValueType, String>) -> (ValueType, bool) {
        let (default_type, _) = self.name.default_types();
        let read_as = value_type
            .iana()
            .filter(|&value_type| value_type != &ICalendarValueType::Unknown)
            .map(|value_type| ValueType::Ical(*value_type))
            .unwrap_or(default_type);
        let is_default = read_as == default_type;
        (read_as, is_default)
    }

    fn add_param(&mut self, name: &ICalendarParameterName, value: ParamValue<'_>) {
        self.params.push(ICalendarParameter {
            value: param_from_jcal(name, value),
            name: name.clone(),
        });
    }

    fn add_other_param(&mut self, name: String, value: String) {
        self.params.push(ICalendarParameter {
            name: ICalendarParameterName::Other(name),
            value: value.into(),
        });
    }

    fn add_value_type(&mut self, value_type: IanaType<ICalendarValueType, String>) {
        self.params.push(ICalendarParameter::value(value_type));
    }

    fn has_jcal_params(&self) -> bool {
        !self.params.is_empty()
    }

    fn take_params(&mut self) -> Vec<ICalendarParameter> {
        std::mem::take(&mut self.params)
    }

    fn set_values(&mut self, values: Vec<ICalendarValue>) {
        self.values = values;
    }

    fn into_values(self) -> Vec<ICalendarValue> {
        self.values
    }
}

impl<I: JSCalendarId, B: JSCalendarId> JCalValues<JSCalendarProperty<I>, JSCalendarValue<I, B>>
    for ICalendarEntry
{
    fn read_value<'x>(
        value: Value<'x, JSCalendarProperty<I>, JSCalendarValue<I, B>>,
        read_as: &ValueType,
    ) -> Result<ICalendarValue, Value<'x, JSCalendarProperty<I>, JSCalendarValue<I, B>>> {
        value_from_jcal(value, read_as)
    }

    fn write_value(
        value: ICalendarValue,
        value_type: Option<&IanaType<ICalendarValueType, String>>,
    ) -> Value<'static, JSCalendarProperty<I>, JSCalendarValue<I, B>> {
        match value {
            ICalendarValue::Text(v) => Value::Str(v.into()),
            ICalendarValue::Integer(v) => Value::Number(v.into()),
            ICalendarValue::Float(v) => Value::Number(v.into()),
            ICalendarValue::Boolean(v) => Value::Bool(v),
            ICalendarValue::PartialDateTime(v) => {
                let mut out = String::new();
                let _ = v.format_as_ical(
                    &mut out,
                    value_type.and_then(|v| v.iana()).unwrap_or(
                        match (v.has_date(), v.has_time(), v.has_zone()) {
                            (true, true, _) => &ICalendarValueType::DateTime,
                            (true, _, _) => &ICalendarValueType::Date,
                            (_, true, _) => &ICalendarValueType::Time,
                            (_, _, true) => &ICalendarValueType::UtcOffset,
                            _ => &ICalendarValueType::Text,
                        },
                    ),
                );
                Value::Str(out.into())
            }
            ICalendarValue::Binary(v) => Value::Str(
                Uri::Data(Data {
                    content_type: None,
                    data: v,
                })
                .into_unwrapped_string()
                .into(),
            ),
            ICalendarValue::Uri(v) => Value::Str(v.into_unwrapped_string().into()),
            ICalendarValue::Duration(v) => Value::Str(v.to_string().into()),
            ICalendarValue::RecurrenceRule(v) => Value::Str(v.to_string().into()),
            ICalendarValue::Period(v) => Value::Str(v.to_string().into()),
            ICalendarValue::CalendarScale(v) => Value::Str(v.as_str().into()),
            ICalendarValue::Method(v) => Value::Str(v.as_str().into()),
            ICalendarValue::Classification(v) => Value::Str(v.as_str().into()),
            ICalendarValue::Status(v) => Value::Str(v.as_str().into()),
            ICalendarValue::Transparency(v) => Value::Str(v.as_str().into()),
            ICalendarValue::Action(v) => Value::Str(v.as_str().into()),
            ICalendarValue::BusyType(v) => Value::Str(v.as_str().into()),
            ICalendarValue::ParticipantType(v) => Value::Str(v.as_str().into()),
            ICalendarValue::ResourceType(v) => Value::Str(v.as_str().into()),
            ICalendarValue::Proximity(v) => Value::Str(v.as_str().into()),
        }
    }

    fn write_param(
        param: ICalendarParameter,
    ) -> JCalParam<Self, JSCalendarProperty<I>, JSCalendarValue<I, B>> {
        if matches!(param.name, ICalendarParameterName::Value) {
            JCalParam::ValueType(param.value.into_value_type())
        } else {
            let name = param.name.clone();
            match param.into_value_text() {
                Some(value) => JCalParam::Value(name, Value::Str(value)),
                None => JCalParam::Omitted,
            }
        }
    }
}

impl JsProp for ICalendarEntry {
    fn jsprop(pointer: String, json: String) -> Self {
        ICalendarEntry::new(ICalendarProperty::Jsprop)
            .with_param(ICalendarParameter::jsptr(pointer))
            .with_value(json)
    }

    fn jsptr(&self) -> Option<&str> {
        if self.name != ICalendarProperty::Jsprop {
            return None;
        }
        self.params
            .iter()
            .find_map(|param| match (&param.name, &param.value) {
                (ICalendarParameterName::Jsptr, ICalendarParameterValue::Text(jsptr)) => {
                    Some(jsptr.as_str())
                }
                _ => None,
            })
    }
}

/// The value of the parameter `name` that the jCal `value` holds: of the
/// type of the parameter if it reads as one, and text otherwise.
fn param_from_jcal(
    name: &ICalendarParameterName,
    value: ParamValue<'_>,
) -> ICalendarParameterValue {
    use ICalendarParameterName as Name;
    use ICalendarParameterValue as Param;

    /// What `parse` reads in the text of `value`, or the text.
    fn parsed<T>(
        value: ParamValue<'_>,
        parse: impl FnOnce(&[u8]) -> Option<T>,
        param: impl FnOnce(T) -> ICalendarParameterValue,
    ) -> ICalendarParameterValue {
        value.parsed(parse, param, Param::Text)
    }

    match name {
        Name::Value => parsed(value, ICalendarValueType::parse, Param::Value),
        Name::Size | Name::Order => match value.into_number() {
            Ok(n) => Param::Integer(n),
            Err(value) => Param::Text(value.into_string().into_owned()),
        },
        Name::Rsvp | Name::Derived => parsed(value, Boolean::parse, |v| Param::Bool(v.0)),
        Name::Altrep
        | Name::DelegatedFrom
        | Name::DelegatedTo
        | Name::Dir
        | Name::Member
        | Name::SentBy
        | Name::Schema => Param::Uri(Uri::parse(value.into_string().into_owned())),
        Name::Range => {
            let value = value.into_string();
            // THISANDFUTURE is RANGE's only value. Earlier versions
            // stored it as "TRUE", which can only have meant the same.
            if value.eq_ignore_ascii_case("THISANDFUTURE") || value.eq_ignore_ascii_case("TRUE") {
                Param::Bool(true)
            } else {
                Param::Text(value.into_owned())
            }
        }
        Name::Gap => parsed(value, ICalendarDuration::parse, Param::Duration),
        Name::Cutype => parsed(value, ICalendarUserTypes::parse, Param::Cutype),
        Name::Fbtype => parsed(value, ICalendarFreeBusyType::parse, Param::Fbtype),
        Name::Partstat => parsed(value, ICalendarParticipationStatus::parse, Param::Partstat),
        Name::Related => parsed(value, ICalendarRelated::parse, Param::Related),
        Name::Reltype => parsed(value, ICalendarRelationshipType::parse, Param::Reltype),
        Name::Role => parsed(value, ICalendarParticipationRole::parse, Param::Role),
        Name::ScheduleAgent => parsed(
            value,
            ICalendarScheduleAgentValue::parse,
            Param::ScheduleAgent,
        ),
        Name::ScheduleForceSend => parsed(
            value,
            ICalendarScheduleForceSendValue::parse,
            Param::ScheduleForceSend,
        ),
        Name::Display => parsed(value, ICalendarDisplayType::parse, Param::Display),
        Name::Feature => parsed(value, ICalendarFeatureType::parse, Param::Feature),
        Name::Linkrel => parsed(value, LinkRelation::parse, Param::Linkrel),
        _ => Param::Text(value.into_string().into_owned()),
    }
}

/// The iCalendar value of a jCal value of type `value_type`, or the value
/// if it has none.
fn value_from_jcal<'x, I: JSCalendarId, B: JSCalendarId>(
    value: Value<'x, JSCalendarProperty<I>, JSCalendarValue<I, B>>,
    value_type: &'_ ValueType,
) -> Result<ICalendarValue, Value<'x, JSCalendarProperty<I>, JSCalendarValue<I, B>>> {
    match value {
        Value::Element(e) => match e {
            JSCalendarValue::CalendarScale(v) => Ok(ICalendarValue::CalendarScale(v)),
            JSCalendarValue::DateTime(v) => Ok(ICalendarValue::PartialDateTime(Box::new(v.into()))),
            JSCalendarValue::Duration(v) => Ok(ICalendarValue::Duration(v)),
            JSCalendarValue::Method(v) => Ok(ICalendarValue::Method(v)),
            JSCalendarValue::AlertAction(_)
            | JSCalendarValue::FreeBusyStatus(_)
            | JSCalendarValue::ParticipantKind(_)
            | JSCalendarValue::ParticipationStatus(_)
            | JSCalendarValue::Privacy(_)
            | JSCalendarValue::Progress(_)
            | JSCalendarValue::RelativeTo(_)
            | JSCalendarValue::ScheduleAgent(_)
            | JSCalendarValue::EventStatus(_)
            | JSCalendarValue::Frequency(_)
            | JSCalendarValue::Skip(_)
            | JSCalendarValue::Weekday(_)
            | JSCalendarValue::Month(_)
            | JSCalendarValue::LinkRelation(_)
            | JSCalendarValue::Type(_)
            | JSCalendarValue::Id(_)
            | JSCalendarValue::BlobId(_)
            | JSCalendarValue::IdReference(_) => Err(Value::Element(e)),
        },
        Value::Str(s) => {
            match value_type {
                ValueType::CalendarScale => {
                    if let Some(value) = CalendarScale::parse(s.as_ref().as_bytes()) {
                        return Ok(ICalendarValue::CalendarScale(value));
                    }
                }
                ValueType::Method => {
                    if let Some(value) = ICalendarMethod::parse(s.as_ref().as_bytes()) {
                        return Ok(ICalendarValue::Method(value));
                    }
                }
                ValueType::Classification => {
                    if let Some(value) = ICalendarClassification::parse(s.as_ref().as_bytes()) {
                        return Ok(ICalendarValue::Classification(value));
                    }
                }
                ValueType::Status => {
                    if let Some(value) = ICalendarStatus::parse(s.as_ref().as_bytes()) {
                        return Ok(ICalendarValue::Status(value));
                    }
                }
                ValueType::Transparency => {
                    if let Some(value) = ICalendarTransparency::parse(s.as_ref().as_bytes()) {
                        return Ok(ICalendarValue::Transparency(value));
                    }
                }
                ValueType::Action => {
                    if let Some(value) = ICalendarAction::parse(s.as_ref().as_bytes()) {
                        return Ok(ICalendarValue::Action(value));
                    }
                }
                ValueType::BusyType => {
                    if let Some(value) = ICalendarFreeBusyType::parse(s.as_ref().as_bytes()) {
                        return Ok(ICalendarValue::BusyType(value));
                    }
                }
                ValueType::ParticipantType => {
                    if let Some(value) = ICalendarParticipantType::parse(s.as_ref().as_bytes()) {
                        return Ok(ICalendarValue::ParticipantType(value));
                    }
                }
                ValueType::ResourceType => {
                    if let Some(value) = ICalendarResourceType::parse(s.as_ref().as_bytes()) {
                        return Ok(ICalendarValue::ResourceType(value));
                    }
                }
                ValueType::Proximity => {
                    if let Some(value) = ICalendarProximityValue::parse(s.as_ref().as_bytes()) {
                        return Ok(ICalendarValue::Proximity(value));
                    }
                }
                ValueType::Ical(typ) => match typ {
                    ICalendarValueType::Uri | ICalendarValueType::CalAddress => {
                        return Ok(ICalendarValue::Uri(Uri::parse(s)));
                    }
                    ICalendarValueType::Date => {
                        let mut dt = PartialDateTime::default();
                        if dt.parse_ical_date(&mut s.as_ref().as_bytes().iter().peekable()) {
                            return Ok(ICalendarValue::PartialDateTime(Box::new(dt)));
                        }
                    }
                    ICalendarValueType::Time => {
                        let mut dt = PartialDateTime::default();
                        if dt.parse_ical_time(&mut s.as_ref().as_bytes().iter().peekable()) {
                            return Ok(ICalendarValue::PartialDateTime(Box::new(dt)));
                        }
                    }
                    ICalendarValueType::DateTime => {
                        let mut dt = PartialDateTime::default();
                        if dt.parse_timestamp(&mut s.as_ref().as_bytes().iter().peekable(), false) {
                            return Ok(ICalendarValue::PartialDateTime(Box::new(dt)));
                        }
                    }
                    ICalendarValueType::UtcOffset => {
                        let mut dt = PartialDateTime::default();
                        if dt.parse_zone(&mut s.as_ref().as_bytes().iter().peekable()) {
                            return Ok(ICalendarValue::PartialDateTime(Box::new(dt)));
                        }
                    }
                    ICalendarValueType::Duration => {
                        if let Some(duration) = ICalendarDuration::parse(s.as_ref().as_bytes()) {
                            return Ok(ICalendarValue::Duration(duration));
                        }
                    }
                    ICalendarValueType::Float => {
                        if let Ok(float) = s.as_ref().parse::<f64>() {
                            return Ok(ICalendarValue::Float(float));
                        }
                    }
                    ICalendarValueType::Integer => {
                        if let Some(integer) = Integer::parse(s.as_ref().as_bytes()) {
                            return Ok(ICalendarValue::Integer(integer.0));
                        }
                    }
                    ICalendarValueType::Period => {
                        if let Some(period) = ICalendarPeriod::parse(s.as_ref().as_bytes()) {
                            return Ok(ICalendarValue::Period(period));
                        }
                    }
                    ICalendarValueType::Recur => {
                        let mut parser = Parser::new(s.as_ref());
                        if let Ok(recur) = parser.rrule() {
                            return Ok(ICalendarValue::RecurrenceRule(Box::new(recur)));
                        }
                    }
                    ICalendarValueType::Boolean => {
                        if s.eq_ignore_ascii_case("true") {
                            return Ok(ICalendarValue::Boolean(true));
                        } else if s.eq_ignore_ascii_case("false") {
                            return Ok(ICalendarValue::Boolean(false));
                        }
                    }
                    ICalendarValueType::Binary => {
                        return Ok(match Uri::parse(s) {
                            Uri::Data(data) => ICalendarValue::Binary(data.data),
                            Uri::Location(text) => ICalendarValue::Text(text),
                        });
                    }
                    ICalendarValueType::Text
                    | ICalendarValueType::Unknown
                    | ICalendarValueType::XmlReference
                    | ICalendarValueType::Uid => (),
                },
            }

            Ok(ICalendarValue::Text(s.into_owned()))
        }
        Value::Bool(b) => Ok(ICalendarValue::Boolean(b)),
        Value::Number(n) => match n.try_cast_to_i64() {
            Ok(i) => Ok(ICalendarValue::Integer(i)),
            Err(f) => Ok(ICalendarValue::Float(f)),
        },
        value => Err(value),
    }
}
