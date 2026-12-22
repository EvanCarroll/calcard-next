/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! RRULE, RDATE and EXDATE.

use crate::{
    common::{
        DateTimeResult,
        timezone::{Tz, TzTimestamp, ZonedTz},
    },
    icalendar::{
        ICalendarDay, ICalendarDuration, ICalendarPeriod, ICalendarProperty,
        ICalendarRecurrenceRule, ICalendarValue,
    },
    jscalendar::{
        JSCalendarDateTime, JSCalendarId, JSCalendarProperty, JSCalendarValue,
        import::{
            ComponentConverter, EntryState, JSKey, JSMap, JSValue, Outcome, Values,
            state::date_time,
            time::{has_iana_tzid, local_timestamp, remove_tzid, resolve},
        },
    },
    json::{Key, Map, Value},
};
use jiff::ZonedDateTime;

impl<I: JSCalendarId, B: JSCalendarId> ComponentConverter<'_, I, B> {
    pub(super) fn rrule(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        let rule = match values.first.take() {
            Some(ICalendarValue::RecurrenceRule(rule)) => {
                recurrence_rule(*rule, self.state.tz_start.unwrap_or_default())
            }
            other => {
                values.first = other;
                return Outcome::Recorded;
            }
        };
        self.set(
            entry,
            JSCalendarProperty::RecurrenceRule,
            Value::Object(rule),
        )
    }

    /// RDATE and EXDATE: each value is a key of `recurrenceOverrides`.
    pub(super) fn recurrence_dates(
        &mut self,
        entry: &mut EntryState<I>,
        values: &mut Values,
    ) -> Outcome {
        match &values.first {
            Some(ICalendarValue::Period(_))
                if matches!(entry.entry.name, ICalendarProperty::Rdate) =>
            {
                self.rdate_periods(entry, values);
            }
            Some(ICalendarValue::PartialDateTime(value)) if value.has_date() => {
                self.recurrence_date_times(entry, values);
            }
            _ => {}
        }
        Outcome::Recorded
    }

    /// The key of `recurrenceOverrides` for an occurrence at `instant`.
    fn override_key(
        &self,
        instant: &ZonedDateTime,
        written: &DateTimeResult,
        written_zone: Option<Tz>,
    ) -> JSKey<I> {
        Key::Property(JSCalendarProperty::DateTime(JSCalendarDateTime::new(
            local_timestamp(
                instant,
                written,
                written_zone,
                self.state.tz_start.unwrap_or_default(),
            ),
            true,
        )))
    }

    /// What `entry` converted to: the override at `key`.
    fn converted_to_override(&self, entry: &mut EntryState<I>, key: &JSKey<I>) {
        entry.converted_to = Some(key.with_str(|key| {
            self.state.converted_to_pointer([
                JSCalendarProperty::<I>::RecurrenceOverrides
                    .to_cow()
                    .as_ref(),
                key,
            ])
        }));
    }

    /// RDATE with periods.
    ///
    /// The property value converts to the key in the "recurrenceOverrides"
    /// property value, for values of type PERIOD this only applies to the
    /// period start. The duration of a PERIOD converts to the PatchObject's
    /// "duration" property.
    ///
    /// The values are kept as they are unless every period converts.
    fn rdate_periods(&mut self, entry: &mut EntryState<I>, values: &Values) {
        let tz = self
            .tzid_zone(&entry.entry)
            .or(self.state.tz_start)
            .unwrap_or_default();
        let periods = values
            .iter()
            .map(|value| period_to_date_time(value, tz))
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default();
        let Some((start, _, _)) = periods.first() else {
            return;
        };
        self.state.has_dates = true;
        self.state.set_tz_start_if_unset(start.tz());

        // Each period converts to its own recurrence override
        for (pos, (dt, duration, written)) in periods.into_iter().enumerate() {
            let key = self.override_key(&dt, &written, Some(tz));

            if pos == 0 {
                self.converted_to_override(entry, &key);
                entry.map_name = true;
            } else if self.state.include_ical_components {
                let converted_to = key.with_str(|key| {
                    format!(
                        "{}/{}",
                        JSCalendarProperty::<I>::RecurrenceOverrides.to_cow(),
                        key
                    )
                });
                self.state.record_rdate_period(converted_to);
            }

            self.state.insert_recurrence_override(
                key,
                Value::Object(Map::from(vec![(
                    Key::Property(JSCalendarProperty::Duration),
                    Value::Element(JSCalendarValue::Duration(duration)),
                )])),
            );
        }
    }

    /// RDATE or EXDATE with dates or date-times. The override of an EXDATE
    /// is excluded.
    fn recurrence_date_times(&mut self, entry: &mut EntryState<I>, values: &mut Values) {
        let tz = self.tzid_zone(&entry.entry).or(self.state.tz_start);
        let Some(first) = values.date_time().and_then(|value| resolve(value, tz)) else {
            return;
        };
        self.state.has_dates = true;

        if tz == self.state.tz_start && has_iana_tzid(&entry.entry, tz) {
            remove_tzid(&mut entry.entry);
        }
        self.state.set_tz_start_if_unset(first.1.tz());

        let is_excluded = matches!(entry.entry.name, ICalendarProperty::Exdate);
        let others = values.rest.by_ref().filter_map(|value| {
            let written = value.into_partial_date_time()?.to_date_time()?;
            let dt = written.to_date_time_with_tz(tz.unwrap_or_default())?;
            Some((written, dt))
        });
        for (pos, (written, dt)) in [first].into_iter().chain(others).enumerate() {
            let key = self.override_key(&dt, &written, tz);
            if pos == 0 {
                self.converted_to_override(entry, &key);
            }

            let patch = if is_excluded {
                vec![(
                    Key::Property(JSCalendarProperty::Excluded),
                    Value::Bool(true),
                )]
            } else {
                vec![]
            };
            self.state
                .insert_recurrence_override(key, Value::Object(Map::from(patch)));
        }
    }
}

