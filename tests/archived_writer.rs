/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! A calendar or card and its archived (rkyv) form are written by the same
//! code and read by the same accessors: what one gives, the other gives.

#![cfg(feature = "rkyv")]

#[path = "layout/corpus.rs"]
mod corpus;

use calcard_next::{
    common::{IanaString, timezone::Tz},
    icalendar::{
        ArchivedICalendar, ICalendar, ICalendarComponent, ICalendarComponentType, ICalendarEntry,
        ICalendarParameter, ICalendarParameterName, ICalendarParameterValue, ICalendarProperty,
        ICalendarValue,
    },
    vcard::{ArchivedVCard, VCard, VCardVersion},
};
use corpus::Parsed;

fn with_archived<T>(ical: &ICalendar, check: impl FnOnce(&ArchivedICalendar) -> T) -> T {
    let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(ical).expect("archives");
    check(rkyv::access::<ArchivedICalendar, rkyv::rancor::Error>(&bytes).expect("accesses"))
}

fn with_archived_card<T>(vcard: &VCard, check: impl FnOnce(&ArchivedVCard) -> T) -> T {
    let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(vcard).expect("archives");
    check(rkyv::access::<ArchivedVCard, rkyv::rancor::Error>(&bytes).expect("accesses"))
}

fn check_calendar(name: &str, ical: &ICalendar) {
    with_archived(ical, |archived| {
        assert_eq!(ical.to_string(), archived.to_string(), "{name}");
        assert_eq!(ical.size(), archived.size(), "{name}: size");
        assert!(ical.uids().eq(archived.uids()), "{name}: uids");
        assert_eq!(ical.is_timezone(), archived.is_timezone(), "{name}");
        assert_eq!(
            ical.timezones().map(|tz| tz.timezone()).collect::<Vec<_>>(),
            archived
                .timezones()
                .map(|tz| tz.timezone())
                .collect::<Vec<_>>(),
            "{name}: time zones"
        );

        assert_eq!(ical.components.len(), archived.components.len());
        for (id, (component, archived)) in ical
            .components
            .iter()
            .zip(archived.components.iter())
            .enumerate()
        {
            let at = format!("{name}, component {id}");
            assert_eq!(component.uid(), archived.uid(), "{at}");
            assert_eq!(component.jsid(), archived.jsid(), "{at}");
            assert_eq!(component.is_recurrent(), archived.is_recurrent(), "{at}");
            assert_eq!(
                component.is_recurrence_override(),
                archived.is_recurrence_override(),
                "{at}"
            );
            assert_eq!(
                component.status().map(|v| v.as_str()),
                archived.status().map(|v| v.as_str()),
                "{at}"
            );
            assert_eq!(
                component.transparency().map(|v| v.as_str()),
                archived.transparency().map(|v| v.as_str()),
                "{at}"
            );
            assert_eq!(
                component.component_type.has_time_ranges(),
                archived.component_type.has_time_ranges(),
                "{at}"
            );

            assert_eq!(component.entries.len(), archived.entries.len());
            for (entry, archived) in component.entries.iter().zip(archived.entries.iter()) {
                let at = format!("{at}, {}", entry.name.as_str());
                let mut native_line = String::new();
                let mut archived_line = String::new();
                entry.write_to(&mut native_line).unwrap();
                archived.write_to(&mut archived_line).unwrap();
                assert_eq!(native_line, archived_line, "{at}");

                let mut native_head = String::new();
                let mut archived_head = String::new();
                entry.write_without_value(&mut native_head).unwrap();
                archived.write_without_value(&mut archived_head).unwrap();
                assert_eq!(native_head, archived_head, "{at}");

                assert_eq!(entry.size(), archived.size(), "{at}: size");
                assert_eq!(entry.tz_id(), archived.tz_id(), "{at}");
                assert_eq!(entry.jsid(), archived.jsid(), "{at}");
                assert_eq!(entry.is_derived(), archived.is_derived(), "{at}");
                assert_eq!(
                    entry.calendar_address(),
                    archived.calendar_address(),
                    "{at}"
                );

                for (value, archived) in entry.values.iter().zip(archived.values.iter()) {
                    assert_eq!(value.as_text(), archived.as_text(), "{at}");
                    assert_eq!(value.as_integer(), archived.as_integer(), "{at}");
                    assert_eq!(value.as_boolean(), archived.as_boolean(), "{at}");
                    assert_eq!(value.as_binary(), archived.as_binary(), "{at}");
                    assert_eq!(
                        value.as_float().map(f64::to_bits),
                        archived.as_float().map(f64::to_bits),
                        "{at}"
                    );
                    assert_eq!(
                        value.as_partial_date_time().cloned(),
                        archived.as_partial_date_time().map(|dt| dt.to_native()),
                        "{at}"
                    );
                    assert_eq!(
                        value
                            .as_partial_date_time()
                            .and_then(|dt| dt.to_date_time_with_tz(Tz::UTC)),
                        archived
                            .as_partial_date_time()
                            .and_then(|dt| dt.to_date_time_with_tz(Tz::UTC)),
                        "{at}"
                    );
                    if let (ICalendarValue::Period(period), Some(archived)) = (
                        value,
                        match archived {
                            calcard_next::icalendar::ArchivedICalendarValue::Period(period) => {
                                Some(period)
                            }
                            _ => None,
                        },
                    ) {
                        assert_eq!(
                            period.time_range(Tz::UTC),
                            archived.time_range(Tz::UTC),
                            "{at}"
                        );
                    }
                }
                for (param, archived) in entry.params.iter().zip(archived.params.iter()) {
                    assert_eq!(param.value_text(), archived.value_text(), "{at}");
                    assert_eq!(
                        param.value.as_integer(),
                        archived.value.as_integer(),
                        "{at}"
                    );
                    assert_eq!(param.value.as_bool(), archived.value.as_bool(), "{at}");
                    assert_eq!(param.value.size(), archived.value.size(), "{at}");
                }
            }
        }
    });
}

