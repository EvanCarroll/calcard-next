/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The properties of the Card itself (RFC 9555, Section 2.4), and those
//! that have no group of their own: the keywords, the notes, the personal
//! information and the relations.

use super::{
    super::{JsValue, State, values::is_set},
    named::{common, convert_common, set_text, text},
};
use crate::json::{Key, Map, Value};
use crate::{
    common::{IanaParse, IanaType},
    jscontact::jcard::value_from_jcard,
    jscontact::{JSContactId, JSContactKind, JSContactProperty, JSContactValue},
    vcard::{
        VCardEntry, VCardLevel, VCardParameter, VCardParameterValue, VCardProperty, VCardType,
        VCardValue, VCardValueType, ValueType,
    },
};

impl<'x, I, B> State<'x, I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Converts a property whose value is the value of a vCard property:
    /// "uid", "kind", "language", "prodId", "created" and "updated". One
    /// whose value is not text is carried as JSPROP.
    pub(super) fn convert_card_value(
        &mut self,
        property: JSContactProperty<I>,
        value: JsValue<'x, I, B>,
    ) {
        let converted = match value {
            Value::Str(_) | Value::Element(_) => {
                value_from_jcard(value, &ValueType::Vcard(VCardValueType::Text))
            }
            value => Err(value),
        };
        match converted {
            Ok(value) => {
                let vcard_property = match property {
                    JSContactProperty::Uid => VCardProperty::Uid,
                    JSContactProperty::Kind => VCardProperty::Kind,
                    JSContactProperty::Language => VCardProperty::Language,
                    JSContactProperty::ProdId => VCardProperty::Prodid,
                    JSContactProperty::Created => VCardProperty::Created,
                    _ => VCardProperty::Rev,
                };
                self.insert_vcard(
                    &[property],
                    VCardEntry::new(vcard_property).with_value(value),
                );
            }
            Err(value) => self.insert_jsprop(&[property.to_cow().as_ref()], value),
        }
    }

    /// Converts "members" to a MEMBER for each. A set without members, or a
    /// value that is not a set, is carried as JSPROP.
    pub(super) fn convert_members_set(&mut self, members: JsValue<'x, I, B>) {
        let mut unconverted = (!is_set(&members)).then(|| members.clone());
        let mut has_members = false;
        for member in members.into_expanded_boolean_set() {
            has_members = true;
            self.insert_vcard(
                &[JSContactProperty::Members],
                VCardEntry::new(VCardProperty::Member).with_value(member.into_string()),
            );
        }

        if !has_members {
            unconverted.get_or_insert_with(|| Value::Object(Map::from(Vec::new())));
        }
        if let Some(members) = unconverted {
            self.insert_jsprop(
                &[JSContactProperty::Members::<I>.to_cow().as_ref()],
                members,
            );
        }
    }

    /// Converts "keywords" to one CATEGORIES. A value that is not a set is
    /// carried as JSPROP as well.
    pub(super) fn convert_keywords(&mut self, keywords: JsValue<'x, I, B>) {
        if !is_set(&keywords) {
            self.insert_jsprop(
                &[JSContactProperty::Keywords::<I>.to_cow().as_ref()],
                keywords.clone(),
            );
            if keywords
                .clone()
                .into_expanded_boolean_set()
                .next()
                .is_none()
            {
                return;
            }
        }
        let keywords = keywords
            .into_expanded_boolean_set()
            .map(|keyword| VCardValue::Text(keyword.into_string()))
            .collect();
        self.insert_vcard(
            &[JSContactProperty::Keywords],
            VCardEntry::new(VCardProperty::Categories).with_values(keywords),
        );
    }

    /// Converts "relatedTo" to a RELATED for each, with the relations as
    /// its TYPE.
    pub(super) fn convert_related_to(&mut self, related_to: JsValue<'x, I, B>) {
        let property = JSContactProperty::RelatedTo::<I>.to_cow();

        for (name, relation) in related_to.into_expanded_object() {
            let id = name.to_cow();
            let mut entry =
                VCardEntry::new(VCardProperty::Related).with_value(id.as_ref().to_string());

            self.convert_object(
                &[property.as_ref(), id.as_ref()],
                relation,
                &mut entry,
                |_, entry, _, key, value| {
                    let Key::Property(JSContactProperty::Relation) = key else {
                        return Err(value);
                    };
                    let unconverted = (!is_set(&value)).then(|| value.clone());
                    for typ in value.into_expanded_boolean_set() {
                        let typ = typ.to_cow();
                        entry.params.push(match VCardType::parse(typ.as_bytes()) {
                            Some(typ) => VCardParameter::typ(typ),
                            None => VCardParameter::typ(typ.into_owned()),
                        });
                    }
                    unconverted.map_or(Ok(()), Err)
                },
            );

            self.insert_vcard(&[JSContactProperty::RelatedTo], entry);
        }
    }

    /// Converts "notes" to NOTE.
    pub(super) fn convert_notes(&mut self, notes: JsValue<'x, I, B>) {
        self.convert_named(
            &[JSContactProperty::Notes],
            notes,
            |_| Some(VCardEntry::new(VCardProperty::Note)),
            |state, entry, path, key, value| {
                match key {
                    Key::Property(JSContactProperty::Note) => set_text(entry, value)?,
                    Key::Property(JSContactProperty::Created) => {
                        let Value::Element(JSContactValue::Timestamp(created)) = value else {
                            return Err(value);
                        };
                        entry
                            .params
                            .push(VCardParameter::created(VCardParameterValue::Timestamp(
                                created,
                            )));
                    }
                    Key::Property(JSContactProperty::Author)
                        if matches!(value, Value::Object(_)) =>
                    {
                        let author = key.to_cow();
                        for (member, value) in value.into_expanded_object() {
                            let converted = match member {
                                Key::Property(JSContactProperty::Name) => {
                                    text(value).map(VCardParameter::author_name)
                                }
                                Key::Property(JSContactProperty::Uri) => {
                                    text(value).map(VCardParameter::author)
                                }
                                _ => Err(value),
                            };
                            match converted {
                                Ok(param) => entry.params.push(param),
                                Err(value) => state.insert_jsprop_at(
                                    path,
                                    &[author.as_ref(), member.to_cow().as_ref()],
                                    value,
                                ),
                            }
                        }
                    }
                    _ => return Err(value),
                }
                Ok(())
            },
        );
    }

    /// Converts "personalInfo" to EXPERTISE, HOBBY or INTEREST, by the
    /// kind. A PersonalInfo of another kind is carried as JSPROP.
    pub(super) fn convert_personal_info(&mut self, personal_info: JsValue<'x, I, B>) {
        self.convert_named(
            &[JSContactProperty::PersonalInfo],
            personal_info,
            |info| {
                super::super::values::map_kind(
                    info,
                    [
                        (JSContactKind::Expertise, VCardProperty::Expertise),
                        (JSContactKind::Hobby, VCardProperty::Hobby),
                        (JSContactKind::Interest, VCardProperty::Interest),
                    ],
                )
                .map(VCardEntry::new)
            },
            |_, entry, _, key, value| match key {
                Key::Property(JSContactProperty::Value) => set_text(entry, value),
                Key::Property(JSContactProperty::Level) => {
                    let level = match IanaType::<VCardLevel, String>::try_from(value)? {
                        IanaType::Iana(level) if entry.name == VCardProperty::Expertise => {
                            IanaType::Iana(level.for_expertise())
                        }
                        level => level,
                    };
                    entry.params.push(VCardParameter::level(level));
                    Ok(())
                }
                _ => convert_common(
                    entry,
                    common::LABEL | common::LIST_AS | common::KIND,
                    key,
                    value,
                ),
            },
        );
    }
}
