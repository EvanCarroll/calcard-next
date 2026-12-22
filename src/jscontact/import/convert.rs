/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The driver of the conversion: each entry of the vCard goes to the
//! function that converts its property.

mod addresses;
mod anniversaries;
mod card;
mod components;
mod named;
mod names;

use super::{JSContactConversionOptions, entry::EntryState, state::State};
use crate::{
    diagnostic::Diagnostic,
    jscontact::{JSContact, JSContactId},
    vcard::{VCard, VCardProperty},
};

impl VCard {
    pub fn into_jscontact<I, B>(self) -> JSContact<'static, I, B>
    where
        I: JSContactId,
        B: JSContactId,
    {
        self.into_jscontact_with_options(JSContactConversionOptions::default())
    }

    pub fn into_jscontact_with_options<I, B>(
        self,
        options: JSContactConversionOptions,
    ) -> JSContact<'static, I, B>
    where
        I: JSContactId,
        B: JSContactId,
    {
        self.convert(options, false).0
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
    ///
    /// [`DiagnosticKind::NotConverted`]: crate::diagnostic::DiagnosticKind::NotConverted
    pub fn into_jscontact_with_report<I, B>(
        self,
        options: JSContactConversionOptions,
    ) -> (JSContact<'static, I, B>, Vec<Diagnostic>)
    where
        I: JSContactId,
        B: JSContactId,
    {
        self.convert(options, true)
    }

    fn convert<I, B>(
        mut self,
        options: JSContactConversionOptions,
        report: bool,
    ) -> (JSContact<'static, I, B>, Vec<Diagnostic>)
    where
        I: JSContactId,
        B: JSContactId,
    {
        let mut state = State::new(&mut self, options, report);

        for (position, entry) in self.entries.into_iter().enumerate() {
            let mut entry = state.entry(entry);
            if state.convert_entry(position, &mut entry) {
                state.finish_entry(position, entry);
            }
        }

        state.into_jscontact()
    }
}

impl<I, B> State<I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Converts the entry at `position` of the ordered vCard with the
    /// function of its property. Returns whether the entry is left to be
    /// finished: `false` if nothing of it is to be recorded or reported.
    fn convert_entry(&mut self, position: usize, entry: &mut EntryState) -> bool {
        match &entry.entry.name {
            VCardProperty::Kind => self.convert_kind(entry),
            VCardProperty::Language | VCardProperty::Prodid | VCardProperty::Uid => {
                self.convert_text_property(entry)
            }
            VCardProperty::Created | VCardProperty::Rev => self.convert_timestamp_property(entry),
            VCardProperty::Member | VCardProperty::Categories => self.convert_set(entry),
            VCardProperty::Related => self.convert_related(entry),
            VCardProperty::Fn => self.convert_fn(entry),
            VCardProperty::N => self.convert_n(entry),
            VCardProperty::Gramgender => self.convert_gram_gender(entry),
            VCardProperty::Nickname => {
                self.convert_nicknames(position, entry);
                return false;
            }
            VCardProperty::Birthplace | VCardProperty::Deathplace => self.convert_place(entry),
            VCardProperty::Adr => self.convert_adr(entry),
            VCardProperty::Tz | VCardProperty::Geo => self.convert_tz_geo(entry),
            VCardProperty::Socialprofile => self.convert_social_profile(entry),
            VCardProperty::Role => self.convert_role(entry),
            VCardProperty::Org => self.convert_org(entry),
            VCardProperty::Other(name)
                if name.eq_ignore_ascii_case("X-ABLabel") && entry.entry.group.is_some() =>
            {
                self.convert_ab_label(entry)
            }
            VCardProperty::Jsprop => {
                if self.convert_jsprop(position, entry) {
                    return false;
                }
            }
            VCardProperty::Begin | VCardProperty::End => return false,
            VCardProperty::Version
            | VCardProperty::Xml
            | VCardProperty::Gender
            | VCardProperty::Clientpidmap
            | VCardProperty::Other(_) => (),
            // The properties that convert to an object with an identifier.
            VCardProperty::Source
            | VCardProperty::OrgDirectory
            | VCardProperty::Anniversary
            | VCardProperty::Bday
            | VCardProperty::Deathdate
            | VCardProperty::Pronouns
            | VCardProperty::Photo
            | VCardProperty::Logo
            | VCardProperty::Sound
            | VCardProperty::Email
            | VCardProperty::Impp
            | VCardProperty::Lang
            | VCardProperty::Tel
            | VCardProperty::ContactUri
            | VCardProperty::Title
            | VCardProperty::Hobby
            | VCardProperty::Interest
            | VCardProperty::Expertise
            | VCardProperty::Note
            | VCardProperty::Url
            | VCardProperty::Key
            | VCardProperty::Caladruri
            | VCardProperty::Fburl
            | VCardProperty::Caluri => self.convert_named(entry),
        }
        true
    }
}
