/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! Following a JSON pointer through a [`Value`].
//!
//! One part of a pointer selects a member of an object or an element of an
//! array:
//!
//! - In an object, a key selects the member with that key, and a number the
//!   member whose key is the number in decimal.
//! - In an array, a number selects the element at that index, and so does a
//!   key whose text is an index (see [`JsonPointerItem::as_index`]).
//! - The root and wildcard parts select nothing.

use super::JsonPointerItem;
use crate::json::{Element, Key, Map, Property, Value};

/// The decimal digits of `number`, written to `buffer`.
pub(crate) fn decimal(number: u64, buffer: &mut [u8; 20]) -> &str {
    let mut number = number;
    let mut start = buffer.len();
    for digit in buffer.iter_mut().rev() {
        *digit = b'0' + (number % 10) as u8;
        number /= 10;
        start -= 1;
        if number == 0 {
            break;
        }
    }
    std::str::from_utf8(buffer.get(start..).unwrap_or_default()).unwrap_or_default()
}

impl<'x, P: Property, E: Element> Map<'x, P, E> {
    /// The position of the member that `item` selects.
    pub(crate) fn position_at(&self, item: &JsonPointerItem<P>) -> Option<usize> {
        match item {
            JsonPointerItem::Key(key) => self.position(key),
            JsonPointerItem::Number(number) => {
                self.position(&Key::Borrowed(decimal(*number, &mut [0; 20])))
            }
            JsonPointerItem::Root | JsonPointerItem::Wildcard => None,
        }
    }

    /// The value at `path`, which starts at a member of this object. `None`
    /// if `path` is empty or a part of it selects nothing.
    pub fn at(&self, path: &[JsonPointerItem<P>]) -> Option<&Value<'x, P, E>> {
        let (first, rest) = path.split_first()?;
        self.0.get(self.position_at(first)?)?.1.at(rest)
    }

    /// The value at `path`, as [`Map::at`].
    pub fn at_mut(&mut self, path: &[JsonPointerItem<P>]) -> Option<&mut Value<'x, P, E>> {
        let (first, rest) = path.split_first()?;
        let position = self.position_at(first)?;
        self.0.get_mut(position)?.1.at_mut(rest)
    }

    /// Sets the member that `item` selects to `value`, adding it if `item`
    /// is a key that the object does not have. Returns the value if it was
    /// not set: a number only replaces the member it selects.
    fn set_member(
        &mut self,
        item: &JsonPointerItem<P>,
        value: Value<'x, P, E>,
    ) -> Result<(), Value<'x, P, E>> {
        match (self.position_at(item), item) {
            (Some(position), _) => match self.0.get_mut(position) {
                Some(member) => {
                    member.1 = value;
                    Ok(())
                }
                None => Err(value),
            },
            (None, JsonPointerItem::Key(key)) => {
                self.0.push((key.clone(), value));
                Ok(())
            }
            (None, _) => Err(value),
        }
    }
}

impl<'x, P: Property, E: Element> Value<'x, P, E> {
    /// The member or element that `item` selects.
    pub fn child(&self, item: &JsonPointerItem<P>) -> Option<&Self> {
        match self {
            Value::Object(map) => map.0.get(map.position_at(item)?).map(|(_, value)| value),
            Value::Array(values) => values.get(item.as_index()?),
            _ => None,
        }
    }

    /// The member or element that `item` selects.
    pub fn child_mut(&mut self, item: &JsonPointerItem<P>) -> Option<&mut Self> {
        match self {
            Value::Object(map) => {
                let position = map.position_at(item)?;
                map.0.get_mut(position).map(|(_, value)| value)
            }
            Value::Array(values) => values.get_mut(item.as_index()?),
            _ => None,
        }
    }

    /// The value at `path`: this value if `path` is empty, and `None` if a
    /// part of `path` selects nothing.
    pub fn at(&self, path: &[JsonPointerItem<P>]) -> Option<&Self> {
        path.iter().try_fold(self, Self::child)
    }

