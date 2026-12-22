/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! Views of a calendar that both its native types and their archived forms
//! give, so that the writer is written once and is generic over them.

use super::{
    ICalendarDuration, ICalendarParameterName, ICalendarPeriod, ICalendarValueType, ValueSeparator,
    ValueType,
};
use crate::common::{IanaString, PartialDateTime, iana::AsNative};
use std::{borrow::Cow, fmt::Display};

pub(crate) trait CalendarView {
    type Component: ComponentView;

    fn components(&self) -> &[Self::Component];
}

pub(crate) trait ComponentView {
    type Entry: EntryView;
    type Id: Copy + Into<u32>;

    fn type_name(&self) -> &str;
    fn entries(&self) -> &[Self::Entry];
    /// The indexes of the components nested in this one.
    fn component_ids(&self) -> &[Self::Id];
}

pub(crate) trait EntryView {
    type Param: ParamView;
    type Value: ValueView;

    fn name(&self) -> &str;
    /// Whether the property is `BEGIN` or `END`, which delimit a component.
    fn is_boundary(&self) -> bool;
    fn default_types(&self) -> (ValueType, ValueSeparator);
    fn params(&self) -> &[Self::Param];
    fn values(&self) -> &[Self::Value];
}

pub(crate) trait ParamView {
    type Name: PartialEq + PartialEq<ICalendarParameterName>;

    fn name(&self) -> &Self::Name;
    fn name_str(&self) -> &str;
    fn value(&self) -> ParamValueRef<'_>;
}

pub(crate) trait ValueView {
    type Rule: Display;

    fn value(&self) -> ValueRef<'_, Self::Rule>;
    fn is_binary(&self) -> bool;
}

pub(crate) enum UriRef<'x> {
    Data {
        content_type: Option<&'x str>,
        data: &'x [u8],
    },
    Location(&'x str),
}

