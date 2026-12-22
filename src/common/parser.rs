/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use super::{
    Data, Encoding, PartialDateTime,
    tokenizer::{StopChar, Token, TokenMode},
    unchecked_timestamp,
};
use crate::{
    Entry, Parser,
    common::{IanaParse, IanaString, IanaType},
    diagnostic::DiagnosticKind,
    icalendar::Uri,
};
use std::{borrow::Cow, iter::Peekable, slice::Iter, str::FromStr};

/// The `CHARSET` and `ENCODING` parameters of vCard 2.1 and vCalendar 1.0,
/// which say how to decode a value rather than describe it.
#[derive(Default)]
pub(crate) struct LegacyEncoding {
    pub(crate) charset: Option<String>,
    pub(crate) encoding: Option<Encoding>,
}

impl LegacyEncoding {
    /// Decodes the text of `token` in place. Returns the decoded bytes
    /// instead when they are not text: the value is binary.
    pub(crate) fn decode(&self, token: &mut Token<'_>) -> Option<Vec<u8>> {
        let (bytes, default_charset) = match self.encoding? {
            Encoding::Base64 => (encodify::base64::LENIENT.decode(&token.text).ok(), None),
            Encoding::QuotedPrintable => (
                encodify::qp::BODY
                    .decode(&token.text)
                    .ok()
                    .map(Cow::into_owned),
                Some("iso-8859-1"),
            ),
        };
        let bytes = bytes?;
        if let Some(decoded) = self
            .charset
            .as_deref()
            .or(default_charset)
            .and_then(|charset| super::charset::decode(charset.as_bytes(), &bytes))
        {
            token.text = Cow::Owned(decoded.into_bytes());
            None
        } else if std::str::from_utf8(&bytes).is_ok() {
            token.text = Cow::Owned(bytes);
            None
        } else {
            Some(bytes)
        }
    }
}

impl<'x> Parser<'x> {
    pub(crate) fn raw_token(&mut self) -> Option<Cow<'x, str>> {
        let first = self.token_buf.first()?;
        let last = self.token_buf.last()?;
        self.input
            .get(first.start..=last.end)
            .and_then(|v| std::str::from_utf8(v).ok())
            .map(unfold)
    }

    pub(crate) fn buf_parse_many<T: From<Token<'x>>>(&mut self) -> Vec<T> {
        self.token_buf.drain(..).map(T::from).collect()
    }

    pub(crate) fn buf_parse_one<T: From<Token<'x>>>(&mut self) -> Option<T> {
        let result = self.token_buf.pop().map(T::from);
        self.token_buf.clear();
        result
    }

    /// Handles a line that ends after its name, without a value: skipped
    /// with a diagnostic, or the entry a strict parser returns for it.
    pub(crate) fn line_without_value(
        &mut self,
        line_start: usize,
        name: Cow<'x, [u8]>,
    ) -> Option<Entry> {
        if name.is_empty() {
            None
        } else {
            let name = Token::new(name).into_string();
            if self.strict {
                Some(Entry::InvalidLine(name))
            } else {
                self.note(line_start, &name, DiagnosticKind::Skipped);
                None
            }
        }
    }

    /// Reads the next parameter of a line: returns its name, and leaves its
    /// values in `token_buf`. `stop_char` is the character the previous
    /// token stopped at, and is set to the one the parameter stops at.
    /// Returns `None` at the end of the input.
    pub(crate) fn parameter(&mut self, stop_char: &mut StopChar) -> Option<Cow<'x, [u8]>> {
        self.mode = TokenMode::IANA_TOKEN;
        let Some(token) = self.token() else {
            *stop_char = StopChar::Lf;
            return None;
        };

        *stop_char = token.stop_char;
        if !matches!(
            stop_char,
            StopChar::Lf | StopChar::Colon | StopChar::Semicolon
        ) {
            if *stop_char != StopChar::Equal {
                *stop_char = self.seek_param_value_or_eol();
            }
            if *stop_char == StopChar::Equal {
                self.mode = TokenMode::PARAM_VALUE;
                while !matches!(
                    stop_char,
                    StopChar::Lf | StopChar::Colon | StopChar::Semicolon
                ) {
                    match self.token() {
                        Some(token) => {
                            *stop_char = token.stop_char;
                            self.token_buf.push(token);
                        }
                        None => {
                            *stop_char = StopChar::Lf;
                            break;
                        }
                    }
                }
            }
        }

        Some(token.text)
    }

    /// Takes the parameter `name`, whose values are in `token_buf`, if it is
    /// `CHARSET`, `ENCODING` or a bare `BASE64`. Returns whether it was.
    pub(crate) fn legacy_parameter(&mut self, name: &[u8], legacy: &mut LegacyEncoding) -> bool {
        if name.eq_ignore_ascii_case(b"charset") {
            for token in self.token_buf.drain(..) {
                legacy.charset = Some(token.into_string());
            }
            true
        } else if name.eq_ignore_ascii_case(b"encoding") {
            for token in self.token_buf.drain(..) {
                legacy.encoding = Encoding::parse(token.text.as_ref());
            }
            true
        } else if legacy.encoding.is_none() && name.eq_ignore_ascii_case(b"base64") {
            legacy.encoding = Some(Encoding::Base64);
            true
        } else {
            false
        }
    }
}

