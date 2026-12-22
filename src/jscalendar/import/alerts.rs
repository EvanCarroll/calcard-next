/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! ACTION and TRIGGER of a VALARM.

use crate::{
    icalendar::{ICalendarParameterName, ICalendarParameterValue, ICalendarValue},
    jscalendar::{
        JSCalendarAlertAction, JSCalendarId, JSCalendarProperty, JSCalendarType, JSCalendarValue,
        import::{
            ComponentConverter, EntryState, JSMap, Outcome, Values,
            state::{date_time, type_member},
        },
    },
    json::{Key, Map, Value},
};

impl<I: JSCalendarId, B: JSCalendarId> ComponentConverter<'_, I, B> {
    /// ACTION, if it is one an Alert has.
    pub(super) fn action(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        let Some(ICalendarValue::Action(action)) = &values.first else {
            return Outcome::Recorded;
        };
        let Ok(action) = JSCalendarAlertAction::try_from(*action) else {
            return Outcome::Recorded;
        };
        self.set(
            entry,
            JSCalendarProperty::Action,
            Value::Element(JSCalendarValue::AlertAction(action)),
        )
    }

    /// TRIGGER is an OffsetTrigger if it is a duration, with RELATED as
    /// what it is relative to, and an AbsoluteTrigger if it is a date-time.
    pub(super) fn trigger(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        let trigger: JSMap<I, B> = match values.first.take() {
            Some(ICalendarValue::Duration(offset)) => {
                let mut trigger = Map::from(vec![
                    type_member(JSCalendarType::OffsetTrigger),
                    (
                        Key::Property(JSCalendarProperty::Offset),
                        Value::Element(JSCalendarValue::Duration(offset)),
                    ),
                ]);
                entry
                    .entry
                    .params
                    .retain(|param| match (&param.name, &param.value) {
                        (
                            ICalendarParameterName::Related,
                            ICalendarParameterValue::Related(related),
                        ) => {
                            trigger.insert(
                                Key::Property(JSCalendarProperty::RelativeTo),
                                Value::Element(JSCalendarValue::RelativeTo((*related).into())),
                            );
                            false
                        }
                        _ => true,
                    });
                trigger
            }
            Some(ICalendarValue::PartialDateTime(when)) if when.has_date_and_time() => {
                Map::from(vec![
                    type_member(JSCalendarType::AbsoluteTrigger),
                    (
                        Key::Property(JSCalendarProperty::When),
                        date_time(when.to_timestamp().unwrap_or_default(), false),
                    ),
                ])
            }
            other => {
                values.first = other;
                return Outcome::Recorded;
            }
        };
        self.set(entry, JSCalendarProperty::Trigger, Value::Object(trigger))
    }
}
