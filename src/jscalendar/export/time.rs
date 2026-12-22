/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! Date and date-time values of iCalendar properties, from the zoned
//! date-times a JSCalendar object resolves to.

use crate::{
    common::{
        PartialDateTime,
        timezone::{Tz, TzTimestamp, ZonedTz},
    },
    icalendar::*,
    jscalendar::JSCalendarDateTime,
};
use jiff::{Timestamp, ZonedDateTime, civil, tz::TimeZone};
use std::str::FromStr;

impl ICalendarEntry {
    /*
     A DATE value has no time and no timezone: the TZID parameter MUST NOT be applied to
     it (Section 3.2.19 of [RFC5545]).
    */

    pub(super) fn with_date(mut self, dt: ZonedDateTime, is_date: bool) -> Self {
        if !is_date {
            return self.with_date_time(dt);
        }

        self.values.clear();
        if !self.has_parameter(&ICalendarParameterName::Value) {
            self.params
                .push(ICalendarParameter::value(ICalendarValueType::Date));
        }
        self.values
            .push(PartialDateTime::from_date_timestamp(dt.to_naive_timestamp()).into());
        self
    }

    /// As [`ICalendarEntry::with_date`], for the local date-time `local` that
    /// resolved to `dt`. In a daylight saving gap the local time does not
    /// exist and `dt` is past the gap; the value keeps the written wall time,
    /// which RFC 5545, Section 3.3.5 resolves to the same instant. That keeps
    /// a recurrence set anchored at it on its wall time on the following days.
    pub(super) fn with_local_date(
        self,
        dt: ZonedDateTime,
        local: civil::DateTime,
        is_date: bool,
    ) -> Self {
        let in_gap = !is_date && dt.datetime() != local;
        let resolved = PartialDateTime::from_naive_timestamp(dt.to_naive_timestamp());
        let mut entry = self.with_date(dt, is_date);
        if in_gap
            && let Some(ICalendarValue::PartialDateTime(value)) = entry.values.last_mut()
            && **value == resolved
            && let Ok(local) = TimeZone::UTC.to_timestamp(local)
        {
            **value = PartialDateTime::from_naive_timestamp(local.as_second());
        }
        entry
    }

    pub(super) fn with_dates(mut self, dts: Vec<ZonedDateTime>, is_date: bool) -> Self {
        if !is_date {
            return self.with_date_times(dts);
        }

        self.values.clear();
        if !self.has_parameter(&ICalendarParameterName::Value) {
            self.params
                .push(ICalendarParameter::value(ICalendarValueType::Date));
        }
        for dt in dts {
            self.values
                .push(PartialDateTime::from_date_timestamp(dt.to_naive_timestamp()).into());
        }
        self
    }

    pub(super) fn with_date_time(mut self, dt: ZonedDateTime) -> Self {
        self.values.clear();

        // A date-time value cannot have the PERIOD value type
        self.params.retain(|param| {
            !matches!(
                (&param.name, &param.value),
                (
                    ICalendarParameterName::Value,
                    ICalendarParameterValue::Value(ICalendarValueType::Period)
                )
            )
        });

        // Best effort to restore the original timezone
        let tz_id = self.tz_id();
        let has_tz_id = tz_id.is_some();
        self.insert_date(
            dt,
            has_tz_id,
            !has_tz_id,
            tz_id.and_then(|id| Tz::from_str(id).ok()),
        );
        self
    }

    pub(super) fn with_period(mut self, dt: ZonedDateTime, duration: ICalendarDuration) -> Self {
        self = self.with_date_time(dt);

        if let Some(ICalendarValue::PartialDateTime(start)) = self.values.pop() {
            self.values
                .push(ICalendarValue::Period(ICalendarPeriod::Duration {
                    start: *start,
                    duration,
                }));
        }

        if !self.has_parameter(&ICalendarParameterName::Value) {
            self.params
                .push(ICalendarParameter::value(ICalendarValueType::Period));
        }

        self
    }

    pub(super) fn with_date_times(mut self, dts: Vec<ZonedDateTime>) -> Self {
        self.values.clear();

        let tz_id = self.tz_id();
        let has_tz_id = tz_id.is_some();
        let entry_tz = tz_id
            .and_then(|id| Tz::from_str(id).ok())
            .or_else(|| dts.first().map(|dt| dt.tz()));

        for (pos, dt) in dts.into_iter().enumerate() {
            self.insert_date(dt, has_tz_id, pos == 0, entry_tz);
        }

        self
    }

    fn insert_date(
        &mut self,
        mut dt: ZonedDateTime,
        has_tz_id: bool,
        add_tz_id: bool,
        entry_tz: Option<Tz>,
    ) {
        if let Some(tz) = entry_tz
            && tz != dt.tz()
        {
            dt = dt.with_tz(tz);
        }

        let tz = dt.tz();
        if has_tz_id {
            self.values
                .push(PartialDateTime::from_naive_timestamp(dt.to_naive_timestamp()).into());
        } else if tz.is_utc() || (!tz.is_floating() && tz.name().is_none()) {
            // A zone without a name (a fixed offset such as +05:30) cannot be
            // written as a TZID, and without one the value would be floating;
            // UTC is the exact form.
            self.values
                .push(PartialDateTime::from_utc_timestamp(dt.timestamp().as_second()).into());
        } else {
            if add_tz_id && let Some(tz_name) = tz.name() {
                self.params
                    .push(ICalendarParameter::tzid(tz_name.into_owned()));
            }
            self.values
                .push(PartialDateTime::from_naive_timestamp(dt.to_naive_timestamp()).into());
        }
    }
}

impl JSCalendarDateTime {
    pub fn to_utc_date_time(&self) -> Option<ZonedDateTime> {
        Tz::UTC.from_timestamp(self.timestamp)
    }

    pub fn to_naive_date_time(&self) -> Option<civil::DateTime> {
        Timestamp::from_second(self.timestamp)
            .ok()
            .map(|timestamp| TimeZone::UTC.to_datetime(timestamp))
    }
}

impl From<JSCalendarDateTime> for PartialDateTime {
    fn from(dt: JSCalendarDateTime) -> Self {
        if !dt.is_local {
            Self::from_utc_timestamp(dt.timestamp)
        } else {
            Self::from_naive_timestamp(dt.timestamp)
        }
    }
}
