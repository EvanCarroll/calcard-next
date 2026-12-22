/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The positions of typed JSCalendar objects (draft-ietf-calext-jscalendarbis),
//! for checking `@type` (Section 1.4.3).

use crate::json::{JsonPointer, Key};
use crate::{
    common::jstype::{self, Slot, TypeSchema, Typed},
    error::TypeError,
    jscalendar::{JSCalendar, JSCalendarId, JSCalendarProperty, JSCalendarType, JSCalendarValue},
};
use std::marker::PhantomData;

pub(crate) struct CalendarSchema<I, B>(PhantomData<(I, B)>);

impl<I: JSCalendarId, B: JSCalendarId> TypeSchema for CalendarSchema<I, B> {
    type P = JSCalendarProperty<I>;
    type E = JSCalendarValue<I, B>;
    type Type = JSCalendarType;

    /// A Group, or an Event or Task without an enclosing Group. The topmost
    /// object "MUST have the "@type" property set" (Section 1.4.3).
    const ROOT: Typed<JSCalendarType> = Typed::one(&[
        JSCalendarType::Group,
        JSCalendarType::Event,
        JSCalendarType::Task,
    ]);

    fn type_key() -> Key<'static, Self::P> {
        Key::Property(JSCalendarProperty::Type)
    }

    /// The type signatures of draft-ietf-calext-jscalendarbis, Sections 3
    /// and 4. Properties this implementation does not model, such as
    /// `localizations` and `timeZones`, are not checked.
    fn slot(parent: JSCalendarType, key: &Self::P) -> Option<Slot<JSCalendarType>> {
        use JSCalendarProperty as P;
        use JSCalendarType as T;

        let typed = match (parent, key) {
            // "entries: (Task|Event)[] (mandatory). ... Implementations MUST
            // ignore entries of unknown type." (Section 4.3.1)
            (T::Group, P::Entries) => Typed::array(&[T::Event, T::Task]).open(),
            (T::Group, P::Links) => Typed::map(&[T::Link]),
            (T::Event | T::Task, P::Locations) => Typed::map(&[T::Location]),
            (T::Event | T::Task, P::VirtualLocations) => Typed::map(&[T::VirtualLocation]),
            (T::Event | T::Task, P::Links) => Typed::map(&[T::Link]),
            (T::Event | T::Task, P::Participants) => Typed::map(&[T::Participant]),
            (T::Event | T::Task, P::Alerts) => Typed::map(&[T::Alert]),
            (T::Event | T::Task, P::RelatedTo) => Typed::map(&[T::Relation]),
            (T::Event | T::Task, P::RecurrenceRule) => Typed::one(&[T::RecurrenceRule]),
            (T::Event | T::Task, P::RecurrenceOverrides) => return Some(Slot::Patch(parent)),
            (T::Location | T::Participant, P::Links) => Typed::map(&[T::Link]),
            (T::RecurrenceRule, P::ByDay) => Typed::array(&[T::NDay]),
            // "trigger: OffsetTrigger|AbsoluteTrigger|UnknownTrigger
            // (mandatory; defaultType: OffsetTrigger)". An UnknownTrigger has
            // an "@type" that is not recognized (Section 3.5.1).
            (T::Alert, P::Trigger) => Typed::one(&[T::OffsetTrigger, T::AbsoluteTrigger])
                .default(T::OffsetTrigger)
                .open(),
            (T::Alert, P::RelatedTo) => Typed::map(&[T::Relation]),
            _ => return None,
        };
        Some(Slot::Typed(typed))
    }

    fn type_of(value: &Self::E) -> Option<JSCalendarType> {
        match value {
            JSCalendarValue::Type(typ) => Some(*typ),
            _ => None,
        }
    }

    fn name(typ: JSCalendarType) -> &'static str {
        typ.as_str()
    }

    fn pointer(key: &Self::P) -> Option<&JsonPointer<Self::P>> {
        match key {
            JSCalendarProperty::Pointer(pointer) => Some(pointer),
            _ => None,
        }
    }
}