fn check_card(name: &str, vcard: &VCard) {
    with_archived_card(vcard, |archived| {
        assert_eq!(vcard.to_string(), archived.to_string(), "{name}");
        for version in [VCardVersion::V2_1, VCardVersion::V3_0, VCardVersion::V4_0] {
            let mut native_card = String::new();
            let mut archived_card = String::new();
            vcard.write_to(&mut native_card, version).unwrap();
            archived.write_to(&mut archived_card, version).unwrap();
            assert_eq!(native_card, archived_card, "{name} as {version}");
        }
        assert_eq!(vcard.uid(), archived.uid(), "{name}");
        assert_eq!(vcard.version(), archived.version(), "{name}");
        assert_eq!(vcard.size(), archived.size(), "{name}");

        assert_eq!(vcard.entries.len(), archived.entries.len());
        for (entry, archived) in vcard.entries.iter().zip(archived.entries.iter()) {
            let at = format!("{name}, {}", entry.name.as_str());
            for is_v4 in [false, true] {
                let mut native_line = String::new();
                let mut archived_line = String::new();
                entry.write_to(&mut native_line, is_v4).unwrap();
                archived.write_to(&mut archived_line, is_v4).unwrap();
                assert_eq!(native_line, archived_line, "{at}");

                let mut native_head = String::new();
                let mut archived_head = String::new();
                entry.write_without_value(&mut native_head, is_v4).unwrap();
                archived
                    .write_without_value(&mut archived_head, is_v4)
                    .unwrap();
                assert_eq!(native_head, archived_head, "{at}");
            }
            assert_eq!(entry.language(), archived.language(), "{at}");
            assert_eq!(entry.alt_id(), archived.alt_id(), "{at}");
            assert_eq!(entry.prop_id(), archived.prop_id(), "{at}");
            assert_eq!(entry.phonetic_script(), archived.phonetic_script(), "{at}");
            assert_eq!(entry.size(), archived.size(), "{at}");

            for (value, archived) in entry.values.iter().zip(archived.values.iter()) {
                assert_eq!(value.as_text(), archived.as_text(), "{at}");
                assert_eq!(value.as_integer(), archived.as_integer(), "{at}");
                assert_eq!(value.as_boolean(), archived.as_boolean(), "{at}");
                assert_eq!(
                    value.as_binary().map(|data| data.to_unwrapped_string()),
                    archived.as_binary().map(|data| data.to_unwrapped_string()),
                    "{at}"
                );
                assert_eq!(
                    value.as_partial_date_time().cloned(),
                    archived.as_partial_date_time().map(|dt| dt.to_native()),
                    "{at}"
                );
            }
            for (param, archived) in entry.params.iter().zip(archived.params.iter()) {
                assert_eq!(param.value.as_text(), archived.value.as_text(), "{at}");
                assert_eq!(param.size(), archived.size(), "{at}");
            }
        }
    });
}

#[test]
fn archived_corpus_is_written_and_read_as_the_native_one() {
    let mut calendars = 0;
    let mut cards = 0;
    for (name, parsed) in corpus::corpus() {
        for item in &parsed {
            match item {
                Parsed::ICalendar(ical) => {
                    calendars += 1;
                    check_calendar(&name, ical);
                }
                Parsed::VCard(vcard) => {
                    cards += 1;
                    check_card(&name, vcard);
                }
            }
        }
    }
    assert!(calendars > 300, "{calendars} calendars");
    assert!(cards > 5, "{cards} cards");
}

