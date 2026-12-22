/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! A STATUS with a value that is not registered converts to the "status" of
//! an Event and the "progress" of a Task. A Group has neither property, so
//! the STATUS of a VCALENDAR stays an iCalendar property.

#![cfg(feature = "js")]

use calcard_next::{icalendar::ICalendar, jscalendar::JSCalendar};
use serde_json::{Value, json};

fn to_jscalendar(source: &str) -> (Value, String) {
    let source = source.replace('\n', "\r\n");
    let js: JSCalendar<'_, String, String> = ICalendar::parse(&source)
        .unwrap()
        .into_jscalendar()
        .unwrap();
    let json = serde_json::from_str(&js.to_string_pretty()).unwrap();
    let back = js.into_icalendar().unwrap().to_string();
    (json, back)
}

#[test]
fn a_custom_event_status_converts_to_status() {
    let (group, back) = to_jscalendar(
        "BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VEVENT\nUID:a\nDTSTART:20260101T090000Z\n\
         STATUS:CUSTOM\nEND:VEVENT\nEND:VCALENDAR\n",
    );
    let event = &group["entries"][0];
    assert_eq!(event["status"], json!("CUSTOM"), "{group:#}");
    assert!(!group.to_string().contains("[\"status\""), "{group:#}");
    assert_eq!(back.matches("STATUS:CUSTOM\r\n").count(), 1, "{back}");
}

#[test]
fn a_custom_task_status_converts_to_progress() {
    let (group, _) = to_jscalendar(
        "BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VTODO\nUID:a\nDTSTART:20260101T090000Z\n\
         STATUS:CUSTOM\nEND:VTODO\nEND:VCALENDAR\n",
    );
    let task = &group["entries"][0];
    assert_eq!(task["progress"], json!("CUSTOM"), "{group:#}");
    assert_eq!(task.get("status"), None, "{group:#}");
}

#[test]
fn a_calendar_status_is_not_a_group_property() {
    for status in ["CUSTOM", "CONFIRMED"] {
        let (group, back) = to_jscalendar(&format!(
            "BEGIN:VCALENDAR\nVERSION:2.0\nSTATUS:{status}\nBEGIN:VEVENT\nUID:a\n\
             DTSTART:20260101T090000Z\nEND:VEVENT\nEND:VCALENDAR\n",
        ));
        assert_eq!(group.get("status"), None, "{group:#}");
        let properties = group["iCalendar"]["properties"].as_array().unwrap();
        assert!(
            properties
                .iter()
                .any(|property| property[0] == "status" && property[3] == status),
            "{group:#}"
        );
        let status = format!("VERSION:2.0\r\nSTATUS:{status}\r\n");
        assert!(back.contains(&status), "{back}");
    }
}
