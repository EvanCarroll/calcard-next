/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use std::borrow::Cow;

use crate::common::{IanaString, IanaType};

impl<I, O> IanaType<I, O> {
    pub fn iana(&self) -> Option<&I> {
        match self {
            IanaType::Iana(iana) => Some(iana),
            _ => None,
        }
    }

    pub fn other(&self) -> Option<&O> {
        match self {
            IanaType::Other(s) => Some(s),
            _ => None,
        }
    }

    pub fn into_iana(self) -> Option<I> {
        match self {
            IanaType::Iana(iana) => Some(iana),
            _ => None,
        }
    }

    pub fn is_iana(&self) -> bool {
        matches!(self, IanaType::Iana(_))
    }

    pub fn is_iana_and(&self, f: impl FnOnce(&I) -> bool) -> bool {
        match &self {
            IanaType::Iana(x) => f(x),
            _ => false,
        }
    }
}

impl<I, O> AsRef<str> for IanaType<I, O>
where
    I: IanaString,
    O: AsRef<str>,
{
    fn as_ref(&self) -> &str {
        match self {
            IanaType::Iana(iana) => iana.as_str(),
            IanaType::Other(s) => s.as_ref(),
        }
    }
}

impl<I> IanaType<I, String>
where
    I: IanaString,
{
    pub fn into_string(self) -> Cow<'static, str> {
        match self {
            IanaType::Iana(iana) => Cow::Borrowed(iana.as_str()),
            IanaType::Other(s) => Cow::Owned(s),
        }
    }
}

impl<I> From<I> for IanaType<I, String>
where
    I: IanaString,
{
    fn from(iana: I) -> Self {
        IanaType::Iana(iana)
    }
}

impl<I> From<String> for IanaType<I, String> {
    fn from(s: String) -> Self {
        IanaType::Other(s)
    }
}

impl<I, O> Default for IanaType<I, O>
where
    I: IanaString
        + std::fmt::Debug
        + Clone
        + PartialEq
        + Eq
        + PartialOrd
        + Ord
        + std::hash::Hash
        + Default,
    O: std::fmt::Debug + Clone + PartialEq + Eq + PartialOrd + Ord + std::hash::Hash,
{
    fn default() -> Self {
        IanaType::Iana(I::default())
    }
}

/// A small value read as its native type, whether it is held as that type or
/// in its archived form.
pub(crate) trait AsNative {
    type Native;

    fn native(&self) -> Self::Native;

    /// The value itself where it is held as its native type, so that
    /// reading one does not copy it.
    fn native_ref(&self) -> std::borrow::Cow<'_, Self::Native>
    where
        Self::Native: Clone,
    {
        std::borrow::Cow::Owned(self.native())
    }
}

/// Runs a macro of `impl` blocks twice: for the native types of a format and,
/// with `rkyv`, for their archived forms. The macro names the types by the
/// aliases of the format's `native` and `archived` modules (`Entry`, `Value`
/// and so on), so that read-only methods the two families share are written
/// once.
macro_rules! for_both_families {
    ($format:ident, $implement:ident) => {
        const _: () = {
            #[allow(unused_imports)]
            use $crate::$format::native::*;
            $implement!();
        };
        #[cfg(feature = "rkyv")]
        const _: () = {
            #[allow(unused_imports)]
            use $crate::$format::archived::*;
            $implement!();
        };
    };
}
pub(crate) use for_both_families;

/// Wraps the definitions of types that users persist, and gives each the
/// `serde` and `rkyv` derives they all carry. With `rkyv`, the type compares
/// with its archived form, and the archived form implements `Debug` and
/// `PartialEq`.
///
/// A type whose serde form is adjacently tagged says so itself, with
/// `#[cfg_attr(feature = "serde", serde(tag = "type", content = "data"))]`.
macro_rules! persisted {
    ($($item:item)*) => {
        $(
            #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
            #[cfg_attr(
                feature = "rkyv",
                derive(rkyv::Serialize, rkyv::Deserialize, rkyv::Archive)
            )]
            #[cfg_attr(feature = "rkyv", rkyv(compare(PartialEq), derive(Debug, PartialEq)))]
            $item
        )*
    };
}
pub(crate) use persisted;

