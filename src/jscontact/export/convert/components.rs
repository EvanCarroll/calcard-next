/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The "components" of a Name or an Address as the values of N or ADR and
//! the JSCOMPS parameter that keeps their order (RFC 9555, Section 3.3.2).

use super::super::{JsKey, JsValue, State, values::component_value};
use crate::json::{Key, Value};
use crate::{
    jscontact::{
        JSContactId, JSContactKind, JSContactProperty, JSContactValue, structured::Structured,
    },
    vcard::{Jscomp, VCardEntry, VCardParameter, VCardParameterName, VCardValue},
};

/// The components read so far.
pub(super) struct Components {
    structured: Structured,
    /// The values at each position of the structured value.
    parts: Vec<Option<Vec<String>>>,
    /// The default separator, and then each component and separator in the
    /// order of "components".
    jscomps: Vec<Jscomp>,
    has_parts: bool,
}

/// What reading a "components" array leaves to its caller.
pub(super) struct Read<'x, I: JSContactId, B: JSContactId> {
    /// The position each component has by its kind, if asked for.
    pub(super) positions: Vec<Option<usize>>,
    /// The members that are not of a component, each with the index of the
    /// component it is in.
    pub(super) unknown: Vec<(usize, JsKey<'x, I>, JsValue<'x, I, B>)>,
    /// The whole value, if it has a component that does not convert. It is
    /// to be carried as it is, since the components after that one have
    /// another index in the vCard; `unknown` is empty then.
    pub(super) unconverted: Option<JsValue<'x, I, B>>,
}

/// What a component converts to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Converted {
    /// A value of the structured value.
    Part,
    /// A separator of JSCOMPS.
    Separator,
    /// Nothing: it has no text, a kind without a position, or, in a
    /// localization, a member that is not converted.
    Nothing,
}

impl Components {
    pub(super) fn new(structured: Structured) -> Self {
        Self {
            structured,
            parts: vec![None; structured.kinds().len()],
            jscomps: vec![Jscomp::Separator(String::new())],
            has_parts: false,
        }
    }

    /// Whether no component has a position in the structured value.
    pub(super) fn is_empty(&self) -> bool {
        !self.has_parts
    }

    pub(super) fn set_default_separator(&mut self, separator: String) {
        self.jscomps[0] = Jscomp::Separator(separator);
    }

