/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use crate::json::{JsonPointer, Key, Map, Property, Value};
use crate::{
    diagnostic::{Diagnostic, DiagnosticKind, Location},
    jscontact::{
        JSContact, JSContactId, JSContactKind, JSContactProperty, JSContactValue,
        import::{ConversionOptions, EntryState, State},
    },
    vcard::{
        Jscomp, VCard, VCardParameter, VCardParameterName, VCardParameterValue, VCardProperty,
        VCardValue, VCardValueType,
    },
};

impl VCard {
    pub fn into_jscontact<I, B>(self) -> JSContact<'static, I, B>
    where
        I: JSContactId,
        B: JSContactId,
    {
        self.into_jscontact_with_options(ConversionOptions::default())
    }

    pub fn into_jscontact_with_options<I, B>(
        self,
        options: ConversionOptions,
    ) -> JSContact<'static, I, B>
    where
        I: JSContactId,
        B: JSContactId,
    {
        self.convert(options, &mut None)
    }

    /// Converts to JSContact as [`VCard::into_jscontact_with_options`] does,
    /// and reports each property the conversion did not map: what it carries
    /// in `vCard/properties`, or drops when `include_vcard_parameters` is off,
    /// as [`DiagnosticKind::NotConverted`] at its entry in this vCard.
    /// `VERSION`, which describes the vCard rather than the contact, is not
    /// reported.
    ///
    /// [`VCard::diagnostics`] reports what the parser kept but did not
    /// interpret; call it before converting, since the conversion consumes
    /// the vCard.
    pub fn into_jscontact_with_report<I, B>(
        self,
        options: ConversionOptions,
    ) -> (JSContact<'static, I, B>, Vec<Diagnostic>)
    where
        I: JSContactId,
        B: JSContactId,
    {
        let mut report = Some(Vec::new());
        let contact = self.convert(options, &mut report);
        (contact, report.unwrap_or_default())
    }

    fn convert<I, B>(
        mut self,
        options: ConversionOptions,
        report: &mut Option<Vec<Diagnostic>>,
    ) -> JSContact<'static, I, B>
    where
        I: JSContactId,
        B: JSContactId,
    {
        let mut state = State::new(
            &mut self,
            options.include_vcard_parameters,
            report.is_some(),
        );
        let entry_order = state.entry_order.take();

        for (index, entry) in self.entries.into_iter().enumerate() {
            let mut entry = EntryState::new(entry);

            match &entry.entry.name {
                VCardProperty::Kind => {
                    if !state.has_property(JSContactProperty::Kind)
                        && let Some(kind) = entry.to_kind()
                    {
                        state
                            .entries
                            .insert(Key::Property(JSContactProperty::Kind), kind);
                        entry.set_converted_to::<I>(&[JSContactProperty::Kind::<I>
                            .to_string()
                            .as_ref()]);
                    }
                }
                VCardProperty::Source => {
                    state.map_named_entry(
                        &mut entry,
                        &[
                            VCardParameterName::PropId,
                            VCardParameterName::Pref,
                            VCardParameterName::Mediatype,
                        ],
                        JSContactProperty::Directories,
                        JSContactProperty::Uri,
                        [(
                            Key::Property(JSContactProperty::Kind),
                            Value::Element(JSContactValue::Kind(JSContactKind::Entry)),
                        )],
                    );
                }
                VCardProperty::OrgDirectory => {
                    state.map_named_entry(
                        &mut entry,
                        &[
                            VCardParameterName::PropId,
                            VCardParameterName::Pref,
                            VCardParameterName::Index,
                            VCardParameterName::Label,
                        ],
                        JSContactProperty::Directories,
                        JSContactProperty::Uri,
                        [(
                            Key::Property(JSContactProperty::Kind),
                            Value::Element(JSContactValue::Kind(JSContactKind::Directory)),
                        )],
                    );
                }
                VCardProperty::Anniversary | VCardProperty::Bday | VCardProperty::Deathdate => {
                    let kind = match &entry.entry.name {
                        VCardProperty::Anniversary => JSContactKind::Wedding,
                        VCardProperty::Bday => JSContactKind::Birth,
                        _ => JSContactKind::Death,
                    };

                    state.map_named_entry(
                        &mut entry,
                        &[VCardParameterName::PropId, VCardParameterName::Calscale],
                        JSContactProperty::Anniversaries,
                        JSContactProperty::Date,
                        [(
                            Key::Property(JSContactProperty::Kind),
                            Value::Element(JSContactValue::Kind(kind)),
                        )],
                    );
                }
                VCardProperty::Birthplace | VCardProperty::Deathplace => {
                    let kind = Value::Element(JSContactValue::Kind(
                        if entry.entry.name == VCardProperty::Birthplace {
                            JSContactKind::Birth
                        } else {
                            JSContactKind::Death
                        },
                    ));
                    // The place is a property of the Anniversary that BDAY or
                    // DEATHDATE converts to, which the sort puts first. An
                    // Anniversary must have a date, so without one there is
                    // nothing to put the place in, and it is not converted.
                    let anniversary = state
                        .entries
                        .get(&Key::Property(JSContactProperty::Anniversaries))
                        .and_then(|anniversaries| anniversaries.as_object())
                        .and_then(|anniversaries| {
                            anniversaries.iter().find(|(_, anniversary)| {
                                anniversary.as_object().is_some_and(|anniversary| {
                                    anniversary
                                        .get(&Key::Property(JSContactProperty::Kind))
                                        .is_some_and(|value| value == &kind)
                                })
                            })
                        })
                        .map(|(id, _)| id.to_string().into_owned());

                    // Only text and GEO can be mapped
                    let is_geo = matches!(entry.entry.values.first(), Some(VCardValue::Text(uri)) if uri.starts_with("geo:"));
                    if (is_geo || !entry.entry.is_type(&VCardValueType::Uri))
                        && let Some(anniversary) = anniversary
                        && let Some(text) = entry.to_text()
                    {
                        if is_geo {
                            // The "coordinates" property implies VALUE=URI.
                            entry
                                .entry
                                .params
                                .retain(|param| param.name != VCardParameterName::Value);
                        }
                        // Extract language and value type
                        let mut params = state.extract_params(
                            &entry.entry.name,
                            &mut entry.entry.params,
                            &[VCardParameterName::Language, VCardParameterName::PropId],
                        );

                        let prop_id = params.prop_id();
                        let alt_id = params.alt_id();

                        let patch_prop = if params.language.is_some() {
                            &entry.entry.name
                        } else if entry.entry.name == VCardProperty::Birthplace {
                            &VCardProperty::Bday
                        } else {
                            &VCardProperty::Deathdate
                        };
                        let patch_id = prop_id
                            .as_deref()
                            .filter(|prop_id| state.has_prop_id(patch_prop, prop_id))
                            .or_else(|| {
                                state.find_prop_id(
                                    patch_prop,
                                    entry.entry.group.as_deref(),
                                    alt_id.as_deref(),
                                )
                            })
                            .map(|prop_id| prop_id.to_string());

                        if patch_id.is_none()
                            && let Some(language) = params.language()
                        {
                            entry.entry.params.push(VCardParameter::language(language));
                        }

                        if let Some((lang, patch_id)) = params.language().zip(patch_id.as_deref()) {
                            let path = format!(
                                "{}/{}/{}/{}",
                                JSContactProperty::Anniversaries::<I>.to_cow().as_ref(),
                                patch_id,
                                JSContactProperty::Place::<I>.to_cow().as_ref(),
                                JSContactProperty::Full::<I>.to_cow().as_ref()
                            );

                            entry.set_converted_to::<I>(&[
                                JSContactProperty::Localizations::<I>.to_cow().as_ref(),
                                lang.as_str(),
                                path.as_str(),
                            ]);

                            state
                                .localizations
                                .entry(lang)
                                .or_default()
                                .push((path, text));
                        } else {
                            let prop_name = if !is_geo {
                                JSContactProperty::Full
                            } else {
                                JSContactProperty::Coordinates
                            };
                            let place = Value::Object(Map::from(vec![(
                                Key::Property(prop_name.clone()),
                                text,
                            )]));

                            // The anniversary the place refers to, or else the
                            // first one of its kind.
                            let patch_id =
                                state.with_object(JSContactProperty::Anniversaries, |entries| {
                                    let patch_id = patch_id
                                        .filter(|patch_id| {
                                            entries
                                                .get(&Key::Owned(patch_id.clone()))
                                                .is_some_and(|anniversary| anniversary.is_object())
                                        })
                                        .unwrap_or(anniversary);
                                    if let Some(Value::Object(anniversary)) =
                                        entries.get_mut(&Key::Owned(patch_id.clone()))
                                    {
                                        anniversary
                                            .insert(Key::Property(JSContactProperty::Place), place);
                                    }
                                    patch_id
                                });

                            entry.set_converted_to::<I>(&[
                                JSContactProperty::Anniversaries::<I>.to_cow().as_ref(),
                                patch_id.as_ref(),
                                JSContactProperty::Place::<I>.to_cow().as_ref(),
                                prop_name.to_cow().as_ref(),
                            ]);

                            state.track_prop(
                                &entry.entry,
                                JSContactProperty::Anniversaries,
                                alt_id,
                                patch_id,
                            );
                        }
                    }
                }
                VCardProperty::Fn => {
                    if (!state.has_fn
                        || (entry
                            .non_default_language(state.default_language.as_deref())
                            .is_some()
                            && !state.has_fn_localization))
                        && let Some(text) = entry.to_text()
                    {
                        if let Some(lang) = state
                            .extract_params(
                                &entry.entry.name,
                                &mut entry.entry.params,
                                &[VCardParameterName::Language],
                            )
                            .language
                        {
                            let path = format!(
                                "{}/{}",
                                JSContactProperty::Name::<I>.to_cow().as_ref(),
                                JSContactProperty::Full::<I>.to_cow().as_ref()
                            );

                            entry.set_converted_to::<I>(&[
                                JSContactProperty::Localizations::<I>.to_cow().as_ref(),
                                lang.as_str(),
                                path.as_str(),
                            ]);
                            state.has_fn_localization = true;
                            state
                                .localizations
                                .entry(lang)
                                .or_default()
                                .push((path, text));
                        } else {
                            state.has_fn = true;
                            state.with_object(JSContactProperty::Name, |object| {
                                object.insert(Key::Property(JSContactProperty::Full), text);
                            });
                            entry.set_converted_to::<I>(&[
                                JSContactProperty::Name::<I>.to_cow().as_ref(),
                                JSContactProperty::Full::<I>.to_cow().as_ref(),
                            ]);
                        }
                    }
                }
                VCardProperty::N => {
                    /*
                      Only process this N component if it matches the main ALTID and:
                      - It is the first N component
                      - Or it has a language that has not been processed yet
                    */
                    if state.name_alt_id.as_deref() == entry.entry.alt_id()
                        && (!state.has_n
                            || (entry
                                .non_default_language(state.default_language.as_deref())
                                .is_some()
                                && !state.has_n_localization))
                    {
                        let mut params = state.extract_params(
                            &entry.entry.name,
                            &mut entry.entry.params,
                            &[
                                VCardParameterName::Language,
                                VCardParameterName::Phonetic,
                                VCardParameterName::Script,
                                VCardParameterName::SortAs,
                                VCardParameterName::Jscomps,
                            ],
                        );

                        if !state.has_n
                            && let Some(language) = params.language()
                        {
                            entry.entry.params.push(VCardParameter::language(language));
                        }

                        /*

                           0 = family names (also known as surnames);
                           1 = given names;
                           2 = additional names;
                           3 = honorific prefixes;
                           4 = honorific suffixes;
                           5 = secondary surname;
                           6 = generation

                        */

                        let mut default_separator = None;
                        let mut is_ordered = false;
                        let mut components = Vec::new();

                        if !params.jscomps.is_empty() {
                            let mut is_valid = true;
                            let mut max_pos = 0;

                            for (pos, jscomp) in
                                std::mem::take(&mut params.jscomps).into_iter().enumerate()
                            {
                                match jscomp {
                                    Jscomp::Entry { position, value } => {
                                        if let Some(kind) =
                                            JSContactKind::from_vcard_n_pos(position as usize)
                                        {
                                            let value =
                                                match entry.entry.values.get(position as usize) {
                                                    Some(VCardValue::Text(text)) if value == 0 => {
                                                        Some(text.as_str())
                                                    }
                                                    Some(VCardValue::Component(values)) => values
                                                        .get(value as usize)
                                                        .map(|v| v.as_str()),
                                                    _ => None,
                                                };

                                            max_pos = std::cmp::max(max_pos, position);
                                            if let Some(value) = value {
                                                components.push(Value::Object(Map::from(vec![
                                                    (
                                                        Key::Property(JSContactProperty::Kind),
                                                        Value::Element(JSContactValue::Kind(kind)),
                                                    ),
                                                    (
                                                        Key::Property(JSContactProperty::Value),
                                                        Value::Str(value.to_string().into()),
                                                    ),
                                                ])));
                                                continue;
                                            }
                                        }

                                        is_valid = false;
                                        break;
                                    }
                                    Jscomp::Separator(sep) => {
                                        if !sep.is_empty() {
                                            if pos > 0 {
                                                components.push(Value::Object(Map::from(vec![
                                                    (
                                                        Key::Property(JSContactProperty::Kind),
                                                        Value::Element(JSContactValue::Kind(
                                                            JSContactKind::Separator,
                                                        )),
                                                    ),
                                                    (
                                                        Key::Property(JSContactProperty::Value),
                                                        Value::Str(sep.into()),
                                                    ),
                                                ])));
                                            } else {
                                                default_separator = sep.into();
                                            }
                                        }
                                    }
                                }
                            }

                            if is_valid
                                && !components.is_empty()
                                && max_pos <= (entry.entry.values.len() - 1) as u32
                            {
                                is_ordered = true;
                                entry.entry.values.clear();
                            }
                        }

                        if !is_ordered {
                            let mut components_ = Vec::with_capacity(7);
                            for (comp_id, value) in entry.entry.values.iter().enumerate() {
                                if let Some(kind) = JSContactKind::from_vcard_n_pos(comp_id) {
                                    match value {
                                        VCardValue::Text(text) if !text.is_empty() => {
                                            components_.push((kind, text.as_str()));
                                        }
                                        VCardValue::Component(text_list) => {
                                            for text in text_list {
                                                components_.push((kind, text.as_str()));
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                            }

                            components = components_
                                .iter()
                                .filter(|(kind, value)| {
                                    match kind {
                                        JSContactKind::Credential => {
                                            // 'credential' From vCard: ignore any value that also occurs in the Generation component.
                                            !components_
                                                .contains(&(JSContactKind::Generation, value))
                                        }
                                        JSContactKind::Surname => {
                                            // 'surname': From vCard: ignore any value that also occurs in the Secondary surname component.
                                            !components_.contains(&(JSContactKind::Surname2, value))
                                        }
                                        _ => true,
                                    }
                                })
                                .map(|(kind, value)| {
                                    Value::Object(Map::from(vec![
                                        (
                                            Key::Property(JSContactProperty::Kind),
                                            Value::Element(JSContactValue::Kind(*kind)),
                                        ),
                                        (
                                            Key::Property(JSContactProperty::Value),
                                            Value::Str(value.to_string().into()),
                                        ),
                                    ]))
                                })
                                .collect::<Vec<_>>();
                        }

                        if let Some(lang) = params.language() {
                            // The localization patches this object.
                            state.with_object(JSContactProperty::Name, |_| ());

                            let path = format!(
                                "{}/{}",
                                JSContactProperty::Name::<I>.to_cow().as_ref(),
                                JSContactProperty::Components::<I>.to_cow().as_ref(),
                            );

                            entry.set_converted_to::<I>(&[
                                JSContactProperty::Localizations::<I>.to_cow().as_ref(),
                                lang.as_str(),
                                path.as_str(),
                            ]);

                            state.has_n_localization = true;
                            let locale = state.localizations.entry(lang).or_default();
                            locale.push((path, Value::Array(components)));

                            for (prop, value) in params.into_iter(&entry.entry.name) {
                                locale.push((
                                    format!(
                                        "{}/{}",
                                        JSContactProperty::Name::<I>.to_cow().as_ref(),
                                        prop.to_string()
                                    ),
                                    value,
                                ));
                            }
                        } else {
                            state.has_n = true;
                            state.with_object(JSContactProperty::Name, |name| {
                                name.extend(params.into_iter(&entry.entry.name));
                                name.insert(
                                    Key::Property(JSContactProperty::Components),
                                    Value::Array(components),
                                );
                                if let Some(default_separator) = default_separator {
                                    name.insert_unchecked(
                                        Key::Property(JSContactProperty::DefaultSeparator),
                                        Value::Str(default_separator.into()),
                                    );
                                }
                                if is_ordered {
                                    name.insert_unchecked(
                                        Key::Property(JSContactProperty::IsOrdered),
                                        Value::Bool(true),
                                    );
                                }
                            });
                            entry.set_converted_to::<I>(&[
                                JSContactProperty::Name::<I>.to_cow().as_ref(),
                                JSContactProperty::Components::<I>.to_cow().as_ref(),
                            ]);
                        }
                    }
                }
                VCardProperty::Gramgender => {
                    if !state.has_gram_gender
                        && let Some(gram_gender) = entry.to_gram_gender()
                    {
                        state.extract_params(&entry.entry.name, &mut entry.entry.params, &[]);
                        state.with_object(JSContactProperty::SpeakToAs, |object| {
                            object.insert(JSContactProperty::GrammaticalGender, gram_gender);
                        });
                        state.has_gram_gender = true;
                        entry.set_converted_to::<I>(&[
                            JSContactProperty::SpeakToAs::<I>.to_cow().as_ref(),
                            JSContactProperty::GrammaticalGender::<I>.to_cow().as_ref(),
                        ]);
                    }
                }
                VCardProperty::Pronouns => {
                    state.map_named_entry(
                        &mut entry,
                        &[
                            VCardParameterName::Language,
                            VCardParameterName::PropId,
                            VCardParameterName::Altid,
                            VCardParameterName::Pref,
                        ],
                        JSContactProperty::SpeakToAs,
                        JSContactProperty::Pronouns,
                        [],
                    );
                }
                VCardProperty::Nickname => {
                    for value in std::mem::take(&mut entry.entry.values) {
                        let mut value_entry = entry.clone();
                        value_entry.entry.values = vec![value];

                        state.map_named_entry(
                            &mut value_entry,
                            &[
                                VCardParameterName::Type,
                                VCardParameterName::Pref,
                                VCardParameterName::PropId,
                                VCardParameterName::Altid,
                                VCardParameterName::Language,
                            ],
                            JSContactProperty::Nicknames,
                            JSContactProperty::Name,
                            [],
                        );
                        not_converted(report, &entry_order, index, &value_entry);
                        state.add_conversion_props(value_entry);
                    }
                    continue;
                }
                VCardProperty::Photo | VCardProperty::Logo | VCardProperty::Sound => {
                    let kind = match &entry.entry.name {
                        VCardProperty::Photo => JSContactKind::Photo,
                        VCardProperty::Logo => JSContactKind::Logo,
                        _ => JSContactKind::Sound,
                    };
                    state.map_named_entry(
                        &mut entry,
                        &[
                            VCardParameterName::Mediatype,
                            VCardParameterName::Pref,
                            VCardParameterName::PropId,
                            VCardParameterName::Label,
                        ],
                        JSContactProperty::Media,
                        JSContactProperty::Uri,
                        [(
                            Key::Property(JSContactProperty::Kind),
                            Value::Element(JSContactValue::Kind(kind)),
                        )],
                    );
                }
                VCardProperty::Adr => {
                    let mut params = state.extract_params(
                        &entry.entry.name,
                        &mut entry.entry.params,
                        &[
                            VCardParameterName::Language,
                            VCardParameterName::Phonetic,
                            VCardParameterName::Script,
                            VCardParameterName::Label,
                            VCardParameterName::Geo,
                            VCardParameterName::Tz,
                            VCardParameterName::Cc,
                            VCardParameterName::PropId,
                            VCardParameterName::Altid,
                            VCardParameterName::Pref,
                            VCardParameterName::Type,
                            VCardParameterName::Jscomps,
                        ],
                    );

                    let prop_id = params.prop_id();
                    let alt_id = params.alt_id();

                    // Locate the address to patch or reset language
                    let addr_patch = if params.language.is_some() {
                        let addr_patch = prop_id
                            .as_deref()
                            .filter(|prop_id| state.has_prop_id(&entry.entry.name, prop_id))
                            .or_else(|| {
                                state.find_prop_id(
                                    &entry.entry.name,
                                    entry.entry.group.as_deref(),
                                    alt_id.as_deref(),
                                )
                            });

                        if addr_patch.is_none()
                            && let Some(language) = params.language()
                        {
                            entry.entry.params.push(VCardParameter::language(language));
                        }
                        addr_patch
                    } else {
                        None
                    };

                    /*

                    0 = ADR-component-pobox ";"
                    1 = ADR-component-ext ";"
                    2 = ADR-component-street ";"
                    3 = ADR-component-locality ";"
                    4 = ADR-component-region ";"
                    5 = ADR-component-code ";"
                    6 = ADR-component-country ";"
                    7 = ADR-component-room ";"
                    8 = ADR-component-apartment ";"
                    9 = ADR-component-floor ";"
                    10 = ADR-component-streetnumber ";"
                    11 = ADR-component-streetname ";"
                    12 = ADR-component-building ";"
                    13 = ADR-component-block ";"
                    14 = ADR-component-subdistrict ";"
                    15 = ADR-component-district ";"
                    16 = ADR-component-landmark ";"
                    17 = ADR-component-direction ";"

                    */

                    let mut default_separator = None;
                    let mut is_ordered = false;
                    let mut components = Vec::new();

                    if !params.jscomps.is_empty() {
                        let mut is_valid = true;
                        let mut max_pos = 0;

                        for (pos, jscomp) in
                            std::mem::take(&mut params.jscomps).into_iter().enumerate()
                        {
                            match jscomp {
                                Jscomp::Entry { position, value } => {
                                    if let Some(kind) =
                                        JSContactKind::from_vcard_adr_pos(position as usize)
                                    {
                                        let value = match entry.entry.values.get(position as usize)
                                        {
                                            Some(VCardValue::Text(text)) if value == 0 => {
                                                Some(text.as_str())
                                            }
                                            Some(VCardValue::Component(values)) => {
                                                values.get(value as usize).map(|v| v.as_str())
                                            }
                                            _ => None,
                                        };

                                        max_pos = std::cmp::max(max_pos, position);
                                        if let Some(value) = value {
                                            components.push(Value::Object(Map::from(vec![
                                                (
                                                    Key::Property(JSContactProperty::Kind),
                                                    Value::Element(JSContactValue::Kind(kind)),
                                                ),
                                                (
                                                    Key::Property(JSContactProperty::Value),
                                                    Value::Str(value.to_string().into()),
                                                ),
                                            ])));
                                            continue;
                                        }
                                    }

                                    is_valid = false;
                                    break;
                                }
                                Jscomp::Separator(sep) => {
                                    if !sep.is_empty() {
                                        if pos > 0 {
                                            components.push(Value::Object(Map::from(vec![
                                                (
                                                    Key::Property(JSContactProperty::Kind),
                                                    Value::Element(JSContactValue::Kind(
                                                        JSContactKind::Separator,
                                                    )),
                                                ),
                                                (
                                                    Key::Property(JSContactProperty::Value),
                                                    Value::Str(sep.into()),
                                                ),
                                            ])));
                                        } else {
                                            default_separator = sep.into();
                                        }
                                    }
                                }
                            }
                        }

                        if is_valid
                            && !components.is_empty()
                            && max_pos <= (entry.entry.values.len() - 1) as u32
                        {
                            is_ordered = true;
                            entry.entry.values.clear();
                        }
                    }

                    if !is_ordered {
                        components.clear();

                        let is_rfc9554_adr = entry.entry.values.iter().skip(7).any(|v| match v {
                            VCardValue::Text(text) => !text.is_empty(),
                            VCardValue::Component(text_list) => !text_list.is_empty(),
                            _ => false,
                        });

                        for (pos, value) in entry.entry.values.drain(..).enumerate() {
                            if is_rfc9554_adr && (pos == 1 || pos == 2) {
                                // From vCard: ignore if the ADR structured value is of the format defined in [RFC9554]. Otherwise, convert to "apartment".
                                // From vCard: ignore if the ADR structured value is of the format defined in [RFC9554]. Otherwise, convert to "name".
                                continue;
                            }

                            if let Some(kind) = JSContactKind::from_vcard_adr_pos(pos) {
                                match value {
                                    VCardValue::Text(text) if !text.is_empty() => {
                                        components.push(Value::Object(Map::from(vec![
                                            (
                                                Key::Property(JSContactProperty::Kind),
                                                Value::Element(JSContactValue::Kind(kind)),
                                            ),
                                            (
                                                Key::Property(JSContactProperty::Value),
                                                Value::Str(text.into()),
                                            ),
                                        ])));
                                    }
                                    VCardValue::Component(text_list) => {
                                        for text in text_list {
                                            components.push(Value::Object(Map::from(vec![
                                                (
                                                    Key::Property(JSContactProperty::Kind),
                                                    Value::Element(JSContactValue::Kind(kind)),
                                                ),
                                                (
                                                    Key::Property(JSContactProperty::Value),
                                                    Value::Str(text.into()),
                                                ),
                                            ])));
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }

                    if let Some((lang, addr_patch)) = params.language().zip(addr_patch) {
                        let address = format!(
                            "{}/{}",
                            JSContactProperty::Addresses::<I>.to_cow().as_ref(),
                            addr_patch,
                        );
                        let path = format!(
                            "{address}/{}",
                            JSContactProperty::Components::<I>.to_cow().as_ref(),
                        );
                        entry.set_converted_to::<I>(&[
                            JSContactProperty::Localizations::<I>.to_cow().as_ref(),
                            lang.as_str(),
                            path.as_str(),
                        ]);

                        let locale = state.localizations.entry(lang).or_default();

                        for (prop_name, value) in params.into_iter(&entry.entry.name) {
                            locale.push((format!("{address}/{}", prop_name.to_string()), value));
                        }

                        locale.push((path, Value::Array(components)));
                    } else {
                        let mut addr = Map::from(Vec::with_capacity(4));

                        addr.extend(params.into_iter(&entry.entry.name));
                        addr.insert_unchecked(
                            Key::Property(JSContactProperty::Components),
                            Value::Array(components),
                        );
                        if let Some(default_separator) = default_separator {
                            addr.insert_unchecked(
                                Key::Property(JSContactProperty::DefaultSeparator),
                                Value::Str(default_separator.into()),
                            );
                        }
                        if is_ordered {
                            addr.insert_unchecked(
                                Key::Property(JSContactProperty::IsOrdered),
                                Value::Bool(true),
                            );
                        }

                        let prop_id = state.with_object(JSContactProperty::Addresses, |entries| {
                            entries.insert_named(prop_id, Value::Object(addr))
                        });

                        entry.set_converted_to::<I>(&[
                            JSContactProperty::Addresses::<I>.to_cow().as_ref(),
                            prop_id.as_str(),
                            JSContactProperty::Components::<I>.to_cow().as_ref(),
                        ]);

                        state.track_prop(
                            &entry.entry,
                            JSContactProperty::Addresses,
                            alt_id,
                            prop_id,
                        );
                    }
                }
                VCardProperty::Email => {
                    state.map_named_entry(
                        &mut entry,
                        &[
                            VCardParameterName::Type,
                            VCardParameterName::Pref,
                            VCardParameterName::PropId,
                            VCardParameterName::Label,
                        ],
                        JSContactProperty::Emails,
                        JSContactProperty::Address,
                        [],
                    );
                }
                VCardProperty::Impp => {
                    state.map_named_entry(
                        &mut entry,
                        &[
                            VCardParameterName::Type,
                            VCardParameterName::Pref,
                            VCardParameterName::PropId,
                            VCardParameterName::Label,
                            VCardParameterName::ServiceType,
                            VCardParameterName::Username,
                        ],
                        JSContactProperty::OnlineServices,
                        JSContactProperty::Uri,
                        [],
                    );
                    entry.set_map_name();
                }
                VCardProperty::Lang => {
                    state.map_named_entry(
                        &mut entry,
                        &[
                            VCardParameterName::Type,
                            VCardParameterName::Pref,
                            VCardParameterName::PropId,
                            VCardParameterName::Label,
                        ],
                        JSContactProperty::PreferredLanguages,
                        JSContactProperty::Language,
                        [],
                    );
                }
                VCardProperty::Language | VCardProperty::Prodid | VCardProperty::Uid => {
                    let key = Key::Property(match &entry.entry.name {
                        VCardProperty::Language => JSContactProperty::Language,
                        VCardProperty::Prodid => JSContactProperty::ProdId,
                        _ => JSContactProperty::Uid,
                    });

                    if !state.entries.contains_key(&key)
                        && let Some(text) = entry.to_text()
                    {
                        entry.set_converted_to::<I>(&[key.to_string().as_ref()]);
                        state.entries.insert(key, text);
                    }
                }
                VCardProperty::Socialprofile => {
                    // An empty value is neither a URI nor a username (RFC 9554,
                    // Section 3.5). The entry is kept unconverted, with all of its
                    // parameters, rather than becoming an OnlineService with
                    // neither uri nor user (stalwartlabs/calcard#16).
                    let has_value = entry
                        .entry
                        .values
                        .first()
                        .is_some_and(|value| value.as_text() != Some(""));

                    // A URI value is the service's uri, and any other value
                    // its user (RFC 9555, Section 2.7.5).
                    if has_value && entry.entry.is_type(&VCardValueType::Text) {
                        // The user property implies VALUE=TEXT. USERNAME is not
                        // extracted, so that a second user value is kept as a
                        // parameter instead of overwriting this one.
                        entry
                            .entry
                            .params
                            .retain(|param| param.name != VCardParameterName::Value);
                        state.map_named_entry(
                            &mut entry,
                            &[
                                VCardParameterName::Type,
                                VCardParameterName::Pref,
                                VCardParameterName::PropId,
                                VCardParameterName::Label,
                                VCardParameterName::ServiceType,
                            ],
                            JSContactProperty::OnlineServices,
                            JSContactProperty::User,
                            [],
                        );
                    } else if has_value {
                        state.map_named_entry(
                            &mut entry,
                            &[
                                VCardParameterName::Type,
                                VCardParameterName::Pref,
                                VCardParameterName::PropId,
                                VCardParameterName::Label,
                                VCardParameterName::ServiceType,
                                VCardParameterName::Username,
                            ],
                            JSContactProperty::OnlineServices,
                            JSContactProperty::Uri,
                            [],
                        );
                    }
                }
                VCardProperty::Tel => {
                    state.map_named_entry(
                        &mut entry,
                        &[
                            VCardParameterName::Type,
                            VCardParameterName::Pref,
                            VCardParameterName::PropId,
                            VCardParameterName::Label,
                        ],
                        JSContactProperty::Phones,
                        JSContactProperty::Number,
                        [],
                    );
                }
                VCardProperty::ContactUri => {
                    state.map_named_entry(
                        &mut entry,
                        &[
                            VCardParameterName::Type,
                            VCardParameterName::Pref,
                            VCardParameterName::PropId,
                            VCardParameterName::Label,
                            VCardParameterName::Mediatype,
                        ],
                        JSContactProperty::Links,
                        JSContactProperty::Uri,
                        [(
                            Key::Property(JSContactProperty::Kind),
                            Value::Element(JSContactValue::Kind(JSContactKind::Contact)),
                        )],
                    );
                }
                VCardProperty::Title => {
                    state.map_named_entry(
                        &mut entry,
                        &[
                            VCardParameterName::PropId,
                            VCardParameterName::Altid,
                            VCardParameterName::Language,
                        ],
                        JSContactProperty::Titles,
                        JSContactProperty::Name,
                        [(
                            Key::Property(JSContactProperty::Kind),
                            Value::Element(JSContactValue::Kind(JSContactKind::Title)),
                        )],
                    );
                }
                VCardProperty::Role => {
                    let prop_id = state
                        .find_prop_id(
                            &VCardProperty::Org,
                            entry.entry.group.as_deref(),
                            entry.entry.alt_id(),
                        )
                        .map(|s| s.to_string());
                    state.map_named_entry(
                        &mut entry,
                        &[
                            VCardParameterName::PropId,
                            VCardParameterName::Altid,
                            VCardParameterName::Language,
                        ],
                        JSContactProperty::Titles,
                        JSContactProperty::Name,
                        [
                            Some((
                                Key::Property(JSContactProperty::Kind),
                                Value::Element(JSContactValue::Kind(JSContactKind::Role)),
                            )),
                            prop_id.map(|prop_id| {
                                (
                                    Key::Property(JSContactProperty::OrganizationId),
                                    Value::Str(prop_id.into()),
                                )
                            }),
                        ]
                        .into_iter()
                        .flatten(),
                    );
                }
                VCardProperty::Hobby | VCardProperty::Interest | VCardProperty::Expertise => {
                    let kind = match &entry.entry.name {
                        VCardProperty::Expertise => JSContactKind::Expertise,
                        VCardProperty::Hobby => JSContactKind::Hobby,
                        _ => JSContactKind::Interest,
                    };
                    state.map_named_entry(
                        &mut entry,
                        &[
                            VCardParameterName::Level,
                            VCardParameterName::Index,
                            VCardParameterName::Label,
                            VCardParameterName::PropId,
                            VCardParameterName::Altid,
                            VCardParameterName::Language,
                        ],
                        JSContactProperty::PersonalInfo,
                        JSContactProperty::Value,
                        [(
                            Key::Property(JSContactProperty::Kind),
                            Value::Element(JSContactValue::Kind(kind)),
                        )],
                    );
                }
                VCardProperty::Org => {
                    let units = entry
                        .text_parts_borrowed()
                        .skip(1)
                        .map(|unit| {
                            Value::Object(Map::from(vec![(
                                Key::Property(JSContactProperty::Name),
                                Value::Str(unit.to_string().into()),
                            )]))
                        })
                        .collect::<Vec<_>>();

                    state.map_named_entry(
                        &mut entry,
                        &[
                            VCardParameterName::Type,
                            VCardParameterName::PropId,
                            VCardParameterName::SortAs,
                        ],
                        JSContactProperty::Organizations,
                        JSContactProperty::Name,
                        [(!units.is_empty()).then_some({
                            (Key::Property(JSContactProperty::Units), Value::Array(units))
                        })]
                        .into_iter()
                        .flatten(),
                    );
                }
                VCardProperty::Member | VCardProperty::Categories => {
                    let key = if entry.entry.name == VCardProperty::Member {
                        JSContactProperty::Members
                    } else {
                        JSContactProperty::Keywords
                    };

                    entry.set_converted_to::<I>(&[key.to_cow().as_ref()]);

                    state.with_object(key, |obj| {
                        for key in entry.entry.values.drain(..).filter_map(|v| v.into_text()) {
                            obj.insert(Key::from(key), Value::Bool(true));
                        }
                    });
                }
                VCardProperty::Created | VCardProperty::Rev => {
                    let key = Key::Property(match &entry.entry.name {
                        VCardProperty::Created => JSContactProperty::Created,
                        _ => JSContactProperty::Updated,
                    });

                    if !state.entries.contains_key(&key)
                        && let Some(text) = entry.to_timestamp()
                    {
                        entry.set_converted_to::<I>(&[key.to_string().as_ref()]);
                        state.entries.insert(key, text);
                    }
                }
                VCardProperty::Note => {
                    state.map_named_entry(
                        &mut entry,
                        &[
                            VCardParameterName::Author,
                            VCardParameterName::AuthorName,
                            VCardParameterName::Created,
                            VCardParameterName::Language,
                            VCardParameterName::PropId,
                        ],
                        JSContactProperty::Notes,
                        JSContactProperty::Note,
                        [],
                    );
                }
                VCardProperty::Url | VCardProperty::Key | VCardProperty::Caladruri => {
                    let prop = match &entry.entry.name {
                        VCardProperty::Url => JSContactProperty::Links,
                        VCardProperty::Key => JSContactProperty::CryptoKeys,
                        _ => JSContactProperty::SchedulingAddresses,
                    };
                    state.map_named_entry(
                        &mut entry,
                        &[
                            VCardParameterName::Type,
                            VCardParameterName::Pref,
                            VCardParameterName::PropId,
                            VCardParameterName::Label,
                            VCardParameterName::Mediatype,
                        ],
                        prop,
                        JSContactProperty::Uri,
                        [],
                    );
                }
                VCardProperty::Fburl | VCardProperty::Caluri => {
                    let kind = match &entry.entry.name {
                        VCardProperty::Fburl => JSContactKind::FreeBusy,
                        _ => JSContactKind::Calendar,
                    };
                    state.map_named_entry(
                        &mut entry,
                        &[
                            VCardParameterName::Type,
                            VCardParameterName::Pref,
                            VCardParameterName::PropId,
                            VCardParameterName::Label,
                            VCardParameterName::Mediatype,
                        ],
                        JSContactProperty::Calendars,
                        JSContactProperty::Uri,
                        [(
                            Key::Property(JSContactProperty::Kind),
                            Value::Element(JSContactValue::Kind(kind)),
                        )],
                    );
                }
                VCardProperty::Related => {
                    if let Some(text) = entry.to_string() {
                        let mut params = state.extract_params(
                            &entry.entry.name,
                            &mut entry.entry.params,
                            &[VCardParameterName::Type],
                        );
                        entry.set_converted_to::<I>(&[
                            JSContactProperty::RelatedTo::<I>.to_cow().as_ref(),
                            text.as_ref(),
                        ]);
                        state.with_object(JSContactProperty::RelatedTo, |related| {
                            related.insert(
                                Key::from(text),
                                Value::Object(Map::from(vec![(
                                    Key::Property(JSContactProperty::Relation),
                                    Value::Object(Map::from_iter(params.types().into_iter().map(
                                        |t| {
                                            (
                                                Key::Owned(t.into_string().to_ascii_lowercase()),
                                                Value::Bool(true),
                                            )
                                        },
                                    ))),
                                )])),
                            );
                        });
                    }
                }
                VCardProperty::Tz | VCardProperty::Geo => {
                    let (key, value) = match &entry.entry.name {
                        VCardProperty::Tz => {
                            (Key::Property(JSContactProperty::TimeZone), entry.to_tz())
                        }
                        _ => (
                            Key::Property(JSContactProperty::Coordinates),
                            entry.to_text(),
                        ),
                    };

                    if let Some(value) = value {
                        let prop_id = state
                            .find_prop_id(
                                &VCardProperty::Adr,
                                entry.entry.group.as_deref(),
                                entry.entry.alt_id(),
                            )
                            .map(|s| s.to_string());

                        entry.set_map_name();

                        let name = key.to_string().into_owned();
                        let prop_id =
                            state.with_object(JSContactProperty::Addresses, |addresses| {
                                if let Some(prop_id) = prop_id
                                    && let Some(addr) = addresses
                                        .get_mut(&Key::Owned(prop_id.clone()))
                                        .and_then(|v| v.as_object_mut())
                                        .filter(|v| !v.contains_key(&key))
                                {
                                    addr.insert(key, value);
                                    prop_id
                                } else {
                                    addresses.insert_named(
                                        None,
                                        Value::Object(Map::from(vec![(key, value)])),
                                    )
                                }
                            });
                        entry.set_converted_to::<I>(&[
                            JSContactProperty::Addresses::<I>.to_cow().as_ref(),
                            prop_id.as_str(),
                            name.as_str(),
                        ]);
                    }
                }
                VCardProperty::Other(name)
                    if name.eq_ignore_ascii_case("X-ABLabel") && entry.entry.group.is_some() =>
                {
                    if let Some(prop) = state.find_entry_by_group(entry.entry.group.as_deref()) {
                        let prop_id = prop.prop_id.to_string();
                        let prop_js = Key::Property(prop.prop_js.clone());

                        if let Some(obj) = state
                            .entries
                            .get_mut(&prop_js)
                            .and_then(|v| v.as_object_mut())
                            .and_then(|v| v.get_mut(&Key::Owned(prop_id.clone())))
                            .and_then(|v| v.as_object_mut())
                            .filter(|v| !v.contains_key(&Key::Property(JSContactProperty::Label)))
                            && let Some(value) = entry.to_text()
                        {
                            obj.insert_unchecked(Key::Property(JSContactProperty::Label), value);
                            entry.set_map_name();
                            entry.set_converted_to::<I>(&[
                                prop_js.to_string().as_ref(),
                                prop_id.as_str(),
                                JSContactProperty::Label::<I>.to_cow().as_ref(),
                            ]);
                        }
                    }
                }
                VCardProperty::Jsprop => {
                    if let Some(VCardParameter {
                        name: VCardParameterName::Jsptr,
                        value: VCardParameterValue::Text(ptr),
                    }) = entry.entry.params.first()
                    {
                        let ptr = JsonPointer::<JSContactProperty<I>>::parse(ptr);

                        // A JSPROP value is any JSON value, not a Card.
                        if let Some(VCardValue::Text(text)) = entry.entry.values.first()
                            && let Ok(value) =
                                Value::<JSContactProperty<I>, JSContactValue<I, B>>::parse_json(
                                    text,
                                )
                        {
                            state.patch_objects.push((ptr, value.into_owned()));
                            continue;
                        }
                    }
                }
                VCardProperty::Version
                | VCardProperty::Xml
                | VCardProperty::Gender
                | VCardProperty::Clientpidmap
                | VCardProperty::Other(_) => (),
                VCardProperty::Begin | VCardProperty::End => {
                    continue;
                }
            }

            not_converted(report, &entry_order, index, &entry);
            state.add_conversion_props(entry);
        }

        state.into_jscontact()
    }
}

/// Reports an entry that is about to be set aside without a conversion.
/// `order` maps the position of the entry in the conversion to its index in
/// the vCard.
fn not_converted(
    report: &mut Option<Vec<Diagnostic>>,
    order: &Option<Vec<u32>>,
    position: usize,
    entry: &EntryState,
) {
    if let (Some(report), Some(order)) = (report, order)
        && entry.converted_to.is_none()
        && !matches!(entry.entry.name, VCardProperty::Version)
    {
        report.push(Diagnostic::new(
            Location::VCard {
                entry: order[position],
            },
            entry.entry.name.as_str(),
            DiagnosticKind::NotConverted,
        ));
    }
}
