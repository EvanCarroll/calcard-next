/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! jCal and jCard to the native format: the properties and parameters that
//! a JSCalendar or JSContact object kept, back as entries.

use super::{JCalEntry, JCalValues, ParamValue};
use crate::{
    common::{IanaParse, IanaType},
    json::{Element, Property, Value},
};

/// The entry of a jCal property: an array of its name, parameters, value
/// type and value or values. `None` if it is not one, or if its only value
/// has no native form.
pub(crate) fn entry_from_jcal<T, P, E>(property: Value<'_, P, E>) -> Option<T>
where
    T: JCalValues<P, E>,
    P: Property,
    E: Element<Property = P>,
{
    let mut property = property.into_array()?.into_iter();
    let mut entry = T::with_jcal_name(&property.next()?.into_string()?);
    let params = property.next()?;
    let value_type = property.next()?.into_string()?;
    let value_type = match T::ValueType::parse(value_type.as_bytes()) {
        Some(value_type) => IanaType::Iana(value_type),
        None => IanaType::Other(value_type.to_ascii_uppercase()),
    };

    let (read_as, is_default) = entry.read_as(&value_type);
    let values = match property.next()? {
        // A value that has no native form is left out.
        Value::Array(values) => values
            .into_iter()
            .filter_map(|value| T::read_value(value, &read_as).ok())
            .collect(),
        value => vec![T::read_value(value, &read_as).ok()?],
    };

    add_jcal_params(&mut entry, params);
    entry.set_values(values);
    if !is_default {
        entry.add_value_type(value_type);
    }
    Some(entry)
}

/// Adds the parameters of a jCal parameters object to `entry`. A parameter
/// has one value or an array of them.
pub(crate) fn add_jcal_params<T, P, E>(entry: &mut T, params: Value<'_, P, E>)
where
    T: JCalEntry,
    P: Property,
    E: Element<Property = P>,
{
    for (key, value) in params.into_expanded_object() {
        let (values, value) = match value {
            Value::Array(values) => (values, None),
            value => (Vec::new(), Some(value)),
        };
        let mut values = values
            .into_iter()
            .chain(value)
            .filter_map(ParamValue::try_from_value)
            .peekable();
        if values.peek().is_none() {
            continue;
        }

        let key = key.to_cow();
        match T::parse_param_name(&key) {
            Some(name) => {
                for value in values {
                    entry.add_param(&name, value);
                }
            }
            None => {
                let name = key.to_ascii_uppercase();
                for value in values {
                    entry.add_other_param(name.clone(), value.into_string().into_owned());
                }
            }
        }
    }
}
