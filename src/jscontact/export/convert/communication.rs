/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! How to reach the entity (RFC 9555, Section 2.7): the Emails, the
//! OnlineServices, the Phones and the preferred languages.

use super::{
    super::{
        JsValue, State,
        values::{convert_types, is_set},
    },
    named::{common, convert_common, set_text, text},
};
use crate::json::{Key, Value};
use crate::{
    jscontact::{JSContactId, JSContactProperty},
    vcard::{VCardEntry, VCardParameter, VCardProperty, VCardValue, VCardValueType},
};

impl<'x, I, B> State<'x, I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Converts "emails" to EMAIL.
    pub(super) fn convert_emails(&mut self, emails: JsValue<'x, I, B>) {
        self.convert_named(
            &[JSContactProperty::Emails],
            emails,
            |_| Some(VCardEntry::new(VCardProperty::Email)),
            |_, entry, _, key, value| match key {
                Key::Property(JSContactProperty::Address) => set_text(entry, value),
                _ => convert_common(
                    entry,
                    common::PREF | common::CONTEXTS | common::LABEL,
                    key,
                    value,
                ),
            },
        );
    }

    /// Converts "preferredLanguages" to LANG.
    pub(super) fn convert_preferred_languages(&mut self, languages: JsValue<'x, I, B>) {
        self.convert_named(
            &[JSContactProperty::PreferredLanguages],
            languages,
            |_| Some(VCardEntry::new(VCardProperty::Lang)),
            |_, entry, _, key, value| match key {
                Key::Property(JSContactProperty::Language) => set_text(entry, value),
                _ => convert_common(
                    entry,
                    common::PREF | common::CONTEXTS | common::LABEL,
                    key,
                    value,
                ),
            },
        );
    }

    /// Converts "phones" to TEL, with the contexts and the features as its
    /// TYPE, after the other parameters.
    pub(super) fn convert_phones(&mut self, phones: JsValue<'x, I, B>) {
        let property = JSContactProperty::Phones::<I>.to_cow();

        for (name, phone) in phones.into_expanded_object() {
            let id = name.to_cow();
            let mut entry = VCardEntry::new(VCardProperty::Tel);
            let mut types = Vec::new();

            self.convert_object(
                &[property.as_ref(), id.as_ref()],
                phone,
                &mut entry,
                |_, entry, _, key, value| match key {
                    Key::Property(JSContactProperty::Number) => set_text(entry, value),
                    Key::Property(JSContactProperty::Contexts) => {
                        let unconverted = (!is_set(&value)).then(|| value.clone());
                        types.extend(convert_types(value, true).into_iter().flatten());
                        unconverted.map_or(Ok(()), Err)
                    }
                    Key::Property(JSContactProperty::Features) => {
                        let unconverted = (!is_set(&value)).then(|| value.clone());
                        types.extend(convert_types(value, false).into_iter().flatten());
                        unconverted.map_or(Ok(()), Err)
                    }
                    _ => convert_common(entry, common::PREF | common::LABEL, key, value),
                },
            );

            entry
                .params
                .extend(types.into_iter().map(VCardParameter::typ));
            drop(id);
            self.insert_vcard(
                &[JSContactProperty::Phones],
                entry.with_param(VCardParameter::prop_id(name.into_string())),
            );
        }
    }

    /// Converts "onlineServices" to SOCIALPROFILE, or to the IMPP it was
    /// converted from.
    pub(super) fn convert_online_services(&mut self, services: JsValue<'x, I, B>) {
        let property = JSContactProperty::OnlineServices::<I>.to_cow();
        let has_string = |service: &JsValue<'x, I, B>, member| {
            matches!(
                service.as_object_and_get(&Key::Property(member)),
                Some(Value::Str(_))
            )
        };

        for (name, service) in services.into_expanded_object() {
            let id = name.to_cow();
            let path = [property.as_ref(), id.as_ref()];

            // The SOCIALPROFILE value is the uri, or else the user as
            // TEXT (RFC 9554, Section 3.5; RFC 9555, Section 2.7.5).
            let has_uri = has_string(&service, JSContactProperty::Uri);

            // RFC 9553, Section 2.3.2 requires uri or user. Without
            // either there is no value to write, so keep the object
            // as JSPROP rather than writing an empty SOCIALPROFILE
            // (stalwartlabs/calcard#16).
            if !has_uri && !has_string(&service, JSContactProperty::User) {
                self.insert_jsprop(&path, service);
                continue;
            }

            let mut entry = VCardEntry::new(VCardProperty::Socialprofile);
            self.convert_object(&path, service, &mut entry, |_, entry, _, key, value| {
                match key {
                    Key::Property(JSContactProperty::Uri) => set_text(entry, value)?,
                    Key::Property(JSContactProperty::Service) => {
                        entry
                            .params
                            .push(VCardParameter::service_type(text(value)?));
                    }
                    Key::Property(JSContactProperty::User) => {
                        let user = text(value)?;
                        if has_uri {
                            entry.params.push(VCardParameter::username(user));
                        } else {
                            entry.values = vec![VCardValue::Text(user)];
                            entry
                                .params
                                .push(VCardParameter::value(VCardValueType::Text));
                        }
                    }
                    _ => {
                        return convert_common(
                            entry,
                            common::PREF | common::CONTEXTS | common::LABEL,
                            key,
                            value,
                        );
                    }
                }
                Ok(())
            });

            drop(id);
            self.insert_vcard(
                &[JSContactProperty::OnlineServices],
                entry.with_param(VCardParameter::prop_id(name.into_string())),
            );

            // A service read from IMPP keeps that name, but an IMPP
            // value is always a URI (RFC 6350, Section 6.4.3).
            if !has_uri
                && let Some(entry) = self.vcard.entries.last_mut()
                && entry.name == VCardProperty::Impp
            {
                entry.name = VCardProperty::Socialprofile;
            }
        }
    }
}
