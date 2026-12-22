/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use iana::{iana_enum, persisted};
#[cfg(feature = "js")]
use jiff::fmt::temporal::Pieces;
use jiff::{
    Timestamp, civil,
    tz::{Offset, TimeZone},
};

pub(crate) mod charset;
#[cfg(feature = "js")]
pub(crate) mod hashed;
pub mod iana;
#[cfg(feature = "js")]
pub(crate) mod jcal;
#[cfg(feature = "js")]
pub(crate) mod jsdiag;
#[cfg(feature = "js")]
pub(crate) mod jsprop;
#[cfg(feature = "js")]
pub(crate) mod jstype;
pub mod parser;
pub mod timezone;
pub mod tokenizer;
pub mod types;
pub mod writer;
pub mod zones;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum IanaType<I, O> {
    Iana(I),
    Other(O),
}

pub trait IanaString {
    fn as_str(&self) -> &'static str;
}

pub trait IanaParse: Sized {
    fn parse(value: &[u8]) -> Option<Self>;
}

persisted! {
    #[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct PartialDateTime {
        pub year: Option<u16>,
        pub month: Option<u8>,
        pub day: Option<u8>,
        pub hour: Option<u8>,
        pub minute: Option<u8>,
        pub second: Option<u8>,
        pub tz_hour: Option<u8>,
        pub tz_minute: Option<u8>,
        pub tz_minus: bool,
    }
}

