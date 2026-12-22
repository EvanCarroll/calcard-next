/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The entry points of the conversion to iCalendar, and the conversion of
//! one Group, Event or Task to its component.

use super::{
    Input, JSKey, JSMap, Output, Sources,
    ical_component::ICalComponent,
    jsprop::{child_pointer, not_converted},
    overrides::{filter_override_patches, override_base},
};
use crate::json::{Key, Map, Value};
use crate::{
    common::{jstype, timezone::Tz},
    diagnostic::Diagnostic,
    error::ConvertError,
    icalendar::*,
    jscalendar::{
        JSCalendar, JSCalendarId, JSCalendarPrivacy, JSCalendarProperty, JSCalendarType,
        JSCalendarValue, recurrence::is_date_only, validate::CalendarSchema,
    },
};
use jiff::{ZonedDateTime, civil};
use std::{borrow::Cow, str::FromStr};

impl<'x, I: JSCalendarId, B: JSCalendarId> JSCalendar<'x, I, B> {
    /// Converts to iCalendar. JSCalendar 1.0 (RFC 8984) data is upgraded to
    /// 2.0 first (see [`JSCalendar::upgrade`]), and the `@type` of each object
    /// is checked (see [`JSCalendar::validate`]).
    pub fn into_icalendar(self) -> Result<ICalendar, ConvertError> {
        self.convert(&mut None).map(|(ical, _)| ical)
    }

    /// Converts to iCalendar as [`JSCalendar::into_icalendar`] does, and
    /// reports each property the conversion carried in a `JSPROP` instead of
    /// converting it, as
    /// [`DiagnosticKind::NotConverted`](crate::diagnostic::DiagnosticKind::NotConverted)
    /// at its JSON pointer in this data, after the upgrade to 2.0. For
    /// example, a 1.0 `recurrenceRules` with more than one rule is reported
    /// at `entries/0/recurrenceRules`.
    ///
    /// [`JSCalendar::diagnostics`] reports what the parsed data keeps but
    /// does not interpret; call it before converting, since the conversion
    /// consumes the data.
    pub fn into_icalendar_with_report(self) -> Result<(ICalendar, Vec<Diagnostic>), ConvertError> {
        let mut sources = Some(Vec::new());
        let (ical, wrapped) = self.convert(&mut sources)?;
        let diagnostics = not_converted::<I, B>(&ical, sources.unwrap_or_default(), wrapped);
        Ok((ical, diagnostics))
    }

    /// Converts to iCalendar, recording the source of each component in
    /// `sources`. Also returns whether a lone Event or Task was converted as
    /// the only entry of a Group.
    fn convert(mut self, sources: &mut Sources) -> Result<(ICalendar, bool), ConvertError> {
        self.upgrade();
        self.validate()?;
        let Value::Object(mut members) = self.into_inner() else {
            return Err(jstype::not_an_object::<CalendarSchema<I, B>>().into());
        };
        let wrapped = matches!(
            members.get(&Key::Property(JSCalendarProperty::Type)),
            Some(Value::Element(JSCalendarValue::Type(
                JSCalendarType::Event | JSCalendarType::Task
            )))
        );
        if wrapped {
            members = into_group(members);
        }
        let mut ical = ICalendar::default();
        let pointer = sources.is_some().then(String::new);

        convert_object(
            &mut Output {
                ical: &mut ical,
                sources,
            },
            Input::group(members, pointer),
            None,
        );

        Ok((ical, wrapped))
    }
}

impl ICalendar {
    pub fn push_component(&mut self, component: ICalendarComponent) -> u32 {
        let comp_num = self.components.len();
        self.components.push(component);
        comp_num as u32
    }
}

/// A lone Event or Task as the only entry of a Group. Calendar components
/// live inside a VCALENDAR object (RFC 5545, Section 3.4), so a lone object
/// converts as a Group would; its `prodId` describes the whole object and
/// becomes the VCALENDAR's PRODID.
fn into_group<'x, I: JSCalendarId, B: JSCalendarId>(
    mut object: JSMap<'x, I, B>,
) -> JSMap<'x, I, B> {
    let mut group = Map::from(vec![(
        Key::Property(JSCalendarProperty::Type),
        Value::Element(JSCalendarValue::Type(JSCalendarType::Group)),
    )]);
    if let Some(prod_id) = object.remove(&Key::Property(JSCalendarProperty::ProdId)) {
        group.insert_unchecked(Key::Property(JSCalendarProperty::ProdId), prod_id);
    }
    group.insert_unchecked(
        Key::Property(JSCalendarProperty::Entries),
        Value::Array(vec![Value::Object(object)]),
    );
    group
}

