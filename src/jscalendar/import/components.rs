/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The components in a component: the entries of a group and their
//! recurrence overrides, participants, locations and alerts, and the
//! components that have no JSCalendar counterpart.

use crate::{
    common::jcal::encode::entry_to_jcal,
    common::{
        jsprop::with_object,
        timezone::{TzTimestamp, ZonedTz},
    },
    diagnostic::{Diagnostic, DiagnosticKind, Location},
    error::ConvertError,
    icalendar::{ICalendarComponentType, ICalendarProperty, ICalendarValue},
    jscalendar::{
        JSCalendarDateTime, JSCalendarId, JSCalendarProperty,
        import::{
            JSMap, JSValue, State, convert::Converter, state::OverridePatch, time::local_timestamp,
        },
        patch,
    },
    json::{Key, Value},
};
use std::{borrow::Cow, iter::Peekable, vec::IntoIter};

/// The components in a component that are not converted with it.
pub(super) struct Children<I: JSCalendarId, B: JSCalendarId> {
    /// The converted VEVENT and VTODO components of a VCALENDAR.
    pub(super) entries: Vec<State<I, B>>,
    /// The VALARM components and the id of each one's Alert.
    pub(super) alarms: Vec<(u32, Cow<'static, str>)>,
    /// Whether a VALARM has a RELATED-TO.
    pub(super) alarm_with_related: bool,
    /// The components that have no JSCalendar counterpart.
    pub(super) unsupported: Vec<u32>,
    pub(super) has_locations: bool,
}

/// The entries of a group.
pub(super) enum Bundle<I: JSCalendarId, B: JSCalendarId> {
    /// The first one, when only that is asked for.
    First(Box<State<I, B>>),
    Entries(Vec<JSValue<I, B>>),
}

impl Converter<'_> {
    /// Converts the participants and locations in a component into `state`,
    /// and sorts the other components by what is to be done with them.
    pub(super) fn subcomponents<I: JSCalendarId, B: JSCalendarId>(
        &mut self,
        state: &mut State<I, B>,
        component_ids: Vec<u32>,
    ) -> Result<Children<I, B>, ConvertError> {
        let mut children = Children {
            entries: Vec::new(),
            alarms: Vec::new(),
            alarm_with_related: false,
            unsupported: Vec::new(),
            has_locations: false,
        };
        // The UID of each alarm that has one, and the id of its Alert.
        let mut alarm_uids = Vec::new();

        for component_id in component_ids {
            let Some(component) = self.ical.components.get_mut(component_id as usize) else {
                return Err(ConvertError::MissingComponent(component_id));
            };
            match (&state.component_type, &component.component_type) {
                (
                    ICalendarComponentType::VCalendar,
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                ) => {
                    children.entries.push(self.component(component_id)?);
                }
                (
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                    component_type @ (ICalendarComponentType::Participant
                    | ICalendarComponentType::VLocation),
                ) => {
                    let property = if *component_type == ICalendarComponentType::VLocation {
                        children.has_locations = true;
                        JSCalendarProperty::Locations
                    } else {
                        JSCalendarProperty::Participants
                    };
                    let mut subcomponent_state = self.component(component_id)?;
                    let jsid = subcomponent_state.jsid.take();
                    let subcomponent = subcomponent_state.into_object(&mut self.report);
                    state.insert_named(property, jsid, subcomponent);
                }
                (
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                    ICalendarComponentType::VAlarm,
                ) => {
                    let mut jsid = None;

                    for entry in &mut component.entries {
                        match &entry.name {
                            ICalendarProperty::RelatedTo => {
                                children.alarm_with_related = true;
                            }
                            ICalendarProperty::Jsid => {
                                jsid = std::mem::take(&mut entry.values)
                                    .pop()
                                    .and_then(|v| v.into_text());
                            }
                            _ => {}
                        }
                    }
                    let jsid = jsid
                        .unwrap_or_else(|| Cow::Owned(format!("k{}", children.alarms.len() + 1)));
                    if let Some(uid) = component.uid() {
                        alarm_uids.push((uid.to_string(), jsid.clone()));
                    }
                    children.alarms.push((component_id, jsid));
                }
                _ => {
                    if let Some(report) = &mut self.report {
                        report.push(Diagnostic::new(
                            Location::ICalendar {
                                component: component_id,
                                entry: None,
                            },
                            component.component_type.as_str(),
                            DiagnosticKind::NotConverted,
                        ));
                    }
                    children.unsupported.push(component_id);
                }
            }
        }

        if children.alarm_with_related {
            self.relate_alarms(&children.alarms, &alarm_uids);
        }
        Ok(children)
    }

