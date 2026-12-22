/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! Pins the serde form (as JSON) of the parsed corpus, which users persist
//! and exchange: renaming a variant or a field, or changing how an enum is
//! tagged, fails this test.

#![cfg(feature = "serde")]

#[path = "layout/corpus.rs"]
mod corpus;

use calcard_next::{icalendar::ICalendar, vcard::VCard};
use corpus::Parsed;

fn json(parsed: &Parsed) -> Vec<u8> {
    match parsed {
        Parsed::ICalendar(ical) => serde_json::to_vec(ical),
        Parsed::VCard(vcard) => serde_json::to_vec(vcard),
    }
    .expect("serializes")
}

#[test]
fn serialized_json_is_pinned() {
    corpus::check_golden("serde_layout.txt", &corpus::pin(json));
}

#[test]
fn serialized_json_reads_back() {
    for (name, parsed) in corpus::corpus() {
        for item in &parsed {
            let bytes = json(item);
            match item {
                Parsed::ICalendar(ical) => {
                    let back: ICalendar = serde_json::from_slice(&bytes).expect("deserializes");
                    assert_eq!(&back, ical, "{name}");
                }
                Parsed::VCard(vcard) => {
                    let back: VCard = serde_json::from_slice(&bytes).expect("deserializes");
                    assert_eq!(&back, vcard, "{name}");
                }
            }
        }
    }
}
