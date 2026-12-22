/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

use crate::{Parser, common::IanaParse};
use std::borrow::Cow;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Token<'x> {
    pub(crate) text: Cow<'x, [u8]>,
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) stop_char: StopChar,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(crate) enum StopChar {
    Colon,
    Semicolon,
    Comma,
    Equal,
    Dot,
    Lf,
}

/// What a byte means to the tokenizer in a [`TokenMode`].
type ByteClass = u8;

const ORDINARY: ByteClass = 0;
const WHITESPACE: ByteClass = 1;
const CR: ByteClass = 2;
const LF: ByteClass = 3;
const BACKSLASH: ByteClass = 4;
const QUOTE: ByteClass = 5;
const COLON: ByteClass = 6;
const SEMICOLON: ByteClass = 7;
const COMMA: ByteClass = 8;
const EQUAL: ByteClass = 9;
const DOT: ByteClass = 10;
const CONTROL: ByteClass = 11;

/// The characters a token stops at, and those it drops.
struct Classes {
    colon: bool,
    semicolon: bool,
    comma: bool,
    equal: bool,
    dot: bool,
    /// `"` is not part of the token, and a stop character between two of
    /// them is.
    unquote: bool,
    /// Control characters are dropped.
    strip_ctl: bool,
}

impl Classes {
    const fn table(self) -> [ByteClass; 256] {
        let mut table = [ORDINARY; 256];
        table[b' ' as usize] = WHITESPACE;
        table[b'\t' as usize] = WHITESPACE;
        table[b'\r' as usize] = CR;
        table[b'\n' as usize] = LF;
        table[b'\\' as usize] = BACKSLASH;
        if self.unquote {
            table[b'"' as usize] = QUOTE;
        }
        if self.colon {
            table[b':' as usize] = COLON;
        }
        if self.semicolon {
            table[b';' as usize] = SEMICOLON;
        }
        if self.comma {
            table[b',' as usize] = COMMA;
        }
        if self.equal {
            table[b'=' as usize] = EQUAL;
        }
        if self.dot {
            table[b'.' as usize] = DOT;
        }
        if self.strip_ctl {
            let mut byte = 0;
            while byte < 0x20 {
                if table[byte] == ORDINARY {
                    table[byte] = CONTROL;
                }
                byte += 1;
            }
            table[0x7F] = CONTROL;
        }
        table
    }
}

static IANA_TOKEN: [ByteClass; 256] = Classes {
    colon: true,
    semicolon: true,
    comma: true,
    equal: true,
    dot: false,
    unquote: true,
    strip_ctl: false,
}
.table();
static GROUP_OR_IANA_TOKEN: [ByteClass; 256] = Classes {
    colon: true,
    semicolon: true,
    comma: true,
    equal: true,
    dot: true,
    unquote: true,
    strip_ctl: false,
}
.table();
static SINGLE_VALUE: [ByteClass; 256] = Classes {
    colon: false,
    semicolon: false,
    comma: false,
    equal: false,
    dot: false,
    unquote: false,
    strip_ctl: false,
}
.table();
static COMMA_VALUES: [ByteClass; 256] = Classes {
    colon: false,
    semicolon: false,
    comma: true,
    equal: false,
    dot: false,
    unquote: false,
    strip_ctl: false,
}
.table();
static SEMICOLON_VALUES: [ByteClass; 256] = Classes {
    colon: false,
    semicolon: true,
    comma: false,
    equal: false,
    dot: false,
    unquote: false,
    strip_ctl: false,
}
.table();
static SEMICOLON_AND_COMMA_VALUES: [ByteClass; 256] = Classes {
    colon: false,
    semicolon: true,
    comma: true,
    equal: false,
    dot: false,
    unquote: false,
    strip_ctl: false,
}
.table();
static PARAM_VALUE: [ByteClass; 256] = Classes {
    colon: true,
    semicolon: true,
    comma: true,
    equal: false,
    dot: false,
    unquote: true,
    strip_ctl: true,
}
.table();
static RRULE_VALUE: [ByteClass; 256] = Classes {
    colon: true,
    semicolon: true,
    comma: true,
    equal: true,
    dot: false,
    unquote: false,
    strip_ctl: false,
}
.table();

/// How the next token is read: where it stops, and what is dropped from or
/// unfolded into it.
#[derive(Clone, Copy)]
pub(crate) struct TokenMode {
    classes: &'static [ByteClass; 256],
    /// Leading and trailing whitespace is not part of the token.
    skip_ws: bool,
    /// A line that ends in `=` continues on the next (quoted-printable soft
    /// line break).
    pub(crate) unfold_qp: bool,
    /// A line of base64 characters continues the value, even when it does
    /// not begin with whitespace.
    pub(crate) unfold_b64: bool,
}

impl TokenMode {
    const fn new(classes: &'static [ByteClass; 256], skip_ws: bool) -> Self {
        TokenMode {
            classes,
            skip_ws,
            unfold_qp: false,
            unfold_b64: false,
        }
    }

