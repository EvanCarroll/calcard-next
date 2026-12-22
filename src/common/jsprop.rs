/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! `JSPROP`: a JSContact or JSCalendar value that has no vCard or iCalendar
//! form is carried as its JSON, with the JSON pointer to it in `JSPTR` (RFC
//! 9555, Section 3.2.1; draft-ietf-calext-jscalendar-icalendar). Writing
//! the entries, and setting their values on the object they came from.

use crate::json::{Element, JsonPointer, JsonPointerItem, Key, Map, Property, Value};

/// An entry of the native format, as a `JSPROP`.
pub(crate) trait JsProp: Sized {
    /// A `JSPROP` with the JSON text `json` for what `pointer` names.
    fn jsprop(pointer: String, json: String) -> Self;

    /// The `JSPTR` of the entry, if it is a `JSPROP` that has one.
    fn jsptr(&self) -> Option<&str>;
}

/// A `JSPROP` entry that carries `value` for what `pointer` names.
pub(crate) fn jsprop_entry<T: JsProp, P: Property, E: Element>(
    pointer: String,
    value: &Value<'_, P, E>,
) -> Option<T> {
    // Writing a `Value` to a string has no error case. Should it ever gain
    // one, there is no entry: an empty JSPROP is not valid JSON.
    serde_json::to_string(value)
        .ok()
        .map(|json| T::jsprop(pointer, json))
}

/// Runs `f` on the object in `value`. A value that is not an object is
/// replaced with an empty one first.
pub(crate) fn with_object<'x, P: Property, E: Element, R>(
    value: &mut Value<'x, P, E>,
    f: impl FnOnce(&mut Map<'x, P, E>) -> R,
) -> R {
    if let Value::Object(object) = value {
        f(object)
    } else {
        let mut object = Map::from(Vec::new());
        let result = f(&mut object);
        *value = Value::Object(object);
        result
    }
}

/// How to take back a value that was set.
enum Undo<'x, P: Property, E: Element> {
    /// By putting back the value it replaced.
    Replace(Value<'x, P, E>),
    /// By removing the member that was added for it: the one at this many
    /// items of its pointer, which is the first of the parents created for
    /// the value, or the value itself.
    Remove(usize),
}

/// Sets `value` at `pointer` in `target`, first creating each object on the
/// way that does not exist yet, and returns how to take it back, or the
/// value if it cannot be set.
///
/// A JSPROP can hold a whole object whose parent has nothing else to convert,
/// such as `onlineServices/s1` when that is the card's only online service:
/// without its parents the value would be dropped.
fn set<'x, P: Property, E: Element>(
    target: &mut Value<'x, P, E>,
    pointer: &JsonPointer<P>,
    value: Value<'x, P, E>,
) -> Result<Undo<'x, P, E>, Value<'x, P, E>> {
    let path = pointer.as_slice();
    if path.is_empty() {
        return Err(value);
    }
    // The first part of the pointer that selects nothing, if any.
    let missing = (1..=path.len()).find(|&len| {
        path.get(..len)
            .is_none_or(|parents| target.at(parents).is_none())
    });
    match missing {
        Some(len) => target
            .try_set_at(path, value, true)
            .map(|()| Undo::Remove(len)),
        // The value is where the pointer leads, so it is replaced.
        None => match target.at_mut(path) {
            Some(replaced) => Ok(Undo::Replace(std::mem::replace(replaced, value))),
            None => Err(value),
        },
    }
}

/// Takes back the value that was set at `pointer` in `target`, and returns
/// it.
fn take_back<'x, P: Property, E: Element>(
    target: &mut Value<'x, P, E>,
    pointer: &JsonPointer<P>,
    undo: Undo<'x, P, E>,
) -> Option<Value<'x, P, E>> {
    let path = pointer.as_slice();
    match undo {
        Undo::Replace(replaced) => target
            .at_mut(path)
            .map(|value| std::mem::replace(value, replaced)),
        Undo::Remove(len) => {
            let (added, parents) = path.get(..len)?.split_last()?;
            let Value::Object(parent) = target.at_mut(parents)? else {
                return None;
            };
            let mut removed = match added {
                JsonPointerItem::Key(key) => parent.remove(key),
                JsonPointerItem::Number(number) => parent.remove(&Key::Owned(number.to_string())),
                JsonPointerItem::Root | JsonPointerItem::Wildcard => None,
            }?;
            // The value is in the parents that were created for it.
            removed.at_mut(path.get(len..)?).map(std::mem::take)
        }
    }
}

/// A value that [`apply_jsprops`] did not set, if it still has it.
pub(crate) type NotSet<'x, P, E> = Option<Value<'x, P, E>>;

