//! settings, the values that are lists or patterns (plugin/helper/lib/settings.pm): the `;` lists,
//! the user's own patterns, ticket_pattern, secret_extra_rules, prod_patterns and
//! protected_branches. Each function takes the value it reads, not the whole settings.
//!
//! **A user's pattern has three answers** ([`Pat`]): it compiles; Perl refuses it (Perl's "invalid"
//! notes); or it holds something that is not on [`Rx::user`]'s list, which says nothing about Perl.
//! The third is never reported as invalid and never counted as "does not match": every answer here
//! lists such entries apart (`unsupported`), and the caller decides. For a HARD secret rule that
//! means: do not pass the text (native/README.md, "Slice A's shared base").
//!
//! The patterns compile here and are not run with a time bound here: a user's pattern is matched
//! through userre (lib/userre.pm's port), which `ticket` takes as a function.
//!
//! `prod_class` and `protected_user` match with the run context's classes and globs, the user's patterns
//! with that time bound.

use super::ctx::Ctx;
use super::rc::RunCtx;
use super::settings::key;
use super::settings_read::{Resolved, switch_read};
use super::spec::Spec;
use super::userre::{Entry, Pattern};
use super::util;
use crate::jsonc::{Num, PStr, Val};
use crate::plat::fs;
use crate::rx::{Flags, Groups, Hay, Reads, Rx, RxErr};
use std::sync::Arc;

/// The most characters a user's pattern may have, and the most entries of each list.
pub const PATTERN_MAX: usize = 200;
pub const ENTRIES_MAX: usize = 32;

/// settings::list: a `;` list's entries, trimmed, empty ones dropped.
pub fn list(v: &Val) -> Vec<PStr> {
    let Some(p) = util::plain(v) else {
        return Vec::new();
    };
    p.b.split(|&c| c == b';')
        .map(|e| {
            util::trim(&PStr {
                b: e.to_vec(),
                utf8: p.utf8,
            })
        })
        .filter(|e| !e.b.is_empty())
        .collect()
}

/// settings::pattern_ok's answer (module text).
pub enum Pat {
    Ok(Arc<Rx>),
    /// Perl refuses it.
    Invalid,
    /// This helper cannot tell what Perl does with it.
    Unsupported,
}

/// settings::pattern_ok: a user's pattern, compiled: not empty, at most `max` characters, no
/// `(?{`, `(??{` or `(*`, no wildcard property. Only a pattern made of what [`Rx::user`]'s list
/// names runs here. `reads`: what the caller reads of a match.
pub fn pattern_ok(p: &PStr, max: usize, reads: Reads) -> Pat {
    let has = |lit: &[u8]| p.b.windows(lit.len()).any(|w| w == lit);
    if p.b.is_empty()
        || util::length(p) > max
        || [&b"(?{"[..], b"(??{", b"(*"].iter().any(|l| has(l))
        || wildcard_prop(p)
    {
        return Pat::Invalid;
    }
    match Rx::user(p, reads) {
        Ok(rx) => Pat::Ok(Arc::new(rx)),
        Err(RxErr::Compile(_)) => Pat::Invalid,
        Err(RxErr::Unsupported(_) | RxErr::Limit(_)) => Pat::Unsupported,
    }
}

/// settings::wildcard_prop: `\p{` or `\P{` whose value starts with a punctuation character after
/// `=` or `:` (Perl would match it against every value while the pattern compiles).
pub fn wildcard_prop(p: &PStr) -> bool {
    if !p.b.windows(2).any(|w| w == br"\p" || w == br"\P") {
        return false;
    }
    let re = Rx::new(
        &PStr::ascii(r"\\[pP]\s*\{[^}]*?[=:]\s*[^\w\s}]"),
        Flags::default(),
    );
    // a match that cannot be made is read as the dangerous form
    re.is_ok_and(|re| re.is_match(&Hay::new(p)).unwrap_or(true))
}

// ------------------------------------------------------------------ globs

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Star,
    Double,
    /// `?`, or a run of literal bytes.
    One,
    Lit(Vec<u8>),
}

