/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The Organizations and the Titles (RFC 9555, Sections 2.9.1 and 2.9.2).

use super::{
    super::{JsValue, State, values::map_kind},
    named::{common, convert_common, set_text, text},
};
use crate::json::{Key, Value};
use crate::{
    jscontact::{JSContactId, JSContactKind, JSContactProperty, JSContactValue},
    vcard::{VCardEntry, VCardParameter, VCardProperty, VCardValue},
};

/// Whether an Organization or an OrgUnit has a name that is text.
fn has_name<I, B>(value: &JsValue<'_, I, B>) -> bool
where
    I: JSContactId,
    B: JSContactId,
{
    matches!(
        value.as_object_and_get(&Key::Property(JSContactProperty::Name)),
        Some(Value::Str(_) | Value::Element(_))
    )
}

impl<'x, I, B> State<'x, I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Converts "organizations" to ORG: the name and then each unit. Units
    /// of which one has no name are carried as JSPROP as well: the index of
    /// those after it would be another one.
    pub(super) fn convert_organizations(&mut self, organizations: JsValue<'x, I, B>) {
        self.convert_named(
            &[JSContactProperty::Organizations],
            organizations,
            |organization| {
                let entry = VCardEntry::new(VCardProperty::Org);
                // The first value of ORG is the name, also if there is none.
                let has_units = organization
                    .as_object_and_get(&Key::Property(JSContactProperty::Units))
                    .is_some_and(|units| units.as_array().is_some_and(|units| !units.is_empty()));
                Some(if has_units && !has_name(organization) {
                    entry.with_value(String::new())
                } else {
                    entry
                })
            },
            |state, entry, path, key, value| {
                match key {
                    Key::Property(JSContactProperty::Name) => {
                        entry.values.insert(0, VCardValue::Text(text(value)?));
                    }
                    Key::Property(JSContactProperty::Units) => {
                        let unconverted = (!value
                            .as_array()
                            .is_some_and(|units| units.iter().all(has_name)))
                        .then(|| value.clone());
                        let units = key.to_cow();
                        for (index, unit) in value
                            .into_array()
                            .unwrap_or_default()
                            .into_iter()
                            .enumerate()
                        {
                            for (member, value) in unit.into_expanded_object() {
                                if matches!(member, Key::Property(JSContactProperty::Name)) {
                                    if let Some(name) = value.into_owned_string() {
                                        entry.values.push(VCardValue::Text(name));
                                    }
                                } else if unconverted.is_none() {
                                    state.insert_jsprop_at(
                                        path,
                                        &[
                                            units.as_ref(),
                                            index.to_string().as_str(),
                                            member.to_cow().as_ref(),
                                        ],
                                        value,
                                    );
                                }
                            }
                        }
                        if let Some(value) = unconverted {
                            return Err(value);
                        }
                    }
                    Key::Property(JSContactProperty::SortAs) => {
                        entry.params.push(VCardParameter::sort_as(text(value)?));
                    }
                    _ => return convert_common(entry, common::CONTEXTS, key, value),
                }
                Ok(())
            },
        );
    }

    /// Converts "titles" to TITLE or, by the kind, to ROLE.
    pub(super) fn convert_titles(&mut self, titles: JsValue<'x, I, B>) {
        self.convert_named(
            &[JSContactProperty::Titles],
            titles,
            |title| {
                Some(VCardEntry::new(
                    map_kind(
                        title,
                        [
                            (JSContactKind::Title, VCardProperty::Title),
                            (JSContactKind::Role, VCardProperty::Role),
                        ],
                    )
                    .unwrap_or(VCardProperty::Title),
                ))
            },
            |state, entry, path, key, value| match key {
                Key::Property(JSContactProperty::Name) => set_text(entry, value),
                // It chose the vCard property.
                Key::Property(JSContactProperty::Kind)
                    if matches!(
                        value,
                        Value::Element(JSContactValue::Kind(
                            JSContactKind::Title | JSContactKind::Role
                        ))
                    ) =>
                {
                    Ok(())
                }
                // The group of the title conveys it.
                Key::Property(JSContactProperty::OrganizationId)
                    if path
                        .last()
                        .is_some_and(|id| state.titles_of_organizations.contains(*id)) =>
                {
                    Ok(())
                }
                _ => convert_common(entry, common::PREF | common::CONTEXTS, key, value),
            },
        );
    }
}
