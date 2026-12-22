/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! LOCATION, GEO and CONFERENCE, and the properties of a VLOCATION
//! component.

use crate::{
    icalendar::{ICalendarParameter, ICalendarParameterName, ICalendarValue},
    jscalendar::{
        JSCalendarId, JSCalendarProperty, JSCalendarType,
        import::{ComponentConverter, ConvertedTo, EntryState, Outcome, Values},
        uuid5,
    },
    json::{JsonPointer, Key, Value},
};

impl Values {
    /// The `geo:` URI of the first two values, if the first is a number.
    /// A GEO without a second one is at longitude 0.
    fn geo_uri(&mut self) -> Option<String> {
        let Some(ICalendarValue::Float(latitude)) = self.first else {
            return None;
        };
        let longitude = self
            .rest
            .next()
            .and_then(|v| v.as_float())
            .unwrap_or_default();
        Some(format!("geo:{latitude},{longitude}"))
    }
}

impl<I: JSCalendarId, B: JSCalendarId> ComponentConverter<'_, I, B> {
    /// The id of a VLOCATION without JSID is derived from its first NAME or
    /// COORDINATES.
    fn derive_location_id(&mut self, text: &str) {
        if self.state.jsid.is_none() {
            self.state.jsid = Some(uuid5(text));
        }
    }

    /// LOCATION is the name of a Location, the main one if the component
    /// has more in VLOCATION components. A derived one is no Location of
    /// its own.
    pub(super) fn location(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        if entry.entry.is_derived() {
            self.derived_location(entry, values);
            return Outcome::Recorded;
        }
        let Some(name) = values.take_text() else {
            return Outcome::Recorded;
        };
        let location_id = entry
            .entry
            .jsid()
            .map_or_else(|| uuid5(&name), |jsid| jsid.to_string());
        if self.has_locations {
            self.state.entries.insert(
                Key::Property(JSCalendarProperty::MainLocationId),
                Value::Str(location_id.clone().into()),
            );
        }
        self.main_location_id = Some(location_id);

        self.state.map_named_entry(
            entry,
            &[ICalendarParameterName::Jsid],
            JSCalendarProperty::Locations,
            (JSCalendarProperty::Name, name),
            JSCalendarType::Location,
            [],
            None,
        );
        Outcome::Recorded
    }

    /// A LOCATION with `DERIVED=TRUE` tells which VLOCATION is the main one:
    /// the one with its name, and with its JSID if several have the name
    /// (draft-ietf-calext-jscalendar-icalendar, Section 2.3.25). It does not
    /// convert if there is none.
    fn derived_location(&mut self, entry: &mut EntryState<I>, values: &Values) {
        let Some(name) = values.first.as_ref().and_then(|v| v.as_text()) else {
            return;
        };
        let Some(Value::Object(locations)) = self
            .state
            .entries
            .get(&Key::Property(JSCalendarProperty::Locations))
        else {
            return;
        };
        let jsid = entry.entry.jsid();
        let mut location_id = None;
        for (id, location) in locations.iter() {
            let has_name = matches!(
                location,
                Value::Object(location) if matches!(
                    location.get(&Key::Property(JSCalendarProperty::Name)),
                    Some(Value::Str(text)) if text.as_ref() == name
                )
            );
            if !has_name {
                continue;
            }
            let has_jsid = jsid.is_some_and(|jsid| id.with_str(|id| id == jsid));
            if has_jsid || location_id.is_none() {
                location_id = Some(id.with_str(str::to_string));
            }
            if has_jsid {
                break;
            }
        }
        let Some(location_id) = location_id else {
            return;
        };

        // Both are set again from `mainLocationId`.
        entry.entry.params.retain(|param| {
            !matches!(
                param.name,
                ICalendarParameterName::Jsid | ICalendarParameterName::Derived
            )
        });
        entry.converted_to = Some(if entry.entry.params.is_empty() {
            ConvertedTo::Unrecorded
        } else {
            ConvertedTo::Pointer(JsonPointer::<JSCalendarProperty<I>>::encode([
                JSCalendarProperty::<I>::Locations.to_cow().as_ref(),
                location_id.as_str(),
                JSCalendarProperty::<I>::Name.to_cow().as_ref(),
            ]))
        });
        self.state.entries.insert(
            Key::Property(JSCalendarProperty::MainLocationId),
            Value::Str(location_id.clone().into()),
        );
        self.main_location_id = Some(location_id);
    }

    /// GEO of a VEVENT or VTODO is the coordinates of a Location: the one
    /// of LOCATION, unless it has a JSID of its own.
    pub(super) fn geo(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        if entry.entry.is_derived() {
            return Outcome::Recorded;
        }
        let Some(coordinates) = values.geo_uri() else {
            return Outcome::Recorded;
        };
        if entry.entry.jsid().is_none()
            && let Some(main_location_id) = self.main_location_id.take()
        {
            entry
                .entry
                .add_param(ICalendarParameter::jsid(main_location_id));
        }

        entry.map_name = true;
        self.state.map_named_entry(
            entry,
            &[ICalendarParameterName::Jsid],
            JSCalendarProperty::Locations,
            (JSCalendarProperty::Coordinates, coordinates),
            JSCalendarType::Location,
            [],
            None,
        );
        Outcome::Recorded
    }

    /// CONFERENCE is a VirtualLocation.
    pub(super) fn conference(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        let Some(uri) = values.take_text() else {
            return Outcome::Recorded;
        };
        self.state.map_named_entry(
            entry,
            &[
                ICalendarParameterName::Jsid,
                ICalendarParameterName::Feature,
                ICalendarParameterName::Label,
            ],
            JSCalendarProperty::VirtualLocations,
            (JSCalendarProperty::Uri, uri),
            JSCalendarType::VirtualLocation,
            [],
            None,
        );
        Outcome::Recorded
    }

    /// NAME of a VLOCATION.
    pub(super) fn location_name(
        &mut self,
        entry: &mut EntryState<I>,
        values: &mut Values,
    ) -> Outcome {
        let Some(name) = values.take_text() else {
            return Outcome::Recorded;
        };
        self.derive_location_id(&name);
        self.state.map_component = true;
        self.set(entry, JSCalendarProperty::Name, Value::Str(name.into()))
    }

    /// COORDINATES of a VLOCATION.
    pub(super) fn coordinates(
        &mut self,
        entry: &mut EntryState<I>,
        values: &mut Values,
    ) -> Outcome {
        let Some(coordinates) = values.take_text() else {
            return Outcome::Recorded;
        };
        self.derive_location_id(&coordinates);
        self.set(
            entry,
            JSCalendarProperty::Coordinates,
            Value::Str(coordinates.into()),
        )
    }

    /// GEO of a VLOCATION is its coordinates, as a `geo:` URI.
    pub(super) fn location_geo(
        &mut self,
        entry: &mut EntryState<I>,
        values: &mut Values,
    ) -> Outcome {
        if entry.entry.is_derived() {
            return Outcome::Recorded;
        }
        let Some(coordinates) = values.geo_uri() else {
            return Outcome::Recorded;
        };
        entry.map_name = true;
        self.set(
            entry,
            JSCalendarProperty::Coordinates,
            Value::Str(coordinates.into()),
        )
    }
}
