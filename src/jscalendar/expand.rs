/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! Recurrence expansion of JSCalendar objects into JSCalendar instances.
//!
//! "By default, an occurrence inherits all properties from the main object
//! except the start (or due) date-time, which is shifted to match the
//! recurrence id LocalDateTime. However, individual properties of the
//! occurrence can be modified by a patch or multiple patches. It is valid to
//! patch the "start" property value, and this patch takes precedence over the
//! value generated from the recurrence id." (RFC 8984, Section 4.3.5)

use super::{
    JSCalendar, JSCalendarDateTime, JSCalendarId, JSCalendarProperty, JSCalendarType,
    JSCalendarValue, patch,
    recurrence::{is_date_only, object_type, recurrence_rule},
    upgrade::V1_RECURRENCE_RULES,
};
use crate::json::{Key, Map, Value};
use crate::{
    common::timezone::{Tz, TzTimestamp},
    datecalc::{
        expand::{Bounds, Candidate, Length, Overlap, Series, Window, rule_instances},
        rrule::RRule,
    },
    error::{CalendarErrorType, ExpandError, RRuleError, TypeError, ValidationError},
    icalendar::dates::{CalendarEvent, TimeOrDelta},
};
use ahash::{AHashMap, AHashSet};
use jiff::{SignedDuration, Timestamp, ZonedDateTime, civil};
use std::{str::FromStr, sync::Arc};

use super::JSMap;

/// The result of [`JSCalendar::expand_between`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct JSCalendarExpand<'a, 'x, I: JSCalendarId, B: JSCalendarId> {
    pub instances: Vec<JSCalendarInstance<'a, 'x, I, B>>,
    pub errors: Vec<JSCalendarExpandError>,
}

/// One instance of an Event or Task.
///
/// It refers to the data it was expanded from, and builds the instance's
/// object on request (see [`JSCalendarInstance::object`]).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct JSCalendarInstance<'a, 'x, I: JSCalendarId, B: JSCalendarId> {
    /// The index of the entry in the Group's `entries`, or 0 for a lone
    /// Event or Task.
    pub entry: usize,
    /// The recurrence id of the instance, as a LocalDateTime, or `None` for an
    /// entry that does not recur.
    pub recurrence_id: Option<JSCalendarDateTime>,
    pub start: ZonedDateTime,
    pub end: ZonedDateTime,
    /// The data the entry is in.
    source: Source<'a, 'x, I, B>,
    /// Whether the entry's `recurrenceOverrides` has a patch for the
    /// recurrence id that can be applied.
    patched: bool,
}

/// The data an instance was expanded from.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Source<'a, 'x, I: JSCalendarId, B: JSCalendarId> {
    /// The object that was expanded. `version` is set if it is a lone Event
    /// or Task without `version`, which is 1.0 data without anything to
    /// upgrade: only its `version` becomes "2.0".
    Given {
        calendar: &'a JSCalendar<'x, I, B>,
        version: bool,
    },
    /// The object that was expanded, upgraded from JSCalendar 1.0.
    Upgraded(Arc<JSCalendar<'x, I, B>>),
}

impl<'x, I: JSCalendarId, B: JSCalendarId> JSCalendarInstance<'_, 'x, I, B> {
    /// The entry as this instance: its start (or due) shifted to the
    /// recurrence id and its override patch applied, without
    /// `recurrenceRule`, `recurrenceOverrides` and the other recurrence
    /// properties. JSCalendar 1.0 data is upgraded.
    ///
    /// The object is built by each call, from a copy of the entry.
    pub fn object(&self) -> JSCalendar<'x, I, B> {
        let (calendar, version) = match &self.source {
            Source::Given { calendar, version } => (*calendar, *version),
            Source::Upgraded(calendar) => (&**calendar, false),
        };
        let Some((_, entry)) = entries(calendar)
            .into_iter()
            .find(|(index, _)| *index == self.entry)
        else {
            return JSCalendar::new(Value::Object(Map::from(Vec::new())));
        };
        let patch = match (
            self.patched,
            self.recurrence_id,
            entry.get(&Key::Property(JSCalendarProperty::RecurrenceOverrides)),
        ) {
            (true, Some(recurrence_id), Some(Value::Object(overrides))) => {
                match overrides.get(&Key::Property(JSCalendarProperty::DateTime(recurrence_id))) {
                    Some(Value::Object(patch)) => Some(patch),
                    _ => None,
                }
            }
            _ => None,
        };
        let version = version.then(|| {
            (
                Key::Property(JSCalendarProperty::Version),
                Value::Str("2.0".into()),
            )
        });
        let (object, _) = patch::occurrence_with(entry, version, self.recurrence_id, patch);
        JSCalendar::new(Value::Object(object))
    }
}

