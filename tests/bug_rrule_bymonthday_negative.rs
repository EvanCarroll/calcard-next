/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The days of BYMONTHDAY that count from the end of the month are validated
//! like the others: "Valid values are 1 to 31 or -31 to -1", and "The
//! BYMONTHDAY rule part MUST NOT be specified when the FREQ rule part is set
//! to WEEKLY" (RFC 5545, Section 3.3.10).

use calcard_next::{
    common::timezone::Tz,
    error::{CalendarErrorType, RRuleError, ValidationError},
    icalendar::{ICalendar, ICalendarFrequency, dates::CalendarExpand},
};
use jiff::Timestamp;

fn ts(s: &str) -> Timestamp {
    s.parse().expect("timestamp")
}

fn expand(rrule: &str) -> CalendarExpand {
    ICalendar::parse(format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n\
         BEGIN:VEVENT\r\nUID:a\r\nDTSTART:20260131T100000Z\r\nRRULE:{rrule}\r\n\
         END:VEVENT\r\nEND:VCALENDAR\r\n"
    ))
    .expect("parses")
    .expand_dates_between(
        Tz::UTC,
        ts("2026-01-01T00:00:00Z"),
        ts("2027-01-01T00:00:00Z"),
        100,
    )
}

/// The rule is reported as invalid.
#[track_caller]
fn assert_invalid(rrule: &str, expected: ValidationError) {
    let errors: Vec<_> = expand(rrule).errors.into_iter().map(|e| e.error).collect();
    assert_eq!(
        errors,
        [CalendarErrorType::RRule(RRuleError::ValidationError(
            expected
        ))],
        "{rrule}"
    );
}

fn out_of_range(value: &str) -> ValidationError {
    ValidationError::InvalidFieldValueRange {
        field: "BYMONTHDAY".into(),
        value: value.into(),
        start_idx: "-31".into(),
        end_idx: "31".into(),
    }
}

fn zero() -> ValidationError {
    ValidationError::InvalidFieldValue {
        field: "BYMONTHDAY".into(),
        value: "0".into(),
    }
}

fn not_with_weekly() -> ValidationError {
    ValidationError::InvalidByRuleAndFrequency {
        by_rule: "BYMONTHDAY".into(),
        freq: ICalendarFrequency::Weekly,
    }
}

#[test]
fn a_negative_day_out_of_range_is_invalid() {
    assert_invalid("FREQ=MONTHLY;BYMONTHDAY=-32", out_of_range("-32"));
    assert_invalid("FREQ=MONTHLY;BYMONTHDAY=-128", out_of_range("-128"));
    assert_invalid("FREQ=YEARLY;BYMONTHDAY=1,-1,-40", out_of_range("-40"));
}

#[test]
fn day_zero_is_invalid() {
    assert_invalid("FREQ=MONTHLY;BYMONTHDAY=0", zero());
    assert_invalid("FREQ=MONTHLY;BYMONTHDAY=15,0", zero());
}

#[test]
fn a_negative_day_is_invalid_in_a_weekly_rule() {
    assert_invalid("FREQ=WEEKLY;BYMONTHDAY=-1", not_with_weekly());
    assert_invalid("FREQ=WEEKLY;BYDAY=MO;BYMONTHDAY=-1", not_with_weekly());
}

/// BYSETPOS "MUST only be used in conjunction with another BYxxx rule part":
/// a BYMONTHDAY with only negative days is one.
#[test]
fn by_set_pos_may_be_used_with_a_negative_day() {
    let found = expand("FREQ=SECONDLY;BYMONTHDAY=-1;BYSETPOS=1;COUNT=3");
    assert_eq!(found.errors, []);
    assert_eq!(found.events.len(), 3);
}

#[cfg(feature = "js")]
#[test]
fn an_invalid_by_month_day_of_a_jscalendar_rule_is_reported() {
    use calcard_next::{error::ExpandError, jscalendar::JSCalendar};

    for (rule, expected) in [
        (
            r#""frequency": "monthly", "byMonthDay": [-32]"#,
            out_of_range("-32"),
        ),
        (r#""frequency": "monthly", "byMonthDay": [0]"#, zero()),
        (
            r#""frequency": "weekly", "byMonthDay": [-1]"#,
            not_with_weekly(),
        ),
    ] {
        let source = format!(
            r#"{{ "@type": "Event", "uid": "u1", "start": "2026-01-31T10:00:00",
                 "timeZone": "Etc/UTC", "duration": "PT1H",
                 "recurrenceRule": {{ "@type": "RecurrenceRule", {rule} }} }}"#
        );
        let calendar = JSCalendar::<String, String>::parse(&source).expect("parses");
        let found = calendar.expand_between(
            Tz::UTC,
            ts("2026-01-01T00:00:00Z"),
            ts("2027-01-01T00:00:00Z"),
            100,
        );
        let errors: Vec<_> = found.errors.into_iter().map(|e| e.error).collect();
        assert_eq!(
            errors,
            [ExpandError::Calendar(CalendarErrorType::RRule(
                RRuleError::ValidationError(expected)
            ))],
            "{rule}"
        );
        // The start is still an instance.
        assert_eq!(found.instances.len(), 1, "{rule}");
    }
}