/// A parameter value. `Iana` is the name of any of the registered values
/// that are written as they are.
pub(crate) enum ParamValueRef<'x> {
    Text(&'x str),
    Integer(u64),
    Bool(bool),
    Uri(UriRef<'x>),
    ValueType(ICalendarValueType),
    Duration(ICalendarDuration),
    Iana(&'static str),
    Null,
}

/// A property value. `Iana` is the name of any of the registered values
/// that are written as they are.
pub(crate) enum ValueRef<'x, R> {
    Binary(&'x [u8]),
    Boolean(bool),
    Uri(UriRef<'x>),
    PartialDateTime(Cow<'x, PartialDateTime>),
    Duration(ICalendarDuration),
    RecurrenceRule(&'x R),
    Period(ICalendarPeriod),
    Float(f64),
    Integer(i64),
    Text(&'x str),
    Iana(&'static str),
}

macro_rules! impl_views {
    () => {
        impl CalendarView for Calendar {
            type Component = Component;

            #[inline]
            fn components(&self) -> &[Component] {
                &self.components
            }
        }

        impl ComponentView for Component {
            type Entry = Entry;
            type Id = ComponentId;

            #[inline]
            fn type_name(&self) -> &str {
                self.component_type.as_str()
            }

            #[inline]
            fn entries(&self) -> &[Entry] {
                &self.entries
            }

            #[inline]
            fn component_ids(&self) -> &[ComponentId] {
                &self.component_ids
            }
        }

        impl EntryView for Entry {
            type Param = Param;
            type Value = Value;

            #[inline]
            fn name(&self) -> &str {
                self.name.as_str()
            }

            #[inline]
            fn is_boundary(&self) -> bool {
                matches!(self.name, Property::Begin | Property::End)
            }

            #[inline]
            fn default_types(&self) -> (ValueType, ValueSeparator) {
                self.name.default_types()
            }

            #[inline]
            fn params(&self) -> &[Param] {
                &self.params
            }

            #[inline]
            fn values(&self) -> &[Value] {
                &self.values
            }
        }

        impl ParamView for Param {
            type Name = ParamName;

            #[inline]
            fn name(&self) -> &ParamName {
                &self.name
            }

            #[inline]
            fn name_str(&self) -> &str {
                self.name.as_str()
            }

            #[inline]
            fn value(&self) -> ParamValueRef<'_> {
                match &self.value {
                    ParamValue::Text(v) => ParamValueRef::Text(v),
                    ParamValue::Integer(v) => ParamValueRef::Integer((*v).into()),
                    ParamValue::Bool(v) => ParamValueRef::Bool(*v),
                    ParamValue::Uri(v) => ParamValueRef::Uri(v.view()),
                    ParamValue::Cutype(v) => ParamValueRef::Iana(v.as_str()),
                    ParamValue::Fbtype(v) => ParamValueRef::Iana(v.as_str()),
                    ParamValue::Partstat(v) => ParamValueRef::Iana(v.as_str()),
                    ParamValue::Related(v) => ParamValueRef::Iana(v.as_str()),
                    ParamValue::Reltype(v) => ParamValueRef::Iana(v.as_str()),
                    ParamValue::Role(v) => ParamValueRef::Iana(v.as_str()),
                    ParamValue::ScheduleAgent(v) => ParamValueRef::Iana(v.as_str()),
                    ParamValue::ScheduleForceSend(v) => ParamValueRef::Iana(v.as_str()),
                    ParamValue::Value(v) => ParamValueRef::ValueType(v.native()),
                    ParamValue::Display(v) => ParamValueRef::Iana(v.as_str()),
                    ParamValue::Feature(v) => ParamValueRef::Iana(v.as_str()),
                    ParamValue::Duration(v) => ParamValueRef::Duration(v.native()),
                    ParamValue::Linkrel(v) => ParamValueRef::Iana(v.as_str()),
                    ParamValue::Null => ParamValueRef::Null,
                }
            }
        }

        impl ValueView for Value {
            type Rule = Rule;

            #[inline]
            fn value(&self) -> ValueRef<'_, Rule> {
                match self {
                    Value::Binary(v) => ValueRef::Binary(v),
                    Value::Boolean(v) => ValueRef::Boolean(*v),
                    Value::Uri(v) => ValueRef::Uri(v.view()),
                    Value::PartialDateTime(v) => ValueRef::PartialDateTime(v.native_ref()),
                    Value::Duration(v) => ValueRef::Duration(v.native()),
                    Value::RecurrenceRule(v) => ValueRef::RecurrenceRule(v),
                    Value::Period(v) => ValueRef::Period(v.native()),
                    Value::Float(v) => ValueRef::Float((*v).into()),
                    Value::Integer(v) => ValueRef::Integer((*v).into()),
                    Value::Text(v) => ValueRef::Text(v),
                    Value::CalendarScale(v) => ValueRef::Iana(v.as_str()),
                    Value::Method(v) => ValueRef::Iana(v.as_str()),
                    Value::Classification(v) => ValueRef::Iana(v.as_str()),
                    Value::Status(v) => ValueRef::Iana(v.as_str()),
                    Value::Transparency(v) => ValueRef::Iana(v.as_str()),
                    Value::Action(v) => ValueRef::Iana(v.as_str()),
                    Value::BusyType(v) => ValueRef::Iana(v.as_str()),
                    Value::ParticipantType(v) => ValueRef::Iana(v.as_str()),
                    Value::ResourceType(v) => ValueRef::Iana(v.as_str()),
                    Value::Proximity(v) => ValueRef::Iana(v.as_str()),
                }
            }

            #[inline]
            fn is_binary(&self) -> bool {
                matches!(self, Value::Binary(_))
            }
        }

        impl UriValue {
            #[inline]
            pub(crate) fn view(&self) -> UriRef<'_> {
                match self {
                    UriValue::Data(v) => UriRef::Data {
                        content_type: v.content_type.as_deref(),
                        data: &v.data,
                    },
                    UriValue::Location(v) => UriRef::Location(v),
                }
            }
        }

        impl AsNative for Duration {
            type Native = ICalendarDuration;

            #[inline]
            fn native(&self) -> ICalendarDuration {
                ICalendarDuration {
                    neg: self.neg,
                    weeks: self.weeks.into(),
                    days: self.days.into(),
                    hours: self.hours.into(),
                    minutes: self.minutes.into(),
                    seconds: self.seconds.into(),
                }
            }
        }

        impl AsNative for Period {
            type Native = ICalendarPeriod;

            #[inline]
            fn native(&self) -> ICalendarPeriod {
                match self {
                    Period::Range { start, end } => ICalendarPeriod::Range {
                        start: start.native(),
                        end: end.native(),
                    },
                    Period::Duration { start, duration } => ICalendarPeriod::Duration {
                        start: start.native(),
                        duration: duration.native(),
                    },
                }
            }
        }
    };
}

crate::common::iana::for_both_families!(icalendar, impl_views);
