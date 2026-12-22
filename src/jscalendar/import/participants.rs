/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! ATTENDEE and ORGANIZER, and the properties of a PARTICIPANT component.

use crate::{
    icalendar::{
        ICalendarParameterName, ICalendarParameterValue, ICalendarParticipationRole,
        ICalendarParticipationStatus,
    },
    jscalendar::{
        JSCalendarId, JSCalendarParticipantRole, JSCalendarProgress, JSCalendarProperty,
        JSCalendarType, JSCalendarValue,
        import::{ComponentConverter, ConvertedTo, EntryState, Outcome, State, Values},
        uuid5,
    },
    json::{Key, Map, Value},
};

impl<I: JSCalendarId, B: JSCalendarId> ComponentConverter<'_, I, B> {
    /// ATTENDEE is a Participant. The PARTSTAT of a task's attendee that
    /// says how far the task is, is the `progress` of one who accepted.
    pub(super) fn attendee(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        let Some(uri) = values.take_text() else {
            return Outcome::Recorded;
        };
        let is_task = self.state.is_task();
        let mut progress = None;

        for param in &mut entry.entry.params {
            match (&param.name, &mut param.value) {
                (ICalendarParameterName::Partstat, ICalendarParameterValue::Partstat(partstat))
                    if is_task =>
                {
                    if let Some(status) = JSCalendarProgress::of_partstat(*partstat) {
                        *partstat = ICalendarParticipationStatus::Accepted;
                        progress = Some((
                            Key::Property(JSCalendarProperty::Progress),
                            Value::Element(JSCalendarValue::Progress(status)),
                        ));
                    }
                }
                (ICalendarParameterName::Role, ICalendarParameterValue::Role(role)) => {
                    self.has_owner |= matches!(role, ICalendarParticipationRole::Owner);
                }
                _ => {}
            }
        }

        self.state.map_named_entry(
            entry,
            &[
                ICalendarParameterName::Cn,
                ICalendarParameterName::Cutype,
                ICalendarParameterName::DelegatedFrom,
                ICalendarParameterName::DelegatedTo,
                ICalendarParameterName::Email,
                ICalendarParameterName::Member,
                ICalendarParameterName::Partstat,
                ICalendarParameterName::Role,
                ICalendarParameterName::Rsvp,
                ICalendarParameterName::SentBy,
                ICalendarParameterName::Jsid,
            ],
            JSCalendarProperty::Participants,
            (JSCalendarProperty::CalendarAddress, uri),
            JSCalendarType::Participant,
            progress,
            None,
        );
        Outcome::Recorded
    }

    /// ORGANIZER is `organizerCalendarAddress`, and `sentBy`.
    ///
    /// It also converts to a Participant object in the "participants" property,
    /// if any of its parameters convert to a Participant object property, or
    /// if none of the ATTENDEE properties in the iCalendar component have
    /// the ROLE parameter set to "OWNER"
    ///
    /// An ORGANIZER property, an ATTENDEE property, and a PARTICIPANT component
    /// in the same iCalendar component all convert to the same Participant
    /// object, if their converted "calendarAddress" property values are equal.
    /// So the parameters that do not convert are recorded for
    /// `organizerCalendarAddress`, which only ORGANIZER converts to.
    pub(super) fn organizer(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        let Some(uri) = values.take_text() else {
            return Outcome::Recorded;
        };
        let is_participant = !self.has_owner
            || entry.entry.params.iter().any(|p| {
                matches!(
                    p.name,
                    ICalendarParameterName::Cn
                        | ICalendarParameterName::Email
                        | ICalendarParameterName::SentBy
                        | ICalendarParameterName::Jsid
                )
            });
        let sent_by = entry
            .entry
            .params
            .iter()
            .find(|param| param.name == ICalendarParameterName::SentBy)
            .and_then(|param| param.value.as_text());

        if !is_participant {
            self.insert_organizer(uri, sent_by);
            entry.converted_to = Some(ConvertedTo::Property(
                JSCalendarProperty::OrganizerCalendarAddress,
            ));
            return Outcome::Recorded;
        }
        self.insert_organizer(uri.clone(), sent_by);

        let participant_id = self.state.find_participant_by_address(&uri);
        self.state.map_named_entry(
            entry,
            &[
                ICalendarParameterName::Cn,
                ICalendarParameterName::Email,
                ICalendarParameterName::SentBy,
                ICalendarParameterName::Jsid,
            ],
            JSCalendarProperty::Participants,
            (JSCalendarProperty::CalendarAddress, uri),
            JSCalendarType::Participant,
            [(
                Key::Property(JSCalendarProperty::Roles),
                Value::Object(Map::from(vec![(
                    Key::Property(JSCalendarProperty::ParticipantRole(
                        JSCalendarParticipantRole::Owner,
                    )),
                    Value::Bool(true),
                )])),
            )],
            participant_id,
        );
        entry.converted_to = Some(ConvertedTo::Property(
            JSCalendarProperty::OrganizerCalendarAddress,
        ));
        Outcome::Recorded
    }

    fn insert_organizer(&mut self, address: String, sent_by: Option<&str>) {
        self.state.entries.insert(
            Key::Property(JSCalendarProperty::OrganizerCalendarAddress),
            Value::Str(address.into()),
        );
        if let Some(sent_by) = sent_by {
            self.state.entries.insert(
                Key::Property(JSCalendarProperty::SentBy),
                Value::Str(sent_by.to_string().into()),
            );
        }
    }

    /// CALENDAR-ADDRESS of a PARTICIPANT, which its id is derived from if it
    /// has no JSID.
    pub(super) fn calendar_address(
        &mut self,
        entry: &mut EntryState<I>,
        values: &mut Values,
    ) -> Outcome {
        let Some(address) = values.take_text() else {
            return Outcome::Recorded;
        };
        if self.state.jsid.is_none() {
            self.state.jsid = Some(uuid5(&address));
        }
        entry.map_name = true;
        self.set(
            entry,
            JSCalendarProperty::CalendarAddress,
            Value::Str(address.into()),
        )
    }

    /// SUMMARY of a PARTICIPANT is the participant's name.
    pub(super) fn participant_name(
        &mut self,
        entry: &mut EntryState<I>,
        values: &mut Values,
    ) -> Outcome {
        let Some(name) = values.take_text() else {
            return Outcome::Recorded;
        };
        self.state.map_component = true;
        self.set(entry, JSCalendarProperty::Name, Value::Str(name.into()))
    }
}

impl<I: JSCalendarId, B: JSCalendarId> State<I, B> {
    /// The id of the participant whose `calendarAddress` is `address`.
    fn find_participant_by_address(&self, address: &str) -> Option<String> {
        self.entries
            .get(&Key::Property(JSCalendarProperty::Participants))?
            .as_object()?
            .iter()
            .find_map(|(key, value)| {
                match value
                    .as_object()?
                    .get(&Key::Property(JSCalendarProperty::CalendarAddress))?
                {
                    Value::Str(value) if value == address => Some(key.to_cow().into_owned()),
                    _ => None,
                }
            })
    }
}
