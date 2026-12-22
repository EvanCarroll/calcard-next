/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! What is recorded of a property once it has converted: under the pointer
//! of what it converted to in `iCalendar/convertedProperties`, the
//! parameters that did not convert with it, and its name if the pointer
//! does not imply it. A property that did not convert is recorded whole, as
//! jCal, in `iCalendar/properties`.

use crate::{
    common::IanaString,
    icalendar::{ICalendarEntry, ICalendarParameterName, ICalendarProperty, ICalendarValueType},
    jscalendar::{
        JSCalendarId, JSCalendarProperty,
        import::{ConvertedTo, EntryState, ICalendarParams, State},
    },
    json::{JsonPointer, Value},
};

impl<I: JSCalendarId> EntryState<I> {
    pub(super) fn new(entry: ICalendarEntry) -> Self {
        Self {
            entry,
            converted_to: None,
            map_name: false,
        }
    }
}

impl<I: JSCalendarId, B: JSCalendarId> State<I, B> {
    /// What a property converted to, at the JSON pointer of `segments`. The
    /// pointer is not written if nothing is recorded.
    pub(super) fn converted_to_pointer(&self, segments: [&str; 2]) -> ConvertedTo<I> {
        if self.include_ical_components {
            ConvertedTo::Pointer(JsonPointer::<JSCalendarProperty<I>>::encode(segments))
        } else {
            ConvertedTo::Unrecorded
        }
    }

    /// Records that the recurrence override at `converted_to` came from an
    /// RDATE period, for each period of the property after its first.
    pub(super) fn record_rdate_period(&mut self, converted_to: String) {
        let mut params = ICalendarParams::default();
        params.set(
            ICalendarParameterName::Value,
            Value::Str(ICalendarValueType::Period.as_str().into()),
        );
        self.recorded
            .record_named(converted_to, ICalendarProperty::Rdate.as_str(), params);
    }

    /// Records a property after its conversion.
    pub(super) fn record(&mut self, mut entry: EntryState<I>) {
        if !self.include_ical_components {
            return;
        }
        let Some(converted_to) = entry.converted_to.take() else {
            self.recorded.record_unconverted(entry.entry);
            return;
        };
        if !entry.map_name && entry.entry.params.is_empty() {
            return;
        }
        let converted_to = match converted_to {
            ConvertedTo::Property(property) => {
                JsonPointer::<JSCalendarProperty<I>>::encode([property.to_cow()])
            }
            ConvertedTo::Pointer(pointer) => pointer,
            ConvertedTo::Unrecorded => return,
        };
        self.recorded
            .record_converted(converted_to, entry.entry, entry.map_name);
    }
}
