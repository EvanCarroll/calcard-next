/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! ADR, and the TZ and GEO that belong to it (RFC 9555, Sections 2.6.1,
//! 2.6.2 and 2.6.3).

use super::{
    super::{entry::EntryState, state::State},
    components::Components,
};
use crate::json::{Key, Map, Value};
use crate::{
    jscontact::{JSContactId, JSContactProperty, structured::Structured},
    vcard::{VCardParameter, VCardParameterName, VCardProperty},
};

impl<I, B> State<I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// ADR: an Address, or the localization of the one its PROP-ID, or its
    /// group and ALTID, refer to.
    pub(super) fn convert_adr(&mut self, entry: &mut EntryState) {
        let mut params = self.extract_params(
            entry,
            &[
                VCardParameterName::Language,
                VCardParameterName::Phonetic,
                VCardParameterName::Script,
                VCardParameterName::Label,
                VCardParameterName::Geo,
                VCardParameterName::Tz,
                VCardParameterName::Cc,
                VCardParameterName::PropId,
                VCardParameterName::Pref,
                VCardParameterName::Type,
                VCardParameterName::Jscomps,
            ],
        );
        let prop_id = params.prop_id.take();
        let alt_id = params.alt_id.take();

        // Locate the address to patch or reset language
        let patched = if params.language.is_some() {
            let patched = prop_id
                .as_deref()
                .filter(|prop_id| self.prop_ids.contains(&entry.entry.name, prop_id))
                .or_else(|| {
                    self.prop_ids.find(
                        &entry.entry.name,
                        entry.entry.group.as_deref(),
                        alt_id.as_deref(),
                    )
                });

            if patched.is_none()
                && let Some(language) = params.language.take()
            {
                entry.entry.params.push(VCardParameter::language(language));
            }
            patched
        } else {
            None
        };

        let components = Components::convert(
            Structured::Address,
            &mut entry.entry,
            std::mem::take(&mut params.jscomps),
        );
        let addresses = JSContactProperty::Addresses::<I>.to_cow();
        let components_name = JSContactProperty::Components::<I>.to_cow();

        if let Some((lang, patched)) = params.language.take().zip(patched) {
            let address = format!("{addresses}/{patched}");
            let path = format!("{address}/{components_name}");
            if self.localizations.contains(&lang, &path) {
                entry.reject();
                return;
            }
            entry.set_converted_to(&[
                JSContactProperty::Localizations::<I>.to_cow().as_ref(),
                lang.as_str(),
                path.as_str(),
            ]);

            let base = self
                .entries
                .get(&Key::Property(JSContactProperty::Addresses))
                .and_then(|addresses| addresses.as_object())
                .and_then(|addresses| addresses.get(&Key::Borrowed(patched)))
                .and_then(|address| address.as_object());
            let locale = self.localizations.language(lang);
            for (prop, value) in params.into_properties(&entry.entry.name) {
                locale.push(format!("{address}/{}", prop.to_cow()), value);
            }
            for (prop, value) in components.into_patches(base) {
                locale.push(format!("{address}/{}", prop.to_cow()), value);
            }
        } else {
            let mut address = Map::from(Vec::with_capacity(4));
            address.extend(params.into_properties(&entry.entry.name));
            components.set_on(&mut address);

            let prop_id = self.insert_named(
                JSContactProperty::Addresses,
                None,
                prop_id,
                Value::Object(address),
            );
            entry.set_converted_to(&[
                addresses.as_ref(),
                prop_id.as_str(),
                components_name.as_ref(),
            ]);
            self.prop_ids
                .track(&entry.entry, JSContactProperty::Addresses, alt_id, prop_id);
        }
    }

    /// TZ and GEO: the "timeZone" and "coordinates" of the Address of their
    /// group and ALTID, or else of an Address of their own.
    pub(super) fn convert_tz_geo(&mut self, entry: &mut EntryState) {
        let (property, value) = match &entry.entry.name {
            VCardProperty::Tz => (JSContactProperty::TimeZone, entry.take_tz()),
            _ => (JSContactProperty::Coordinates, entry.take_text()),
        };
        let Some(value) = value else {
            return;
        };
        let name = property.to_cow();
        let key = Key::Property(property);

        // The address of the entry, if it does not have the property yet.
        let id = self.prop_ids.find(
            &VCardProperty::Adr,
            entry.entry.group.as_deref(),
            entry.entry.alt_id(),
        );
        let address = id.and_then(|id| {
            self.entries
                .get_mut(&Key::Property(JSContactProperty::Addresses))
                .and_then(|addresses| addresses.as_object_mut())
                .and_then(|addresses| addresses.get_mut(&Key::Borrowed(id)))
                .and_then(|address| address.as_object_mut())
                .filter(|address| !address.contains_key(&key))
        });
        let prop_id = match id.zip(address) {
            Some((id, address)) => {
                address.insert_unchecked(key, value);
                id.to_string()
            }
            None => self.insert_named(
                JSContactProperty::Addresses,
                None,
                None,
                Value::Object(Map::from(vec![(key, value)])),
            ),
        };
        entry.set_converted_to_named(&[
            JSContactProperty::Addresses::<I>.to_cow().as_ref(),
            prop_id.as_str(),
            name.as_ref(),
        ]);
    }
}
