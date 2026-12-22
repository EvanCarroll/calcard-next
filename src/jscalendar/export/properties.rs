/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The members of a Group, Event or Task that convert to properties of its
//! component.

use super::{
    Input, JSMap, JSValue, Output,
    convert::{Context, convert_object},
    ical_component::ICalComponent,
    jsprop::child_pointer,
};
use crate::json::Value;
use crate::{
    common::{IanaParse, PartialDateTime, timezone::ZonedTz},
    icalendar::*,
    jscalendar::{
        JSCalendarDateTime, JSCalendarEventStatus, JSCalendarId, JSCalendarProgress,
        JSCalendarProperty, JSCalendarValue, mapping::integer_value, recurrence::recurrence_rule,
    },
};
use jiff::SignedDuration;
use std::{borrow::Cow, fmt::Write};

/// The kind of component an object converts to, which decides the
/// properties it has.
#[derive(Clone, Copy)]
struct Scope {
    event: bool,
    todo: bool,
    calendar: bool,
}

impl Scope {
    fn of(component_type: &ICalendarComponentType) -> Self {
        Scope {
            event: matches!(component_type, ICalendarComponentType::VEvent),
            todo: matches!(component_type, ICalendarComponentType::VTodo),
            calendar: matches!(component_type, ICalendarComponentType::VCalendar),
        }
    }

    /// An Event or Task.
    fn entry(self) -> bool {
        self.event || self.todo
    }

    /// A Group, Event or Task.
    fn any(self) -> bool {
        self.event || self.todo || self.calendar
    }
}

impl<'x, I: JSCalendarId, B: JSCalendarId> Context<'x, I, B> {
    /// Converts the member `property`. One that has no iCalendar form in
    /// this component, or whose value is not of the type of the property, is
    /// carried in a `JSPROP`.
    pub(super) fn convert_member(
        &mut self,
        out: &mut Output<'_>,
        parent: Option<&mut ICalendarComponent>,
        property: JSCalendarProperty<I>,
        mut value: JSValue<'x, I, B>,
    ) {
        use JSCalendarProperty as P;

        let scope = Scope::of(&self.component.component_type);
        if let Some((name, value)) = single_value(&property, &mut value, scope) {
            self.component.entries.push(
                ICalendarEntry::new(name)
                    .with_value(value)
                    .restore_converted(std::slice::from_ref(&property), &mut self.ical_component),
            );
            return;
        }

        match (&property, value) {
            (P::Links, Value::Object(links)) if scope.any() => {
                self.component.add_links(links, &mut self.ical_component);
            }
            (P::Participants, Value::Object(participants)) if scope.entry() => {
                self.convert_participants(out, participants);
            }
            (P::Alerts, Value::Object(alerts)) if scope.entry() => {
                self.convert_alerts(out, alerts);
            }
            (P::Locations, Value::Object(locations)) if scope.entry() => {
                self.convert_locations(out, locations);
            }
            (P::VirtualLocations, Value::Object(locations)) if scope.entry() => {
                self.convert_virtual_locations(locations);
            }
            (P::RelatedTo, Value::Object(relations)) if scope.entry() => {
                self.component
                    .add_relations(relations, &mut self.ical_component);
            }
            (P::Entries, Value::Array(entries)) if scope.calendar => {
                self.convert_entries(out, entries);
            }
            (P::Keywords, Value::Object(keywords)) if scope.any() => {
                self.component.entries.push(
                    ICalendarEntry::new(ICalendarProperty::Categories)
                        .with_values(
                            keywords
                                .into_expanded_boolean_set()
                                .map(|v| ICalendarValue::Text(v.into_string()))
                                .collect(),
                        )
                        .restore_converted(&[P::Keywords], &mut self.ical_component),
                );
            }
            (P::Categories, Value::Object(categories)) if scope.any() => {
                for category in categories.into_expanded_boolean_set() {
                    self.component.entries.push(
                        ICalendarEntry::new(ICalendarProperty::Concept)
                            .with_value(ICalendarValue::Text(category.into_string()))
                            .restore_converted(&[P::Categories], &mut self.ical_component),
                    );
                }
            }
            (P::Title, Value::Str(text)) if scope.any() => {
                self.add_title(
                    if scope.calendar {
                        ICalendarProperty::Name
                    } else {
                        ICalendarProperty::Summary
                    },
                    text,
                );
            }
            (P::Description, Value::Str(text)) if scope.any() => {
                let content_type = self.description_content_type.take();
                self.component.entries.push(description_entry(
                    text,
                    content_type,
                    &mut self.ical_component,
                ));
            }
            (P::RecurrenceRule, Value::Object(rule)) if scope.entry() => {
                self.add_recurrence_rule(&rule);
            }
            (P::Due, Value::Element(JSCalendarValue::DateTime(dt))) if scope.todo => {
                self.add_due(dt);
            }
            (P::RecurrenceId, Value::Element(JSCalendarValue::DateTime(dt))) if scope.entry() => {
                self.add_recurrence_id(dt);
            }
            (P::Duration, Value::Element(JSCalendarValue::Duration(duration))) if scope.entry() => {
                self.add_duration(duration);
            }
            (P::Method, Value::Element(JSCalendarValue::Method(method))) if scope.entry() => {
                // The METHOD of the calendar is that of its first entry
                // with one.
                if let Some(parent) = parent
                    && !parent.has_property(&ICalendarProperty::Method)
                {
                    parent
                        .entries
                        .push(ICalendarEntry::new(ICalendarProperty::Method).with_value(method));
                }
            }
            (P::ShowWithoutTime, Value::Bool(value)) if scope.entry() => {
                self.show_without_time = Some(
                    ICalendarEntry::new(ICalendarProperty::ShowWithoutTime)
                        .with_value(value)
                        .restore_converted(&[P::ShowWithoutTime], &mut self.ical_component),
                );
            }
            // CLASS is added last, from the privacy of the overrides too.
            (P::Privacy, Value::Element(JSCalendarValue::Privacy(_))) if scope.entry() => {}
            // Read before the others.
            (
                P::Type
                | P::ICalendar
                | P::Uid
                | P::MainLocationId
                | P::Start
                | P::TimeZone
                | P::EndTimeZone
                | P::RecurrenceIdTimeZone
                | P::Locale
                | P::OrganizerCalendarAddress
                | P::SentBy
                | P::DescriptionContentType
                | P::Version
                | P::RecurrenceOverrides,
                _,
            )
            | (_, Value::Null) => {}
            (property, value) => {
                self.component.insert_jsprop(&[property.to_cow()], &value);
            }
        }
    }

