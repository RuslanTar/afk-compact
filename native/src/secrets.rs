//! secrets: the spec's secret rules, scan and redact, match once (step 8);
//! secrets.pm and spec.pm's `secret_rules`, `deny_names` and `deny_except`.
//!
//! Check: tests/vectors/secret_corpus.jsonl and bd2_pins.jsonl (`__test secret_corpus`,
//! `__test bd2_pins`), and the 18 rules' span goldens through rx.rs.
//!
//! The rules come in as a value (the spec's `secret_rules`, `deny_names` and `deny_except`
//! read with jsonc), so this module needs no spec or settings module: the caller loads the
//! spec. The signatures below are the skeleton's cross-module API (the R1 slices call them);
//! a change of a signature is a change for every slice that calls it.
//!
//! As in Perl:
//! - a rule is a hash with `re` and `id` defined; one whose `re` does not compile is left out
//!   (spec.pm's `eval { qr/$src/ } or next`); `class` is upper-cased, `WARN` when missing;
//! - `lead` / `trail` (PRIV-08): a rule written `(^|[^...])body` or `body($|[^...])` reports
//!   only the value: the hit starts at the end of group 1 and ends at the start of the last
//!   group, and the search goes on from there, so two values one comma apart both hit;
//! - `min_entropy`: a hit whose Shannon entropy (bits per character: per byte of a byte
//!   string, per character of a character string) is below it is dropped;
//! - `skip_paths` (0.1.12; cloud-key-bare and high-entropy): a path-shaped hit is dropped
//!   ([`path_shaped`], secrets.pm `_path_shaped`): its value splits on `/` into 3 or more
//!   non-empty parts that the rule does not hit alone, and it is anchored as a path or is
//!   file-shaped; counts (the lookback, the extension's 10) are characters, as Perl's are;
//! - offsets are bytes of the text's buffer (rx.rs); the text is matched as Perl holds it, a
//!   byte string under ASCII rules, a character string under Unicode rules.
//!
//! - the shipped `pem` rule ([`PEM_SRC`], byte for byte) is matched by hand, with Perl's limit
//!   of 65,535 header lines: on a long unterminated block the engines would run out of
//!   fancy-regex's fixed stack (about 1 MB of text).
//!
//! An `id` of any form is kept as it came and names the rule ([`name_of`]). Not as in Perl: a
//! HARD rule with no `id` holds too, as `no-id` (Perl leaves it out, as it does a WARN one); a
//! list or an object is named without its address; a rule whose `re` is one is left out (Perl
//! stringifies the reference, `ARRAY(0x...)`, and compiles that); and a pattern that is Perl's
//! ([`Rx::of_spec`]: neither a shipped one nor on the list of a user's patterns) is an error of
//! [`rules_from_spec`], never a rule less: the text would pass unchecked. A command that scans
//! hands the call to Perl before it gets there ([`left_to_perl`]). A match error panics in
//! [`scan`], [`redact`] and [`denied_base`], which the exit routine turns into exit 70 (exit 0
//! with nothing done in hook mode). A spec rule or deny regex that compiled can give only
//! [`crate::rx::RxErr::Limit`]: the limit of rx.rs on what one search may do (a text that a pattern reads
//! again and again; Perl has none), or fancy-regex's
//! stack, met by a repeated group that holds a lookaround or a backreference over a long text
//! (rx.rs "Known gaps"); no shipped rule but `pem` (matched by hand) has one. Perl's limit of
//! 65,535 passes of such a group is not kept for the other rules (rx.rs "Known gaps").
//!
//! `denied_name`'s path forms (the path and its real target, secrets.pm `_forms`) need
//! util::real_path (the plat step) and are the caller's: [`denied_base`] takes one basename.

use crate::corelib::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::rx::{Flags, Hay, Rx, RxErr};
use crate::testkit::{Builtin, Ctx, Tv};
use std::sync::{Arc, Mutex, OnceLock};

/// The compiled rule set of a spec.
pub struct Rules {
    rules: Vec<Rule>,
    deny: Vec<Rx>,
    deny_except: Vec<Rx>,
}

impl Rules {
    /// No rule to scan with: a clean scan then says nothing.
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }
}

struct Rule {
    /// As the spec has it.
    id: Val,
    class: String,
    rx: Rx,
    min_entropy: Option<f64>,
    /// spec.pm's `skip_paths => ($r->{skip_paths} ? 1 : 0)`: path-shaped hits are dropped.
    skip_paths: bool,
    lead: bool,
    trail: bool,
    /// The shipped `pem` rule: matched by [`pem_at`], not the engines.
    pem: bool,
}

impl Rule {
    fn hit(&self, count: usize) -> Hit {
        Hit {
            rule: lossy(&name_of(&self.id)),
            id: self.id.clone(),
            class: self.class.clone(),
            count,
        }
    }
}

/// The shipped spec's `pem` rule (plugin/assets/handoff-spec.json), byte for byte. Its header
/// branch repeats a group with a lookahead, which fancy-regex runs in its own VM: one stack
/// entry per line, and a fixed stack of 1,000,000 entries, so an unterminated block of about
/// 1 MB overflowed it. [`pem_at`] matches it as Perl does instead. Another `re` for `pem` (a
/// spec change) goes back to the engines.
const PEM_SRC: &str = r#"-----BEGIN ([A-Z0-9 ]+)-----(?:(?:(?!-----BEGIN )[\s\S])*?-----END \1-----|(?:(?:\r?\n|(?:\\r)?\\n)[ \t]*(?:[A-Za-z0-9+/=]+|(?:Proc-Type|DEK-Info|Version|Comment|Hash|Charset): [^\r\n\\"]*)?(?=[\r\n\\"']|$))*)"#;

/// Perl's limit on the passes of a repeated group that holds a quantifier (its CURLYX loop:
/// REG_INFTY): after 65,535 the loop stops and the match goes on from there.
const PERL_LOOP_MAX: usize = 65_535;

/// The leftmost match of [`PEM_SRC`] at byte `pos` or later, as Perl's engine gives it (whole
/// match and group 1). Every piece of the rule is ASCII, so bytes and characters read alike:
/// `[\s\S]` and `[^\r\n\\"]` step over a character of a character string as over its bytes.
fn pem_at(b: &[u8], pos: usize) -> Option<crate::rx::Groups> {
    const BEGIN: &[u8] = b"-----BEGIN ";
    let mut s = pos;
    loop {
        s += b.get(s..)?.windows(BEGIN.len()).position(|w| w == BEGIN)?;
        if let Some(g) = pem_from(b, s) {
            return Some(g);
        }
        s += 1;
    }
}

/// The match at `s` (where `-----BEGIN ` starts), if any.
fn pem_from(b: &[u8], s: usize) -> Option<crate::rx::Groups> {
    // ([A-Z0-9 ]+)----- : the run cannot hold a '-', so only its longest form can be followed
    // by the dashes
    let g1 = s + 11;
    let mut h = g1;
    while h < b.len() && matches!(b[h], b'A'..=b'Z' | b'0'..=b'9' | b' ') {
        h += 1;
    }
    if h == g1 || !b[h..].starts_with(b"-----") {
        return None;
    }
    let groups = |e: usize| vec![Some((s, e)), Some((g1, h))];
    let body = h + 5;
    // first branch, (?:(?!-----BEGIN )[\s\S])*?-----END \1----- : the first `-----END <g1>-----`
    // with no `-----BEGIN ` before it (both start with a '-'; Perl puts no limit on this loop)
    let mut end = b"-----END ".to_vec();
    end.extend_from_slice(&b[g1..h]);
    end.extend_from_slice(b"-----");
    let mut p = body;
    while let Some(d) = b[p..].iter().position(|&x| x == b'-') {
        p += d;
        if b[p..].starts_with(&end) {
            return Some(groups(p + end.len()));
        }
        if b[p..].starts_with(b"-----BEGIN ") {
            break;
        }
        p += 1;
    }
    // second branch: as many header lines as follow, at most PERL_LOOP_MAX
    let mut q = body;
    for _ in 0..PERL_LOOP_MAX {
        match pem_line(b, q) {
            Some(e) => q = e,
            None => break,
        }
    }
    Some(groups(q))
}

