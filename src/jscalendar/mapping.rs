/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The JSCalendar value of each iCalendar enumeration value and the
//! reverse (draft-ietf-calext-jscalendar-icalendar), as `From` where every
//! value has a counterpart and as `TryFrom` where some have none. A failed
//! `TryFrom` returns the value it was given.

use crate::{
    icalendar::{
        ICalendarAction, ICalendarClassification, ICalendarDisplayType, ICalendarFeatureType,
        ICalendarParticipationRole, ICalendarParticipationStatus, ICalendarRelated,
        ICalendarRelationshipType, ICalendarStatus, ICalendarTransparency, ICalendarUserTypes,
    },
    jscalendar::{
        JSCalendarAlertAction, JSCalendarEventStatus, JSCalendarFreeBusyStatus, JSCalendarId,
        JSCalendarLinkDisplay, JSCalendarParticipantKind, JSCalendarParticipantRole,
        JSCalendarParticipationStatus, JSCalendarPrivacy, JSCalendarProgress, JSCalendarProperty,
        JSCalendarRelation, JSCalendarRelativeTo, JSCalendarVirtualLocationFeature,
    },
    json::Number,
};

/// `From` in both directions: each value of one type is one value of the
/// other.
macro_rules! one_to_one {
    ($ical:ident, $js:ident { $($ical_value:ident <=> $js_value:ident),+ $(,)? }) => {
        impl From<$ical> for $js {
            fn from(value: $ical) -> Self {
                match value {
                    $($ical::$ical_value => $js::$js_value,)+
                }
            }
        }

        impl From<$js> for $ical {
            fn from(value: $js) -> Self {
                match value {
                    $($js::$js_value => $ical::$ical_value,)+
                }
            }
        }
    };
}

/// `From` JSCalendar to iCalendar and `TryFrom` iCalendar to JSCalendar:
/// the iCalendar type has values without a JSCalendar counterpart.
macro_rules! js_subset {
    ($ical:ident, $js:ident { $($ical_value:ident <=> $js_value:ident),+ $(,)? }) => {
        impl TryFrom<$ical> for $js {
            type Error = $ical;

            fn try_from(value: $ical) -> Result<Self, $ical> {
                match value {
                    $($ical::$ical_value => Ok($js::$js_value),)+
                    other => Err(other),
                }
            }
        }

        impl From<$js> for $ical {
            fn from(value: $js) -> Self {
                match value {
                    $($js::$js_value => $ical::$ical_value,)+
                }
            }
        }
    };
}

one_to_one!(ICalendarClassification, JSCalendarPrivacy {
    Public <=> Public,
    Private <=> Private,
    Confidential <=> Secret,
});

one_to_one!(ICalendarTransparency, JSCalendarFreeBusyStatus {
    Opaque <=> Busy,
    Transparent <=> Free,
});

one_to_one!(ICalendarRelated, JSCalendarRelativeTo {
    Start <=> Start,
    End <=> End,
});

one_to_one!(ICalendarParticipationRole, JSCalendarParticipantRole {
    Chair <=> Chair,
    ReqParticipant <=> Required,
    OptParticipant <=> Optional,
    NonParticipant <=> Informational,
    Owner <=> Owner,
});

one_to_one!(ICalendarFeatureType, JSCalendarVirtualLocationFeature {
    Audio <=> Audio,
    Chat <=> Chat,
    Feed <=> Feed,
    Moderator <=> Moderator,
    Phone <=> Phone,
    Screen <=> Screen,
    Video <=> Video,
});

one_to_one!(ICalendarDisplayType, JSCalendarLinkDisplay {
    Badge <=> Badge,
    Graphic <=> Graphic,
    Fullsize <=> Fullsize,
    Thumbnail <=> Thumbnail,
});

js_subset!(ICalendarAction, JSCalendarAlertAction {
    Display <=> Display,
    Email <=> Email,
});

js_subset!(ICalendarUserTypes, JSCalendarParticipantKind {
    Individual <=> Individual,
    Group <=> Group,
    Resource <=> Resource,
    Room <=> Location,
});

