/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! DTSTART, DTEND, DUE, RECURRENCE-ID and DTSTAMP, and the time zones of
//! the object.

use crate::{
    common::{
        DateTimeResult, PartialDateTime,
        timezone::{Tz, TzTimestamp, ZonedTz},
    },
    icalendar::{ICalendarDuration, ICalendarEntry, ICalendarParameterName, ICalendarValue},
    jscalendar::{
        JSCalendarId, JSCalendarProperty, JSCalendarValue,
        import::{ComponentConverter, ConvertedTo, EntryState, Outcome, Values, state::date_time},
    },
    json::{Key, Value},
};
use jiff::ZonedDateTime;

impl Values {
    /// The first value, if it is a date or a date-time.
    pub(super) fn date_time(&self) -> Option<&PartialDateTime> {
        match &self.first {
            Some(ICalendarValue::PartialDateTime(value)) => Some(value),
            _ => None,
        }
    }
}

/// A date or date-time as it is written, and the instant it is in `tz`.
pub(super) fn resolve(
    value: &PartialDateTime,
    tz: Option<Tz>,
) -> Option<(DateTimeResult, ZonedDateTime)> {
    let written = value.to_date_time()?;
    let instant = written.to_date_time_with_tz(tz.unwrap_or_default())?;
    Some((written, instant))
}

/// Whether the TZID of `entry` is the IANA name of `tz`. It is then what
/// `timeZone` says, and is not kept.
pub(super) fn has_iana_tzid(entry: &ICalendarEntry, tz: Option<Tz>) -> bool {
    entry
        .tz_id()
        .is_some_and(|tzid| tz.and_then(|tz| tz.name()).as_deref() == Some(tzid))
}

pub(super) fn remove_tzid(entry: &mut ICalendarEntry) {
    entry
        .params
        .retain(|param| param.name != ICalendarParameterName::Tzid);
}