/// Converts a Group, Event or Task to a component: the first component of
/// the calendar without `parent`, and a component of `parent` otherwise.
/// The objects in it convert to components of that component, and the
/// recurrence overrides of an Event or Task to further components of
/// `parent`.
pub(super) fn convert_object<I: JSCalendarId, B: JSCalendarId>(
    out: &mut Output<'_>,
    mut input: Input<'_, I, B>,
    mut parent: Option<&mut ICalendarComponent>,
) {
    let is_entry = matches!(
        input.default_component_type,
        ICalendarComponentType::VEvent | ICalendarComponentType::VTodo
    );

    // The main object, which every recurrence override inherits from
    // (RFC 8984, Section 4.3.5). Taken before the members are consumed.
    let override_base = (is_entry
        && input
            .members
            .contains_key(&Key::Property(JSCalendarProperty::RecurrenceOverrides)))
    .then(|| override_base(&input.members));
    input.is_date |= is_date_only(&input.members, is_entry);

    let mut context = Context::new(&mut input);
    let mut members = input.members;
    let overrides = context.read_members(&mut members, is_entry);
    if parent.is_none() {
        out.ical
            .components
            .push(ICalendarComponent::new(ICalendarComponentType::VCalendar));
    }

    for (key, value) in members.into_vec() {
        match key {
            Key::Property(property) => {
                context.convert_member(out, parent.as_deref_mut(), property, value)
            }
            key => context.component.insert_jsprop(&[key.to_cow()], &value),
        }
    }

    if let Some(overrides) = overrides {
        context.convert_overrides(
            out,
            parent.as_deref_mut(),
            overrides,
            override_base.as_ref(),
        );
    }

    context.add_organizer();
    context.add_inherited_recurrence_id();
    context.add_show_without_time();
    context.add_class();
    context.finish(out, parent);
}

/// The ORGANIZER of an Event or Task, which converts from
/// `organizerCalendarAddress`, `sentBy` and the Participant with that
/// address.
#[derive(Default)]
pub(super) struct Organizer<'x> {
    /// `organizerCalendarAddress`.
    pub(super) address: Option<Cow<'x, str>>,
    /// `sentBy`.
    pub(super) sent_by: Option<Cow<'x, str>>,
    /// The parameters that convert from the Participant.
    pub(super) params: Vec<ICalendarParameter>,
    /// The id of the Participant that converts to nothing but the
    /// ORGANIZER.
    pub(super) participant_id: Option<String>,
    /// Whether a Participant has the address.
    pub(super) has_participant: bool,
}

/// The conversion of one Group, Event or Task.
pub(super) struct Context<'x, I: JSCalendarId, B: JSCalendarId> {
    /// The component the object converts to.
    pub(super) component: ICalendarComponent,
    /// The `iCalendar` member of the object.
    pub(super) ical_component: Option<ICalComponent<'x, I, B>>,
    /// The JSON pointer of the object, when the conversion reports what it
    /// did not convert.
    pub(super) pointer: Option<String>,
    pub(super) uid: Option<Cow<'x, str>>,
    /// `timeZone`.
    pub(super) tz: Option<Tz>,
    /// `endTimeZone`.
    pub(super) tz_end: Option<Tz>,
    /// `recurrenceIdTimeZone`.
    pub(super) tz_rid: Option<Tz>,
    /// `start`, in `tz`.
    pub(super) start: Option<ZonedDateTime>,
    /// The recurrence id of an occurrence, from the key of its override.
    pub(super) recurrence_id: Option<ZonedDateTime>,
    /// Whether the object has not converted a `recurrenceId` of its own.
    pub(super) add_recurrence_id: bool,
    /// Whether dates convert to DATE values.
    pub(super) is_date: bool,
    pub(super) locale: Option<Cow<'x, str>>,
    pub(super) organizer: Organizer<'x>,
    /// `privacy`, raised to the most private one of the overrides.
    pub(super) privacy: Option<JSCalendarPrivacy>,
    pub(super) main_location_id: Option<Cow<'x, str>>,
    pub(super) description_content_type: Option<Cow<'x, str>>,
    /// The SHOW-WITHOUT-TIME property, which is only added if no DATE value
    /// says the same.
    pub(super) show_without_time: Option<ICalendarEntry>,
}

impl<'x, I: JSCalendarId, B: JSCalendarId> Context<'x, I, B> {
    /// The conversion of `input`, before any of its members is read.
    fn new(input: &mut Input<'x, I, B>) -> Self {
        Context {
            component: ICalendarComponent::new(std::mem::take(&mut input.default_component_type)),
            ical_component: None,
            pointer: input.pointer.take(),
            uid: input.uid.map(Cow::Borrowed),
            tz: input.tz,
            tz_end: input.tz_end,
            tz_rid: input.tz_rid,
            start: None,
            add_recurrence_id: input.recurrence_id.is_some(),
            recurrence_id: input.recurrence_id.take(),
            is_date: input.is_date,
            locale: None,
            organizer: Organizer::default(),
            privacy: None,
            main_location_id: None,
            description_content_type: None,
            show_without_time: None,
        }
    }

