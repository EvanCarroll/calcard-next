/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! JSCalendar PatchObject application and computation.
//!
//! A PatchObject maps JSON pointers (with an implicit leading `/`) to the value
//! to set at that position, or `null` to remove it (RFC 8984, Section 1.4.9).
//! jscalendarbis (draft-ietf-calext-jscalendarbis, Section 1.5.9 and Appendix
//! A.3.2) also allows a pointer to reference an existing member of an array,
//! although array members still cannot be inserted or removed.

use super::{
    JSCalendarDateTime, JSCalendarId, JSCalendarProperty, JSCalendarValue,
    upgrade::V1_RECURRENCE_RULES,
};
use crate::error::PatchError;
use crate::json::{JsonPointer, JsonPointerItem, Key, Map, Value, decimal};
use std::cmp::Ordering;

use super::{JSKey, JSMap, JSValue};

type JSItem<I> = JsonPointerItem<JSCalendarProperty<I>>;

/// The path a PatchObject key refers to.
enum Path<'p, 'x, I: JSCalendarId> {
    /// A property of the patched object.
    Key(&'p JSKey<'x, I>),
    /// A pointer of one or more parts, none of them the root or a wildcard.
    Pointer(&'p [JSItem<I>]),
}

impl<I: JSCalendarId> Clone for Path<'_, '_, I> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<I: JSCalendarId> Copy for Path<'_, '_, I> {}

/// One part of a [`Path`].
enum Segment<'p, I: JSCalendarId> {
    Key(&'p JSKey<'p, I>),
    Index(u64),
}

impl<I: JSCalendarId> Segment<'_, I> {
    /// Calls `f` with the text of the part: a number in an object is the
    /// key with its digits, so parts are compared by their text.
    fn with_str<R>(&self, f: impl FnOnce(&str) -> R) -> R {
        match self {
            Segment::Key(key) => key.with_str(f),
            Segment::Index(index) => f(decimal(*index, &mut [0; 20])),
        }
    }

    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Segment::Key(a), Segment::Key(b)) => a.cmp(b),
            (a, b) => a.with_str(|a| b.with_str(|b| a.cmp(b))),
        }
    }
}

impl<'p, 'x, I: JSCalendarId> Path<'p, 'x, I> {
    /// The path of a PatchObject key.
    fn new(key: &'p JSKey<'x, I>) -> Result<Self, PatchError> {
        let Key::Property(JSCalendarProperty::Pointer(pointer)) = key else {
            return Ok(Path::Key(key));
        };
        let mut items = pointer.as_slice();
        while let Some((JsonPointerItem::Root, rest)) = items.split_first() {
            items = rest;
        }
        let valid = !items.is_empty()
            && items
                .iter()
                .all(|item| matches!(item, JsonPointerItem::Key(_) | JsonPointerItem::Number(_)));
        if valid {
            Ok(Path::Pointer(items))
        } else {
            Err(PatchError::InvalidPointer(pointer.to_string()))
        }
    }

    fn len(&self) -> usize {
        match self {
            Path::Key(_) => 1,
            Path::Pointer(items) => items.len(),
        }
    }

    fn segments(&self) -> impl Iterator<Item = Segment<'p, I>> {
        let (key, items): (_, &'p [JSItem<I>]) = match *self {
            Path::Key(key) => (Some(Segment::Key(key)), &[]),
            Path::Pointer(items) => (None, items),
        };
        key.into_iter()
            .chain(items.iter().filter_map(|item| match item {
                JsonPointerItem::Key(key) => Some(Segment::Key(key)),
                JsonPointerItem::Number(index) => Some(Segment::Index(*index)),
                JsonPointerItem::Root | JsonPointerItem::Wildcard => None,
            }))
    }

    /// Orders paths part by part, a path before the ones it is a prefix of.
    fn cmp(&self, other: &Self) -> Ordering {
        let mut others = other.segments();
        for segment in self.segments() {
            match others.next() {
                Some(other) => match segment.cmp(&other) {
                    Ordering::Equal => {}
                    order => return order,
                },
                None => return Ordering::Greater,
            }
        }
        if others.next().is_some() {
            Ordering::Less
        } else {
            Ordering::Equal
        }
    }

    /// Whether one of the paths is a prefix of the other, or they are equal.
    fn overlaps(&self, other: &Self) -> bool {
        self.segments()
            .zip(other.segments())
            .all(|(a, b)| a.cmp(&b) == Ordering::Equal)
    }

    /// The path as a JSON pointer, for an error.
    fn pointer(&self) -> String {
        let mut pointer = String::new();
        for (position, segment) in self.segments().enumerate() {
            if position > 0 {
                pointer.push('/');
            }
            segment.with_str(|text| {
                for c in text.chars() {
                    match c {
                        '~' => pointer.push_str("~0"),
                        '/' => pointer.push_str("~1"),
                        c => pointer.push(c),
                    }
                }
            });
        }
        pointer
    }
}

