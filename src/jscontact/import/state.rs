/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The state of a conversion from vCard: the Card being built and what the
//! entries converted so far tell the ones after them.

use super::{
    JSContactConversionOptions, JsMap, JsValue, entry::EntryState, jcard::Unconverted,
    jsprop::Patch, localizations::Localizations, params::ExtractedParams, prop_ids::PropIds,
};
use crate::json::{Key, Value};
use crate::{
    common::{hashed::ObjectKeys, jsprop::with_object},
    diagnostic::{Diagnostic, DiagnosticKind, Location},
    jscontact::{JSContact, JSContactId, JSContactProperty, JSContactType, JSContactValue},
    vcard::{VCard, VCardEntry, VCardParameterName, VCardProperty, VCardValue},
};
use ahash::AHashMap;
use std::{cmp::Reverse, collections::HashSet};

pub(super) struct State<I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// The members of the converted object, in the order the conversion
    /// first sets them.
    pub(super) entries: JsMap<I, B>,
    /// What does not convert, for the `vCard` property.
    unconverted: Unconverted<I, B>,
    /// The JSPROP entries, which are set on the Card once it is built.
    pub(super) patches: Vec<Patch<I, B>>,
    pub(super) localizations: Localizations<I, B>,
    /// The language of the card, in lower case.
    pub(super) default_language: Option<String>,
    pub(super) prop_ids: PropIds<I>,
    /// The ALTID of the N entries that convert to the Name.
    pub(super) name_alt_id: Option<String>,
    pub(super) has_fn: bool,
    pub(super) has_n: bool,
    pub(super) has_gram_gender: bool,
    /// [`JSContactConversionOptions::include_vcard_parameters`].
    pub(super) include_vcard_parameters: bool,
    /// The entries that did not convert, when the conversion reports them.
    report: Option<Report>,
    /// The keys of the objects in the properties that hold many.
    names: ObjectKeys<JSContactProperty<I>>,
}

/// The diagnostics of a conversion that reports what it did not convert.
struct Report {
    /// The index in the vCard of each entry, in the order they are
    /// converted, if that is not the order of the vCard.
    order: Option<Vec<u32>>,
    diagnostics: Vec<Diagnostic>,
}

impl<I, B> State<I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Collects what the conversion of `vcard` needs and orders its entries.
    /// With `report`, the conversion collects a diagnostic for each entry it
    /// does not convert.
    pub(super) fn new(
        vcard: &mut VCard,
        options: JSContactConversionOptions,
        report: bool,
    ) -> Self {
        let mut entries = JsMap::with_capacity(vcard.entries.len() + 2);

        entries.extend([
            (
                Key::Property(JSContactProperty::Type),
                Value::Element(JSContactValue::Type(JSContactType::Card)),
            ),
            (
                Key::Property(JSContactProperty::Version),
                Value::Str("1.0".into()),
            ),
        ]);

        let (default_language, name_alt_id) = languages(vcard);
        let order = order_entries(vcard, default_language.as_deref());

        Self {
            entries,
            default_language,
            localizations: Default::default(),
            prop_ids: Default::default(),
            unconverted: Default::default(),
            patches: Vec::new(),
            name_alt_id,
            has_fn: false,
            has_n: false,
            has_gram_gender: false,
            include_vcard_parameters: options.include_vcard_parameters,
            report: report.then(|| Report {
                order,
                diagnostics: Vec::new(),
            }),
            names: Default::default(),
        }
    }

    /// The state an entry of the vCard is converted in.
    pub(super) fn entry(&self, entry: VCardEntry) -> EntryState {
        let mut entry = EntryState::new(entry, self.include_vcard_parameters);
        // An entry in a language may localize what another already did, and
        // is then recorded as it was.
        if self.include_vcard_parameters
            && !self.localizations.is_empty()
            && entry.entry.language().is_some()
        {
            entry.keep_original();
        }
        entry
    }

    /// Takes the parameters in `extract` that convert to JSContact out of
    /// `entry` (see [`ExtractedParams::extract`]).
    pub(super) fn extract_params(
        &self,
        entry: &mut EntryState,
        extract: &[VCardParameterName],
    ) -> ExtractedParams {
        ExtractedParams::extract(
            &entry.entry.name,
            &mut entry.entry.params,
            extract,
            self.default_language.as_deref(),
        )
    }

    /// Runs `f` on the object in the property `key`, which is created if it
    /// does not exist.
    #[inline]
    pub(super) fn with_object<R>(
        &mut self,
        key: JSContactProperty<I>,
        f: impl FnOnce(&mut JsMap<I, B>) -> R,
    ) -> R {
        with_object(
            self.entries
                .insert_or_get_mut(Key::Property(key), Value::new_object()),
            f,
        )
    }

    /// Adds `value` to the objects of `property`, or of its `sub_property`,
    /// and returns its key: `id`, or `k` and its position if there is none;
    /// followed by `-` and its position if the key is taken.
    pub(super) fn insert_named(
        &mut self,
        property: JSContactProperty<I>,
        sub_property: Option<JSContactProperty<I>>,
        id: Option<String>,
        value: JsValue<I, B>,
    ) -> String {
        let names = &mut self.names;
        with_object(
            self.entries
                .insert_or_get_mut(Key::Property(property.clone()), Value::new_object()),
            |objects| match sub_property {
                Some(sub_property) => with_object(
                    objects.insert_or_get_mut(Key::Property(sub_property), Value::new_object()),
                    |objects| names.insert_named(&property, objects, id, value),
                ),
                None => names.insert_named(&property, objects, id, value),
            },
        )
    }

    /// Finishes the conversion of the entry at `position` of the ordered
    /// vCard: reports it if it did not convert, and records what is left of
    /// it.
    pub(super) fn finish_entry(&mut self, position: usize, entry: EntryState) {
        if !entry.is_converted() {
            self.report_unconverted(position, &entry.entry);
        }
        if self.include_vcard_parameters {
            self.unconverted.record(entry);
        }
    }

    /// Reports that the `entry` at `position` of the ordered vCard did not
    /// convert.
    pub(super) fn report_unconverted(&mut self, position: usize, entry: &VCardEntry) {
        if let Some(report) = &mut self.report
            && !matches!(entry.name, VCardProperty::Version)
        {
            let index = match &report.order {
                Some(order) => order.get(position).copied().unwrap_or_default(),
                None => position as u32,
            };
            report.diagnostics.push(Diagnostic::new(
                Location::VCard { entry: index },
                entry.name.as_str(),
                DiagnosticKind::NotConverted,
            ));
        }
    }

    /// The Card, and the diagnostics of the conversion.
    pub(super) fn into_jscontact(mut self) -> (JSContact<'static, I, B>, Vec<Diagnostic>) {
        if let Some(localizations) = std::mem::take(&mut self.localizations).into_value() {
            self.entries.insert(
                Key::Property(JSContactProperty::Localizations),
                localizations,
            );
        }
        if let Some(vcard) = self.unconverted.take_value() {
            self.entries
                .insert(Key::Property(JSContactProperty::VCard), vcard);
        }

        let mut card = Value::Object(std::mem::replace(
            &mut self.entries,
            JsMap::from(Vec::new()),
        ));
        self.apply_patches(&mut card);

        (
            JSContact::new_unchecked(card),
            self.report
                .map(|report| report.diagnostics)
                .unwrap_or_default(),
        )
    }
}

