/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use crate::common::{
    CalendarScale, Data, IanaParse, IanaType, LinkRelation, PartialDateTime,
    iana::{iana_enum, persisted},
};
use std::hash::{Hash, Hasher};

pub mod builder;
pub mod dates;
mod diagnostic;
pub mod parser;
pub mod timezone;
pub mod types;
pub mod utils;
pub(crate) mod view;
pub mod writer;

/// The native types, under the names that the methods written once for
/// them and for their archived forms use (see
/// [`for_both_families`](crate::common::iana::for_both_families)).
pub(crate) mod native {
    pub(crate) use super::{
        ICalendar as Calendar, ICalendarComponent as Component,
        ICalendarComponentType as ComponentType, ICalendarDuration as Duration,
        ICalendarEntry as Entry, ICalendarParameter as Param, ICalendarParameterName as ParamName,
        ICalendarParameterValue as ParamValue, ICalendarPeriod as Period,
        ICalendarProperty as Property, ICalendarRecurrenceRule as Rule, ICalendarStatus as Status,
        ICalendarTransparency as Transparency, ICalendarValue as Value, Uri as UriValue,
    };
    pub(crate) use crate::common::PartialDateTime as DateTime;

    pub(crate) type ComponentId = u32;
}

/// The archived types, under the same names as [`native`].
#[cfg(feature = "rkyv")]
pub(crate) mod archived {
    pub(crate) use super::{
        ArchivedICalendar as Calendar, ArchivedICalendarComponent as Component,
        ArchivedICalendarComponentType as ComponentType, ArchivedICalendarDuration as Duration,
        ArchivedICalendarEntry as Entry, ArchivedICalendarParameter as Param,
        ArchivedICalendarParameterName as ParamName, ArchivedICalendarParameterValue as ParamValue,
        ArchivedICalendarPeriod as Period, ArchivedICalendarProperty as Property,
        ArchivedICalendarRecurrenceRule as Rule, ArchivedICalendarStatus as Status,
        ArchivedICalendarTransparency as Transparency, ArchivedICalendarValue as Value,
        ArchivedUri as UriValue,
    };
    pub(crate) use crate::common::ArchivedPartialDateTime as DateTime;

    pub(crate) type ComponentId = rkyv::primitive::ArchivedU32;
}

persisted! {
    #[derive(Debug, Default, Clone, PartialEq, Eq)]
    pub struct ICalendar {
        pub components: Vec<ICalendarComponent>,
    }

    #[derive(Debug, Default, Clone, PartialEq, Eq, PartialOrd, Ord)]
    pub struct ICalendarComponent {
        pub component_type: ICalendarComponentType,
        pub entries: Vec<ICalendarEntry>,
        pub component_ids: Vec<u32>,
    }

    #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
    pub struct ICalendarEntry {
        pub name: ICalendarProperty,
        pub params: Vec<ICalendarParameter>,
        pub values: Vec<ICalendarValue>,
    }

    #[derive(Debug, Clone, PartialEq, PartialOrd)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarValue {
        Binary(Vec<u8>),
        Boolean(bool),
        Uri(Uri),
        PartialDateTime(Box<PartialDateTime>),
        Duration(ICalendarDuration),
        RecurrenceRule(Box<ICalendarRecurrenceRule>),
        Period(ICalendarPeriod),
        Float(f64),
        Integer(i64),
        Text(String),
        CalendarScale(CalendarScale),
        Method(ICalendarMethod),
        Classification(ICalendarClassification),
        Status(ICalendarStatus),
        Transparency(ICalendarTransparency),
        Action(ICalendarAction),
        BusyType(ICalendarFreeBusyType),
        ParticipantType(ICalendarParticipantType),
        ResourceType(ICalendarResourceType),
        Proximity(ICalendarProximityValue),
    }

    #[derive(Debug, Default, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct ICalendarRecurrenceRule {
        pub freq: ICalendarFrequency,
        pub until: Option<PartialDateTime>,
        pub count: Option<u32>,
        pub interval: Option<u16>,
        pub bysecond: Vec<u8>,
        pub byminute: Vec<u8>,
        pub byhour: Vec<u8>,
        pub byday: Vec<ICalendarDay>,
        pub bymonthday: Vec<i8>,
        pub byyearday: Vec<i16>,
        pub byweekno: Vec<i8>,
        pub bymonth: Vec<ICalendarMonth>,
        pub bysetpos: Vec<i32>,
        pub wkst: Option<ICalendarWeekday>,
        pub rscale: Option<CalendarScale>,
        pub skip: Option<ICalendarSkip>,
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[repr(u8)]
    pub enum ICalendarSkip, archived as ArchivedICalendarSkip {
        Omit => "OMIT",
        Backward => "BACKWARD",
        Forward => "FORWARD",
    }
}