/// One pass of the header branch at `q`: (?:\r?\n|(?:\\r)?\\n)[ \t]*(?:B64|HDR)?(?=[\r\n\\"']|$).
/// Each piece has one way to match that the lookahead can accept, so Perl's backtracking
/// order comes down to this: a line break, blanks, then the base64 run if the lookahead holds
/// after it, else a header field (its value runs to a stop character, where the lookahead
/// holds), else nothing if the lookahead holds there.
fn pem_line(b: &[u8], q: usize) -> Option<usize> {
    let rest = b.get(q..)?;
    let mut p = q + if rest.starts_with(b"\r\n") {
        2
    } else if rest.starts_with(b"\n") {
        1
    } else if rest.starts_with(b"\\r\\n") {
        4
    } else if rest.starts_with(b"\\n") {
        2
    } else {
        return None;
    };
    while matches!(b.get(p), Some(b' ' | b'\t')) {
        p += 1;
    }
    // `$` without /m: the end, or a final newline (a '\n' the set takes anyway)
    let look = |k: usize| k >= b.len() || matches!(b[k], b'\r' | b'\n' | b'\\' | b'"' | b'\'');
    let mut r = p;
    while r < b.len() && (b[r].is_ascii_alphanumeric() || matches!(b[r], b'+' | b'/' | b'=')) {
        r += 1;
    }
    if r > p && look(r) {
        return Some(r);
    }
    for name in [
        &b"Proc-Type"[..],
        b"DEK-Info",
        b"Version",
        b"Comment",
        b"Hash",
        b"Charset",
    ] {
        if b[p..].starts_with(name) && b[p + name.len()..].starts_with(b": ") {
            let mut r = p + name.len() + 2;
            while r < b.len() && !matches!(b[r], b'\r' | b'\n' | b'\\' | b'"') {
                r += 1;
            }
            return Some(r);
        }
    }
    look(p).then_some(p)
}

/// One scan hit: `{rule, class, count}` (no values).
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// The rule's name as text.
    pub rule: String,
    /// The rule's id as the spec has it, whatever its form.
    pub id: Val,
    pub class: String,
    pub count: usize,
}

/// A scalar of the spec as Perl's string (a JSON true or false: `true`, `false`); None for undef,
/// a list or an object.
fn scalar(v: &Val) -> Option<PStr> {
    match v {
        Val::Str(p) | Val::NumStr(p) => Some(p.clone()),
        Val::Num(Num::Iv(i)) => Some(PStr::ascii(&i.to_string())),
        Val::Num(Num::Uv(u)) => Some(PStr::ascii(&u.to_string())),
        Val::Num(Num::Nv(f)) => Some(PStr::ascii(&perl_nv(*f))),
        Val::Bool(b) => Some(PStr::ascii(if *b { "true" } else { "false" })),
        Val::Null | Val::Arr(_) | Val::Obj(_) | Val::Map(_) => None,
    }
}

/// A rule's id as text; a list or an object without the address Perl prints.
pub fn name_of(id: &Val) -> PStr {
    match id {
        Val::Arr(_) => PStr::ascii("ARRAY(0x0)"),
        Val::Obj(_) | Val::Map(_) => PStr::ascii("HASH(0x0)"),
        id => util::scalar(id).unwrap_or_else(|| PStr::ascii("")),
    }
}

/// A float as a string: Rust's shortest form. Perl writes `%.15g`; the two differ past 15
/// digits and in exponent form, which no spec rule's `re` or `class` is.
fn perl_nv(f: f64) -> String {
    format!("{f}")
}

/// `eval { qr/$src/ }` by `make`: None when Perl refuses the pattern; an error when it may take one
/// this helper does not match.
fn compile(src: &PStr, make: Make) -> Result<Option<Rx>, String> {
    match make(src) {
        Ok(rx) => Ok(Some(rx)),
        Err(RxErr::Compile(_)) => Ok(None),
        Err(e) => Err(format!("spec: a pattern is not supported: {}", e.message())),
    }
}

/// How a rule's pattern is compiled: [`Rx::of_spec`] (the unit tests of what a match becomes use
/// patterns of their own).
type Make = fn(&PStr) -> Result<Rx, RxErr>;

/// Perl's numeric value of a scalar (a leading number after ASCII blanks, else 0). 0 for a list or
/// an object, where Perl takes its address.
pub(crate) fn numeric(v: &Val) -> Option<f64> {
    match v {
        Val::Null => None,
        Val::Num(Num::Iv(i)) => Some(*i as f64),
        Val::Num(Num::Uv(u)) => Some(*u as f64),
        Val::Num(Num::Nv(f)) => Some(*f),
        Val::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Val::Str(p) | Val::NumStr(p) => Some(crate::lock::perl_numify(&p.b)),
        Val::Arr(_) | Val::Obj(_) | Val::Map(_) => Some(0.0),
    }
}

fn lossy(p: &PStr) -> String {
    String::from_utf8_lossy(&p.b).into_owned()
}

/// `uc`: ASCII letters in a byte string, every letter in a character string.
fn uc(p: &PStr) -> String {
    if p.utf8 {
        lossy(p).to_uppercase()
    } else {
        lossy(&PStr::bytes(&p.b.to_ascii_uppercase()))
    }
}

/// spec.pm's trail test: `body($|[^...])` at the end of the source.
fn trail_rx() -> &'static Rx {
    static RX: OnceLock<Rx> = OnceLock::new();
    RX.get_or_init(|| {
        Rx::new(
            &PStr::ascii(r"\(\$\|\[\^(?:\\.|[^\]\\])*\]\)\z"),
            Flags::default(),
        )
        .expect("the trail pattern compiles")
    })
}

/// The items of the spec's `secret_rules`: a list, or an object with the list `rules`.
fn rule_list(raw: &Val) -> Result<&[Val], String> {
    match raw {
        Val::Map(_) | Val::Obj(_) => match raw.get("rules") {
            None | Some(Val::Null) => Ok(&[]),
            Some(Val::Arr(a)) => Ok(a),
            Some(_) => Err("spec: secret_rules.rules is not a list".into()),
        },
        Val::Arr(a) => Ok(a),
        _ => Ok(&[]),
    }
}

/// Whether a rule of the spec's `secret_rules` has a list or an object for an id. As text that is
/// an address in Perl, whose length no other program knows: what counts a mark's bytes is Perl's.
pub fn has_nameless_rule(raw: &Val) -> bool {
    let nameless = |r: &Val| matches!(r.get("id"), Some(Val::Arr(_) | Val::Obj(_) | Val::Map(_)));
    rule_list(raw).is_ok_and(|l| l.iter().any(nameless))
}

/// Whether [`rules_from_spec`] would end at a pattern that is Perl's ([`Rx::left_to_perl`]): the
/// whole call belongs to Perl (corelib::rc), found before it reads or writes anything.
pub fn left_to_perl(spec: &Val) -> bool {
    fn items(v: Option<&Val>) -> &[Val] {
        match v {
            Some(Val::Arr(a)) => a,
            _ => &[],
        }
    }
    let raw = spec.get("secret_rules");
    let inside = |key: &str| match raw {
        Some(r @ (Val::Map(_) | Val::Obj(_))) => items(r.get(key)),
        _ => &[],
    };
    let rules = items(raw).iter().chain(inside("rules"));
    let deny = inside("deny_names")
        .iter()
        .chain(items(spec.get("deny_names")));
    rules
        .filter_map(|r| r.get("re").and_then(scalar))
        .chain(deny.filter_map(deny_re))
        .any(|re| Rx::left_to_perl(&re))
}

/// The pattern of an item of deny_names that is no glob (`!ref $s`: a JSON true or false is a
/// reference).
fn deny_re(d: &Val) -> Option<PStr> {
    if d.get("glob").is_some_and(|g| !matches!(g, Val::Null)) {
        return None;
    }
    let s = match d {
        Val::Map(_) | Val::Obj(_) => d.get("re").unwrap_or(&Val::Null),
        _ => d,
    };
    match s {
        Val::Bool(_) => None,
        _ => scalar(s),
    }
}

/// spec::secret_rules and deny_names / deny_except of a decoded spec document.
pub fn rules_from_spec(spec: &Val) -> Result<Rules, String> {
    rules_by(spec, Rx::of_spec)
}

/// spec::deny_names and deny_except alone, which hold in a spec whose secret rules cannot be read:
/// for [`denied_base`], never for a scan.
pub fn names_from_spec(spec: &Val) -> Result<Rules, String> {
    let raw = spec.get("secret_rules").unwrap_or(&Val::Null);
    let (deny, deny_except) = deny_names(spec, raw, Rx::of_spec)?;
    Ok(Rules {
        rules: Vec::new(),
        deny,
        deny_except,
    })
}

