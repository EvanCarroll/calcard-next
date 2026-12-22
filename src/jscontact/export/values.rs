/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use crate::json::{Key, Value};
use crate::{
    common::{CalendarScale, IanaParse, IanaType, PartialDateTime},
    jscontact::{JSContactId, JSContactKind, JSContactProperty, JSContactValue},
    vcard::{VCardLevel, VCardParameter, VCardPhonetic, VCardType, VCardValue},
};
use std::{borrow::Cow, ops::RangeInclusive};

/// The value of one component of a structured property, such as N or ADR.
pub(super) fn component_value(texts: Option<Vec<String>>) -> VCardValue {
    match texts.map(<[String; 1]>::try_from) {
        Some(Ok([text])) => VCardValue::Text(text),
        Some(Err(texts)) if !texts.is_empty() => VCardValue::Component(texts),
        _ => VCardValue::Text(String::new()),
    }
}

/// The PREF parameter for a "pref", which is 1 to 100 (RFC 9553, Section
/// 1.5.3; RFC 6350, Section 5.3), or `None` for any other value.
pub(super) fn pref_param<I, B>(
    value: &Value<'_, JSContactProperty<I>, JSContactValue<I, B>>,
) -> Option<VCardParameter>
where
    I: JSContactId,
    B: JSContactId,
{
    number_in::<u32, _, _>(value, 1..=100).map(VCardParameter::pref)
}

/// The INDEX parameter for a "listAs", which is higher than zero (RFC 9553,
/// Sections 2.6.2 and 2.8.4), or `None` for a value INDEX cannot hold.
pub(super) fn index_param<I, B>(
    value: &Value<'_, JSContactProperty<I>, JSContactValue<I, B>>,
) -> Option<VCardParameter>
where
    I: JSContactId,
    B: JSContactId,
{
    number_in(value, 1..=u32::MAX).map(VCardParameter::index)
}

/// The value as an integer, if it is one in `range`.
fn number_in<T, I, B>(
    value: &Value<'_, JSContactProperty<I>, JSContactValue<I, B>>,
    range: RangeInclusive<T>,
) -> Option<T>
where
    T: TryFrom<i128> + PartialOrd,
    I: JSContactId,
    B: JSContactId,
{
    match value {
        Value::Number(number) => number.to_integer().filter(|number| range.contains(number)),
        _ => None,
    }
}

/// The vCard form of an Anniversary "date", or `None` if it has none, such as
/// when its "day" is not 1 to 31 (RFC 9553, Section 2.8.1), its "year" has
/// more than the four digits of a vCard date, or its "calendarScale", without
/// which the date is another one, is not known. [`unconverted_date_members`]
/// gives what the converted date leaves out.
pub(super) fn convert_anniversary<I, B>(
    value: &Value<'_, JSContactProperty<I>, JSContactValue<I, B>>,
) -> Option<(PartialDateTime, Option<CalendarScale>)>
where
    I: JSContactId,
    B: JSContactId,
{
    let mut date = PartialDateTime::default();
    let mut calendar_scale = None;
    for (key, value) in value.as_object()?.as_vec() {
        match key {
            _ if matches!(value, Value::Null) => {}
            Key::Property(JSContactProperty::Day) => {
                date.day = Some(number_in(value, 1..=31)?);
            }
            Key::Property(JSContactProperty::Month) => {
                date.month = Some(number_in(value, 1..=12)?);
            }
            Key::Property(JSContactProperty::Year) => {
                date.year = Some(number_in(value, 0..=9999)?);
            }
            Key::Property(JSContactProperty::CalendarScale) => {
                let Value::Element(JSContactValue::CalendarScale(scale)) = value else {
                    return None;
                };
                calendar_scale = Some(scale.clone());
            }
            Key::Property(JSContactProperty::Utc) => {
                if let Value::Element(JSContactValue::Timestamp(timestamp)) = value {
                    return Some((PartialDateTime::from_utc_timestamp(*timestamp), None));
                }
            }
            _ => {}
        }
    }

    if date.year.is_some() || date.month.is_some() || date.day.is_some() {
        Some((date, calendar_scale))
    } else {
        None
    }
}

/// The members of an Anniversary "date" that [`convert_anniversary`] left out
/// of the date it converted it to.
pub(super) fn unconverted_date_members<'x, I, B>(
    date: Value<'x, JSContactProperty<I>, JSContactValue<I, B>>,
) -> impl Iterator<Item = Member<'x, I, B>>
where
    I: JSContactId,
    B: JSContactId,
{
    let is_utc = matches!(
        date.as_object_and_get(&Key::Property(JSContactProperty::Utc)),
        Some(Value::Element(JSContactValue::Timestamp(_)))
    );
    date.into_expanded_object()
        .filter(move |(key, value)| match key {
            _ if matches!(value, Value::Null) => false,
            Key::Property(JSContactProperty::Type) => false,
            Key::Property(JSContactProperty::Utc) => !is_utc,
            Key::Property(
                JSContactProperty::Day
                | JSContactProperty::Month
                | JSContactProperty::Year
                | JSContactProperty::CalendarScale,
            ) => is_utc,
            _ => true,
        })
}

