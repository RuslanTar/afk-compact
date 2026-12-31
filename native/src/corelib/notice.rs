//! Part of plugin/helper/lib/notice.pm: the watcher's first-run notice. `spec` is its
//! id and text (not the version, which nobody reads), `text` the text alone.

use super::rc::RunCtx;
use super::util;
use crate::jsonc::PStr;
use crate::plat::fs::{self, Died};

/// notice.pm's $MAX_CHARS.
const MAX_CHARS: usize = 200;
/// notice.pm's $PH, written in parts as there: tools/build fills the whole word in the assets.
const PLACEHOLDER: &str = concat!("{", "{plugin}", "}");

/// notice::valid_id: `\A[a-z0-9][a-z0-9-]{0,40}\z`.
pub fn valid_id(id: &[u8]) -> bool {
    let word = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    (1..=41).contains(&id.len()) && word(&id[0]) && id.iter().all(|c| word(c) || *c == b'-')
}

fn fallback(brand: &PStr) -> PStr {
    util::cat(&[
        brand,
        &PStr::ascii(
            ": local compaction logs are on (content-free; nothing is sent). To share them: /",
        ),
        brand,
        &PStr::ascii(":report. To turn them off: set watcher to false in /config."),
    ])
}

/// notice::fill: the plugin's name in place of each placeholder.
fn fill(t: &PStr, brand: &PStr) -> PStr {
    let ph = PLACEHOLDER.as_bytes();
    let mut parts = Vec::new();
    let mut rest = t.b.as_slice();
    let part = |b: &[u8]| PStr {
        b: b.to_vec(),
        utf8: t.utf8,
    };
    while let Some(at) = rest.windows(ph.len()).position(|w| w == ph) {
        parts.extend([part(&rest[..at]), brand.clone()]);
        rest = &rest[at + ph.len()..];
    }
    parts.push(part(rest));
    util::cat(&parts.iter().collect::<Vec<_>>())
}

/// `/\{\{|\}\}|@[a-z_]+@/`: a placeholder that nothing filled.
fn unfilled(t: &[u8]) -> bool {
    let mut names = t.split(|&c| c == b'@').skip(1).peekable();
    let mut at = false;
    while let Some(n) = names.next() {
        // the piece after the last `@` is closed by none
        at |= names.peek().is_some()
            && !n.is_empty()
            && n.iter().all(|c| c.is_ascii_lowercase() || *c == b'_');
    }
    at || t.windows(2).any(|w| w == b"{{" || w == b"}}")
}

/// notice::spec: the id and the text of the spec's `notice` object with the plugin's name filled, else (no
/// such object, no string, over 200 characters, a placeholder left) the fixed ones.
pub fn spec(rc: &RunCtx) -> (PStr, PStr) {
    let brand = &rc.ctx.brand;
    let n = rc.spec.as_ref().ok().and_then(|s| s.get("notice").ok());
    n.and_then(|n| util::plain_at(n, "id").zip(util::plain_at(n, "text")))
        .filter(|(id, _)| valid_id(&id.b))
        .map(|(id, t)| (id, fill(&t, brand)))
        .filter(|(_, t)| util::length(t) <= MAX_CHARS && !unfilled(&t.b))
        .unwrap_or_else(|| (PStr::ascii("watcher-1"), fallback(brand)))
}

/// `spec`'s text.
pub fn text(rc: &RunCtx) -> PStr {
    spec(rc).1
}

/// notice::shown: the notice's marker is there.
pub fn shown(watch: &[u8], id: &[u8]) -> bool {
    fs::path(&util::join(&[watch, b"/notice/", id, b".shown"])).exists()
}

/// notice::claim: `show` when this call made `<watch>/notice/<id>.shown`, `seen` when it was there,
/// None when it cannot be made. An error only for a folder that cannot be made.
pub fn claim(watch: &[u8], id: &[u8]) -> Result<Option<&'static str>, Died> {
    if !valid_id(id) {
        return Ok(None);
    }
    let dir = util::join(&[watch, b"/notice"]);
    fs::mkdir_p(&dir)?;
    util::set_mode(&fs::path(&dir), 0o700);
    let marker = util::join(&[&dir, b"/", id, b".shown"]);
    if matches!(crate::lock::write_excl(&marker, b"", 0o600), Ok(true)) {
        return Ok(Some("show"));
    }
    Ok(fs::path(&marker).exists().then_some("seen"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders() {
        let ph = PLACEHOLDER;
        let t = PStr::ascii(&format!("{ph}: a {ph}"));
        assert_eq!(fill(&t, &PStr::ascii("x")), PStr::ascii("x: a x"));
        assert_eq!(fill(&t, &PStr::chars("é")), PStr::chars("é: a é"));
        assert_eq!(fill(&PStr::chars("é"), &t), PStr::chars("é"));
        for (t, want) in [
            ("a@b", false),
            ("@a_b@", true),
            ("x@A@", false),
            ("x@A@b@", true),
            ("@@", false),
            ("a@b @c", false),
            ("a}} ", true),
            ("{ {", false),
            ("{{", true),
        ] {
            assert_eq!(unfilled(t.as_bytes()), want, "{t}");
        }
    }

    #[test]
    fn ids() {
        for (id, want) in [
            ("watcher-1", true),
            ("", false),
            ("-a", false),
            ("a\n", false),
            ("A", false),
            ("../x", false),
        ] {
            assert_eq!(valid_id(id.as_bytes()), want, "{id}");
        }
        assert!(valid_id(&[b'a'; 41]) && !valid_id(&[b'a'; 42]));
    }
}
