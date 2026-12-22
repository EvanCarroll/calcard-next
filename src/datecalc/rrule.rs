/*
 * SPDX-FileCopyrightText: 2021 Fredrik Meringdal, Ralph Bisschops <https://github.com/fmeringdal/rust-rrule>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use super::{DayBits, validate::validate_rrule};
use crate::{
    common::timezone::Tz,
    error::{RRuleError, ValidationError},
    icalendar::{ICalendarFrequency, ICalendarMonth, ICalendarRecurrenceRule},
};
use jiff::{
    Timestamp,
    civil::{self, Weekday},
};

/// The UNTIL of a rule as it is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Until {
    /// A local date-time, or a date.
    Local(civil::DateTime),
    /// A date-time in UTC, or with an offset.
    Instant(Timestamp),
}

/// The parts of an RRULE, as they are written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RRule {
    pub(crate) freq: ICalendarFrequency,
    pub(crate) interval: u16,
    pub(crate) count: Option<u32>,
    pub(crate) until: Option<Until>,
    pub(crate) week_start: Weekday,
    pub(crate) by_set_pos: Vec<i32>,
    pub(crate) by_month: Vec<ICalendarMonth>,
    pub(crate) by_month_day: Vec<i8>,
    pub(crate) by_year_day: Vec<i16>,
    pub(crate) by_week_no: Vec<i8>,
    pub(crate) by_weekday: Vec<NWeekday>,
    pub(crate) by_hour: Vec<u8>,
    pub(crate) by_minute: Vec<u8>,
    pub(crate) by_second: Vec<u8>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum NWeekday {
    Every(Weekday),
    Nth(i16, Weekday),
}

impl NWeekday {
    pub(crate) fn new(number: Option<i16>, weekday: Weekday) -> Self {
        match number {
            Some(number) => Self::Nth(number, weekday),
            None => Self::Every(weekday),
        }
    }
}

impl RRule {
    /// The parts of an iCalendar rule. `None` if its UNTIL is not a date or
    /// date-time.
    pub(crate) fn from_ical(ical: &ICalendarRecurrenceRule) -> Option<Self> {
        let until = match &ical.until {
            Some(until) => {
                let until = until.to_date_time()?;
                Some(if until.offset.is_some() {
                    Until::Instant(until.to_date_time_with_tz(Tz::UTC)?.timestamp())
                } else {
                    // Out of the range of instants.
                    Tz::Floating.from_local_datetime(until.date_time)?;
                    Until::Local(until.date_time)
                })
            }
            None => None,
        };
        Some(RRule {
            freq: ical.freq,
            interval: ical.interval.unwrap_or(1),
            count: ical.count,
            until,
            week_start: ical.wkst.map(Into::into).unwrap_or(Weekday::Monday),
            by_set_pos: ical.bysetpos.clone(),
            by_month: ical.bymonth.clone(),
            by_month_day: ical.bymonthday.clone(),
            by_year_day: ical.byyearday.clone(),
            by_week_no: ical.byweekno.clone(),
            by_weekday: ical
                .byday
                .iter()
                .map(|wday| NWeekday::new(wday.ordwk, wday.weekday.into()))
                .collect(),
            by_hour: ical.byhour.clone(),
            by_minute: ical.byminute.clone(),
            by_second: ical.bysecond.clone(),
        })
    }

    /// Fills in the parts that DTSTART implies: "Information, not contained
    /// in the rule, necessary to determine the various recurrence instance
    /// start time and dates are derived from the Start Time ("DTSTART")
    /// component attribute" (RFC 5545, Section 3.3.10).
    fn with_defaults_from(mut self, dt_start: civil::DateTime) -> Self {
        if self.by_week_no.is_empty()
            && self.by_year_day.is_empty()
            && self.by_month_day.is_empty()
            && self.by_weekday.is_empty()
        {
            match self.freq {
                ICalendarFrequency::Yearly => {
                    if self.by_month.is_empty() {
                        self.by_month = vec![ICalendarMonth::new(dt_start.month() as u8, false)];
                    }
                    self.by_month_day = vec![dt_start.day()];
                }
                ICalendarFrequency::Monthly => {
                    self.by_month_day = vec![dt_start.day()];
                }
                ICalendarFrequency::Weekly => {
                    self.by_weekday = vec![NWeekday::Every(dt_start.weekday())];
                }
                _ => (),
            };
        }

        if self.by_hour.is_empty() && self.freq < ICalendarFrequency::Hourly {
            self.by_hour = vec![dt_start.hour() as u8];
        }
        if self.by_minute.is_empty() && self.freq < ICalendarFrequency::Minutely {
            self.by_minute = vec![dt_start.minute() as u8];
        }
        if self.by_second.is_empty() && self.freq < ICalendarFrequency::Secondly {
            self.by_second = vec![dt_start.second() as u8];
        }

        // The times of a period and BYSETPOS are in order, without
        // duplicates.
        for times in [&mut self.by_hour, &mut self.by_minute, &mut self.by_second] {
            times.sort_unstable();
            times.dedup();
        }
        self.by_set_pos.sort_unstable();
        self.by_set_pos.dedup();

        self
    }

    /// Validates the rule for a series that starts at the local `dt_start`,
    /// and puts it in the form the iteration uses. `until` is the rule's
    /// UNTIL as a local date-time of the series.
    pub(crate) fn compile(
        self,
        dt_start: civil::DateTime,
        until: Option<civil::DateTime>,
    ) -> Result<Rule, RRuleError> {
        let rrule = self.with_defaults_from(dt_start);

        validate_rrule(&rrule, dt_start, until)?;

        // Check if it is possible to generate a timeset
        let no_times = match rrule.freq {
            ICalendarFrequency::Hourly => rrule.by_minute.is_empty() && rrule.by_second.is_empty(),
            ICalendarFrequency::Minutely => rrule.by_second.is_empty(),
            ICalendarFrequency::Secondly => false,
            _ => {
                rrule.by_hour.is_empty() && rrule.by_minute.is_empty() && rrule.by_second.is_empty()
            }
        };
        if no_times {
            return Err(ValidationError::UnableToGenerateTimeset.into());
        }

        Ok(Rule::new(rrule, until))
    }
}

/// A validated rule, in the form the iteration uses: each BYxxx part that
/// only filters is a bit mask.
#[derive(Debug, Clone)]
pub(crate) struct Rule {
    pub(crate) freq: ICalendarFrequency,
    pub(crate) interval: u16,
    pub(crate) count: Option<u32>,
    /// The last local date-time an instance may have.
    pub(crate) until: Option<civil::DateTime>,
    /// WKST, counting from Monday as 0.
    pub(crate) week_start: u8,
    pub(crate) by_set_pos: Vec<i32>,
    /// Whether BYMONTH is set, and its months as bits 1 to 12. A leap month
    /// (RFC 7529) has no bit: the Gregorian calendar has none.
    has_month: bool,
    months: u16,
    /// The month numbers of BYMONTH.
    pub(crate) month_numbers: Vec<u8>,
    pub(crate) week_nos: Vec<i8>,
    /// The BYDAY weekdays without an ordinal, as bits 0 (Monday) to 6.
    weekdays: u8,
    /// The BYDAY weekdays with an ordinal, which is the first of the pair.
    pub(crate) nth_weekdays: Vec<(i16, u8)>,
    /// Whether BYMONTHDAY is set, its days as bits 1 to 31, and its days
    /// counted from the end of the month (-1 is bit 1).
    has_month_day: bool,
    month_days: u32,
    neg_month_days: u32,
    /// Whether BYYEARDAY is set, its days as bits 1 to 366, and its days
    /// counted from the end of the year (-1 is bit 1).
    has_year_day: bool,
    year_days: DayBits,
    neg_year_days: DayBits,
    /// BYHOUR, BYMINUTE and BYSECOND as bits; 0 if the part is not set.
    pub(crate) hours: u32,
    pub(crate) minutes: u64,
    pub(crate) seconds: u64,
    /// BYHOUR, BYMINUTE and BYSECOND in order, with the time of DTSTART for
    /// a part that is not set and is finer than the frequency.
    pub(crate) by_hour: Vec<u8>,
    pub(crate) by_minute: Vec<u8>,
    pub(crate) by_second: Vec<u8>,
}

impl Rule {
    fn new(rrule: RRule, until: Option<civil::DateTime>) -> Self {
        let mut rule = Rule {
            freq: rrule.freq,
            interval: rrule.interval,
            count: rrule.count,
            until,
            week_start: rrule.week_start.to_monday_zero_offset() as u8,
            by_set_pos: rrule.by_set_pos,
            has_month: !rrule.by_month.is_empty(),
            months: 0,
            month_numbers: rrule.by_month.iter().map(ICalendarMonth::month).collect(),
            week_nos: rrule.by_week_no,
            weekdays: 0,
            nth_weekdays: Vec::new(),
            has_month_day: !rrule.by_month_day.is_empty(),
            month_days: 0,
            neg_month_days: 0,
            has_year_day: !rrule.by_year_day.is_empty(),
            year_days: DayBits::default(),
            neg_year_days: DayBits::default(),
            hours: 0,
            minutes: 0,
            seconds: 0,
            by_hour: rrule.by_hour,
            by_minute: rrule.by_minute,
            by_second: rrule.by_second,
        };
        for month in rrule.by_month.iter().filter(|month| !month.is_leap()) {
            rule.months |= 1u16.checked_shl(month.month().into()).unwrap_or(0);
        }
        for weekday in &rrule.by_weekday {
            match weekday {
                NWeekday::Every(weekday) => {
                    rule.weekdays |= 1 << weekday.to_monday_zero_offset();
                }
                NWeekday::Nth(number, weekday) => {
                    let nth = (*number, weekday.to_monday_zero_offset() as u8);
                    if !rule.nth_weekdays.contains(&nth) {
                        rule.nth_weekdays.push(nth);
                    }
                }
            }
        }
        for day in &rrule.by_month_day {
            let bit = 1u32.checked_shl(day.unsigned_abs().into()).unwrap_or(0);
            if *day > 0 {
                rule.month_days |= bit;
            } else {
                rule.neg_month_days |= bit;
            }
        }
        for day in &rrule.by_year_day {
            if *day > 0 {
                rule.year_days.set(usize::from(day.unsigned_abs()));
            } else {
                rule.neg_year_days.set(usize::from(day.unsigned_abs()));
            }
        }
        for hour in &rule.by_hour {
            rule.hours |= 1u32.checked_shl((*hour).into()).unwrap_or(0);
        }
        for minute in &rule.by_minute {
            rule.minutes |= 1u64.checked_shl((*minute).into()).unwrap_or(0);
        }
        for second in &rule.by_second {
            rule.seconds |= 1u64.checked_shl((*second).into()).unwrap_or(0);
        }
        rule
    }

    /// Whether BYDAY has a weekday with an ordinal that selects days: only
    /// in a MONTHLY or YEARLY rule.
    pub(crate) fn has_nth_weekdays(&self) -> bool {
        !self.nth_weekdays.is_empty()
            && matches!(
                self.freq,
                ICalendarFrequency::Yearly | ICalendarFrequency::Monthly
            )
    }

    #[inline(always)]
    pub(crate) fn allows_hour(&self, hour: u32) -> bool {
        self.hours == 0 || self.hours & (1 << hour) != 0
    }

    #[inline(always)]
    pub(crate) fn allows_minute(&self, minute: u32) -> bool {
        self.minutes == 0 || self.minutes & (1 << minute) != 0
    }

    #[inline(always)]
    pub(crate) fn allows_second(&self, second: u32) -> bool {
        self.seconds == 0 || self.seconds & (1 << second) != 0
    }

    /// Whether BYMONTH, BYWEEKNO, BYDAY, BYMONTHDAY and BYYEARDAY allow the
    /// zero-based day `day` of the year `year`. `nth_weekdays` are the days
    /// the BYDAY weekdays with an ordinal select, if any do.
    #[inline]
    pub(crate) fn allows_day(
        &self,
        year: &super::yearinfo::YearInfo,
        nth_weekdays: Option<&DayBits>,
        day: usize,
    ) -> bool {
        if self.has_month
            && year
                .month_mask
                .get(day)
                .is_none_or(|month| self.months & (1 << month) == 0)
        {
            return false;
        }
        if let Some(week_no_mask) = &year.week_no_mask
            && !week_no_mask.contains(day)
        {
            return false;
        }
        if self.weekdays != 0
            && year
                .weekday_mask
                .get(day)
                .is_none_or(|weekday| self.weekdays & (1 << weekday) == 0)
        {
            return false;
        }
        if nth_weekdays.is_some_and(|days| !days.contains(day)) {
            return false;
        }
        if self.has_month_day {
            let month_day = year.month_day_mask.get(day).copied().unwrap_or(0);
            let neg_month_day = year.neg_month_day_mask.get(day).copied().unwrap_or(0);
            if self.month_days & (1 << month_day.unsigned_abs()) == 0
                && self.neg_month_days & (1 << neg_month_day.unsigned_abs()) == 0
            {
                return false;
            }
        }
        if self.has_year_day {
            let year_len = usize::from(year.year_len);
            // A day after the end of the year is in a week that started in
            // the year.
            let (from_start, from_end) = if day < year_len {
                (day + 1, year_len - day)
            } else {
                (
                    day + 1 - year_len,
                    usize::from(year.next_year_len) + year_len - day,
                )
            };
            if !self.year_days.contains(from_start) && !self.neg_year_days.contains(from_end) {
                return false;
            }
        }
        true
    }
}
