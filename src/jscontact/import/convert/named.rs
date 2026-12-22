/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The properties that convert to an object with an identifier in a
//! property of the Card, such as EMAIL to an EmailAddress in `emails`.

use super::super::{JsKey, JsValue, entry::EntryState, state::State};
use crate::json::{Key, Map, Value};
use crate::{
    jscontact::{JSContactId, JSContactKind, JSContactProperty, JSContactValue},
    vcard::{VCardEntry, VCardParameter, VCardParameterName, VCardProperty, VCardValueType},
};
use VCardParameterName as Param;

/// How a property converts to an object with an identifier.
pub(super) struct Named<I: JSContactId> {
    /// The parameters that convert to properties of the object.
    extract: &'static [VCardParameterName],
    /// The property of the Card that holds the object.
    property: JSContactProperty<I>,
    /// The property of the object that holds the value.
    value: JSContactProperty<I>,
    /// The "kind" of the object, if the property implies one.
    kind: Option<JSContactKind>,
}

/// The parameters of the properties that hold a URI or the like.
const RESOURCE: &[Param] = &[
    Param::Type,
    Param::Pref,
    Param::PropId,
    Param::Label,
    Param::Mediatype,
];
/// The parameters of the properties that hold an address to reach the
/// contact at.
const CONTACT: &[Param] = &[Param::Type, Param::Pref, Param::PropId, Param::Label];
const LOCALIZED: &[Param] = &[Param::PropId, Param::Language];
/// The parameters of SOCIALPROFILE, and of IMPP with them.
const SERVICE: &[Param] = &[
    Param::Type,
    Param::Pref,
    Param::PropId,
    Param::Label,
    Param::ServiceType,
    Param::Username,
];
/// Those of a SOCIALPROFILE whose value is the user name: USERNAME is not
/// extracted, so that a second user value is kept as a parameter instead of
/// overwriting the first.
const SERVICE_USER: &[Param] = &[
    Param::Type,
    Param::Pref,
    Param::PropId,
    Param::Label,
    Param::ServiceType,
];

impl<I: JSContactId> Named<I> {
    fn new(
        extract: &'static [VCardParameterName],
        property: JSContactProperty<I>,
        value: JSContactProperty<I>,
        kind: Option<JSContactKind>,
    ) -> Self {
        Self {
            extract,
            property,
            value,
            kind,
        }
    }

    /// The conversion of `property` (RFC 9555, Sections 2.4 to 2.14), if it
    /// converts to an object with an identifier.
    fn of(property: &VCardProperty) -> Option<Self> {
        use JSContactKind as Kind;
        use JSContactProperty as P;
        use VCardProperty as V;

        let (extract, property, value, kind): (&'static [Param], _, _, _) = match property {
            V::Source => (
                &[Param::PropId, Param::Pref, Param::Mediatype, Param::Label],
                P::Directories,
                P::Uri,
                Some(Kind::Entry),
            ),
            V::OrgDirectory => (
                &[Param::PropId, Param::Pref, Param::Index, Param::Label],
                P::Directories,
                P::Uri,
                Some(Kind::Directory),
            ),
            V::Anniversary | V::Bday | V::Deathdate => (
                &[Param::PropId, Param::Calscale],
                P::Anniversaries,
                P::Date,
                Some(match property {
                    V::Anniversary => Kind::Wedding,
                    V::Bday => Kind::Birth,
                    _ => Kind::Death,
                }),
            ),
            V::Pronouns => (
                &[Param::Language, Param::PropId, Param::Pref],
                P::SpeakToAs,
                P::Pronouns,
                None,
            ),
            V::Nickname => (
                &[Param::Type, Param::Pref, Param::PropId, Param::Language],
                P::Nicknames,
                P::Name,
                None,
            ),
            V::Photo | V::Logo | V::Sound => (
                &[Param::Mediatype, Param::Pref, Param::PropId, Param::Label],
                P::Media,
                P::Uri,
                Some(match property {
                    V::Photo => Kind::Photo,
                    V::Logo => Kind::Logo,
                    _ => Kind::Sound,
                }),
            ),
            V::Email => (CONTACT, P::Emails, P::Address, None),
            V::Impp => (SERVICE, P::OnlineServices, P::Uri, None),
            V::Lang => (CONTACT, P::PreferredLanguages, P::Language, None),
            V::Tel => (CONTACT, P::Phones, P::Number, None),
            V::ContactUri => (RESOURCE, P::Links, P::Uri, Some(Kind::Contact)),
            V::Title => (LOCALIZED, P::Titles, P::Name, Some(Kind::Title)),
            V::Role => (LOCALIZED, P::Titles, P::Name, Some(Kind::Role)),
            V::Hobby | V::Interest | V::Expertise => (
                &[
                    Param::Level,
                    Param::Index,
                    Param::Label,
                    Param::PropId,
                    Param::Language,
                ],
                P::PersonalInfo,
                P::Value,
                Some(match property {
                    V::Expertise => Kind::Expertise,
                    V::Hobby => Kind::Hobby,
                    _ => Kind::Interest,
                }),
            ),
            V::Org => (
                &[Param::Type, Param::PropId, Param::SortAs],
                P::Organizations,
                P::Name,
                None,
            ),
            V::Note => (
                &[
                    Param::Author,
                    Param::AuthorName,
                    Param::Created,
                    Param::Language,
                    Param::PropId,
                ],
                P::Notes,
                P::Note,
                None,
            ),
            V::Url => (RESOURCE, P::Links, P::Uri, None),
            V::Key => (RESOURCE, P::CryptoKeys, P::Uri, None),
            V::Caladruri => (RESOURCE, P::SchedulingAddresses, P::Uri, None),
            V::Fburl => (RESOURCE, P::Calendars, P::Uri, Some(Kind::FreeBusy)),
            V::Caluri => (RESOURCE, P::Calendars, P::Uri, Some(Kind::Calendar)),
            _ => return None,
        };
        Some(Self::new(extract, property, value, kind))
    }

