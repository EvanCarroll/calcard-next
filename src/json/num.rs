/*
 * SPDX-FileCopyrightText: 2021 Pascal Seitz <pascal.seitz@gmail.com>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use core::hash::{Hash, Hasher};

/// A JSON number: an integer or a floating point number.
///
/// An integer that is not negative is the same number whether it was made
/// from a signed or an unsigned type. A floating point number is never equal
/// to an integer, also when it has no fraction.
///
/// JSON has no NaN or infinity. A number made from one is kept, and written
/// as `null` when serialized or converted to a `serde_json::Value`. So that
/// numbers can be keys of a hash map, NaN is equal to NaN.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Number {
    pub(crate) n: N,
}

impl From<N> for Number {
    fn from(n: N) -> Self {
        Self { n }
    }
}

#[derive(Copy, Clone)]
pub(crate) enum N {
    PosInt(u64),
    /// Always less than zero.
    NegInt(i64),
    /// May be NaN or infinite.
    Float(f64),
}

impl Number {
    /// If the `Number` is an integer, represent it as u64 if possible. Returns
    /// None otherwise.
    pub fn as_u64(&self) -> Option<u64> {
        match self.n {
            N::PosInt(v) => Some(v),
            _ => None,
        }
    }
    /// If the `Number` is an integer, represent it as i64 if possible. Returns
    /// None otherwise.
    pub fn as_i64(&self) -> Option<i64> {
        match self.n {
            N::PosInt(n) => {
                if n <= i64::MAX as u64 {
                    Some(n as i64)
                } else {
                    None
                }
            }
            N::NegInt(v) => Some(v),
            _ => None,
        }
    }

    /// Represents the number as f64 if possible. Returns None otherwise.
    pub fn as_f64(&self) -> Option<f64> {
        match self.n {
            N::PosInt(n) => Some(n as f64),
            N::NegInt(n) => Some(n as f64),
            N::Float(n) => Some(n),
        }
    }

    /// Returns true if the `Number` is a f64.
    pub fn is_f64(&self) -> bool {
        matches!(self.n, N::Float(_))
    }

    /// Returns true if the `Number` is a u64.
    pub fn is_u64(&self) -> bool {
        matches!(self.n, N::PosInt(_))
    }

    /// Returns true if the `Number` is an integer between `i64::MIN` and
    /// `i64::MAX`.
    pub fn is_i64(&self) -> bool {
        match self.n {
            N::PosInt(v) => v <= i64::MAX as u64,
            N::NegInt(_) => true,
            N::Float(_) => false,
        }
    }

    /// The number as an integer of type `T`, or `None` if it has a fraction
    /// or is out of the range of `T`. A float without a fraction, such as
    /// `5.0`, is an integer.
    pub(crate) fn to_integer<T: TryFrom<i128>>(self) -> Option<T> {
        let integer = match self.n {
            N::PosInt(v) => i128::from(v),
            N::NegInt(v) => i128::from(v),
            // Beyond i128 the cast saturates, to a value no 64-bit type holds.
            N::Float(v) if v.fract() == 0.0 => v as i128,
            N::Float(_) => return None,
        };
        T::try_from(integer).ok()
    }

    /// The number as an i64 if it is an integer in range, else as an f64.
    pub fn try_cast_to_i64(self) -> Result<i64, f64> {
        match self.n {
            N::PosInt(v) => i64::try_from(v).map_err(|_| v as f64),
            N::NegInt(v) => Ok(v),
            N::Float(v) => Err(v),
        }
    }
}

impl PartialEq for N {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (N::PosInt(a), N::PosInt(b)) => a == b,
            (N::NegInt(a), N::NegInt(b)) => a == b,
            // NaN is equal to NaN, which makes the relation reflexive.
            (N::Float(a), N::Float(b)) => a == b || (a.is_nan() && b.is_nan()),
            _ => false,
        }
    }
}

impl Eq for N {}

impl Hash for N {
    fn hash<H: Hasher>(&self, h: &mut H) {
        match *self {
            N::PosInt(i) => i.hash(h),
            N::NegInt(i) => i.hash(h),
            N::Float(f) => {
                if f == 0.0f64 {
                    // There are 2 zero representations, +0 and -0, which
                    // compare equal but have different bits. We use the +0 hash
                    // for both so that hash(+0) == hash(-0).
                    0.0f64.to_bits().hash(h);
                } else if f.is_nan() {
                    // Likewise for the many representations of NaN.
                    f64::NAN.to_bits().hash(h);
                } else {
                    f.to_bits().hash(h);
                }
            }
        }
    }
}
impl From<u64> for Number {
    fn from(val: u64) -> Self {
        Self { n: N::PosInt(val) }
    }
}

impl From<i64> for Number {
    fn from(val: i64) -> Self {
        Self {
            n: match u64::try_from(val) {
                Ok(val) => N::PosInt(val),
                Err(_) => N::NegInt(val),
            },
        }
    }
}

impl From<f64> for Number {
    fn from(val: f64) -> Self {
        Self { n: N::Float(val) }
    }
}

impl From<usize> for Number {
    fn from(val: usize) -> Self {
        Self {
            n: N::PosInt(val as u64),
        }
    }
}

impl From<isize> for Number {
    fn from(val: isize) -> Self {
        Self::from(val as i64)
    }
}

impl From<u32> for Number {
    fn from(val: u32) -> Self {
        Self {
            n: N::PosInt(val as u64),
        }
    }
}

impl From<i32> for Number {
    fn from(val: i32) -> Self {
        Self::from(val as i64)
    }
}

/// JSON has no NaN or infinity: they become `null`, as when serialized.
impl From<Number> for serde_json::Value {
    fn from(num: Number) -> Self {
        match num.n {
            N::PosInt(n) => n.into(),
            N::NegInt(n) => n.into(),
            N::Float(n) => n.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::{Null, Value};
    use std::hash::{BuildHasher, RandomState};

    #[test]
    fn non_negative_signed_integers_equal_unsigned_ones() {
        let state = RandomState::new();
        for (signed, unsigned) in [
            (Number::from(0i64), Number::from(0u64)),
            (Number::from(1i64), Number::from(1u64)),
            (Number::from(i64::MAX), Number::from(i64::MAX as u64)),
            (Number::from(0i32), Number::from(0u32)),
            (Number::from(7i32), Number::from(7u32)),
            (Number::from(0isize), Number::from(0usize)),
            (Number::from(7isize), Number::from(7usize)),
        ] {
            assert!(signed == unsigned);
            assert_eq!(state.hash_one(signed), state.hash_one(unsigned));
            assert!(signed.is_u64());
            assert!(signed.is_i64());
            assert_eq!(signed.as_u64(), unsigned.as_u64());
            assert_eq!(signed.as_i64(), unsigned.as_i64());
        }
        assert_eq!(Number::from(5i64).as_u64(), Some(5));
        assert_eq!(Number::from(5i64).as_i64(), Some(5));
    }

    #[test]
    fn nan_is_equal_to_itself() {
        let state = RandomState::new();
        let nan = Number::from(f64::NAN);
        let other_nan = Number::from(-f64::NAN);
        assert!(nan == nan);
        assert!(nan == other_nan);
        assert_eq!(state.hash_one(nan), state.hash_one(other_nan));
        assert!(nan != Number::from(f64::INFINITY));
        assert!(Number::from(f64::INFINITY) == Number::from(f64::INFINITY));
        assert!(Number::from(f64::INFINITY) != Number::from(f64::NEG_INFINITY));
        assert!(Number::from(0.0) == Number::from(-0.0));
        assert_eq!(
            state.hash_one(Number::from(0.0)),
            state.hash_one(Number::from(-0.0))
        );

        let value: Value<'_, Null, Null> = f64::NAN.into();
        assert!(value == value.clone());
        assert_eq!(serde_json::to_string(&value).unwrap(), "null");
    }

    #[test]
    fn negative_signed_integers_are_not_unsigned() {
        for (number, expected) in [
            (Number::from(-1i64), -1),
            (Number::from(-1i32), -1),
            (Number::from(-1isize), -1),
            (Number::from(i64::MIN), i64::MIN),
        ] {
            assert!(!number.is_u64());
            assert!(number.is_i64());
            assert_eq!(number.as_u64(), None);
            assert_eq!(number.as_i64(), Some(expected));
        }
    }

    #[test]
    fn converted_and_parsed_json_numbers_are_equal() {
        for text in [
            "0",
            "1",
            "-1",
            "9223372036854775807",
            "18446744073709551615",
        ] {
            let json: serde_json::Value = serde_json::from_str(text).unwrap();
            let converted: Value<'_, Null, Null> = (&json).into();
            let parsed: Value<'_, Null, Null> = serde_json::from_str(text).unwrap();
            assert!(converted == parsed, "{text}");
        }
    }
}
