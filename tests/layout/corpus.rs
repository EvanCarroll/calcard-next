/*
 * SPDX-FileCopyrightText: 2026 Evan Carroll
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! Shared by the tests that pin a persisted form of the parsed corpus
//! (`rkyv_layout`, `serde_layout`) and by `archived_writer`, which compares
//! what the native types and their archived forms write.

use calcard_next::{Entry, Parser, icalendar::ICalendar, vcard::VCard};
use std::{
    fmt::Write,
    fs,
    path::{Path, PathBuf},
};

pub enum Parsed {
    ICalendar(ICalendar),
    VCard(VCard),
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

/// Every calendar and card of the corpus, by input file, in name order. The
/// two `all_names` fixtures hold every registered name the parsers know, so
/// that each variant of each enum is covered and not only those the corpus
/// happens to use.
#[allow(dead_code)]
pub fn corpus() -> Vec<(String, Vec<Parsed>)> {
    let mut files = Vec::new();
    for dir in ["ical", "vcard"] {
        let path = root().join("resources").join(dir);
        let mut names: Vec<_> = fs::read_dir(&path)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        files.extend(names.into_iter().map(|name| format!("{dir}/{name}")));
    }
    files.push("fixtures/all_names.ics".to_string());
    files.push("fixtures/all_names.vcf".to_string());

    files
        .into_iter()
        .map(|name| {
            let input = fs::read(root().join("resources").join(&name)).unwrap();
            let input = String::from_utf8_lossy(&input);
            let mut parser = Parser::new(&input);
            let mut parsed = Vec::new();
            loop {
                match parser.entry() {
                    Entry::ICalendar(ical) => parsed.push(Parsed::ICalendar(ical)),
                    Entry::VCard(vcard) => parsed.push(Parsed::VCard(vcard)),
                    Entry::Eof => break,
                    _ => {}
                }
            }
            (name, parsed)
        })
        .collect()
}

/// 64-bit FNV-1a. The pinned hashes must not depend on the standard
/// library's or a crate's hasher, which may change between versions.
#[allow(dead_code)]
pub struct Fnv(u64);

#[allow(dead_code)]
impl Fnv {
    pub fn new() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }

    pub fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    pub fn finish(&self) -> u64 {
        self.0
    }
}

/// One line per input file: how many calendars and cards it holds, the total
/// length of their serialized forms and a hash of them.
#[allow(dead_code)]
pub fn pin(serialize: impl Fn(&Parsed) -> Vec<u8>) -> String {
    let mut out = String::new();
    for (name, parsed) in corpus() {
        let mut hash = Fnv::new();
        let mut len = 0;
        for item in &parsed {
            let bytes = serialize(item);
            len += bytes.len();
            hash.write(&(bytes.len() as u64).to_le_bytes());
            hash.write(&bytes);
        }
        writeln!(
            out,
            "{name} entries={} bytes={len} fnv1a={:016x}",
            parsed.len(),
            hash.finish()
        )
        .unwrap();
    }
    out
}

/// Compares with `tests/golden/<name>`; `UPDATE_GOLDEN=1` rewrites it. These
/// goldens pin formats that users persist: a difference is a breaking change
/// to stored data, not an output change to accept.
#[allow(dead_code)]
pub fn check_golden(name: &str, actual: &str) {
    let path = root().join("golden").join(name);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        fs::write(&path, actual).unwrap();
        return;
    }
    let expected = fs::read_to_string(&path).unwrap_or_default();
    if expected != actual {
        let actual_path = root().join("golden").join(format!("{name}.actual"));
        fs::write(&actual_path, actual).unwrap();
        let differing = expected
            .lines()
            .zip(actual.lines())
            .filter(|(expected, actual)| expected != actual)
            .map(|(_, actual)| actual)
            .take(10)
            .collect::<Vec<_>>()
            .join("\n");
        panic!(
            "{name} differs from the pinned form; see {}\n{differing}",
            actual_path.display()
        );
    }
}