impl<I: JSCalendarId, B: JSCalendarId> JSCalendar<'_, I, B> {
    /// Checks that the `@type` of each object fits its position
    /// (draft-ietf-calext-jscalendarbis, Section 1.4.3): the topmost object
    /// must be a Group, Event or Task, each Group entry must have `@type`,
    /// and an object that sets `@type` elsewhere must name a type its
    /// property allows, as `"Participant"` in `participants`. Patches in
    /// `recurrenceOverrides` are checked at the position their pointer sets.
    /// A Group entry or alert trigger of a type this implementation does not
    /// know is accepted, as the specification requires. The other properties
    /// of each type are not checked.
    ///
    /// [`JSCalendar::parse`] runs this check. [`JSCalendar::into_icalendar`]
    /// and [`JSCalendar::expand_between`] run it for a value that was not
    /// parsed, or that changed since: one from [`JSCalendar::new`] or an
    /// iCalendar conversion, one changed through
    /// [`JSCalendar::as_value_mut`], and one whose upgrade from 1.0 moved an
    /// object to a property with a type (see [`JSCalendar::upgrade`]). A
    /// value that already passed is not checked again, here or there.
    pub fn validate(&self) -> Result<(), TypeError> {
        if self.is_type_checked() {
            Ok(())
        } else {
            jstype::validate::<CalendarSchema<I, B>>(self.as_value())
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::jscalendar::JSCalendar;
    use crate::json::{Key, Value};

    type Calendar<'x> = JSCalendar<'x, String, String>;

    const V2: &str = r#"{"@type": "Event", "version": "2.0", "uid": "a",
        "start": "2026-01-01T00:00:00",
        "recurrenceRule": {"@type": "RecurrenceRule", "frequency": "daily"}}"#;
    const V1_RULE: &str = r#"{"@type": "Event", "uid": "a", "start": "2026-01-01T00:00:00",
        "recurrenceRules": [{"@type": "RecurrenceRule", "frequency": "daily"}]}"#;
    const V1_BAD_RULE: &str = r#"{"@type": "Event", "uid": "a", "start": "2026-01-01T00:00:00",
        "recurrenceRules": [{"@type": "Link", "frequency": "daily"}]}"#;
    const V1_PLAIN: &str = r##"{"@type": "Event", "uid": "a", "start": "2026-01-01T00:00:00",
        "color": "#abc", "replyTo": {"imip": "mailto:a@example.com"}}"##;

    /// The check runs in `parse`, and is not due again until the value
    /// changes.
    #[test]
    fn parsed_value_is_checked_once() {
        let calendar = Calendar::parse(V2).unwrap();
        assert!(calendar.is_type_checked());
        assert!(calendar.clone().is_type_checked());

        let unparsed = Calendar::new(Value::parse_json(V2).unwrap());
        assert!(!unparsed.is_type_checked());
        assert_eq!(unparsed, calendar);
    }

    #[test]
    fn mutable_access_makes_the_check_due() {
        let mut calendar = Calendar::parse(V2).unwrap();
        let object = calendar.as_value_mut().as_object_mut().unwrap();
        object.insert(Key::Borrowed("@type"), Value::Str("Link".into()));
        assert!(!calendar.is_type_checked());
        assert!(calendar.validate().is_err());
        assert!(calendar.into_icalendar().is_err());
    }

    /// An upgrade keeps the result of the check unless it moves a rule to
    /// `recurrenceRule`, where its `@type` is checked.
    #[test]
    fn upgrade_makes_the_check_due_only_for_a_moved_rule() {
        let mut plain = Calendar::parse(V1_PLAIN).unwrap();
        plain.upgrade();
        assert!(plain.is_type_checked());

        let mut current = Calendar::parse(V2).unwrap();
        current.upgrade();
        assert!(current.is_type_checked());

        let mut rule = Calendar::parse(V1_RULE).unwrap();
        rule.upgrade();
        assert!(!rule.is_type_checked());
        assert!(rule.validate().is_ok());

        // The 1.0 `recurrenceRules` is not a typed property, so the wrong
        // `@type` of its rule is only an error once the rule has moved.
        let bad_rule = Calendar::parse(V1_BAD_RULE).unwrap();
        assert!(bad_rule.is_type_checked());
        assert!(bad_rule.clone().into_icalendar().is_err());
        let start = "2026-01-01T00:00:00Z".parse().unwrap();
        let end = "2026-01-03T00:00:00Z".parse().unwrap();
        let expand = bad_rule.expand_between(jiff::tz::TimeZone::UTC, start, end, 10);
        assert_eq!(expand.errors.len(), 1);
    }
}
