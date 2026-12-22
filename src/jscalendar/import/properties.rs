/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! Which function converts each property, and the properties that convert
//! to one member of the object.

use crate::{
    common::jsprop::with_object,
    icalendar::{
        ICalendarComponentType, ICalendarEntry, ICalendarParameter, ICalendarParameterName,
        ICalendarParameterValue, ICalendarProperty, ICalendarValue,
    },
    jscalendar::{
        JSCalendarEventStatus, JSCalendarId, JSCalendarPrivacy, JSCalendarProgress,
        JSCalendarProperty, JSCalendarValue,
        import::{
            ComponentConverter, ConvertedTo, EntryState, JSPatch, Outcome, Values,
            params::ExtractParams, state::date_time,
        },
        mapping::integer_value,
    },
    json::{JsonPointer, JsonPointerItem, Key, Value},
};

/// The components a property converts in, as a set.
type Components = u8;

const CALENDAR: Components = 1;
const EVENT: Components = 1 << 1;
const TASK: Components = 1 << 2;
const ALARM: Components = 1 << 3;
const PARTICIPANT: Components = 1 << 4;
const LOCATION: Components = 1 << 5;
const ENTRY: Components = EVENT | TASK;
const ENTRY_OR_CALENDAR: Components = ENTRY | CALENDAR;
/// The components that convert to an object with `links` and `description`.
const DESCRIBED: Components = ENTRY | CALENDAR | PARTICIPANT | LOCATION;

/// The value of a property that converts to one member, as it is.
#[derive(Clone, Copy)]
pub(super) enum Scalar {
    Text,
    Integer,
    Boolean,
    Duration,
    /// A date-time in UTC.
    Timestamp,
}