/// Applies `patch` to `target`.
///
/// Pointers are applied in order. The patch is rejected, and `target` left
/// unchanged, if a pointer is a prefix of another, if a parent along a pointer
/// does not exist, or if it would insert or remove an array member. A member
/// that is removed leaves the others in their order.
pub fn apply_patch<'x, I: JSCalendarId, B: JSCalendarId>(
    target: &mut JSMap<'x, I, B>,
    patch: &JSMap<'x, I, B>,
) -> Result<(), PatchError> {
    apply_entries(target, patch.iter())
}

/// The shorter of the first two paths, in the order of the patch, of which
/// one is a prefix of the other (or its duplicate).
fn conflict<'a, 'p, 'x, I: JSCalendarId>(
    paths: &'a [Path<'p, 'x, I>],
) -> Option<&'a Path<'p, 'x, I>> {
    // With many paths, most patches are first found to have no conflict by
    // sorting: a path that is a prefix of another is then next to one.
    if paths.len() > 8 {
        let mut sorted = paths.to_vec();
        sorted.sort_unstable_by(Path::cmp);
        if !sorted
            .windows(2)
            .any(|pair| matches!(pair, [a, b] if a.overlaps(b)))
        {
            return None;
        }
    }
    paths.iter().enumerate().find_map(|(position, a)| {
        paths
            .iter()
            .skip(position + 1)
            .find(|b| a.overlaps(b))
            .map(|b| if a.len() <= b.len() { a } else { b })
    })
}

fn apply_entries<'p, 'x: 'p, I: JSCalendarId + 'p, B: JSCalendarId + 'p>(
    target: &mut JSMap<'x, I, B>,
    patch: impl Iterator<Item = (&'p JSKey<'x, I>, &'p JSValue<'x, I, B>)>,
) -> Result<(), PatchError> {
    let (paths, values) = checked_paths(target, patch, false)?;
    for (path, value) in paths.iter().zip(values) {
        apply_one(target, path, value.clone())?;
    }
    Ok(())
}

/// The paths of a patch, and the value to set at each.
type Paths<'p, 'x, I, B> = (Vec<Path<'p, 'x, I>>, Vec<&'p JSValue<'x, I, B>>);

/// The paths of `patch`, if the patch can be applied to `target`, or to
/// `target` without its recurrence properties if `as_occurrence` is set.
fn checked_paths<'p, 'x: 'p, I: JSCalendarId + 'p, B: JSCalendarId + 'p>(
    target: &JSMap<'x, I, B>,
    patch: impl Iterator<Item = (&'p JSKey<'x, I>, &'p JSValue<'x, I, B>)>,
    as_occurrence: bool,
) -> Result<Paths<'p, 'x, I, B>, PatchError> {
    let mut paths = Vec::with_capacity(patch.size_hint().0);
    let mut values = Vec::with_capacity(paths.capacity());
    for (key, value) in patch {
        paths.push(Path::new(key)?);
        values.push(value);
    }

    // No pointer may be a prefix of another (including a duplicate).
    if let Some(path) = conflict(&paths) {
        return Err(PatchError::Conflict(path.pointer()));
    }

    // The pointers do not overlap, so the parents of each one are the same
    // before and after the others are applied: checking every pointer against
    // the unmodified target is exact, and the patch is then applied in place
    // without failing half-way. A property of the target itself needs no
    // check.
    for (path, value) in paths.iter().zip(&values) {
        // An occurrence has no recurrence properties to point into.
        if as_occurrence
            && let Path::Pointer([JsonPointerItem::Key(first), _, ..]) = path
            && is_recurrence_property(first)
        {
            return Err(PatchError::MissingParent(path.pointer()));
        }
        check_one(target, path, value)?;
    }
    Ok((paths, values))
}