fn text_entry(name: ICalendarProperty, value: &str) -> ICalendarEntry {
    ICalendarEntry {
        name,
        params: vec![],
        values: vec![ICalendarValue::Text(value.to_string())],
    }
}

/// A calendar no parser gives: its event holds `BEGIN` and `END` among its
/// properties, lists itself, a component that is not there and its parent
/// as children.
fn irregular_calendar() -> ICalendar {
    ICalendar {
        components: vec![
            ICalendarComponent {
                component_type: ICalendarComponentType::VCalendar,
                entries: vec![text_entry(ICalendarProperty::Version, "2.0")],
                component_ids: vec![1, 7, 2],
            },
            ICalendarComponent {
                component_type: ICalendarComponentType::VEvent,
                entries: vec![
                    text_entry(ICalendarProperty::Begin, "VEVENT"),
                    text_entry(ICalendarProperty::Uid, "a"),
                    text_entry(ICalendarProperty::End, "VEVENT"),
                ],
                component_ids: vec![1, 0, 3],
            },
            ICalendarComponent {
                component_type: ICalendarComponentType::VTodo,
                entries: vec![text_entry(ICalendarProperty::Uid, "b")],
                component_ids: vec![],
            },
            ICalendarComponent {
                component_type: ICalendarComponentType::VAlarm,
                entries: vec![],
                component_ids: vec![],
            },
        ],
    }
}

#[test]
fn irregular_calendar_is_written_the_same_by_both() {
    let ical = irregular_calendar();
    let expected = "BEGIN:VCALENDAR\r\n\
                    VERSION:2.0\r\n\
                    BEGIN:VEVENT\r\n\
                    UID:a\r\n\
                    BEGIN:VALARM\r\n\
                    END:VALARM\r\n\
                    END:VEVENT\r\n\
                    BEGIN:VTODO\r\n\
                    UID:b\r\n\
                    END:VTODO\r\n\
                    END:VCALENDAR\r\n";
    assert_eq!(ical.to_string(), expected);
    with_archived(&ical, |archived| assert_eq!(archived.to_string(), expected));
    check_calendar("irregular", &ical);

    let empty = ICalendar { components: vec![] };
    assert_eq!(empty.to_string(), "");
    with_archived(&empty, |archived| assert_eq!(archived.to_string(), ""));
}

#[test]
fn alarms_are_found_in_both() {
    let ical = irregular_calendar();
    let alarms = |ids: Vec<&ICalendarComponentType>| ids.len();
    assert_eq!(
        alarms(ical.alarms_for_id(1).map(|c| &c.component_type).collect()),
        1
    );
    with_archived(&ical, |archived| {
        assert_eq!(archived.alarms_for_id(1).count(), 1);
        assert_eq!(archived.alarms_for_id(0).count(), 0);
        assert_eq!(archived.alarms_for_id(9).count(), 0);
        assert!(
            archived
                .component_by_id(3)
                .is_some_and(|c| c.component_type.is_alarm())
        );
    });
}

#[test]
fn property_is_written_without_its_value() {
    let entry = ICalendarEntry {
        name: ICalendarProperty::Attendee,
        params: vec![ICalendarParameter {
            name: ICalendarParameterName::Cn,
            value: ICalendarParameterValue::Text("A B".to_string()),
        }],
        values: vec![ICalendarValue::Text("mailto:a@example.com".to_string())],
    };
    let mut line = String::new();
    entry.write_without_value(&mut line).unwrap();
    assert_eq!(line, "ATTENDEE;CN=\"A B\":\r\n");

    let mut line = String::new();
    entry.write_to(&mut line).unwrap();
    assert_eq!(line, "ATTENDEE;CN=\"A B\":mailto:a@example.com\r\n");

    let mut parser = calcard_next::Parser::new(
        "BEGIN:VCARD\r\nVERSION:4.0\r\nitem1.TEL;TYPE=work:+1 555\r\nEND:VCARD\r\n",
    );
    let calcard_next::Entry::VCard(vcard) = parser.entry() else {
        panic!("a card");
    };
    let tel = vcard
        .property(&calcard_next::vcard::VCardProperty::Tel)
        .expect("TEL");
    let mut line = String::new();
    tel.write_without_value(&mut line, true).unwrap();
    assert_eq!(line, "item1.TEL;TYPE=WORK:\r\n");
}
