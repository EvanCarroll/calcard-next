/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The driver of the conversion: each property of the Card, and then of its
//! localizations, goes to the function that converts it.

mod addresses;
mod anniversaries;
mod card;
mod communication;
mod components;
mod named;
mod names;
mod organizations;
mod resources;

use super::{JsKey, JsValue, State, localizations::Localized};
use crate::json::{Key, Value};
use crate::{
    common::{jcal::decode::entry_from_jcal, jsprop::JsProp, jstype},
    diagnostic::{Diagnostic, DiagnosticKind, Location},
    jscontact::{
        JSContact, JSContactId, JSContactProperty, JSContactType, validate::ContactSchema,
    },
    vcard::{VCard, VCardEntry, VCardParameter, VCardProperty},
};

impl<'x, I, B> JSContact<'x, I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Converts to vCard (RFC 9555).
    ///
    /// An `@type` implied by the object's position is not converted (RFC
    /// 9555, Appendix A lists it as "not applicable"), so it is not written
    /// as JSPROP. The `@type` of each object was checked when the Card was
    /// made (see [`JSContact::new`]), so this does not fail.
    pub fn into_vcard(self) -> VCard {
        self.convert()
    }

    /// Converts to vCard as [`JSContact::into_vcard`] does, and reports each
    /// property the conversion carried in a `JSPROP` instead of converting
    /// it, as [`DiagnosticKind::NotConverted`] at its JSON pointer in this
    /// data. A property of a localization is reported at its pointer in
    /// `localizations`.
    ///
    /// [`JSContact::diagnostics`] reports what the parsed data keeps but does
    /// not interpret; call it before converting, since the conversion
    /// consumes the data.
    pub fn into_vcard_with_report(self) -> (VCard, Vec<Diagnostic>) {
        let vcard = self.convert();
        // Each JSPROP's pointer is relative to the Card, which is the whole
        // vCard (RFC 9555, Section 3.3.1).
        let diagnostics = vcard
            .entries
            .iter()
            .filter_map(JsProp::jsptr)
            .map(|jsptr| {
                Diagnostic::new(
                    Location::Json(jsptr.to_string()),
                    jstype::property_name::<ContactSchema<I, B>>(JSContactType::Card, jsptr),
                    DiagnosticKind::NotConverted,
                )
            })
            .collect();
        (vcard, diagnostics)
    }

    fn convert(mut self) -> VCard {
        jstype::strip_implied::<ContactSchema<I, B>>(&mut self.0);

        // A Card is an object: no other value passes the check of its type.
        let mut properties = self.0.into_object().unwrap_or_default().into_vec();
        let mut state = State::<I, B>::default();
        let localized = state.read_metadata(&mut properties);
        state.has_localizations = !localized.is_empty();

        state.convert_properties(properties);
        for (language, properties) in localized {
            state.language = Some(language);
            state.convert_properties(properties);
        }

        if !state.has_fn {
            state.insert_vcard(
                &[JSContactProperty::Name, JSContactProperty::Full],
                VCardEntry::new(VCardProperty::Fn)
                    .with_param(VCardParameter::derived(true))
                    .with_value(String::new()),
            );
        }

        state.vcard
    }
}

