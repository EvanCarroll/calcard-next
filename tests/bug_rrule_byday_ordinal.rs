/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! A BYDAY with an ordinal, such as `2TU`, is only valid in a MONTHLY rule,
//! and in a YEARLY rule without BYWEEKNO (RFC 5545, Section 3.3.10). The
//! expansion must report any other such rule as invalid: it ignored the
//! ordinal, or applied it together with BYWEEKNO.

use calcard_next::{
    common::timezone::Tz,
    icalendar::{ICalendar, dates::CalendarExpand},
};
use jiff::Timestamp;

/// Rules that are not valid, and the error of each.
const INVALID: &[(&str, &str)] = &[
    (
        "FREQ=WEEKLY;BYDAY=2TU",
        "`2TU` with an ordinal is not allowed with `FREQ=WEEKLY`",
    ),
    (
        "FREQ=WEEKLY;BYDAY=TU,1WE",
        "`1WE` with an ordinal is not allowed with `FREQ=WEEKLY`",
    ),
    (
        "FREQ=DAILY;BYDAY=-1MO",
        "`-1MO` with an ordinal is not allowed with `FREQ=DAILY`",
    ),
    (
        "FREQ=HOURLY;BYDAY=1FR",
        "`1FR` with an ordinal is not allowed with `FREQ=HOURLY`",
    ),
    (
        "FREQ=MINUTELY;BYDAY=1SA",
        "`1SA` with an ordinal is not allowed with `FREQ=MINUTELY`",
    ),
    (
        "FREQ=SECONDLY;BYDAY=1SU",
        "`1SU` with an ordinal is not allowed with `FREQ=SECONDLY`",
    ),
    (
        "FREQ=YEARLY;BYWEEKNO=20;BYDAY=1TH",
        "`1TH` with an ordinal is not allowed with `BYWEEKNO`",
    ),
    (
        "FREQ=YEARLY;BYWEEKNO=1;BYDAY=MO,-1MO",
        "`-1MO` with an ordinal is not allowed with `BYWEEKNO`",
    ),
];

fn ts(s: &str) -> Timestamp {
    s.parse().expect("timestamp")
}

fn parse(rrule: &str) -> ICalendar {
    ICalendar::parse(format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n\
         BEGIN:VEVENT\r\nUID:a\r\nDTSTART:20260106T090000Z\r\nRRULE:{rrule}\r\nEND:VEVENT\r\n\
         END:VCALENDAR\r\n"
    ))
    .expect("parses")
}

fn expand(rrule: &str) -> CalendarExpand {
    parse(rrule).expand_dates_between(
        Tz::UTC,
        ts("2026-01-01T00:00:00Z"),
        ts("2027-01-01T00:00:00Z"),
        5,
    )
}

fn starts(expand: &CalendarExpand) -> Vec<String> {
    expand
        .events
        .iter()
        .map(|event| event.start.date().to_string())
        .collect()
}

#[test]
fn an_ordinal_the_rule_does_not_allow_is_reported() {
    for (rrule, error) in INVALID {
        let found = expand(rrule);
        // Only DTSTART, which is an instance whatever the rule.
        assert_eq!(starts(&found), ["2026-01-06"], "{rrule}");
        let errors: Vec<_> = found.errors.iter().map(ToString::to_string).collect();
        assert_eq!(errors.len(), 1, "{rrule}: {errors:?}");
        assert!(errors[0].ends_with(error), "{rrule}: {errors:?}");
    }
}

#[test]
fn the_parser_keeps_the_rule() {
    for (rrule, _) in INVALID {
        let text = parse(rrule).to_string();
        let (_, byday) = rrule.split_once("BYDAY=").expect("BYDAY");
        assert!(text.contains(&format!("BYDAY={byday}")), "{text}");
    }
}

