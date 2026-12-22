/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use super::*;

// The table is written once, for the property enum and for its archived form:
// the variants of the two have the same names.
macro_rules! impl_default_types {
    ($property:ty) => {
        impl $property {
            /// The default value type of the property, and how its values are
            /// separated.
            pub(crate) fn default_types(&self) -> (ValueType, ValueSeparator) {
                match self {
                    Self::Source
                    | Self::Photo
                    | Self::Impp
                    | Self::Geo
                    | Self::Logo
                    | Self::Member
                    | Self::Related
                    | Self::Sound
                    | Self::Uid
                    | Self::Url
                    | Self::Key
                    | Self::Fburl
                    | Self::Caladruri
                    | Self::Caluri
                    | Self::OrgDirectory
                    | Self::ContactUri
                    | Self::Socialprofile => {
                        (ValueType::Vcard(VCardValueType::Uri), ValueSeparator::None)
                    }
                    Self::Kind => (ValueType::Kind, ValueSeparator::None),
                    Self::Xml
                    | Self::Fn
                    | Self::Tel
                    | Self::Email
                    | Self::Lang
                    | Self::Title
                    | Self::Role
                    | Self::Note
                    | Self::Prodid
                    | Self::Version
                    | Self::Birthplace
                    | Self::Deathplace
                    | Self::Expertise
                    | Self::Hobby
                    | Self::Interest
                    | Self::Pronouns
                    | Self::Jsprop
                    | Self::Other(_) => {
                        (ValueType::Vcard(VCardValueType::Text), ValueSeparator::None)
                    }
                    Self::N | Self::Adr => (
                        ValueType::Vcard(VCardValueType::Text),
                        ValueSeparator::SemicolonAndComma,
                    ),
                    Self::Nickname | Self::Categories => (
                        ValueType::Vcard(VCardValueType::Text),
                        ValueSeparator::Comma,
                    ),
                    Self::Bday | Self::Anniversary | Self::Deathdate => (
                        ValueType::Vcard(VCardValueType::DateAndOrTime),
                        ValueSeparator::None,
                    ),
                    Self::Gender => (ValueType::Sex, ValueSeparator::Semicolon),
                    Self::Tz => (
                        ValueType::Vcard(VCardValueType::UtcOffset),
                        ValueSeparator::None,
                    ),
                    Self::Org | Self::Clientpidmap => (
                        ValueType::Vcard(VCardValueType::Text),
                        ValueSeparator::Semicolon,
                    ),
                    Self::Rev | Self::Created => (
                        ValueType::Vcard(VCardValueType::Timestamp),
                        ValueSeparator::None,
                    ),
                    Self::Gramgender => (ValueType::GramGender, ValueSeparator::None),
                    Self::Language => (
                        ValueType::Vcard(VCardValueType::LanguageTag),
                        ValueSeparator::None,
                    ),
                    Self::Begin | Self::End => {
                        (ValueType::Vcard(VCardValueType::Text), ValueSeparator::Skip)
                    }
                }
            }
        }
    };
}

impl_default_types!(VCardProperty);
#[cfg(feature = "rkyv")]
impl_default_types!(ArchivedVCardProperty);

impl Eq for VCardValue {}

impl VCardParameterName {
    pub fn parse(input: &str) -> Self {
        Self::try_parse(input.as_bytes()).unwrap_or_else(|| VCardParameterName::Other(input.into()))
    }
}

impl VCardVersion {
    pub fn try_parse(input: &str) -> Option<Self> {
        hashify::fnc_map!(input.as_bytes(),
            b"4.0" => Some(VCardVersion::V4_0),
            b"3.0" => Some(VCardVersion::V3_0),
            b"2.1" => Some(VCardVersion::V2_1),
            b"2.0" => Some(VCardVersion::V2_0),
            _ => None,
        )
    }
}
