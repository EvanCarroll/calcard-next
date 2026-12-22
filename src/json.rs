/*
 * SPDX-FileCopyrightText: 2021 Pascal Seitz <pascal.seitz@gmail.com>
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The JSON tree that JSCalendar and JSContact data is held in.
//!
//! [`Value`] is like `serde_json::Value`, but generic over the type of its
//! known keys ([`Property`]) and of its parsed strings ([`Element`]), such as
//! dates. Keys and strings these types do not recognize are kept as they are.
//! [`JsonPointer`] is a path in the tree, with the same typed keys.
//!
//! This module knows nothing about calendars or contacts. It started as
//! version 0.1.8 of the `jmap-tools` crate by Stalwart Labs, which is based on
//! `serde_json_borrow` by Pascal Seitz.

mod de;
mod deserializer;
mod index;
mod key;
mod num;
mod object_vec;
mod pointer;
#[cfg(feature = "rkyv")]
mod rkyv;
mod ser;
mod value;

pub use index::Index;
pub use key::Key;
pub use num::Number;
pub use object_vec::{ObjectAsVec, ObjectAsVec as Map};
pub use pointer::{JsonPointer, JsonPointerHandler, JsonPointerItem, JsonPointerIter};
pub use value::{Element, Null, Property, Value};