/// A glob's parts; `**` is one star of its own only with `double`.
fn tokens(g: &PStr, double: bool) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < g.b.len() {
        match g.b[i] {
            b'*' if double && g.b.get(i + 1) == Some(&b'*') => {
                out.push(Tok::Double);
                i += 1;
            }
            b'*' => out.push(Tok::Star),
            b'?' => out.push(Tok::One),
            c => match out.last_mut() {
                Some(Tok::Lit(l)) => l.push(c),
                _ => out.push(Tok::Lit(vec![c])),
            },
        }
        i += 1;
    }
    out
}

/// A part that is no star, as pattern text (quotemeta: a backslash before every byte but
/// [A-Za-z0-9_], in a character string only before the ASCII ones).
fn push_plain(re: &mut Vec<u8>, t: &Tok, utf8: bool) {
    match t {
        Tok::One => re.extend_from_slice(b"[^/]"),
        Tok::Star => re.extend_from_slice(b"[^/]*"),
        Tok::Double => re.extend_from_slice(b".*"),
        Tok::Lit(l) => {
            for &c in l {
                if !(c.is_ascii_alphanumeric() || c == b'_' || (utf8 && c >= 0x80)) {
                    re.push(b'\\');
                }
                re.push(c);
            }
        }
    }
}

fn whole(body: Vec<u8>, utf8: bool) -> Result<Rx, RxErr> {
    let b = [b"\\A", body.as_slice(), b"\\z"].concat();
    let flags = Flags {
        s: true,
        ..Flags::default()
    };
    Rx::new(&PStr { b, utf8 }, flags)
}

/// settings::glob_linear with the `**` flag: the glob does not mix `*` and `**`, so `glob_re`'s
/// form is exact.
pub fn glob_linear(g: &PStr) -> bool {
    let (mut one, mut more) = (false, false);
    for run in g.b.split(|&c| c != b'*') {
        match run.len() {
            0 => {}
            1 => one = true,
            _ => more = true,
        }
    }
    !(one && more)
}

/// settings::glob_re: a glob over the whole subject: `?` one character but `/`, `*` any but `/`,
/// and with `double` `**` any. Every star but the last is an atomic group, so it cannot
/// backtrack.
pub fn glob_re(g: &PStr, double: bool) -> Result<Rx, RxErr> {
    // a run of stars reads as one, `**` when it holds one
    let mut t: Vec<Tok> = Vec::new();
    for x in tokens(g, double) {
        if matches!(x, Tok::Star | Tok::Double)
            && let Some(last @ (Tok::Star | Tok::Double)) = t.last_mut()
        {
            if x == Tok::Double {
                *last = x;
            }
            continue;
        }
        t.push(x);
    }
    let star = |x: &Tok| matches!(x, Tok::Star | Tok::Double);
    let mut left = t.iter().filter(|x| star(x)).count();
    let mut re = Vec::new();
    let mut open = false;
    for x in &t {
        if !star(x) {
            push_plain(&mut re, x, g.utf8);
            continue;
        }
        if open {
            re.push(b')');
        }
        left -= 1;
        open = left > 0;
        if open {
            re.extend_from_slice(b"(?>");
        }
        push_plain(&mut re, x, g.utf8);
        if open {
            re.push(b'?');
        }
    }
    whole(re, g.utf8)
}

/// The plain translation of a glob that mixes `*` and `**` (settings::protected): it can
/// backtrack, so it is matched with a time bound.
fn glob_plain(g: &PStr) -> Result<Rx, RxErr> {
    let mut re = Vec::new();
    for x in tokens(g, true) {
        push_plain(&mut re, &x, g.utf8);
    }
    whole(re, g.utf8)
}

// ------------------------------------------------------------------ tickets

/// settings.pm $TICKET_DEFAULT.
pub const TICKET_DEFAULT: &str = "[A-Z][A-Z0-9]+-[0-9]+";

