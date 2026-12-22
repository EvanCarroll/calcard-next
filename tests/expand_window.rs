/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! Expansion of a time range skips the part of a series before the range.
//! The result must be what expanding from the start of the series gives for
//! the range: the same instances, with the same recurrence ids, overrides and
//! exclusions.

#[path = "support/rule_matrix.rs"]
mod rule_matrix;

use calcard_next::{
    common::timezone::Tz,
    icalendar::{
        ICalendar,
        dates::{CalendarEvent, CalendarExpand, TimeOrDelta},
    },
};
use jiff::{SignedDuration, Timestamp, ZonedDateTime, tz::TimeZone};
use rule_matrix::{Case, cases};
use std::str::FromStr;

type Event = CalendarEvent<ZonedDateTime, TimeOrDelta<ZonedDateTime, SignedDuration>>;

const LIMIT: usize = 10_000_000;

fn default_tz() -> Tz {
    Tz::from_str("America/New_York").expect("time zone")
}

/// Whether an event is in the range that starts at `start`, given that it
/// is in the one that ends at the same time and has no start (RFC 4791,
/// Section 9.9).
fn starts_in_range(event: &Event, start: Timestamp) -> bool {
    let event_start = event.start.timestamp();
    let event_end = match &event.end {
        TimeOrDelta::Time(end) => end.timestamp(),
        TimeOrDelta::Delta(delta) => event_start + *delta,
    };
    if event_end > event_start {
        start < event_end
    } else {
        start <= event_start
    }
}

/// Expands the calendar for each range of the case, and from the beginning
/// of time up to the end of the range, and compares them.
fn check(case: &Case, calendar: &str, what: &str) -> usize {
    let calendar = ICalendar::parse(calendar).expect("parses");
    let mut instances = 0;
    for (start, end) in &case.windows {
        let ranged = calendar.expand_dates_between(default_tz(), *start, *end, LIMIT);
        let CalendarExpand { events, errors } =
            calendar.expand_dates_between(default_tz(), Timestamp::MIN, *end, LIMIT);
        let expected = events
            .into_iter()
            .filter(|event| starts_in_range(event, *start))
            .collect::<Vec<_>>();
        assert!(
            ranged.events == expected,
            "{what} {} {} from {start} to {end}: {} instances, expected {}\n{:#?}\n{:#?}",
            case.dtstart,
            case.rule,
            ranged.events.len(),
            expected.len(),
            ranged.events.iter().take(4).collect::<Vec<_>>(),
            expected.iter().take(4).collect::<Vec<_>>(),
        );
        assert_eq!(
            ranged.errors, errors,
            "{what} {} {} from {start} to {end}",
            case.dtstart, case.rule
        );
        instances += expected.len();
    }
    instances
}

fn utc(instant: Timestamp) -> String {
    instant
        .to_zoned_datetime(TimeZone::UTC)
        .strftime("%Y%m%dT%H%M%SZ")
        .to_string()
}

#[test]
fn a_range_gives_the_instances_of_the_whole_series() {
    let cases = cases();
    let mut instances = 0;
    for case in &cases {
        instances += check(case, &case.calendar("", ""), "rule");
    }
    // The ranges are not all empty.
    assert!(instances > 50 * cases.len(), "{instances} instances");
}

