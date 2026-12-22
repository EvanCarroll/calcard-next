/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! A Card converted from a vCard is one that converts back: a JSPROP entry
//! that would set an `@type` that does not fit its position (RFC 9553,
//! Section 1.3.4), or that cannot be set at all, stays an entry that did not
//! convert.

#![cfg(feature = "js")]

use calcard_next::{diagnostic::DiagnosticKind, jscontact::JSContact, vcard::VCard};

fn vcard(lines: &str) -> VCard {
    VCard::parse(format!(
        "BEGIN:VCARD\r\nVERSION:4.0\r\nUID:u\r\nFN:A\r\n{lines}END:VCARD\r\n"
    ))
    .unwrap()
}

fn json(card: &JSContact<'_, String, String>) -> serde_json::Value {
    serde_json::from_str(&card.to_string_pretty()).unwrap()
}

/// The JSPROP entries in the `vCard/properties` of a Card.
fn unconverted_jsprops(card: &serde_json::Value) -> serde_json::Value {
    card["vCard"]["properties"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|property| property[0] == "jsprop")
        .cloned()
        .collect()
}

const EMAIL: &str = "EMAIL;PROP-ID=e1:a@example.com\r\n";

#[test]
fn a_jsprop_whose_type_does_not_fit_is_not_converted() {
    let card = vcard(&format!(
        "{EMAIL}JSPROP;JSPTR=\"emails/e1/@type\":\"Phone\"\r\nJSPROP;JSPTR=\"emails/e1/x\":1\r\n"
    ))
    .into_jscontact::<String, String>();
    let value = json(&card);
    assert_eq!(
        value["emails"]["e1"],
        serde_json::json!({ "address": "a@example.com", "x": 1 })
    );
    assert_eq!(
        unconverted_jsprops(&value),
        serde_json::json!([["jsprop", { "jsptr": "emails/e1/@type" }, "unknown", "\"Phone\""]])
    );

    // The Card converts back, with the entry as it was.
    let vcard = card.into_vcard().to_string();
    assert!(
        vcard.contains("JSPROP;JSPTR=emails/e1/@type:\"Phone\"\r\n"),
        "{vcard}"
    );
}

#[test]
fn a_jsprop_whose_type_fits_is_converted() {
    let card = vcard(&format!(
        "{EMAIL}JSPROP;JSPTR=\"emails/e1/@type\":\"EmailAddress\"\r\n\
         JSPROP;JSPTR=\"anniversaries/a1\":{{\"kind\":\"x\"\\,\"date\":{{\"@type\":\"Timestamp\"\\,\"utc\":\"2020-01-01T00:00:00Z\"}}}}\r\n"
    ))
    .into_jscontact::<String, String>();
    let value = json(&card);
    assert_eq!(value["emails"]["e1"]["@type"], "EmailAddress");
    assert_eq!(value["anniversaries"]["a1"]["date"]["@type"], "Timestamp");
    assert_eq!(unconverted_jsprops(&value), serde_json::json!([]));
    card.into_vcard();
}

#[test]
fn a_jsprop_that_cannot_be_set_is_not_converted() {
    // "uid" is a string: nothing can be set in it.
    let (card, diagnostics) = vcard("JSPROP;JSPTR=\"uid/a\":1\r\n")
        .into_jscontact_with_report::<String, String>(Default::default());
    let value = json(&card);
    assert_eq!(value["uid"], "u");
    assert_eq!(
        unconverted_jsprops(&value),
        serde_json::json!([["jsprop", { "jsptr": "uid/a" }, "unknown", "1"]])
    );
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.kind == DiagnosticKind::NotConverted
                && diagnostic.property == "JSPROP"),
        "{diagnostics:?}"
    );

    let vcard = card.into_vcard().to_string();
    assert!(vcard.contains("JSPROP;JSPTR=uid/a:1\r\n"), "{vcard}");
}

#[test]
fn a_jsprop_that_is_no_object_where_one_must_be_is_not_converted() {
    let card = vcard(
        "JSPROP;JSPTR=\"titles/t1\":\"Boss\"\r\nJSPROP;JSPTR=\"titles/t2/name\":\"Chef\"\r\n",
    )
    .into_jscontact::<String, String>();
    let value = json(&card);
    assert_eq!(
        value["titles"],
        serde_json::json!({ "t2": { "name": "Chef" } })
    );
    assert_eq!(
        unconverted_jsprops(&value),
        serde_json::json!([["jsprop", { "jsptr": "titles/t1" }, "unknown", "\"Boss\""]])
    );
    card.into_vcard();
}