    /// SUMMARY, or the NAME of a calendar, in the language of `locale`.
    fn add_title(&mut self, name: ICalendarProperty, text: Cow<'_, str>) {
        self.component.entries.push(
            ICalendarEntry::new(name)
                .with_param_opt(
                    self.locale
                        .as_ref()
                        .map(|locale| ICalendarParameter::language(locale.to_string())),
                )
                .with_value(text.into_owned())
                .restore_converted(&[JSCalendarProperty::Title], &mut self.ical_component),
        );
    }

    /// RRULE. The properties of the rule that RRULE has no part for are
    /// carried in `JSPROP`s.
    fn add_recurrence_rule(&mut self, rule: &JSMap<'x, I, B>) {
        let component = &mut self.component;
        let rrule = recurrence_rule(
            rule,
            self.tz.unwrap_or_default(),
            self.is_date,
            |key, value| {
                component.insert_jsprop(
                    &[
                        JSCalendarProperty::RecurrenceRule::<I>.to_cow(),
                        key.to_cow(),
                    ],
                    value,
                );
            },
        );

        self.component.entries.push(
            ICalendarEntry::new(ICalendarProperty::Rrule)
                .with_value(rrule)
                .restore_converted(
                    &[JSCalendarProperty::RecurrenceRule],
                    &mut self.ical_component,
                ),
        );
    }

    /// DUE, in the time zone of the start.
    fn add_due(&mut self, due: JSCalendarDateTime) {
        if let Some(local) = due.to_naive_date_time()
            && let Some(dt) = self.tz.unwrap_or_default().from_local_datetime(local)
        {
            self.component.entries.push(
                ICalendarEntry::new(ICalendarProperty::Due)
                    .restore_converted(&[JSCalendarProperty::Due], &mut self.ical_component)
                    .with_local_date(dt, local, self.is_date),
            );
        }
    }

    /// RECURRENCE-ID, in `recurrenceIdTimeZone` or the time zone of the
    /// start.
    fn add_recurrence_id(&mut self, recurrence_id: JSCalendarDateTime) {
        if let Some(dt) = recurrence_id.to_naive_date_time().and_then(|dt| {
            self.tz_rid
                .or(self.tz)
                .unwrap_or_default()
                .from_local_datetime(dt)
        }) {
            self.add_recurrence_id = false;
            self.component.entries.push(
                ICalendarEntry::new(ICalendarProperty::RecurrenceId)
                    .restore_converted(
                        &[JSCalendarProperty::RecurrenceId],
                        &mut self.ical_component,
                    )
                    .with_date(dt, self.is_date),
            );
        }
    }

    /// DURATION, or DTEND if the end has a time zone of its own or the
    /// property was converted from a DTEND.
    fn add_duration(&mut self, duration: ICalendarDuration) {
        let entry = ICalendarEntry::new(if self.tz_end.is_none() {
            ICalendarProperty::Duration
        } else {
            ICalendarProperty::Dtend
        })
        .restore_converted(&[JSCalendarProperty::Duration], &mut self.ical_component);
        if entry.name != ICalendarProperty::Dtend {
            self.component.entries.push(entry.with_value(duration));
        } else if let Some(end) = self.start.as_ref().and_then(|start| {
            start
                .checked_add(SignedDuration::from_secs(duration.as_seconds()))
                .ok()
        }) {
            self.component.entries.push(entry.with_date(
                self.tz_end.map(|tz_end| end.with_tz(tz_end)).unwrap_or(end),
                self.is_date,
            ));
        } else {
            self.component.insert_jsprop::<I, B>(
                &[JSCalendarProperty::Duration::<I>.to_cow()],
                &Value::Element(JSCalendarValue::Duration(duration)),
            );
        }
    }