/// Sets each value at its pointer in `target`, and returns, for each of
/// `patches` in order, whether it was set, with the value if it was not.
///
/// A value is not set if something that is no object is in its way. Nor is
/// one with which `target` would not be valid, as `is_valid` says: the
/// values are all set, as they are in nearly every case, and if `target` is
/// not valid with all of them, they are taken back and set again one after
/// the other, each only if `target` is valid with it. More than
/// `max_retried` values are not tried one by one: none of them is set then.
pub(crate) fn apply_jsprops<'x, P: Property, E: Element>(
    target: &mut Value<'x, P, E>,
    patches: Vec<(JsonPointer<P>, Value<'x, P, E>)>,
    is_valid: impl Fn(&Value<'x, P, E>) -> bool,
    max_retried: usize,
) -> Vec<Result<(), NotSet<'x, P, E>>> {
    let mut pointers = Vec::with_capacity(patches.len());
    let mut outcomes = Vec::with_capacity(patches.len());
    for (pointer, value) in patches {
        outcomes.push(set(target, &pointer, value));
        pointers.push(pointer);
    }
    if is_valid(target) {
        return outcomes
            .into_iter()
            .map(|outcome| outcome.map(|_| ()).map_err(Some))
            .collect();
    }

    // Taken back in reverse, so that each finds what it left.
    let mut values = outcomes
        .into_iter()
        .zip(&pointers)
        .rev()
        .map(|(outcome, pointer)| match outcome {
            Ok(undo) => take_back(target, pointer, undo),
            Err(value) => Some(value),
        })
        .collect::<Vec<_>>();
    values.reverse();

    let retry = pointers.len() <= max_retried;
    values
        .into_iter()
        .zip(&pointers)
        .map(|(value, pointer)| {
            let value = match value {
                Some(value) if retry => value,
                value => return Err(value),
            };
            match set(target, pointer, value) {
                Ok(_) if is_valid(target) => Ok(()),
                Ok(undo) => Err(take_back(target, pointer, undo)),
                Err(value) => Err(Some(value)),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::apply_jsprops;
    use crate::jscontact::{JSContactProperty, JSContactValue};
    use crate::json::{JsonPointer, Value};

    type JsValue<'x> = Value<'x, JSContactProperty<String>, JSContactValue<String, String>>;

    /// Sets each of `patches` on `target` if the result has no `"bad"` in
    /// it, and returns which were set and the result.
    fn apply_all(
        target: &str,
        patches: &[(&str, &str)],
        max_retried: usize,
    ) -> (Vec<bool>, String) {
        let mut target = JsValue::parse_json(target).unwrap();
        let patches = patches
            .iter()
            .map(|(pointer, value)| {
                (
                    JsonPointer::<JSContactProperty<String>>::parse(pointer),
                    JsValue::parse_json(value).unwrap(),
                )
            })
            .collect();
        let set = apply_jsprops(
            &mut target,
            patches,
            |target| !serde_json::to_string(target).unwrap().contains("\"bad\""),
            max_retried,
        )
        .into_iter()
        .map(|outcome| outcome.is_ok())
        .collect();
        (set, serde_json::to_string(&target).unwrap())
    }

    fn apply(target: &str, pointer: &str, value: &str) -> (bool, String) {
        let (set, json) = apply_all(target, &[(pointer, value)], 64);
        (set[0], json)
    }

    #[test]
    fn creates_missing_parents() {
        let (applied, json) = apply(r#"{"uid":"x"}"#, "onlineServices/s1", r#"{"service":"a"}"#);
        assert!(applied);
        assert_eq!(
            json,
            r#"{"uid":"x","onlineServices":{"s1":{"service":"a"}}}"#
        );

        let (applied, json) = apply(r#"{"uid":"x"}"#, "a/b/c", "1");
        assert!(applied);
        assert_eq!(json, r#"{"uid":"x","a":{"b":{"c":1}}}"#);
    }

    #[test]
    fn keeps_existing_parents() {
        let (applied, json) = apply(
            r#"{"onlineServices":{"s1":{"user":"u"}}}"#,
            "onlineServices/s1/x",
            "true",
        );
        assert!(applied);
        assert_eq!(json, r#"{"onlineServices":{"s1":{"user":"u","x":true}}}"#);
    }

    #[test]
    fn does_not_replace_a_non_object_parent() {
        let (applied, json) = apply(r#"{"uid":"x"}"#, "uid/a", "1");
        assert!(!applied);
        assert_eq!(json, r#"{"uid":"x"}"#);
    }

    #[test]
    fn creates_parents_below_an_array_element() {
        let (applied, json) = apply(r#"{"a":[{}]}"#, "a/0/b/c", "1");
        assert!(applied);
        assert_eq!(json, r#"{"a":[{"b":{"c":1}}]}"#);
    }

    #[test]
    fn creates_no_parents_for_a_value_it_cannot_set() {
        // What `0` would select in the missing `b` is not known.
        for pointer in ["a/b/0/c", "a/b/0"] {
            let (applied, json) = apply(r#"{"uid":"x"}"#, pointer, "1");
            assert!(!applied, "{pointer}");
            assert_eq!(json, r#"{"uid":"x"}"#, "{pointer}");
        }
    }

    #[test]
    fn takes_back_only_what_makes_the_target_invalid() {
        let (set, json) = apply_all(
            r#"{"uid":"x","n":1}"#,
            &[
                ("a/b", "1"),
                ("n", r#""bad""#),
                ("c/d/e", r#""bad""#),
                ("a/c", "2"),
            ],
            64,
        );
        assert_eq!(set, [true, false, false, true]);
        // The value that was replaced is back, and the parents that were
        // created for a value that is not set are gone.
        assert_eq!(json, r#"{"uid":"x","n":1,"a":{"b":1,"c":2}}"#);
    }

    #[test]
    fn sets_none_of_more_values_than_it_retries() {
        let (set, json) = apply_all(
            r#"{"uid":"x"}"#,
            &[("a", "1"), ("b", r#""bad""#), ("c", "3")],
            2,
        );
        assert_eq!(set, [false, false, false]);
        assert_eq!(json, r#"{"uid":"x"}"#);
    }
}