    /// Reads a "components" array.
    ///
    /// The components of a localization have no kind: `localized` is the
    /// position that each component of the Card has, which the one at the
    /// same index of the localization takes, with its "phonetic" if it has
    /// no "value". The positions are returned only if `with_positions`.
    ///
    /// A localization can also patch single components. The "value" of one
    /// that does not convert is then one of the `unknown` members, as the
    /// other components are not in the array.
    pub(super) fn read<'x, I, B>(
        &mut self,
        components: JsValue<'x, I, B>,
        localized: Option<&[Option<usize>]>,
        with_positions: bool,
    ) -> Read<'x, I, B>
    where
        I: JSContactId,
        B: JSContactId,
    {
        let mut read = Read {
            positions: Vec::new(),
            unknown: Vec::new(),
            unconverted: None,
        };
        let is_partial = localized.is_some_and(|localized| is_partial(&components, localized));
        if !is_partial && !self.converts(&components, localized) {
            read.unconverted = Some(components.clone());
        }

        for (index, component) in components
            .into_array()
            .unwrap_or_default()
            .into_iter()
            .enumerate()
        {
            let mut value = None;
            let mut phonetic = None;
            let mut position = None;
            let mut is_separator = false;

            for (key, member) in component.into_expanded_object() {
                match (key, member) {
                    (
                        Key::Property(JSContactProperty::Kind),
                        Value::Element(JSContactValue::Kind(kind)),
                    ) => {
                        if kind == JSContactKind::Separator {
                            is_separator = true;
                        } else {
                            position = self.structured.position(kind);
                            if position.is_none() {
                                read.unknown.push((
                                    index,
                                    Key::Property(JSContactProperty::Kind),
                                    Value::Element(JSContactValue::Kind(kind)),
                                ));
                            }
                        }
                    }
                    (
                        Key::Property(JSContactProperty::Value),
                        member @ (Value::Str(_) | Value::Element(_)),
                    ) => {
                        value = member.into_string();
                    }
                    (
                        Key::Property(JSContactProperty::Phonetic),
                        member @ (Value::Str(_) | Value::Element(_)),
                    ) if localized.is_some() => {
                        phonetic = member.into_string();
                    }
                    (key, member) => read.unknown.push((index, key, member)),
                }
            }

            if with_positions {
                read.positions.push(position);
            }

            // The "phonetic" next to a "value" has no place in the vCard.
            if value.is_some()
                && let Some(phonetic) = phonetic.take()
            {
                read.unknown.push((
                    index,
                    Key::Property(JSContactProperty::Phonetic),
                    Value::Str(phonetic),
                ));
            }
            let member = if value.is_some() {
                JSContactProperty::Value
            } else {
                JSContactProperty::Phonetic
            };
            let Some(value) = value.or(phonetic) else {
                continue;
            };
            let position = position.or_else(|| {
                localized
                    .filter(|_| !is_separator)
                    .and_then(|positions| positions.get(index).copied())
                    .flatten()
            });
            if let Some(position) = position {
                let value = value.into_owned();
                let index = match &mut self.parts[position] {
                    Some(part) => {
                        part.push(value);
                        part.len() - 1
                    }
                    part => {
                        *part = Some(vec![value]);
                        0
                    }
                };
                self.jscomps.push(Jscomp::Entry {
                    position: position as u32,
                    value: index as u32,
                });
                self.has_parts = true;
            } else if is_separator {
                self.jscomps.push(Jscomp::Separator(value.into_owned()));
            } else {
                read.unknown
                    .push((index, Key::Property(member), Value::Str(value)));
            }
        }

        if read.unconverted.is_some() {
            read.unknown.clear();
        }
        read
    }

    /// Whether each of the `components` converts, and, unless there are
    /// none, one of them to a value: separators alone make no N or ADR.
    fn converts<I, B>(
        &self,
        components: &JsValue<'_, I, B>,
        localized: Option<&[Option<usize>]>,
    ) -> bool
    where
        I: JSContactId,
        B: JSContactId,
    {
        let Value::Array(components) = components else {
            return false;
        };
        let mut has_part = components.is_empty();
        for (index, component) in components.iter().enumerate() {
            match self.converted(index, component, localized) {
                Converted::Part => has_part = true,
                Converted::Separator => {}
                Converted::Nothing => return false,
            }
        }
        has_part
    }

    /// What the `component` at `index` converts to.
    fn converted<I, B>(
        &self,
        index: usize,
        component: &JsValue<'_, I, B>,
        localized: Option<&[Option<usize>]>,
    ) -> Converted
    where
        I: JSContactId,
        B: JSContactId,
    {
        let has_text = |member| {
            matches!(
                component.as_object_and_get(&Key::Property(member)),
                Some(Value::Str(_) | Value::Element(_))
            )
        };
        if !has_text(JSContactProperty::Value)
            && (localized.is_none() || !has_text(JSContactProperty::Phonetic))
        {
            return Converted::Nothing;
        }
        // A PatchObject that sets "components" cannot also set a member of
        // one of them (RFC 8620, Section 5.3).
        if localized.is_some()
            && let Some(component) = component.as_object()
        {
            let has_value = has_text(JSContactProperty::Value);
            let converts = |key: &JsKey<'_, I>| match key {
                Key::Property(JSContactProperty::Kind | JSContactProperty::Value) => true,
                Key::Property(JSContactProperty::Phonetic) => !has_value,
                _ => false,
            };
            if !component.iter().all(|(key, _)| converts(key)) {
                return Converted::Nothing;
            }
        }

        let position = match component.as_object_and_get(&Key::Property(JSContactProperty::Kind)) {
            Some(Value::Element(JSContactValue::Kind(JSContactKind::Separator))) => {
                return Converted::Separator;
            }
            Some(Value::Element(JSContactValue::Kind(kind))) => self.structured.position(*kind),
            Some(_) => return Converted::Nothing,
            None => localized.and_then(|positions| positions.get(index).copied().flatten()),
        };
        match position {
            Some(_) => Converted::Part,
            None => Converted::Nothing,
        }
    }

    /// Whether there is a component or a separator to order.
    fn has_order(&self) -> bool {
        self.jscomps.len() > 1
    }

    /// The default separator, if it is not empty.
    fn default_separator(&self) -> Option<&str> {
        match self.jscomps.first() {
            Some(Jscomp::Separator(separator)) if !separator.is_empty() => Some(separator),
            _ => None,
        }
    }

    /// The components joined in their order: each separator as it is, and
    /// the default separator, or else a space, between two components that
    /// have none between them.
    pub(super) fn joined(&self) -> String {
        let default_separator = self.default_separator().unwrap_or(" ");
        let mut joined = String::new();
        let mut after_component = false;
        for jscomp in self.jscomps.iter().skip(1) {
            match jscomp {
                Jscomp::Entry { position, value } => {
                    if let Some(component) = self
                        .parts
                        .get(*position as usize)
                        .and_then(|part| part.as_ref())
                        .and_then(|part| part.get(*value as usize))
                    {
                        if after_component {
                            joined.push_str(default_separator);
                        }
                        joined.push_str(component);
                        after_component = true;
                    }
                }
                Jscomp::Separator(separator) => {
                    joined.push_str(separator);
                    after_component = false;
                }
            }
        }
        joined
    }

    /// Leaves `entry` with one JSCOMPS parameter, if it has more: the one of
    /// its components, or, if they are not ordered, the one that
    /// `vCard/convertedProperties` restored after it, which was not valid
    /// for the values it came with.
    pub(super) fn keep_one_jscomps(entry: &mut VCardEntry, is_ordered: bool) {
        let is_jscomps = |param: &VCardParameter| param.name == VCardParameterName::Jscomps;
        let kept = if is_ordered {
            entry.params.iter().position(is_jscomps)
        } else {
            entry.params.iter().rposition(is_jscomps)
        };
        let mut index = 0;
        entry.params.retain(|param| {
            let keep = !is_jscomps(param) || Some(index) == kept;
            index += 1;
            keep
        });
    }

    /// The JSCOMPS parameter, if there is a component or a separator to
    /// order, and the values of the structured value.
    pub(super) fn into_values(mut self) -> (Option<VCardParameter>, Vec<VCardValue>) {
        let jscomps = self
            .has_order()
            .then(|| VCardParameter::jscomps(self.jscomps));

        match self.structured {
            // The family names include the secondary surnames, after the
            // surnames, and the honorific suffixes include the generation
            // (RFC 9555, Section 2.5.5).
            Structured::Name => {
                for (from, to) in [(5, 0), (6, 4)] {
                    if let Some(values) = self.parts[from].clone() {
                        self.parts[to].get_or_insert_default().extend(values);
                    }
                }
            }
            // The extended address is the room, the floor, the apartment and
            // the building, and the street address is the number, the name,
            // the block, the direction, the landmark, the subdistrict and
            // the district (RFC 9555, Section 2.6.1).
            Structured::Address => {
                for (to, from) in [
                    (1, [7, 8, 9, 12].as_slice()),
                    (2, [10, 11, 13, 17, 16, 14, 15].as_slice()),
                ] {
                    let values = from
                        .iter()
                        .filter_map(|&position| self.parts[position].as_deref())
                        .flatten()
                        .cloned()
                        .collect::<Vec<_>>();
                    if !values.is_empty() {
                        self.parts[to] = Some(values);
                    }
                }
            }
        }

        (
            jscomps,
            self.parts.into_iter().map(component_value).collect(),
        )
    }
}