/// settings::ticket_re's answer: the pattern a ticket is read by.
pub enum TicketRe {
    /// The shipped one.
    Default,
    /// The user's own.
    Custom(Arc<Rx>),
    /// The user's is refused: the shipped one is used (Perl's `invalid`).
    Invalid,
    Unsupported,
}

/// settings::ticket_re of the ticket_pattern value.
pub fn ticket_re(v: &Val) -> TicketRe {
    let Some(p) = util::plain(v).filter(|p| !unset_text(p) && !util::is(p, TICKET_DEFAULT)) else {
        return TicketRe::Default;
    };
    // the id is group 1 of the match when there is one
    match pattern_ok(&p, PATTERN_MAX, Reads::Groups) {
        Pat::Ok(rx) => TicketRe::Custom(rx),
        Pat::Invalid => TicketRe::Invalid,
        Pat::Unsupported => TicketRe::Unsupported,
    }
}

/// settings::_unset of a text.
pub fn unset_text(p: &PStr) -> bool {
    p.b.is_empty() || p.b.starts_with(b"${user_config.")
}

/// Matches the user's own pattern with the time bound of lib/userre.pm (`userre::capture` with the
/// key `ticket_pattern` and entry 1; bucket.rs): the match's groups, or None for no match and for
/// a pattern that was stopped.
pub type Capture<'a> = dyn FnMut(&Arc<Rx>, &PStr) -> Result<Option<Groups>, Unsupported> + 'a;

/// The user's ticket_pattern is one this helper does not support, so whether there is a ticket is
/// not known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unsupported;

/// settings::ticket: the ticket id in a text (a branch name; its first 256 characters): group 1 of
/// the match when the pattern has one, else the match, when it is a plain id. For Perl's
/// `default_only` pass `TicketRe::Default`.
pub fn ticket(s: &PStr, re: &TicketRe, capture: &mut Capture) -> Result<Option<PStr>, Unsupported> {
    if s.b.is_empty() {
        return Ok(None);
    }
    let s = util::head(s, 256);
    let groups = match re {
        TicketRe::Unsupported => return Err(Unsupported),
        TicketRe::Custom(rx) => capture(rx, &s)?,
        TicketRe::Default | TicketRe::Invalid => {
            Rx::new(&PStr::ascii(TICKET_DEFAULT), Flags::default())
                .and_then(|rx| rx.captures_at(&Hay::new(&s), 0))
                .unwrap_or(None)
        }
    };
    let span = groups.and_then(|g| g.get(1).copied().flatten().or(g.first().copied().flatten()));
    Ok(span
        .map(|(a, b)| PStr {
            b: s.b[a..b].to_vec(),
            utf8: s.utf8,
        })
        .filter(ticket_id))
}

/// $TICKET_ID: `[A-Za-z0-9][A-Za-z0-9._-]{0,63}`, the whole text.
fn ticket_id(id: &PStr) -> bool {
    let word = |c: &u8| c.is_ascii_alphanumeric();
    (1..=64).contains(&id.b.len())
        && id.b.first().is_some_and(word)
        && id
            .b
            .iter()
            .all(|c| word(c) || matches!(c, b'.' | b'_' | b'-'))
}

// ------------------------------------------------------------------ secret_extra_rules

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtraClass {
    Hard,
    Warn,
}

impl ExtraClass {
    /// The class as a hit names it.
    pub fn name(self) -> &'static str {
        match self {
            ExtraClass::Hard => "HARD",
            ExtraClass::Warn => "WARN",
        }
    }
}

/// A user's HARD or WARN rule, id `user-hard-<at>` or `user-warn-<at>`.
pub struct ExtraRule {
    pub class: ExtraClass,
    pub rx: Arc<Rx>,
    /// Its place in the setting, from 1.
    pub at: usize,
    /// The setting is a character string, and so is the id Perl makes from it: joined to bytes, it
    /// turns them into characters.
    pub chars: bool,
}

impl ExtraRule {
    pub fn id(&self) -> PStr {
        let class = match self.class {
            ExtraClass::Hard => "hard",
            ExtraClass::Warn => "warn",
        };
        PStr {
            b: format!("user-{class}-{}", self.at).into_bytes(),
            utf8: self.chars,
        }
    }
}