impl<I: JSCalendarId, B: JSCalendarId> ComponentConverter<'_, I, B> {
    /// The zone that the TZID of `entry` names.
    pub(super) fn tzid_zone(&self, entry: &ICalendarEntry) -> Option<Tz> {
        entry
            .tz_id()
            .and_then(|tzid| self.tz_resolver.resolve(tzid))
    }

    /// A DATE value shows the object without time.
    fn show_without_time(&mut self, value: &PartialDateTime) {
        if !value.has_time() {
            self.state.entries.insert(
                Key::Property(JSCalendarProperty::ShowWithoutTime),
                Value::Bool(true),
            );
        }
    }

    pub(super) fn dtstart(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        let Some(value) = values.date_time().filter(|value| value.has_date()) else {
            return Outcome::Recorded;
        };
        self.state.tz_start = self.tzid_zone(&entry.entry);
        let Some((written, dt)) = resolve(value, self.state.tz_start) else {
            self.state.tz_start = None;
            return Outcome::Recorded;
        };
        self.state.has_dates = true;

        // `start` is local to the start's own zone, which becomes the
        // series' zone below.
        let start = local_timestamp(
            &dt,
            &written,
            self.state.tz_start,
            self.state
                .tz_start
                .unwrap_or_else(|| named_or_utc(dt.tz()).unwrap_or_default()),
        );
        if has_iana_tzid(&entry.entry, self.state.tz_start) {
            remove_tzid(&mut entry.entry);
        }
        self.set(entry, JSCalendarProperty::Start, date_time(start, true));
        self.show_without_time(value);
        self.state.set_tz_start_if_unset(dt.tz());
        self.start = Some(dt);
        Outcome::Recorded
    }

    /// DTEND is the `duration` from DTSTART, and `endTimeZone` if its zone
    /// is another one.
    pub(super) fn dtend(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        let (Some(value), Some(start)) = (
            values.date_time().filter(|value| value.has_date()),
            self.start.as_ref(),
        ) else {
            return Outcome::Recorded;
        };
        self.state.tz_end = self.tzid_zone(&entry.entry).or(self.state.tz_start);
        let Some((delta, dt)) = resolve(value, self.state.tz_end)
            .map(|(_, dt)| (dt.duration_since(start).as_secs(), dt))
            .filter(|(delta, _)| *delta > 0)
        else {
            self.state.tz_end = None;
            return Outcome::Recorded;
        };
        self.state.has_dates = true;

        /*
         If the value type of the DTEND property is DATE, then the duration is
         the number of days or weeks between the DTSTART and DTEND property
         values. If the value type is DATE-TIME, then the duration is the
         timespan between the DTSTART and DTEND property values when converted
         to UTC time.
        */

        let days = if !value.has_time() {
            dt.date().duration_since(start.date()).as_secs() / 86_400
        } else {
            0
        };
        let duration = if days > 0 {
            ICalendarDuration::from_days(days)
        } else {
            ICalendarDuration::from_seconds(delta)
        };

        if has_iana_tzid(&entry.entry, self.state.tz_end) {
            remove_tzid(&mut entry.entry);
        }
        self.set(
            entry,
            JSCalendarProperty::Duration,
            Value::Element(JSCalendarValue::Duration(duration)),
        );
        self.show_without_time(value);
        entry.map_name = true;

        if self.state.tz_end.is_none() {
            self.state.tz_end = named_or_utc(dt.tz());
        }
        if self.state.tz_start.is_none() {
            self.state.tz_start = self.state.tz_end;
        }
        Outcome::Recorded
    }

    pub(super) fn due(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        let Some(value) = values.date_time().filter(|value| value.has_date()) else {
            return Outcome::Recorded;
        };
        let due_tz = self.tzid_zone(&entry.entry).or(self.state.tz_start);
        let Some((written, dt)) = resolve(value, due_tz) else {
            return Outcome::Recorded;
        };

        if due_tz != self.state.tz_start && has_iana_tzid(&entry.entry, due_tz) {
            remove_tzid(&mut entry.entry);
        }
        self.state.has_dates = true;
        self.state.set_tz_start_if_unset(dt.tz());

        let due = local_timestamp(
            &dt,
            &written,
            due_tz,
            self.state.tz_start.unwrap_or_default(),
        );
        self.set(entry, JSCalendarProperty::Due, date_time(due, true));
        self.show_without_time(value);
        Outcome::Recorded
    }

    pub(super) fn recurrence_id(
        &mut self,
        entry: &mut EntryState<I>,
        values: &mut Values,
    ) -> Outcome {
        let Some(value) = values.date_time().filter(|value| value.has_date_and_time()) else {
            return Outcome::Recorded;
        };
        let rid_tz = self.tzid_zone(&entry.entry).or(self.state.tz_start);
        let Some((written, dt)) = resolve(value, rid_tz) else {
            return Outcome::Recorded;
        };

        self.state.has_dates = true;
        let dt_tz = dt.tz();
        self.state.recurrence_id = Some(dt);
        self.state.recurrence_id_written = Some((written, rid_tz));

        if has_iana_tzid(&entry.entry, rid_tz) {
            remove_tzid(&mut entry.entry);
        }
        entry.converted_to = Some(ConvertedTo::Property(JSCalendarProperty::RecurrenceId));
        self.state.set_tz_start_if_unset(dt_tz);
        Outcome::Recorded
    }

    /// DTSTAMP is when the object was last `updated`.
    pub(super) fn dtstamp(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        let Some(value) = values.date_time().filter(|value| value.has_date_and_time()) else {
            return Outcome::Recorded;
        };
        let updated = date_time(value.to_timestamp().unwrap_or_default(), false);
        self.set(entry, JSCalendarProperty::Updated, updated)
    }
}

/// The JSCalendar local date-time, in `zone`, of an iCalendar date-time
/// `written` (in `written_zone`) that resolved to `instant`. A value written
/// as a local time in the same zone keeps its written wall time. That differs
/// from the instant's wall time only in a daylight saving gap, where RFC 5545,
/// Section 3.3.5 resolves 02:30 to 03:30; keeping 02:30 keeps a recurrence
/// set anchored at 02:30 on the following days.
pub(super) fn local_timestamp(
    instant: &ZonedDateTime,
    written: &DateTimeResult,
    written_zone: Option<Tz>,
    zone: Tz,
) -> i64 {
    if written.offset.is_none()
        && written_zone.unwrap_or(zone) == zone
        && let Ok(local) = jiff::tz::TimeZone::UTC.to_timestamp(written.date_time)
    {
        local.as_second()
    } else {
        instant.with_tz(zone).to_naive_timestamp()
    }
}

/// The zone a value's own time zone becomes in JSCalendar, whose `timeZone`
/// is an IANA name. A fixed offset without one, such as +05:30 (which no
/// `Etc/GMT±N` zone is), becomes UTC, the only exact form; a floating time
/// stays floating.
pub(super) fn named_or_utc(tz: Tz) -> Option<Tz> {
    match tz.to_resolved() {
        Some(tz) if tz.name().is_none() => Some(Tz::UTC),
        other => other,
    }
}
