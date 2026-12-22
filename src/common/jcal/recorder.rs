/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! What a conversion from the native format records so that the conversion
//! back restores it: for a property that converted, under the JSON pointer
//! of what it converted to in `convertedProperties`, the parameters that
//! did not convert with it and its name if the pointer does not imply it;
//! and each property that did not convert, whole, as jCal in `properties`
//! (RFC 9555, Section 2.15; draft-ietf-calext-jscalendar-icalendar).

use super::{
    JCalEntry, JCalValues,
    encode::{JCalParams, entry_to_jcal},
};
use crate::json::{Element, Key, Map, Property, Value};
use ahash::AHashMap;
use std::collections::hash_map::Entry;

/// The `convertedProperties` object and the `properties` array.
pub(crate) type Recorded<P, E> = (
    Option<Map<'static, P, E>>,
    Option<Vec<Value<'static, P, E>>>,
);

/// The `convertedProperties` and `properties` of one object.
pub(crate) struct Recorder<T: JCalEntry, P: Property, E: Element> {
    /// By the pointer of what each property converted to. Looked up for
    /// every property, so hashed; written out in the order of
    /// [`ConvertedProperty::order`].
    converted: AHashMap<String, ConvertedProperty<T, P, E>>,
    /// The number of converted properties recorded so far.
    converted_count: u32,
    /// The properties that did not convert, as jCal.
    properties: Vec<Value<'static, P, E>>,
}

struct ConvertedProperty<T: JCalEntry, P: Property, E: Element> {
    /// The name of the property, in lower case, if it is recorded.
    name: Option<String>,
    params: JCalParams<T, P, E>,
    /// The position among the converted properties, in the order they were
    /// first recorded.
    order: u32,
}

impl<T: JCalEntry, P: Property, E: Element> Default for Recorder<T, P, E> {
    fn default() -> Self {
        Self {
            converted: AHashMap::new(),
            converted_count: 0,
            properties: Vec::new(),
        }
    }
}

impl<T, P, E> Recorder<T, P, E>
where
    T: JCalValues<P, E>,
    P: Property,
    E: Element<Property = P>,
{
    /// Records an entry that did not convert.
    pub(crate) fn record_unconverted(&mut self, entry: T) {
        self.properties.push(entry_to_jcal(entry));
    }

    /// Records what is left of an entry that converted to what `pointer`
    /// names: its parameters, and its name with `map_name`. Entries that
    /// converted to the same thing share a record, which keeps the name and
    /// the `VALUE` of the first.
    pub(crate) fn record_converted(&mut self, pointer: String, mut entry: T, map_name: bool) {
        let mut value_type = None;

        match self.converted.entry(pointer) {
            Entry::Occupied(mut converted) => {
                converted
                    .get_mut()
                    .params
                    .extend(&mut entry, &mut value_type);
            }
            Entry::Vacant(converted) => {
                let mut params = JCalParams::default();
                params.extend(&mut entry, &mut value_type);
                if let Some(value_type) = value_type {
                    params.set(T::value_param_name(), Value::Str(value_type.into_string()));
                }
                if !params.is_empty() || map_name {
                    converted.insert(ConvertedProperty {
                        name: map_name.then(|| entry.jcal_name().to_ascii_lowercase()),
                        params,
                        order: self.converted_count,
                    });
                    self.converted_count += 1;
                }
            }
        }
    }

    /// Records the name and `params` of a property for what `pointer`
    /// names, unless something is recorded for it already.
    pub(crate) fn record_named(
        &mut self,
        pointer: String,
        name: &str,
        params: JCalParams<T, P, E>,
    ) {
        if let Entry::Vacant(converted) = self.converted.entry(pointer) {
            converted.insert(ConvertedProperty {
                name: Some(name.to_ascii_lowercase()),
                params,
                order: self.converted_count,
            });
            self.converted_count += 1;
        }
    }

    /// Keeps the converted properties whose pointer `keep` accepts.
    pub(crate) fn retain_converted(&mut self, mut keep: impl FnMut(&str) -> bool) {
        self.converted.retain(|pointer, _| keep(pointer));
    }

    /// The `convertedProperties` object, in the order the properties were
    /// converted, with the members `parameters` and `name` in each record,
    /// and the `properties` array. Each is `None` if there is nothing in it.
    /// Nothing is recorded after this.
    pub(crate) fn take_parts(&mut self, parameters: P, name: P) -> Recorded<P, E> {
        let converted = (!self.converted.is_empty()).then(|| {
            let mut records = self.converted.drain().collect::<Vec<_>>();
            records.sort_unstable_by_key(|(_, record)| record.order);

            records
                .into_iter()
                .map(|(pointer, record)| {
                    let mut object = Map::with_capacity(2);
                    if let Some(params) = record.params.into_object() {
                        object.insert_unchecked(
                            Key::Property(parameters.clone()),
                            Value::Object(params),
                        );
                    }
                    if let Some(property_name) = record.name {
                        object.insert_unchecked(
                            Key::Property(name.clone()),
                            Value::Str(property_name.into()),
                        );
                    }
                    (Key::Owned(pointer), Value::Object(object))
                })
                .collect::<Map<'static, P, E>>()
        });

        let properties = std::mem::take(&mut self.properties);
        (converted, (!properties.is_empty()).then_some(properties))
    }
}