persisted! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct ICalendarDay {
        pub ordwk: Option<i16>,
        pub weekday: ICalendarWeekday,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[repr(transparent)]
    pub struct ICalendarMonth(i8);
}

iana_enum! {
    #[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[repr(u8)]
    pub enum ICalendarFrequency, archived as ArchivedICalendarFrequency {
        Yearly = 0 => "YEARLY",
        Monthly = 1 => "MONTHLY",
        Weekly = 2 => "WEEKLY",
        #[default]
        Daily = 3 => "DAILY",
        Hourly = 4 => "HOURLY",
        Minutely = 5 => "MINUTELY",
        Secondly = 6 => "SECONDLY",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum ICalendarWeekday, archived as ArchivedICalendarWeekday {
        Sunday => "SU",
        Monday => "MO",
        Tuesday => "TU",
        Wednesday => "WE",
        Thursday => "TH",
        Friday => "FR",
        Saturday => "SA",
    }
}

persisted! {
    #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarPeriod {
        Range {
            start: PartialDateTime,
            end: PartialDateTime,
        },
        Duration {
            start: PartialDateTime,
            duration: ICalendarDuration,
        },
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarAction, archived as ArchivedICalendarAction {
        /// RFC5545, Section 3.8.6.1
        Audio => "AUDIO",
        /// RFC5545, Section 3.8.6.1
        Display => "DISPLAY",
        /// RFC5545, Section 3.8.6.1
        Email => "EMAIL",
        /// RFC2445, Section 4.8.6.1
        Procedure => "PROCEDURE",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarUserTypes, archived as ArchivedICalendarUserTypes {
        /// RFC5545, Section 3.2.3
        Individual => "INDIVIDUAL",
        /// RFC5545, Section 3.2.3
        Group => "GROUP",
        /// RFC5545, Section 3.2.3
        Resource => "RESOURCE",
        /// RFC5545, Section 3.2.3
        Room => "ROOM",
        /// RFC5545, Section 3.2.3
        Unknown => "UNKNOWN",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarClassification, archived as ArchivedICalendarClassification {
        /// RFC5545, Section 3.8.1.3
        Public => "PUBLIC",
        /// RFC5545, Section 3.8.1.3
        Private => "PRIVATE",
        /// RFC5545, Section 3.8.1.3
        Confidential => "CONFIDENTIAL",
    }
}

iana_enum! {
    #[derive(Debug, Default, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub enum ICalendarComponentType, archived as ArchivedICalendarComponentType {
        _ => Other(String),
        /// RFC5545, Section 3.4
        #[default]
        VCalendar => "VCALENDAR",
        /// RFC5545, Section 3.6.1
        VEvent => "VEVENT",
        /// RFC5545, Section 3.6.2
        VTodo => "VTODO",
        /// RFC5545, Section 3.6.3
        VJournal => "VJOURNAL",
        /// RFC5545, Section 3.6.4
        VFreebusy => "VFREEBUSY",
        /// RFC5545, Section 3.6.5
        VTimezone => "VTIMEZONE",
        /// RFC5545, Section 3.6.6
        VAlarm => "VALARM",
        /// RFC5545, Section 3.6.5
        Standard => "STANDARD",
        /// RFC5545, Section 3.6.5
        Daylight => "DAYLIGHT",
        /// RFC7953, Section 3.1
        VAvailability => "VAVAILABILITY",
        /// RFC7953, Section 3.1
        Available => "AVAILABLE",
        /// RFC9073, Section 7.1
        Participant => "PARTICIPANT",
        /// RFC9073, Section 7.2; RFC Errata 7381
        VLocation => "VLOCATION",
        /// RFC9073, Section 7.3
        VResource => "VRESOURCE",
        /// draft-ietf-calext-ical-tasks-14
        VStatus => "VSTATUS",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarDisplayType, archived as ArchivedICalendarDisplayType {
        /// RFC7986, Section 6.1
        Badge => "BADGE",
        /// RFC7986, Section 6.1
        Graphic => "GRAPHIC",
        /// RFC7986, Section 6.1
        Fullsize => "FULLSIZE",
        /// RFC7986, Section 6.1
        Thumbnail => "THUMBNAIL",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarFeatureType, archived as ArchivedICalendarFeatureType {
        /// RFC7986, Section 6.3
        Audio => "AUDIO",
        /// RFC7986, Section 6.3
        Chat => "CHAT",
        /// RFC7986, Section 6.3
        Feed => "FEED",
        /// RFC7986, Section 6.3
        Moderator => "MODERATOR",
        /// RFC7986, Section 6.3
        Phone => "PHONE",
        /// RFC7986, Section 6.3
        Screen => "SCREEN",
        /// RFC7986, Section 6.3
        Video => "VIDEO",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarFreeBusyType, archived as ArchivedICalendarFreeBusyType {
        /// RFC5545, Section 3.2.9
        Free => "FREE",
        /// RFC5545, Section 3.2.9
        Busy => "BUSY",
        /// RFC5545, Section 3.2.9
        BusyUnavailable => "BUSY-UNAVAILABLE",
        /// RFC5545, Section 3.2.9
        BusyTentative => "BUSY-TENTATIVE",
    }
}

iana_enum! {
    #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarMethod, archived as ArchivedICalendarMethod {
        /// RFC5546
        Publish => "PUBLISH",
        /// RFC5546
        Request => "REQUEST",
        /// RFC5546
        Reply => "REPLY",
        /// RFC5546
        Add => "ADD",
        /// RFC5546
        Cancel => "CANCEL",
        /// RFC5546
        Refresh => "REFRESH",
        /// RFC5546
        Counter => "COUNTER",
        /// RFC5546
        Declinecounter => "DECLINECOUNTER",
    }
}

persisted! {
    #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct ICalendarParameter {
        pub name: ICalendarParameterName,
        pub value: ICalendarParameterValue,
    }

    #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarParameterValue {
        Text(String),
        Integer(u64),
        Bool(bool),
        Uri(Uri),
        Cutype(ICalendarUserTypes),
        Fbtype(ICalendarFreeBusyType),
        Partstat(ICalendarParticipationStatus),
        Related(ICalendarRelated),
        Reltype(ICalendarRelationshipType),
        Role(ICalendarParticipationRole),
        ScheduleAgent(ICalendarScheduleAgentValue),
        ScheduleForceSend(ICalendarScheduleForceSendValue),
        Value(ICalendarValueType),
        Display(ICalendarDisplayType),
        Feature(ICalendarFeatureType),
        Duration(ICalendarDuration),
        Linkrel(LinkRelation),
        Null,
    }
}

iana_enum! {
    #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub enum ICalendarParameterName, archived as ArchivedICalendarParameterName {
        _ => Other(String),
        /// RFC5545, Section 3.2.1
        Altrep => "ALTREP",
        /// RFC5545, Section 3.2.2
        Cn => "CN",
        /// RFC5545, Section 3.2.3
        Cutype => "CUTYPE",
        /// RFC5545, Section 3.2.4
        DelegatedFrom => "DELEGATED-FROM",
        /// RFC5545, Section 3.2.5
        DelegatedTo => "DELEGATED-TO",
        /// RFC5545, Section 3.2.6
        Dir => "DIR",
        /// RFC5545, Section 3.2.8
        Fmttype => "FMTTYPE",
        /// RFC5545, Section 3.2.9
        Fbtype => "FBTYPE",
        /// RFC5545, Section 3.2.10
        Language => "LANGUAGE",
        /// RFC5545, Section 3.2.11
        Member => "MEMBER",
        /// RFC5545, Section 3.2.12
        Partstat => "PARTSTAT",
        /// RFC5545, Section 3.2.13
        Range => "RANGE",
        /// RFC5545, Section 3.2.14
        Related => "RELATED",
        /// RFC5545, Section 3.2.15
        Reltype => "RELTYPE",
        /// RFC5545, Section 3.2.16
        Role => "ROLE",
        /// RFC5545, Section 3.2.17
        Rsvp => "RSVP",
        /// RFC6638, Section 7.1
        ScheduleAgent => "SCHEDULE-AGENT",
        /// RFC6638, Section 7.2
        ScheduleForceSend => "SCHEDULE-FORCE-SEND",
        /// RFC6638, Section 7.3
        ScheduleStatus => "SCHEDULE-STATUS",
        /// RFC5545, Section 3.2.18
        SentBy => "SENT-BY",
        /// RFC5545, Section 3.2.19
        Tzid => "TZID",
        /// RFC5545, Section 3.2.20
        Value => "VALUE",
        /// RFC7986, Section 6.1
        Display => "DISPLAY",
        /// RFC7986, Section 6.2
        Email => "EMAIL",
        /// RFC7986, Section 6.3
        Feature => "FEATURE",
        /// RFC7986, Section 6.4
        Label => "LABEL",
        /// RFC8607, Section 4.1
        Size => "SIZE",
        /// RFC8607, Section 4.2
        Filename => "FILENAME",
        /// RFC8607, Section 4.3
        ManagedId => "MANAGED-ID",
        /// RFC9073, Section 5.1
        Order => "ORDER",
        /// RFC9073, Section 5.2
        Schema => "SCHEMA",
        /// RFC9073, Section 5.3
        Derived => "DERIVED",
        /// RFC9253, Section 6.2
        Gap => "GAP",
        /// RFC9253, Section 6.1
        Linkrel => "LINKREL",
        /// draft-ietf-calext-jscalendar-icalendar
        Jsptr => "JSPTR",
        /// draft-ietf-calext-jscalendar-icalendar
        Jsid => "JSID",
    }
}

persisted! {
    #[derive(Debug, Default, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct ICalendarDuration {
        pub neg: bool,
        pub weeks: u32,
        pub days: u32,
        pub hours: u32,
        pub minutes: u32,
        pub seconds: u32,
    }

    #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum Uri {
        Data(Data),
        Location(String),
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum ICalendarRelated, archived as ArchivedICalendarRelated {
        Start => "START",
        End => "END",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarParticipantType, archived as ArchivedICalendarParticipantType {
        /// RFC9073, Section 6.2
        Active => "ACTIVE",
        /// RFC9073, Section 6.2
        Inactive => "INACTIVE",
        /// RFC9073, Section 6.2
        Sponsor => "SPONSOR",
        /// RFC9073, Section 6.2
        Contact => "CONTACT",
        /// RFC9073, Section 6.2
        BookingContact => "BOOKING-CONTACT",
        /// RFC9073, Section 6.2
        EmergencyContact => "EMERGENCY-CONTACT",
        /// RFC9073, Section 6.2
        PublicityContact => "PUBLICITY-CONTACT",
        /// RFC9073, Section 6.2
        PlannerContact => "PLANNER-CONTACT",
        /// RFC9073, Section 6.2
        Performer => "PERFORMER",
        /// RFC9073, Section 6.2
        Speaker => "SPEAKER",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarParticipationRole, archived as ArchivedICalendarParticipationRole {
        /// RFC5545, Section 3.2.16
        Chair => "CHAIR",
        /// RFC5545, Section 3.2.16
        ReqParticipant => "REQ-PARTICIPANT",
        /// RFC5545, Section 3.2.16
        OptParticipant => "OPT-PARTICIPANT",
        /// RFC5545, Section 3.2.16
        NonParticipant => "NON-PARTICIPANT",
        /// JSCalendar
        Owner => "OWNER",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarStatus, archived as ArchivedICalendarStatus {
        /// RFC5545, Section 3.8.1
        Tentative => "TENTATIVE",
        /// RFC5545, Section 3.8.1
        Confirmed => "CONFIRMED",
        /// RFC5545, Section 3.8.1
        Cancelled => "CANCELLED",
        /// RFC5545, Section 3.8.1
        NeedsAction => "NEEDS-ACTION",
        /// RFC5545, Section 3.8.1
        Completed => "COMPLETED",
        /// RFC5545, Section 3.8.1
        InProcess => "IN-PROCESS",
        /// RFC5545, Section 3.8.1
        Draft => "DRAFT",
        /// RFC5545, Section 3.8.1
        Final => "FINAL",
        /// draft-ietf-calext-ical-tasks
        Failed => "FAILED",
        /// draft-ietf-calext-ical-tasks
        Pending => "PENDING",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarParticipationStatus, archived as ArchivedICalendarParticipationStatus {
        /// RFC5545, Section 3.2.12
        NeedsAction => "NEEDS-ACTION",
        /// RFC5545, Section 3.2.12
        Accepted => "ACCEPTED",
        /// RFC5545, Section 3.2.12
        Declined => "DECLINED",
        /// RFC5545, Section 3.2.12
        Tentative => "TENTATIVE",
        /// RFC5545, Section 3.2.12
        Delegated => "DELEGATED",
        /// RFC5545, Section 3.2.12
        Completed => "COMPLETED",
        /// RFC5545, Section 3.2.12
        InProcess => "IN-PROCESS",
        /// draft-ietf-calext-ical-tasks
        Failed => "FAILED",
    }
}

iana_enum! {
    #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarProperty, archived as ArchivedICalendarProperty {
        Begin => "BEGIN",
        End => "END",
        _ => Other(String),
        /// RFC5545, Section 3.7.1
        Calscale => "CALSCALE",
        /// RFC5545, Section 3.7.2
        Method => "METHOD",
        /// RFC5545, Section 3.7.3
        Prodid => "PRODID",
        /// RFC5545, Section 3.7.4
        Version => "VERSION",
        /// RFC5545, Section 3.8.1.1
        Attach => "ATTACH",
        /// RFC5545, Section 3.8.1.2; RFC7986, Section 5.6
        Categories => "CATEGORIES",
        /// RFC5545, Section 3.8.1.3
        Class => "CLASS",
        /// RFC5545, Section 3.8.1.4
        Comment => "COMMENT",
        /// RFC5545, Section 3.8.1.5; RFC7986, Section 5.2
        Description => "DESCRIPTION",
        /// RFC5545, Section 3.8.1.6
        Geo => "GEO",
        /// RFC5545, Section 3.8.1.7
        Location => "LOCATION",
        /// RFC5545, Section 3.8.1.8
        PercentComplete => "PERCENT-COMPLETE",
        /// RFC5545, Section 3.8.1.9
        Priority => "PRIORITY",
        /// RFC5545, Section 3.8.1.10
        Resources => "RESOURCES",
        /// RFC5545, Section 3.8.1.11
        Status => "STATUS",
        /// RFC5545, Section 3.8.1.12
        Summary => "SUMMARY",
        /// RFC5545, Section 3.8.2.1
        Completed => "COMPLETED",
        /// RFC5545, Section 3.8.2.2
        Dtend => "DTEND",
        /// RFC5545, Section 3.8.2.3
        Due => "DUE",
        /// RFC5545, Section 3.8.2.4
        Dtstart => "DTSTART",
        /// RFC5545, Section 3.8.2.5
        Duration => "DURATION",
        /// RFC5545, Section 3.8.2.6
        Freebusy => "FREEBUSY",
        /// RFC5545, Section 3.8.2.7
        Transp => "TRANSP",
        /// RFC5545, Section 3.8.3.1
        Tzid => "TZID",
        /// RFC5545, Section 3.8.3.2
        Tzname => "TZNAME",
        /// RFC5545, Section 3.8.3.3
        Tzoffsetfrom => "TZOFFSETFROM",
        /// RFC5545, Section 3.8.3.4
        Tzoffsetto => "TZOFFSETTO",
        /// RFC5545, Section 3.8.3.5
        Tzurl => "TZURL",
        /// RFC5545, Section 3.8.4.1
        Attendee => "ATTENDEE",
        /// RFC5545, Section 3.8.4.2
        Contact => "CONTACT",
        /// RFC5545, Section 3.8.4.3
        Organizer => "ORGANIZER",
        /// RFC5545, Section 3.8.4.4
        RecurrenceId => "RECURRENCE-ID",
        /// RFC5545, Section 3.8.4.5; RFC9253, Section 9.1
        RelatedTo => "RELATED-TO",
        /// RFC5545, Section 3.8.4.6; RFC7986, Section 5.5
        Url => "URL",
        /// RFC5545, Section 3.8.4.7; RFC7986, Section 5.3
        Uid => "UID",
        /// RFC5545, Section 3.8.5.1
        Exdate => "EXDATE",
        /// RFC2445, Section 4.8.5.2
        Exrule => "EXRULE",
        /// RFC5545, Section 3.8.5.2
        Rdate => "RDATE",
        /// RFC5545, Section 3.8.5.3
        Rrule => "RRULE",
        /// RFC5545, Section 3.8.6.1
        Action => "ACTION",
        /// RFC5545, Section 3.8.6.2
        Repeat => "REPEAT",
        /// RFC5545, Section 3.8.6.3
        Trigger => "TRIGGER",
        /// RFC5545, Section 3.8.7.1
        Created => "CREATED",
        /// RFC5545, Section 3.8.7.2
        Dtstamp => "DTSTAMP",
        /// RFC5545, Section 3.8.7.3; RFC7986, Section 5.4
        LastModified => "LAST-MODIFIED",
        /// RFC5545, Section 3.8.7.4
        Sequence => "SEQUENCE",
        /// RFC5545, Section 3.8.8.3
        RequestStatus => "REQUEST-STATUS",
        /// RFC6321, Section 4.2
        Xml => "XML",
        /// RFC7808, Section 7.1
        Tzuntil => "TZUNTIL",
        /// RFC7808, Section 7.2
        TzidAliasOf => "TZID-ALIAS-OF",
        /// RFC7953, Section 3.2
        Busytype => "BUSYTYPE",
        /// RFC7986, Section 5.1
        Name => "NAME",
        /// RFC7986, Section 5.7
        RefreshInterval => "REFRESH-INTERVAL",
        /// RFC7986, Section 5.8
        Source => "SOURCE",
        /// RFC7986, Section 5.9
        Color => "COLOR",
        /// RFC7986, Section 5.10
        Image => "IMAGE",
        /// RFC7986, Section 5.11
        Conference => "CONFERENCE",
        /// RFC9073, Section 6.4
        CalendarAddress => "CALENDAR-ADDRESS",
        /// RFC9073, Section 6.1
        LocationType => "LOCATION-TYPE",
        /// RFC9073, Section 6.2
        ParticipantType => "PARTICIPANT-TYPE",
        /// RFC9073, Section 6.3
        ResourceType => "RESOURCE-TYPE",
        /// RFC9073, Section 6.6
        StructuredData => "STRUCTURED-DATA",
        /// RFC9073, Section 6.5
        StyledDescription => "STYLED-DESCRIPTION",
        /// RFC9074, Section 6.1
        Acknowledged => "ACKNOWLEDGED",
        /// RFC9074, Section 8.1
        Proximity => "PROXIMITY",
        /// RFC9253, Section 8.1
        Concept => "CONCEPT",
        /// RFC9253, Section 8.2
        Link => "LINK",
        /// RFC9253, Section 8.3
        Refid => "REFID",
        /// draft-ietf-calext-icalendar-jscalendar-extensions
        Coordinates => "COORDINATES",
        /// draft-ietf-calext-icalendar-jscalendar-extensions
        ShowWithoutTime => "SHOW-WITHOUT-TIME",
        /// draft-ietf-calext-jscalendar-icalendar
        Jsid => "JSID",
        /// draft-ietf-calext-jscalendar-icalendar
        Jsprop => "JSPROP",
        /// draft-ietf-calext-ical-tasks
        EstimatedDuration => "ESTIMATED-DURATION",
        /// draft-ietf-calext-ical-tasks
        Reason => "REASON",
        /// draft-ietf-calext-ical-tasks
        Substate => "SUBSTATE",
        /// draft-ietf-calext-ical-tasks
        TaskMode => "TASK-MODE",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarProximityValue, archived as ArchivedICalendarProximityValue {
        /// RFC9074, Section 8.1
        Arrive => "ARRIVE",
        /// RFC9074, Section 8.1
        Depart => "DEPART",
        /// RFC9074, Section 8.1
        Connect => "CONNECT",
        /// RFC9074, Section 8.1
        Disconnect => "DISCONNECT",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarRelationshipType, archived as ArchivedICalendarRelationshipType {
        /// RFC5545, Section 3.2.15
        Child => "CHILD",
        /// RFC5545, Section 3.2.15
        Parent => "PARENT",
        /// RFC5545, Section 3.2.15
        Sibling => "SIBLING",
        /// RFC9074, Section 7.1
        Snooze => "SNOOZE",
        /// RFC9253, Section 5
        Concept => "CONCEPT",
        /// RFC9253, Section 5
        DependsOn => "DEPENDS-ON",
        /// RFC9253, Section 4
        Finishtofinish => "FINISHTOFINISH",
        /// RFC9253, Section 4
        Finishtostart => "FINISHTOSTART",
        /// RFC9253, Section 5
        First => "FIRST",
        /// RFC9253, Section 5
        Next => "NEXT",
        /// RFC9253, Section 5
        Refid => "REFID",
        /// RFC9253, Section 4
        Starttofinish => "STARTTOFINISH",
        /// RFC9253, Section 4
        Starttostart => "STARTTOSTART",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarResourceType, archived as ArchivedICalendarResourceType {
        /// RFC9073, Section 6.3
        Projector => "PROJECTOR",
        /// RFC9073, Section 6.3
        Room => "ROOM",
        /// RFC9073, Section 6.3
        RemoteConferenceAudio => "REMOTE-CONFERENCE-AUDIO",
        /// RFC9073, Section 6.3
        RemoteConferenceVideo => "REMOTE-CONFERENCE-VIDEO",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarScheduleAgentValue, archived as ArchivedICalendarScheduleAgentValue {
        /// RFC6638, Section 7.1
        Server => "SERVER",
        /// RFC6638, Section 7.1
        Client => "CLIENT",
        /// RFC6638, Section 7.1
        None => "NONE",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarScheduleForceSendValue, archived as ArchivedICalendarScheduleForceSendValue {
        /// RFC6638, Section 7.2
        Request => "REQUEST",
        /// RFC6638, Section 7.2
        Reply => "REPLY",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarValueType, archived as ArchivedICalendarValueType {
        /// RFC5545, Section 3.3.1
        Binary => "BINARY",
        /// RFC5545, Section 3.3.2
        Boolean => "BOOLEAN",
        /// RFC5545, Section 3.3.3
        CalAddress => "CAL-ADDRESS",
        /// RFC5545, Section 3.3.4
        Date => "DATE",
        /// RFC5545, Section 3.3.5
        DateTime => "DATE-TIME",
        /// RFC5545, Section 3.3.6
        Duration => "DURATION",
        /// RFC5545, Section 3.3.7
        Float => "FLOAT",
        /// RFC5545, Section 3.3.8
        Integer => "INTEGER",
        /// RFC5545, Section 3.3.9
        Period => "PERIOD",
        /// RFC5545, Section 3.3.10
        Recur => "RECUR",
        /// RFC5545, Section 3.3.11
        Text => "TEXT",
        /// RFC5545, Section 3.3.12
        Time => "TIME",
        /// RFC7265, Section 5
        Unknown => "UNKNOWN",
        /// RFC5545, Section 3.3.13
        Uri => "URI",
        /// RFC5545, Section 3.3.14
        UtcOffset => "UTC-OFFSET",
        /// RFC9253, Section 7
        XmlReference => "XML-REFERENCE",
        /// RFC9253, Section 7
        Uid => "UID",
    }
}

iana_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]
    pub enum ICalendarTransparency, archived as ArchivedICalendarTransparency {
        Opaque => "OPAQUE",
        Transparent => "TRANSPARENT",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ValueSeparator {
    None,
    Comma,
    Semicolon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ValueType {
    Ical(ICalendarValueType),
    CalendarScale,
    Method,
    Classification,
    Status,
    Transparency,
    Action,
    BusyType,
    ParticipantType,
    ResourceType,
    Proximity,
}
