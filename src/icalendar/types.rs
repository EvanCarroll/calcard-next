/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use super::*;
use crate::{Entry, Parser};

impl ICalendarParameterName {
    pub fn parse(input: &str) -> Self {
        Self::try_parse(input.as_bytes())
            .unwrap_or_else(|| ICalendarParameterName::Other(input.to_string()))
    }
}

impl From<ICalendarWeekday> for jiff::civil::Weekday {
    fn from(value: ICalendarWeekday) -> Self {
        match value {
            ICalendarWeekday::Sunday => jiff::civil::Weekday::Sunday,
            ICalendarWeekday::Monday => jiff::civil::Weekday::Monday,
            ICalendarWeekday::Tuesday => jiff::civil::Weekday::Tuesday,
            ICalendarWeekday::Wednesday => jiff::civil::Weekday::Wednesday,
            ICalendarWeekday::Thursday => jiff::civil::Weekday::Thursday,
            ICalendarWeekday::Friday => jiff::civil::Weekday::Friday,
            ICalendarWeekday::Saturday => jiff::civil::Weekday::Saturday,
        }
    }
}

// The table is written once, for the property enum and for its archived form:
// the variants of the two have the same names.
macro_rules! impl_default_types {
    ($property:ty) => {
        impl $property {
            /// The default value type of the property, and how its values are
            /// separated.
            pub(crate) fn default_types(&self) -> (ValueType, ValueSeparator) {
                match self {
                    Self::Calscale => (ValueType::CalendarScale, ValueSeparator::None),
                    Self::Method => (ValueType::Method, ValueSeparator::None),
                    Self::Prodid
                    | Self::Version
                    | Self::Comment
                    | Self::Description
                    | Self::Location
                    | Self::Summary
                    | Self::Tzid
                    | Self::Tzname
                    | Self::Contact
                    | Self::RelatedTo
                    | Self::Uid
                    | Self::Xml
                    | Self::TzidAliasOf
                    | Self::Name
                    | Self::Color
                    | Self::StructuredData
                    | Self::StyledDescription
                    | Self::Refid
                    | Self::Begin
                    | Self::End
                    | Self::Jsid
                    | Self::Jsprop
                    | Self::Substate
                    | Self::TaskMode => (
                        ValueType::Ical(ICalendarValueType::Text),
                        ValueSeparator::None,
                    ),
                    Self::Attach
                    | Self::Tzurl
                    | Self::Attendee
                    | Self::Organizer
                    | Self::Url
                    | Self::Source
                    | Self::Image
                    | Self::Conference
                    | Self::CalendarAddress
                    | Self::Concept
                    | Self::Link
                    | Self::Coordinates
                    | Self::Reason => (
                        ValueType::Ical(ICalendarValueType::Uri),
                        ValueSeparator::None,
                    ),
                    Self::Categories | Self::Resources | Self::LocationType => (
                        ValueType::Ical(ICalendarValueType::Text),
                        ValueSeparator::Comma,
                    ),
                    Self::Class => (ValueType::Classification, ValueSeparator::None),
                    Self::Geo => (
                        ValueType::Ical(ICalendarValueType::Float),
                        ValueSeparator::Semicolon,
                    ),
                    Self::PercentComplete | Self::Priority | Self::Repeat | Self::Sequence => (
                        ValueType::Ical(ICalendarValueType::Integer),
                        ValueSeparator::None,
                    ),
                    Self::Status => (ValueType::Status, ValueSeparator::None),
                    Self::Completed
                    | Self::Dtend
                    | Self::Due
                    | Self::Dtstart
                    | Self::RecurrenceId
                    | Self::Created
                    | Self::Dtstamp
                    | Self::LastModified
                    | Self::Tzuntil
                    | Self::Acknowledged => (
                        ValueType::Ical(ICalendarValueType::DateTime),
                        ValueSeparator::None,
                    ),
                    Self::Duration
                    | Self::Trigger
                    | Self::RefreshInterval
                    | Self::EstimatedDuration => (
                        ValueType::Ical(ICalendarValueType::Duration),
                        ValueSeparator::None,
                    ),
                    Self::Freebusy => (
                        ValueType::Ical(ICalendarValueType::Period),
                        ValueSeparator::Comma,
                    ),
                    Self::Transp => (ValueType::Transparency, ValueSeparator::None),
                    Self::Tzoffsetfrom | Self::Tzoffsetto => (
                        ValueType::Ical(ICalendarValueType::UtcOffset),
                        ValueSeparator::None,
                    ),
                    Self::Exdate | Self::Rdate => (
                        ValueType::Ical(ICalendarValueType::DateTime),
                        ValueSeparator::Comma,
                    ),
                    Self::Exrule | Self::Rrule => (
                        ValueType::Ical(ICalendarValueType::Recur),
                        ValueSeparator::None,
                    ),
                    Self::Action => (ValueType::Action, ValueSeparator::None),
                    Self::RequestStatus | Self::Other(_) => (
                        ValueType::Ical(ICalendarValueType::Text),
                        ValueSeparator::Semicolon,
                    ),
                    Self::Busytype => (ValueType::BusyType, ValueSeparator::None),
                    Self::ParticipantType => (ValueType::ParticipantType, ValueSeparator::None),
                    Self::ResourceType => (ValueType::ResourceType, ValueSeparator::None),
                    Self::Proximity => (ValueType::Proximity, ValueSeparator::None),
                    Self::ShowWithoutTime => (
                        ValueType::Ical(ICalendarValueType::Boolean),
                        ValueSeparator::None,
                    ),
                }
            }
        }
    };
}

