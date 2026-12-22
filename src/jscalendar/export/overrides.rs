/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! `recurrenceOverrides`: RDATE, EXDATE and the components of the
//! occurrences that differ from the series.

use super::{
    Input, JSKey, JSMap, Output,
    convert::{Context, convert_object},
};
use crate::json::{Key, Map, Value};
use crate::{
    icalendar::*,
    jscalendar::{
        JSCalendarDateTime, JSCalendarId, JSCalendarPrivacy, JSCalendarProperty, JSCalendarValue,
        patch, upgrade::V1_RECURRENCE_RULES,
    },
};
use jiff::ZonedDateTime;
use std::borrow::Cow;

/// The main object as the base of its recurrence overrides: everything except
/// the properties that cannot be patched in an override (jscalendarbis,
/// Section 3.3.4) and the 1.0 recurrence rules.
pub(super) fn override_base<'x, I: JSCalendarId, B: JSCalendarId>(
    members: &JSMap<'x, I, B>,
) -> JSMap<'x, I, B> {
    Map::from(
        members
            .iter()
            .filter(|(key, _)| match key {
                Key::Property(property) => !property.is_forbidden_override_patch(),
                key => !key.with_str(|key| V1_RECURRENCE_RULES.contains(&key)),
            })
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect::<Vec<_>>(),
    )
}

/// Removes from each patch what an override cannot patch (jscalendarbis,
/// Section 3.3.4). A `privacy` raises `privacy`, that of the series, instead;
/// a patch that is left empty becomes null.
pub(super) fn filter_override_patches<I: JSCalendarId, B: JSCalendarId>(
    overrides: &mut JSMap<'_, I, B>,
    privacy: &mut Option<JSCalendarPrivacy>,
) {
    for (_, value) in overrides.as_mut_vec().iter_mut() {
        let Value::Object(obj) = value else {
            continue;
        };

        let patch_count = obj.len();
        obj.as_mut_vec().retain(|(key, value)| match key {
            Key::Property(JSCalendarProperty::Pointer(pointer)) => {
                !JSCalendarProperty::is_forbidden_override_pointer(pointer)
            }
            Key::Property(JSCalendarProperty::Privacy) => {
                let override_privacy = match value {
                    Value::Element(JSCalendarValue::Privacy(value)) => *value,
                    _ => JSCalendarPrivacy::Private,
                };
                if override_privacy > privacy.unwrap_or(JSCalendarPrivacy::Public) {
                    *privacy = Some(override_privacy);
                }
                false
            }
            Key::Property(property) => !property.is_forbidden_override_patch(),
            _ => true,
        });
        if obj.is_empty() && patch_count > 0 {
            *value = Value::Null;
        }
    }
}

/// The recurrence ids that convert to values of one RDATE and one EXDATE.
#[derive(Default)]
struct Dates {
    rdates: Vec<ZonedDateTime>,
    exdates: Vec<ZonedDateTime>,
}

impl<'x, I: JSCalendarId, B: JSCalendarId> Context<'x, I, B> {
    /// Converts `recurrenceOverrides`: an override without a patch to an
    /// RDATE, an excluded one to an EXDATE, and any other to the component
    /// of its occurrence, which is `base` with the patch applied.
    pub(super) fn convert_overrides(
        &mut self,
        out: &mut Output<'_>,
        mut parent: Option<&mut ICalendarComponent>,
        overrides: JSMap<'x, I, B>,
        base: Option<&JSMap<'x, I, B>>,
    ) {
        let mut dates = Dates::default();

        for (key, value) in overrides.into_vec() {
            let pointer = self.pointer_of(&JSCalendarProperty::RecurrenceOverrides, &key);
            let (Key::Property(JSCalendarProperty::DateTime(recurrence_id)), Value::Object(patch)) =
                (key, value)
            else {
                continue;
            };
            let Some(dt) = recurrence_id
                .to_naive_date_time()
                .and_then(|dt| self.tz.unwrap_or_default().from_local_datetime(dt))
            else {
                continue;
            };
            self.convert_override(
                out,
                parent.as_deref_mut(),
                (recurrence_id, dt),
                patch,
                base,
                pointer,
                &mut dates,
            );
        }

        for (property, values) in [
            (ICalendarProperty::Rdate, dates.rdates),
            (ICalendarProperty::Exdate, dates.exdates),
        ] {
            if !values.is_empty() {
                self.component
                    .entries
                    .push(ICalendarEntry::new(property).with_dates(values, self.is_date));
            }
        }
    }

