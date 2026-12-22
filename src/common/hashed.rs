/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! Looking up one of many items kept in a `Vec`, by the hash of its key.
//!
//! A conversion keeps what it builds in order, in vectors: the objects of a
//! map, the entries it has seen. Looking each new key up by a search is
//! quadratic in a card with hundreds of phones or an event with hundreds of
//! participants. [`FirstByHash`] says where the first item with a key is,
//! by the hash of the key. The item it names is compared, and all the items
//! are searched if another key had the same hash, so a lookup gives what a
//! search would give.

use crate::json::{Element, Key, Map, Property, Value};
use ahash::{AHashMap, RandomState};
use std::hash::Hash;

/// The position of the first item with each key, by the hash of the key.
pub(crate) struct FirstByHash {
    hasher: RandomState,
    positions: AHashMap<u64, u32>,
}

impl Default for FirstByHash {
    fn default() -> Self {
        Self::with_capacity(0)
    }
}

impl FirstByHash {
    pub(crate) fn with_capacity(capacity: usize) -> Self {
        Self {
            // Fixed keys: the hashes are never seen outside.
            hasher: RandomState::with_seeds(1, 2, 3, 4),
            positions: AHashMap::with_capacity(capacity),
        }
    }

    /// Records that an item with `key` is at `position`, unless an earlier
    /// item has the key.
    pub(crate) fn add(&mut self, key: impl Hash, position: usize) {
        self.positions
            .entry(self.hasher.hash_one(key))
            .or_insert(position as u32);
    }

    /// The position of the first of `items` that `matches`, which are the
    /// items with `key`. Each item with the key must have been added, at its
    /// position or an earlier one: a key that was not added is in no item.
    pub(crate) fn find<T>(
        &self,
        key: impl Hash,
        items: &[T],
        matches: impl Fn(&T) -> bool,
    ) -> Option<usize> {
        let first = *self.positions.get(&self.hasher.hash_one(key))? as usize;
        if items.get(first).is_some_and(&matches) {
            Some(first)
        } else {
            items.iter().position(matches)
        }
    }
}

/// Below this many objects in a map, a key is searched for, which is faster
/// than keeping the hashes.
const INDEX_THRESHOLD: usize = 16;

/// The keys of the objects in the maps that hold many, such as `phones` or
/// `participants`: one for all the maps of an object that is being built.
///
/// The objects of a map may be added to between two calls, by other means
/// than this, but not removed or reordered.
///
/// Most objects have no map that holds many, and are moved while they are
/// built, so this is one pointer until there is one.
pub(crate) struct ObjectKeys<P: Property>(Option<Box<Indexed<P>>>);

struct Indexed<P: Property> {
    /// The maps whose keys are in `first`, and how many of them are.
    maps: Vec<(P, usize)>,
    first: FirstByHash,
}

impl<P: Property> Default for ObjectKeys<P> {
    fn default() -> Self {
        Self(None)
    }
}

impl<P: Property> ObjectKeys<P> {
    /// The position of `key` in `objects`, the map of `property`.
    fn position<E: Element<Property = P>>(
        &mut self,
        property: &P,
        objects: &Map<'_, P, E>,
        key: &str,
    ) -> Option<usize> {
        let items = objects.as_vec();
        let is_indexed = self
            .0
            .as_ref()
            .is_some_and(|indexed| indexed.maps.iter().any(|(name, _)| name == property));
        if !is_indexed && items.len() < INDEX_THRESHOLD {
            return objects.position(&Key::Borrowed(key));
        }

        let indexed = self.0.get_or_insert_with(|| {
            Box::new(Indexed {
                maps: Vec::new(),
                first: FirstByHash::default(),
            })
        });
        let seen = match indexed.maps.iter().position(|(name, _)| name == property) {
            Some(position) => indexed.maps.get_mut(position),
            None => {
                indexed.maps.push((property.clone(), 0));
                indexed.maps.last_mut()
            }
        };
        let (_, seen) = seen?;
        // The keys that were added since the last call.
        for (position, (name, _)) in items.iter().enumerate().skip(*seen) {
            name.with_str(|name| indexed.first.add((property, name), position));
        }
        *seen = items.len();

        indexed.first.find((property, key), items, |(name, _)| {
            *name == Key::Borrowed(key)
        })
    }