fn rules_by(spec: &Val, make: Make) -> Result<Rules, String> {
    if !matches!(spec, Val::Map(_) | Val::Obj(_)) {
        return Err("spec: not an object".into());
    }
    let raw = spec
        .get("secret_rules")
        .ok_or("spec: key secret_rules missing")?;
    let mut rules = Vec::new();
    for r in rule_list(raw)? {
        if !matches!(r, Val::Map(_) | Val::Obj(_)) {
            continue;
        }
        let Some(src) = r.get("re").and_then(scalar) else {
            continue;
        };
        let class = match r.get("class").and_then(scalar) {
            Some(c) => uc(&c),
            None => "WARN".into(),
        };
        let id = match r.get("id") {
            None | Some(Val::Null) if class == "HARD" => jsonc::s("no-id"),
            None | Some(Val::Null) => continue,
            Some(id) => id.clone(),
        };
        let Some(rx) = compile(&src, make)? else {
            continue;
        };
        let trail = trail_rx().is_match(&Hay::new(&src)).unwrap_or(false);
        rules.push(Rule {
            id,
            class,
            rx,
            min_entropy: r.get("min_entropy").and_then(numeric),
            skip_paths: perl_true(r.get("skip_paths")),
            lead: src.b.starts_with(b"(^|[^"),
            trail,
            pem: src.b == PEM_SRC.as_bytes(),
        });
    }
    let (deny, deny_except) = deny_names(spec, raw, make)?;
    Ok(Rules {
        rules,
        deny,
        deny_except,
    })
}

/// spec.pm `deny_names`: regexes beside (`deny_names`) or inside (`secret_rules.deny_names`)
/// the rules, or `{globs, except_globs}` (`*` and `?` within one name).
fn deny_names(spec: &Val, sr: &Val, make: Make) -> Result<(Vec<Rx>, Vec<Rx>), String> {
    enum Src<'a> {
        Item(&'a Val),
        Glob(&'a Val),
    }
    let mut src = Vec::new();
    let mut exc = Vec::new();
    if matches!(sr, Val::Map(_) | Val::Obj(_))
        && let Some(Val::Arr(a)) = sr.get("deny_names")
    {
        src.extend(a.iter().map(Src::Item));
    }
    fn list(v: Option<&Val>) -> Vec<Src<'_>> {
        match v {
            Some(Val::Arr(a)) => a.iter().map(Src::Glob).collect(),
            _ => Vec::new(),
        }
    }
    match spec.get("deny_names") {
        Some(Val::Arr(a)) => src.extend(a.iter().map(Src::Item)),
        Some(dn @ (Val::Map(_) | Val::Obj(_))) => {
            src.extend(list(dn.get("globs")));
            exc.extend(list(dn.get("except_globs")));
        }
        _ => {}
    }
    let name_re = |s: Src| -> Result<Option<Rx>, String> {
        let glob = |g: &Val| scalar(g).map(|g| glob_rx(&g)).transpose();
        match s {
            Src::Glob(g) => glob(g),
            Src::Item(d) => {
                if let Some(g) = d.get("glob").filter(|g| !matches!(g, Val::Null)) {
                    return glob(g);
                }
                deny_re(d).map_or(Ok(None), |s| compile(&s, make))
            }
        }
    };
    let all = |list: Vec<Src>| -> Result<Vec<Rx>, String> {
        let list: Result<Vec<Option<Rx>>, String> = list.into_iter().map(name_re).collect();
        Ok(list?.into_iter().flatten().collect())
    };
    Ok((all(src)?, all(exc)?))
}

/// spec.pm `_glob_re`: `*` is `[^/]*`, `?` is `[^/]`, the rest quoted, anchored at both ends.
fn glob_rx(g: &PStr) -> Result<Rx, String> {
    let mut re = b"\\A".to_vec();
    for &x in &g.b {
        match x {
            b'*' => re.extend_from_slice(b"[^/]*"),
            b'?' => re.extend_from_slice(b"[^/]"),
            // quotemeta: a backslash before every byte but [A-Za-z0-9_] (in a character
            // string only before ASCII ones; rx.rs reads `\` + any character as that character)
            x if x.is_ascii_alphanumeric() || x == b'_' => re.push(x),
            x if g.utf8 && x >= 0x80 => re.push(x),
            x => {
                re.push(b'\\');
                re.push(x);
            }
        }
    }
    re.extend_from_slice(b"\\z");
    Rx::new(
        &PStr {
            b: re,
            utf8: g.utf8,
        },
        Flags::default(),
    )
    // Perl takes every glob: one that does not compile here is no glob less
    .map_err(|e| format!("spec: a glob is not supported: {}", e.message()))
}

/// secrets.pm `_denied_base`: the basename matches a deny name and no except glob.
pub fn denied_base(rules: &Rules, basename: &PStr) -> bool {
    let hay = Hay::new(basename);
    let hit = |rx: &Rx| {
        rx.is_match(&hay)
            .unwrap_or_else(|e| panic!("{}", e.message()))
    };
    if rules.deny_except.iter().any(hit) {
        return false;
    }
    rules.deny.iter().any(hit)
}

/// secrets.pm `has_hard`.
pub fn has_hard(hits: &[Hit]) -> bool {
    hits.iter().any(|h| h.class == "HARD")
}

/// secrets.pm `_entropy` over the bytes of a byte string, the characters of a character one.
fn entropy(s: &PStr, from: usize, to: usize) -> f64 {
    let part = &s.b[from..to];
    let mut keys: Vec<&[u8]> = Vec::new();
    let mut o = 0;
    while o < part.len() {
        let n = if s.utf8 { char_len(part, o) } else { 1 };
        keys.push(&part[o..(o + n).min(part.len())]);
        o += n;
    }
    let n = keys.len();
    if n == 0 {
        return 0.0;
    }
    let mut counts: Vec<(&[u8], usize)> = Vec::new();
    for k in keys {
        match counts.iter_mut().find(|(c, _)| *c == k) {
            Some(c) => c.1 += 1,
            None => counts.push((k, 1)),
        }
    }
    let mut h = 0.0f64;
    for (_, v) in counts {
        let p = v as f64 / n as f64;
        h -= p * p.ln() / 2f64.ln();
    }
    h
}

/// The length of the (lax UTF-8) character at `o`.
fn char_len(b: &[u8], o: usize) -> usize {
    let n = match b[o] {
        0x00..=0x7F => 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF7 => 4,
        0xF8..=0xFB => 5,
        0xFC..=0xFD => 6,
        0xFE => 7,
        0xFF => 13,
        _ => 1,
    };
    n.min(b.len() - o)
}

/// Perl's truth of a spec value: undef, "" and "0" are false; a list or an object is true.
fn perl_true(v: Option<&Val>) -> bool {
    match v {
        None | Some(Val::Null) => false,
        Some(Val::Bool(b)) => *b,
        Some(Val::Arr(_) | Val::Obj(_) | Val::Map(_)) => true,
        Some(x) => scalar(x).is_some_and(|p| !(p.b.is_empty() || p.b == b"0")),
    }
}

/// secrets.pm `$PATH_LOOKBACK`: how far back (characters) a path's start is looked for.
const PATH_LOOKBACK: usize = 1024;
/// secrets.pm `$WORD_MAX_H`: a word-like part's entropy bound (bits per character).
const WORD_MAX_H: f64 = 4.1;

/// The byte offset `n` characters before `at` (fewer at the start of the text).
fn back_chars(text: &PStr, at: usize, n: usize) -> usize {
    if !text.utf8 {
        return at.saturating_sub(n);
    }
    let mut i = at;
    for _ in 0..n {
        if i == 0 {
            break;
        }
        i -= 1;
        while i > 0 && text.b[i] & 0xC0 == 0x80 {
            i -= 1;
        }
    }
    i
}

/// The byte offset `n` characters after `at` (the text's end at most).
fn fwd_chars(text: &PStr, at: usize, n: usize) -> usize {
    let mut i = at;
    for _ in 0..n {
        if i >= text.b.len() {
            break;
        }
        i += if text.utf8 { char_len(&text.b, i) } else { 1 };
    }
    i.min(text.b.len())
}

/// A piece of `text` (bytes `from..to`) as a string of its own, of the same kind.
fn piece(text: &PStr, from: usize, to: usize) -> PStr {
    PStr {
        b: text.b[from..to].to_vec(),
        utf8: text.utf8,
    }
}

/// secrets.pm `_path_anchored`'s token: the run back to the last blank, quote, bracket or
/// one of `= , ; : |`.
fn path_tok_rx() -> &'static Rx {
    static RX: OnceLock<Rx> = OnceLock::new();
    RX.get_or_init(|| {
        Rx::new(
            &PStr::ascii(r#"([^\s"'`<>()\[\]{},;:=|]*)\z"#),
            Flags::default(),
        )
        .expect("the path token pattern compiles")
    })
}

