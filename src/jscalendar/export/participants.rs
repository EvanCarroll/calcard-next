/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! `participants`, to ATTENDEE properties, PARTICIPANT components and the
//! parameters of ORGANIZER.

use super::{
    JSKey, JSMap, JSValue, Output,
    convert::{Context, Organizer},
    ical_component::ICalComponent,
    links::is_derived_id,
    properties::description_entry,
};
use crate::json::{Key, Value};
use crate::{
    icalendar::*,
    jscalendar::{
        JSCalendarId, JSCalendarParticipationStatus, JSCalendarProgress, JSCalendarProperty,
        JSCalendarValue, mapping::integer_value,
    },
};
use std::borrow::Cow;

/// What the members of a Participant convert to.
struct Participant<'x> {
    /// The ATTENDEE, with the parameters the members convert to.
    attendee: ICalendarEntry,
    /// The PARTICIPANT, with the properties the members convert to.
    component: ICalendarComponent,
    name: Option<Cow<'x, str>>,
    calendar_address: Option<Cow<'x, str>>,
    status: Option<JSCalendarParticipationStatus>,
    progress: Option<JSCalendarProgress>,
    description: Option<Cow<'x, str>>,
    description_content_type: Option<Cow<'x, str>>,
    /// Whether the id of the Participant is derived from its address.
    is_derived_key: bool,
}

/// Whether `param` is one that ORGANIZER has too.
fn is_organizer_param(param: &ICalendarParameter) -> bool {
    matches!(
        param.name,
        ICalendarParameterName::Cn | ICalendarParameterName::Email | ICalendarParameterName::SentBy
    )
}

/// Whether a member of a Participant converts to a parameter of ATTENDEE.
fn is_attendee_member<I: JSCalendarId>(member: &JSKey<'_, I>) -> bool {
    matches!(
        member,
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
}

/// Whether `param` is the "owner" role.
fn is_owner_role(param: &ICalendarParameter) -> bool {
    matches!(
        (&param.name, &param.value),
        (
            ICalendarParameterName::Role,
            ICalendarParameterValue::Role(ICalendarParticipationRole::Owner)
        )
    )
}

/// Takes the members that convert to parameters of the ATTENDEE, which a
/// participant without a `calendarAddress` does not have: they are carried
/// as they are instead.
fn take_attendee_members<'x, I: JSCalendarId, B: JSCalendarId>(
    members: &mut JSMap<'x, I, B>,
) -> Vec<(JSKey<'x, I>, JSValue<'x, I, B>)> {
    members
        .as_mut_vec()
        .extract_if(.., |(member, _)| is_attendee_member(member))
        .collect()
}

impl Organizer<'_> {
    /// Makes the Participant `id` the one that converts to nothing but the
    /// ORGANIZER, which takes the parameters of `attendee`.
    fn set_participant(&mut self, attendee: &mut ICalendarEntry, id: &str, is_derived_key: bool) {
        self.params.append(&mut attendee.params);
        if !is_derived_key {
            self.params.push(ICalendarParameter::jsid(id.to_string()));
        }
        self.participant_id = Some(id.to_string());
    }

    /// Copies the parameters of `attendee` that ORGANIZER has too, for a
    /// Participant that converts to both.
    fn copy_params(&mut self, attendee: &ICalendarEntry) {
        self.params.extend(
            attendee
                .params
                .iter()
                .filter(|param| is_organizer_param(param))
                .cloned(),
        );
    }
}

impl<'x, I: JSCalendarId, B: JSCalendarId> Context<'x, I, B> {
    pub(super) fn convert_participants(
        &mut self,
        out: &mut Output<'_>,
        participants: JSMap<'x, I, B>,
    ) {
        for (id, participant) in participants.into_vec() {
            if let Value::Object(participant) = participant {
                self.convert_participant(out, id, participant);
            }
        }
    }