    /// A property or parameter name.
    pub(crate) const IANA_TOKEN: TokenMode = TokenMode::new(&IANA_TOKEN, true);
    /// A property name that a vCard group and a `.` may precede.
    pub(crate) const GROUP_OR_IANA_TOKEN: TokenMode = TokenMode::new(&GROUP_OR_IANA_TOKEN, true);
    /// The rest of the line.
    pub(crate) const SINGLE_VALUE: TokenMode = TokenMode::new(&SINGLE_VALUE, false);
    pub(crate) const COMMA_VALUES: TokenMode = TokenMode::new(&COMMA_VALUES, true);
    pub(crate) const SEMICOLON_VALUES: TokenMode = TokenMode::new(&SEMICOLON_VALUES, false);
    pub(crate) const SEMICOLON_AND_COMMA_VALUES: TokenMode =
        TokenMode::new(&SEMICOLON_AND_COMMA_VALUES, false);
    pub(crate) const PARAM_VALUE: TokenMode = TokenMode::new(&PARAM_VALUE, true);
    pub(crate) const RRULE_VALUE: TokenMode = TokenMode::new(&RRULE_VALUE, true);
}

impl<'x> Parser<'x> {
    fn try_unfold(&mut self) -> bool {
        if matches!(self.input.get(self.pos), Some(b' ' | b'\t')) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn is_base64_continuation(&self, idx: usize) -> bool {
        let mut has_data = false;

        for ch in self.input.get(idx + 1..).unwrap_or_default() {
            match ch {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'+' | b'/' | b'=' => has_data = true,
                b'\r' => {}
                b'\n' => break,
                _ => return false,
            }
        }

        has_data
    }

    pub(crate) fn token(&mut self) -> Option<Token<'x>> {
        let input = self.input;
        let mode = self.mode;
        let classes = mode.classes;
        let mut offset_start = usize::MAX;
        let mut offset_end = usize::MAX;
        let mut last_idx = 0;
        let mut in_quote = false;
        let stop_char;
        // Empty while the token is a slice of the input; it is copied here
        // once something is dropped from, or unescaped in, the middle of it.
        let mut buf: Vec<u8> = vec![];
        let mut skipped_ws = usize::MAX;

        'outer: loop {
            let idx = self.pos;
            let Some(&ch) = input.get(idx) else {
                if offset_start != usize::MAX {
                    stop_char = StopChar::Lf;
                    break;
                } else {
                    return None;
                }
            };
            self.pos += 1;
            last_idx = idx;

            let class = classes[ch as usize];
            let class = if in_quote && matches!(class, COLON..=DOT) {
                ORDINARY
            } else {
                class
            };

            match class {
                ORDINARY => {
                    // Take the run of ordinary bytes at once.
                    let mut end = self.pos;
                    while let Some(&next) = input.get(end)
                        && classes[next as usize] == ORDINARY
                    {
                        end += 1;
                    }
                    self.pos = end;
                    if offset_start == usize::MAX {
                        offset_start = idx;
                    }
                    offset_end = end - 1;
                    skipped_ws = usize::MAX;

                    if !buf.is_empty() {
                        buf.extend_from_slice(&input[idx..end]);
                    }
                }
                WHITESPACE => {
                    // Ignore leading and trailing whitespace (unless in a quoted string)
                    if in_quote || !mode.skip_ws || buf.last().is_some_and(|&lch| lch != ch) {
                        if offset_start == usize::MAX {
                            offset_start = idx;
                        }
                        offset_end = idx;
                        skipped_ws = usize::MAX;

                        if !buf.is_empty() {
                            buf.push(ch);
                        }
                    } else if skipped_ws == usize::MAX {
                        skipped_ws = idx;
                    }
                }
                CR => {}
                LF => {
                    if mode.unfold_qp
                        && buf.last().or_else(|| input.get(offset_end)).copied() == Some(b'=')
                    {
                        offset_end = idx;

                        if !buf.is_empty() {
                            buf.push(ch);
                        }
                    } else if self.try_unfold() {
                        if buf.is_empty() && offset_start != usize::MAX {
                            buf.extend_from_slice(&input[offset_start..=offset_end]);
                        }

                        if skipped_ws != usize::MAX && !buf.is_empty() {
                            buf.extend(
                                input[skipped_ws..idx]
                                    .iter()
                                    .filter(|ch| matches!(ch, b' ' | b'\t')),
                            );
                        }
                        skipped_ws = usize::MAX;
                    } else if mode.unfold_b64 && self.is_base64_continuation(idx) {
                        if buf.is_empty() && offset_start != usize::MAX {
                            buf.extend_from_slice(&input[offset_start..=offset_end]);
                        }
                        skipped_ws = usize::MAX;
                    } else {
                        stop_char = StopChar::Lf;
                        break;
                    }
                }
                BACKSLASH => {
                    let mut next_ch = b'\\';
                    let mut next_offset_end = idx;
                    while let Some(&ch) = input.get(self.pos) {
                        let idx = self.pos;
                        self.pos += 1;
                        match ch {
                            b'\t' | b'\r' => {}
                            b'\n' => {
                                if self.try_unfold() {
                                    if let Some(&ch) = input.get(self.pos) {
                                        next_ch = ch;
                                        next_offset_end = self.pos;
                                        self.pos += 1;
                                        break;
                                    }
                                } else {
                                    stop_char = StopChar::Lf;
                                    offset_end = idx - 1;
                                    break 'outer;
                                }
                            }
                            _ => {
                                next_ch = ch;
                                next_offset_end = idx;
                                break;
                            }
                        }
                    }
                    if offset_start != usize::MAX {
                        if buf.is_empty() {
                            buf.extend_from_slice(&input[offset_start..=offset_end]);
                        }

                        if skipped_ws != usize::MAX {
                            buf.extend(
                                input[skipped_ws..idx]
                                    .iter()
                                    .filter(|ch| matches!(ch, b' ' | b'\t')),
                            );
                        }
                    } else {
                        offset_start = next_offset_end;
                    }
                    skipped_ws = usize::MAX;
                    buf.push(match next_ch {
                        b'n' | b'N' => b'\n',
                        b'r' | b'R' => b'\r',
                        _ => next_ch,
                    });
                    offset_end = next_offset_end;
                }
                QUOTE => {
                    in_quote = !in_quote;
                }
                COLON => {
                    stop_char = StopChar::Colon;
                    break;
                }
                SEMICOLON => {
                    stop_char = StopChar::Semicolon;
                    break;
                }
                COMMA => {
                    stop_char = StopChar::Comma;
                    break;
                }
                EQUAL => {
                    stop_char = StopChar::Equal;
                    break;
                }
                DOT => {
                    stop_char = StopChar::Dot;
                    break;
                }
                // CONTROL
                _ => {
                    if buf.is_empty() && offset_start != usize::MAX {
                        buf.extend_from_slice(&input[offset_start..=offset_end]);
                    }
                }
            }
        }

