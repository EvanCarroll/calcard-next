/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! PRIORITY is 0 to 9, PERCENT-COMPLETE 0 to 100 and SEQUENCE not negative,
//! in iCalendar and JSCalendar alike, and an iCalendar integer has 32 bits
//! (RFC 5545, Section 3.3.8). A value out of range is not converted to the
//! other format, and converts back unchanged.

#![cfg(feature = "js")]

use calcard_next::{icalendar::ICalendar, jscalendar::JSCalendar};
use serde_json::{Value, json};

/// Converts to JSCalendar and back.
fn from_ical(component: &str, lines: &str) -> (Value, String) {
    let source = format!(
        "BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:{component}\nUID:a\nDTSTART:20260101T090000Z\n\
         {lines}\nEND:{component}\nEND:VCALENDAR\n"
    )
    .replace('\n', "\r\n");
    let js: JSCalendar<'_, String, String> = ICalendar::parse(&source)
        .unwrap()
        .into_jscalendar()
        .unwrap();
    let json: Value = serde_json::from_str(&js.to_string_pretty()).unwrap();
    let back = js.into_icalendar().unwrap().to_string();
    (json["entries"][0].clone(), back)
}

/// Converts an entry of a Group to iCalendar and back.
fn from_json(entry: Value) -> (String, Value) {
    let source = json!({"@type": "Group", "version": "2.0", "entries": [entry]}).to_string();
    let ical = JSCalendar::<String, String>::parse(&source)
        .unwrap()
        .into_icalendar()
        .unwrap();
    let text = ical.to_string();
    let back = ical.into_jscalendar::<String, String>().unwrap();
    let back: Value = serde_json::from_str(&back.to_string_pretty()).unwrap();
    (text, back["entries"][0].clone())
}

/// The value that `object` keeps for the iCalendar property `name`.
fn kept<'x>(object: &'x Value, name: &str) -> Option<&'x Value> {
    object["iCalendar"]["properties"]
        .as_array()?
        .iter()
        .find(|property| property[0] == name)
        .map(|property| &property[3])
}

#[track_caller]
fn check_ical(component: &str, name: &str, member: &str, valid: &[i64], invalid: &[i64]) {
    for value in valid {
        let line = format!("{name}:{value}");
        let (entry, back) = from_ical(component, &line);
        assert_eq!(entry[member], json!(value), "{line}: {entry:#}");
        assert!(back.contains(&format!("\r\n{line}\r\n")), "{back}");
    }
    for value in invalid {
        let line = format!("{name}:{value}");
        let (entry, back) = from_ical(component, &line);
        assert_eq!(entry.get(member), None, "{line}: {entry:#}");
        assert_eq!(
            kept(&entry, &name.to_lowercase()),
            Some(&json!(value)),
            "{line}: {entry:#}"
        );
        let line = format!("\r\n{line}\r\n");
        assert_eq!(back.matches(&line).count(), 1, "{back}");
    }
}

#[track_caller]
fn check_json(typ: &str, name: &str, member: &str, valid: &[i64], invalid: &[i64]) {
    let entry = |value: i64| {
        let mut entry = json!({"@type": typ, "uid": "a", "start": "2026-01-01T09:00:00"});
        entry[member] = json!(value);
        entry
    };
    for value in valid {
        let (text, back) = from_json(entry(*value));
        assert!(text.contains(&format!("\r\n{name}:{value}\r\n")), "{text}");
        assert_eq!(back[member], json!(value), "{back:#}");
    }
    for value in invalid {
        let (text, back) = from_json(entry(*value));
        assert!(!text.contains(&format!("\r\n{name}")), "{text}");
        let jsprop = format!("\r\nJSPROP;JSPTR={member}:{value}\r\n");
        assert!(text.contains(&jsprop), "{text}");
        assert_eq!(back[member], json!(value), "{back:#}");
    }
}

const TOO_LARGE: i64 = i32::MAX as i64 + 1;

