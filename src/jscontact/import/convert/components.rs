/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The components of the structured values, N and ADR, as the "components"
//! of a Name or an Address (RFC 9555, Sections 2.5.5 and 2.6.1).

use super::super::{JsMap, JsValue};
use crate::json::{Key, Map, Value};
use crate::{
    jscontact::{
        JSContactId, JSContactKind, JSContactProperty, JSContactValue, structured::Structured,
    },
    vcard::{Jscomp, VCardEntry, VCardParameter, VCardValue},
};

/// The components of a Name or an Address, and how they are joined.
pub(super) struct Components<I: JSContactId, B: JSContactId> {
    components: Vec<JsValue<I, B>>,
    default_separator: Option<String>,
    is_ordered: bool,
}

impl<I: JSContactId, B: JSContactId> Components<I, B> {
    /// Converts the values of `entry`, which is `structured`: in the order
    /// that `jscomps` gives, if it is valid, or else in the order of the
    /// positions, as without the parameter. One that is not valid is ignored
    /// as a whole, and goes back to the parameters of `entry`.
    pub(super) fn convert(
        structured: Structured,
        entry: &mut VCardEntry,
        jscomps: Vec<Jscomp>,
    ) -> Self {
        if let Some(components) = Self::ordered(structured, &entry.values, &jscomps) {
            entry.values.clear();
            return components;
        }
        if !jscomps.is_empty() {
            entry.params.push(VCardParameter::jscomps(jscomps));
        }
        Self {
            components: unordered(structured, entry),
            default_separator: None,
            is_ordered: false,
        }
    }

    /// The components in the order of `jscomps`, or `None` if it is not
    /// valid for `values` (RFC 9555, Section 3.3.1): if it refers to a value
    /// that does not exist, or to one twice, or if it leaves out a value that
    /// does not repeat another.
    ///
    /// It may refer to both a value and the one that repeats it, which the
    /// RFC does not count twice: this is how a Card with the same surname and
    /// secondary surname converts to vCard.
    fn ordered(structured: Structured, values: &[VCardValue], jscomps: &[Jscomp]) -> Option<Self> {
        let mut components = Vec::with_capacity(jscomps.len());
        let mut default_separator = None;
        let mut referenced = Vec::with_capacity(jscomps.len());

        for (index, jscomp) in jscomps.iter().enumerate() {
            match jscomp {
                Jscomp::Entry { position, value } => {
                    let (position, value) = (*position as usize, *value as usize);
                    let kind = structured.kind(position)?;
                    let text = texts(values.get(position)?).get(value)?;
                    referenced.push((position, value));
                    components.push(component(kind, text.clone()));
                }
                Jscomp::Separator(separator) if separator.is_empty() => {}
                Jscomp::Separator(separator) if index == 0 => {
                    default_separator = Some(separator.clone());
                }
                Jscomp::Separator(separator) => {
                    components.push(component(JSContactKind::Separator, separator.clone()));
                }
            }
        }

        referenced.sort_unstable();
        let is_valid = !referenced.is_empty()
            && referenced.is_sorted_by(|a, b| a < b)
            && covers(structured, values, &referenced);
        is_valid.then_some(Self {
            components,
            default_separator,
            is_ordered: true,
        })
    }

    /// Sets the properties of the components on a Name or an Address.
    pub(super) fn set_on(self, object: &mut JsMap<I, B>) {
        object.insert(
            Key::Property(JSContactProperty::Components),
            Value::Array(self.components),
        );
        if let Some(default_separator) = self.default_separator {
            object.insert_unchecked(
                Key::Property(JSContactProperty::DefaultSeparator),
                Value::Str(default_separator.into()),
            );
        }
        if self.is_ordered {
            object.insert_unchecked(
                Key::Property(JSContactProperty::IsOrdered),
                Value::Bool(true),
            );
        }
    }
    /// The properties of the components as the patches of a localization of
    /// `base`, the Name or the Address. How the components are joined is not
    /// left to `base`, whose own order may differ.
    pub(super) fn into_patches(
        self,
        base: Option<&JsMap<I, B>>,
    ) -> impl Iterator<Item = (JSContactProperty<I>, JsValue<I, B>)> {
        let of_base = |property| base.and_then(|base| base.get(&Key::Property(property)));
        let is_base_ordered = matches!(
            of_base(JSContactProperty::IsOrdered),
            Some(Value::Bool(true))
        );
        let has_base_separator = of_base(JSContactProperty::DefaultSeparator).is_some();

        [
            Some((JSContactProperty::Components, Value::Array(self.components))),
            match self.default_separator {
                Some(separator) => Some(Value::Str(separator.into())),
                None => has_base_separator.then_some(Value::Null),
            }
            .map(|separator| (JSContactProperty::DefaultSeparator, separator)),
            (self.is_ordered != is_base_ordered)
                .then_some((JSContactProperty::IsOrdered, Value::Bool(self.is_ordered))),
        ]
        .into_iter()
        .flatten()
    }
}

