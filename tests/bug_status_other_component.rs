/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! "status" is a property of an Event and "progress" of a Task. A STATUS
//! registered for another component has no value in either, and neither
//! property has an iCalendar form on the other type of object.

#![cfg(feature = "js")]

use calcard_next::{icalendar::ICalendar, jscalendar::JSCalendar};
use serde_json::{Value, json};

/// Converts a component with the STATUS line, and returns its object and the
/// iCalendar data the object converts back to.
fn import(component: &str, status: &str) -> (Value, String) {
    let source = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//EN\r\nBEGIN:{component}\r\n\
         UID:a\r\nDTSTAMP:20260101T000000Z\r\n{status}\r\nEND:{component}\r\nEND:VCALENDAR\r\n"
    );
    let json = ICalendar::parse(source.as_str())
        .unwrap()
        .into_jscalendar::<String, String>()
        .unwrap()
        .to_string_pretty();
    let group: Value = serde_json::from_str(&json).unwrap();
    (group["entries"][0].clone(), to_icalendar(&json))
}

fn to_icalendar(json: &str) -> String {
    JSCalendar::<String, String>::parse(json)
        .unwrap()
        .into_icalendar()
        .unwrap()
        .to_string()
}

/// Converts an object with the member to iCalendar and back, and returns the
/// iCalendar data and the object that comes back.
fn export(typ: &str, member: &str, value: &str) -> (String, Value) {
    let object =
        json!({"@type": typ, "uid": "a", "updated": "2026-01-01T00:00:00Z", member: value});
    let ical = to_icalendar(&object.to_string());
    let back = ICalendar::parse(ical.as_str())
        .unwrap()
        .into_jscalendar::<String, String>()
        .unwrap()
        .to_string_pretty();
    let back: Value = serde_json::from_str(&back).unwrap();
    (ical, back["entries"][0].clone())
}

fn assert_kept(component: &str, member: &str, values: &[&str]) {
    for value in values {
        for line in [
            format!("STATUS:{value}"),
            format!("STATUS;X-FOO=bar:{value}"),
        ] {
            let (object, back) = import(component, &line);
            assert_eq!(object.get(member), None, "{line}: {object:#}");
            let properties = object["iCalendar"]["properties"].as_array().unwrap();
            assert!(
                properties
                    .iter()
                    .any(|property| property[0] == "status" && property[3] == *value),
                "{line}: {object:#}"
            );
            assert_eq!(back.matches("STATUS").count(), 1, "{back}");
            assert!(back.contains(&format!("\r\n{line}\r\n")), "{back}");
        }
    }
}

fn assert_jsprop(typ: &str, member: &str, value: &str) {
    let (ical, back) = export(typ, member, value);
    assert!(!ical.contains("\nSTATUS"), "{ical}");
    assert!(
        ical.contains(&format!("JSPROP;JSPTR={member}:\"{value}\"\r\n")),
        "{ical}"
    );
    assert_eq!(back[member], json!(value), "{back:#}");
}

#[test]
fn an_event_status_of_another_component_is_kept_as_a_property() {
    assert_kept(
        "VEVENT",
        "status",
        &[
            "DRAFT",
            "FINAL",
            "NEEDS-ACTION",
            "COMPLETED",
            "IN-PROCESS",
            "FAILED",
            "PENDING",
        ],
    );
}

/// PENDING is a VTODO value, but not a value of "progress".
#[test]
fn a_todo_status_that_is_not_a_progress_is_kept_as_a_property() {
    assert_kept(
        "VTODO",
        "progress",
        &["TENTATIVE", "CONFIRMED", "DRAFT", "FINAL", "PENDING"],
    );
}

#[test]
fn the_progress_of_an_event_is_a_jsprop() {
    assert_jsprop("Event", "progress", "example.com:custom");
}

#[test]
fn the_status_of_a_task_is_a_jsprop() {
    assert_jsprop("Task", "status", "example.com:custom");
}

/// A task value in the "status" of an Event, or an event value in the
/// "progress" of a Task, would be a STATUS the component does not have.
#[test]
fn a_value_of_the_other_type_is_a_jsprop() {
    assert_jsprop("Event", "status", "completed");
    assert_jsprop("Event", "status", "draft");
    assert_jsprop("Task", "progress", "tentative");
    assert_jsprop("Task", "progress", "pending");
}

#[test]
fn values_of_the_type_still_convert() {
    for (typ, member, value, line) in [
        ("Event", "status", "tentative", "STATUS:TENTATIVE"),
        ("Task", "progress", "in-process", "STATUS:IN-PROCESS"),
        ("Event", "status", "example.com:x", "STATUS:example.com:x"),
        ("Task", "progress", "example.com:x", "STATUS:example.com:x"),
    ] {
        let (ical, back) = export(typ, member, value);
        assert!(ical.contains(&format!("\r\n{line}\r\n")), "{ical}");
        assert_eq!(back[member], json!(value), "{back:#}");
    }
}
