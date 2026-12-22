/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! A LOCATION whose DERIVED parameter is TRUE does not convert to a
//! Location: it names the main one of the VLOCATION components
//! (draft-ietf-calext-jscalendar-icalendar, Section 2.3.25), and is kept if
//! it names none. No parameter is lost on the way back.

#![cfg(feature = "js")]

use calcard_next::{icalendar::ICalendar, jscalendar::JSCalendar};
use serde_json::{Value, json};

const FRED: &str = "BEGIN:VLOCATION\r\nJSID:fred\r\nNAME:Fred's Bar\r\nLOCATION-TYPE:bar\r\n\
                    END:VLOCATION\r\n";
const PARKING: &str = "BEGIN:VLOCATION\r\nJSID:parking\r\nNAME:XYZ Parking\r\n\
                       LOCATION-TYPE:parking\r\nEND:VLOCATION\r\n";

/// The Event a VEVENT with these properties and components converts to.
fn event(content: &str) -> Value {
    let source = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//EN\r\nBEGIN:VEVENT\r\n\
         UID:a\r\nDTSTAMP:20260101T000000Z\r\nDTSTART:20260101T000000Z\r\n{content}\
         END:VEVENT\r\nEND:VCALENDAR\r\n"
    );
    let json = ICalendar::parse(source.as_str())
        .unwrap()
        .into_jscalendar::<String, String>()
        .unwrap()
        .to_string_pretty();
    let value: Value = serde_json::from_str(&json).unwrap();
    value["entries"][0].clone()
}

/// The lines of the iCalendar `event` converts to that start with `name`.
fn lines(event: &Value, name: &str) -> Vec<String> {
    JSCalendar::<String, String>::parse(&event.to_string())
        .unwrap()
        .into_icalendar()
        .unwrap()
        .to_string()
        .replace("\r\n ", "")
        .lines()
        .filter(|line| line.starts_with(name))
        .map(str::to_string)
        .collect()
}

#[test]
fn a_derived_location_without_vlocation_is_kept() {
    let line = "LOCATION;DERIVED=TRUE:Room";
    let event = event(&format!("{line}\r\n"));
    assert_eq!(event.get("locations"), None, "{event:#}");
    assert_eq!(lines(&event, "LOCATION"), [line]);
}

#[test]
fn a_location_that_is_not_derived_keeps_the_parameter() {
    for line in [
        "LOCATION;DERIVED=FALSE:Room",
        "LOCATION;DERIVED=maybe:Room",
        "LOCATION;DERIVED=FALSE;X-FOO=bar:Room",
    ] {
        let event = event(&format!("{line}\r\n"));
        let locations = event["locations"].as_object().unwrap();
        assert_eq!(locations.len(), 1, "{event:#}");
        assert_eq!(lines(&event, "LOCATION"), [line]);
    }
}

#[test]
fn a_derived_location_is_the_vlocation_with_its_name() {
    for (components, keys) in [
        (FRED.to_string(), vec!["fred"]),
        (format!("{PARKING}{FRED}"), vec!["fred", "parking"]),
    ] {
        let event = event(&format!("LOCATION;DERIVED=TRUE:Fred's Bar\r\n{components}"));
        let mut found = event["locations"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>();
        found.sort();
        assert_eq!(found, keys, "{event:#}");
        assert_eq!(event["mainLocationId"], json!("fred"));
        assert_eq!(
            lines(&event, "LOCATION;"),
            ["LOCATION;JSID=fred;DERIVED=TRUE:Fred's Bar"]
        );
        assert_eq!(lines(&event, "BEGIN:VLOCATION").len(), keys.len());
    }
}

#[test]
fn a_derived_location_with_a_shared_name_is_the_one_of_its_jsid() {
    let other = FRED.replace("JSID:fred", "JSID:other");
    let event = event(&format!(
        "LOCATION;JSID=other;DERIVED=TRUE:Fred's Bar\r\n{FRED}{other}"
    ));
    assert_eq!(event["mainLocationId"], json!("other"), "{event:#}");
}

#[test]
fn a_derived_location_keeps_its_other_parameters() {
    let event = event(&format!(
        "LOCATION;DERIVED=TRUE;X-FOO=bar:Fred's Bar\r\n{PARKING}{FRED}"
    ));
    assert_eq!(
        lines(&event, "LOCATION;"),
        ["LOCATION;JSID=fred;DERIVED=TRUE;X-FOO=bar:Fred's Bar"]
    );
}

#[test]
fn a_derived_location_that_names_no_vlocation_is_kept() {
    let line = "LOCATION;DERIVED=TRUE;JSID=fred:Fred's Bar\\, Main Street";
    let event = event(&format!("{line}\r\n{FRED}"));
    assert_eq!(event["locations"]["fred"]["name"], json!("Fred's Bar"));
    assert_eq!(event.get("mainLocationId"), None, "{event:#}");
    assert_eq!(lines(&event, "LOCATION;"), [line]);
}

/// LOCATION is derived if, and only if, a VLOCATION has its name too.
#[test]
fn a_main_location_without_vlocation_is_not_derived() {
    let event = json!({
        "@type": "Event",
        "uid": "a",
        "updated": "2026-01-01T00:00:00Z",
        "start": "2026-01-01T00:00:00",
        "mainLocationId": "room",
        "locations": {
            "room": {"@type": "Location", "name": "Room"},
            "parking": {"@type": "Location", "name": "Parking"},
        },
    });
    assert_eq!(lines(&event, "LOCATION"), ["LOCATION;JSID=room:Room"]);
}

#[test]
fn an_rsvp_that_is_no_boolean_is_kept() {
    let event = event("ATTENDEE;RSVP=maybe:mailto:a@example.com\r\n");
    let attendees = lines(&event, "ATTENDEE");
    assert_eq!(attendees.len(), 1);
    assert!(attendees[0].contains("RSVP=maybe"), "{attendees:?}");
}
