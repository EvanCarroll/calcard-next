/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! Writes iCalendar. The writer is generic over the views of
//! the `view` module, which the native types and their archived forms
//! both give, so the two are written by the same code.

#[cfg(feature = "rkyv")]
use super::{
    ArchivedICalendar, ArchivedICalendarDay, ArchivedICalendarEntry, ArchivedICalendarMonth,
    ArchivedICalendarRecurrenceRule,
};
use super::{
    ICalendar, ICalendarDay, ICalendarDuration, ICalendarEntry, ICalendarMonth, ICalendarPeriod,
    ICalendarRecurrenceRule, ICalendarValueType, Uri, ValueSeparator,
    view::{
        CalendarView, ComponentView, EntryView, ParamValueRef, ParamView, UriRef, ValueRef,
        ValueView,
    },
};
use crate::common::{
    CalendarScale, IanaString, PartialDateTime,
    writer::{FoldingWriter, LineWriter, write_bytes, write_param_value, write_text},
};
use std::fmt::{Display, Write};

macro_rules! impl_write_to {
    ($calendar:ident, $entry:ident) => {
        impl $calendar {
            /// Writes the calendar, starting at its first component. Nothing is
            /// written for an index in `component_ids` that has no component, for a
            /// component listed below itself, for a `BEGIN` or `END` property
            /// among a component's entries, or for a calendar without components.
            pub fn write_to(&self, out: &mut impl Write) -> std::fmt::Result {
                write_calendar(self, out)
            }
        }

        impl $entry {
            /// Writes the property as a content line.
            pub fn write_to(&self, out: &mut impl Write) -> std::fmt::Result {
                write_entry(self, out, true)
            }

            /// Writes the content line of the property up to and including the
            /// `:`, without its value.
            pub fn write_without_value(&self, out: &mut impl Write) -> std::fmt::Result {
                write_entry(self, out, false)
            }
        }

        impl Display for $calendar {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.write_to(f)
            }
        }
    };
}

impl_write_to!(ICalendar, ICalendarEntry);
#[cfg(feature = "rkyv")]
impl_write_to!(ArchivedICalendar, ArchivedICalendarEntry);

fn write_calendar<C: CalendarView>(calendar: &C, out: &mut impl Write) -> std::fmt::Result {
    let components = calendar.components();
    // The components being written, from the topmost one, each with those of
    // its children that are still to be written.
    let mut open: Vec<(&C::Component, _)> = Vec::with_capacity(4);
    let mut next = components.first();

    loop {
        if let Some(component) = next.take()
            // A component that contains itself would never end. The stack is
            // as deep as the components are nested, which is shallow.
            && !open
                .iter()
                .any(|(ancestor, _)| std::ptr::eq(*ancestor, component))
        {
            write_boundary(out, "BEGIN:", component.type_name())?;
            for entry in component.entries() {
                if !entry.is_boundary() {
                    write_entry(entry, out, true)?;
                }
            }
            let children = component.component_ids();
            if children.is_empty() {
                write_boundary(out, "END:", component.type_name())?;
            } else {
                open.push((component, children.iter()));
            }
        }

        let Some((component, children)) = open.last_mut() else {
            break;
        };
        if let Some(id) = children.next() {
            // An index without a component is skipped.
            next = components.get((*id).into() as usize);
        } else {
            write_boundary(out, "END:", component.type_name())?;
            open.pop();
        }
    }

    Ok(())
}

fn write_entry<E: EntryView>(
    entry: &E,
    out: &mut impl Write,
    with_value: bool,
) -> std::fmt::Result {
    let mut folded = FoldingWriter::new(out);
    let out = &mut folded;
    let values = entry.values();

    out.write_atomic(entry.name())?;

    if values.first().is_some_and(ValueView::is_binary) {
        out.write_atomic(";ENCODING=BASE64")?;
    }

    let mut types = None;
    let mut last_param: Option<&<E::Param as ParamView>::Name> = None;

    for param in entry.params() {
        let name = param.name();
        let value = param.value();

        if last_param.is_some_and(|last_param| last_param == name) {
            out.write_atomic(",")?;
        } else {
            out.write_atomic(";")?;
            out.write_atomic(param.name_str())?;
            if !matches!(value, ParamValueRef::Null) {
                out.write_atomic("=")?;
            }
            last_param = Some(name);
        }

        match value {
            ParamValueRef::Text(v) => write_param_value(out, v)?,
            ParamValueRef::Integer(v) => write!(out, "{v}")?,
            ParamValueRef::Bool(v) => {
                // RANGE's only value is kept as `true`.
                out.write_atomic(if *name == super::ICalendarParameterName::Range {
                    "THISANDFUTURE"
                } else if v {
                    "TRUE"
                } else {
                    "FALSE"
                })?;
            }
            ParamValueRef::Uri(v) => {
                out.write_atomic("\"")?;
                write_uri(out, v)?;
                out.write_atomic("\"")?;
            }
            ParamValueRef::ValueType(v) => {
                types = Some(v);
                write_param_value(out, v.as_str())?;
            }
            ParamValueRef::Duration(v) => write!(out, "{v}")?,
            ParamValueRef::Iana(v) => write_param_value(out, v)?,
            ParamValueRef::Null => last_param = None,
        }
    }

    out.write_atomic(":")?;

    if with_value {
        let (default_type, separator) = entry.default_types();
        let separator = if matches!(separator, ValueSeparator::Comma) {
            ","
        } else {
            ";"
        };
        let value_type = types.unwrap_or(default_type.unwrap_ical());

        for (pos, value) in values.iter().enumerate() {
            if pos > 0 {
                out.write_atomic(separator)?;
            }

            match value.value() {
                ValueRef::Binary(v) => write_bytes(out, v)?,
                ValueRef::Boolean(v) => out.write_atomic(if v { "TRUE" } else { "FALSE" })?,
                ValueRef::Uri(v) => write_uri(out, v)?,
                ValueRef::PartialDateTime(v) => v.format_as_ical(out, &value_type)?,
                ValueRef::Duration(v) => write!(out, "{v}")?,
                ValueRef::RecurrenceRule(v) => write!(out, "{v}")?,
                ValueRef::Period(v) => write!(out, "{v}")?,
                ValueRef::Float(v) => write!(out, "{v}")?,
                ValueRef::Integer(v) => write!(out, "{v}")?,
                ValueRef::Text(v) => {
                    let escape = !matches!(value_type, ICalendarValueType::Recur);
                    write_text(out, v, escape, escape)?;
                }
                ValueRef::Iana(v) => out.write_atomic(v)?,
            }
        }
    }

    out.end_line()
}