js_subset!(ICalendarRelationshipType, JSCalendarRelation {
    Child <=> Child,
    Parent <=> Parent,
    Snooze <=> Snooze,
    First <=> First,
    Next <=> Next,
});

js_subset!(ICalendarStatus, JSCalendarEventStatus {
    Tentative <=> Tentative,
    Confirmed <=> Confirmed,
    Cancelled <=> Cancelled,
});

js_subset!(ICalendarStatus, JSCalendarProgress {
    NeedsAction <=> NeedsAction,
    Completed <=> Completed,
    InProcess <=> InProcess,
    Failed <=> Failed,
    Cancelled <=> Cancelled,
});

/// The `participationStatus` of a PARTSTAT. The task values (`COMPLETED`,
/// `IN-PROCESS` and `FAILED`) are "accepted": they convert to `progress`
/// (see `JSCalendarProgress::of_partstat`).
impl From<ICalendarParticipationStatus> for JSCalendarParticipationStatus {
    fn from(value: ICalendarParticipationStatus) -> Self {
        match value {
            ICalendarParticipationStatus::NeedsAction => JSCalendarParticipationStatus::NeedsAction,
            ICalendarParticipationStatus::Declined => JSCalendarParticipationStatus::Declined,
            ICalendarParticipationStatus::Tentative => JSCalendarParticipationStatus::Tentative,
            ICalendarParticipationStatus::Delegated => JSCalendarParticipationStatus::Delegated,
            ICalendarParticipationStatus::Completed
            | ICalendarParticipationStatus::InProcess
            | ICalendarParticipationStatus::Failed
            | ICalendarParticipationStatus::Accepted => JSCalendarParticipationStatus::Accepted,
        }
    }
}

impl From<JSCalendarParticipationStatus> for ICalendarParticipationStatus {
    fn from(value: JSCalendarParticipationStatus) -> Self {
        match value {
            JSCalendarParticipationStatus::NeedsAction => ICalendarParticipationStatus::NeedsAction,
            JSCalendarParticipationStatus::Accepted => ICalendarParticipationStatus::Accepted,
            JSCalendarParticipationStatus::Declined => ICalendarParticipationStatus::Declined,
            JSCalendarParticipationStatus::Tentative => ICalendarParticipationStatus::Tentative,
            JSCalendarParticipationStatus::Delegated => ICalendarParticipationStatus::Delegated,
        }
    }
}

impl JSCalendarProgress {
    /// The `progress` of a task's participant whose PARTSTAT is `partstat`:
    /// one of the values PARTSTAT only has on a VTODO.
    pub(crate) fn of_partstat(partstat: ICalendarParticipationStatus) -> Option<Self> {
        match partstat {
            ICalendarParticipationStatus::Completed => Some(JSCalendarProgress::Completed),
            ICalendarParticipationStatus::InProcess => Some(JSCalendarProgress::InProcess),
            ICalendarParticipationStatus::Failed => Some(JSCalendarProgress::Failed),
            ICalendarParticipationStatus::NeedsAction
            | ICalendarParticipationStatus::Accepted
            | ICalendarParticipationStatus::Declined
            | ICalendarParticipationStatus::Tentative
            | ICalendarParticipationStatus::Delegated => None,
        }
    }

    /// The PARTSTAT of a participant with this `progress`. "cancelled" is
    /// not a progress of a participant (draft-ietf-calext-jscalendarbis,
    /// Section 4.4.5) and has none.
    pub(crate) fn to_partstat(self) -> Option<ICalendarParticipationStatus> {
        match self {
            JSCalendarProgress::NeedsAction => Some(ICalendarParticipationStatus::NeedsAction),
            JSCalendarProgress::InProcess => Some(ICalendarParticipationStatus::InProcess),
            JSCalendarProgress::Completed => Some(ICalendarParticipationStatus::Completed),
            JSCalendarProgress::Failed => Some(ICalendarParticipationStatus::Failed),
            JSCalendarProgress::Cancelled => None,
        }
    }
}