    /// Adds `value` at the end of `objects`, the map of `property`, and
    /// returns its key: `id`, or `k` and the new number of objects if there
    /// is none; followed by `-` and that number if the map already has an
    /// object with the key. As [`Map::insert_named`], without the search.
    pub(crate) fn insert_named<'x, E: Element<Property = P>>(
        &mut self,
        property: &P,
        objects: &mut Map<'x, P, E>,
        id: Option<String>,
        value: Value<'x, P, E>,
    ) -> String {
        let len = objects.len();
        let mut id = id.unwrap_or_else(|| format!("k{}", len + 1));
        if self.position(property, objects, &id).is_some() {
            id = format!("{}-{}", id, len + 1);
        }
        objects.insert_unchecked(Key::Owned(id.clone()), value);
        id
    }

    /// The object with the key `id` in `objects`, the map of `property`,
    /// which is first added at the end, as an empty object, if the map has
    /// none with the key. As [`Map::insert_or_get_mut`], without the search.
    pub(crate) fn get_or_insert<'a, 'x, E: Element<Property = P>>(
        &mut self,
        property: &P,
        objects: &'a mut Map<'x, P, E>,
        id: String,
    ) -> Option<&'a mut Value<'x, P, E>> {
        let position = match self.position(property, objects, &id) {
            Some(position) => position,
            None => {
                objects.insert_unchecked(Key::Owned(id), Value::new_object());
                objects.len() - 1
            }
        };
        objects
            .as_mut_vec()
            .get_mut(position)
            .map(|(_, value)| value)
    }
}

#[cfg(test)]
mod tests {
    use super::{FirstByHash, ObjectKeys};
    use crate::json::{Key, Map, Null, Value};

    type Objects = Map<'static, Null, Null>;

    #[test]
    fn finds_the_first_item_with_a_key() {
        let items = ["a", "b", "a", "c"];
        let mut first = FirstByHash::default();
        for (position, item) in items.iter().enumerate() {
            first.add(item, position);
        }
        assert_eq!(first.find("a", &items, |item| *item == "a"), Some(0));
        assert_eq!(first.find("c", &items, |item| *item == "c"), Some(3));
        assert_eq!(first.find("d", &items, |item| *item == "d"), None);
        // What the position names is compared: it is searched for if it is
        // not there.
        let moved = ["x", "a", "b", "c"];
        assert_eq!(first.find("a", &moved, |item| *item == "a"), Some(1));
    }

    /// The keys of many objects are the ones [`Map::insert_named`] gives.
    #[test]
    fn names_as_a_search_does() {
        let ids = |n: usize| match n % 4 {
            0 => None,
            1 => Some(format!("id{}", n / 8)),
            2 => Some(format!("k{}", n + 2)),
            _ => Some(format!("id{n}")),
        };
        let mut searched = Objects::default();
        let mut hashed = Objects::default();
        let mut keys = ObjectKeys::default();
        for n in 0..200 {
            let expected = searched.insert_named(ids(n), Value::Null);
            // An object that is added by other means is seen.
            if n % 50 == 49 {
                hashed.insert_unchecked(Key::Owned(expected), Value::Null);
            } else {
                let key = keys.insert_named(&Null, &mut hashed, ids(n), Value::Null);
                assert_eq!(key, expected, "{n}");
            }
        }
        assert_eq!(hashed, searched);
    }

    #[test]
    fn gets_the_object_or_adds_it() {
        let mut objects = Objects::default();
        let mut keys = ObjectKeys::default();
        for round in 0..2 {
            for n in 0..100 {
                let object = keys
                    .get_or_insert(&Null, &mut objects, format!("p{n}"))
                    .unwrap();
                if round == 0 {
                    assert_eq!(*object, Value::new_object());
                    *object = Value::Number((n as i64).into());
                } else {
                    assert_eq!(*object, Value::Number((n as i64).into()));
                }
            }
        }
        assert_eq!(objects.len(), 100);
    }
}
