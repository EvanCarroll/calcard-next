//! A member of a JSContact Note's `author` that has no vCard equivalent is kept
//! as JSPROP with a pointer to that member (RFC 9555, Section 3.2.1). The
//! pointer named the member in place of the id of the note, so converting back
//! did not restore it.

#![cfg(feature = "js")]

use calcard_next::{jscontact::JSContact, vcard::VCard};
use serde_json::{Value, json};

fn to_vcard(notes: &Value) -> VCard {
    let card = json!({
        "@type": "Card",
        "version": "1.0",
        "uid": "urn:uuid:1",
        "name": { "full": "Alice" },
        "notes": notes,
    });
    JSContact::<String, String>::parse(&card.to_string())
        .expect("parses")
        .into_vcard()
}

fn to_json(vcard: VCard) -> Value {
    serde_json::from_str(&vcard.into_jscontact::<String, String>().to_string_pretty()).unwrap()
}

fn jsprops(vcard: &VCard) -> Vec<String> {
    vcard
        .to_string()
        .replace("\r\n ", "")
        .lines()
        .filter(|line| line.starts_with("JSPROP"))
        .map(str::to_string)
        .collect()
}

#[test]
fn unknown_author_member_points_to_its_note() {
    let vcard = to_vcard(&json!({
        "n1": { "note": "Hello", "author": { "name": "Bob", "x-foo": "bar" } }
    }));

    assert_eq!(
        jsprops(&vcard),
        [r#"JSPROP;JSPTR=notes/n1/author/x-foo:"bar""#]
    );
}

#[test]
fn unknown_author_members_round_trip() {
    let notes = json!({
        "n1": {
            "note": "Hello",
            "author": { "name": "Bob", "uri": "mailto:bob@example.com", "x-foo": "one" }
        },
        "n2": { "note": "Bye", "author": { "name": "Carol", "x-foo": "two" } }
    });

    let text = to_vcard(&notes).to_string();
    let back = to_json(VCard::parse(&text).expect("parses"));

    assert_eq!(back["notes"], notes, "{text}\n{back:#}");
}