/// The RecurrenceRule of an RRULE in a series whose zone is `tz`.
fn recurrence_rule<I: JSCalendarId, B: JSCalendarId>(
    rule: ICalendarRecurrenceRule,
    tz: Tz,
) -> JSMap<I, B> {
    let mut rrule = Map::from(Vec::with_capacity(4));

    rrule.insert_unchecked(
        JSCalendarProperty::Frequency,
        Value::Element(JSCalendarValue::Frequency(rule.freq)),
    );

    for (key, value) in [
        (
            JSCalendarProperty::Until,
            rule.until
                .as_ref()
                .and_then(|until| until.to_date_time_with_tz(tz))
                .map(|until| date_time(until.with_tz(tz).to_naive_timestamp(), true)),
        ),
        (
            JSCalendarProperty::Count,
            rule.count.map(|v| Value::Number((v as u64).into())),
        ),
        (
            JSCalendarProperty::Interval,
            rule.interval.map(|v| Value::Number((v as u64).into())),
        ),
        (
            JSCalendarProperty::FirstDayOfWeek,
            rule.wkst
                .map(|v| Value::Element(JSCalendarValue::Weekday(v))),
        ),
        (
            JSCalendarProperty::Rscale,
            rule.rscale
                .map(|v| Value::Element(JSCalendarValue::CalendarScale(v))),
        ),
        (
            JSCalendarProperty::Skip,
            rule.skip.map(|v| Value::Element(JSCalendarValue::Skip(v))),
        ),
    ] {
        if let Some(value) = value {
            rrule.insert_unchecked(key, value);
        }
    }

    let unsigned = |v: u8| Value::Number((v as u64).into());
    by_part(
        &mut rrule,
        JSCalendarProperty::BySecond,
        &rule.bysecond,
        unsigned,
    );
    by_part(
        &mut rrule,
        JSCalendarProperty::ByMinute,
        &rule.byminute,
        unsigned,
    );
    by_part(
        &mut rrule,
        JSCalendarProperty::ByHour,
        &rule.byhour,
        unsigned,
    );
    by_part(&mut rrule, JSCalendarProperty::ByDay, &rule.byday, nday);
    by_part(
        &mut rrule,
        JSCalendarProperty::ByMonthDay,
        &rule.bymonthday,
        signed,
    );
    by_part(
        &mut rrule,
        JSCalendarProperty::ByYearDay,
        &rule.byyearday,
        signed,
    );
    by_part(
        &mut rrule,
        JSCalendarProperty::ByWeekNo,
        &rule.byweekno,
        signed,
    );
    by_part(
        &mut rrule,
        JSCalendarProperty::ByMonth,
        &rule.bymonth,
        |month| Value::Element(JSCalendarValue::Month(month)),
    );
    by_part(
        &mut rrule,
        JSCalendarProperty::BySetPosition,
        &rule.bysetpos,
        signed,
    );

    rrule
}

/// Sets the `by*` member `property` of a RecurrenceRule to the `values` of
/// the rule part, each converted by `convert`, if the rule has the part.
fn by_part<I: JSCalendarId, B: JSCalendarId, T: Copy>(
    rrule: &mut JSMap<I, B>,
    property: JSCalendarProperty<I>,
    values: &[T],
    convert: impl Fn(T) -> JSValue<I, B>,
) {
    if !values.is_empty() {
        rrule.insert_unchecked(
            property,
            Value::Array(values.iter().map(|&value| convert(value)).collect()),
        );
    }
}

fn signed<I: JSCalendarId, B: JSCalendarId>(value: impl Into<i64>) -> JSValue<I, B> {
    Value::Number(value.into().into())
}

/// The NDay of a BYDAY value.
fn nday<I: JSCalendarId, B: JSCalendarId>(day: ICalendarDay) -> JSValue<I, B> {
    Value::Object(Map::from_iter(
        [
            Some((
                Key::Property(JSCalendarProperty::Day),
                Value::Element(JSCalendarValue::Weekday(day.weekday)),
            )),
            day.ordwk.map(|v| {
                (
                    Key::Property(JSCalendarProperty::NthOfPeriod),
                    Value::Number((v as i64).into()),
                )
            }),
        ]
        .into_iter()
        .flatten(),
    ))
}

/// The start of a period, its duration, and the start as written.
fn period_to_date_time(
    value: &ICalendarValue,
    tz: Tz,
) -> Option<(ZonedDateTime, ICalendarDuration, DateTimeResult)> {
    let ICalendarValue::Period(period) = value else {
        return None;
    };
    match period {
        ICalendarPeriod::Range { start, end } => {
            let written = start.to_date_time()?;
            let start = written.to_date_time_with_tz(tz)?;
            let end = end.to_date_time()?.to_date_time_with_tz(tz)?;

            let duration = ICalendarDuration::from_seconds(end.duration_since(&start).as_secs());

            Some((start, duration, written))
        }
        ICalendarPeriod::Duration { start, duration } => {
            let written = start.to_date_time()?;
            let start = written.to_date_time_with_tz(tz)?;
            Some((start, duration.clone(), written))
        }
    }
}
