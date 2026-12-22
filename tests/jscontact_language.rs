/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The LANGUAGE parameter in the conversion from vCard (RFC 9555, Section
//! 2.3.11): a PatchObject has one value for each pointer, and language tags
//! are compared without regard to case (RFC 5646, Section 2.1.1).

#![cfg(feature = "js")]

use calcard_next::vcard::VCard;

/// The Card of a vCard with these lines, as text and as JSON.
fn convert(lines: &str) -> (String, serde_json::Value) {
    let card = VCard::parse(format!(
        "BEGIN:VCARD\r\nVERSION:4.0\r\nUID:u\r\n{lines}END:VCARD\r\n"
    ))
    .unwrap()
    .into_jscontact::<String, String>();
    let text = card.to_string_pretty();
    let json = serde_json::from_str(&text).unwrap();
    (text, json)
}

/// The vCard that the Card of a vCard with these lines converts back to.
fn round_trip(lines: &str) -> String {
    VCard::parse(format!(
        "BEGIN:VCARD\r\nVERSION:4.0\r\nUID:u\r\n{lines}END:VCARD\r\n"
    ))
    .unwrap()
    .into_jscontact::<String, String>()
    .into_vcard()
    .to_string()
}

/// The entries of `name` in the `vCard/properties` of a Card.
fn unconverted(card: &serde_json::Value, name: &str) -> Vec<serde_json::Value> {
    card["vCard"]["properties"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|property| property[0] == name)
        .cloned()
        .collect()
}

#[test]
fn a_property_is_localized_once_in_a_language() {
    let lines = "LANGUAGE:en\r\n\
                 FN:Jane\r\n\
                 TITLE;PROP-ID=t1:Boss\r\n\
                 TITLE;PROP-ID=t1;LANGUAGE=de:Chef\r\n\
                 TITLE;PROP-ID=t1;LANGUAGE=de:Leiter\r\n\
                 TITLE;PROP-ID=t1;LANGUAGE=fr:Patron\r\n";
    let (text, card) = convert(lines);

    // The first entry localizes the title: a PatchObject cannot have two
    // values for a pointer, so its key is there once.
    assert_eq!(text.matches("\"titles/t1/name\"").count(), 2, "{text}");
    assert_eq!(
        card["localizations"],
        serde_json::json!({
            "de": { "titles/t1/name": "Chef" },
            "fr": { "titles/t1/name": "Patron" }
        })
    );
    // The second one is kept as it is.
    assert_eq!(
        unconverted(&card, "title"),
        [serde_json::json!(["title", { "prop-id": "t1", "language": "de" }, "unknown", "Leiter"])]
    );

    let vcard = round_trip(lines);
    for line in [
        "TITLE;PROP-ID=t1;LANGUAGE=de:Chef\r\n",
        "TITLE;PROP-ID=t1;LANGUAGE=de:Leiter\r\n",
        "TITLE;PROP-ID=t1;LANGUAGE=fr:Patron\r\n",
    ] {
        assert!(vcard.contains(line), "{line} in {vcard}");
    }
}

#[test]
fn an_address_is_localized_once_in_a_language() {
    let (text, card) = convert(
        "LANGUAGE:en\r\n\
         FN:Jane\r\n\
         ADR;PROP-ID=a1:;;1 Main St;Springfield;;;\r\n\
         ADR;PROP-ID=a1;LANGUAGE=de:;;Hauptstr. 1;Springfeld;;;\r\n\
         ADR;PROP-ID=a1;LANGUAGE=de:;;Hauptstrasse 1;Springfeld;;;\r\n",
    );
    assert_eq!(
        text.matches("\"addresses/a1/components\"").count(),
        1,
        "{text}"
    );
    assert_eq!(unconverted(&card, "adr").len(), 1, "{text}");
}

#[test]
fn the_name_is_localized_in_each_language() {
    let (_, card) = convert(
        "LANGUAGE:en\r\n\
         FN:Jane\r\n\
         FN;LANGUAGE=de:Janina\r\n\
         FN;LANGUAGE=fr:Jeanne\r\n\
         FN;LANGUAGE=de:Hanna\r\n",
    );
    assert_eq!(card["name"]["full"], "Jane");
    assert_eq!(
        card["localizations"],
        serde_json::json!({
            "de": { "name/full": "Janina" },
            "fr": { "name/full": "Jeanne" }
        })
    );
    assert_eq!(
        unconverted(&card, "fn"),
        [serde_json::json!(["fn", { "language": "de" }, "unknown", "Hanna"])]
    );
}

#[test]
fn the_default_language_is_compared_without_regard_to_case() {
    // The second FN is in the language of the card: it does not localize
    // the name, and it does not replace it.
    let (_, card) = convert(
        "LANGUAGE:en\r\n\
         FN:Jane\r\n\
         FN;LANGUAGE=EN:Janet\r\n",
    );
    assert_eq!(card["name"]["full"], "Jane");
    assert!(card.get("localizations").is_none(), "{card}");
}

#[test]
fn an_entry_in_the_default_language_keeps_its_place() {
    // Entries in another language are converted after the others, since
    // they localize them. One in the language of the card is not moved.
    let (text, _) = convert(
        "LANGUAGE:en\r\n\
         FN:Jane\r\n\
         TITLE;LANGUAGE=EN:Boss\r\n\
         ORG:ACME\r\n",
    );
    let position = |key: &str| text.find(key).unwrap();
    assert!(
        position("\"titles\"") < position("\"organizations\""),
        "{text}"
    );
}

#[test]
fn the_languages_of_localizations_are_compared_without_regard_to_case() {
    let (_, card) = convert(
        "LANGUAGE:en\r\n\
         FN:Jane\r\n\
         TITLE;PROP-ID=t1:Boss\r\n\
         NOTE;PROP-ID=n1:Note\r\n\
         TITLE;PROP-ID=t1;LANGUAGE=DE:Chef\r\n\
         NOTE;PROP-ID=n1;LANGUAGE=de:Notiz\r\n\
         TITLE;PROP-ID=t1;LANGUAGE=De:Leiter\r\n",
    );
    assert_eq!(
        card["localizations"],
        serde_json::json!({
            "de": { "titles/t1/name": "Chef", "notes/n1/note": "Notiz" }
        })
    );
    assert_eq!(unconverted(&card, "title").len(), 1, "{card}");
}
