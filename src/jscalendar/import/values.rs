/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The values of the property being converted.

use crate::{
    common::Data,
    icalendar::{ICalendarValue, Uri},
    jscalendar::import::Values,
};

impl Values {
    pub(super) fn new(values: Vec<ICalendarValue>) -> Self {
        let mut rest = values.into_iter();
        Values {
            first: rest.next().map(ICalendarValue::uri_to_string),
            rest,
        }
    }

    /// All the values, in order.
    pub(super) fn iter(&self) -> impl Iterator<Item = &ICalendarValue> {
        self.first.iter().chain(self.rest.as_slice())
    }

    pub(super) fn into_vec(self) -> Vec<ICalendarValue> {
        self.first.into_iter().chain(self.rest).collect()
    }

    /// Takes the first value if it is text.
    pub(super) fn take_text(&mut self) -> Option<String> {
        match self.first.take() {
            Some(ICalendarValue::Text(text)) => Some(text),
            other => {
                self.first = other;
                None
            }
        }
    }
}

impl ICalendarValue {
    pub(super) fn uri_to_string(self) -> Self {
        match self {
            ICalendarValue::Uri(uri) => ICalendarValue::Text(uri.into_unwrapped_string()),
            ICalendarValue::Binary(data) => ICalendarValue::Text(
                Uri::Data(Data {
                    content_type: None,
                    data,
                })
                .into_unwrapped_string(),
            ),
            other => other,
        }
    }
}