#[test]
fn a_valid_byday_expands() {
    for (rrule, expected) in [
        (
            "FREQ=MONTHLY;COUNT=3;BYDAY=2TU",
            &["2026-01-13", "2026-02-10", "2026-03-10"][..],
        ),
        ("FREQ=YEARLY;BYDAY=20MO", &["2026-05-18"]),
        ("FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU", &["2026-03-29"]),
        ("FREQ=YEARLY;BYWEEKNO=20;BYDAY=MO", &["2026-05-11"]),
        (
            "FREQ=WEEKLY;COUNT=2;BYDAY=TU",
            &["2026-01-06", "2026-01-13"],
        ),
        ("FREQ=DAILY;COUNT=2;BYDAY=TU", &["2026-01-06", "2026-01-13"]),
    ] {
        let found = expand(rrule);
        assert!(found.errors.is_empty(), "{rrule}: {:?}", found.errors);
        assert_eq!(starts(&found), expected, "{rrule}");
    }
}

#[cfg(feature = "js")]
#[test]
fn an_nth_of_period_the_rule_does_not_allow_is_reported() {
    use calcard_next::jscalendar::JSCalendar;
    use serde_json::json;

    for (rule, instances, error) in [
        (
            json!({ "frequency": "weekly", "byDay": [{ "day": "tu", "nthOfPeriod": 2 }] }),
            1,
            Some("`2TU` with an ordinal is not allowed with `FREQ=WEEKLY`"),
        ),
        (
            json!({ "frequency": "daily", "byDay": [{ "day": "mo", "nthOfPeriod": -1 }] }),
            1,
            Some("`-1MO` with an ordinal is not allowed with `FREQ=DAILY`"),
        ),
        (
            json!({
                "frequency": "yearly",
                "byWeekNo": [20],
                "byDay": [{ "day": "th", "nthOfPeriod": 1 }]
            }),
            1,
            Some("`1TH` with an ordinal is not allowed with `BYWEEKNO`"),
        ),
        (
            json!({
                "frequency": "monthly",
                "count": 3,
                "byDay": [{ "day": "tu", "nthOfPeriod": 1 }]
            }),
            3,
            None,
        ),
        (
            json!({ "frequency": "weekly", "count": 3, "byDay": [{ "day": "tu" }] }),
            3,
            None,
        ),
    ] {
        let source = json!({
            "@type": "Event",
            "uid": "a",
            "start": "2026-01-06T09:00:00",
            "timeZone": "Etc/UTC",
            "recurrenceRule": rule
        })
        .to_string();
        let calendar = JSCalendar::<String, String>::parse(&source).expect("parses");
        let found = calendar.expand_between(
            Tz::UTC,
            ts("2026-01-01T00:00:00Z"),
            ts("2027-01-01T00:00:00Z"),
            100,
        );
        let errors: Vec<_> = found.errors.iter().map(|e| e.error.to_string()).collect();
        assert_eq!(found.instances.len(), instances, "{source}: {errors:?}");
        assert_eq!(
            errors.len(),
            usize::from(error.is_some()),
            "{source}: {errors:?}"
        );
        if let Some(error) = error {
            assert!(errors[0].ends_with(error), "{source}: {errors:?}");
        }
    }
}

/// A month has up to five of a weekday and a year up to 53, counted from
/// either end: `-5TU` is the first Tuesday of a month with five of them.
#[test]
fn the_fifth_from_the_end_is_valid() {
    for (rrule, expected) in [
        (
            "FREQ=MONTHLY;BYDAY=-5TU",
            &["2026-03-03", "2026-06-02", "2026-09-01", "2026-12-01"][..],
        ),
        (
            "FREQ=MONTHLY;BYDAY=5TU",
            &["2026-03-31", "2026-06-30", "2026-09-29", "2026-12-29"],
        ),
        ("FREQ=YEARLY;BYDAY=53TH", &["2026-12-31"]),
        ("FREQ=YEARLY;BYDAY=-53TH", &[]),
    ] {
        let found = expand(rrule);
        assert!(found.errors.is_empty(), "{rrule}: {:?}", found.errors);
        assert_eq!(starts(&found), expected, "{rrule}");
    }
    for rrule in [
        "FREQ=MONTHLY;BYDAY=-6TU",
        "FREQ=MONTHLY;BYDAY=6TU",
        "FREQ=YEARLY;BYDAY=-54TH",
        "FREQ=YEARLY;BYDAY=54TH",
    ] {
        assert_eq!(expand(rrule).errors.len(), 1, "{rrule}");
    }
}
