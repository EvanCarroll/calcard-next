/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! What vCard cannot express of a JSContact Card is carried as JSPROP (RFC
//! 9555, Section 3.2.1), so that converting back restores it. A component of
//! a kind that N or ADR has no position for lost its value, and a known
//! member with a value of the wrong JSON type was dropped.

#![cfg(feature = "js")]

use calcard_next::{jscontact::JSContact, vcard::VCard};
use serde_json::{Value, json};

/// A Card with the given properties.
fn card(properties: &Value) -> Value {
    let mut card = json!({"@type": "Card", "version": "1.0", "name": {"full": "A"}});
    for (key, value) in properties.as_object().expect("an object") {
        card[key] = value.clone();
    }
    card
}

/// The vCard, with its lines unfolded.
fn to_vcard(properties: &Value) -> String {
    JSContact::<String, String>::parse(&card(properties).to_string())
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

/// Asserts that each of the properties is the same after converting to vCard
/// and back, and returns the vCard.
fn assert_round_trip(properties: Value) -> String {
    let vcard = to_vcard(&properties);
    let back = to_json(&vcard);
    for (key, value) in properties.as_object().expect("an object") {
        assert_eq!(&back[key], value, "{key}\n{vcard}\n{back:#}");
    }
    vcard
}

fn assert_line(vcard: &str, line: &str) {
    assert!(vcard.split("\r\n").any(|l| l == line), "{line}\n{vcard}");
}

/// Asserts that the object with the member set to each of the values makes
/// the round trip.
fn assert_member(property: &str, object: Value, member: &str, values: &[Value]) {
    for value in values {
        let mut object = object.clone();
        object[member] = value.clone();
        let mut properties = json!({});
        properties[property] = json!({ "k1": object });
        assert_round_trip(properties);
    }
}

#[test]
fn a_name_component_of_an_unknown_kind_is_kept() {
    let vcard = assert_round_trip(json!({"name": {
        "full": "Ann X Lee",
        "components": [
            {"kind": "given", "value": "Ann"},
            {"kind": "example.com:clan", "value": "X"},
            {"kind": "surname", "value": "Lee"},
        ],
        "isOrdered": true,
    }}));
    // The components that N has a position for are still in it.
    assert!(vcard.contains(":Lee;Ann;;;"), "{vcard}");
}

#[test]
fn a_name_with_only_unknown_components_is_kept() {
    assert_round_trip(json!({"name": {
        "full": "X-Y",
        "components": [
            {"kind": "example.com:clan", "value": "X"},
            {"kind": "example.com:clan", "value": "Y"},
        ],
        "defaultSeparator": "-",
        "isOrdered": true,
    }}));
}

#[test]
fn a_name_component_of_a_kind_of_an_address_is_kept() {
    assert_round_trip(json!({"name": {
        "full": "Ann",
        "components": [{"kind": "given", "value": "Ann"}, {"kind": "locality", "value": "X"}],
        "isOrdered": true,
    }}));
}

#[test]
fn an_address_component_of_an_unknown_kind_is_kept() {
    let vcard = assert_round_trip(json!({"addresses": {
        "k1": {
            "components": [
                {"kind": "example.com:planet", "value": "Mars"},
                {"kind": "locality", "value": "Rome"},
            ],
            "isOrdered": true,
        },
        "k2": {"components": [{"kind": "example.com:planet", "value": "Venus"}]},
    }}));
    assert!(vcard.contains(";;;Rome;"), "{vcard}");
}

#[test]
fn a_component_without_a_kind_or_a_text_value_is_kept() {
    for component in [
        json!({"value": "X"}),
        json!({"kind": 5, "value": "X"}),
        json!({"kind": "surname", "value": 5}),
        json!({"kind": "surname", "phonetic": "X"}),
        json!({"kind": "separator", "value": 5}),
    ] {
        let components = json!([component, {"kind": "title", "value": "Dr", "example.com:x": 1}]);
        assert_round_trip(json!({"name": {
            "full": "Ann", "components": components, "isOrdered": true,
        }}));
    }
}

#[test]
fn a_localized_component_of_an_unknown_kind_is_kept() {
    let components = |clan: &str, given: &str| {
        json!([
            {"kind": "example.com:clan", "value": clan},
            {"kind": "given", "value": given},
        ])
    };
    assert_round_trip(json!({
        "language": "en",
        "name": {"full": "A", "components": components("X", "Ann"), "isOrdered": true},
        "localizations": {"de": {"name/components": components("Y", "Anna")}},
    }));
    // So is the "phonetic" of a localized component next to its "value".
    assert_round_trip(json!({
        "language": "en",
        "name": {
            "full": "A",
            "components": [{"kind": "given", "value": "Ann"}],
            "isOrdered": true,
        },
        "localizations": {"de": {"name/components": [
            {"kind": "given", "value": "Anna", "phonetic": "ana"},
        ]}},
    }));
    // One component is patched: the other ones are not.
    assert_round_trip(json!({
        "language": "en",
        "name": {"full": "A", "components": components("X", "Ann"), "isOrdered": true},
        "localizations": {"de": {"name/components/0/value": "Y"}},
    }));
}

#[test]
fn name_members_of_the_wrong_type_are_kept() {
    for (member, value) in [
        ("full", json!(5)),
        ("phoneticSystem", json!(5)),
        ("phoneticScript", json!(5)),
        ("defaultSeparator", json!(5)),
        ("sortAs", json!("x")),
        ("sortAs", json!({"surname": 5, "given": "Ann"})),
        ("sortAs", json!({"given": "Ann"})),
    ] {
        let mut name = json!({
            "full": "Ann",
            "components": [{"kind": "given", "value": "Ann"}],
            "isOrdered": true,
        });
        name[member] = value;
        assert_round_trip(json!({ "name": name }));
    }
    assert_round_trip(json!({"name": {"full": "A", "isOrdered": "x"}}));
}

#[test]
fn address_members_of_the_wrong_type_are_kept() {
    let address = json!({"components": [{"kind": "locality", "value": "Rome"}], "isOrdered": true});
    for member in [
        "full",
        "coordinates",
        "timeZone",
        "countryCode",
        "phoneticSystem",
        "phoneticScript",
        "defaultSeparator",
        "isOrdered",
        "contexts",
    ] {
        assert_member("addresses", address.clone(), member, &[json!(5)]);
    }
}

#[test]
fn note_members_of_the_wrong_type_are_kept() {
    let vcard = assert_round_trip(json!({"notes": {"n1": {"note": "Hello", "created": 5}}}));
    assert_line(&vcard, "JSPROP;JSPTR=notes/n1/created:5");

    let note = json!({"note": "Hello"});
    assert_member("notes", note.clone(), "created", &[json!("yesterday")]);
    assert_member("notes", note.clone(), "note", &[json!(5)]);
    assert_member(
        "notes",
        note,
        "author",
        &[json!({"name": 5}), json!({"uri": ["x"], "name": "Bob"})],
    );
}

#[test]
fn personal_info_members_of_the_wrong_type_are_kept() {
    let info = json!({"kind": "hobby", "value": "chess"});
    assert_member("personalInfo", info.clone(), "level", &[json!(5)]);
    assert_member("personalInfo", info.clone(), "label", &[json!(5)]);
    assert_member("personalInfo", info, "value", &[json!(5)]);
}

#[test]
fn common_members_of_the_wrong_type_are_kept() {
    let email = json!({"address": "a@example.com"});
    assert_member("emails", email.clone(), "address", &[json!(5)]);
    assert_member("emails", email.clone(), "label", &[json!(5)]);
    assert_member(
        "emails",
        email,
        "contexts",
        &[
            json!("work"),
            json!({"work": 1}),
            json!({"work": true, "private": false}),
        ],
    );
    let link = json!({"uri": "https://example.com/l"});
    assert_member("links", link.clone(), "uri", &[json!(5)]);
    assert_member("links", link, "mediaType", &[json!(5)]);
    let media = json!({"kind": "photo", "uri": "https://example.com/p"});
    assert_member("media", media, "uri", &[json!(5)]);
    let directory = json!({"kind": "entry", "uri": "https://example.com/d"});
    assert_member("directories", directory.clone(), "uri", &[json!(5)]);
    assert_member("directories", directory, "label", &[json!(5)]);
}

#[test]
fn phone_members_of_the_wrong_type_are_kept() {
    let phone = json!({"number": "tel:+1"});
    assert_member("phones", phone.clone(), "number", &[json!(5)]);
    assert_member("phones", phone.clone(), "contexts", &[json!("work")]);
    assert_member(
        "phones",
        phone,
        "features",
        &[json!("voice"), json!({"voice": false})],
    );
}

#[test]
fn online_service_members_of_the_wrong_type_are_kept() {
    let service = json!({"uri": "https://example.com/a"});
    assert_member("onlineServices", service.clone(), "user", &[json!(5)]);
    assert_member("onlineServices", service, "service", &[json!(5)]);
    let service = json!({"user": "a"});
    assert_member("onlineServices", service, "uri", &[json!(5)]);
}

#[test]
fn organization_members_of_the_wrong_type_are_kept() {
    let organization = json!({"name": "ACME", "units": [{"name": "R&D"}]});
    assert_member("organizations", organization.clone(), "name", &[json!(5)]);
    assert_member("organizations", organization.clone(), "sortAs", &[json!(5)]);
    assert_member(
        "organizations",
        organization,
        "units",
        &[
            json!([{"name": 5}, {"name": "R&D"}]),
            json!([{"sortAs": "x"}, {"name": "R&D", "sortAs": "r"}]),
        ],
    );
}

#[test]
fn sets_with_other_members_than_true_are_kept() {
    for value in [json!("x"), json!({"x": 1}), json!({"x": true, "y": false})] {
        assert_round_trip(json!({ "keywords": value }));
        assert_round_trip(json!({ "members": value }));
        assert_round_trip(json!({"relatedTo": {"urn:uuid:1": {"relation": value}}}));
    }
}

#[test]
fn card_members_of_the_wrong_type_are_kept() {
    for property in ["uid", "kind", "language", "prodId", "created", "updated"] {
        let mut properties = json!({});
        properties[property] = json!(5);
        assert_round_trip(properties);
    }
}

#[test]
fn speak_to_as_members_of_the_wrong_type_are_kept() {
    assert_round_trip(json!({"speakToAs": {"grammaticalGender": 5}}));
    assert_round_trip(json!({"speakToAs": {"pronouns": {"k1": {"pronouns": 5}}}}));
}

#[test]
fn anniversary_members_that_do_not_convert_are_kept() {
    let anniversary = json!({"kind": "birth", "date": {"@type": "PartialDate", "year": 1980}});
    assert_member(
        "anniversaries",
        anniversary.clone(),
        "date",
        &[
            json!({"year": 1980, "calendarScale": "example.com:x"}),
            json!({"year": 1980, "calendarScale": 5}),
            json!({"@type": "PartialDate", "year": 1980, "example.com:x": 1}),
        ],
    );
    assert_member(
        "anniversaries",
        anniversary,
        "place",
        &[
            json!({"full": 5}),
            json!({"full": "Rome", "coordinates": 5}),
        ],
    );
}

#[test]
fn an_unknown_kind_of_a_title_or_a_link_is_kept() {
    let title = json!({"name": "Boss"});
    assert_member("titles", title, "kind", &[json!("example.com:x"), json!(5)]);
    let uri = json!({"uri": "https://example.com/l"});
    for property in ["links", "schedulingAddresses", "cryptoKeys", "directories"] {
        assert_member(
            property,
            uri.clone(),
            "kind",
            &[json!("example.com:x"), json!(5)],
        );
    }
}

#[test]
fn values_that_are_not_objects_are_kept() {
    for property in [
        "members",
        "keywords",
        "relatedTo",
        "notes",
        "personalInfo",
        "nicknames",
        "anniversaries",
        "addresses",
        "organizations",
        "titles",
        "emails",
        "onlineServices",
        "phones",
        "preferredLanguages",
        "directories",
        "media",
        "calendars",
        "schedulingAddresses",
        "cryptoKeys",
        "links",
    ] {
        let mut properties = json!({});
        properties[property] = json!("x");
        assert_round_trip(properties);
    }
    assert_round_trip(json!({"speakToAs": {"pronouns": "x"}}));
    assert_round_trip(json!({"name": {"full": "A", "components": "x"}}));
    assert_round_trip(json!({"organizations": {"k1": {"name": "ACME", "units": "x"}}}));
}

#[test]
fn units_of_an_organization_without_a_name_stay_units() {
    let vcard = to_vcard(&json!({"organizations": {"k1": {"units": [{"name": "R&D"}]}}}));
    assert_line(&vcard, "ORG;PROP-ID=k1:;R&D");
    assert_eq!(
        to_json(&vcard)["organizations"]["k1"]["units"],
        json!([{"name": "R&D"}])
    );
}