/// Parses `token` as `T`, or returns its text.
fn parse_token<T: FromStr>(token: Token<'_>) -> std::result::Result<T, String> {
    match std::str::from_utf8(token.text.as_ref())
        .ok()
        .and_then(|text| text.parse::<T>().ok())
    {
        Some(value) => Ok(value),
        None => Err(token.into_string()),
    }
}

impl Token<'_> {
    pub(crate) fn into_uri_bytes(self) -> std::result::Result<Data, String> {
        match Data::try_parse(self.text.as_ref()) {
            Some(data) => Ok(data),
            None => Err(self.into_string()),
        }
    }

    pub(crate) fn into_timestamp(
        self,
        require_time: bool,
    ) -> std::result::Result<PartialDateTime, String> {
        let mut dt = PartialDateTime::default();
        if dt.parse_timestamp(&mut self.text.iter().peekable(), require_time) {
            Ok(dt)
        } else {
            Err(self.into_string())
        }
    }

    pub(crate) fn into_offset(self) -> std::result::Result<PartialDateTime, String> {
        let mut dt = PartialDateTime::default();
        dt.parse_zone(&mut self.text.iter().peekable());
        if !dt.is_null() {
            Ok(dt)
        } else {
            Err(self.into_string())
        }
    }

    pub(crate) fn into_float(self) -> std::result::Result<f64, String> {
        parse_token(self)
    }

    pub(crate) fn into_integer(self) -> std::result::Result<i64, String> {
        parse_token(self)
    }

    pub(crate) fn into_boolean(self) -> bool {
        self.text.as_ref().eq_ignore_ascii_case(b"true")
    }
}

impl Data {
    pub fn try_parse(text: &[u8]) -> Option<Self> {
        if text
            .as_ref()
            .get(0..5)
            .unwrap_or_default()
            .eq_ignore_ascii_case(b"data:")
        {
            let mut bin = Data::default();
            let text = text.as_ref().get(5..).unwrap_or_default();
            let mut offset_start = 0;
            let mut is_base64 = false;

            for (idx, ch) in text.iter().enumerate() {
                match ch {
                    b';' => {
                        if idx > offset_start && bin.content_type.is_none() {
                            bin.content_type = Some(
                                std::str::from_utf8(&text[offset_start..idx])
                                    .unwrap_or_default()
                                    .to_string(),
                            );
                        }
                        offset_start = idx + 1;
                    }
                    b',' => {
                        if idx != offset_start {
                            const B64_LEN: usize = "base64".len();

                            let text = text.get(offset_start..idx).unwrap_or_default();
                            if text.len() == B64_LEN && text.eq_ignore_ascii_case(b"base64")
                                || text.len() == B64_LEN + 1
                                    && text[..B64_LEN].eq_ignore_ascii_case(b"base64")
                            {
                                is_base64 = true;
                            } else if bin.content_type.is_none() {
                                bin.content_type =
                                    Some(std::str::from_utf8(text).unwrap_or_default().to_string());
                            }
                        }

                        offset_start = idx + 1;
                        break;
                    }
                    _ => {}
                }
            }

            let text = text.get(offset_start..).unwrap_or_default();
            if !text.is_empty() {
                if is_base64 {
                    if let Ok(bytes) = encodify::base64::LENIENT.decode(text) {
                        bin.data = bytes;
                        return Some(bin);
                    }
                } else if let Ok(bytes) = encodify::hex::PERCENT.decode(text) {
                    bin.data = bytes.into_owned();
                    return Some(bin);
                }
            }
        }

        None
    }
}

