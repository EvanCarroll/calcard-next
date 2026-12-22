/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! A conversion writes the same bytes every time, in every process: the
//! members of a converted object are in the order the conversion first sets
//! them, which is the order of the properties of the source, and no order
//! comes from a hash map (whose order differs from one process to the next).

#![cfg(feature = "js")]

use calcard_next::{
    Entry, Parser, icalendar::ICalendar, jscalendar::JSCalendar, jscontact::JSContact, vcard::VCard,
};
use std::{fmt::Write, fs, path::PathBuf, process::Command};

/// Set for the child processes of `the_corpus_converts_alike_in_every_process`.
const CHILD: &str = "CALCARD_NEXT_PRINT_CORPUS";
const BEGIN: &str = "-----BEGIN CORPUS-----";
const END: &str = "-----END CORPUS-----";

fn corpus(kind: &str) -> Vec<(String, String)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/resources")
        .join(kind);
    let mut files = fs::read_dir(dir)
        .expect("corpus directory")
        .map(|entry| entry.expect("directory entry").path())
        .collect::<Vec<_>>();
    files.sort();
    files
        .into_iter()
        .map(|path| {
            (
                format!("{kind}/{}", path.file_name().unwrap().to_string_lossy()),
                fs::read_to_string(&path).expect("corpus file"),
            )
        })
        .collect()
}

fn render_icalendar(out: &mut String, name: &str, input: &str) {
    let Entry::ICalendar(ical) = Parser::new(input).entry() else {
        panic!("expected iCalendar in {name}");
    };
    let (jscal, report) = ical
        .into_jscalendar_with_report::<String, String>(Default::default())
        .expect("converts");
    writeln!(out, "== {name}\n{}", jscal.to_string_pretty()).unwrap();
    for diagnostic in report {
        writeln!(out, "report: {diagnostic}").unwrap();
    }
    for diagnostic in jscal.diagnostics() {
        writeln!(out, "converted: {diagnostic}").unwrap();
    }
    match jscal.into_icalendar() {
        Ok(ical) => {
            writeln!(out, "--\n{ical}").unwrap();
            for event in ical
                .expand_dates(calcard_next::common::timezone::Tz::Floating, 50)
                .events
            {
                writeln!(out, "#{} {}", event.comp_id, event.start.timestamp()).unwrap();
            }
        }
        Err(error) => writeln!(out, "--\n<error: {error}>").unwrap(),
    }
}

fn render_vcard(out: &mut String, name: &str, input: &str) {
    let mut parser = Parser::new(input);
    writeln!(out, "== {name}").unwrap();
    while let Entry::VCard(vcard) = parser.entry() {
        let (jscontact, report) =
            vcard.into_jscontact_with_report::<String, String>(Default::default());
        writeln!(out, "{}", jscontact.to_string_pretty()).unwrap();
        for diagnostic in report {
            writeln!(out, "report: {diagnostic}").unwrap();
        }
        for diagnostic in jscontact.diagnostics() {
            writeln!(out, "converted: {diagnostic}").unwrap();
        }
        writeln!(out, "--\n{}", jscontact.into_vcard()).unwrap();
    }
}

fn render_jscalendar(out: &mut String, name: &str, input: &str) {
    let mut jscal = JSCalendar::<String, String>::parse(input.trim()).expect("parses");
    let (ical, report) = jscal
        .clone()
        .into_icalendar_with_report()
        .expect("converts");
    writeln!(out, "== {name}\n{ical}").unwrap();
    for diagnostic in report {
        writeln!(out, "report: {diagnostic}").unwrap();
    }
    let back = ical.into_jscalendar::<String, String>().expect("converts");
    writeln!(out, "--\n{}", back.to_string_pretty()).unwrap();
    jscal.upgrade();
    writeln!(out, "--\n{}", jscal.to_string_pretty()).unwrap();
}

