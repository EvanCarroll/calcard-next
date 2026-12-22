/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! An entry of `vCard/convertedProperties` belongs to the property its
//! pointer names: the pointer is matched from its start, part by part, and
//! not by any of its parts in any place. The id of an object is the part
//! right after the name of its map.

#![cfg(feature = "js")]

use calcard_next::{jscontact::JSContact, vcard::VCard};

fn convert(json: &str) -> String {
    JSContact::<String, String>::parse(json)
        .expect("valid JSContact")
        .into_vcard()
        .to_string()
        .replace("\r\n", "\n")
}

/// vCard to JSContact and back.
fn round_trip(vcard: &str) -> String {
    let card = VCard::parse(vcard)
        .expect("parses")
        .into_jscontact::<String, String>();
    convert(&card.to_string_pretty())
}

/// `relatedTo/x/uid` is not the `uid` of the Card.
#[test]
fn a_nested_pointer_is_not_the_property_of_its_last_part() {
    let vcard = convert(
        r#"{"@type": "Card", "version": "1.0", "uid": "u",
            "vCard": {"convertedProperties": {
                "relatedTo/x/uid": {"parameters": {"x-p": "1"}}}}}"#,
    );
    assert!(vcard.contains("\nUID:u\n"), "{vcard}");
    assert!(!vcard.contains("X-P"), "{vcard}");
}

/// The parts of `nicknames/full/name` are not those of `name/full` in
/// another order.
#[test]
fn the_parts_of_a_pointer_are_matched_in_order() {
    let vcard = convert(
        r#"{"@type": "Card", "version": "1.0", "uid": "u", "name": {"full": "A B"},
            "vCard": {"convertedProperties": {
                "nicknames/full/name": {"parameters": {"x-p": "1"}}}}}"#,
    );
    assert!(vcard.contains("\nFN:A B\n"), "{vcard}");
    assert!(!vcard.contains("X-P"), "{vcard}");

    // The pointer of the property itself still restores its parameters.
    let vcard = convert(
        r#"{"@type": "Card", "version": "1.0", "uid": "u", "name": {"full": "A B"},
            "vCard": {"convertedProperties": {
                "name/full": {"parameters": {"x-q": "2"}},
                "nicknames/full/name": {"parameters": {"x-p": "1"}}}}}"#,
    );
    assert!(vcard.contains("\nFN;X-Q=2:A B\n"), "{vcard}");
    assert!(!vcard.contains("X-P"), "{vcard}");
}

/// A TZ that was a property of its own gets back what was recorded for the
/// time zone of its address, whatever the order of the addresses.
#[test]
fn a_time_zone_is_restored_for_its_own_address() {
    let vcard = round_trip(
        "BEGIN:VCARD\nVERSION:4.0\nFN:x\n\
         adr2.ADR;PROP-ID=b:;;B st;;;;\nadr2.TZ;X-B=1:-0500\n\
         adr1.ADR;PROP-ID=a:;;A st;;;;\nadr1.TZ;X-A=1:-0600\nEND:VCARD\n",
    );
    assert!(vcard.contains("\nadr2.TZ;X-B=1:-0500\n"), "{vcard}");
    assert!(vcard.contains("\nadr1.TZ;X-A=1:-0600\n"), "{vcard}");
}

/// An X-ABLabel is restored for its own object, and what is recorded for a
/// label is not taken for the object itself.
#[test]
fn a_label_is_restored_for_its_own_object() {
    let vcard = round_trip(
        "BEGIN:VCARD\nVERSION:4.0\nFN:x\n\
         item1.TEL;PROP-ID=b:+2\nitem1.X-ABLabel:two\n\
         item2.TEL;PROP-ID=a:+1\nitem2.X-ABLabel:one\nEND:VCARD\n",
    );
    assert!(vcard.contains("\nitem1.X-ABLABEL:two\n"), "{vcard}");
    assert!(vcard.contains("\nitem1.TEL;PROP-ID=b:+2\n"), "{vcard}");
    assert!(vcard.contains("\nitem2.X-ABLABEL:one\n"), "{vcard}");
    assert!(vcard.contains("\nitem2.TEL;PROP-ID=a:+1\n"), "{vcard}");
}

/// What is left of a MEMBER is recorded for its member, and restored.
#[test]
fn a_member_keeps_its_parameters() {
    let vcard = round_trip(
        "BEGIN:VCARD\nVERSION:4.0\nFN:x\nKIND:group\n\
         MEMBER;X-FOO=bar:urn:uuid:1\nMEMBER;X-BAZ=q:urn:uuid:2\nEND:VCARD\n",
    );
    assert!(vcard.contains("\nMEMBER;X-FOO=bar:urn:uuid:1\n"), "{vcard}");
    assert!(vcard.contains("\nMEMBER;X-BAZ=q:urn:uuid:2\n"), "{vcard}");
}

/// The value of a RELATED is the key of its relation, whose pointer
/// escapes the `/` of a value that is a URI.
#[test]
fn an_id_with_a_slash_keeps_its_parameters() {
    let vcard = round_trip(
        "BEGIN:VCARD\nVERSION:4.0\nFN:x\n\
         RELATED;X-A=1:http://example.com/a\nRELATED;X-B=1:urn:uuid:b\nEND:VCARD\n",
    );
    assert!(
        vcard.contains("\nRELATED;X-A=1:http://example.com/a\n"),
        "{vcard}"
    );
    assert!(vcard.contains("\nRELATED;X-B=1:urn:uuid:b\n"), "{vcard}");
}

/// A property of a localization is restored from the record of its
/// language, and not from that of the Card.
#[test]
fn a_localization_is_restored_from_its_own_record() {
    let vcard = round_trip(
        "BEGIN:VCARD\nVERSION:4.0\nLANGUAGE:en\nFN:x\n\
         TITLE;PROP-ID=t;X-EN=1:Boss\nTITLE;PROP-ID=t;LANGUAGE=de;X-DE=1:Chef\nEND:VCARD\n",
    );
    assert!(vcard.contains("\nTITLE;PROP-ID=t;X-EN=1:Boss\n"), "{vcard}");
    assert!(
        vcard.contains("\nTITLE;PROP-ID=t;X-DE=1;LANGUAGE=de:Chef\n"),
        "{vcard}"
    );
}
