/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use super::{
    PartialDateTime, VCard, VCardEntry, VCardParameter, VCardParameterName, VCardType, VCardValue,
    VCardValueType, ValueSeparator, ValueType,
};
use crate::{
    Entry, Parser, Token,
    common::{
        CalendarScale, Data, Encoding, IanaParse, IanaType,
        parser::{Boolean, Integer, LegacyEncoding, Timestamp, parse_digits},
        tokenizer::{StopChar, TokenMode},
    },
    diagnostic::DiagnosticKind,
    vcard::{
        Jscomp, VCardGramGender, VCardKind, VCardLevel, VCardParameterValue, VCardPhonetic,
        VCardProperty, VCardSex,
    },
};
use std::{iter::Peekable, slice::Iter};

struct Params {
    params: Vec<VCardParameter>,
    stop_char: StopChar,
    data_types: Vec<IanaType<VCardValueType, String>>,
    legacy: LegacyEncoding,
    group_name: Option<String>,
}

impl Parser<'_> {
    pub fn vcard(&mut self) -> Entry {
        let mut vcard = VCard::default();
        let mut is_v4 = true;
        let mut is_valid = false;

        'outer: loop {
            // Fetch property name
            self.mode = TokenMode::GROUP_OR_IANA_TOKEN;
            let mut token = match self.token() {
                Some(token) => token,
                None => break,
            };
            self.mode = TokenMode::IANA_TOKEN;
            let line_start = token.start;

            let mut params = Params {
                params: Vec::new(),
                stop_char: token.stop_char,
                data_types: Vec::new(),
                group_name: None,
                legacy: LegacyEncoding::default(),
            };

            // Parse group name
            if matches!(token.stop_char, StopChar::Dot) {
                params.group_name = token.into_string().into();
                token = match self.token() {
                    Some(token) => token,
                    None => break,
                };
                params.stop_char = token.stop_char;
            }

            // Parse parameters
            let name = token.text;
            match params.stop_char {
                StopChar::Semicolon => {
                    self.vcard_parameters(&mut params);
                }
                StopChar::Colon => {}
                StopChar::Lf => match self.line_without_value(line_start, name) {
                    Some(invalid) => return invalid,
                    None => continue,
                },
                _ => {}
            }

            // Invalid stop char, try seeking colon
            if !matches!(params.stop_char, StopChar::Colon | StopChar::Lf) {
                params.stop_char = self.seek_value_or_eol();
            }

            // Parse property
            let name = match VCardProperty::parse(name.as_ref()) {
                Some(name) => name,
                None => {
                    if !name.is_empty() {
                        VCardProperty::Other(Token::new(name).into_string())
                    } else {
                        // Invalid line, skip
                        if params.stop_char != StopChar::Lf {
                            self.seek_lf();
                        }
                        self.note(line_start, "", DiagnosticKind::Skipped);
                        continue;
                    }
                }
            };
            let mut entry = VCardEntry {
                group: params.group_name,
                name,
                params: params.params,
                values: Vec::new(),
            };

            // Parse value
            if params.stop_char != StopChar::Lf {
                let (default_type, multi_value) = entry.name.default_types();

                let is_structured = match multi_value {
                    ValueSeparator::None => {
                        self.mode = TokenMode::SINGLE_VALUE;
                        false
                    }
                    ValueSeparator::Comma => {
                        self.mode = TokenMode::COMMA_VALUES;
                        false
                    }
                    ValueSeparator::Semicolon => {
                        self.mode = TokenMode::SEMICOLON_VALUES;
                        false
                    }
                    ValueSeparator::SemicolonAndComma => {
                        self.mode = TokenMode::SEMICOLON_AND_COMMA_VALUES;
                        true
                    }
                    ValueSeparator::Skip => {
                        is_valid = entry.name == VCardProperty::End;
                        self.mode = TokenMode::SINGLE_VALUE;
                        self.token();
                        break 'outer;
                    }
                };
                match params.legacy.encoding {
                    Some(Encoding::Base64) => {
                        if multi_value != ValueSeparator::None {
                            self.mode = TokenMode::SINGLE_VALUE;
                        }
                        self.mode.unfold_b64 = true;
                    }
                    Some(Encoding::QuotedPrintable) => {
                        self.mode.unfold_qp = true;
                    }
                    _ => {}
                }

                let mut data_types = params.data_types.iter();
                let mut token_idx = 0;
                let mut last_is_comma = false;

                while let Some(mut token) = self.token() {
                    let (is_eol, is_comma) = match token.stop_char {
                        StopChar::Lf => (true, false),
                        StopChar::Comma => (false, true),
                        _ => (false, false),
                    };

                    // Decode old vCard
                    if let Some(bytes) = params.legacy.decode(&mut token) {
                        entry.values.push(VCardValue::Binary(Data {
                            data: bytes,
                            content_type: None,
                        }));
                        if is_eol {
                            break;
                        } else {
                            continue;
                        }
                    }

                    let default_type = match &default_type {
                        ValueType::Vcard(default_type) => default_type,
                        ValueType::Kind if token_idx == 0 => {
                            if let Some(value) = VCardKind::parse(token.text.as_ref()) {
                                entry.values.push(VCardValue::Kind(value));
                                if is_eol {
                                    break;
                                } else {
                                    continue;
                                }
                            }
                            &VCardValueType::Text
                        }
                        ValueType::Sex if token_idx == 0 => {
                            if let Some(value) = VCardSex::parse(token.text.as_ref()) {
                                entry.values.push(VCardValue::Sex(value));
                                if is_eol {
                                    break;
                                } else {
                                    continue;
                                }
                            }
                            &VCardValueType::Text
                        }
                        ValueType::GramGender if token_idx == 0 => {
                            if let Some(value) = VCardGramGender::parse(token.text.as_ref()) {
                                entry.values.push(VCardValue::GramGender(value));
                                if is_eol {
                                    break;
                                } else {
                                    continue;
                                }
                            }
                            &VCardValueType::Text
                        }
                        _ => &VCardValueType::Text,
                    };

                    let value = match data_types.next().unwrap_or(&IanaType::Iana(*default_type)) {
                        IanaType::Iana(value) => match value {
                            VCardValueType::Date if is_v4 => token
                                .into_vcard_date()
                                .map(VCardValue::PartialDateTime)
                                .unwrap_or_else(VCardValue::Text),
                            VCardValueType::DateAndOrTime if is_v4 => token
                                .into_vcard_date_and_or_datetime()
                                .map(VCardValue::PartialDateTime)
                                .unwrap_or_else(VCardValue::Text),
                            VCardValueType::DateTime if is_v4 => token
                                .into_vcard_date_time()
                                .map(VCardValue::PartialDateTime)
                                .unwrap_or_else(VCardValue::Text),
                            VCardValueType::Time if is_v4 => token
                                .into_vcard_time()
                                .map(VCardValue::PartialDateTime)
                                .unwrap_or_else(VCardValue::Text),
                            VCardValueType::Timestamp if is_v4 => token
                                .into_timestamp(true)
                                .map(VCardValue::PartialDateTime)
                                .unwrap_or_else(VCardValue::Text),
                            VCardValueType::UtcOffset if is_v4 => token
                                .into_offset()
                                .map(VCardValue::PartialDateTime)
                                .unwrap_or_else(VCardValue::Text),
                            VCardValueType::Boolean => VCardValue::Boolean(token.into_boolean()),
                            VCardValueType::Float => token
                                .into_float()
                                .map(VCardValue::Float)
                                .unwrap_or_else(VCardValue::Text),
                            VCardValueType::Integer => token
                                .into_integer()
                                .map(VCardValue::Integer)
                                .unwrap_or_else(VCardValue::Text),
                            VCardValueType::LanguageTag => VCardValue::Text(token.into_string()),
                            VCardValueType::Text => {
                                if is_v4
                                    && matches!(
                                        (&entry.name, token.text.first()),
                                        (VCardProperty::Version, Some(b'1'..=b'3'))
                                    )
                                {
                                    is_v4 = false;
                                }

                                VCardValue::Text(token.into_string())
                            }
                            VCardValueType::Uri => token
                                .into_uri_bytes()
                                .map(VCardValue::Binary)
                                .unwrap_or_else(VCardValue::Text),
                            // VCard 3.0 and older
                            VCardValueType::Date
                            | VCardValueType::DateAndOrTime
                            | VCardValueType::DateTime
                            | VCardValueType::Time => token
                                .into_vcard_datetime_or_legacy()
                                .map(VCardValue::PartialDateTime)
                                .unwrap_or_else(VCardValue::Text),
                            VCardValueType::Timestamp => token
                                .into_vcard_timestamp_or_legacy()
                                .map(VCardValue::PartialDateTime)
                                .unwrap_or_else(VCardValue::Text),
                            VCardValueType::UtcOffset => token
                                .into_vcard_offset_or_legacy()
                                .map(VCardValue::PartialDateTime)
                                .unwrap_or_else(VCardValue::Text),
                        },
                        IanaType::Other(_) => VCardValue::Text(token.into_string()),
                    };

                    if is_structured {
                        match (last_is_comma, entry.values.last_mut(), value) {
                            (
                                true,
                                Some(VCardValue::Component(structured)),
                                VCardValue::Text(value),
                            ) => {
                                structured.push(value);
                            }
                            (true, Some(last @ VCardValue::Text(_)), VCardValue::Text(value)) => {
                                let mut structured = Vec::with_capacity(2);
                                if let VCardValue::Text(first) = last {
                                    structured.push(std::mem::take(first));
                                }
                                structured.push(value);
                                *last = VCardValue::Component(structured);
                            }
                            (_, _, value) => {
                                entry.values.push(value);
                            }
                        }

                        last_is_comma = is_comma;
                    } else {
                        entry.values.push(value);
                    }

                    if is_eol {
                        break;
                    }

                    token_idx += 1;
                }
            } else {
                entry.values.push(VCardValue::Text(String::new()));
            }

            // Add types
            if !params.data_types.is_empty() {
                entry
                    .params
                    .extend(params.data_types.into_iter().map(|dt| VCardParameter {
                        name: VCardParameterName::Value,
                        value: match dt {
                            IanaType::Iana(v) => VCardParameterValue::ValueType(v),
                            IanaType::Other(v) => VCardParameterValue::Text(v),
                        },
                    }));
            }

            if !is_v4 {
                entry.normalize_legacy_media_type();
            }

            vcard.entries.push(entry);
        }

        if is_valid {
            Entry::VCard(vcard)
        } else if !self.strict {
            // Taken to end at the end of the input, or at a nested BEGIN.
            self.note(
                self.last_token_end.min(self.input.len()),
                "VCARD",
                DiagnosticKind::Repaired,
            );
            Entry::VCard(vcard)
        } else {
            Entry::UnterminatedComponent("BEGIN".into())
        }
    }

    fn vcard_parameters(&mut self, params: &mut Params) {
        while params.stop_char == StopChar::Semicolon {
            let Some(param_name) = self.parameter(&mut params.stop_char) else {
                break;
            };

            let param_values = &mut params.params;
            if let Some(param_name) = VCardParameterName::try_parse(param_name.as_ref()) {
                if self.token_buf.is_empty() {
                    param_values.push(VCardParameter::new(param_name, VCardParameterValue::Null));
                    continue;
                }

                match param_name {
                    VCardParameterName::Value => {
                        params
                            .data_types
                            .extend(self.token_buf.drain(..).map(Into::into));
                    }
                    VCardParameterName::Pref | VCardParameterName::Index => {
                        // A number that is not a 32-bit unsigned integer is
                        // kept as text, not turned into another number.
                        if let Some(token) = self.token_buf.pop() {
                            let value = match Integer::parse(token.text.as_ref())
                                .and_then(|value| u32::try_from(value.0).ok())
                            {
                                Some(value) => VCardParameterValue::Integer(value),
                                None => VCardParameterValue::Text(token.into_string()),
                            };
                            param_values.push(VCardParameter {
                                name: param_name,
                                value,
                            });
                        }
                        self.token_buf.clear();
                    }
                    VCardParameterName::Calscale => {
                        if let Some(value) = self.buf_parse_one::<IanaType<CalendarScale, String>>()
                        {
                            param_values.push(VCardParameter::new(param_name, value));
                        }
                    }
                    VCardParameterName::Phonetic => {
                        if let Some(value) = self.buf_parse_one::<IanaType<VCardPhonetic, String>>()
                        {
                            param_values.push(VCardParameter::new(param_name, value));
                        }
                    }
                    VCardParameterName::Level => {
                        if let Some(value) = self.buf_parse_one::<IanaType<VCardLevel, String>>() {
                            param_values.push(VCardParameter::new(param_name, value));
                        }
                    }
                    VCardParameterName::Created => {
                        if let Some(value) = self.buf_parse_one::<IanaType<Timestamp, String>>() {
                            param_values.push(VCardParameter::new(param_name, value));
                        }
                    }
                    VCardParameterName::Derived => {
                        if let Some(value) = self.buf_parse_one::<IanaType<Boolean, String>>() {
                            param_values.push(VCardParameter::new(param_name, value));
                        }
                    }
                    VCardParameterName::Type => {
                        let mut types: Vec<IanaType<VCardType, String>> = self.buf_parse_many();

                        // RFC6350 has many mistakes, this is a workaround for the "TYPE" values
                        // which in the examples sometimes appears between quotes.
                        match types.first() {
                            Some(IanaType::Other(text))
                                if types.len() == 1 && text.contains(",") =>
                            {
                                let mut types_ = Vec::with_capacity(2);
                                for text in text.split(',') {
                                    if let Some(typ) = VCardType::parse(text.as_bytes()) {
                                        types_.push(IanaType::Iana(typ));
                                    }
                                }
                                types = types_;
                            }
                            _ => {}
                        }

                        param_values.extend(types.into_iter().map(VCardParameter::typ));
                    }
                    VCardParameterName::Jscomps => {
                        if let Some(text) = self.raw_token() {
                            param_values.push(VCardParameter::jscomps(parse_jscomps(&text)));
                        }
                        self.token_buf.clear();
                    }
                    _ => {
                        param_values.extend(self.token_buf.drain(..).map(|token| {
                            VCardParameter::new(
                                param_name.clone(),
                                VCardParameterValue::Text(token.into_string()),
                            )
                        }));
                    }
                }
            } else if !param_name.is_empty() {
                match VCardType::parse(param_name.as_ref()) {
                    Some(typ) if self.token_buf.is_empty() => {
                        param_values.push(VCardParameter::typ(VCardParameterValue::Type(typ)));
                    }
                    _ if self.legacy_parameter(&param_name, &mut params.legacy) => {}
                    _ => {
                        let name = VCardParameterName::Other(Token::new(param_name).into_string());
                        if self.token_buf.is_empty() {
                            param_values.push(VCardParameter::new(name, VCardParameterValue::Null));
                        } else {
                            param_values.extend(self.token_buf.drain(..).map(|token| {
                                VCardParameter::new(
                                    name.clone(),
                                    VCardParameterValue::Text(token.into_string()),
                                )
                            }));
                        }
                    }
                }
            }
        }
    }
}

