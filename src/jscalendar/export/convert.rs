/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use crate::json::{JsonPointer, Key, Map, Value};
use crate::{
    common::jstype,
    common::{
        IanaParse, PartialDateTime,
        timezone::{Tz, TzTimestamp, ZonedTz},
    },
    diagnostic::{Diagnostic, DiagnosticKind, Location},
    error::ConvertError,
    icalendar::*,
    jscalendar::{
        export::{ConvertedComponent, Sources, State},
        patch,
        upgrade::V1_RECURRENCE_RULES,
        validate::CalendarSchema,
        *,
    },
};
use ahash::AHashSet;
use jiff::SignedDuration;

type JSMap<'x, I, B> = Map<'x, JSCalendarProperty<I>, JSCalendarValue<I, B>>;
use std::str::FromStr;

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
    /// [`DiagnosticKind::NotConverted`]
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
        let Value::Object(mut entries) = self.0 else {
            return Err(jstype::not_an_object::<CalendarSchema<I, B>>().into());
        };
        let wrapped = matches!(
            entries.get(&Key::Property(JSCalendarProperty::Type)),
            Some(Value::Element(JSCalendarValue::Type(
                JSCalendarType::Event | JSCalendarType::Task
            )))
        );
        if wrapped {
            entries = into_group(entries);
        }
        let mut ical = ICalendar::default();
        let pointer = sources.is_some().then(String::new);

        ical.from_jscalendar(
            State {
                tz: Default::default(),
                tz_end: Default::default(),
                tz_rid: Default::default(),
                start: Default::default(),
                recurrence_id: Default::default(),
                uid: Default::default(),
                entries,
                is_date: false,
                default_component_type: ICalendarComponentType::VCalendar,
                pointer,
            },
            None,
            sources,
        );

        Ok((ical, wrapped))
    }

    pub fn into_inner(self) -> Value<'x, JSCalendarProperty<I>, JSCalendarValue<I, B>> {
        self.0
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

