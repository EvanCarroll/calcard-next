/*
 * SPDX-FileCopyrightText: 2021 Pascal Seitz <pascal.seitz@gmail.com>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use crate::json::value::Property;
use serde::de::{self, DeserializeSeed, Visitor};
use serde::{Serialize, Serializer};
use std::borrow::Cow;
use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};

/// The name of an object member.
///
/// Keys are compared, ordered and hashed by their text, whatever their
/// variant: a [`Key::Property`] is equal to a [`Key::Borrowed`] or
/// [`Key::Owned`] with the text that [`Property::to_cow`] returns, and to a
/// [`Key::Property`] of another property with the same text. Equal keys have
/// the same hash, the hash of their text, and find the same entry in a map.
#[derive(Debug, Clone)]
pub enum Key<'x, P: Property> {
    Property(P),
    Borrowed(&'x str),
    Owned(String),
}

/// Deserializes the key of a member of the object that is the value of
/// `parent_key`.
pub(crate) struct KeySeed<'x, P: Property> {
    pub parent_key: Option<&'x Key<'x, P>>,
}

impl<'de, 'x, P: Property> DeserializeSeed<'de> for KeySeed<'x, P> {
    type Value = Key<'de, P>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserializer.deserialize_any(self)
    }
}

impl<'de, 'x, P: Property> Visitor<'de> for KeySeed<'x, P> {
    type Value = Key<'de, P>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a string")
    }

    fn visit_borrowed_str<ERR>(self, value: &'de str) -> Result<Self::Value, ERR>
    where
        ERR: de::Error,
    {
        Ok(P::try_parse(self.parent_key, value).map_or(Key::Borrowed(value), Key::Property))
    }

    fn visit_str<ERR>(self, value: &str) -> Result<Self::Value, ERR>
    where
        ERR: de::Error,
    {
        Ok(P::try_parse(self.parent_key, value)
            .map_or_else(|| Key::Owned(value.to_owned()), Key::Property))
    }

    fn visit_string<ERR>(self, value: String) -> Result<Self::Value, ERR>
    where
        ERR: de::Error,
    {
        Ok(match P::try_parse(self.parent_key, &value) {
            Some(property) => Key::Property(property),
            None => Key::Owned(value),
        })
    }
}

impl<P: Property> Serialize for Key<'_, P> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        self.with_str(|text| serializer.serialize_str(text))
    }
}

/// The text of a property that is not a constant, held without allocating
/// while it is short, as nearly all keys are.
struct Text {
    len: usize,
    short: [u8; Text::SHORT],
    long: String,
}

impl Text {
    const SHORT: usize = 64;

    fn of<P: Property>(property: &P) -> Self {
        let mut text = Text {
            len: 0,
            short: [0; Text::SHORT],
            long: String::new(),
        };
        if property.write_text(&mut text).is_err() {
            text.len = 0;
            text.long = property.to_cow().into_owned();
        }
        text
    }

    fn as_str(&self) -> &str {
        if self.long.is_empty() {
            self.short
                .get(..self.len)
                .and_then(|text| std::str::from_utf8(text).ok())
                .unwrap_or_default()
        } else {
            &self.long
        }
    }
}

impl fmt::Write for Text {
    fn write_str(&mut self, part: &str) -> fmt::Result {
        if self.long.is_empty()
            && let Some(free) = self.short.get_mut(self.len..self.len + part.len())
        {
            free.copy_from_slice(part.as_bytes());
            self.len += part.len();
        } else {
            if self.long.is_empty() {
                let written = self.short.get(..self.len).unwrap_or_default();
                self.long
                    .push_str(std::str::from_utf8(written).map_err(|_| fmt::Error)?);
            }
            self.long.push_str(part);
        }
        Ok(())
    }
}

/// Calls `f` with the text of `property`.
#[inline]
fn with_text<P: Property, R>(property: &P, f: impl FnOnce(&str) -> R) -> R {
    if property.text_is_constant() {
        f(&property.to_cow())
    } else {
        f(Text::of(property).as_str())
    }
}

/// Whether two properties that are not equal have the same text.
#[inline]
fn same_text<P: Property>(a: &P, b: &P) -> bool {
    if a.text_differs(b) {
        false
    } else if a.text_is_constant() && b.text_is_constant() {
        a.to_cow() == b.to_cow()
    } else {
        with_text(a, |a| with_text(b, |b| a == b))
    }
}

impl<P: Property> PartialEq for Key<'_, P> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Key::Property(a), Key::Property(b)) => a == b || same_text(a, b),
            (Key::Property(property), key) | (key, Key::Property(property)) => {
                with_text(property, |text| text == key.as_plain_str())
            }
            (a, b) => a.as_plain_str() == b.as_plain_str(),
        }
    }
}

impl<P: Property> Eq for Key<'_, P> {}

// Hashes the text, not the variant: keys of different variants can be equal.
impl<P: Property> Hash for Key<'_, P> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.with_str(|text| text.hash(state));
    }
}

impl<P: Property> PartialOrd for Key<'_, P> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<P: Property> Ord for Key<'_, P> {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Key::Property(a), Key::Property(b)) if a == b => Ordering::Equal,
            _ => self.with_str(|a| other.with_str(|b| a.cmp(b))),
        }
    }
}

impl<P: Property> PartialEq<&str> for Key<'_, P> {
    fn eq(&self, other: &&str) -> bool {
        self.with_str(|text| text == *other)
    }
}

impl<'x, P: Property> From<&'x str> for Key<'x, P> {
    fn from(s: &'x str) -> Self {
        match P::try_parse(None, s) {
            Some(word) => Key::Property(word),
            None => Key::Borrowed(s),
        }
    }
}

impl<'x, P: Property> From<Key<'x, P>> for Cow<'x, str> {
    fn from(s: Key<'x, P>) -> Self {
        match s {
            Key::Borrowed(s) => Cow::Borrowed(s),
            Key::Owned(s) => Cow::Owned(s),
            Key::Property(word) => word.to_cow(),
        }
    }
}

impl<'x, P: Property> From<Cow<'x, str>> for Key<'x, P> {
    fn from(s: Cow<'x, str>) -> Self {
        match s {
            Cow::Borrowed(s) => Key::Borrowed(s),
            Cow::Owned(s) => Key::Owned(s),
        }
    }
}

impl<P: Property> Key<'_, P> {
    /// The text of the key.
    /// The text of the key, borrowed from it unless it is a property whose
    /// text is not a constant.
    pub fn to_cow(&self) -> Cow<'_, str> {
        match self {
            Key::Borrowed(s) => Cow::Borrowed(s),
            Key::Owned(s) => Cow::Borrowed(s.as_str()),
            Key::Property(word) => word.to_cow(),
        }
    }

    /// Calls `f` with the text of the key. Unlike [`Key::to_cow`], this
    /// does not allocate for a property that implements
    /// [`Property::write_text`], unless its text is long.
    pub fn with_str<R>(&self, f: impl FnOnce(&str) -> R) -> R {
        match self {
            Key::Borrowed(s) => f(s),
            Key::Owned(s) => f(s),
            Key::Property(property) => with_text(property, f),
        }
    }

    /// The text of a key that is not a property.
    #[inline]
    fn as_plain_str(&self) -> &str {
        match self {
            Key::Borrowed(s) => s,
            Key::Owned(s) => s,
            Key::Property(_) => "",
        }
    }

    pub fn into_string(self) -> String {
        match self {
            Key::Borrowed(s) => s.to_owned(),
            Key::Owned(s) => s,
            Key::Property(word) => word.to_cow().into_owned(),
        }
    }

    pub fn into_owned(self) -> Key<'static, P> {
        match self {
            Key::Borrowed(s) => Key::Owned(s.to_owned()),
            Key::Owned(s) => Key::Owned(s),
            Key::Property(word) => Key::Property(word),
        }
    }

    /// A copy of the key that borrows nothing.
    pub fn to_static(&self) -> Key<'static, P> {
        match self {
            Key::Borrowed(s) => Key::Owned(s.to_string()),
            Key::Owned(s) => Key::Owned(s.clone()),
            Key::Property(word) => Key::Property(word.clone()),
        }
    }

    pub fn as_property(&self) -> Option<&P> {
        match self {
            Key::Property(word) => Some(word),
            _ => None,
        }
    }
}

impl<'x, P: Property> From<P> for Key<'x, P> {
    fn from(word: P) -> Self {
        Key::Property(word)
    }
}

#[cfg(test)]
mod tests {
    use super::Key;
    use crate::{
        jscalendar::{JSCalendarDateTime, JSCalendarProperty},
        jscontact::JSContactProperty,
        json::{JsonPointer, Property},
    };
    use std::{
        cmp::Ordering,
        collections::{BTreeMap, HashMap},
        hash::{BuildHasher, RandomState},
    };

    type CalendarProperty = JSCalendarProperty<String>;
    type ContactProperty = JSContactProperty<String>;

    fn calendar_properties() -> Vec<CalendarProperty> {
        vec![
            JSCalendarProperty::Type,
            JSCalendarProperty::Title,
            JSCalendarProperty::Acknowledged,
            JSCalendarProperty::ICalendar,
            JSCalendarProperty::DateTime(JSCalendarDateTime::new(1_700_000_000, true)),
            JSCalendarProperty::IdValue("Zebra".to_string()),
            JSCalendarProperty::IdReference("a".to_string()),
            JSCalendarProperty::Pointer(JsonPointer::parse("locations/a~1b/name")),
        ]
    }

    fn contact_properties() -> Vec<ContactProperty> {
        vec![
            JSContactProperty::Type,
            JSContactProperty::VCard,
            JSContactProperty::Anniversaries,
            JSContactProperty::LanguageTag("pt-BR".to_string()),
            JSContactProperty::IdValue("Zebra".to_string()),
            JSContactProperty::Pointer(JsonPointer::parse("name/full")),
        ]
    }

    /// The three variants of the key with the text of `property`.
    fn variants<'x, P: Property>(property: &P, text: &'x str) -> [Key<'x, P>; 3] {
        [
            Key::Property(property.clone()),
            Key::Borrowed(text),
            Key::Owned(text.to_string()),
        ]
    }

    fn for_each_pair<P: Property>(properties: &[P], check: impl Fn(&Key<'_, P>, &Key<'_, P>)) {
        for property in properties {
            let text = property.to_cow();
            let keys = variants(property, &text);
            for a in &keys {
                for b in &keys {
                    assert_eq!(a, b);
                    check(a, b);
                }
            }
        }
    }

    fn check_hash<P: Property>(properties: &[P]) {
        let state = RandomState::new();
        for_each_pair(properties, |a, b| {
            assert_eq!(state.hash_one(a), state.hash_one(b), "{a:?} and {b:?}");
            assert_eq!(state.hash_one(a), state.hash_one(b.to_cow().as_ref()));
        });
    }

    fn check_equal_order<P: Property>(properties: &[P]) {
        for_each_pair(properties, |a, b| {
            assert_eq!(a.cmp(b), Ordering::Equal, "{a:?} and {b:?}");
            assert_eq!(a.partial_cmp(b), Some(Ordering::Equal));
        });
    }

    fn check_string_order<P: Property>(properties: &[P]) {
        let texts = properties.iter().map(P::to_cow).collect::<Vec<_>>();
        let mut keys = properties
            .iter()
            .zip(&texts)
            .flat_map(|(property, text)| variants(property, text))
            .collect::<Vec<_>>();

        for a in &keys {
            for b in &keys {
                let expected = a.to_cow().cmp(&b.to_cow());
                assert_eq!(a.cmp(b), expected, "{a:?} and {b:?}");
                assert_eq!(b.cmp(a), expected.reverse(), "{b:?} and {a:?}");
                assert_eq!(a.partial_cmp(b), Some(expected));
                assert_eq!(a == b, expected == Ordering::Equal);
            }
        }

        keys.sort();
        assert!(keys.is_sorted_by_key(|key| key.to_cow().into_owned()));
    }

    fn check_map_lookup<P: Property>(properties: &[P]) {
        for_each_pair(properties, |a, b| {
            let mut map = HashMap::from([(a.clone(), 1)]);
            assert_eq!(map.get(b), Some(&1), "{a:?} and {b:?}");
            assert_eq!(map.insert(b.clone(), 2), Some(1));
            assert_eq!(map.len(), 1);

            let mut map = BTreeMap::from([(a.clone(), 1)]);
            assert_eq!(map.get(b), Some(&1), "{a:?} and {b:?}");
            assert_eq!(map.insert(b.clone(), 2), Some(1));
            assert_eq!(map.len(), 1);
        });
    }

    /// Properties that are different values with the same text.
    fn same_text_pairs() -> Vec<(CalendarProperty, CalendarProperty)> {
        vec![
            (
                JSCalendarProperty::Title,
                JSCalendarProperty::IdValue("title".to_string()),
            ),
            (
                JSCalendarProperty::IdValue("2023-11-14T22:13:20".to_string()),
                JSCalendarProperty::DateTime(JSCalendarDateTime::new(1_700_000_000, true)),
            ),
            (
                JSCalendarProperty::Pointer(JsonPointer::parse("/title")),
                JSCalendarProperty::Title,
            ),
            (
                JSCalendarProperty::IdReference("a".to_string()),
                JSCalendarProperty::IdValue("#a".to_string()),
            ),
        ]
    }

    #[test]
    fn different_properties_with_the_same_text_are_equal() {
        let state = RandomState::new();
        for (a, b) in same_text_pairs() {
            assert_ne!(a, b);
            assert_eq!(a.to_cow(), b.to_cow());
            let text = a.to_cow();
            let keys = [
                Key::Property(a),
                Key::Property(b),
                Key::Borrowed(&text),
                Key::Owned(text.to_string()),
            ];
            for x in &keys {
                for y in &keys {
                    assert_eq!(x, y);
                    assert_eq!(x.cmp(y), Ordering::Equal, "{x:?} and {y:?}");
                    assert_eq!(state.hash_one(x), state.hash_one(y), "{x:?} and {y:?}");
                }
            }
        }
        assert_ne!(
            Key::Property(JSCalendarProperty::<String>::Title),
            Key::Property(JSCalendarProperty::IdValue("titles".to_string()))
        );
        assert_ne!(
            Key::Property(JSCalendarProperty::<String>::IdValue("a".to_string())),
            Key::Property(JSCalendarProperty::IdValue("b".to_string()))
        );
    }

    #[test]
    fn written_text_is_the_text() {
        fn check<P: Property>(properties: &[P]) {
            for property in properties {
                let mut written = String::new();
                property.write_text(&mut written).unwrap();
                assert_eq!(written, property.to_cow(), "{property:?}");
                assert_eq!(
                    property.text_is_constant(),
                    matches!(property.to_cow(), std::borrow::Cow::Borrowed(_)),
                    "{property:?}"
                );
                Key::Property(property.clone()).with_str(|text| assert_eq!(text, written));
            }
        }
        let mut calendar = calendar_properties();
        calendar.extend([
            JSCalendarProperty::DateTime(JSCalendarDateTime::new(1_700_000_000, false)),
            JSCalendarProperty::DateTime(JSCalendarDateTime::new(-62_000_000_000, true)),
            JSCalendarProperty::IdValue("x".repeat(200)),
            JSCalendarProperty::Pointer(JsonPointer::parse(&"abc/".repeat(40))),
        ]);
        check(&calendar);
        check(&contact_properties());
    }

    #[test]
    fn equal_keys_have_the_same_hash() {
        check_hash(&calendar_properties());
        check_hash(&contact_properties());
    }

    #[test]
    fn equal_keys_compare_as_equal() {
        check_equal_order(&calendar_properties());
        check_equal_order(&contact_properties());
    }

    #[test]
    fn keys_are_ordered_by_their_text() {
        check_string_order(&calendar_properties());
        check_string_order(&contact_properties());
    }

    #[test]
    fn maps_find_a_key_by_any_variant() {
        check_map_lookup(&calendar_properties());
        check_map_lookup(&contact_properties());
    }
}