/// Parses the text of `token` with `parse` into a date-time, which must
/// then have a part set, or returns its text.
fn partial_date_time(
    token: Token<'_>,
    parse: impl FnOnce(&mut PartialDateTime, &mut Peekable<Iter<'_, u8>>),
) -> std::result::Result<PartialDateTime, String> {
    let mut dt = PartialDateTime::default();
    parse(&mut dt, &mut token.text.iter().peekable());
    if !dt.is_null() {
        Ok(dt)
    } else {
        Err(token.into_string())
    }
}

impl Token<'_> {
    pub(crate) fn into_vcard_date(self) -> std::result::Result<PartialDateTime, String> {
        partial_date_time(self, PartialDateTime::parse_vcard_date)
    }

    pub(crate) fn into_vcard_date_and_or_datetime(
        self,
    ) -> std::result::Result<PartialDateTime, String> {
        partial_date_time(self, PartialDateTime::parse_vcard_date_and_or_time)
    }

    pub(crate) fn into_vcard_date_time(self) -> std::result::Result<PartialDateTime, String> {
        partial_date_time(self, PartialDateTime::parse_vcard_date_time)
    }

    pub(crate) fn into_vcard_time(self) -> std::result::Result<PartialDateTime, String> {
        partial_date_time(self, |dt, iter| dt.parse_vcard_time(iter, false))
    }

    pub(crate) fn into_vcard_timestamp_or_legacy(
        self,
    ) -> std::result::Result<PartialDateTime, String> {
        let mut dt = PartialDateTime::default();
        if dt.parse_timestamp(&mut self.text.iter().peekable(), false) {
            Ok(dt)
        } else {
            let mut dt = PartialDateTime::default();
            if dt.parse_vcard_date_legacy(&mut self.text.iter().peekable()) {
                Ok(dt)
            } else {
                Err(self.into_string())
            }
        }
    }

    pub(crate) fn into_vcard_datetime_or_legacy(
        self,
    ) -> std::result::Result<PartialDateTime, String> {
        let mut dt = PartialDateTime::default();
        if dt.parse_vcard_date_legacy(&mut self.text.iter().peekable()) {
            Ok(dt)
        } else {
            self.into_vcard_date_and_or_datetime()
        }
    }

    pub(crate) fn into_vcard_offset_or_legacy(
        self,
    ) -> std::result::Result<PartialDateTime, String> {
        let mut dt = PartialDateTime::default();
        if dt.parse_vcard_zone_legacy(&mut self.text.iter().peekable()) {
            Ok(dt)
        } else {
            self.into_offset()
        }
    }
}