iana_enum! {
    #[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum CalendarScale, archived as ArchivedCalendarScale {
        #[default]
        Gregorian => "GREGORIAN",
        Chinese => "CHINESE",
        IslamicCivil => "ISLAMIC-CIVIL",
        Hebrew => "HEBREW",
        Ethiopic => "ETHIOPIC",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Encoding {
    QuotedPrintable,
    Base64,
}

persisted! {
    #[derive(Debug, Default, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct Data {
        pub content_type: Option<String>,
        pub data: Vec<u8>,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateTimeResult {
    pub date_time: civil::DateTime,
    pub offset: Option<Offset>,
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum LinkRelation, archived as ArchivedLinkRelation {
        About => "about",
        Acl => "acl",
        Alternate => "alternate",
        Amphtml => "amphtml",
        ApiCatalog => "api-catalog",
        Appendix => "appendix",
        AppleTouchIcon => "apple-touch-icon",
        AppleTouchStartupImage => "apple-touch-startup-image",
        Archives => "archives",
        Author => "author",
        BlockedBy => "blocked-by",
        Bookmark => "bookmark",
        C2paManifest => "c2pa-manifest",
        Canonical => "canonical",
        Chapter => "chapter",
        CiteAs => "cite-as",
        Collection => "collection",
        CompressionDictionary => "compression-dictionary",
        Contents => "contents",
        Convertedfrom => "convertedfrom",
        Copyright => "copyright",
        CreateForm => "create-form",
        Current => "current",
        Deprecation => "deprecation",
        Describedby => "describedby",
        Describes => "describes",
        Disclosure => "disclosure",
        DnsPrefetch => "dns-prefetch",
        Duplicate => "duplicate",
        Edit => "edit",
        EditForm => "edit-form",
        EditMedia => "edit-media",
        Enclosure => "enclosure",
        External => "external",
        First => "first",
        Geofeed => "geofeed",
        Glossary => "glossary",
        Help => "help",
        Hosts => "hosts",
        Hub => "hub",
        IceServer => "ice-server",
        Icon => "icon",
        Index => "index",
        Intervalafter => "intervalafter",
        Intervalbefore => "intervalbefore",
        Intervalcontains => "intervalcontains",
        Intervaldisjoint => "intervaldisjoint",
        Intervalduring => "intervalduring",
        Intervalequals => "intervalequals",
        Intervalfinishedby => "intervalfinishedby",
        Intervalfinishes => "intervalfinishes",
        Intervalin => "intervalin",
        Intervalmeets => "intervalmeets",
        Intervalmetby => "intervalmetby",
        Intervaloverlappedby => "intervaloverlappedby",
        Intervaloverlaps => "intervaloverlaps",
        Intervalstartedby => "intervalstartedby",
        Intervalstarts => "intervalstarts",
        Item => "item",
        Last => "last",
        LatestVersion => "latest-version",
        License => "license",
        Linkset => "linkset",
        Lrdd => "lrdd",
        Manifest => "manifest",
        MaskIcon => "mask-icon",
        Me => "me",
        MediaFeed => "media-feed",
        Memento => "memento",
        Micropub => "micropub",
        Modulepreload => "modulepreload",
        Monitor => "monitor",
        MonitorGroup => "monitor-group",
        Next => "next",
        NextArchive => "next-archive",
        Nofollow => "nofollow",
        Noopener => "noopener",
        Noreferrer => "noreferrer",
        Opener => "opener",
        Openid2LocalId => "openid2.local_id",
        Openid2Provider => "openid2.provider",
        Original => "original",
        P3pv1 => "p3pv1",
        Payment => "payment",
        Pingback => "pingback",
        Preconnect => "preconnect",
        PredecessorVersion => "predecessor-version",
        Prefetch => "prefetch",
        Preload => "preload",
        Prerender => "prerender",
        Prev => "prev",
        Preview => "preview",
        Previous => "previous",
        PrevArchive => "prev-archive",
        PrivacyPolicy => "privacy-policy",
        Profile => "profile",
        Publication => "publication",
        RdapActive => "rdap-active",
        RdapBottom => "rdap-bottom",
        RdapDown => "rdap-down",
        RdapTop => "rdap-top",
        RdapUp => "rdap-up",
        Related => "related",
        Restconf => "restconf",
        Replies => "replies",
        Ruleinput => "ruleinput",
        Search => "search",
        Section => "section",
        Self_ => "self",
        Service => "service",
        ServiceDesc => "service-desc",
        ServiceDoc => "service-doc",
        ServiceMeta => "service-meta",
        SipTrunkingCapability => "sip-trunking-capability",
        Sponsored => "sponsored",
        Start => "start",
        Status => "status",
        Stylesheet => "stylesheet",
        Subsection => "subsection",
        SuccessorVersion => "successor-version",
        Sunset => "sunset",
        Tag => "tag",
        TermsOfService => "terms-of-service",
        Timegate => "timegate",
        Timemap => "timemap",
        Type => "type",
        Ugc => "ugc",
        Up => "up",
        VersionHistory => "version-history",
        Via => "via",
        Webmention => "webmention",
        WorkingCopy => "working-copy",
        WorkingCopyOf => "working-copy-of",
    }
}

#[cfg(feature = "js")]
pub(crate) enum IdReference<T> {
    Value(T),
    Reference(String),
    Error,
}

#[cfg(feature = "js")]
impl<T: std::str::FromStr> IdReference<T> {
    pub fn parse(s: &str) -> Self {
        if let Some(reference) = s.strip_prefix('#') {
            IdReference::Reference(reference.to_string())
        } else {
            T::from_str(s)
                .map(IdReference::Value)
                .unwrap_or(IdReference::Error)
        }
    }
}

/// Builds a civil date-time from unsigned calendar fields, rejecting values
/// that are out of range.
pub(crate) fn civil_date_time(
    year: u16,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
) -> Option<civil::DateTime> {
    civil::DateTime::new(
        i16::try_from(year).ok()?,
        i8::try_from(month).ok()?,
        i8::try_from(day).ok()?,
        i8::try_from(hour).ok()?,
        i8::try_from(minute).ok()?,
        i8::try_from(second).ok()?,
        0,
    )
    .ok()
}

/// Splits a Unix timestamp into its UTC calendar fields, clamping it to the
/// range supported by `jiff`.
pub(crate) fn utc_date_time(timestamp: i64) -> civil::DateTime {
    let timestamp = Timestamp::from_second(timestamp).unwrap_or(if timestamp < 0 {
        Timestamp::MIN
    } else {
        Timestamp::MAX
    });
    TimeZone::UTC.to_datetime(timestamp)
}

/// Formats a Unix timestamp as an RFC 3339 UTC date-time, such as
/// `2020-01-15T13:00:00Z`.
#[cfg(feature = "js")]
pub(crate) fn utc_rfc3339(timestamp: i64) -> String {
    let mut text = String::with_capacity(20);
    // Writing to a `String` has no error case.
    let _ = write_rfc3339(&mut text, timestamp, true);
    text
}

/// Writes a Unix timestamp as an RFC 3339 date-time: in UTC with a `Z` if
/// `is_utc`, such as `2020-01-15T13:00:00Z`, or else the wall-clock time the
/// timestamp holds, without an offset, such as `2020-01-15T13:00:00`.
///
/// This is the one place the format is written. The digits are written
/// directly: the formatting machinery costs several times as much for six
/// padded numbers, and a date-time is written for every key and value that
/// is one.
#[cfg(feature = "js")]
pub(crate) fn write_rfc3339(
    out: &mut (impl std::fmt::Write + ?Sized),
    timestamp: i64,
    is_utc: bool,
) -> std::fmt::Result {
    let dt = utc_date_time(timestamp);
    let Ok(year) = u16::try_from(dt.year()) else {
        // A year before 1 BCE, which has a sign and no fixed width.
        return write!(
            out,
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{}",
            dt.year(),
            dt.month(),
            dt.day(),
            dt.hour(),
            dt.minute(),
            dt.second(),
            if is_utc { "Z" } else { "" }
        );
    };

    const DIGITS: &[u8; 10] = b"0123456789";
    let digit = |number: u16| DIGITS[usize::from(number % 10)];
    let two = |number: i8| {
        let number = number.unsigned_abs();
        [
            DIGITS[usize::from(number / 10 % 10)],
            DIGITS[usize::from(number % 10)],
        ]
    };
    let [m1, m2] = two(dt.month());
    let [d1, d2] = two(dt.day());
    let [h1, h2] = two(dt.hour());
    let [n1, n2] = two(dt.minute());
    let [s1, s2] = two(dt.second());
    let text = [
        digit(year / 1000),
        digit(year / 100),
        digit(year / 10),
        digit(year),
        b'-',
        m1,
        m2,
        b'-',
        d1,
        d2,
        b'T',
        h1,
        h2,
        b':',
        n1,
        n2,
        b':',
        s1,
        s2,
        b'Z',
    ];
    let text = if is_utc { &text[..] } else { &text[..19] };
    // The bytes are ASCII digits and punctuation.
    out.write_str(std::str::from_utf8(text).map_err(|_| std::fmt::Error)?)
}

/// Parses an RFC 3339 (or ISO 8601) date-time, as used by JSCalendar, into
/// a Unix timestamp.
///
/// A value without a time is rejected. When `is_local` is set the value is a
/// `LocalDateTime` and any UTC offset is ignored, so the wall-clock time is
/// returned as if it were UTC; otherwise the offset, if any, is applied.
#[cfg(feature = "js")]
pub(crate) fn parse_rfc3339(value: &str, is_local: bool) -> Option<i64> {
    let pieces = Pieces::parse(value).ok()?;
    let date_time = pieces.date().to_datetime(pieces.time()?);
    let wall_clock = TimeZone::UTC.to_timestamp(date_time).ok()?.as_second();

    Some(match pieces.to_numeric_offset() {
        Some(offset) if !is_local => wall_clock - i64::from(offset.seconds()),
        _ => wall_clock,
    })
}

/// Returns the number of seconds between the Unix epoch and the given
/// calendar fields read as UTC, without validating them: out-of-range values
/// such as February 30 or hour 25 roll over into the following units.
///
/// Ported from mail-parser 0.11 (`DateTime::to_timestamp_local`), which in
/// turn ported it from upb.
pub(crate) fn unchecked_timestamp(
    year: u16,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
) -> i64 {
    let month = u32::from(month);
    let year_base = 4800; // Before the minimum year, a multiple of 400.
    let m_adj = month.wrapping_sub(3); // March-based month.
    let carry = i64::from(m_adj > month);
    let adjust = if carry > 0 { 12 } else { 0 };
    let y_adj = i64::from(year) + year_base - carry;
    let month_days = (m_adj.wrapping_add(adjust).wrapping_mul(62719) + 769) / 2048;
    let leap_days = y_adj / 4 - y_adj / 100 + y_adj / 400;
    (y_adj * 365 + leap_days + i64::from(month_days) + (i64::from(day) - 1) - 2472632) * 86400
        + i64::from(hour) * 3600
        + i64::from(minute) * 60
        + i64::from(second)
}

#[cfg(all(test, feature = "js"))]
mod tests {
    use super::{utc_date_time, utc_rfc3339, write_rfc3339};

    /// The digits written directly are those of the format string.
    #[test]
    fn rfc3339_is_the_padded_fields() {
        let mut timestamps = vec![
            0,
            -1,
            1,
            59,
            86_399,
            951_782_400,
            1_700_000_000,
            253_402_300_799,
            -62_135_596_800,
            -62_167_219_200,
            -62_167_219_201,
            -62_198_755_200,
            -377_705_023_201,
            i64::MIN,
            i64::MAX,
        ];
        timestamps.extend((0..4000).map(|step| step * 86_400 * 37 + step * 3_661 - 40_000_000_000));

        for timestamp in timestamps {
            let dt = utc_date_time(timestamp);
            let expected = format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
                dt.year(),
                dt.month(),
                dt.day(),
                dt.hour(),
                dt.minute(),
                dt.second()
            );
            let mut local = String::new();
            write_rfc3339(&mut local, timestamp, false).unwrap();
            assert_eq!(local, expected, "{timestamp}");
            assert_eq!(
                utc_rfc3339(timestamp),
                format!("{expected}Z"),
                "{timestamp}"
            );
        }
    }
}
