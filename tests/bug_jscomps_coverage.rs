/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! A JSCOMPS parameter that does not account for each value of its N or ADR
//! is not valid (RFC 9555, Section 3.3.1): the property converts as if it had
//! none, and the parameter is kept in `vCard/convertedProperties`.

#![cfg(feature = "js")]

use calcard_next::{jscontact::JSContact, vcard::VCard};
use serde_json::{Value, json};

fn convert(lines: &str) -> Value {
    let vcard = format!("BEGIN:VCARD\r\nVERSION:4.0\r\n{lines}\r\nEND:VCARD\r\n");
    let contact = VCard::parse(&vcard)
        .expect("a vCard")
        .into_jscontact::<String, String>();
    serde_json::from_str(&contact.to_string_pretty()).expect("JSON")
}

/// The vCard text that `card` converts to, with its lines unfolded.
fn to_vcard(card: &Value) -> String {
    JSContact::<String, String>::parse(&card.to_string())
        .expect("a Card")
        .into_vcard()
        .to_string()
        .replace("\r\n ", "")
}

fn line<'x>(vcard: &'x str, name: &str) -> &'x str {
    vcard
        .lines()
        .find(|line| line.starts_with(name))
        .unwrap_or_else(|| panic!("no {name} in {vcard}"))
}

fn component(kind: &str, value: &str) -> Value {
    json!({"kind": kind, "value": value})
}

/// `object` has `components` in no order, and the parameter of the property
/// converted to `pointer` is kept.
fn assert_ignored(card: &Value, object: &Value, components: Value, pointer: &str, jscomps: &str) {
    assert_eq!(object["components"], components, "{card:#}");
    assert_eq!(object.get("isOrdered"), None, "{card:#}");
    assert_eq!(object.get("defaultSeparator"), None, "{card:#}");
    assert_eq!(
        card["vCard"]["convertedProperties"][pointer]["parameters"]["jscomps"],
        json!(jscomps),
        "{card:#}"
    );
}

#[test]
fn only_separators() {
    let card = convert("N;JSCOMPS=\";s,-\":Doe;Jane;;;");
    let components = json!([component("surname", "Doe"), component("given", "Jane")]);
    assert_ignored(&card, &card["name"], components, "name/components", ";s,-");

    let card = convert("ADR;JSCOMPS=\";s,-\":;;1 Main St;Reston;;;");
    let components = json!([
        component("name", "1 Main St"),
        component("locality", "Reston")
    ]);
    assert_ignored(
        &card,
        &card["addresses"]["k1"],
        components,
        "addresses/k1/components",
        ";s,-",
    );
}

#[test]
fn some_of_the_components() {
    let card = convert("N;JSCOMPS=\";1\":Doe;Jane;;;");
    let components = json!([component("surname", "Doe"), component("given", "Jane")]);
    assert_ignored(&card, &card["name"], components, "name/components", ";1");

    let card = convert("ADR;JSCOMPS=\";3\":;;1 Main St;Reston;;;");
    let components = json!([
        component("name", "1 Main St"),
        component("locality", "Reston")
    ]);
    assert_ignored(
        &card,
        &card["addresses"]["k1"],
        components,
        "addresses/k1/components",
        ";3",
    );
}

#[test]
fn some_of_the_values_of_a_component() {
    let card = convert("N;JSCOMPS=\";1;2;0\":Stevenson;John;Philip,Paul;;");
    let components = json!([
        component("surname", "Stevenson"),
        component("given", "John"),
        component("given2", "Philip"),
        component("given2", "Paul"),
    ]);
    assert_ignored(
        &card,
        &card["name"],
        components,
        "name/components",
        ";1;2;0",
    );
}

/// The count of the positions is that of the values, but one is repeated.
#[test]
fn a_repeated_position() {
    let card = convert("N;JSCOMPS=\";1;1\":Doe;Jane;;;");
    let components = json!([component("surname", "Doe"), component("given", "Jane")]);
    assert_ignored(&card, &card["name"], components, "name/components", ";1;1");
}

#[test]
fn the_default_separator_of_an_ignored_parameter() {
    // Position 9 does not exist.
    let card = convert("N;JSCOMPS=\"s,-;0;9\":Doe;Jane;;;");
    let components = json!([component("surname", "Doe"), component("given", "Jane")]);
    assert_ignored(
        &card,
        &card["name"],
        components,
        "name/components",
        "s,-;0;9",
    );

    let card = convert("ADR;JSCOMPS=\"s,-;3;99\":;;1 Main St;Reston;;;");
    let components = json!([
        component("name", "1 Main St"),
        component("locality", "Reston")
    ]);
    assert_ignored(
        &card,
        &card["addresses"]["k1"],
        components,
        "addresses/k1/components",
        "s,-;3;99",
    );
}

