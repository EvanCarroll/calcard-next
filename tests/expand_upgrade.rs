/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! `JSCalendar::expand_between` upgrades JSCalendar 1.0 data, which is any
//! object without `version`, but copies the object only if it finds
//! something to upgrade. The instances must be those of the upgraded object.

#![cfg(feature = "js")]

use calcard_next::{common::timezone::Tz, icalendar::ICalendar, jscalendar::JSCalendar};
use jiff::Timestamp;
use std::{fs, path::Path};

fn corpus(dir: &str) -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/resources")
        .join(dir);
    let mut files = fs::read_dir(&dir)
        .unwrap_or_else(|error| panic!("{}: {error}", dir.display()))
        .map(|entry| entry.expect("entry").path())
        .collect::<Vec<_>>();
    files.sort();
    files
        .into_iter()
        .filter_map(|path| {
            let name = path.file_name()?.to_string_lossy().into_owned();
            Some((name, fs::read_to_string(&path).ok()?))
        })
        .collect()
}

/// Compares the instances of `calendar` with those of its upgraded copy.
/// Returns how many there are.
fn check(name: &str, calendar: &JSCalendar<'_, String, String>) -> usize {
    let mut upgraded = calendar.clone();
    upgraded.upgrade();
    let found = calendar.expand_between(Tz::UTC, Timestamp::MIN, Timestamp::MAX, 50);
    let expected = upgraded.expand_between(Tz::UTC, Timestamp::MIN, Timestamp::MAX, 50);
    assert_eq!(found.errors, expected.errors, "{name}");
    assert_eq!(found.instances.len(), expected.instances.len(), "{name}");
    for (found, expected) in found.instances.iter().zip(&expected.instances) {
        assert_eq!(
            (found.entry, found.recurrence_id, &found.start, &found.end),
            (
                expected.entry,
                expected.recurrence_id,
                &expected.start,
                &expected.end
            ),
            "{name}"
        );
        assert_eq!(
            found.object().to_string_pretty(),
            expected.object().to_string_pretty(),
            "{name}"
        );
    }
    found.instances.len()
}

#[test]
fn instances_are_those_of_the_upgraded_object() {
    let mut instances = 0;
    for dir in ["jscalendar", "jscalendar_v1"] {
        for (name, input) in corpus(dir) {
            let Ok(calendar) = JSCalendar::<String, String>::parse(input.trim()) else {
                continue;
            };
            instances += check(&name, &calendar);

            // The same without `version`, as JMAP data is, and as a lone
            // Event or Task.
            let mut json: serde_json::Value = serde_json::from_str(&input).expect("JSON");
            json.as_object_mut().expect("object").remove("version");
            let entries = json["entries"].as_array().cloned().unwrap_or_default();
            for json in entries.into_iter().chain([json]) {
                let json = json.to_string();
                let calendar = JSCalendar::<String, String>::parse(&json)
                    .unwrap_or_else(|error| panic!("{name}: {error}"));
                instances += check(&name, &calendar);
            }
        }
    }
    for (name, input) in corpus("ical") {
        let Ok(calendar) = ICalendar::parse(&input) else {
            continue;
        };
        let Ok(calendar) = calendar.into_jscalendar::<String, String>() else {
            continue;
        };
        instances += check(&name, &calendar);
    }
    assert!(instances > 1000, "{instances} instances");
}

/// A lone Event without `version` has nothing to upgrade but its version,
/// which its instances carry.
#[test]
fn a_lone_object_without_version_becomes_version_2() {
    let calendar = JSCalendar::<String, String>::parse(
        r#"{"@type": "Event", "uid": "a", "start": "2026-01-01T09:00:00",
            "recurrenceRule": {"@type": "RecurrenceRule", "frequency": "daily", "count": 2},
            "recurrenceOverrides": {"2026-01-02T09:00:00": {"title": "second"}}}"#,
    )
    .expect("parses");
    let found = calendar.expand_between(Tz::UTC, Timestamp::MIN, Timestamp::MAX, 10);
    let objects = found
        .instances
        .iter()
        .map(|instance| {
            serde_json::from_str::<serde_json::Value>(&instance.object().to_string_pretty())
                .expect("JSON")
        })
        .collect::<Vec<_>>();
    assert_eq!(
        objects,
        [
            serde_json::json!({"@type": "Event", "uid": "a", "version": "2.0",
                "start": "2026-01-01T09:00:00"}),
            serde_json::json!({"@type": "Event", "uid": "a", "version": "2.0",
                "start": "2026-01-02T09:00:00", "title": "second"}),
        ]
    );
}