/// settings::secret_extra's answer. It only adds to the shipped rules.
#[derive(Default)]
pub struct Extra {
    pub rules: Vec<ExtraRule>,
    /// Name globs and their places: id `user-name-<at>`.
    pub names: Vec<(usize, Rx)>,
    /// The places of the entries Perl drops.
    pub invalid: Vec<usize>,
    /// The places of the entries this helper cannot apply. Not dropped quietly: with a HARD one
    /// here a text must not be called clean.
    pub unsupported: Vec<(usize, ExtraClass)>,
}

/// settings::secret_extra of the secret_extra_rules value: `HARD:<re>`, `WARN:<re>`,
/// `NAME:<glob>` entries.
pub fn secret_extra(v: &Val) -> Extra {
    let mut x = Extra::default();
    for (i, e) in list(v).iter().enumerate() {
        let at = i + 1;
        let part = |b: &[u8]| PStr {
            b: b.to_vec(),
            utf8: e.utf8,
        };
        let entry =
            e.b.split_at_checked(5)
                .filter(|(_, body)| i < ENTRIES_MAX && !body.is_empty());
        let class = match entry {
            Some((b"HARD:", _)) => ExtraClass::Hard,
            Some((b"WARN:", _)) => ExtraClass::Warn,
            Some((b"NAME:", body)) => {
                let g = part(&semicolons(body));
                if g.b.contains(&b'/') || util::length(&g) > PATTERN_MAX {
                    x.invalid.push(at);
                    continue;
                }
                match glob_re(&g, false) {
                    Ok(rx) => x.names.push((at, rx)),
                    // a name that cannot be checked withholds as a HARD rule would
                    Err(_) => x.unsupported.push((at, ExtraClass::Hard)),
                }
                continue;
            }
            _ => {
                x.invalid.push(at);
                continue;
            }
        };
        match pattern_ok(&part(&e.b[5..]), PATTERN_MAX, Reads::Span) {
            Pat::Ok(rx) => x.rules.push(ExtraRule {
                class,
                rx,
                at,
                chars: e.utf8,
            }),
            Pat::Invalid => x.invalid.push(at),
            Pat::Unsupported => x.unsupported.push((at, class)),
        }
    }
    x
}

/// `s/\\x3b/;/gi`: the way a glob writes a literal `;`.
pub(super) fn semicolons(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i..]
            .get(..4)
            .is_some_and(|w| w.eq_ignore_ascii_case(br"\x3b"))
        {
            out.push(b';');
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

// ------------------------------------------------------------------ production

/// settings.pm @PROD_FALLBACK: used only when the spec has no `prod_classes`, so a missing key
/// never makes the plugin ask less.
pub const PROD_FALLBACK: (&str, &str) = (
    "prod-token",
    "(^|[^A-Za-z0-9])([Pp][Rr][Oo][Dd]|[Pp][Rr][Oo][Dd][Uu][Cc][Tt][Ii][Oo][Nn]|[Pp][Rr][Dd])([^A-Za-z0-9]|$)",
);

/// One production class: a shipped one (`user` None), or the user's at a place of prod_patterns
/// (id `user-prod-<at>`).
pub struct ProdClass {
    pub id: PStr,
    /// The id as the spec has it, where it is a list or an object: a log row holds it so.
    pub odd: Option<Val>,
    pub rx: Arc<Rx>,
    pub user: Option<usize>,
}

/// settings::prod's answer.
pub struct Prod {
    /// `unattended_prod_reads` allows them; anything else forbids.
    pub allow: bool,
    /// The value of unattended_prod_reads is none it takes: forbidden, and reported.
    pub reads_invalid: bool,
    pub classes: Vec<ProdClass>,
    /// The places in prod_patterns of the entries Perl drops.
    pub invalid: Vec<usize>,
    /// The places of the entries this helper cannot apply.
    pub unsupported: Vec<usize>,
    /// The spec has a class only Perl can apply ([`Rx::left_to_perl`]).
    pub spec_unsupported: bool,
}

impl Prod {
    /// skills::core::prod: where no class of the spec's or the user's is left, the built-in one, and no
    /// production read runs by itself.
    pub fn fall_back(&mut self) {
        if self.classes.is_empty() {
            let rx = Rx::new(&PStr::ascii(PROD_FALLBACK.1), Flags::default());
            self.classes.push(ProdClass {
                id: PStr::ascii(PROD_FALLBACK.0),
                odd: None,
                rx: Arc::new(rx.expect("the built-in class compiles")),
                user: None,
            });
            self.allow = false;
        }
    }

    pub fn reads(&self) -> &'static str {
        if self.allow { "allow" } else { "forbid" }
    }

    /// How many of the user's patterns apply.
    pub fn user(&self) -> usize {
        self.classes.iter().filter(|c| c.user.is_some()).count()
    }
}