/// An error expanding an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct JSCalendarExpandError {
    /// The index of the entry, if known.
    pub entry: Option<usize>,
    pub error: ExpandError,
}

impl<'x, I: JSCalendarId, B: JSCalendarId> JSCalendar<'x, I, B> {
    /// Expands every Event and Task into its instances that overlap the time
    /// range from `start` (inclusive) to `end` (exclusive).
    ///
    /// The recurrence set of an entry is the instances of its
    /// `recurrenceRule` (or its start alone), and every key of
    /// `recurrenceOverrides`, minus the keys whose patch is `excluded`. Each
    /// instance is the entry with its start (or due) shifted to the recurrence
    /// id and the matching patch applied (RFC 8984, Section 4.3.5); the
    /// patched start and length decide whether it is in the range. The
    /// object of an instance is built when it is asked for (see
    /// [`JSCalendarInstance::object`]).
    ///
    /// The time-range and `limit` rules are those of
    /// [`ICalendar::expand_dates_between`](crate::icalendar::ICalendar::expand_dates_between),
    /// and `default_tz` is the time zone of entries without `timeZone`.
    /// JSCalendar 1.0 data is upgraded first (see [`JSCalendar::upgrade`]);
    /// the object is only copied for that if it has something to upgrade.
    pub fn expand_between<'a>(
        &'a self,
        default_tz: impl Into<Tz>,
        start: Timestamp,
        end: Timestamp,
        mut limit: usize,
    ) -> JSCalendarExpand<'a, 'x, I, B> {
        let source = match upgrade_of(self) {
            Upgrade::None => Source::Given {
                calendar: self,
                version: false,
            },
            Upgrade::Version => Source::Given {
                calendar: self,
                version: true,
            },
            Upgrade::Data => {
                let mut upgraded = self.clone();
                upgraded.upgrade();
                Source::Upgraded(Arc::new(upgraded))
            }
        };
        let calendar = match &source {
            Source::Given { calendar, .. } => *calendar,
            Source::Upgraded(calendar) => &**calendar,
        };
        let default_tz = default_tz.into();
        let window = Window { start, end };
        let mut result = JSCalendarExpand {
            instances: Vec::new(),
            errors: Vec::new(),
        };

        if let Err(error) = calendar.validate() {
            result.errors.push(JSCalendarExpandError {
                entry: entry_of(&error),
                error: error.into(),
            });
            return result;
        }

        for (index, entry) in entries(calendar) {
            if let Err(error) = expand_entry(
                index,
                entry,
                default_tz,
                window,
                &mut limit,
                &mut result.errors,
                |instance| {
                    result.instances.push(JSCalendarInstance {
                        entry: index,
                        recurrence_id: instance.recurrence_id,
                        start: instance.start,
                        end: instance.end,
                        source: source.clone(),
                        patched: instance.patched,
                    })
                },
            ) {
                result.errors.push(JSCalendarExpandError {
                    entry: Some(index),
                    error: error.into(),
                });
            }
        }

        result
            .instances
            .sort_by(|a, b| (&a.start, a.entry).cmp(&(&b.start, b.entry)));
        result
    }
}

/// What [`JSCalendar::upgrade`] would change in an object.
enum Upgrade {
    /// Nothing: the object is not version 1.0.
    None,
    /// Only `version`, which a Group's entries do not have: set for a lone
    /// Event or Task.
    Version,
    /// Maybe more.
    Data,
}