#[test]
fn a_localized_name() {
    let card = convert(
        "LANGUAGE:en\r\nN;ALTID=1:Doe;Jane;;;\r\n\
         N;ALTID=1;LANGUAGE=ja;JSCOMPS=\"s,-;1\":ドウ;ジェーン;;;",
    );
    let patches = &card["localizations"]["ja"];
    assert_eq!(
        patches["name/components"],
        json!([component("surname", "ドウ"), component("given", "ジェーン")]),
        "{card:#}"
    );
    let vcard = to_vcard(&card);
    let localized = vcard
        .lines()
        .find(|line| line.starts_with("N;") && line.contains("LANGUAGE=ja"))
        .unwrap_or_else(|| panic!("no localized N in {vcard}"));
    assert!(localized.contains("JSCOMPS=\"s,-;1\""), "{localized}");
    assert_eq!(localized.matches("JSCOMPS").count(), 1, "{localized}");
}

#[test]
fn a_localized_address() {
    let card = convert(
        "LANGUAGE:en\r\nADR;PROP-ID=a;ALTID=1:;;1 Main St;Tokyo;;;\r\n\
         ADR;PROP-ID=a;ALTID=1;LANGUAGE=ja;JSCOMPS=\";3\":;;本町1;東京;;;",
    );
    let patches = &card["localizations"]["ja"];
    assert_eq!(
        patches["addresses/a/components"],
        json!([component("name", "本町1"), component("locality", "東京")]),
        "{card:#}"
    );
    let vcard = to_vcard(&card);
    assert!(vcard.contains("JSCOMPS=\";3\""), "{vcard}");
}

/// The order of a localization is its own, not that of the Card.
#[test]
fn the_order_of_a_localization() {
    let card = convert(
        "LANGUAGE:en\r\nN;ALTID=1:Doe;Jane;;;\r\n\
         N;ALTID=1;LANGUAGE=ja;JSCOMPS=\"s,・;1;0\":ドウ;ジェーン;;;\r\n\
         ADR;PROP-ID=a;ALTID=1;JSCOMPS=\"s,-;3;2\":;;1 Main St;Tokyo;;;\r\n\
         ADR;PROP-ID=a;ALTID=1;LANGUAGE=ja;JSCOMPS=\";3\":;;本町1;東京;;;",
    );
    let patches = &card["localizations"]["ja"];
    assert_eq!(patches["name/isOrdered"], json!(true), "{card:#}");
    assert_eq!(patches["name/defaultSeparator"], json!("・"), "{card:#}");
    assert_eq!(patches["addresses/a/isOrdered"], json!(false), "{card:#}");
    assert_eq!(
        patches.get("addresses/a/defaultSeparator"),
        Some(&Value::Null),
        "{card:#}"
    );
    let vcard = to_vcard(&card);
    assert!(vcard.contains("JSCOMPS=\"s,・;1;0\""), "{vcard}");
}

#[test]
fn an_ignored_parameter_round_trips() {
    for (property, name) in [
        ("N;JSCOMPS=\";s,-\":Doe;Jane;;;", "N;"),
        ("N;JSCOMPS=\"s,\\, ;1\":Doe;Jane;;;", "N;"),
        ("ADR;JSCOMPS=\"s,-;3;99\":;;1 Main St;Reston;;;", "ADR;"),
    ] {
        let jscomps = property.split(':').next().unwrap_or_default();
        let jscomps = &jscomps[jscomps.find("JSCOMPS").unwrap_or_default()..];
        let card = convert(property);

        let vcard = to_vcard(&card);
        let line = line(&vcard, name);
        assert!(line.contains(jscomps), "{line}");
        assert_eq!(line.matches("JSCOMPS").count(), 1, "{line}");

        // With and without writing the vCard in between.
        let text: Value = serde_json::from_str(
            &VCard::parse(&vcard)
                .expect("a vCard")
                .into_jscontact::<String, String>()
                .to_string_pretty(),
        )
        .expect("JSON");
        let native: Value = serde_json::from_str(
            &JSContact::<String, String>::parse(&card.to_string())
                .expect("a Card")
                .into_vcard()
                .into_jscontact::<String, String>()
                .to_string_pretty(),
        )
        .expect("JSON");
        for again in [text, native] {
            // The components are in no order: the name of an address is
            // written at the position that RFC 9554 gives it.
            let components = |card: &Value| {
                let object = match name {
                    "N;" => &card["name"],
                    _ => &card["addresses"]["k1"],
                };
                assert_eq!(object.get("isOrdered"), None, "{card:#}");
                let mut components = object["components"]
                    .as_array()
                    .expect("components")
                    .iter()
                    .map(Value::to_string)
                    .collect::<Vec<_>>();
                components.sort();
                components
            };
            assert_eq!(components(&again), components(&card), "{again:#}");
        }
    }
}