/// secrets.pm `_path_shaped`'s file-shaped test on the 10 characters after a hit.
fn file_ext_rx() -> &'static Rx {
    static RX: OnceLock<Rx> = OnceLock::new();
    RX.get_or_init(|| {
        Rx::new(
            &PStr::ascii(r"\A\.[A-Za-z0-9]{1,8}(?![A-Za-z0-9])"),
            Flags::default(),
        )
        .expect("the extension pattern compiles")
    })
}

/// secrets.pm `_path_anchored`: the hit at byte `s` starts with `/`, or the token before it
/// (within [`PATH_LOOKBACK`] characters) starts with `/`, `~/`, `./` or `../`.
fn path_anchored(text: &PStr, s: usize) -> bool {
    if text.b.get(s) == Some(&b'/') {
        return true;
    }
    let from = back_chars(text, s, PATH_LOOKBACK);
    let pre = piece(text, from, s);
    let tok = match path_tok_rx().captures_at(&Hay::new(&pre), 0) {
        Ok(Some(g)) => match g.get(1) {
            Some(Some((a, b))) => &pre.b[*a..*b],
            _ => &pre.b[pre.b.len()..],
        },
        Ok(None) => &pre.b[pre.b.len()..],
        Err(e) => panic!("path token: {}", e.message()),
    };
    if from > 0 && tok.len() == pre.b.len() {
        return false;
    }
    tok.starts_with(b"/")
        || tok.starts_with(b"~/")
        || tok.starts_with(b"./")
        || tok.starts_with(b"../")
}

/// secrets.pm `$WORD_RE`: letters with at most 3 trailing digits, or 1 to 4 digits alone.
fn word_like(g: &[u8]) -> bool {
    let l = g.iter().take_while(|c| c.is_ascii_alphabetic()).count();
    let rest = &g[l..];
    if l > 0 {
        rest.len() <= 3 && rest.iter().all(u8::is_ascii_digit)
    } else {
        (1..=4).contains(&g.len()) && g.iter().all(u8::is_ascii_digit)
    }
}

/// secrets.pm `_path_shaped`: the hit `s..e` of a `skip_paths` rule is a path, not a value.
fn path_shaped(r: &Rule, text: &PStr, s: usize, e: usize, by: By) -> Result<bool, Over> {
    let m = &text.b[s..e];
    if !m.contains(&b'/') {
        return Ok(false);
    }
    let segs: Vec<&[u8]> = m.split(|c| *c == b'/').filter(|g| !g.is_empty()).collect();
    if segs.len() < 3 {
        return Ok(false);
    }
    let parts: Vec<PStr> = segs
        .iter()
        .map(|g| PStr {
            b: g.to_vec(),
            utf8: text.utf8,
        })
        .collect();
    for p in &parts {
        if !matches_with(r, p, &Hay::new(p), false, by)?.is_empty() {
            return Ok(false);
        }
    }
    if path_anchored(text, s) {
        return Ok(true);
    }
    let after = piece(text, e, fwd_chars(text, e, 10));
    match file_ext_rx().is_match(&Hay::new(&after)) {
        Ok(true) => return Ok(true),
        Ok(false) => {}
        Err(x) => panic!("extension: {}", x.message()),
    }
    Ok(parts
        .iter()
        .all(|p| word_like(&p.b) && entropy(p, 0, p.b.len()) < WORD_MAX_H))
}

/// secrets.pm's $OVER_BUDGET: a scan stopped at its deadline. Its text is not clean.
pub const OVER_BUDGET: &str = "secrets: over the sweep budget";

/// The deadline has passed: the text was not read to its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Over;

impl From<Over> for String {
    fn from(_: Over) -> String {
        OVER_BUDGET.into()
    }
}

/// secrets.pm's $DEADLINE: an epoch ms (`timefmt::clock_ms`), or none. Looked at before each shipped
/// rule and at every 256th match of one.
pub type By = Option<i64>;

/// secrets.pm `_check_deadline`.
pub fn check_deadline(by: By) -> Result<(), Over> {
    match by {
        Some(by) if crate::timefmt::clock_ms() >= by => Err(Over),
        _ => Ok(()),
    }
}

/// secrets.pm `_matches`: the rule's hits in `text`, as byte spans.
fn matches(r: &Rule, text: &PStr, hay: &Hay, by: By) -> Result<Vec<(usize, usize)>, Over> {
    matches_with(r, text, hay, r.skip_paths, by)
}

/// `_matches` with the rule's `skip_paths` given (`_path_shaped` matches each part with it off).
fn matches_with(
    r: &Rule,
    text: &PStr,
    hay: &Hay,
    skip_paths: bool,
    by: By,
) -> Result<Vec<(usize, usize)>, Over> {
    let mut spans = Vec::new();
    let mut n = 0u32;
    let len = text.b.len();
    let last = r.rx.groups();
    let mut pos = 0;
    while pos <= len {
        let found = if r.pem {
            Ok(pem_at(&text.b, pos))
        } else {
            r.rx.captures_at(hay, pos)
        };
        let g = match found {
            Ok(Some(g)) => g,
            Ok(None) => break,
            Err(e) => panic!("secret rule {}: {}", lossy(&name_of(&r.id)), e.message()),
        };
        let Some((ms, me)) = g[0] else { break };
        n += 1;
        if n.is_multiple_of(256) {
            check_deadline(by)?;
        }
        if ms == me {
            if me >= len {
                break;
            }
            pos = me + if text.utf8 { char_len(&text.b, me) } else { 1 };
            continue;
        }
        let mut s = ms;
        let mut e = me;
        pos = me;
        if r.lead
            && let Some(Some((_, g1))) = g.get(1)
        {
            s = *g1;
        }
        if r.trail
            && last >= 1
            && let Some(Some((ls, _))) = g.get(last)
            && *ls > s
        {
            e = *ls;
            pos = *ls;
        }
        if e <= s {
            continue;
        }
        if let Some(min) = r.min_entropy
            && entropy(text, s, e) < min
        {
            continue;
        }
        if skip_paths && path_shaped(r, text, s, e, by)? {
            continue;
        }
        spans.push((s, e));
    }
    Ok(spans)
}

/// secrets.pm's $TIMEOUT_RULE: the hit of a user's rule that gave no answer.
pub const TIMEOUT_RULE: &str = "regex-timeout";

/// The user's own rules over one text (secrets.pm `_user_spans`; corelib::user_secrets runs
/// them): what each rule that answered found, in the setting's order, and the class of those that
/// did not (HARD when one of them is).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UserSpans {
    pub rules: Vec<UserHits>,
    pub stopped: Option<&'static str>,
}

/// One of the user's rules: its matches' count and spans, those that touch as one.
#[derive(Clone, Debug, PartialEq)]
pub struct UserHits {
    pub id: PStr,
    pub class: &'static str,
    pub count: usize,
    pub spans: Vec<(usize, usize)>,
}

fn stopped_hit(class: &str) -> Hit {
    Hit {
        rule: TIMEOUT_RULE.into(),
        id: jsonc::s(TIMEOUT_RULE),
        class: class.into(),
        count: 1,
    }
}

fn user_hit(u: &UserHits) -> Option<Hit> {
    (u.count > 0).then(|| Hit {
        rule: lossy(&u.id),
        id: Val::Str(u.id.clone()),
        class: u.class.into(),
        count: u.count,
    })
}

/// secrets::scan with the shipped rules alone.
pub fn scan(rules: &Rules, text: &PStr) -> Vec<Hit> {
    scan_with(rules, text, &UserSpans::default())
}

/// secrets::scan: the shipped rules' hits, the user's, then the stopped ones' (HARD: the text is
/// not clean).
pub fn scan_with(rules: &Rules, text: &PStr, user: &UserSpans) -> Vec<Hit> {
    let found = scan_by(rules, text, user, None).expect("no deadline");
    found.into_iter().map(|(h, _)| h).collect()
}

/// A hit's spans, as bytes of the text's buffer (the user's: those that touch as one).
pub type Spans = Vec<(usize, usize)>;

