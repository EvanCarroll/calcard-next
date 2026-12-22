/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The `iCalendar` member of a JSCalendar object: what the conversion from
//! iCalendar recorded so that the conversion back restores it
//! (draft-ietf-calext-jscalendar-icalendar).

use super::{JSKey, JSMap, JSValue};
use crate::json::{JsonPointer, JsonPointerItem, Key, Value};
use crate::{
    common::{
        IanaParse,
        jcal::{
            converted::{ConvertedIndex, Part, PointerKey, pointer_key},
            decode::{add_jcal_params, entry_from_jcal},
        },
    },
    icalendar::*,
    jscalendar::{JSCalendarDateTime, JSCalendarId, JSCalendarProperty},
};
use std::cmp::Ordering;

/// The `iCalendar` member of an object (an ICalComponent).
pub(super) struct ICalComponent<'x, I: JSCalendarId, B: JSCalendarId> {
    /// `name`: the name of the component the object was converted from.
    pub(super) name: ICalendarComponentType,
    /// `convertedProperties`: for the pointer of a member, as its keys, the
    /// name and parameters of the property it was converted from.
    converted: ConvertedIndex<ConvertedKey<'x, I>, JSValue<'x, I, B>>,
    /// `properties`: the properties that were not converted, as jCal.
    properties: Vec<JSValue<'x, I, B>>,
    /// `components`: the components that were not converted, as jCal.
    components: Vec<JSValue<'x, I, B>>,
}

impl<'x, I: JSCalendarId, B: JSCalendarId> ICalComponent<'x, I, B> {
    /// Takes the `iCalendar` member out of `object`. The member stays, as
    /// an empty object.
    pub(super) fn take_from(object: &mut JSMap<'x, I, B>) -> Option<Self> {
        for (property, value) in object.as_mut_vec() {
            if let (Key::Property(JSCalendarProperty::ICalendar), Value::Object(obj)) =
                (property, value)
            {
                return Self::from_members(std::mem::take(obj.as_mut_vec()));
            }
        }

        None
    }

    /// The ICalComponent with `members`, unless it has nothing to restore.
    pub(super) fn from_members(members: Vec<(JSKey<'x, I>, JSValue<'x, I, B>)>) -> Option<Self> {
        let mut component = ICalComponent {
            name: ICalendarComponentType::Other(String::new()),
            converted: ConvertedIndex::default(),
            properties: Vec::new(),
            components: Vec::new(),
        };
        let mut has_name = false;
        for (member, value) in members {
            match (member, value) {
                (Key::Property(JSCalendarProperty::ConvertedProperties), Value::Object(obj)) => {
                    component.converted = ConvertedIndex::default();
                    component.converted.extend(obj.into_vec().into_iter().map(
                        |(pointer, value)| {
                            // A null is nothing to restore.
                            let value = (!matches!(value, Value::Null)).then_some(value);
                            (pointer_keys(pointer), value)
                        },
                    ));
                }
                (Key::Property(JSCalendarProperty::Properties), Value::Array(array)) => {
                    component.properties = array;
                }
                (Key::Property(JSCalendarProperty::Components), Value::Array(array)) => {
                    component.components = array;
                }
                (Key::Property(JSCalendarProperty::Name), Value::Str(text)) => {
                    component.name =
                        ICalendarComponentType::parse(text.as_bytes()).unwrap_or_else(|| {
                            ICalendarComponentType::Other(text.to_ascii_uppercase())
                        });
                    has_name = true;
                }
                _ => {}
            }
        }

        (!component.properties.is_empty()
            || !component.components.is_empty()
            || has_name
            || !component.converted.is_empty())
        .then_some(component)
    }

    /// Whether `convertedProperties` has an entry, restored or not, for
    /// what `path` names or something in it.
    pub(super) fn has_converted(&self, path: &[JSCalendarProperty<I>]) -> bool {
        self.converted.has_under(path.iter().map(Part::Property))
    }