impl_default_types!(ICalendarProperty);
#[cfg(feature = "rkyv")]
impl_default_types!(ArchivedICalendarProperty);

impl ValueType {
    pub fn unwrap_ical(self) -> ICalendarValueType {
        match self {
            ValueType::Ical(value) => value,
            _ => ICalendarValueType::Text,
        }
    }
}

impl ICalendar {
    pub fn parse(value: impl AsRef<str>) -> Result<Self, Entry> {
        let mut parser = Parser::new(value.as_ref());
        match parser.entry() {
            Entry::ICalendar(icalendar) => Ok(icalendar),
            other => Err(other),
        }
    }

    /// Parses as [`ICalendar::parse`] does, and also returns what the
    /// parser skipped or repaired in the input (see
    /// [`Parser::with_diagnostics`]). [`ICalendar::diagnostics`] reports
    /// what the parsed calendar keeps but does not interpret.
    pub fn parse_with_diagnostics(
        value: impl AsRef<str>,
    ) -> Result<(Self, Vec<crate::diagnostic::Diagnostic>), Entry> {
        let mut parser = Parser::new(value.as_ref()).with_diagnostics();
        match parser.entry() {
            Entry::ICalendar(icalendar) => Ok((icalendar, parser.take_diagnostics())),
            other => Err(other),
        }
    }
}

impl Hash for ICalendarValue {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self {
            ICalendarValue::Binary(value) => {
                state.write_u8(0);
                value.hash(state);
            }
            ICalendarValue::Boolean(value) => {
                state.write_u8(1);
                value.hash(state);
            }
            ICalendarValue::Uri(value) => {
                state.write_u8(2);
                value.hash(state);
            }
            ICalendarValue::PartialDateTime(value) => {
                state.write_u8(3);
                value.hash(state);
            }
            ICalendarValue::Duration(value) => {
                state.write_u8(4);
                value.hash(state);
            }
            ICalendarValue::RecurrenceRule(value) => {
                state.write_u8(5);
                value.hash(state);
            }
            ICalendarValue::Period(value) => {
                state.write_u8(6);
                value.hash(state);
            }
            ICalendarValue::Float(value) => {
                state.write_u8(7);
                value.to_bits().hash(state);
            }
            ICalendarValue::Integer(value) => {
                state.write_u8(8);
                value.hash(state);
            }
            ICalendarValue::Text(value) => {
                state.write_u8(9);
                value.hash(state);
            }
            ICalendarValue::CalendarScale(value) => {
                state.write_u8(10);
                value.hash(state);
            }
            ICalendarValue::Method(value) => {
                state.write_u8(11);
                value.hash(state);
            }
            ICalendarValue::Classification(value) => {
                state.write_u8(12);
                value.hash(state);
            }
            ICalendarValue::Status(value) => {
                state.write_u8(13);
                value.hash(state);
            }
            ICalendarValue::Transparency(value) => {
                state.write_u8(14);
                value.hash(state);
            }
            ICalendarValue::Action(value) => {
                state.write_u8(15);
                value.hash(state);
            }
            ICalendarValue::BusyType(value) => {
                state.write_u8(16);
                value.hash(state);
            }
            ICalendarValue::ParticipantType(value) => {
                state.write_u8(17);
                value.hash(state);
            }
            ICalendarValue::ResourceType(value) => {
                state.write_u8(18);
                value.hash(state);
            }
            ICalendarValue::Proximity(value) => {
                state.write_u8(19);
                value.hash(state);
            }
        }
    }
}

impl Eq for ICalendarValue {}

#[allow(clippy::derive_ord_xor_partial_ord)]
impl Ord for ICalendarValue {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.partial_cmp(other).unwrap_or(std::cmp::Ordering::Equal)
    }
}
