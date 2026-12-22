/*
 * SPDX-FileCopyrightText: 2021 Pascal Seitz <pascal.seitz@gmail.com>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use crate::json::{
    Value,
    key::Key,
    value::{Element, Property},
};
use ahash::AHashMap;

/// A JSON object: its members, in order.
///
/// The members are held in a `Vec`, which is fast to build, iterate and
/// serialize, and keeps the order of the members. Looking up a key compares
/// it with each key in turn, which for the small objects of JSCalendar and
/// JSContact is faster than hashing, but is linear in the size of the object.
/// To look up many keys of a large object, use an index such as a `HashMap`
/// of the keys: equal keys have the same hash.
///
/// A key is not checked to be unique by [`Map::insert_unchecked`],
/// [`Map::extend`], [`Map::as_mut_vec`] and the `From` conversions. The
/// lookups return the first member with the key.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Map<'ctx, P: Property, E: Element>(pub(crate) Vec<(Key<'ctx, P>, Value<'ctx, P, E>)>);

// Not derived: an empty object needs no default property or element.
impl<P: Property, E: Element> Default for Map<'_, P, E> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<'ctx, P: Property, E: Element> From<Vec<(Key<'ctx, P>, Value<'ctx, P, E>)>>
    for Map<'ctx, P, E>
{
    fn from(vec: Vec<(Key<'ctx, P>, Value<'ctx, P, E>)>) -> Self {
        Map(vec)
    }
}

impl<'ctx, P: Property, E: Element> FromIterator<(Key<'ctx, P>, Value<'ctx, P, E>)>
    for Map<'ctx, P, E>
{
    fn from_iter<T: IntoIterator<Item = (Key<'ctx, P>, Value<'ctx, P, E>)>>(iter: T) -> Self {
        Self(iter.into_iter().collect())
    }
}

impl<'ctx, P: Property, E: Element> Map<'ctx, P, E> {
    pub fn new() -> Self {
        Self(Vec::new())
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self(Vec::with_capacity(capacity))
    }

    /// The members, in order.
    #[inline]
    pub fn as_vec(&self) -> &Vec<(Key<'ctx, P>, Value<'ctx, P, E>)> {
        &self.0
    }

    /// The members, in order. Adding a member here does not check that its
    /// key is new.
    #[inline]
    pub fn as_mut_vec(&mut self) -> &mut Vec<(Key<'ctx, P>, Value<'ctx, P, E>)> {
        &mut self.0
    }

    /// The members, in order.
    #[inline]
    pub fn into_vec(self) -> Vec<(Key<'ctx, P>, Value<'ctx, P, E>)> {
        self.0
    }

    /// The position of the member with the key. Linear in the size of the
    /// object.
    #[inline]
    pub(crate) fn position(&self, key: &Key<'_, P>) -> Option<usize> {
        self.0.iter().position(|(k, _)| k == key)
    }

    /// The value of the member with the key. Linear in the size of the
    /// object.
    #[inline]
    pub fn get(&self, key: &Key<'_, P>) -> Option<&Value<'ctx, P, E>> {
        self.0
            .iter()
            .find_map(|(k, v)| if k == key { Some(v) } else { None })
    }

    /// The value of the first member whose key is `key` in any ASCII case.
    #[inline]
    pub fn get_ignore_case(&self, key: &str) -> Option<&Value<'ctx, P, E>> {
        self.0.iter().find_map(|(k, v)| {
            if k.with_str(|k| k.eq_ignore_ascii_case(key)) {
                Some(v)
            } else {
                None
            }
        })
    }

    /// The value of the member with the key. Linear in the size of the
    /// object.
    #[inline]
    pub fn get_mut(&mut self, key: &Key<'_, P>) -> Option<&mut Value<'ctx, P, E>> {
        self.0
            .iter_mut()
            .find_map(|(k, v)| if &*k == key { Some(v) } else { None })
    }

    /// The members, in order.
    #[inline]
    pub fn iter(&self) -> impl Iterator<Item = (&Key<'ctx, P>, &Value<'ctx, P, E>)> {
        self.0.iter().map(|(k, v)| (k, v))
    }

    /// The members, in order.
    #[inline]
    pub fn iter_mut(
        &mut self,
    ) -> impl Iterator<Item = (&mut Key<'ctx, P>, &mut Value<'ctx, P, E>)> {
        self.0.iter_mut().map(|(k, v)| (k, v))
    }

    /// The number of members.
    #[inline]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the object has no members.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The keys, in order.
    #[inline]
    pub fn keys(&self) -> impl Iterator<Item = &Key<'ctx, P>> {
        self.0.iter().map(|(k, _)| k)
    }

    /// The values, in order.
    #[inline]
    pub fn values(&self) -> impl Iterator<Item = &Value<'ctx, P, E>> {
        self.0.iter().map(|(_, v)| v)
    }

    /// Whether the object has a member with the key. Linear in the size of
    /// the object.
    #[inline]
    pub fn contains_key(&self, key: &Key<'_, P>) -> bool {
        self.0.iter().any(|(k, _)| k == key)
    }

    #[inline]
    pub fn contains_key_value(&self, key: &Key<'_, P>, value: &Value<'_, P, E>) -> bool {
        self.0.iter().any(|(k, v)| k == key && v == value)
    }

    #[inline]
    pub fn contains_any_key(&self, keys: &[Key<'_, P>]) -> bool {
        self.0.iter().any(|(k, _)| keys.contains(k))
    }

    /// Removes the member with the key and returns its value. The other
    /// members keep their order. Linear in the size of the object.
    pub fn remove(&mut self, key: &Key<'_, P>) -> Option<Value<'ctx, P, E>> {
        self.position(key).map(|position| self.0.remove(position).1)
    }

    /// Sets the value of the member with the key and returns its old value,
    /// or adds the member at the end if the object has none with the key.
    /// Linear in the size of the object.
    #[inline]
    pub fn insert(
        &mut self,
        key: impl Into<Key<'ctx, P>>,
        value: impl Into<Value<'ctx, P, E>>,
    ) -> Option<Value<'ctx, P, E>> {
        let key = key.into();
        for (k, v) in &mut self.0 {
            if k == &key {
                return Some(std::mem::replace(v, value.into()));
            }
        }
        self.0.push((key, value.into()));
        None
    }

    /// The value of the member with the key, which is first added at the end
    /// with `value` if the object has none with the key. Linear in the size
    /// of the object.
    #[inline]
    pub fn insert_or_get_mut(
        &mut self,
        key: impl Into<Key<'ctx, P>>,
        value: impl Into<Value<'ctx, P, E>>,
    ) -> &mut Value<'ctx, P, E> {
        let key = key.into();
        // By position, as a borrow of the found value cannot end early.
        let pos = self.position(&key).unwrap_or_else(|| {
            self.0.push((key, value.into()));
            self.0.len() - 1
        });
        &mut self.0[pos].1
    }

    /// Adds a member at the end, without checking that the object has none
    /// with the key.
    #[inline]
    pub fn insert_unchecked(
        &mut self,
        key: impl Into<Key<'ctx, P>>,
        value: impl Into<Value<'ctx, P, E>>,
    ) {
        self.0.push((key.into(), value.into()));
    }

    /// Adds a member at the end and returns its key: `key`, or `k` and the
    /// new number of members if there is none; followed by `-` and that
    /// number if the object already has a member with the key.
    pub fn insert_named(&mut self, key: Option<String>, value: Value<'ctx, P, E>) -> String {
        let len = self.0.len();
        let mut key = key.unwrap_or_else(|| format!("k{}", len + 1));

        if self.contains_key(&Key::Borrowed(key.as_str())) {
            key = format!("{}-{}", key, len + 1);
        }

        self.0.push((Key::Owned(key.clone()), value));
        key
    }

    /// Adds members at the end, without checking that the object has none
    /// with their keys.
    #[inline]
    pub fn extend<I>(&mut self, iter: I)
    where
        I: IntoIterator<Item = (Key<'ctx, P>, Value<'ctx, P, E>)>,
    {
        self.0.extend(iter);
    }

    /// Looks up many keys of this object.
    pub(crate) fn lookup(&self) -> Lookup<'_, 'ctx, P, E> {
        Lookup {
            members: &self.0,
            next: 0,
            index: None,
        }
    }
}

/// Looks up many keys of a [`Map`] in less than linear time each.
///
/// Two objects that are compared usually have their members in the same
/// order, so a key is first looked for after the one found last. A large
/// object is then indexed by its keys, and a small one is searched.
pub(crate) struct Lookup<'a, 'ctx, P: Property, E: Element> {
    members: &'a [(Key<'ctx, P>, Value<'ctx, P, E>)],
    next: usize,
    index: Option<AHashMap<&'a Key<'ctx, P>, usize>>,
}

impl<'a, 'ctx, P: Property, E: Element> Lookup<'a, 'ctx, P, E> {
    /// Objects with more members than this are indexed. Below it, searching
    /// is faster than hashing each key.
    const INDEXED: usize = 32;

    /// The value of the member with the key.
    pub(crate) fn get(&mut self, key: &Key<'ctx, P>) -> Option<&'a Value<'ctx, P, E>> {
        let position = match self.members.get(self.next) {
            Some((next, _)) if next == key => self.next,
            _ if self.members.len() <= Self::INDEXED => {
                self.members.iter().position(|(k, _)| k == key)?
            }
            _ => {
                let members = self.members;
                let index = self.index.get_or_insert_with(|| {
                    let mut index = AHashMap::with_capacity(members.len());
                    for (position, (key, _)) in members.iter().enumerate() {
                        // The first member with a key is the one looked up.
                        index.entry(key).or_insert(position);
                    }
                    index
                });
                *index.get(key)?
            }
        };
        self.next = position + 1;
        self.members.get(position).map(|(_, value)| value)
    }
}

impl<'ctx, P: Property, E: Element<Property = P>> Map<'ctx, P, E> {
    /// The keys of the members whose value is `true`.
    pub fn into_expanded_boolean_set(self) -> impl Iterator<Item = Key<'ctx, P>> {
        self.into_vec()
            .into_iter()
            .filter_map(|(key, value)| value.as_bool().filter(|&b| b).map(|_| key))
    }
}

impl<'ctx, P: Property, E: Element> From<Map<'ctx, P, E>>
    for serde_json::Map<String, serde_json::Value>
{
    fn from(val: Map<'ctx, P, E>) -> Self {
        val.into_vec()
            .into_iter()
            .map(|(key, val)| (key.into_string(), val.into()))
            .collect()
    }
}

impl<'ctx, P: Property, E: Element> From<&Map<'ctx, P, E>>
    for serde_json::Map<String, serde_json::Value>
{
    fn from(val: &Map<'ctx, P, E>) -> Self {
        val.iter()
            .map(|(key, val)| (key.to_cow().into_owned(), val.into()))
            .collect()
    }
}
