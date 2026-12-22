/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The object a component converts to: its members as the properties set
//! them, and the object built from them once all have.

use crate::{
    common::{
        jcal::encode::entry_to_jcal,
        jsprop::{apply_jsprops, with_object},
        jstype,
        timezone::{TzTimestamp, ZonedTz},
    },
    diagnostic::{Diagnostic, DiagnosticKind, Location},
    icalendar::{ICalendarComponentType, ICalendarEntry, ICalendarParameterName},
    jscalendar::{
        JSCalendarDateTime, JSCalendarId, JSCalendarPrivacy, JSCalendarProperty, JSCalendarType,
        JSCalendarValue,
        import::{
            ComponentConverter, ConvertedTo, EntryState, JSKey, JSMap, JSValue, Outcome, State,
            params::ExtractParams,
        },
        uuid5,
        validate::CalendarSchema,
    },
    json::{JsonPointer, JsonPointerItem, Key, Map, Value},
};
use std::str::FromStr;

/// The most JSPROP entries that are tried one after the other when the
/// object is not valid with all of them.
const MAX_RETRIED: usize = 64;

/// Adds `entry` to the `iCalendar/properties` of the object `obj`.
fn keep_unconverted<I: JSCalendarId, B: JSCalendarId>(
    obj: &mut JSValue<I, B>,
    entry: ICalendarEntry,
) {
    let Value::Object(obj) = obj else {
        return;
    };
    let Value::Object(ical) = obj.insert_or_get_mut(
        Key::Property(JSCalendarProperty::ICalendar),
        Value::new_object(),
    ) else {
        return;
    };
    if let Value::Array(properties) = ical.insert_or_get_mut(
        Key::Property(JSCalendarProperty::Properties),
        Value::Array(Vec::new()),
    ) {
        properties.push(entry_to_jcal(entry));
    }
}

/// A recurrence id key and its PatchObject.
pub(super) type OverridePatch<I, B> = (JSKey<I>, JSValue<I, B>);

/// The `@type` member of an object.
pub(super) fn type_member<I: JSCalendarId, B: JSCalendarId>(
    object_type: JSCalendarType,
) -> (JSKey<I>, JSValue<I, B>) {
    (
        Key::Property(JSCalendarProperty::Type),
        Value::Element(JSCalendarValue::Type(object_type)),
    )
}

/// A UTCDateTime or LocalDateTime value.
pub(super) fn date_time<I: JSCalendarId, B: JSCalendarId>(
    timestamp: i64,
    is_local: bool,
) -> JSValue<I, B> {
    Value::Element(JSCalendarValue::DateTime(JSCalendarDateTime::new(
        timestamp, is_local,
    )))
}

impl<I: JSCalendarId, B: JSCalendarId> ComponentConverter<'_, I, B> {
    /// Sets `property`, which `entry` converts to.
    pub(super) fn set(
        &mut self,
        entry: &mut EntryState<I>,
        property: JSCalendarProperty<I>,
        value: JSValue<I, B>,
    ) -> Outcome {
        self.state
            .entries
            .insert(Key::Property(property.clone()), value);
        entry.converted_to = Some(ConvertedTo::Property(property));
        Outcome::Recorded
    }
}

