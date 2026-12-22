/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The parameters of an ORGANIZER that do not convert to JSCalendar are kept
//! when it converts back, also if an ATTENDEE is the owner.

#![cfg(feature = "js")]

use calcard_next::{icalendar::ICalendar, jscalendar::JSCalendar};
use serde_json::{Value, json};

/// Converts a VEVENT with the `lines` to JSCalendar and back, and returns the
/// Event and the ORGANIZER and ATTENDEE lines that come back.
fn round_trip(lines: &[&str]) -> (Value, Vec<String>) {
    let source = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//EN\r\nBEGIN:VEVENT\r\n\
         UID:a\r\nDTSTAMP:20260101T000000Z\r\nDTSTART:20260101T000000Z\r\n{}\r\n\
         END:VEVENT\r\nEND:VCALENDAR\r\n",
        lines.join("\r\n")
    );
    let json = ICalendar::parse(source.as_str())
        .unwrap()
        .into_jscalendar::<String, String>()
        .unwrap()
        .to_string_pretty();
    let value: Value = serde_json::from_str(&json).unwrap();
    let text = JSCalendar::<String, String>::parse(&json)
        .unwrap()
        .into_icalendar()
        .unwrap()
        .to_string()
        .replace("\r\n ", "");
    let mut lines = text
        .lines()
        .filter(|line| line.starts_with("ORGANIZER") || line.starts_with("ATTENDEE"))
        .map(str::to_string)
        .collect::<Vec<_>>();
    lines.sort();
    (value["entries"][0].clone(), lines)
}

#[test]
fn an_organizer_keeps_its_parameters_if_another_attendee_is_the_owner() {
    let attendee = "ATTENDEE;ROLE=OWNER:mailto:b@example.com";
    let organizer = "ORGANIZER;X-FOO=bar:mailto:a@example.com";
    let (event, lines) = round_trip(&[organizer, attendee]);
    assert_eq!(
        event["organizerCalendarAddress"],
        json!("mailto:a@example.com")
    );
    assert_eq!(event["participants"].as_object().unwrap().len(), 1);
    assert_eq!(
        event["iCalendar"]["convertedProperties"],
        json!({"organizerCalendarAddress": {"parameters": {"x-foo": "bar"}}})
    );
    assert_eq!(lines, [attendee, organizer]);
}

#[test]
fn an_organizer_keeps_its_parameters_if_it_is_the_owner() {
    let organizer = "ORGANIZER;X-FOO=bar:mailto:a@example.com";
    let (_, lines) = round_trip(&[
        organizer,
        "ATTENDEE;PARTSTAT=ACCEPTED;ROLE=OWNER;X-BAZ=qux:mailto:a@example.com",
    ]);
    // The ORGANIZER says that the attendee is the owner.
    assert_eq!(
        lines,
        [
            "ATTENDEE;PARTSTAT=ACCEPTED;X-BAZ=qux:mailto:a@example.com",
            organizer
        ]
    );
}

#[test]
fn an_owner_that_is_only_the_organizer_keeps_the_parameters_of_both() {
    let (_, lines) = round_trip(&[
        "ORGANIZER;X-FOO=bar:mailto:a@example.com",
        "ATTENDEE;ROLE=OWNER;X-BAZ=qux:mailto:a@example.com",
    ]);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("ORGANIZER;"), "{lines:?}");
    assert!(lines[0].contains(";X-FOO=bar"), "{lines:?}");
    assert!(lines[0].contains(";X-BAZ=qux"), "{lines:?}");
}

#[test]
fn an_organizer_without_parameters_records_nothing() {
    let attendee = "ATTENDEE;ROLE=OWNER:mailto:b@example.com";
    let organizer = "ORGANIZER:mailto:a@example.com";
    let (event, lines) = round_trip(&[organizer, attendee]);
    assert_eq!(event.get("iCalendar"), None);
    assert_eq!(lines, [attendee, organizer]);
}

#[test]
fn an_organizer_that_is_a_participant_keeps_its_parameters() {
    let attendee = "ATTENDEE;ROLE=OWNER:mailto:b@example.com";
    let organizer = "ORGANIZER;CN=A;X-FOO=bar:mailto:a@example.com";
    let (_, lines) = round_trip(&[organizer, attendee]);
    assert_eq!(lines, [attendee, organizer]);
}

#[test]
fn an_organizer_with_a_jsid_keeps_its_parameters() {
    let organizer = "ORGANIZER;CN=A;JSID=org;X-FOO=bar:mailto:a@example.com";
    let (event, lines) = round_trip(&[organizer]);
    assert!(event["participants"].get("org").is_some(), "{event}");
    assert_eq!(lines, [organizer]);
}

#[test]
fn the_parameters_of_an_organizer_that_attends_stay_on_the_organizer() {
    for attendee in [
        "ATTENDEE;PARTSTAT=ACCEPTED:mailto:a@example.com",
        "ATTENDEE;PARTSTAT=ACCEPTED;X-FOO=qux:mailto:a@example.com",
    ] {
        let organizer = "ORGANIZER;X-FOO=bar:mailto:a@example.com";
        let (_, lines) = round_trip(&[organizer, attendee]);
        assert_eq!(lines, [attendee, organizer]);
    }
}

#[test]
fn an_organizer_of_a_changed_occurrence_keeps_its_parameters() {
    let organizer = "ORGANIZER;X-FOO=bar:mailto:a@example.com";
    let (_, lines) = round_trip(&[
        organizer,
        "RRULE:FREQ=DAILY;COUNT=3",
        "END:VEVENT",
        "BEGIN:VEVENT",
        "UID:a",
        "DTSTAMP:20260101T000000Z",
        "DTSTART:20260102T010000Z",
        "RECURRENCE-ID:20260102T000000Z",
        organizer,
    ]);
    assert_eq!(lines, [organizer, organizer]);
}