/// `scan_with` under a deadline: each hit with its spans (a stopped rule's has none).
pub fn scan_by(
    rules: &Rules,
    text: &PStr,
    user: &UserSpans,
    by: By,
) -> Result<Vec<(Hit, Spans)>, Over> {
    let mut out = Vec::new();
    if text.b.is_empty() {
        return Ok(out);
    }
    let hay = Hay::new(text);
    for r in &rules.rules {
        check_deadline(by)?;
        let s = matches(r, text, &hay, by)?;
        if !s.is_empty() {
            out.push((r.hit(s.len()), s));
        }
    }
    let own = user.rules.iter();
    out.extend(own.filter_map(|u| Some((user_hit(u)?, u.spans.clone()))));
    out.extend(user.stopped.map(|c| (stopped_hit(c), Vec::new())));
    Ok(out)
}

/// secrets.pm `_line_numbers` over `_newlines`: the 1-based numbers of the lines the spans start on,
/// ascending, each once.
pub fn line_numbers(text: &PStr, spans: &[(usize, usize)]) -> Vec<usize> {
    let ends: Vec<usize> = (0..text.b.len()).filter(|&i| text.b[i] == b'\n').collect();
    let line = |&(s, _): &(usize, usize)| ends.partition_point(|&e| e < s) + 1;
    let mut l: Vec<usize> = spans.iter().map(line).collect();
    l.sort_unstable();
    l.dedup();
    l
}

/// secrets::rule_ids: the hits' rules, with a comma between.
pub fn rule_ids(hits: &[Hit]) -> PStr {
    let ids: Vec<PStr> = hits.iter().map(|h| name_of(&h.id)).collect();
    util::join_with(",", &ids)
}

/// secrets::redact with the shipped rules alone.
pub fn redact(rules: &Rules, text: &PStr, classes: Option<&[&str]>) -> (PStr, Vec<Hit>) {
    redact_with(rules, text, classes, &UserSpans::default())
}

/// secrets::redact: the text with each hit replaced by `[redacted:<rule>]`, and the hits.
/// `classes`: None for every rule, else the classes kept (an empty list keeps every rule, as
/// Perl's `%only` is then empty). Overlapping or touching spans merge; a merged span is
/// labelled by the rule first in the spec's list, the user's after those. `user`: the user's rules
/// of the same classes; when one gave no answer the whole text is replaced.
pub fn redact_with(
    rules: &Rules,
    text: &PStr,
    classes: Option<&[&str]>,
    user: &UserSpans,
) -> (PStr, Vec<Hit>) {
    redact_by(rules, text, classes, user, None).expect("no deadline")
}

/// `redact_with` under a deadline.
pub fn redact_by(
    rules: &Rules,
    text: &PStr,
    classes: Option<&[&str]>,
    user: &UserSpans,
    by: By,
) -> Result<(PStr, Vec<Hit>), Over> {
    let only = classes.filter(|c| !c.is_empty());
    let hay = Hay::new(text);
    let mut hits = Vec::new();
    // (start, end, rank): 0 is the stopped rules' label, then the rules in order
    let mut labels = vec![PStr::ascii(TIMEOUT_RULE)];
    let mut spans: Vec<(usize, usize, usize)> = Vec::new();
    for r in &rules.rules {
        labels.push(name_of(&r.id));
        let rank = labels.len() - 1;
        if let Some(only) = only
            && !only.contains(&r.class.as_str())
        {
            continue;
        }
        check_deadline(by)?;
        let s = matches(r, text, &hay, by)?;
        if s.is_empty() {
            continue;
        }
        hits.push(r.hit(s.len()));
        spans.extend(s.into_iter().map(|(a, b)| (a, b, rank)));
    }
    for u in &user.rules {
        labels.push(u.id.clone());
        let rank = labels.len() - 1;
        hits.extend(user_hit(u));
        spans.extend(u.spans.iter().map(|&(a, b)| (a, b, rank)));
    }
    if let Some(class) = user.stopped {
        hits.push(stopped_hit(class));
        spans.push((0, text.b.len(), 0));
    }
    spans.sort_by(|x, y| x.0.cmp(&y.0).then(y.1.cmp(&x.1)));
    let mut merged: Vec<(usize, usize, usize)> = Vec::new();
    for sp in spans {
        if let Some(m) = merged.last_mut()
            && sp.0 <= m.1
        {
            if sp.1 > m.1 {
                m.1 = sp.1;
            }
            if sp.2 < m.2 {
                m.2 = sp.2;
            }
            continue;
        }
        merged.push(sp);
    }
    if merged.is_empty() {
        return Ok((text.clone(), hits));
    }
    // joined as Perl joins them: a label that is a character string turns bytes into characters
    let mut parts = Vec::with_capacity(merged.len() * 4 + 1);
    let mut at = 0;
    for (s, e, rank) in merged {
        parts.push(piece(text, at, s));
        parts.push(PStr::ascii("[redacted:"));
        parts.push(labels[rank].clone());
        parts.push(PStr::ascii("]"));
        at = e;
    }
    parts.push(piece(text, at, text.b.len()));
    let parts: Vec<&PStr> = parts.iter().collect();
    Ok((util::cat(&parts), hits))
}

// ---- __test secret_corpus, bd2_pins

/// This module's `__test` builtins (testcmd.rs).
pub fn test_builtins() -> &'static [Builtin] {
    &[
        Builtin {
            name: "secret_corpus",
            run: secret_corpus,
        },
        Builtin {
            name: "bd2_pins",
            run: bd2_pins,
        },
    ]
}

/// The harness's JSON as jsonc::decode would give it: ASCII strings as bytes, the others as
/// characters, objects as hashes. Until the jsonc step lands, the builtins read the spec so.
fn tv_val(v: &Tv) -> Val {
    match v {
        Tv::Null => Val::Null,
        Tv::Bool(b) => Val::Bool(*b),
        Tv::Num(n) => match n.parse::<i64>() {
            Ok(i) => Val::Num(Num::Iv(i)),
            Err(_) => Val::Num(Num::Nv(n.parse().unwrap_or(0.0))),
        },
        Tv::Str(s) => Val::Str(tv_str(s)),
        Tv::Arr(a) => Val::Arr(a.iter().map(tv_val).collect()),
        Tv::Obj(kv) => Val::Map(kv.iter().map(|(k, v)| (tv_str(k), tv_val(v))).collect()),
    }
}

fn tv_str(s: &str) -> PStr {
    if s.is_ascii() {
        PStr::ascii(s)
    } else {
        PStr::chars(s)
    }
}

fn spec_rules(ctx: &Ctx) -> Result<Arc<Rules>, String> {
    type Cache = Mutex<Option<(std::path::PathBuf, Arc<Rules>)>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    let mut c = cache.lock().map_err(|e| e.to_string())?;
    if let Some((root, r)) = c.as_ref()
        && *root == ctx.root
    {
        return Ok(r.clone());
    }
    let path = ctx.root.join("plugin/assets/handoff-spec.json");
    let raw = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let doc = Tv::parse(&raw).map_err(|e| format!("{}: {e}", path.display()))?;
    let rules = Arc::new(rules_from_spec(&tv_val(&doc))?);
    *c = Some((ctx.root.clone(), rules.clone()));
    Ok(rules)
}

/// The text of a vector: `prefix`, the `parts` joined, `suffix`; a character string when any
/// part is not ASCII (jsonc::decode's strings joined).
fn joined(input: &Tv) -> Result<PStr, String> {
    let mut s = String::new();
    let part = |v: Option<&Tv>| -> Result<String, String> {
        match v {
            None => Ok(String::new()),
            Some(Tv::Str(x)) => Ok(x.clone()),
            Some(_) => Err("prefix, suffix and parts are strings".into()),
        }
    };
    s.push_str(&part(input.get("prefix"))?);
    for p in input.get("parts").and_then(Tv::as_arr).ok_or("no parts")? {
        s.push_str(&part(Some(p))?);
    }
    s.push_str(&part(input.get("suffix"))?);
    Ok(tv_str(&s))
}

fn hits_tv(hits: &[Hit]) -> Tv {
    Tv::Arr(
        hits.iter()
            .map(|h| {
                Tv::Obj(vec![
                    ("rule".into(), Tv::Str(h.rule.clone())),
                    ("class".into(), Tv::Str(h.class.clone())),
                    ("count".into(), Tv::num(h.count)),
                ])
            })
            .collect(),
    )
}

