/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The properties that convert to a property of the Card itself, and the
//! ones that add to an object another entry converted to.

use super::super::{entry::EntryState, state::State};
use crate::json::{Key, Map, Value};
use crate::{
    jscontact::{JSContactId, JSContactProperty},
    vcard::{VCardParameterName, VCardProperty},
};

impl<I, B> State<I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// KIND (RFC 9555, Section 2.4.2). The first one converts.
    pub(super) fn convert_kind(&mut self, entry: &mut EntryState) {
        let key = Key::Property(JSContactProperty::Kind);
        if !self.entries.contains_key(&key)
            && let Some(kind) = entry.take_kind()
        {
            self.entries.insert_unchecked(key, kind);
            entry.set_converted_to(&[JSContactProperty::Kind::<I>.to_cow().as_ref()]);
        }
    }

    /// LANGUAGE, PRODID and UID (RFC 9555, Sections 2.7.4, 2.10.5 and
    /// 2.10.9). The first of each converts.
    pub(super) fn convert_text_property(&mut self, entry: &mut EntryState) {
        let property = match &entry.entry.name {
            VCardProperty::Language => JSContactProperty::Language,
            VCardProperty::Prodid => JSContactProperty::ProdId,
            _ => JSContactProperty::Uid,
        };
        let key = Key::Property(property);

        if !self.entries.contains_key(&key)
            && let Some(text) = entry.take_text()
        {
            entry.set_converted_to(&[key.to_cow().as_ref()]);
            self.entries.insert_unchecked(key, text);
        }
    }

    /// CREATED and REV (RFC 9555, Sections 2.10.2 and 2.10.7). The first of
    /// each converts, if it is a complete date and time.
    pub(super) fn convert_timestamp_property(&mut self, entry: &mut EntryState) {
        let key = Key::Property(match &entry.entry.name {
            VCardProperty::Created => JSContactProperty::Created,
            _ => JSContactProperty::Updated,
        });

        if !self.entries.contains_key(&key)
            && let Some(timestamp) = entry.timestamp()
        {
            entry.set_converted_to(&[key.to_cow().as_ref()]);
            self.entries.insert_unchecked(key, timestamp);
        }
    }

    /// MEMBER and CATEGORIES (RFC 9555, Sections 2.4.3 and 2.10.1): each
    /// value is a key of the set.
    pub(super) fn convert_set(&mut self, entry: &mut EntryState) {
        let property = if entry.entry.name == VCardProperty::Member {
            JSContactProperty::Members
        } else {
            JSContactProperty::Keywords
        };

        // What is left of a MEMBER is recorded for its member, as that of a
        // RELATED is for its relation, so that each gets its own back. The
        // keywords of all CATEGORIES are one property.
        match entry.entry.values.first().and_then(|value| value.as_text()) {
            Some(member) if entry.entry.name == VCardProperty::Member => {
                let pointer = [property.to_cow().as_ref(), member].map(str::to_string);
                entry.set_converted_to(&[pointer[0].as_str(), pointer[1].as_str()]);
            }
            _ => entry.set_converted_to(&[property.to_cow().as_ref()]),
        }

        self.with_object(property, |obj| {
            for key in entry.entry.values.drain(..).filter_map(|v| v.into_text()) {
                obj.insert(Key::from(key), Value::Bool(true));
            }
        });
    }

    /// RELATED (RFC 9555, Section 2.9.5): a Relation, by the value, with
    /// the TYPE values as its "relation".
    pub(super) fn convert_related(&mut self, entry: &mut EntryState) {
        let Some(text) = entry.take_string() else {
            return;
        };
        let params = self.extract_params(entry, &[VCardParameterName::Type]);
        entry.set_converted_to(&[
            JSContactProperty::RelatedTo::<I>.to_cow().as_ref(),
            text.as_ref(),
        ]);
        let relation = params
            .types
            .into_iter()
            .map(|typ| {
                (
                    Key::Owned(typ.into_string().to_ascii_lowercase()),
                    Value::Bool(true),
                )
            })
            .collect::<Map<'_, _, _>>();
        self.with_object(JSContactProperty::RelatedTo, |related| {
            related.insert(
                Key::from(text),
                Value::Object(Map::from(vec![(
                    Key::Property(JSContactProperty::Relation),
                    Value::Object(relation),
                )])),
            );
        });
    }

    /// X-ABLabel of a group: the "label" of the first object converted from
    /// an entry of the group, unless it has one.
    pub(super) fn convert_ab_label(&mut self, entry: &mut EntryState) {
        let Some(group) = entry.entry.group.as_deref() else {
            return;
        };
        let Some(prop) = self.prop_ids.find_by_group(group) else {
            return;
        };
        let prop_js = Key::Property(prop.prop_js.clone());

        if let Some(obj) = self
            .entries
            .get_mut(&prop_js)
            .and_then(|v| v.as_object_mut())
            .and_then(|v| v.get_mut(&Key::Borrowed(prop.prop_id.as_str())))
            .and_then(|v| v.as_object_mut())
            .filter(|v| !v.contains_key(&Key::Property(JSContactProperty::Label)))
            && let Some(value) = entry.take_text()
        {
            obj.insert_unchecked(Key::Property(JSContactProperty::Label), value);
            entry.set_converted_to_named(&[
                prop_js.to_cow().as_ref(),
                prop.prop_id.as_str(),
                JSContactProperty::Label::<I>.to_cow().as_ref(),
            ]);
        }
    }
}
