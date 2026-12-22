/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! Benchmarks over the corpus in `tests/resources`, and over a few synthetic
//! inputs for the paths the corpus does not stress: long text values, and
//! recurrence rules far from the queried time range.
//!
//! Run with `cargo bench`, or one group with `cargo bench -- parse`.

use calcard_next::{
    Entry, Parser,
    common::timezone::Tz,
    icalendar::ICalendar,
    vcard::{VCard, VCardVersion},
};
#[cfg(feature = "js")]
use calcard_next::{jscalendar::JSCalendar, jscontact::JSContact};
use criterion::{BatchSize, Criterion, Throughput, criterion_group, criterion_main};
use jiff::Timestamp;
use std::{fmt::Write, fs, hint::black_box, path::Path, str::FromStr};

/// The files of `tests/resources/<dir>`, in name order.
fn corpus(dir: &str) -> Vec<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/resources")
        .join(dir);
    let mut files: Vec<_> = fs::read_dir(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|file| String::from_utf8_lossy(&fs::read(file).unwrap()).into_owned())
        .collect()
}

fn bytes(inputs: &[String]) -> Throughput {
    Throughput::Bytes(inputs.iter().map(|input| input.len() as u64).sum())
}

fn icalendars(inputs: &[String]) -> Vec<ICalendar> {
    inputs
        .iter()
        .flat_map(|input| {
            let mut parser = Parser::new(input);
            std::iter::from_fn(move || match parser.entry() {
                Entry::Eof => None,
                entry => Some(entry),
            })
        })
        .filter_map(|entry| match entry {
            Entry::ICalendar(ical) => Some(ical),
            _ => None,
        })
        .collect()
}

fn vcards(inputs: &[String]) -> Vec<VCard> {
    inputs
        .iter()
        .flat_map(|input| {
            let mut parser = Parser::new(input);
            std::iter::from_fn(move || match parser.entry() {
                Entry::Eof => None,
                entry => Some(entry),
            })
        })
        .filter_map(|entry| match entry {
            Entry::VCard(vcard) => Some(vcard),
            _ => None,
        })
        .collect()
}

fn parse_all(inputs: &[String]) -> usize {
    let mut entries = 0;
    for input in inputs {
        let mut parser = Parser::new(input);
        loop {
            match parser.entry() {
                Entry::Eof => break,
                entry => {
                    black_box(entry);
                    entries += 1;
                }
            }
        }
    }
    entries
}

/// A calendar of `events` events whose descriptions need escaping and
/// folding: the tokenizer's and the writer's slow paths.
fn long_text_calendar(events: usize) -> String {
    let mut ics = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//bench//EN\r\n");
    for event in 0..events {
        write!(
            ics,
            "BEGIN:VEVENT\r\nUID:event-{event}@example.com\r\nDTSTAMP:20260101T000000Z\r\n\
             DTSTART;TZID=America/Chicago:20260105T090000\r\nSUMMARY:Planning\\, part {event}\r\n\
             DESCRIPTION:"
        )
        .unwrap();
        // Folded at 75 octets, as a writer would.
        let text = "Agenda\\; notes\\, and a long paragraph of ordinary text. ".repeat(40);
        for (line, chunk) in text.as_bytes().chunks(73).enumerate() {
            if line > 0 {
                ics.push_str("\r\n ");
            }
            ics.push_str(std::str::from_utf8(chunk).unwrap());
        }
        ics.push_str("\r\nATTENDEE;CN=\"Doe, Jane\";ROLE=REQ-PARTICIPANT;PARTSTAT=ACCEPTED;RSVP=TRUE:mailto:jane@example.com\r\nEND:VEVENT\r\n");
    }
    ics.push_str("END:VCALENDAR\r\n");
    ics
}

fn recurring(rule: &str) -> ICalendar {
    let ics = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//bench//EN\r\nBEGIN:VEVENT\r\n\
         UID:series@example.com\r\nDTSTAMP:20000101T000000Z\r\n\
         DTSTART;TZID=America/Chicago:20000103T090000\r\nDURATION:PT1H\r\n\
         RRULE:{rule}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    );
    icalendars(&[ics]).remove(0)
}

fn parse(c: &mut Criterion) {
    let ical = corpus("ical");
    let vcard = corpus("vcard");
    let long_text = vec![long_text_calendar(200)];

    let mut group = c.benchmark_group("parse");
    for (name, inputs) in [
        ("ical_corpus", &ical),
        ("vcard_corpus", &vcard),
        ("ical_long_text", &long_text),
    ] {
        group.throughput(bytes(inputs));
        group.bench_function(name, |b| b.iter(|| parse_all(black_box(inputs))));
    }
    group.finish();
}

fn write(c: &mut Criterion) {
    let ical = icalendars(&corpus("ical"));
    let vcard = vcards(&corpus("vcard"));
    let long_text = icalendars(&[long_text_calendar(200)]);

    let mut group = c.benchmark_group("write");
    for (name, calendars) in [("ical_corpus", &ical), ("ical_long_text", &long_text)] {
        group.bench_function(name, |b| {
            let mut out = String::with_capacity(1 << 20);
            b.iter(|| {
                out.clear();
                for calendar in calendars {
                    calendar.write_to(&mut out).unwrap();
                }
                black_box(out.len())
            })
        });
    }
    group.bench_function("vcard_corpus", |b| {
        let mut out = String::with_capacity(1 << 16);
        b.iter(|| {
            out.clear();
            for card in &vcard {
                card.write_to(&mut out, VCardVersion::V4_0).unwrap();
            }
            black_box(out.len())
        })
    });
    group.finish();
}

