/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The parameters of the STATUS of a VTODO, which converts to the "progress"
//! of a Task, are kept when it converts back.

#![cfg(feature = "js")]

use calcard_next::{icalendar::ICalendar, jscalendar::JSCalendar};
use serde_json::{Value, json};

/// Converts a VTODO with the STATUS line to JSCalendar and back, and returns
/// the "progress" of the Task and the STATUS lines that come back.
fn round_trip(status: &str) -> (Value, Vec<String>) {
    let source = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//EN\r\nBEGIN:VTODO\r\n\
         UID:a\r\nDTSTAMP:20260101T000000Z\r\n{status}\r\nEND:VTODO\r\nEND:VCALENDAR\r\n"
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
        .to_string();
    let lines = text
        .lines()
        .filter(|line| line.starts_with("STATUS"))
        .map(str::to_string)
        .collect();
    (value["entries"][0]["progress"].clone(), lines)
}

#[test]
fn an_unregistered_todo_status_keeps_its_parameters() {
    let line = "STATUS;X-FOO=bar:CUSTOM";
    let (progress, lines) = round_trip(line);
    assert_eq!(progress, json!("CUSTOM"));
    assert_eq!(lines, [line]);
}

#[test]
fn a_todo_status_that_is_not_a_progress_keeps_its_parameters() {
    let line = "STATUS;X-FOO=bar:TENTATIVE";
    let (progress, lines) = round_trip(line);
    assert_eq!(progress, Value::Null);
    assert_eq!(lines, [line]);
}

#[test]
fn a_registered_todo_status_keeps_its_parameters() {
    let line = "STATUS;X-FOO=bar:IN-PROCESS";
    let (progress, lines) = round_trip(line);
    assert_eq!(progress, json!("in-process"));
    assert_eq!(lines, [line]);
}
