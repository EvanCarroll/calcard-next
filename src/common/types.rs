/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use super::*;
use crate::common::{iana::AsNative, timezone::fixed_offset};

#[cfg(feature = "js")]
impl CalendarScale {
    pub fn as_js_str(&self) -> &'static str {
        match self {
            CalendarScale::Gregorian => "gregorian",
            CalendarScale::Chinese => "chinese",
            CalendarScale::IslamicCivil => "islamic-civil",
            CalendarScale::Hebrew => "hebrew",
            CalendarScale::Ethiopic => "ethiopic",
        }
    }
}

impl Encoding {
    pub fn parse(value: &[u8]) -> Option<Self> {
        hashify::fnc_map_ignore_case!(value,
            b"QUOTED-PRINTABLE" => Some(Encoding::QuotedPrintable),
            b"BASE64" => Some(Encoding::Base64),
            b"Q" => Some(Encoding::QuotedPrintable),
            b"B" => Some(Encoding::Base64),
            _ => None,
        )
    }
}

impl PartialDateTime {
    pub fn now() -> Self {
        Self::from_utc_timestamp(jiff::Timestamp::now().as_second())
    }

    pub fn from_utc_timestamp(value: i64) -> Self {
        PartialDateTime {
            tz_hour: Some(0),
            tz_minute: Some(0),
            tz_minus: false,
            ..Self::from_naive_timestamp(value)
        }
    }

    pub fn from_date_timestamp(value: i64) -> Self {
        let dt = utc_date_time(value);

        PartialDateTime {
            year: u16::try_from(dt.year()).ok(),
            month: Some(dt.month() as u8),
            day: Some(dt.day() as u8),
            ..Default::default()
        }
    }

    pub fn from_naive_timestamp(value: i64) -> Self {
        let dt = utc_date_time(value);

        PartialDateTime {
            year: u16::try_from(dt.year()).ok(),
            month: Some(dt.month() as u8),
            day: Some(dt.day() as u8),
            hour: Some(dt.hour() as u8),
            minute: Some(dt.minute() as u8),
            second: Some(dt.second() as u8),
            ..Default::default()
        }
    }

    pub fn to_date_time(&self) -> Option<DateTimeResult> {
        let mut dt = DateTimeResult {
            date_time: civil_date_time(
                self.year?,
                self.month?,
                self.day?,
                self.hour.unwrap_or(0),
                self.minute.unwrap_or(0),
                self.second.unwrap_or(0),
            )?,
            offset: None,
        };
        if let Some(tz_hour) = self.tz_hour {
            let secs = (tz_hour as i32 * 3600) + (self.tz_minute.unwrap_or(0) as i32 * 60);
            dt.offset = fixed_offset(if self.tz_minus { -secs } else { secs })?.into();
        }
        Some(dt)
    }
}

impl AsNative for PartialDateTime {
    type Native = PartialDateTime;

    fn native(&self) -> PartialDateTime {
        self.clone()
    }

    fn native_ref(&self) -> std::borrow::Cow<'_, PartialDateTime> {
        std::borrow::Cow::Borrowed(self)
    }
}

#[cfg(feature = "rkyv")]
impl ArchivedPartialDateTime {
    pub fn to_native(&self) -> PartialDateTime {
        PartialDateTime {
            year: self.year.as_ref().map(|year| year.to_native()),
            month: self.month.as_ref().copied(),
            day: self.day.as_ref().copied(),
            hour: self.hour.as_ref().copied(),
            minute: self.minute.as_ref().copied(),
            second: self.second.as_ref().copied(),
            tz_hour: self.tz_hour.as_ref().copied(),
            tz_minute: self.tz_minute.as_ref().copied(),
            tz_minus: self.tz_minus,
        }
    }

    pub fn to_date_time(&self) -> Option<DateTimeResult> {
        self.to_native().to_date_time()
    }

    pub fn to_date_time_with_tz(
        &self,
        tz: crate::common::timezone::Tz,
    ) -> Option<jiff::ZonedDateTime> {
        self.to_native().to_date_time_with_tz(tz)
    }

    #[inline(always)]
    pub fn has_date(&self) -> bool {
        self.year.is_some() && self.month.is_some() && self.day.is_some()
    }

    #[inline(always)]
    pub fn has_time(&self) -> bool {
        self.hour.is_some() && self.minute.is_some()
    }

    #[inline(always)]
    pub fn has_zone(&self) -> bool {
        self.tz_hour.is_some()
    }

    #[inline(always)]
    pub fn has_date_and_time(&self) -> bool {
        self.has_date() && self.has_time()
    }
}

#[cfg(feature = "rkyv")]
impl AsNative for ArchivedPartialDateTime {
    type Native = PartialDateTime;

    fn native(&self) -> PartialDateTime {
        self.to_native()
    }
}
