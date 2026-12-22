/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use crate::{
    diagnostic::{Diagnostic, DiagnosticKind, Location},
    error::ConvertError,
    icalendar::{ICalendar, ICalendarEntry, ICalendarProperty, timezone::TzResolver},
    jscalendar::{
        JSCalendar, JSCalendarId, JSCalendarProperty,
        import::{
            ComponentConverter, EntryState, JSCalendarConversionOptions, Outcome, State, Values,
            components::Bundle,
        },
    },
    json::{Key, Value},
};

impl ICalendar {
    /// Converts to JSCalendar.
    ///
    /// Fails with [`ConvertError::MissingComponent`] if the calendar has no
    /// components, or if a `component_ids` lists an index that has none. The
    /// parser never returns such a calendar.
    pub fn into_jscalendar<I: JSCalendarId, B: JSCalendarId>(
        self,
    ) -> Result<JSCalendar<'static, I, B>, ConvertError> {
        self.into_jscalendar_with_options(JSCalendarConversionOptions::default())
    }

    /// Converts to JSCalendar as [`ICalendar::into_jscalendar`] does, with
    /// `options`.
    pub fn into_jscalendar_with_options<I: JSCalendarId, B: JSCalendarId>(
        mut self,
        options: JSCalendarConversionOptions,
    ) -> Result<JSCalendar<'static, I, B>, ConvertError> {
        let tz_resolver = self.build_owned_tz_resolver();
        let mut converter = Converter {
            ical: &mut self,
            tz_resolver: &tz_resolver,
            options,
            report: None,
        };
        let state = converter.component(0)?;
        Ok(JSCalendar::new(state.into_object(&mut converter.report)))
    }

    /// Converts to JSCalendar as [`ICalendar::into_jscalendar_with_options`]
    /// does, and reports each property and component the conversion did not
    /// map: what it carries in `iCalendar/properties` and
    /// `iCalendar/components`, or drops when `include_ical_components` is
    /// off, as [`DiagnosticKind::NotConverted`]
    /// at its location in this calendar. A property is located by its entry
    /// in the component, and a component by itself. `VERSION`, which
    /// describes the iCalendar format rather than the calendar, is not
    /// reported.
    ///
    /// [`ICalendar::diagnostics`] reports what the parser kept but did not
    /// interpret; call it before converting, since the conversion consumes
    /// the calendar.
    pub fn into_jscalendar_with_report<I: JSCalendarId, B: JSCalendarId>(
        mut self,
        options: JSCalendarConversionOptions,
    ) -> Result<(JSCalendar<'static, I, B>, Vec<Diagnostic>), ConvertError> {
        let tz_resolver = self.build_owned_tz_resolver();
        let mut converter = Converter {
            ical: &mut self,
            tz_resolver: &tz_resolver,
            options,
            report: Some(Vec::new()),
        };
        let state = converter.component(0)?;
        let object = state.into_object(&mut converter.report);
        Ok((
            JSCalendar::new(object),
            converter.report.unwrap_or_default(),
        ))
    }
}

/// The conversion of a calendar. Each component is emptied as it converts.
pub(super) struct Converter<'a> {
    pub(super) ical: &'a mut ICalendar,
    pub(super) tz_resolver: &'a TzResolver<String>,
    pub(super) options: JSCalendarConversionOptions,
    /// What did not convert, if it is to be reported.
    pub(super) report: Option<Vec<Diagnostic>>,
}

impl Converter<'_> {
    /// Converts the component at `component_id` and the components in it.
    pub(super) fn component<I: JSCalendarId, B: JSCalendarId>(
        &mut self,
        component_id: u32,
    ) -> Result<State<I, B>, ConvertError> {
        let Some(component) = self.ical.components.get_mut(component_id as usize) else {
            return Err(ConvertError::MissingComponent(component_id));
        };
        let entries = std::mem::take(&mut component.entries);
        let component_ids = std::mem::take(&mut component.component_ids);
        let mut state = State {
            include_ical_components: self.options.include_ical_components,
            component_type: component.component_type.clone(),
            ..Default::default()
        };

        let children = self.subcomponents(&mut state, component_ids)?;
        self.alarms(&mut state, children.alarms)?;
        let group_objects = match self.bundle_entries(children.entries) {
            Bundle::First(first) => return Ok(*first),
            Bundle::Entries(objects) => objects,
        };
        if self.options.include_ical_components && !children.unsupported.is_empty() {
            state.ical_components = Some(self.jcal_components(children.unsupported)?);
        }

        let converter = ComponentConverter {
            state,
            tz_resolver: self.tz_resolver,
            has_locations: children.has_locations,
            main_location_id: None,
            start: None,
            has_owner: false,
            group_objects,
            component_id,
        };
        Ok(self.properties(converter, entries, component_id))
    }

    /// Converts the properties of a component, the ones that others depend
    /// on first.
    fn properties<I: JSCalendarId, B: JSCalendarId>(
        &mut self,
        mut converter: ComponentConverter<'_, I, B>,
        mut entries: Vec<ICalendarEntry>,
        component_id: u32,
    ) -> State<I, B> {
        let order = |entry: &ICalendarEntry| match &entry.name {
            ICalendarProperty::Dtstart | ICalendarProperty::Jsid => 0,
            ICalendarProperty::RecurrenceId => 1,
            ICalendarProperty::Dtend
            | ICalendarProperty::Due
            | ICalendarProperty::Location
            | ICalendarProperty::Name
            | ICalendarProperty::Attendee => 2,
            _ => 3,
        };
        // The index of each entry in the component, for a report. Both sorts
        // are stable on the same keys, so they order entries the same way.
        let indices = self.report.is_some().then(|| {
            let mut indices = (0..entries.len() as u32).collect::<Vec<_>>();
            indices.sort_by_key(|&index| order(&entries[index as usize]));
            indices
        });
        entries.sort_by_key(order);

        for (position, entry) in entries.into_iter().enumerate() {
            let mut entry = EntryState::new(entry);
            let mut values = Values::new(std::mem::take(&mut entry.entry.values));
            // The index of the entry in the component, if it is reported.
            let index = || {
                indices
                    .as_ref()
                    .and_then(|indices| indices.get(position).copied())
            };

            match converter.property(&mut entry, &mut values) {
                Outcome::Consumed => continue,
                Outcome::Patch => {
                    // Reported there if its value cannot be set.
                    if let Some(patch) = converter.state.patch_objects.last_mut() {
                        patch.index = index();
                    }
                    continue;
                }
                Outcome::Recorded => {}
            }

            if entry.converted_to.is_none() {
                // What does not convert is kept as it is.
                entry.entry.values = values.into_vec();

                // VERSION describes the iCalendar format rather than the calendar.
                if let Some(report) = self.report.as_mut()
                    && entry.entry.name != ICalendarProperty::Version
                {
                    report.push(Diagnostic::new(
                        Location::ICalendar {
                            component: component_id,
                            entry: index(),
                        },
                        entry.entry.name.as_str(),
                        DiagnosticKind::NotConverted,
                    ));
                }
            }
            converter.state.record(entry);
        }

        converter.finish()
    }
}

impl<I: JSCalendarId, B: JSCalendarId> ComponentConverter<'_, I, B> {
    /// The component with all its properties converted.
    fn finish(mut self) -> State<I, B> {
        if !self.group_objects.is_empty() {
            self.state.entries.insert(
                Key::Property(JSCalendarProperty::Entries),
                Value::Array(self.group_objects),
            );
        }
        self.state
    }
}