#[test]
fn ical_priority() {
    for component in ["VEVENT", "VTODO"] {
        check_ical(component, "PRIORITY", "priority", &[0, 9], &[-1, 10]);
    }
}

#[test]
fn ical_sequence() {
    for component in ["VEVENT", "VTODO"] {
        check_ical(
            component,
            "SEQUENCE",
            "sequence",
            &[0, i32::MAX.into()],
            &[-3, TOO_LARGE],
        );
    }
}

#[test]
fn ical_percent_complete() {
    check_ical(
        "VTODO",
        "PERCENT-COMPLETE",
        "percentComplete",
        &[0, 100],
        &[-5, 101, 150],
    );
}

#[test]
fn ical_participant_percent_complete() {
    for (value, valid) in [(0, true), (100, true), (-5, false), (150, false)] {
        let line = format!("PERCENT-COMPLETE:{value}");
        let (entry, back) = from_ical(
            "VTODO",
            &format!(
                "BEGIN:PARTICIPANT\nUID:p\nCALENDAR-ADDRESS:mailto:a@example.com\n{line}\n\
                 END:PARTICIPANT"
            ),
        );
        let participants = entry["participants"].as_object().unwrap();
        let participant = participants.values().next().unwrap();
        if valid {
            assert_eq!(participant["percentComplete"], json!(value), "{entry:#}");
        } else {
            assert_eq!(participant.get("percentComplete"), None, "{entry:#}");
            assert_eq!(
                kept(participant, "percent-complete"),
                Some(&json!(value)),
                "{entry:#}"
            );
        }
        let (_, component) = back.split_once("BEGIN:PARTICIPANT\r\n").unwrap();
        let (component, _) = component.split_once("END:PARTICIPANT\r\n").unwrap();
        assert!(component.contains(&format!("{line}\r\n")), "{back}");
    }
}

/// The value of an occurrence is checked like that of the series.
#[test]
fn ical_priority_of_an_override() {
    let (entry, back) = from_ical(
        "VEVENT",
        "PRIORITY:5\nRRULE:FREQ=DAILY;COUNT=3\nEND:VEVENT\nBEGIN:VEVENT\nUID:a\n\
         RECURRENCE-ID:20260102T090000Z\nDTSTART:20260102T090000Z\nPRIORITY:10",
    );
    let patch = &entry["recurrenceOverrides"]["2026-01-02T09:00:00"];
    assert_ne!(patch["priority"], json!(10), "{entry:#}");
    assert_eq!(back.matches("\r\nPRIORITY:5\r\n").count(), 1, "{back}");
    assert_eq!(back.matches("\r\nPRIORITY:10\r\n").count(), 1, "{back}");
}

#[test]
fn json_priority() {
    for typ in ["Event", "Task"] {
        check_json(typ, "PRIORITY", "priority", &[0, 9], &[-1, 10]);
    }
}

#[test]
fn json_sequence() {
    for typ in ["Event", "Task"] {
        check_json(
            typ,
            "SEQUENCE",
            "sequence",
            &[0, i32::MAX.into()],
            &[-1, TOO_LARGE],
        );
    }
}

#[test]
fn json_percent_complete() {
    check_json(
        "Task",
        "PERCENT-COMPLETE",
        "percentComplete",
        &[0, 100],
        &[-1, 101, 200],
    );
}

#[test]
fn json_participant_percent_complete() {
    for value in [-1, 200] {
        let (text, back) = from_json(json!({
            "@type": "Task", "uid": "a", "start": "2026-01-01T09:00:00",
            "participants": {"p1": {
                "@type": "Participant", "calendarAddress": "mailto:a@example.com",
                "percentComplete": value
            }}
        }));
        assert!(!text.contains("\r\nPERCENT-COMPLETE"), "{text}");
        let unfolded = text.replace("\r\n ", "");
        let jsprop = format!("JSPTR=participants/p1/percentComplete:{value}\r\n");
        assert!(unfolded.contains(&jsprop), "{text}");
        assert_eq!(
            back["participants"]["p1"]["percentComplete"],
            json!(value),
            "{back:#}"
        );
    }
}
