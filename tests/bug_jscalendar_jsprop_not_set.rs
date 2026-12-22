/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! A JSPROP whose value cannot be set on the object of its component, or
//! with which the object would have an `@type` that does not fit its
//! position, is a property that did not convert: it is kept as it is, it is
//! reported, and the object converts back.

#![cfg(feature = "js")]

use calcard_next::{
    diagnostic::{DiagnosticKind, Location},
    icalendar::ICalendar,
    jscalendar::{JSCalendar, import::JSCalendarConversionOptions},
};

fn calendar(lines: &str) -> ICalendar {
    ICalendar::parse(format!(
        "BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VEVENT\nUID:u\n\
         DTSTART:20260101T000000Z\nSUMMARY:s\n{lines}END:VEVENT\nEND:VCALENDAR\n"
    ))
    .expect("parses")
}

fn convert(lines: &str) -> JSCalendar<'static, String, String> {
    calendar(lines).into_jscalendar().expect("converts")
}

fn back(lines: &str) -> String {
    convert(lines)
        .into_icalendar()
        .expect("converts back")
        .to_string()
        .replace("\r\n", "\n")
}

/// A Link is not a Location: the calendar still converts back, with the
/// JSPROP it had.
#[test]
fn a_value_of_the_wrong_type_is_not_set() {
    let jsprop = "JSPROP;JSPTR=locations/x:{\"@type\":\"Link\"\\,\"href\":\"h\"}\n";
    let json = convert(jsprop).to_string_pretty();
    assert!(!json.contains("\"locations\""), "{json}");

    let ical = back(jsprop);
    assert!(ical.contains(&format!("\n{jsprop}")), "{ical}");
}

/// `title` is a string, so nothing can be set in it. The JSPROP is not lost.
#[test]
fn a_value_with_something_in_its_way_is_kept() {
    let jsprop = "JSPROP;JSPTR=title/x:1\n";
    let ical = back(jsprop);
    assert!(ical.contains("\nSUMMARY:s\n"), "{ical}");
    assert!(ical.contains(&format!("\n{jsprop}")), "{ical}");
}

/// The values that can be set are, next to one that cannot.
#[test]
fn the_other_values_are_set() {
    let lines = "JSPROP;JSPTR=locations/x:{\"@type\":\"Participant\"}\n\
                 JSPROP;JSPTR=\"example.com:foo\":\"bar\"\n";
    let json = convert(lines).to_string_pretty();
    assert!(json.contains("\"example.com:foo\": \"bar\""), "{json}");
    assert!(!json.contains("\"locations\""), "{json}");
}

/// What is not set is reported at its entry.
#[test]
fn a_value_that_is_not_set_is_reported() {
    let (_, report) = calendar("JSPROP;JSPTR=title/x:1\n")
        .into_jscalendar_with_report::<String, String>(JSCalendarConversionOptions::default())
        .expect("converts");
    assert!(
        report.iter().any(|diagnostic| {
            diagnostic.kind == DiagnosticKind::NotConverted
                && diagnostic.property == "JSPROP"
                && diagnostic.location
                    == Location::ICalendar {
                        component: 1,
                        entry: Some(3),
                    }
        }),
        "{report:?}"
    );
}
