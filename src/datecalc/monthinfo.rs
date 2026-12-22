/*
 * SPDX-FileCopyrightText: 2021 Fredrik Meringdal, Ralph Bisschops <https://github.com/fmeringdal/rust-rrule>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use super::{DayBits, rrule::Rule, yearinfo::YearInfo};
use crate::icalendar::ICalendarFrequency;

/// The days a BYDAY with an ordinal (such as `2TU` or `-1FR`) selects, for
/// the period they were computed for.
#[derive(Debug, Clone)]
pub(crate) struct NthWeekdays {
    pub year: i32,
    pub month: u8,
    pub days: DayBits,
}

impl NthWeekdays {
    /// The days for the month (of a MONTHLY rule) or the year (of a YEARLY
    /// rule, within its BYMONTH months). `None` for another frequency, in
    /// which the ordinal selects nothing.
    pub fn new(year_info: &YearInfo, month: u8, rule: &Rule) -> Option<Self> {
        let mut days = DayBits::default();
        let month_days = |month: u8| {
            let month = usize::from(month);
            Some((
                u32::from(*year_info.month_range.get(month.checked_sub(1)?)?),
                u32::from(*year_info.month_range.get(month)?).checked_sub(1)?,
            ))
        };
        match rule.freq {
            ICalendarFrequency::Yearly if rule.month_numbers.is_empty() => {
                mark(
                    &mut days,
                    year_info,
                    rule,
                    0,
                    u32::from(year_info.year_len) - 1,
                );
            }
            ICalendarFrequency::Yearly => {
                for (first, last) in rule.month_numbers.iter().filter_map(|m| month_days(*m)) {
                    mark(&mut days, year_info, rule, first, last);
                }
            }
            ICalendarFrequency::Monthly => {
                if let Some((first, last)) = month_days(month) {
                    mark(&mut days, year_info, rule, first, last);
                }
            }
            _ => return None,
        }
        Some(Self {
            year: year_info.year,
            month,
            days,
        })
    }
}

/// Marks the days the rule's ordinal weekdays select between the days
/// `first` and `last` of the year.
fn mark(days: &mut DayBits, year_info: &YearInfo, rule: &Rule, first: u32, last: u32) {
    let weekday_of = |day: u32| {
        year_info
            .weekday_mask
            .get(day as usize)
            .map(|weekday| *weekday as i32)
    };
    for &(number, weekday) in &rule.nth_weekdays {
        let weekday = i32::from(weekday);
        let nth_weekday = if number < 0 {
            let Some(nth_last_week) = last.checked_sub((u32::from(number.unsigned_abs()) - 1) * 7)
            else {
                continue;
            };
            let Some(nth_last_weekday) = weekday_of(nth_last_week) else {
                continue;
            };
            // Adjust to get the correct weekday
            match nth_last_week.checked_sub((nth_last_weekday - weekday).rem_euclid(7) as u32) {
                Some(day) => day,
                None => continue,
            }
        } else {
            let Ok(number) = u32::try_from(number - 1) else {
                continue;
            };
            let nth_first_day = first + number * 7;
            let Some(nth_first_day_weekday) = weekday_of(nth_first_day) else {
                continue;
            };
            // Adjust to get the correct weekday
            nth_first_day + (7 - nth_first_day_weekday + weekday).rem_euclid(7) as u32
        };
        if first <= nth_weekday && nth_weekday <= last {
            days.set(nth_weekday as usize);
        }
    }
}
