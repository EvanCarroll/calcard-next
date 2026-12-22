/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! What the conversions of the objects with an identifier share: the walk
//! over the objects of a property and over the members of each, and the
//! members that convert the same way in every object.

use super::super::{
    JsKey, JsValue, State,
    values::{convert_types, index_param, is_set, pref_param},
};
use crate::json::{Key, Value};
use crate::{
    jscontact::{JSContactId, JSContactProperty},
    vcard::{VCardEntry, VCardParameter, VCardValue},
};

/// The members that convert the same way in every object that has them,
/// each as a flag for [`convert_common`].
pub(super) mod common {
    /// "pref", to PREF.
    pub(in super::super) const PREF: u8 = 1;
    /// "contexts", to TYPE.
    pub(in super::super) const CONTEXTS: u8 = 1 << 1;
    /// "label", to LABEL.
    pub(in super::super) const LABEL: u8 = 1 << 2;
    /// "mediaType", to MEDIATYPE.
    pub(in super::super) const MEDIA_TYPE: u8 = 1 << 3;
    /// "listAs", to INDEX.
    pub(in super::super) const LIST_AS: u8 = 1 << 4;
    /// "kind", which chose the vCard property and has nothing to add.
    pub(in super::super) const KIND: u8 = 1 << 5;
}

/// Converts a member of an object to a parameter of `entry`, if it is one of
/// the `allowed` common ones (see [`common`]). A member that is not, or
/// whose value the parameter cannot hold, is returned.
pub(super) fn convert_common<'x, I, B>(
    entry: &mut VCardEntry,
    allowed: u8,
    key: &JsKey<'x, I>,
    value: JsValue<'x, I, B>,
) -> Result<(), JsValue<'x, I, B>>
where
    I: JSContactId,
    B: JSContactId,
{
    let Key::Property(property) = key else {
        return Err(value);
    };
    let is = |member: u8| allowed & member != 0;

    match property {
        JSContactProperty::Pref if is(common::PREF) => match pref_param(&value) {
            Some(param) => entry.params.push(param),
            None => return Err(value),
        },
        JSContactProperty::ListAs if is(common::LIST_AS) => match index_param(&value) {
            Some(param) => entry.params.push(param),
            None => return Err(value),
        },
        JSContactProperty::Contexts if is(common::CONTEXTS) => {
            let unconverted = (!is_set(&value)).then(|| value.clone());
            entry.params.extend(
                convert_types(value, true)
                    .into_iter()
                    .flatten()
                    .map(VCardParameter::typ),
            );
            if let Some(value) = unconverted {
                return Err(value);
            }
        }
        JSContactProperty::Label if is(common::LABEL) => {
            entry.params.push(VCardParameter::label(text(value)?));
        }
        JSContactProperty::MediaType if is(common::MEDIA_TYPE) => {
            entry.params.push(VCardParameter::mediatype(text(value)?));
        }
        JSContactProperty::Kind if is(common::KIND) => {}
        _ => return Err(value),
    }
    Ok(())
}

/// The text of a member, or its value if that is not text.
pub(super) fn text<'x, I, B>(value: JsValue<'x, I, B>) -> Result<String, JsValue<'x, I, B>>
where
    I: JSContactId,
    B: JSContactId,
{
    match value {
        Value::Str(_) | Value::Element(_) => Ok(value.into_owned_string().unwrap_or_default()),
        value => Err(value),
    }
}

/// Sets the value of `entry` to the text of a member. A value that is not
/// text is returned.
pub(super) fn set_text<'x, I, B>(
    entry: &mut VCardEntry,
    value: JsValue<'x, I, B>,
) -> Result<(), JsValue<'x, I, B>>
where
    I: JSContactId,
    B: JSContactId,
{
    entry.values = vec![VCardValue::Text(text(value)?)];
    Ok(())
}

impl<'x, I, B> State<'x, I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Converts each of the `objects` at `location`, which is their
    /// property, or the property and the member of it that holds them, to
    /// an entry with the key of the object as PROP-ID.
    ///
    /// `start` gives the entry an object starts as, or `None` for an object
    /// that does not convert and is carried as JSPROP. `member` converts
    /// each member of the object, as [`State::convert_object`] describes.
    pub(super) fn convert_named(
        &mut self,
        location: &[JSContactProperty<I>],
        objects: JsValue<'x, I, B>,
        start: impl Fn(&JsValue<'x, I, B>) -> Option<VCardEntry>,
        mut member: impl FnMut(
            &mut Self,
            &mut VCardEntry,
            &[&str],
            &JsKey<'x, I>,
            JsValue<'x, I, B>,
        ) -> Result<(), JsValue<'x, I, B>>,
    ) {
        let (Some(property), holder) = (location.first(), location.get(1)) else {
            return;
        };
        let (property, holder) = (property.to_cow(), holder.map(|holder| holder.to_cow()));

        for (name, object) in objects.into_expanded_object() {
            let id = name.to_cow();
            let path = match &holder {
                Some(holder) => [property.as_ref(), holder.as_ref(), id.as_ref()],
                None => [property.as_ref(), id.as_ref(), ""],
            };
            let path = &path[..location.len() + 1];

            let Some(mut entry) = start(&object) else {
                self.insert_jsprop(path, object);
                continue;
            };
            self.convert_object(path, object, &mut entry, &mut member);
            drop(id);
            self.insert_vcard(
                location,
                entry.with_param(VCardParameter::prop_id(name.into_string())),
            );
        }
    }

    /// Converts the members of the `object` at `path` with `member`, which
    /// gets the entry to set them on, `path`, and the key and the value of
    /// the member. A member that it returns is carried as JSPROP.
    pub(super) fn convert_object(
        &mut self,
        path: &[&str],
        object: JsValue<'x, I, B>,
        entry: &mut VCardEntry,
        mut member: impl FnMut(
            &mut Self,
            &mut VCardEntry,
            &[&str],
            &JsKey<'x, I>,
            JsValue<'x, I, B>,
        ) -> Result<(), JsValue<'x, I, B>>,
    ) {
        for (key, value) in object.into_expanded_object() {
            if let Err(value) = member(self, entry, path, &key, value) {
                self.insert_jsprop_at(path, &[key.to_cow().as_ref()], value);
            }
        }
    }
}
