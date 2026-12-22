/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! A vCard converts to a Card with one name and one main language. When
//! several `ALTID`s of N, or several languages, are equally frequent, the one
//! that comes first in the vCard is chosen, in every process.

#![cfg(feature = "js")]

use calcard_next::vcard::VCard;
use serde_json::Value;

const LANGUAGES: [&str; 6] = ["en", "fr", "de", "ja", "es", "it"];

fn convert(lines: &str) -> Value {
    let contact = VCard::parse(format!(
        "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:A\r\n{lines}END:VCARD\r\n"
    ))
    .expect("parses")
    .into_jscontact::<String, String>();
    serde_json::from_str(&contact.to_string_pretty()).expect("JSON")
}

/// The rotations of `items`, each of which starts with another item.
fn rotations<T: Clone>(items: &[T]) -> impl Iterator<Item = Vec<T>> {
    (0..items.len()).map(|start| {
        let mut items = items.to_vec();
        items.rotate_left(start);
        items
    })
}

fn title(lang: &str) -> String {
    format!("TITLE;LANGUAGE={lang}:{lang}\r\n")
}

#[test]
fn the_first_of_equally_frequent_name_alt_ids_is_the_name() {
    for ids in rotations(&["1", "2", "3", "4", "5", "6"]) {
        let lines = ids
            .iter()
            .map(|id| format!("N;ALTID={id}:Family{id};;;;\r\n"))
            .collect::<String>();
        let json = convert(&lines);
        assert_eq!(
            json["name"]["components"][0]["value"],
            format!("Family{}", ids[0]),
            "{lines}{json:#}"
        );
    }
}

#[test]
fn the_most_frequent_name_alt_id_is_the_name() {
    let json = convert(concat!(
        "N;ALTID=1:One;;;;\r\n",
        "N;ALTID=2;LANGUAGE=en:Two;;;;\r\n",
        "N;ALTID=2;LANGUAGE=fr:Deux;;;;\r\n",
        // The ALTID of another property does not count (RFC 6350, Section 5.4).
        "ADR;ALTID=1:;;Street 1;;;;\r\n",
        "ADR;ALTID=1;LANGUAGE=fr:;;Rue 1;;;;\r\n",
    ));
    assert_eq!(json["name"]["components"][0]["value"], "Two", "{json:#}");
}

#[test]
fn the_first_of_equally_frequent_languages_is_the_main_one() {
    for langs in rotations(&LANGUAGES) {
        // Two of each language, and a single "nl" that comes first: it is the
        // first language found, but not one of the most frequent.
        let lines = std::iter::once("nl")
            .chain(langs.iter().copied())
            .chain(langs.iter().rev().copied())
            .map(title)
            .collect::<String>();
        let json = convert(&lines);
        assert_eq!(json["language"], langs[0], "{lines}{json:#}");
    }
}

#[test]
fn the_first_language_is_the_main_one_when_all_are_equally_frequent() {
    for langs in rotations(&LANGUAGES) {
        let lines = langs.iter().copied().map(title).collect::<String>();
        let json = convert(&lines);
        assert_eq!(json["language"], langs[0], "{lines}{json:#}");
    }
}

#[test]
fn the_most_frequent_language_is_the_main_one() {
    // Language tags are not case-sensitive.
    let json = convert(&["en", "fr", "de", "FR"].map(title).concat());
    assert_eq!(json["language"], "fr", "{json:#}");
}
