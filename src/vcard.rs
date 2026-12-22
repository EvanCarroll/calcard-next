/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use crate::{
    Entry, Parser,
    common::{
        CalendarScale, Data, IanaType, PartialDateTime,
        iana::{iana_enum, persisted},
    },
};

pub mod builder;
mod diagnostic;
pub(crate) mod media_type;
pub mod parser;
pub mod types;
pub mod utils;
pub(crate) mod view;
pub mod writer;

/// The native types, under the names that the methods written once for
/// them and for their archived forms use (see
/// [`for_both_families`](crate::common::iana::for_both_families)).
pub(crate) mod native {
    pub(crate) use super::{
        Jscomp as JscompValue, VCard as Card, VCardEntry as Entry, VCardLevel as Level,
        VCardParameter as Param, VCardParameterName as ParamName,
        VCardParameterValue as ParamValue, VCardPhonetic as Phonetic, VCardProperty as Property,
        VCardType as Type, VCardValue as Value, VCardValueType as ValueKind,
    };
    pub(crate) use crate::common::{
        CalendarScale as Scale, Data as DataValue, PartialDateTime as DateTime,
    };

    pub(crate) type Text = String;
}

/// The archived types, under the same names as [`native`].
#[cfg(feature = "rkyv")]
pub(crate) mod archived {
    pub(crate) use super::{
        ArchivedJscomp as JscompValue, ArchivedVCard as Card, ArchivedVCardEntry as Entry,
        ArchivedVCardLevel as Level, ArchivedVCardParameter as Param,
        ArchivedVCardParameterName as ParamName, ArchivedVCardParameterValue as ParamValue,
        ArchivedVCardPhonetic as Phonetic, ArchivedVCardProperty as Property,
        ArchivedVCardType as Type, ArchivedVCardValue as Value,
        ArchivedVCardValueType as ValueKind,
    };
    pub(crate) use crate::common::{
        ArchivedCalendarScale as Scale, ArchivedData as DataValue,
        ArchivedPartialDateTime as DateTime,
    };

    pub(crate) type Text = rkyv::string::ArchivedString;
}

