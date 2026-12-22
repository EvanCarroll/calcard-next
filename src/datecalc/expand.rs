/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The expansion of a recurrence set (RFC 5545, Section 3.8.5), shared by
//! iCalendar and JSCalendar: the instances of a rule placed in the time zone
//! of the series, merged with the instances given one by one, within the
//! bounds of a time range.

use super::{
    RRuleIter,
    rrule::{RRule, Until},
};
use crate::{
    common::timezone::Tz,
    error::CalendarErrorType,
    icalendar::{
        ICalendarDuration,
        dates::{CalendarEvent, TimeOrDelta},
    },
};
use jiff::{SignedDuration, Timestamp, ZonedDateTime, civil, tz::TimeZone};
use std::collections::BTreeMap;

/// A local time and the instant it resolves to differ by the UTC offset,
/// which over the history of a time zone changes by at most a day (Samoa
/// skipped one in 2011), and by the length of a daylight saving gap. Local
/// bounds computed from instants are widened by this much.
const LOCAL_MARGIN: SignedDuration = SignedDuration::from_hours(72);

/// How long an instance lasts (RFC 5545, Section 3.3.6): a number of nominal
/// days, which keep the wall time across daylight saving changes, then an
/// exact time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Length {
    pub(crate) days: i64,
    pub(crate) time: SignedDuration,
}

impl Length {
    pub(crate) const ZERO: Length = Length {
        days: 0,
        time: SignedDuration::ZERO,
    };
    pub(crate) const ONE_DAY: Length = Length {
        days: 1,
        time: SignedDuration::ZERO,
    };

    /// An exact length, as from a DATE-TIME DTSTART to its DTEND.
    pub(crate) fn exact(time: SignedDuration) -> Self {
        Length { days: 0, time }
    }

    /// A DURATION value: its weeks and days are nominal, its hours,
    /// minutes and seconds exact.
    pub(crate) fn of(duration: &ICalendarDuration) -> Self {
        let sign = if duration.neg { -1 } else { 1 };
        Length {
            days: sign * (i64::from(duration.weeks) * 7 + i64::from(duration.days)),
            time: SignedDuration::from_secs(
                sign * (i64::from(duration.hours) * 3600
                    + i64::from(duration.minutes) * 60
                    + i64::from(duration.seconds)),
            ),
        }
    }

    /// The length between two DATE values: whole nominal days.
    pub(crate) fn between_dates(start: civil::DateTime, end: civil::DateTime) -> Self {
        let span = start.duration_until(end);
        Length {
            days: span.as_secs().div_euclid(86_400),
            time: SignedDuration::from_secs(span.as_secs().rem_euclid(86_400)),
        }
    }

    /// The end of an instance that starts at `start`: the nominal days are
    /// added on the calendar, then the exact time.
    pub(crate) fn end_of(&self, start: &ZonedDateTime) -> Option<ZonedDateTime> {
        let after_days = if self.days == 0 {
            start.clone()
        } else {
            start
                .checked_add(jiff::Span::new().try_days(self.days).ok()?)
                .ok()?
        };
        after_days.checked_add(self.time).ok()
    }

    /// A time that no instance of this length lasts longer than. `None` if
    /// it is too long to compute with.
    pub(crate) fn at_most(&self) -> Option<SignedDuration> {
        // A nominal day lasts up to two days, where a time zone skips one.
        let days = SignedDuration::from_secs(self.days.max(0).checked_mul(2 * 86_400)?);
        days.checked_add(self.time.max(SignedDuration::ZERO))
    }
}

/// How an instance is tested against a time range (RFC 4791, Section 9.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Overlap {
    /// VEVENT, VJOURNAL, and VTODO with DTSTART and DUE (or no end): the
    /// half-open interval, or the instant, from start to end.
    Interval,
    /// VTODO with DTSTART and DURATION:
    /// "(start <= DTSTART+DURATION) AND ((end > DTSTART) OR (end >= DTSTART+DURATION))".
    TodoDuration,
    /// VTODO with only DUE: "(start < DUE) AND (end >= DUE)".
    TodoDue,
    /// VTODO with COMPLETED (and maybe CREATED), no DTSTART or DUE: the
    /// closed interval from CREATED, or COMPLETED, to COMPLETED.
    Closed,
    /// VTODO with only CREATED: "(end > CREATED)".
    OpenEnded,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Window {
    pub(crate) start: Timestamp,
    pub(crate) end: Timestamp,
}

