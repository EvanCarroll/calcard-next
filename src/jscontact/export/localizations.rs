/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The `localizations` of a Card (RFC 9553, Section 2.7.1), each as the
//! properties its PatchObject sets: they convert as the properties of the
//! Card do, to entries with a LANGUAGE parameter.

use super::{JsKey, JsValue, State};
use crate::jscontact::{JSContactId, JSContactProperty};
use crate::json::{JsonPointer, JsonPointerItem, Key, Map, Value};
use std::{iter::Peekable, vec::IntoIter};

/// The properties that the PatchObject of a language sets.
pub(super) type Localized<'x, I, B> = (String, Vec<(JsKey<'x, I>, JsValue<'x, I, B>)>);

impl<'x, I, B> State<'x, I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Adds the PatchObjects of a `localizations` object to `localized`,
    /// each as the properties its patches set, in the order of the
    /// languages. A patch that does not fit with the others of its language
    /// is carried as JSPROP.
    pub(super) fn read_localizations(
        &mut self,
        localizations: Vec<(JsKey<'x, I>, JsValue<'x, I, B>)>,
        localized: &mut Vec<Localized<'x, I, B>>,
    ) {
        for (lang, patches) in localizations {
            let mut properties: JsValue<'x, I, B> = Value::Object(Map::from(Vec::with_capacity(3)));
            for (key, value) in patches.into_expanded_object() {
                let ptr = match key {
                    Key::Property(JSContactProperty::Pointer(ptr)) => ptr,
                    _ => JsonPointer::parse(key.to_cow().as_ref()),
                };

                let ptr_path = ptr.to_string();
                if let Some(value) = build_path(
                    &mut properties,
                    ptr.into_inner().into_iter().peekable(),
                    value,
                ) {
                    self.insert_jsprop(
                        &[
                            JSContactProperty::Localizations::<I>.to_cow().as_ref(),
                            lang.to_cow().as_ref(),
                            ptr_path.as_str(),
                        ],
                        value,
                    );
                }
            }
            if let Some(properties) = properties.into_object().filter(|x| !x.is_empty()) {
                let lang = lang.into_string();
                let properties = properties.into_vec();
                match localized.iter_mut().find(|(language, _)| language == &lang) {
                    Some((_, localized)) => *localized = properties,
                    None => localized.push((lang, properties)),
                }
            }
        }
    }
}

/// Sets `value` at `ptr` in `obj`, creating the objects and arrays on the
/// way, or returns it if the pointer does not fit what is there.
fn build_path<'x, I, B>(
    obj: &mut JsValue<'x, I, B>,
    mut ptr: Peekable<IntoIter<JsonPointerItem<JSContactProperty<I>>>>,
    value: JsValue<'x, I, B>,
) -> Option<JsValue<'x, I, B>>
where
    I: JSContactId,
    B: JSContactId,
{
    if let Some(item) = ptr.next() {
        match item {
            JsonPointerItem::Root | JsonPointerItem::Wildcard => {}
            JsonPointerItem::Key(key) => match obj {
                Value::Object(obj) => {
                    return build_path(
                        obj.insert_or_get_mut(
                            key,
                            if matches!(ptr.peek(), Some(JsonPointerItem::Key(_))) {
                                Value::Object(Map::from(Vec::new()))
                            } else {
                                Value::Array(Vec::new())
                            },
                        ),
                        ptr,
                        value,
                    );
                }
                Value::Null => {
                    let mut child = Value::Null;
                    let rejected = build_path(&mut child, ptr, value);
                    *obj = Value::Object(Map::from(vec![(key, child)]));
                    return rejected;
                }
                _ => {}
            },
            JsonPointerItem::Number(idx) => {
                if let Some(arr) = obj.as_array_mut() {
                    if (idx as usize) < arr.len() {
                        return build_path(&mut arr[idx as usize], ptr, value);
                    }

                    if idx < 20 {
                        arr.resize_with(idx as usize + 1, || Value::Null);
                        return build_path(&mut arr[idx as usize], ptr, value);
                    }
                }
            }
        }
        Some(value)
    } else {
        *obj = value;
        None
    }
}
