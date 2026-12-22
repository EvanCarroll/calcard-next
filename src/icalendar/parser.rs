/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use super::*;
use crate::{
    Entry, Parser, StopChar, Token, TokenMode,
    common::{
        Encoding, PartialDateTime,
        parser::{Boolean, Integer, LegacyEncoding, parse_digits},
    },
    diagnostic::DiagnosticKind,
    icalendar::{ICalendarDay, ICalendarWeekday},
};
use std::{iter::Peekable, slice::Iter};

struct Params {
    params: Vec<ICalendarParameter>,
    stop_char: StopChar,
    data_type: Option<IanaType<ICalendarValueType, String>>,
    legacy: LegacyEncoding,
}

/// The value of a property whose values are IANA tokens: `value` of the
/// token if it is registered, or else its text.
fn iana_value<T: IanaParse>(token: Token<'_>, value: fn(T) -> ICalendarValue) -> ICalendarValue {
    match T::parse(token.text.as_ref()) {
        Some(parsed) => value(parsed),
        None => ICalendarValue::Text(token.into_string()),
    }
}

impl Parser<'_> {
    pub fn icalendar(&mut self, component_type: ICalendarComponentType) -> Entry {
        // The components in the order they begin. A component is put in its
        // place when it ends; until then, `ical` or `ical_stack` holds it.
        let mut ical_components = vec![ICalendarComponent::default()];
        let mut ical_stack: Vec<(usize, ICalendarComponent)> = Vec::new();
        let mut next_component_id: u32 = 1;
        let mut ical_idx = 0;
        let mut ical = ICalendarComponent {
            component_type,
            ..Default::default()
        };
        let mut terminated = false;

        loop {
            // Fetch property name
            self.mode = TokenMode::IANA_TOKEN;
            let token = match self.token() {
                Some(token) => token,
                None => break,
            };
            let line_start = token.start;

            let mut params = Params {
                params: Vec::new(),
                stop_char: token.stop_char,
                data_type: None,
                legacy: LegacyEncoding::default(),
            };

            // Parse parameters
            let name = token.text;
            match params.stop_char {
                StopChar::Semicolon => {
                    self.ical_parameters(&mut params);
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
            let name = match ICalendarProperty::parse(name.as_ref()) {
                Some(ICalendarProperty::Begin) => {
                    if params.stop_char == StopChar::Colon {
                        self.mode = TokenMode::SINGLE_VALUE;
                        if let Some(token) = self.token() {
                            let component_type = ICalendarComponentType::parse(token.text.as_ref())
                                .unwrap_or_else(|| {
                                    ICalendarComponentType::Other(token.into_string())
                                });
                            ical.component_ids.push(next_component_id);
                            let parent = std::mem::replace(
                                &mut ical,
                                ICalendarComponent {
                                    component_type,
                                    ..Default::default()
                                },
                            );
                            ical_stack.push((ical_idx, parent));
                            ical_components.push(ICalendarComponent::default());
                            ical_idx = next_component_id as usize;
                            if let Some(id) = next_component_id.checked_add(1) {
                                next_component_id = id;
                            } else {
                                return Entry::TooManyComponents;
                            }
                            continue;
                        }
                    }

                    // BEGIN without a component name.
                    if !self.strict {
                        self.note(line_start, "BEGIN", DiagnosticKind::Skipped);
                        continue;
                    } else {
                        return Entry::InvalidLine("BEGIN".to_string());
                    }
                }
                Some(ICalendarProperty::End) => {
                    if params.stop_char == StopChar::Colon {
                        self.mode = TokenMode::SINGLE_VALUE;
                        if let Some(token) = self.token() {
                            let component_type = ICalendarComponentType::parse(token.text.as_ref())
                                .unwrap_or_else(|| {
                                    ICalendarComponentType::Other(token.into_string())
                                });
                            if ical.component_type == component_type || !self.strict {
                                if ical.component_type != component_type {
                                    // Taken as the end of the open component.
                                    let end = format!("END:{}", component_type.as_str());
                                    self.note(line_start, &end, DiagnosticKind::Repaired);
                                }
                                if let Some((parent_idx, parent)) = ical_stack.pop() {
                                    let ended = std::mem::replace(&mut ical, parent);
                                    if let Some(place) = ical_components.get_mut(ical_idx) {
                                        *place = ended;
                                    }
                                    ical_idx = parent_idx;
                                    continue;
                                } else {
                                    terminated = true;
                                    break;
                                }
                            } else {
                                return Entry::UnexpectedComponentEnd {
                                    expected: ical.component_type.clone(),
                                    found: component_type,
                                };
                            }
                        }
                    }

                    // END without a component name.
                    if !self.strict {
                        self.note(line_start, "END", DiagnosticKind::Skipped);
                        continue;
                    } else {
                        return Entry::InvalidLine("END".to_string());
                    }
                }
                Some(name) => name,
                None => {
                    if !name.is_empty() {
                        ICalendarProperty::Other(Token::new(name).into_string())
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
            let mut entry = ICalendarEntry {
                name,
                params: params.params,
                values: Vec::new(),
            };

            // Parse value
            if params.stop_char != StopChar::Lf {
                // Obtain default type and separator
                let (default_type, multi_value) = entry.name.default_types();

                // URI and CAL-ADDRESS values are not TEXT: `,` and `;` are
                // literal characters (RFC 5545, Section 3.3.13), so such a
                // value is never split, even on multi-valued properties.
                let multi_value = match &default_type {
                    ValueType::Ical(default_type)
                        if matches!(
                            params
                                .data_type
                                .as_ref()
                                .map_or(Some(default_type), |v| v.iana()),
                            Some(ICalendarValueType::Uri | ICalendarValueType::CalAddress)
                        ) =>
                    {
                        ValueSeparator::None
                    }
                    _ => multi_value,
                };

                match multi_value {
                    ValueSeparator::None => {
                        self.mode = TokenMode::SINGLE_VALUE;
                    }
                    ValueSeparator::Comma => {
                        self.mode = TokenMode::COMMA_VALUES;
                    }
                    ValueSeparator::Semicolon => {
                        self.mode = TokenMode::SEMICOLON_VALUES;
                    }
                }

                // Decode
                match params.legacy.encoding {
                    Some(Encoding::Base64) if multi_value != ValueSeparator::None => {
                        self.mode = TokenMode::SINGLE_VALUE;
                    }
                    Some(Encoding::QuotedPrintable) => {
                        self.mode.unfold_qp = true;
                    }
                    _ => {}
                }

                if matches!(
                    (&params.data_type, &default_type),
                    (Some(IanaType::Iana(ICalendarValueType::Recur)), _)
                        | (None, ValueType::Ical(ICalendarValueType::Recur))
                ) {
                    match self.rrule() {
                        Ok(rrule) => {
                            entry
                                .values
                                .push(ICalendarValue::RecurrenceRule(Box::new(rrule)));
                        }
                        Err(other) => {
                            entry.values.push(ICalendarValue::Text(other));
                        }
                    }
                } else {
                    while let Some(mut token) = self.token() {
                        let eol = token.stop_char == StopChar::Lf;

                        if token.text.is_empty()
                            && (matches!(multi_value, ValueSeparator::None)
                                || matches!(entry.name, ICalendarProperty::Other(_))
                                    && entry.values.is_empty())
                        {
                            if eol {
                                break;
                            } else {
                                continue;
                            }
                        }

                        // Decode binary parts
                        if let Some(bytes) = params.legacy.decode(&mut token) {
                            entry.values.push(ICalendarValue::Binary(bytes));
                            if eol {
                                break;
                            } else {
                                continue;
                            }
                        }

                        match &default_type {
                            ValueType::Ical(default_type) => {
                                let value = match params
                                    .data_type
                                    .as_ref()
                                    .map(|v| v.iana().unwrap_or(&ICalendarValueType::Text))
                                    .unwrap_or(default_type)
                                {
                                    ICalendarValueType::Date => token
                                        .into_ical_date()
                                        .map(|data| ICalendarValue::PartialDateTime(Box::new(data)))
                                        .unwrap_or_else(ICalendarValue::Text),
                                    ICalendarValueType::DateTime => {
                                        match token.into_timestamp(false) {
                                            Ok(timestamp) => {
                                                if !timestamp.has_time() {
                                                    params.data_type = Some(IanaType::Iana(
                                                        ICalendarValueType::Date,
                                                    ));
                                                }
                                                ICalendarValue::PartialDateTime(Box::new(timestamp))
                                            }
                                            Err(other) => ICalendarValue::Text(other),
                                        }
                                    }
                                    ICalendarValueType::Time => token
                                        .into_ical_time()
                                        .map(|data| ICalendarValue::PartialDateTime(Box::new(data)))
                                        .unwrap_or_else(ICalendarValue::Text),
                                    ICalendarValueType::UtcOffset => token
                                        .into_offset()
                                        .map(|data| ICalendarValue::PartialDateTime(Box::new(data)))
                                        .unwrap_or_else(ICalendarValue::Text),
                                    ICalendarValueType::Boolean => {
                                        ICalendarValue::Boolean(token.into_boolean())
                                    }
                                    ICalendarValueType::Float => token
                                        .into_float()
                                        .map(ICalendarValue::Float)
                                        .unwrap_or_else(ICalendarValue::Text),
                                    ICalendarValueType::Integer => token
                                        .into_integer()
                                        .map(ICalendarValue::Integer)
                                        .unwrap_or_else(ICalendarValue::Text),
                                    ICalendarValueType::Text
                                    | ICalendarValueType::Binary
                                    | ICalendarValueType::Unknown
                                    | ICalendarValueType::XmlReference
                                    | ICalendarValueType::Uid => {
                                        ICalendarValue::Text(token.into_string())
                                    }
                                    ICalendarValueType::Uri | ICalendarValueType::CalAddress => {
                                        token
                                            .into_uri_bytes()
                                            .map(|data| ICalendarValue::Uri(Uri::Data(data)))
                                            .unwrap_or_else(|uri| {
                                                ICalendarValue::Uri(Uri::Location(uri))
                                            })
                                    }
                                    ICalendarValueType::Duration => {
                                        if let Some(duration) =
                                            ICalendarDuration::parse(token.text.as_ref())
                                        {
                                            ICalendarValue::Duration(duration)
                                        } else {
                                            ICalendarValue::Text(token.into_string())
                                        }
                                    }
                                    ICalendarValueType::Period => {
                                        if let Some(period) =
                                            ICalendarPeriod::parse(token.text.as_ref())
                                        {
                                            ICalendarValue::Period(period)
                                        } else {
                                            ICalendarValue::Text(token.into_string())
                                        }
                                    }
                                    // Parsed above, by `rrule`.
                                    ICalendarValueType::Recur => {
                                        ICalendarValue::Text(token.into_string())
                                    }
                                };

                                entry.values.push(value);
                            }
                            ValueType::CalendarScale => entry
                                .values
                                .push(iana_value(token, ICalendarValue::CalendarScale)),
                            ValueType::Method => {
                                entry.values.push(iana_value(token, ICalendarValue::Method))
                            }
                            ValueType::Classification => entry
                                .values
                                .push(iana_value(token, ICalendarValue::Classification)),
                            ValueType::Status => {
                                entry.values.push(iana_value(token, ICalendarValue::Status))
                            }
                            ValueType::Transparency => entry
                                .values
                                .push(iana_value(token, ICalendarValue::Transparency)),
                            ValueType::Action => {
                                entry.values.push(iana_value(token, ICalendarValue::Action))
                            }
                            ValueType::BusyType => entry
                                .values
                                .push(iana_value(token, ICalendarValue::BusyType)),
                            ValueType::ParticipantType => entry
                                .values
                                .push(iana_value(token, ICalendarValue::ParticipantType)),
                            ValueType::ResourceType => entry
                                .values
                                .push(iana_value(token, ICalendarValue::ResourceType)),
                            ValueType::Proximity => entry
                                .values
                                .push(iana_value(token, ICalendarValue::Proximity)),
                        }

                        if eol {
                            break;
                        }
                    }
                }
            }

            // Skip begin and end properties
            if !matches!(
                entry.name,
                ICalendarProperty::Begin | ICalendarProperty::End
            ) {
                // Add types
                if let Some(data_type) = params.data_type {
                    entry.params.push(ICalendarParameter {
                        name: ICalendarParameterName::Value,
                        value: match data_type {
                            IanaType::Iana(value) => ICalendarParameterValue::Value(value),
                            IanaType::Other(value) => ICalendarParameterValue::Text(value),
                        },
                    });
                }

                ical.entries.push(entry);
            }
        }

        if !terminated && self.strict {
            return Entry::UnterminatedComponent(ical.component_type.as_str().to_string().into());
        }

        // Each component still open at the end of the input, innermost
        // first, is taken to end there.
        let open = std::iter::once((ical_idx, ical)).chain(ical_stack.into_iter().rev());
        for (idx, component) in open {
            if !terminated {
                let name = component.component_type.as_str().to_string();
                self.note(self.input.len(), &name, DiagnosticKind::Repaired);
            }
            if let Some(place) = ical_components.get_mut(idx) {
                *place = component;
            }
        }
        Entry::ICalendar(ICalendar {
            components: ical_components,
        })
    }

    fn ical_parameters(&mut self, params: &mut Params) {
        while params.stop_char == StopChar::Semicolon {
            let Some(param_name) = self.parameter(&mut params.stop_char) else {
                break;
            };

            if let Some(name) = ICalendarParameterName::try_parse(param_name.as_ref()) {
                if self.token_buf.is_empty() {
                    params
                        .params
                        .push(ICalendarParameter::new(name, ICalendarParameterValue::Null));
                    continue;
                }
                for token in self.token_buf.drain(..) {
                    let value: ICalendarParameterValue = match &name {
                        ICalendarParameterName::Altrep
                        | ICalendarParameterName::DelegatedFrom
                        | ICalendarParameterName::DelegatedTo
                        | ICalendarParameterName::Dir
                        | ICalendarParameterName::Member
                        | ICalendarParameterName::SentBy
                        | ICalendarParameterName::Schema => {
                            ICalendarParameterValue::Uri(Uri::from(token))
                        }
                        ICalendarParameterName::Rsvp | ICalendarParameterName::Derived => {
                            IanaType::<Boolean, String>::from(token).into()
                        }
                        ICalendarParameterName::Range => {
                            if !token.text.as_ref().eq_ignore_ascii_case(b"THISANDFUTURE") {
                                continue;
                            }
                            ICalendarParameterValue::Bool(true)
                        }
                        ICalendarParameterName::Size | ICalendarParameterName::Order => {
                            IanaType::<Integer, String>::from(token).into()
                        }
                        ICalendarParameterName::Gap => {
                            IanaType::<ICalendarDuration, String>::from(token).into()
                        }
                        ICalendarParameterName::Cutype => {
                            IanaType::<ICalendarUserTypes, String>::from(token).into()
                        }
                        ICalendarParameterName::Fbtype => {
                            IanaType::<ICalendarFreeBusyType, String>::from(token).into()
                        }
                        ICalendarParameterName::Partstat => {
                            IanaType::<ICalendarParticipationStatus, String>::from(token).into()
                        }
                        ICalendarParameterName::Related => {
                            IanaType::<ICalendarRelated, String>::from(token).into()
                        }
                        ICalendarParameterName::Reltype => {
                            IanaType::<ICalendarRelationshipType, String>::from(token).into()
                        }
                        ICalendarParameterName::Role => {
                            IanaType::<ICalendarParticipationRole, String>::from(token).into()
                        }
                        ICalendarParameterName::ScheduleAgent => {
                            IanaType::<ICalendarScheduleAgentValue, String>::from(token).into()
                        }
                        ICalendarParameterName::ScheduleForceSend => {
                            IanaType::<ICalendarScheduleForceSendValue, String>::from(token).into()
                        }
                        ICalendarParameterName::Value => {
                            params.data_type = Some(token.into());
                            continue;
                        }
                        ICalendarParameterName::Display => {
                            IanaType::<ICalendarDisplayType, String>::from(token).into()
                        }
                        ICalendarParameterName::Feature => {
                            IanaType::<ICalendarFeatureType, String>::from(token).into()
                        }
                        ICalendarParameterName::Linkrel => {
                            IanaType::<LinkRelation, String>::from(token).into()
                        }
                        _ => ICalendarParameterValue::Text(token.into_string()),
                    };
                    params
                        .params
                        .push(ICalendarParameter::new(name.clone(), value));
                }
            } else if !param_name.is_empty()
                && !self.legacy_parameter(&param_name, &mut params.legacy)
            {
                let name = ICalendarParameterName::Other(Token::new(param_name).into_string());
                if self.token_buf.is_empty() {
                    params
                        .params
                        .push(ICalendarParameter::new(name, ICalendarParameterValue::Null));
                } else {
                    params.params.extend(self.token_buf.drain(..).map(|token| {
                        ICalendarParameter::new(
                            name.clone(),
                            ICalendarParameterValue::Text(token.into_string()),
                        )
                    }));
                }
            }
        }
    }

    /// Reads the values of one recurrence rule part, up to the next `;`.
    /// A value that does not parse, or that `set` does not accept, makes the
    /// rule invalid.
    fn rrule_part<T: IanaParse + 'static>(
        &mut self,
        last_stop_char: &mut StopChar,
        is_valid: &mut bool,
        mut set: impl FnMut(T) -> bool,
    ) {
        while let Some(value) = self.parse_value_until_lf::<T>(StopChar::Semicolon, last_stop_char)
        {
            if !value.is_some_and(&mut set) {
                *is_valid = false;
            }
        }
    }

    pub(crate) fn rrule(&mut self) -> Result<ICalendarRecurrenceRule, String> {
        self.mode = TokenMode::RRULE_VALUE;

        let mut last_stop_char = StopChar::Equal;
        let mut is_valid = true;
        let mut has_freq = false;
        let mut rrule = ICalendarRecurrenceRule::default();

        let mut token_start = usize::MAX;

        while let Some(mut token) = self.token_until_lf(&mut last_stop_char) {
            if token_start == usize::MAX && !token.text.is_empty() {
                token_start = token.start;
            }
            if !is_valid {
                continue;
            }
            if token.text.is_empty() && token.stop_char != StopChar::Equal {
                continue;
            }
            if token.stop_char != StopChar::Equal {
                if !self.strict {
                    // Ignore unknown tokens
                    while let Some(token_) = self.token_until_lf(&mut last_stop_char) {
                        if token_.stop_char == StopChar::Equal {
                            token = token_;
                            break;
                        }
                    }
                    if token.stop_char != StopChar::Equal {
                        is_valid = false;
                        continue;
                    }
                } else {
                    is_valid = false;
                    continue;
                }
            }

            let last = &mut last_stop_char;
            let valid = &mut is_valid;
            hashify::fnc_map_ignore_case!(token.text.as_ref(),
                b"FREQ" => self.rrule_part(last, valid, |value| {
                    rrule.freq = value;
                    has_freq = true;
                    true
                }),
                b"UNTIL" => self.rrule_part(last, valid, |value: ICalendarDateOrTime| {
                    rrule.until = Some(value.0);
                    true
                }),
                // A count or interval of zero is taken as absent.
                b"COUNT" => self.rrule_part(last, valid, |value: Integer| {
                    u32::try_from(value.0)
                        .map(|count| rrule.count = Some(count).filter(|&count| count > 0))
                        .is_ok()
                }),
                b"INTERVAL" => self.rrule_part(last, valid, |value: Integer| {
                    u16::try_from(value.0)
                        .map(|interval| {
                            rrule.interval = Some(interval).filter(|&interval| interval > 0)
                        })
                        .is_ok()
                }),
                b"BYSECOND" => self.rrule_part(last, valid, |value: Integer| {
                    push_in_range(&mut rrule.bysecond, value)
                }),
                b"BYMINUTE" => self.rrule_part(last, valid, |value: Integer| {
                    push_in_range(&mut rrule.byminute, value)
                }),
                b"BYHOUR" => self.rrule_part(last, valid, |value: Integer| {
                    push_in_range(&mut rrule.byhour, value)
                }),
                b"BYDAY" => self.rrule_part(last, valid, |value| {
                    rrule.byday.push(value);
                    true
                }),
                b"BYMONTHDAY" => self.rrule_part(last, valid, |value: Integer| {
                    push_in_range(&mut rrule.bymonthday, value)
                }),
                b"BYYEARDAY" => self.rrule_part(last, valid, |value: Integer| {
                    push_in_range(&mut rrule.byyearday, value)
                }),
                b"BYWEEKNO" => self.rrule_part(last, valid, |value: Integer| {
                    push_in_range(&mut rrule.byweekno, value)
                }),
                b"BYMONTH" => self.rrule_part(last, valid, |value| {
                    rrule.bymonth.push(value);
                    true
                }),
                b"BYSETPOS" => self.rrule_part(last, valid, |value: Integer| {
                    push_in_range(&mut rrule.bysetpos, value)
                }),
                b"WKST" => self.rrule_part(last, valid, |value| {
                    rrule.wkst = Some(value);
                    true
                }),
                b"RSCALE" => self.rrule_part(last, valid, |value| {
                    rrule.rscale = Some(value);
                    true
                }),
                b"SKIP" => self.rrule_part(last, valid, |value| {
                    rrule.skip = Some(value);
                    true
                }),
                _ => {
                    if !self.strict {
                        // Ignore unknown tokens
                        while let Some(token) = self.token_until_lf(last) {
                            if token.stop_char == StopChar::Semicolon {
                                break;
                            }
                        }
                    } else {
                        *valid = false;
                    }
                }
            );
        }

        if has_freq && is_valid {
            Ok(rrule)
        } else if token_start != usize::MAX && self.last_token_end >= token_start {
            Err(self
                .input
                .get(token_start..=self.last_token_end)
                .map(|slice| {
                    let mut buf = Vec::with_capacity(slice.len());
                    let mut iter = slice.iter().peekable();

                    while let Some(ch) = iter.next() {
                        match ch {
                            b'\r' => {}
                            b'\n' => {
                                iter.next_if(|ch| matches!(ch, b' ' | b'\t'));
                            }
                            _ => buf.push(*ch),
                        }
                    }

                    String::from_utf8(buf)
                        .unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned())
                })
                .unwrap_or_default())
        } else {
            Err("".to_string())
        }
    }
}

/// Adds `value` to a recurrence rule part, if it fits the type of the
/// part: a value that does not is not turned into another number.
fn push_in_range<T: TryFrom<i64>>(values: &mut Vec<T>, value: Integer) -> bool {
    match T::try_from(value.0) {
        Ok(value) => {
            values.push(value);
            true
        }
        Err(_) => false,
    }
}

impl Token<'_> {
    pub(crate) fn into_ical_date(self) -> std::result::Result<PartialDateTime, String> {
        let mut dt = PartialDateTime::default();
        if dt.parse_ical_date(&mut self.text.iter().peekable()) {
            Ok(dt)
        } else {
            Err(self.into_string())
        }
    }

    pub(crate) fn into_ical_time(self) -> std::result::Result<PartialDateTime, String> {
        let mut dt = PartialDateTime::default();
        if dt.parse_ical_time(&mut self.text.iter().peekable()) {
            Ok(dt)
        } else {
            Err(self.into_string())
        }
    }
}

impl PartialDateTime {
    pub fn parse_ical_date(&mut self, iter: &mut Peekable<Iter<'_, u8>>) -> bool {
        parse_digits(iter, &mut self.year, 4, false)
            && parse_digits(iter, &mut self.month, 2, false)
            && parse_digits(iter, &mut self.day, 2, false)
    }

    pub fn parse_ical_time(&mut self, iter: &mut Peekable<Iter<'_, u8>>) -> bool {
        if parse_digits(iter, &mut self.hour, 2, false)
            && parse_digits(iter, &mut self.minute, 2, false)
            && parse_digits(iter, &mut self.second, 2, false)
        {
            self.parse_zone(iter);
            true
        } else {
            false
        }
    }
}

struct ICalendarDateOrTime(PartialDateTime);

impl IanaParse for ICalendarDateOrTime {
    fn parse(value: &[u8]) -> Option<Self> {
        let mut dt = PartialDateTime::default();
        if dt.parse_timestamp(&mut value.iter().peekable(), false) {
            Some(ICalendarDateOrTime(dt))
        } else {
            None
        }
    }
}

impl IanaParse for ICalendarPeriod {
    fn parse(value: &[u8]) -> Option<Self> {
        let mut iter = value.iter().peekable();
        let mut start = PartialDateTime::default();
        if start.parse_timestamp(&mut iter, true) {
            if let Some(duration) = ICalendarDuration::try_parse(&mut iter) {
                Some(ICalendarPeriod::Duration { start, duration })
            } else {
                let mut end = PartialDateTime::default();
                if end.parse_timestamp(&mut iter, true) {
                    Some(ICalendarPeriod::Range { start, end })
                } else {
                    None
                }
            }
        } else {
            None
        }
    }
}

impl IanaParse for ICalendarMonth {
    fn parse(value: &[u8]) -> Option<Self> {
        let mut num: i8 = 0;
        let mut is_leap = false;

        for (pos, ch) in value.iter().enumerate() {
            match ch {
                b'L' | b'l' if pos > 0 => {
                    is_leap = true;
                }
                b'0'..=b'9' => {
                    num = num.checked_mul(10)?.checked_add((*ch - b'0') as i8)?;
                }
                _ => {
                    if !ch.is_ascii_whitespace() {
                        return None;
                    }
                }
            }
        }

        Some(ICalendarMonth(if is_leap { -num } else { num }))
    }
}

impl ICalendarMonth {
    pub fn new(month: u8, is_leap: bool) -> Self {
        ICalendarMonth(if is_leap { -(month as i8) } else { month as i8 })
    }

    pub fn is_leap(&self) -> bool {
        self.0 < 0
    }

    pub fn month(&self) -> u8 {
        self.0.unsigned_abs()
    }
}

impl From<ICalendarMonth> for u8 {
    fn from(value: ICalendarMonth) -> Self {
        value.month()
    }
}

impl ICalendarDuration {
    fn try_parse(iter: &mut Peekable<Iter<'_, u8>>) -> Option<Self> {
        let mut dur = ICalendarDuration::default();
        loop {
            match iter.peek() {
                Some(b'P' | b'p') => {
                    iter.next();
                    break;
                }
                Some(b'+') => {
                    iter.next();
                }
                Some(b'-') if !dur.neg => {
                    iter.next();
                    dur.neg = true;
                }
                Some(b' ' | b'\t') => {
                    iter.next();
                }
                _ => {
                    return None;
                }
            }
        }

        let mut num: u32 = 0;
        let mut saw_component = false;
        for ch in iter {
            match ch {
                b'0'..=b'9' => {
                    num = num.saturating_mul(10).saturating_add((ch - b'0') as u32);
                }
                b'T' | b't' => {}
                b'W' | b'w' => {
                    dur.weeks = num;
                    num = 0;
                    saw_component = true;
                }
                b'D' | b'd' => {
                    dur.days = num;
                    num = 0;
                    saw_component = true;
                }
                b'H' | b'h' => {
                    dur.hours = num;
                    num = 0;
                    saw_component = true;
                }
                b'M' | b'm' => {
                    dur.minutes = num;
                    num = 0;
                    saw_component = true;
                }
                b'S' | b's' => {
                    dur.seconds = num;
                    num = 0;
                    saw_component = true;
                }
                _ => {
                    if !ch.is_ascii_whitespace() {
                        return None;
                    }
                }
            }
        }

        if saw_component { Some(dur) } else { None }
    }
}

impl IanaParse for ICalendarDuration {
    fn parse(value: &[u8]) -> Option<Self> {
        ICalendarDuration::try_parse(&mut value.iter().peekable())
    }
}

impl From<Token<'_>> for Uri {
    fn from(token: Token<'_>) -> Self {
        token
            .into_uri_bytes()
            .map(Uri::Data)
            .unwrap_or_else(Uri::Location)
    }
}

impl IanaParse for ICalendarDay {
    fn parse(value: &[u8]) -> Option<Self> {
        let mut iter = value.iter().enumerate();
        let mut is_negative = false;
        let mut has_ordwk = false;
        let mut ordwk: i16 = 0;

        loop {
            let (pos, ch) = iter.next()?;

            match ch {
                b'0'..=b'9' => {
                    ordwk = ordwk.saturating_mul(10).saturating_add((ch - b'0') as i16);
                    has_ordwk = true;
                }
                b'-' if pos == 0 => {
                    is_negative = true;
                }
                b'+' if pos == 0 => {}
                b'A'..=b'Z' | b'a'..=b'z' => {
                    return ICalendarWeekday::parse(value.get(pos..).unwrap_or_default()).map(
                        |weekday| ICalendarDay {
                            ordwk: has_ordwk.then_some(if is_negative { -ordwk } else { ordwk }),
                            weekday,
                        },
                    );
                }
                _ => return None,
            }
        }
    }
}

impl Uri {
    pub fn parse(value: impl Into<String>) -> Self {
        let uri = value.into();
        Data::try_parse(uri.as_bytes())
            .map(Uri::Data)
            .unwrap_or_else(|| Uri::Location(uri))
    }
}
