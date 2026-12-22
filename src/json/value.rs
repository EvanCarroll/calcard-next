/*
 * SPDX-FileCopyrightText: 2021 Pascal Seitz <pascal.seitz@gmail.com>
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use serde::Serialize;

use crate::json::index::Index;
use crate::json::key::Key;
use crate::json::num::{N, Number};
use crate::json::object_vec::Map;
use core::fmt;
use core::hash::Hash;
use std::borrow::Cow;
use std::fmt::{Debug, Display};
use std::io;
use std::str::FromStr;

/// A JSON value.
#[derive(Clone, Eq, PartialEq, Hash, Default)]
pub enum Value<'ctx, P: Property, E: Element> {
    #[default]
    Null,
    Bool(bool),
    Number(Number),
    Element(E),
    Str(Cow<'ctx, str>),
    Array(Vec<Value<'ctx, P, E>>),
    Object(Map<'ctx, P, E>),
}

/// The type of the keys that are known, such as the property names of a
/// format.
///
/// A [`Key`] is compared, ordered and hashed by the text of its property, so
/// that it equals a key that holds the same text as a string. The last three
/// methods let that be done without allocating; their defaults are correct
/// for any type, but slower.
pub trait Property: Debug + Clone + PartialEq + Eq + PartialOrd + Ord + Hash {
    /// The property that `value` is, as a key of the object that is the value
    /// of `key`, or of the topmost object.
    fn try_parse(key: Option<&Key<'_, Self>>, value: &str) -> Option<Self>;

    /// The text of the property.
    fn to_cow(&self) -> Cow<'static, str>;

    /// Whether [`Property::to_cow`] returns a constant for this value,
    /// without allocating. The text of another value is read with
    /// [`Property::write_text`].
    fn text_is_constant(&self) -> bool {
        false
    }

    /// Writes the text that [`Property::to_cow`] returns. Implement it for
    /// the values whose text is built from data, to write it without
    /// allocating.
    fn write_text(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        out.write_str(&self.to_cow())
    }

    /// Whether `self` and `other`, which are not equal, are known to have
    /// different text without reading it: for example two ids, when no two
    /// ids have the same text. `false` if they may have the same text.
    fn text_differs(&self, _other: &Self) -> bool {
        false
    }
}

/// The type of the strings that are parsed, such as dates and enumerated
/// values.
pub trait Element: Clone + PartialEq + Eq + Hash + Debug + Sized {
    type Property: Property;

    /// The parsed form of `value`, as the value of the member `key`.
    fn try_parse(key: &Key<'_, Self::Property>, value: &str) -> Option<Self>;

    /// The text of the value.
    fn to_cow(&self) -> Cow<'static, str>;
}

impl<'ctx, P: Property, E: Element<Property = P>> Value<'ctx, P, E> {
    pub fn new_object() -> Self {
        Value::Object(Map::from(Vec::new()))
    }

    /// Parses JSON text, borrowing its strings where they have no escapes.
    pub fn parse_json(json: &'ctx str) -> Result<Self, crate::error::JsonError> {
        serde_json::from_str(json).map_err(Into::into)
    }

    /// Returns a reference to the value corresponding to the key.
    #[inline]
    pub fn get<I: Index<'ctx, P, E>>(&'ctx self, index: I) -> &'ctx Value<'ctx, P, E> {
        index.index_into(self).unwrap_or(&Value::Null)
    }

    pub fn is_object_and_contains_key(&self, key: &Key<'_, P>) -> bool {
        match self {
            Value::Object(obj) => obj.contains_key(key),
            _ => false,
        }
    }

    pub fn is_object_and_contains_any_key(&self, keys: &[Key<'_, P>]) -> bool {
        match self {
            Value::Object(obj) => obj.contains_any_key(keys),
            _ => false,
        }
    }

    #[inline]
    pub fn as_object_and_get(&self, key: &Key<'_, P>) -> Option<&Value<'ctx, P, E>> {
        match self {
            Value::Object(obj) => obj.get(key),
            _ => None,
        }
    }

    /// Returns true if `Value` is Value::Null.
    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    /// Returns true if `Value` is Value::Array.
    pub fn is_array(&self) -> bool {
        matches!(self, Value::Array(_))
    }

    /// Returns true if `Value` is Value::Object.
    pub fn is_object(&self) -> bool {
        matches!(self, Value::Object(_))
    }

    /// Returns true if `Value` is Value::Bool.
    pub fn is_bool(&self) -> bool {
        matches!(self, Value::Bool(_))
    }

    /// Returns true if `Value` is Value::Number.
    pub fn is_number(&self) -> bool {
        matches!(self, Value::Number(_))
    }

    /// Returns true if `Value` is Value::Str.
    pub fn is_string(&self) -> bool {
        matches!(self, Value::Str(_))
    }

    /// Returns true if the Value is an integer between i64::MIN and i64::MAX.
    /// For any Value on which is_i64 returns true, as_i64 is guaranteed to return the integer
    /// value.
    pub fn is_i64(&self) -> bool {
        match self {
            Value::Number(n) => n.is_i64(),
            _ => false,
        }
    }

    /// Returns true if the Value is an integer between zero and u64::MAX.
    /// For any Value on which is_u64 returns true, as_u64 is guaranteed to return the integer
    /// value.
    pub fn is_u64(&self) -> bool {
        match self {
            Value::Number(n) => n.is_u64(),
            _ => false,
        }
    }

    /// Returns true if the Value is a f64 number.
    pub fn is_f64(&self) -> bool {
        match self {
            Value::Number(n) => n.is_f64(),
            _ => false,
        }
    }

    /// If the Value is an Array, returns the associated Array. Returns None otherwise.
    pub fn as_array(&self) -> Option<&[Value<'ctx, P, E>]> {
        match self {
            Value::Array(arr) => Some(arr),
            _ => None,
        }
    }

    pub fn as_array_mut(&mut self) -> Option<&mut Vec<Value<'ctx, P, E>>> {
        match self {
            Value::Array(arr) => Some(arr),
            _ => None,
        }
    }

    pub fn into_array(self) -> Option<Vec<Value<'ctx, P, E>>> {
        match self {
            Value::Array(arr) => Some(arr),
            _ => None,
        }
    }

    /// If the Value is an Object, returns the associated Object. Returns None otherwise.
    pub fn as_object(&self) -> Option<&Map<'ctx, P, E>> {
        match self {
            Value::Object(obj) => Some(obj),
            _ => None,
        }
    }

    pub fn as_element(&self) -> Option<&E> {
        match self {
            Value::Element(element) => Some(element),
            _ => None,
        }
    }

    pub fn as_object_mut(&mut self) -> Option<&mut Map<'ctx, P, E>> {
        match self {
            Value::Object(obj) => Some(obj),
            _ => None,
        }
    }

    pub fn into_object(self) -> Option<Map<'ctx, P, E>> {
        match self {
            Value::Object(obj) => Some(obj),
            _ => None,
        }
    }

    pub fn into_owned(self) -> Value<'static, P, E> {
        match self {
            Value::Null => Value::Null,
            Value::Bool(b) => Value::Bool(b),
            Value::Number(n) => Value::Number(n),
            Value::Element(e) => Value::Element(e),
            Value::Str(s) => Value::Str(Cow::Owned(s.into_owned())),
            Value::Array(arr) => {
                let owned_arr: Vec<Value<'static, P, E>> =
                    arr.into_iter().map(|v| v.into_owned()).collect();
                Value::Array(owned_arr)
            }
            Value::Object(obj) => Value::Object(
                obj.into_vec()
                    .into_iter()
                    .map(|(k, v)| (k.into_owned(), v.into_owned()))
                    .collect(),
            ),
        }
    }

    pub fn into_expanded_object(self) -> impl Iterator<Item = (Key<'ctx, P>, Value<'ctx, P, E>)> {
        self.into_object()
            .map(|obj| obj.into_vec())
            .unwrap_or_default()
            .into_iter()
    }

    pub fn into_expanded_boolean_set(self) -> impl Iterator<Item = Key<'ctx, P>> {
        self.into_object()
            .map(|obj| obj.into_vec())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(key, value)| value.as_bool().filter(|&b| b).map(|_| key))
    }

    pub fn into_element(self) -> Option<E> {
        match self {
            Value::Element(element) => Some(element),
            _ => None,
        }
    }

    /// If the Value is a Boolean, returns the associated bool. Returns None otherwise.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// If the Value is a String, returns the associated str. Returns None otherwise.
    pub fn as_str(&self) -> Option<Cow<'_, str>> {
        match self {
            Value::Str(text) => Some(text.as_ref().into()),
            Value::Element(element) => Some(element.to_cow()),
            _ => None,
        }
    }

    pub fn into_string(self) -> Option<Cow<'ctx, str>> {
        match self {
            Value::Str(text) => Some(text),
            Value::Element(element) => Some(element.to_cow()),
            _ => None,
        }
    }

    pub fn into_owned_string(self) -> Option<String> {
        match self {
            Value::Str(text) => Some(text.into_owned()),
            Value::Element(element) => Some(element.to_cow().into_owned()),
            _ => None,
        }
    }

    /// If the Value is an integer, represent it as i64 if possible. Returns None otherwise.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Number(n) => n.as_i64(),
            _ => None,
        }
    }

    /// If the Value is an integer, represent it as u64 if possible. Returns None otherwise.
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Value::Number(n) => n.as_u64(),
            _ => None,
        }
    }

    /// If the Value is a number, represent it as f64 if possible. Returns None otherwise.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Number(n) => n.as_f64(),
            _ => None,
        }
    }
}

impl<P: Property, E: Element> From<bool> for Value<'_, P, E> {
    fn from(val: bool) -> Self {
        Value::Bool(val)
    }
}

impl<'a, P: Property, E: Element> From<&'a str> for Value<'a, P, E> {
    fn from(val: &'a str) -> Self {
        Value::Str(Cow::Borrowed(val))
    }
}

impl<P: Property, E: Element> From<String> for Value<'_, P, E> {
    fn from(val: String) -> Self {
        Value::Str(Cow::Owned(val))
    }
}

impl<'x, P: Property, E: Element> From<Cow<'x, str>> for Value<'x, P, E> {
    fn from(val: Cow<'x, str>) -> Self {
        Value::Str(val)
    }
}

impl<'a, P: Property, E: Element, T: Into<Value<'a, P, E>>> From<Vec<T>> for Value<'a, P, E> {
    fn from(val: Vec<T>) -> Self {
        Value::Array(val.into_iter().map(Into::into).collect())
    }
}

impl<'x, P: Property, E: Element, T: Into<Value<'x, P, E>>> From<Option<T>> for Value<'x, P, E> {
    fn from(val: Option<T>) -> Self {
        match val {
            Some(v) => v.into(),
            None => Value::Null,
        }
    }
}

impl<'x, P: Property, E: Element> From<E> for Value<'x, P, E> {
    fn from(element: E) -> Self {
        Value::Element(element)
    }
}

impl<'a, P: Property, E: Element, T: Clone + Into<Value<'a, P, E>>> From<&[T]> for Value<'a, P, E> {
    fn from(val: &[T]) -> Self {
        Value::Array(val.iter().map(Clone::clone).map(Into::into).collect())
    }
}

impl<P: Property, E: Element> Debug for Value<'_, P, E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Null => formatter.write_str("Null"),
            Value::Bool(boolean) => write!(formatter, "Bool({})", boolean),
            Value::Number(number) => match number.n {
                N::PosInt(n) => write!(formatter, "Number({:?})", n),
                N::NegInt(n) => write!(formatter, "Number({:?})", n),
                N::Float(n) => write!(formatter, "Number({:?})", n),
            },
            Value::Str(string) => write!(formatter, "Str({:?})", string),
            Value::Array(vec) => {
                formatter.write_str("Array ")?;
                Debug::fmt(vec, formatter)
            }
            Value::Object(map) => {
                formatter.write_str("Object ")?;
                Debug::fmt(map, formatter)
            }
            Value::Element(element) => write!(formatter, "Element({})", element.to_cow()),
        }
    }
}

/// Writes the value as compact JSON, as its `Serialize` implementation does.
impl<P: Property, E: Element> Display for Value<'_, P, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        /// Passes the JSON that `serde_json` writes on to a formatter.
        struct Json<'a, 'b>(&'a mut fmt::Formatter<'b>);

        impl io::Write for Json<'_, '_> {
            fn write(&mut self, json: &[u8]) -> io::Result<usize> {
                // serde_json only splits its output between characters.
                let text = std::str::from_utf8(json)
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
                self.0.write_str(text).map_err(io::Error::other)?;
                Ok(json.len())
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        serde_json::to_writer(Json(f), self).map_err(|_| fmt::Error)
    }
}

impl<P: Property, E: Element> From<u64> for Value<'_, P, E> {
    fn from(val: u64) -> Self {
        Value::Number(val.into())
    }
}

impl<P: Property, E: Element> From<i64> for Value<'_, P, E> {
    fn from(val: i64) -> Self {
        Value::Number(val.into())
    }
}

impl<P: Property, E: Element> From<f64> for Value<'_, P, E> {
    fn from(val: f64) -> Self {
        Value::Number(val.into())
    }
}

impl<P: Property, E: Element> From<u32> for Value<'_, P, E> {
    fn from(val: u32) -> Self {
        Value::Number(val.into())
    }
}

impl<P: Property, E: Element> From<i32> for Value<'_, P, E> {
    fn from(val: i32) -> Self {
        Value::Number(val.into())
    }
}

impl<P: Property, E: Element> From<usize> for Value<'_, P, E> {
    fn from(val: usize) -> Self {
        Value::Number(val.into())
    }
}

impl<P: Property, E: Element> From<isize> for Value<'_, P, E> {
    fn from(val: isize) -> Self {
        Value::Number(val.into())
    }
}

impl<'ctx, P: Property, E: Element> From<Map<'ctx, P, E>> for Value<'ctx, P, E> {
    fn from(val: Map<'ctx, P, E>) -> Self {
        Value::Object(val)
    }
}

impl<P: Property, E: Element> From<Value<'_, P, E>> for serde_json::Value {
    fn from(val: Value<'_, P, E>) -> Self {
        match val {
            Value::Null => serde_json::Value::Null,
            Value::Bool(val) => serde_json::Value::Bool(val),
            Value::Number(val) => val.into(),
            Value::Str(val) => serde_json::Value::String(val.to_string()),
            Value::Array(vals) => {
                serde_json::Value::Array(vals.into_iter().map(|val| val.into()).collect())
            }
            Value::Object(vals) => serde_json::Value::Object(vals.into()),
            Value::Element(element) => serde_json::Value::String(element.to_cow().to_string()),
        }
    }
}

impl<P: Property, E: Element> From<&Value<'_, P, E>> for serde_json::Value {
    fn from(val: &Value<'_, P, E>) -> Self {
        match val {
            Value::Null => serde_json::Value::Null,
            Value::Bool(val) => serde_json::Value::Bool(*val),
            Value::Number(val) => (*val).into(),
            Value::Str(val) => serde_json::Value::String(val.to_string()),
            Value::Array(vals) => {
                serde_json::Value::Array(vals.iter().map(|val| val.into()).collect())
            }
            Value::Object(vals) => serde_json::Value::Object(vals.into()),
            Value::Element(element) => serde_json::Value::String(element.to_cow().to_string()),
        }
    }
}

impl<'ctx, P: Property, E: Element> From<&'ctx serde_json::Value> for Value<'ctx, P, E> {
    fn from(value: &'ctx serde_json::Value) -> Self {
        match value {
            serde_json::Value::Null => Value::Null,
            serde_json::Value::Bool(b) => Value::Bool(*b),
            serde_json::Value::Number(n) => {
                if let Some(n) = n.as_i64() {
                    Value::Number(n.into())
                } else if let Some(n) = n.as_u64() {
                    Value::Number(n.into())
                } else if let Some(n) = n.as_f64() {
                    Value::Number(n.into())
                } else {
                    // Only possible with the `arbitrary_precision` feature of
                    // `serde_json`, for a number outside the range of f64.
                    Value::Null
                }
            }
            serde_json::Value::String(val) => Value::Str(Cow::Borrowed(val)),
            serde_json::Value::Array(arr) => {
                let out: Vec<Value<'ctx, P, E>> = arr.iter().map(|v| v.into()).collect();
                Value::Array(out)
            }
            serde_json::Value::Object(obj) => {
                // The keys of a `serde_json` object are unique.
                Value::Object(
                    obj.iter()
                        .map(|(key, value)| (Key::Borrowed(key.as_str()), value.into()))
                        .collect(),
                )
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub struct Null;

impl Display for Null {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "null")
    }
}

impl AsRef<str> for Null {
    fn as_ref(&self) -> &str {
        "null"
    }
}

impl FromStr for Null {
    type Err = ();

    fn from_str(_: &str) -> Result<Self, Self::Err> {
        Err(())
    }
}

impl Property for Null {
    fn try_parse(_: Option<&Key<'_, Self>>, _: &str) -> Option<Self> {
        None
    }

    fn to_cow(&self) -> Cow<'static, str> {
        "".into()
    }
}

impl Element for Null {
    type Property = Null;

    fn try_parse(_: &Key<'_, Self::Property>, _: &str) -> Option<Self> {
        None
    }

    fn to_cow(&self) -> Cow<'static, str> {
        "".into()
    }
}

impl Property for () {
    fn try_parse(_: Option<&Key<'_, Self>>, _: &str) -> Option<Self> {
        None
    }

    fn to_cow(&self) -> Cow<'static, str> {
        "".into()
    }
}

impl Element for () {
    type Property = ();

    fn try_parse(_: &Key<'_, Self::Property>, _: &str) -> Option<Self> {
        None
    }

    fn to_cow(&self) -> Cow<'static, str> {
        "".into()
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    #[test]
    fn from_serde() {
        let value = &serde_json::json!({
            "a": 1,
            "b": "2",
            "c": [3, 4],
            "d": {"e": "alo"}
        });

        let value: Value<'_, Null, Null> = value.into();
        assert_eq!(value.get("a"), &Value::Number(1i64.into()));
        assert_eq!(value.get("b"), &Value::Str("2".into()));
        assert_eq!(value.get("c").get(0), &Value::Number(3i64.into()));
        assert_eq!(value.get("c").get(1), &Value::Number(4i64.into()));
        assert_eq!(value.get("d").get("e"), &Value::Str("alo".into()));
    }

    #[test]
    fn number_test() -> io::Result<()> {
        let data = r#"{"val1": 123.5, "val2": 123, "val3": -123}"#;
        let value: Value<'_, Null, Null> = serde_json::from_str(data)?;
        assert!(value.get("val1").is_f64());
        assert!(!value.get("val1").is_u64());
        assert!(!value.get("val1").is_i64());

        assert!(!value.get("val2").is_f64());
        assert!(value.get("val2").is_u64());
        assert!(value.get("val2").is_i64());

        assert!(!value.get("val3").is_f64());
        assert!(!value.get("val3").is_u64());
        assert!(value.get("val3").is_i64());

        assert!(value.get("val1").as_f64().is_some());
        assert!(value.get("val2").as_f64().is_some());
        assert!(value.get("val3").as_f64().is_some());

        assert!(value.get("val1").as_u64().is_none());
        assert!(value.get("val2").as_u64().is_some());
        assert!(value.get("val3").as_u64().is_none());

        assert!(value.get("val1").as_i64().is_none());
        assert!(value.get("val2").as_i64().is_some());
        assert!(value.get("val3").as_i64().is_some());

        Ok(())
    }

    #[test]
    fn displays_as_it_serializes() {
        let json = r#"{"b":[1,-2,1.5,null,true],"a":{"é/~":"q\"\n"},"":""}"#;
        let value: Value<'_, Null, Null> = serde_json::from_str(json).unwrap();
        assert_eq!(value.to_string(), json);
        assert_eq!(value.to_string(), serde_json::to_string(&value).unwrap());
        assert_eq!(format!("{:>6}", Value::<Null, Null>::Bool(true)), "true");
    }

    #[test]
    fn converts_non_finite_numbers_to_null() {
        for number in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let value: Value<'_, Null, Null> = number.into();
            assert_eq!(serde_json::Value::from(&value), serde_json::Value::Null);
            assert_eq!(value.to_string(), "null");
            assert_eq!(serde_json::to_string(&value).unwrap(), "null");
        }
        let value: Value<'_, Null, Null> = 1.5.into();
        assert_eq!(value.to_string(), "1.5");
    }
}