    /// Replaces the UID of an alarm in the RELATED-TO of each alarm with
    /// the id of that alarm's Alert.
    fn relate_alarms(
        &mut self,
        alarms: &[(u32, Cow<'static, str>)],
        alarm_uids: &[(String, Cow<'static, str>)],
    ) {
        for (component_id, _) in alarms {
            let Some(alarm) = self.ical.components.get_mut(*component_id as usize) else {
                continue;
            };
            for entry in &mut alarm.entries {
                if matches!(entry.name, ICalendarProperty::RelatedTo) {
                    for value in &mut entry.values {
                        if let Some((_, jsid)) = value
                            .as_text()
                            .and_then(|uid| alarm_uids.iter().find(|(u, _)| u == uid))
                        {
                            *value = ICalendarValue::Text(jsid.to_string());
                        }
                    }
                }
            }
        }
    }

    /// Converts the alarms of a component into the `alerts` of `state`.
    pub(super) fn alarms<I: JSCalendarId, B: JSCalendarId>(
        &mut self,
        state: &mut State<I, B>,
        alarms: Vec<(u32, Cow<'static, str>)>,
    ) -> Result<(), ConvertError> {
        for (component_id, jsid) in alarms {
            let alert = self.component(component_id)?.into_object(&mut self.report);
            state.with_object(JSCalendarProperty::Alerts, |alerts| {
                alerts.insert_unchecked(Key::from(jsid), alert);
            });
        }
        Ok(())
    }

    /// The entries of a group as objects: each main component with the
    /// components that override its occurrences, then the ones without a
    /// main component.
    pub(super) fn bundle_entries<I: JSCalendarId, B: JSCalendarId>(
        &mut self,
        mut components: Vec<State<I, B>>,
    ) -> Bundle<I, B> {
        let mut objects = Vec::with_capacity(components.len());

        // Order by UID placing the main components first
        components.sort_unstable_by(|a, b| match a.uid.cmp(&b.uid) {
            std::cmp::Ordering::Equal => a.recurrence_id.is_some().cmp(&b.recurrence_id.is_some()),
            other => other,
        });
        let mut components = components.into_iter().peekable();

        while let Some(mut component) = components.next() {
            let mut instances = Vec::new();

            if component.uid.is_some() && component.recurrence_id.is_none() {
                component = with_overrides(component, &mut components, &mut self.report);
            } else if component.uid.is_some() {
                while let Some(instance) = components.next_if(|next| next.uid == component.uid) {
                    instances.push(instance);
                }

                if let Some(privacy) = instances
                    .iter()
                    .filter_map(State::privacy)
                    .max()
                    .max(component.privacy())
                {
                    component.raise_privacy(privacy);
                    for instance in &mut instances {
                        instance.raise_privacy(privacy);
                    }
                }
            }

            if self.options.return_first {
                return Bundle::First(Box::new(component));
            }
            objects.push(component.into_object(&mut self.report));
            for instance in instances {
                objects.push(instance.into_object(&mut self.report));
            }
        }

        Bundle::Entries(objects)
    }

    /// The components that have no JSCalendar counterpart, and the ones in
    /// them, as jCal.
    pub(super) fn jcal_components<I: JSCalendarId, B: JSCalendarId>(
        &mut self,
        component_ids: Vec<u32>,
    ) -> Result<JSValue<I, B>, ConvertError> {
        let mut component_iter = component_ids.into_iter();
        // The open components: the siblings before each one, its name and
        // entries, and the siblings after it.
        let mut component_stack = Vec::with_capacity(4);
        let mut components = vec![];

        loop {
            if let Some(component_id) = component_iter.next() {
                let Some(component) = self.ical.components.get_mut(component_id as usize) else {
                    return Err(ConvertError::MissingComponent(component_id));
                };

                let entries = std::mem::take(&mut component.entries)
                    .into_iter()
                    .map(entry_to_jcal)
                    .collect::<Vec<_>>();
                let name = Value::Str(
                    std::mem::take(&mut component.component_type)
                        .into_string()
                        .to_ascii_lowercase()
                        .into(),
                );
                let children = std::mem::take(&mut component.component_ids);

                if children.is_empty() {
                    components.push(Value::Array(vec![
                        name,
                        Value::Array(entries),
                        Value::Array(vec![]),
                    ]));
                } else {
                    component_stack.push((
                        std::mem::take(&mut components),
                        name,
                        entries,
                        std::mem::replace(&mut component_iter, children.into_iter()),
                    ));
                }
            } else if let Some((mut siblings, name, entries, iter)) = component_stack.pop() {
                siblings.push(Value::Array(vec![
                    name,
                    Value::Array(entries),
                    Value::Array(components),
                ]));
                components = siblings;
                component_iter = iter;
            } else {
                break;
            }
        }

        Ok(Value::Array(components))
    }
}

/// A main component with its `recurrenceOverrides`: the components after it
/// that have its UID and a RECURRENCE-ID, each as its difference from the
/// main one.
fn with_overrides<I: JSCalendarId, B: JSCalendarId>(
    mut component: State<I, B>,
    components: &mut Peekable<IntoIter<State<I, B>>>,
    report: &mut Option<Vec<Diagnostic>>,
) -> State<I, B> {
    let mut privacy = component.privacy();
    let mut recurrences = Vec::new();
    let preserved = component.take_override_patches();

    while let Some(mut recurrence) =
        components.next_if(|r| r.uid == component.uid && r.recurrence_id.is_some())
    {
        let Some(recurrence_id) = recurrence.recurrence_id.take() else {
            continue;
        };
        let recurrence_id = match recurrence.recurrence_id_written.take() {
            Some((written, written_zone)) => local_timestamp(
                &recurrence_id,
                &written,
                written_zone,
                component.tz_start.unwrap_or_default(),
            ),
            None => recurrence_id
                .with_tz(component.tz_start.unwrap_or_default())
                .to_naive_timestamp(),
        };
        let _ = recurrence.uid.take();

        privacy = privacy.max(recurrence.privacy());
        recurrence.is_recurrence_instance = true;
        recurrence.remove_forbidden_override_patches();
        recurrences.push((recurrence_id, recurrence));
    }

    if let Some(privacy) = privacy {
        component.raise_privacy(privacy);
    }
    if recurrences.is_empty() && preserved.is_empty() {
        return component;
    }

    let component_type = component.component_type.clone();
    let mut main = component
        .into_object(report)
        .into_object()
        .unwrap_or_default();
    insert_overrides(&mut main, recurrences, preserved, report);
    State::from_object(component_type, main)
}

/// Sets the `recurrenceOverrides` of the converted main component `main`.
///
/// The PatchObject "transforms the converted main component into the
/// converted recurrence override" (draft-ietf-calext-jscalendar-icalendar,
/// Section 2.1.2), so each override is stored as its difference from the
/// converted main component.
fn insert_overrides<I: JSCalendarId, B: JSCalendarId>(
    main: &mut JSMap<I, B>,
    recurrences: Vec<(i64, State<I, B>)>,
    preserved: Vec<OverridePatch<I, B>>,
    report: &mut Option<Vec<Diagnostic>>,
) {
    // Shifted in place to each recurrence id in turn; the shift keeps
    // the distance from start to due, so it needs no copy.
    let mut base = override_base(main);
    with_object(
        main.insert_or_get_mut(
            Key::Property(JSCalendarProperty::RecurrenceOverrides),
            Value::new_object(),
        ),
        |overrides| {
            for (recurrence_id, recurrence) in recurrences {
                let recurrence_id = JSCalendarDateTime::new(recurrence_id, true);
                let instance = recurrence
                    .into_object(report)
                    .into_object()
                    .unwrap_or_default();
                patch::shift_to_recurrence_id(&mut base, recurrence_id);
                overrides.insert(
                    Key::Property(JSCalendarProperty::DateTime(recurrence_id)),
                    Value::Object(patch::diff(&base, &instance)),
                );
            }
            // A patch kept verbatim because it could not be applied when
            // converting to iCalendar takes precedence over the difference.
            for (key, patch) in preserved {
                overrides.insert(key, patch);
            }
        },
    );
}

/// The converted main component as the base of its recurrence overrides.
/// Properties an override cannot patch (jscalendarbis, Section 3.3.4) are left
/// out, so they don't appear as removed in the patch.
fn override_base<I: JSCalendarId, B: JSCalendarId>(main: &JSMap<I, B>) -> JSMap<I, B> {
    main.iter()
        .filter(|(key, _)| {
            !matches!(key, Key::Property(property) if property.is_forbidden_override_patch())
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}