/// The default language of the card and the ALTID of the N entries that
/// convert to its Name. A card that does not state its language but mostly
/// uses one gets a LANGUAGE entry for it.
fn languages(vcard: &mut VCard) -> (Option<String>, Option<String>) {
    // Find the default language and the most "popular" ALTID of N. Each is
    // counted with the index of its first entry, so that the earliest in
    // the vCard is the greatest among those of equal count.
    let mut default_language = None;
    let mut languages: AHashMap<String, (usize, Reverse<usize>)> = AHashMap::new();
    let mut language_count = 0;
    let mut langful_names: HashSet<&VCardProperty> = HashSet::new();
    let mut name_alt_ids: AHashMap<&str, (usize, Reverse<usize>)> = AHashMap::new();
    for (index, entry) in vcard.entries.iter().enumerate() {
        if let Some(lang) = entry.language() {
            languages
                .entry(lang.to_ascii_lowercase())
                .or_insert((0, Reverse(index)))
                .0 += 1;
            language_count += 1;
            langful_names.insert(&entry.name);
        }

        match &entry.name {
            VCardProperty::Language => {
                if let Some(VCardValue::Text(lang)) = entry.values.first() {
                    default_language = Some(lang.to_ascii_lowercase());
                }
            }
            VCardProperty::N => {
                if let Some(alt_id) = entry.alt_id() {
                    name_alt_ids.entry(alt_id).or_insert((0, Reverse(index))).0 += 1;
                }
            }
            _ => (),
        }
    }

    let name_alt_id = name_alt_ids
        .into_iter()
        .max_by_key(|&(_, rank)| rank)
        .map(|(alt_id, _)| alt_id.to_string());

    // Find the dominant language
    if default_language.is_none()
        && language_count > 1
        && let Some((lang, (max_count, _))) = languages.into_iter().max_by_key(|&(_, rank)| rank)
        && max_count
            > vcard
                .entries
                .iter()
                .filter(|entry| entry.language().is_none() && langful_names.contains(&entry.name))
                .count()
    {
        default_language = Some(lang.clone());
        vcard
            .entries
            .push(VCardEntry::new(VCardProperty::Language).with_value(lang));
    }

    (default_language, name_alt_id)
}

/// Orders the entries so that each comes after those it refers to: the ones
/// with a language other than the default after those without, then the
/// places of anniversaries and ROLE, then X-ABLabel. Entries of the same
/// weight keep the order of the vCard.
///
/// Returns the index in the vCard of each entry in the new order, or `None`
/// if the order did not change.
fn order_entries(vcard: &mut VCard, default_language: Option<&str>) -> Option<Vec<u32>> {
    let weight = |entry: &VCardEntry| {
        // Language tags are compared without regard to case (RFC 5646,
        // Section 2.1.1); the default one is in lower case.
        let weight = u8::from(entry.language().is_some_and(|lang| {
            !default_language.is_some_and(|default| default.eq_ignore_ascii_case(lang))
        }));

        match &entry.name {
            VCardProperty::Birthplace | VCardProperty::Deathplace | VCardProperty::Role => {
                weight + 2
            }
            VCardProperty::Other(name) if name.eq_ignore_ascii_case("X-ABLabel") => weight + 3,
            _ => weight,
        }
    };
    let weights = vcard.entries.iter().map(weight).collect::<Vec<_>>();
    if weights.is_sorted() {
        return None;
    }

    let mut order = (0..weights.len() as u32).collect::<Vec<_>>();
    order.sort_by_key(|&index| weights[index as usize]);
    let mut entries = std::mem::take(&mut vcard.entries)
        .into_iter()
        .map(Some)
        .collect::<Vec<_>>();
    vcard.entries = order
        .iter()
        .filter_map(|&index| entries.get_mut(index as usize).and_then(Option::take))
        .collect();
    Some(order)
}