    /// Reads the members that decide how the others convert, and starts the
    /// component with DTSTART and UID. Returns the `recurrenceOverrides` of
    /// an Event or Task.
    ///
    /// The context is filled in place: it is large, and returning it with
    /// the members copied it.
    fn read_members(
        &mut self,
        members: &mut JSMap<'x, I, B>,
        is_entry: bool,
    ) -> Option<JSMap<'x, I, B>> {
        let context = self;
        let mut start = None;
        let mut overrides = None;

        for (key, value) in members.as_mut_vec() {
            let Key::Property(property) = key else {
                continue;
            };
            match (property, value) {
                (JSCalendarProperty::ICalendar, Value::Object(obj)) => {
                    context.ical_component =
                        ICalComponent::from_members(std::mem::take(obj.as_mut_vec()));
                }
                (JSCalendarProperty::MainLocationId, Value::Str(text)) => {
                    context.main_location_id = Some(std::mem::take(text));
                }
                (JSCalendarProperty::TimeZone, Value::Str(text)) => {
                    context.tz = Tz::from_str(text.as_ref()).ok();
                }
                (JSCalendarProperty::EndTimeZone, Value::Str(text)) => {
                    context.tz_end = Tz::from_str(text.as_ref()).ok();
                }
                (JSCalendarProperty::RecurrenceIdTimeZone, Value::Str(text)) => {
                    context.tz_rid = Tz::from_str(text.as_ref()).ok();
                }
                (JSCalendarProperty::Uid, Value::Str(text)) => {
                    context.uid = Some(std::mem::take(text));
                }
                (JSCalendarProperty::Locale, Value::Str(text)) => {
                    context.locale = Some(std::mem::take(text));
                }
                (JSCalendarProperty::OrganizerCalendarAddress, Value::Str(text)) => {
                    context.organizer.address = Some(std::mem::take(text));
                }
                (JSCalendarProperty::SentBy, Value::Str(text)) => {
                    context.organizer.sent_by = Some(std::mem::take(text));
                }
                (JSCalendarProperty::Privacy, Value::Element(JSCalendarValue::Privacy(value))) => {
                    context.privacy = Some(*value);
                }
                (JSCalendarProperty::Privacy, Value::Str(_)) => {
                    context.privacy = Some(JSCalendarPrivacy::Private);
                }
                (JSCalendarProperty::DescriptionContentType, Value::Str(text)) => {
                    context.description_content_type = Some(std::mem::take(text));
                }
                (JSCalendarProperty::Start, Value::Element(JSCalendarValue::DateTime(dt)))
                    if is_entry =>
                {
                    start = dt.to_naive_date_time();
                }
                (JSCalendarProperty::Type, Value::Element(JSCalendarValue::Type(typ))) => {
                    if let Some(component_type) = typ.to_icalendar_component_type() {
                        context.component.component_type = component_type;
                    }
                }
                (JSCalendarProperty::RecurrenceOverrides, Value::Object(obj)) if is_entry => {
                    overrides = Some(std::mem::take(obj));
                }
                _ => (),
            }
        }

        if let Some(overrides) = &mut overrides {
            filter_override_patches(overrides, &mut context.privacy);
        }
        context.add_start(start);
        context.add_uid();