impl<'x, I, B> State<'x, I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Takes what the Card says about itself out of its `properties`: its
    /// `localizations`, which are returned as the properties of each
    /// language, and its `vCard` property, of which the converted properties
    /// are kept and the unconverted ones added to the vCard.
    fn read_metadata(
        &mut self,
        properties: &mut [(JsKey<'x, I>, JsValue<'x, I, B>)],
    ) -> Vec<Localized<'x, I, B>> {
        let mut localized = Vec::new();

        for (property, value) in properties {
            match (property, value) {
                (Key::Property(JSContactProperty::Localizations), Value::Object(obj)) => {
                    self.read_localizations(std::mem::take(obj.as_mut_vec()), &mut localized);
                }
                (Key::Property(JSContactProperty::VCard), Value::Object(obj)) => {
                    for (sub_property, value) in std::mem::take(obj.as_mut_vec()) {
                        match sub_property {
                            Key::Property(JSContactProperty::ConvertedProperties) => {
                                self.read_converted(value);
                            }
                            Key::Property(JSContactProperty::Properties) => {
                                if let Some(value) = value.into_array() {
                                    self.vcard
                                        .entries
                                        .extend(value.into_iter().filter_map(entry_from_jcal));
                                }
                            }
                            _ => {
                                self.insert_jsprop(
                                    &[
                                        JSContactProperty::VCard::<I>.to_cow().as_ref(),
                                        sub_property.to_cow().as_ref(),
                                    ],
                                    value,
                                );
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        self.titles_of_organizations = self.titles_of_organizations().collect();
        localized
    }

    /// Converts the properties of the Card, or those that the PatchObject of
    /// a localization sets.
    fn convert_properties(&mut self, properties: Vec<(JsKey<'x, I>, JsValue<'x, I, B>)>) {
        for (property, value) in properties {
            match property {
                Key::Property(property) => self.convert_property(property, value),
                property => self.insert_jsprop(&[property.to_cow().as_ref()], value),
            }
        }
    }

    /// Converts a property with the function for it. One that maps
    /// identifiers to objects, or is a set, but has a value that is not an
    /// object is carried as JSPROP.
    fn convert_property(&mut self, property: JSContactProperty<I>, value: JsValue<'x, I, B>) {
        if !matches!(value, Value::Object(_) | Value::Null)
            && matches!(
                property,
                JSContactProperty::Members
                    | JSContactProperty::Keywords
                    | JSContactProperty::RelatedTo
                    | JSContactProperty::Notes
                    | JSContactProperty::PersonalInfo
                    | JSContactProperty::Name
                    | JSContactProperty::SpeakToAs
                    | JSContactProperty::Nicknames
                    | JSContactProperty::Anniversaries
                    | JSContactProperty::Addresses
                    | JSContactProperty::Organizations
                    | JSContactProperty::Titles
                    | JSContactProperty::Emails
                    | JSContactProperty::OnlineServices
                    | JSContactProperty::Phones
                    | JSContactProperty::PreferredLanguages
                    | JSContactProperty::Directories
                    | JSContactProperty::Media
                    | JSContactProperty::Calendars
                    | JSContactProperty::SchedulingAddresses
                    | JSContactProperty::CryptoKeys
                    | JSContactProperty::Links
            )
        {
            self.insert_jsprop(&[property.to_cow().as_ref()], value);
            return;
        }

        match property {
            JSContactProperty::Uid
            | JSContactProperty::Kind
            | JSContactProperty::Language
            | JSContactProperty::ProdId
            | JSContactProperty::Created
            | JSContactProperty::Updated => self.convert_card_value(property, value),
            JSContactProperty::Members => self.convert_members_set(value),
            JSContactProperty::Keywords => self.convert_keywords(value),
            JSContactProperty::RelatedTo => self.convert_related_to(value),
            JSContactProperty::Notes => self.convert_notes(value),
            JSContactProperty::PersonalInfo => self.convert_personal_info(value),
            JSContactProperty::Name => self.convert_name(value),
            JSContactProperty::SpeakToAs => self.convert_speak_to_as(value),
            JSContactProperty::Nicknames => self.convert_nicknames(value),
            JSContactProperty::Anniversaries => self.convert_anniversaries(value),
            JSContactProperty::Addresses => self.convert_addresses(value),
            JSContactProperty::Organizations => self.convert_organizations(value),
            JSContactProperty::Titles => self.convert_titles(value),
            JSContactProperty::Emails => self.convert_emails(value),
            JSContactProperty::OnlineServices => self.convert_online_services(value),
            JSContactProperty::Phones => self.convert_phones(value),
            JSContactProperty::PreferredLanguages => self.convert_preferred_languages(value),
            JSContactProperty::Directories => self.convert_directories(value),
            JSContactProperty::Media => self.convert_media(value),
            JSContactProperty::Calendars => self.convert_calendars(value),
            JSContactProperty::SchedulingAddresses
            | JSContactProperty::CryptoKeys
            | JSContactProperty::Links => self.convert_links(property, value),
            JSContactProperty::Type
            | JSContactProperty::Version
            | JSContactProperty::Localizations
            | JSContactProperty::VCard => (),
            property => {
                if !matches!(value, Value::Null) {
                    self.insert_jsprop(&[property.to_cow().as_ref()], value);
                }
            }
        }
    }
}