impl<I: JSCalendarId, B: JSCalendarId> State<I, B> {
    /// Adds the object `entry` converts to, in the map `collection`: its
    /// `@type`, the `main` property and its value, which the id is derived
    /// from if the entry has no JSID and there is no `default_id`, the
    /// `extra` members, and the parameters in `extract`. A member that is
    /// already set is replaced, or added to if both are objects.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn map_named_entry(
        &mut self,
        entry: &mut EntryState<I>,
        extract: &[ICalendarParameterName],
        collection: JSCalendarProperty<I>,
        main: (JSCalendarProperty<I>, String),
        object_type: JSCalendarType,
        extra: impl IntoIterator<Item = (JSKey<I>, JSValue<I, B>)>,
        default_id: Option<String>,
    ) {
        let (property, value) = main;

        // Obtain or calculate JSID
        let mut parameters = Map::new();
        let js_id = parameters
            .extract_params(&mut entry.entry, extract)
            .or(default_id)
            .unwrap_or_else(|| uuid5(&value));

        // The pointer is recorded with the name or the parameters that are
        // left, which no caller changes after this.
        entry.converted_to = Some(
            if self.include_ical_components && (entry.map_name || !entry.entry.params.is_empty()) {
                ConvertedTo::Pointer(JsonPointer::<JSCalendarProperty<I>>::encode([
                    collection.to_cow().as_ref(),
                    js_id.as_str(),
                    property.to_cow().as_ref(),
                ]))
            } else {
                ConvertedTo::Unrecorded
            },
        );

        let values = [
            (Key::Property(property), Value::Str(value.into())),
            type_member(object_type),
        ]
        .into_iter()
        .chain(extra)
        .chain(parameters.into_vec());
        let Some(object) = self.named_object(collection, js_id) else {
            return;
        };
        with_object(object, |obj| {
            for (key, value) in values {
                match (value, obj.get_mut(&key)) {
                    (Value::Object(new_obj), Some(Value::Object(existing_obj))) => {
                        for (key, value) in new_obj.into_vec() {
                            existing_obj.insert(key, value);
                        }
                    }
                    (value, Some(current_value)) => *current_value = value,
                    (value, None) => obj.insert_unchecked(key, value),
                }
            }
        });
    }

    /// The object with the key `id` in the map `collection`, which is
    /// created if it does not exist, as the map is.
    fn named_object(
        &mut self,
        collection: JSCalendarProperty<I>,
        id: String,
    ) -> Option<&mut JSValue<I, B>> {
        let names = &mut self.names;
        let objects = self
            .entries
            .insert_or_get_mut(Key::Property(collection.clone()), Value::new_object());
        if !matches!(objects, Value::Object(_)) {
            *objects = Value::new_object();
        }
        match objects {
            Value::Object(objects) => names.get_or_insert(&collection, objects, id),
            _ => None,
        }
    }

    /// Adds `value` to the objects of the map `collection`, and returns its
    /// key: `id`, or `k` and its position if there is none; followed by `-`
    /// and its position if the key is taken.
    pub(super) fn insert_named(
        &mut self,
        collection: JSCalendarProperty<I>,
        id: Option<String>,
        value: JSValue<I, B>,
    ) -> String {
        let names = &mut self.names;
        with_object(
            self.entries
                .insert_or_get_mut(Key::Property(collection.clone()), Value::new_object()),
            |objects| names.insert_named(&collection, objects, id, value),
        )
    }

    pub(super) fn insert_recurrence_override(&mut self, key: JSKey<I>, value: JSValue<I, B>) {
        self.with_object(JSCalendarProperty::RecurrenceOverrides, |overrides| {
            overrides.insert(key, value);
        });
    }

    /// Whether the component is a VTODO.
    pub(super) fn is_task(&self) -> bool {
        matches!(self.component_type, ICalendarComponentType::VTodo)
    }

    /// The zone of the series, which is `tz` (see [`named_or_utc`]) if no
    /// property has set it yet.
    ///
    /// [`named_or_utc`]: super::time::named_or_utc
    pub(super) fn set_tz_start_if_unset(&mut self, tz: crate::common::timezone::Tz) {
        if self.tz_start.is_none() {
            self.tz_start = super::time::named_or_utc(tz);
        }
    }

    /// Builds the object from what the properties set.
    ///
    /// A JSPROP whose value cannot be set, because something that is no
    /// object is in its way, is left as a property that did not convert,
    /// and is added to the `report` if there is one. So is one with which
    /// the `@type` of an object would not fit its position
    /// (draft-ietf-calext-jscalendarbis, Section 1.4.3): the object stays
    /// one that converts back.
    pub(super) fn into_object(mut self, report: &mut Option<Vec<Diagnostic>>) -> JSValue<I, B> {
        self.insert_ical_object();
        if self.has_dates {
            self.insert_time_zones();
        }

        // "@type", "uid" and the "version" of a Group lead the object, in that
        // order, whatever the order of the properties of the component. Each
        // is put first, so they are added in reverse.
        let component_type = if self.is_recurrence_instance {
            None
        } else {
            self.component_type.to_jscalendar_type()
        };

        /*
         A Group without a "version" property is version "1.0"
         (draft-ietf-calext-jscalendarbis, Section 3.1.2).
        */
        let version = Key::Property(JSCalendarProperty::Version);
        if component_type == Some(JSCalendarType::Group) && !self.entries.contains_key(&version) {
            self.entries
                .as_mut_vec()
                .insert(0, (version, Value::Str("2.0".into())));
        }

        if let Some(uid) = self.uid {
            insert_first(
                &mut self.entries,
                Key::Property(JSCalendarProperty::Uid),
                Value::Str(uid.into()),
            );
        }

        if let Some(component_type) = component_type {
            let (key, value) = type_member(component_type);
            insert_first(&mut self.entries, key, value);
        }

        let mut obj = Value::Object(self.entries);
        if self.patch_objects.is_empty() {
            return obj;
        }

        // An occurrence has no `@type`: it is of the type of its component.
        let object_type = self.component_type.to_jscalendar_type();
        let mut entries = Vec::with_capacity(self.patch_objects.len());
        let mut values = Vec::with_capacity(self.patch_objects.len());
        for patch in self.patch_objects {
            values.push((patch.pointer, patch.value));
            entries.push((patch.entry, patch.component, patch.index));
        }
        let outcomes = apply_jsprops(
            &mut obj,
            values,
            |obj| {
                object_type.is_none_or(|object_type| {
                    jstype::validate_as::<CalendarSchema<I, B>>(object_type, obj).is_ok()
                })
            },
            MAX_RETRIED,
        );

        for ((entry, component, index), outcome) in entries.into_iter().zip(outcomes) {
            if outcome.is_ok() {
                continue;
            }
            if let Some(report) = report {
                report.push(Diagnostic::new(
                    Location::ICalendar {
                        component,
                        entry: index,
                    },
                    entry.name.as_str(),
                    DiagnosticKind::NotConverted,
                ));
            }
            if self.include_ical_components {
                keep_unconverted(&mut obj, entry);
            }
        }

        obj
    }

    /// Sets the `iCalendar` property: what was recorded of the properties
    /// that converted, and the properties and components that did not.
    fn insert_ical_object(&mut self) {
        let mut ical_obj = Map::from(Vec::new());
        let (converted_properties, properties) = self
            .recorded
            .take_parts(JSCalendarProperty::Parameters, JSCalendarProperty::Name);
        if let Some(converted_properties) = converted_properties {
            ical_obj.insert_unchecked(
                Key::Property(JSCalendarProperty::ConvertedProperties),
                Value::Object(converted_properties),
            );
        }
        if let Some(properties) = properties {
            ical_obj.insert_unchecked(
                Key::Property(JSCalendarProperty::Properties),
                Value::Array(properties),
            );
        }

        if let Some(components) = self.ical_components.take() {
            ical_obj.insert_unchecked(Key::Property(JSCalendarProperty::Components), components);
        }

        if !ical_obj.is_empty() || self.map_component {
            ical_obj.insert_unchecked(
                Key::Property(JSCalendarProperty::Name),
                Value::Str(self.component_type.as_str().to_ascii_lowercase().into()),
            );
            self.entries.insert(
                Key::Property(JSCalendarProperty::ICalendar),
                Value::Object(ical_obj),
            );
        }
    }

    /// Sets `timeZone`, `endTimeZone`, `recurrenceId` and
    /// `recurrenceIdTimeZone`.
    fn insert_time_zones(&mut self) {
        /*
         If a date-time value does not have a timezone, then the timezone is not set
         in JSCalendar.
        */

        // A recurrence instance keeps its own time zone, so that a patch can
        // record an override whose DTSTART is in another zone.
        if let Some(tz) = self.tz_start.and_then(|tz| tz.name()) {
            self.entries
                .insert(Key::Property(JSCalendarProperty::TimeZone), Value::Str(tz));
        }

        if self.tz_end.is_some()
            && self.tz_start.is_some()
            && self.tz_end != self.tz_start
            && let Some(tz) = self.tz_end.and_then(|tz| tz.name())
        {
            self.entries.insert(
                Key::Property(JSCalendarProperty::EndTimeZone),
                Value::Str(tz),
            );
        }

        if let Some(recurrence_id) = self.recurrence_id.take() {
            self.entries.insert(
                Key::Property(JSCalendarProperty::RecurrenceId),
                date_time(
                    recurrence_id
                        .with_tz(self.tz_start.unwrap_or_default())
                        .to_naive_timestamp(),
                    true,
                ),
            );
            if !self.is_recurrence_instance
                && let Some(tz) = recurrence_id.tz().to_resolved().and_then(|tz| tz.name())
            {
                self.entries.insert(
                    Key::Property(JSCalendarProperty::RecurrenceIdTimeZone),
                    Value::Str(tz),
                );
            }
        }
    }

    /// Removes and returns the JSPROP patches of this main component that set a
    /// whole recurrence override (`recurrenceOverrides/<recurrence id>`).
    pub(super) fn take_override_patches(&mut self) -> Vec<OverridePatch<I, B>> {
        let mut taken = Vec::new();
        self.patch_objects.retain_mut(|patch| {
            let value = &mut patch.value;
            let mut items = patch
                .pointer
                .iter()
                .filter(|item| !matches!(item, JsonPointerItem::Root));
            match (items.next(), items.next(), items.next()) {
                (
                    Some(JsonPointerItem::Key(Key::Property(
                        JSCalendarProperty::RecurrenceOverrides,
                    ))),
                    Some(JsonPointerItem::Key(key)),
                    None,
                ) if matches!(value, Value::Object(_)) => {
                    taken.push((key.clone(), std::mem::take(value)));
                    false
                }
                _ => true,
            }
        });
        taken
    }

    /// A state holding an already converted object, so that converting it
    /// again returns the same object.
    pub(super) fn from_object(component_type: ICalendarComponentType, object: JSMap<I, B>) -> Self {
        State {
            component_type,
            entries: object,
            ..Default::default()
        }
    }

    pub(super) fn privacy(&self) -> Option<JSCalendarPrivacy> {
        match self
            .entries
            .get(&Key::Property(JSCalendarProperty::Privacy))?
        {
            Value::Element(JSCalendarValue::Privacy(privacy)) => Some(*privacy),
            _ => Some(JSCalendarPrivacy::Private),
        }
    }

    pub(super) fn raise_privacy(&mut self, privacy: JSCalendarPrivacy) {
        if self.privacy().unwrap_or(JSCalendarPrivacy::Public) < privacy {
            self.entries.insert(
                Key::Property(JSCalendarProperty::Privacy),
                Value::Element(JSCalendarValue::Privacy(privacy)),
            );
            self.patch_objects.retain(|patch| {
                !matches!(
                    patch.pointer.first(),
                    Some(JsonPointerItem::Key(Key::Property(
                        JSCalendarProperty::Privacy
                    )))
                )
            });
        }
    }

    pub(super) fn merge_privacy(&mut self, privacy: JSCalendarPrivacy) {
        let privacy = self
            .privacy()
            .map_or(privacy, |current| current.max(privacy));
        self.entries.insert(
            Key::Property(JSCalendarProperty::Privacy),
            Value::Element(JSCalendarValue::Privacy(privacy)),
        );
    }

    pub(super) fn remove_forbidden_override_patches(&mut self) {
        self.entries.as_mut_vec().retain(|(key, _)| {
            !matches!(key, Key::Property(property) if property.is_forbidden_override_patch())
        });
        self.patch_objects
            .retain(|patch| !JSCalendarProperty::is_forbidden_override_pointer(&patch.pointer));
        self.recorded.retain_converted(|converted_to| {
            !matches!(
                converted_to
                    .split('/')
                    .next()
                    .and_then(|name| JSCalendarProperty::<I>::from_str(name).ok()),
                Some(JSCalendarProperty::RecurrenceOverrides | JSCalendarProperty::RecurrenceRule)
            )
        });
    }

    /// Runs `f` on the object in the property `key`, which is created if it
    /// does not exist.
    #[inline]
    pub(super) fn with_object<R>(
        &mut self,
        key: JSCalendarProperty<I>,
        f: impl FnOnce(&mut JSMap<I, B>) -> R,
    ) -> R {
        with_object(
            self.entries
                .insert_or_get_mut(Key::Property(key), Value::new_object()),
            f,
        )
    }
}

/// Sets the member `key` of `object`, which becomes its first member if it
/// is new.
fn insert_first<I: JSCalendarId, B: JSCalendarId>(
    object: &mut JSMap<I, B>,
    key: JSKey<I>,
    value: JSValue<I, B>,
) {
    match object.get_mut(&key) {
        Some(current) => *current = value,
        None => object.as_mut_vec().insert(0, (key, value)),
    }
}
