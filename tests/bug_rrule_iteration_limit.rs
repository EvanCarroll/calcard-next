/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The search for the next instance of a recurrence rule is abandoned after a
//! fixed number of periods without one. Expansion must report that, unless
//! the search had already covered the whole series or the requested range.

use calcard_next::{
    common::timezone::Tz,
    icalendar::{ICalendar, dates::CalendarExpand},
};
use jiff::Timestamp;

/// Every day is searched for a February 30: 100,000 days, about 273 years.
const FEBRUARY_30: &str = "FREQ=DAILY;BYMONTH=2;BYMONTHDAY=30";

/// An hour has one instance, never a second one: 100,000 hours, about 11
/// years.
const SECOND_OF_ONE: &str = "FREQ=HOURLY;BYMINUTE=0;BYSETPOS=2";

fn ts(s: &str) -> Timestamp {
    s.parse().expect("timestamp")
}

fn expand(dtstart: &str, rrule: &str, extra: &str, end: Timestamp) -> CalendarExpand {
    ICalendar::parse(format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n\
         BEGIN:VEVENT\r\nUID:a\r\nDTSTART{dtstart}\r\nRRULE:{rrule}\r\n{extra}END:VEVENT\r\n\
         END:VCALENDAR\r\n"
    ))
    .expect("parses")
    .expand_dates_between(Tz::UTC, Timestamp::MIN, end, 100)
}

fn errors(expand: &CalendarExpand) -> Vec<String> {
    expand.errors.iter().map(ToString::to_string).collect()
}

const TRUNCATED: &str = "component 1: RRULE search abandoned: too many periods without an instance";

#[test]
fn abandoned_rule_is_reported() {
    for rrule in [FEBRUARY_30, SECOND_OF_ONE] {
        let found = expand(":20260101T090000Z", rrule, "", Timestamp::MAX);
        assert!(found.events.is_empty(), "{rrule}: {:?}", found.events);
        assert_eq!(errors(&found), [TRUNCATED], "{rrule}");
    }
}

#[test]
fn other_instances_are_kept() {
    let found = expand(
        ":20260101T090000Z",
        FEBRUARY_30,
        "RDATE:20260301T090000Z,29000301T090000Z\r\n",
        Timestamp::MAX,
    );
    let starts = found
        .events
        .iter()
        .map(|event| event.start.datetime().to_string())
        .collect::<Vec<_>>();
    assert_eq!(starts, ["2026-03-01T09:00:00", "2900-03-01T09:00:00"]);
    assert_eq!(errors(&found), [TRUNCATED]);
}

/// The iterator only compares UNTIL with instances, so it searches past it.
#[test]
fn rule_searched_past_its_until_is_complete() {
    for (dtstart, until) in [
        (":20260101T090000Z", "20300101T000000Z"),
        (":20260101T090000", "20300101T000000"),
        (";TZID=America/Chicago:20260101T090000", "20300101T000000Z"),
    ] {
        let rrule = format!("{SECOND_OF_ONE};UNTIL={until}");
        let found = expand(dtstart, &rrule, "", Timestamp::MAX);
        assert_eq!(errors(&found), [""; 0], "{dtstart} {until}");
    }

    let rrule = format!("{SECOND_OF_ONE};UNTIL=20600101T000000Z");
    let found = expand(":20260101T090000Z", &rrule, "", Timestamp::MAX);
    assert_eq!(errors(&found), [TRUNCATED]);
}

#[test]
fn rule_searched_past_the_range_is_complete() {
    let dtstart = ":20260101T090000Z";
    let found = expand(dtstart, SECOND_OF_ONE, "", ts("2027-01-01T00:00:00Z"));
    assert_eq!(errors(&found), [""; 0]);

    let found = expand(dtstart, SECOND_OF_ONE, "", ts("2050-01-01T00:00:00Z"));
    assert_eq!(errors(&found), [TRUNCATED]);
}

/// Neither a finished rule nor the caller's own limit is an error.
#[test]
fn ordinary_ends_are_not_reported() {
    let dtstart = ":20260101T090000Z";
    for (rrule, count) in [
        ("FREQ=DAILY;COUNT=3", 3),
        ("FREQ=DAILY;UNTIL=20260104T000000Z", 3),
        ("FREQ=DAILY", 100),
        // Reaches the last supported year.
        ("FREQ=YEARLY;INTERVAL=1000", 8),
    ] {
        let found = expand(dtstart, rrule, "", Timestamp::MAX);
        assert_eq!(errors(&found), [""; 0], "{rrule}");
        assert_eq!(found.events.len(), count, "{rrule}");
    }
}

#[cfg(feature = "js")]
#[test]
fn abandoned_jscalendar_rule_is_reported() {
    use calcard_next::{
        error::{CalendarErrorType, ExpandError},
        jscalendar::JSCalendar,
    };

    let calendar = JSCalendar::<String, String>::parse(
        r#"{"@type": "Group", "version": "2.0", "entries": [{
            "@type": "Event", "uid": "a",
            "start": "2026-01-01T09:00:00", "timeZone": "America/Chicago",
            "recurrenceRule": {"@type": "RecurrenceRule", "frequency": "hourly",
                "byMinute": [0], "bySetPosition": [2]},
            "recurrenceOverrides": {"2026-03-01T09:00:00": {"title": "extra"}}
        }]}"#,
    )
    .expect("parses");

    let found = calendar.expand_between(Tz::UTC, Timestamp::MIN, Timestamp::MAX, 100);
    assert_eq!(found.instances.len(), 1);
    assert_eq!(found.errors.len(), 1, "{:?}", found.errors);
    assert_eq!(found.errors[0].entry, Some(0));
    assert_eq!(
        found.errors[0].error,
        ExpandError::Calendar(CalendarErrorType::RRuleSearchAbandoned)
    );

    let found = calendar.expand_between(Tz::UTC, Timestamp::MIN, ts("2027-01-01T00:00:00Z"), 100);
    assert_eq!(found.instances.len(), 1);
    assert!(found.errors.is_empty(), "{:?}", found.errors);
}
