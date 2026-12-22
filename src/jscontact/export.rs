/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use crate::json::{Key, Value};
use crate::{
    jscontact::{JSContactId, JSContactProperty, JSContactValue},
    vcard::VCard,
};

pub mod convert;
pub mod entry;
pub mod params;
pub mod props;

#[derive(Default)]
#[allow(clippy::type_complexity)]
struct State<'x, I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    pub(super) vcard: VCard,
    pub(super) converted_props: Vec<(
        Vec<Key<'static, JSContactProperty<I>>>,
        Value<'x, JSContactProperty<I>, JSContactValue<I, B>>,
    )>,
    pub(super) converted_props_count: usize,
    pub(super) language: Option<String>,
}
