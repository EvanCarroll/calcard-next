/*
 * SPDX-FileCopyrightText: 2021 Fredrik Meringdal, Ralph Bisschops <https://github.com/fmeringdal/rust-rrule>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use super::{
    MAX_ITER_LOOP,
    counter::Counter,
    monthinfo::NthWeekdays,
    pos_list::build_pos_list,
    rrule::Rule,
    utils::{date_from_ordinal, ordinal0},
    yearinfo::YearInfo,
};
use crate::icalendar::ICalendarFrequency;
use jiff::civil;
use std::collections::VecDeque;

/// The local date-times of a rule, in order.
#[derive(Debug, Clone)]
pub(crate) struct RRuleIter {
    rule: Rule,
    /// DTSTART: no instance is before it.
    start: civil::DateTime,
    /// The period that is searched next.
    counter: Counter,
    year: YearInfo,
    /// The days the BYDAY weekdays with an ordinal select, if any do.
    nth_weekdays: Option<NthWeekdays>,
    /// The times of day of the period's instances.
    timeset: Vec<civil::Time>,
    /// The days of the period, for BYSETPOS.
    dayset: Vec<u16>,
    /// The instances BYSETPOS selects from the period.
    pos_list: Vec<civil::DateTime>,
    /// The instances found and not yet returned.
    buffer: VecDeque<civil::DateTime>,
    finished: bool,
    /// The instances COUNT still allows.
    count: Option<u32>,
    /// The number (see [`Counter::key_of`]) of UNTIL.
    until_key: i64,
    /// The number of the last local time that is of interest: UNTIL, or the
    /// earlier end set by [`RRuleIter::set_end`].
    end_key: i64,
    /// Set if the iteration ended because the search for the next instance
    /// went through [`MAX_ITER_LOOP`] periods without one: the local time up
    /// to which there is none. Not set if that is past UNTIL or the end, as
    /// the series is then complete as far as it is of interest.
    abandoned_at: Option<civil::DateTime>,
}

impl RRuleIter {
    pub(crate) fn new(rule: Rule, start: civil::DateTime) -> Self {
        let counter = Counter::new(start);
        let year = YearInfo::new(counter.year, &rule);
        let until_key = rule.until.map_or(i64::MAX, Counter::key_of);
        let mut iter = Self {
            start,
            counter,
            nth_weekdays: None,
            year,
            timeset: Vec::new(),
            dayset: Vec::new(),
            pos_list: Vec::new(),
            buffer: VecDeque::new(),
            finished: false,
            count: rule.count,
            until_key,
            end_key: until_key,
            abandoned_at: None,
            rule,
        };
        iter.enter_period();
        if iter.rule.freq < ICalendarFrequency::Hourly {
            // The same times every day.
            let Rule {
                by_hour,
                by_minute,
                by_second,
                ..
            } = &iter.rule;
            for hour in by_hour {
                for minute in by_minute {
                    for second in by_second {
                        iter.timeset.extend(time(*hour, *minute, *second));
                    }
                }
            }
        }
        iter
    }

    /// The local time up to which the rule has no instance, if the search
    /// for the next one was abandoned. See the field.
    pub(crate) fn abandoned_at(&self) -> Option<civil::DateTime> {
        self.abandoned_at
    }

    /// Tells the iteration that instances after the local time `end` are not
    /// of interest, so that it does not search for them.
    pub(crate) fn set_end(&mut self, end: civil::DateTime) {
        self.end_key = self.until_key.min(Counter::key_of(end));
    }

    /// Tells the iteration that instances before the local time `target` are
    /// not of interest. It then skips the periods before the one `target` is
    /// in, if it can: the instances of a period do not depend on earlier
    /// periods (BYSETPOS selects within one period), but COUNT counts them.
    pub(crate) fn seek(&mut self, target: civil::DateTime) {
        if self.finished
            || self.count.is_some()
            || Counter::key_of(target) < self.counter.period_key(self.rule.freq)
        {
            return;
        }
        if self.counter.seek(&self.rule, target) {
            // The instances found are of periods before the one that was
            // current, and so before `target`.
            self.buffer.clear();
            self.enter_period();
        }
    }

    /// Updates what depends on the period, after it changed.
    fn enter_period(&mut self) {
        let Counter {
            year,
            month,
            hour,
            minute,
            second,
            ..
        } = self.counter;
        if self.year.year != year {
            self.year = YearInfo::new(year, &self.rule);
        }
        if self.rule.has_nth_weekdays()
            && !matches!(
                &self.nth_weekdays,
                Some(days) if days.year == year && u32::from(days.month) == month
            )
        {
            self.nth_weekdays = NthWeekdays::new(&self.year, month as u8, &self.rule);
        }

        // The times of the period, if BYHOUR, BYMINUTE and BYSECOND allow
        // it: the first period, and one that was skipped to, may be at
        // another time.
        let rule = &self.rule;
        match rule.freq {
            ICalendarFrequency::Hourly => {
                self.timeset.clear();
                if rule.allows_hour(hour) {
                    for minute in &rule.by_minute {
                        for second in &rule.by_second {
                            self.timeset.extend(time(hour as u8, *minute, *second));
                        }
                    }
                }
            }
            ICalendarFrequency::Minutely => {
                self.timeset.clear();
                if rule.allows_hour(hour) && rule.allows_minute(minute) {
                    for second in &rule.by_second {
                        self.timeset.extend(time(hour as u8, minute as u8, *second));
                    }
                }
            }
            ICalendarFrequency::Secondly => {
                self.timeset.clear();
                if rule.allows_hour(hour)
                    && rule.allows_minute(minute)
                    && rule.allows_second(second)
                {
                    self.timeset
                        .extend(time(hour as u8, minute as u8, second as u8));
                }
            }
            _ => {}
        }
    }

    /// The days of the year the period covers, before BYxxx parts filter
    /// them: from the first, up to and not including the second.
    fn period_days(&self) -> (usize, usize) {
        let Counter {
            year, month, day, ..
        } = self.counter;
        match self.rule.freq {
            ICalendarFrequency::Yearly => (0, usize::from(self.year.year_len)),
            ICalendarFrequency::Monthly => {
                let month = month as usize;
                match (
                    self.year.month_range.get(month.wrapping_sub(1)),
                    self.year.month_range.get(month),
                ) {
                    (Some(first), Some(end)) => (usize::from(*first), usize::from(*end)),
                    _ => (0, 0),
                }
            }
            ICalendarFrequency::Weekly => {
                // Up to the next first day of the week, which may be in the
                // next year.
                let first = ordinal0(year, month, day) as usize;
                let week_start = u32::from(self.rule.week_start);
                let mut end = first + 1;
                while end < first + 7 && self.year.weekday_mask.get(end) != Some(&week_start) {
                    end += 1;
                }
                (first, end)
            }
            _ => {
                let first = ordinal0(year, month, day) as usize;
                (first, first + 1)
            }
        }
    }

    /// Searches periods until one has instances, which are added to the
    /// buffer. Returns `true` if there are no further instances.
    fn generate(&mut self) -> bool {
        if self.finished || self.count == Some(0) || self.rule.interval == 0 {
            return true;
        }

        let mut loop_counter: u32 = 0;
        while self.buffer.is_empty() {
            let period_key = self.counter.period_key(self.rule.freq);
            if period_key > self.end_key {
                // Every instance from here on is past the end.
                return true;
            }
            // Prevent infinite loops
            loop_counter += 1;
            if loop_counter >= MAX_ITER_LOOP {
                // The iteration keeps to valid dates; if not, claim nothing
                // beyond the start.
                self.abandoned_at = Some(
                    self.counter
                        .period_start(self.rule.freq)
                        .unwrap_or(self.start),
                );
                return true;
            }

            let (first, end) = self.period_days();
            let nth_weekdays = self.nth_weekdays.as_ref().map(|days| &days.days);
            let mut found = Found {
                buffer: &mut self.buffer,
                count: &mut self.count,
                start: self.start,
                until: self.rule.until,
            };
            let mut has_days = false;
            if self.rule.by_set_pos.is_empty() {
                for day in first..end {
                    if !self.rule.allows_day(&self.year, nth_weekdays, day) {
                        continue;
                    }
                    has_days = true;
                    let Some(date) = date_from_ordinal(self.year.year_ordinal + day as i64) else {
                        continue;
                    };
                    for time in &self.timeset {
                        if found.add(date.to_datetime(*time)) {
                            return true;
                        }
                    }
                }
            } else {
                self.dayset.clear();
                self.dayset.extend(
                    (first..end)
                        .filter(|day| self.rule.allows_day(&self.year, nth_weekdays, *day))
                        .map(|day| day as u16),
                );
                has_days = !self.dayset.is_empty();
                build_pos_list(
                    &self.rule.by_set_pos,
                    &self.dayset,
                    &self.timeset,
                    self.year.year_ordinal,
                    &mut self.pos_list,
                );
                for date_time in &self.pos_list {
                    if found.add(*date_time) {
                        return true;
                    }
                }
            }

            // A rule finer than DAILY has nothing else on a day without
            // instances.
            if !self.counter.step(&self.rule, !has_days) {
                return true;
            }
            self.enter_period();
        }

        // Indicate that there might be more items on the next iteration.
        false
    }
}

/// Where the instances of a period go.
struct Found<'a> {
    buffer: &'a mut VecDeque<civil::DateTime>,
    count: &'a mut Option<u32>,
    start: civil::DateTime,
    until: Option<civil::DateTime>,
}

impl Found<'_> {
    /// Adds an instance, unless it is before DTSTART. Returns `true` if the
    /// rule has no further instances: this one is past UNTIL (and so are the
    /// ones after it), or is the last one of COUNT.
    fn add(&mut self, date_time: civil::DateTime) -> bool {
        if self.until.is_some_and(|until| date_time > until) {
            return true;
        }
        if date_time >= self.start {
            self.buffer.push_back(date_time);
            if let Some(count) = self.count {
                *count -= 1;
                if *count == 0 {
                    return true;
                }
            }
        }
        false
    }
}

impl Iterator for RRuleIter {
    type Item = civil::DateTime;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(date_time) = self.buffer.pop_front() {
            return Some(date_time);
        }
        if self.finished {
            return None;
        }
        self.finished = self.generate();
        if self.buffer.is_empty() {
            self.finished = true;
        }
        self.buffer.pop_front()
    }
}

#[inline(always)]
fn time(hour: u8, minute: u8, second: u8) -> Option<civil::Time> {
    civil::Time::new(
        i8::try_from(hour).ok()?,
        i8::try_from(minute).ok()?,
        i8::try_from(second).ok()?,
        0,
    )
    .ok()
}