/// The texts that a component of a structured value has.
fn texts(value: &VCardValue) -> &[String] {
    match value {
        VCardValue::Text(text) => std::slice::from_ref(text),
        VCardValue::Component(texts) => texts,
        _ => &[],
    }
}

/// Whether the values are those of an ADR in the format of RFC 9554. They
/// repeat, at the positions 1 and 2 of RFC 6350, what its own components
/// hold: "ignore if the ADR structured value is of the format defined in
/// [RFC9554]".
fn repeats_address(structured: Structured, values: &[VCardValue]) -> bool {
    matches!(structured, Structured::Address)
        && values
            .iter()
            .skip(7)
            .flat_map(texts)
            .any(|text| !text.is_empty())
}

/// Whether each of `values` that is not empty is among the `referenced`
/// ones, which are sorted, or repeats one that is: a surname and a secondary
/// surname, or a credential and a generation, with the same text.
fn covers(structured: Structured, values: &[VCardValue], referenced: &[(usize, usize)]) -> bool {
    let skip_legacy = repeats_address(structured, values);
    let repeats = |position: usize, text: &String| {
        let other = match (structured, position) {
            (Structured::Address, _) => return skip_legacy && matches!(position, 1 | 2),
            (Structured::Name, 0) => 5,
            (Structured::Name, 5) => 0,
            (Structured::Name, 4) => 6,
            (Structured::Name, 6) => 4,
            _ => return false,
        };
        values.get(other).is_some_and(|value| {
            texts(value).iter().enumerate().any(|(index, other_text)| {
                other_text == text && referenced.binary_search(&(other, index)).is_ok()
            })
        })
    };

    // The positions after the known ones have no kind to convert to.
    values
        .iter()
        .take(structured.kinds().len())
        .enumerate()
        .all(|(position, value)| {
            texts(value).iter().enumerate().all(|(index, text)| {
                text.is_empty()
                    || referenced.binary_search(&(position, index)).is_ok()
                    || repeats(position, text)
            })
        })
}

/// The components in the order of their positions.
fn unordered<I: JSContactId, B: JSContactId>(
    structured: Structured,
    entry: &mut VCardEntry,
) -> Vec<JsValue<I, B>> {
    let skip_legacy = repeats_address(structured, &entry.values);

    let mut texts = Vec::with_capacity(structured.kinds().len());
    for (position, value) in entry.values.drain(..).enumerate() {
        if skip_legacy && (position == 1 || position == 2) {
            continue;
        }
        let Some(kind) = structured.kind(position) else {
            continue;
        };
        match value {
            VCardValue::Text(text) if !text.is_empty() => texts.push((kind, text)),
            VCardValue::Component(text_list) => {
                texts.extend(text_list.into_iter().map(|text| (kind, text)));
            }
            _ => {}
        }
    }

    // 'credential': "From vCard: ignore any value that also occurs in the
    // Generation component". 'surname': "From vCard: ignore any value that
    // also occurs in the Secondary surname component".
    let repeats = |kind: JSContactKind, text: &str| {
        let repeated_in = match (structured, kind) {
            (Structured::Name, JSContactKind::Credential) => JSContactKind::Generation,
            (Structured::Name, JSContactKind::Surname) => JSContactKind::Surname2,
            _ => return false,
        };
        texts.iter().any(|(k, t)| *k == repeated_in && t == text)
    };
    let keep = texts
        .iter()
        .map(|(kind, text)| !repeats(*kind, text))
        .collect::<Vec<_>>();

    texts
        .into_iter()
        .zip(keep)
        .filter(|(_, keep)| *keep)
        .map(|((kind, text), _)| component(kind, text))
        .collect()
}

/// A NameComponent or an AddressComponent.
fn component<I: JSContactId, B: JSContactId>(kind: JSContactKind, value: String) -> JsValue<I, B> {
    Value::Object(Map::from(vec![
        (
            Key::Property(JSContactProperty::Kind),
            Value::Element(JSContactValue::Kind(kind)),
        ),
        (
            Key::Property(JSContactProperty::Value),
            Value::Str(value.into()),
        ),
    ]))
}
