/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! A `by*` array of a RecurrenceRule (RFC 8984, Section 4.3.3) converts as a
//! whole or not at all: leaving out an element that has no iCalendar form
//! would make another rule of it.

#![cfg(feature = "js")]

use calcard_next::{common::timezone::Tz, icalendar::ICalendar, jscalendar::JSCalendar};
use jiff::Timestamp;
use serde_json::{Value, json};

fn event(frequency: &str, property: &str, value: &Value) -> String {
    json!({
        "@type": "Event",
        "uid": "u1",
        "start": "2026-01-01T10:00:00",
        "timeZone": "Etc/UTC",
        "duration": "PT1H",
        "recurrenceRule": {
            "@type": "RecurrenceRule",
            "frequency": frequency,
            property: value
        }
    })
    .to_string()
}

fn to_ical(source: &str) -> ICalendar {
    JSCalendar::<String, String>::parse(source)
        .unwrap()
        .into_icalendar()
        .unwrap()
}

fn unfolded(ical: &ICalendar) -> String {
    ical.to_string().replace("\r\n ", "")
}

/// The number of instances in January 2026, and of errors.
fn expand(source: &str) -> (usize, usize) {
    let start: Timestamp = "2026-01-01T00:00:00Z".parse().unwrap();
    let end: Timestamp = "2026-02-01T00:00:00Z".parse().unwrap();
    let calendar = JSCalendar::<String, String>::parse(source).unwrap();
    let expanded = calendar.expand_between(Tz::UTC, start, end, 1000);
    (expanded.instances.len(), expanded.errors.len())
}

/// Arrays with an element that has no iCalendar form next to one that does.
fn invalid_arrays() -> Vec<(&'static str, &'static str, Value)> {
    let mut arrays = vec![
        ("daily", "byHour", json!([9, 300])),
        ("daily", "byMinute", json!([0, 256])),
        ("daily", "bySecond", json!([0, -1])),
        ("monthly", "byMonthDay", json!([1, 200])),
        ("yearly", "byYearDay", json!([1, 40_000])),
        ("yearly", "byWeekNo", json!([1, -129])),
        ("daily", "bySetPosition", json!([1, 4_294_967_297_u64])),
        ("daily", "byMonth", json!(["1", 2])),
        ("daily", "byMonth", json!(["1", "x"])),
        ("daily", "byMonth", json!(["1", "999"])),
        ("daily", "byMonth", json!(["1", null])),
        ("weekly", "byDay", json!([{ "day": "mo" }, { "day": "xx" }])),
        (
            "weekly",
            "byDay",
            json!([{ "day": "mo" }, { "nthOfPeriod": 1 }]),
        ),
        (
            "monthly",
            "byDay",
            json!([{ "day": "mo", "nthOfPeriod": "1" }]),
        ),
    ];
    for property in [
        "byHour",
        "byMinute",
        "bySecond",
        "byMonthDay",
        "byYearDay",
        "byWeekNo",
        "bySetPosition",
    ] {
        for bad in [json!("2"), json!(1.5), json!(null), json!({})] {
            arrays.push(("yearly", property, json!([1, bad])));
        }
    }
    arrays
}