/// A pattern every text has.
fn any_text() -> Arc<Rx> {
    Arc::new(Rx::new(&PStr::ascii(""), Flags::default()).expect("an empty pattern compiles"))
}

impl Prod {
    /// Every text is of the class of an entry that cannot be applied.
    pub fn hold_unsupported(&mut self) {
        for at in &self.unsupported {
            self.classes.push(ProdClass {
                id: PStr::ascii(&format!("user-prod-{at}")),
                odd: None,
                rx: any_text(),
                user: None,
            });
        }
    }
}

impl Protected {
    /// Every branch is protected by an entry that cannot be applied.
    pub fn hold_unsupported(&mut self) {
        for &at in &self.unsupported {
            self.globs.push(BranchGlob {
                at,
                rx: any_text(),
                linear: true,
            });
        }
    }
}

/// settings::prod of the values of unattended_prod_reads and prod_patterns. `spec`: None when it
/// does not load.
pub fn prod(reads: &Val, patterns: &Val, spec: Option<&Spec>) -> Prod {
    let k = key("unattended_prod_reads").expect("a settings key");
    let reads = match reads {
        Val::Null => crate::jsonc::s("false"),
        v => v.clone(),
    };
    let word = switch_read(k, &reads).map(|(w, _)| w);
    let mut p = Prod {
        allow: word.as_ref().is_some_and(|w| util::is(w, "allow")),
        reads_invalid: word.is_none(),
        classes: Vec::new(),
        invalid: Vec::new(),
        unsupported: Vec::new(),
        spec_unsupported: false,
    };
    let mut ship = |id: PStr, odd: Option<Val>, rx: Result<Rx, RxErr>| match rx {
        Ok(rx) => {
            let rx = Arc::new(rx);
            p.classes.push(ProdClass {
                id,
                odd,
                rx,
                user: None,
            });
        }
        // Perl drops it too
        Err(RxErr::Compile(_)) => {}
        Err(_) => p.spec_unsupported = true,
    };
    match spec.filter(|s| s.has("prod_classes")) {
        Some(s) => {
            for c in s.list("prod_classes") {
                let at = |k: &str| c.get(k).and_then(util::scalar);
                // an id of another kind is one all the same: Perl's text of it, without the address
                let odd = c.get("id").filter(|i| util::scalar(i).is_none());
                let id = match odd {
                    Some(Val::Arr(_)) => Some(PStr::ascii("ARRAY(0x0)")),
                    Some(Val::Map(_) | Val::Obj(_)) => Some(PStr::ascii("HASH(0x0)")),
                    _ => at("id"),
                };
                if let (Some(id), Some(re)) = (id, at("re")) {
                    ship(id, odd.cloned(), Rx::of_spec(&re));
                }
            }
        }
        None => ship(
            PStr::ascii(PROD_FALLBACK.0),
            None,
            Rx::new(&PStr::ascii(PROD_FALLBACK.1), Flags::default()),
        ),
    }
    for (i, e) in list(patterns).iter().enumerate() {
        let at = i + 1;
        let pat = if i < ENTRIES_MAX {
            pattern_ok(e, PATTERN_MAX, Reads::Span)
        } else {
            Pat::Invalid
        };
        match pat {
            Pat::Ok(rx) => p.classes.push(ProdClass {
                id: PStr::ascii(&format!("user-prod-{at}")),
                odd: None,
                rx,
                user: Some(at),
            }),
            Pat::Invalid => p.invalid.push(at),
            Pat::Unsupported => p.unsupported.push(at),
        }
    }
    p
}