persisted! {
    #[derive(Debug, Default, Clone, PartialEq, Eq)]
    pub struct VCard {
        pub entries: Vec<VCardEntry>,
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum VCardVersion {
    V2_0 = 20,
    V2_1 = 21,
    V3_0 = 30,
    #[default]
    V4_0 = 40,
}

persisted! {
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct VCardEntry {
        pub group: Option<String>,
        pub name: VCardProperty,
        pub params: Vec<VCardParameter>,
        pub values: Vec<VCardValue>,
    }
}

iana_enum! {
    #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum VCardProperty, archived as ArchivedVCardProperty {
        _ => Other(String),
        Begin => "BEGIN",
        End => "END",
        /// RFC6350, Section 6.1.3
        Source => "SOURCE",
        /// RFC6350, Section 6.1.4
        Kind => "KIND",
        /// RFC6350, Section 6.1.5
        Xml => "XML",
        /// RFC6350, Section 6.2.1
        Fn => "FN",
        /// RFC6350, Section 6.2.2; RFC9554, Section 2.2
        N => "N",
        /// RFC6350, Section 6.2.3
        Nickname => "NICKNAME",
        /// RFC6350, Section 6.2.4
        Photo => "PHOTO",
        /// RFC6350, Section 6.2.5
        Bday => "BDAY",
        /// RFC6350, Section 6.2.6
        Anniversary => "ANNIVERSARY",
        /// RFC6350, Section 6.2.7
        Gender => "GENDER",
        /// RFC6350, Section 6.3.1; RFC9554, Section 2.1
        Adr => "ADR",
        /// RFC6350, Section 6.4.1
        Tel => "TEL",
        /// RFC6350, Section 6.4.2
        Email => "EMAIL",
        /// RFC6350, Section 6.4.3
        Impp => "IMPP",
        /// RFC6350, Section 6.4.4
        Lang => "LANG",
        /// RFC6350, Section 6.5.1
        Tz => "TZ",
        /// RFC6350, Section 6.5.2
        Geo => "GEO",
        /// RFC6350, Section 6.6.1
        Title => "TITLE",
        /// RFC6350, Section 6.6.2
        Role => "ROLE",
        /// RFC6350, Section 6.6.3
        Logo => "LOGO",
        /// RFC6350, Section 6.6.4
        Org => "ORG",
        /// RFC6350, Section 6.6.5
        Member => "MEMBER",
        /// RFC6350, Section 6.6.6
        Related => "RELATED",
        /// RFC6350, Section 6.7.1
        Categories => "CATEGORIES",
        /// RFC6350, Section 6.7.2
        Note => "NOTE",
        /// RFC6350, Section 6.7.3
        Prodid => "PRODID",
        /// RFC6350, Section 6.7.4
        Rev => "REV",
        /// RFC6350, Section 6.7.5
        Sound => "SOUND",
        /// RFC6350, Section 6.7.6
        Uid => "UID",
        /// RFC6350, Section 6.7.7
        Clientpidmap => "CLIENTPIDMAP",
        /// RFC6350, Section 6.7.8
        Url => "URL",
        /// RFC6350, Section 6.7.9
        Version => "VERSION",
        /// RFC6350, Section 6.8.1
        Key => "KEY",
        /// RFC6350, Section 6.9.1
        Fburl => "FBURL",
        /// RFC6350, Section 6.9.2
        Caladruri => "CALADRURI",
        /// RFC6350, Section 6.9.3
        Caluri => "CALURI",
        /// RFC6474, Section 2.1
        Birthplace => "BIRTHPLACE",
        /// RFC6474, Section 2.2
        Deathplace => "DEATHPLACE",
        /// RFC6474, Section 2.3
        Deathdate => "DEATHDATE",
        /// RFC6715, Section 2.1
        Expertise => "EXPERTISE",
        /// RFC6715, Section 2.2
        Hobby => "HOBBY",
        /// RFC6715, Section 2.3
        Interest => "INTEREST",
        /// RFC6715, Section 2.4; RFC Errata 3341
        OrgDirectory => "ORG-DIRECTORY",
        /// RFC8605, Section 2.1
        ContactUri => "CONTACT-URI",
        /// RFC9554, Section 3.1
        Created => "CREATED",
        /// RFC9554, Section 3.2
        Gramgender => "GRAMGENDER",
        /// RFC9554, Section 3.3
        Language => "LANGUAGE",
        /// RFC9554, Section 3.4
        Pronouns => "PRONOUNS",
        /// RFC9554, Section 3.5
        Socialprofile => "SOCIALPROFILE",
        /// RFC9555, Section 3.2.1
        Jsprop => "JSPROP",
    }
}

persisted! {
    #[derive(Debug, Clone, PartialEq)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum VCardValue {
        Text(String),
        Integer(i64),
        Float(f64),
        Boolean(bool),
        PartialDateTime(PartialDateTime),
        Binary(Data),
        Sex(VCardSex),
        GramGender(VCardGramGender),
        Kind(VCardKind),
        Component(Vec<String>),
    }

    #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct VCardParameter {
        pub name: VCardParameterName,
        pub value: VCardParameterValue,
    }

    #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum VCardParameterValue {
        Text(String),
        Integer(u32),
        Timestamp(i64),
        Bool(bool),
        ValueType(VCardValueType),
        Type(VCardType),
        Calscale(CalendarScale),
        Level(VCardLevel),
        Phonetic(VCardPhonetic),
        Jscomps(Vec<Jscomp>),
        Null,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub enum Jscomp {
        Entry { position: u32, value: u32 },
        Separator(String),
    }
}