fn secret_corpus(ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    let rules = spec_rules(ctx)?;
    match input.get("fn").and_then(Tv::as_str) {
        Some("scan") => {
            let h = scan(&rules, &joined(input)?);
            Ok(Tv::Obj(vec![
                ("hits".into(), hits_tv(&h)),
                ("hard".into(), Tv::Bool(has_hard(&h))),
            ]))
        }
        Some("redact") => {
            let classes: Option<Vec<String>> = match input.get("classes") {
                None | Some(Tv::Null) => None,
                Some(Tv::Arr(a)) => Some(
                    a.iter()
                        .map(|c| c.as_str().map(str::to_string).ok_or("classes: not strings"))
                        .collect::<Result<_, _>>()?,
                ),
                Some(_) => return Err("classes: not a list".into()),
            };
            let refs: Option<Vec<&str>> = classes
                .as_ref()
                .map(|c| c.iter().map(String::as_str).collect());
            let (t, h) = redact(&rules, &joined(input)?, refs.as_deref());
            Ok(Tv::Obj(vec![
                ("text".into(), Tv::text(&t.b)),
                ("hits".into(), hits_tv(&h)),
            ]))
        }
        Some("denied_name") => {
            let name = input.get("name").and_then(Tv::as_str).ok_or("no name")?;
            let base = name.rsplit('/').next().unwrap_or(name);
            Ok(Tv::Obj(vec![(
                "denied".into(),
                Tv::Bool(denied_base(&rules, &tv_str(base))),
            )]))
        }
        other => Err(format!("fn {other:?}: not scan, redact or denied_name")),
    }
}

