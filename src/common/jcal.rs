/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! jCal (RFC 7265) and jCard (RFC 7095): the JSON form of an iCalendar or
//! vCard property, as a JSCalendar object keeps it in its `iCalendar`
//! property and a JSContact Card in its `vCard` property.
//!
//! The two formats are the same but for their names and value types, so
//! they are read ([`decode`]) and written ([`encode`]) once, over what
//! [`JCalEntry`] and [`JCalValues`] say of an [`ICalendarEntry`] or a
//! [`VCardEntry`]. [`recorder`] collects what a conversion from the native
//! format records in `convertedProperties` and `properties`, and
//! [`converted`] finds the records again for the conversion back.
//!
//! [`ICalendarEntry`]: crate::icalendar::ICalendarEntry
//! [`VCardEntry`]: crate::vcard::VCardEntry

pub(crate) mod converted;
pub(crate) mod decode;
pub(crate) mod encode;
pub(crate) mod recorder;

use crate::{
    common::{IanaParse, IanaString, IanaType},
    json::{Element, Number, Property, Value},
};
use std::{borrow::Cow, str::FromStr};

/// A property of the native format, an iCalendar or vCard entry, as jCal
/// or jCard has it: a name, parameters, a value type and values.
pub(crate) trait JCalEntry: Sized {
    type ParamName: Clone + PartialEq;
    type Param;
    type Value;
    /// The registered types of the `VALUE` parameter.
    type ValueType: IanaParse + IanaString + PartialEq;
    /// What the text of a value is read as: a value type, or the type
    /// that the property implies.
    type ReadAs: PartialEq;

    /// A property with the name `name`, in any case, and nothing else.
    fn with_jcal_name(name: &str) -> Self;

    /// The name, as the native format writes it.
    fn jcal_name(&self) -> &str;

    /// The parameter with the name `name`, in any case, if it is one of
    /// the registered ones.
    fn parse_param_name(name: &str) -> Option<Self::ParamName>;

    /// The name of a parameter, as the native format writes it.
    fn param_name_text(name: Self::ParamName) -> Cow<'static, str>;

    /// The name of the `VALUE` parameter.
    fn value_param_name() -> Self::ParamName;

    /// The value type of the property when it has no `VALUE` parameter.
    fn default_value_type(&self) -> Self::ValueType;

    /// What the values of the property are read as with the jCal type
    /// `value_type`, and whether that is what the property implies, so that
    /// no `VALUE` parameter is due.
    fn read_as(&self, value_type: &IanaType<Self::ValueType, String>) -> (Self::ReadAs, bool);

    /// Adds a value of the registered parameter `name`.
    fn add_param(&mut self, name: &Self::ParamName, value: ParamValue<'_>);

    /// Adds a value of a parameter that is not registered, with its name
    /// in upper case.
    fn add_other_param(&mut self, name: String, value: String);

    /// Adds the `VALUE` parameter.
    fn add_value_type(&mut self, value_type: IanaType<Self::ValueType, String>);

    /// Whether the property has something that jCal writes as a parameter.
    fn has_jcal_params(&self) -> bool;

    /// Takes the parameters out of the property.
    fn take_params(&mut self) -> Vec<Self::Param>;

    /// Takes the group out of the property, with the name of the jCard
    /// parameter that it is written as (RFC 7095, Section 7.1). iCalendar
    /// has no groups.
    fn take_group(&mut self) -> Option<(Self::ParamName, String)> {
        None
    }

    fn set_values(&mut self, values: Vec<Self::Value>);

    fn into_values(self) -> Vec<Self::Value>;
}

/// How the values and parameters of a [`JCalEntry`] are read from and
/// written to JSON values with the properties `P` and elements `E`.
pub(crate) trait JCalValues<P: Property, E: Element<Property = P>>: JCalEntry {
    /// The native value of a jCal value, or the value if it has none.
    fn read_value<'x>(
        value: Value<'x, P, E>,
        read_as: &Self::ReadAs,
    ) -> Result<Self::Value, Value<'x, P, E>>;

    /// The jCal value of a native value of a property of type `value_type`,
    /// if it has a `VALUE` other than its default one.
    fn write_value(
        value: Self::Value,
        value_type: Option<&IanaType<Self::ValueType, String>>,
    ) -> Value<'static, P, E>;

    /// What jCal has for a native parameter.
    fn write_param(param: Self::Param) -> JCalParam<Self, P, E>;
}

/// A native parameter as jCal has it.
pub(crate) enum JCalParam<T: JCalEntry, P: Property, E: Element> {
    /// `VALUE`, which is the type of the jCal property, if it reads as one.
    ValueType(Option<IanaType<T::ValueType, String>>),
    /// A value of a parameter.
    Value(T::ParamName, Value<'static, P, E>),
    /// Nothing: the parameter has no jCal form.
    Omitted,
}

/// A value of a jCal parameter.
pub(crate) enum ParamValue<'x> {
    Text(Cow<'x, str>),
    Number(Number),
    Bool(bool),
}

impl<'x> ParamValue<'x> {
    pub(crate) fn try_from_value<P: Property, E: Element>(value: Value<'x, P, E>) -> Option<Self> {
        match value {
            Value::Str(s) => Some(Self::Text(s)),
            Value::Number(n) => Some(Self::Number(n)),
            Value::Bool(b) => Some(Self::Bool(b)),
            Value::Element(e) => Some(Self::Text(e.to_cow().to_string().into())),
            _ => None,
        }
    }

    pub(crate) fn into_string(self) -> Cow<'x, str> {
        match self {
            Self::Text(s) => s,
            Self::Number(n) => serde_json::Value::from(n).to_string().into(),
            Self::Bool(b) => if b { "true" } else { "false" }.to_string().into(),
        }
    }

    /// The integer the value holds, or the value itself if it is not an
    /// integer in the range of `T`.
    pub(crate) fn into_number<T: TryFrom<i128> + FromStr>(self) -> Result<T, Self> {
        match self {
            Self::Number(n) => n.to_integer().ok_or(Self::Number(n)),
            Self::Text(s) => s.parse().map_err(|_| Self::Text(s)),
            _ => Err(self),
        }
    }

    /// What `parse` reads in the text of the value, as `found` makes a
    /// parameter value of it, or else the text as `text` does.
    pub(crate) fn parsed<T, V>(
        self,
        parse: impl FnOnce(&[u8]) -> Option<T>,
        found: impl FnOnce(T) -> V,
        text: impl FnOnce(String) -> V,
    ) -> V {
        let value = self.into_string();
        match parse(value.as_bytes()) {
            Some(parsed) => found(parsed),
            None => text(value.into_owned()),
        }
    }
}
