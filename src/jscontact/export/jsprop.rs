/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! JSPROP (RFC 9555, Section 3.2.1): the properties that have no vCard
//! counterpart, each carried as JSON with the pointer to it.

use super::{JsValue, State};
use crate::json::JsonPointer;
use crate::{
    common::jsprop::jsprop_entry,
    jscontact::{JSContactId, JSContactProperty},
};

impl<'x, I, B> State<'x, I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Adds a JSPROP entry for `value` at `path` in the Card or, in a
    /// localization, in the PatchObject of its language.
    pub(super) fn insert_jsprop(&mut self, path: &[&str], value: JsValue<'x, I, B>) {
        self.insert_jsprop_at(path, &[], value);
    }

    /// Adds a JSPROP entry as [`State::insert_jsprop`] does, for `value` at
    /// `member` in the object at `path`.
    pub(super) fn insert_jsprop_at(
        &mut self,
        path: &[&str],
        member: &[&str],
        value: JsValue<'x, I, B>,
    ) {
        let pointer = JsonPointer::<JSContactProperty<I>>::encode(path.iter().chain(member));
        let pointer = if let Some(lang) = &self.language {
            JsonPointer::<JSContactProperty<I>>::encode([
                JSContactProperty::Localizations::<I>.to_cow().as_ref(),
                lang.as_str(),
                pointer.as_str(),
            ])
        } else {
            pointer
        };

        self.vcard.entries.extend(jsprop_entry(pointer, &value));
    }
}
