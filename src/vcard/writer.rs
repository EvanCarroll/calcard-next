/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! Writes vCard. The writer is generic over the views of
//! the `view` module, which the native types and their archived forms
//! both give, so the two are written by the same code.

#[cfg(feature = "rkyv")]
use super::{ArchivedVCard, ArchivedVCardEntry};
use super::{
    PartialDateTime, VCard, VCardEntry, VCardParameterName, VCardValueType, VCardVersion,
    ValueSeparator,
    media_type::legacy_media_type,
    view::{CardView, EntryView, ParamValueRef, ParamView, ValueRef, ValueView},
};
use crate::common::{
    parser::Timestamp,
    writer::{
        FoldingWriter, LineWriter, write_bytes, write_jscomps, write_param_value, write_text,
    },
};
use std::fmt::{Display, Write};

macro_rules! impl_write_to {
    ($card:ident, $entry:ident) => {
        impl $card {
            /// Writes the card as the given version of vCard. The `BEGIN`, `END`
            /// and `VERSION` properties among its entries are not written; those
            /// of the card being written are.
            pub fn write_to(
                &self,
                out: &mut impl Write,
                version: VCardVersion,
            ) -> std::fmt::Result {
                write_card(self, out, version)
            }
        }

        impl $entry {
            /// Writes the property as a content line.
            pub fn write_to(&self, out: &mut impl Write, is_v4: bool) -> std::fmt::Result {
                write_entry(self, out, is_v4, true)
            }

            /// Writes the content line of the property up to and including the
            /// `:`, without its value.
            pub fn write_without_value(
                &self,
                out: &mut impl Write,
                is_v4: bool,
            ) -> std::fmt::Result {
                write_entry(self, out, is_v4, false)
            }
        }

        impl Display for $card {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.write_to(f, self.version().unwrap_or_default())
            }
        }
    };
}

impl_write_to!(VCard, VCardEntry);
#[cfg(feature = "rkyv")]
impl_write_to!(ArchivedVCard, ArchivedVCardEntry);

fn write_card<C: CardView>(
    card: &C,
    out: &mut impl Write,
    version: VCardVersion,
) -> std::fmt::Result {
    write!(out, "BEGIN:VCARD\r\n")?;
    write!(out, "VERSION:{version}\r\n")?;
    let is_v4 = matches!(version, VCardVersion::V4_0);
    for entry in card.entries() {
        if !entry.is_envelope() {
            write_entry(entry, out, is_v4, true)?;
        }
    }
    write!(out, "END:VCARD\r\n")
}

