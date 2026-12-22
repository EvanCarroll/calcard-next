/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! How the recurrence of an Event or Task reads in iCalendar terms, for the
//! conversion to iCalendar and for expansion.

use super::{JSCalendarId, JSCalendarProperty, JSCalendarType, JSCalendarValue};
use crate::common::IanaParse;
use crate::{
    common::{
        PartialDateTime,
        timezone::{Tz, TzTimestamp},
    },
    icalendar::{ICalendarDay, ICalendarMonth, ICalendarRecurrenceRule},
    json::{Key, Value},
};

use super::{JSMap, JSValue};

/// The `@type` of an object, if it is set to a known type.
pub(crate) fn object_type<I: JSCalendarId, B: JSCalendarId>(
    obj: &JSMap<'_, I, B>,
) -> Option<JSCalendarType> {
    match obj.get(&Key::Property(JSCalendarProperty::Type))? {
        Value::Element(JSCalendarValue::Type(typ)) => Some(*typ),
        _ => None,
    }
}

/// The iCalendar form of a JSCalendar RecurrenceRule, whose `until` is a
/// local date-time in `tz`. `unknown` is called with each property it has no
/// iCalendar form for, and its value.
pub(crate) fn recurrence_rule<'x, I: JSCalendarId, B: JSCalendarId>(
    obj: &JSMap<'x, I, B>,
    tz: Tz,
    is_date: bool,
    mut unknown: impl FnMut(&JSCalendarProperty<I>, &JSValue<'x, I, B>),
) -> ICalendarRecurrenceRule {
    let mut rrule = ICalendarRecurrenceRule::default();

    for (key, value) in obj.iter() {
        let Key::Property(key) = key else {
            continue;
        };
        match (key, value) {
            (JSCalendarProperty::Frequency, Value::Element(JSCalendarValue::Frequency(value))) => {
                rrule.freq = *value;
            }
            (JSCalendarProperty::Until, Value::Element(JSCalendarValue::DateTime(value))) => {
                rrule.until = value
                    .to_naive_date_time()
                    .and_then(|dt| tz.from_local_datetime(dt))
                    .map(|dt| {
                        if is_date {
                            PartialDateTime::from_date_timestamp(dt.to_naive_timestamp())
                        } else {
                            PartialDateTime::from_utc_timestamp(dt.timestamp().as_second())
                        }
                    });
            }
            (JSCalendarProperty::Count, Value::Number(value))
                if let Some(count) = value.to_integer() =>
            {
                rrule.count = Some(count);
            }
            // "interval" is at least 1 (RFC 8984, Section 4.3.3).
            (JSCalendarProperty::Interval, Value::Number(value))
                if let Some(interval) = value.to_integer().filter(|n| *n > 0) =>
            {
                rrule.interval = Some(interval);
            }
            // A part without one of its values would be another rule, so one that
            // does not convert keeps the whole property.
            (JSCalendarProperty::BySecond, Value::Array(values))
                if let Some(values) = by_part(values, integer) =>
            {
                rrule.bysecond = values;
            }
            (JSCalendarProperty::ByMinute, Value::Array(values))
                if let Some(values) = by_part(values, integer) =>
            {
                rrule.byminute = values;
            }
            (JSCalendarProperty::ByHour, Value::Array(values))
                if let Some(values) = by_part(values, integer) =>
            {
                rrule.byhour = values;
            }
            (JSCalendarProperty::ByDay, Value::Array(values))
                if let Some(values) = by_part(values, day) =>
            {
                rrule.byday = values;
            }
            (JSCalendarProperty::ByMonthDay, Value::Array(values))
                if let Some(values) = by_part(values, integer) =>
            {
                rrule.bymonthday = values;
            }
            (JSCalendarProperty::ByYearDay, Value::Array(values))
                if let Some(values) = by_part(values, integer) =>
            {
                rrule.byyearday = values;
            }
            (JSCalendarProperty::ByWeekNo, Value::Array(values))
                if let Some(values) = by_part(values, integer) =>
            {
                rrule.byweekno = values;
            }
            (JSCalendarProperty::ByMonth, Value::Array(values))
                if let Some(values) = by_part(values, month) =>
            {
                rrule.bymonth = values;
            }
            (JSCalendarProperty::BySetPosition, Value::Array(values))
                if let Some(values) = by_part(values, integer) =>
            {
                rrule.bysetpos = values;
            }
            (
                JSCalendarProperty::FirstDayOfWeek,
                Value::Element(JSCalendarValue::Weekday(value)),
            ) => {
                rrule.wkst = Some(*value);
            }
            (JSCalendarProperty::Rscale, Value::Element(JSCalendarValue::CalendarScale(value))) => {
                rrule.rscale = Some(value.clone());
            }
            (JSCalendarProperty::Skip, Value::Element(JSCalendarValue::Skip(value))) => {
                rrule.skip = Some(*value);
            }
            (JSCalendarProperty::Type | JSCalendarProperty::ICalendar, _) => {}
            (key, value) => unknown(key, value),
        }
    }
    rrule
}

