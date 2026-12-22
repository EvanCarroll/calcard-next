/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use crate::json::{Element, JsonPointer, JsonPointerItem, Key, Value};
use crate::{
    common::{CalendarScale, IanaParse, IdReference},
    error::ParseError,
    jscontact::{
        Context, Feature, JSContact, JSContactGrammaticalGender, JSContactId, JSContactKind,
        JSContactLevel, JSContactPhoneticSystem, JSContactProperty, JSContactRelation,
        JSContactType, JSContactValue,
    },
};
use std::{borrow::Cow, str::FromStr};

impl<'x, I, B> JSContact<'x, I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Parses JSContact data and checks the `@type` of each object (see
    /// [`JSContact::new`]).
    pub fn parse(json: &'x str) -> Result<Self, ParseError> {
        Ok(Self::new(Value::parse_json(json)?)?)
    }

    pub fn to_string_pretty(&self) -> String {
        serde_json::to_string_pretty(&self.0).unwrap_or_default()
    }
}

impl<I, B> Element for JSContactValue<I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    type Property = JSContactProperty<I>;

    fn try_parse(key: &Key<'_, Self::Property>, value: &str) -> Option<Self> {
        if let Key::Property(prop) = key {
            // A patch sets the property its pointer ends in.
            match prop.patch_or_prop() {
                JSContactProperty::Type => JSContactType::from_str(value)
                    .ok()
                    .map(JSContactValue::Type),
                JSContactProperty::CalendarScale => {
                    CalendarScale::parse(value.as_bytes()).map(JSContactValue::CalendarScale)
                }
                JSContactProperty::Created
                | JSContactProperty::Updated
                | JSContactProperty::Utc => value
                    .parse::<jiff::Timestamp>()
                    .map(|dt| JSContactValue::Timestamp(dt.as_second()))
                    .ok(),
                JSContactProperty::Kind => JSContactKind::from_str(value)
                    .ok()
                    .map(JSContactValue::Kind),
                JSContactProperty::GrammaticalGender => JSContactGrammaticalGender::from_str(value)
                    .ok()
                    .map(JSContactValue::GrammaticalGender),
                JSContactProperty::PhoneticSystem => JSContactPhoneticSystem::from_str(value)
                    .ok()
                    .map(JSContactValue::PhoneticSystem),
                JSContactProperty::Relation => JSContactRelation::from_str(value)
                    .ok()
                    .map(JSContactValue::Relation),
                JSContactProperty::Level => JSContactLevel::from_str(value)
                    .ok()
                    .map(JSContactValue::Level),
                JSContactProperty::BlobId => match IdReference::parse(value) {
                    IdReference::Value(value) => JSContactValue::BlobId(value).into(),
                    IdReference::Reference(value) => JSContactValue::IdReference(value).into(),
                    IdReference::Error => None,
                },
                JSContactProperty::Id => match IdReference::parse(value) {
                    IdReference::Value(value) => JSContactValue::Id(value).into(),
                    IdReference::Reference(value) => JSContactValue::IdReference(value).into(),
                    IdReference::Error => None,
                },
                _ => None,
            }
        } else {
            None
        }
    }

    fn to_cow(&self) -> Cow<'static, str> {
        match self {
            JSContactValue::Type(v) => v.as_str().into(),
            JSContactValue::GrammaticalGender(v) => v.as_str().into(),
            JSContactValue::Kind(v) => v.as_str().into(),
            JSContactValue::Level(v) => v.as_str().into(),
            JSContactValue::Relation(v) => v.as_str().into(),
            JSContactValue::PhoneticSystem(v) => v.as_str().into(),
            JSContactValue::Timestamp(v) => crate::common::utc_rfc3339(*v).into(),
            JSContactValue::CalendarScale(v) => v.as_js_str().into(),
            JSContactValue::Id(v) => v.to_string().into(),
            JSContactValue::BlobId(v) => v.to_string().into(),
            JSContactValue::IdReference(s) => format!("#{}", s).into(),
        }
    }
}

