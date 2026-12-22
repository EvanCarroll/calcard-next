/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The identifiers of the JSContact objects the entries converted to, by
//! which a later entry finds the object it localizes, labels or belongs to.

use crate::{
    common::hashed::FirstByHash,
    jscontact::{JSContactId, JSContactProperty},
    vcard::{VCardEntry, VCardProperty},
};

/// An object an entry converted to.
pub(super) struct PropIdKey<I>
where
    I: JSContactId,
{
    pub(super) prop: VCardProperty,
    /// The property of the Card that holds the object.
    pub(super) prop_js: JSContactProperty<I>,
    pub(super) group: Option<String>,
    pub(super) alt_id: Option<String>,
    /// The key of the object in that property.
    pub(super) prop_id: String,
}

/// Below this many objects a lookup searches them all, which is faster than
/// keeping an index.
const INDEX_THRESHOLD: usize = 32;

pub(super) struct PropIds<I>
where
    I: JSContactId,
{
    props: Vec<PropIdKey<I>>,
    index: Option<Index>,
}

/// The first object for each lookup, by the hash of what is looked up.
struct Index {
    by_alt_id: FirstByHash,
    by_group: FirstByHash,
    by_prop_id: FirstByHash,
}

impl<I> Default for PropIds<I>
where
    I: JSContactId,
{
    fn default() -> Self {
        Self {
            props: Vec::new(),
            index: None,
        }
    }
}

impl<I> PropIds<I>
where
    I: JSContactId,
{
    /// Records the object with the key `prop_id` in `prop_js` that `entry`
    /// converted to.
    pub(super) fn track(
        &mut self,
        entry: &VCardEntry,
        prop_js: JSContactProperty<I>,
        alt_id: Option<String>,
        prop_id: String,
    ) {
        let key = PropIdKey {
            prop_id,
            prop_js,
            prop: entry.name.clone(),
            group: entry.group.clone(),
            alt_id,
        };
        if let Some(index) = &mut self.index {
            index.add(&key, self.props.len());
        }
        self.props.push(key);
        self.build_index();
    }

    /// The key of the first object converted from `prop` with this group
    /// and ALTID.
    pub(super) fn find(
        &self,
        prop: &VCardProperty,
        group: Option<&str>,
        alt_id: Option<&str>,
    ) -> Option<&str> {
        let matches = |p: &PropIdKey<I>| {
            p.prop == *prop && p.group.as_deref() == group && p.alt_id.as_deref() == alt_id
        };
        let position = match &self.index {
            Some(index) => index
                .by_alt_id
                .find((prop, group, alt_id), &self.props, matches),
            None => self.props.iter().position(matches),
        };
        self.props
            .get(position?)
            .map(|found| found.prop_id.as_str())
    }

    /// The first object converted from an entry of this group.
    pub(super) fn find_by_group(&self, group: &str) -> Option<&PropIdKey<I>> {
        let matches = |p: &PropIdKey<I>| p.group.as_deref() == Some(group);
        let position = match &self.index {
            Some(index) => index.by_group.find(group, &self.props, matches),
            None => self.props.iter().position(matches),
        };
        self.props.get(position?)
    }

    /// Whether `prop` converted to an object with the key `prop_id`.
    pub(super) fn contains(&self, prop: &VCardProperty, prop_id: &str) -> bool {
        let matches = |p: &PropIdKey<I>| p.prop == *prop && p.prop_id == prop_id;
        match &self.index {
            Some(index) => index
                .by_prop_id
                .find((prop, prop_id), &self.props, matches)
                .is_some(),
            None => self.props.iter().any(matches),
        }
    }

    /// Builds the index once there are enough objects to gain from it.
    fn build_index(&mut self) {
        if self.index.is_none() && self.props.len() >= INDEX_THRESHOLD {
            let mut index = Index {
                by_alt_id: FirstByHash::with_capacity(self.props.len() * 2),
                by_group: FirstByHash::default(),
                by_prop_id: FirstByHash::with_capacity(self.props.len() * 2),
            };
            for (position, key) in self.props.iter().enumerate() {
                index.add(key, position);
            }
            self.index = Some(index);
        }
    }
}

impl Index {
    fn add<I: JSContactId>(&mut self, key: &PropIdKey<I>, position: usize) {
        let group = key.group.as_deref();
        self.by_alt_id
            .add((&key.prop, group, key.alt_id.as_deref()), position);
        if let Some(group) = group {
            self.by_group.add(group, position);
        }
        self.by_prop_id
            .add((&key.prop, key.prop_id.as_str()), position);
    }
}