impl PartialDateTime {
    pub fn parse_timestamp(
        &mut self,
        iter: &mut Peekable<Iter<'_, u8>>,
        require_time: bool,
    ) -> bool {
        let mut idx = 0;
        for ch in iter {
            match ch {
                b'0'..=b'9' => {
                    let value = match idx {
                        0..=3 => {
                            if let Some(value) = &mut self.year {
                                *value =
                                    value.saturating_mul(10).saturating_add((ch - b'0') as u16);
                            } else {
                                self.year = Some((ch - b'0') as u16);
                            }
                            idx += 1;
                            continue;
                        }
                        4..=5 => &mut self.month,
                        6..=7 => &mut self.day,
                        9..=10 => &mut self.hour,
                        11..=12 => &mut self.minute,
                        13..=14 => &mut self.second,
                        16..=17 => &mut self.tz_hour,
                        18..=19 => &mut self.tz_minute,
                        _ => return false,
                    };

                    if let Some(value) = value {
                        *value = value.saturating_mul(10).saturating_add(ch - b'0');
                    } else {
                        *value = Some(ch - b'0');
                    }
                }
                b'T' | b't' if idx == 8 => {}
                b'+' if idx == 15 => {}
                b'Z' | b'z' if idx == 15 => {
                    self.tz_hour = Some(0);
                    self.tz_minute = Some(0);
                }
                b'-' if idx == 15 => {
                    self.tz_minus = true;
                }
                b' ' | b'\t' | b'\r' | b'\n' => {
                    continue;
                }
                _ => break,
            }
            idx += 1;
        }

        if self.hour.is_some() {
            self.minute.get_or_insert(0);
            self.second.get_or_insert(0);
        }

        self.has_date() && (!require_time || self.has_time())
    }

    pub(crate) fn parse_zone(&mut self, iter: &mut Peekable<Iter<'_, u8>>) -> bool {
        self.tz_minus = match iter.peek() {
            Some(b'-') => true,
            Some(b'+') => false,
            Some(b'Z') | Some(b'z') => {
                self.tz_hour = Some(0);
                self.tz_minute = Some(0);
                iter.next();
                return true;
            }
            _ => return false,
        };

        iter.next();
        let mut idx = 0;
        for ch in iter {
            match ch {
                b'0'..=b'9' => {
                    idx += 1;
                    let value = match idx {
                        1 | 2 => &mut self.tz_hour,
                        3 | 4 => &mut self.tz_minute,
                        _ => return false,
                    };

                    if let Some(value) = value {
                        *value = value.saturating_mul(10).saturating_add(ch - b'0');
                    } else {
                        *value = Some(ch - b'0');
                    }
                }
                _ => {
                    if !ch.is_ascii_whitespace() {
                        return false;
                    }
                }
            }
        }

        self.tz_hour.is_some()
    }

    pub fn is_null(&self) -> bool {
        self.year.is_none()
            && self.month.is_none()
            && self.day.is_none()
            && self.hour.is_none()
            && self.minute.is_none()
            && self.second.is_none()
            && self.tz_hour.is_none()
            && self.tz_minute.is_none()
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

    pub fn to_rfc3339(&self) -> Option<String> {
        if !self.has_date_and_time() {
            return None;
        }
        let (tz_hour, tz_minute) = (
            self.tz_hour.unwrap_or_default(),
            self.tz_minute.unwrap_or_default(),
        );
        let date_time = format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            self.year?,
            self.month?,
            self.day?,
            self.hour?,
            self.minute?,
            self.second.unwrap_or_default(),
        );

        Some(if tz_hour != 0 || tz_minute != 0 {
            format!(
                "{date_time}{}{tz_hour:02}:{tz_minute:02}",
                if self.tz_minus { '-' } else { '+' }
            )
        } else {
            format!("{date_time}Z")
        })
    }

    /// Returns the Unix timestamp of this date-time, applying its UTC offset.
    ///
    /// Calendar fields are not validated: out-of-range values, which lenient
    /// parsing lets through, roll over into the following units.
    pub fn to_timestamp(&self) -> Option<i64> {
        if !self.has_date_and_time() {
            return None;
        }
        let local = unchecked_timestamp(
            self.year?,
            self.month?,
            self.day?,
            self.hour?,
            self.minute?,
            self.second.unwrap_or_default(),
        );
        let offset = i64::from(self.tz_hour.unwrap_or_default()) * 3600
            + i64::from(self.tz_minute.unwrap_or_default()) * 60;

        Some(if self.tz_minus {
            local + offset
        } else {
            local - offset
        })
    }
}

