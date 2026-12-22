/*
 * SPDX-FileCopyrightText: 2021 Fredrik Meringdal, Ralph Bisschops <https://github.com/fmeringdal/rust-rrule>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! Recurrence rules (RFC 5545, Section 3.3.10) and the expansion of
//! recurrence sets.
//!
//! A rule is evaluated on local date-times ([`jiff::civil::DateTime`]): the
//! time zone of the series only matters once an instance is placed in it,
//! which [`expand`] does.

mod counter;
pub(crate) mod expand;
mod masks;
mod monthinfo;
mod pos_list;
pub(crate) mod rrule;
pub(crate) mod rrule_iter;
mod utils;
mod validate;
mod yearinfo;

pub(crate) use rrule_iter::RRuleIter;

/// Prevent loops when searching for the next event in the iterator.
/// If after X number of iterations it still has not found an event,
/// we can assume it will not find an event.
const MAX_ITER_LOOP: u32 = 100_000;

/// A set of days of a year, by zero-based day of the year. It has room for
/// the 7 days after the year that a week starting in it may reach.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct DayBits([u64; 6]);

impl DayBits {
    #[inline(always)]
    pub(crate) fn set(&mut self, day: usize) {
        if let Some(word) = self.0.get_mut(day / 64) {
            *word |= 1 << (day % 64);
        }
    }

    #[inline(always)]
    pub(crate) fn contains(&self, day: usize) -> bool {
        self.0
            .get(day / 64)
            .is_some_and(|word| word & (1 << (day % 64)) != 0)
    }
}
