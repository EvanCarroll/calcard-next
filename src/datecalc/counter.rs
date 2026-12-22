/*
 * SPDX-FileCopyrightText: 2021 Fredrik Meringdal, Ralph Bisschops <https://github.com/fmeringdal/rust-rrule>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use super::{
    rrule::Rule,
    utils::{date_from_ordinal, days_since_unix_epoch, weekday_from_monday},
    validate::YEAR_RANGE,
};
use crate::icalendar::ICalendarFrequency;
use jiff::civil;

const SECONDS_IN_A_DAY: u64 = 86_400;

/// The period of the rule the iteration is at: the year of a YEARLY rule,
/// the month of a MONTHLY rule, the first day of the week of a WEEKLY rule
/// (DTSTART in the first week), the day of a DAILY rule, or the date-time of
/// a finer rule.
///
/// Only the fields the frequency uses are kept up to date: the month and day
/// of a YEARLY rule, and the day of a MONTHLY rule, stay those of DTSTART.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Counter {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

/// A date-time as a number that orders as the date-time does.
#[inline(always)]
fn key(year: i32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> i64 {
    ((((i64::from(year) * 13 + i64::from(month)) * 32 + i64::from(day)) * 24 + i64::from(hour))
        * 60
        + i64::from(minute))
        * 60
        + i64::from(second)
}

impl Counter {
    pub fn new(dt: civil::DateTime) -> Self {
        Self {
            year: i32::from(dt.year()),
            month: dt.month() as u32,
            day: dt.day() as u32,
            hour: dt.hour() as u32,
            minute: dt.minute() as u32,
            second: dt.second() as u32,
        }
    }

    /// The number of `dt`, to compare with [`Counter::period_key`].
    pub fn key_of(dt: civil::DateTime) -> i64 {
        let dt = Self::new(dt);
        key(dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second)
    }

    /// The fields of the first local time of the period.
    fn period_fields(&self, freq: ICalendarFrequency) -> (i32, u32, u32, u32, u32, u32) {
        let Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
        } = *self;
        match freq {
            ICalendarFrequency::Yearly => (year, 1, 1, 0, 0, 0),
            ICalendarFrequency::Monthly => (year, month, 1, 0, 0, 0),
            ICalendarFrequency::Weekly | ICalendarFrequency::Daily => (year, month, day, 0, 0, 0),
            ICalendarFrequency::Hourly => (year, month, day, hour, 0, 0),
            ICalendarFrequency::Minutely => (year, month, day, hour, minute, 0),
            ICalendarFrequency::Secondly => (year, month, day, hour, minute, second),
        }
    }

    /// The number of the first local time of the period, which no instance
    /// of this or a later period is before.
    #[inline]
    pub fn period_key(&self, freq: ICalendarFrequency) -> i64 {
        let (year, month, day, hour, minute, second) = self.period_fields(freq);
        key(year, month, day, hour, minute, second)
    }

    /// The first local time of the period.
    pub fn period_start(&self, freq: ICalendarFrequency) -> Option<civil::DateTime> {
        let (year, month, day, hour, minute, second) = self.period_fields(freq);
        civil::DateTime::new(
            i16::try_from(year).ok()?,
            month as i8,
            day as i8,
            hour as i8,
            minute as i8,
            second as i8,
            0,
        )
        .ok()
    }

    /// Moves to the next period: INTERVAL periods on. For a rule finer than
    /// DAILY, that is the next one at a time BYHOUR, BYMINUTE and BYSECOND
    /// allow, and after the current day if `skip_day` is set (as when the
    /// day has no instances).
    ///
    /// Returns `false` if there is none: the next period is past the last
    /// supported year, or no time the INTERVAL reaches is ever allowed (as
    /// for `FREQ=HOURLY;INTERVAL=2;BYHOUR=10` from an odd hour).
    pub fn step(&mut self, rule: &Rule, skip_day: bool) -> bool {
        let interval = u32::from(rule.interval);
        match rule.freq {
            ICalendarFrequency::Yearly => {
                self.year += i32::from(rule.interval);
                YEAR_RANGE.contains(&self.year)
            }
            ICalendarFrequency::Monthly => {
                let months = self.month - 1 + interval;
                self.year += (months / 12) as i32;
                self.month = months % 12 + 1;
                YEAR_RANGE.contains(&self.year)
            }
            ICalendarFrequency::Weekly => {
                let weekday = weekday_from_monday(self.year, self.month, self.day);
                let into_week = (weekday + 7 - u32::from(rule.week_start)) % 7;
                self.add_days(interval * 7 - into_week)
            }
            ICalendarFrequency::Daily => self.add_days(interval),
            ICalendarFrequency::Hourly => self.step_time(rule, interval * 3600, skip_day),
            ICalendarFrequency::Minutely => self.step_time(rule, interval * 60, skip_day),
            ICalendarFrequency::Secondly => self.step_time(rule, interval, skip_day),
        }
    }

    fn add_days(&mut self, days: u32) -> bool {
        self.day += days;
        // Every month has 28 days.
        self.day <= 28
            || self
                .set_date(days_since_unix_epoch(self.year, self.month, 1) + i64::from(self.day) - 1)
    }

    fn set_date(&mut self, days_since_unix_epoch: i64) -> bool {
        match date_from_ordinal(days_since_unix_epoch) {
            Some(date) => {
                self.year = i32::from(date.year());
                self.month = date.month() as u32;
                self.day = date.day() as u32;
                true
            }
            None => false,
        }
    }

    fn seconds_of_day(&self) -> u64 {
        u64::from(self.hour * 3600 + self.minute * 60 + self.second)
    }

    fn set_seconds_of_day(&mut self, seconds: u64) {
        self.hour = (seconds / 3600) as u32;
        self.minute = (seconds % 3600 / 60) as u32;
        self.second = (seconds % 60) as u32;
    }

    /// Whether BYHOUR, BYMINUTE and BYSECOND allow the time of day
    /// `seconds`, as far as the frequency steps through them: the parts
    /// finer than the frequency expand each period instead.
    fn allows_time(rule: &Rule, seconds: u64) -> (bool, bool, bool) {
        let seconds = seconds as u32;
        (
            rule.allows_hour(seconds / 3600),
            rule.freq < ICalendarFrequency::Minutely || rule.allows_minute(seconds % 3600 / 60),
            rule.freq < ICalendarFrequency::Secondly || rule.allows_second(seconds % 60),
        )
    }

    /// [`Counter::step`] for a rule finer than DAILY, whose INTERVAL is
    /// `step` seconds.
    ///
    /// The times of the rule are DTSTART plus a multiple of `step`: only
    /// those are tested, so that a time is found again after any number of
    /// days if the multiples reach it.
    fn step_time(&mut self, rule: &Rule, step: u32, skip_day: bool) -> bool {
        let step = u64::from(step);
        let mut time = self.seconds_of_day();
        if skip_day {
            // The last time of the day.
            time += (SECONDS_IN_A_DAY - 1 - time) / step * step;
        }
        // The times of day repeat after this long.
        let cycle = step / gcd(step, SECONDS_IN_A_DAY) * SECONDS_IN_A_DAY;
        let mut searched = 0;
        let mut advance = step;
        loop {
            time += advance;
            let of_day = time % SECONDS_IN_A_DAY;
            // If the hour (or the minute) is not allowed, none of its times
            // are: the next one to test is the first of the next hour.
            let rest = match Self::allows_time(rule, of_day) {
                (true, true, true) => break,
                (false, _, _) => 3600 - of_day % 3600,
                (true, false, _) => 60 - of_day % 60,
                (true, true, false) => 1,
            };
            advance = rest.div_ceil(step) * step;
            searched += advance;
            if searched >= cycle {
                return false;
            }
        }
        self.set_seconds_of_day(time % SECONDS_IN_A_DAY);
        match u32::try_from(time / SECONDS_IN_A_DAY) {
            Ok(0) => true,
            Ok(days) => self.add_days(days),
            Err(_) => false,
        }
    }

    /// Moves to the last period that starts at or before the local time
    /// `target`, if that is after the current one. The periods between are
    /// skipped, which their instances allow only for a rule without COUNT.
    ///
    /// The period of a rule finer than DAILY may then be at a time BYHOUR,
    /// BYMINUTE or BYSECOND do not allow, as the first one may.
    ///
    /// Returns whether the period changed.
    pub fn seek(&mut self, rule: &Rule, target: civil::DateTime) -> bool {
        let interval = i64::from(rule.interval);
        if interval == 0 {
            return false;
        }
        let target = Self::new(target);
        let target_day = days_since_unix_epoch(target.year, target.month, target.day);
        match rule.freq {
            ICalendarFrequency::Yearly => {
                let periods = (i64::from(target.year) - i64::from(self.year)).div_euclid(interval);
                if periods <= 0 {
                    return false;
                }
                self.year += (periods * interval) as i32;
                true
            }
            ICalendarFrequency::Monthly => {
                let month = i64::from(self.year) * 12 + i64::from(self.month) - 1;
                let target_month = i64::from(target.year) * 12 + i64::from(target.month) - 1;
                let periods = (target_month - month).div_euclid(interval);
                if periods <= 0 {
                    return false;
                }
                let month = month + periods * interval;
                self.year = month.div_euclid(12) as i32;
                self.month = month.rem_euclid(12) as u32 + 1;
                true
            }
            ICalendarFrequency::Weekly => {
                let day = days_since_unix_epoch(self.year, self.month, self.day);
                let weekday = weekday_from_monday(self.year, self.month, self.day);
                let week = day - i64::from((weekday + 7 - u32::from(rule.week_start)) % 7);
                let periods = (target_day - week).div_euclid(interval * 7);
                periods > 0 && self.set_date(week + periods * interval * 7)
            }
            ICalendarFrequency::Daily => {
                let day = days_since_unix_epoch(self.year, self.month, self.day);
                let periods = (target_day - day).div_euclid(interval);
                periods > 0 && self.set_date(day + periods * interval)
            }
            ICalendarFrequency::Hourly
            | ICalendarFrequency::Minutely
            | ICalendarFrequency::Secondly => {
                let step = interval
                    * match rule.freq {
                        ICalendarFrequency::Hourly => 3600,
                        ICalendarFrequency::Minutely => 60,
                        _ => 1,
                    };
                let day = SECONDS_IN_A_DAY as i64;
                let time = days_since_unix_epoch(self.year, self.month, self.day) * day
                    + self.seconds_of_day() as i64;
                let target_time = target_day * day + target.seconds_of_day() as i64;
                let periods = (target_time - time).div_euclid(step);
                if periods <= 0 {
                    return false;
                }
                let time = time + periods * step;
                if !self.set_date(time.div_euclid(day)) {
                    return false;
                }
                self.set_seconds_of_day(time.rem_euclid(day) as u64);
                true
            }
        }
    }
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}
