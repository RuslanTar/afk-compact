//! The local shadow trial, what is saved of a moment (plugin/helper/lib/trial.pm `_clean` to
//! `record_path`): the fields its record may hold, each by its form, and the two shadow replies, scanned
//! for secrets before anything is written.

use super::ctx::Ctx;
use super::gsd::{Hash, cat};
use super::rc::RunCtx;
use super::trial_config::{dir, hex64, inside, line, real, rel};
use super::trial_facts::OLD_EXT;
use super::util;
use crate::args::Stop;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs;
use crate::watch::io;
use crate::{lock, timefmt};
use std::collections::BTreeSet;
use std::ops::Range;

/// The most characters of a reply that is saved.
pub const REPLY_MAX: usize = 1_048_576;
pub const NATIVE_EXT: &str = ".native-summary.txt";

// ------------------------------------------------------------------ the fields

/// How a field's value is checked and kept.
#[derive(Clone, Copy)]
enum Form {
    Int,
    Num,
    Bool,
    Path,
    Text,
    Windows,
    /// A text of this form, a final newline aside (Perl's `$`).
    Is(fn(&[u8]) -> bool),
}

use Form::{Bool, Int, Is, Num as Number, Path, Text, Windows};

type Fields = [(&'static str, Form)];

fn of(b: &[u8], len: Range<usize>, more: &[u8], ok: fn(&u8) -> bool) -> bool {
    len.contains(&b.len()) && b.iter().all(|c| ok(c) || more.contains(c))
}

fn id(b: &[u8]) -> bool {
    of(b, 1..121, b"._:/-", u8::is_ascii_alphanumeric)
}

fn low_or_digit(c: &u8) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit()
}

/// `[a-z0-9-]{1,20}`: a moment's kind.
pub fn kind(b: &[u8]) -> bool {
    of(b, 1..21, b"-", low_or_digit)
}

fn word(b: &[u8]) -> bool {
    of(b, 1..21, b"-", u8::is_ascii_lowercase)
}

fn status(b: &[u8]) -> bool {
    of(b, 1..41, b":-", u8::is_ascii_lowercase)
}

fn error(b: &[u8]) -> bool {
    of(b, 1..41, b"_", u8::is_ascii_lowercase)
}

fn hex(c: &u8) -> bool {
    matches!(c, b'0'..=b'9' | b'a'..=b'f')
}

fn nonce(b: &[u8]) -> bool {
    of(b, 8..9, b"", hex)
}

fn head(b: &[u8]) -> bool {
    of(b, 4..65, b"", hex)
}

fn arm(b: &[u8]) -> bool {
    [&b"control"[..], b"payload"].contains(&b)
}

fn arm_source(b: &[u8]) -> bool {
    [&b"env"[..], b"cached", b"default"].contains(&b)
}

/// The mod's local time, with up to 3 digits of a second's parts and an offset or `Z`.
fn time(b: &[u8]) -> bool {
    let like = |b: &[u8], f: &[u8]| {
        let ok = |(c, f): (&u8, &u8)| match f {
            b'0' => c.is_ascii_digit(),
            b'+' => matches!(c, b'+' | b'-'),
            f => c == f,
        };
        b.len() == f.len() && b.iter().zip(f).all(ok)
    };
    let Some((at, rest)) = b.split_at_checked(19) else {
        return false;
    };
    let rest = match rest.strip_prefix(b".").map(util::digits) {
        Some((d, zone)) if (1..=3).contains(&d.len()) => zone,
        Some(_) => return false,
        None => rest,
    };
    like(at, b"0000-00-00T00:00:00") && (rest == b"Z" || like(rest, b"+00:00"))
}

/// A plain model id with Claude Code's `[1m]`-style suffix; a cloud path, which holds an account, is none.
fn model(b: &[u8]) -> bool {
    let (name, suffix) = match b.iter().position(|c| *c == b'[') {
        Some(i) => (&b[..i], Some(&b[i + 1..])),
        None => (b, None),
    };
    let suffix_ok = suffix.is_none_or(|s| {
        let s = s.strip_suffix(b"]");
        s.is_some_and(|s| of(s, 1..9, b"", low_or_digit))
    });
    suffix_ok && of(name, 1..65, b"._-", low_or_digit) && name[0].is_ascii_lowercase()
}

/// A near-limit skip's usage window: `kind:percent`.
fn window(b: &[u8]) -> bool {
    let Some(i) = b.iter().position(|c| *c == b':') else {
        return false;
    };
    let (k, n) = (&b[..i], &b[i + 1..]);
    of(k, 1..33, b"_", low_or_digit)
        && k[0].is_ascii_lowercase()
        && (n == b"unknown" || of(n, 1..5, b"", u8::is_ascii_digit))
}

const MOMENT: &Fields = &[
    ("session_id", Is(id)),
    ("kind", Is(kind)),
    ("trigger", Is(word)),
    ("position", Int),
    ("ht", Is(id)),
    ("ht_rerun", Is(id)),
    ("turn_id", Is(id)),
    ("nonce", Is(nonce)),
    ("opened_at", Is(time)),
    ("plugin_side", Is(word)),
    ("facts_age_s", Int),
    ("model", Is(model)),
    ("cc_version", Is(id)),
    ("worktree", Path),
    ("branch", Text),
    ("head", Is(head)),
    ("dirty", Int),
    ("old_chain_flagged", Int),
    ("tokens", Int),
    ("status", Is(status)),
    ("windows", Windows),
];
const ARM: &Fields = &[
    ("status", Is(status)),
    ("started_at", Is(time)),
    ("ended_at", Is(time)),
    ("http_status", Int),
    ("error", Is(error)),
    ("input_tokens", Int),
    ("output_tokens", Int),
    ("cache_read_input_tokens", Int),
    ("cache_creation_input_tokens", Int),
    ("read_share", Number),
    ("reads_est", Number),
    ("late", Bool),
];
const OLD: &Fields = &[("filled_sha256", Is(hex64)), ("adapter_sha256", Is(hex64))];
const NATIVE: &Fields = &[
    ("cc_version", Is(id)),
    ("head_sha256", Is(hex64)),
    ("tail_sha256", Is(hex64)),
    ("prompt_arm", Is(arm)),
    ("prompt_sha256", Is(hex64)),
    ("arm_source", Is(arm_source)),
    ("cache_prefix_flag", Bool),
    ("transcript_flag", Int),
    ("precompact_hooks", Bool),
    ("tail_supplied", Bool),
    ("compact_text_added", Bool),
    ("tail_line_sha256", Is(hex64)),
];

/// `0 + $v` of a text that is a number, or of a number.
fn plus(v: &Val, text: &[u8]) -> Val {
    let n = match v {
        Val::Num(n) => *n,
        _ => jsonc::perl_num_from_literal(&String::from_utf8_lossy(text)),
    };
    Val::Num(match n {
        Num::Nv(f) => jsonc::nv_add_zero(f),
        n => n,
    })
}

/// `-?\d{1,15}`, and with `part` a `.` and up to 6 digits more.
fn number(b: &[u8], part: bool) -> bool {
    let (whole, rest) = util::digits(b.strip_prefix(b"-").unwrap_or(b));
    let end = match rest.strip_prefix(b".").filter(|_| part) {
        Some(d) => of(d, 1..7, b"", u8::is_ascii_digit),
        None => rest.is_empty(),
    };
    (1..=15).contains(&whole.len()) && end
}

/// The value as it is kept; None: dropped.
fn kept(v: &Val, form: Form) -> Option<Val> {
    if matches!(v, Val::Null) {
        return Some(Val::Null);
    }
    if let Windows = form {
        let Val::Arr(l) = v else { return None };
        let ok = |v: &&Val| util::plain(v).is_some_and(|p| window(&p.b));
        return Some(Val::Arr(l.iter().filter(ok).take(8).cloned().collect()));
    }
    if let (Bool, Val::Bool(_)) = (form, v) {
        return Some(v.clone());
    }
    let p = util::plain(v)?;
    let own = line(&p.b);
    let one_line = !p.b.iter().any(|c| matches!(c, 0 | b'\n'));
    let ok = match form {
        Int | Number => {
            let ok = number(own, matches!(form, Number));
            return ok.then(|| plus(v, own));
        }
        Bool => {
            let ok = own == b"0" || own == b"1";
            // Perl's truth: `0` with a newline is true
            return ok.then(|| Val::Bool(p.b != b"0"));
        }
        Path => one_line && p.b.starts_with(b"/") && util::length(&p) <= 1024,
        Text => one_line && util::length(&p) <= 255,
        Is(form) => form(own),
        Windows => false,
    };
    ok.then(|| v.clone())
}

/// _clean: the fields known, each of its form; any other is dropped.
fn clean(from: &Val, fields: &Fields, out: &mut Val) {
    for (k, form) in fields {
        if let Some(v) = from.get(k).and_then(|v| kept(v, *form)) {
            Hash::set(out, k, v);
        }
    }
}

/// The input's own object, or an empty one.
fn object(v: &Val) -> Val {
    let own = Some(v).filter(|v| util::is_hash(v));
    own.cloned().unwrap_or(Val::Map(Vec::new()))
}

/// moment_meta.
pub fn moment_meta(from: &Val) -> Val {
    let mut o = Val::Map(Vec::new());
    clean(&object(from), MOMENT, &mut o);
    o
}

/// `$SKIP_RE`.
pub fn skipped(b: &[u8]) -> bool {
    const WHY: [&str; 8] = [
        "facts-timeout",
        "no-limits",
        "near-limit",
        "cold",
        "repo-skipped",
        "not-owner-config",
        "cc-version",
        "m3-off",
    ];
    let why = line(b).strip_prefix(b"skipped:");
    why.is_some_and(|w| WHY.iter().any(|k| k.as_bytes() == w))
}

const ARM_STATUS: [&str; 14] = [
    "ok",
    "reuse",
    "cancelled",
    "aborted",
    "api-error",
    "empty",
    "nothing-to-fork",
    "denied",
    "rejected",
    "no-scan",
    "no-old-skill",
    "no-native-prompt",
    "bad-reuse",
    "lost",
];

/// arm_meta: an arm's own fields, its status one that is known.
pub fn arm_meta(from: &Val, old: bool) -> Val {
    let from = object(from);
    let mut o = Val::Map(Vec::new());
    clean(&from, ARM, &mut o);
    clean(&from, if old { OLD } else { NATIVE }, &mut o);
    let known = |s: PStr| ARM_STATUS.iter().any(|k| util::is(&s, k)) || skipped(&s.b);
    if !util::plain_at(&o, "status").is_some_and(known) {
        Hash::set(&mut o, "status", jsonc::s("rejected"));
    }
    if let Some(Val::Map(kv)) = from.get("skill_sha256") {
        let ok = |(k, v): &&(PStr, Val)| rel(&k.b) && util::plain(v).is_some_and(|v| hex64(&v.b));
        let sums = Val::Map(kv.iter().filter(ok).cloned().collect());
        Hash::set(&mut o, "skill_sha256", sums);
    }
    o
}

/// valid_moment_id: `<sid8>-<8 hex>`.
pub fn valid_moment_id(b: &[u8]) -> bool {
    let b = line(b);
    let word = |b: &[u8]| of(b, 8..9, b"", u8::is_ascii_alphanumeric);
    b.len() == 17 && word(&b[..8]) && b[8] == b'-' && nonce(&b[9..])
}

/// record_path: `<trial>/moments/<YYYY-MM>/<id><suffix>.json`.
pub fn record_path(ctx: &Ctx, id: &PStr, suffix: &PStr) -> PStr {
    let now = timefmt::iso(timefmt::now(), false);
    let month = now.get(..7).unwrap_or(&now);
    cat!(dir(ctx), "/moments/", month, "/", id, suffix, ".json")
}

// ------------------------------------------------------------------ the replies

/// scan_redact: the text with every secret replaced, and the rules that hit. None: no rules, or a scan
/// that failed; nothing of the text may be saved then.
pub fn scan_redact(rc: &mut RunCtx, text: &PStr) -> Option<(PStr, Vec<Val>)> {
    if rc.shipped().ok()?.is_empty() {
        return None;
    }
    let (red, hits) = rc.redact(text, None).ok()?;
    let mut seen = BTreeSet::new();
    let ids = hits.into_iter().filter(|h| seen.insert(h.rule.clone()));
    Some((red, ids.map(|h| h.id).collect()))
}

fn part(t: &PStr, at: Range<usize>) -> PStr {
    PStr {
        b: t.b[at].to_vec(),
        utf8: t.utf8,
    }
}

/// The lines that start at `^`: each with where it starts.
fn lines(b: &[u8]) -> impl Iterator<Item = (usize, &[u8])> {
    let mut at = 0;
    b.split(|c| *c == b'\n').map(move |l| {
        let from = at;
        at += l.len() + 1;
        (from, l)
    })
}

/// A line without the blanks at its end.
fn no_blanks(l: &[u8]) -> &[u8] {
    let n = l.iter().rev().take_while(|c| matches!(c, b' ' | b'\t'));
    &l[..l.len() - n.count()]
}

/// `$OLD_START`: the first line that opens a handoff, the slug it names and where the line ends.
fn start_line(b: &[u8]) -> Option<(Vec<u8>, usize)> {
    lines(b).find_map(|(at, l)| {
        let rest = no_blanks(l).strip_prefix(b"=== OLD-HANDOFF START")?;
        let slug = rest.strip_suffix(b" ===")?;
        let slug = match slug {
            b"" => slug,
            s => s.strip_prefix(b" ")?,
        };
        Some((slug.to_vec(), at + l.len()))
    })
}

/// The record's `framed`: whether a reply is framed and the frame names a slug. (Perl passes the match's
/// captures on, so a frame with no name, and one named `0`, count as none.)
pub fn framed(reply: &PStr) -> bool {
    start_line(&reply.b).is_some_and(|(slug, _)| !slug.is_empty() && slug != b"0")
}

/// What an old fork's reply is.
pub enum Old {
    File {
        slug: Vec<u8>,
        body: PStr,
    },
    /// An existing old shadow of this bucket.
    Reuse(PStr),
    BadReuse,
}

/// The path of a reply that starts with `REUSE <path>`.
fn reused(reply: &PStr) -> Option<Vec<u8>> {
    // the blanks at the start alone: with a letter after the text, none is at its end
    let t = util::trim(&cat!(reply, "x"));
    let t = part(&t, 0..t.b.len() - 1);
    let rest = t.b.strip_prefix(b"REUSE")?;
    let n = rest
        .iter()
        .take_while(|c| matches!(c, b' ' | b'\t'))
        .count();
    let from = t.b.len() - rest.len() + n;
    let end = rest[n..].iter().position(|c| *c == b'\n');
    let l = part(&t, from..end.map_or(t.b.len(), |e| from + e));
    let marked = cat!(l, "x");
    let starts = !l.b.is_empty() && util::trim(&marked).b == marked.b;
    (n > 0 && starts).then(|| no_blanks(&l.b).to_vec())
}

/// old_reply.
pub fn old_reply(ctx: &Ctx, reply: &PStr, repo: &PStr, ticket: &PStr) -> Old {
    if let Some(p) = reused(reply) {
        let p = fs::expand_tilde(&p);
        let base = real(&cat!(dir(ctx), "/old/", repo, "/", ticket).b);
        let own = Some(&p).filter(|p| p.starts_with(b"/") && fs::path(p).is_file());
        return match (base, own.and_then(|p| real(p))) {
            (Some(base), Some(r))
                if inside(&r, &base) && r != base && line(&r).ends_with(OLD_EXT.as_bytes()) =>
            {
                Old::Reuse(util::text(&r))
            }
            _ => Old::BadReuse,
        };
    }
    let mut slug = b"handoff".to_vec();
    let mut body = reply.clone();
    if let Some((name, end)) = start_line(&reply.b) {
        let rest = &reply.b[end..];
        let nl = usize::from(rest.starts_with(b"\n"));
        let from = end + nl;
        let own = &reply.b[from..];
        let close = lines(own).find(|(_, l)| no_blanks(l) == b"=== OLD-HANDOFF END ===");
        let to = close.map_or(reply.b.len(), |(at, _)| from + at);
        body = part(reply, from..to);
        if slug_ok(&name) {
            slug = name;
        }
    }
    Old::File { slug, body }
}

fn slug_ok(b: &[u8]) -> bool {
    of(b, 1..61, b"-", low_or_digit)
}

/// clean_slug: the slug when the secret scan finds nothing in it, else `handoff`: no file name carries a
/// token.
pub fn clean_slug(rc: &mut RunCtx, slug: &[u8]) -> PStr {
    let slug = PStr::bytes(slug);
    match scan_redact(rc, &slug) {
        Some((_, ids)) if ids.is_empty() && slug_ok(&slug.b) => slug,
        _ => PStr::ascii("handoff"),
    }
}

/// native_body: the summary's own text by the engine's rule: without the first analysis, what
/// `<summary>` holds; the whole reply when it has none.
pub fn native_body(t: &PStr) -> PStr {
    let find =
        |b: &[u8], from: usize, w: &str| io::find(&b[from..], w.as_bytes()).map(|i| from + i);
    let mut b = t.b.clone();
    if let Some(from) = find(&b, 0, "<analysis>")
        && let Some(end) = find(&b, from, "</analysis>")
    {
        b.drain(from..end + "</analysis>".len());
    }
    if let Some(from) = find(&b, 0, "<summary>") {
        let from = from + "<summary>".len();
        let to = find(&b, from, "</summary>").unwrap_or(b.len());
        b = b[from..to].to_vec();
    }
    PStr { b, utf8: t.utf8 }
}

/// write_shadow: the text in a file nobody has yet, its owner's alone; a taken name gets `-2`, `-3`, …
pub fn write_shadow(to: &PStr, stem: &PStr, ext: &str, text: &PStr) -> Result<PStr, Stop> {
    fs::mkdir_p(&to.b)?;
    for i in 1..=20 {
        let n = if i > 1 {
            format!("-{i}")
        } else {
            String::new()
        };
        let p = cat!(to, "/", stem, n, ext);
        if lock::write_excl(&p.b, &text.b, 0o600)? {
            return Ok(p);
        }
    }
    Err(Stop::die("trial: no free shadow name"))
}

/// jsonc::encode_pretty: two blanks a level, an empty list or object on one line.
pub fn pretty(v: &Val, indent: &str) -> PStr {
    let deep = format!("{indent}  ");
    let (open, close, parts) = match v {
        Val::Map(kv) if !kv.is_empty() => {
            let mut kv: Vec<&(PStr, Val)> = kv.iter().collect();
            kv.sort_by(|a, b| a.0.key_form().cmp(&b.0.key_form()));
            let one = |(k, v): &(PStr, Val)| {
                let k = jsonc::encode(&Val::Str(k.clone()));
                cat!(deep, k, ": ", pretty(v, &deep))
            };
            ("{\n", "}", kv.into_iter().map(one).collect::<Vec<_>>())
        }
        Val::Arr(l) if !l.is_empty() => {
            let one = |v: &Val| cat!(deep, pretty(v, &deep));
            ("[\n", "]", l.iter().map(one).collect())
        }
        v => return jsonc::encode(v),
    };
    cat!(open, util::join_with(",\n", &parts), "\n", indent, close)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_is_framed_by_its_lines() {
        let s = |t: &str| start_line(t.as_bytes()).map(|(s, _)| String::from_utf8(s).unwrap());
        assert_eq!(
            s("=== OLD-HANDOFF START a-b ===\nx").as_deref(),
            Some("a-b")
        );
        assert_eq!(s("x\n=== OLD-HANDOFF START === \t\n").as_deref(), Some(""));
        assert_eq!(s("=== OLD-HANDOFF START  ===").as_deref(), Some(""));
        assert_eq!(
            s("=== OLD-HANDOFF START a === ===").as_deref(),
            Some("a ===")
        );
        assert_eq!(s(" === OLD-HANDOFF START a ==="), None);
        assert_eq!(s("=== OLD-HANDOFF STARTa ==="), None);
        assert_eq!(s("=== OLD-HANDOFF START a ===\r\n"), None);
    }

    #[test]
    fn a_reuse_line_gives_its_path() {
        let r = |t: &str| reused(&PStr::chars(t)).map(|p| String::from_utf8(p).unwrap());
        assert_eq!(r("\n  REUSE \t /a b \t\nmore").as_deref(), Some("/a b"));
        assert_eq!(r("REUSE /a\r\n").as_deref(), Some("/a\r"));
        assert_eq!(r("REUSE \u{a0}/a"), None);
        assert_eq!(r("REUSE\n/a"), None);
        assert_eq!(r("REUSED /a"), None);
        assert_eq!(r("REUSE "), None);
    }

    #[test]
    fn a_native_body_is_the_engines() {
        let b = |t: &str| String::from_utf8(native_body(&PStr::ascii(t)).b).unwrap();
        assert_eq!(b("a<analysis>x</analysis><summary>s</summary>z"), "s");
        assert_eq!(b("<summary>s</summary><summary>t</summary>"), "s");
        assert_eq!(b("<summary>s"), "s");
        assert_eq!(b("a<analysis>x"), "a<analysis>x");
    }

    #[test]
    fn forms_are_the_records() {
        assert!(time(b"2026-10-21T14:05:12Z") && time(b"2026-10-21T14:05:12.3-03:30"));
        assert!(!time(b"2026-10-21T14:05:12") && !time(b"2026-10-21T14:05:12.Z"));
        assert!(!time(b"2026-10-21T14:05:12.1234Z"));
        assert!(model(b"claude-x-5[1m]") && !model(b"claude[]") && !model(b"arn:aws/x"));
        assert!(!model(b"") && !model(b"[1m]") && !model(b"1a"));
        assert!(window(b"five_hour:92") && window(b"arm:unknown") && !window(b"a:12345"));
        assert!(!window(b":1") && !window(b"a"));
        assert!(number(b"-12", false) && !number(b"1.5", false) && number(b"1.5", true));
        assert!(!number(b"1.", true) && !number(b"", true) && !number(b"1234567890123456", true));
    }
}
