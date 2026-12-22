/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! A number that a conversion creates from a signed integer equals the same
//! number parsed from JSON text.

#![cfg(feature = "js")]

use calcard_next::{
    icalendar::ICalendar,
    jscalendar::{JSCalendar, JSCalendarProperty},
    json::Key,
};

#[test]
fn converted_recurrence_rule_equals_the_parsed_one() {
    let ical = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n\
        BEGIN:VEVENT\r\nUID:s\r\nDTSTAMP:20260101T000000Z\r\nDTSTART:20260105T090000\r\n\
        RRULE:FREQ=YEARLY;BYDAY=1MO,-1FR;BYMONTHDAY=1,-1;BYYEARDAY=5,-5;BYWEEKNO=2,-2;\
        BYSETPOS=1,-1\r\n\
        END:VEVENT\r\nEND:VCALENDAR\r\n";
    let converted = ICalendar::parse(ical)
        .expect("parses")
        .into_jscalendar::<String, String>()
        .expect("converts");
    let text = converted.to_string_pretty();
    let parsed = JSCalendar::<String, String>::parse(&text).expect("valid JSCalendar");

    let key = |property| Key::Property(property);
    let rule = |calendar: &JSCalendar<'_, String, String>, property| {
        calendar
            .as_value()
            .as_object()
            .and_then(|group| group.get(&key(JSCalendarProperty::Entries)))
            .and_then(|entries| entries.as_array())
            .and_then(|entries| entries.first())
            .and_then(|event| event.as_object())
            .and_then(|event| event.get(&key(JSCalendarProperty::RecurrenceRule)))
            .and_then(|rule| rule.as_object())
            .and_then(|rule| rule.get(&key(property)))
            .cloned()
            .map(|value| value.into_owned())
            .expect("property of the recurrence rule")
    };

    for property in [
        JSCalendarProperty::ByDay,
        JSCalendarProperty::ByMonthDay,
        JSCalendarProperty::ByYearDay,
        JSCalendarProperty::ByWeekNo,
        JSCalendarProperty::BySetPosition,
    ] {
        let converted = rule(&converted, property.clone());
        let parsed = rule(&parsed, property);
        assert!(converted == parsed, "{converted:?} != {parsed:?}");
    }
}