impl ICalendar {
    #[allow(clippy::wrong_self_convention)]
    pub(super) fn from_jscalendar<I: JSCalendarId, B: JSCalendarId>(
        &mut self,
        mut state: State<'_, I, B>,
        mut parent_component: Option<&mut ICalendarComponent>,
        sources: &mut Sources,
    ) {
        let mut root_conversions = None;
        let mut locale = None;
        let mut uid = state.uid.map(Cow::Borrowed);
        let mut organizer_address = None;
        let mut organizer_params: Vec<ICalendarParameter> = Vec::new();
        let mut organizer_sent_by = None;
        let mut privacy = None;
        let mut organizer_participant_id = None;
        let mut has_organizer_participant = false;
        let mut main_location_id = None;
        let mut start = None;
        let mut component_type = None;
        let mut description_content_type = None;
        let mut overrides = None;

        // The main object, which every recurrence override inherits from
        // (RFC 8984, Section 4.3.5). Taken before the entries are consumed.
        let override_base = (matches!(
            state.default_component_type,
            ICalendarComponentType::VEvent | ICalendarComponentType::VTodo
        ) && state
            .entries
            .contains_key(&Key::Property(JSCalendarProperty::RecurrenceOverrides)))
        .then(|| override_base(&state.entries));

        state.is_date |= is_date_only(
            &state.entries,
            matches!(
                state.default_component_type,
                ICalendarComponentType::VEvent | ICalendarComponentType::VTodo
            ),
        );

        for (key, value) in state.entries.as_mut_vec() {
            match (key, value) {
                (Key::Property(JSCalendarProperty::ICalendar), Value::Object(obj)) => {
                    root_conversions =
                        ConvertedComponent::try_from_object(std::mem::take(obj.as_mut_vec()));
                }
                (Key::Property(JSCalendarProperty::MainLocationId), Value::Str(text)) => {
                    main_location_id = Some(std::mem::take(text));
                }
                (Key::Property(JSCalendarProperty::TimeZone), Value::Str(text)) => {
                    state.tz = Tz::from_str(text.as_ref()).ok();
                }
                (Key::Property(JSCalendarProperty::EndTimeZone), Value::Str(text)) => {
                    state.tz_end = Tz::from_str(text.as_ref()).ok();
                }
                (Key::Property(JSCalendarProperty::RecurrenceIdTimeZone), Value::Str(text)) => {
                    state.tz_rid = Tz::from_str(text.as_ref()).ok();
                }
                (Key::Property(JSCalendarProperty::Uid), Value::Str(text)) => {
                    uid = Some(std::mem::take(text));
                }
                (Key::Property(JSCalendarProperty::Locale), Value::Str(text)) => {
                    locale = Some(std::mem::take(text));
                }
                (Key::Property(JSCalendarProperty::OrganizerCalendarAddress), Value::Str(text)) => {
                    organizer_address = Some(std::mem::take(text));
                }
                (Key::Property(JSCalendarProperty::SentBy), Value::Str(text)) => {
                    organizer_sent_by = Some(std::mem::take(text));
                }
                (
                    Key::Property(JSCalendarProperty::Privacy),
                    Value::Element(JSCalendarValue::Privacy(value)),
                ) => {
                    privacy = Some(*value);
                }
                (Key::Property(JSCalendarProperty::Privacy), Value::Str(_)) => {
                    privacy = Some(JSCalendarPrivacy::Private);
                }
                (Key::Property(JSCalendarProperty::DescriptionContentType), Value::Str(text)) => {
                    description_content_type = Some(std::mem::take(text));
                }
                (
                    Key::Property(JSCalendarProperty::Start),
                    Value::Element(JSCalendarValue::DateTime(dt)),
                ) if matches!(
                    state.default_component_type,
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo
                ) =>
                {
                    start = dt.to_naive_date_time();
                }
                (
                    Key::Property(JSCalendarProperty::Type),
                    Value::Element(JSCalendarValue::Type(typ)),
                ) => {
                    component_type = typ.to_icalendar_component_type();
                }
                (Key::Property(JSCalendarProperty::RecurrenceOverrides), Value::Object(obj))
                    if matches!(
                        state.default_component_type,
                        ICalendarComponentType::VEvent | ICalendarComponentType::VTodo
                    ) =>
                {
                    overrides = Some(std::mem::take(obj));
                }
                _ => (),
            }
        }

        // Apply override patch objects
        if let Some(overrides) = &mut overrides {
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
                            privacy = Some(override_privacy);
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

        // Build component
        let mut component =
            ICalendarComponent::new(component_type.unwrap_or(state.default_component_type));
        if parent_component.is_none() {
            self.components
                .push(ICalendarComponent::new(ICalendarComponentType::VCalendar));
        }

        // Add start date
        if let Some(start) =
            start.and_then(|dt| state.tz.unwrap_or_default().from_local_datetime(dt))
        {
            state.start = Some(start);
        }
        if let Some(dt) = state.start.clone() {
            let entry = ICalendarEntry::new(ICalendarProperty::Dtstart)
                .import_converted(&[JSCalendarProperty::Start], &mut root_conversions);
            component.entries.push(match start {
                Some(local) => entry.with_local_date(dt, local, state.is_date),
                None => entry.with_date(dt, state.is_date),
            });
        }

        // Add UID
        if let Some(uid) = &uid {
            component.entries.push(
                ICalendarEntry::new(ICalendarProperty::Uid)
                    .import_converted(&[JSCalendarProperty::Uid], &mut root_conversions)
                    .with_value(uid.clone().into_owned()),
            );
        }

        let mut show_without_time = None;
        let mut add_recurrence_id = state.recurrence_id.is_some();
        for (key, value) in state.entries.into_vec() {
            let Key::Property(property) = key else {
                component.insert_jsprop(&[key.to_string().as_ref()], value);
                continue;
            };

            match (&property, value, &component.component_type) {
                (
                    JSCalendarProperty::Links,
                    Value::Object(obj),
                    ICalendarComponentType::VEvent
                    | ICalendarComponentType::VTodo
                    | ICalendarComponentType::VCalendar,
                ) => {
                    component.import_links(obj, &mut root_conversions);
                }
                (
                    JSCalendarProperty::Participants,
                    Value::Object(obj),
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                ) => {
                    for (name, value) in obj.into_vec() {
                        let Value::Object(mut value) = value else {
                            continue;
                        };
                        let pointer = state.pointer.as_deref().map(|base| {
                            join_pointer::<I>(
                                base,
                                &[property.to_string().as_ref(), name.to_string().as_ref()],
                            )
                        });

                        let mut item_conversions = ConvertedComponent::build(&mut value);
                        // Kept in case the participant converts to no property or
                        // component, to be carried as it is.
                        let component_entries = component.entries.len();
                        let unaddressed = (!matches!(
                            value.get(&Key::Property(JSCalendarProperty::CalendarAddress)),
                            Some(Value::Str(_))
                        ))
                        .then(|| value.clone());
                        // The properties that convert to parameters of the
                        // ATTENDEE, which a participant without a
                        // "calendarAddress" does not have: they are carried as
                        // they are instead.
                        let attendee_properties = if unaddressed.is_some() {
                            value
                                .as_mut_vec()
                                .extract_if(.., |(sub_property, _)| {
                                    matches!(
                                        sub_property,
                                        Key::Property(
                                            JSCalendarProperty::DelegatedFrom
                                                | JSCalendarProperty::DelegatedTo
                                                | JSCalendarProperty::Email
                                                | JSCalendarProperty::ExpectReply
                                                | JSCalendarProperty::Kind
                                                | JSCalendarProperty::MemberOf
                                                | JSCalendarProperty::ParticipationStatus
                                                | JSCalendarProperty::Progress
                                                | JSCalendarProperty::Roles
                                                | JSCalendarProperty::SentBy
                                        )
                                    )
                                })
                                .collect()
                        } else {
                            Vec::new()
                        };
                        let mut entry = ICalendarEntry::new(ICalendarProperty::Attendee);
                        let mut participant =
                            ICalendarComponent::new(ICalendarComponentType::Participant);
                        let mut participant_name = None;
                        let mut calendar_address = None;
                        let mut status = None;
                        let mut progress = None;
                        let mut description = None;
                        let mut description_content_type = None;
                        let mut is_uuid5_key = false;

                        for (sub_property, value) in value.into_vec() {
                            match (sub_property, value) {
                                (
                                    Key::Property(JSCalendarProperty::CalendarAddress),
                                    Value::Str(text),
                                ) => {
                                    is_uuid5_key = uuid5(text.as_ref()) == name.to_string();
                                    calendar_address = Some(text);
                                }
                                (
                                    Key::Property(JSCalendarProperty::DelegatedFrom),
                                    Value::Str(text),
                                ) => {
                                    entry.params.push(ICalendarParameter::delegated_from(
                                        Uri::parse(text.into_owned()),
                                    ));
                                }
                                (
                                    Key::Property(JSCalendarProperty::DelegatedTo),
                                    Value::Str(text),
                                ) => {
                                    entry.params.push(ICalendarParameter::delegated_to(
                                        Uri::parse(text.into_owned()),
                                    ));
                                }
                                (Key::Property(JSCalendarProperty::Email), Value::Str(text)) => {
                                    entry.params.push(ICalendarParameter::email(Uri::parse(
                                        text.into_owned(),
                                    )));
                                }
                                (
                                    Key::Property(JSCalendarProperty::ExpectReply),
                                    Value::Bool(value),
                                ) => {
                                    entry.params.push(ICalendarParameter::rsvp(value));
                                }
                                (
                                    Key::Property(JSCalendarProperty::Kind),
                                    Value::Element(JSCalendarValue::ParticipantKind(kind)),
                                ) => {
                                    entry.params.push(ICalendarParameter::cutype(match kind {
                                        JSCalendarParticipantKind::Individual => {
                                            ICalendarUserTypes::Individual
                                        }
                                        JSCalendarParticipantKind::Group => {
                                            ICalendarUserTypes::Group
                                        }
                                        JSCalendarParticipantKind::Resource => {
                                            ICalendarUserTypes::Resource
                                        }
                                        JSCalendarParticipantKind::Location => {
                                            ICalendarUserTypes::Room
                                        }
                                    }));
                                }
                                (Key::Property(JSCalendarProperty::Kind), Value::Str(text)) => {
                                    entry
                                        .params
                                        .push(ICalendarParameter::cutype(text.to_lowercase()));
                                }
                                (
                                    Key::Property(JSCalendarProperty::MemberOf),
                                    Value::Object(obj),
                                ) => {
                                    for key in obj.into_expanded_boolean_set() {
                                        entry.params.push(ICalendarParameter::member(Uri::parse(
                                            key.into_string(),
                                        )));
                                    }
                                }
                                (Key::Property(JSCalendarProperty::Name), Value::Str(text)) => {
                                    participant_name = Some(text);
                                }
                                (
                                    Key::Property(JSCalendarProperty::ParticipationStatus),
                                    Value::Element(JSCalendarValue::ParticipationStatus(status_)),
                                ) => {
                                    status = Some(status_);
                                }
                                (
                                    Key::Property(JSCalendarProperty::Progress),
                                    Value::Element(JSCalendarValue::Progress(progress_)),
                                ) => {
                                    progress = Some(progress_);
                                }
                                (Key::Property(JSCalendarProperty::Roles), Value::Object(obj)) => {
                                    for key in obj.into_expanded_boolean_set() {
                                        match key {
                                            Key::Property(JSCalendarProperty::ParticipantRole(
                                                role,
                                            )) => {
                                                let role = match role {
                                                    JSCalendarParticipantRole::Optional => {
                                                        ICalendarParticipationRole::OptParticipant
                                                    }
                                                    JSCalendarParticipantRole::Informational => {
                                                        ICalendarParticipationRole::NonParticipant
                                                    }
                                                    JSCalendarParticipantRole::Chair => {
                                                        ICalendarParticipationRole::Chair
                                                    }
                                                    JSCalendarParticipantRole::Required => {
                                                        ICalendarParticipationRole::ReqParticipant
                                                    }
                                                    JSCalendarParticipantRole::Owner => {
                                                        ICalendarParticipationRole::Owner
                                                    }
                                                };
                                                entry.params.push(ICalendarParameter::role(role));
                                            }
                                            key => {
                                                component.insert_jsprop::<I, B>(
                                                    &[
                                                        property.to_string().as_ref(),
                                                        name.to_string().as_ref(),
                                                        JSCalendarProperty::Roles::<I>
                                                            .to_string()
                                                            .as_ref(),
                                                        key.to_string().as_ref(),
                                                    ],
                                                    Value::Bool(true),
                                                );
                                            }
                                        }
                                    }
                                }
                                (Key::Property(JSCalendarProperty::SentBy), Value::Str(text)) => {
                                    entry.params.push(ICalendarParameter::sent_by(Uri::parse(
                                        text.into_owned(),
                                    )));
                                }
                                (
                                    Key::Property(JSCalendarProperty::Description),
                                    Value::Str(text),
                                ) => {
                                    description = Some(text);
                                }
                                (
                                    Key::Property(JSCalendarProperty::DescriptionContentType),
                                    Value::Str(text),
                                ) => {
                                    description_content_type = Some(text);
                                }
                                (Key::Property(JSCalendarProperty::Links), Value::Object(obj)) => {
                                    participant.import_links(obj, &mut item_conversions);
                                }
                                (
                                    Key::Property(JSCalendarProperty::PercentComplete),
                                    Value::Number(number),
                                ) => {
                                    participant.entries.push(
                                        ICalendarEntry::new(ICalendarProperty::PercentComplete)
                                            .with_value(number.cast_to_i64())
                                            .import_converted(
                                                &[JSCalendarProperty::PercentComplete],
                                                &mut item_conversions,
                                            ),
                                    );
                                }
                                (
                                    Key::Property(
                                        JSCalendarProperty::Type | JSCalendarProperty::ICalendar,
                                    ),
                                    _,
                                ) => {}
                                (sub_property, value) => {
                                    if item_conversions.is_none() {
                                        component.insert_jsprop(
                                            &[
                                                property.to_string().as_ref(),
                                                name.to_string().as_ref(),
                                                sub_property.to_string().as_ref(),
                                            ],
                                            value,
                                        );
                                    } else {
                                        participant.insert_jsprop(
                                            &[
                                                property.to_string().as_ref(),
                                                name.to_string().as_ref(),
                                                sub_property.to_string().as_ref(),
                                            ],
                                            value,
                                        );
                                    }
                                }
                            }
                        }

                        match (description, description_content_type) {
                            (Some(description), Some(content_type)) => {
                                participant.entries.push(
                                    ICalendarEntry::new(ICalendarProperty::StyledDescription)
                                        .with_param(ICalendarParameter::fmttype(
                                            content_type.into_owned(),
                                        ))
                                        .with_value(description.into_owned())
                                        .import_converted(
                                            &[JSCalendarProperty::Description],
                                            &mut item_conversions,
                                        ),
                                );
                            }
                            (Some(description), None) => {
                                participant.entries.push(
                                    ICalendarEntry::new(ICalendarProperty::Description)
                                        .with_value(description.into_owned())
                                        .import_converted(
                                            &[JSCalendarProperty::Description],
                                            &mut item_conversions,
                                        ),
                                );
                            }
                            _ => {}
                        }

                        match (status, progress) {
                            (
                                Some(JSCalendarParticipationStatus::Accepted) | None,
                                Some(progress),
                            ) => {
                                let partstat = match progress {
                                    JSCalendarProgress::NeedsAction => {
                                        Some(ICalendarParticipationStatus::NeedsAction)
                                    }
                                    JSCalendarProgress::InProcess => {
                                        Some(ICalendarParticipationStatus::InProcess)
                                    }
                                    JSCalendarProgress::Completed => {
                                        Some(ICalendarParticipationStatus::Completed)
                                    }
                                    JSCalendarProgress::Failed => {
                                        Some(ICalendarParticipationStatus::Failed)
                                    }
                                    // Not a valid Participant progress value per section 4.4.5
                                    JSCalendarProgress::Cancelled => None,
                                };
                                if let Some(partstat) = partstat {
                                    entry.params.push(ICalendarParameter::partstat(partstat));
                                }
                            }
                            (Some(status), _) => {
                                entry
                                    .params
                                    .push(ICalendarParameter::partstat(match status {
                                        JSCalendarParticipationStatus::Accepted => {
                                            ICalendarParticipationStatus::Accepted
                                        }
                                        JSCalendarParticipationStatus::Declined => {
                                            ICalendarParticipationStatus::Declined
                                        }
                                        JSCalendarParticipationStatus::NeedsAction => {
                                            ICalendarParticipationStatus::NeedsAction
                                        }
                                        JSCalendarParticipationStatus::Tentative => {
                                            ICalendarParticipationStatus::Tentative
                                        }
                                        JSCalendarParticipationStatus::Delegated => {
                                            ICalendarParticipationStatus::Delegated
                                        }
                                    }));
                            }
                            _ => {}
                        }

                        let has_component =
                            !participant.entries.is_empty() || item_conversions.is_some();
                        let has_entry = !entry.params.is_empty() || item_conversions.is_none();
                        let is_organizer = organizer_address.is_some()
                            && organizer_address == calendar_address
                            && !has_organizer_participant;
                        has_organizer_participant |= is_organizer;

                        /*
                         The "owner" role needs not convert to the ROLE parameter of the
                         ATTENDEE property if the Participant object converts to both the
                         ATTENDEE and ORGANIZER property.
                        */

                        if is_organizer {
                            entry.params.retain(|param| {
                                !matches!(
                                    (&param.name, &param.value),
                                    (
                                        ICalendarParameterName::Role,
                                        ICalendarParameterValue::Role(
                                            ICalendarParticipationRole::Owner
                                        )
                                    )
                                )
                            });
                        }

                        if let Some(calendar_address) = calendar_address {
                            let calendar_address =
                                ICalendarValue::Uri(Uri::parse(calendar_address.into_owned()));

                            if has_component {
                                participant.entries.push(
                                    ICalendarEntry::new(ICalendarProperty::CalendarAddress)
                                        .with_value(calendar_address.clone()),
                                );
                            }
                            if has_entry {
                                entry.values.push(calendar_address);
                            }
                        }

                        if let Some(participant_name) = participant_name {
                            if has_component {
                                participant.entries.push(
                                    ICalendarEntry::new(ICalendarProperty::Summary)
                                        .with_value(participant_name.as_ref().to_string())
                                        .import_converted(
                                            &[JSCalendarProperty::Name],
                                            &mut item_conversions,
                                        ),
                                );
                            }
                            if has_entry {
                                entry
                                    .params
                                    .push(ICalendarParameter::cn(participant_name.into_owned()));
                            }
                        }

                        // Without a "calendarAddress" there is no ATTENDEE, and without
                        // properties of its own no PARTICIPANT.
                        if !has_component && let Some(unaddressed) = unaddressed {
                            component.entries.truncate(component_entries);
                            component.insert_jsprop(
                                &[property.to_string().as_ref(), name.to_string().as_ref()],
                                Value::Object(unaddressed),
                            );
                            continue;
                        }
                        for (sub_property, value) in attendee_properties {
                            component.insert_jsprop(
                                &[
                                    property.to_string().as_ref(),
                                    name.to_string().as_ref(),
                                    sub_property.to_string().as_ref(),
                                ],
                                value,
                            );
                        }

                        /*
                         The Participant object converts to an ATTENDEE property and PARTICIPANT
                         component, unless it is fully represented by the ORGANIZER property:
                         its "calendarAddress" property value matches the
                         "organizerCalendarAddress" property value, it does not have any role
                         but the "owner" role set, and it only has properties set that convert
                         to ORGANIZER parameters.
                        */

                        let is_organizer_only = is_organizer
                            && !has_component
                            && entry.params.iter().all(|param| {
                                matches!(
                                    param.name,
                                    ICalendarParameterName::Cn
                                        | ICalendarParameterName::Email
                                        | ICalendarParameterName::SentBy
                                )
                            });

                        let participant_id = name.into_string();

                        if is_organizer_only {
                            organizer_params.append(&mut entry.params);
                            if !is_uuid5_key {
                                organizer_params
                                    .push(ICalendarParameter::jsid(participant_id.clone()));
                            }
                            organizer_participant_id = Some(participant_id.clone());
                        } else if is_organizer {
                            organizer_params.extend(
                                entry
                                    .params
                                    .iter()
                                    .filter(|param| {
                                        matches!(
                                            param.name,
                                            ICalendarParameterName::Cn
                                                | ICalendarParameterName::Email
                                                | ICalendarParameterName::SentBy
                                        )
                                    })
                                    .cloned(),
                            );
                        }

                        if has_component {
                            if !is_uuid5_key {
                                participant.entries.push(
                                    ICalendarEntry::new(ICalendarProperty::Jsid)
                                        .with_value(participant_id.clone()),
                                );
                            }
                            if let Some(item_conversions) = item_conversions {
                                participant = item_conversions.apply_conversions(participant, self);
                            }
                            let id = self.push_component(participant);
                            record(sources, id, pointer);
                            component.component_ids.push(id);
                        }

                        if !entry.values.is_empty() && !is_organizer_only {
                            let mut attendee = entry.import_converted_with_id(
                                &[JSCalendarProperty::Participants],
                                &mut root_conversions,
                                Some(participant_id.as_str()),
                            );
                            if !is_uuid5_key {
                                attendee.add_param(ICalendarParameter::jsid(participant_id));
                            }

                            component.entries.push(attendee);
                        }
                    }
                }
                (
                    JSCalendarProperty::Alerts,
                    Value::Object(obj),
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                ) => {
                    let mut alerts = Vec::new();
                    let mut has_related_to = false;

                    for (name, value) in obj.into_vec() {
                        let Value::Object(mut value) = value else {
                            continue;
                        };
                        let pointer = state.pointer.as_deref().map(|base| {
                            join_pointer::<I>(
                                base,
                                &[property.to_string().as_ref(), name.to_string().as_ref()],
                            )
                        });

                        let mut item_conversions = ConvertedComponent::build(&mut value);
                        let mut alert = ICalendarComponent::new(ICalendarComponentType::VAlarm);

                        for (sub_property, value) in value.into_vec() {
                            match (sub_property, value) {
                                (
                                    Key::Property(
                                        JSCalendarProperty::Type | JSCalendarProperty::ICalendar,
                                    ),
                                    _,
                                ) => {}
                                (
                                    Key::Property(JSCalendarProperty::Acknowledged),
                                    Value::Element(JSCalendarValue::DateTime(dt)),
                                ) => {
                                    alert.entries.push(
                                        ICalendarEntry::new(ICalendarProperty::Acknowledged)
                                            .with_value(PartialDateTime::from_utc_timestamp(
                                                dt.timestamp,
                                            ))
                                            .import_converted(
                                                &[JSCalendarProperty::Acknowledged],
                                                &mut item_conversions,
                                            ),
                                    );
                                }
                                (
                                    Key::Property(JSCalendarProperty::Action),
                                    Value::Element(JSCalendarValue::AlertAction(action)),
                                ) => {
                                    alert.entries.push(
                                        ICalendarEntry::new(ICalendarProperty::Action)
                                            .with_value(ICalendarValue::Action(match action {
                                                JSCalendarAlertAction::Display => {
                                                    ICalendarAction::Display
                                                }
                                                JSCalendarAlertAction::Email => {
                                                    ICalendarAction::Email
                                                }
                                            }))
                                            .import_converted(
                                                &[JSCalendarProperty::Action],
                                                &mut item_conversions,
                                            ),
                                    );
                                }
                                (
                                    Key::Property(JSCalendarProperty::RelatedTo),
                                    Value::Object(obj),
                                ) => {
                                    has_related_to = true;
                                    alert.import_relations(obj, &mut item_conversions);
                                }
                                (
                                    Key::Property(JSCalendarProperty::Trigger),
                                    Value::Object(obj),
                                ) if is_unknown_trigger(&obj) => {
                                    // An UnknownTrigger, which implementations
                                    // "MUST preserve" (draft-ietf-calext-
                                    // jscalendarbis, Section 3.5.1), has no
                                    // TRIGGER. Keep it whole, with its "@type".
                                    alert.insert_jsprop(
                                        &[JSCalendarProperty::Trigger::<I>.to_string().as_ref()],
                                        Value::Object(obj),
                                    );
                                }
                                (
                                    Key::Property(JSCalendarProperty::Trigger),
                                    Value::Object(obj),
                                ) => {
                                    let mut offset = None;
                                    let mut rel_to = None;
                                    let mut when = None;

                                    for (key, value) in obj.into_vec() {
                                        match (key, value) {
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
                                                rel_to = Some(value);
                                            }
                                            (
                                                Key::Property(JSCalendarProperty::When),
                                                Value::Element(JSCalendarValue::DateTime(value)),
                                            ) => {
                                                when = Some(value);
                                            }
                                            (Key::Property(JSCalendarProperty::Type), _) => {}
                                            (key, value) => {
                                                alert.insert_jsprop(
                                                    &[
                                                        JSCalendarProperty::Trigger::<I>
                                                            .to_string()
                                                            .as_ref(),
                                                        key.to_string().as_ref(),
                                                    ],
                                                    value,
                                                );
                                            }
                                        }
                                    }

                                    if let Some(when) = when {
                                        alert.entries.push(
                                            ICalendarEntry::new(ICalendarProperty::Trigger)
                                                .with_param(ICalendarParameter::value(
                                                    ICalendarValueType::DateTime,
                                                ))
                                                .with_value(PartialDateTime::from_utc_timestamp(
                                                    when.timestamp,
                                                ))
                                                .import_converted(
                                                    &[
                                                        JSCalendarProperty::Trigger,
                                                        JSCalendarProperty::When,
                                                    ],
                                                    &mut item_conversions,
                                                ),
                                        );
                                    } else if let Some(offset) = offset {
                                        alert.entries.push(
                                            ICalendarEntry::new(ICalendarProperty::Trigger)
                                                .with_param_opt(rel_to.map(|rel_to| {
                                                    ICalendarParameter::related(match rel_to {
                                                        JSCalendarRelativeTo::Start => {
                                                            ICalendarRelated::Start
                                                        }
                                                        JSCalendarRelativeTo::End => {
                                                            ICalendarRelated::End
                                                        }
                                                    })
                                                }))
                                                .with_value(offset)
                                                .import_converted(
                                                    &[
                                                        JSCalendarProperty::Trigger,
                                                        JSCalendarProperty::Offset,
                                                    ],
                                                    &mut item_conversions,
                                                ),
                                        );
                                    }
                                }
                                (sub_property, value) => {
                                    alert
                                        .insert_jsprop(&[sub_property.to_string().as_ref()], value);
                                }
                            }
                        }

                        if let Some(item_conversions) = item_conversions {
                            alert = item_conversions.apply_conversions(alert, self);
                        }

                        if !alert.entries.is_empty() {
                            alert.entries.push(
                                ICalendarEntry::new(ICalendarProperty::Jsid)
                                    .with_value(name.to_string().into_owned()),
                            );
                            alerts.push((alert, pointer));
                        }
                    }

                    // Map RELATED-TO properties
                    let mut alert_mappings = Vec::new();
                    if has_related_to {
                        alert_mappings = alerts
                            .iter()
                            .filter_map(|(alert, _)| {
                                Some((alert.jsid()?.to_string(), alert.uid()?.to_string()))
                            })
                            .collect();
                    }
                    for (mut alert, pointer) in alerts {
                        if has_related_to {
                            for related_to in alert.properties_mut(&ICalendarProperty::RelatedTo) {
                                if let Some(ICalendarValue::Text(related_to)) =
                                    related_to.values.first_mut()
                                    && let Some((_, uid)) =
                                        alert_mappings.iter().find(|(jsid, _)| jsid == related_to)
                                {
                                    *related_to = uid.clone();
                                }
                            }
                        }
                        let id = self.push_component(alert);
                        record(sources, id, pointer);
                        component.component_ids.push(id);
                    }
                }
                (
                    JSCalendarProperty::Keywords,
                    Value::Object(obj),
                    ICalendarComponentType::VEvent
                    | ICalendarComponentType::VTodo
                    | ICalendarComponentType::VCalendar,
                ) => {
                    component.entries.push(
                        ICalendarEntry::new(ICalendarProperty::Categories)
                            .with_values(
                                obj.into_expanded_boolean_set()
                                    .map(|v| ICalendarValue::Text(v.into_string()))
                                    .collect(),
                            )
                            .import_converted(
                                &[JSCalendarProperty::Keywords],
                                &mut root_conversions,
                            ),
                    );
                }
                (
                    JSCalendarProperty::Privacy,
                    Value::Element(JSCalendarValue::Privacy(_)),
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                ) => {}
                (
                    JSCalendarProperty::Color,
                    Value::Str(text),
                    ICalendarComponentType::VEvent
                    | ICalendarComponentType::VTodo
                    | ICalendarComponentType::VCalendar,
                ) => {
                    component.entries.push(
                        ICalendarEntry::new(ICalendarProperty::Color)
                            .with_value(text.into_owned())
                            .import_converted(&[JSCalendarProperty::Color], &mut root_conversions),
                    );
                }
                (
                    JSCalendarProperty::Categories,
                    Value::Object(obj),
                    ICalendarComponentType::VEvent
                    | ICalendarComponentType::VTodo
                    | ICalendarComponentType::VCalendar,
                ) => {
                    for value in obj.into_expanded_boolean_set() {
                        component.entries.push(
                            ICalendarEntry::new(ICalendarProperty::Concept)
                                .with_value(ICalendarValue::Text(value.into_string()))
                                .import_converted(
                                    &[JSCalendarProperty::Categories],
                                    &mut root_conversions,
                                ),
                        );
                    }
                }
                (
                    JSCalendarProperty::VirtualLocations,
                    Value::Object(obj),
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                ) => {
                    for (name, value) in obj.into_vec() {
                        let mut entry = ICalendarEntry::new(ICalendarProperty::Conference);
                        let mut is_uuid5_key = false;

                        for (sub_property, value) in value.into_expanded_object() {
                            match (sub_property, value) {
                                (
                                    Key::Property(JSCalendarProperty::Features),
                                    Value::Object(obj),
                                ) => {
                                    for key in obj.into_expanded_boolean_set() {
                                        let value = match key {
                                            Key::Property(
                                                JSCalendarProperty::VirtualLocationFeature(feature),
                                            ) => ICalendarParameterValue::Feature(match feature {
                                                JSCalendarVirtualLocationFeature::Audio => {
                                                    ICalendarFeatureType::Audio
                                                }
                                                JSCalendarVirtualLocationFeature::Chat => {
                                                    ICalendarFeatureType::Chat
                                                }
                                                JSCalendarVirtualLocationFeature::Feed => {
                                                    ICalendarFeatureType::Feed
                                                }
                                                JSCalendarVirtualLocationFeature::Moderator => {
                                                    ICalendarFeatureType::Moderator
                                                }
                                                JSCalendarVirtualLocationFeature::Phone => {
                                                    ICalendarFeatureType::Phone
                                                }
                                                JSCalendarVirtualLocationFeature::Screen => {
                                                    ICalendarFeatureType::Screen
                                                }
                                                JSCalendarVirtualLocationFeature::Video => {
                                                    ICalendarFeatureType::Video
                                                }
                                            }),
                                            other => ICalendarParameterValue::Text(
                                                other.to_string().into_owned(),
                                            ),
                                        };
                                        entry.params.push(ICalendarParameter::feature(value));
                                    }
                                }
                                (Key::Property(JSCalendarProperty::Name), Value::Str(text)) => {
                                    entry
                                        .params
                                        .push(ICalendarParameter::label(text.into_owned()));
                                }
                                (Key::Property(JSCalendarProperty::Uri), Value::Str(text)) => {
                                    is_uuid5_key = uuid5(text.as_ref()) == name.to_string();
                                    entry
                                        .values
                                        .push(ICalendarValue::Uri(Uri::parse(text.into_owned())));
                                }
                                (
                                    Key::Property(
                                        JSCalendarProperty::Type | JSCalendarProperty::ICalendar,
                                    ),
                                    _,
                                ) => {}
                                (sub_property, value) => {
                                    component.insert_jsprop(
                                        &[
                                            JSCalendarProperty::VirtualLocations::<I>
                                                .to_string()
                                                .as_ref(),
                                            name.to_string().as_ref(),
                                            sub_property.to_string().as_ref(),
                                        ],
                                        value,
                                    );
                                }
                            }
                        }

                        if !is_uuid5_key {
                            entry.add_param(ICalendarParameter::jsid(name.into_string()));
                        }

                        component.entries.push(entry.import_converted(
                            &[JSCalendarProperty::VirtualLocations],
                            &mut root_conversions,
                        ));
                    }
                }
                (
                    JSCalendarProperty::Title,
                    Value::Str(text),
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                ) => {
                    component.entries.push(
                        ICalendarEntry::new(ICalendarProperty::Summary)
                            .with_param_opt(
                                locale
                                    .as_ref()
                                    .map(|locale| ICalendarParameter::language(locale.to_string())),
                            )
                            .with_value(text.into_owned())
                            .import_converted(&[JSCalendarProperty::Title], &mut root_conversions),
                    );
                }
                (
                    JSCalendarProperty::Title,
                    Value::Str(text),
                    ICalendarComponentType::VCalendar,
                ) => {
                    component.entries.push(
                        ICalendarEntry::new(ICalendarProperty::Name)
                            .with_param_opt(
                                locale
                                    .as_ref()
                                    .map(|locale| ICalendarParameter::language(locale.to_string())),
                            )
                            .with_value(text.into_owned())
                            .import_converted(&[JSCalendarProperty::Title], &mut root_conversions),
                    );
                }
                (
                    JSCalendarProperty::Locations,
                    Value::Object(obj),
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                ) => {
                    let has_multi_location = obj.len() > 1;
                    for (name, value) in obj.into_vec() {
                        let Value::Object(mut value) = value else {
                            continue;
                        };
                        let pointer = state.pointer.as_deref().map(|base| {
                            join_pointer::<I>(
                                base,
                                &[property.to_string().as_ref(), name.to_string().as_ref()],
                            )
                        });
                        let mut item_conversions = ConvertedComponent::build(&mut value);
                        let is_main_location = main_location_id
                            .as_ref()
                            .is_some_and(|l| l == &name.to_string());
                        let mut is_uuid5_key = false;
                        let mut location = (item_conversions
                            .as_ref()
                            .is_some_and(|v| v.name.is_location())
                            || value.iter().any(|(k, v)| match (k, v) {
                                (
                                    Key::Property(
                                        JSCalendarProperty::Links
                                        | JSCalendarProperty::LocationTypes
                                        | JSCalendarProperty::Description,
                                    ),
                                    _,
                                ) => true,
                                (
                                    Key::Property(JSCalendarProperty::Coordinates),
                                    Value::Str(uri),
                                ) => uri.strip_prefix("geo:").is_none_or(|v| {
                                    !v.as_bytes()
                                        .iter()
                                        .all(|b| matches!(b, b'0'..=b'9' | b'.' | b',' | b'-'))
                                }),
                                _ => false,
                            })
                            || (has_multi_location && !is_main_location))
                            .then_some(ICalendarComponent::new(ICalendarComponentType::VLocation));

                        for (sub_property, value) in value.into_vec() {
                            match (sub_property, value) {
                                (
                                    Key::Property(JSCalendarProperty::LocationTypes),
                                    Value::Object(obj),
                                ) => {
                                    if let Some(location) = &mut location {
                                        location.entries.push(
                                            ICalendarEntry::new(ICalendarProperty::LocationType)
                                                .import_converted(
                                                    &[JSCalendarProperty::LocationTypes],
                                                    &mut item_conversions,
                                                )
                                                .with_values(
                                                    obj.into_expanded_boolean_set()
                                                        .map(|v| {
                                                            ICalendarValue::Text(v.into_string())
                                                        })
                                                        .collect(),
                                                ),
                                        );
                                    }
                                }
                                (Key::Property(JSCalendarProperty::Name), Value::Str(text)) => {
                                    is_uuid5_key |= uuid5(text.as_ref()) == name.to_string();

                                    if let Some(location) = &mut location {
                                        location.entries.push(
                                            ICalendarEntry::new(ICalendarProperty::Name)
                                                .import_converted(
                                                    &[JSCalendarProperty::Name],
                                                    &mut item_conversions,
                                                )
                                                .with_value(text.clone().into_owned()),
                                        );
                                    }

                                    if location.is_none() || is_main_location {
                                        component.entries.push(
                                            ICalendarEntry::new(ICalendarProperty::Location)
                                                .with_param_opt((!is_uuid5_key).then(|| {
                                                    ICalendarParameter::jsid(
                                                        name.clone().into_string(),
                                                    )
                                                }))
                                                .with_param_opt(
                                                    (has_multi_location)
                                                        .then(|| ICalendarParameter::derived(true)),
                                                )
                                                .with_value(text.into_owned())
                                                .import_converted(
                                                    &[JSCalendarProperty::Locations],
                                                    &mut root_conversions,
                                                ),
                                        );
                                    }
                                }
                                (
                                    Key::Property(JSCalendarProperty::Description),
                                    Value::Str(text),
                                ) => {
                                    if let Some(location) = &mut location {
                                        location.entries.push(
                                            ICalendarEntry::new(ICalendarProperty::Description)
                                                .import_converted(
                                                    &[JSCalendarProperty::Description],
                                                    &mut item_conversions,
                                                )
                                                .with_value(text.clone().into_owned()),
                                        );
                                    }
                                }
                                (
                                    Key::Property(JSCalendarProperty::Coordinates),
                                    Value::Str(text),
                                ) => {
                                    is_uuid5_key |= uuid5(text.as_ref()) == name.to_string();
                                    if let Some(location) = &mut location {
                                        let entry =
                                            ICalendarEntry::new(ICalendarProperty::Coordinates)
                                                .import_converted(
                                                    &[JSCalendarProperty::Coordinates],
                                                    &mut item_conversions,
                                                );
                                        location.entries.push(
                                            if entry.name == ICalendarProperty::Geo {
                                                entry.with_values(parse_geo(text))
                                            } else {
                                                entry.with_value(Uri::parse(text.into_owned()))
                                            },
                                        );
                                    } else {
                                        component.entries.push(
                                            ICalendarEntry::new(ICalendarProperty::Geo)
                                                .with_param_opt((!is_uuid5_key).then(|| {
                                                    ICalendarParameter::jsid(
                                                        name.clone().into_string(),
                                                    )
                                                }))
                                                .with_values(parse_geo(text))
                                                .import_converted(
                                                    &[JSCalendarProperty::Locations],
                                                    &mut root_conversions,
                                                ),
                                        );
                                    }
                                }
                                (Key::Property(JSCalendarProperty::Links), Value::Object(obj)) => {
                                    if let Some(location) = &mut location {
                                        location.import_links(obj, &mut item_conversions);
                                    }
                                }
                                (
                                    Key::Property(
                                        JSCalendarProperty::Type | JSCalendarProperty::ICalendar,
                                    ),
                                    _,
                                ) => {}
                                (sub_property, value) => {
                                    if let Some(location) = &mut location {
                                        location.insert_jsprop(
                                            &[sub_property.to_string().as_ref()],
                                            value,
                                        );
                                    } else {
                                        component.insert_jsprop(
                                            &[
                                                JSCalendarProperty::Locations::<I>
                                                    .to_string()
                                                    .as_ref(),
                                                name.to_string().as_ref(),
                                                sub_property.to_string().as_ref(),
                                            ],
                                            value,
                                        );
                                    }
                                }
                            }
                        }

                        if let Some(mut location) = location {
                            if !is_uuid5_key {
                                location.entries.push(
                                    ICalendarEntry::new(ICalendarProperty::Jsid)
                                        .with_value(name.to_string().into_owned()),
                                );
                            }
                            if let Some(item_conversions) = item_conversions {
                                location = item_conversions.apply_conversions(location, self);
                            }
                            let id = self.push_component(location);
                            record(sources, id, pointer);
                            component.component_ids.push(id);
                        }
                    }
                }
                (
                    JSCalendarProperty::Created,
                    Value::Element(JSCalendarValue::DateTime(dt)),
                    ICalendarComponentType::VEvent
                    | ICalendarComponentType::VTodo
                    | ICalendarComponentType::VCalendar,
                ) => {
                    component.entries.push(
                        ICalendarEntry::new(ICalendarProperty::Created)
                            .with_value(PartialDateTime::from_utc_timestamp(dt.timestamp))
                            .import_converted(
                                &[JSCalendarProperty::Created],
                                &mut root_conversions,
                            ),
                    );
                }
                (
                    JSCalendarProperty::Description,
                    Value::Str(text),
                    ICalendarComponentType::VEvent
                    | ICalendarComponentType::VTodo
                    | ICalendarComponentType::VCalendar,
                ) => {
                    if let Some(description_content_type) = description_content_type.take() {
                        component.entries.push(
                            ICalendarEntry::new(ICalendarProperty::StyledDescription)
                                .with_value(text.into_owned())
                                .with_param(ICalendarParameter::fmttype(
                                    description_content_type.into_owned(),
                                ))
                                .import_converted(
                                    &[JSCalendarProperty::Description],
                                    &mut root_conversions,
                                ),
                        );
                    } else {
                        component.entries.push(
                            ICalendarEntry::new(ICalendarProperty::Description)
                                .with_value(text.into_owned())
                                .import_converted(
                                    &[JSCalendarProperty::Description],
                                    &mut root_conversions,
                                ),
                        );
                    }
                }
                (
                    JSCalendarProperty::RecurrenceRule,
                    Value::Object(obj),
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                ) => {
                    let (rrule, unknown) =
                        recurrence_rule(&obj, state.tz.unwrap_or_default(), state.is_date);
                    for (key, value) in unknown {
                        component.insert_jsprop(
                            &[
                                JSCalendarProperty::RecurrenceRule::<I>.to_string().as_ref(),
                                key.to_string().as_ref(),
                            ],
                            value,
                        );
                    }

                    component.entries.push(
                        ICalendarEntry::new(ICalendarProperty::Rrule)
                            .with_value(rrule)
                            .import_converted(
                                &[JSCalendarProperty::RecurrenceRule],
                                &mut root_conversions,
                            ),
                    );
                }
                (
                    JSCalendarProperty::Updated,
                    Value::Element(JSCalendarValue::DateTime(dt)),
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                ) => {
                    component.entries.push(
                        ICalendarEntry::new(ICalendarProperty::Dtstamp)
                            .with_value(PartialDateTime::from_utc_timestamp(dt.timestamp))
                            .import_converted(
                                &[JSCalendarProperty::Updated],
                                &mut root_conversions,
                            ),
                    );
                }
                (
                    JSCalendarProperty::Updated,
                    Value::Element(JSCalendarValue::DateTime(dt)),
                    ICalendarComponentType::VCalendar,
                ) => {
                    component.entries.push(
                        ICalendarEntry::new(ICalendarProperty::LastModified)
                            .with_value(PartialDateTime::from_utc_timestamp(dt.timestamp))
                            .import_converted(
                                &[JSCalendarProperty::Updated],
                                &mut root_conversions,
                            ),
                    );
                }
                (
                    JSCalendarProperty::Due,
                    Value::Element(JSCalendarValue::DateTime(dt)),
                    ICalendarComponentType::VTodo,
                ) => {
                    if let Some(local) = dt.to_naive_date_time()
                        && let Some(dt) = state.tz.unwrap_or_default().from_local_datetime(local)
                    {
                        component.entries.push(
                            ICalendarEntry::new(ICalendarProperty::Due)
                                .import_converted(&[JSCalendarProperty::Due], &mut root_conversions)
                                .with_local_date(dt, local, state.is_date),
                        );
                    }
                }
                (
                    JSCalendarProperty::RecurrenceId,
                    Value::Element(JSCalendarValue::DateTime(dt)),
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                ) => {
                    if let Some(dt) = dt.to_naive_date_time().and_then(|dt| {
                        state
                            .tz_rid
                            .or(state.tz)
                            .unwrap_or_default()
                            .from_local_datetime(dt)
                    }) {
                        add_recurrence_id = false;
                        component.entries.push(
                            ICalendarEntry::new(ICalendarProperty::RecurrenceId)
                                .import_converted(
                                    &[JSCalendarProperty::RecurrenceId],
                                    &mut root_conversions,
                                )
                                .with_date(dt, state.is_date),
                        );
                    }
                }
                (
                    JSCalendarProperty::Duration,
                    Value::Element(JSCalendarValue::Duration(duration)),
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                ) => {
                    let entry = ICalendarEntry::new(if state.tz_end.is_none() {
                        ICalendarProperty::Duration
                    } else {
                        ICalendarProperty::Dtend
                    })
                    .import_converted(&[JSCalendarProperty::Duration], &mut root_conversions);
                    if entry.name == ICalendarProperty::Dtend {
                        if let Some(end) = state.start.as_ref().and_then(|start| {
                            start
                                .checked_add(SignedDuration::from_secs(duration.as_seconds()))
                                .ok()
                        }) {
                            component.entries.push(
                                entry.with_date(
                                    state
                                        .tz_end
                                        .map(|tz_end| end.with_tz(tz_end))
                                        .unwrap_or(end),
                                    state.is_date,
                                ),
                            );
                        } else {
                            component.insert_jsprop::<I, B>(
                                &[property.to_string().as_ref()],
                                Value::Element(JSCalendarValue::Duration(duration)),
                            );
                        }
                    } else {
                        component.entries.push(entry.with_value(duration));
                    }
                }
                (
                    JSCalendarProperty::EstimatedDuration,
                    Value::Element(JSCalendarValue::Duration(duration)),
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                ) => {
                    component.entries.push(
                        ICalendarEntry::new(ICalendarProperty::EstimatedDuration)
                            .with_value(duration)
                            .import_converted(
                                &[JSCalendarProperty::EstimatedDuration],
                                &mut root_conversions,
                            ),
                    );
                }
                (
                    JSCalendarProperty::Method,
                    Value::Element(JSCalendarValue::Method(method)),
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                ) => {
                    if let Some(parent_component) = &mut parent_component
                        && !parent_component.has_property(&ICalendarProperty::Method)
                    {
                        parent_component.entries.push(
                            ICalendarEntry::new(ICalendarProperty::Method).with_value(method),
                        );
                    }
                }
                (
                    JSCalendarProperty::PercentComplete,
                    Value::Number(number),
                    ICalendarComponentType::VTodo,
                ) => {
                    component.entries.push(
                        ICalendarEntry::new(ICalendarProperty::PercentComplete)
                            .with_value(number.cast_to_i64())
                            .import_converted(
                                &[JSCalendarProperty::PercentComplete],
                                &mut root_conversions,
                            ),
                    );
                }
                (
                    JSCalendarProperty::Priority,
                    Value::Number(number),
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                ) => {
                    component.entries.push(
                        ICalendarEntry::new(ICalendarProperty::Priority)
                            .with_value(number.cast_to_i64())
                            .import_converted(
                                &[JSCalendarProperty::Priority],
                                &mut root_conversions,
                            ),
                    );
                }
                (
                    JSCalendarProperty::Sequence,
                    Value::Number(number),
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                ) => {
                    component.entries.push(
                        ICalendarEntry::new(ICalendarProperty::Sequence)
                            .with_value(number.cast_to_i64())
                            .import_converted(
                                &[JSCalendarProperty::Sequence],
                                &mut root_conversions,
                            ),
                    );
                }
                (
                    JSCalendarProperty::ProdId,
                    Value::Str(text),
                    ICalendarComponentType::VCalendar,
                ) => {
                    component.entries.push(
                        ICalendarEntry::new(ICalendarProperty::Prodid)
                            .with_value(text.into_owned())
                            .import_converted(&[JSCalendarProperty::ProdId], &mut root_conversions),
                    );
                }
                (
                    JSCalendarProperty::RelatedTo,
                    Value::Object(obj),
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                ) => {
                    component.import_relations(obj, &mut root_conversions);
                }
                (
                    JSCalendarProperty::ShowWithoutTime,
                    Value::Bool(value),
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                ) => {
                    show_without_time = Some(
                        ICalendarEntry::new(ICalendarProperty::ShowWithoutTime)
                            .with_value(value)
                            .import_converted(
                                &[JSCalendarProperty::ShowWithoutTime],
                                &mut root_conversions,
                            ),
                    );
                }
                (
                    JSCalendarProperty::Progress,
                    Value::Element(JSCalendarValue::Progress(value)),
                    ICalendarComponentType::VTodo,
                ) => {
                    component.entries.push(
                        ICalendarEntry::new(ICalendarProperty::Status)
                            .with_value(match value {
                                JSCalendarProgress::NeedsAction => ICalendarStatus::NeedsAction,
                                JSCalendarProgress::InProcess => ICalendarStatus::InProcess,
                                JSCalendarProgress::Completed => ICalendarStatus::Completed,
                                JSCalendarProgress::Failed => ICalendarStatus::Failed,
                                JSCalendarProgress::Cancelled => ICalendarStatus::Cancelled,
                            })
                            .import_converted(
                                &[JSCalendarProperty::Progress],
                                &mut root_conversions,
                            ),
                    );
                }
                (
                    JSCalendarProperty::Status,
                    Value::Element(JSCalendarValue::EventStatus(value)),
                    ICalendarComponentType::VEvent,
                ) => {
                    component.entries.push(
                        ICalendarEntry::new(ICalendarProperty::Status)
                            .with_value(match value {
                                JSCalendarEventStatus::Confirmed => ICalendarStatus::Confirmed,
                                JSCalendarEventStatus::Cancelled => ICalendarStatus::Cancelled,
                                JSCalendarEventStatus::Tentative => ICalendarStatus::Tentative,
                            })
                            .import_converted(&[JSCalendarProperty::Status], &mut root_conversions),
                    );
                }
                (
                    JSCalendarProperty::Status | JSCalendarProperty::Progress,
                    Value::Str(text),
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                ) => {
                    component.entries.push(
                        ICalendarEntry::new(ICalendarProperty::Status)
                            .with_value(
                                ICalendarStatus::parse(text.as_bytes())
                                    .map(ICalendarValue::Status)
                                    .unwrap_or_else(|| ICalendarValue::Text(text.into_owned())),
                            )
                            .import_converted(&[JSCalendarProperty::Status], &mut root_conversions),
                    );
                }
                (
                    JSCalendarProperty::Source,
                    Value::Str(text),
                    ICalendarComponentType::VCalendar,
                ) => {
                    component.entries.push(
                        ICalendarEntry::new(ICalendarProperty::Source)
                            .with_value(Uri::parse(text.into_owned()))
                            .import_converted(&[JSCalendarProperty::Source], &mut root_conversions),
                    );
                }
                (
                    JSCalendarProperty::FreeBusyStatus,
                    Value::Element(JSCalendarValue::FreeBusyStatus(value)),
                    ICalendarComponentType::VEvent | ICalendarComponentType::VTodo,
                ) => {
                    component.entries.push(
                        ICalendarEntry::new(ICalendarProperty::Transp)
                            .with_value(match value {
                                JSCalendarFreeBusyStatus::Free => {
                                    ICalendarTransparency::Transparent
                                }
                                JSCalendarFreeBusyStatus::Busy => ICalendarTransparency::Opaque,
                            })
                            .import_converted(
                                &[JSCalendarProperty::FreeBusyStatus],
                                &mut root_conversions,
                            ),
                    );
                }
                (
                    JSCalendarProperty::Entries,
                    Value::Array(items),
                    ICalendarComponentType::VCalendar,
                ) => {
                    for (index, item) in items.into_iter().enumerate() {
                        if let Some(entries) = item.into_object() {
                            let pointer = state.pointer.as_deref().map(|base| {
                                join_pointer::<I>(
                                    base,
                                    &[
                                        JSCalendarProperty::Entries::<I>.to_string().as_ref(),
                                        &index.to_string(),
                                    ],
                                )
                            });
                            self.from_jscalendar(
                                State {
                                    tz: None,
                                    tz_end: None,
                                    tz_rid: None,
                                    start: None,
                                    recurrence_id: None,
                                    uid: None,
                                    entries,
                                    is_date: false,
                                    default_component_type: ICalendarComponentType::VEvent,
                                    pointer,
                                },
                                Some(&mut component),
                                sources,
                            );
                        }
                    }
                }

                // Skip previously processed properties
                (
                    JSCalendarProperty::Type
                    | JSCalendarProperty::ICalendar
                    | JSCalendarProperty::Uid
                    | JSCalendarProperty::MainLocationId
                    | JSCalendarProperty::Start
                    | JSCalendarProperty::TimeZone
                    | JSCalendarProperty::EndTimeZone
                    | JSCalendarProperty::RecurrenceIdTimeZone
                    | JSCalendarProperty::Locale
                    | JSCalendarProperty::OrganizerCalendarAddress
                    | JSCalendarProperty::SentBy
                    | JSCalendarProperty::DescriptionContentType
                    | JSCalendarProperty::Version
                    | JSCalendarProperty::RecurrenceOverrides,
                    _,
                    _,
                )
                | (_, Value::Null, _) => {}
                (property, value, _) => {
                    component.insert_jsprop(&[property.to_string().as_ref()], value);
                }
            }
        }

        // Process recurrence overrides
        if let Some(overrides) = overrides {
            let mut exdates = Vec::new();
            let mut rdates = Vec::new();
            let converted_props = root_conversions.as_ref().map(|conv| {
                conv.converted_props
                    .iter()
                    .filter_map(|(keys, _)| match (keys.first()?, keys.get(1)?) {
                        (
                            Key::Property(JSCalendarProperty::RecurrenceOverrides),
                            Key::Property(JSCalendarProperty::DateTime(dt)),
                        ) => Some(*dt),
                        _ => None,
                    })
                    .collect::<AHashSet<_>>()
            });

            for (key, value) in overrides.into_vec() {
                let pointer = state.pointer.as_deref().map(|base| {
                    join_pointer::<I>(
                        base,
                        &[
                            JSCalendarProperty::RecurrenceOverrides::<I>
                                .to_string()
                                .as_ref(),
                            key.to_string().as_ref(),
                        ],
                    )
                });
                let (Key::Property(JSCalendarProperty::DateTime(jsdt)), Value::Object(mut obj)) =
                    (key, value)
                else {
                    continue;
                };
                let Some(dt) = jsdt
                    .to_naive_date_time()
                    .and_then(|dt| state.tz.unwrap_or_default().from_local_datetime(dt))
                else {
                    continue;
                };
                let has_converted_prop = converted_props
                    .as_ref()
                    .is_some_and(|props| props.contains(&jsdt));

                // RDATE with value type PERIOD
                if has_converted_prop
                    && obj.len() == 1
                    && let Some(Value::Element(JSCalendarValue::Duration(duration))) =
                        obj.get(&Key::Property(JSCalendarProperty::Duration))
                {
                    let duration = duration.clone();
                    let mut entry = ICalendarEntry::new(ICalendarProperty::Rdate)
                        .import_converted(
                            &[
                                JSCalendarProperty::RecurrenceOverrides,
                                JSCalendarProperty::DateTime(jsdt),
                            ],
                            &mut root_conversions,
                        )
                        .with_period(dt, duration);
                    entry.name = ICalendarProperty::Rdate;
                    component.entries.push(entry);
                    continue;
                }

                if !obj.is_empty() {
                    if !obj.contains_key_value(
                        &Key::Property(JSCalendarProperty::Excluded),
                        &Value::Bool(true),
                    ) {
                        if let Some(base) = &override_base {
                            let (instance, error) = patch::occurrence(base, Some(jsdt), Some(&obj));
                            if error.is_some() {
                                // The occurrence is converted without the invalid patch,
                                // which is kept as is so that it survives a round trip.
                                component.insert_jsprop(
                                    &[
                                        JSCalendarProperty::<I>::RecurrenceOverrides
                                            .to_string()
                                            .as_ref(),
                                        jsdt.to_rfc3339().as_str(),
                                    ],
                                    Value::Object(obj),
                                );
                            }
                            obj = instance;
                        }
                        if let Some(privacy) = privacy {
                            obj.insert_unchecked(
                                Key::Property(JSCalendarProperty::Privacy),
                                Value::Element(JSCalendarValue::Privacy(privacy)),
                            );
                        }
                        if let Some(address) = &organizer_address
                            && obj
                                .get(&Key::Property(JSCalendarProperty::Participants))
                                .and_then(Value::as_object)
                                .is_some_and(|participants| {
                                    participants.iter().any(|(_, participant)| {
                                        matches!(
                                            participant.as_object().and_then(|participant| {
                                                participant.get(&Key::Property(
                                                    JSCalendarProperty::CalendarAddress,
                                                ))
                                            }),
                                            Some(Value::Str(participant_address))
                                                if participant_address == address
                                        )
                                    })
                                })
                        {
                            obj.insert_unchecked(
                                Key::Property(JSCalendarProperty::OrganizerCalendarAddress),
                                Value::Str(address.clone()),
                            );
                            if let Some(sent_by) = &organizer_sent_by {
                                obj.insert_unchecked(
                                    Key::Property(JSCalendarProperty::SentBy),
                                    Value::Str(sent_by.clone()),
                                );
                            }
                        }
                        self.from_jscalendar(
                            State {
                                tz: state.tz,
                                tz_end: state.tz_end,
                                tz_rid: state.tz_rid,
                                start: None,
                                recurrence_id: Some(dt),
                                entries: obj,
                                uid: uid.as_deref(),
                                is_date: state.is_date,
                                default_component_type: component.component_type.clone(),
                                pointer,
                            },
                            parent_component.as_deref_mut(),
                            sources,
                        );
                    } else {
                        // EXDATE
                        if has_converted_prop {
                            component.entries.push(
                                ICalendarEntry::new(ICalendarProperty::Exdate)
                                    .import_converted(
                                        &[
                                            JSCalendarProperty::RecurrenceOverrides,
                                            JSCalendarProperty::DateTime(jsdt),
                                        ],
                                        &mut root_conversions,
                                    )
                                    .with_date(dt, state.is_date),
                            );
                        } else {
                            exdates.push(dt);
                        }
                    }
                } else {
                    // RDATE
                    if has_converted_prop {
                        component.entries.push(
                            ICalendarEntry::new(ICalendarProperty::Rdate)
                                .import_converted(
                                    &[
                                        JSCalendarProperty::RecurrenceOverrides,
                                        JSCalendarProperty::DateTime(jsdt),
                                    ],
                                    &mut root_conversions,
                                )
                                .with_date(dt, state.is_date),
                        );
                    } else {
                        rdates.push(dt)
                    }
                }
            }

            for (prop, values) in [
                (ICalendarProperty::Rdate, rdates),
                (ICalendarProperty::Exdate, exdates),
            ] {
                if !values.is_empty() {
                    component
                        .entries
                        .push(ICalendarEntry::new(prop).with_dates(values, state.is_date));
                }
            }
        }

        // Add organizer, if not present in participants
        if let Some(organizer_address) = organizer_address {
            let mut organizer = ICalendarEntry::new(ICalendarProperty::Organizer);
            if let Some(sent_by) = organizer_sent_by
                && !organizer_params
                    .iter()
                    .any(|param| param.name == ICalendarParameterName::SentBy)
            {
                organizer_params.push(ICalendarParameter::sent_by(Uri::parse(
                    sent_by.into_owned(),
                )));
            }
            organizer.params = organizer_params;
            organizer.values = vec![ICalendarValue::Text(organizer_address.into_owned())];

            // Restore the parameters of Participant objects that only convert to ORGANIZER
            if let Some(participant_id) = organizer_participant_id {
                organizer = organizer.import_converted_with_id(
                    &[JSCalendarProperty::Participants],
                    &mut root_conversions,
                    Some(participant_id.as_str()),
                );
                organizer.name = ICalendarProperty::Organizer;
            }

            component.entries.push(organizer);
        }

        // Add parent recurrence ID
        if add_recurrence_id && let Some(dt) = state.recurrence_id {
            component.entries.push(
                ICalendarEntry::new(ICalendarProperty::RecurrenceId)
                    .import_converted(&[JSCalendarProperty::RecurrenceId], &mut root_conversions)
                    .with_date(dt, state.is_date),
            );
        }

        // Add showWithoutTime: true unless there are times with DATE types
        if let Some(show_without_time) = show_without_time
            && (!show_without_time.params.is_empty()
                || matches!(
                    show_without_time.values.first(),
                    Some(ICalendarValue::Boolean(false))
                )
                || !component.entries.iter().any(|e| {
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
            component.entries.push(show_without_time);
        }

        if matches!(
            component.component_type,
            ICalendarComponentType::VEvent | ICalendarComponentType::VTodo
        ) {
            let has_preserved_class = root_conversions.as_mut().is_some_and(|conversions| {
                conversions.retain_class_property(matches!(
                    privacy,
                    None | Some(JSCalendarPrivacy::Private)
                ))
            });

            if !has_preserved_class && let Some(privacy) = privacy {
                component.entries.push(
                    ICalendarEntry::new(ICalendarProperty::Class)
                        .with_value(match privacy {
                            JSCalendarPrivacy::Public => ICalendarClassification::Public,
                            JSCalendarPrivacy::Private => ICalendarClassification::Private,
                            JSCalendarPrivacy::Secret => ICalendarClassification::Confidential,
                        })
                        .import_converted(&[JSCalendarProperty::Privacy], &mut root_conversions),
                );
            }
        }

        if let Some(root_conversions) = root_conversions {
            component = root_conversions.apply_conversions(component, self);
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

        let id = if let Some(parent_component) = parent_component {
            let id = self.push_component(component);
            parent_component.component_ids.push(id);
            id
        } else {
            if let Some(root) = self.components.first_mut() {
                *root = component;
            }
            0
        };
        record(sources, id, state.pointer);
    }

    pub fn push_component(&mut self, component: ICalendarComponent) -> u32 {
        let comp_num = self.components.len();
        self.components.push(component);
        comp_num as u32
    }
}

impl ICalendarComponent {
    fn import_links<I: JSCalendarId, B: JSCalendarId>(
        &mut self,
        obj: Map<'_, JSCalendarProperty<I>, JSCalendarValue<I, B>>,
        conversion: &mut Option<ConvertedComponent<'_, I, B>>,
    ) {
        let mut has_url = self
            .entries
            .iter()
            .any(|entry| entry.name == ICalendarProperty::Url);

        for (name, value) in obj.into_vec() {
            let mut entry = ICalendarEntry::new(ICalendarProperty::Link);
            let mut link_rel = None;
            let mut title = None;
            let mut has_display = false;
            let mut is_uuid5_key = false;

            for (sub_property, value) in value.into_expanded_object() {
                match (sub_property, value) {
                    (
                        Key::Property(JSCalendarProperty::Type | JSCalendarProperty::ICalendar),
                        _,
                    ) => {}
                    (Key::Property(JSCalendarProperty::Href), Value::Str(text)) => {
                        is_uuid5_key = uuid5(text.as_ref()) == name.to_string();
                        entry
                            .values
                            .push(ICalendarValue::Uri(Uri::parse(text.into_owned())));
                    }
                    (Key::Property(JSCalendarProperty::ContentType), Value::Str(text)) => {
                        entry
                            .params
                            .push(ICalendarParameter::fmttype(text.into_owned()));
                    }
                    (Key::Property(JSCalendarProperty::Size), Value::Number(number)) => {
                        entry
                            .params
                            .push(ICalendarParameter::size(number.cast_to_u64()));
                    }
                    (
                        Key::Property(JSCalendarProperty::Rel),
                        Value::Element(JSCalendarValue::LinkRelation(relation)),
                    ) => {
                        link_rel = Some(relation);
                    }
                    (Key::Property(JSCalendarProperty::Display), Value::Object(obj)) => {
                        has_display = true;
                        for key in obj.into_expanded_boolean_set() {
                            let value = match key {
                                Key::Property(JSCalendarProperty::LinkDisplay(display)) => {
                                    ICalendarParameterValue::Display(match display {
                                        JSCalendarLinkDisplay::Badge => ICalendarDisplayType::Badge,
                                        JSCalendarLinkDisplay::Graphic => {
                                            ICalendarDisplayType::Graphic
                                        }
                                        JSCalendarLinkDisplay::Fullsize => {
                                            ICalendarDisplayType::Fullsize
                                        }
                                        JSCalendarLinkDisplay::Thumbnail => {
                                            ICalendarDisplayType::Thumbnail
                                        }
                                    })
                                }
                                other => {
                                    ICalendarParameterValue::Text(other.to_string().into_owned())
                                }
                            };
                            entry.params.push(ICalendarParameter::display(value));
                        }
                    }
                    (Key::Property(JSCalendarProperty::Title), Value::Str(text)) => {
                        title = Some(text.into_owned());
                    }
                    (sub_property, value) => {
                        self.insert_jsprop(
                            &[
                                JSCalendarProperty::Links::<I>.to_string().as_ref(),
                                name.to_string().as_ref(),
                                sub_property.to_string().as_ref(),
                            ],
                            value,
                        );
                    }
                }
            }

            /*
             Which iCalendar property to choose is implementation-specific. As a guideline,
             stopping at the first matching criteria:

             1. Choose ATTACH if the "rel" property value is "enclosure".
             2. Choose IMAGE if the "rel" property value is "icon".
             3. Choose URL if the "rel" property value is "describedby" and no URL property
                is set in the iCalendar component.
             4. Choose LINK otherwise.
            */

            entry.name = match link_rel {
                Some(LinkRelation::Enclosure) => ICalendarProperty::Attach,
                Some(LinkRelation::Icon) => ICalendarProperty::Image,
                Some(LinkRelation::Describedby) => ICalendarProperty::Url,
                None if has_display => ICalendarProperty::Image,
                _ => ICalendarProperty::Link,
            };

            let link_id = name.into_string();
            let mut entry = entry.import_converted_with_id(
                &[JSCalendarProperty::Links],
                conversion,
                Some(link_id.as_str()),
            );
            if !is_uuid5_key {
                entry.add_param(ICalendarParameter::jsid(link_id));
            };

            // At most one URL property is allowed per component
            if entry.name == ICalendarProperty::Url {
                if !has_url {
                    has_url = true;
                } else {
                    entry.name = ICalendarProperty::Link;
                }
            }

            /*
             The LINKREL parameter is not specified for the ATTACH, IMAGE and URL properties.
             For interoperability, implementations SHOULD NOT set the LINKREL parameter on
             these properties.
            */

            if let Some(relation) = link_rel
                && entry.name == ICalendarProperty::Link
            {
                entry.add_param(ICalendarParameter::linkrel(relation));
            }

            /*
             The "title" property converts to the FILENAME parameter for the ATTACH and IMAGE
             properties. It converts to the LABEL parameter for the LINK and URL properties.
            */

            if let Some(title) = title {
                entry.add_param(
                    if matches!(
                        entry.name,
                        ICalendarProperty::Attach | ICalendarProperty::Image
                    ) {
                        ICalendarParameter::filename(title)
                    } else {
                        ICalendarParameter::label(title)
                    },
                );
            }

            self.entries.push(entry);
        }
    }

    fn import_relations<I: JSCalendarId, B: JSCalendarId>(
        &mut self,
        obj: Map<'_, JSCalendarProperty<I>, JSCalendarValue<I, B>>,
        conversion: &mut Option<ConvertedComponent<'_, I, B>>,
    ) {
        for (name, value) in obj.into_vec() {
            let mut entry = ICalendarEntry::new(ICalendarProperty::RelatedTo);

            for (sub_property, value) in value.into_expanded_object() {
                match (sub_property, value) {
                    (Key::Property(JSCalendarProperty::Relation), Value::Object(obj)) => {
                        for key in obj.into_expanded_boolean_set() {
                            let value = match key {
                                Key::Property(JSCalendarProperty::RelationValue(relation)) => {
                                    ICalendarParameterValue::Reltype(match relation {
                                        JSCalendarRelation::First => {
                                            ICalendarRelationshipType::First
                                        }
                                        JSCalendarRelation::Next => ICalendarRelationshipType::Next,
                                        JSCalendarRelation::Child => {
                                            ICalendarRelationshipType::Child
                                        }
                                        JSCalendarRelation::Parent => {
                                            ICalendarRelationshipType::Parent
                                        }
                                        JSCalendarRelation::Snooze => {
                                            ICalendarRelationshipType::Snooze
                                        }
                                    })
                                }
                                other => {
                                    ICalendarParameterValue::Text(other.to_string().into_owned())
                                }
                            };
                            entry.params.push(ICalendarParameter::reltype(value));
                        }
                    }
                    (
                        Key::Property(JSCalendarProperty::Type | JSCalendarProperty::ICalendar),
                        _,
                    ) => {}
                    (sub_property, value) => {
                        self.insert_jsprop(
                            &[
                                JSCalendarProperty::RelatedTo::<I>.to_string().as_ref(),
                                name.to_string().as_ref(),
                                sub_property.to_string().as_ref(),
                            ],
                            value,
                        );
                    }
                }
            }

            self.entries.push(
                entry
                    .with_value(name.into_string())
                    .import_converted(&[JSCalendarProperty::RelatedTo], conversion),
            );
        }
    }

    fn insert_jsprop<I: JSCalendarId, B: JSCalendarId>(
        &mut self,
        path: &[&str],
        value: Value<'_, JSCalendarProperty<I>, JSCalendarValue<I, B>>,
    ) {
        self.entries.push(
            ICalendarEntry::new(ICalendarProperty::Jsprop)
                .with_param(ICalendarParameter::jsptr(JsonPointer::<
                    JSCalendarProperty<I>,
                >::encode(path)))
                .with_value(serde_json::to_string(&value).unwrap_or_default()),
        );
    }
}

/// The pointer of a property of the object at `base`.
fn join_pointer<I: JSCalendarId>(base: &str, parts: &[&str]) -> String {
    let parts = JsonPointer::<JSCalendarProperty<I>>::encode(parts);
    if base.is_empty() {
        parts
    } else {
        format!("{base}/{parts}")
    }
}

/// Records the object an output component was converted from.
fn record(sources: &mut Sources, component: u32, pointer: Option<String>) {
    if let (Some(sources), Some(pointer)) = (sources, pointer) {
        sources.push((component, pointer));
    }
}

/// A [`DiagnosticKind::NotConverted`] for each `JSPROP` of `ical`, at the
/// pointer of its object and its `JSPTR`. A lone Event or Task was converted
/// as the only entry of a Group, so its pointers are rebased on it.
fn not_converted<I: JSCalendarId, B: JSCalendarId>(
    ical: &ICalendar,
    sources: Vec<(u32, String)>,
    wrapped: bool,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for (component, pointer) in sources {
        let Some(entries) = ical.components.get(component as usize).map(|c| &c.entries) else {
            continue;
        };
        for entry in entries {
            if entry.name != ICalendarProperty::Jsprop {
                continue;
            }
            let Some(jsptr) =
                entry
                    .params
                    .iter()
                    .find_map(|param| match (&param.name, &param.value) {
                        (ICalendarParameterName::Jsptr, ICalendarParameterValue::Text(jsptr)) => {
                            Some(jsptr.as_str())
                        }
                        _ => None,
                    })
            else {
                continue;
            };
            let full = if pointer.is_empty() {
                jsptr.to_string()
            } else {
                format!("{pointer}/{jsptr}")
            };
            let full = match full.strip_prefix("entries/0") {
                Some(rest) if wrapped => rest.strip_prefix('/').unwrap_or(rest).to_string(),
                _ => full,
            };
            let property = jstype::property_name::<CalendarSchema<I, B>>(
                if wrapped {
                    JSCalendarType::Event
                } else {
                    JSCalendarType::Group
                },
                &full,
            );
            diagnostics.push(Diagnostic::new(
                Location::Json(full),
                property,
                DiagnosticKind::NotConverted,
            ));
        }
    }
    diagnostics
}

/// A RecurrenceRule property without an iCalendar form, and its value.
pub(crate) type UnknownRuleProperty<'x, I, B> = (
    JSCalendarProperty<I>,
    Value<'x, JSCalendarProperty<I>, JSCalendarValue<I, B>>,
);

/// The iCalendar form of a JSCalendar RecurrenceRule, whose `until` is a
/// local date-time in `tz`, and the properties it has no iCalendar form for.
pub(crate) fn recurrence_rule<'x, I: JSCalendarId, B: JSCalendarId>(
    obj: &JSMap<'x, I, B>,
    tz: Tz,
    is_date: bool,
) -> (ICalendarRecurrenceRule, Vec<UnknownRuleProperty<'x, I, B>>) {
    let mut rrule = ICalendarRecurrenceRule::default();
    let mut unknown = Vec::new();

    for (key, value) in obj.iter() {
        let Key::Property(key) = key else {
            continue;
        };
        match (key, value) {
            (JSCalendarProperty::Frequency, Value::Element(JSCalendarValue::Frequency(value))) => {
                rrule.freq = *value;
            }
            (JSCalendarProperty::Until, Value::Element(JSCalendarValue::DateTime(value))) => {
                rrule.until = value
                    .to_naive_date_time()
                    .and_then(|dt| tz.from_local_datetime(dt))
                    .map(|dt| {
                        if is_date {
                            PartialDateTime::from_date_timestamp(dt.to_naive_timestamp())
                        } else {
                            PartialDateTime::from_utc_timestamp(dt.timestamp().as_second())
                        }
                    });
            }
            (JSCalendarProperty::Count, Value::Number(value)) => {
                rrule.count = Some(value.cast_to_u64() as u32);
            }
            (JSCalendarProperty::Interval, Value::Number(value)) => {
                rrule.interval = Some(value.cast_to_u64() as u16);
            }
            (JSCalendarProperty::BySecond, Value::Array(value)) => {
                rrule.bysecond = value
                    .iter()
                    .filter_map(|v| v.as_i64().and_then(|n| u8::try_from(n).ok()))
                    .collect();
            }
            (JSCalendarProperty::ByMinute, Value::Array(value)) => {
                rrule.byminute = value
                    .iter()
                    .filter_map(|v| v.as_i64().and_then(|n| u8::try_from(n).ok()))
                    .collect();
            }
            (JSCalendarProperty::ByHour, Value::Array(value)) => {
                rrule.byhour = value
                    .iter()
                    .filter_map(|v| v.as_i64().and_then(|n| u8::try_from(n).ok()))
                    .collect();
            }
            (JSCalendarProperty::ByDay, Value::Array(value)) => {
                for item in value {
                    let mut weekday = None;
                    let mut ordwk = None;
                    let Value::Object(item) = item else {
                        continue;
                    };

                    for (key, value) in item.iter() {
                        match (key, value) {
                            (
                                Key::Property(JSCalendarProperty::Day),
                                Value::Element(JSCalendarValue::Weekday(value)),
                            ) => {
                                weekday = Some(*value);
                            }
                            (
                                Key::Property(JSCalendarProperty::NthOfPeriod),
                                Value::Number(value),
                            ) => {
                                ordwk = i16::try_from(value.cast_to_i64()).ok();
                            }
                            _ => {}
                        }
                    }

                    if let Some(weekday) = weekday {
                        rrule.byday.push(ICalendarDay { weekday, ordwk });
                    }
                }
            }
            (JSCalendarProperty::ByMonthDay, Value::Array(value)) => {
                rrule.bymonthday = value
                    .iter()
                    .filter_map(|v| v.as_i64().and_then(|n| i8::try_from(n).ok()))
                    .collect();
            }
            (JSCalendarProperty::ByYearDay, Value::Array(value)) => {
                rrule.byyearday = value
                    .iter()
                    .filter_map(|v| v.as_i64().and_then(|n| i16::try_from(n).ok()))
                    .collect();
            }
            (JSCalendarProperty::ByWeekNo, Value::Array(value)) => {
                rrule.byweekno = value
                    .iter()
                    .filter_map(|v| v.as_i64().and_then(|n| i8::try_from(n).ok()))
                    .collect();
            }
            (JSCalendarProperty::ByMonth, Value::Array(value)) => {
                rrule.bymonth = value
                    .iter()
                    .filter_map(|v| v.as_str().and_then(|v| ICalendarMonth::parse(v.as_bytes())))
                    .collect();
            }
            (JSCalendarProperty::BySetPosition, Value::Array(value)) => {
                rrule.bysetpos = value
                    .iter()
                    .filter_map(|v| v.as_i64().and_then(|n| i32::try_from(n).ok()))
                    .collect();
            }
            (
                JSCalendarProperty::FirstDayOfWeek,
                Value::Element(JSCalendarValue::Weekday(value)),
            ) => {
                rrule.wkst = Some(*value);
            }
            (JSCalendarProperty::Rscale, Value::Element(JSCalendarValue::CalendarScale(value))) => {
                rrule.rscale = Some(value.clone());
            }
            (JSCalendarProperty::Skip, Value::Element(JSCalendarValue::Skip(value))) => {
                rrule.skip = Some(*value);
            }
            (JSCalendarProperty::Type | JSCalendarProperty::ICalendar, _) => {}
            (key, value) => {
                unknown.push((key.clone(), value.clone()));
            }
        }
    }
    (rrule, unknown)
}

/// Whether the object's date-times convert to iCalendar DATE values.
///
/// In the iCalendar component, the value data types of the DTSTART, DUE and
/// RECURRENCE-ID properties all MUST be of the same form, either DATE, or DATE WITH
/// LOCAL TIME, or DATE WITH UTC TIME. It MUST be DATE if the "showWithoutTime"
/// property value is "true", the "timeZone" property value is not set, and the time
/// component is zero in the values of the "start", "due", "duration",
/// "estimatedDuration", "recurrenceId" properties, and the RecurrenceRule object's
/// "until" property, and in any key of the "recurrenceOverrides" property value.
pub(crate) fn is_date_only<I: JSCalendarId, B: JSCalendarId>(
    entries: &JSMap<'_, I, B>,
    is_event_or_task: bool,
) -> bool {
    let mut show_without_time = false;
    let mut has_time_zone = false;
    let mut has_time = false;
    for (key, value) in entries.iter() {
        let Key::Property(property) = key else {
            continue;
        };
        match (property, value) {
            (JSCalendarProperty::TimeZone, Value::Str(_)) => has_time_zone = true,
            (JSCalendarProperty::ShowWithoutTime, Value::Bool(value)) => {
                show_without_time = *value;
            }
            (JSCalendarProperty::Start, Value::Element(JSCalendarValue::DateTime(dt)))
                if is_event_or_task =>
            {
                has_time |= !dt.is_start_of_day();
            }
            (
                JSCalendarProperty::Due | JSCalendarProperty::RecurrenceId,
                Value::Element(JSCalendarValue::DateTime(dt)),
            ) => has_time |= !dt.is_start_of_day(),
            (
                JSCalendarProperty::Duration | JSCalendarProperty::EstimatedDuration,
                Value::Element(JSCalendarValue::Duration(duration)),
            ) => {
                has_time |= duration.hours != 0 || duration.minutes != 0 || duration.seconds != 0;
            }
            (JSCalendarProperty::RecurrenceRule, Value::Object(rule)) => {
                if let Some(Value::Element(JSCalendarValue::DateTime(dt))) =
                    rule.get(&Key::Property(JSCalendarProperty::Until))
                {
                    has_time |= !dt.is_start_of_day();
                }
            }
            (JSCalendarProperty::RecurrenceOverrides, Value::Object(overrides))
                if is_event_or_task =>
            {
                has_time |= overrides.iter().any(|(key, _)| {
                    matches!(key, Key::Property(JSCalendarProperty::DateTime(dt))
                        if !dt.is_start_of_day())
                });
            }
            _ => {}
        }
    }
    show_without_time && !has_time_zone && !has_time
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

/// The main object as the base of its recurrence overrides: everything except
/// the properties that cannot be patched in an override (jscalendarbis,
/// Section 3.3.4) and the 1.0 recurrence rules.
fn override_base<'x, I: JSCalendarId, B: JSCalendarId>(
    entries: &JSMap<'x, I, B>,
) -> JSMap<'x, I, B> {
    let mut base = entries.clone();
    base.as_mut_vec().retain(|(key, _)| match key {
        Key::Property(property) => !property.is_forbidden_override_patch(),
        key => !V1_RECURRENCE_RULES.contains(&key.to_string().as_ref()),
    });
    base
}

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
