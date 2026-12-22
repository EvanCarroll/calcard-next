/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! The JSContact counterparts of the vCard enumerated values (RFC 9555), in
//! both directions.

use crate::{
    jscontact::{
        JSContactGrammaticalGender, JSContactKind, JSContactLevel, JSContactPhoneticSystem,
    },
    vcard::{VCardGramGender, VCardKind, VCardLevel, VCardPhonetic},
};

/// Implements `From` in both directions for enums with the same variants.
macro_rules! same_variants {
    ($vcard:ident, $js:ident { $($variant:ident),+ $(,)? }) => {
        impl From<$vcard> for $js {
            fn from(value: $vcard) -> Self {
                match value {
                    $($vcard::$variant => $js::$variant,)+
                }
            }
        }

        impl From<$js> for $vcard {
            fn from(value: $js) -> Self {
                match value {
                    $($js::$variant => $vcard::$variant,)+
                }
            }
        }
    };
}

same_variants!(
    VCardGramGender,
    JSContactGrammaticalGender {
        Animate,
        Common,
        Feminine,
        Inanimate,
        Masculine,
        Neuter,
    }
);

same_variants!(
    VCardPhonetic,
    JSContactPhoneticSystem {
        Ipa,
        Jyut,
        Piny,
        Script,
    }
);

/// The Card "kind" of a KIND value (RFC 9555, Section 2.4.2).
impl From<VCardKind> for JSContactKind {
    fn from(kind: VCardKind) -> Self {
        match kind {
            VCardKind::Application => JSContactKind::Application,
            VCardKind::Device => JSContactKind::Device,
            VCardKind::Group => JSContactKind::Group,
            VCardKind::Individual => JSContactKind::Individual,
            VCardKind::Location => JSContactKind::Location,
            VCardKind::Org => JSContactKind::Org,
        }
    }
}

/// The KIND value of a Card "kind". The other kinds, which are those of
/// other objects, have none and are returned.
impl TryFrom<JSContactKind> for VCardKind {
    type Error = JSContactKind;

    fn try_from(kind: JSContactKind) -> Result<Self, Self::Error> {
        match kind {
            JSContactKind::Application => Ok(VCardKind::Application),
            JSContactKind::Device => Ok(VCardKind::Device),
            JSContactKind::Group => Ok(VCardKind::Group),
            JSContactKind::Individual => Ok(VCardKind::Individual),
            JSContactKind::Location => Ok(VCardKind::Location),
            JSContactKind::Org => Ok(VCardKind::Org),
            other => Err(other),
        }
    }
}

/// The PersonalInfo "level" of a LEVEL value (RFC 9555, Section 2.3.14):
/// EXPERTISE has its own names for the three levels.
impl From<VCardLevel> for JSContactLevel {
    fn from(level: VCardLevel) -> Self {
        match level {
            VCardLevel::Beginner | VCardLevel::Low => JSContactLevel::Low,
            VCardLevel::Average | VCardLevel::Medium => JSContactLevel::Medium,
            VCardLevel::Expert | VCardLevel::High => JSContactLevel::High,
        }
    }
}

/// The LEVEL value of HOBBY and INTEREST for a "level"; see
/// `VCardLevel::for_expertise` for that of EXPERTISE.
impl From<JSContactLevel> for VCardLevel {
    fn from(level: JSContactLevel) -> Self {
        match level {
            JSContactLevel::High => VCardLevel::High,
            JSContactLevel::Medium => VCardLevel::Medium,
            JSContactLevel::Low => VCardLevel::Low,
        }
    }
}

impl VCardLevel {
    /// The name EXPERTISE has for this level (RFC 6715, Section 3.2).
    pub(crate) fn for_expertise(self) -> Self {
        match self {
            VCardLevel::High => VCardLevel::Expert,
            VCardLevel::Medium => VCardLevel::Average,
            VCardLevel::Low => VCardLevel::Beginner,
            other => other,
        }
    }
}