iana_enum! {
    #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub enum VCardParameterName, archived as ArchivedVCardParameterName {
        _ => Other(String),
        /// RFC6350, Section 5.1
        Language => "LANGUAGE",
        /// RFC6350, Section 5.2
        Value => "VALUE",
        /// RFC6350, Section 5.3
        Pref => "PREF",
        /// RFC6350, Section 5.4
        Altid => "ALTID",
        /// RFC6350, Section 5.5
        Pid => "PID",
        /// RFC6350, Section 5.6
        Type => "TYPE",
        /// RFC6350, Section 5.7
        Mediatype => "MEDIATYPE",
        /// RFC6350, Section 5.8
        Calscale => "CALSCALE",
        /// RFC6350, Section 5.9
        SortAs => "SORT-AS",
        /// RFC6350, Section 5.10
        Geo => "GEO",
        /// RFC6350, Section 5.11
        Tz => "TZ",
        /// RFC6715, Section 3.1
        Index => "INDEX",
        /// RFC6715, Section 3.2
        Level => "LEVEL",
        /// RFC7095, Section 8.1
        Group => "GROUP",
        /// RFC8605, Section 3.1
        Cc => "CC",
        /// RFC9554, Section 4.1
        Author => "AUTHOR",
        /// RFC9554, Section 4.2
        AuthorName => "AUTHOR-NAME",
        /// RFC9554, Section 4.3
        Created => "CREATED",
        /// RFC9554, Section 4.4
        Derived => "DERIVED",
        /// RFC6350, Section 6.3.1; RFC9554, Section 4.5
        Label => "LABEL",
        /// RFC9554, Section 4.6
        Phonetic => "PHONETIC",
        /// RFC9554, Section 4.7
        PropId => "PROP-ID",
        /// RFC9554, Section 4.8
        Script => "SCRIPT",
        /// RFC9554, Section 4.9
        ServiceType => "SERVICE-TYPE",
        /// RFC9554, Section 4.10
        Username => "USERNAME",
        /// RFC9555, Section 3.3.2
        Jsptr => "JSPTR",
        /// RFC9555, Section 3.3.2
        Jscomps => "JSCOMPS",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum VCardValueType, archived as ArchivedVCardValueType {
        /// RFC6350, Section 4.4
        Boolean => "BOOLEAN",
        /// RFC6350, Section 4.3.1
        Date => "DATE",
        /// RFC6350, Section 4.3.4
        DateAndOrTime => "DATE-AND-OR-TIME",
        /// RFC6350, Section 4.3.3
        DateTime => "DATE-TIME",
        /// RFC6350, Section 4.6
        Float => "FLOAT",
        /// RFC6350, Section 4.5
        Integer => "INTEGER",
        /// RFC6350, Section 4.8
        LanguageTag => "LANGUAGE-TAG",
        /// RFC6350, Section 4.1
        Text => "TEXT",
        /// RFC6350, Section 4.3.2
        Time => "TIME",
        /// RFC6350, Section 4.3.5
        Timestamp => "TIMESTAMP",
        /// RFC6350, Section 4.2
        Uri => "URI",
        /// RFC6350, Section 4.7
        UtcOffset => "UTC-OFFSET",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum VCardLevel, archived as ArchivedVCardLevel {
        /// RFC6715, Section 3.2
        Beginner => "BEGINNER",
        /// RFC6715, Section 3.2
        Average => "AVERAGE",
        /// RFC6715, Section 3.2
        Expert => "EXPERT",
        /// RFC6715, Section 3.2
        High => "HIGH",
        /// RFC6715, Section 3.2
        Medium => "MEDIUM",
        /// RFC6715, Section 3.2
        Low => "LOW",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum VCardPhonetic, archived as ArchivedVCardPhonetic {
        /// RFC9554, Section 4.6
        Ipa => "IPA",
        /// RFC9554, Section 4.6
        Jyut => "JYUT",
        /// RFC9554, Section 4.6
        Piny => "PINY",
        /// RFC9554, Section 4.6
        Script => "SCRIPT",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum VCardType, archived as ArchivedVCardType {
        /// RFC6350, Section 5.6
        Work => "WORK",
        /// RFC6350, Section 5.6
        Home => "HOME",
        /// RFC9554, Section 5.1
        Billing => "BILLING",
        /// RFC9554, Section 5.2
        Delivery => "DELIVERY",
        /// RFC6350, Section 6.6.6
        Contact => "CONTACT",
        /// RFC6350, Section 6.6.6
        Acquaintance => "ACQUAINTANCE",
        /// RFC6350, Section 6.6.6
        Friend => "FRIEND",
        /// RFC6350, Section 6.6.6
        Met => "MET",
        /// RFC6350, Section 6.6.6
        CoWorker => "CO-WORKER",
        /// RFC6350, Section 6.6.6
        Colleague => "COLLEAGUE",
        /// RFC6350, Section 6.6.6
        CoResident => "CO-RESIDENT",
        /// RFC6350, Section 6.6.6
        Neighbor => "NEIGHBOR",
        /// RFC6350, Section 6.6.6
        Child => "CHILD",
        /// RFC6350, Section 6.6.6
        Parent => "PARENT",
        /// RFC6350, Section 6.6.6
        Sibling => "SIBLING",
        /// RFC6350, Section 6.6.6
        Spouse => "SPOUSE",
        /// RFC6350, Section 6.6.6
        Kin => "KIN",
        /// RFC6350, Section 6.6.6
        Muse => "MUSE",
        /// RFC6350, Section 6.6.6
        Crush => "CRUSH",
        /// RFC6350, Section 6.6.6
        Date => "DATE",
        /// RFC6350, Section 6.6.6
        Sweetheart => "SWEETHEART",
        /// RFC6350, Section 6.6.6
        Me => "ME",
        /// RFC6350, Section 6.6.6
        Agent => "AGENT",
        /// RFC6350, Section 6.6.6
        Emergency => "EMERGENCY",
        /// RFC6350, Section 6.4.1
        Text => "TEXT",
        /// RFC6350, Section 6.4.1
        Voice => "VOICE",
        /// RFC6350, Section 6.4.1
        Fax => "FAX",
        /// RFC6350, Section 6.4.1
        Cell => "CELL",
        /// RFC6350, Section 6.4.1
        Video => "VIDEO",
        /// RFC6350, Section 6.4.1
        Pager => "PAGER",
        /// RFC6350, Section 6.4.1
        Textphone => "TEXTPHONE",
        /// RFC7852
        MainNumber => "MAIN-NUMBER",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum VCardGramGender, archived as ArchivedVCardGramGender {
        /// RFC9554, Section 3.2
        Animate => "ANIMATE",
        /// RFC9554, Section 3.2
        Common => "COMMON",
        /// RFC9554, Section 3.2
        Feminine => "FEMININE",
        /// RFC9554, Section 3.2
        Inanimate => "INANIMATE",
        /// RFC9554, Section 3.2
        Masculine => "MASCULINE",
        /// RFC9554, Section 3.2
        Neuter => "NEUTER",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum VCardSex, archived as ArchivedVCardSex {
        Male => "M",
        Female => "F",
        Other => "O",
        NoneOrNotApplicable => "N",
        Unknown => "U",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum VCardKind, archived as ArchivedVCardKind {
        /// RFC6350, Section 6.1.4
        Individual => "INDIVIDUAL",
        /// RFC6350, Section 6.1.4
        Group => "GROUP",
        /// RFC6350, Section 6.1.4
        Org => "ORG",
        /// RFC6350, Section 6.1.4
        Location => "LOCATION",
        /// RFC6473, Section 3
        Application => "APPLICATION",
        /// RFC6869, Section 3
        Device => "DEVICE",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ValueSeparator {
    None,
    Comma,
    Semicolon,
    SemicolonAndComma,
    Skip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ValueType {
    Vcard(VCardValueType),
    Kind,
    Sex,
    GramGender,
}

impl ValueType {
    pub fn unwrap_vcard(self) -> VCardValueType {
        match self {
            ValueType::Vcard(v) => v,
            _ => VCardValueType::Text,
        }
    }
}

impl VCard {
    pub fn parse(value: impl AsRef<str>) -> Result<Self, Entry> {
        let mut parser = Parser::new(value.as_ref());
        match parser.entry() {
            Entry::VCard(vcard) => Ok(vcard),
            other => Err(other),
        }
    }

    /// Parses as [`VCard::parse`] does, and also returns what the parser
    /// skipped or repaired in the input (see [`Parser::with_diagnostics`]).
    /// [`VCard::diagnostics`] reports what the parsed vCard keeps but does
    /// not interpret.
    pub fn parse_with_diagnostics(
        value: impl AsRef<str>,
    ) -> Result<(Self, Vec<crate::diagnostic::Diagnostic>), Entry> {
        let mut parser = Parser::new(value.as_ref()).with_diagnostics();
        match parser.entry() {
            Entry::VCard(vcard) => Ok((vcard, parser.take_diagnostics())),
            other => Err(other),
        }
    }
}