/// The value of an integer property, if both formats allow it: `priority` is
/// 0 to 9, `percentComplete` 0 to 100, and `sequence` not negative. An
/// iCalendar integer has 32 bits (RFC 5545, Section 3.3.8).
pub(super) fn integer_value<I: JSCalendarId>(
    property: &JSCalendarProperty<I>,
    number: Number,
) -> Option<i64> {
    let range = match property {
        JSCalendarProperty::Priority => 0..=9,
        JSCalendarProperty::PercentComplete => 0..=100,
        JSCalendarProperty::Sequence => 0..=i32::MAX,
        _ => i32::MIN..=i32::MAX,
    };
    number
        .to_integer::<i32>()
        .filter(|number| range.contains(number))
        .map(i64::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each JSCalendar value converts to iCalendar and back to itself.
    #[test]
    fn js_values_round_trip() {
        macro_rules! round_trip {
            ($ical:ident, $js:ident: $($value:ident),+) => {
                $(assert_eq!($js::try_from($ical::from($js::$value)), Ok($js::$value));)+
            };
        }
        round_trip!(ICalendarClassification, JSCalendarPrivacy: Public, Private, Secret);
        round_trip!(ICalendarTransparency, JSCalendarFreeBusyStatus: Free, Busy);
        round_trip!(ICalendarRelated, JSCalendarRelativeTo: Start, End);
        round_trip!(
            ICalendarParticipationRole,
            JSCalendarParticipantRole: Owner, Optional, Informational, Chair, Required
        );
        round_trip!(
            ICalendarFeatureType,
            JSCalendarVirtualLocationFeature: Audio, Chat, Feed, Moderator, Phone, Screen, Video
        );
        round_trip!(
            ICalendarDisplayType,
            JSCalendarLinkDisplay: Badge, Graphic, Fullsize, Thumbnail
        );
        round_trip!(ICalendarAction, JSCalendarAlertAction: Display, Email);
        round_trip!(
            ICalendarUserTypes,
            JSCalendarParticipantKind: Individual, Group, Resource, Location
        );
        round_trip!(
            ICalendarRelationshipType,
            JSCalendarRelation: First, Next, Child, Parent, Snooze
        );
        round_trip!(ICalendarStatus, JSCalendarEventStatus: Confirmed, Cancelled, Tentative);
        round_trip!(
            ICalendarStatus,
            JSCalendarProgress: NeedsAction, InProcess, Completed, Failed, Cancelled
        );
        round_trip!(
            ICalendarParticipationStatus,
            JSCalendarParticipationStatus: NeedsAction, Accepted, Declined, Tentative, Delegated
        );
    }

    #[test]
    fn values_without_a_counterpart() {
        assert_eq!(
            JSCalendarAlertAction::try_from(ICalendarAction::Audio),
            Err(ICalendarAction::Audio)
        );
        assert_eq!(
            JSCalendarParticipantKind::try_from(ICalendarUserTypes::Unknown),
            Err(ICalendarUserTypes::Unknown)
        );
        assert_eq!(
            JSCalendarEventStatus::try_from(ICalendarStatus::Completed),
            Err(ICalendarStatus::Completed)
        );
        assert_eq!(
            JSCalendarProgress::try_from(ICalendarStatus::Confirmed),
            Err(ICalendarStatus::Confirmed)
        );
        assert_eq!(JSCalendarProgress::Cancelled.to_partstat(), None);
        assert_eq!(
            JSCalendarProgress::of_partstat(ICalendarParticipationStatus::Accepted),
            None
        );
        for progress in [
            JSCalendarProgress::InProcess,
            JSCalendarProgress::Completed,
            JSCalendarProgress::Failed,
        ] {
            assert_eq!(
                progress
                    .to_partstat()
                    .and_then(JSCalendarProgress::of_partstat),
                Some(progress)
            );
        }
    }
}