        if offset_start != usize::MAX {
            self.last_token_end = offset_end;
        }

        if buf.is_empty() {
            if offset_start != usize::MAX {
                Some(Token {
                    text: Cow::Borrowed(&input[offset_start..=offset_end]),
                    start: offset_start,
                    end: offset_end,
                    stop_char,
                })
            } else {
                Some(Token {
                    text: Cow::Borrowed(b"".as_ref()),
                    start: last_idx,
                    end: last_idx,
                    stop_char,
                })
            }
        } else {
            Some(Token {
                text: Cow::Owned(buf),
                start: offset_start,
                end: offset_end,
                stop_char,
            })
        }
    }

    #[inline]
    pub(crate) fn token_until_lf(&mut self, last_stop_char: &mut StopChar) -> Option<Token<'x>> {
        if last_stop_char != &StopChar::Lf {
            self.token()
                .inspect(|token| *last_stop_char = token.stop_char)
        } else {
            None
        }
    }

    #[inline]
    pub(crate) fn parse_value_until_lf<T>(
        &mut self,
        separator: StopChar,
        last_stop_char: &mut StopChar,
    ) -> Option<Option<T>>
    where
        T: IanaParse + 'static,
    {
        if *last_stop_char != separator {
            self.token_until_lf(last_stop_char)
                .map(|token| T::parse(token.text.as_ref()))
        } else {
            None
        }
    }

    pub(crate) fn seek_lf(&mut self) -> bool {
        loop {
            match self.token() {
                Some(Token {
                    stop_char: StopChar::Lf,
                    ..
                }) => return true,
                None => return false,
                _ => {}
            }
        }
    }

    pub(crate) fn seek_value_or_eol(&mut self) -> StopChar {
        loop {
            match self.token() {
                Some(Token {
                    stop_char: StopChar::Colon,
                    ..
                }) => return StopChar::Colon,
                Some(Token {
                    stop_char: StopChar::Lf,
                    ..
                })
                | None => return StopChar::Lf,
                _ => {}
            }
        }
    }

    pub(crate) fn seek_param_value_or_eol(&mut self) -> StopChar {
        loop {
            match self.token() {
                Some(Token {
                    stop_char: stop_char @ (StopChar::Colon | StopChar::Semicolon | StopChar::Equal),
                    ..
                }) => return stop_char,
                Some(Token {
                    stop_char: StopChar::Lf,
                    ..
                })
                | None => return StopChar::Lf,
                _ => {}
            }
        }
    }
}

impl<'x> Token<'x> {
    pub fn new(text: Cow<'x, [u8]>) -> Self {
        Self {
            text,
            start: 0,
            end: 0,
            stop_char: StopChar::Lf,
        }
    }

    pub fn into_string(self) -> String {
        String::from_utf8(self.text.into_owned())
            .unwrap_or_else(|err| String::from_utf8_lossy(&err.into_bytes()).into_owned())
    }
}
