/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The vCard parameters that convert to JSContact properties (RFC 9555,
//! Section 2.3).

use super::{JsKey, JsMember, JsValue};
use crate::json::{Key, Map, Value};
use crate::{
    common::{CalendarScale, IanaType},
    jscontact::{JSContactId, JSContactKind, JSContactProperty, JSContactValue},
    vcard::{
        Jscomp, VCardLevel, VCardParameter, VCardParameterName, VCardParameterValue, VCardPhonetic,
        VCardProperty, VCardType,
    },
};

/// The parameters taken out of an entry to be converted.
#[derive(Default)]
pub(super) struct ExtractedParams {
    pub(super) language: Option<String>,
    pub(super) pref: Option<u32>,
    pub(super) author: Option<String>,
    pub(super) author_name: Option<String>,
    pub(super) phonetic_system: Option<IanaType<VCardPhonetic, String>>,
    pub(super) phonetic_script: Option<String>,
    pub(super) media_type: Option<String>,
    pub(super) calscale: Option<IanaType<CalendarScale, String>>,
    pub(super) sort_as: Option<String>,
    pub(super) prop_id: Option<String>,
    pub(super) alt_id: Option<String>,
    pub(super) types: Vec<IanaType<VCardType, String>>,
    pub(super) geo: Option<String>,
    pub(super) tz: Option<String>,
    pub(super) index: Option<u32>,
    pub(super) level: Option<IanaType<VCardLevel, String>>,
    pub(super) country_code: Option<String>,
    pub(super) created: Option<i64>,
    pub(super) label: Option<String>,
    pub(super) service_type: Option<String>,
    pub(super) username: Option<String>,
    pub(super) jscomps: Vec<Jscomp>,
}

impl ExtractedParams {
    /// Takes the parameters in `extract` that convert to JSContact out of
    /// `params`, which keeps the rest. `property` is the property they are
    /// set on. A LANGUAGE that is the `default_language` of the card is
    /// kept.
    ///
    /// ALTID is read whether `extract` has it or not, and stays in `params`
    /// (RFC 9555, Section 2.3.1).
    pub(super) fn extract(
        property: &VCardProperty,
        params: &mut Vec<VCardParameter>,
        extract: &[VCardParameterName],
        default_language: Option<&str>,
    ) -> Self {
        let mut p = ExtractedParams::default();
        // Whether the parameter is to be extracted and was not yet.
        let wanted = |name: &VCardParameterName, is_set: bool| !is_set && extract.contains(name);

        for param in std::mem::take(params) {
            let name = &param.name;
            match name {
                VCardParameterName::Language => {
                    let mut v = param.value.into_text().into_owned();
                    v.make_ascii_lowercase();
                    if p.language.is_none()
                        && default_language.is_none_or(|lang| lang != v)
                        && extract.contains(&VCardParameterName::Language)
                    {
                        p.language = Some(v);
                    } else {
                        params.push(VCardParameter::language(v));
                    }
                }
                VCardParameterName::Pref if wanted(name, p.pref.is_some()) => {
                    p.pref = param.value.as_integer().and_then(|v| v.into_iana());
                }
                VCardParameterName::Author if wanted(name, p.author.is_some()) => {
                    p.author = Some(param.value.into_text().into_owned());
                }
                VCardParameterName::AuthorName if wanted(name, p.author_name.is_some()) => {
                    p.author_name = Some(param.value.into_text().into_owned());
                }
                VCardParameterName::Mediatype if wanted(name, p.media_type.is_some()) => {
                    p.media_type = Some(param.value.into_text().into_owned());
                }
                VCardParameterName::Calscale if wanted(name, p.calscale.is_some()) => {
                    p.calscale = param.value.into_calscale();
                }
                VCardParameterName::SortAs if wanted(name, p.sort_as.is_some()) => {
                    p.sort_as = Some(param.value.into_text().into_owned());
                }
                VCardParameterName::Geo if wanted(name, p.geo.is_some()) => {
                    p.geo = Some(param.value.into_text().into_owned());
                }
                VCardParameterName::Tz if wanted(name, p.tz.is_some()) => {
                    p.tz = Some(param.value.into_text().into_owned());
                }
                VCardParameterName::Index if wanted(name, p.index.is_some()) => {
                    p.index = param.value.as_integer().and_then(|v| v.into_iana());
                }
                VCardParameterName::Level if wanted(name, p.level.is_some()) => {
                    p.level = param.value.into_level();
                }
                VCardParameterName::Cc if wanted(name, p.country_code.is_some()) => {
                    p.country_code = Some(param.value.into_text().into_owned());
                }
                VCardParameterName::Created if wanted(name, p.created.is_some()) => {
                    p.created = param.value.into_timestamp().and_then(|v| v.into_iana());
                }
                VCardParameterName::Label if wanted(name, p.label.is_some()) => {
                    p.label = Some(param.value.into_text().into_owned());
                }
                VCardParameterName::Phonetic if wanted(name, p.phonetic_system.is_some()) => {
                    p.phonetic_system = param.value.into_phonetic();
                }
                VCardParameterName::Script if wanted(name, p.phonetic_script.is_some()) => {
                    p.phonetic_script = Some(param.value.into_text().into_owned());
                }
                VCardParameterName::ServiceType if wanted(name, p.service_type.is_some()) => {
                    p.service_type = Some(param.value.into_text().into_owned());
                }
                VCardParameterName::Username if wanted(name, p.username.is_some()) => {
                    p.username = Some(param.value.into_text().into_owned());
                }
                VCardParameterName::PropId if wanted(name, p.prop_id.is_some()) => {
                    p.prop_id = Some(param.value.into_text().into_owned());
                }
                VCardParameterName::Altid if p.alt_id.is_none() => {
                    p.alt_id = param.value.as_text().map(|v| v.to_string());
                    params.push(param);
                }
                VCardParameterName::Type if extract.contains(name) => {
                    match param.value.into_type() {
                        Some(typ) if type_converts(property, &typ) => p.types.push(typ),
                        // "pref" is the vCard 3 form of PREF=1 (RFC 6350,
                        // Appendix A.2).
                        Some(IanaType::Other(typ))
                            if typ.eq_ignore_ascii_case("pref")
                                && wanted(&VCardParameterName::Pref, p.pref.is_some()) =>
                        {
                            p.pref = Some(1);
                        }
                        // A value with no JSContact counterpart for this
                        // property is kept as a vCard parameter (RFC 9555,
                        // Section 2.15.2).
                        Some(IanaType::Iana(typ)) => params.push(VCardParameter::typ(typ)),
                        Some(IanaType::Other(typ)) => params.push(VCardParameter::typ(typ)),
                        None => {}
                    }
                }
                VCardParameterName::Jscomps if extract.contains(name) => {
                    match param.value {
                        VCardParameterValue::Jscomps(jscomps) => p.jscomps = jscomps,
                        // Not one that the parser returns.
                        value => params.push(VCardParameter::jscomps(value)),
                    }
                }
                _ => {
                    params.push(param);
                }
            }
        }

        p
    }

    /// The JSContact properties the parameters convert to, for an object
    /// converted from `property`.
    pub(super) fn into_properties<I: JSContactId, B: JSContactId>(
        self,
        property: &VCardProperty,
    ) -> impl Iterator<Item = (JsKey<I>, JsValue<I, B>)> {
        let [contexts, features] = contexts_and_features(self.types, property);
        let text = |value: Option<String>| value.map(|value| Value::Str(value.into()));
        let number = |value: Option<u32>| value.map(|value| Value::Number(u64::from(value).into()));

        let author = (self.author.is_some() || self.author_name.is_some()).then(|| {
            Value::Object(Map::from_iter(
                [
                    (JSContactProperty::Name, self.author_name),
                    (JSContactProperty::Uri, self.author),
                ]
                .into_iter()
                .filter_map(|(key, value)| {
                    value.map(|value| (Key::Property(key), Value::Str(value.into())))
                }),
            ))
        });
        let sort_as = self.sort_as.map(|sort_as| {
            if matches!(property, VCardProperty::N) {
                name_sort_as(sort_as)
            } else {
                Value::Str(sort_as.into())
            }
        });

        [
            (JSContactProperty::Contexts, contexts),
            (JSContactProperty::Features, features),
            (JSContactProperty::Language, text(self.language)),
            (JSContactProperty::Pref, number(self.pref)),
            (JSContactProperty::Author, author),
            (JSContactProperty::MediaType, text(self.media_type)),
            (
                JSContactProperty::PhoneticSystem,
                self.phonetic_system.map(|value| match value {
                    IanaType::Iana(value) => {
                        Value::Element(JSContactValue::PhoneticSystem(value.into()))
                    }
                    IanaType::Other(value) => Value::Str(value.into()),
                }),
            ),
            (
                JSContactProperty::PhoneticScript,
                text(self.phonetic_script),
            ),
            (
                JSContactProperty::CalendarScale,
                self.calscale.map(|value| match value {
                    IanaType::Iana(value) => Value::Element(JSContactValue::CalendarScale(value)),
                    IanaType::Other(value) => Value::Str(value.into()),
                }),
            ),
            (JSContactProperty::SortAs, sort_as),
            (JSContactProperty::Coordinates, text(self.geo)),
            (JSContactProperty::TimeZone, text(self.tz)),
            (JSContactProperty::ListAs, number(self.index)),
            (
                JSContactProperty::Level,
                self.level.map(|value| match value {
                    IanaType::Iana(value) => Value::Element(JSContactValue::Level(value.into())),
                    IanaType::Other(value) => Value::Str(value.into()),
                }),
            ),
            (JSContactProperty::CountryCode, text(self.country_code)),
            (
                JSContactProperty::Created,
                self.created
                    .map(|v| Value::Element(JSContactValue::Timestamp(v))),
            ),
            (
                // The LABEL of an ADR is the full address (RFC 9555,
                // Section 2.3.12).
                if matches!(property, VCardProperty::Adr) {
                    JSContactProperty::Full
                } else {
                    JSContactProperty::Label
                },
                text(self.label),
            ),
            (JSContactProperty::Service, text(self.service_type)),
            (JSContactProperty::User, text(self.username)),
        ]
        .into_iter()
        .filter_map(|(key, value)| value.map(|value| (Key::Property(key), value)))
    }
}

/// The "contexts" and "features" that the TYPE values of `property` convert
/// to (RFC 9555, Section 2.3.22).
fn contexts_and_features<I: JSContactId, B: JSContactId>(
    types: Vec<IanaType<VCardType, String>>,
    property: &VCardProperty,
) -> [Option<JsValue<I, B>>; 2] {
    let mut contexts: Option<Vec<JsMember<I, B>>> = None;
    let mut features: Option<Vec<JsMember<I, B>>> = None;
    let is_phone = matches!(property, VCardProperty::Tel);

    for typ in types {
        if is_phone
            && matches!(
                typ,
                IanaType::Iana(
                    VCardType::Fax
                        | VCardType::Cell
                        | VCardType::Video
                        | VCardType::Pager
                        | VCardType::Textphone
                        | VCardType::MainNumber
                        | VCardType::Text
                        | VCardType::Voice
                )
            )
        {
            features.get_or_insert_default()
        } else {
            contexts.get_or_insert_default()
        }
        .push((
            match typ {
                IanaType::Iana(VCardType::Home) => Key::Borrowed("private"),
                IanaType::Iana(VCardType::Cell) => Key::Borrowed("mobile"),
                _ => Key::Owned(typ.into_string().to_ascii_lowercase()),
            },
            Value::Bool(true),
        ));
    }

    let object = |members: Option<Vec<_>>| members.map(|members| Value::Object(Map::from(members)));
    [object(contexts), object(features)]
}

/// The Name "sortAs" for the SORT-AS of N, which lists the surname and then
/// the given name (RFC 9555, Section 2.3.21).
fn name_sort_as<I: JSContactId, B: JSContactId>(sort_as: String) -> JsValue<I, B> {
    let key = |kind| Key::Property(JSContactProperty::SortAsKind(kind));
    let names = sort_as.split_once(',').and_then(|(surname, given)| {
        let surname = surname.trim();
        let given = given.trim();
        (!surname.is_empty() && !given.is_empty()).then(|| (surname.to_string(), given.to_string()))
    });

    Value::Object(Map::from(match names {
        Some((surname, given)) => vec![
            (key(JSContactKind::Surname), Value::Str(surname.into())),
            (key(JSContactKind::Given), Value::Str(given.into())),
        ],
        None => vec![(key(JSContactKind::Surname), Value::Str(sort_as.into()))],
    }))
}

/// Whether a TYPE value of `property` converts to JSContact (RFC 9555,
/// Section 2.3.22): "home" and "work" to contexts on any property, the ADR
/// values "billing" and "delivery" to Address contexts (RFC 9554, Sections
/// 5.1 and 5.2), the TEL values to Phone features (Table 3), and every value
/// of RELATED to a relation, whether JSContact registers it or not.
fn type_converts(property: &VCardProperty, typ: &IanaType<VCardType, String>) -> bool {
    matches!(
        (property, typ),
        (VCardProperty::Related, _)
            | (_, IanaType::Iana(VCardType::Home | VCardType::Work))
            | (
                VCardProperty::Adr,
                IanaType::Iana(VCardType::Billing | VCardType::Delivery)
            )
            | (
                VCardProperty::Tel,
                IanaType::Iana(
                    VCardType::Text
                        | VCardType::Voice
                        | VCardType::Fax
                        | VCardType::Cell
                        | VCardType::Video
                        | VCardType::Pager
                        | VCardType::Textphone
                        | VCardType::MainNumber,
                ),
            )
    )
}
