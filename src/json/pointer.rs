/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

pub(crate) mod parser;
pub(crate) mod walk;

use crate::json::{Key, Property};
use std::{
    borrow::Cow,
    fmt::{Debug, Display, Formatter, Write},
    iter::Peekable,
    slice::Iter,
};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JsonPointer<P: Property>(pub(crate) Vec<JsonPointerItem<P>>);

pub type JsonPointerIter<'x, P> = Peekable<Iter<'x, JsonPointerItem<P>>>;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum JsonPointerItem<P: Property> {
    Root,
    Wildcard,
    Key(Key<'static, P>),
    Number(u64),
}

impl<P: Property> JsonPointer<P> {
    pub fn new(items: Vec<JsonPointerItem<P>>) -> Self {
        Self(items)
    }

    pub fn iter(&self) -> JsonPointerIter<'_, P> {
        self.0.iter().peekable()
    }

    #[allow(clippy::should_implement_trait)]
    pub fn into_iter(self) -> impl Iterator<Item = JsonPointerItem<P>> {
        self.0.into_iter()
    }

    pub fn into_inner(self) -> Vec<JsonPointerItem<P>> {
        self.0
    }

    /// The pointer of `items`, each a key or an index, with `~` and `/`
    /// escaped (RFC 6901, Section 3) and without a leading `/`.
    pub fn encode<I, T>(items: I) -> String
    where
        I: IntoIterator<Item = T>,
        T: AsRef<str>,
    {
        let mut encoded = String::with_capacity(8);
        Self::encode_into(&mut encoded, items);
        encoded
    }

    /// Adds `items` to the pointer in `pointer`, as [`JsonPointer::encode`]
    /// writes them.
    pub fn encode_into<I, T>(pointer: &mut String, items: I)
    where
        I: IntoIterator<Item = T>,
        T: AsRef<str>,
    {
        for (position, item) in items.into_iter().enumerate() {
            if position > 0 || !pointer.is_empty() {
                pointer.push('/');
            }
            for c in item.as_ref().chars() {
                match c {
                    '~' => pointer.push_str("~0"),
                    '/' => pointer.push_str("~1"),
                    _ => pointer.push(c),
                }
            }
        }
    }

    pub fn first(&self) -> Option<&JsonPointerItem<P>> {
        self.0.first()
    }

    pub fn first_mut(&mut self) -> Option<&mut JsonPointerItem<P>> {
        self.0.first_mut()
    }

    pub fn last(&self) -> Option<&JsonPointerItem<P>> {
        self.0.last()
    }

    pub fn last_mut(&mut self) -> Option<&mut JsonPointerItem<P>> {
        self.0.last_mut()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn as_slice(&self) -> &[JsonPointerItem<P>] {
        &self.0
    }
}

impl<P: Property> JsonPointerItem<P> {
    pub fn as_key(&self) -> Option<&Key<'static, P>> {
        match self {
            JsonPointerItem::Key(key) => Some(key),
            _ => None,
        }
    }

    /// The array index this item names: a number, or a key whose text is
    /// one, as a key that was parsed as an id is. As in RFC 6901, Section 4,
    /// an index has no sign and no leading zeros.
    pub fn as_index(&self) -> Option<usize> {
        match self {
            JsonPointerItem::Number(index) => usize::try_from(*index).ok(),
            JsonPointerItem::Key(key) => key.with_str(|text| {
                let canonical = text == "0"
                    || (!text.starts_with('0')
                        && !text.is_empty()
                        && text.bytes().all(|b| b.is_ascii_digit()));
                canonical.then(|| text.parse().ok()).flatten()
            }),
            JsonPointerItem::Root | JsonPointerItem::Wildcard => None,
        }
    }

    pub fn to_cow(&self) -> Option<Cow<'_, str>> {
        match self {
            JsonPointerItem::Key(Key::Property(key)) => Some(key.to_cow()),
            JsonPointerItem::Key(Key::Borrowed(key)) => Some(Cow::Borrowed(key)),
            JsonPointerItem::Key(Key::Owned(key)) => Some(Cow::Borrowed(key)),
            _ => None,
        }
    }
}

impl<P: Property> Display for JsonPointer<P> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        for (i, ptr) in self.0.iter().enumerate() {
            if i > 0 {
                write!(f, "/")?;
            }

            match ptr {
                JsonPointerItem::Root => {}
                JsonPointerItem::Wildcard => write!(f, "*")?,
                JsonPointerItem::Key(k) => k.with_str(|text| {
                    for c in text.chars() {
                        match c {
                            '~' => f.write_str("~0")?,
                            '/' => f.write_str("~1")?,
                            _ => f.write_char(c)?,
                        }
                    }
                    Ok(())
                })?,
                JsonPointerItem::Number(n) => write!(f, "{}", n)?,
            }
        }
        Ok(())
    }
}