/// What [`JSCalendar::upgrade`] would change in the object. An object
/// without `version` is 1.0 (jscalendarbis, Section 3.1.2), but JMAP data,
/// which has none, seldom has anything to upgrade.
fn upgrade_of<I: JSCalendarId, B: JSCalendarId>(calendar: &JSCalendar<'_, I, B>) -> Upgrade {
    let Value::Object(root) = calendar.as_value() else {
        return Upgrade::None;
    };
    match root.get(&Key::Property(JSCalendarProperty::Version)) {
        None if entries(calendar)
            .into_iter()
            .any(|(_, entry)| may_upgrade(entry)) =>
        {
            Upgrade::Data
        }
        None if object_type(root) == Some(JSCalendarType::Group) => Upgrade::None,
        None => Upgrade::Version,
        Some(Value::Str(version)) if version == "1.0" => Upgrade::Data,
        Some(_) => Upgrade::None,
    }
}

/// Whether an Event or Task has a property that [`JSCalendar::upgrade`]
/// reads, and so may rewrite. Every step of the upgrade starts from one of
/// them; without any, it leaves the entry as it is.
fn may_upgrade<I: JSCalendarId, B: JSCalendarId>(entry: &JSMap<'_, I, B>) -> bool {
    // `sendTo.imip` becomes `calendarAddress`, and ids in `delegatedTo`,
    // `delegatedFrom` and `memberOf` become calendar addresses.
    fn participants<I: JSCalendarId, B: JSCalendarId>(obj: &JSMap<'_, I, B>) -> bool {
        match obj.get(&Key::Property(JSCalendarProperty::Participants)) {
            Some(Value::Object(participants)) => participants.iter().any(|(_, participant)| {
                participant.as_object().is_some_and(|participant| {
                    [
                        JSCalendarProperty::SendTo,
                        JSCalendarProperty::DelegatedTo,
                        JSCalendarProperty::DelegatedFrom,
                        JSCalendarProperty::MemberOf,
                    ]
                    .into_iter()
                    .any(|property| participant.contains_key(&Key::Property(property)))
                })
            }),
            _ => false,
        }
    }
    // A three-digit `#rgb` becomes `#rrggbb`.
    fn color<I: JSCalendarId, B: JSCalendarId>(obj: &JSMap<'_, I, B>) -> bool {
        matches!(
            obj.get(&Key::Property(JSCalendarProperty::Color)),
            Some(Value::Str(color)) if color.len() == 4 && color.starts_with('#')
        )
    }

    entry.iter().any(|(key, value)| match (key, value) {
        // `replyTo.imip` becomes `organizerCalendarAddress`.
        (Key::Property(JSCalendarProperty::ReplyTo), _) => true,
        // A Location with `relativeTo` may become `endTimeZone`.
        (Key::Property(JSCalendarProperty::Locations), Value::Object(locations)) => {
            locations.iter().any(|(_, location)| {
                location.as_object().is_some_and(|location| {
                    location.contains_key(&Key::Property(JSCalendarProperty::RelativeTo))
                })
            })
        }
        // Patches use the same definitions for participants and colors.
        (Key::Property(JSCalendarProperty::RecurrenceOverrides), Value::Object(overrides)) => {
            overrides.iter().any(|(_, patch)| {
                patch
                    .as_object()
                    .is_some_and(|patch| participants(patch) || color(patch))
            })
        }
        (Key::Property(_), _) => false,
        // `recurrenceRules` with one rule becomes `recurrenceRule`.
        (key, _) => key.to_cow() == V1_RECURRENCE_RULES[0],
    }) || participants(entry)
        || color(entry)
}

/// The index of the Group entry a type error is in, if it is in one.
fn entry_of(error: &TypeError) -> Option<usize> {
    let mut parts = error.pointer().split('/');
    match (parts.next(), parts.next()) {
        (Some("entries"), Some(index)) => index.parse().ok(),
        _ => None,
    }
}