impl PartialDateTime {
    pub fn parse_vcard_date_legacy(&mut self, iter: &mut Peekable<Iter<'_, u8>>) -> bool {
        let mut idx = 0;

        for ch in iter {
            match ch {
                b'0'..=b'9' => {
                    let value = match idx {
                        0 => {
                            if let Some(value) = &mut self.year {
                                *value =
                                    value.saturating_mul(10).saturating_add((ch - b'0') as u16);
                            } else {
                                self.year = Some((ch - b'0') as u16);
                            }
                            continue;
                        }
                        1 => &mut self.month,
                        2 => &mut self.day,
                        3 => &mut self.hour,
                        4 => &mut self.minute,
                        5 => &mut self.second,
                        6 => &mut self.tz_hour,
                        7 => &mut self.tz_minute,
                        _ => return false,
                    };

                    if let Some(value) = value {
                        *value = value.saturating_mul(10).saturating_add(ch - b'0');
                    } else {
                        *value = Some(ch - b'0');
                    }
                }
                b'T' | b't' if idx < 3 => {
                    idx = 3;
                }
                b'+' if idx <= 5 => {
                    idx = 6;
                }
                b'Z' | b'z' if idx == 5 => {
                    self.tz_hour = Some(0);
                    self.tz_minute = Some(0);
                    break;
                }
                b'-' if idx <= 2 => {
                    idx += 1;
                }
                b'-' if idx <= 5 => {
                    self.tz_minus = true;
                    idx = 6;
                }
                b':' if (3..=6).contains(&idx) => {
                    idx += 1;
                }
                b' ' | b'\t' | b'\r' | b'\n' => {
                    continue;
                }
                _ => return false,
            }
        }

        self.has_date() || self.has_zone()
    }