/// Whether `key` is a recurrence property of the main object, which an
/// occurrence does not carry.
pub(crate) fn is_recurrence_property<I: JSCalendarId>(key: &JSKey<'_, I>) -> bool {
    match key {
        Key::Property(property) => matches!(
            property,
            JSCalendarProperty::RecurrenceRule | JSCalendarProperty::RecurrenceOverrides
        ),
        key => V1_RECURRENCE_RULES.contains(&key.to_cow().as_ref()),
    }
}

/// Whether a PatchObject key may be applied to an occurrence. Patches of the
/// properties an override cannot change (jscalendarbis, Section 3.3.4), and
/// the internal `excluded` flag, are ignored.
fn is_allowed_in_override<I: JSCalendarId>(key: &JSKey<'_, I>) -> bool {
    match key {
        Key::Property(JSCalendarProperty::Pointer(pointer)) => {
            !JSCalendarProperty::is_forbidden_override_pointer(pointer)
        }
        Key::Property(JSCalendarProperty::Excluded) => false,
        Key::Property(property) => !property.is_forbidden_override_patch(),
        _ => true,
    }
}

/// An occurrence of `entry` (RFC 8984, Section 4.3.5): the entry without its
/// recurrence properties, with its start (or due) shifted to `recurrence_id`
/// and `patch` applied.
///
/// If the patch cannot be applied, the occurrence without the patch is
/// returned together with the error; the caller decides how to keep or report
/// the patch.
pub(crate) fn occurrence<'x, I: JSCalendarId, B: JSCalendarId>(
    entry: &JSMap<'x, I, B>,
    recurrence_id: Option<JSCalendarDateTime>,
    patch: Option<&JSMap<'x, I, B>>,
) -> (JSMap<'x, I, B>, Option<PatchError>) {
    occurrence_with(entry, None, recurrence_id, patch)
}

/// [`occurrence`], of `entry` with the property `added` after its own.
pub(crate) fn occurrence_with<'x, I: JSCalendarId, B: JSCalendarId>(
    entry: &JSMap<'x, I, B>,
    added: Option<(JSKey<'x, I>, JSValue<'x, I, B>)>,
    recurrence_id: Option<JSCalendarDateTime>,
    patch: Option<&JSMap<'x, I, B>>,
) -> (JSMap<'x, I, B>, Option<PatchError>) {
    let mut object = Map::from(
        entry
            .iter()
            .filter(|(key, _)| !is_recurrence_property(key))
            .map(|(key, value)| (key.clone(), value.clone()))
            .chain(added)
            .collect::<Vec<_>>(),
    );
    if let Some(recurrence_id) = recurrence_id {
        shift_to_recurrence_id(&mut object, recurrence_id);
    }
    let error = patch.and_then(|patch| {
        apply_entries(
            &mut object,
            patch.iter().filter(|(key, _)| is_allowed_in_override(key)),
        )
        .err()
    });
    (object, error)
}

/// Why `patch` cannot be applied to an occurrence of `entry`, if it cannot:
/// the error [`occurrence`] returns, without building the occurrence.
pub(crate) fn occurrence_patch_error<'x, I: JSCalendarId, B: JSCalendarId>(
    entry: &JSMap<'x, I, B>,
    patch: &JSMap<'x, I, B>,
) -> Option<PatchError> {
    // Shifting the start (or due) to the recurrence id sets a date-time,
    // which no pointer goes through.
    checked_paths(
        entry,
        patch.iter().filter(|(key, _)| is_allowed_in_override(key)),
        true,
    )
    .err()
}

