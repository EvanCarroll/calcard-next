/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! FN and N, which convert to the Name, and GRAMGENDER (RFC 9555, Sections
//! 2.5.2, 2.5.5 and 2.5.4).

use super::{
    super::{entry::EntryState, state::State},
    components::Components,
};
use crate::json::Key;
use crate::{
    jscontact::{JSContactId, JSContactProperty, structured::Structured},
    vcard::{VCardParameter, VCardParameterName},
};

impl<I, B> State<I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// FN: the "full" name. The first one converts, and the first one in a
    /// language other than the default localizes it.
    pub(super) fn convert_fn(&mut self, entry: &mut EntryState) {
        if self.has_fn
            && entry
                .non_default_language(self.default_language.as_deref())
                .is_none()
        {
            return;
        }
        let Some(text) = entry.take_text() else {
            return;
        };
        let name = JSContactProperty::Name::<I>.to_cow();
        let full = JSContactProperty::Full::<I>.to_cow();

        if let Some(lang) = self
            .extract_params(entry, &[VCardParameterName::Language])
            .language
        {
            let path = format!("{name}/{full}");
            if self.localizations.contains(&lang, &path) {
                entry.reject();
                return;
            }
            entry.set_converted_to(&[
                JSContactProperty::Localizations::<I>.to_cow().as_ref(),
                lang.as_str(),
                path.as_str(),
            ]);
            self.localizations.language(lang).push(path, text);
        } else {
            self.has_fn = true;
            self.with_object(JSContactProperty::Name, |object| {
                object.insert(Key::Property(JSContactProperty::Full), text);
            });
            entry.set_converted_to(&[name.as_ref(), full.as_ref()]);
        }
    }

    /// N: the "components" of the Name. Only the entries with the ALTID
    /// most of them have convert: the first one, and the first one in a
    /// language other than the default, which localizes it.
    pub(super) fn convert_n(&mut self, entry: &mut EntryState) {
        if self.name_alt_id.as_deref() != entry.entry.alt_id()
            || (self.has_n
                && entry
                    .non_default_language(self.default_language.as_deref())
                    .is_none())
        {
            return;
        }

        let mut params = self.extract_params(
            entry,
            &[
                VCardParameterName::Language,
                VCardParameterName::Phonetic,
                VCardParameterName::Script,
                VCardParameterName::SortAs,
                VCardParameterName::Jscomps,
            ],
        );
        // The first N is the Name, whatever its language.
        if !self.has_n
            && let Some(language) = params.language.take()
        {
            entry.entry.params.push(VCardParameter::language(language));
        }

        let components = Components::convert(
            Structured::Name,
            &mut entry.entry,
            std::mem::take(&mut params.jscomps),
        );
        let name = JSContactProperty::Name::<I>.to_cow();
        let components_name = JSContactProperty::Components::<I>.to_cow();

        if let Some(lang) = params.language.take() {
            let path = format!("{name}/{components_name}");
            if self.localizations.contains(&lang, &path) {
                entry.reject();
                return;
            }
            // The localization patches this object.
            let patches = self.with_object(JSContactProperty::Name, |name| {
                components.into_patches(Some(name)).collect::<Vec<_>>()
            });

            entry.set_converted_to(&[
                JSContactProperty::Localizations::<I>.to_cow().as_ref(),
                lang.as_str(),
                path.as_str(),
            ]);

            let locale = self.localizations.language(lang);
            for (prop, value) in patches {
                locale.push(format!("{name}/{}", prop.to_cow()), value);
            }
            for (prop, value) in params.into_properties(&entry.entry.name) {
                locale.push(format!("{name}/{}", prop.to_cow()), value);
            }
        } else {
            self.has_n = true;
            self.with_object(JSContactProperty::Name, |object| {
                object.extend(params.into_properties(&entry.entry.name));
                components.set_on(object);
            });
            entry.set_converted_to(&[name.as_ref(), components_name.as_ref()]);
        }
    }

    /// GRAMGENDER: the "grammaticalGender" to speak to the contact with.
    /// The first one converts.
    pub(super) fn convert_gram_gender(&mut self, entry: &mut EntryState) {
        if !self.has_gram_gender
            && let Some(gram_gender) = entry.take_gram_gender()
        {
            self.extract_params(entry, &[]);
            self.with_object(JSContactProperty::SpeakToAs, |object| {
                object.insert(JSContactProperty::GrammaticalGender, gram_gender);
            });
            self.has_gram_gender = true;
            entry.set_converted_to(&[
                JSContactProperty::SpeakToAs::<I>.to_cow().as_ref(),
                JSContactProperty::GrammaticalGender::<I>.to_cow().as_ref(),
            ]);
        }
    }
}
