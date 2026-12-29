//! frontmatter: the block of `key: value` lines at the start of a copy or a handoff
//! (plugin/helper/lib/frontmatter.pm `read`). `write` comes with the commands that save one.

use super::util;
use crate::jsonc::{self, PStr, Val};

/// frontmatter::read of a file's bytes: the keys and values, or None without a valid block. Not
/// here: the text after the block, which no slice A command asks for.
///
/// The text is read as characters when it is UTF-8 with a character outside ASCII, else as bytes
/// (util::text), and so are its values. A value that starts with `"`, `[` or `{` is JSON; one that
/// does not decode makes the whole block invalid, as does a line of another form.
pub fn read(raw: &[u8]) -> Option<Val> {
    let text = util::text(raw);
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
        kv.push((PStr::bytes(&line[..n]), value));
    }
    Some(Val::Map(kv))
}