fn write_entry<E: EntryView>(
    entry: &E,
    out: &mut impl Write,
    is_v4: bool,
    with_value: bool,
) -> std::fmt::Result {
    let mut folded = FoldingWriter::new(out);
    let out = &mut folded;
    let params = entry.params();
    let values = entry.values();

    if let Some(group_name) = entry.group() {
        out.write_atomic(group_name)?;
        out.write_atomic(".")?;
    }

    out.write_atomic(entry.name())?;
    let mut types = None;
    let mut last_param: Option<&<E::Param as ParamView>::Name> = None;

    for param in params {
        let name = param.name();
        let value = param.value();

        if last_param.is_some_and(|last_param| last_param == name) {
            out.write_atomic(",")?;
        } else {
            out.write_atomic(";")?;
            out.write_atomic(param.name_str())?;
            if !matches!(value, ParamValueRef::Null) {
                out.write_atomic("=")?;
            }
            last_param = Some(name);
        }

        match value {
            ParamValueRef::Text(v) => write_param_value(out, v)?,
            ParamValueRef::Integer(v) => write!(out, "{v}")?,
            ParamValueRef::Timestamp(v) => write!(out, "{}", Timestamp(v))?,
            ParamValueRef::Bool(v) => out.write_atomic(if v { "TRUE" } else { "FALSE" })?,
            ParamValueRef::ValueType(v) => {
                if types.is_none() {
                    types = Some(v);
                }
                write_param_value(out, crate::common::IanaString::as_str(&v))?;
            }
            ParamValueRef::Iana(v) => write_param_value(out, v)?,
            ParamValueRef::Jscomps(v) => {
                out.write_atomic("\"")?;
                write_jscomps(out, v)?;
                out.write_atomic("\"")?;
                last_param = None;
            }
            ParamValueRef::Null => last_param = None,
        }
    }

    if !is_v4 {
        if let Some(media_type) = values.iter().find_map(|v| match v.value() {
            ValueRef::Binary { content_type, .. } => Some(content_type),
            _ => None,
        }) {
            out.write_atomic(";ENCODING=b")?;

            if let Some(media_type) = media_type
                && !params
                    .iter()
                    .any(|param| *param.name() == VCardParameterName::Type)
                && let Some(token) = legacy_media_type(entry.name(), media_type)
            {
                out.write_atomic(";TYPE=")?;
                out.write_atomic(&token)?;
            }
        }

        if values.iter().any(|v| match v.value() {
            ValueRef::Text(s) => !s.is_ascii(),
            ValueRef::Component(items) => items.iter().any(|s| !s.as_ref().is_ascii()),
            _ => false,
        }) {
            out.write_atomic(";CHARSET=UTF-8")?;
        }
    }

    out.write_atomic(":")?;

    if with_value {
        let (default_type, value_separator) = entry.default_types();
        let default_type = default_type.unwrap_vcard();

        let mut separator = ";";
        let mut escape_semicolon = matches!(types.unwrap_or(default_type), VCardValueType::Text);
        let mut escape_comma = escape_semicolon;

        match value_separator {
            ValueSeparator::Comma => {
                escape_comma = true;
                separator = ",";
            }
            ValueSeparator::Semicolon => escape_semicolon = true,
            ValueSeparator::SemicolonAndComma => {
                escape_semicolon = true;
                escape_comma = true;
            }
            _ => {}
        }

        for (pos, value) in values.iter().enumerate() {
            if pos > 0 {
                out.write_atomic(separator)?;
            }

            match value.value() {
                ValueRef::Text(v) => write_text(out, v, escape_semicolon, escape_comma)?,
                ValueRef::Component(v) => {
                    for (pos, item) in v.iter().enumerate() {
                        if pos > 0 {
                            out.write_atomic(",")?;
                        }
                        write_text(out, item.as_ref(), true, true)?;
                    }
                }
                ValueRef::Integer(v) => write!(out, "{v}")?,
                ValueRef::Float(v) => write!(out, "{v}")?,
                ValueRef::Boolean(v) => out.write_atomic(if v { "TRUE" } else { "FALSE" })?,
                ValueRef::PartialDateTime(v) => {
                    // A value after the first takes the type of the VALUE
                    // parameter at its position, if there is one.
                    let typ = if pos == 0 {
                        types
                    } else {
                        params
                            .iter()
                            .filter(|param| *param.name() == VCardParameterName::Value)
                            .nth(pos)
                            .and_then(|param| match param.value() {
                                ParamValueRef::ValueType(v) => Some(v),
                                _ => None,
                            })
                    }
                    .unwrap_or(default_type);
                    if is_v4 {
                        v.format_as_vcard(out, &typ)?;
                    } else {
                        v.format_as_legacy_vcard(out, &typ)?;
                    }
                }
                ValueRef::Binary { content_type, data } => {
                    if is_v4 {
                        out.write_str("data:")?;
                        out.write_str(content_type.unwrap_or_default())?;
                        out.write_str(";")?;
                        out.write_atomic("base64\\,")?;
                    }
                    write_bytes(out, data)?;
                }
                ValueRef::Iana(v) => out.write_atomic(v)?,
            }
        }
    }

    out.end_line()
}

