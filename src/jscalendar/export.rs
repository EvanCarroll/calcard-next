/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The conversion of JSCalendar to iCalendar
//! (draft-ietf-calext-jscalendar-icalendar).
//!
//! `convert` holds the entry points and the conversion of one Group, Event
//! or Task: a `convert::Context` is filled from the members of the object,
//! by the functions in `properties` and, for the members that are maps of
//! objects, `participants`, `alerts`, `locations`, `links` and
//! `overrides`. What the object keeps of the iCalendar data it was once
//! converted from, in its `iCalendar` member, is read by `ical_component`
//! and, for its jCal, `crate::common::jcal`. A member without an iCalendar form is carried in a `JSPROP`
//! (`jsprop`).

use crate::{
    common::timezone::Tz,
    icalendar::{ICalendar, ICalendarComponent, ICalendarComponentType},
    jscalendar::JSCalendarId,
};
use jiff::ZonedDateTime;

mod alerts;
mod convert;
mod ical_component;
mod jsprop;
mod links;
mod locations;
mod overrides;
mod participants;
mod properties;
mod time;

use super::{JSKey, JSMap, JSValue};

/// A Group, Event or Task to convert to a component, and what it has from
/// the object it is in.
struct Input<'x, I: JSCalendarId, B: JSCalendarId> {
    members: JSMap<'x, I, B>,
    /// The type of the component, unless `@type` says another.
    default_component_type: ICalendarComponentType,
    /// The JSON pointer of the object, when the conversion reports what it
    /// did not convert.
    pointer: Option<String>,
    // The rest is set for an occurrence, from its series.
    uid: Option<&'x str>,
    tz: Option<Tz>,
    tz_end: Option<Tz>,
    tz_rid: Option<Tz>,
    recurrence_id: Option<ZonedDateTime>,
    is_date: bool,
}

impl<'x, I: JSCalendarId, B: JSCalendarId> Input<'x, I, B> {
    /// The topmost Group.
    fn group(members: JSMap<'x, I, B>, pointer: Option<String>) -> Self {
        Self::new(members, ICalendarComponentType::VCalendar, pointer)
    }

    /// An entry of a Group.
    fn entry(members: JSMap<'x, I, B>, pointer: Option<String>) -> Self {
        Self::new(members, ICalendarComponentType::VEvent, pointer)
    }

    fn new(
        members: JSMap<'x, I, B>,
        default_component_type: ICalendarComponentType,
        pointer: Option<String>,
    ) -> Self {
        Input {
            members,
            default_component_type,
            pointer,
            uid: None,
            tz: None,
            tz_end: None,
            tz_rid: None,
            recurrence_id: None,
            is_date: false,
        }
    }
}

/// The output components of a conversion and the JSON pointer of the object
/// each was converted from.
type Sources = Option<Vec<(u32, String)>>;

/// The calendar a conversion builds, and the sources of its components when
/// the conversion reports what it did not convert.
struct Output<'a> {
    ical: &'a mut ICalendar,
    sources: &'a mut Sources,
}

impl Output<'_> {
    /// Adds a component converted from the object at `pointer`, and returns
    /// its id.
    fn push(&mut self, component: ICalendarComponent, pointer: Option<String>) -> u32 {
        let id = self.ical.push_component(component);
        self.record(id, pointer);
        id
    }

    /// Records the object an output component was converted from.
    fn record(&mut self, component: u32, pointer: Option<String>) {
        if let (Some(sources), Some(pointer)) = (self.sources.as_mut(), pointer) {
            sources.push((component, pointer));
        }
    }
}