    /// Converts the override of the occurrence at `recurrence_id`, the key
    /// of the override and the date-time it is in the time zone of the
    /// series.
    #[allow(clippy::too_many_arguments)]
    fn convert_override(
        &mut self,
        out: &mut Output<'_>,
        parent: Option<&mut ICalendarComponent>,
        recurrence_id: (JSCalendarDateTime, ZonedDateTime),
        patch: JSMap<'x, I, B>,
        base: Option<&JSMap<'x, I, B>>,
        pointer: Option<String>,
        dates: &mut Dates,
    ) {
        let (key, dt) = recurrence_id;
        let path = [
            JSCalendarProperty::RecurrenceOverrides,
            JSCalendarProperty::DateTime(key),
        ];
        // An RDATE or EXDATE with parameters of its own is a property of
        // its own.
        let has_converted = self
            .ical_component
            .as_ref()
            .is_some_and(|component| component.has_converted(&path));
        let period = match patch.get(&Key::Property(JSCalendarProperty::Duration)) {
            Some(Value::Element(JSCalendarValue::Duration(duration)))
                if has_converted && patch.len() == 1 =>
            {
                Some(duration.clone())
            }
            _ => None,
        };

        if let Some(duration) = period {
            // RDATE with value type PERIOD
            let mut entry = ICalendarEntry::new(ICalendarProperty::Rdate)
                .restore_converted(&path, &mut self.ical_component)
                .with_period(dt, duration);
            entry.name = ICalendarProperty::Rdate;
            self.component.entries.push(entry);
        } else if !patch.is_empty()
            && !patch.contains_key_value(
                &Key::Property(JSCalendarProperty::Excluded),
                &Value::Bool(true),
            )
        {
            self.convert_occurrence(out, parent, (key, dt), patch, base, pointer);
        } else {
            let (property, values) = if patch.is_empty() {
                (ICalendarProperty::Rdate, &mut dates.rdates)
            } else {
                (ICalendarProperty::Exdate, &mut dates.exdates)
            };
            if has_converted {
                self.component.entries.push(
                    ICalendarEntry::new(property)
                        .restore_converted(&path, &mut self.ical_component)
                        .with_date(dt, self.is_date),
                );
            } else {
                values.push(dt);
            }
        }
    }

    /// Converts the occurrence at `recurrence_id` that `patch` changes to a
    /// component of its own, next to the component of the series.
    fn convert_occurrence(
        &mut self,
        out: &mut Output<'_>,
        parent: Option<&mut ICalendarComponent>,
        recurrence_id: (JSCalendarDateTime, ZonedDateTime),
        mut patch: JSMap<'x, I, B>,
        base: Option<&JSMap<'x, I, B>>,
        pointer: Option<String>,
    ) {
        let (key, dt) = recurrence_id;
        if let Some(base) = base {
            let (instance, error) = patch::occurrence(base, Some(key), Some(&patch));
            if error.is_some() {
                // The occurrence is converted without the invalid patch,
                // which is kept as is so that it survives a round trip.
                self.component.insert_jsprop(
                    &[
                        JSCalendarProperty::<I>::RecurrenceOverrides.to_cow(),
                        Cow::Owned(key.to_rfc3339()),
                    ],
                    &Value::Object(patch),
                );
            }
            patch = instance;
        }
        let mut occurrence = patch;
        if let Some(privacy) = self.privacy {
            occurrence.insert_unchecked(
                Key::Property(JSCalendarProperty::Privacy),
                Value::Element(JSCalendarValue::Privacy(privacy)),
            );
        }
        if let Some(address) = &self.organizer.address
            && has_participant_with_address(&occurrence, address)
        {
            occurrence.insert_unchecked(
                Key::Property(JSCalendarProperty::OrganizerCalendarAddress),
                Value::Str(address.clone()),
            );
            if let Some(sent_by) = &self.organizer.sent_by {
                occurrence.insert_unchecked(
                    Key::Property(JSCalendarProperty::SentBy),
                    Value::Str(sent_by.clone()),
                );
            }
        }
        convert_object(
            out,
            Input {
                members: occurrence,
                default_component_type: self.component.component_type.clone(),
                pointer,
                uid: self.uid.as_deref(),
                tz: self.tz,
                tz_end: self.tz_end,
                tz_rid: self.tz_rid,
                recurrence_id: Some(dt),
                is_date: self.is_date,
            },
            parent,
        );
    }
}

/// Whether a Participant of `object` has the calendar address `address`.
fn has_participant_with_address<I: JSCalendarId, B: JSCalendarId>(
    object: &JSMap<'_, I, B>,
    address: &str,
) -> bool {
    let calendar_address: JSKey<'_, I> = Key::Property(JSCalendarProperty::CalendarAddress);
    object
        .get(&Key::Property(JSCalendarProperty::Participants))
        .and_then(Value::as_object)
        .is_some_and(|participants| {
            participants.iter().any(|(_, participant)| {
                matches!(
                    participant
                        .as_object()
                        .and_then(|participant| participant.get(&calendar_address)),
                    Some(Value::Str(participant_address)) if participant_address == address
                )
            })
        })
}