#[test]
fn a_rule_with_an_invalid_by_element_is_not_expanded() {
    let mut failed = Vec::new();
    for (frequency, property, value) in invalid_arrays() {
        let source = event(frequency, property, &value);
        let calendar = JSCalendar::<String, String>::parse(&source).unwrap();
        let start: Timestamp = "2026-01-01T00:00:00Z".parse().unwrap();
        let end: Timestamp = "2026-02-01T00:00:00Z".parse().unwrap();
        let expanded = calendar.expand_between(Tz::UTC, start, end, 1000);
        let named = expanded
            .errors
            .iter()
            .any(|error| format!("{error:?}").contains(property));
        if expanded.instances.len() != 1 || expanded.errors.len() != 1 || !named {
            failed.push(format!(
                "{property} {value}: {} instances, errors {:?}",
                expanded.instances.len(),
                expanded.errors
            ));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

#[test]
fn a_by_property_that_is_not_an_array_is_not_expanded() {
    let mut failed = Vec::new();
    for (property, value) in [
        ("byHour", json!(9)),
        ("byMinute", json!(9)),
        ("bySecond", json!(9)),
        ("byMonthDay", json!(9)),
        ("byYearDay", json!(9)),
        ("byWeekNo", json!(9)),
        ("byMonth", json!("9")),
        ("bySetPosition", json!(1)),
    ] {
        let found = expand(&event("daily", property, &value));
        if found != (1, 1) {
            failed.push(format!("{property} {value}: {found:?}"));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

#[test]
fn an_invalid_by_element_keeps_the_array_as_jsprop() {
    let mut failed = Vec::new();
    for (frequency, property, value) in invalid_arrays() {
        let ical = to_ical(&event(frequency, property, &value));
        let text = unfolded(&ical);
        let rrule = format!("RRULE:FREQ={}", frequency.to_uppercase());
        let back: Value = serde_json::from_str(
            &ical
                .into_jscalendar::<String, String>()
                .unwrap()
                .to_string_pretty(),
        )
        .unwrap();
        let back = &back["entries"][0]["recurrenceRule"][property];
        if !text.lines().any(|line| line == rrule)
            || !text.contains(&format!("JSPTR=recurrenceRule/{property}:"))
            || *back != value
        {
            failed.push(format!("{property} {value}: back {back}\n{text}"));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

#[test]
fn integers_written_as_fractions_convert() {
    let source = event("daily", "byHour", &json!([9.0, 17]));
    let text = unfolded(&to_ical(&source));
    assert!(text.contains("RRULE:FREQ=DAILY;BYHOUR=9,17\r\n"), "{text}");
    assert!(!text.contains("JSPROP"), "{text}");
    assert_eq!(expand(&source).1, 0);
}

#[test]
fn a_by_month_that_does_not_fit_is_not_another_month() {
    let source = event("yearly", "byMonth", &json!(["999"]));
    let written = JSCalendar::<String, String>::parse(&source)
        .unwrap()
        .to_string_pretty();
    assert!(written.contains(r#""999""#), "{written}");

    let text = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nRRULE:FREQ=YEARLY;BYMONTH=999\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let written = ICalendar::parse(text).unwrap().to_string();
    assert!(written.contains("BYMONTH=999"), "{written}");
}

/// Holds without the fix too: what converts must not end up as `JSPROP`.
#[test]
fn valid_by_arrays_convert() {
    for (frequency, property, value, part) in [
        ("daily", "byHour", json!([0, 23]), "BYHOUR=0,23"),
        ("daily", "byMinute", json!([0, 59]), "BYMINUTE=0,59"),
        ("daily", "bySecond", json!([0, 59]), "BYSECOND=0,59"),
        ("monthly", "byMonthDay", json!([1, -1]), "BYMONTHDAY=1,-1"),
        (
            "yearly",
            "byYearDay",
            json!([366, -366]),
            "BYYEARDAY=366,-366",
        ),
        ("yearly", "byWeekNo", json!([53, -53]), "BYWEEKNO=53,-53"),
        ("yearly", "byMonth", json!(["1", "5L"]), "BYMONTH=1,5L"),
        ("yearly", "bySetPosition", json!([1, -1]), "BYSETPOS=1,-1"),
        (
            "monthly",
            "byDay",
            json!([{ "@type": "NDay", "day": "mo", "nthOfPeriod": -1 }, { "day": "tu" }]),
            "BYDAY=-1MO,TU",
        ),
    ] {
        let text = unfolded(&to_ical(&event(frequency, property, &value)));
        let rrule = format!("RRULE:FREQ={};{part}\r\n", frequency.to_uppercase());
        assert!(text.contains(&rrule), "no {rrule:?} in:\n{text}");
        assert!(!text.contains("JSPROP"), "{text}");
    }
}
