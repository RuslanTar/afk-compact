//! watchexport/schema: the allow list of the export (plugin/helper/lib/watch/export_schema.pm). The rows
//! (`schema_table.rs`) are made by tools/build from that file, the one source: a field with no row is
//! dropped, and so is a whole row whose `ev` has none.

pub use super::schema_table::{BUILTIN_TOOLS, CONTENT, SECTION_KEEP, VERSION};
use super::schema_table::{ENVELOPE, SCHEMA};
use crate::corelib::util;
use crate::jsonc::Val;
use crate::watch::io;

/// The fields of a row or of an object in one, by name.
pub type Fields = &'static [(&'static str, Class)];

/// What a field's value may be (export_schema.pm's text lists them).
#[derive(Debug, PartialEq)]
pub enum Class {
    Num,
    Int,
    Bool,
    Nonce,
    Id6,
    Hex8,
    Hex12,
    Stamp,
    Ts,
    Version,
    Model,
    Rule,
    Window,
    Wsrc,
    Hash,
    Actor,
    Slot,
    Word,
    Tool,
    Heading,
    Drop,
    /// One of these words, else `other`.
    Enum(&'static [&'static str]),
    /// One of the words, or `<prefix>:<word>`.
    Pre(&'static [&'static str], &'static [&'static str]),
    List(&'static Class),
    /// `{key: number}`: the keys' class.
    Counts(&'static Class),
    Obj(Fields),
    /// One of the words as it is, else the class.
    Or(&'static Class, &'static [&'static str]),
}

/// The class of a field in a list of them.
pub fn class_of(fields: Fields, name: &[u8]) -> Option<&'static Class> {
    let i = fields.binary_search_by(|(f, _)| f.as_bytes().cmp(name));
    i.ok().map(|i| &fields[i].1)
}

pub fn envelope() -> Fields {
    ENVELOPE
}

pub fn schema() -> &'static [(&'static str, Fields)] {
    SCHEMA
}

/// The fields of an `ev`; None: such a row is not exported.
pub fn row(ev: &[u8]) -> Option<(&'static str, Fields)> {
    let i = SCHEMA.binary_search_by(|(e, _)| e.as_bytes().cmp(ev));
    i.ok().map(|i| SCHEMA[i])
}

/// builtin_tool: Claude Code's own tool names.
pub fn builtin_tool(name: &[u8]) -> bool {
    BUILTIN_TOOLS.iter().any(|t| t.as_bytes() == name)
}

/// SECTION_KEEP: `preamble` and `other`.
pub fn section_kept(id: &[u8]) -> bool {
    SECTION_KEEP.iter().any(|k| k.as_bytes() == id)
}

fn hex(b: &[u8], n: usize) -> bool {
    b.len() == n && b.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

/// `\A[0-9a-f]{12}\z`: a keyed hash.
pub fn is_hash12(b: &[u8]) -> bool {
    hex(b, 12)
}

/// content_kind: the kind of a zip entry that holds session text (`<kind>/<12 hex>.md`).
pub fn content_kind(name: &[u8]) -> Option<&'static str> {
    CONTENT.iter().map(|(k, _)| *k).find(|k| {
        let rest = name.strip_prefix(k.as_bytes());
        let id = rest
            .and_then(|r| r.strip_prefix(b"/"))
            .and_then(|r| r.strip_suffix(b".md"));
        id.is_some_and(is_hash12)
    })
}

/// The manifest's flag of a content kind.
pub fn flag_of(kind: &str) -> &'static str {
    let row = CONTENT.iter().find(|(k, _)| *k == kind);
    row.map_or("", |(_, flag)| flag)
}

/// content_allowed: the kind's flag is true in the manifest.
pub fn content_allowed(manifest: &Val, kind: &str) -> bool {
    match manifest.get(flag_of(kind)) {
        Some(Val::Bool(b)) => *b,
        Some(v) => util::plain(v).is_some_and(|p| p.b == b"1"),
        None => false,
    }
}

/// `$SECTION_ID_RE`: a fixed section id, `main:<role>` or `sub:<role>`.
pub fn section_id(id: &[u8]) -> bool {
    let role = id
        .strip_prefix(b"main:")
        .or_else(|| id.strip_prefix(b"sub:"));
    role.is_some_and(|r| {
        (1..=32).contains(&r.len())
            && r[0].is_ascii_lowercase()
            && r.iter().all(|c| c.is_ascii_lowercase() || *c == b'-')
    })
}

/// Where a field of the `heading` class holds its ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// The keys of a counts object.
    Key,
    /// The value, or each item of a list.
    Value,
}

/// heading_fields: the fields of the `heading` class of an `ev`.
pub fn heading_fields(ev: &[u8]) -> Vec<(&'static str, How)> {
    let fields = row(ev).map_or(&[][..], |(_, f)| f);
    let how = |c: &Class| match c {
        Class::Heading | Class::List(Class::Heading) => Some(How::Value),
        Class::Counts(Class::Heading) => Some(How::Key),
        _ => None,
    };
    fields
        .iter()
        .filter_map(|(f, c)| Some((*f, how(c)?)))
        .collect()
}

/// _spec_version: the spec's version as a number; None for an older or a missing spec.
pub fn spec_version(spec: Option<&Val>) -> Option<i64> {
    let v = io::text_at(spec?, "spec_version")?;
    let ok = (1..=4).contains(&v.len()) && v.iter().all(u8::is_ascii_digit);
    ok.then(|| v.iter().fold(0, |n, c| n * 10 + i64::from(c - b'0')))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both searches are by name, so every list must be in the order of its names.
    #[test]
    fn the_rows_are_in_order() {
        fn sorted(f: Fields) {
            assert!(f.windows(2).all(|w| w[0].0 < w[1].0), "{:?}", f[0].0);
            f.iter().for_each(|(_, c)| inner(c));
        }
        fn inner(c: &'static Class) {
            match c {
                Class::Obj(f) => sorted(f),
                Class::List(c) | Class::Counts(c) | Class::Or(c, _) => inner(c),
                _ => {}
            }
        }
        sorted(ENVELOPE);
        assert!(SCHEMA.windows(2).all(|w| w[0].0 < w[1].0));
        SCHEMA.iter().for_each(|(_, f)| sorted(f));
        assert!(SCHEMA.len() > 100);
    }

    #[test]
    fn names_of_entries_and_sections() {
        let kind = |n: &str| content_kind(n.as_bytes());
        assert_eq!(kind("summaries/0123456789ab.md"), Some("summaries"));
        assert_eq!(kind("handoffs/0123456789ab.md"), Some("handoffs"));
        for n in [
            "summaries/0123456789ab.md\n",
            "summaries/0123456789aB.md",
            "summaries//0123456789a.md",
            "rows/0123456789ab.md",
        ] {
            assert_eq!(kind(n), None, "{n}");
        }
        assert!(section_id(b"main:next-steps") && section_id(b"sub:a"));
        assert!(!section_id(b"main:3") && !section_id(b"main:") && !section_id(b"other"));
    }
}
