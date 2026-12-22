/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! `locations`, to LOCATION and GEO properties and VLOCATION components,
//! and `virtualLocations`, to CONFERENCE properties.

use super::{
    JSKey, JSMap, Output,
    convert::Context,
    ical_component::ICalComponent,
    links::{add_set_params, is_derived_id},
};
use crate::json::{Key, Value};
use crate::{
    icalendar::*,
    jscalendar::{JSCalendarId, JSCalendarProperty},
};
use std::borrow::Cow;

impl<'x, I: JSCalendarId, B: JSCalendarId> Context<'x, I, B> {
    pub(super) fn convert_locations(&mut self, out: &mut Output<'_>, locations: JSMap<'x, I, B>) {
        let has_multi_location = locations.len() > 1;
        for (id, location) in locations.into_vec() {
            if let Value::Object(location) = location {
                self.convert_location(out, id, location, has_multi_location);
            }
        }
    }

    /// Converts a Location: to a VLOCATION if it has more than LOCATION and
    /// GEO hold or is not the main one of several, and to those properties
    /// if it has no VLOCATION or is the main location.
    fn convert_location(
        &mut self,
        out: &mut Output<'_>,
        id: JSKey<'x, I>,
        mut location: JSMap<'x, I, B>,
        has_multi_location: bool,
    ) {
        let pointer = self.pointer_of(&JSCalendarProperty::Locations, &id);
        let mut ical_component = ICalComponent::take_from(&mut location);
        let is_main_location = self
            .main_location_id
            .as_ref()
            .is_some_and(|main| id.with_str(|id| main.as_ref() == id));
        let mut is_derived_key = false;
        let mut component = (ical_component
            .as_ref()
            .is_some_and(|v| v.name.is_location())
            || location.iter().any(|(k, v)| needs_component(k, v))
            || (has_multi_location && !is_main_location))
            .then_some(ICalendarComponent::new(ICalendarComponentType::VLocation));
        let jsid = |is_derived_key: bool| {
            (!is_derived_key).then(|| ICalendarParameter::jsid(id.clone().into_string()))
        };

        for (member, value) in location.into_vec() {
            match (member, value) {
                (Key::Property(JSCalendarProperty::LocationTypes), Value::Object(types)) => {
                    if let Some(component) = &mut component {
                        component.entries.push(
                            ICalendarEntry::new(ICalendarProperty::LocationType)
                                .restore_converted(
                                    &[JSCalendarProperty::LocationTypes],
                                    &mut ical_component,
                                )
                                .with_values(
                                    types
                                        .into_expanded_boolean_set()
                                        .map(|v| ICalendarValue::Text(v.into_string()))
                                        .collect(),
                                ),
                        );
                    }
                }
                (Key::Property(JSCalendarProperty::Name), Value::Str(text)) => {
                    is_derived_key |= is_derived_id(&id, text.as_ref());
                    // LOCATION has the name of a Location without a VLOCATION,
                    // and of the main location.
                    let (component_name, property_name) =
                        match (component.is_some(), is_main_location) {
                            (true, true) => (Some(text.to_string()), Some(text.into_owned())),
                            (true, false) => (Some(text.into_owned()), None),
                            (false, _) => (None, Some(text.into_owned())),
                        };

                    if let (Some(component), Some(name)) = (&mut component, component_name) {
                        component.entries.push(
                            ICalendarEntry::new(ICalendarProperty::Name)
                                .restore_converted(&[JSCalendarProperty::Name], &mut ical_component)
                                .with_value(name),
                        );
                    }
                    if let Some(name) = property_name {
                        // LOCATION is derived from the VLOCATION, if there is
                        // one, whatever DERIVED it was converted from.
                        let derived = component
                            .is_some()
                            .then(|| ICalendarParameter::derived(true));
                        let is_derived = derived.is_some();
                        let mut entry = ICalendarEntry::new(ICalendarProperty::Location)
                            .with_param_opt(jsid(is_derived_key))
                            .with_param_opt(derived)
                            .with_value(name)
                            .restore_converted(
                                &[JSCalendarProperty::Locations],
                                &mut self.ical_component,
                            );
                        if is_derived {
                            entry.params.retain(|param| {
                                param.name != ICalendarParameterName::Derived
                                    || matches!(param.value, ICalendarParameterValue::Bool(true))
                            });
                        }
                        self.component.entries.push(entry);
                    }
                }
                (Key::Property(JSCalendarProperty::Description), Value::Str(text)) => {
                    if let Some(component) = &mut component {
                        component.entries.push(
                            ICalendarEntry::new(ICalendarProperty::Description)
                                .restore_converted(
                                    &[JSCalendarProperty::Description],
                                    &mut ical_component,
                                )
                                .with_value(text.into_owned()),
                        );
                    }
                }
                (Key::Property(JSCalendarProperty::Coordinates), Value::Str(text)) => {
                    is_derived_key |= is_derived_id(&id, text.as_ref());
                    if let Some(component) = &mut component {
                        let entry = ICalendarEntry::new(ICalendarProperty::Coordinates)
                            .restore_converted(
                                &[JSCalendarProperty::Coordinates],
                                &mut ical_component,
                            );
                        component
                            .entries
                            .push(if entry.name == ICalendarProperty::Geo {
                                entry.with_values(parse_geo(text))
                            } else {
                                entry.with_value(Uri::parse(text.into_owned()))
                            });
                    } else {
                        self.component.entries.push(
                            ICalendarEntry::new(ICalendarProperty::Geo)
                                .with_param_opt(jsid(is_derived_key))
                                .with_values(parse_geo(text))
                                .restore_converted(
                                    &[JSCalendarProperty::Locations],
                                    &mut self.ical_component,
                                ),
                        );
                    }
                }
                (Key::Property(JSCalendarProperty::Links), Value::Object(links)) => {
                    if let Some(component) = &mut component {
                        component.add_links(links, &mut ical_component);
                    }
                }
                (Key::Property(JSCalendarProperty::Type | JSCalendarProperty::ICalendar), _) => {}
                (member, value) => {
                    if let Some(component) = &mut component {
                        component.insert_jsprop(&[member.to_cow()], &value);
                    } else {
                        self.component.insert_nested_jsprop(
                            &JSCalendarProperty::Locations,
                            &id,
                            &member,
                            &value,
                        );
                    }
                }
            }
        }

        if let Some(mut component) = component {
            if !is_derived_key {
                component.entries.push(
                    ICalendarEntry::new(ICalendarProperty::Jsid).with_value(id.into_string()),
                );
            }
            if let Some(ical_component) = ical_component {
                component = ical_component.restore_unconverted(component, out.ical);
            }
            let id = out.push(component, pointer);
            self.component.component_ids.push(id);
        }
    }

