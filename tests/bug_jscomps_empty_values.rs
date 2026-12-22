/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! An N or ADR without values, or with fewer than its JSCOMPS parameter refers
//! to, converts as if it had no JSCOMPS. The parser always gives an entry a
//! value, but one that was built or deserialized can have none.

#![cfg(feature = "js")]

use calcard_next::vcard::{Jscomp, VCard, VCardEntry, VCardParameter, VCardProperty, VCardValue};
use serde_json::{Value, json};

fn separator(value: &str) -> Jscomp {
    Jscomp::Separator(value.to_string())
}

fn position(position: u32) -> Jscomp {
    Jscomp::Entry { position, value: 0 }
}

/// The Name or Address that a single entry converts to.
fn convert(name: VCardProperty, jscomps: Vec<Jscomp>, values: &[&str]) -> Value {
    let pointer = if name == VCardProperty::N {
        "/name"
    } else {
        "/addresses/k1"
    };
    let contact = VCard {
        entries: vec![VCardEntry {
            group: None,
            name,
            params: vec![VCardParameter::jscomps(jscomps)],
            values: values
                .iter()
                .map(|v| VCardValue::Text(v.to_string()))
                .collect(),
        }],
    }
    .into_jscontact::<String, String>();
    let json: Value = serde_json::from_str(&contact.to_string_pretty()).expect("JSON");
    json.pointer(pointer)
        .unwrap_or_else(|| panic!("no {pointer} in {json}"))
        .clone()
}

/// JSCOMPS values that an entry without values cannot satisfy.
fn unsatisfiable() -> Vec<Vec<Jscomp>> {
    vec![
        // JSCOMPS=";s,-"
        vec![separator(""), separator("-")],
        // JSCOMPS=";0"
        vec![separator(""), position(0)],
        // JSCOMPS=";s,-;1"
        vec![separator(""), separator("-"), position(1)],
        vec![position(u32::MAX), separator("-")],
    ]
}

fn assert_unordered(object: &Value, components: Value) {
    assert_eq!(object["components"], components, "{object}");
    assert_eq!(object.get("isOrdered"), None, "{object}");
}

#[test]
fn a_name_without_values() {
    for jscomps in unsatisfiable() {
        let name = convert(VCardProperty::N, jscomps, &[]);
        assert_unordered(&name, json!([]));
    }
}

#[test]
fn an_address_without_values() {
    for jscomps in unsatisfiable() {
        let address = convert(VCardProperty::Adr, jscomps, &[]);
        assert_unordered(&address, json!([]));
    }
}

#[test]
fn a_position_past_the_last_value() {
    let jscomps = || vec![separator(""), position(0), separator("-"), position(1)];

    let name = convert(VCardProperty::N, jscomps(), &["Doe"]);
    assert_unordered(&name, json!([{"kind": "surname", "value": "Doe"}]));

    let address = convert(VCardProperty::Adr, jscomps(), &["PO 1"]);
    assert_unordered(
        &address,
        json!([{"kind": "postOfficeBox", "value": "PO 1"}]),
    );
}

#[test]
fn the_last_value_is_in_range() {
    let jscomps = || vec![separator(""), position(1), separator("-"), position(0)];

    let name = convert(VCardProperty::N, jscomps(), &["Doe", "Jane"]);
    assert_eq!(name["isOrdered"], json!(true));
    assert_eq!(
        name["components"],
        json!([
            {"kind": "given", "value": "Jane"},
            {"kind": "separator", "value": "-"},
            {"kind": "surname", "value": "Doe"},
        ])
    );

    let address = convert(VCardProperty::Adr, jscomps(), &["PO 1", "Apt 2"]);
    assert_eq!(address["isOrdered"], json!(true));
    assert_eq!(
        address["components"],
        json!([
            {"kind": "apartment", "value": "Apt 2"},
            {"kind": "separator", "value": "-"},
            {"kind": "postOfficeBox", "value": "PO 1"},
        ])
    );
}