/// Writes a URI as it is (RFC 5545, Section 3.3.13): `,` and `;` are not escaped.
/// A backslash or line break, which a valid URI never contains, is still escaped
/// so the content line stays intact.
fn write_uri<W: Write>(out: &mut FoldingWriter<'_, W>, value: UriRef<'_>) -> std::fmt::Result {
    match value {
        UriRef::Data { content_type, data } => {
            out.write_str("data:")?;
            out.write_str(content_type.unwrap_or_default())?;
            out.write_str(";")?;
            out.write_atomic("base64,")?;
            write_bytes(out, data)
        }
        UriRef::Location(v) => write_text(out, v, false, false),
    }
}

fn write_boundary(out: &mut impl Write, keyword: &str, name: &str) -> std::fmt::Result {
    let mut folded = FoldingWriter::new(out);
    folded.write_atomic(keyword)?;
    folded.write_atomic(name)?;
    folded.end_line()
}

impl Uri {
    pub fn to_unwrapped_string(&self) -> String {
        match self {
            Uri::Data(v) => v.to_unwrapped_string(),
            Uri::Location(v) => v.to_string(),
        }
    }

    pub fn into_unwrapped_string(self) -> String {
        match self {
            Uri::Data(v) => v.to_unwrapped_string(),
            Uri::Location(v) => v,
        }
    }
}

/// Writes `;NAME=a,b,c` if there are items.
fn fmt_list<T: Display>(
    f: &mut std::fmt::Formatter<'_>,
    name: &str,
    items: &[T],
) -> std::fmt::Result {
    for (pos, item) in items.iter().enumerate() {
        f.write_str(if pos == 0 { name } else { "," })?;
        write!(f, "{item}")?;
    }
    Ok(())
}

// The fields of the native types and of their archived forms have the same
// names, and what is done with them here reads the same for both.
macro_rules! impl_rule_display {
    ($rule:ident, $day:ident, $month:ident) => {
        impl Display for $rule {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "FREQ={}", self.freq.as_str())?;
                if let Some(until) = self.until.as_ref() {
                    f.write_str(";UNTIL=")?;
                    until.format_as_ical(
                        f,
                        if until.has_date_and_time() {
                            &ICalendarValueType::DateTime
                        } else {
                            &ICalendarValueType::Date
                        },
                    )?;
                }
                if let Some(count) = self.count.as_ref().filter(|count| **count > 0) {
                    write!(f, ";COUNT={count}")?;
                }
                if let Some(interval) = self.interval.as_ref() {
                    write!(f, ";INTERVAL={interval}")?;
                }
                fmt_list(f, ";BYSECOND=", self.bysecond.as_slice())?;
                fmt_list(f, ";BYMINUTE=", self.byminute.as_slice())?;
                fmt_list(f, ";BYHOUR=", self.byhour.as_slice())?;
                fmt_list(f, ";BYDAY=", self.byday.as_slice())?;
                fmt_list(f, ";BYMONTHDAY=", self.bymonthday.as_slice())?;
                fmt_list(f, ";BYYEARDAY=", self.byyearday.as_slice())?;
                fmt_list(f, ";BYWEEKNO=", self.byweekno.as_slice())?;
                fmt_list(f, ";BYMONTH=", self.bymonth.as_slice())?;
                fmt_list(f, ";BYSETPOS=", self.bysetpos.as_slice())?;
                if let Some(wkst) = self.wkst.as_ref() {
                    write!(f, ";WKST={}", wkst.as_str())?;
                }
                if let Some(rscale) = self.rscale.as_ref() {
                    write!(f, ";RSCALE={}", rscale.as_str())?;
                } else if self.skip.is_some() {
                    write!(f, ";RSCALE={}", CalendarScale::Gregorian.as_str())?;
                }
                if let Some(skip) = self.skip.as_ref() {
                    write!(f, ";SKIP={}", skip.as_str())?;
                }

                Ok(())
            }
        }

        impl Display for $day {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                if let Some(ordwk) = self.ordwk.as_ref() {
                    write!(f, "{ordwk}")?;
                }
                f.write_str(self.weekday.as_str())
            }
        }

        impl Display for $month {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                if !self.is_leap() {
                    write!(f, "{}", self.month())
                } else {
                    write!(f, "{}L", self.month())
                }
            }
        }
    };
}

