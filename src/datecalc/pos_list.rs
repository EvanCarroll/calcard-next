/*
 * SPDX-FileCopyrightText: 2021 Fredrik Meringdal, Ralph Bisschops <https://github.com/fmeringdal/rust-rrule>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use super::utils::date_from_ordinal;
use jiff::civil;

/// Fills `pos_list` with the date-times BYSETPOS selects from the days and
/// times of one period, in order and without duplicates.
pub(crate) fn build_pos_list(
    by_set_pos: &[i32],
    dayset: &[u16],
    timeset: &[civil::Time],
    year_ordinal: i64,
    pos_list: &mut Vec<civil::DateTime>,
) {
    pos_list.clear();
    let Ok(timeset_len) = i32::try_from(timeset.len()) else {
        return;
    };
    if timeset_len == 0 {
        return;
    }

    for pos in by_set_pos {
        let pos = if *pos > 0 { pos - 1 } else { *pos };
        let day_pos = pos.div_euclid(timeset_len) as isize;
        let time_pos = pos.rem_euclid(timeset_len) as usize;

        let day_idx = if day_pos < 0 {
            match usize::try_from(dayset.len() as isize + day_pos) {
                Ok(day_idx) => day_idx,
                Err(_) => continue,
            }
        } else {
            day_pos as usize
        };
        let (Some(day), Some(time)) = (dayset.get(day_idx), timeset.get(time_pos)) else {
            continue;
        };
        let Some(date) = date_from_ordinal(year_ordinal + i64::from(*day)) else {
            continue;
        };
        let date_time = date.to_datetime(*time);
        if !pos_list.contains(&date_time) {
            pos_list.push(date_time);
        }
    }

    pos_list.sort_unstable();
}
