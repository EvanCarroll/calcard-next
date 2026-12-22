/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! `JSPROP`: a member that has no iCalendar form is carried as its JSON,
//! with the JSON pointer of the member in `JSPTR`
//! (draft-ietf-calext-jscalendar-icalendar). Also the report of what was
//! carried that way.

use super::{JSKey, JSValue};
use crate::json::JsonPointer;
use crate::{
    common::{
        jsprop::{JsProp, jsprop_entry},
        jstype,
    },
    diagnostic::{Diagnostic, DiagnosticKind, Location},
    icalendar::*,
    jscalendar::{JSCalendarId, JSCalendarProperty, JSCalendarType, validate::CalendarSchema},
};
use std::borrow::Cow;

impl ICalendarComponent {
    /// Adds a `JSPROP` with `value` for the member at `path`, the parts of
    /// its pointer in the object this component converts.
    pub(super) fn insert_jsprop<I: JSCalendarId, B: JSCalendarId>(
        &mut self,
        path: &[Cow<'_, str>],
        value: &JSValue<'_, I, B>,
    ) {
        self.entries.extend(jsprop_entry(
            JsonPointer::<JSCalendarProperty<I>>::encode(path),
            value,
        ));
    }

    /// Adds a `JSPROP` for the member `member` of the object `id` of the map
    /// `collection`, such as `links/<id>/<member>`.
    pub(super) fn insert_nested_jsprop<I: JSCalendarId, B: JSCalendarId>(
        &mut self,
        collection: &JSCalendarProperty<I>,
        id: &JSKey<'_, I>,
        member: &JSKey<'_, I>,
        value: &JSValue<'_, I, B>,
    ) {
        self.insert_jsprop(&[collection.to_cow(), id.to_cow(), member.to_cow()], value);
    }
}

/// The pointer of what `parts` name in the object at `base`.
pub(super) fn child_pointer(base: &str, parts: &[Cow<'_, str>]) -> String {
    let mut pointer =
        String::with_capacity(base.len() + parts.iter().map(|part| part.len() + 1).sum::<usize>());
    pointer.push_str(base);
    JsonPointer::<JSCalendarProperty<String>>::encode_into(&mut pointer, parts);
    pointer
}

/// A [`DiagnosticKind::NotConverted`] for each `JSPROP` of `ical`, at the
/// pointer of its object and its `JSPTR`. A lone Event or Task was converted
/// as the only entry of a Group, so its pointers are rebased on it.
pub(super) fn not_converted<I: JSCalendarId, B: JSCalendarId>(
    ical: &ICalendar,
    sources: Vec<(u32, String)>,
    wrapped: bool,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for (component, pointer) in sources {
        let Some(entries) = ical.components.get(component as usize).map(|c| &c.entries) else {
            continue;
        };
        for jsptr in entries.iter().filter_map(JsProp::jsptr) {
            let full = if pointer.is_empty() {
                Cow::Borrowed(jsptr)
            } else {
                Cow::Owned(format!("{pointer}/{jsptr}"))
            };
            let full = match full.strip_prefix("entries/0") {
                Some(rest) if wrapped => rest.strip_prefix('/').unwrap_or(rest).to_string(),
                _ => full.into_owned(),
            };
            let property = jstype::property_name::<CalendarSchema<I, B>>(
                if wrapped {
                    JSCalendarType::Event
                } else {
                    JSCalendarType::Group
                },
                &full,
            );
            diagnostics.push(Diagnostic::new(
                Location::Json(full),
                property,
                DiagnosticKind::NotConverted,
            ));
        }
    }
    diagnostics
}