impl<I: JSContactId> crate::json::Property for JSContactProperty<I> {
    fn try_parse(key: Option<&Key<'_, Self>>, value: &str) -> Option<Self> {
        match key {
            Some(Key::Property(key)) => match key.patch_or_prop() {
                JSContactProperty::Contexts => Context::from_str(value)
                    .ok()
                    .map(JSContactProperty::Context),
                JSContactProperty::Features => Feature::from_str(value)
                    .ok()
                    .map(JSContactProperty::Feature),
                JSContactProperty::SortAs => JSContactKind::from_str(value)
                    .ok()
                    .map(JSContactProperty::SortAsKind),
                JSContactProperty::ConvertedProperties => {
                    JSContactProperty::Pointer(JsonPointer::parse(value)).into()
                }
                // "localizations: String[PatchObject]" maps language tags to
                // PatchObjects, whose keys are pointers (RFC 9553, Section
                // 2.7.1).
                JSContactProperty::Localizations => {
                    JSContactProperty::LanguageTag(value.to_string()).into()
                }
                JSContactProperty::LanguageTag(_) if value.contains('/') => {
                    JSContactProperty::Pointer(JsonPointer::parse(value)).into()
                }
                JSContactProperty::AddressBookIds => match IdReference::parse(value) {
                    IdReference::Value(value) => JSContactProperty::IdValue(value).into(),
                    IdReference::Reference(value) => JSContactProperty::IdReference(value).into(),
                    IdReference::Error => None,
                },
                _ => JSContactProperty::from_str(value).ok(),
            },
            None if value.contains('/') => {
                JSContactProperty::Pointer(JsonPointer::parse(value)).into()
            }
            _ => JSContactProperty::from_str(value).ok(),
        }
    }

    fn to_cow(&self) -> Cow<'static, str> {
        JSContactProperty::to_cow(self)
    }

    fn text_is_constant(&self) -> bool {
        !matches!(
            self,
            JSContactProperty::Pointer(_)
                | JSContactProperty::IdValue(_)
                | JSContactProperty::IdReference(_)
                | JSContactProperty::LanguageTag(_)
        )
    }

    fn write_text(&self, out: &mut dyn std::fmt::Write) -> std::fmt::Result {
        match self {
            JSContactProperty::Pointer(pointer) => write!(out, "{pointer}"),
            JSContactProperty::IdValue(id) => write!(out, "{id}"),
            JSContactProperty::IdReference(id) => write!(out, "#{id}"),
            JSContactProperty::LanguageTag(tag) => out.write_str(tag),
            constant => out.write_str(&constant.to_cow()),
        }
    }

    fn text_differs(&self, other: &Self) -> bool {
        // Two property names, two ids or two language tags that are not
        // equal: no two properties have the same name.
        (self.is_name() && other.is_name())
            || matches!(
                (self, other),
                (JSContactProperty::IdValue(_), JSContactProperty::IdValue(_))
                    | (
                        JSContactProperty::IdReference(_),
                        JSContactProperty::IdReference(_)
                    )
                    | (
                        JSContactProperty::LanguageTag(_),
                        JSContactProperty::LanguageTag(_)
                    )
            )
    }
}

impl<I: JSContactId> JSContactProperty<I> {
    /// Whether this is the name of a property, rather than a key of a map.
    fn is_name(&self) -> bool {
        !matches!(
            self,
            JSContactProperty::IdValue(_)
                | JSContactProperty::IdReference(_)
                | JSContactProperty::LanguageTag(_)
                | JSContactProperty::Context(_)
                | JSContactProperty::Feature(_)
                | JSContactProperty::SortAsKind(_)
                | JSContactProperty::Pointer(_)
        )
    }

    fn patch_or_prop(&self) -> &JSContactProperty<I> {
        if let JSContactProperty::Pointer(ptr) = self
            && let Some(JsonPointerItem::Key(Key::Property(prop))) = ptr.last()
        {
            prop
        } else {
            self
        }
    }
}