/// Whether `value` can be set at `path` in `root`: every parent exists, and
/// an array member is replaced, not inserted or removed.
fn check_one<I: JSCalendarId, B: JSCalendarId>(
    root: &JSMap<'_, I, B>,
    path: &Path<'_, '_, I>,
    value: &JSValue<'_, I, B>,
) -> Result<(), PatchError> {
    let Path::Pointer([parents @ .., last]) = path else {
        return Ok(());
    };
    if parents.is_empty() {
        return Ok(());
    }
    match root.at(parents) {
        Some(Value::Object(_)) => Ok(()),
        Some(Value::Array(array))
            if !value.is_null() && last.as_index().is_some_and(|index| index < array.len()) =>
        {
            Ok(())
        }
        Some(Value::Array(_)) => Err(PatchError::ArrayChange(path.pointer())),
        _ => Err(PatchError::MissingParent(path.pointer())),
    }
}

/// Sets `value` at `path`. This only fails for a path [`check_one`] rejects.
fn apply_one<'x, I: JSCalendarId, B: JSCalendarId>(
    root: &mut JSMap<'x, I, B>,
    path: &Path<'_, 'x, I>,
    value: JSValue<'x, I, B>,
) -> Result<(), PatchError> {
    let (parents, last) = match path {
        Path::Key(key) => {
            let position = root.position(key);
            set_member(root, position, || (*key).clone(), value);
            return Ok(());
        }
        Path::Pointer([parents @ .., last]) => (parents, last),
        Path::Pointer([]) => return Err(PatchError::InvalidPointer(String::new())),
    };
    let parent = if parents.is_empty() {
        root
    } else {
        match root.at_mut(parents) {
            Some(Value::Object(map)) => map,
            Some(Value::Array(array)) => {
                return match last.as_index().and_then(|index| array.get_mut(index)) {
                    Some(existing) => {
                        *existing = value;
                        Ok(())
                    }
                    None => Err(PatchError::ArrayChange(path.pointer())),
                };
            }
            _ => return Err(PatchError::MissingParent(path.pointer())),
        }
    };
    let position = parent.position_at(last);
    set_member(
        parent,
        position,
        || match last {
            JsonPointerItem::Key(key) => key.clone(),
            JsonPointerItem::Number(index) => Key::Owned(index.to_string()),
            JsonPointerItem::Root | JsonPointerItem::Wildcard => Key::Borrowed(""),
        },
        value,
    );
    Ok(())
}

/// Sets the member at `position` of `map` to `value`, or removes it if
/// `value` is null. A member that `map` does not have is added with `key`.
fn set_member<'x, I: JSCalendarId, B: JSCalendarId>(
    map: &mut JSMap<'x, I, B>,
    position: Option<usize>,
    key: impl FnOnce() -> JSKey<'x, I>,
    value: JSValue<'x, I, B>,
) {
    let members = map.as_mut_vec();
    match (position, value) {
        (Some(position), Value::Null) => {
            members.remove(position);
        }
        (Some(position), value) => {
            if let Some(member) = members.get_mut(position) {
                member.1 = value;
            }
        }
        (None, Value::Null) => {}
        (None, value) => members.push((key(), value)),
    }
}

/// Computes the PatchObject that transforms `base` into `target`.
///
/// Properties added or changed in `target` are set, properties missing from
/// `target` are set to `null`, and equal properties are left out. Objects are
/// compared member by member, producing pointers such as
/// `participants/abc/participationStatus`, unless replacing the whole object
/// takes fewer entries (a tie keeps the pointers). Arrays and other values are compared as a whole.
/// Object member order is not significant.
pub fn diff<'x, I: JSCalendarId, B: JSCalendarId>(
    base: &JSMap<'x, I, B>,
    target: &JSMap<'x, I, B>,
) -> JSMap<'x, I, B> {
    let mut patch = Map::from(Vec::new());
    diff_into(base, target, &mut Vec::new(), &mut patch);
    patch
}

