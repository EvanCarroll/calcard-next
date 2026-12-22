/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The parameters of a property that convert to members of the object the
//! property converts to.

use crate::{
    common::{IanaString, jsprop::with_object},
    icalendar::{
        ICalendarEntry, ICalendarParameter, ICalendarParameterName, ICalendarParameterValue,
        ICalendarProperty,
    },
    jscalendar::{
        JSCalendarId, JSCalendarParticipantKind, JSCalendarProperty, JSCalendarValue,
        import::{JSKey, JSMap},
    },
    json::{Key, Value},
};

pub(super) trait ExtractParams {
    /// Moves the parameters of `entry` that are named in `extract` into
    /// this object, and returns the JSID if that is one of them. A
    /// parameter whose value does not convert stays in the entry, or is
    /// dropped if it has no value to keep.
    fn extract_params(
        &mut self,
        entry: &mut ICalendarEntry,
        extract: &[ICalendarParameterName],
    ) -> Option<String>;
}

impl<I: JSCalendarId, B: JSCalendarId> ExtractParams for JSMap<I, B> {
    fn extract_params(
        &mut self,
        entry: &mut ICalendarEntry,
        extract: &[ICalendarParameterName],
    ) -> Option<String> {
        let mut jsid = None;

        for param in std::mem::take(&mut entry.params) {
            if !extract.contains(&param.name) {
                entry.params.push(param);
            } else if let Some(property) = text_member(&param.name, &entry.name) {
                if let Some(text) = param.value.into_text() {
                    self.insert(Key::Property(property), Value::Str(text));
                }
            } else if matches!(param.name, ICalendarParameterName::Jsid) {
                jsid = param.value.into_text().map(|v| v.into_owned());
            } else if let Some(kept) = extract_param(self, param) {
                entry.params.push(kept);
            }
        }

        jsid
    }
}

/// The member that the text of the parameter `name` of a `property` is the
/// value of, for the parameters that convert that way.
fn text_member<I: JSCalendarId>(
    name: &ICalendarParameterName,
    property: &ICalendarProperty,
) -> Option<JSCalendarProperty<I>> {
    Some(match name {
        ICalendarParameterName::Cn => JSCalendarProperty::Name,
        ICalendarParameterName::DelegatedFrom => JSCalendarProperty::DelegatedFrom,
        ICalendarParameterName::DelegatedTo => JSCalendarProperty::DelegatedTo,
        ICalendarParameterName::Email => JSCalendarProperty::Email,
        ICalendarParameterName::SentBy => JSCalendarProperty::SentBy,
        ICalendarParameterName::Language => JSCalendarProperty::Locale,
        ICalendarParameterName::Fmttype => {
            if matches!(property, ICalendarProperty::StyledDescription) {
                JSCalendarProperty::DescriptionContentType
            } else {
                JSCalendarProperty::ContentType
            }
        }
        ICalendarParameterName::Label | ICalendarParameterName::Filename => {
            if matches!(property, ICalendarProperty::Conference) {
                JSCalendarProperty::Name
            } else {
                JSCalendarProperty::Title
            }
        }
        _ => return None,
    })
}