/// EXDATE, RDATE and overrides before the range, at instances of the rule
/// and between them.
#[test]
fn a_range_keeps_what_is_before_it() {
    let mut checked = 0;
    for case in cases() {
        // The first range is far from the start.
        let (range_start, _) = case.windows[0];
        let calendar = ICalendar::parse(case.calendar("", "")).expect("parses");
        let before = calendar
            .expand_dates_between(default_tz(), Timestamp::MIN, range_start, 40)
            .events;
        if before.len() < 12 || !matches!(case.freq, "MONTHLY" | "WEEKLY" | "DAILY" | "HOURLY") {
            continue;
        }
        checked += 1;
        let instant = |index: usize| before[index].start.timestamp();
        let minute = SignedDuration::from_mins(1);
        let hour = SignedDuration::from_hours(1);
        let far = range_start.duration_since(instant(5));

        let exdate = format!("EXDATE:{},{}\r\n", utc(instant(3)), utc(instant(7)));
        // At an instance, in another time zone and with its own end in the
        // range; and between instances.
        let rdate = format!(
            "RDATE;VALUE=PERIOD:{}/{}\r\nRDATE;TZID=Asia/Tokyo:{}\r\nRDATE:{}\r\n",
            utc(instant(4)),
            utc(range_start + hour),
            instant(6)
                .to_zoned_datetime(TimeZone::get("Asia/Tokyo").expect("time zone"))
                .strftime("%Y%m%dT%H%M%S"),
            utc(instant(8) + minute),
        );
        let overriding = |rid: Timestamp, range: &str, start: Timestamp, summary: &str| {
            format!(
                "BEGIN:VEVENT\r\nUID:a\r\nRECURRENCE-ID{range}:{}\r\nDTSTART:{}\r\n\
                 DURATION:PT2H\r\nSUMMARY:{summary}\r\nEND:VEVENT\r\n",
                utc(rid),
                utc(start)
            )
        };
        // Moved into the range, moved a little, and not at an instance.
        let moved = overriding(instant(5), "", range_start + hour, "moved")
            + &overriding(instant(9), "", instant(9) + minute, "nudged")
            + &overriding(instant(2) + minute, "", range_start + minute, "stray");
        // Shifts and lengthens every later instance.
        let this_and_future = |shift: SignedDuration| {
            overriding(
                instant(5),
                ";RANGE=THISANDFUTURE",
                instant(5) + shift,
                "shifted",
            )
        };

        check(&case, &case.calendar(&exdate, ""), "EXDATE");
        check(&case, &case.calendar(&rdate, ""), "RDATE");
        check(&case, &case.calendar("", &moved), "override");
        check(
            &case,
            &case.calendar(&exdate, &this_and_future(hour * 3)),
            "THISANDFUTURE later",
        );
        check(
            &case,
            &case.calendar(&rdate, &this_and_future(-hour * 30)),
            "THISANDFUTURE earlier",
        );
        check(
            &case,
            &case.calendar(
                "",
                &(this_and_future(far) + &moved.replace(&utc(instant(5)), &utc(instant(10)))),
            ),
            "THISANDFUTURE into the range",
        );
    }
    assert!(checked > 100, "{checked} series");
}

#[cfg(feature = "js")]
#[test]
fn a_jscalendar_range_gives_the_instances_of_the_whole_series() {
    use calcard_next::jscalendar::JSCalendar;

    let mut instances = 0;
    for case in cases() {
        let Some(calendar) = ICalendar::parse(case.calendar("", ""))
            .expect("parses")
            .into_jscalendar::<String, String>()
            .ok()
        else {
            continue;
        };
        let mut calendar = calendar.to_string_pretty();
        // An override before the first range, and an excluded instance.
        let (range_start, _) = case.windows[0];
        let local = |instant: Timestamp| {
            instant
                .to_zoned_datetime(TimeZone::UTC)
                .strftime("%Y-%m-%dT%H:%M:%S")
                .to_string()
        };
        if case.dtstart.ends_with('Z') {
            let first = case.start;
            calendar = calendar.replacen(
                "\"recurrenceRule\"",
                &format!(
                    "\"recurrenceOverrides\": {{\"{}\": {{\"start\": \"{}\"}}, \
                     \"{}\": {{\"excluded\": true}}}}, \"recurrenceRule\"",
                    local(first),
                    local(range_start + SignedDuration::from_mins(1)),
                    local(range_start),
                ),
                1,
            );
        }
        let calendar = JSCalendar::<String, String>::parse(&calendar).expect("parses");
        for (start, end) in &case.windows {
            let ranged = calendar.expand_between(default_tz(), *start, *end, LIMIT);
            let whole = calendar.expand_between(default_tz(), Timestamp::MIN, *end, LIMIT);
            let expected = whole
                .instances
                .iter()
                .filter(|instance| {
                    if instance.end > instance.start {
                        *start < instance.end.timestamp()
                    } else {
                        *start <= instance.start.timestamp()
                    }
                })
                .map(|instance| (instance.recurrence_id, &instance.start, &instance.end))
                .collect::<Vec<_>>();
            let found = ranged
                .instances
                .iter()
                .map(|instance| (instance.recurrence_id, &instance.start, &instance.end))
                .collect::<Vec<_>>();
            assert!(
                found == expected,
                "{} {} from {start} to {end}: {} instances, expected {}",
                case.dtstart,
                case.rule,
                found.len(),
                expected.len()
            );
            assert_eq!(
                ranged.errors, whole.errors,
                "{} {}",
                case.dtstart, case.rule
            );
            instances += found.len();
        }
    }
    assert!(instances > 10_000, "{instances} instances");
}