impl Window {
    pub(crate) fn contains(
        &self,
        event: &CalendarEvent<ZonedDateTime, TimeOrDelta<ZonedDateTime, SignedDuration>>,
        overlap: Overlap,
    ) -> bool {
        let start = event.start.timestamp();
        let end = match &event.end {
            TimeOrDelta::Time(time) => time.timestamp(),
            TimeOrDelta::Delta(delta) => {
                start.checked_add(*delta).unwrap_or(if delta.is_negative() {
                    Timestamp::MIN
                } else {
                    Timestamp::MAX
                })
            }
        };
        match overlap {
            Overlap::Interval if end > start => self.start < end && self.end > start,
            Overlap::Interval => self.start <= start && self.end > start,
            Overlap::TodoDuration => self.start <= end && (self.end > start || self.end >= end),
            Overlap::TodoDue => self.start < start && self.end >= start,
            Overlap::Closed => self.start <= end && self.end >= start,
            Overlap::OpenEnded => self.end > start,
        }
    }

    /// The instant before which an instance generated by a rule cannot be in
    /// the range, so that the rule need not generate it. `shift` is how far
    /// the start of an instance may be from the time the rule generates it
    /// at, and `longest` the longest an instance lasts.
    ///
    /// `None` if there is no such instant: the range has no start, or
    /// `overlap` puts every earlier instance in it.
    pub(crate) fn rule_start(
        &self,
        shift: SignedDuration,
        longest: SignedDuration,
        overlap: Overlap,
    ) -> Option<Timestamp> {
        if overlap == Overlap::OpenEnded || self.start == Timestamp::MIN {
            return None;
        }
        // Every other test requires the range to start at or before the
        // later of the instance's start and end.
        self.start
            .checked_sub(shift.abs())
            .ok()?
            .checked_sub(longest.max(SignedDuration::ZERO))
            .ok()
    }
}

/// An instance start, and its own end if it has one (a PERIOD RDATE, or
/// DTSTART without a rule).
#[derive(Debug, Clone)]
pub(crate) struct Candidate {
    /// When the instance starts.
    pub(crate) start: ZonedDateTime,
    /// The local date-time it was generated at, when that is its identity:
    /// the rule's date-time, which in a daylight saving gap differs from the
    /// start's wall time.
    pub(crate) local: Option<civil::DateTime>,
    /// Its own end, if it has one (a PERIOD RDATE, or DTSTART without a rule).
    pub(crate) end: Option<TimeOrDelta<ZonedDateTime, SignedDuration>>,
}

/// The instances generated by an RRULE whose DTSTART is the local
/// `dt_start`, in `start_tz`. `floating` is set for a DTSTART that is a
/// local time in no time zone, whatever `start_tz` it is placed in.
pub(crate) fn rule_instances(
    mut rrule: RRule,
    dt_start: civil::DateTime,
    start_tz: Tz,
    floating: bool,
) -> Result<RuleInstances, CalendarErrorType> {
    // Out of the range of instants.
    Tz::Floating
        .from_local_datetime(dt_start)
        .ok_or(CalendarErrorType::InvalidDtStart)?;
    let zone = start_tz.to_time_zone();
    // The rule is evaluated on local date-times, but an UNTIL in UTC (or with
    // an offset) is an instant. It is validated and iterated as its wall-clock
    // time in the series' time zone, and the resolved instances are compared
    // with the instant itself: "If the value specified by UNTIL is
    // synchronized with the specified recurrence, this DATE or DATE-TIME
    // becomes the last instance of the recurrence" (RFC 5545, Section
    // 3.3.10). A floating UNTIL is already a local date-time.
    let (local_until, until) = match rrule.until.take() {
        // A rule whose DTSTART is floating "MUST" have a floating UNTIL
        // (RFC 5545, Section 3.3.10); one that does not is read as its UTC
        // wall-clock time, as the conversion to JSCalendar reads it, so both
        // expansions agree.
        Some(Until::Instant(instant)) if floating => (
            Some(instant.to_zoned_datetime(TimeZone::UTC).datetime()),
            None,
        ),
        Some(Until::Instant(instant)) => (
            Some(instant.to_zoned_datetime(zone.clone()).datetime()),
            Some(instant),
        ),
        Some(Until::Local(local)) => (Some(local), None),
        None => (None, None),
    };
    let mut rule = rrule.compile(dt_start, local_until)?;
    if until.is_some()
        && let Some(local) = rule.until
        && let Ok(widened) = local.checked_add(SignedDuration::from_hours(48))
    {
        // A local time in a gap resolves to a later instant, and one in a
        // fold to an earlier one, so the local bound is widened by more than
        // any UTC offset change (Samoa skipped a whole day in 2011); the
        // instants decide.
        rule.until = Some(widened);
    }
    Ok(RuleInstances {
        dates: RRuleIter::new(rule, dt_start),
        zone,
        until,
        held: None,
        shifted: BTreeMap::new(),
        skip: None,
    })
}

