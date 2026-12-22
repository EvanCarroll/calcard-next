/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! Data that made the library panic or never return, or that a debug
//! assertion rejected, is converted or reported as an error.

#![cfg(feature = "js")]

use calcard_next::{
    common::timezone::Tz,
    error::ConvertError,
    icalendar::{ICalendar, ICalendarComponent, ICalendarComponentType},
    jscalendar::{JSCalendar, import::JSCalendarConversionOptions},
};
use jiff::tz::Offset;

fn component(
    component_type: ICalendarComponentType,
    component_ids: Vec<u32>,
) -> ICalendarComponent {
    let mut component = ICalendarComponent::new(component_type);
    component.component_ids = component_ids;
    component
}

fn calendar(components: Vec<ICalendarComponent>) -> ICalendar {
    ICalendar { components }
}

fn convert_error(ical: ICalendar) -> ConvertError {
    let report = ical
        .clone()
        .into_jscalendar_with_report::<String, String>(JSCalendarConversionOptions::default())
        .map(|_| ())
        .unwrap_err();
    let error = ical
        .into_jscalendar::<String, String>()
        .map(|_| ())
        .unwrap_err();
    assert_eq!(report, error);
    error
}

#[test]
fn a_calendar_without_components() {
    let ical = ICalendar::default();
    assert_eq!(ical.to_string(), "");
    assert_eq!(convert_error(ical), ConvertError::MissingComponent(0));
}

#[test]
fn a_missing_component() {
    use ICalendarComponentType::{Other, VCalendar, VEvent};

    // Below the calendar, an event, and a component carried as it is.
    let below_calendar = calendar(vec![component(VCalendar, vec![7])]);
    assert_eq!(
        below_calendar.to_string(),
        "BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n"
    );
    for (ical, id) in [
        (below_calendar, 7),
        (
            calendar(vec![
                component(VCalendar, vec![1]),
                component(VEvent, vec![8]),
            ]),
            8,
        ),
        (
            calendar(vec![
                component(VCalendar, vec![1]),
                component(Other("X-FOO".into()), vec![9]),
            ]),
            9,
        ),
    ] {
        let _ = ical.to_string();
        let error = convert_error(ical);
        assert_eq!(error, ConvertError::MissingComponent(id));
        assert_eq!(
            error.to_string(),
            format!("the calendar has no component {id}")
        );
    }
}

/// Calendars whose components contain themselves: each is written once, and
/// the conversion returns.
fn loops() -> Vec<(ICalendar, &'static str)> {
    use ICalendarComponentType::{VAlarm, VCalendar, VEvent};

    vec![
        (
            calendar(vec![component(VCalendar, vec![0])]),
            "BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n",
        ),
        (
            calendar(vec![
                component(VCalendar, vec![1, 1]),
                component(VEvent, vec![2]),
                component(VAlarm, vec![0, 1, 2]),
            ]),
            "BEGIN:VCALENDAR\r\n\
             BEGIN:VEVENT\r\nBEGIN:VALARM\r\nEND:VALARM\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nBEGIN:VALARM\r\nEND:VALARM\r\nEND:VEVENT\r\n\
             END:VCALENDAR\r\n",
        ),
    ]
}

#[test]
fn a_component_that_contains_itself() {
    for (ical, written) in loops() {
        assert_eq!(ical.to_string(), written);
        let _ = ical.clone().into_jscalendar::<String, String>();
        let _ = ical
            .into_jscalendar_with_report::<String, String>(JSCalendarConversionOptions::default());
    }
}

#[cfg(feature = "rkyv")]
#[test]
fn an_archived_component_that_contains_itself() {
    use calcard_next::icalendar::ArchivedICalendar;

    for (ical, written) in loops() {
        let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(&ical).expect("archives");
        let archived =
            rkyv::access::<ArchivedICalendar, rkyv::rancor::Error>(&bytes).expect("accesses");
        assert_eq!(archived.to_string(), written);
    }
}