    /// Converts a Participant to an ATTENDEE and a PARTICIPANT, as far as
    /// it has something for each, or to parameters of ORGANIZER.
    fn convert_participant(
        &mut self,
        out: &mut Output<'_>,
        id: JSKey<'x, I>,
        mut members: JSMap<'x, I, B>,
    ) {
        let pointer = self.pointer_of(&JSCalendarProperty::Participants, &id);
        let mut ical_component = ICalComponent::take_from(&mut members);
        // Kept in case the participant converts to no property or
        // component, to be carried as it is.
        let component_entries = self.component.entries.len();
        let unaddressed = (!matches!(
            members.get(&Key::Property(JSCalendarProperty::CalendarAddress)),
            Some(Value::Str(_))
        ))
        .then(|| members.clone());
        let attendee_members = if unaddressed.is_some() {
            take_attendee_members(&mut members)
        } else {
            Vec::new()
        };

        let mut participant = self.read_participant(&id, members, &mut ical_component);
        if let Some(description) = participant.description.take() {
            participant.component.entries.push(description_entry(
                description,
                participant.description_content_type.take(),
                &mut ical_component,
            ));
        }
        if let Some(partstat) = partstat(participant.status, participant.progress) {
            participant
                .attendee
                .params
                .push(ICalendarParameter::partstat(partstat));
        }
        let Participant {
            attendee: mut entry,
            mut component,
            is_derived_key,
            ..
        } = participant;

        let has_component = !component.entries.is_empty() || ical_component.is_some();
        let has_entry = !entry.params.is_empty() || ical_component.is_none();
        let is_organizer = self.organizer.address.is_some()
            && self.organizer.address == participant.calendar_address
            && !self.organizer.has_participant;
        self.organizer.has_participant |= is_organizer;

        /*
         The "owner" role needs not convert to the ROLE parameter of the
         ATTENDEE property if the Participant object converts to both the
         ATTENDEE and ORGANIZER property.
        */

        if is_organizer {
            entry.params.retain(|param| !is_owner_role(param));
        }

        if let Some(calendar_address) = participant.calendar_address {
            let calendar_address = ICalendarValue::Uri(Uri::parse(calendar_address.into_owned()));

            if has_component {
                component.entries.push(
                    ICalendarEntry::new(ICalendarProperty::CalendarAddress)
                        .with_value(calendar_address.clone()),
                );
            }
            if has_entry {
                entry.values.push(calendar_address);
            }
        }

        if let Some(name) = participant.name {
            if has_component {
                component.entries.push(
                    ICalendarEntry::new(ICalendarProperty::Summary)
                        .with_value(name.to_string())
                        .restore_converted(&[JSCalendarProperty::Name], &mut ical_component),
                );
            }
            if has_entry {
                entry.params.push(ICalendarParameter::cn(name.into_owned()));
            }
        }

        // Without a "calendarAddress" there is no ATTENDEE, and without
        // properties of its own no PARTICIPANT.
        if !has_component && let Some(unaddressed) = unaddressed {
            self.component.entries.truncate(component_entries);
            self.component.insert_jsprop(
                &[JSCalendarProperty::Participants::<I>.to_cow(), id.to_cow()],
                &Value::Object(unaddressed),
            );
            return;
        }
        for (member, value) in attendee_members {
            self.component.insert_nested_jsprop(
                &JSCalendarProperty::Participants,
                &id,
                &member,
                &value,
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

        let is_organizer_only =
            is_organizer && !has_component && entry.params.iter().all(is_organizer_param);

        let participant_id = id.into_string();

        if is_organizer_only {
            self.organizer
                .set_participant(&mut entry, &participant_id, is_derived_key);
        } else if is_organizer {
            self.organizer.copy_params(&entry);
        }

        if has_component {
            if !is_derived_key {
                component.entries.push(
                    ICalendarEntry::new(ICalendarProperty::Jsid).with_value(participant_id.clone()),
                );
            }
            if let Some(ical_component) = ical_component {
                component = ical_component.restore_unconverted(component, out.ical);
            }
            let id = out.push(component, pointer);
            self.component.component_ids.push(id);
        }

        if !entry.values.is_empty() && !is_organizer_only {
            self.push_attendee(entry, participant_id, is_derived_key);
        }
    }

    /// Adds the ATTENDEE of the Participant `id`, with its JSID unless the
    /// id is derived from the address.
    fn push_attendee(&mut self, entry: ICalendarEntry, id: String, is_derived_key: bool) {
        let mut attendee = entry.restore_converted_with_id(
            &[JSCalendarProperty::Participants],
            &mut self.ical_component,
            Some(id.as_str()),
        );
        if !is_derived_key {
            attendee.add_param(ICalendarParameter::jsid(id));
        }
        self.component.entries.push(attendee);
    }

    /// Reads the members of the Participant `id`: the parameters of its
    /// ATTENDEE and the properties of its PARTICIPANT, except those that
    /// depend on which of the two it converts to. A member that converts to
    /// neither is carried in a `JSPROP`.
    fn read_participant(
        &mut self,
        id: &JSKey<'x, I>,
        members: JSMap<'x, I, B>,
        ical_component: &mut Option<ICalComponent<'x, I, B>>,
    ) -> Participant<'x> {
        use JSCalendarProperty as P;

        let mut participant = Participant {
            attendee: ICalendarEntry::new(ICalendarProperty::Attendee),
            component: ICalendarComponent::new(ICalendarComponentType::Participant),
            name: None,
            calendar_address: None,
            status: None,
            progress: None,
            description: None,
            description_content_type: None,
            is_derived_key: false,
        };
        let params =
            |participant: &mut Participant<'x>, param| participant.attendee.params.push(param);
        let uri = |text: Cow<'x, str>| Uri::parse(text.into_owned());

        for (member, value) in members.into_vec() {
            let Key::Property(property) = &member else {
                self.insert_participant_jsprop(
                    id,
                    &member,
                    &value,
                    &mut participant,
                    ical_component,
                );
                continue;
            };
            match (property, value) {
                (P::CalendarAddress, Value::Str(text)) => {
                    participant.is_derived_key = is_derived_id(id, text.as_ref());
                    participant.calendar_address = Some(text);
                }
                (P::DelegatedFrom, Value::Str(text)) => {
                    params(
                        &mut participant,
                        ICalendarParameter::delegated_from(uri(text)),
                    );
                }
                (P::DelegatedTo, Value::Str(text)) => {
                    params(
                        &mut participant,
                        ICalendarParameter::delegated_to(uri(text)),
                    );
                }
                (P::Email, Value::Str(text)) => {
                    params(&mut participant, ICalendarParameter::email(uri(text)));
                }
                (P::SentBy, Value::Str(text)) => {
                    params(&mut participant, ICalendarParameter::sent_by(uri(text)));
                }
                (P::ExpectReply, Value::Bool(value)) => {
                    params(&mut participant, ICalendarParameter::rsvp(value));
                }
                (P::Kind, Value::Element(JSCalendarValue::ParticipantKind(kind))) => {
                    params(
                        &mut participant,
                        ICalendarParameter::cutype(ICalendarUserTypes::from(kind)),
                    );
                }
                (P::Kind, Value::Str(text)) => {
                    params(
                        &mut participant,
                        ICalendarParameter::cutype(text.to_lowercase()),
                    );
                }
                (P::MemberOf, Value::Object(groups)) => {
                    for group in groups.into_expanded_boolean_set() {
                        params(
                            &mut participant,
                            ICalendarParameter::member(Uri::parse(group.into_string())),
                        );
                    }
                }
                (P::Roles, Value::Object(roles)) => {
                    for role in roles.into_expanded_boolean_set() {
                        match role {
                            Key::Property(P::ParticipantRole(role)) => params(
                                &mut participant,
                                ICalendarParameter::role(ICalendarParticipationRole::from(role)),
                            ),
                            // A role iCalendar does not define.
                            role => self.component.insert_jsprop::<I, B>(
                                &[
                                    P::Participants::<I>.to_cow(),
                                    id.to_cow(),
                                    P::Roles::<I>.to_cow(),
                                    role.to_cow(),
                                ],
                                &Value::Bool(true),
                            ),
                        }
                    }
                }
                (P::Name, Value::Str(text)) => participant.name = Some(text),
                (
                    P::ParticipationStatus,
                    Value::Element(JSCalendarValue::ParticipationStatus(status)),
                ) => participant.status = Some(status),
                (P::Progress, Value::Element(JSCalendarValue::Progress(progress))) => {
                    participant.progress = Some(progress);
                }
                (P::Description, Value::Str(text)) => participant.description = Some(text),
                (P::DescriptionContentType, Value::Str(text)) => {
                    participant.description_content_type = Some(text);
                }
                (P::Links, Value::Object(links)) => {
                    participant.component.add_links(links, ical_component);
                }
                (P::PercentComplete, Value::Number(number))
                    if let Some(number) = integer_value(&P::PercentComplete::<I>, number) =>
                {
                    participant.component.entries.push(
                        ICalendarEntry::new(ICalendarProperty::PercentComplete)
                            .with_value(number)
                            .restore_converted(&[P::PercentComplete], ical_component),
                    );
                }
                (P::Type | P::ICalendar, _) => {}
                (_, value) => {
                    self.insert_participant_jsprop(
                        id,
                        &member,
                        &value,
                        &mut participant,
                        ical_component,
                    );
                }
            }
        }

        participant
    }

    /// Carries a member of the Participant `id` in a `JSPROP`: of its
    /// PARTICIPANT if it was converted from one, and of this component
    /// otherwise.
    fn insert_participant_jsprop(
        &mut self,
        id: &JSKey<'x, I>,
        member: &JSKey<'x, I>,
        value: &JSValue<'x, I, B>,
        participant: &mut Participant<'x>,
        ical_component: &Option<ICalComponent<'x, I, B>>,
    ) {
        if ical_component.is_none() {
            &mut self.component
        } else {
            &mut participant.component
        }
        .insert_nested_jsprop(&JSCalendarProperty::Participants, id, member, value);
    }
}

/// The PARTSTAT of a participant. That of a task's participant who accepted
/// says how far the participant is.
fn partstat(
    status: Option<JSCalendarParticipationStatus>,
    progress: Option<JSCalendarProgress>,
) -> Option<ICalendarParticipationStatus> {
    match (status, progress) {
        // "cancelled" is not a valid Participant progress value per
        // section 4.4.5.
        (Some(JSCalendarParticipationStatus::Accepted) | None, Some(progress)) => {
            progress.to_partstat()
        }
        (Some(status), _) => Some(status.into()),
        _ => None,
    }
}