    pub fn parse_vcard_zone_legacy(&mut self, iter: &mut Peekable<Iter<'_, u8>>) -> bool {
        let mut idx = 0;

        for ch in iter {
            match ch {
                b'0'..=b'9' => {
                    let value = match idx {
                        0 => &mut self.tz_hour,
                        1 => &mut self.tz_minute,
                        _ => return false,
                    };

                    if let Some(value) = value {
                        *value = value.saturating_mul(10).saturating_add(ch - b'0');
                    } else {
                        *value = Some(ch - b'0');
                    }
                }
                b'+' if self.tz_hour.is_none() => {}
                b'-' if self.tz_hour.is_none() => {
                    self.tz_minus = true;
                }
                b'Z' | b'z' if self.tz_hour.is_none() => {
                    self.tz_hour = Some(0);
                    self.tz_minute = Some(0);
                    break;
                }
                b':' => {
                    idx += 1;
                }
                b' ' | b'\t' | b'\r' | b'\n' => {
                    continue;
                }
                _ => return false,
            }
        }

        self.tz_hour.is_some() && self.tz_minute.is_some()
    }

    pub fn parse_vcard_date_time(&mut self, iter: &mut Peekable<Iter<'_, u8>>) {
        self.parse_vcard_date_noreduc(iter);
        if matches!(iter.peek(), Some(&&b'T' | &&b't')) {
            iter.next();
            self.parse_vcard_time(iter, true);
        }
    }