/// A member of an object.
type Member<'x, I, B> = (
    Key<'x, JSContactProperty<I>>,
    Value<'x, JSContactProperty<I>, JSContactValue<I, B>>,
);

/// Whether the value is a set: an object whose members are all `true`. The
/// conversion of a set reads only those members, so any other value is to be
/// carried as JSPROP as well.
pub(super) fn is_set<I, B>(value: &Value<'_, JSContactProperty<I>, JSContactValue<I, B>>) -> bool
where
    I: JSContactId,
    B: JSContactId,
{
    value.as_object().is_some_and(|set| {
        set.iter()
            .all(|(_, value)| matches!(value, Value::Bool(true)))
    })
}

pub(super) fn convert_types<I, B>(
    value: Value<'_, JSContactProperty<I>, JSContactValue<I, B>>,
    is_context: bool,
) -> Option<Vec<IanaType<VCardType, String>>>
where
    I: JSContactId,
    B: JSContactId,
{
    let mut types = Vec::new();
    for typ in value.into_expanded_boolean_set() {
        let typ = typ.to_cow();
        match VCardType::parse(typ.as_ref().as_bytes()) {
            Some(typ) => types.push(IanaType::Iana(typ)),
            None => {
                if is_context && typ.eq_ignore_ascii_case("private") {
                    types.push(IanaType::Iana(VCardType::Home));
                } else if !is_context && typ.eq_ignore_ascii_case("mobile") {
                    types.push(IanaType::Iana(VCardType::Cell));
                } else {
                    types.push(IanaType::Other(typ.to_ascii_uppercase()));
                }
            }
        }
    }
    if !types.is_empty() { Some(types) } else { None }
}

pub(super) fn map_kind<T, I, B>(
    value: &Value<'_, JSContactProperty<I>, JSContactValue<I, B>>,
    types: impl IntoIterator<Item = (JSContactKind, T)>,
) -> Option<T>
where
    I: JSContactId,
    B: JSContactId,
{
    value
        .as_object()
        .and_then(|obj| obj.get(&Key::Property(JSContactProperty::Kind)))
        .and_then(|v| match v {
            Value::Element(JSContactValue::Kind(kind)) => {
                types.into_iter().find_map(|(js_kind, vcard_property)| {
                    if js_kind == *kind {
                        Some(vcard_property)
                    } else {
                        None
                    }
                })
            }

            _ => None,
        })
}

impl<'x, I, B> TryFrom<Value<'x, JSContactProperty<I>, JSContactValue<I, B>>>
    for IanaType<VCardPhonetic, String>
where
    I: JSContactId,
    B: JSContactId,
{
    /// The value, which is not text.
    type Error = Value<'x, JSContactProperty<I>, JSContactValue<I, B>>;
    fn try_from(
        value: Value<'x, JSContactProperty<I>, JSContactValue<I, B>>,
    ) -> Result<Self, Self::Error> {
        match value {
            Value::Element(JSContactValue::PhoneticSystem(system)) => {
                Ok(IanaType::Iana(system.into()))
            }
            Value::Str(text) => match VCardPhonetic::parse(text.as_ref().as_bytes()) {
                Some(phonetic) => Ok(IanaType::Iana(phonetic)),
                None => Ok(IanaType::Other(text.to_ascii_uppercase())),
            },
            value => Err(value),
        }
    }
}

impl<'x, I, B> TryFrom<Value<'x, JSContactProperty<I>, JSContactValue<I, B>>>
    for IanaType<VCardLevel, String>
where
    I: JSContactId,
    B: JSContactId,
{
    /// The value, which is not text.
    type Error = Value<'x, JSContactProperty<I>, JSContactValue<I, B>>;

    fn try_from(
        value: Value<'x, JSContactProperty<I>, JSContactValue<I, B>>,
    ) -> Result<Self, Self::Error> {
        match value {
            Value::Element(JSContactValue::Level(level)) => Ok(IanaType::Iana(level.into())),
            Value::Str(text) => match VCardLevel::parse(text.as_ref().as_bytes()) {
                Some(level) => Ok(IanaType::Iana(level)),
                None => Ok(IanaType::Other(text.to_ascii_uppercase())),
            },
            value => Err(value),
        }
    }
}

pub(super) fn find_text_param<'x, I, B>(
    value: &'x Value<'x, JSContactProperty<I>, JSContactValue<I, B>>,
    name: &str,
) -> Option<Cow<'x, str>>
where
    I: JSContactId,
    B: JSContactId,
{
    value
        .as_object()
        .and_then(|obj| obj.get(&Key::Property(JSContactProperty::Parameters)))
        .and_then(|obj| obj.as_object())
        .and_then(|obj| obj.get_ignore_case(name))
        .and_then(|obj| obj.as_str())
}
