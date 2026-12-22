/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! A JSContact number that its vCard counterpart cannot hold is kept as
//! JSPROP (RFC 9555, Section 3.2.1) and never written as another number:
//! "pref" is 1 to 100 (RFC 9553, Section 1.5.3), "listAs" is higher than zero
//! (Sections 2.6.2 and 2.8.4), and a PartialDate has a month of 1 to 12 and a
//! day of 1 to 31 (Section 2.8.1). `JSContact::parse` checks only `@type`, so
//! all of these values reach the conversion.

#![cfg(feature = "js")]

use calcard_next::{jscontact::JSContact, vcard::VCard};
use serde_json::{Value, json};

/// A Card with the given properties.
fn card(properties: Value) -> Value {
    let mut card = json!({"@type": "Card", "version": "1.0", "name": {"full": "A"}});
    for (key, value) in properties.as_object().expect("an object") {
        card[key] = value.clone();
    }
    card
}

/// The vCard, with its lines unfolded.
fn to_vcard(card: &Value) -> String {
    JSContact::<String, String>::parse(&card.to_string())
        .expect("parses")
        .into_vcard()
        .to_string()
        .replace("\r\n ", "")
}

fn to_json(vcard: &str) -> Value {
    let contact = VCard::parse(vcard)
        .expect("parses")
        .into_jscontact::<String, String>();
    serde_json::from_str(&contact.to_string_pretty()).expect("JSON")
}

fn has_line(vcard: &str, line: &str) -> bool {
    vcard.split("\r\n").any(|l| l == line)
}

/// Every object type with "pref", as its property and one object without it.
fn preferred() -> Vec<(&'static str, Value)> {
    vec![
        ("nicknames", json!({"name": "N"})),
        ("titles", json!({"kind": "title", "name": "N"})),
        ("emails", json!({"address": "a@example.com"})),
        ("onlineServices", json!({"uri": "https://example.com/a"})),
        ("phones", json!({"number": "tel:+1"})),
        ("preferredLanguages", json!({"language": "de"})),
        (
            "calendars",
            json!({"kind": "calendar", "uri": "https://example.com/c"}),
        ),
        (
            "schedulingAddresses",
            json!({"uri": "mailto:a@example.com"}),
        ),
        ("addresses", json!({"full": "Main Street"})),
        ("cryptoKeys", json!({"uri": "https://example.com/k"})),
        (
            "directories",
            json!({"kind": "entry", "uri": "https://example.com/d"}),
        ),
        ("links", json!({"uri": "https://example.com/l"})),
        (
            "media",
            json!({"kind": "photo", "uri": "https://example.com/p"}),
        ),
    ]
}

#[test]
fn a_pref_in_range_is_a_pref_parameter() {
    for (property, object) in preferred() {
        for pref in [1, 100] {
            let mut object = object.clone();
            object["pref"] = json!(pref);
            let vcard = to_vcard(&card(json!({property: {"k1": object}})));
            assert!(
                vcard.contains(&format!(";PREF={pref}")),
                "{property}: {vcard}"
            );
            assert!(!vcard.contains("JSPROP"), "{property}: {vcard}");
        }
    }
}

#[test]
fn a_pref_out_of_range_is_kept_as_jsprop() {
    for (property, object) in preferred() {
        for pref in [
            json!(-1),
            json!(0),
            json!(101),
            // 1 when truncated to 32 bits.
            json!(4294967297u64),
            json!(-4294967295i64),
            json!(u64::MAX),
            json!(1.5),
        ] {
            let mut object = object.clone();
            object["pref"] = pref.clone();
            let vcard = to_vcard(&card(json!({property: {"k1": object}})));
            assert!(!vcard.contains(";PREF="), "{property} {pref}: {vcard}");
            assert!(
                has_line(&vcard, &format!("JSPROP;JSPTR={property}/k1/pref:{pref}")),
                "{property} {pref}: {vcard}"
            );
            assert_eq!(
                to_json(&vcard)[property]["k1"]["pref"],
                pref,
                "{property}: {vcard}"
            );
        }
    }
}