fn render_jscontact(out: &mut String, name: &str, input: &str) {
    let jscontact = JSContact::<String, String>::parse(input.trim()).expect("parses");
    let (vcard, report) = jscontact.into_vcard_with_report();
    writeln!(out, "== {name}\n{vcard}").unwrap();
    for diagnostic in report {
        writeln!(out, "report: {diagnostic}").unwrap();
    }
    let back = vcard.into_jscontact::<String, String>();
    writeln!(out, "--\n{}", back.to_string_pretty()).unwrap();
}

/// Every conversion of every corpus file, in both directions.
fn render_corpus() -> String {
    let mut out = String::new();
    for (name, input) in corpus("ical") {
        render_icalendar(&mut out, &name, &input);
    }
    for (name, input) in corpus("vcard") {
        render_vcard(&mut out, &name, &input);
    }
    for (name, input) in corpus("charset") {
        if name.ends_with(".ics") {
            render_icalendar(&mut out, &name, &input);
        } else {
            render_vcard(&mut out, &name, &input);
        }
    }
    for kind in ["jscalendar", "jscalendar_v1"] {
        for (name, input) in corpus(kind) {
            render_jscalendar(&mut out, &name, &input);
        }
    }
    for (name, input) in corpus("jscontact") {
        render_jscontact(&mut out, &name, &input);
    }
    out
}

#[track_caller]
fn assert_same(first: &str, second: &str, what: &str) {
    if first != second {
        let difference = first
            .lines()
            .zip(second.lines())
            .enumerate()
            .find(|(_, (a, b))| a != b)
            .map(|(line, (a, b))| format!("line {}:\n  first:  {a}\n  second: {b}", line + 1))
            .unwrap_or_else(|| "the length".to_string());
        panic!("{what} differ at {difference}");
    }
}

/// Each hash map of a process has its own seed, so two conversions in one
/// process already see different hash orders.
#[test]
fn the_corpus_converts_alike_twice() {
    let first = render_corpus();
    if std::env::var_os(CHILD).is_some() {
        println!("{BEGIN}\n{first}{END}");
        return;
    }
    assert!(first.len() > 100_000, "the corpus is converted");
    assert_same(&first, &render_corpus(), "two conversions in one process");
}

/// Hash seeds differ from process to process: this runs the test above in
/// new processes, which print what they converted.
#[test]
fn the_corpus_converts_alike_in_every_process() {
    let here = render_corpus();
    let exe = std::env::current_exe().expect("test executable");
    for run in 1..=5 {
        let output = Command::new(&exe)
            .args(["the_corpus_converts_alike_twice", "--exact", "--nocapture"])
            .env(CHILD, "1")
            .output()
            .expect("runs the test executable");
        assert!(output.status.success(), "child process {run} failed");
        let stdout = String::from_utf8(output.stdout).expect("UTF-8");
        let start = stdout.find(BEGIN).expect("begin marker") + BEGIN.len() + 1;
        let end = stdout.rfind(END).expect("end marker");
        assert_same(
            &here,
            &stdout[start..end],
            &format!("this process and child process {run}"),
        );
    }
}

fn keys(json: &str) -> Vec<String> {
    // The members as written: `serde_json::Value` would sort them.
    json.lines()
        .filter_map(|line| line.strip_prefix("  \""))
        .filter_map(|line| line.split_once('"'))
        .map(|(key, _)| key.to_string())
        .collect()
}

fn event(properties: &[&str]) -> String {
    let ical = ICalendar::parse(format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\n{}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        properties.join("\r\n")
    ))
    .expect("parses");
    let jscal = ical
        .into_jscalendar_with_options(
            calcard_next::jscalendar::import::JSCalendarConversionOptions::default()
                .include_ical_components(false)
                .return_first(true),
        )
        .expect("converts");
    let jscal: JSCalendar<'_, String, String> = jscal;
    jscal.to_string_pretty()
}