    pub fn parse_vcard_date_and_or_time(&mut self, iter: &mut Peekable<Iter<'_, u8>>) {
        self.parse_vcard_date(iter);
        if matches!(iter.peek(), Some(&&b'T' | &&b't')) {
            iter.next();
            self.parse_vcard_time(iter, false);
        }
    }

    pub fn parse_vcard_date(&mut self, iter: &mut Peekable<Iter<'_, u8>>) {
        parse_digits(iter, &mut self.year, 4, true);
        if self.year.is_some() && iter.peek() == Some(&&b'-') {
            iter.next();
            parse_digits(iter, &mut self.month, 2, true);
        } else {
            parse_digits(iter, &mut self.month, 2, true);
            parse_digits(iter, &mut self.day, 2, false);
        }
    }

    pub fn parse_vcard_date_noreduc(&mut self, iter: &mut Peekable<Iter<'_, u8>>) {
        parse_digits(iter, &mut self.year, 4, true);
        parse_digits(iter, &mut self.month, 2, true);
        parse_digits(iter, &mut self.day, 2, false);
    }

    pub fn parse_vcard_time(&mut self, iter: &mut Peekable<Iter<'_, u8>>, mut notrunc: bool) {
        for part in [&mut self.hour, &mut self.minute, &mut self.second] {
            match iter.peek() {
                Some(b'0'..=b'9') => {
                    notrunc = true;
                    parse_digits(iter, part, 2, false);
                }
                Some(b'-') if !notrunc => {
                    iter.next();
                }
                _ => break,
            }
        }
        self.parse_zone(iter);
    }
}