    /// The entries of a Group, each to a component of this one.
    fn convert_entries(&mut self, out: &mut Output<'_>, entries: Vec<JSValue<'x, I, B>>) {
        for (index, entry) in entries.into_iter().enumerate() {
            if let Some(members) = entry.into_object() {
                let pointer = self.pointer.as_deref().map(|base| {
                    let mut pointer =
                        child_pointer(base, &[JSCalendarProperty::Entries::<I>.to_cow()]);
                    let _ = write!(pointer, "/{index}");
                    pointer
                });
                convert_object(
                    out,
                    Input::entry(members, pointer),
                    Some(&mut self.component),
                );
            }
        }
    }
}

/// The property and value that the member `property` converts to, if it is
/// one that converts to a single property with that value and no parameters
/// of its own. The value is taken only then: it is tried for every member,
/// and most are not one of these.
#[inline]
fn single_value<I: JSCalendarId, B: JSCalendarId>(
    property: &JSCalendarProperty<I>,
    value: &mut JSValue<'_, I, B>,
    scope: Scope,
) -> Option<(ICalendarProperty, ICalendarValue)> {
    use ICalendarProperty as Name;
    use JSCalendarProperty as P;
    use JSCalendarValue as E;

    let utc = |dt: &JSCalendarDateTime| PartialDateTime::from_utc_timestamp(dt.timestamp).into();
    let owned = |text: &mut Cow<'_, str>| std::mem::take(text).into_owned();
    Some(match (property, value) {
        (P::Color, Value::Str(text)) if scope.any() => (Name::Color, owned(text).into()),
        (P::Created, Value::Element(E::DateTime(dt))) if scope.any() => (Name::Created, utc(dt)),
        (P::Updated, Value::Element(E::DateTime(dt))) if scope.entry() => (Name::Dtstamp, utc(dt)),
        (P::Updated, Value::Element(E::DateTime(dt))) if scope.calendar => {
            (Name::LastModified, utc(dt))
        }
        (P::EstimatedDuration, Value::Element(E::Duration(duration))) if scope.entry() => {
            (Name::EstimatedDuration, duration.clone().into())
        }
        (P::PercentComplete, Value::Number(number))
            if scope.todo
                && let Some(number) = integer_value(property, *number) =>
        {
            (Name::PercentComplete, number.into())
        }
        (P::Priority, Value::Number(number))
            if scope.entry()
                && let Some(number) = integer_value(property, *number) =>
        {
            (Name::Priority, number.into())
        }
        (P::Sequence, Value::Number(number))
            if scope.entry()
                && let Some(number) = integer_value(property, *number) =>
        {
            (Name::Sequence, number.into())
        }
        (P::ProdId, Value::Str(text)) if scope.calendar => (Name::Prodid, owned(text).into()),
        (P::Source, Value::Str(text)) if scope.calendar => {
            (Name::Source, Uri::parse(owned(text)).into())
        }
        (P::Progress, Value::Element(E::Progress(progress))) if scope.todo => {
            (Name::Status, ICalendarStatus::from(*progress).into())
        }
        (P::Status, Value::Element(E::EventStatus(status))) if scope.event => {
            (Name::Status, ICalendarStatus::from(*status).into())
        }
        (P::Status, Value::Str(text)) if scope.event => {
            (Name::Status, status_value::<JSCalendarEventStatus>(text)?)
        }
        (P::Progress, Value::Str(text)) if scope.todo => {
            (Name::Status, status_value::<JSCalendarProgress>(text)?)
        }
        (P::FreeBusyStatus, Value::Element(E::FreeBusyStatus(status))) if scope.entry() => {
            (Name::Transp, ICalendarTransparency::from(*status).into())
        }
        _ => return None,
    })
}

/// The STATUS value of a `status` or `progress` that is text, where `T` is
/// the type of the property. One that iCalendar registers, but that is not a
/// value of the property, has none: STATUS would not convert back to it.
fn status_value<T: TryFrom<ICalendarStatus>>(text: &mut Cow<'_, str>) -> Option<ICalendarValue> {
    match ICalendarStatus::parse(text.as_bytes()) {
        Some(status) => T::try_from(status)
            .is_ok()
            .then_some(ICalendarValue::Status(status)),
        None => Some(ICalendarValue::Text(std::mem::take(text).into_owned())),
    }
}

/// DESCRIPTION, or STYLED-DESCRIPTION for a description with a content
/// type.
pub(super) fn description_entry<I: JSCalendarId, B: JSCalendarId>(
    text: Cow<'_, str>,
    content_type: Option<Cow<'_, str>>,
    ical_component: &mut Option<ICalComponent<'_, I, B>>,
) -> ICalendarEntry {
    match content_type {
        Some(content_type) => ICalendarEntry::new(ICalendarProperty::StyledDescription)
            .with_param(ICalendarParameter::fmttype(content_type.into_owned())),
        None => ICalendarEntry::new(ICalendarProperty::Description),
    }
    .with_value(text.into_owned())
    .restore_converted(&[JSCalendarProperty::Description], ical_component)
}