        overrides
    }

    /// The JSON pointer of the object `id` of the map `collection` of this
    /// object, when the conversion reports what it did not convert.
    pub(super) fn pointer_of(
        &self,
        collection: &JSCalendarProperty<I>,
        id: &JSKey<'_, I>,
    ) -> Option<String> {
        self.pointer
            .as_deref()
            .map(|base| child_pointer(base, &[collection.to_cow(), id.to_cow()]))
    }

    /// Adds DTSTART for the local date-time of `start`.
    fn add_start(&mut self, start: Option<civil::DateTime>) {
        if let Some(local) = start
            && let Some(dt) = self.tz.unwrap_or_default().from_local_datetime(local)
        {
            self.start = Some(dt.clone());
            self.component.entries.push(
                ICalendarEntry::new(ICalendarProperty::Dtstart)
                    .restore_converted(&[JSCalendarProperty::Start], &mut self.ical_component)
                    .with_local_date(dt, local, self.is_date),
            );
        }
    }

    fn add_uid(&mut self) {
        if let Some(uid) = &self.uid {
            self.component.entries.push(
                ICalendarEntry::new(ICalendarProperty::Uid)
                    .restore_converted(&[JSCalendarProperty::Uid], &mut self.ical_component)
                    .with_value(uid.to_string()),
            );
        }
    }

    /// Adds ORGANIZER, with the parameters the participants gave it.
    fn add_organizer(&mut self) {
        let organizer = std::mem::take(&mut self.organizer);
        let Some(address) = organizer.address else {
            return;
        };
        let mut entry = ICalendarEntry::new(ICalendarProperty::Organizer);
        entry.params = organizer.params;
        if let Some(sent_by) = organizer.sent_by
            && !entry
                .params
                .iter()
                .any(|param| param.name == ICalendarParameterName::SentBy)
        {
            entry.params.push(ICalendarParameter::sent_by(Uri::parse(
                sent_by.into_owned(),
            )));
        }
        entry.values = vec![ICalendarValue::Text(address.into_owned())];

        // Restore the parameters of Participant objects that only convert to ORGANIZER
        if let Some(participant_id) = organizer.participant_id {
            entry = entry.restore_converted_with_id(
                &[JSCalendarProperty::Participants],
                &mut self.ical_component,
                Some(participant_id.as_str()),
            );
            entry.name = ICalendarProperty::Organizer;
        }

        // Restore the parameters of the ORGANIZER itself. They are read into
        // an entry without a JSID, which would be taken for a part of the path.
        let restored = ICalendarEntry::new(ICalendarProperty::Organizer).restore_converted(
            &[JSCalendarProperty::OrganizerCalendarAddress],
            &mut self.ical_component,
        );
        entry.params.extend(restored.params);

        self.component.entries.push(entry);
    }

    /// Adds the RECURRENCE-ID of an occurrence that has no `recurrenceId`.
    fn add_inherited_recurrence_id(&mut self) {
        if self.add_recurrence_id
            && let Some(dt) = self.recurrence_id.take()
        {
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

    /// Adds SHOW-WITHOUT-TIME, unless it is true and a DATE value says so.
    fn add_show_without_time(&mut self) {
        if let Some(show_without_time) = self.show_without_time.take()
            && (!show_without_time.params.is_empty()
                || matches!(
                    show_without_time.values.first(),
                    Some(ICalendarValue::Boolean(false))
                )
                || !self.component.entries.iter().any(|e| {
                    matches!(
                        e.name,
                        ICalendarProperty::Dtstart
                            | ICalendarProperty::Dtend
                            | ICalendarProperty::Due
                    ) && matches!(
                        e.parameter(&ICalendarParameterName::Value),
                        Some(ICalendarParameterValue::Value(ICalendarValueType::Date))
                    )
                }))
        {
            self.component.entries.push(show_without_time);
        }
    }

    /// Adds the CLASS of an Event or Task, unless a CLASS that was not
    /// converted is restored.
    fn add_class(&mut self) {
        if !matches!(
            self.component.component_type,
            ICalendarComponentType::VEvent | ICalendarComponentType::VTodo
        ) {
            return;
        }
        let privacy = self.privacy;
        let has_preserved_class = self.ical_component.as_mut().is_some_and(|component| {
            component
                .retain_class_property(matches!(privacy, None | Some(JSCalendarPrivacy::Private)))
        });

        if !has_preserved_class && let Some(privacy) = privacy {
            self.component.entries.push(
                ICalendarEntry::new(ICalendarProperty::Class)
                    .with_value(ICalendarClassification::from(privacy))
                    .restore_converted(&[JSCalendarProperty::Privacy], &mut self.ical_component),
            );
        }
    }

    /// Adds what was not converted from iCalendar, and the component to the
    /// calendar, under `parent` if it has one.
    fn finish(&mut self, out: &mut Output<'_>, parent: Option<&mut ICalendarComponent>) {
        let mut component = std::mem::take(&mut self.component);
        if let Some(ical_component) = self.ical_component.take() {
            component = ical_component.restore_unconverted(component, out.ical);
        }

        // The VERSION property is required by RFC 5545 and has no JSCalendar counterpart
        if component.component_type == ICalendarComponentType::VCalendar
            && !component
                .entries
                .iter()
                .any(|entry| entry.name == ICalendarProperty::Version)
        {
            component.entries.push(
                ICalendarEntry::new(ICalendarProperty::Version).with_value("2.0".to_string()),
            );
        }

        let id = if let Some(parent) = parent {
            let id = out.ical.push_component(component);
            parent.component_ids.push(id);
            id
        } else {
            if let Some(root) = out.ical.components.first_mut() {
                *root = component;
            }
            0
        };
        out.record(id, self.pointer.take());
    }
}