/// A Card that is ordered after the conversion has the order it was given.
#[test]
fn an_order_set_later_replaces_the_parameter() {
    let mut card = convert("N;JSCOMPS=\";1\":Doe;Jane;;;");
    card["name"]["isOrdered"] = json!(true);
    let vcard = to_vcard(&card);
    let line = line(&vcard, "N;");
    assert!(line.contains("JSCOMPS=\";0;1\""), "{line}");
    assert_eq!(line.matches("JSCOMPS").count(), 1, "{line}");
}

/// The values that repeat others for older readers need no position (RFC
/// 9555, Section 3.3.1, and its examples).
#[test]
fn repeated_values_need_no_position() {
    let card = convert("N;JSCOMPS=\";1;2;2,1;0;6;4,1\":Stevenson;John;Philip,Paul;;Jr.,M.D.;;Jr.");
    assert_eq!(card["name"]["isOrdered"], json!(true), "{card:#}");
    assert_eq!(
        card["name"]["components"],
        json!([
            component("given", "John"),
            component("given2", "Philip"),
            component("given2", "Paul"),
            component("surname", "Stevenson"),
            component("generation", "Jr."),
            component("credential", "M.D."),
        ])
    );

    let card = convert(
        "ADR;JSCOMPS=\"s,\\, ;10;s, ;11;3\":;;54321 Oak St;Reston;;;;;;;54321;Oak St;;;;;;",
    );
    let address = &card["addresses"]["k1"];
    assert_eq!(address["isOrdered"], json!(true), "{card:#}");
    assert_eq!(address["defaultSeparator"], json!(", "), "{card:#}");
    assert_eq!(
        address["components"],
        json!([
            component("number", "54321"),
            component("separator", " "),
            component("name", "Oak St"),
            component("locality", "Reston"),
        ])
    );
}

/// What this library writes for an ordered Card is honoured: a surname that
/// is the secondary surname as well, and each kind of address component.
#[test]
fn an_ordered_card_round_trips() {
    let card = json!({
        "@type": "Card",
        "version": "1.0",
        "name": {
            "full": "x",
            "isOrdered": true,
            "components": [
                component("generation", "Jr."),
                component("surname2", "García"),
                component("credential", "Jr."),
                component("surname", "García"),
            ],
        },
        "addresses": {"a": {
            "isOrdered": true,
            "defaultSeparator": ", ",
            "components": [
                component("room", "1"),
                component("floor", "2"),
                component("apartment", "3"),
                component("building", "4"),
                component("separator", "-"),
                component("number", "5"),
                component("name", "6"),
                component("block", "7"),
                component("direction", "8"),
                component("landmark", "9"),
                component("subdistrict", "10"),
                component("district", "11"),
                component("postOfficeBox", "12"),
                component("country", "13"),
            ],
        }},
    });
    let vcard = to_vcard(&card);
    let again: Value = serde_json::from_str(
        &VCard::parse(&vcard)
            .expect("a vCard")
            .into_jscontact::<String, String>()
            .to_string_pretty(),
    )
    .expect("JSON");
    assert_eq!(again["name"], card["name"], "{vcard}");
    assert_eq!(again["addresses"], card["addresses"], "{vcard}");
}

/// The characters of a separator that the parameter escapes.
#[test]
fn a_separator_with_escaped_characters() {
    let name = json!({
        "full": "x",
        "isOrdered": true,
        "defaultSeparator": "; ",
        "components": [
            component("given", "Jane"),
            component("separator", "\\;, =:\\"),
            component("surname", "Doe"),
        ],
    });
    let card = json!({"@type": "Card", "version": "1.0", "name": name});
    let vcard = to_vcard(&card);
    let again: Value = serde_json::from_str(
        &VCard::parse(&vcard)
            .expect("a vCard")
            .into_jscontact::<String, String>()
            .to_string_pretty(),
    )
    .expect("JSON");
    assert_eq!(again["name"], name, "{vcard}");
}