fn diff_into<'x, I: JSCalendarId, B: JSCalendarId>(
    base: &JSMap<'x, I, B>,
    target: &JSMap<'x, I, B>,
    prefix: &mut Vec<JsonPointerItem<JSCalendarProperty<I>>>,
    patch: &mut JSMap<'x, I, B>,
) {
    let mut in_target = target.lookup();
    for (key, _) in base.iter() {
        if in_target.get(key).is_none() {
            patch.insert_unchecked(patch_key(prefix, key), Value::Null);
        }
    }

    let mut in_base = base.lookup();
    for (key, target_value) in target.iter() {
        match (in_base.get(key), target_value) {
            (Some(base_value), _) if value_eq(base_value, target_value) => {}
            (Some(Value::Object(base_obj)), Value::Object(target_obj))
                if is_pointer_safe(base_obj) && is_pointer_safe(target_obj) =>
            {
                prefix.push(JsonPointerItem::Key(key.to_static()));
                let mut sub = Map::from(Vec::new());
                diff_into(base_obj, target_obj, prefix, &mut sub);
                prefix.pop();
                if sub.len() <= target_obj.len().max(1) {
                    patch.as_mut_vec().extend(sub.into_vec());
                } else {
                    patch.insert_unchecked(patch_key(prefix, key), target_value.clone());
                }
            }
            _ => {
                patch.insert_unchecked(patch_key(prefix, key), target_value.clone());
            }
        }
    }
}

fn patch_key<'x, I: JSCalendarId>(
    prefix: &[JsonPointerItem<JSCalendarProperty<I>>],
    key: &JSKey<'x, I>,
) -> JSKey<'x, I> {
    if prefix.is_empty() {
        key.clone()
    } else {
        let mut items = prefix.to_vec();
        items.push(JsonPointerItem::Key(key.to_static()));
        Key::Property(JSCalendarProperty::Pointer(JsonPointer::new(items)))
    }
}

/// Whether every key of `map` can be a pointer segment that parses back to
/// the same key, so that member-by-member patches round-trip.
fn is_pointer_safe<I: JSCalendarId, B: JSCalendarId>(map: &JSMap<'_, I, B>) -> bool {
    map.iter().all(|(key, _)| {
        !matches!(key, Key::Property(JSCalendarProperty::Pointer(_))) && {
            let key = key.to_cow();
            !key.is_empty() && !key.contains(['/', '~', '*'])
        }
    })
}

/// Structural equality that ignores the order of object members.
pub(crate) fn value_eq<I: JSCalendarId, B: JSCalendarId>(
    a: &JSValue<'_, I, B>,
    b: &JSValue<'_, I, B>,
) -> bool {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            let mut in_b = b.lookup();
            a.len() == b.len()
                && a.iter()
                    .all(|(key, a)| in_b.get(key).is_some_and(|b| value_eq(a, b)))
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| value_eq(a, b))
        }
        (a, b) => a == b,
    }
}

