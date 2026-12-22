/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! vCard to JSContact (RFC 9555, Section 2).
//!
//! `convert` drives the conversion: it walks the entries of the vCard and
//! hands each to the function of its property, in the modules below it. They
//! all work on the `state::State` of the conversion and on the entry being
//! converted, an `entry::EntryState`.

mod convert;
mod entry;
mod jcard;
mod jsprop;
mod localizations;
mod params;
mod prop_ids;
mod state;

/// A value of the Card being built.
type JsValue<I, B> = super::JsValue<'static, I, B>;
/// A key of the Card being built.
type JsKey<I> = super::JsKey<'static, I>;
/// A member of an object of the Card being built.
type JsMember<I, B> = (JsKey<I>, JsValue<I, B>);
/// An object of the Card being built.
type JsMap<I, B> = super::JsMap<'static, I, B>;

#[derive(Debug, Clone, Copy)]
pub struct JSContactConversionOptions {
    /// Whether the Card keeps what does not convert to JSContact: the
    /// parameters and names of converted properties in
    /// `vCard/convertedProperties`, and the unconverted properties in
    /// `vCard/properties` (RFC 9555, Section 2.15).
    pub include_vcard_parameters: bool,
}

impl Default for JSContactConversionOptions {
    fn default() -> Self {
        Self {
            include_vcard_parameters: true,
        }
    }
}

impl JSContactConversionOptions {
    pub fn include_vcard_parameters(mut self, include: bool) -> Self {
        self.include_vcard_parameters = include;
        self
    }
}