/// The instances of a rule, placed in the series' time zone.
///
/// Keeps rule instances chronological and distinct after time zone
/// resolution. A local time in a daylight saving gap resolves past the gap
/// (02:30 becomes 03:30), after rule times that follow it locally (03:00),
/// and possibly onto one of them. Such instances wait until the rule reaches
/// their instant, and one that coincides with another instance is dropped:
/// "Duplicate instances are ignored" (RFC 5545, Section 3.8.5.3).
pub(crate) struct RuleInstances {
    /// The rule's local date-times.
    dates: RRuleIter,
    zone: TimeZone,
    /// An UNTIL that is an instant.
    until: Option<Timestamp>,
    /// The next instance at a time that exists, waiting behind earlier
    /// shifted ones.
    held: Option<Candidate>,
    /// Instances shifted past a gap, by instant.
    shifted: BTreeMap<Timestamp, Candidate>,
    /// The instances that need not be generated.
    skip: Option<Skip>,
}

/// The instances of a rule that are not of interest: those before `from`,
/// except at the instants in `keep`.
struct Skip {
    from: Timestamp,
    /// In order, and all before `from`.
    keep: Vec<Timestamp>,
    /// The number of instants in `keep` the rule has passed.
    passed: usize,
    /// The instant the rule last skipped towards.
    sought: Option<Timestamp>,
}

impl RuleInstances {
    /// Whether the search for the rule's next instance was abandoned (see
    /// [`RRuleIter::abandoned_at`]) before `stop` and before UNTIL, so that
    /// instances may be missing. Meaningful once iteration is over.
    pub(crate) fn abandoned_before(&self, stop: Timestamp) -> bool {
        self.dates.abandoned_at().is_some_and(|local| {
            self.resolve(local).is_none_or(|at| {
                let at = at.timestamp();
                at < stop && self.until.is_none_or(|until| at <= until)
            })
        })
    }

    /// Tells the rule that instances at or after `stop` are not of interest,
    /// so that it does not search for them.
    pub(crate) fn stop_at(&mut self, stop: Timestamp) {
        if let Ok(end) = stop
            .to_zoned_datetime(self.zone.clone())
            .datetime()
            .checked_add(LOCAL_MARGIN)
        {
            self.dates.set_end(end);
        }
    }

    /// Tells the rule that instances before `from` are not of interest,
    /// except those at the instants `keep`, so that it may skip them. It
    /// still generates some of them.
    pub(crate) fn skip_before(&mut self, from: Timestamp, mut keep: Vec<Timestamp>) {
        keep.retain(|instant| *instant < from);
        keep.sort_unstable();
        self.skip = Some(Skip {
            from,
            keep,
            passed: 0,
            sought: None,
        });
    }

    /// Skips the rule towards the next instant of interest. The instances
    /// that are held back are of interest; none are when this is called.
    fn skip_ahead(&mut self) {
        let Some(skip) = &mut self.skip else {
            return;
        };
        let target = skip.keep.get(skip.passed).copied().unwrap_or(skip.from);
        if skip.sought.is_some_and(|sought| sought >= target) {
            return;
        }
        skip.sought = Some(target);
        // An instance at or after the instant is at a local time after this.
        if let Ok(local) = target
            .to_zoned_datetime(self.zone.clone())
            .datetime()
            .checked_sub(LOCAL_MARGIN)
        {
            self.dates.seek(local);
        }
    }

    /// A local date-time in the series' time zone. A local time in a gap or
    /// a fold resolves as an explicit date-time would (RFC 5545, Section
    /// 3.3.5; erratum 4271).
    fn resolve(&self, local: civil::DateTime) -> Option<ZonedDateTime> {
        self.zone
            .to_ambiguous_zoned_datetime(local)
            .compatible()
            .ok()
    }

    /// Places a local date-time of the rule in the series' time zone. `None`
    /// if it is past UNTIL.
    fn place(&mut self, local: civil::DateTime) -> Option<Candidate> {
        let start = self.resolve(local)?;
        let instant = start.timestamp();
        if self.until.is_some_and(|until| instant > until) {
            return None;
        }
        if let Some(skip) = &mut self.skip {
            // The rule is past the instants up to this one. A later local
            // time resolves to an earlier instant only next to an instance
            // shifted past a gap, which holds back skipping.
            while skip
                .keep
                .get(skip.passed)
                .is_some_and(|keep| *keep <= instant)
            {
                skip.passed += 1;
            }
        }
        Some(Candidate {
            start,
            local: Some(local),
            end: None,
        })
    }
}

impl Iterator for RuleInstances {
    type Item = Candidate;

