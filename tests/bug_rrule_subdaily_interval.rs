/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The instances of a MINUTELY or SECONDLY rule are DTSTART plus a multiple
//! of INTERVAL: "The INTERVAL rule part contains a positive integer
//! representing at which intervals the recurrence rule repeats" (RFC 5545,
//! Section 3.3.10). BYHOUR, BYMINUTE, BYSECOND and the day parts only remove
//! instances; the search for the next one that they allow must not leave the
//! multiples of INTERVAL.

use calcard_next::{
    common::timezone::Tz,
    icalendar::{ICalendar, dates::CalendarExpand},
};
use jiff::{SignedDuration, Timestamp, civil::Weekday, tz::TimeZone};

fn expand(dtstart: &str, rrule: &str, limit: usize) -> CalendarExpand {
    ICalendar::parse(format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n\
         BEGIN:VEVENT\r\nUID:a\r\nDTSTART:{dtstart}\r\nRRULE:{rrule}\r\nEND:VEVENT\r\n\
         END:VCALENDAR\r\n"
    ))
    .expect("parses")
    .expand_dates(Tz::UTC, limit)
}

fn starts(expand: &CalendarExpand) -> Vec<Timestamp> {
    expand
        .events
        .iter()
        .map(|event| event.start.timestamp())
        .collect()
}

/// The first `count` times from `start`, `step` apart, that `allowed`
/// accepts.
fn every(
    start: &str,
    step: SignedDuration,
    count: usize,
    allowed: impl Fn(&jiff::ZonedDateTime) -> bool,
) -> Vec<Timestamp> {
    let start: Timestamp = start.parse().expect("timestamp");
    (0..)
        .map(|n| start + step * n)
        .filter(|instant| allowed(&instant.to_zoned_datetime(TimeZone::UTC)))
        .take(count)
        .collect()
}

#[test]
fn minutely_with_byhour_keeps_to_the_interval() {
    // 10:00, 10:07, ..., 10:56; the next day 10:04, since 11:03 is the next
    // multiple of 7 minutes and a day has 1440 = 7 * 205 + 5 minutes.
    let found = expand("20260105T100000Z", "FREQ=MINUTELY;INTERVAL=7;BYHOUR=10", 40);
    assert_eq!(
        starts(&found),
        every(
            "2026-01-05T10:00:00Z",
            SignedDuration::from_mins(7),
            40,
            |time| time.hour() == 10
        )
    );
    assert!(found.errors.is_empty(), "{:?}", found.errors);
}

#[test]
fn minutely_with_byminute_and_byday_keeps_to_the_interval() {
    // On a day that BYDAY removes, the search moves to the next day; it must
    // then not skip that day as well.
    let found = expand(
        "20260105T000000Z",
        "FREQ=MINUTELY;INTERVAL=45;BYMINUTE=30;BYDAY=MO,WE",
        40,
    );
    assert_eq!(
        starts(&found),
        every(
            "2026-01-05T00:00:00Z",
            SignedDuration::from_mins(45),
            40,
            |time| time.minute() == 30
                && matches!(time.weekday(), Weekday::Monday | Weekday::Wednesday)
        )
    );
}

#[test]
fn secondly_with_byminute_keeps_to_the_interval() {
    let found = expand(
        "20260105T100000Z",
        "FREQ=SECONDLY;INTERVAL=7;BYMINUTE=0,1;BYHOUR=10,11",
        60,
    );
    assert_eq!(
        starts(&found),
        every(
            "2026-01-05T10:00:00Z",
            SignedDuration::from_secs(7),
            60,
            |time| time.minute() <= 1 && matches!(time.hour(), 10 | 11)
        )
    );
}

/// The multiples of INTERVAL never reach a time the BYxxx parts allow: every
/// second hour from 09:00 is an odd hour. The series has no instances from
/// the rule, which is not an error: the search was not abandoned, it ended.
#[test]
fn a_rule_whose_interval_never_reaches_an_allowed_time_is_empty() {
    for (dtstart, rrule) in [
        ("20260105T090000Z", "FREQ=HOURLY;INTERVAL=2;BYHOUR=10"),
        ("20260105T090000Z", "FREQ=MINUTELY;INTERVAL=30;BYMINUTE=15"),
        ("20260105T090000Z", "FREQ=SECONDLY;INTERVAL=2;BYSECOND=1"),
        (
            "20260105T090000Z",
            "FREQ=SECONDLY;INTERVAL=7200;BYHOUR=10;BYDAY=MO",
        ),
    ] {
        let found = expand(dtstart, rrule, 10);
        assert!(found.events.is_empty(), "{rrule}: {:?}", found.events);
        assert!(found.errors.is_empty(), "{rrule}: {:?}", found.errors);
    }
}

/// An allowed time that the multiples of INTERVAL reach only after days is
/// found: 7 hours from 09:00 reach 10:00 after 7 hours times 7.
#[test]
fn a_rule_whose_interval_reaches_an_allowed_time_late_finds_it() {
    let found = expand("20260105T090000Z", "FREQ=HOURLY;INTERVAL=7;BYHOUR=10", 5);
    assert_eq!(
        starts(&found),
        every(
            "2026-01-05T09:00:00Z",
            SignedDuration::from_hours(7),
            5,
            |time| time.hour() == 10
        )
    );
    assert!(found.errors.is_empty(), "{:?}", found.errors);
}