/// "@type" and "uid" lead an Event. The start and what is relative to it are
/// converted before the rest (they are needed to convert the rest), and
/// everything else is in the order of the component. The time zone is known
/// once all of it is read, so it comes last.
#[test]
fn the_members_of_an_event_follow_the_component() {
    let rest = [
        "SUMMARY:Title",
        "DESCRIPTION:Text",
        "PRIORITY:1",
        "CATEGORIES:a",
        "COLOR:red",
        "SEQUENCE:2",
    ];
    let fixed = [
        "UID:u1",
        "DTEND;TZID=Europe/Berlin:20260301T110000",
        "DTSTART;TZID=Europe/Berlin:20260301T100000",
    ];

    let mut properties = rest.to_vec();
    properties.extend(fixed);
    assert_eq!(
        keys(&event(&properties)),
        [
            "@type",
            "uid",
            "start",
            "duration",
            "title",
            "description",
            "priority",
            "keywords",
            "color",
            "sequence",
            "timeZone"
        ]
    );

    let mut properties = fixed.to_vec();
    properties.extend(rest.iter().rev());
    assert_eq!(
        keys(&event(&properties)),
        [
            "@type",
            "uid",
            "start",
            "duration",
            "sequence",
            "color",
            "keywords",
            "priority",
            "description",
            "title",
            "timeZone"
        ]
    );
}

fn card(properties: &[&str]) -> JSContact<'static, String, String> {
    VCard::parse(format!(
        "BEGIN:VCARD\r\nVERSION:4.0\r\n{}\r\nEND:VCARD\r\n",
        properties.join("\r\n")
    ))
    .expect("parses")
    .into_jscontact_with_options(
        calcard_next::jscontact::import::JSContactConversionOptions::default()
            .include_vcard_parameters(false),
    )
}

/// "@type" and "version" lead a Card, and the rest is in the order of the
/// vCard, with what is in another language than the card's last.
#[test]
fn the_members_of_a_card_follow_the_vcard() {
    let properties = [
        "NOTE:Text",
        "TITLE;LANGUAGE=fr:Patron",
        "TEL:+1-555-0100",
        "EMAIL:a@example.com",
        "TITLE;LANGUAGE=de:Chef",
        "UID:u1",
        "NICKNAME:Al",
        "FN:Alice",
        "TITLE:Boss",
    ];
    assert_eq!(
        keys(&card(&properties).to_string_pretty()),
        [
            "@type",
            "version",
            "notes",
            "phones",
            "emails",
            "uid",
            "nicknames",
            "name",
            "titles",
            "localizations"
        ]
    );

    let mut reversed = properties;
    reversed.reverse();
    let card = card(&reversed);
    assert_eq!(
        keys(&card.to_string_pretty()),
        [
            "@type",
            "version",
            "titles",
            "name",
            "nicknames",
            "uid",
            "emails",
            "phones",
            "notes",
            "localizations"
        ]
    );

    // The languages are in the order of the vCard, both in the Card and in
    // the vCard it converts back to.
    let languages = card
        .as_value()
        .as_object()
        .expect("an object")
        .iter()
        .find_map(|(key, value)| {
            (key.to_cow() == "localizations").then(|| {
                value
                    .as_object()
                    .expect("an object")
                    .keys()
                    .map(|key| key.to_cow().into_owned())
                    .collect::<Vec<_>>()
            })
        });
    assert_eq!(
        languages.as_deref(),
        Some(&["de".to_string(), "fr".to_string()][..])
    );
    let vcard = card.into_vcard().to_string();
    let titles = vcard
        .lines()
        .filter(|line| line.starts_with("TITLE"))
        .collect::<Vec<_>>();
    assert_eq!(titles.len(), 3, "{vcard}");
    assert!(titles[0].ends_with(":Boss"), "{vcard}");
    assert!(titles[1].contains("LANGUAGE=de"), "{vcard}");
    assert!(titles[2].contains("LANGUAGE=fr"), "{vcard}");
}