fn bd2_pins(ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    let rules = spec_rules(ctx)?;
    let (t, _) = redact(&rules, &joined(input)?, None);
    let markers = t.b.windows(10).filter(|w| w == b"[redacted:").count();
    let touch = Rx::new(
        &PStr::ascii(r"\]\[redacted:|\][ \t]+\[redacted:"),
        Flags::default(),
    )
    .and_then(|rx| rx.is_match(&Hay::new(&t)))
    .map_err(|e| e.message().to_string())?;
    Ok(Tv::Obj(vec![
        ("text".into(), Tv::text(&t.b)),
        ("markers".into(), Tv::num(markers)),
        ("touch".into(), Tv::Bool(touch)),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jsonc::{map, obj, s};
    use crate::testkit::repo_dir;

    fn rule(id: &str, class: &str, re: &str) -> Val {
        obj(vec![("id", s(id)), ("class", s(class)), ("re", s(re))])
    }

    /// Any pattern rx.rs takes: these tests are about what becomes of a match.
    fn any(src: &PStr) -> Result<Rx, RxErr> {
        Rx::new(src, Flags::default())
    }

    fn rules(list: Vec<Val>) -> Rules {
        rules_by(&map(vec![("secret_rules", Val::Arr(list))]), any).unwrap()
    }

    /// Past the deadline no text is called clean, and none is redacted by half; a match-heavy text is
    /// stopped inside a rule.
    #[test]
    fn a_deadline_that_has_passed_is_no_answer() {
        let spec = r#"{"secret_rules":[{"id":"a","class":"HARD","re":"[a]"}]}"#;
        let rules = rules_from_spec(&jsonc::decode(spec.as_bytes()).unwrap()).unwrap();
        let (none, text) = (UserSpans::default(), PStr::ascii(&"a".repeat(300)));
        assert_eq!(scan_by(&rules, &text, &none, Some(0)), Err(Over));
        assert_eq!(redact_by(&rules, &text, None, &none, Some(0)), Err(Over));
        let rule = &rules.rules[0];
        assert_eq!(matches(rule, &text, &Hay::new(&text), Some(0)), Err(Over));
        let few = PStr::ascii(&"a".repeat(255));
        let n = matches(rule, &few, &Hay::new(&few), Some(0)).map(|m| m.len());
        assert_eq!(n, Ok(255));
        let later = Some(crate::timefmt::clock_ms() + 3_600_000);
        assert_eq!(
            scan_by(&rules, &text, &none, later).unwrap()[0].0.count,
            300
        );
        assert_eq!(String::from(Over), OVER_BUDGET);
    }

    #[test]
    fn rules_follow_spec_pm() {
        let r = rules(vec![
            rule("a", "hard", "x+"),
            rule("bad", "HARD", "(unclosed"),
            obj(vec![("id", s("no-re"))]),
            obj(vec![("re", s("no-id"))]),
            obj(vec![("id", s("null-re")), ("re", Val::Null)]),
            s("not a hash"),
            obj(vec![("id", s("c")), ("re", s("y"))]),
        ]);
        let ids = |r: &Rules| -> Vec<(Val, String)> {
            let l = r.rules.iter();
            l.map(|x| (x.id.clone(), x.class.clone())).collect()
        };
        let want = [("a", "HARD"), ("c", "WARN")].map(|(i, c)| (s(i), c.to_string()));
        assert_eq!(ids(&r), want);
        // an id of any form, and a HARD rule without one
        let l = Val::Arr(vec![]);
        let r = rules(vec![
            obj(vec![("id", l.clone()), ("re", s("x"))]),
            obj(vec![("id", Val::Null), ("re", s("x"))]),
            obj(vec![("class", s("Hard")), ("re", s("x"))]),
        ]);
        let want = [(l, "WARN"), (s("no-id"), "HARD")].map(|(i, c)| (i, c.to_string()));
        assert_eq!(ids(&r), want);
        let (t, _) = redact(&r, &PStr::ascii("a x"), Some(&["WARN"]));
        assert_eq!(t.b, b"a [redacted:ARRAY(0x0)]");
        // the {rules: [...]} form
        let doc = map(vec![(
            "secret_rules",
            map(vec![("rules", Val::Arr(vec![rule("z", "WARN", "z")]))]),
        )]);
        assert_eq!(rules_from_spec(&doc).unwrap().rules.len(), 1);
        assert!(rules_from_spec(&map(vec![])).is_err());
    }

    #[test]
    fn lead_and_trail_groups_report_the_value_only() {
        let r = rules(vec![rule("p", "WARN", "(^|[^a-z])([a-z]{3})($|[^a-z])")]);
        assert!(r.rules[0].lead && r.rules[0].trail);
        let t = PStr::ascii("abc,def;ghi");
        let hits = scan(&r, &t);
        assert_eq!(hits[0].count, 3, "values one comma apart both hit");
        let (red, _) = redact(&r, &t, None);
        assert_eq!(red.b, b"[redacted:p],[redacted:p];[redacted:p]");
    }

    #[test]
    fn a_number_in_a_text_reads_as_perl_reads_it() {
        let texts = [
            "",
            "12",
            " \t\n\u{b}\u{c}\r12x",
            "\u{2003}12",
            "\u{a0}12",
            "\u{85}12",
            "\u{1c}12",
            "1\u{661}",
            "\u{661}",
            "+5",
            "-5.",
            ".5",
            ".",
            "1e",
            "1e+2x",
            "0x10",
            "1_000",
            "inf",
            "-INFx",
            "1e400",
            "\u{0}5",
        ];
        let script = "no warnings; use utf8; binmode STDIN, ':utf8'; local $/ = \"\\x01\"; \
                      while (my $l = <STDIN>) { chomp $l; print 0 + $l, \"\\n\" }";
        let feed = texts.map(|t| format!("{t}\u{1}")).concat();
        let Some(out) = crate::rx::perl_run(script, &[], feed.into_bytes()) else {
            return;
        };
        let one = |t: &str| {
            let n = numeric(&Val::Str(PStr::chars(t))).unwrap();
            jsonc::fmt_num(jsonc::nv_add_zero(n)) + "\n"
        };
        assert_eq!(texts.map(one).concat(), String::from_utf8(out).unwrap());
    }

    #[test]
    fn min_entropy_counts_characters_of_a_character_string() {
        let mut r = rules(vec![rule("e", "WARN", r"\S+")]);
        r.rules[0].min_entropy = Some(2.0);
        // "ééé": 6 bytes of 2 kinds (1 bit), 3 characters of 1 kind (0 bits)
        assert!(scan(&r, &PStr::bytes("ab cd".as_bytes())).is_empty());
        assert_eq!(scan(&r, &PStr::ascii("abcd")).len(), 1);
        assert!(entropy(&PStr::chars("ééé"), 0, 6) == 0.0);
        assert!(entropy(&PStr::bytes("ééé".as_bytes()), 0, 6) == 1.0);
    }

    #[test]
    fn redact_merges_and_labels_by_rank() {
        let r = rules(vec![
            rule("first", "HARD", "bcd"),
            rule("second", "WARN", "abc|cde"),
        ]);
        let (t, hits) = redact(&r, &PStr::ascii("xabcdex"), None);
        // second's `abc` [1,4] and first's `bcd` [2,5] merge under first's label; the //g
        // loop goes on at 4, so second's `cde` never starts
        assert_eq!(t.b, b"x[redacted:first]ex");
        assert_eq!(hits.len(), 2);
        let (t, hits) = redact(&r, &PStr::ascii("xabcdex"), Some(&["WARN"]));
        assert_eq!(t.b, b"x[redacted:second]dex");
        assert_eq!(hits.len(), 1);
        let (t, _) = redact(&r, &PStr::ascii("abc"), Some(&[]));
        assert_eq!(t.b, b"[redacted:second]", "an empty list keeps every rule");
        let (t, h) = redact(&r, &PStr::chars("é zzz"), None);
        assert!(t.utf8 && h.is_empty());
        // spans that only touch merge too (secrets.pm: `$sp->[0] <= $merged[-1][1]`)
        let r = rules(vec![rule("ab", "HARD", "ab"), rule("cd", "WARN", "cd")]);
        let (t, hits) = redact(&r, &PStr::ascii("xabcdx"), None);
        assert_eq!(t.b, b"x[redacted:ab]x");
        assert_eq!(hits.len(), 2);
    }

    #[test]
    fn an_empty_match_steps_one_character() {
        // secrets.pm: `pos($text) = $e + 1` (a character); `b*` is empty before each a
        let r = rules(vec![rule("b", "WARN", "b*")]);
        for t in [PStr::ascii("ab ab"), PStr::chars("éab €ab")] {
            let (red, hits) = redact(&r, &t, None);
            assert_eq!(hits[0].count, 2, "{:?}", lossy(&t));
            assert_eq!(lossy(&red).matches("[redacted:b]").count(), 2);
        }
    }

    /// A JSON true or false in a rule's fields and in the deny names, against secrets.pm.
    #[test]
    fn json_booleans_in_a_rule_read_as_perl_reads_them() {
        let doc = r#"{"secret_rules": {"rules": [
            {"id": "re", "class": "HARD", "re": true},
            {"id": "re-f", "class": "warn", "re": false},
            {"id": true, "class": "WARN", "re": "abc"},
            {"id": "class", "class": true, "re": "abc"},
            {"id": "class-f", "class": false, "re": "abc"},
            {"id": "path", "re": "x+/y+/z+", "skip_paths": true},
            {"id": "path-f", "re": "x+/y+/z+", "skip_paths": false},
            {"id": "low", "re": "q+", "min_entropy": true},
            {"id": "low-f", "re": "q+", "min_entropy": false},
            {"id": "high", "re": "[ab]+[c-f]+", "min_entropy": true}
        ], "deny_names": [true, {"re": false}, {"glob": true}]},
        "deny_names": {"globs": [false], "except_globs": [true]}}"#;
        let texts = ["true false 1 abc", "/xx/yy/zz 0", "qqq abef", "1 0"];
        let names = ["true", "xtrue", "false", "xfalse", "1", "0", "x"];
        let script = r#"no warnings;
my $repo = shift; unshift @INC, "$repo/plugin/helper/lib";
require "$_.pm" for qw(util jsonc sha ctx spec settings paths roots log rc identity lock nonce git detect assemble secrets);
ctx::init("$repo/plugin/helper");
my ($doc, $texts, $names) = split /\0/, do { local $/; <STDIN> };
my $d = jsonc::decode($doc); *spec::load = sub { $d };
print join(",", map { "$_->{rule}:$_->{class}:$_->{count}" } @{ secrets::scan($_) }), "\n" for split /\n/, $texts;
print secrets::_denied_base($_) ? 1 : 0, "\n" for split /\n/, $names;"#;
        let feed = [doc, &texts.join("\n"), &names.join("\n")].join("\0");
        let repo = crate::testkit::repo_dir();
        let Some(out) = crate::rx::perl_run(script, &[repo.as_os_str()], feed.into_bytes()) else {
            return;
        };
        let r = rules_from_spec(&crate::jsonc::decode(doc.as_bytes()).unwrap()).unwrap();
        let mut got = String::new();
        for t in texts {
            let hits: Vec<String> = scan(&r, &PStr::ascii(t))
                .iter()
                .map(|x| format!("{}:{}:{}", x.rule, x.class, x.count))
                .collect();
            got.push_str(&format!("{}\n", hits.join(",")));
        }
        for n in names {
            got.push_str(&format!("{}\n", u8::from(denied_base(&r, &PStr::ascii(n)))));
        }
        assert_eq!(got, String::from_utf8(out).unwrap());
        assert!(got.starts_with("re:HARD:1,re-f:WARN:1,true:WARN:1,class:TRUE:1,class-f:FALSE:1"));
    }

    #[test]
    fn a_pattern_only_perl_takes_is_an_error_not_a_rule_less() {
        for (re, ok) in [
            ("(?|a)", false),
            // Perl skips the comment and takes the +
            ("PIN(?#comment)+", false),
            (r"\bPIN[0-9]{4}", false),
            ("PIN[0-9]{4}", true),
            ("(", true),
        ] {
            let doc = map(vec![(
                "secret_rules",
                Val::Arr(vec![rule("x", "HARD", re)]),
            )]);
            assert_eq!(rules_from_spec(&doc).is_ok(), ok, "{re}");
            assert_eq!(left_to_perl(&doc), !ok, "{re}");
            let doc = map(vec![
                ("secret_rules", Val::Arr(vec![])),
                ("deny_names", Val::Arr(vec![s(re)])),
            ]);
            assert_eq!(rules_from_spec(&doc).is_ok(), ok, "{re}");
            assert_eq!(left_to_perl(&doc), !ok, "{re}");
            let inside = |key| map(vec![(key, Val::Arr(vec![obj(vec![("re", s(re))])]))]);
            for key in ["rules", "deny_names"] {
                let doc = map(vec![("secret_rules", inside(key))]);
                assert_eq!(left_to_perl(&doc), !ok, "{key} {re}");
            }
        }
    }

    #[test]
    fn deny_names_take_globs_and_except_globs() {
        let doc = map(vec![
            ("secret_rules", Val::Arr(vec![])),
            (
                "deny_names",
                map(vec![
                    ("globs", Val::Arr(vec![s(".env*"), s("*.p?m"), s("a+b")])),
                    ("except_globs", Val::Arr(vec![s(".env.example")])),
                ]),
            ),
        ]);
        let r = rules_from_spec(&doc).unwrap();
        for (name, want) in [
            (".env", true),
            (".env.local", true),
            (".env.example", false),
            ("x.pem", true),
            ("x.pam", true),
            ("x.pm", false),
            ("a+b", true),
            ("aab", false),
            ("xpxm", false),
            ("dir/.env", false),
        ] {
            assert_eq!(denied_base(&r, &PStr::ascii(name)), want, "{name}");
        }
        // the regex form, beside and inside secret_rules
        let doc = map(vec![
            (
                "secret_rules",
                map(vec![("deny_names", Val::Arr(vec![s(r"^id_rsa")]))]),
            ),
            (
                "deny_names",
                Val::Arr(vec![obj(vec![("re", s(r"\.key\z"))])]),
            ),
        ]);
        let r = rules_from_spec(&doc).unwrap();
        assert!(denied_base(&r, &PStr::ascii("id_rsa.pub")));
        assert!(denied_base(&r, &PStr::ascii("x.key")));
        assert!(!denied_base(&r, &PStr::ascii("x.keys")));
    }

    /// Every match of pem_at from 0 on (non-empty, so the next search starts at the end).
    fn pem_all(b: &[u8]) -> Vec<crate::rx::Groups> {
        let mut out = Vec::new();
        let mut pos = 0;
        while let Some(g) = pem_at(b, pos) {
            pos = g[0].unwrap().1;
            out.push(g);
        }
        out
    }

    #[test]
    fn pem_by_hand_is_the_engines_on_short_texts() {
        let h = concat!("-----BEGIN RSA ", "PRIVATE KEY-----");
        let mut texts: Vec<String> = Vec::new();
        for body in [
            "",
            "\nMIIEow+/=\nAbc\n-----END RSA PRIVATE KEY-----",
            "\nMIIE\n-----END EC PRIVATE KEY-----\n",
            "\nProc-Type: 4,ENCRYPTED\nDEK-Info: AES,0A\n\nabc\n",
            "\\nMIIE\\nabc\\n\"",
            "\\r\\nMIIE\\r\\nab'c",
            "\r\nMIIE\r\n\tAb==\r\n",
            "\nab cd\nef",
            "\nVersion:1\nx",
            "\nComment: \"q\" é\nx",
            "\n  \t\n\r\nx",
            "\rx",
            "x-----END RSA PRIVATE KEY-----",
            "a-----BEGIN X-----b-----END RSA PRIVATE KEY-----",
            "\n-----END RSA PRIVATE KEY----- -----BEGIN Q-----\nab\n",
            "\nab\n",
            "\né\n-----END RSA PRIVATE KEY-----",
        ] {
            texts.push(format!("x {h}{body} y"));
            texts.push(format!("{h}{body}"));
        }
        texts.push("-----BEGIN -----BEGIN A-B-----BEGIN  1-----\nab".into());
        texts.push("-----BEGIN A----- -----END A-----BEGIN B-----".into());
        let rx = Rx::new(&PStr::ascii(PEM_SRC), Flags::default()).unwrap();
        for t in &texts {
            for s in [PStr::bytes(t.as_bytes()), PStr::chars(t)] {
                let want = rx.all(&Hay::new(&s)).unwrap();
                assert_eq!(pem_all(&s.b), want, "{t:?} (utf8 {})", s.utf8);
            }
        }
        let r = rules(vec![rule("pem", "HARD", PEM_SRC)]);
        assert!(r.rules[0].pem);
        let r = rules(vec![rule("pem", "HARD", &format!("{PEM_SRC}x"))]);
        assert!(!r.rules[0].pem, "another re goes to the engines");
    }

    /// Long PEM blocks: no END line past the engines' stack (about 1 MB), and Perl's limit of
    /// 65,535 header lines (perl 5.34.1 gave these spans; the test compares with perl too).
    #[test]
    fn pem_is_perls_on_long_blocks() {
        let h = concat!("-----BEGIN RSA ", "PRIVATE KEY-----");
        let line64 = format!("\n{}", "A".repeat(64));
        let cases: Vec<(String, Option<(usize, usize)>)> = vec![
            // 1.3 MB with no END: one hit, the 20,000 lines
            (
                format!("log line\n{h}{}\nend of log\n", line64.repeat(20_000)),
                Some((9, 9 + 31 + 65 * 20_000)),
            ),
            (
                format!("{h}{}", "\n".repeat(200_000)),
                Some((0, 31 + 65_535)),
            ),
            (
                format!("{h}{}", "\nAb".repeat(70_000)),
                Some((0, 31 + 65_535 * 3)),
            ),
            (
                format!("{h}{}", "\nAb".repeat(65_535)),
                Some((0, 31 + 65_535 * 3)),
            ),
            (
                format!("{h}{}", "\nAb".repeat(65_536)),
                Some((0, 31 + 65_535 * 3)),
            ),
            (
                format!(
                    "{h}{}\n-----END RSA PRIVATE KEY-----",
                    "\nAb".repeat(70_000)
                ),
                Some((0, 31 + 210_000 + 30)),
            ),
            (
                format!("{h}{}\n-----END PRIVATE KEY-----", line64.repeat(20_000)),
                Some((0, 31 + 65 * 20_000)),
            ),
        ];
        let r = rules(vec![rule("pem", "HARD", PEM_SRC)]);
        for (t, want) in &cases {
            let s = PStr::bytes(t.as_bytes());
            let got = matches(&r.rules[0], &s, &Hay::new(&s), None).unwrap();
            assert_eq!(got.first().copied(), *want, "{} bytes", t.len());
            assert_eq!(got.len(), 1);
            assert!(has_hard(&scan(&r, &s)));
        }
        let script = r#"no warnings;
my $re = shift;
local $/; my @t = split /\x00/, <STDIN>;
for my $t (@t) { my @m; while ($t =~ /$re/g) { push @m, "$-[0],$+[0]" } print join(" ", @m), "\n" }"#;
        let feed = cases
            .iter()
            .map(|c| c.0.as_str())
            .collect::<Vec<_>>()
            .join("\0");
        let Some(out) =
            crate::rx::perl_run(script, &[std::ffi::OsStr::new(PEM_SRC)], feed.into_bytes())
        else {
            return;
        };
        let out = String::from_utf8(out).unwrap();
        for ((t, _), line) in cases.iter().zip(out.lines()) {
            let s = PStr::bytes(t.as_bytes());
            let got: Vec<String> = matches(&r.rules[0], &s, &Hay::new(&s), None)
                .unwrap()
                .iter()
                .map(|(a, b)| format!("{a},{b}"))
                .collect();
            assert_eq!(got.join(" "), line, "{} bytes", t.len());
        }
        assert_eq!(out.lines().count(), cases.len());
    }

    fn byte_value(v: &Tv) -> Vec<u8> {
        match v {
            Tv::Str(x) => x.as_bytes().to_vec(),
            Tv::Obj(_) => {
                if let Some(h) = v.get("$hex").and_then(Tv::as_str) {
                    return (0..h.len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap())
                        .collect();
                }
                if let Some(a) = v.get("$cat").and_then(Tv::as_arr) {
                    return a.iter().flat_map(byte_value).collect();
                }
                let n = v.get("n").and_then(Tv::as_i64).unwrap() as usize;
                byte_value(v.get("$rep").unwrap()).repeat(n)
            }
            _ => panic!("byte value"),
        }
    }

    /// The shipped spec's rules over the span goldens' secret and edge inputs (up to 8 KiB),
    /// as byte strings and through util::text, against secrets.pm itself.
    #[test]
    fn scan_and_redact_are_perls_on_the_span_inputs() {
        let repo = repo_dir();
        let raw = std::fs::read(repo.join("plugin/assets/handoff-spec.json")).unwrap();
        let r = rules_from_spec(&tv_val(&Tv::parse(&raw).unwrap())).unwrap();
        assert_eq!(r.rules.len(), 18);
        let inputs = std::fs::read(repo.join("tests/vectors/regex-spans/inputs.jsonl")).unwrap();
        let mut cases = Vec::new();
        for line in inputs.split(|&b| b == b'\n').filter(|l| !l.is_empty()) {
            let v = Tv::parse(line).unwrap();
            let class = v.get("class").and_then(Tv::as_str).unwrap();
            if class != "secret" && class != "edge" {
                continue;
            }
            let b = byte_value(v.get("text").unwrap());
            if b.len() <= 8192 {
                cases.push(b);
            }
        }
        let script = r#"no warnings;
my $repo = shift;
unshift @INC, "$repo/plugin/helper/lib";
require "$_.pm" for qw(util jsonc sha ctx spec settings paths roots log rc identity lock nonce git detect assemble secrets);
ctx::init("$repo/plugin/helper");
while (my $l = <STDIN>) {
  chomp $l; my ($mode, $hex) = split /\t/, $l, -1;
  my $s = pack "H*", $hex; $s = util::text($s) if $mode eq 'text';
  my $h = secrets::scan($s); my ($r, $rh) = secrets::redact($s);
  utf8::encode($r) if utf8::is_utf8($r);
  print join("\t", join(",", map { "$_->{rule}:$_->{class}:$_->{count}" } @$h),
    join(",", map { "$_->{rule}:$_->{count}" } @$rh), unpack("H*", $r)), "\n";
}"#;
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        let mut feed = String::new();
        for c in &cases {
            for mode in ["bytes", "text"] {
                feed.push_str(&format!("{mode}\t{}\n", hex(c)));
            }
        }
        let Some(out) = crate::rx::perl_run(script, &[repo.as_os_str()], feed.into_bytes()) else {
            return;
        };
        let answers = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = answers.lines().collect();
        assert_eq!(lines.len(), cases.len() * 2);
        let mut bad = Vec::new();
        let mut hit_lines = 0;
        for (k, want) in lines.iter().enumerate() {
            let raw = PStr::bytes(&cases[k / 2]);
            let t = if k % 2 == 1 {
                crate::rx::text(&raw)
            } else {
                raw
            };
            let h = scan(&r, &t);
            let (red, rh) = redact(&r, &t, None);
            let got = format!(
                "{}\t{}\t{}",
                h.iter()
                    .map(|x| format!("{}:{}:{}", x.rule, x.class, x.count))
                    .collect::<Vec<_>>()
                    .join(","),
                rh.iter()
                    .map(|x| format!("{}:{}", x.rule, x.count))
                    .collect::<Vec<_>>()
                    .join(","),
                hex(&red.b)
            );
            if !h.is_empty() {
                hit_lines += 1;
            }
            if got != *want {
                bad.push(format!(
                    "case {} {}: perl {want}\n native {got}",
                    k / 2,
                    ["bytes", "text"][k % 2]
                ));
            }
        }
        assert!(bad.is_empty(), "{} differ:\n{}", bad.len(), bad.join("\n"));
        assert!(hit_lines > 100, "only {hit_lines} lines with a hit");
    }
}
