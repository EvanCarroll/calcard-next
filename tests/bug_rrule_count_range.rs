/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! A JSON number that does not fit the iCalendar or vCard value it converts
//! to is kept as `JSPROP`, not turned into another number. The "count" and
//! "interval" of a RecurrenceRule are UnsignedInt, and "interval" is at least
//! 1 (RFC 8984, Section 4.3.3).

#![cfg(feature = "js")]

use calcard_next::{common::timezone::Tz, jscalendar::JSCalendar, jscontact::JSContact};
use jiff::Timestamp;
use serde_json::{Value, json};

fn event(extra: Value) -> Value {
    let mut event = json!({
        "@type": "Event",
        "uid": "u1",
        "start": "2026-01-01T10:00:00",
        "timeZone": "Etc/UTC",
        "duration": "PT1H"
    });
    event
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    event
}

fn daily(extra: Value) -> Value {
    let mut rule = json!({ "@type": "RecurrenceRule", "frequency": "daily" });
    rule.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    event(json!({ "recurrenceRule": rule }))
}

fn ical(object: &Value) -> String {
    JSCalendar::<String, String>::parse(&object.to_string())
        .unwrap()
        .into_icalendar()
        .unwrap()
        .to_string()
        .replace("\r\n ", "")
}

fn vcard(extra: Value) -> String {
    let mut card = json!({ "@type": "Card", "version": "1.0", "uid": "urn:uuid:1" });
    card.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    JSContact::<String, String>::parse(&card.to_string())
        .unwrap()
        .into_vcard()
        .to_string()
        .replace("\r\n ", "")
}

#[track_caller]
fn assert_line(text: &str, line: &str) {
    assert!(text.lines().any(|l| l == line), "no {line:?} in:\n{text}");
}

#[test]
fn count_and_interval_out_of_range_are_kept_as_jsprop() {
    for (property, value) in [
        ("count", json!(-5)),
        ("count", json!(2.5)),
        ("count", json!(4_294_967_297_u64)),
        ("interval", json!(-2)),
        ("interval", json!(0)),
        ("interval", json!(1.5)),
        ("interval", json!(65_538)),
    ] {
        let source = daily(json!({ property: value }));
        let text = ical(&source);
        assert_line(&text, "RRULE:FREQ=DAILY");
        assert_line(
            &text,
            &format!("JSPROP;JSPTR=recurrenceRule/{property}:{value}"),
        );
    }
}

#[test]
fn count_and_interval_in_range_convert() {
    for (count, interval) in [(json!(5), json!(2)), (json!(5.0), json!(2.0))] {
        let text = ical(&daily(json!({ "count": count, "interval": interval })));
        assert_line(&text, "RRULE:FREQ=DAILY;COUNT=5;INTERVAL=2");
        assert!(!text.contains("JSPROP"), "{text}");
    }
    let text = ical(&daily(json!({ "count": u32::MAX, "interval": u16::MAX })));
    assert_line(&text, "RRULE:FREQ=DAILY;COUNT=4294967295;INTERVAL=65535");
}

#[test]
fn invalid_count_converts_back() {
    let source = daily(json!({ "count": -5 }));
    let back = JSCalendar::<String, String>::parse(&source.to_string())
        .unwrap()
        .into_icalendar()
        .unwrap()
        .into_jscalendar::<String, String>()
        .unwrap();
    let back: Value = serde_json::from_str(&back.to_string_pretty()).unwrap();
    assert_eq!(back["entries"][0]["recurrenceRule"]["count"], json!(-5));
}

#[test]
fn a_rule_with_an_invalid_limit_is_not_expanded() {
    let start: Timestamp = "2026-01-01T00:00:00Z".parse().unwrap();
    let end: Timestamp = "2026-02-01T00:00:00Z".parse().unwrap();
    for (rule, instances, errors) in [
        (json!({ "count": 5 }), 5, 0),
        (json!({ "count": -5 }), 1, 1),
        (json!({ "interval": -2 }), 1, 1),
        (
            json!({ "byDay": [{ "day": "mo", "nthOfPeriod": 1.5 }] }),
            1,
            1,
        ),
    ] {
        let source = daily(rule).to_string();
        let calendar = JSCalendar::<String, String>::parse(&source).unwrap();
        let expanded = calendar.expand_between(Tz::UTC, start, end, 100);
        assert_eq!(expanded.instances.len(), instances, "{source}");
        assert_eq!(expanded.errors.len(), errors, "{source}");
    }
}