    /// The value at `path`, as [`Value::at`].
    pub fn at_mut(&mut self, path: &[JsonPointerItem<P>]) -> Option<&mut Self> {
        path.iter().try_fold(self, Self::child_mut)
    }

    /// Sets the value at `path` to `value`, and returns whether it was set.
    ///
    /// The last part of `path` replaces the member or element it selects. A
    /// key that its object does not have is added; an array does not grow.
    ///
    /// The parents of the value must exist, unless `create_parents` is set:
    /// then, from the first key that selects nothing in its object, the
    /// missing objects are created, provided that the rest of `path` is keys
    /// only. Nothing is changed when the value is not set.
    pub fn set_at(
        &mut self,
        path: &[JsonPointerItem<P>],
        value: Self,
        create_parents: bool,
    ) -> bool {
        self.try_set_at(path, value, create_parents).is_ok()
    }

    /// Sets the value at `path` to `value` as [`Value::set_at`] does, and
    /// returns the value if it was not set.
    pub fn try_set_at(
        &mut self,
        path: &[JsonPointerItem<P>],
        value: Self,
        create_parents: bool,
    ) -> Result<(), Self> {
        let Some((last, parents)) = path.split_last() else {
            return Err(value);
        };
        let mut current = self;
        for (depth, item) in parents.iter().enumerate() {
            let next = match current {
                Value::Object(map) => {
                    let position = match (map.position_at(item), item) {
                        (Some(position), _) => position,
                        (None, JsonPointerItem::Key(key))
                            if create_parents
                                && path.get(depth..).is_some_and(|rest| {
                                    rest.iter()
                                        .all(|item| matches!(item, JsonPointerItem::Key(_)))
                                }) =>
                        {
                            map.0.push((key.clone(), Value::Object(Map::new())));
                            map.0.len() - 1
                        }
                        (None, _) => return Err(value),
                    };
                    map.0.get_mut(position).map(|(_, value)| value)
                }
                Value::Array(values) => item.as_index().and_then(|index| values.get_mut(index)),
                _ => None,
            };
            let Some(next) = next else {
                return Err(value);
            };
            current = next;
        }

        match current {
            Value::Object(map) => map.set_member(last, value),
            Value::Array(values) => match last.as_index().and_then(|index| values.get_mut(index)) {
                Some(element) => {
                    *element = value;
                    Ok(())
                }
                None => Err(value),
            },
            _ => Err(value),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::decimal;
    use crate::json::{JsonPointer, Null, Value};

    type Json = Value<'static, Null, Null>;

    const TEST: &str = r#"{
        "map": {
            "key1": {"text": "value1", "number": 1, "boolean": true},
            "key2": {"text": "value2", "number": 2, "boolean": false}
        },
        "array": [
            {"text": "item1", "number": 10, "boolean": true},
            {"text": "item2", "number": 20, "boolean": false}
        ],
        "value": {"text": "single", "number": 100, "boolean": true},
        "ids": {"7": "seven"}
    }"#;

    fn json(text: &str) -> Json {
        serde_json::from_str::<Value<'_, Null, Null>>(text)
            .unwrap()
            .into_owned()
    }

    fn path(pointer: &str) -> JsonPointer<Null> {
        JsonPointer::parse(pointer)
    }

    #[test]
    fn decimal_digits() {
        for number in [0, 7, 10, 12345, u64::MAX] {
            assert_eq!(decimal(number, &mut [0; 20]), number.to_string());
        }
    }

    #[test]
    fn at_follows_keys_and_indexes() {
        let value = json(TEST);
        for (pointer, expected) in [
            ("value/text", r#""single""#),
            ("value/number", "100"),
            ("value", r#"{"text":"single","number":100,"boolean":true}"#),
            ("map/key2/boolean", "false"),
            ("array/0/text", r#""item1""#),
            ("array/1/number", "20"),
            ("ids/7", r#""seven""#),
        ] {
            let found = value.at(path(pointer).as_slice()).expect(pointer);
            assert_eq!(serde_json::to_string(found).unwrap(), expected, "{pointer}");
            let object = value.as_object().unwrap();
            assert_eq!(
                object.at(path(pointer).as_slice()),
                Some(found),
                "{pointer}"
            );
        }
        for pointer in [
            "missing",
            "value/text/x",
            "array/2",
            "array/01",
            "array/key",
            "map/*/text",
            "ids/8",
        ] {
            assert_eq!(value.at(path(pointer).as_slice()), None, "{pointer}");
        }
        assert_eq!(value.at(&[]), Some(&value));
        assert_eq!(value.as_object().unwrap().at(&[]), None);
    }

    #[test]
    fn at_mut_gives_the_same_value() {
        let mut value = json(TEST);
        *value.at_mut(path("array/1/text").as_slice()).unwrap() = "changed".into();
        assert_eq!(
            value.at(path("array/1/text").as_slice()),
            Some(&Value::Str("changed".into()))
        );
        assert!(value.at_mut(path("array/2/text").as_slice()).is_none());
        let object = value.as_object_mut().unwrap();
        assert!(object.at_mut(path("map/key1").as_slice()).is_some());
        assert!(object.at_mut(path("map/key3").as_slice()).is_none());
    }

    #[test]
    fn set_at_replaces_and_adds() {
        for (pointer, patch, expected) in [
            (
                "value/text",
                r#""hello""#,
                r#""value":{"text":"hello","number":100,"boolean":true}"#,
            ),
            ("value", r#"{"text":"blah"}"#, r#""value":{"text":"blah"}"#),
            (
                "map/key1/text",
                r#""hola""#,
                r#"{"key1":{"text":"hola","number":1,"boolean":true},"key2""#,
            ),
            (
                "map/key3",
                "3",
                r#""key2":{"text":"value2","number":2,"boolean":false},"key3":3}"#,
            ),
            (
                "array/1/text",
                r#""nihao""#,
                r#"{"text":"nihao","number":20,"boolean":false}]"#,
            ),
            ("array/0", "null", r#""array":[null,{"text":"item2""#),
            ("ids/7", "7", r#""ids":{"7":7}"#),
            ("new", "true", r#""ids":{"7":"seven"},"new":true}"#),
        ] {
            for create_parents in [false, true] {
                let mut value = json(TEST);
                assert!(
                    value.set_at(path(pointer).as_slice(), json(patch), create_parents),
                    "{pointer}"
                );
                let result = serde_json::to_string(&value).unwrap();
                assert!(result.contains(expected), "{pointer}: {result}");
            }
        }
    }

    #[test]
    fn set_at_changes_nothing_when_it_fails() {
        let original = json(TEST);
        for pointer in [
            "",
            "*",
            "map/*/text",
            // An array does not grow, and is not indexed by a key.
            "array/2",
            "array/key",
            "array/2/text",
            // A number does not add a member.
            "ids/8",
            // A parent that is not an object or an array.
            "value/text/x",
            // A missing parent, and one that cannot be created: what a
            // number would select in it is not known.
            "map/key3/text",
            "new/0/text",
            "new/key/0",
        ] {
            for create_parents in [false, true] {
                if create_parents && pointer == "map/key3/text" {
                    continue;
                }
                let mut value = original.clone();
                assert!(
                    !value.set_at(path(pointer).as_slice(), Value::Bool(true), create_parents),
                    "{pointer}"
                );
                assert_eq!(value, original, "{pointer}");
            }
        }
    }

    #[test]
    fn set_at_creates_missing_parents() {
        let mut value = json(TEST);
        assert!(value.set_at(path("a/b/c").as_slice(), Value::Bool(true), true));
        assert_eq!(
            serde_json::to_string(value.at(path("a").as_slice()).unwrap()).unwrap(),
            r#"{"b":{"c":true}}"#
        );
        // Below an existing array element too.
        assert!(value.set_at(path("array/0/x/y").as_slice(), Value::Bool(true), true));
        assert_eq!(
            serde_json::to_string(value.at(path("array/0/x").as_slice()).unwrap()).unwrap(),
            r#"{"y":true}"#
        );
    }
}