/// Reads up to `num` digits into `target`, skipping whitespace. With
/// `nullable`, `-` stands for an absent digit pair (a truncated vCard date).
/// Returns whether all `num` digits, or their placeholder, were read.
pub(crate) fn parse_digits<T>(
    iter: &mut Peekable<Iter<'_, u8>>,
    target: &mut Option<T>,
    num: usize,
    nullable: bool,
) -> bool
where
    T: Copy + From<u8> + SaturatingDigits,
{
    let mut idx = 0;
    while let Some(ch) = iter.peek() {
        match ch {
            b'0'..=b'9' => {
                let digit = *ch - b'0';
                idx += 1;
                iter.next();

                if let Some(target) = target {
                    *target = target.push_digit(digit);

                    if idx == num {
                        return true;
                    }
                } else {
                    *target = Some(T::from(digit));
                }
            }
            b'-' if nullable => {
                idx += 1;
                iter.next();
                if idx == num / 2 {
                    return true;
                }
            }
            _ => {
                if !ch.is_ascii_whitespace() {
                    return false;
                } else {
                    iter.next();
                }
            }
        };
    }

    false
}

/// An unsigned integer that decimal digits are appended to, saturating.
pub(crate) trait SaturatingDigits {
    fn push_digit(self, digit: u8) -> Self;
}

impl SaturatingDigits for u8 {
    fn push_digit(self, digit: u8) -> Self {
        self.saturating_mul(10).saturating_add(digit)
    }
}

impl SaturatingDigits for u16 {
    fn push_digit(self, digit: u8) -> Self {
        self.saturating_mul(10).saturating_add(u16::from(digit))
    }
}

pub(crate) fn unfold(text: &str) -> Cow<'_, str> {
    if !text.as_bytes().contains(&b'\n') {
        return Cow::Borrowed(text);
    }

    let mut unfolded = String::with_capacity(text.len());

    for (pos, chunk) in text.split('\n').enumerate() {
        let chunk = if pos == 0 {
            chunk
        } else {
            chunk.strip_prefix([' ', '\t']).unwrap_or(chunk)
        };
        unfolded.push_str(chunk.strip_suffix('\r').unwrap_or(chunk));
    }

    Cow::Owned(unfolded)
}

#[derive(Default)]
pub(crate) struct Timestamp(pub i64);

impl FromStr for Timestamp {
    type Err = ();

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        Self::parse(s.as_bytes()).ok_or(())
    }
}

impl IanaParse for Timestamp {
    fn parse(value: &[u8]) -> Option<Self> {
        let mut dt = PartialDateTime::default();
        dt.parse_timestamp(&mut value.iter().peekable(), true);
        dt.to_timestamp().map(Timestamp)
    }
}

pub(crate) struct Integer(pub i64);

impl IanaParse for Integer {
    fn parse(value: &[u8]) -> Option<Self> {
        let mut num: i64 = 0;
        let mut is_negative = false;

        for (pos, ch) in value.iter().enumerate() {
            match ch {
                b'-' if pos == 0 => {
                    is_negative = true;
                }
                b'+' if pos == 0 => {}
                b'0'..=b'9' => {
                    num = num.saturating_mul(10).saturating_add((*ch - b'0') as i64);
                }
                _ => {
                    if !ch.is_ascii_whitespace() {
                        return None;
                    }
                }
            }
        }

        Some(Integer(if is_negative { -num } else { num }))
    }
}

pub(crate) struct Boolean(pub bool);

impl IanaParse for Boolean {
    fn parse(value: &[u8]) -> Option<Self> {
        if value.eq_ignore_ascii_case(b"true") {
            Some(Boolean(true))
        } else if value.eq_ignore_ascii_case(b"false") {
            Some(Boolean(false))
        } else {
            None
        }
    }
}

impl<I> From<Token<'_>> for IanaType<I, String>
where
    I: IanaParse,
{
    fn from(value: Token<'_>) -> Self {
        I::parse(value.text.as_ref())
            .map(IanaType::Iana)
            .unwrap_or_else(|| IanaType::Other(value.into_string()))
    }
}

impl<I> From<Token<'_>> for IanaType<I, Uri>
where
    I: IanaString
        + IanaParse
        + std::fmt::Debug
        + Clone
        + PartialEq
        + Eq
        + PartialOrd
        + Ord
        + std::hash::Hash,
{
    fn from(value: Token<'_>) -> Self {
        I::parse(value.text.as_ref())
            .map(IanaType::Iana)
            .unwrap_or_else(|| {
                IanaType::Other(
                    value
                        .into_uri_bytes()
                        .map(Uri::Data)
                        .unwrap_or_else(Uri::Location),
                )
            })
    }
}