impl PartialDateTime {
    pub fn format_as_vcard(&self, out: &mut impl Write, fmt: &VCardValueType) -> std::fmt::Result {
        if matches!(fmt, VCardValueType::Timestamp) {
            write!(
                out,
                "{:04}{:02}{:02}T{:02}{:02}{:02}",
                self.year.unwrap_or_default(),
                self.month.unwrap_or_default(),
                self.day.unwrap_or_default(),
                self.hour.unwrap_or_default(),
                self.minute.unwrap_or_default(),
                self.second.unwrap_or_default()
            )?;

            if let Some(tz_hour) = self.tz_hour {
                let tz_minute = self.tz_minute.unwrap_or_default();
                if tz_hour == 0 && tz_minute == 0 {
                    write!(out, "Z")?;
                } else {
                    write!(
                        out,
                        "{}{:02}",
                        if self.tz_minus { "-" } else { "+" },
                        tz_hour,
                    )?;

                    if let Some(tz_minute) = self.tz_minute {
                        write!(out, "{:02}", tz_minute)?;
                    }
                }
            }
            Ok(())
        } else {
            let missing_time =
                self.hour.is_none() && self.minute.is_none() && self.second.is_none();
            let missing_tz = self.tz_hour.is_none();

            if matches!(
                fmt,
                VCardValueType::Date | VCardValueType::DateAndOrTime | VCardValueType::DateTime
            ) {
                match (self.year, self.month, self.day) {
                    (Some(year), Some(month), Some(day)) => {
                        write!(out, "{:04}{:02}{:02}", year, month, day)?;
                    }
                    (Some(year), Some(month), None) => {
                        if missing_time && missing_tz {
                            write!(out, "{:04}-{:02}", year, month)?;
                        } else {
                            write!(out, "{:04}{:02}", year, month)?;
                        }
                    }
                    (None, Some(month), Some(day)) => {
                        write!(out, "--{:02}{:02}", month, day)?;
                    }
                    (None, None, Some(day)) => {
                        write!(out, "---{:02}", day)?;
                    }
                    (Some(year), None, None) => {
                        write!(out, "{:04}", year)?;
                    }
                    (None, Some(month), None) => {
                        write!(out, "--{month}")?;
                    }
                    _ => {}
                }
            }

            if matches!(
                fmt,
                VCardValueType::DateAndOrTime | VCardValueType::DateTime | VCardValueType::Time
            ) && !missing_time
            {
                if matches!(
                    fmt,
                    VCardValueType::DateAndOrTime | VCardValueType::DateTime
                ) {
                    write!(out, "T")?;
                }
                let mut last_is_some = false;
                for value in [&self.hour, &self.minute, &self.second].iter() {
                    if let Some(value) = value {
                        write!(out, "{:02}", value)?;
                        last_is_some = true;
                    } else if !last_is_some {
                        write!(out, "-")?;
                    }
                }
            }

            if matches!(
                fmt,
                VCardValueType::DateAndOrTime
                    | VCardValueType::DateTime
                    | VCardValueType::Time
                    | VCardValueType::UtcOffset
            ) {
                match (self.tz_hour, self.tz_minute) {
                    (Some(0), Some(0)) | (Some(0), _) => {
                        write!(out, "Z")?;
                    }
                    (Some(hour), Some(minute)) => {
                        if self.tz_minus {
                            write!(out, "-")?;
                        } else {
                            write!(out, "+")?;
                        }
                        write!(out, "{hour:02}{minute:02}")?;
                    }
                    (Some(hour), None) => {
                        if self.tz_minus {
                            write!(out, "-")?;
                        } else {
                            write!(out, "+")?;
                        }
                        write!(out, "{hour:02}")?;
                    }
                    _ => {}
                }
            }

            Ok(())
        }
    }