    /// Removes and returns the first entry of `convertedProperties` that
    /// was not restored yet whose pointer starts with `path` and then `id`,
    /// if one is given.
    fn take_converted(
        &mut self,
        path: &[JSCalendarProperty<I>],
        id: Option<&str>,
    ) -> Option<JSValue<'x, I, B>> {
        self.converted.take_under(
            path.iter().map(Part::Property).chain(id.map(Part::Text)),
            |_| false,
        )
    }

    /// Adds the properties and components that were not converted to
    /// `component`, the component the object converted to.
    pub(super) fn restore_unconverted(
        self,
        mut component: ICalendarComponent,
        ical: &mut ICalendar,
    ) -> ICalendarComponent {
        if !self.properties.is_empty() {
            component
                .entries
                .extend(self.properties.into_iter().filter_map(entry_from_jcal));
        }
        if !self.components.is_empty() {
            let mut jcal_components = self.components.into_iter();
            let mut stack = Vec::new();

            loop {
                if let Some(jcal_component) = jcal_components.next() {
                    let Some(items) = jcal_component.into_array() else {
                        continue;
                    };
                    let mut items = items.into_iter();

                    if let (
                        Some(Value::Str(name)),
                        Some(Value::Array(properties)),
                        Some(Value::Array(child_components)),
                    ) = (items.next(), items.next(), items.next())
                    {
                        // Process the component
                        let mut sub_component = ICalendarComponent::new(
                            ICalendarComponentType::parse(name.as_bytes()).unwrap_or_else(|| {
                                ICalendarComponentType::Other(name.to_ascii_uppercase())
                            }),
                        );
                        sub_component
                            .entries
                            .extend(properties.into_iter().filter_map(entry_from_jcal));
                        if !child_components.is_empty() {
                            stack.push((jcal_components, component));
                            jcal_components = child_components.into_iter();
                            component = sub_component;
                        } else {
                            component
                                .component_ids
                                .push(ical.push_component(sub_component));
                        }
                    }
                } else if let Some((next_components, mut parent_component)) = stack.pop() {
                    parent_component
                        .component_ids
                        .push(ical.push_component(component));
                    jcal_components = next_components;
                    component = parent_component;
                } else {
                    break;
                }
            }
        }

        component
    }

    /// Removes the CLASS properties that were not converted, except the
    /// first with a value iCalendar does not define if `keep_unknown`, and
    /// returns whether it kept one.
    pub(super) fn retain_class_property(&mut self, keep_unknown: bool) -> bool {
        let mut has_class = false;
        self.properties.retain(|property| {
            let Some([Value::Str(name), _, _, value, ..]) = property.as_array() else {
                return true;
            };
            if ICalendarProperty::parse(name.as_bytes()) != Some(ICalendarProperty::Class) {
                return true;
            }
            let keep = keep_unknown
                && !has_class
                && matches!(value, Value::Str(value)
                    if ICalendarClassification::parse(value.as_bytes()).is_none());
            has_class |= keep;
            keep
        });
        has_class
    }
}

/// A key of a pointer in `convertedProperties`, as it is sorted and
/// searched: by its text, and after those the date-times, such as the key of
/// a recurrence override, by their value. The text of a date-time is not
/// written to compare it.
#[derive(PartialEq, Eq)]
enum ConvertedKey<'x, I: JSCalendarId> {
    Text(JSKey<'x, I>),
    DateTime(JSCalendarDateTime),
}

impl<I: JSCalendarId> Ord for ConvertedKey<'_, I> {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (ConvertedKey::Text(a), ConvertedKey::Text(b)) => a.cmp(b),
            (ConvertedKey::DateTime(a), ConvertedKey::DateTime(b)) => a.cmp(b),
            (ConvertedKey::Text(_), ConvertedKey::DateTime(_)) => Ordering::Less,
            (ConvertedKey::DateTime(_), ConvertedKey::Text(_)) => Ordering::Greater,
        }
    }
}

impl<I: JSCalendarId> PartialOrd for ConvertedKey<'_, I> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<I: JSCalendarId> PointerKey<JSCalendarProperty<I>> for ConvertedKey<'_, I> {
    fn cmp_property(&self, item: &JSCalendarProperty<I>) -> Ordering {
        match (self, item) {
            (ConvertedKey::DateTime(a), JSCalendarProperty::DateTime(b)) => a.cmp(b),
            (ConvertedKey::DateTime(_), _) => Ordering::Greater,
            (ConvertedKey::Text(_), JSCalendarProperty::DateTime(_)) => Ordering::Less,
            (ConvertedKey::Text(key), item) => key.cmp_property(item),
        }
    }