/// Declares an enum of registered names from one table, `Variant => "NAME"`,
/// and derives everything that depends on the table from it.
///
/// An enum of unit variants gets [`IanaParse`](crate::common::IanaParse),
/// which ignores ASCII case, and [`IanaString`]. Its archived form gets
/// `as_str`, [`IanaString`] and `to_native`.
///
/// An enum with a `_ => Other(String)` row also keeps names that are not
/// registered. It gets `try_parse`, `as_str`, `into_string` and
/// [`IanaParse`](crate::common::IanaParse); its archived form gets `as_str`.
///
/// The archived form is named after `archived as`, since a declarative macro
/// cannot derive that name. The variants are declared in the order of the rows, with the
/// discriminants given: both are part of the archived layout, so a row may
/// only be added at the end. The enum is [`persisted`].
macro_rules! iana_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident, archived as $archived:ident {
            $(
                $(#[$variant_meta:meta])*
                $variant:ident $(= $discriminant:literal)? => $text:tt
            ),+ $(,)?
        }
    ) => {
        $crate::common::iana::persisted! {
            $(#[$meta])*
            $vis enum $name {
                $(
                    $(#[$variant_meta])*
                    $variant $(= $discriminant)?,
                )+
            }
        }

        impl $crate::common::IanaString for $name {
            fn as_str(&self) -> &'static str {
                match self {
                    $(Self::$variant => $text,)+
                }
            }
        }

        impl $crate::common::IanaParse for $name {
            fn parse(value: &[u8]) -> Option<Self> {
                hashify::fnc_map_ignore_case!(value,
                    $($text => Some(Self::$variant),)+
                    _ => None,
                )
            }
        }

        impl $crate::common::iana::AsNative for $name {
            type Native = $name;

            fn native(&self) -> $name {
                match self {
                    $(Self::$variant => Self::$variant,)+
                }
            }
        }

        #[cfg(feature = "rkyv")]
        impl $archived {
            pub fn as_str(&self) -> &'static str {
                match self {
                    $(Self::$variant => $text,)+
                }
            }

            pub fn to_native(&self) -> $name {
                match self {
                    $(Self::$variant => $name::$variant,)+
                }
            }
        }

        #[cfg(feature = "rkyv")]
        impl $crate::common::iana::AsNative for $archived {
            type Native = $name;

            fn native(&self) -> $name {
                self.to_native()
            }
        }

        #[cfg(feature = "rkyv")]
        impl $crate::common::IanaString for $archived {
            fn as_str(&self) -> &'static str {
                Self::as_str(self)
            }
        }
    };

    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident, archived as $archived:ident {
            $(
                $(#[$before_meta:meta])*
                $before:ident => $before_text:tt,
            )*
            _ => $other:ident(String),
            $(
                $(#[$after_meta:meta])*
                $after:ident => $after_text:tt
            ),* $(,)?
        }
    ) => {
        $crate::common::iana::persisted! {
            $(#[$meta])*
            $vis enum $name {
                $(
                    $(#[$before_meta])*
                    $before,
                )*
                $other(String),
                $(
                    $(#[$after_meta])*
                    $after,
                )*
            }
        }

        impl $name {
            /// The registered name `value` is, ignoring ASCII case.
            pub fn try_parse(value: &[u8]) -> Option<Self> {
                hashify::fnc_map_ignore_case!(value,
                    $($before_text => Some(Self::$before),)*
                    $($after_text => Some(Self::$after),)*
                    _ => None,
                )
            }

            pub fn as_str(&self) -> &str {
                match self {
                    $(Self::$before => $before_text,)*
                    $(Self::$after => $after_text,)*
                    Self::$other(name) => name.as_str(),
                }
            }

            pub fn into_string(self) -> std::borrow::Cow<'static, str> {
                std::borrow::Cow::Borrowed(match self {
                    $(Self::$before => $before_text,)*
                    $(Self::$after => $after_text,)*
                    Self::$other(name) => return std::borrow::Cow::Owned(name),
                })
            }
        }

        impl $crate::common::IanaParse for $name {
            fn parse(value: &[u8]) -> Option<Self> {
                Self::try_parse(value)
            }
        }

        #[cfg(feature = "rkyv")]
        impl $archived {
            pub fn as_str(&self) -> &str {
                match self {
                    $(Self::$before => $before_text,)*
                    $(Self::$after => $after_text,)*
                    Self::$other(name) => name.as_str(),
                }
            }
        }
    };
}
pub(crate) use iana_enum;
