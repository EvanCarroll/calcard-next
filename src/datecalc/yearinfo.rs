/*
 * SPDX-FileCopyrightText: 2021 Fredrik Meringdal, Ralph Bisschops <https://github.com/fmeringdal/rust-rrule>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use super::{
    DayBits,
    masks::MASKS,
    rrule::Rule,
    utils::{days_since_unix_epoch, get_year_len, weekday_from_monday},
};

/// What the rule needs to know about one year.
#[derive(Debug, Clone)]
pub(crate) struct YearInfo {
    /// The year
    pub year: i32,
    /// Number of days in the current year (365 or 366)
    pub year_len: u16,
    /// Number of days in the next year (365 or 366)
    pub next_year_len: u16,
    /// Number of days since Unix epoch
    pub year_ordinal: i64,
    pub month_mask: &'static [u8],
    pub month_day_mask: &'static [i8],
    pub neg_month_day_mask: &'static [i8],
    pub month_range: &'static [u16],
    pub weekday_mask: &'static [u32],
    /// The days in a week BYWEEKNO selects, for a rule with BYWEEKNO.
    pub week_no_mask: Option<DayBits>,
}

impl YearInfo {
    pub fn new(year: i32, rule: &Rule) -> Self {
        let year_len = get_year_len(year);
        let next_year_len = get_year_len(year + 1);
        let year_ordinal = days_since_unix_epoch(year, 1, 1);
        let year_start_weekday = weekday_from_monday(year, 1, 1) as u16;
        let weekday_mask = &MASKS.weekday[usize::from(year_start_weekday)..];

        let mut result = if year_len == 365 {
            Self {
                year,
                year_len,
                next_year_len,
                year_ordinal,
                month_mask: &MASKS.month_365,
                month_day_mask: &MASKS.month_day_365,
                neg_month_day_mask: &MASKS.neg_month_day_365,
                month_range: &MASKS.month_365_range,
                weekday_mask,
                week_no_mask: None,
            }
        } else {
            Self {
                year,
                year_len,
                next_year_len,
                year_ordinal,
                month_mask: &MASKS.month_366,
                month_day_mask: &MASKS.month_day_366,
                neg_month_day_mask: &MASKS.neg_month_day_366,
                month_range: &MASKS.month_366_range,
                weekday_mask,
                week_no_mask: None,
            }
        };

        if rule.week_nos.is_empty() {
            return result;
        }

        let mut week_no_mask = DayBits::default();
        let week_start = u32::from(rule.week_start);
        // Marks the week that starts on day `first` of the year.
        let mut mark_week = |first: u16| {
            for day in usize::from(first)..usize::from(first) + 7 {
                week_no_mask.set(day);
                if weekday_mask.get(day + 1) == Some(&week_start) {
                    break;
                }
            }
        };

        let rrule_week_start = u16::from(rule.week_start);
        let mut no1_week_start = (7 - year_start_weekday + rrule_week_start) % 7;
        let first_week_start = no1_week_start;
        let year_len_ext = if no1_week_start >= 4 {
            no1_week_start = 0;
            // Number of days in the year, plus the days we got
            // from last year.
            year_len + (7 + year_start_weekday - rrule_week_start) % 7
        } else {
            // Number of days in the year, minus the days we
            // left in last year.
            year_len - no1_week_start
        };

        let div = year_len_ext / 7;
        let year_mod = year_len_ext % 7;
        let num_weeks = div + (year_mod / 4);

        for &(mut n) in &rule.week_nos {
            let num_weeks = num_weeks as i8;
            if n < 0 {
                n += num_weeks + 1;
            }
            if !(n > 0 && n <= num_weeks) {
                continue;
            }

            let i = if n > 1 {
                let n = n as u16;
                let mut i = no1_week_start + ((n - 1) * 7);
                if no1_week_start != first_week_start {
                    i -= 7 - first_week_start;
                }
                i
            } else {
                no1_week_start
            };

            mark_week(i);
        }

        if rule.week_nos.contains(&1) {
            // Check week number 1 of next years as well
            let mut i = no1_week_start + num_weeks * 7;
            if no1_week_start != first_week_start {
                i -= 7 - first_week_start;
            }
            if i < year_len {
                // If week starts in next year, we
                // don't care about it.
                mark_week(i);
            }
        }

        if no1_week_start > 0 {
            // Check last week number of last year as
            // well. If no1_week_start is 0, either the year
            // started on week start, or week number 1
            // got days from last year, so there are no
            // days from last year's last week number in
            // this year.
            let l_num_weeks = if rule.week_nos.contains(&-1) {
                -1
            } else {
                let l_year_weekday = weekday_from_monday(year - 1, 1, 1) as u16;
                let ln_no1_week_start = (7 - l_year_weekday + rrule_week_start) % 7;

                let l_year_len = get_year_len(year - 1);
                let week_start = if ln_no1_week_start >= 4 {
                    l_year_len + (7 + l_year_weekday - rrule_week_start) % 7
                } else {
                    year_len - no1_week_start
                };

                (52 + (week_start % 7) / 4) as i8
            };

            if rule.week_nos.contains(&l_num_weeks) {
                for day in 0..usize::from(no1_week_start) {
                    week_no_mask.set(day);
                }
            }
        }

        result.week_no_mask = Some(week_no_mask);

        result
    }
}