fn expand(c: &mut Criterion) {
    let chicago = Tz::from_str("America/Chicago").unwrap();
    let ical = icalendars(&corpus("ical"));
    let window = |from: &str, to: &str| {
        (
            Timestamp::from_str(from).unwrap(),
            Timestamp::from_str(to).unwrap(),
        )
    };

    let mut group = c.benchmark_group("expand");
    group.bench_function("ical_corpus", |b| {
        b.iter(|| {
            for calendar in &ical {
                black_box(calendar.expand_dates(chicago, 1000));
            }
        })
    });

    // One week, 26 years after DTSTART: what a server's time-range query on
    // an old series costs.
    let (start, end) = window("2026-06-01T00:00:00Z", "2026-06-08T00:00:00Z");
    for (name, rule) in [
        ("daily_far_window", "FREQ=DAILY"),
        ("weekly_byday_far_window", "FREQ=WEEKLY;BYDAY=MO,WE,FR"),
        ("monthly_nth_far_window", "FREQ=MONTHLY;BYDAY=2TU"),
        ("yearly_far_window", "FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU"),
        ("hourly_far_window", "FREQ=HOURLY;INTERVAL=6"),
    ] {
        let calendar = recurring(rule);
        group.bench_function(name, |b| {
            b.iter(|| black_box(calendar.expand_dates_between(chicago, start, end, 100_000)))
        });
    }

    // The first instances of a series: the cost per generated instance.
    let (start, end) = window("2000-01-01T00:00:00Z", "2003-01-01T00:00:00Z");
    for (name, rule) in [
        ("daily_from_start", "FREQ=DAILY"),
        (
            "minutely_from_start",
            "FREQ=MINUTELY;INTERVAL=30;COUNT=5000",
        ),
    ] {
        let calendar = recurring(rule);
        group.bench_function(name, |b| {
            b.iter(|| black_box(calendar.expand_dates_between(chicago, start, end, 100_000)))
        });
    }
    group.finish();
}

#[cfg(feature = "js")]
fn convert(c: &mut Criterion) {
    let ical = icalendars(&corpus("ical"));
    let vcard = vcards(&corpus("vcard"));
    let jscalendar = corpus("jscalendar");
    let jscontact = corpus("jscontact");
    let jscalendar_converted: Vec<String> = ical
        .iter()
        .filter_map(|calendar| calendar.clone().into_jscalendar::<String, String>().ok())
        .map(|jscalendar| jscalendar.to_string_pretty())
        .collect();

    let mut group = c.benchmark_group("convert");
    group.bench_function("ical_to_jscalendar", |b| {
        b.iter_batched(
            || ical.clone(),
            |calendars| {
                for calendar in calendars {
                    black_box(calendar.into_jscalendar::<String, String>().ok());
                }
            },
            BatchSize::LargeInput,
        )
    });
    group.bench_function("vcard_to_jscontact", |b| {
        b.iter_batched(
            || vcard.clone(),
            |cards| {
                for card in cards {
                    black_box(card.into_jscontact::<String, String>());
                }
            },
            BatchSize::SmallInput,
        )
    });
    for (name, inputs) in [
        ("jscalendar_parse", &jscalendar),
        ("jscalendar_parse_converted", &jscalendar_converted),
    ] {
        group.throughput(bytes(inputs));
        group.bench_function(name, |b| {
            b.iter(|| {
                for input in inputs {
                    black_box(JSCalendar::<String, String>::parse(input.trim()).ok());
                }
            })
        });
    }
    for (name, inputs) in [
        ("jscalendar_to_ical", &jscalendar),
        ("jscalendar_to_ical_converted", &jscalendar_converted),
    ] {
        group.bench_function(name, |b| {
            b.iter_batched(
                || {
                    inputs
                        .iter()
                        .filter_map(|input| JSCalendar::<String, String>::parse(input.trim()).ok())
                        .collect::<Vec<_>>()
                },
                |calendars| {
                    for calendar in calendars {
                        black_box(calendar.into_icalendar().ok());
                    }
                },
                BatchSize::LargeInput,
            )
        });
    }
    group.bench_function("jscontact_to_vcard", |b| {
        b.iter_batched(
            || {
                jscontact
                    .iter()
                    .filter_map(|input| JSContact::<String, String>::parse(input.trim()).ok())
                    .collect::<Vec<_>>()
            },
            |cards| {
                for card in cards {
                    black_box(card.into_vcard());
                }
            },
            BatchSize::SmallInput,
        )
    });
    group.finish();

    let chicago = Tz::from_str("America/Chicago").unwrap();
    let parsed: Vec<_> = jscalendar_converted
        .iter()
        .filter_map(|input| JSCalendar::<String, String>::parse(input).ok())
        .collect();
    let mut group = c.benchmark_group("expand");
    group.bench_function("jscalendar_converted_corpus", |b| {
        b.iter(|| {
            for calendar in &parsed {
                black_box(calendar.expand_between(chicago, Timestamp::MIN, Timestamp::MAX, 1000));
            }
        })
    });
    // With the object of every instance, which is built on request.
    group.bench_function("jscalendar_converted_corpus_objects", |b| {
        b.iter(|| {
            for calendar in &parsed {
                let expand = calendar.expand_between(chicago, Timestamp::MIN, Timestamp::MAX, 1000);
                for instance in &expand.instances {
                    black_box(instance.object());
                }
            }
        })
    });
    group.finish();
}

#[cfg(not(feature = "js"))]
fn convert(_: &mut Criterion) {}

criterion_group!(benches, parse, write, expand, convert);
criterion_main!(benches);
