/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The `localizations` of the Card being built (RFC 9555, Section 2.3.11):
//! one patch for each property with a LANGUAGE parameter.
//!
//! A PatchObject has one value for a pointer, so only the first entry that
//! localizes a property in a language converts: the conversion asks
//! [`Localizations::contains`] before it adds the patches of an entry.

use super::{JsMap, JsValue};
use crate::jscontact::{JSContactId, JSContactProperty};
use crate::json::{Key, Property, Value};
use ahash::{AHashSet, RandomState};

/// The patches of each language, in the order the languages first appear.
/// A card has few languages, so they are searched.
pub(super) struct Localizations<I, B>(Vec<Language<I, B>>)
where
    I: JSContactId,
    B: JSContactId;

/// The patches of a language.
pub(super) struct Language<I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// The language tag, in lower case.
    tag: String,
    /// The pointer and the value of each patch, in the order they were
    /// added.
    patches: Vec<(String, JsValue<I, B>)>,
    /// The hashes of the pointers: a pointer whose hash is not here is new.
    pointers: AHashSet<u64>,
    hasher: RandomState,
}

impl<I, B> Default for Localizations<I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<I, B> Language<I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    fn contains(&self, pointer: &str) -> bool {
        self.pointers.contains(&self.hasher.hash_one(pointer))
            && self.patches.iter().any(|(patch, _)| patch == pointer)
    }

    /// Adds a patch, unless the language has one for the pointer.
    pub(super) fn push(&mut self, pointer: String, value: JsValue<I, B>) {
        if !self.contains(&pointer) {
            self.pointers.insert(self.hasher.hash_one(&pointer));
            self.patches.push((pointer, value));
        }
    }
}

impl<I, B> Localizations<I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Whether no property is localized.
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether `language`, in lower case, has a patch for `pointer`.
    pub(super) fn contains(&self, language: &str, pointer: &str) -> bool {
        self.0
            .iter()
            .find(|lang| lang.tag == language)
            .is_some_and(|lang| lang.contains(pointer))
    }

    /// The patches of `language`, in lower case, which is added after the
    /// others if it is new.
    pub(super) fn language(&mut self, language: String) -> &mut Language<I, B> {
        let position = self
            .0
            .iter()
            .position(|lang| lang.tag == language)
            .unwrap_or_else(|| {
                self.0.push(Language {
                    tag: language,
                    patches: Vec::new(),
                    pointers: AHashSet::new(),
                    hasher: RandomState::with_seeds(1, 2, 3, 4),
                });
                self.0.len() - 1
            });
        &mut self.0[position]
    }

    /// The `localizations` property, or `None` if nothing is localized.
    pub(super) fn into_value(self) -> Option<JsValue<I, B>> {
        if self.0.is_empty() {
            return None;
        }
        let languages = self
            .0
            .into_iter()
            .map(|language| {
                // The keys the parser would read from this data.
                let lang = Key::Property(JSContactProperty::LanguageTag(language.tag));
                let patches = language
                    .patches
                    .into_iter()
                    .map(|(pointer, value)| {
                        let key = JSContactProperty::try_parse(Some(&lang), &pointer)
                            .map(Key::Property)
                            .unwrap_or(Key::Owned(pointer));
                        (key, value)
                    })
                    .collect::<JsMap<I, B>>();
                (lang, Value::Object(patches))
            })
            .collect::<JsMap<I, B>>();
        Some(Value::Object(languages))
    }
}