    /// Converts `virtualLocations` to CONFERENCE properties.
    pub(super) fn convert_virtual_locations(&mut self, locations: JSMap<'x, I, B>) {
        for (id, location) in locations.into_vec() {
            let mut entry = ICalendarEntry::new(ICalendarProperty::Conference);
            let mut is_derived_key = false;

            for (member, value) in location.into_expanded_object() {
                match (member, value) {
                    (Key::Property(JSCalendarProperty::Features), Value::Object(features)) => {
                        add_set_params(&mut entry, features, ICalendarParameter::feature, |key| {
                            match key {
                                JSCalendarProperty::VirtualLocationFeature(feature) => {
                                    Some(ICalendarParameterValue::Feature((*feature).into()))
                                }
                                _ => None,
                            }
                        });
                    }
                    (Key::Property(JSCalendarProperty::Name), Value::Str(text)) => {
                        entry
                            .params
                            .push(ICalendarParameter::label(text.into_owned()));
                    }
                    (Key::Property(JSCalendarProperty::Uri), Value::Str(text)) => {
                        is_derived_key = is_derived_id(&id, text.as_ref());
                        entry
                            .values
                            .push(ICalendarValue::Uri(Uri::parse(text.into_owned())));
                    }
                    (
                        Key::Property(JSCalendarProperty::Type | JSCalendarProperty::ICalendar),
                        _,
                    ) => {}
                    (member, value) => {
                        self.component.insert_nested_jsprop(
                            &JSCalendarProperty::VirtualLocations,
                            &id,
                            &member,
                            &value,
                        );
                    }
                }
            }

            if !is_derived_key {
                entry.add_param(ICalendarParameter::jsid(id.into_string()));
            }

            self.component.entries.push(entry.restore_converted(
                &[JSCalendarProperty::VirtualLocations],
                &mut self.ical_component,
            ));
        }
    }
}

/// Whether a member of a Location is one that LOCATION and GEO do not
/// hold, so that the Location converts to a VLOCATION.
fn needs_component<I: JSCalendarId, B: JSCalendarId>(
    member: &JSKey<'_, I>,
    value: &super::JSValue<'_, I, B>,
) -> bool {
    match (member, value) {
        (
            Key::Property(
                JSCalendarProperty::Links
                | JSCalendarProperty::LocationTypes
                | JSCalendarProperty::Description,
            ),
            _,
        ) => true,
        (Key::Property(JSCalendarProperty::Coordinates), Value::Str(uri)) => {
            uri.strip_prefix("geo:").is_none_or(|v| {
                !v.as_bytes()
                    .iter()
                    .all(|b| matches!(b, b'0'..=b'9' | b'.' | b',' | b'-'))
            })
        }
        _ => false,
    }
}

/// The two values of a GEO for a `geo:` URI of a latitude and a longitude,
/// and the URI itself otherwise.
fn parse_geo(text: Cow<'_, str>) -> Vec<ICalendarValue> {
    if let Some((a, b)) = text
        .strip_prefix("geo:")
        .and_then(|v| v.trim().split_once(','))
        .and_then(|(a, b)| {
            let a = a.parse::<f64>().ok()?;
            let b = b.parse::<f64>().ok()?;
            Some((a, b))
        })
    {
        vec![ICalendarValue::Float(a), ICalendarValue::Float(b)]
    } else {
        vec![ICalendarValue::Text(text.into_owned())]
    }
}
