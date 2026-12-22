/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! Pins the archived (rkyv) bytes of the parsed corpus. Users persist
//! archived calendars and cards, so the archived layout of every type must
//! not change: reordering the variants of an enum or the fields of a struct,
//! or changing a `repr`, fails this test.

#![cfg(feature = "rkyv")]

#[path = "layout/corpus.rs"]
mod corpus;

use corpus::Parsed;

fn archive(parsed: &Parsed) -> Vec<u8> {
    match parsed {
        Parsed::ICalendar(ical) => rkyv::to_bytes::<rkyv::rancor::Error>(ical),
        Parsed::VCard(vcard) => rkyv::to_bytes::<rkyv::rancor::Error>(vcard),
    }
    .expect("archives")
    .to_vec()
}

#[test]
fn archived_bytes_are_pinned() {
    let pinned = corpus::pin(archive);
    assert_eq!(pinned, corpus::pin(archive), "archiving is deterministic");
    corpus::check_golden("rkyv_layout.txt", &pinned);
}