    fn cmp_text(&self, id: &str) -> Ordering {
        match self {
            ConvertedKey::Text(key) => key.cmp_text(id),
            ConvertedKey::DateTime(_) => Ordering::Greater,
        }
    }

    fn is_property(&self, item: &JSCalendarProperty<I>) -> bool {
        match (self, item) {
            (ConvertedKey::Text(key), item) => key.is_property(item),
            (ConvertedKey::DateTime(a), JSCalendarProperty::DateTime(b)) => a == b,
            _ => false,
        }
    }
}

/// The keys of the pointer that is a key of `convertedProperties`. A key
/// with an escaped `/`, such as an id that is a URI, is one key.
fn pointer_keys<I: JSCalendarId>(pointer: JSKey<'_, I>) -> Vec<ConvertedKey<'_, I>> {
    let pointer = match pointer {
        Key::Property(JSCalendarProperty::Pointer(pointer)) => pointer,
        _ => JsonPointer::parse(pointer.to_cow().as_ref()),
    };

    pointer
        .into_iter()
        .filter_map(|item| match item {
            JsonPointerItem::Key(Key::Property(JSCalendarProperty::DateTime(dt))) => {
                Some(ConvertedKey::DateTime(dt))
            }
            item => pointer_key(item).map(ConvertedKey::Text),
        })
        .collect()
}

impl ICalendarEntry {
    /// Restores the name and parameters that `convertedProperties` has for
    /// the member at `path`, which this property is converted from.
    pub(super) fn restore_converted<I: JSCalendarId, B: JSCalendarId>(
        self,
        path: &[JSCalendarProperty<I>],
        component: &mut Option<ICalComponent<'_, I, B>>,
    ) -> Self {
        self.restore_converted_with_id(path, component, None)
    }

    /// As [`ICalendarEntry::restore_converted`], for the object `id` of the
    /// map at `path`. Without `id` it is the `JSID` of this property, and
    /// for a `RELATED-TO` it is always its value.
    pub(super) fn restore_converted_with_id<I: JSCalendarId, B: JSCalendarId>(
        mut self,
        path: &[JSCalendarProperty<I>],
        component: &mut Option<ICalComponent<'_, I, B>>,
        id: Option<&str>,
    ) -> Self {
        let Some(component) = component
            .as_mut()
            .filter(|component| !component.converted.is_exhausted())
        else {
            return self;
        };

        let id = if matches!(self.name, ICalendarProperty::RelatedTo) {
            self.values.first().and_then(|v| v.as_text())
        } else {
            id.or_else(|| self.jsid())
        };
        if let Some(converted) = component.take_converted(path, id) {
            self.set_converted(converted);
        }

        // Update binary contents
        if self
            .parameter(&ICalendarParameterName::Value)
            .is_some_and(|v| {
                matches!(
                    v,
                    ICalendarParameterValue::Value(ICalendarValueType::Binary)
                )
            })
            && let Some(ICalendarValue::Uri(Uri::Data(data))) = self.values.first_mut()
        {
            let bin = ICalendarValue::Binary(std::mem::take(&mut data.data));
            if let Some(content_type) = data.content_type.take()
                && !self.has_parameter(&ICalendarParameterName::Fmttype)
            {
                self.params.push(ICalendarParameter::fmttype(content_type));
            }
            self.values[0] = bin;
        }

        self
    }

    /// Sets the name and adds the parameters of an entry of
    /// `convertedProperties`.
    fn set_converted<I: JSCalendarId, B: JSCalendarId>(&mut self, converted: JSValue<'_, I, B>) {
        for (key, value) in converted.into_expanded_object() {
            match key {
                Key::Property(JSCalendarProperty::Name) => {
                    if let Some(name) = value.into_string() {
                        self.name = ICalendarProperty::parse(name.as_bytes())
                            .unwrap_or(ICalendarProperty::Other(name.to_ascii_uppercase()));
                    }
                }
                Key::Property(JSCalendarProperty::Parameters) => {
                    add_jcal_params(self, value);
                }
                _ => {}
            }
        }
    }
}
