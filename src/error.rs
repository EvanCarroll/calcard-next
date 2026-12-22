/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! Error types.

use crate::{common::IanaString, icalendar::ICalendarFrequency};

/// Why a JSCalendar PatchObject could not be applied (RFC 8984, Section 1.4.9;
/// draft-ietf-calext-jscalendarbis, Section 1.5.9).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum PatchError {
    /// One pointer is a prefix of another, or the same pointer appears twice.
    #[error("patch pointer {0:?} overlaps another pointer in the same patch")]
    Conflict(String),
    /// A part of the pointer before the last one does not exist.
    #[error("patch pointer {0:?} references a missing object or array member")]
    MissingParent(String),
    /// The pointer would insert into, or remove from, an array.
    #[error("patch pointer {0:?} would insert into or remove from an array")]
    ArrayChange(String),
    /// The pointer is empty or contains a wildcard.
    #[error("patch pointer {0:?} is not valid")]
    InvalidPointer(String),
}

/// An object's `@type` does not fit its position in JSContact (RFC 9553,
/// Section 1.3.4) or JSCalendar (draft-ietf-calext-jscalendarbis, Section
/// 1.4.3) data.
///
/// The type of an object is implied by the property it is the value of, so
/// `@type` may be left out there; where it is set, it must name that type.
/// Where a property allows several types without a default, a member of an
/// array without a default type, and the topmost object must have `@type`.
/// `pointer` is the JSON pointer of the object, empty for the topmost one.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum TypeError {
    /// The value at this position must be an object.
    #[error("{pointer:?} must be an object of type {expected}")]
    NotAnObject { pointer: String, expected: String },
    /// `@type` must be set here.
    #[error("{pointer:?} must have \"@type\" set to {expected}")]
    Missing { pointer: String, expected: String },
    /// `@type` is set to a type this position does not allow.
    #[error("{pointer:?} has \"@type\" {found}, expected {expected}")]
    Mismatch {
        pointer: String,
        expected: String,
        found: String,
    },
}

impl TypeError {
    /// The JSON pointer of the object, empty for the topmost one.
    pub fn pointer(&self) -> &str {
        match self {
            TypeError::NotAnObject { pointer, .. }
            | TypeError::Missing { pointer, .. }
            | TypeError::Mismatch { pointer, .. } => pointer,
        }
    }
}

/// Why text is not valid JSON, as reported by `json::Value::parse_json`.
#[cfg(feature = "js")]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct JsonError {
    /// The line of the input the error is at, counted from 1.
    pub line: usize,
    /// The column of that line, counted from 1.
    pub column: usize,
    /// What is wrong, with the line and the column.
    pub message: String,
}

#[cfg(feature = "js")]
impl From<serde_json::Error> for JsonError {
    fn from(error: serde_json::Error) -> Self {
        JsonError {
            line: error.line(),
            column: error.column(),
            message: error.to_string(),
        }
    }
}

/// Why JSContact or JSCalendar data could not be parsed by `JSContact::parse`
/// or `JSCalendar::parse`.
#[cfg(feature = "js")]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ParseError {
    /// The input is not valid JSON.
    #[error("invalid JSON: {0}")]
    Json(#[from] JsonError),
    /// An object's `@type` does not fit its position.
    #[error(transparent)]
    Type(#[from] TypeError),
}

/// Why data could not be converted between iCalendar and JSCalendar.
#[cfg(feature = "js")]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ConvertError {
    /// An object's `@type` does not fit its position.
    #[error(transparent)]
    Type(#[from] TypeError),
    /// The calendar has no component with this index, although another
    /// component's `component_ids` lists it, or it is the topmost one (0).
    /// The parser never returns such a calendar.
    #[error("the calendar has no component {0}")]
    MissingComponent(u32),
}

/// Why an entry, or one of its instances, could not be expanded by
/// [`JSCalendar::expand_between`](crate::jscalendar::JSCalendar::expand_between).
#[cfg(feature = "js")]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ExpandError {
    /// The dates or recurrence rule of the entry are invalid.
    #[error(transparent)]
    Calendar(#[from] CalendarErrorType),
    /// The patch in `recurrenceOverrides` could not be applied; the instance
    /// is returned without it.
    #[error(transparent)]
    Patch(#[from] PatchError),
    /// An object's `@type` does not fit its position; nothing is expanded.
    #[error(transparent)]
    Type(#[from] TypeError),
}

/// A component that could not be expanded into its instances.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("component {comp_id}: {error}")]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct CalendarError {
    pub comp_id: u32,
    #[source]
    pub error: CalendarErrorType,
}

/// Why a component could not be expanded into its instances.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum CalendarErrorType {
    #[error("Missing DTSTART property")]
    MissingDtStart,
    #[error("Invalid DTSTART property")]
    InvalidDtStart,
    #[error("Invalid DTEND property")]
    InvalidDtEnd,
    #[error("Invalid DURATION property")]
    InvalidDuration,
    #[error("RRule error: {0}")]
    RRule(#[from] RRuleError),
    /// The search for the next instance of the recurrence rule was abandoned
    /// after too many periods (days, for a `DAILY` rule) without one, before
    /// the end of the series and of the requested range. The instances found
    /// until then are returned; later ones, if any, are missing.
    #[error("RRULE search abandoned: too many periods without an instance")]
    RRuleSearchAbandoned,
}

/// Why a recurrence rule could not be expanded.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum RRuleError {
    #[error(transparent)]
    ValidationError(#[from] ValidationError),
}

/// Why a recurrence rule is not valid.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum ValidationError {
    #[error("BYSETPOS without BYxxx rule is not allowed")]
    BySetPosWithoutByRule,
    #[error("Invalid value `{value}` for field `{field}`")]
    InvalidFieldValue { field: String, value: String },
    #[error(
        "Invalid value `{value}` for field `{field}`, start index `{start_idx}` and end index `{end_idx}`"
    )]
    InvalidFieldValueRange {
        field: String,
        value: String,
        start_idx: String,
        end_idx: String,
    },
    #[error(
        "Invalid value `{value}` for field `{field}`, frequency `{}`, start index `{start_idx}` and end index `{end_idx}`",
        freq.as_str()
    )]
    InvalidFieldValueRangeWithFreq {
        field: String,
        value: String,
        freq: ICalendarFrequency,
        start_idx: String,
        end_idx: String,
    },
    #[error("Invalid BY rule `{by_rule}` with frequency `{}`", freq.as_str())]
    InvalidByRuleAndFrequency {
        by_rule: String,
        freq: ICalendarFrequency,
    },
    /// A BYDAY value with an ordinal, such as `2TU`, in a rule that is not
    /// MONTHLY or YEARLY, or that has a BYWEEKNO. `with` is the rule part
    /// that does not allow it.
    #[error("BYDAY value `{value}` with an ordinal is not allowed with `{with}`")]
    InvalidByDayOrdinal { value: String, with: String },
    #[error("Until date `{until}` is before the start date `{dt_start}`")]
    UntilBeforeStart { until: String, dt_start: String },
    #[error("Unable to generate timeset")]
    UnableToGenerateTimeset,
}