    /// The property of the object that holds its identified objects, where
    /// those are not in the property of the Card itself.
    fn sub_property(&self) -> Option<JSContactProperty<I>> {
        match self.property {
            JSContactProperty::SpeakToAs => Some(JSContactProperty::Pronouns),
            _ => None,
        }
    }
}

impl<I, B> State<I, B>
where
    I: JSContactId,
    B: JSContactId,
{
    /// Converts a property that has nothing but its entry in the table of
    /// [`Named::of`].
    pub(super) fn convert_named(&mut self, entry: &mut EntryState) {
        if let Some(named) = Named::of(&entry.entry.name) {
            // The name of an IMPP is not that of the SOCIALPROFILE that an
            // OnlineService converts to.
            let map_name = matches!(entry.entry.name, VCardProperty::Impp);
            self.map_named_entry(entry, named, map_name, []);
        }
    }

    /// Converts each value of NICKNAME as an entry of its own, at `position`
    /// of the ordered vCard.
    pub(super) fn convert_nicknames(&mut self, position: usize, entry: &mut EntryState) {
        let mut values = std::mem::take(&mut entry.entry.values)
            .into_iter()
            .peekable();
        while let Some(value) = values.next() {
            // The last value takes the entry instead of a copy of it.
            let mut value_entry = if values.peek().is_some() {
                entry.clone()
            } else {
                std::mem::replace(entry, self.entry(VCardEntry::new(VCardProperty::Nickname)))
            };
            value_entry.entry.values = vec![value];
            if value_entry.has_original() {
                value_entry.keep_original();
            }

            if let Some(named) = Named::of(&VCardProperty::Nickname) {
                self.map_named_entry(&mut value_entry, named, false, []);
            }
            self.finish_entry(position, value_entry);
        }
    }

    /// SOCIALPROFILE (RFC 9555, Section 2.7.5).
    pub(super) fn convert_social_profile(&mut self, entry: &mut EntryState) {
        // An empty value is neither a URI nor a username (RFC 9554,
        // Section 3.5). The entry is kept unconverted, with all of its
        // parameters, rather than becoming an OnlineService with
        // neither uri nor user (stalwartlabs/calcard#16).
        let has_value = entry
            .entry
            .values
            .first()
            .is_some_and(|value| value.as_text() != Some(""));
        if !has_value {
            return;
        }

        // A URI value is the service's uri, and any other value
        // its user (RFC 9555, Section 2.7.5).
        let named = if entry.entry.is_type(&VCardValueType::Text) {
            // The user property implies VALUE=TEXT.
            entry
                .entry
                .params
                .retain(|param| param.name != VCardParameterName::Value);
            Named::new(
                SERVICE_USER,
                JSContactProperty::OnlineServices,
                JSContactProperty::User,
                None,
            )
        } else {
            Named::new(
                SERVICE,
                JSContactProperty::OnlineServices,
                JSContactProperty::Uri,
                None,
            )
        };
        self.map_named_entry(entry, named, false, []);
    }

    /// ROLE (RFC 9555, Section 2.9.4): a Title, of the organization its
    /// group or ALTID relates it to.
    pub(super) fn convert_role(&mut self, entry: &mut EntryState) {
        let organization_id = self
            .prop_ids
            .find(
                &VCardProperty::Org,
                entry.entry.group.as_deref(),
                entry.entry.alt_id(),
            )
            .map(|id| {
                (
                    Key::Property(JSContactProperty::OrganizationId),
                    Value::Str(id.to_string().into()),
                )
            });
        if let Some(named) = Named::of(&VCardProperty::Role) {
            self.map_named_entry(entry, named, false, organization_id);
        }
    }

    /// ORG (RFC 9555, Section 2.9.3): the name of the organization, then
    /// those of its units.
    pub(super) fn convert_org(&mut self, entry: &mut EntryState) {
        let units = entry
            .text_parts_borrowed()
            .skip(1)
            .map(|unit| {
                Value::Object(Map::from(vec![(
                    Key::Property(JSContactProperty::Name),
                    Value::Str(unit.to_string().into()),
                )]))
            })
            .collect::<Vec<_>>();
        let units = (!units.is_empty())
            .then(|| (Key::Property(JSContactProperty::Units), Value::Array(units)));

        if let Some(named) = Named::of(&VCardProperty::Org) {
            self.map_named_entry(entry, named, false, units);
        }
    }

    /// Converts `entry` to an object of `named`, or to the localization of
    /// one: an entry in a language other than the default localizes the
    /// object its PROP-ID, or its group and ALTID, refer to.
    ///
    /// The object gets the value of the entry, the "kind" of `named`, the
    /// `extra` properties and those its parameters convert to. With
    /// `map_name`, the name of the entry is recorded with what is left of
    /// it.
    fn map_named_entry(
        &mut self,
        entry: &mut EntryState,
        named: Named<I>,
        map_name: bool,
        extra: impl IntoIterator<Item = (JsKey<I>, JsValue<I, B>)>,
    ) {
        let value = if matches!(named.value, JSContactProperty::Date) {
            entry.anniversary()
        } else {
            entry.take_text()
        };
        let Some(value) = value else {
            return;
        };

        let mut params = self.extract_params(entry, named.extract);
        let prop_id = params.prop_id.take();
        let alt_id = params.alt_id.take();
        let sub_property = named.sub_property();
        let set_converted_to = |entry: &mut EntryState, pointer: &[&str]| {
            if map_name {
                entry.set_converted_to_named(pointer)
            } else {
                entry.set_converted_to(pointer)
            }
        };
        let property = named.property.to_cow();
        let value_property = named.value.to_cow();

        // Locate the object to patch or reset language
        if let Some(language) = params.language.take() {
            let patched = prop_id
                .as_deref()
                .filter(|prop_id| self.prop_ids.contains(&entry.entry.name, prop_id))
                .or_else(|| {
                    self.prop_ids.find(
                        &entry.entry.name,
                        entry.entry.group.as_deref(),
                        alt_id.as_deref(),
                    )
                });
            if let Some(prop_id) = patched {
                let object = match &sub_property {
                    Some(sub_property) => {
                        format!("{property}/{}/{prop_id}", sub_property.to_cow())
                    }
                    None => format!("{property}/{prop_id}"),
                };
                let patch = format!("{object}/{value_property}");
                if self.localizations.contains(&language, &patch) {
                    entry.reject();
                    return;
                }
                set_converted_to(
                    entry,
                    &[
                        JSContactProperty::Localizations::<I>.to_cow().as_ref(),
                        language.as_str(),
                        patch.as_str(),
                    ],
                );

                let localizations = self.localizations.language(language);
                for (prop, value) in params.into_properties(&entry.entry.name) {
                    localizations.push(format!("{object}/{}", prop.to_cow()), value);
                }
                localizations.push(patch, value);
                return;
            }
            entry.entry.params.push(VCardParameter::language(language));
        }

        let mut obj = vec![(Key::Property(named.value), value)];
        obj.extend(named.kind.map(kind_property));
        obj.extend(extra);
        obj.extend(params.into_properties(&entry.entry.name));
        let prop_id = self.insert_named(
            named.property.clone(),
            sub_property.clone(),
            prop_id,
            Value::Object(Map::from(obj)),
        );

        match &sub_property {
            Some(sub_property) => set_converted_to(
                entry,
                &[
                    property.as_ref(),
                    sub_property.to_cow().as_ref(),
                    prop_id.as_str(),
                    value_property.as_ref(),
                ],
            ),
            None => set_converted_to(
                entry,
                &[property.as_ref(), prop_id.as_str(), value_property.as_ref()],
            ),
        }

        self.prop_ids
            .track(&entry.entry, named.property, alt_id, prop_id);
    }
}

/// The "kind" property of an object.
pub(super) fn kind_property<I: JSContactId, B: JSContactId>(
    kind: JSContactKind,
) -> (JsKey<I>, JsValue<I, B>) {
    (
        Key::Property(JSContactProperty::Kind),
        Value::Element(JSContactValue::Kind(kind)),
    )
}
