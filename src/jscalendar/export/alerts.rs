/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! `alerts`, to VALARM components.

use super::{JSKey, JSMap, Output, convert::Context, ical_component::ICalComponent};
use crate::json::{Key, Value};
use crate::{
    common::PartialDateTime,
    icalendar::*,
    jscalendar::{JSCalendarId, JSCalendarProperty, JSCalendarType, JSCalendarValue},
};

impl<'x, I: JSCalendarId, B: JSCalendarId> Context<'x, I, B> {
    pub(super) fn convert_alerts(&mut self, out: &mut Output<'_>, alerts: JSMap<'x, I, B>) {
        let mut components = Vec::new();
        let mut has_related_to = false;

        for (id, alert) in alerts.into_vec() {
            let Value::Object(alert) = alert else {
                continue;
            };
            let pointer = self.pointer_of(&JSCalendarProperty::Alerts, &id);
            let (component, related) = convert_alert(out, &id, alert);
            has_related_to |= related;
            if let Some(component) = component {
                components.push((component, pointer));
            }
        }

        // A RELATED-TO of an alarm has the UID of the alarm it relates to,
        // and `relatedTo` of an Alert the id of that Alert.
        let uids: Vec<(String, String)> = if has_related_to {
            components
                .iter()
                .filter_map(|(alert, _)| {
                    Some((alert.jsid()?.to_string(), alert.uid()?.to_string()))
                })
                .collect()
        } else {
            Vec::new()
        };
        for (mut component, pointer) in components {
            if has_related_to {
                for related_to in component.properties_mut(&ICalendarProperty::RelatedTo) {
                    if let Some(ICalendarValue::Text(related_to)) = related_to.values.first_mut()
                        && let Some((_, uid)) = uids.iter().find(|(jsid, _)| jsid == related_to)
                    {
                        *related_to = uid.clone();
                    }
                }
            }
            let id = out.push(component, pointer);
            self.component.component_ids.push(id);
        }
    }
}

/// Converts the Alert `id` to a VALARM, if anything of it converts, and
/// returns whether it has `relatedTo`.
fn convert_alert<'x, I: JSCalendarId, B: JSCalendarId>(
    out: &mut Output<'_>,
    id: &JSKey<'x, I>,
    mut alert: JSMap<'x, I, B>,
) -> (Option<ICalendarComponent>, bool) {
    let mut ical_component = ICalComponent::take_from(&mut alert);
    let mut component = ICalendarComponent::new(ICalendarComponentType::VAlarm);
    let mut has_related_to = false;

    for (member, value) in alert.into_vec() {
        match (member, value) {
            (Key::Property(JSCalendarProperty::Type | JSCalendarProperty::ICalendar), _) => {}
            (
                Key::Property(JSCalendarProperty::Acknowledged),
                Value::Element(JSCalendarValue::DateTime(dt)),
            ) => {
                component.entries.push(
                    ICalendarEntry::new(ICalendarProperty::Acknowledged)
                        .with_value(PartialDateTime::from_utc_timestamp(dt.timestamp))
                        .restore_converted(
                            &[JSCalendarProperty::Acknowledged],
                            &mut ical_component,
                        ),
                );
            }
            (
                Key::Property(JSCalendarProperty::Action),
                Value::Element(JSCalendarValue::AlertAction(action)),
            ) => {
                component.entries.push(
                    ICalendarEntry::new(ICalendarProperty::Action)
                        .with_value(ICalendarValue::Action(action.into()))
                        .restore_converted(&[JSCalendarProperty::Action], &mut ical_component),
                );
            }
            (Key::Property(JSCalendarProperty::RelatedTo), Value::Object(relations)) => {
                has_related_to = true;
                component.add_relations(relations, &mut ical_component);
            }
            (Key::Property(JSCalendarProperty::Trigger), Value::Object(trigger))
                if is_unknown_trigger(&trigger) =>
            {
                // An UnknownTrigger, which implementations
                // "MUST preserve" (draft-ietf-calext-
                // jscalendarbis, Section 3.5.1), has no
                // TRIGGER. Keep it whole, with its "@type".
                component.insert_jsprop(
                    &[JSCalendarProperty::Trigger::<I>.to_cow()],
                    &Value::Object(trigger),
                );
            }
            (Key::Property(JSCalendarProperty::Trigger), Value::Object(trigger)) => {
                add_trigger(&mut component, trigger, &mut ical_component);
            }
            (member, value) => {
                component.insert_jsprop(&[member.to_cow()], &value);
            }
        }
    }

    if let Some(ical_component) = ical_component {
        component = ical_component.restore_unconverted(component, out.ical);
    }

    if component.entries.is_empty() {
        return (None, has_related_to);
    }
    component
        .entries
        .push(ICalendarEntry::new(ICalendarProperty::Jsid).with_value(id.to_cow().into_owned()));
    (Some(component), has_related_to)
}

/// Converts an AbsoluteTrigger or OffsetTrigger to TRIGGER.
fn add_trigger<I: JSCalendarId, B: JSCalendarId>(
    component: &mut ICalendarComponent,
    trigger: JSMap<'_, I, B>,
    ical_component: &mut Option<ICalComponent<'_, I, B>>,
) {
    let mut offset = None;
    let mut relative_to = None;
    let mut when = None;

    for (member, value) in trigger.into_vec() {
        match (member, value) {
            (
                Key::Property(JSCalendarProperty::Offset),
                Value::Element(JSCalendarValue::Duration(value)),
            ) => {
                offset = Some(value);
            }
            (
                Key::Property(JSCalendarProperty::RelativeTo),
                Value::Element(JSCalendarValue::RelativeTo(value)),
            ) => {
                relative_to = Some(value);
            }
            (
                Key::Property(JSCalendarProperty::When),
                Value::Element(JSCalendarValue::DateTime(value)),
            ) => {
                when = Some(value);
            }
            (Key::Property(JSCalendarProperty::Type), _) => {}
            (member, value) => {
                component.insert_jsprop(
                    &[JSCalendarProperty::Trigger::<I>.to_cow(), member.to_cow()],
                    &value,
                );
            }
        }
    }

    if let Some(when) = when {
        component.entries.push(
            ICalendarEntry::new(ICalendarProperty::Trigger)
                .with_param(ICalendarParameter::value(ICalendarValueType::DateTime))
                .with_value(PartialDateTime::from_utc_timestamp(when.timestamp))
                .restore_converted(
                    &[JSCalendarProperty::Trigger, JSCalendarProperty::When],
                    ical_component,
                ),
        );
    } else if let Some(offset) = offset {
        component.entries.push(
            ICalendarEntry::new(ICalendarProperty::Trigger)
                .with_param_opt(relative_to.map(|relative_to| {
                    ICalendarParameter::related(ICalendarRelated::from(relative_to))
                }))
                .with_value(offset)
                .restore_converted(
                    &[JSCalendarProperty::Trigger, JSCalendarProperty::Offset],
                    ical_component,
                ),
        );
    }
}

/// Whether an alert trigger is an UnknownTrigger: its "@type" is set to
/// something other than "OffsetTrigger" or "AbsoluteTrigger"
/// (draft-ietf-calext-jscalendarbis, Section 3.5.1).
fn is_unknown_trigger<I: JSCalendarId, B: JSCalendarId>(trigger: &JSMap<'_, I, B>) -> bool {
    match trigger.get(&Key::Property(JSCalendarProperty::Type)) {
        None => false,
        Some(Value::Element(JSCalendarValue::Type(
            JSCalendarType::OffsetTrigger | JSCalendarType::AbsoluteTrigger,
        ))) => false,
        Some(_) => true,
    }
}
