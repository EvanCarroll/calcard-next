/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! BIRTHPLACE and DEATHPLACE convert to the "place" of the Anniversary that
//! BDAY or DEATHDATE converts to (RFC 9555, Section 2.8.1). An Anniversary
//! must have a "date" (RFC 9553, Section 2.8.1), so a place without one is
//! kept as a vCard property.

#![cfg(feature = "jmap")]

use calcard_next::vcard::VCard;
use serde_json::{Value, json};

fn vcard(lines: &str) -> String {
    format!("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:A\r\n{lines}END:VCARD\r\n")
}

/// The card as JSON, and the vCard it converts back to.
fn convert(lines: &str) -> (Value, String) {
    let contact = VCard::parse(vcard(lines))
        .expect("parses")
        .into_jscontact::<String, String>();
    let json = serde_json::from_str(&contact.to_string_pretty()).expect("JSON");
    (json, contact.into_vcard().expect("converts").to_string())
}

fn has_line(vcard: &str, line: &str) -> bool {
    vcard.split("\r\n").any(|l| l == line)
}

#[test]
fn a_place_without_a_date_is_not_an_anniversary() {
    for (lines, kept) in [
        ("BIRTHPLACE:Paris\r\n", vec!["BIRTHPLACE:Paris"]),
        ("DEATHPLACE:Paris\r\n", vec!["DEATHPLACE:Paris"]),
        (
            "BIRTHPLACE;VALUE=uri:geo:1,2\r\nDEATHPLACE;LANGUAGE=fr:Paris\r\n",
            vec![
                "BIRTHPLACE;VALUE=URI:geo:1,2",
                "DEATHPLACE;LANGUAGE=fr:Paris",
            ],
        ),
        // The date of a death is not the date of a birth.
        (
            "DEATHDATE:20200101\r\nBIRTHPLACE:Paris\r\n",
            vec!["BIRTHPLACE:Paris"],
        ),
    ] {
        let (json, back) = convert(lines);
        for (id, anniversary) in json["anniversaries"].as_object().into_iter().flatten() {
            assert!(anniversary.get("date").is_some(), "{id} in {json:#}");
            assert!(anniversary.get("place").is_none(), "{id} in {json:#}");
        }
        for line in kept {
            assert!(has_line(&back, line), "{line} in {back}");
        }
    }

    let (json, _) = convert("BIRTHPLACE:Paris\r\n");
    assert_eq!(json.get("anniversaries"), None, "{json:#}");
    assert_eq!(
        json["vCard"]["properties"][1],
        json!(["birthplace", {}, "unknown", "Paris"])
    );
}

#[test]
fn a_place_joins_the_anniversary_of_its_kind() {
    // In either order.
    for lines in [
        "BDAY:19900101\r\nBIRTHPLACE:Paris\r\nDEATHDATE:20200101\r\nDEATHPLACE;VALUE=uri:geo:1,2\r\n",
        "DEATHPLACE;VALUE=uri:geo:1,2\r\nBIRTHPLACE:Paris\r\nBDAY:19900101\r\nDEATHDATE:20200101\r\n",
    ] {
        let (json, back) = convert(lines);
        assert_eq!(
            json["anniversaries"],
            json!({
                "k1": {
                    "kind": "birth",
                    "date": {"@type": "PartialDate", "year": 1990, "month": 1, "day": 1},
                    "place": {"full": "Paris"}
                },
                "k2": {
                    "kind": "death",
                    "date": {"@type": "PartialDate", "year": 2020, "month": 1, "day": 1},
                    "place": {"coordinates": "geo:1,2"}
                }
            })
        );
        assert_eq!(
            json["vCard"]["properties"].as_array().map(Vec::len),
            Some(1)
        );
        for line in [
            "BDAY;PROP-ID=k1:19900101",
            "BIRTHPLACE;PROP-ID=k1:Paris",
            "DEATHDATE;PROP-ID=k2:20200101",
            "DEATHPLACE;VALUE=URI;PROP-ID=k2:geo:1,2",
        ] {
            assert!(has_line(&back, line), "{line} in {back}");
        }
    }
}
