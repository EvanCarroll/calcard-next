/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! A matrix of recurring series and time ranges for expansion tests.

use jiff::{SignedDuration, Timestamp, civil::DateTime, tz::TimeZone};

/// The BYxxx parts tested with each frequency.
const PARTS: &[(&str, &[&str])] = &[
    (
        "YEARLY",
        &[
            "",
            "BYMONTH=2",
            "BYMONTH=1,6;BYMONTHDAY=-1",
            "BYDAY=MO",
            "BYMONTH=3;BYDAY=-1SU",
            "BYDAY=20MO",
            "BYWEEKNO=1",
            "BYWEEKNO=20;BYDAY=MO",
            "BYWEEKNO=53",
            "BYWEEKNO=-1;BYDAY=SU",
            "BYYEARDAY=1,100,-1",
            "BYYEARDAY=366",
            "BYMONTHDAY=29;BYMONTH=2",
            "BYDAY=MO,TU;BYSETPOS=-1",
            "BYMONTH=5;BYHOUR=9,17;BYMINUTE=0,30",
        ],
    ),
    (
        "MONTHLY",
        &[
            "",
            "BYMONTHDAY=31",
            "BYMONTHDAY=-1",
            "BYMONTHDAY=1,15,-2",
            "BYDAY=2TU",
            "BYDAY=-1FR",
            "BYDAY=MO,WE",
            "BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
            "BYDAY=SA;BYMONTHDAY=13",
            "BYMONTH=1,7",
            "BYHOUR=8,20",
        ],
    ),
    (
        "WEEKLY",
        &[
            "",
            "BYDAY=MO,WE,FR",
            "BYDAY=SU",
            "BYDAY=TU,TH;BYMONTH=3,4",
            "BYDAY=MO,FR;BYSETPOS=2",
            "BYHOUR=6,18",
        ],
    ),
    (
        "DAILY",
        &[
            "",
            "BYDAY=MO,TU",
            "BYMONTH=1,2",
            "BYMONTHDAY=1,-1",
            "BYDAY=FR;BYMONTHDAY=13",
            "BYHOUR=9,15;BYMINUTE=0,30",
            "BYHOUR=9,15;BYSETPOS=-1",
        ],
    ),
    (
        "HOURLY",
        &[
            "",
            "BYHOUR=9,10,11",
            "BYDAY=MO",
            "BYMINUTE=0,30",
            "BYMONTHDAY=1",
            "BYHOUR=1,2,3;BYDAY=SU",
            "BYMINUTE=0,20,40;BYSETPOS=2",
        ],
    ),
    (
        "MINUTELY",
        &[
            "",
            "BYDAY=TU",
            "BYHOUR=10",
            "BYMINUTE=3,7",
            "BYHOUR=9;BYMINUTE=0,15;BYDAY=MO",
        ],
    ),
    (
        "SECONDLY",
        &["", "BYSECOND=0,30", "BYMINUTE=5", "BYHOUR=3;BYMINUTE=0"],
    ),
];

/// DTSTART as a local time, and its time zone: `Z` for UTC, empty for a
/// floating time. Among them the end of a month, a leap day, and a time in
/// a daylight saving gap.
const STARTS: &[(&str, &str)] = &[
    ("20190131T093000", "Z"),
    ("20200229T231500", ""),
    ("20210314T023000", "America/Chicago"),
    ("20181231T000000", "Europe/London"),
    ("20200610T100000", "Australia/Lord_Howe"),
    ("20111229T180000", "Pacific/Apia"),
];

/// One series of the matrix.
pub struct Case {
    /// The frequency.
    pub freq: &'static str,
    /// The RRULE value.
    pub rule: String,
    /// The DTSTART content line, without its line break.
    pub dtstart: String,
    /// The instant of DTSTART.
    pub start: Timestamp,
    /// Time ranges to expand: far from the start, and around it.
    pub windows: Vec<(Timestamp, Timestamp)>,
}

impl Case {
    /// The calendar of the series, with the lines `extra` in the event and
    /// the components `overrides` after it.
    pub fn calendar(&self, extra: &str, overrides: &str) -> String {
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n\
             BEGIN:VEVENT\r\nUID:a\r\n{}\r\nDURATION:PT45M\r\nRRULE:{}\r\n{extra}END:VEVENT\r\n\
             {overrides}END:VCALENDAR\r\n",
            self.dtstart, self.rule
        )
    }
}

fn days(days: i64) -> SignedDuration {
    SignedDuration::from_hours(days * 24)
}

/// Every series of the matrix: each frequency with its BYxxx parts, an
/// INTERVAL from 1 to 5, WKST variants where the week matters, with and
/// without UNTIL, from several starts in several time zones.
pub fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for (freq, parts) in PARTS {
        for (part_index, parts) in parts.iter().enumerate() {
            for interval in 1..=5 {
                for (start_index, (local, zone)) in STARTS.iter().enumerate() {
                    // Not the whole product: the starts take turns.
                    if (part_index + interval + start_index) % 2 == 1 && *freq != "WEEKLY" {
                        continue;
                    }
                    let civil: DateTime = local.parse().expect("local start");
                    let time_zone = match *zone {
                        "Z" | "" => TimeZone::UTC,
                        name => TimeZone::get(name).expect("time zone"),
                    };
                    let start = time_zone
                        .to_ambiguous_zoned_datetime(civil)
                        .compatible()
                        .expect("start")
                        .timestamp();
                    let dtstart = match *zone {
                        "Z" => format!("DTSTART:{local}Z"),
                        "" => format!("DTSTART:{local}"),
                        name => format!("DTSTART;TZID={name}:{local}"),
                    };
                    let (far, further, long) = match *freq {
                        "YEARLY" | "MONTHLY" | "WEEKLY" | "DAILY" => {
                            (days(1000), days(3650), days(800))
                        }
                        "HOURLY" => (days(100), days(400), days(2)),
                        "MINUTELY" => (days(2), days(5), SignedDuration::from_hours(3)),
                        _ => (
                            SignedDuration::from_hours(2),
                            SignedDuration::from_hours(5),
                            SignedDuration::from_mins(5),
                        ),
                    };
                    let odd = SignedDuration::from_secs(7 * 60 + 1);
                    let windows = vec![
                        (start + far, start + far + long / 8),
                        (start + further + odd, start + further + odd + long),
                        (start - long / 16, start + long / 16),
                    ];
                    let wkst = match (*freq, interval) {
                        ("WEEKLY", 2 | 3) => ";WKST=SU",
                        ("WEEKLY", 4) => ";WKST=WE",
                        ("YEARLY", 2) if parts.contains("BYWEEKNO") => ";WKST=SU",
                        _ => "",
                    };
                    for until in [false, true] {
                        let mut rule = format!("FREQ={freq};INTERVAL={interval}{wkst}");
                        if !parts.is_empty() {
                            rule.push(';');
                            rule.push_str(parts);
                        }
                        if until {
                            // Inside the second range.
                            let until = (start + further + odd + long / 2)
                                .to_zoned_datetime(TimeZone::UTC)
                                .strftime("%Y%m%dT%H%M%S")
                                .to_string();
                            rule.push_str(&format!(
                                ";UNTIL={until}{}",
                                if zone.is_empty() { "" } else { "Z" }
                            ));
                        }
                        cases.push(Case {
                            freq,
                            rule,
                            dtstart: dtstart.clone(),
                            start,
                            windows: windows.clone(),
                        });
                    }
                }
            }
        }
    }
    cases
}