/// Whether the `components` of a localization are those that patches of
/// single components set, not the whole array: some are missing.
fn is_partial<I, B>(components: &JsValue<'_, I, B>, localized: &[Option<usize>]) -> bool
where
    I: JSContactId,
    B: JSContactId,
{
    let has_kind = |component: &JsValue<'_, I, B>| {
        component
            .as_object_and_get(&Key::Property(JSContactProperty::Kind))
            .is_some()
    };
    components.as_array().is_some_and(|components| {
        components.iter().any(|c| matches!(c, Value::Null))
            || (components.len() < localized.len() && !components.iter().any(has_kind))
    })
}

impl<'x, I, B> State<'x, I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Carries the "isOrdered" and the "defaultSeparator" of the Name or the
    /// Address at `path` as JSPROP if JSCOMPS does not hold them: if they
    /// are not of their type, or there is no JSCOMPS, as without an entry.
    /// Returns whether the components are ordered.
    pub(super) fn insert_order(
        &mut self,
        path: &[&str],
        components: &Components,
        is_ordered: Option<JsValue<'x, I, B>>,
        has_entry: bool,
    ) -> bool {
        let ordered = matches!(is_ordered, Some(Value::Bool(true)));
        let has_jscomps = has_entry && components.has_order();
        match is_ordered {
            None | Some(Value::Null | Value::Bool(false)) => {}
            Some(Value::Bool(true)) if has_jscomps => {}
            Some(value) => self.insert_jsprop_at(
                path,
                &[JSContactProperty::IsOrdered::<I>.to_cow().as_ref()],
                value,
            ),
        }
        if !has_jscomps && let Some(separator) = components.default_separator() {
            self.insert_jsprop_at(
                path,
                &[JSContactProperty::DefaultSeparator::<I>.to_cow().as_ref()],
                Value::Str(separator.to_string().into()),
            );
        }
        ordered
    }
}