/// Shifts the start of `object` to `recurrence_id`, as an occurrence inherits
/// "all properties from the main object except the start (or due) date-time,
/// which is shifted to match the recurrence id" (RFC 8984, Section 4.3.5).
/// A Task with both `start` and `due` keeps the distance between them; one
/// with only `due` has its `due` shifted.
pub(crate) fn shift_to_recurrence_id<I: JSCalendarId, B: JSCalendarId>(
    object: &mut JSMap<'_, I, B>,
    recurrence_id: JSCalendarDateTime,
) {
    let start_key = Key::Property(JSCalendarProperty::Start);
    let due_key = Key::Property(JSCalendarProperty::Due);
    let start = match object.get(&start_key) {
        Some(Value::Element(JSCalendarValue::DateTime(start))) => Some(*start),
        _ => None,
    };
    let rid = Value::Element(JSCalendarValue::DateTime(recurrence_id));

    if let Some(start) = start {
        if let Some(Value::Element(JSCalendarValue::DateTime(due))) = object.get_mut(&due_key) {
            due.timestamp += recurrence_id.timestamp - start.timestamp;
        }
        object.insert(start_key, rid);
    } else if matches!(
        object.get(&due_key),
        Some(Value::Element(JSCalendarValue::DateTime(_)))
    ) {
        object.insert(due_key, rid);
    } else {
        object.insert(start_key, rid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jscalendar::{JSCalendarProperty, JSCalendarValue};

    fn object(json: &str) -> JSMap<'static, String, String> {
        crate::json::Value::<JSCalendarProperty<String>, JSCalendarValue<String, String>>::parse_json(json)
            .expect("parses")
            .into_owned()
            .into_object()
            .expect("object")
    }

    fn json(map: JSMap<'_, String, String>) -> serde_json::Value {
        serde_json::to_value(Value::Object(map)).expect("serializes")
    }

    fn patched(base: &str, patch: &str) -> Result<serde_json::Value, PatchError> {
        let mut base = object(base);
        apply_patch(&mut base, &object(patch))?;
        Ok(json(base))
    }

    #[test]
    fn sets_replaces_and_removes_top_level_properties() {
        assert_eq!(
            patched(
                r#"{"title": "A", "description": "x"}"#,
                r#"{"title": "B", "description": null, "color": "red"}"#
            )
            .unwrap(),
            serde_json::json!({"title": "B", "color": "red"})
        );
    }

    #[test]
    fn follows_pointers_into_objects() {
        assert_eq!(
            patched(
                r#"{"locations": {"a": {"name": "Old", "description": "d"}}}"#,
                r#"{"locations/a/name": "New", "locations/a/description": null}"#
            )
            .unwrap(),
            serde_json::json!({"locations": {"a": {"name": "New"}}})
        );
    }

    #[test]
    fn numeric_object_keys_are_keys() {
        assert_eq!(
            patched(
                r#"{"alerts": {"1": {"action": "display"}}}"#,
                r#"{"alerts/1/action": "email"}"#
            )
            .unwrap(),
            serde_json::json!({"alerts": {"1": {"action": "email"}}})
        );
    }

    #[test]
    fn replaces_existing_array_members_only() {
        assert_eq!(
            patched(r#"{"keywords2": ["a", "b"]}"#, r#"{"keywords2/1": "c"}"#).unwrap(),
            serde_json::json!({"keywords2": ["a", "c"]})
        );
        assert!(matches!(
            patched(r#"{"keywords2": ["a"]}"#, r#"{"keywords2/1": "c"}"#),
            Err(PatchError::ArrayChange(_))
        ));
        assert!(matches!(
            patched(r#"{"keywords2": ["a"]}"#, r#"{"keywords2/0": null}"#),
            Err(PatchError::ArrayChange(_))
        ));
    }

    #[test]
    fn an_array_index_has_no_leading_zeros() {
        assert!(matches!(
            patched(r#"{"keywords2": ["a", "b"]}"#, r#"{"keywords2/01": "c"}"#),
            Err(PatchError::ArrayChange(_))
        ));
    }

    #[test]
    fn removing_a_member_keeps_the_order_of_the_others() {
        let mut base = object(r#"{"a": 1, "b": 2, "c": 3, "d": {"x": 1, "y": 2, "z": 3}}"#);
        apply_patch(&mut base, &object(r#"{"b": null, "d/x": null, "e": 5}"#)).unwrap();
        assert_eq!(
            serde_json::to_string(&Value::Object(base)).unwrap(),
            r#"{"a":1,"c":3,"d":{"y":2,"z":3},"e":5}"#
        );
    }

    #[test]
    fn finds_a_conflict_among_many_pointers() {
        let base = r#"{"m": {"a": {}, "1": {"x": 1}}}"#;
        let members = (0..20)
            .map(|n| format!(r#""p{n}": {n}, "m/a/k{n}": {n}"#))
            .collect::<Vec<_>>()
            .join(", ");
        assert!(patched(base, &format!("{{{members}}}")).is_ok());
        for (extra, pointer) in [
            (r#""m/a": null"#, "m/a"),
            (r#""p7": null"#, "p7"),
            (r#""m/1": 1, "m/1/x": 2"#, "m/1"),
        ] {
            match patched(base, &format!("{{{members}, {extra}}}")) {
                Err(PatchError::Conflict(conflict)) => assert_eq!(conflict, pointer),
                other => panic!("{extra}: {other:?}"),
            }
        }
    }

    #[test]
    fn rejects_missing_parents_and_prefix_conflicts() {
        assert!(matches!(
            patched(r#"{"title": "A"}"#, r#"{"locations/a/name": "x"}"#),
            Err(PatchError::MissingParent(_))
        ));
        assert!(matches!(
            patched(
                r#"{"locations": {"a": {"name": "x"}}}"#,
                r#"{"locations/a": null, "locations/a/name": "y"}"#
            ),
            Err(PatchError::Conflict(_))
        ));
    }

    #[test]
    fn a_rejected_patch_leaves_the_target_unchanged() {
        let mut base = object(r#"{"title": "A"}"#);
        let before = base.clone();
        assert!(apply_patch(&mut base, &object(r#"{"title": "B", "x/y": 1}"#)).is_err());
        assert_eq!(base, before);
    }

    #[test]
    fn a_bad_pointer_after_a_good_one_changes_nothing() {
        let mut base = object(r#"{"title": "A", "keywords2": ["a"]}"#);
        let before = base.clone();
        assert!(matches!(
            apply_patch(&mut base, &object(r#"{"title": "B", "keywords2/3": "x"}"#)),
            Err(PatchError::ArrayChange(_))
        ));
        assert_eq!(base, before);
    }

    #[test]
    fn unescapes_pointer_segments() {
        assert_eq!(
            patched(
                r#"{"links": {"a/b": {"href": "x"}}}"#,
                r#"{"links/a~1b/href": "y"}"#
            )
            .unwrap(),
            serde_json::json!({"links": {"a/b": {"href": "y"}}})
        );
    }

    #[test]
    fn diff_is_minimal_and_ignores_member_order() {
        let base = object(
            r#"{"title": "S", "duration": "PT2H", "locations": {"l": {"name": "Hall"}},
                "participants": {"p": {"name": "A", "participationStatus": "needs-action"},
                                 "q": {"name": "B"}}}"#,
        );
        let target = object(
            r#"{"participants": {"q": {"name": "B"},
                                 "p": {"participationStatus": "accepted", "name": "A"}},
                "duration": "PT2H", "title": "S2"}"#,
        );
        let patch = diff(&base, &target);
        assert_eq!(
            json(patch.clone()),
            serde_json::json!({
                "locations": null,
                "title": "S2",
                "participants/p/participationStatus": "accepted"
            })
        );

        let mut rebuilt = base.clone();
        apply_patch(&mut rebuilt, &patch).unwrap();
        assert!(value_eq(&Value::Object(rebuilt), &Value::Object(target)));
    }

    #[test]
    fn diff_of_large_objects_in_another_order() {
        let member = |n: usize| format!(r#""k{n}": {{"name": "n{n}", "x": {n}}}"#);
        let base = (0..100).map(member).collect::<Vec<_>>().join(", ");
        let target = (0..100)
            .rev()
            .filter(|n| *n != 40)
            .map(|n| {
                if n == 7 {
                    r#""k7": {"name": "new", "x": 7}"#.to_string()
                } else {
                    member(n)
                }
            })
            .chain([r#""added": 1"#.to_string()])
            .collect::<Vec<_>>()
            .join(", ");
        let base = object(&format!(r#"{{"title": "S", "locations": {{{base}}}}}"#));
        let target = object(&format!(r#"{{"locations": {{{target}}}, "title": "S"}}"#));

        let patch = diff(&base, &target);
        assert_eq!(
            json(patch.clone()),
            serde_json::json!({
                "locations/k40": null,
                "locations/k7/name": "new",
                "locations/added": 1
            })
        );
        let mut rebuilt = base.clone();
        apply_patch(&mut rebuilt, &patch).unwrap();
        assert!(value_eq(
            &Value::Object(rebuilt),
            &Value::Object(target.clone())
        ));
        assert!(!value_eq(&Value::Object(base), &Value::Object(target)));
    }

    #[test]
    fn diff_of_equal_objects_is_empty() {
        let base = object(r#"{"title": "S", "locations": {"l": {"name": "Hall"}}}"#);
        assert!(diff(&base, &base.clone()).is_empty());
    }

    #[test]
    fn diff_replaces_an_object_when_that_is_shorter() {
        let base = object(r#"{"locations": {"l": {"name": "Hall", "description": "d"}}}"#);
        let target = object(r#"{"locations": {"m": {"name": "Room"}}}"#);
        let patch = diff(&base, &target);
        assert_eq!(
            json(patch.clone()),
            serde_json::json!({"locations": {"m": {"name": "Room"}}})
        );
        let mut rebuilt = base.clone();
        apply_patch(&mut rebuilt, &patch).unwrap();
        assert!(value_eq(&Value::Object(rebuilt), &Value::Object(target)));
    }
}