// ------------------------------------------------------------------ repo_roots, relaunch

/// settings.pm's $REPO_ROOTS_MAX.
const REPO_ROOTS_MAX: usize = 64;

/// settings::repo_roots's answer.
#[derive(Clone, Debug, Default)]
pub struct RepoRoots {
    /// Real paths, each once.
    pub roots: Vec<Vec<u8>>,
    /// The entries that name no folder.
    pub stale: Vec<PStr>,
    /// The entries that are no absolute path, those past the 64th first.
    pub invalid: Vec<PStr>,
}

/// settings::repo_roots of the repo_roots value.
pub fn repo_roots(v: &Val) -> RepoRoots {
    let mut e = list(v);
    let mut r = RepoRoots::default();
    if e.len() > REPO_ROOTS_MAX {
        r.invalid = e.split_off(REPO_ROOTS_MAX);
    }
    for x in e {
        let Some(p) = util::root_form(&x.b) else {
            r.invalid.push(x);
            continue;
        };
        if !fs::path(&p).is_dir() {
            r.stale.push(x);
            continue;
        }
        let real = fs::real_path(&p).unwrap_or(p);
        if !r.roots.contains(&real) {
            r.roots.push(real);
        }
    }
    r
}

/// relaunch_auto's three values; any other is Off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Auto {
    On,
    Shadow,
    Off,
}

impl Auto {
    pub fn label(self) -> &'static str {
        match self {
            Auto::On => "on",
            Auto::Shadow => "shadow",
            Auto::Off => "off",
        }
    }
}

