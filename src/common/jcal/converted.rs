/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The `convertedProperties` of an object, as the conversion back to the
//! native format looks them up: each record under the JSON pointer of what
//! a property converted to, found again by the property that is converted
//! from it.
//!
//! A record belongs to what its pointer names, so a pointer is matched from
//! its start, part by part: `alerts/a/title` is not the `title` of the
//! event, and `phones/b/number` is not for the phone `a`. Of several
//! records for what is looked up, the one whose pointer sorts first is the
//! first. An object has few records, which are all compared; many are
//! ordered by their pointers, and the ones under a pointer are found by a
//! binary search.

use crate::json::{JsonPointerItem, Key, Property};
use std::{cmp::Ordering, ops::ControlFlow};

/// A part of the pointer that a lookup names.
#[derive(Debug)]
pub(crate) enum Part<'a, P> {
    /// The name of a property.
    Property(&'a P),
    /// The key of an object in a map, such as an id or a language.
    Text(&'a str),
}

impl<P> Clone for Part<'_, P> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<P> Copy for Part<'_, P> {}

/// Calls `f` with `parts` as a slice, which is on the stack unless there
/// are more of them than any pointer of a property has.
fn with_parts<'a, P: 'a, R>(
    mut parts: impl Iterator<Item = Part<'a, P>>,
    f: impl FnOnce(&[Part<'a, P>]) -> R,
) -> R {
    let mut inline = [Part::Text(""); 8];
    let mut len = 0;
    for part in parts.by_ref() {
        match inline.get_mut(len) {
            Some(slot) => {
                *slot = part;
                len += 1;
            }
            None => {
                let mut all = inline.to_vec();
                all.push(part);
                all.extend(parts);
                return f(&all);
            }
        }
    }
    f(inline.get(..len).unwrap_or_default())
}

/// A key of the pointer of a record, as it is ordered and searched.
pub(crate) trait PointerKey<P: Property>: Ord {
    /// How this key compares with `property`, in the order of the keys.
    fn cmp_property(&self, property: &P) -> Ordering;

    /// How this key compares with the text `text`, in the order of the
    /// keys.
    fn cmp_text(&self, text: &str) -> Ordering;

    /// Whether this key is `property`.
    fn is_property(&self, property: &P) -> bool;

    fn cmp_part(&self, part: Part<'_, P>) -> Ordering {
        match part {
            Part::Property(property) => self.cmp_property(property),
            Part::Text(text) => self.cmp_text(text),
        }
    }

    fn is_part(&self, part: Part<'_, P>) -> bool {
        match part {
            Part::Property(property) => self.is_property(property),
            Part::Text(text) => self.cmp_text(text) == Ordering::Equal,
        }
    }
}

/// Keys are ordered by their text.
impl<P: Property> PointerKey<P> for Key<'_, P> {
    fn cmp_property(&self, property: &P) -> Ordering {
        match self {
            Key::Property(key) if key == property => Ordering::Equal,
            key => key.with_str(|key| key.cmp(property.to_cow().as_ref())),
        }
    }

    fn cmp_text(&self, text: &str) -> Ordering {
        self.with_str(|key| key.cmp(text))
    }

    fn is_property(&self, property: &P) -> bool {
        matches!(self, Key::Property(key) if key == property)
    }
}

/// An item of a pointer as a key, if it is one.
pub(crate) fn pointer_key<P: Property>(item: JsonPointerItem<P>) -> Option<Key<'static, P>> {
    match item {
        JsonPointerItem::Key(key) => Some(key),
        JsonPointerItem::Number(number) => Some(Key::Owned(number.to_string())),
        JsonPointerItem::Root | JsonPointerItem::Wildcard => None,
    }
}

/// Up to this many records are all compared in a lookup, which is faster
/// than ordering them: a record whose pointer starts with another property
/// is told apart by its first key.
const SCAN_MAX: usize = 32;

/// The records of a `convertedProperties` object, each by the keys of its
/// pointer.
pub(crate) struct ConvertedIndex<K, V> {
    /// In the order they were added. A record that was taken stays, as
    /// `None`.
    records: Vec<(Vec<K>, Option<V>)>,
    /// The positions of the records in the order of their keys, and for the
    /// same keys in the order they were added, if there are more than
    /// [`SCAN_MAX`] of them.
    order: Vec<u32>,
    /// The number of records that were taken.
    taken: usize,
}

impl<K, V> Default for ConvertedIndex<K, V> {
    fn default() -> Self {
        Self {
            records: Vec::new(),
            order: Vec::new(),
            taken: 0,
        }
    }
}

impl<K: Ord, V> ConvertedIndex<K, V> {
    /// Adds records, each with the keys of its pointer. One without a
    /// record, as when its value is null, counts as taken.
    pub(crate) fn extend(&mut self, records: impl IntoIterator<Item = (Vec<K>, Option<V>)>) {
        let len = self.records.len();
        self.records.extend(records);
        self.taken += self
            .records
            .iter()
            .skip(len)
            .filter(|(_, record)| record.is_none())
            .count();

        self.order.clear();
        if self.records.len() > SCAN_MAX {
            let records = &self.records;
            self.order.extend(0..records.len() as u32);
            // Stable: records with the same keys keep their order.
            self.order
                .sort_by(|&a, &b| keys_at(records, a).cmp(keys_at(records, b)));
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// Whether every record was taken, so that there is nothing to look up.
    pub(crate) fn is_exhausted(&self) -> bool {
        self.taken >= self.records.len()
    }

    /// The keys of each record and the record, unless it was taken, in the
    /// order they were added.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&[K], Option<&V>)> {
        self.records
            .iter()
            .map(|(keys, record)| (keys.as_slice(), record.as_ref()))
    }

    /// Calls `visit` with the position of each record, taken or not, whose
    /// pointer starts with `parts`, and with its keys after `parts`, until
    /// it breaks. The records come in the order of their keys if they are
    /// ordered, and in the order they were added if not.
    fn visit_under<'s, P, R>(
        &'s self,
        parts: &[Part<'_, P>],
        mut visit: impl FnMut(usize, &'s [K]) -> ControlFlow<R>,
    ) -> Option<R>
    where
        K: PointerKey<P>,
        P: Property,
    {
        if self.order.is_empty() {
            for (position, (keys, _)) in self.records.iter().enumerate() {
                if let Some(rest) = is_under(keys, parts)
                    && let ControlFlow::Break(found) = visit(position, rest)
                {
                    return Some(found);
                }
            }
            return None;
        }

        // The records whose pointer starts with `parts` follow the first
        // one whose keys do not sort before them.
        let first = self.order.partition_point(|&position| {
            cmp_to_parts(keys_at(&self.records, position), parts) == Ordering::Less
        });
        for &position in self.order.iter().skip(first) {
            let keys = keys_at(&self.records, position);
            if cmp_to_parts(keys, parts) != Ordering::Equal {
                break;
            }
            if let Some(rest) = is_under(keys, parts)
                && let ControlFlow::Break(found) = visit(position as usize, rest)
            {
                return Some(found);
            }
        }
        None
    }

    /// Whether there is a record, taken or not, for what `parts` name or
    /// something in it.
    pub(crate) fn has_under<'a, P>(&self, parts: impl Iterator<Item = Part<'a, P>>) -> bool
    where
        K: PointerKey<P>,
        P: Property + 'a,
    {
        !self.records.is_empty()
            && with_parts(parts, |parts| {
                self.visit_under(parts, |_, _| ControlFlow::Break(()))
                    .is_some()
            })
    }

    /// Whether there is a record, taken or not, for exactly what `parts`
    /// name.
    pub(crate) fn has<'a, P>(&self, parts: impl Iterator<Item = Part<'a, P>>) -> bool
    where
        K: PointerKey<P>,
        P: Property + 'a,
    {
        !self.records.is_empty()
            && with_parts(parts, |parts| {
                self.visit_under(parts, |_, rest| {
                    if rest.is_empty() {
                        ControlFlow::Break(())
                    } else {
                        ControlFlow::Continue(())
                    }
                })
                .is_some()
            })
    }

    /// Takes the record that was not taken yet for what `parts` name or
    /// something in it, unless `skip` says of the keys after `parts` that
    /// the record is for something else. Of several, it is the one whose
    /// keys sort first, and of those with the same keys the one that was
    /// added first.
    pub(crate) fn take_under<'a, P>(
        &mut self,
        parts: impl Iterator<Item = Part<'a, P>>,
        skip: impl Fn(&[K]) -> bool,
    ) -> Option<V>
    where
        K: PointerKey<P>,
        P: Property + 'a,
    {
        if self.is_exhausted() {
            return None;
        }
        let is_ordered = !self.order.is_empty();
        // The first of the records there are to take, and its keys after
        // `parts`: the keys before them are the same in all of them.
        let mut first: Option<(usize, &[K])> = None;
        with_parts(parts, |parts| {
            self.visit_under(parts, |position, rest| {
                let is_left = self
                    .records
                    .get(position)
                    .is_some_and(|(_, record)| record.is_some());
                if is_left && !skip(rest) && first.is_none_or(|(_, keys)| rest < keys) {
                    first = Some((position, rest));
                    if is_ordered {
                        return ControlFlow::Break(());
                    }
                }
                ControlFlow::Continue(())
            })
        });

        let (position, _) = first?;
        let record = self.records.get_mut(position)?.1.take()?;
        self.taken += 1;
        Some(record)
    }
}

