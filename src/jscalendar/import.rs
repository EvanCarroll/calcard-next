/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! iCalendar to JSCalendar (draft-ietf-calext-jscalendar-icalendar).
//!
//! `convert` holds the entry points and walks the components
//! (`components`). The properties of each component are converted one by
//! one over a `ComponentConverter`: `properties` chooses the function
//! for each, and the functions are grouped by what they convert (`time`,
//! `recurrence`, `participants`, `locations`, `links`, `alerts`).
//! `converted` records what a property converted to, and what did not
//! convert as jCal (`crate::common::jcal`); both end up in the `iCalendar` property that
//! `state` adds when it builds the object.

use crate::json::JsonPointer;
use jiff::ZonedDateTime;

use crate::{
    common::{
        hashed::ObjectKeys,
        jcal::{encode::JCalParams, recorder::Recorder},
        timezone::Tz,
    },
    icalendar::{ICalendarComponentType, ICalendarEntry, ICalendarValue, timezone::TzResolver},
    jscalendar::{JSCalendarId, JSCalendarProperty, JSCalendarValue},
};

mod alerts;
mod components;
mod convert;
mod converted;
mod links;
mod locations;
mod params;
mod participants;
mod properties;
mod recurrence;
mod state;
mod time;
mod values;

/// A key of the object being built.
type JSKey<I> = super::JSKey<'static, I>;
/// A value of the object being built.
type JSValue<I, B> = super::JSValue<'static, I, B>;
/// An object being built.
type JSMap<I, B> = super::JSMap<'static, I, B>;

/// A JSPROP entry to set on the object of its component.
struct JSPatch<I: JSCalendarId, B: JSCalendarId> {
    pointer: JsonPointer<JSCalendarProperty<I>>,
    value: JSValue<I, B>,
    /// The entry, to keep if its value cannot be set.
    entry: ICalendarEntry,
    /// Its component in the calendar, and its index in the component if
    /// what does not convert is reported.
    component: u32,
    index: Option<u32>,
}

/// How [`ICalendar::into_jscalendar_with_options`](crate::icalendar::ICalendar::into_jscalendar_with_options)
/// converts.
#[derive(Debug, Clone, Copy)]
pub struct JSCalendarConversionOptions {
    /// Whether what JSCalendar has no member for is kept in the `iCalendar`
    /// property of each object, so that converting back gives it again. On
    /// by default.
    pub include_ical_components: bool,
    /// Whether to return the first event or task itself and not a Group of
    /// all of them. Off by default.
    pub return_first: bool,
}

/// A component as it converts, and the object it converted to until
/// [`State::into_object`] builds it.
#[derive(Default)]
struct State<I: JSCalendarId, B: JSCalendarId> {
    component_type: ICalendarComponentType,
    /// The members of the converted object, in the order the conversion
    /// first sets them.
    entries: JSMap<I, B>,
    /// What is recorded of the properties, for the `convertedProperties`
    /// and `properties` of the `iCalendar` property.
    recorded: Recorder<ICalendarEntry, JSCalendarProperty<I>, JSCalendarValue<I, B>>,
    ical_components: Option<JSValue<I, B>>,
    /// The keys of the objects in the properties that hold many.
    names: ObjectKeys<JSCalendarProperty<I>>,
    /// The JSPROP values and where each one is set in the built object.
    patch_objects: Vec<JSPatch<I, B>>,
    jsid: Option<String>,
    uid: Option<String>,
    recurrence_id: Option<ZonedDateTime>,
    /// The RECURRENCE-ID as written, and the zone it was written in.
    recurrence_id_written: Option<(crate::common::DateTimeResult, Option<Tz>)>,
    tz_start: Option<Tz>,
    tz_end: Option<Tz>,
    has_dates: bool,
    /// Whether the object records the name of its component, as one whose
    /// properties could also have come from an ATTENDEE or LOCATION property.
    map_component: bool,
    is_recurrence_instance: bool,
    include_ical_components: bool,
}

/// The conversion of the properties of one component: its [`State`] and
/// what one property leaves for the next.
struct ComponentConverter<'a, I: JSCalendarId, B: JSCalendarId> {
    state: State<I, B>,
    tz_resolver: &'a TzResolver<String>,
    /// Whether the component has VLOCATION components.
    has_locations: bool,
    /// The id of the Location that LOCATION converted to, for the GEO that
    /// is its coordinates.
    main_location_id: Option<String>,
    /// DTSTART, which DTEND is measured from.
    start: Option<ZonedDateTime>,
    /// Whether an ATTENDEE has the role of owner.
    has_owner: bool,
    /// The converted VEVENT and VTODO components of a VCALENDAR.
    group_objects: Vec<JSValue<I, B>>,
    /// The component in its calendar, for a report.
    component_id: u32,
}

/// What became of a property.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// It is recorded in the `iCalendar` property: what is left of it if it
    /// converted, or the whole property if it did not.
    Recorded,
    /// It is fully represented by what it converted to.
    Consumed,
    /// It is a JSPROP, kept with its value as the last of the values to
    /// set on the object once it is built.
    Patch,
}

/// The values of a property. The first decides how the property converts,
/// and a URI or binary value is text there.
struct Values {
    first: Option<ICalendarValue>,
    rest: std::vec::IntoIter<ICalendarValue>,
}

/// The values of each jCal parameter, in the order the parameters first
/// appear.
type ICalendarParams<I, B> =
    JCalParams<ICalendarEntry, JSCalendarProperty<I>, JSCalendarValue<I, B>>;

/// A property and what the conversion found out about it.
#[derive(Debug)]
struct EntryState<I: JSCalendarId> {
    entry: ICalendarEntry,
    converted_to: Option<ConvertedTo<I>>,
    /// Whether `convertedProperties` records the name of the property, as
    /// what it converted to could have come from another one.
    map_name: bool,
}

/// What a property converted to: the key of its `convertedProperties`
/// entry. The JSON pointer is only written out if there is something to
/// record under it.
#[derive(Debug)]
enum ConvertedTo<I: JSCalendarId> {
    /// A property of the object.
    Property(JSCalendarProperty<I>),
    /// A JSON pointer of more than one segment.
    Pointer(String),
    /// Something `convertedProperties` has nothing to record for.
    Unrecorded,
}

impl Default for JSCalendarConversionOptions {
    fn default() -> Self {
        Self {
            include_ical_components: true,
            return_first: false,
        }
    }
}

impl JSCalendarConversionOptions {
    pub fn include_ical_components(mut self, include: bool) -> Self {
        self.include_ical_components = include;
        self
    }

    pub fn return_first(mut self, return_first: bool) -> Self {
        self.return_first = return_first;
        self
    }
}