#[test]
fn copy_timezones_into_an_empty_calendar() {
    let source = ICalendar::parse(
        "BEGIN:VCALENDAR\r\nBEGIN:VTIMEZONE\r\nTZID:X\r\nBEGIN:STANDARD\r\nEND:STANDARD\r\n\
         BEGIN:DAYLIGHT\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\nEND:VCALENDAR\r\n",
    )
    .unwrap();

    let mut target = calendar(vec![component(ICalendarComponentType::VCalendar, vec![])]);
    target.copy_timezones(&source);
    assert_eq!(target.to_string(), source.to_string());

    let mut empty = ICalendar::default();
    empty.copy_timezones(&source);
    assert_eq!(empty, ICalendar::default());
}

#[test]
fn a_participant_without_an_address_is_kept() {
    let json = r#"{"@type": "Group", "version": "2.0", "entries": [{
        "@type": "Event", "uid": "a", "start": "2026-01-01T09:00:00",
        "participants": {
            "p1": {"@type": "Participant", "name": "Zoe", "roles": {"chair": true, "x-role": true}},
            "p2": {"@type": "Participant"}
        }
    }]}"#;
    let source = JSCalendar::<String, String>::parse(json).unwrap();
    let ical = source.clone().into_icalendar().unwrap();
    let text = ical.to_string();
    assert_eq!(text.matches("JSPROP").count(), 2, "{text}");

    let back = ical.into_jscalendar::<String, String>().unwrap();
    let participants = |json: &str| {
        let json: serde_json::Value = serde_json::from_str(json).unwrap();
        json["entries"][0]["participants"].clone()
    };
    assert_eq!(
        participants(&back.to_string_pretty()),
        participants(&source.to_string_pretty())
    );
}

/// Without a "calendarAddress" there is no ATTENDEE to carry what converts to
/// its parameters, even when the participant has a PARTICIPANT component.
#[test]
fn a_participant_without_an_address_keeps_its_attendee_properties() {
    let json = r#"{"@type": "Group", "version": "2.0", "entries": [{
        "@type": "Event", "uid": "a", "start": "2026-01-01T09:00:00",
        "participants": {
            "p1": {
                "@type": "Participant", "name": "Zoe", "description": "Brings the cake",
                "email": "zoe@example.com", "kind": "individual", "expectReply": true,
                "participationStatus": "declined", "sentBy": "mailto:pa@example.com",
                "roles": {"chair": true, "x-role": true},
                "delegatedTo": "mailto:b@example.com", "delegatedFrom": "mailto:c@example.com",
                "memberOf": {"mailto:team@example.com": true}
            },
            "p2": {
                "@type": "Participant", "percentComplete": 40, "progress": "in-process",
                "roles": {"optional": true}
            }
        }
    }]}"#;
    let source = JSCalendar::<String, String>::parse(json).unwrap();
    let ical = source.clone().into_icalendar().unwrap();
    let text = ical.to_string();
    assert_eq!(text.matches("BEGIN:PARTICIPANT").count(), 2, "{text}");
    assert!(!text.contains("ATTENDEE"), "{text}");

    let back = ical.into_jscalendar::<String, String>().unwrap();
    let participants = |json: &str| {
        let mut json: serde_json::Value = serde_json::from_str(json).unwrap();
        let mut participants = json["entries"][0]["participants"].take();
        for id in ["p1", "p2"] {
            participants[id]
                .as_object_mut()
                .unwrap()
                .remove("iCalendar");
        }
        participants
    };
    assert_eq!(
        participants(&back.to_string_pretty()),
        participants(&source.to_string_pretty())
    );
}

#[test]
fn time_zone_ids_that_are_not_zones() {
    for id in 0..=u16::MAX {
        if let Some(tz) = Tz::from_id(id) {
            assert_eq!(tz.as_id(), if tz == Tz::UTC { Tz::UTC.as_id() } else { id });
        }
    }
    // Offsets the library never builds, but `jiff` allows.
    for seconds in [-93_599, -86_400, 86_400, 93_599] {
        let tz = Tz::Fixed(Offset::from_seconds(seconds).unwrap());
        assert_eq!(Tz::from_id(tz.as_id()), None, "{seconds}");
    }
}