#[test]
fn the_pref_of_pronouns_out_of_range_is_kept_as_jsprop() {
    let pronouns = |pref: Value| {
        card(json!({"speakToAs": {"pronouns": {"k1": {"pronouns": "they/them", "pref": pref}}}}))
    };
    assert!(to_vcard(&pronouns(json!(2))).contains(";PREF=2"));
    let vcard = to_vcard(&pronouns(json!(4294967297u64)));
    assert!(!vcard.contains(";PREF="), "{vcard}");
    assert!(
        has_line(&vcard, "JSPROP;JSPTR=speakToAs/pronouns/k1/pref:4294967297"),
        "{vcard}"
    );
}

#[test]
fn a_localized_pref_out_of_range_is_kept_as_jsprop() {
    let vcard = to_vcard(&card(json!({
        "emails": {"k1": {"address": "a@example.com", "pref": 1}},
        "localizations": {"de": {"emails/k1": {"address": "b@example.com", "pref": 4294967298u64}}},
    })));
    assert!(vcard.contains(";PREF=1"), "{vcard}");
    assert!(!vcard.contains(";PREF=2"), "{vcard}");
    assert!(
        vcard.contains("JSPROP;JSPTR=localizations/de/emails~1k1~1pref:4294967298"),
        "{vcard}"
    );
}

#[test]
fn a_list_as_out_of_range_is_kept_as_jsprop() {
    for (property, object) in [
        (
            "directories",
            json!({"kind": "directory", "uri": "https://example.com/d"}),
        ),
        ("personalInfo", json!({"kind": "hobby", "value": "reading"})),
    ] {
        let convert = |list_as: &Value| {
            let mut object = object.clone();
            object["listAs"] = list_as.clone();
            to_vcard(&card(json!({property: {"k1": object}})))
        };
        // Not bounded by 100, as "pref" is.
        for list_as in [json!(1), json!(4294967295u64)] {
            let vcard = convert(&list_as);
            assert!(vcard.contains(&format!(";INDEX={list_as}")), "{vcard}");
            assert!(!vcard.contains("JSPROP"), "{vcard}");
        }
        for list_as in [json!(-1), json!(0), json!(4294967297u64)] {
            let vcard = convert(&list_as);
            assert!(!vcard.contains(";INDEX="), "{property} {list_as}: {vcard}");
            assert!(
                has_line(
                    &vcard,
                    &format!("JSPROP;JSPTR={property}/k1/listAs:{list_as}")
                ),
                "{property} {list_as}: {vcard}"
            );
        }
    }
}

/// The PREF and INDEX parameters of "vCard" properties hold the number as it
/// is, or as text.
#[test]
fn a_vcard_parameter_is_not_truncated() {
    for number in [
        json!(4294967297u64),
        json!(-1),
        json!(u64::MAX),
        json!(1.5),
        json!(7),
    ] {
        for name in ["pref", "index"] {
            let vcard = to_vcard(&card(json!({
                "vCard": {"properties": [["x-foo", {name: number}, "text", "bar"]]},
            })));
            assert!(
                has_line(
                    &vcard,
                    &format!("X-FOO;{}={number}:bar", name.to_uppercase())
                ),
                "{name} {number}: {vcard}"
            );
        }
    }
}

#[test]
fn a_partial_date_in_range_converts() {
    for (date, line) in [
        (
            json!({"year": 1985, "month": 12, "day": 31}),
            "BDAY;PROP-ID=k1:19851231",
        ),
        (json!({"month": 1, "day": 1}), "BDAY;PROP-ID=k1:--0101"),
        (json!({"year": 9999}), "BDAY;PROP-ID=k1:9999"),
    ] {
        let vcard = to_vcard(&card(
            json!({"anniversaries": {"k1": {"kind": "birth", "date": date}}}),
        ));
        assert!(has_line(&vcard, line), "{date}: {vcard}");
        assert!(!vcard.contains("JSPROP"), "{date}: {vcard}");
    }
}