/// Converts a parameter whose value is not the text of a member into
/// `object`. Returns the parameter if its value does not convert and is to
/// be kept.
fn extract_param<I: JSCalendarId, B: JSCalendarId>(
    object: &mut JSMap<I, B>,
    param: ICalendarParameter,
) -> Option<ICalendarParameter> {
    match param.name {
        ICalendarParameterName::Cutype => {
            let kind = match param.value {
                ICalendarParameterValue::Text(value) => Value::Str(value.into()),
                ICalendarParameterValue::Cutype(value) => {
                    match JSCalendarParticipantKind::try_from(value) {
                        Ok(kind) => Value::Element(JSCalendarValue::ParticipantKind(kind)),
                        Err(value) => Value::Str(value.as_str().to_lowercase().into()),
                    }
                }
                _ => return None,
            };
            object.insert(Key::Property(JSCalendarProperty::Kind), kind);
        }
        ICalendarParameterName::Rsvp => match param.value.as_bool() {
            Some(boolean) => {
                object.insert(
                    Key::Property(JSCalendarProperty::ExpectReply),
                    Value::Bool(boolean),
                );
            }
            None => return Some(param),
        },
        ICalendarParameterName::Member => {
            if let Some(text) = param.value.into_text() {
                add_to_set(object, JSCalendarProperty::MemberOf, Key::from(text));
            }
        }
        ICalendarParameterName::Partstat => {
            let status = match param.value {
                ICalendarParameterValue::Partstat(value) => {
                    Value::Element(JSCalendarValue::ParticipationStatus(value.into()))
                }
                ICalendarParameterValue::Text(value) => Value::Str(value.into()),
                _ => return None,
            };
            object.insert(
                Key::Property(JSCalendarProperty::ParticipationStatus),
                status,
            );
        }
        ICalendarParameterName::Role => {
            let role = match param.value {
                ICalendarParameterValue::Role(value) => {
                    Key::Property(JSCalendarProperty::ParticipantRole(value.into()))
                }
                ICalendarParameterValue::Text(value) => Key::Owned(value),
                _ => return None,
            };
            add_to_set(object, JSCalendarProperty::Roles, role);
        }
        ICalendarParameterName::Size => match param.value.as_integer() {
            Some(number) => {
                object.insert(
                    Key::Property(JSCalendarProperty::Size),
                    Value::Number(number.into()),
                );
            }
            None => return Some(ICalendarParameter::size(param.value)),
        },
        ICalendarParameterName::Linkrel => {
            let relation = match param.value {
                ICalendarParameterValue::Linkrel(linkrel) => {
                    Value::Element(JSCalendarValue::LinkRelation(linkrel))
                }
                ICalendarParameterValue::Text(value) => Value::Str(value.into()),
                value => return Some(ICalendarParameter::linkrel(value)),
            };
            object.insert(Key::Property(JSCalendarProperty::Rel), relation);
        }
        ICalendarParameterName::Related => match param.value {
            ICalendarParameterValue::Related(related) => {
                object.insert(
                    Key::Property(JSCalendarProperty::RelativeTo),
                    Value::Element(JSCalendarValue::RelativeTo(related.into())),
                );
            }
            value => return Some(ICalendarParameter::related(value)),
        },
        ICalendarParameterName::Feature => {
            let feature = match param.value {
                ICalendarParameterValue::Feature(value) => {
                    Key::Property(JSCalendarProperty::VirtualLocationFeature(value.into()))
                }
                ICalendarParameterValue::Text(value) => Key::Owned(value),
                _ => return None,
            };
            add_to_set(object, JSCalendarProperty::Features, feature);
        }
        ICalendarParameterName::Display => {
            let display = match param.value {
                ICalendarParameterValue::Display(value) => {
                    Key::Property(JSCalendarProperty::LinkDisplay(value.into()))
                }
                ICalendarParameterValue::Text(value) => Key::Owned(value),
                value => return Some(ICalendarParameter::display(value)),
            };
            add_to_set(object, JSCalendarProperty::Display, display);
        }
        // The parameters that are not extracted here, or have no member to
        // convert to: those are kept.
        ICalendarParameterName::Cn
        | ICalendarParameterName::DelegatedFrom
        | ICalendarParameterName::DelegatedTo
        | ICalendarParameterName::Email
        | ICalendarParameterName::SentBy
        | ICalendarParameterName::Language
        | ICalendarParameterName::Fmttype
        | ICalendarParameterName::Label
        | ICalendarParameterName::Filename
        | ICalendarParameterName::Jsid
        | ICalendarParameterName::Range
        | ICalendarParameterName::Reltype
        | ICalendarParameterName::Dir
        | ICalendarParameterName::Fbtype
        | ICalendarParameterName::ScheduleAgent
        | ICalendarParameterName::ScheduleForceSend
        | ICalendarParameterName::ScheduleStatus
        | ICalendarParameterName::Tzid
        | ICalendarParameterName::Value
        | ICalendarParameterName::ManagedId
        | ICalendarParameterName::Order
        | ICalendarParameterName::Schema
        | ICalendarParameterName::Derived
        | ICalendarParameterName::Gap
        | ICalendarParameterName::Jsptr
        | ICalendarParameterName::Other(_)
        | ICalendarParameterName::Altrep => return Some(param),
    }
    None
}

/// Adds `key` to the set of keys in the member `property` of `object`.
fn add_to_set<I: JSCalendarId, B: JSCalendarId>(
    object: &mut JSMap<I, B>,
    property: JSCalendarProperty<I>,
    key: JSKey<I>,
) {
    with_object(
        object.insert_or_get_mut(Key::Property(property), Value::new_object()),
        |set| {
            set.insert(key, Value::Bool(true));
        },
    );
}