/// The keys of the record at `position`.
fn keys_at<K, V>(records: &[(Vec<K>, Option<V>)], position: u32) -> &[K] {
    records
        .get(position as usize)
        .map_or(&[], |(keys, _)| keys.as_slice())
}

/// How the leading keys of a pointer compare with `parts`, in the order of
/// the keys: equal if they are its leading keys.
fn cmp_to_parts<K, P>(keys: &[K], parts: &[Part<'_, P>]) -> Ordering
where
    K: PointerKey<P>,
    P: Property,
{
    let mut keys = keys.iter();
    for &part in parts {
        // A pointer that ends before the parts sorts before them.
        let Some(key) = keys.next() else {
            return Ordering::Less;
        };
        let ordering = key.cmp_part(part);
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
    Ordering::Equal
}

/// The keys after `parts`, if the leading keys of a pointer are `parts`. A
/// key that only has the text of a property is not that property.
fn is_under<'k, K, P>(keys: &'k [K], parts: &[Part<'_, P>]) -> Option<&'k [K]>
where
    K: PointerKey<P>,
    P: Property,
{
    let rest = keys.get(parts.len()..)?;
    keys.iter()
        .zip(parts)
        .all(|(key, &part)| key.is_part(part))
        .then_some(rest)
}

#[cfg(test)]
mod tests {
    use super::{ConvertedIndex, Part, SCAN_MAX};
    use crate::json::{Key, Null};

    type Index = ConvertedIndex<Key<'static, Null>, u32>;

    fn keys(pointer: &str) -> Vec<Key<'static, Null>> {
        pointer
            .split('/')
            .map(|key| Key::Owned(key.to_string()))
            .collect()
    }

    fn parts(pointer: &str) -> impl Iterator<Item = Part<'_, Null>> + Clone {
        pointer.split('/').map(Part::Text)
    }

    /// The records of `pointers`, numbered in their order, after `others`
    /// records that are for something else.
    fn index(pointers: &[&str], others: usize) -> Index {
        let mut index = Index::default();
        index.extend((0..others).map(|n| (keys(&format!("other/{n}")), Some(1000 + n as u32))));
        index.extend(
            pointers
                .iter()
                .enumerate()
                .map(|(n, pointer)| (keys(pointer), Some(n as u32))),
        );
        index
    }

    const POINTERS: [&str; 8] = [
        "phones/b/number",
        "phones/a/number",
        "phones/a/label",
        "name",
        "phones/a/number",
        "phones/ab/number",
        "name/full",
        "title",
    ];

    /// The records are the same ones, in the same order, whether they are
    /// few, and all compared, or many, and ordered.
    #[test]
    fn takes_the_first_in_the_order_of_the_keys() {
        for others in [0, SCAN_MAX + 1] {
            let mut index = index(&POINTERS, others);
            let mut take = |pointer| index.take_under(parts(pointer), |_| false);

            // `label` sorts before `number`, and the first `number` that
            // was added before the second.
            assert_eq!(take("phones/a"), Some(2), "{others}");
            assert_eq!(take("phones/a"), Some(1), "{others}");
            assert_eq!(take("phones/a"), Some(4), "{others}");
            assert_eq!(take("phones/a"), None, "{others}");
            // A pointer is matched by whole keys, from its start.
            assert_eq!(take("phones/ab"), Some(5), "{others}");
            assert_eq!(take("number"), None, "{others}");
            assert_eq!(take("full"), None, "{others}");
            assert_eq!(take("name"), Some(3), "{others}");
            assert_eq!(take("name"), Some(6), "{others}");
            assert_eq!(take("phones"), Some(0), "{others}");
            assert_eq!(take("title/x"), None, "{others}");
            assert_eq!(take("title"), Some(7), "{others}");
            assert_eq!(index.is_exhausted(), others == 0, "{others}");
        }
    }

    #[test]
    fn skips_and_finds_what_was_taken() {
        for others in [0, SCAN_MAX + 1] {
            let mut index = index(&POINTERS, others);
            let is_label = |rest: &[Key<'static, Null>]| matches!(rest, [key] if *key == "label");
            assert_eq!(
                index.take_under(parts("phones/a"), is_label),
                Some(1),
                "{others}"
            );
            assert_eq!(
                index.take_under(parts("phones/a/number"), |_| false),
                Some(4)
            );

            // A record that was taken is still one that there is.
            assert!(index.has(parts("phones/a/number")), "{others}");
            assert!(index.has_under(parts("phones/a")), "{others}");
            assert!(!index.has(parts("phones/a")), "{others}");
            assert!(index.has(parts("name")), "{others}");
            assert!(!index.has_under(parts("phones/c")), "{others}");
            assert!(!index.has_under(parts("phone")), "{others}");
        }
    }

    /// A record without a value counts as taken.
    #[test]
    fn a_null_is_nothing_to_take() {
        let mut index = Index::default();
        index.extend([(keys("name"), None)]);
        assert!(!index.is_empty());
        assert!(index.is_exhausted());
        assert!(index.has(parts("name")));
        assert_eq!(index.take_under(parts("name"), |_| false), None);
    }
}
