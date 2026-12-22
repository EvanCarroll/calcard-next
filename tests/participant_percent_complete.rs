/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The "percentComplete" of a Participant converts to the PERCENT-COMPLETE
//! of its PARTICIPANT component, and back.

#![cfg(feature = "jmap")]

use calcard_next::jscalendar::JSCalendar;
use serde_json::{Value, json};

#[test]
fn a_participant_percent_complete_converts_back() {
    let source = r#"{"@type": "Group", "version": "2.0", "entries": [{
        "@type": "Task", "uid": "a", "start": "2026-01-01T09:00:00", "percentComplete": 10,
        "participants": {
            "p1": {
                "@type": "Participant", "calendarAddress": "mailto:a@example.com",
                "percentComplete": 40
            }
        }
    }]}"#;
    let ical = JSCalendar::<String, String>::parse(source)
        .unwrap()
        .into_icalendar()
        .unwrap();
    let text = ical.to_string();
    assert!(
        text.contains("BEGIN:PARTICIPANT\r\nPERCENT-COMPLETE:40\r\n"),
        "{text}"
    );

    let back = ical.into_jscalendar::<String, String>().unwrap();
    let back: Value = serde_json::from_str(&back.to_string_pretty()).unwrap();
    let task = &back["entries"][0];
    assert_eq!(task["percentComplete"], json!(10));
    assert_eq!(task["participants"]["p1"]["percentComplete"], json!(40));
}
