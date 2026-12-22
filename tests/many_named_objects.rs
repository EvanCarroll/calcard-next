/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The objects of a map that holds many are found by the hash of their
//! key: they are the objects that a search gives, in the same order.

#![cfg(feature = "js")]

use calcard_next::{icalendar::ICalendar, json::Key, vcard::VCard};

/// An ATTENDEE that repeats an address is the participant of the first one,
/// among many.
#[test]
fn a_repeated_participant_is_one_object() {
    let mut ical = String::from(
        "BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VEVENT\nUID:u\nDTSTART:20260101T000000Z\n",
    );
    for n in 0..60 {
        ical.push_str(&format!("ATTENDEE;CN=P{n}:mailto:p{n}@example.com\n"));
    }
    for n in (0..60).step_by(7) {
        ical.push_str(&format!(
            "ATTENDEE;PARTSTAT=ACCEPTED:mailto:p{n}@example.com\n"
        ));
    }
    ical.push_str("END:VEVENT\nEND:VCALENDAR\n");

    let group = ICalendar::parse(&ical)
        .expect("parses")
        .into_jscalendar::<String, String>()
        .expect("converts");
    let json: serde_json::Value = serde_json::from_str(&group.to_string_pretty()).expect("is JSON");
    let participants = json["entries"][0]["participants"]
        .as_object()
        .expect("has participants");
    assert_eq!(participants.len(), 60);
    for n in 0..60 {
        let name = format!("P{n}");
        let participant = participants
            .values()
            .find(|participant| participant["name"] == name.as_str())
            .expect("has the participant");
        assert_eq!(
            participant["participationStatus"] == "accepted",
            n % 7 == 0,
            "{n}"
        );
    }

    let back = group.into_icalendar().expect("converts back").to_string();
    assert_eq!(back.matches("\r\nATTENDEE").count(), 60, "{back}");
}

/// A PROP-ID that is taken gets the position of its object added to it,
/// among many.
#[test]
fn a_taken_key_is_made_unique() {
    let mut vcard = String::from("BEGIN:VCARD\nVERSION:4.0\nFN:x\n");
    for n in 0..40 {
        vcard.push_str(&format!("TEL;PROP-ID=p{}:+{n}\n", n % 30));
    }
    vcard.push_str("END:VCARD\n");

    let card = VCard::parse(&vcard)
        .expect("parses")
        .into_jscontact::<String, String>();
    let phones = card
        .as_value()
        .as_object()
        .and_then(|card| card.get(&Key::Borrowed("phones")))
        .and_then(|phones| phones.as_object())
        .expect("has phones");
    let keys = phones
        .keys()
        .map(|key| key.to_cow().into_owned())
        .collect::<Vec<_>>();
    let expected = (0..40)
        .map(|n| {
            if n < 30 {
                format!("p{n}")
            } else {
                format!("p{}-{}", n - 30, n + 1)
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(keys, expected);
}