/// The Event and Task entries, with their index.
fn entries<'a, 'x, I: JSCalendarId, B: JSCalendarId>(
    calendar: &'a JSCalendar<'x, I, B>,
) -> Vec<(usize, &'a JSMap<'x, I, B>)> {
    let Value::Object(root) = calendar.as_value() else {
        return Vec::new();
    };
    if object_type(root) == Some(JSCalendarType::Group) {
        match root.get(&Key::Property(JSCalendarProperty::Entries)) {
            Some(Value::Array(entries)) => entries
                .iter()
                .enumerate()
                .filter_map(|(index, entry)| match entry {
                    Value::Object(entry) => Some((index, entry)),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        }
    } else {
        vec![(0, root)]
    }
}

fn local<I: JSCalendarId, B: JSCalendarId>(
    obj: &JSMap<'_, I, B>,
    property: JSCalendarProperty<I>,
) -> Option<civil::DateTime> {
    match obj.get(&Key::Property(property))? {
        Value::Element(JSCalendarValue::DateTime(dt)) => dt.to_naive_date_time(),
        _ => None,
    }
}

fn time_zone<I: JSCalendarId, B: JSCalendarId>(obj: &JSMap<'_, I, B>) -> Option<Tz> {
    match obj.get(&Key::Property(JSCalendarProperty::TimeZone))? {
        Value::Str(name) => Tz::from_str(name).ok(),
        _ => None,
    }
}

/// How an entry's instances are placed: the date-time the recurrence set is
/// anchored at (`start`, or `due` for a Task without `start`), and how long
/// each instance lasts.
struct Anchor {
    local: civil::DateTime,
    tz: Tz,
    /// The length of an instance: from `duration`, from `start` to `due`, or
    /// the default for a start without an end (RFC 5545, Section 3.6.1;
    /// RFC 4791, Section 9.9).
    length: Length,
    /// The length of an instance without `duration` or `due`: 1 day for a
    /// date, 0 for a date-time.
    default_length: Length,
    /// For a Task with `start` and `due`: the local `due`.
    due: Option<civil::DateTime>,
    is_date: bool,
    overlap: Overlap,
}

impl Anchor {
    /// The length from `start` to `due`: "the same exact duration" for
    /// date-times (RFC 5545, Section 3.8.5.3), nominal days between dates.
    fn between(tz: Tz, is_date: bool, start: civil::DateTime, due: civil::DateTime) -> Length {
        if !is_date
            && let (Some(start), Some(due)) =
                (tz.from_local_datetime(start), tz.from_local_datetime(due))
        {
            Length::exact(start.duration_until(&due))
        } else {
            Length::between_dates(start, due)
        }
    }
}

impl Anchor {
    /// The anchor of an Event or Task, as the iCalendar conversion and
    /// expansion would place it.
    fn of<I: JSCalendarId, B: JSCalendarId>(
        entry: &JSMap<'_, I, B>,
        is_task: bool,
        default_tz: Tz,
    ) -> Result<Option<Self>, CalendarErrorType> {
        let tz = time_zone(entry).unwrap_or(default_tz);
        let is_date = is_date_only(entry, true);
        let start = local(entry, JSCalendarProperty::Start);
        let due = local(entry, JSCalendarProperty::Due).filter(|_| is_task);
        let default_length = if is_date {
            Length::ONE_DAY
        } else {
            Length::ZERO
        };
        Ok(Some(match (start, due) {
            (Some(start), Some(due)) => Anchor {
                local: start,
                tz,
                length: Anchor::between(tz, is_date, start, due),
                default_length,
                due: Some(due),
                is_date,
                overlap: Overlap::Interval,
            },
            (Some(start), None) => Anchor {
                local: start,
                tz,
                length: duration(entry).unwrap_or(default_length),
                default_length,
                due: None,
                is_date,
                overlap: Overlap::Interval,
            },
            // A Task with only `due` is the instant of its due date-time.
            (None, Some(due)) => Anchor {
                local: due,
                tz,
                length: Length::ZERO,
                default_length,
                due: None,
                is_date,
                overlap: Overlap::TodoDue,
            },
            (None, None) if is_task => return Ok(None),
            (None, None) => return Err(CalendarErrorType::MissingDtStart),
        }))
    }
}

fn duration<I: JSCalendarId, B: JSCalendarId>(obj: &JSMap<'_, I, B>) -> Option<Length> {
    match obj.get(&Key::Property(JSCalendarProperty::Duration))? {
        Value::Element(JSCalendarValue::Duration(duration)) => Some(Length::of(duration)),
        _ => None,
    }
}

/// An instance of an entry, as [`expand_entry`] emits it.
struct Placed {
    recurrence_id: Option<JSCalendarDateTime>,
    start: ZonedDateTime,
    end: ZonedDateTime,
    /// Whether the instance has a patch that can be applied.
    patched: bool,
}

/// Expands one entry, calling `emit` with each instance. An error that stops
/// the whole entry is returned; others are pushed to `errors`.
fn expand_entry<I: JSCalendarId, B: JSCalendarId>(
    index: usize,
    entry: &JSMap<'_, I, B>,
    default_tz: Tz,
    window: Window,
    limit: &mut usize,
    errors: &mut Vec<JSCalendarExpandError>,
    mut emit: impl FnMut(Placed),
) -> Result<(), CalendarErrorType> {
    let is_task = match object_type(entry) {
        Some(JSCalendarType::Event) => false,
        Some(JSCalendarType::Task) => true,
        _ => return Ok(()),
    };
    let Some(anchor) = Anchor::of(entry, is_task, default_tz)? else {
        return Ok(());
    };
    let first = anchor
        .tz
        .from_local_datetime(anchor.local)
        .ok_or(CalendarErrorType::InvalidDtStart)?;

    // recurrenceOverrides, by the instant of the recurrence id: a key is a
    // local date-time, and in a daylight saving gap 02:30 and 03:30 are the
    // same instance (RFC 5545, Section 3.3.5). A key whose patch is
    // `excluded` removes that instance; every other key is an instance.
    let mut patches = AHashMap::new();
    let mut excluded = AHashSet::new();
    let mut extra = Vec::new();
    if let Some(Value::Object(overrides)) =
        entry.get(&Key::Property(JSCalendarProperty::RecurrenceOverrides))
    {
        for (key, patch) in overrides.iter() {
            let (Key::Property(JSCalendarProperty::DateTime(rid)), Value::Object(patch)) =
                (key, patch)
            else {
                continue;
            };
            let Some(local) = rid.to_naive_date_time() else {
                continue;
            };
            let Some(start) = anchor.tz.from_local_datetime(local) else {
                continue;
            };
            if matches!(
                patch.get(&Key::Property(JSCalendarProperty::Excluded)),
                Some(Value::Bool(true))
            ) {
                excluded.insert(start.timestamp());
                continue;
            }
            patches.insert(start.timestamp(), (*rid, patch));
            extra.push(Candidate {
                start,
                local: Some(local),
                end: None,
            });
        }
    }
    extra.sort_by_key(|candidate| candidate.start.timestamp());

    let rule = match entry.get(&Key::Property(JSCalendarProperty::RecurrenceRule)) {
        Some(Value::Object(rule)) => {
            // Without its limit or a filter the rule would generate other
            // instances.
            let mut invalid = None;
            let rule = recurrence_rule(rule, anchor.tz, anchor.is_date, |key, value| {
                if invalid.is_none()
                    && matches!(
                        key,
                        JSCalendarProperty::Count
                            | JSCalendarProperty::Interval
                            | JSCalendarProperty::ByDay
                            | JSCalendarProperty::ByHour
                            | JSCalendarProperty::ByMinute
                            | JSCalendarProperty::ByMonth
                            | JSCalendarProperty::ByMonthDay
                            | JSCalendarProperty::BySecond
                            | JSCalendarProperty::BySetPosition
                            | JSCalendarProperty::ByWeekNo
                            | JSCalendarProperty::ByYearDay
                    )
                    && !value.is_null()
                {
                    invalid = Some(ValidationError::InvalidFieldValue {
                        field: key.to_cow().into_owned(),
                        value: value.to_string(),
                    });
                }
            });
            match invalid {
                Some(invalid) => Some(Err(RRuleError::from(invalid).into())),
                None => RRule::from_ical(&rule).map(Ok),
            }
        }
        _ => None,
    };
    let recurs = rule.is_some() || !patches.is_empty() || !excluded.is_empty();
    let rule = rule.map(|rule: Result<_, CalendarErrorType>| {
        rule.and_then(|rule| rule_instances(rule, anchor.local, anchor.tz, false))
    });
    let rule = match rule {
        Some(Ok(rule)) => Some(rule),
        Some(Err(error)) => {
            // The rule is unusable; the start and the overrides still define
            // instances.
            errors.push(JSCalendarExpandError {
                entry: Some(index),
                error: error.into(),
            });
            None
        }
        None => None,
    };

    // A patched start can move an instance from after the range into it, so
    // iteration continues until no patch could.
    let lookahead = patches
        .iter()
        .filter_map(|(_, (rid, patch))| {
            let start = local(patch, JSCalendarProperty::Start)?;
            Some(rid.to_naive_date_time()?.duration_until(start).abs())
        })
        .max()
        .unwrap_or(SignedDuration::ZERO);
    let bounds = Bounds {
        stop: window.end.checked_add(lookahead).unwrap_or(Timestamp::MAX),
        // The rule need not generate the instances that end before the
        // range: an instance with a patch, which may be anywhere, is also
        // generated by its key, at the same instant in the same time zone.
        skip: anchor
            .length
            .at_most()
            .and_then(|longest| window.rule_start(SignedDuration::ZERO, longest, anchor.overlap))
            .map(|from| (from, Vec::new())),
    };

    let abandoned = Series {
        rule,
        lone: Some(Candidate {
            start: first,
            local: Some(anchor.local),
            end: None,
        }),
        extra: extra.into_iter(),
    }
    // As in iCalendar expansion, `limit` caps the instances of recurring
    // entries.
    .expand(bounds, recurs.then_some(limit), |candidate| {
        let original = candidate.start;
        if excluded.contains(&original.timestamp()) {
            return false;
        }
        // The recurrence id is the key of the instance's patch, else the local
        // date-time the rule generated.
        let (rid, patch) = match patches.get(&original.timestamp()) {
            Some((rid, patch)) => (*rid, Some(*patch)),
            None => {
                let local = candidate
                    .local
                    .and_then(|local| jiff::tz::TimeZone::UTC.to_timestamp(local).ok())
                    .map_or_else(|| original.to_naive_timestamp(), |local| local.as_second());
                (JSCalendarDateTime::new(local, true), None)
            }
        };
        let Some(rid_local) = rid.to_naive_date_time() else {
            return false;
        };
        let Some((start, end)) = placement(&anchor, &original, rid_local, patch) else {
            return false;
        };
        let Some(end) = end.end_of(&start) else {
            return false;
        };
        let event = CalendarEvent::new(0, start, TimeOrDelta::Time(end));
        if !window.contains(&event, anchor.overlap) {
            return false;
        }

        // A patch that cannot be applied is left out of the instance.
        let error = patch.and_then(|patch| patch::occurrence_patch_error(entry, patch));
        let patched = patch.is_some() && error.is_none();
        if let Some(error) = error {
            errors.push(JSCalendarExpandError {
                entry: Some(index),
                error: error.into(),
            });
        }
        if let Some(event) = event.try_into_date_time() {
            emit(Placed {
                recurrence_id: recurs.then_some(rid),
                start: event.start,
                end: event.end,
                patched,
            });
        }
        true
    });

    if abandoned {
        errors.push(JSCalendarExpandError {
            entry: Some(index),
            error: CalendarErrorType::RRuleSearchAbandoned.into(),
        });
    }
    Ok(())
}

/// The start and length of the occurrence at `original`, read from its patch
/// without building the occurrence: a patched `start` (in a patched
/// `timeZone`), and a patched `duration` or `due`.
fn placement<I: JSCalendarId, B: JSCalendarId>(
    anchor: &Anchor,
    original: &ZonedDateTime,
    rid: civil::DateTime,
    patch: Option<&JSMap<'_, I, B>>,
) -> Option<(ZonedDateTime, Length)> {
    let Some(patch) = patch else {
        return Some((original.clone(), anchor.length));
    };
    let tz = time_zone(patch).unwrap_or(anchor.tz);
    let start_property = if anchor.overlap == Overlap::TodoDue {
        JSCalendarProperty::Due
    } else {
        JSCalendarProperty::Start
    };
    let start_local = local(patch, start_property).unwrap_or(rid);
    let start = if start_local == rid && tz == anchor.tz {
        original.clone()
    } else {
        tz.from_local_datetime(start_local)?
    };

    let length = if anchor.overlap == Overlap::TodoDue {
        Length::ZERO
    } else if let Some(due) = anchor.due {
        // The due date-time shifts with the recurrence id unless patched.
        let due = local(patch, JSCalendarProperty::Due).unwrap_or_else(|| {
            due.checked_add(anchor.local.duration_until(rid))
                .unwrap_or(due)
        });
        Anchor::between(tz, anchor.is_date, start_local, due)
    } else {
        match patch.get(&Key::Property(JSCalendarProperty::Duration)) {
            Some(Value::Element(JSCalendarValue::Duration(duration))) => Length::of(duration),
            Some(Value::Null) => anchor.default_length,
            _ => anchor.length,
        }
    };
    Some((start, length))
}