/// settings::relaunch's answer (`allow_active` is always 1).
pub struct Relaunch {
    pub auto: Auto,
    /// The patterns of relaunch_allow that count, with their places from 1.
    pub allow: Vec<Entry>,
    /// The places of the entries this helper cannot apply: the call is Perl's.
    pub unsupported: Vec<usize>,
    /// Seconds.
    pub quiet_s: Num,
    /// (key, value) as configured.
    pub invalid: Vec<(&'static str, Val)>,
    /// relaunch_quiet_s as configured, when another value is used.
    pub clamped: Option<Val>,
}

/// settings::relaunch.
pub fn relaunch(ctx: &Ctx, s: &Resolved) -> Relaunch {
    let given = s.value("relaunch_auto");
    let word = match given {
        Val::Null => PStr::ascii("on"),
        v => util::scalar(v).unwrap_or_else(|| PStr::ascii("")),
    };
    let word = util::trim(&util::lc(&word));
    let mut invalid = Vec::new();
    let auto = match word.b.as_slice() {
        b"on" => Auto::On,
        b"shadow" => Auto::Shadow,
        b"off" => Auto::Off,
        _ => {
            invalid.push(("relaunch_auto", given.clone()));
            Auto::Off
        }
    };
    let (mut allow, mut unsupported) = (Vec::new(), Vec::new());
    for (i, p) in list(s.value("relaunch_allow")).into_iter().enumerate() {
        let at = i + 1;
        let pat = if i < ENTRIES_MAX && p.b.starts_with(b"^") {
            pattern_ok(&p, PATTERN_MAX, Reads::Span)
        } else {
            Pat::Invalid
        };
        match pat {
            Pat::Ok(rx) => allow.push(Entry {
                re: Pattern::Re(rx),
                at,
            }),
            Pat::Invalid => invalid.push(("relaunch_allow", Val::Str(p))),
            Pat::Unsupported => unsupported.push(at),
        }
    }
    let limit = |k: &str, d: i64| {
        let v = ctx.user_config("relaunch_quiet_s").and_then(|u| u.get(k));
        v.and_then(crate::secrets::numeric).unwrap_or(d as f64)
    };
    let (lo, hi) = (limit("min", 30), limit("max", 3600));
    let q = s.value("relaunch_quiet_s");
    let (quiet, clamped) = match q {
        Val::Null => (Num::Iv(120), None),
        v => match util::number_of(Some(v)) {
            n if n < lo => (crate::jsonc::nv_add_zero(lo), Some(v.clone())),
            n if n > hi => (crate::jsonc::nv_add_zero(hi), Some(v.clone())),
            n => (crate::jsonc::nv_add_zero(n), None),
        },
    };
    Relaunch {
        auto,
        allow,
        unsupported,
        quiet_s: quiet,
        invalid,
        clamped,
    }
}

/// settings::relaunch_allowed: a pattern of relaunch_allow matches the command, each under userre's
/// time bound; one that is stopped does not match.
pub fn relaunch_allowed(rc: &mut super::rc::RunCtx, cmd: &PStr, r: &Relaunch) -> bool {
    use super::userre::Capture;
    rc.with_re(|user, ses| {
        let hit = |e| user.capture(ses, "relaunch_allow", e, cmd);
        r.allow
            .iter()
            .map(hit)
            .any(|c| matches!(c, Capture::Match { .. }))
    })
}

// ------------------------------------------------------------------ protected branches

/// One entry of protected_branches, id `user-branch-<at>`, matched against the lower-cased
/// branch name.
pub struct BranchGlob {
    pub at: usize,
    pub rx: Arc<Rx>,
    /// It cannot backtrack; else it is matched with a time bound.
    pub linear: bool,
}

/// settings::protected's answer. It only adds to the shipped list.
#[derive(Default)]
pub struct Protected {
    pub globs: Vec<BranchGlob>,
    /// The places of the entries that are ignored.
    pub invalid: Vec<usize>,
    /// The places of the entries this helper cannot apply.
    pub unsupported: Vec<usize>,
}

/// settings::protected of the protected_branches value.
pub fn protected(v: &Val) -> Protected {
    let mut p = Protected::default();
    for (i, e) in list(v).iter().enumerate() {
        let at = i + 1;
        let mut g = util::lc(e);
        if g.b.starts_with(b"refs/heads/") {
            g.b.drain(..11);
        }
        if i >= ENTRIES_MAX || !branch_glob_ok(&g) {
            p.invalid.push(at);
            continue;
        }
        let linear = glob_linear(&g);
        let rx = if linear {
            glob_re(&g, true)
        } else {
            glob_plain(&g)
        };
        match rx {
            Ok(rx) => p.globs.push(BranchGlob {
                at,
                rx: Arc::new(rx),
                linear,
            }),
            Err(_) => p.unsupported.push(at),
        }
    }
    p
}

/// `$t =~ $re` of a shipped pattern or a glob; a match that cannot be made counts as one: these only ask
/// more.
fn hits(rx: &Rx, t: &PStr) -> bool {
    rx.is_match(&Hay::new(t)).unwrap_or(true)
}

/// A pattern of the user's, with its place in the setting.
pub(super) type Own = (Arc<Rx>, usize);

/// The first of the user's patterns (each with its place in the setting) that matches, one that is stopped
/// counting as a match (userre::first with `match`).
fn first_user(rc: &mut RunCtx, key: &str, l: &[Own], t: &PStr) -> Option<usize> {
    let entry = |(rx, at): &Own| Entry {
        re: Pattern::Re(Arc::clone(rx)),
        at: *at,
    };
    let l: Vec<Entry> = l.iter().map(entry).collect();
    rc.with_re(|user, ses| user.first(ses, key, &l, t))
}

/// settings::prod_class of one text: the id of the first production class it matches.
pub fn prod_class(rc: &mut RunCtx, t: &PStr) -> Option<PStr> {
    prod_at(rc, t).map(|i| rc.prod.classes[i].id.clone())
}

/// The same id for a log row: one that is a list or an object stays that.
pub fn prod_class_row(rc: &mut RunCtx, t: &PStr) -> Option<Val> {
    let at = prod_at(rc, t)?;
    let c = &rc.prod.classes[at];
    Some(c.odd.clone().unwrap_or_else(|| Val::Str(c.id.clone())))
}

/// The place of the first production class a text matches.
fn prod_at(rc: &mut RunCtx, t: &PStr) -> Option<usize> {
    let (ship, places, l) = prod_places(&rc.prod, t);
    let hit = first_user(rc, "prod_patterns", &l, t).map(|k| places[k]);
    hit.or(ship)
}

/// settings::prod_class over skills::core::prod's classes ([`Prod::fall_back`]), for a run context that
/// Sctx::new has not made.
pub fn core_prod_class(rc: &mut RunCtx, t: &PStr) -> Option<PStr> {
    if rc.prod.classes.is_empty() {
        let mut own = Prod {
            allow: false,
            reads_invalid: false,
            classes: Vec::new(),
            invalid: Vec::new(),
            unsupported: Vec::new(),
            spec_unsupported: false,
        };
        own.fall_back();
        return own
            .classes
            .iter()
            .find(|c| hits(&c.rx, t))
            .map(|c| c.id.clone());
    }
    prod_class(rc, t)
}

/// The place of the first shipped class a text matches, and the user's classes listed before it: their
/// places, and their patterns with the places in the setting.
pub(super) fn prod_places(p: &Prod, t: &PStr) -> (Option<usize>, Vec<usize>, Vec<Own>) {
    let c = &p.classes;
    let ship = c.iter().position(|c| c.user.is_none() && hits(&c.rx, t));
    let before = c.iter().enumerate().take(ship.unwrap_or(c.len()));
    let user = before.filter_map(|(i, c)| Some((i, (Arc::clone(&c.rx), c.user?))));
    let (places, l) = user.unzip();
    (ship, places, l)
}

/// settings::protected_user: the place of the first entry of protected_branches that names the branch.
pub fn protected_user(rc: &mut RunCtx, name: &PStr) -> Option<usize> {
    let own = std::mem::take(&mut rc.protected);
    let hit = protected_by(rc, &own, name);
    rc.protected = own;
    hit
}

/// `protected_user` of another reading of the setting (the watcher's, on bytes).
pub fn protected_by(rc: &mut RunCtx, own: &Protected, name: &PStr) -> Option<usize> {
    if name.b.is_empty() {
        return None;
    }
    let n = util::lc(name);
    let g = &own.globs;
    let own = g.iter().position(|g| g.linear && hits(&g.rx, &n));
    // an entry kept as the plain translation, listed before that one, runs with the time bound
    let before = g[..own.unwrap_or(g.len())].iter().enumerate();
    let slow = before.filter(|(_, g)| !g.linear);
    let slow = slow.map(|(i, g)| (i, (Arc::clone(&g.rx), g.at)));
    let (places, l): (Vec<usize>, Vec<Own>) = slow.unzip();
    let hit = first_user(rc, "protected_branches", &l, &n).map(|k| places[k]);
    hit.or(own).map(|i| g[i].at)
}

/// settings::_branch_glob_ok.
pub(super) fn branch_glob_ok(g: &PStr) -> bool {
    let b = &g.b[..];
    let has = |lit: &[u8]| b.windows(lit.len()).any(|w| w == lit);
    let bad = |c: &u8| {
        *c <= 0x20
            || *c == 0x7f
            || matches!(
                c,
                b'~' | b'^' | b':' | b'[' | b']' | b'\\' | b'(' | b')' | b'{' | b'}' | b'|' | b'$'
            )
    };
    !(b.is_empty()
        || b == b"@"
        || util::length(g) > PATTERN_MAX
        || matches!(b[0], b'!' | b'/' | b'-')
        || b.ends_with(b"/")
        || b.ends_with(b".")
        || b.ends_with(b".lock")
        || has(b"..")
        || has(b"//")
        || has(b"@{")
        || b.iter().any(bad)
        || b.split(|&c| c == b'/').any(|p| p.starts_with(b".")))
}