    fn next(&mut self) -> Option<Candidate> {
        loop {
            if let Some(held) = self.held.take() {
                let instant = held.start.timestamp();
                match self.shifted.first_key_value() {
                    Some((&first, _)) if first < instant => {
                        self.held = Some(held);
                        return self.shifted.pop_first().map(|(_, shifted)| shifted);
                    }
                    Some((&first, _)) if first == instant => {
                        // The same instance; the one at an existing time stays.
                        self.shifted.pop_first();
                    }
                    _ => {}
                }
                return Some(held);
            }
            if self.shifted.is_empty() {
                self.skip_ahead();
            }
            let Some(date) = self.dates.next() else {
                return self.shifted.pop_first().map(|(_, shifted)| shifted);
            };
            match self.place(date) {
                Some(candidate)
                    if candidate
                        .local
                        .is_some_and(|local| local != candidate.start.datetime()) =>
                {
                    self.shifted
                        .entry(candidate.start.timestamp())
                        .or_insert(candidate);
                }
                Some(candidate) => self.held = Some(candidate),
                None => {}
            }
        }
    }
}

/// The instances a series generates without RDATE or overrides: those of its
/// rule, or else DTSTART alone, if it is an instance.
enum Generated<'a> {
    Rule(&'a mut RuleInstances),
    Lone(Option<Candidate>),
}

impl Iterator for Generated<'_> {
    type Item = Candidate;

    fn next(&mut self) -> Option<Candidate> {
        match self {
            Generated::Rule(rule) => rule.next(),
            Generated::Lone(lone) => lone.take(),
        }
    }
}

/// Merges two chronological candidate streams. An instant in both is
/// generated once; an end of its own (from a PERIOD RDATE) wins.
struct Merge<A: Iterator<Item = Candidate>, B: Iterator<Item = Candidate>> {
    a: std::iter::Peekable<A>,
    b: std::iter::Peekable<B>,
}

impl<A: Iterator<Item = Candidate>, B: Iterator<Item = Candidate>> Iterator for Merge<A, B> {
    type Item = Candidate;

    fn next(&mut self) -> Option<Candidate> {
        let order = match (self.a.peek(), self.b.peek()) {
            (Some(a), Some(b)) => a.start.timestamp().cmp(&b.start.timestamp()),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => return None,
        };
        match order {
            std::cmp::Ordering::Less => self.a.next(),
            std::cmp::Ordering::Greater => self.b.next(),
            std::cmp::Ordering::Equal => {
                let a = self.a.next()?;
                let b = self.b.next()?;
                Some(Candidate {
                    start: a.start,
                    local: a.local.or(b.local),
                    end: b.end.or(a.end),
                })
            }
        }
    }
}

/// The recurrence set of one series, before its overrides and exclusions.
pub(crate) struct Series<E> {
    /// The instances of the rule, if the series has a usable one.
    pub(crate) rule: Option<RuleInstances>,
    /// Without a rule: the start of the series, if that is an instance.
    pub(crate) lone: Option<Candidate>,
    /// The instances given one by one (RDATE, or the keys of
    /// `recurrenceOverrides`), in order.
    pub(crate) extra: E,
}

/// The part of a series that is of interest to a time range.
pub(crate) struct Bounds {
    /// Instances at or after this instant are not of interest: the end of
    /// the range, plus how far an override may move an instance back.
    pub(crate) stop: Timestamp,
    /// The rule's instances that need not be generated: those before the
    /// instant, except at the listed instants (see [`Window::rule_start`]).
    pub(crate) skip: Option<(Timestamp, Vec<Timestamp>)>,
}

impl<E: Iterator<Item = Candidate>> Series<E> {
    /// Calls `visit` with each instance of the series up to `bounds.stop`,
    /// in order, until `limit` instances were counted. `visit` looks up the
    /// override or exclusion of the instance and emits it, and returns
    /// whether it counts towards `limit`.
    ///
    /// Returns whether the rule's instances may be incomplete (see
    /// [`CalendarErrorType::RRuleSearchAbandoned`]).
    pub(crate) fn expand(
        mut self,
        bounds: Bounds,
        mut limit: Option<&mut usize>,
        mut visit: impl FnMut(Candidate) -> bool,
    ) -> bool {
        let generated = match &mut self.rule {
            Some(rule) => {
                rule.stop_at(bounds.stop);
                if let Some((from, keep)) = bounds.skip {
                    rule.skip_before(from, keep);
                }
                Generated::Rule(rule)
            }
            None => Generated::Lone(self.lone.take()),
        };
        let candidates = Merge {
            a: generated.peekable(),
            b: self.extra.peekable(),
        };
        for candidate in candidates {
            if limit.as_deref().is_some_and(|limit| *limit == 0)
                || candidate.start.timestamp() >= bounds.stop
            {
                break;
            }
            if visit(candidate)
                && let Some(limit) = limit.as_deref_mut()
            {
                *limit -= 1;
            }
        }
        self.rule
            .is_some_and(|rule| rule.abandoned_before(bounds.stop))
    }
}
