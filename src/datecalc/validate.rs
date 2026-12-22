/*
 * SPDX-FileCopyrightText: 2021 Fredrik Meringdal, Ralph Bisschops <https://github.com/fmeringdal/rust-rrule>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use super::rrule::{NWeekday, RRule};
use crate::{common::IanaString, error::ValidationError, icalendar::ICalendarFrequency};
use jiff::civil;
use std::ops::RangeInclusive;

/// The range of years supported by `jiff` civil dates.
pub(crate) const YEAR_RANGE: RangeInclusive<i32> = -9_999..=9_999;

/// Checks that the rule is valid as defined by RFC 5545: every value is in
/// its range, and no part is used with a frequency that does not allow it.
/// `until` is the rule's UNTIL as a local date-time of the series.
pub(crate) fn validate_rrule(
    rrule: &RRule,
    dt_start: civil::DateTime,
    until: Option<civil::DateTime>,
) -> Result<(), ValidationError> {
    validate_until(dt_start, until)?;
    validate_by_set_pos(rrule)?;
    validate_by_month(rrule)?;
    validate_by_month_day(rrule)?;
    validate_by_year_day(rrule)?;
    validate_by_week_number(rrule)?;
    validate_by_weekday(rrule)?;
    validate_range_for_vec(&(0..=23), &rrule.by_hour, "BYHOUR")?;
    validate_range_for_vec(&(0..=59), &rrule.by_minute, "BYMINUTE")?;
    validate_range_for_vec(&(0..=59), &rrule.by_second, "BYSECOND")
}

// Until:
// - Value should be later than `dt_start`.
fn validate_until(
    dt_start: civil::DateTime,
    until: Option<civil::DateTime>,
) -> Result<(), ValidationError> {
    match until {
        Some(until) if until < dt_start => Err(ValidationError::UntilBeforeStart {
            until: local_date_time(until),
            dt_start: local_date_time(dt_start),
        }),
        _ => Ok(()),
    }
}

// By_set_pos:
// - Can be a value from -366 to -1 and 1 to 366 depending on `freq`
fn validate_by_set_pos(rrule: &RRule) -> Result<(), ValidationError> {
    validate_not_equal_for_vec(&0, &rrule.by_set_pos, "BYSETPOS")?;
    let range = match rrule.freq {
        ICalendarFrequency::Yearly | ICalendarFrequency::Daily => -366..=366, // TODO is the daily range correct?
        ICalendarFrequency::Monthly => -31..=31,
        ICalendarFrequency::Weekly => -53..=53,
        ICalendarFrequency::Hourly => -24..=24,
        ICalendarFrequency::Minutely | ICalendarFrequency::Secondly => -60..=60,
    };
    if let Some(value) = rrule.by_set_pos.iter().find(|pos| !range.contains(*pos)) {
        return Err(ValidationError::InvalidFieldValueRangeWithFreq {
            field: "BYSETPOS".into(),
            value: value.to_string(),
            freq: rrule.freq,
            start_idx: range.start().to_string(),
            end_idx: range.end().to_string(),
        });
    }
    // - It MUST only be used in conjunction with another BYxxx rule part.
    if !rrule.by_set_pos.is_empty()
        && rrule.by_hour.is_empty()
        && rrule.by_minute.is_empty()
        && rrule.by_second.is_empty()
        && rrule.by_month_day.is_empty()
        && rrule.by_month.is_empty()
        && rrule.by_year_day.is_empty()
        && rrule.by_week_no.is_empty()
        && rrule.by_weekday.is_empty()
    {
        return Err(ValidationError::BySetPosWithoutByRule);
    }
    Ok(())
}

// By_month:
// - Can be a value from 1 to 12.
fn validate_by_month(rrule: &RRule) -> Result<(), ValidationError> {
    for item in &rrule.by_month {
        if !(1..=12).contains(&item.month()) {
            return Err(ValidationError::InvalidFieldValueRange {
                field: "BYMONTH".to_string(),
                value: item.to_string(),
                start_idx: 1.to_string(),
                end_idx: 12.to_string(),
            });
        }
    }
    Ok(())
}

// By_month_day:
// - Can be a value from -31 to -1 and 1 to 31.
fn validate_by_month_day(rrule: &RRule) -> Result<(), ValidationError> {
    validate_not_equal_for_vec(&0, &rrule.by_month_day, "BYMONTHDAY")?;
    validate_range_for_vec(&(-31..=31), &rrule.by_month_day, "BYMONTHDAY")?;
    // - MUST NOT be specified when the FREQ rule part is set to WEEKLY.
    if !rrule.by_month_day.is_empty() && rrule.freq == ICalendarFrequency::Weekly {
        return Err(ValidationError::InvalidByRuleAndFrequency {
            by_rule: "BYMONTHDAY".into(),
            freq: rrule.freq,
        });
    }
    Ok(())
}

// By_year_day:
// - Can be a value from -366 to -1 and 1 to 366.
fn validate_by_year_day(rrule: &RRule) -> Result<(), ValidationError> {
    validate_not_equal_for_vec(&0, &rrule.by_year_day, "BYYEARDAY")?;
    validate_range_for_vec(&(-366..=366), &rrule.by_year_day, "BYYEARDAY")?;
    // - MUST NOT be specified when the FREQ rule part is set to DAILY, WEEKLY, or MONTHLY.
    if !rrule.by_year_day.is_empty()
        && matches!(
            rrule.freq,
            ICalendarFrequency::Monthly | ICalendarFrequency::Weekly | ICalendarFrequency::Daily
        )
    {
        return Err(ValidationError::InvalidByRuleAndFrequency {
            by_rule: "BYYEARDAY".into(),
            freq: rrule.freq,
        });
    }
    Ok(())
}

// By_week_no:
// - Can be a value from -53 to -1 and 1 to 53.
fn validate_by_week_number(rrule: &RRule) -> Result<(), ValidationError> {
    validate_not_equal_for_vec(&0, &rrule.by_week_no, "BYWEEKNO")?;
    validate_range_for_vec(&(-53..=53), &rrule.by_week_no, "BYWEEKNO")?;
    // - MUST NOT be used when the FREQ rule part is set to anything other than YEARLY.
    if !rrule.by_week_no.is_empty() && rrule.freq != ICalendarFrequency::Yearly {
        return Err(ValidationError::InvalidByRuleAndFrequency {
            by_rule: "BYWEEKNO".into(),
            freq: rrule.freq,
        });
    }
    Ok(())
}

// By_weekday:
// - A value with an ordinal (`Nth`) MUST NOT be used when the FREQ rule part
//   is not set to MONTHLY or YEARLY, nor when it is set to YEARLY and the
//   BYWEEKNO rule part is specified.
// - The ordinal must be within the weeks of the month or year.
fn validate_by_weekday(rrule: &RRule) -> Result<(), ValidationError> {
    for item in &rrule.by_weekday {
        let NWeekday::Nth(number, weekday) = item else {
            continue;
        };
        let not_allowed = |with: String| ValidationError::InvalidByDayOrdinal {
            value: format!("{number}{}", weekday_code(*weekday)),
            with,
        };
        let range = match rrule.freq {
            ICalendarFrequency::Yearly if !rrule.by_week_no.is_empty() => {
                return Err(not_allowed("BYWEEKNO".to_string()));
            }
            // A year has at most 53 of a weekday and a month at most five,
            // counted from either end.
            ICalendarFrequency::Yearly => -53..=53,
            ICalendarFrequency::Monthly => -5..=5,
            ICalendarFrequency::Weekly
            | ICalendarFrequency::Daily
            | ICalendarFrequency::Hourly
            | ICalendarFrequency::Minutely
            | ICalendarFrequency::Secondly => {
                return Err(not_allowed(format!("FREQ={}", rrule.freq.as_str())));
            }
        };
        if !range.contains(number) {
            return Err(ValidationError::InvalidFieldValueRangeWithFreq {
                field: "BYDAY".into(),
                value: number.to_string(),
                freq: rrule.freq,
                start_idx: range.start().to_string(),
                end_idx: range.end().to_string(),
            });
        }
    }
    Ok(())
}

/// The weekday as BYDAY writes it.
fn weekday_code(weekday: civil::Weekday) -> &'static str {
    match weekday {
        civil::Weekday::Monday => "MO",
        civil::Weekday::Tuesday => "TU",
        civil::Weekday::Wednesday => "WE",
        civil::Weekday::Thursday => "TH",
        civil::Weekday::Friday => "FR",
        civil::Weekday::Saturday => "SA",
        civil::Weekday::Sunday => "SU",
    }
}

fn validate_range_for_vec<T: PartialOrd + ToString>(
    range: &RangeInclusive<T>,
    list: &[T],
    field: &str,
) -> Result<(), ValidationError> {
    match list.iter().find(|item| !range.contains(item)) {
        Some(item) => Err(ValidationError::InvalidFieldValueRange {
            field: field.to_string(),
            value: item.to_string(),
            start_idx: range.start().to_string(),
            end_idx: range.end().to_string(),
        }),
        None => Ok(()),
    }
}

fn validate_not_equal_for_vec<T: PartialEq<T> + ToString>(
    value: &T,
    list: &[T],
    field: &str,
) -> Result<(), ValidationError> {
    if list.iter().any(|item| item == value) {
        return Err(ValidationError::InvalidFieldValue {
            field: field.to_string(),
            value: value.to_string(),
        });
    }
    Ok(())
}

/// Formats a local date-time of the series as RFC 3339 without an offset.
fn local_date_time(dt: civil::DateTime) -> String {
    dt.strftime("%Y-%m-%dT%H:%M:%S").to_string()
}
