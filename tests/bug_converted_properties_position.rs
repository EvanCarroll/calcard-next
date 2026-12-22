/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! An entry of `iCalendar/convertedProperties` belongs to the property its
//! pointer names: the pointer is matched from its start, not by any of its
//! parts. A part with an escaped `/` (`~1`) is one part.

#![cfg(feature = "js")]

use calcard_next::{icalendar::ICalendar, jscalendar::JSCalendar};

fn convert(json: &str) -> String {
    JSCalendar::<String, String>::parse(json)
        .expect("valid JSCalendar")
        .into_icalendar()
        .expect("converts")
        .to_string()
        .replace("\r\n", "\n")
}

/// `alerts/a/title` is not the `title` of the event.
#[test]
fn a_nested_pointer_is_not_the_property_of_its_last_part() {
    let ical = convert(
        r#"{"@type": "Event", "version": "2.0", "uid": "u", "title": "T",
            "start": "2026-01-01T00:00:00",
            "iCalendar": {"convertedProperties": {
                "alerts/a/title": {"parameters": {"x-p": "1"}}}}}"#,
    );
    assert!(ical.contains("\nSUMMARY:T\n"), "{ical}");
    assert!(!ical.contains("X-P"), "{ical}");
}

/// The pointer of the property itself still restores its parameters.
#[test]
fn the_pointer_of_a_property_restores_its_parameters() {
    let ical = convert(
        r#"{"@type": "Event", "version": "2.0", "uid": "u", "title": "T",
            "start": "2026-01-01T00:00:00",
            "iCalendar": {"convertedProperties": {
                "alerts/a/title": {"parameters": {"x-p": "1"}},
                "title": {"parameters": {"x-q": "2"}}}}}"#,
    );
    assert!(ical.contains("\nSUMMARY;X-Q=2:T\n"), "{ical}");
    assert!(!ical.contains("X-P"), "{ical}");
}

/// The id of a map entry is the part right after the name of the map.
#[test]
fn an_id_is_matched_after_the_name_of_its_map() {
    let ical = convert(
        r#"{"@type": "Event", "version": "2.0", "uid": "u",
            "start": "2026-01-01T00:00:00",
            "links": {
                "a": {"@type": "Link", "href": "https://example.com/a"},
                "b": {"@type": "Link", "href": "https://example.com/b"}},
            "iCalendar": {"convertedProperties": {
                "links/b/href": {"parameters": {"x-b": "1"}},
                "links/c/a": {"parameters": {"x-c": "1"}}}}}"#,
    );
    assert!(
        ical.contains("\nLINK;X-B=1;JSID=b:https://example.com/b\n"),
        "{ical}"
    );
    assert!(
        ical.contains("\nLINK;JSID=a:https://example.com/a\n"),
        "{ical}"
    );
    assert!(!ical.contains("X-C"), "{ical}");
}

/// The UID of a RELATED-TO is the key of its relation, whose pointer
/// escapes the `/` of a UID that is a URI.
#[test]
fn an_id_with_a_slash_keeps_its_parameters() {
    let ical = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:u\r\n\
        DTSTART:20260101T000000Z\r\nRELATED-TO;X-A=1:http://example.com/a\r\n\
        RELATED-TO;X-B=1:plain\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let converted = ICalendar::parse(ical)
        .expect("parses")
        .into_jscalendar::<String, String>()
        .expect("converts");
    let json = converted.to_string_pretty();
    assert!(json.contains("relatedTo/http:~1~1example.com~1a"), "{json}");

    for ical in [
        converted.into_icalendar().expect("converts").to_string(),
        convert(&json),
    ] {
        let ical = ical.replace("\r\n", "\n");
        assert!(
            ical.contains("\nRELATED-TO;X-A=1:http://example.com/a\n"),
            "{ical}"
        );
        assert!(ical.contains("\nRELATED-TO;X-B=1:plain\n"), "{ical}");
    }
}