    pub fn format_as_legacy_vcard(
        &self,
        out: &mut impl Write,
        fmt: &VCardValueType,
    ) -> std::fmt::Result {
        if matches!(fmt, VCardValueType::Timestamp) {
            write!(
                out,
                "{:04}{:02}{:02}",
                self.year.unwrap_or_default(),
                self.month.unwrap_or_default(),
                self.day.unwrap_or_default(),
            )?;

            if self.hour.is_some() {
                write!(
                    out,
                    "T{:02}{:02}{:02}",
                    self.hour.unwrap_or_default(),
                    self.minute.unwrap_or_default(),
                    self.second.unwrap_or_default()
                )?;
            }

            if let Some(tz_hour) = self.tz_hour {
                let tz_minute = self.tz_minute.unwrap_or_default();
                if tz_hour == 0 && tz_minute == 0 {
                    write!(out, "Z")?;
                } else {
                    write!(
                        out,
                        "{}{:02}",
                        if self.tz_minus { "-" } else { "+" },
                        tz_hour,
                    )?;

                    if let Some(tz_minute) = self.tz_minute {
                        write!(out, "{:02}", tz_minute)?;
                    }
                }
            }
            Ok(())
        } else {
            let missing_time =
                self.hour.is_none() && self.minute.is_none() && self.second.is_none();

            if matches!(
                fmt,
                VCardValueType::Date | VCardValueType::DateAndOrTime | VCardValueType::DateTime
            ) {
                match (self.year, self.month, self.day) {
                    (Some(year), Some(month), Some(day)) => {
                        write!(out, "{:04}-{:02}-{:02}", year, month, day)?;
                    }
                    (Some(year), Some(month), None) => {
                        write!(out, "{:04}-{:02}", year, month)?;
                    }
                    (None, Some(month), Some(day)) => {
                        write!(out, "--{:02}-{:02}", month, day)?;
                    }
                    (None, None, Some(day)) => {
                        write!(out, "---{:02}", day)?;
                    }
                    (Some(year), None, None) => {
                        write!(out, "{:04}", year)?;
                    }
                    (None, Some(month), None) => {
                        write!(out, "--{month}")?;
                    }
                    _ => {}
                }
            }

            if matches!(
                fmt,
                VCardValueType::DateAndOrTime | VCardValueType::DateTime | VCardValueType::Time
            ) && !missing_time
            {
                if matches!(
                    fmt,
                    VCardValueType::DateAndOrTime | VCardValueType::DateTime
                ) {
                    write!(out, "T")?;
                }
                let mut last_is_some = false;
                for value in [&self.hour, &self.minute, &self.second].iter() {
                    if let Some(value) = value {
                        if last_is_some {
                            write!(out, ":")?;
                        }
                        write!(out, "{:02}", value)?;
                        last_is_some = true;
                    } else if !last_is_some {
                        write!(out, "-")?;
                    }
                }
            }

            if matches!(
                fmt,
                VCardValueType::DateAndOrTime
                    | VCardValueType::DateTime
                    | VCardValueType::Time
                    | VCardValueType::UtcOffset
            ) {
                match (self.tz_hour, self.tz_minute) {
                    (Some(0), Some(0)) | (Some(0), _) => {
                        write!(out, "Z")?;
                    }
                    (Some(hour), Some(minute)) => {
                        if self.tz_minus {
                            write!(out, "-")?;
                        } else {
                            write!(out, "+")?;
                        }
                        write!(out, "{hour:02}:{minute:02}")?;
                    }
                    (Some(hour), None) => {
                        if self.tz_minus {
                            write!(out, "-")?;
                        } else {
                            write!(out, "+")?;
                        }
                        write!(out, "{hour:02}")?;
                    }
                    _ => {}
                }
            }

            Ok(())
        }
    }
}

#[cfg(feature = "rkyv")]
impl crate::common::ArchivedPartialDateTime {
    pub fn format_as_vcard(&self, out: &mut impl Write, fmt: &VCardValueType) -> std::fmt::Result {
        self.to_native().format_as_vcard(out, fmt)
    }

    pub fn format_as_legacy_vcard(
        &self,
        out: &mut impl Write,
        fmt: &VCardValueType,
    ) -> std::fmt::Result {
        self.to_native().format_as_legacy_vcard(out, fmt)
    }
}

impl Display for VCardVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VCardVersion::V2_0 => write!(f, "2.0"),
            VCardVersion::V2_1 => write!(f, "2.1"),
            VCardVersion::V3_0 => write!(f, "3.0"),
            VCardVersion::V4_0 => write!(f, "4.0"),
        }
    }
}
