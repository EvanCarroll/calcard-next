/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The Resources (RFC 9555, Section 2.10 and the calendaring properties of
//! Section 2.7): the Calendars, the scheduling addresses, the keys, the
//! Directories, the Links and the Media, each with a URI as its value.

use super::{
    super::{JsValue, State, values::map_kind},
    named::{common, convert_common, set_text, text},
};
use crate::json::{Key, Value};
use crate::{
    common::Data,
    jscontact::{JSContactId, JSContactKind, JSContactProperty, JSContactValue},
    vcard::{VCardEntry, VCardProperty, VCardValue},
};

/// What every Resource but a Media has next to its "uri".
const RESOURCE: u8 =
    common::PREF | common::CONTEXTS | common::LABEL | common::MEDIA_TYPE | common::KIND;

/// Whether the value is the `kind`.
fn is_kind<I, B>(value: &JsValue<'_, I, B>, kind: JSContactKind) -> bool
where
    I: JSContactId,
    B: JSContactId,
{
    matches!(value, Value::Element(JSContactValue::Kind(value)) if *value == kind)
}

impl<'x, I, B> State<'x, I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Converts "calendars" to FBURL or CALURI, by the kind. A Calendar of
    /// another kind is carried as JSPROP.
    pub(super) fn convert_calendars(&mut self, calendars: JsValue<'x, I, B>) {
        self.convert_named(
            &[JSContactProperty::Calendars],
            calendars,
            |calendar| {
                map_kind(
                    calendar,
                    [
                        (JSContactKind::FreeBusy, VCardProperty::Fburl),
                        (JSContactKind::Calendar, VCardProperty::Caluri),
                    ],
                )
                .map(VCardEntry::new)
            },
            |_, entry, _, key, value| match key {
                Key::Property(JSContactProperty::Uri) => set_text(entry, value),
                _ => convert_common(entry, RESOURCE, key, value),
            },
        );
    }

    /// Converts "schedulingAddresses" to CALADRURI, "cryptoKeys" to KEY and
    /// "links" to URL or, for a Link of the kind "contact", to CONTACT-URI.
    pub(super) fn convert_links(
        &mut self,
        property: JSContactProperty<I>,
        links: JsValue<'x, I, B>,
    ) {
        let vcard_property = match property {
            JSContactProperty::SchedulingAddresses => VCardProperty::Caladruri,
            JSContactProperty::CryptoKeys => VCardProperty::Key,
            _ => VCardProperty::Url,
        };

        self.convert_named(
            std::slice::from_ref(&property),
            links,
            |_| Some(VCardEntry::new(vcard_property.clone())),
            |_, entry, _, key, value| match key {
                Key::Property(JSContactProperty::Uri) => set_text(entry, value),
                Key::Property(JSContactProperty::Kind) => {
                    if matches!(property, JSContactProperty::Links)
                        && is_kind(&value, JSContactKind::Contact)
                    {
                        entry.name = VCardProperty::ContactUri;
                        Ok(())
                    } else {
                        Err(value)
                    }
                }
                _ => convert_common(entry, RESOURCE, key, value),
            },
        );
    }

    /// Converts "directories" to ORG-DIRECTORY or, for a Directory of the
    /// kind "entry", to SOURCE.
    pub(super) fn convert_directories(&mut self, directories: JsValue<'x, I, B>) {
        self.convert_named(
            &[JSContactProperty::Directories],
            directories,
            |_| Some(VCardEntry::new(VCardProperty::OrgDirectory)),
            |_, entry, _, key, value| match key {
                Key::Property(JSContactProperty::Uri) => set_text(entry, value),
                Key::Property(JSContactProperty::Kind) => {
                    if is_kind(&value, JSContactKind::Entry) {
                        entry.name = VCardProperty::Source;
                        Ok(())
                    } else if is_kind(&value, JSContactKind::Directory) {
                        Ok(())
                    } else {
                        Err(value)
                    }
                }
                _ => convert_common(entry, RESOURCE | common::LIST_AS, key, value),
            },
        );
    }

    /// Converts "media" to PHOTO, LOGO or SOUND, by the kind. A Media of
    /// another kind is carried as JSPROP.
    pub(super) fn convert_media(&mut self, media: JsValue<'x, I, B>) {
        self.convert_named(
            &[JSContactProperty::Media],
            media,
            |media| {
                map_kind(
                    media,
                    [
                        (JSContactKind::Photo, VCardProperty::Photo),
                        (JSContactKind::Logo, VCardProperty::Logo),
                        (JSContactKind::Sound, VCardProperty::Sound),
                    ],
                )
                .map(VCardEntry::new)
            },
            |_, entry, _, key, value| match key {
                // A "data:" URI is the data it holds.
                Key::Property(JSContactProperty::Uri) => {
                    let uri = text(value)?;
                    entry.values = vec![match Data::try_parse(uri.as_bytes()) {
                        Some(data) => VCardValue::Binary(data),
                        None => VCardValue::Text(uri),
                    }];
                    Ok(())
                }
                _ => convert_common(
                    entry,
                    common::PREF | common::LABEL | common::MEDIA_TYPE | common::KIND,
                    key,
                    value,
                ),
            },
        );
    }
}