#[test]
fn an_invalid_nth_of_period_keeps_by_day_as_jsprop() {
    for nth in [json!(1.5), json!(70_000)] {
        let text = ical(&daily(
            json!({ "byDay": [{ "day": "mo", "nthOfPeriod": nth }] }),
        ));
        assert_line(&text, "RRULE:FREQ=DAILY");
        assert!(text.contains("JSPTR=recurrenceRule/byDay:"), "{text}");
        assert!(text.contains(&nth.to_string()), "{text}");
    }
}

#[test]
fn fractional_event_and_task_integers_are_kept_as_jsprop() {
    let text = ical(&event(json!({ "priority": 1.5, "sequence": 2.5 })));
    assert_line(&text, "JSPROP;JSPTR=priority:1.5");
    assert_line(&text, "JSPROP;JSPTR=sequence:2.5");
    assert!(!text.contains("\r\nPRIORITY"), "{text}");
    assert!(!text.contains("\r\nSEQUENCE"), "{text}");

    let mut task = event(json!({
        "percentComplete": 10.5,
        "participants": { "p1": {
            "@type": "Participant",
            "calendarAddress": "mailto:a@example.com",
            "percentComplete": 40.5
        } }
    }));
    task["@type"] = json!("Task");
    task.as_object_mut().unwrap().remove("duration");
    let text = ical(&task);
    assert_line(&text, "JSPROP;JSPTR=percentComplete:10.5");
    assert_line(&text, "JSPROP;JSPTR=participants/p1/percentComplete:40.5");
    assert!(!text.contains("\r\nPERCENT-COMPLETE"), "{text}");
}

#[test]
fn an_invalid_link_size_is_kept_as_jsprop() {
    let text = ical(&event(json!({ "links": { "l1": {
        "@type": "Link", "href": "https://example.com/a", "size": -5
    } } })));
    assert_line(&text, "JSPROP;JSPTR=links/l1/size:-5");
    assert!(!text.contains(";SIZE="), "{text}");
}

#[test]
fn an_anniversary_date_out_of_range_is_kept_as_jsprop() {
    for date in [
        json!({ "year": 1990, "month": 2, "day": 300 }),
        json!({ "year": 1990, "month": -2 }),
        json!({ "year": 67_526 }),
        json!({ "year": 1990.5 }),
    ] {
        let text = vcard(json!({ "anniversaries": { "a1": {
            "@type": "Anniversary", "kind": "birth", "date": date
        } } }));
        assert!(!text.contains("\r\nBDAY"), "{text}");
        assert!(text.contains("JSPTR=anniversaries/a1:"), "{text}");
    }
    let text = vcard(json!({ "anniversaries": { "a1": {
        "@type": "Anniversary", "kind": "birth",
        "date": { "year": 1990, "month": 2, "day": 3 }
    } } }));
    assert!(text.contains(":19900203"), "{text}");
    assert!(!text.contains("JSPROP"), "{text}");
}

#[test]
fn preserved_parameters_keep_their_number() {
    let text = ical(&event(json!({ "iCalendar": {
        "@type": "ICalComponent",
        "name": "vevent",
        "properties": [
            ["x-a", { "size": -5, "x-p": 1.5 }, "text", "v"],
            ["x-b", { "size": 5 }, "text", "v"]
        ]
    } })));
    assert_line(&text, "X-A;SIZE=-5;X-P=1.5:v");
    assert_line(&text, "X-B;SIZE=5:v");

    let text = vcard(json!({ "vCard": {
        "@type": "VCard",
        "properties": [["x-a", { "index": 4_294_967_297_u64, "pref": -1 }, "text", "v"]]
    } }));
    assert_line(&text, "X-A;INDEX=4294967297;PREF=-1:v");
}

#[test]
fn a_preserved_value_above_i64_does_not_turn_negative() {
    let text = ical(&event(json!({ "iCalendar": {
        "@type": "ICalComponent",
        "name": "vevent",
        "properties": [["x-a", {}, "integer", 18_446_744_073_709_551_615_u64]]
    } })));
    assert!(text.contains("X-A"), "{text}");
    assert!(!text.contains(":-1\r\n"), "{text}");
}
