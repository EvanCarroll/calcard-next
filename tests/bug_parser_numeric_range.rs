/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! A number that does not fit the value it is parsed into is not turned into
//! another number: a recurrence rule with such a part is kept as text, as a
//! rule with any other invalid part is, and so is such a `PREF` or `INDEX`.

use calcard_next::{
    Entry, Parser,
    icalendar::{ICalendarProperty, ICalendarValue},
    vcard::{VCardParameterName, VCardParameterValue, VCardProperty},
};

fn rrule(rule: &str, strict: bool) -> ICalendarValue {
    let ics = format!(
        "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:1\r\nDTSTART:20260105T090000Z\r\n\
         RRULE:{rule}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    );
    let mut parser = Parser::new(&ics);
    if strict {
        parser = parser.strict();
    }
    let Entry::ICalendar(ical) = parser.entry() else {
        panic!("expected a calendar for {rule}");
    };
    ical.components[1]
        .property(&ICalendarProperty::Rrule)
        .expect("RRULE")
        .values[0]
        .clone()
}

fn assert_text(rule: &str) {
    for strict in [false, true] {
        assert_eq!(
            rrule(rule, strict),
            ICalendarValue::Text(rule.to_string()),
            "{rule} (strict: {strict})"
        );
    }
}

#[test]
fn a_rule_part_out_of_range_keeps_the_rule_as_text() {
    for rule in [
        // Was COUNT=5.
        "FREQ=DAILY;COUNT=-5",
        // Was COUNT=1.
        "FREQ=DAILY;COUNT=4294967297",
        // Was INTERVAL=2.
        "FREQ=DAILY;INTERVAL=-2",
        "FREQ=DAILY;INTERVAL=65538",
        // Were 5, and 44 (300 modulo 256).
        "FREQ=DAILY;BYSECOND=-5",
        "FREQ=DAILY;BYHOUR=300",
        "FREQ=MONTHLY;BYMONTHDAY=300",
        "FREQ=YEARLY;BYWEEKNO=-200",
        "FREQ=YEARLY;BYYEARDAY=70000",
        "FREQ=MONTHLY;BYDAY=MO;BYSETPOS=4294967297",
    ] {
        assert_text(rule);
    }
}

#[test]
fn a_rule_part_in_range_is_parsed() {
    for strict in [false, true] {
        let ICalendarValue::RecurrenceRule(rule) = rrule(
            "FREQ=MONTHLY;COUNT=5;INTERVAL=2;BYMONTHDAY=-1,15;BYHOUR=9;BYSETPOS=-1",
            strict,
        ) else {
            panic!("expected a rule");
        };
        assert_eq!(rule.count, Some(5));
        assert_eq!(rule.interval, Some(2));
        assert_eq!(rule.bymonthday, [-1, 15]);
        assert_eq!(rule.byhour, [9]);
        assert_eq!(rule.bysetpos, [-1]);
    }
}

#[test]
fn a_rule_part_that_is_not_a_value_keeps_the_rule_as_text() {
    // A strict parser dropped the part and kept the rest of the rule.
    assert_text("FREQ=DAILY;COUNT=abc");
    assert_text("FREQ=DAILY;WKST=XX");
}

fn first_param(vcf: &str, name: VCardParameterName) -> VCardParameterValue {
    let Entry::VCard(vcard) = Parser::new(vcf).entry() else {
        panic!("expected a vCard");
    };
    vcard
        .property(&VCardProperty::Tel)
        .expect("TEL")
        .params
        .iter()
        .find(|param| param.name == name)
        .expect("parameter")
        .value
        .clone()
}

#[test]
fn a_pref_or_index_out_of_range_is_kept_as_text() {
    for (param, name) in [
        ("PREF", VCardParameterName::Pref),
        ("INDEX", VCardParameterName::Index),
    ] {
        // Were 1, and 4294967295.
        for value in ["4294967297", "-1"] {
            let vcf = format!(
                "BEGIN:VCARD\r\nVERSION:4.0\r\nTEL;{param}={value}:tel:+1-555-555-5555\r\nEND:VCARD\r\n"
            );
            assert_eq!(
                first_param(&vcf, name.clone()),
                VCardParameterValue::Text(value.to_string()),
                "{param}={value}"
            );
        }
        let vcf = format!(
            "BEGIN:VCARD\r\nVERSION:4.0\r\nTEL;{param}=2:tel:+1-555-555-5555\r\nEND:VCARD\r\n"
        );
        assert_eq!(
            first_param(&vcf, name),
            VCardParameterValue::Integer(2),
            "{param}=2"
        );
    }
}