/// The values of a `by*` array, each converted by `convert`, or `None` if one
/// of them has no iCalendar form.
fn by_part<I: JSCalendarId, B: JSCalendarId, T>(
    values: &[JSValue<'_, I, B>],
    convert: impl Fn(&JSValue<'_, I, B>) -> Option<T>,
) -> Option<Vec<T>> {
    values.iter().map(convert).collect()
}

fn integer<I: JSCalendarId, B: JSCalendarId, T: TryFrom<i128>>(
    value: &JSValue<'_, I, B>,
) -> Option<T> {
    match value {
        Value::Number(value) => value.to_integer(),
        _ => None,
    }
}

fn month<I: JSCalendarId, B: JSCalendarId>(value: &JSValue<'_, I, B>) -> Option<ICalendarMonth> {
    match value {
        Value::Element(JSCalendarValue::Month(month)) => Some(*month),
        value => ICalendarMonth::parse(value.as_str()?.as_bytes()),
    }
}

/// The BYDAY value of an NDay. Without its "nthOfPeriod" it would recur in
/// every week.
fn day<I: JSCalendarId, B: JSCalendarId>(value: &JSValue<'_, I, B>) -> Option<ICalendarDay> {
    let Value::Element(JSCalendarValue::Weekday(weekday)) =
        value.as_object_and_get(&Key::Property(JSCalendarProperty::Day))?
    else {
        return None;
    };
    let ordwk = match value.as_object_and_get(&Key::Property(JSCalendarProperty::NthOfPeriod)) {
        None | Some(Value::Null) => None,
        Some(nth) => Some(integer(nth)?),
    };
    Some(ICalendarDay {
        weekday: *weekday,
        ordwk,
    })
}

/// Whether the object's date-times convert to iCalendar DATE values.
///
/// In the iCalendar component, the value data types of the DTSTART, DUE and
/// RECURRENCE-ID properties all MUST be of the same form, either DATE, or DATE WITH
/// LOCAL TIME, or DATE WITH UTC TIME. It MUST be DATE if the "showWithoutTime"
/// property value is "true", the "timeZone" property value is not set, and the time
/// component is zero in the values of the "start", "due", "duration",
/// "estimatedDuration", "recurrenceId" properties, and the RecurrenceRule object's
/// "until" property, and in any key of the "recurrenceOverrides" property value.
pub(crate) fn is_date_only<I: JSCalendarId, B: JSCalendarId>(
    entries: &JSMap<'_, I, B>,
    is_event_or_task: bool,
) -> bool {
    let mut show_without_time = false;
    let mut has_time_zone = false;
    let mut has_time = false;
    for (key, value) in entries.iter() {
        let Key::Property(property) = key else {
            continue;
        };
        match (property, value) {
            (JSCalendarProperty::TimeZone, Value::Str(_)) => has_time_zone = true,
            (JSCalendarProperty::ShowWithoutTime, Value::Bool(value)) => {
                show_without_time = *value;
            }
            (JSCalendarProperty::Start, Value::Element(JSCalendarValue::DateTime(dt)))
                if is_event_or_task =>
            {
                has_time |= !dt.is_start_of_day();
            }
            (
                JSCalendarProperty::Due | JSCalendarProperty::RecurrenceId,
                Value::Element(JSCalendarValue::DateTime(dt)),
            ) => has_time |= !dt.is_start_of_day(),
            (
                JSCalendarProperty::Duration | JSCalendarProperty::EstimatedDuration,
                Value::Element(JSCalendarValue::Duration(duration)),
            ) => {
                has_time |= duration.hours != 0 || duration.minutes != 0 || duration.seconds != 0;
            }
            (JSCalendarProperty::RecurrenceRule, Value::Object(rule)) => {
                if let Some(Value::Element(JSCalendarValue::DateTime(dt))) =
                    rule.get(&Key::Property(JSCalendarProperty::Until))
                {
                    has_time |= !dt.is_start_of_day();
                }
            }
            (JSCalendarProperty::RecurrenceOverrides, Value::Object(overrides))
                if is_event_or_task =>
            {
                has_time |= overrides.iter().any(|(key, _)| {
                    matches!(key, Key::Property(JSCalendarProperty::DateTime(dt))
                        if !dt.is_start_of_day())
                });
            }
            _ => {}
        }
    }
    show_without_time && !has_time_zone && !has_time
}
