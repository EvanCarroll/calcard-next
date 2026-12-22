//! The `label` of a JSContact Directory converts to vCard as the labels of the
//! other resources do. It was written as a second value of the ORG-DIRECTORY
//! or SOURCE, or as the first one when it came before the `uri`.

#![cfg(feature = "js")]

use calcard_next::{jscontact::JSContact, vcard::VCard};
use serde_json::{Value, json};

fn to_vcard(card: &str) -> String {
    JSContact::<String, String>::parse(card)
        .expect("parses")
        .into_vcard()
        .to_string()
        .replace("\r\n ", "")
}

fn card(property: &str, objects: &Value) -> String {
    json!({
        "@type": "Card",
        "version": "1.0",
        "uid": "urn:uuid:1",
        "name": { "full": "Alice" },
        property: objects,
    })
    .to_string()
}

fn to_json(vcard: &str) -> Value {
    let vcard = VCard::parse(vcard).expect("parses");
    serde_json::from_str(&vcard.into_jscontact::<String, String>().to_string_pretty()).unwrap()
}

fn line<'x>(vcard: &'x str, name: &str) -> &'x str {
    vcard
        .lines()
        .find(|line| line.starts_with(name))
        .unwrap_or_else(|| panic!("no {name} in {vcard}"))
}

#[test]
fn directory_label_is_a_parameter() {
    for (kind, name) in [("directory", "ORG-DIRECTORY"), ("entry", "SOURCE")] {
        // The order of the members makes no difference to the value.
        for members in [
            r#""uri": "https://example.com/d", "label": "Staff""#,
            r#""label": "Staff", "uri": "https://example.com/d""#,
        ] {
            let vcard = to_vcard(&format!(
                r#"{{"@type": "Card", "version": "1.0", "uid": "urn:uuid:1",
                    "directories": {{"d1": {{"kind": "{kind}", {members}}}}}}}"#
            ));
            let line = line(&vcard, name);

            assert!(line.contains(";LABEL=Staff"), "{line}");
            assert!(line.ends_with(":https://example.com/d"), "{line}");
        }
    }
}

#[test]
fn resource_labels_round_trip() {
    for (property, kinds) in [
        ("directories", &["directory", "entry"][..]),
        ("calendars", &["calendar", "freeBusy"]),
        ("media", &["photo", "logo", "sound"]),
        ("links", &["contact", ""]),
        ("cryptoKeys", &[""]),
        ("schedulingAddresses", &[""]),
    ] {
        for kind in kinds {
            let mut object = json!({ "uri": "https://example.com/r", "label": "Staff, all" });
            if !kind.is_empty() {
                object["kind"] = json!(kind);
            }
            let objects = json!({ "r1": object });

            let vcard = to_vcard(&card(property, &objects));
            let back = to_json(&vcard);

            assert_eq!(back[property], objects, "{vcard}\n{back:#}");
        }
    }
}

#[test]
fn directory_x_ablabel_round_trips() {
    for name in ["ORG-DIRECTORY", "SOURCE"] {
        let source = format!(
            "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Alice\r\n\
             item1.{name};PROP-ID=d1:https://example.com/d\r\n\
             item1.X-ABLabel:Staff\r\nEND:VCARD\r\n"
        );
        let json = to_json(&source);
        assert_eq!(json["directories"]["d1"]["label"], "Staff", "{json:#}");

        let vcard = to_vcard(&json.to_string());
        let entry = line(&vcard, &format!("item1.{name}"));
        assert!(entry.ends_with(":https://example.com/d"), "{entry}");
        assert!(!entry.contains("LABEL"), "{entry}");
        assert!(line(&vcard, "item1.X-AB").ends_with(":Staff"), "{vcard}");
    }
}
