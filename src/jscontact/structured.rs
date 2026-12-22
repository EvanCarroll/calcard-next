/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The layout of the structured vCard values, N and ADR: the kind of Name or
//! Address component that each position holds (RFC 9555, Sections 2.5.5 and
//! 2.6.1). Both directions of the conversion read it.

use crate::jscontact::JSContactKind;

/// A structured value: which kind of component each of its positions holds.
#[derive(Clone, Copy)]
pub(crate) enum Structured {
    /// N (RFC 6350, Section 6.2.2; RFC 9554, Section 2.2).
    Name,
    /// ADR (RFC 6350, Section 6.3.1; RFC 9554, Section 2.1).
    Address,
}

/// The kinds of the components of N, by position.
const NAME_KINDS: [JSContactKind; 7] = [
    JSContactKind::Surname,
    JSContactKind::Given,
    JSContactKind::Given2,
    JSContactKind::Title,
    JSContactKind::Credential,
    JSContactKind::Surname2,
    JSContactKind::Generation,
];

/// The kinds of the components of ADR, by position. The extended address
/// and the street, at 1 and 2, hold what RFC 9554 splits into the
/// components from 7 on.
const ADDRESS_KINDS: [JSContactKind; 18] = [
    JSContactKind::PostOfficeBox,
    JSContactKind::Apartment,
    JSContactKind::Name,
    JSContactKind::Locality,
    JSContactKind::Region,
    JSContactKind::Postcode,
    JSContactKind::Country,
    JSContactKind::Room,
    JSContactKind::Apartment,
    JSContactKind::Floor,
    JSContactKind::Number,
    JSContactKind::Name,
    JSContactKind::Building,
    JSContactKind::Block,
    JSContactKind::Subdistrict,
    JSContactKind::District,
    JSContactKind::Landmark,
    JSContactKind::Direction,
];

impl Structured {
    /// The kinds of the components, by position.
    pub(crate) fn kinds(self) -> &'static [JSContactKind] {
        match self {
            Structured::Name => &NAME_KINDS,
            Structured::Address => &ADDRESS_KINDS,
        }
    }

    /// The kind of the component at `position`.
    pub(crate) fn kind(self, position: usize) -> Option<JSContactKind> {
        self.kinds().get(position).copied()
    }

    /// The position of the component of `kind`: the one RFC 9554 defines,
    /// for the two kinds of ADR that have an older position as well.
    pub(crate) fn position(self, kind: JSContactKind) -> Option<usize> {
        let positions: &[u8] = match self {
            Structured::Name => &NAME_POSITIONS,
            Structured::Address => &ADDRESS_POSITIONS,
        };
        match positions.get(kind as usize) {
            Some(&NO_POSITION) | None => None,
            Some(&position) => Some(position as usize),
        }
    }
}

/// Marks a kind that has no position.
const NO_POSITION: u8 = u8::MAX;

/// The position of each kind in N, by the kind.
const NAME_POSITIONS: [u8; positions_len(&NAME_KINDS)] = positions(&NAME_KINDS);
/// The position of each kind in ADR, by the kind.
const ADDRESS_POSITIONS: [u8; positions_len(&ADDRESS_KINDS)] = positions(&ADDRESS_KINDS);

/// The length of the table of the positions of `kinds`: one more than the
/// highest of them.
const fn positions_len(kinds: &[JSContactKind]) -> usize {
    let mut len = 0;
    let mut position = 0;
    while position < kinds.len() {
        if kinds[position] as usize >= len {
            len = kinds[position] as usize + 1;
        }
        position += 1;
    }
    len
}

/// The last position of each of `kinds`, by the kind.
const fn positions<const N: usize>(kinds: &[JSContactKind]) -> [u8; N] {
    let mut positions = [NO_POSITION; N];
    let mut position = 0;
    while position < kinds.len() {
        positions[kinds[position] as usize] = position as u8;
        position += 1;
    }
    positions
}
