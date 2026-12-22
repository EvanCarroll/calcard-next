/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The native format to jCal and jCard: what does not convert to
//! JSCalendar or JSContact, kept as the JSON form of the entry.

use super::{JCalEntry, JCalParam, JCalValues};
use crate::{
    common::IanaType,
    json::{Element, Key, Map, Property, Value},
};
use std::borrow::Cow;

/// The values of each jCal parameter, in the order the parameters first
/// appear.
pub(crate) struct JCalParams<T: JCalEntry, P: Property, E: Element>(Vec<ParamValues<T, P, E>>);

/// A parameter and its values.
type ParamValues<T, P, E> = (<T as JCalEntry>::ParamName, Vec<Value<'static, P, E>>);

impl<T: JCalEntry, P: Property, E: Element> Default for JCalParams<T, P, E> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T, P, E> JCalParams<T, P, E>
where
    T: JCalValues<P, E>,
    P: Property,
    E: Element<Property = P>,
{
    /// Takes the parameters, and the group if it has one, of `entry`. A
    /// `VALUE` that is not the default one of the property is returned in
    /// `value_type` instead.
    pub(crate) fn extend(
        &mut self,
        entry: &mut T,
        value_type: &mut Option<IanaType<T::ValueType, String>>,
    ) {
        if !entry.has_jcal_params() {
            return;
        }
        let default_type = entry.default_value_type();

        for param in entry.take_params() {
            match T::write_param(param) {
                JCalParam::ValueType(found) => {
                    if let Some(found) =
                        found.filter(|found| !found.is_iana_and(|found| found == &default_type))
                    {
                        *value_type = Some(found);
                    }
                }
                JCalParam::Value(name, value) => self.values_mut(name).push(value),
                JCalParam::Omitted => {}
            }
        }

        if let Some((name, group)) = entry.take_group() {
            self.set(name, Value::Str(group.into()));
        }
    }

    /// The values of the parameter `name`, which is added after the others
    /// if it is new.
    pub(crate) fn values_mut(&mut self, name: T::ParamName) -> &mut Vec<Value<'static, P, E>> {
        let position = match self.0.iter().position(|(param, _)| param == &name) {
            Some(position) => position,
            None => {
                self.0.push((name, Vec::new()));
                self.0.len() - 1
            }
        };
        &mut self.0[position].1
    }

    /// Sets the only value of the parameter `name`.
    pub(crate) fn set(&mut self, name: T::ParamName, value: Value<'static, P, E>) {
        *self.values_mut(name) = vec![value];
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The jCal parameters object, or `None` if there are no parameters. A
    /// parameter with one value has it as it is, and one with more has an
    /// array of them.
    pub(crate) fn into_object(self) -> Option<Map<'static, P, E>> {
        if self.0.is_empty() {
            return None;
        }
        let mut object = Map::with_capacity(self.0.len());
        for (name, values) in self.0 {
            object.insert_unchecked(
                Key::Owned(T::param_name_text(name).to_ascii_lowercase()),
                one_or_array(values, |value| value),
            );
        }
        Some(object)
    }
}

/// An entry as a jCal property: its name, parameters, value type and value
/// or values.
pub(crate) fn entry_to_jcal<T, P, E>(mut entry: T) -> Value<'static, P, E>
where
    T: JCalValues<P, E>,
    P: Property,
    E: Element<Property = P>,
{
    let mut value_type = None;
    let mut params = JCalParams::<T, P, E>::default();
    params.extend(&mut entry, &mut value_type);

    let name = Value::Str(entry.jcal_name().to_ascii_lowercase().into());
    let values = one_or_array(entry.into_values(), |value| {
        T::write_value(value, value_type.as_ref())
    });
    Value::Array(vec![
        name,
        Value::Object(params.into_object().unwrap_or_default()),
        Value::Str(
            value_type
                .map(|value_type| value_type.into_string())
                .unwrap_or(Cow::Borrowed("unknown")),
        ),
        values,
    ])
}

/// The only one of `values` as `write` writes it, or an array of them if
/// there are none or several.
fn one_or_array<V, P: Property, E: Element>(
    values: Vec<V>,
    mut write: impl FnMut(V) -> Value<'static, P, E>,
) -> Value<'static, P, E> {
    match <[V; 1]>::try_from(values) {
        Ok([value]) => write(value),
        Err(values) => Value::Array(values.into_iter().map(write).collect()),
    }
}