impl<I: JSCalendarId, B: JSCalendarId> ComponentConverter<'_, I, B> {
    /// Converts a property. One that does not convert, because of the
    /// component it is in or its value, is left as it is.
    pub(super) fn property(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        use ICalendarProperty as P;
        use JSCalendarProperty as J;

        let component = match self.state.component_type {
            ICalendarComponentType::VCalendar => CALENDAR,
            ICalendarComponentType::VEvent => EVENT,
            ICalendarComponentType::VTodo => TASK,
            ICalendarComponentType::VAlarm => ALARM,
            ICalendarComponentType::Participant => PARTICIPANT,
            ICalendarComponentType::VLocation => LOCATION,
            _ => 0,
        };
        let within = |components: Components| component & components != 0;

        match &entry.entry.name {
            P::Acknowledged if within(ALARM) => {
                self.scalar(entry, values, Scalar::Timestamp, J::Acknowledged)
            }
            P::Action if within(ALARM) => self.action(entry, values),
            P::Trigger if within(ALARM) => self.trigger(entry, values),
            P::Attach | P::Image | P::Link | P::Url if within(DESCRIBED) => {
                self.link(entry, values)
            }
            P::RelatedTo if within(ENTRY | ALARM) => self.related_to(entry, values),
            P::Attendee if within(ENTRY) => self.attendee(entry, values),
            P::Organizer if within(ENTRY) => self.organizer(entry, values),
            P::CalendarAddress if within(PARTICIPANT) => self.calendar_address(entry, values),
            P::Summary if within(PARTICIPANT) => self.participant_name(entry, values),
            P::Categories if within(ENTRY_OR_CALENDAR) => self.text_set(entry, values, J::Keywords),
            P::Concept if within(ENTRY_OR_CALENDAR) => self.text_set(entry, values, J::Categories),
            P::LocationType if within(LOCATION) => self.text_set(entry, values, J::LocationTypes),
            P::Class if within(ENTRY) => self.class(entry, values),
            P::Color if within(ENTRY_OR_CALENDAR) => {
                self.scalar(entry, values, Scalar::Text, J::Color)
            }
            P::Conference if within(ENTRY) => self.conference(entry, values),
            P::Coordinates if within(LOCATION) => self.coordinates(entry, values),
            P::Geo if within(LOCATION) => self.location_geo(entry, values),
            P::Geo if within(ENTRY) => self.geo(entry, values),
            P::Name if within(LOCATION) => self.location_name(entry, values),
            P::Location if within(ENTRY) => self.location(entry, values),
            P::Name if within(CALENDAR) => self.title(entry, values),
            P::Summary if within(ENTRY) => self.title(entry, values),
            P::LastModified if within(CALENDAR) => {
                self.scalar(entry, values, Scalar::Timestamp, J::Updated)
            }
            P::Created if within(ENTRY_OR_CALENDAR) => {
                self.scalar(entry, values, Scalar::Timestamp, J::Created)
            }
            P::Description if within(DESCRIBED) => self.description(entry, values),
            P::StyledDescription if within(ENTRY) => self.styled_description(entry, values),
            P::Dtstart if within(ENTRY) => self.dtstart(entry, values),
            P::Dtend if within(EVENT) => self.dtend(entry, values),
            P::Due if within(TASK) => self.due(entry, values),
            P::Dtstamp if within(ENTRY) => self.dtstamp(entry, values),
            P::RecurrenceId if within(ENTRY) => self.recurrence_id(entry, values),
            P::Rdate | P::Exdate if within(ENTRY) => self.recurrence_dates(entry, values),
            P::Rrule if within(ENTRY) => self.rrule(entry, values),
            P::Duration if within(ENTRY) => {
                self.scalar(entry, values, Scalar::Duration, J::Duration)
            }
            P::EstimatedDuration if within(TASK) => {
                self.scalar(entry, values, Scalar::Duration, J::EstimatedDuration)
            }
            P::PercentComplete if within(TASK | PARTICIPANT) => {
                self.scalar(entry, values, Scalar::Integer, J::PercentComplete)
            }
            P::Priority if within(ENTRY) => {
                self.scalar(entry, values, Scalar::Integer, J::Priority)
            }
            P::Sequence if within(ENTRY) => {
                self.scalar(entry, values, Scalar::Integer, J::Sequence)
            }
            P::ShowWithoutTime if within(ENTRY) => {
                self.scalar(entry, values, Scalar::Boolean, J::ShowWithoutTime)
            }
            P::Prodid if within(CALENDAR) => self.scalar(entry, values, Scalar::Text, J::ProdId),
            P::Source if within(CALENDAR) => self.scalar(entry, values, Scalar::Text, J::Source),
            P::Status if within(ENTRY) => self.status(entry, values),
            P::Transp if within(ENTRY) => self.transparency(entry, values),
            P::Method if within(CALENDAR) => self.method(values),
            P::Uid if within(ENTRY_OR_CALENDAR) => self.uid(values),
            P::Jsid => self.jsid(values),
            P::Jsprop => self.jsprop(entry, values),
            P::Begin | P::End => Outcome::Consumed,
            _ => Outcome::Recorded,
        }
    }

    /// A property whose value is the value of `property`.
    fn scalar(
        &mut self,
        entry: &mut EntryState<I>,
        values: &mut Values,
        scalar: Scalar,
        property: JSCalendarProperty<I>,
    ) -> Outcome {
        let value = match (scalar, values.first.take()) {
            (Scalar::Text, Some(ICalendarValue::Text(text))) => Value::Str(text.into()),
            (Scalar::Integer, Some(ICalendarValue::Integer(number)))
                if integer_value(&property, number.into()).is_some() =>
            {
                Value::Number(number.into())
            }
            (Scalar::Boolean, Some(ICalendarValue::Boolean(boolean))) => Value::Bool(boolean),
            (Scalar::Duration, Some(ICalendarValue::Duration(duration))) => {
                Value::Element(JSCalendarValue::Duration(duration))
            }
            (Scalar::Timestamp, Some(ICalendarValue::PartialDateTime(value)))
                if let Some(timestamp) = value.to_timestamp() =>
            {
                date_time(timestamp, false)
            }
            (_, other) => {
                values.first = other;
                return Outcome::Recorded;
            }
        };
        self.set(entry, property, value)
    }

    /// CATEGORIES, CONCEPT or LOCATION-TYPE: each value is a key of the set
    /// in `property`.
    fn text_set(
        &mut self,
        entry: &mut EntryState<I>,
        values: &mut Values,
        property: JSCalendarProperty<I>,
    ) -> Outcome {
        let Some(first) = values.take_text() else {
            return Outcome::Recorded;
        };
        self.state.with_object(property.clone(), |set| {
            set.insert(Key::Owned(first), Value::Bool(true));
            for value in values.rest.by_ref().filter_map(|value| value.into_text()) {
                set.insert(Key::from(value), Value::Bool(true));
            }
        });
        entry.converted_to = Some(ConvertedTo::Property(property));
        Outcome::Recorded
    }

    /// NAME of a VCALENDAR, or SUMMARY of a VEVENT or VTODO.
    fn title(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        let Some(title) = values.take_text() else {
            return Outcome::Recorded;
        };
        self.state
            .entries
            .extract_params(&mut entry.entry, &[ICalendarParameterName::Language]);
        self.set(entry, JSCalendarProperty::Title, Value::Str(title.into()))
    }

    fn description(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        if entry.entry.is_derived() {
            return Outcome::Recorded;
        }
        let Some(description) = values.take_text() else {
            return Outcome::Recorded;
        };
        if matches!(
            self.state.component_type,
            ICalendarComponentType::Participant
        ) {
            self.state.map_component = true;
        }
        self.set(
            entry,
            JSCalendarProperty::Description,
            Value::Str(description.into()),
        )
    }

    /// A STYLED-DESCRIPTION that is text is the description, whichever
    /// DESCRIPTION it may have been derived for.
    fn styled_description(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        if entry.entry.is_derived()
            || !entry
                .entry
                .parameter(&ICalendarParameterName::Fmttype)
                .is_none_or(|v| v.as_text().is_some_and(|v| v.starts_with("text/")))
        {
            return Outcome::Recorded;
        }
        let Some(description) = values.take_text() else {
            return Outcome::Recorded;
        };
        self.state
            .entries
            .extract_params(&mut entry.entry, &[ICalendarParameterName::Fmttype]);
        self.set(
            entry,
            JSCalendarProperty::Description,
            Value::Str(description.into()),
        );
        if !self
            .state
            .entries
            .contains_key(&Key::Property(JSCalendarProperty::DescriptionContentType))
        {
            entry.map_name = true;
        }
        Outcome::Recorded
    }

    /// CLASS. A value that is not registered is private, and kept.
    fn class(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        match &values.first {
            Some(ICalendarValue::Classification(value)) => {
                self.state.merge_privacy((*value).into());
                entry.converted_to = Some(ConvertedTo::Property(JSCalendarProperty::Privacy));
            }
            Some(ICalendarValue::Text(_)) => {
                self.state.merge_privacy(JSCalendarPrivacy::Private);
            }
            _ => {}
        }
        Outcome::Recorded
    }

    /// STATUS is `status` of an event and `progress` of a task. A value that
    /// is not registered converts as it is; one that is registered but has
    /// no counterpart in the property, such as DRAFT, does not convert.
    fn status(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        let is_task = self.state.is_task();
        let value = match values.first.take() {
            Some(ICalendarValue::Status(status)) if is_task => {
                match JSCalendarProgress::try_from(status) {
                    Ok(progress) => Value::Element(JSCalendarValue::Progress(progress)),
                    Err(other) => {
                        values.first = Some(ICalendarValue::Status(other));
                        return Outcome::Recorded;
                    }
                }
            }
            Some(ICalendarValue::Status(status)) => match JSCalendarEventStatus::try_from(status) {
                Ok(status) => Value::Element(JSCalendarValue::EventStatus(status)),
                Err(other) => {
                    values.first = Some(ICalendarValue::Status(other));
                    return Outcome::Recorded;
                }
            },
            Some(ICalendarValue::Text(text)) => Value::Str(text.into()),
            other => {
                values.first = other;
                return Outcome::Recorded;
            }
        };
        let property = if is_task {
            JSCalendarProperty::Progress
        } else {
            JSCalendarProperty::Status
        };
        self.set(entry, property, value)
    }

    fn transparency(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        let Some(ICalendarValue::Transparency(value)) = &values.first else {
            return Outcome::Recorded;
        };
        let status = Value::Element(JSCalendarValue::FreeBusyStatus((*value).into()));
        self.set(entry, JSCalendarProperty::FreeBusyStatus, status)
    }

    /// METHOD of the calendar is the `method` of each of its entries.
    fn method(&mut self, values: &mut Values) -> Outcome {
        let Some(ICalendarValue::Method(method)) = &values.first else {
            return Outcome::Recorded;
        };
        for object in &mut self.group_objects {
            with_object(object, |object| {
                object.insert_unchecked(
                    Key::Property(JSCalendarProperty::Method),
                    Value::Element(JSCalendarValue::Method(method.clone())),
                );
            });
        }
        Outcome::Consumed
    }

    fn uid(&mut self, values: &mut Values) -> Outcome {
        match values.take_text() {
            Some(uid) => {
                self.state.uid = Some(uid);
                Outcome::Consumed
            }
            None => Outcome::Recorded,
        }
    }

    fn jsid(&mut self, values: &mut Values) -> Outcome {
        if let Some(jsid) = values.take_text() {
            self.state.jsid = Some(jsid);
        }
        Outcome::Consumed
    }

    /// JSPROP: a value to set in the object once it is built, at the
    /// pointer in its JSPTR. The entry is kept with it, in case the value
    /// cannot be set.
    fn jsprop(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        if let Some(ICalendarValue::Text(value)) = &values.first
            && let Some(ICalendarParameter {
                name: ICalendarParameterName::Jsptr,
                value: ICalendarParameterValue::Text(ptr),
            }) = entry.entry.params.first()
            // A JSPROP value is any JSON value, not a Group, Event or Task.
            && let Ok(parsed) =
                Value::<JSCalendarProperty<I>, JSCalendarValue<I, B>>::parse_json(value)
        {
            let pointer = JsonPointer::<JSCalendarProperty<I>>::parse(ptr);
            // The value of an `@type` set on its own is the name of a type,
            // as it is where the JSON of its object is parsed.
            let value = match parsed {
                Value::Str(name)
                    if matches!(
                        pointer.last(),
                        Some(JsonPointerItem::Key(Key::Property(
                            JSCalendarProperty::Type
                        )))
                    ) =>
                {
                    name.parse()
                        .map(|typ| Value::Element(JSCalendarValue::Type(typ)))
                        .unwrap_or(Value::Str(name))
                }
                value => value,
            };
            let value = value.into_owned();
            let mut entry = std::mem::replace(
                &mut entry.entry,
                ICalendarEntry::new(ICalendarProperty::Jsprop),
            );
            entry.values = std::mem::replace(values, Values::new(Vec::new())).into_vec();
            self.state.patch_objects.push(JSPatch {
                pointer,
                value,
                component: self.component_id,
                index: None,
                entry,
            });
            Outcome::Patch
        } else {
            Outcome::Recorded
        }
    }
}