/// The whole anniversary is kept: one must have a "date", and the "kind" that
/// BDAY stands for would be lost with it.
#[test]
fn an_anniversary_with_a_date_out_of_range_is_kept_as_jsprop() {
    for date in [
        // 1985, 1 and 1 when truncated.
        json!({"year": 67521, "month": 1, "day": 1}),
        json!({"year": 1985, "month": 257, "day": 1}),
        json!({"year": 1985, "month": 1, "day": 257}),
        json!({"year": 10000}),
        json!({"year": -1}),
        json!({"year": 1985, "month": 13}),
        json!({"year": 1985, "month": 0}),
        json!({"month": 1, "day": 32}),
        json!({"month": 1, "day": 0}),
        json!({"year": 1985, "month": 1.5}),
    ] {
        let source = card(json!({
            "anniversaries": {"k1": {"kind": "birth", "date": date, "place": {"full": "Paris"}}},
        }));
        let vcard = to_vcard(&source);
        assert!(!vcard.contains("BDAY"), "{date}: {vcard}");
        assert!(!vcard.contains("BIRTHPLACE"), "{date}: {vcard}");
        assert!(
            vcard.contains("JSPROP;JSPTR=anniversaries/k1:"),
            "{date}: {vcard}"
        );
        assert_eq!(
            to_json(&vcard)["anniversaries"],
            source["anniversaries"],
            "{vcard}"
        );
    }
}

#[test]
fn a_localized_date_out_of_range_is_kept_as_jsprop() {
    let vcard = to_vcard(&card(json!({
        "anniversaries": {
            "k1": {"kind": "birth", "date": {"year": 1985}, "place": {"full": "Munich"}},
        },
        "localizations": {
            "de": {
                "anniversaries/k1/date": {"year": 67521},
                "anniversaries/k1/place": {"full": "München"},
            },
        },
    })));
    assert!(has_line(&vcard, "BDAY;PROP-ID=k1:1985"), "{vcard}");
    assert!(vcard.contains(":München"), "{vcard}");
    assert!(
        vcard.contains("JSPROP;JSPTR=localizations/de/anniversaries~1k1~1date:"),
        "{vcard}"
    );
}

/// Components at `count` positions: all but the last of one kind.
fn components(count: usize, first: &str, last: &str) -> (Value, Value) {
    let kinds = (0..count).map(|i| if i + 1 == count { last } else { first });
    (
        kinds
            .enumerate()
            .map(|(i, kind)| json!({"kind": kind, "value": format!("v{i}")}))
            .collect(),
        // A localized component takes its kind from the one it localizes.
        (0..count)
            .map(|i| json!({"value": format!("w{i}")}))
            .collect(),
    )
}

#[test]
fn localized_components_keep_their_kind_at_any_index() {
    for count in [20, 21, 30] {
        let last = count - 1;

        let (base, localized) = components(count, "given", "credential");
        let vcard = to_vcard(&card(json!({
            "name": {"full": "A", "components": base},
            "localizations": {"de": {"name/components": localized}},
        })));
        let line = vcard
            .split("\r\n")
            .find(|l| l.starts_with("N;") && l.contains("LANGUAGE=de"))
            .unwrap_or_else(|| panic!("no localized N in {vcard}"));
        assert!(line.contains(&format!(";w{last};")), "{count}: {line}");

        let (base, localized) = components(count, "name", "country");
        let vcard = to_vcard(&card(json!({
            "addresses": {"k1": {"components": base}},
            "localizations": {"de": {"addresses/k1/components": localized}},
        })));
        let line = vcard
            .split("\r\n")
            .find(|l| l.starts_with("ADR;") && l.contains("LANGUAGE=de"))
            .unwrap_or_else(|| panic!("no localized ADR in {vcard}"));
        assert!(line.contains(&format!("w{last}")), "{count}: {line}");
    }
}
