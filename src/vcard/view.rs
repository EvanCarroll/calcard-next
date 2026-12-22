/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! Views of a vCard that both its native types and their archived forms
//! give, so that the writer is written once and is generic over them.

use super::{VCardParameterName, VCardValueType, ValueSeparator, ValueType};
use crate::common::{
    IanaString, PartialDateTime,
    iana::AsNative,
    writer::{JscompRef, JscompView},
};
use std::borrow::Cow;

pub(crate) trait CardView {
    type Entry: EntryView;

    fn entries(&self) -> &[Self::Entry];
}

pub(crate) trait EntryView {
    type Param: ParamView;
    type Value: ValueView;

    fn group(&self) -> Option<&str>;
    fn name(&self) -> &str;
    /// Whether the property is `BEGIN`, `END` or `VERSION`, which the writer
    /// of a card writes itself.
    fn is_envelope(&self) -> bool;
    fn default_types(&self) -> (ValueType, ValueSeparator);
    fn params(&self) -> &[Self::Param];
    fn values(&self) -> &[Self::Value];
}

pub(crate) trait ParamView {
    type Name: PartialEq + PartialEq<VCardParameterName>;
    type Jscomp: JscompView;

    fn name(&self) -> &Self::Name;
    fn name_str(&self) -> &str;
    fn value(&self) -> ParamValueRef<'_, Self::Jscomp>;
}

pub(crate) trait ValueView {
    type Text: AsRef<str>;

    fn value(&self) -> ValueRef<'_, Self::Text>;
}

/// A parameter value. `Iana` is the name of any of the registered values
/// that are written as they are.
pub(crate) enum ParamValueRef<'x, J> {
    Text(&'x str),
    Integer(u32),
    Timestamp(i64),
    Bool(bool),
    ValueType(VCardValueType),
    Iana(&'static str),
    Jscomps(&'x [J]),
    Null,
}

/// A property value. `Iana` is the name of any of the registered values
/// that are written as they are.
pub(crate) enum ValueRef<'x, S> {
    Text(&'x str),
    Component(&'x [S]),
    Integer(i64),
    Float(f64),
    Boolean(bool),
    PartialDateTime(Cow<'x, PartialDateTime>),
    Binary {
        content_type: Option<&'x str>,
        data: &'x [u8],
    },
    Iana(&'static str),
}

macro_rules! impl_views {
    () => {
        impl CardView for Card {
            type Entry = Entry;

            #[inline]
            fn entries(&self) -> &[Entry] {
                &self.entries
            }
        }

        impl EntryView for Entry {
            type Param = Param;
            type Value = Value;

            #[inline]
            fn group(&self) -> Option<&str> {
                self.group.as_deref()
            }

            #[inline]
            fn name(&self) -> &str {
                self.name.as_str()
            }

            #[inline]
            fn is_envelope(&self) -> bool {
                matches!(
                    self.name,
                    Property::Begin | Property::End | Property::Version
                )
            }

            #[inline]
            fn default_types(&self) -> (ValueType, ValueSeparator) {
                self.name.default_types()
            }

            #[inline]
            fn params(&self) -> &[Param] {
                &self.params
            }

            #[inline]
            fn values(&self) -> &[Value] {
                &self.values
            }
        }

        impl ParamView for Param {
            type Name = ParamName;
            type Jscomp = JscompValue;

            #[inline]
            fn name(&self) -> &ParamName {
                &self.name
            }

            #[inline]
            fn name_str(&self) -> &str {
                self.name.as_str()
            }

            #[inline]
            fn value(&self) -> ParamValueRef<'_, JscompValue> {
                match &self.value {
                    ParamValue::Text(v) => ParamValueRef::Text(v),
                    ParamValue::Integer(v) => ParamValueRef::Integer((*v).into()),
                    ParamValue::Timestamp(v) => ParamValueRef::Timestamp((*v).into()),
                    ParamValue::Bool(v) => ParamValueRef::Bool(*v),
                    ParamValue::ValueType(v) => ParamValueRef::ValueType(v.native()),
                    ParamValue::Type(v) => ParamValueRef::Iana(v.as_str()),
                    ParamValue::Calscale(v) => ParamValueRef::Iana(v.as_str()),
                    ParamValue::Level(v) => ParamValueRef::Iana(v.as_str()),
                    ParamValue::Phonetic(v) => ParamValueRef::Iana(v.as_str()),
                    ParamValue::Jscomps(v) => ParamValueRef::Jscomps(v),
                    ParamValue::Null => ParamValueRef::Null,
                }
            }
        }

        impl ValueView for Value {
            type Text = Text;

            #[inline]
            fn value(&self) -> ValueRef<'_, Text> {
                match self {
                    Value::Text(v) => ValueRef::Text(v),
                    Value::Component(v) => ValueRef::Component(v),
                    Value::Integer(v) => ValueRef::Integer((*v).into()),
                    Value::Float(v) => ValueRef::Float((*v).into()),
                    Value::Boolean(v) => ValueRef::Boolean(*v),
                    Value::PartialDateTime(v) => ValueRef::PartialDateTime(v.native_ref()),
                    Value::Binary(v) => ValueRef::Binary {
                        content_type: v.content_type.as_deref(),
                        data: &v.data,
                    },
                    Value::Sex(v) => ValueRef::Iana(v.as_str()),
                    Value::GramGender(v) => ValueRef::Iana(v.as_str()),
                    Value::Kind(v) => ValueRef::Iana(v.as_str()),
                }
            }
        }

        impl JscompView for JscompValue {
            #[inline]
            fn view(&self) -> JscompRef<'_> {
                match self {
                    JscompValue::Entry { position, value } => JscompRef::Entry {
                        position: (*position).into(),
                        value: (*value).into(),
                    },
                    JscompValue::Separator(v) => JscompRef::Separator(v),
                }
            }
        }
    };
}

crate::common::iana::for_both_families!(vcard, impl_views);