impl_rule_display!(ICalendarRecurrenceRule, ICalendarDay, ICalendarMonth);
#[cfg(feature = "rkyv")]
impl_rule_display!(
    ArchivedICalendarRecurrenceRule,
    ArchivedICalendarDay,
    ArchivedICalendarMonth
);

impl Display for ICalendarPeriod {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ICalendarPeriod::Range { start, end } => {
                start.format_as_ical(f, &ICalendarValueType::DateTime)?;
                write!(f, "/")?;
                end.format_as_ical(f, &ICalendarValueType::DateTime)
            }
            ICalendarPeriod::Duration { start, duration } => {
                start.format_as_ical(f, &ICalendarValueType::DateTime)?;
                write!(f, "/{}", duration)
            }
        }
    }
}

impl Display for ICalendarDuration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.neg {
            write!(f, "-")?;
        }
        write!(f, "P")?;
        if self.is_empty() {
            return write!(f, "T0S");
        }
        if self.weeks != 0 {
            write!(f, "{}W", self.weeks)?;
        }
        if self.days != 0 {
            write!(f, "{}D", self.days)?;
        }
        if self.hours != 0 || self.minutes != 0 || self.seconds != 0 {
            write!(f, "T")?;
            if self.hours != 0 {
                write!(f, "{}H", self.hours)?;
            }
            if self.minutes != 0 {
                write!(f, "{}M", self.minutes)?;
            }
            if self.seconds != 0 {
                write!(f, "{}S", self.seconds)?;
            }
        }

        Ok(())
    }
}

impl PartialDateTime {
    pub fn format_as_ical(
        &self,
        out: &mut impl Write,
        fmt: &ICalendarValueType,
    ) -> std::fmt::Result {
        // A date-time with a UTC offset other than "Z" (for example
        // "20240301T100000+0530") is not valid iCalendar (RFC 5545, Section
        // 3.3.5) but is accepted when parsing. It is written as the same
        // instant in UTC.
        if matches!(fmt, ICalendarValueType::DateTime)
            && let Some(dt) = self.to_date_time()
            && dt.offset.is_some_and(|offset| offset.seconds() != 0)
            && let Some(utc) = dt.to_date_time_with_tz(crate::common::timezone::Tz::UTC)
        {
            let utc = jiff::tz::TimeZone::UTC.to_datetime(utc.timestamp());
            return write!(
                out,
                "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
                utc.year(),
                utc.month(),
                utc.day(),
                utc.hour(),
                utc.minute(),
                utc.second()
            );
        }

        if matches!(fmt, ICalendarValueType::Date | ICalendarValueType::DateTime) {
            write!(
                out,
                "{:04}{:02}{:02}",
                self.year.unwrap_or_default(),
                self.month.unwrap_or_default(),
                self.day.unwrap_or_default()
            )?;
        }

        if matches!(fmt, ICalendarValueType::DateTime) {
            write!(out, "T")?;
        }

        if matches!(fmt, ICalendarValueType::DateTime | ICalendarValueType::Time) {
            write!(
                out,
                "{:02}{:02}{:02}",
                self.hour.unwrap_or_default(),
                self.minute.unwrap_or_default(),
                self.second.unwrap_or_default()
            )?;

            if matches!((self.tz_hour, self.tz_minute), (Some(0), Some(0))) {
                write!(out, "Z")?;
            }
        }

        if matches!(fmt, ICalendarValueType::UtcOffset) {
            if self.tz_minus {
                write!(out, "-")?;
            } else {
                write!(out, "+")?;
            }

            write!(
                out,
                "{:02}{:02}",
                self.tz_hour.unwrap_or_default(),
                self.tz_minute.unwrap_or_default(),
            )?;
        }

        Ok(())
    }
}

#[cfg(feature = "rkyv")]
mod archived {
    use super::*;
    use crate::common::iana::AsNative;
    use crate::{
        common::ArchivedPartialDateTime,
        icalendar::{ArchivedICalendarDuration, ArchivedICalendarPeriod},
    };

    impl Display for ArchivedICalendarPeriod {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            self.native().fmt(f)
        }
    }

    impl Display for ArchivedICalendarDuration {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            self.native().fmt(f)
        }
    }

    impl ArchivedPartialDateTime {
        pub fn format_as_ical(
            &self,
            out: &mut impl Write,
            fmt: &ICalendarValueType,
        ) -> std::fmt::Result {
            self.to_native().format_as_ical(out, fmt)
        }
    }
}
