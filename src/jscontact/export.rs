/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! JSContact to vCard (RFC 9555, Section 3).
//!
//! `convert` drives the conversion: it converts the properties of the Card
//! and then those of each of its localizations, handing each to the function
//! of its property, in the modules below it. They all work on the `State`
//! of the conversion.

use crate::{
    jscontact::JSContactId,
    vcard::{VCard, VCardProperty},
};
use std::collections::{HashMap, HashSet};

mod convert;
mod converted;
mod jsprop;
mod localizations;
mod values;

use super::{JsKey, JsValue};

struct State<'x, I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    vcard: VCard,
    /// The `vCard/convertedProperties` of the Card: what the vCard
    /// properties it was converted from had that JSContact has not.
    converted: converted::ConvertedProperties<'x, I, B>,
    /// The language of the localization being converted, or `None` for the
    /// Card itself.
    language: Option<String>,
    /// Whether the Card has localizations, which are converted after it and
    /// refer to what it converted to.
    has_localizations: bool,
    /// Whether the Card has a full name, given or derived.
    has_fn: bool,
    /// The position in N of each component of the Name, for the components
    /// of its localizations, which have no kind.
    name_positions: Vec<Option<usize>>,
    /// The same of each Address, by its key.
    address_positions: HashMap<String, Vec<Option<usize>>>,
    /// The properties of the date and the place of each Anniversary that has
    /// a place, by its key.
    places: HashMap<String, (VCardProperty, Option<VCardProperty>)>,
    /// The keys of the Titles that a group relates to an Organization: the
    /// group conveys their "organizationId".
    titles_of_organizations: HashSet<String>,
}

impl<I, B> Default for State<'_, I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    fn default() -> Self {
        Self {
            vcard: VCard::default(),
            converted: Default::default(),
            language: None,
            has_localizations: false,
            has_fn: false,
            name_positions: Vec::new(),
            address_positions: HashMap::new(),
            places: HashMap::new(),
            titles_of_organizations: HashSet::new(),
        }
    }
}