/// Reads the value of a JSCOMPS parameter (RFC 9555, Section 3.3.1). A
/// semicolon that is escaped belongs to its separator. A positional entry
/// without a valid position is left out.
pub(crate) fn parse_jscomps(text: &str) -> Vec<Jscomp> {
    let mut is_escaped = false;
    let items = text.split(|ch| {
        let is_end = ch == ';' && !is_escaped;
        is_escaped = ch == '\\' && !is_escaped;
        is_end
    });

    let mut jscomps = Vec::with_capacity(4);
    for (index, item) in items.enumerate() {
        if let Some(item) = item.strip_prefix("s,") {
            let mut separator = String::with_capacity(item.len());
            let mut is_escaped = false;
            for ch in item.chars() {
                is_escaped = ch == '\\' && !is_escaped;
                if !is_escaped {
                    separator.push(ch);
                }
            }
            jscomps.push(Jscomp::Separator(separator));
        } else if index == 0 {
            jscomps.push(Jscomp::Separator(item.to_string()));
        } else {
            let mut indexes = item.split(',').map(|index| index.parse::<u32>().ok());
            if let Some(position) = indexes.next().flatten() {
                jscomps.push(Jscomp::Entry {
                    position,
                    value: indexes.next().flatten().unwrap_or_default(),
                });
            }
        }
    }
    jscomps
}
