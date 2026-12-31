//! frontmatter: the block of `key: value` lines at the start of a copy or a handoff
//! (plugin/helper/lib/frontmatter.pm): `write` and `read`.

use super::util;
use crate::jsonc::{self, PStr, Val};

/// `$PLAIN`, and no blank at the end, `: ` or ` #` inside: a value that needs no quotes.
fn is_plain(s: &[u8]) -> bool {
    let first = |c: &u8| c.is_ascii_alphanumeric() || b"_~/".contains(c);
    let more = |c: &u8| c.is_ascii_alphanumeric() || b"_.:/@+~ ,()=-".contains(c);
    s.first().is_some_and(first)
        && s.iter().all(more)
        && s.last() != Some(&b' ')
        && !s.windows(2).any(|w| w == b": ")
}

/// frontmatter::write: the block of these pairs, UTF-8 bytes. An undef or empty value is left out; a
/// list, an object and a JSON true or false are written as JSON, a text that is not plain quoted.
pub fn write(pairs: &[(&str, Val)]) -> Vec<u8> {
    let mut out = b"---\n".to_vec();
    for (k, v) in pairs {
        let line = match util::plain(v) {
            None if matches!(v, Val::Null) => continue,
            None => jsonc::encode_bytes(v),
            Some(s) if s.b.is_empty() => continue,
            Some(s) if is_plain(&s.b) => s.b,
            Some(s) => jsonc::encode_bytes(&Val::Str(s)),
        };
        out.extend_from_slice(&util::join(&[k.as_bytes(), b": ", &line, b"\n"]));
    }
    out.extend_from_slice(b"---\n");
    out
}

/// frontmatter::read of a file's bytes: the keys and values, or None without a valid block.
pub fn read(raw: &[u8]) -> Option<Val> {
    read_text(&PStr::bytes(raw)).map(|(head, _)| head)
}

/// frontmatter::read: the keys and values, and the text after the block.
///
/// The text is read as characters when it is UTF-8 with a character outside ASCII, else as bytes
/// (util::text), and so are its values. A value that starts with `"`, `[` or `{` is JSON; one that
/// does not decode makes the whole block invalid, as does a line of another form.
pub fn read_text(text: &PStr) -> Option<(Val, PStr)> {
    let text = crate::rx::text(text);
    let part = |b: &[u8]| PStr {
        b: b.to_vec(),
        utf8: text.utf8,
    };
    let rest = text.b.strip_prefix(b"---\n")?;
    let end = rest.windows(5).position(|w| w == b"\n---\n")?;
    let mut kv: Vec<(PStr, Val)> = Vec::new();
    for line in rest[..end].split(|&c| c == b'\n') {
        if !util::has_nonspace(&part(line)) {
            continue;
        }
        let word = |c: &&u8| c.is_ascii_alphanumeric() || **c == b'_';
        let n = line.iter().take_while(word).count();
        if n == 0 {
            return None;
        }
        let value = part(line[n..].strip_prefix(b": ")?);
        let value = match value.b.first() {
            Some(b'"' | b'[' | b'{') => jsonc::decode_str(&value).ok()?,
            _ => Val::Str(value),
        };
        let key = PStr::bytes(&line[..n]);
        // a hash: the last value of a key stands
        kv.retain(|(k, _)| *k != key);
        kv.push((key, value));
    }
    Some((Val::Map(kv), part(&rest[end + 5..])))
}
