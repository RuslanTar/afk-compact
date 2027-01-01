//! gsd: the GSD position and the active driver of one session (plugin/helper/lib/gsd.pm, whose header
//! says what counts as GSD work and when a driver is active). Read-only but for its own cache.
//!
//! - this file: the names and patterns, the readers of arguments and of Bash commands, and the Perl
//!   operators over decoded JSON that the other two share;
//! - `scan`: the transcript's rows, the driver's state, `scan`;
//! - `background`: the work that runs on after a turn;
//! - `blocks`: the patterns that read an opening mark again, matched by hand;
//! - `state`: STATE.md, `session` and its lines.
//!
//! The scan's state is a decoded JSON object ([`Val`]), as Perl's `$st` is a hash: it is written to
//! `gsd-scan.json` as it stands and both helpers read the file the other one wrote. An undef value is
//! a null there, a key that is not set is absent.
//!
//! Differences from Perl, accepted: a cached state of another shape than the one written here (a damaged
//! file) is never read: the session is `unread`, as it is where Perl's scan dies on it. Where Perl reads
//! on past such a value, this says less, never more.
//! The ids that a resumed
//! session or a too long row closes at once get their order numbers in the order they are kept, where
//! Perl's hash order gives them at random.

use super::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::{OsKind, fs, is_absolute};
use crate::rx::{Flags, Groups, Hay, Rx};
use crate::skills::prune_paths::{own_name, plain};
use std::cell::Cell;
use std::collections::BTreeMap;

pub mod background;
mod blocks;
pub mod scan;
pub mod state;
pub(crate) mod testgsd;

pub use scan::SCAN_MS;
pub use state::{Ask, Session, session};

// ------------------------------------------------------------------ Perl's operators

/// A pattern of this module, compiled once.
macro_rules! rx {
    ($src:expr) => {
        crate::corelib::gsd::rx!($src, "")
    };
    ($src:expr, $flags:expr) => {{
        static RX: std::sync::OnceLock<crate::rx::Rx> = std::sync::OnceLock::new();
        RX.get_or_init(|| crate::corelib::gsd::pattern($src.as_ref(), $flags))
    }};
}

/// Perl's `index($bytes, 'literal') >= 0`.
macro_rules! has {
    ($hay:expr, $lit:expr) => {{
        static RE: std::sync::OnceLock<regex::bytes::Regex> = std::sync::OnceLock::new();
        RE.get_or_init(|| regex::bytes::Regex::new(&regex::escape($lit)).expect("a literal"))
            .is_match($hay)
    }};
}

/// Perl's `.` over strings of either kind.
macro_rules! cat {
    ($($part:expr),+ $(,)?) => {
        crate::corelib::util::cat(&[$(&crate::corelib::gsd::Part::part(&$part)),+])
    };
}

pub(crate) use {cat, has, rx};

pub(crate) fn pattern(src: &str, flags: &str) -> Rx {
    let flags = Flags::parse(flags).expect("modifiers");
    Rx::new(&lit(src), flags).unwrap_or_else(|e| panic!("{src}: {}", e.message()))
}

/// A string literal under `use utf8`: characters when it holds one beyond ASCII.
pub(crate) fn lit(s: &str) -> PStr {
    if s.is_ascii() {
        PStr::ascii(s)
    } else {
        PStr::chars(s)
    }
}

/// What `cat!` joins.
pub(crate) trait Part {
    fn part(&self) -> PStr;
}

impl Part for str {
    fn part(&self) -> PStr {
        lit(self)
    }
}

impl Part for String {
    fn part(&self) -> PStr {
        lit(self)
    }
}

impl Part for PStr {
    fn part(&self) -> PStr {
        self.clone()
    }
}

impl Part for Val {
    fn part(&self) -> PStr {
        self.text()
    }
}

impl<T: Part + ?Sized> Part for &T {
    fn part(&self) -> PStr {
        (**self).part()
    }
}

/// Perl's `join`, its separator a literal under `use utf8`.
pub(crate) fn join(sep: &str, parts: &[PStr]) -> PStr {
    let sep = lit(sep);
    let all: Vec<&PStr> = parts.iter().flat_map(|p| [&sep, p]).skip(1).collect();
    util::cat(&all)
}

static NULL: Val = Val::Null;

/// Perl's reading of a decoded value; undef is `Val::Null`, a key that is not there too.
pub(crate) trait Hash {
    fn at(&self, k: &str) -> &Val;
    fn at_key(&self, k: &PStr) -> &Val;
    fn set(&mut self, k: &str, v: Val);
    fn set_key(&mut self, k: &PStr, v: Val);
    /// `delete $h->{k}`.
    fn del(&mut self, k: &str) -> Val;
    fn del_key(&mut self, k: &PStr) -> Val;
    /// The value itself to change; made an empty hash when it is none.
    fn hash(&mut self, k: &str) -> &mut Val;
    fn entries(&self) -> &[(PStr, Val)];
    fn items(&self) -> &[Val];
    fn is_hash(&self) -> bool;
    fn on(&self) -> bool;
    fn defined(&self) -> bool;
    /// `defined $v && !ref $v`.
    fn plain(&self) -> Option<PStr>;
    /// `($v // '') . ''`; a list or an object is a text no literal equals.
    fn text(&self) -> PStr;
    /// `($v // '') eq 'literal'`.
    fn is(&self, l: &str) -> bool;
    fn num(&self) -> Option<f64>;
}

impl Hash for Val {
    fn at(&self, k: &str) -> &Val {
        self.get(k).unwrap_or(&NULL)
    }

    fn at_key(&self, k: &PStr) -> &Val {
        let found = self.entries().iter().rev().find(|(n, _)| util::eq(n, k));
        found.map_or(&NULL, |(_, v)| v)
    }

    fn set(&mut self, k: &str, v: Val) {
        self.set_key(&PStr::ascii(k), v);
    }

    fn set_key(&mut self, k: &PStr, v: Val) {
        if !self.is_hash() {
            *self = Val::Map(Vec::new());
        }
        if let Val::Map(kv) = self {
            kv.retain(|(n, _)| !util::eq(n, k));
            kv.push((k.clone(), v));
        }
    }

    fn del(&mut self, k: &str) -> Val {
        self.del_key(&PStr::ascii(k))
    }

    fn del_key(&mut self, k: &PStr) -> Val {
        let old = self.at_key(k).clone();
        if let Val::Map(kv) = self {
            kv.retain(|(n, _)| !util::eq(n, k));
        }
        old
    }

    fn hash(&mut self, k: &str) -> &mut Val {
        if !self.at(k).is_hash() {
            self.set(k, Val::Map(Vec::new()));
        }
        let Val::Map(kv) = self else {
            unreachable!("set makes it a hash")
        };
        let found = kv.iter_mut().rev().find(|(n, _)| util::is(n, k));
        &mut found.expect("set above").1
    }

    fn entries(&self) -> &[(PStr, Val)] {
        match self {
            Val::Map(kv) => kv,
            _ => &[],
        }
    }

    fn items(&self) -> &[Val] {
        match self {
            Val::Arr(l) => l,
            _ => &[],
        }
    }

    fn is_hash(&self) -> bool {
        util::is_hash(self)
    }

    fn on(&self) -> bool {
        super::queue::truthy(self)
    }

    fn defined(&self) -> bool {
        !matches!(self, Val::Null)
    }

    fn plain(&self) -> Option<PStr> {
        util::plain(self)
    }

    fn text(&self) -> PStr {
        match self {
            Val::Null => PStr::ascii(""),
            Val::Arr(_) => PStr::ascii("ARRAY(0x0)"),
            Val::Map(_) | Val::Obj(_) => PStr::ascii("HASH(0x0)"),
            v => util::scalar(v).unwrap_or_else(|| PStr::ascii("")),
        }
    }

    fn is(&self, l: &str) -> bool {
        match self {
            Val::Str(p) => util::is(p, l),
            v => util::is(&v.text(), l),
        }
    }

    fn num(&self) -> Option<f64> {
        match self {
            Val::Null => None,
            Val::Num(Num::Iv(n)) => Some(*n as f64),
            Val::Num(Num::Uv(n)) => Some(*n as f64),
            Val::Num(Num::Nv(n)) => Some(*n),
            v => Some(util::number_of(Some(v))),
        }
    }
}

/// Perl's die text of a value used as a reference to something it is not.
fn no_ref(v: &Val, what: &str) -> String {
    let article = if what == "ARRAY" { "an" } else { "a" };
    match v {
        Val::Str(_) | Val::NumStr(_) | Val::Num(_) | Val::Null => {
            let t = v.text();
            let more = if util::length(&t) > 32 { "..." } else { "" };
            let t = util::head(&t, 32);
            let t = String::from_utf8_lossy(&t.b);
            format!(
                "Can't use string (\"{t}\"{more}) as {article} {what} ref while \"strict refs\" in use"
            )
        }
        _ => format!("Not {article} {what} reference"),
    }
}

/// `@{ $v || [] }`: a value of another kind ends the call, as under `use strict`.
pub(crate) fn list_of(v: &Val) -> Result<&[Val], String> {
    match v {
        Val::Arr(l) => Ok(l),
        v if !v.on() => Ok(&[]),
        v => Err(no_ref(v, "ARRAY")),
    }
}

/// `$v->{..}` of a list's entry: undef becomes an empty hash, a value of another kind ends the call.
pub(crate) fn object(v: &Val) -> Result<&Val, String> {
    if v.is_hash() || !v.defined() {
        Ok(v)
    } else {
        Err(no_ref(v, "HASH"))
    }
}

pub(crate) fn map(kv: Vec<(&str, Val)>) -> Val {
    jsonc::map(kv)
}

pub(crate) fn int(n: i64) -> Val {
    Val::Num(Num::Iv(n))
}

/// A time or another number, undef as null.
pub(crate) fn number(n: Option<f64>) -> Val {
    n.map_or(Val::Null, |n| Val::Num(jsonc::nv_add_zero(n)))
}

pub(crate) fn string(s: Option<PStr>) -> Val {
    s.map_or(Val::Null, Val::Str)
}

/// A match and the string it is in.
pub(crate) struct Caps<'a> {
    s: &'a PStr,
    g: Groups,
}

impl Caps<'_> {
    pub fn get(&self, i: usize) -> Option<PStr> {
        let (from, to) = (*self.g.get(i)?)?;
        Some(slice(self.s, from, to))
    }

    /// `$i // ''`.
    pub fn text(&self, i: usize) -> PStr {
        self.get(i).unwrap_or_else(|| slice(self.s, 0, 0))
    }

    /// The body of [`quoted`], whose groups begin at `i`.
    pub fn body(&self, i: usize) -> Option<PStr> {
        (i..i + 3).find_map(|k| self.get(k))
    }

    /// Where the whole match ends.
    pub fn end(&self) -> usize {
        self.g[0].map_or(0, |(_, e)| e)
    }

    fn start(&self) -> usize {
        self.g[0].map_or(0, |(s, _)| s)
    }
}

pub(crate) fn slice(s: &PStr, from: usize, to: usize) -> PStr {
    PStr {
        b: s.b[from..to].to_vec(),
        utf8: s.utf8,
    }
}

thread_local! {
    static GAVE_UP: Cell<bool> = const { Cell::new(false) };
}

/// Whether a match since the last call could not be told: an engine at its limit. Then nothing that was read
/// counts, and the session is `unread`.
pub(crate) fn gave_up() -> bool {
    GAVE_UP.replace(false)
}

/// The answer of an engine; none, and noted ([`gave_up`]), when it gave up.
fn told<T: Default>(r: Result<T, crate::rx::RxErr>) -> T {
    r.unwrap_or_else(|_| {
        GAVE_UP.set(true);
        T::default()
    })
}

/// A match that comes to its limit.
#[cfg(test)]
pub(crate) fn limit() {
    told::<Option<Groups>>(Err(crate::rx::RxErr::Limit("x".into())));
}

/// `$s =~ /re/` with its groups.
pub(crate) fn caps<'a>(re: &Rx, s: &'a PStr) -> Option<Caps<'a>> {
    let g = told(re.captures_at(&Hay::new(s), 0))?;
    Some(Caps { s, g })
}

pub(crate) fn hit(re: &Rx, s: &PStr) -> bool {
    told(re.is_match(&Hay::new(s)))
}

/// Every match of `/re/g`.
pub(crate) fn every<'a>(re: &Rx, s: &'a PStr) -> Vec<Caps<'a>> {
    caps_of(s, told(re.all(&Hay::new(s))))
}

fn caps_of(s: &PStr, l: Vec<Groups>) -> Vec<Caps<'_>> {
    l.into_iter().map(|g| Caps { s, g }).collect()
}

/// `s/re/.../g` (once: without the g), and how many it took.
pub(crate) fn replace(
    re: &Rx,
    s: &PStr,
    once: bool,
    with: impl Fn(&Caps) -> PStr,
) -> (PStr, usize) {
    let l = if once {
        caps(re, s).into_iter().collect()
    } else {
        every(re, s)
    };
    (put(s, &l, with), l.len())
}

/// The text with each match replaced.
fn put(s: &PStr, l: &[Caps], with: impl Fn(&Caps) -> PStr) -> PStr {
    let mut out = Vec::new();
    let mut from = 0;
    for c in l {
        out.extend([slice(s, from, c.start()), with(c)]);
        from = c.end();
    }
    out.push(slice(s, from, s.b.len()));
    util::cat(&out.iter().collect::<Vec<_>>())
}

/// `s/re//` once.
pub(crate) fn cut_first(re: &Rx, s: &PStr) -> PStr {
    replace(re, s, true, |_| PStr::ascii("")).0
}

/// `s/\s+/ /g`.
pub(crate) fn squeeze(s: &PStr) -> PStr {
    let mut b = Vec::with_capacity(s.b.len());
    let mut gap = false;
    for cp in s.code_points() {
        if util::space(cp, s.utf8) {
            if !gap {
                b.push(b' ');
            }
            gap = true;
        } else {
            gap = false;
            if s.utf8 {
                jsonc::push_utf8(&mut b, cp);
            } else {
                b.push(cp as u8);
            }
        }
    }
    PStr { b, utf8: s.utf8 }
}

/// `s/\s+/ /g; s/\A | \z//g`.
pub(crate) fn one_line(s: &PStr) -> PStr {
    let mut s = squeeze(s);
    if s.b.first() == Some(&b' ') {
        s.b.remove(0);
    }
    if s.b.last() == Some(&b' ') {
        s.b.pop();
    }
    s
}

/// The words of `split /\s+/` that are not empty.
fn split_blanks(s: &PStr) -> Vec<PStr> {
    let s = one_line(s);
    let l = s.b.split(|c| *c == b' ').filter(|w| !w.is_empty());
    let one = |w: &[u8]| PStr {
        b: w.to_vec(),
        utf8: s.utf8,
    };
    l.map(one).collect()
}

/// `s/\A(['"])(.*)\1\z/$2/` of a text of one line.
fn unquoted(s: PStr) -> PStr {
    match s.b.as_slice() {
        [q @ (b'"' | b'\''), .., e] if q == e => slice(&s, 1, s.b.len() - 1),
        _ => s,
    }
}

// ------------------------------------------------------------------ names

/// The listed loops.
const DRIVERS: &[&str] = &[
    "gsd-autonomous",
    "gsd-execute-phase",
    "gsd-manager",
    "superpowers:executing-plans",
    "superpowers:subagent-driven-development",
];
/// A listed loop that runs one phase.
const STEP: &[&str] = &["gsd-execute-phase"];
/// Listed loops that run no other loop.
const LEAF: &[&str] = &[
    "gsd-execute-phase",
    "superpowers:executing-plans",
    "superpowers:subagent-driven-development",
];
/// gsd-tools runs that only read planning state.
const READ_VERB: &[&str] = &[
    "state",
    "state.load",
    "state.get",
    "state.json",
    "state.snapshot",
    "roadmap.analyze",
    "roadmap.get-phase",
    "phase.next",
    "frontmatter.get",
];
const READ_BASE: &[&str] = &[
    "init",
    "progress",
    "stats",
    "state-snapshot",
    "find-phase",
    "phase-plan-index",
    "list-todos",
    "list-seeds",
    "history-digest",
    "summary-extract",
    "verify",
    "verify-summary",
    "verification",
    "validate",
    "audit-uat",
    "audit-open",
];
/// Status commands that only look at a workstream.
const LOOK: &[&str] = &["gsd-progress", "gsd-stats"];
/// Skills that close a loop's work.
const FINISH: &[&str] = &[
    "superpowers:finishing-a-development-branch",
    "gsd-complete-milestone",
];
/// GSD commands that show or resume the position and change no work.
const STATUS: &[&str] = &[
    "gsd-progress",
    "gsd-resume-work",
    "gsd-workstreams",
    "gsd-stats",
];
const NOT_WORK: &[&str] = &[
    "gsd-help",
    "gsd-settings",
    "gsd-config",
    "gsd-update",
    "gsd-health",
];
/// Claude Code's own commands.
const BUILTIN: &[&str] = &[
    "clear",
    "compact",
    "loop",
    "goal",
    "model",
    "effort",
    "resume",
    "config",
    "help",
    "exit",
    "quit",
    "context",
    "cost",
    "status",
    "memory",
    "init",
    "review",
    "login",
    "logout",
    "permissions",
    "hooks",
    "agents",
    "mcp",
    "plugin",
    "plugins",
    "doctor",
    "add-dir",
    "export",
    "rewind",
    "fork",
    "btw",
    "usage",
];
/// Those of them that start a turn of the model's when typed.
const TURN_BUILTIN: &[&str] = &["loop", "goal", "review", "init", "resume", "rewind", "fork"];
/// gsd-tools verbs that read or change planning state.
const STATE_VERB: &[&str] = &[
    "state",
    "state-snapshot",
    "init",
    "roadmap",
    "phase",
    "phases",
    "phase-plan-index",
    "find-phase",
    "commit",
    "commit-to-subrepo",
    "verify",
    "verify-summary",
    "verification",
    "validate",
    "progress",
    "milestone",
    "requirements",
    "summary-extract",
    "todo",
    "list-todos",
    "uat",
    "audit-uat",
    "audit-open",
    "history-digest",
    "frontmatter",
    "scaffold",
    "template",
    "planning",
    "quick-tasks-append",
    "stats",
    "task",
    "user-story",
    "learnings",
    "list-seeds",
    "gap-analysis",
    "workstream",
];
const EDIT: &[&str] = &["Edit", "Write", "MultiEdit", "NotebookEdit"];

/// `$SET{$name}`.
fn among(set: &[&str], name: &PStr) -> bool {
    set.iter().any(|n| util::is(name, n))
}

/// Longer arguments are not shown.
const ARGS_MAX: usize = 100;

const WS: &str = "[A-Za-z0-9][A-Za-z0-9._-]{0,63}";
/// A GSD phase number (3, 03, 2.1, 12A).
const PH: &str = r"[0-9]+[A-Za-z]?(?:\.[0-9]+)*";
/// An absolute folder in an argument.
const FOLDER: &str = if cfg!(windows) {
    // by its drive or a backslash too
    r#"(?:[A-Za-z]:)?[\\/][^'"\s;&|]+"#
} else {
    r#"/[^'"\s;&|]+"#
};
const PAUSE_FILE: &str = r"(?:HANDOFF\.json|\.continue-here)";

/// A plugin's name, its first `/` and `gsd:` read as Claude Code's command names are.
fn norm(n: &PStr) -> PStr {
    let mut n = util::lc(n);
    if n.b.first() == Some(&b'/') {
        n.b.remove(0);
    }
    if n.b.starts_with(b"gsd:") {
        n.b[3] = b'-';
    }
    n
}

/// `$name =~ /\A$WS\z/`.
fn is_ws(n: &PStr) -> bool {
    let rest = |c: &u8| c.is_ascii_alphanumeric() || b"._-".contains(c);
    n.b.first().is_some_and(u8::is_ascii_alphanumeric) && n.b.len() <= 64 && n.b.iter().all(rest)
}

/// `=~ $PLAIN_PATH`: an absolute path of plain characters.
fn plain_path(p: &PStr) -> bool {
    let ok = |c: &u8| c.is_ascii_alphanumeric() || b"._/@+-".contains(c);
    // (Windows: behind its drive)
    let b = match p.b.as_slice() {
        [d, b':', b @ ..] if cfg!(windows) && d.is_ascii_alphabetic() => b,
        b => b,
    };
    b.len() > 1 && b[0] == b'/' && b[1..].iter().all(ok)
}

/// A folder of a command's words; on Windows in this helper's form, Git Bash's `/c/x` too.
fn command_path(p: PStr) -> PStr {
    plain(&p, OsKind::HOST)
}

/// How much of the start is a phase number (`$PH` takes all it can).
fn phase_len(b: &[u8]) -> usize {
    let digits = |from: usize| b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let mut n = digits(0);
    if n == 0 {
        return 0;
    }
    n += usize::from(b.get(n).is_some_and(u8::is_ascii_alphabetic));
    while b.get(n) == Some(&b'.') && digits(n + 1) > 0 {
        n += 1 + digits(n + 1);
    }
    n
}

fn is_phase(b: &[u8]) -> bool {
    !b.is_empty() && phase_len(b) == b.len()
}

/// `s/\.+\z//` of a workstream's name.
fn wsn(w: Option<PStr>) -> Option<PStr> {
    let mut w = w?;
    while w.b.last() == Some(&b'.') {
        w.b.pop();
    }
    Some(w)
}

// ------------------------------------------------------------------ arguments

/// Arguments as shown in a re-enter command: one line, plain characters, at most [`ARGS_MAX`]; None
/// when they cannot be shown.
fn args(a: &Val) -> Option<PStr> {
    let Some(a) = a.plain() else {
        return Some(PStr::ascii(""));
    };
    let a = one_line(&a);
    let ok = |c: &u8| c.is_ascii_alphanumeric() || b" ._:/=,@+#%~-".contains(c);
    (a.b.len() <= ARGS_MAX && a.b.iter().all(ok)).then_some(a)
}

/// The parts of arguments that cannot be shown which a re-enter command keeps, and whether they hold
/// anything else.
fn keep(a: &Val) -> (PStr, bool) {
    const FLAGS: &[&str] = &["ws", "repo", "cwd", "from", "to", "only", "wave", "order"];
    let Some(a) = a.plain() else {
        return (PStr::ascii(""), false);
    };
    let t = split_blanks(&a);
    let mut kept: Vec<Vec<u8>> = Vec::new();
    let (mut more, mut phase) = (false, false);
    let mut i = 0;
    while i < t.len() {
        let w = unquoted(t[i].clone());
        i += 1;
        if util::is(&w, "resume") || util::is(&w, "(resume)") {
            kept.push(b"resume".to_vec());
            continue;
        }
        if plain_path(&w) {
            kept.push(w.b);
            continue;
        }
        if is_phase(&w.b) && !more && !phase {
            phase = true;
            kept.push(w.b);
            continue;
        }
        let flag = w.b.strip_prefix(b"--").and_then(|r| {
            let name = |k: &[u8]| FLAGS.iter().find(|f| f.as_bytes() == k).copied();
            match r.iter().position(|c| *c == b'=') {
                Some(at) if at + 1 < r.len() => Some((name(&r[..at])?, r[at + 1..].to_vec())),
                Some(_) => None,
                None => {
                    let k = name(r)?;
                    let v = t.get(i)?.b.clone();
                    i += 1;
                    Some((k, v))
                }
            }
        });
        let Some((k, v)) = flag else {
            more = true;
            continue;
        };
        let v = unquoted(PStr { b: v, utf8: a.utf8 });
        let ok = match k {
            "ws" => is_ws(&v),
            "repo" | "cwd" => plain_path(&v),
            "order" => v.b.split(|c| *c == b',').all(is_phase),
            _ => is_phase(&v.b),
        };
        if ok {
            kept.push([b"--", k.as_bytes(), b" ", &v.b].concat());
        } else {
            more = true;
        }
    }
    (PStr::bytes(&kept.join(&b' ')), more)
}

/// `(['"]?)(BODY)\1` without the backreference, which the engines can only go back for: the body in the one quote,
/// in the other, or in none. Three groups where Perl has two ([`Caps::body`]). The body begins with no quote.
fn quoted(body: &str) -> String {
    format!(r#"(?:'({body})'|"({body})"|({body}))"#)
}

/// The last phase a bounded gsd-autonomous run names (`--only N`, `--to N`).
fn last_phase(a: &Val) -> Option<PStr> {
    let re = rx!(format!(
        r"(?:\A|\s)--(only|to)(?:\s+|=){}(?![A-Za-z0-9._-])",
        quoted(PH)
    ));
    caps(re, &a.plain()?)?.body(2)
}

/// The workstream an invocation's arguments name.
fn ws_from_args(name: &PStr, a: &Val) -> Option<PStr> {
    let a = a.plain()?;
    let re = rx!(format!(
        r"(?:\A|\s)--ws(?:\s+|=){}(?![A-Za-z0-9._-])",
        quoted(WS)
    ));
    if let Some(c) = caps(re, &a) {
        return c.body(1);
    }
    if !util::is(name, "gsd-workstreams") {
        return None;
    }
    caps(rx!(format!(r"\A\s*(?:switch|resume)\s+({WS})")), &a)?.get(1)
}

/// The GSD root an invocation names: `--cwd`, `--repo` or `--project-dir` with an absolute path.
fn root_from_args(a: &Val) -> Option<PStr> {
    let re = rx!(format!(
        r"(?:\A|\s)--(cwd|repo|project-dir)(?:\s+|=){}",
        quoted(FOLDER)
    ));
    caps(re, &a.plain()?)?.body(2).map(command_path)
}

fn is_gsd_cmd(name: &PStr, a: &Val) -> bool {
    if among(NOT_WORK, name) {
        return false;
    }
    if util::is(name, "gsd-workstreams") {
        return a.defined() && hit(rx!(r"\A\s*(?:switch|resume)\s"), &a.text());
    }
    let rest = name.b.strip_prefix(b"gsd-");
    let first = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    rest.and_then(<[u8]>::first).is_some_and(first)
}

/// Whether two phase numbers are the same (leading zeros and a suffix's case aside).
fn same_phase(x: &PStr, y: &PStr) -> bool {
    let read = |s: &PStr| -> Vec<Option<(f64, Option<u8>)>> {
        let part = |p: &&[u8]| {
            let n = p.iter().take_while(|c| c.is_ascii_digit()).count();
            let num = std::str::from_utf8(&p[..n]).ok()?.parse().ok()?;
            match &p[n..] {
                [] => Some((num, None)),
                [l] if l.is_ascii_alphabetic() => Some((num, Some(l.to_ascii_uppercase()))),
                _ => None,
            }
        };
        util::split(&s.b, b'.').iter().map(part).collect()
    };
    let (x, y) = (read(x), read(y));
    x.len() == y.len()
        && x.iter().zip(&y).enumerate().all(|(i, (x, y))| {
            let (Some(x), Some(y)) = (x, y) else {
                return false;
            };
            x == y && (i == 0 || x.1.is_none())
        })
}

// ------------------------------------------------------------------ Bash commands

/// One gsd-tools run of a Bash command.
#[derive(Clone, Debug, PartialEq)]
pub struct BashCall {
    pub verb: PStr,
    /// The part after the verb's dot, else its first plain word.
    pub sub: Option<PStr>,
    /// The phase number it names first.
    pub n: Option<PStr>,
    pub ws: Option<PStr>,
    pub cwd: Option<PStr>,
}

impl BashCall {
    /// The verb up to its first dot.
    fn base(&self) -> PStr {
        let n = self.verb.b.iter().take_while(|c| **c != b'.').count();
        slice(&self.verb, 0, n)
    }

    fn sub_is(&self, l: &str) -> bool {
        self.sub.as_ref().map_or(l.is_empty(), |s| util::is(s, l))
    }

    /// Whether it only reads planning state.
    fn reads(&self) -> bool {
        let base = self.base();
        if among(READ_BASE, &base) {
            return true;
        }
        match &self.sub {
            Some(s) => among(READ_VERB, &cat!(base, ".", s)),
            None => among(READ_VERB, &base),
        }
    }

    /// Whether it begins new work (a phase begun).
    fn new_work(&self) -> bool {
        util::is(&self.base(), "state") && self.sub_is("begin-phase")
    }
}

/// Quoted text of a Bash command, blanked: a span that is only a gsd-tools path stays, and a
/// double-quoted one keeps its `$(..)` substitutions.
fn unquote(c: &PStr) -> PStr {
    let re = rx!(r#"("(?:[^"\\]|\\.)*"|'[^']*')"#, "s");
    let name = r#"[^"'\n|;&]*/gsd-tools(?:\.cjs)?"#;
    let tool = rx!(format!(r#"\A(?:"{name}"|'{name}')\z"#));
    let one = |m: &Caps| {
        let q = m.text(1);
        if hit(tool, &q) {
            return q;
        }
        if q.b[0] != b'"' {
            return PStr::ascii("Q");
        }
        let runs = every(rx!(r#"\$\(([^()"]*)\)"#), &q);
        let mut b = b"Q".to_vec();
        for r in &runs {
            b.extend([b" $(", &r.text(1).b[..], b")"].concat());
        }
        PStr { b, utf8: q.utf8 }
    };
    replace(re, c, false, one).0
}

/// gsd::bash_calls: the gsd-tools runs of one Bash command that read or change planning state.
pub fn bash_calls(c: &Val) -> Vec<BashCall> {
    let Some(c) = c.plain() else {
        return Vec::new();
    };
    if !has!(&c.b, "gsd-tools") && !has!(&c.b, "gsd_run") {
        return Vec::new();
    }
    let c = put(&c, &caps_of(&c, blocks::heredocs(&c)), |_| PStr::ascii(""));
    let c = unquote(&c);
    let at = r"(?:\A|[;&|\n(`]|\$\()[ \t]*(?:(?:[A-Za-z_][A-Za-z0-9_]*=[^\s;&|]*|env|command|exec|time)[ \t]+)*";
    let tool = concat!(
        r#"(?:gsd_run|gsd-tools(?:\.cjs)?|node[ \t]+(?:"[^"\n]*gsd-tools\.cjs"|'[^'\n]*gsd-tools\.cjs'|"#,
        r#"[^\s;&|]*gsd-tools\.cjs)|"[^"\n]*/gsd-tools(?:\.cjs)?"|[^\s;&|"'`]*/gsd-tools(?:\.cjs)?)"#
    );
    let run = rx!(format!(
        r"{at}{tool}[ \t]+(?:query[ \t]+)?([a-z][A-Za-z0-9._-]*)([^;&|\n]*)"
    ));
    every(run, &c)
        .iter()
        .filter_map(|m| bash_call(m.text(1), &m.text(2)))
        .collect()
}

fn blanks(b: &[u8]) -> usize {
    b.iter().take_while(|c| matches!(c, b' ' | b'\t')).count()
}

fn bash_call(verb: PStr, rest: &PStr) -> Option<BashCall> {
    let dot = verb.b.iter().position(|c| *c == b'.');
    let base = slice(&verb, 0, dot.unwrap_or(verb.b.len()));
    let sub = dot.map(|d| slice(&verb, d + 1, verb.b.len()));
    if !among(STATE_VERB, &base) {
        return None;
    }
    // the first word after blanks: `[a-z][a-z-]*`, and what follows it
    let gap = blanks(&rest.b);
    let is_word = |c: &&u8| c.is_ascii_lowercase() || **c == b'-';
    let len = rest.b[gap..].iter().take_while(is_word).count();
    let word = (gap > 0 && len > 0 && rest.b[gap] != b'-').then(|| slice(rest, gap, gap + len));
    let ends = |at: usize| matches!(rest.b.get(at), None | Some(b' ' | b'\t'));
    if util::is(&base, "workstream") {
        let w = sub.clone().or(word.clone()).unwrap_or(PStr::ascii(""));
        if ["", "list", "get"].iter().any(|n| util::is(&w, n)) {
            return None;
        }
    }
    let named = sub.is_some();
    let sub = sub.or(word.filter(|_| ends(gap + len)));
    let n = sub.as_ref().and_then(|_| {
        let from = if named { 0 } else { gap + len };
        let at = from + blanks(&rest.b[from..]);
        let n = phase_len(&rest.b[at..]);
        (at > from && n > 0 && ends(at + n)).then(|| slice(rest, at, at + n))
    });
    let ws = rx!(format!(
        r"(?:\A|\s)--ws(?:[ \t]+|=){}(?![A-Za-z0-9._-])",
        quoted(WS)
    ));
    let cwd = rx!(format!(r"(?:\A|\s)--cwd(?:[ \t]+|=){}", quoted(FOLDER)));
    Some(BashCall {
        verb,
        sub,
        n,
        ws: caps(ws, rest).and_then(|c| c.body(1)),
        cwd: caps(cwd, rest).and_then(|c| c.body(1)).map(command_path),
    })
}

/// Whether a Bash command writes or commits a pause's own files; never one that removes or moves one.
fn pause_write(c: &Val) -> bool {
    let Some(c) = c.plain() else {
        return false;
    };
    let gone = rx!(format!(
        r"(?:\A|[\s;&|(])(?:git[ \t]+)?(?:rm|mv)[ \t][^\n;&|]*{PAUSE_FILE}"
    ));
    let to = rx!(format!(
        r#"(?:>>?|\btee(?:[ \t]+-a)?)[ \t]*["']?[^\s;&|<>"']*{PAUSE_FILE}"#
    ));
    let commit = rx!(format!(r"\b(?:add|commit)\b[^\n]*{PAUSE_FILE}"));
    hit(rx!(PAUSE_FILE), &c) && !hit(gone, &c) && (hit(to, &c) || hit(commit, &c))
}

/// Whether a Bash command creates one of a pause's own files, of the driver's workstream or of none.
fn self_pause(c: &Val, dw: &Val) -> bool {
    if !pause_write(c) {
        return false;
    }
    let c = c.text();
    let u = put(&c, &caps_of(&c, blocks::heredocs(&c)), |m| {
        cat!("<<", m.text(2), m.text(3))
    });
    // quoted text blanked but a span that is only a path
    let quoted = rx!(r#"("(?:[^"\\]|\\.)*"|'[^']*')"#, "s");
    let path = rx!(r#"\A(?:"[^\s"'|;&<>`]*"|'[^\s"'|;&<>`]*')\z"#);
    let (u, _) = replace(quoted, &u, false, |m| {
        let q = m.text(1);
        if hit(path, &q) { q } else { PStr::ascii("Q") }
    });
    let to = rx!(concat!(
        r#"(?:(?<![>&0-9])>(?![>&])|\btee(?![ \t]+-a\b))[ \t]*["']?"#,
        r#"([^\s;&|<>"'`]*(?:HANDOFF\.json|\.continue-here[^\s;&|<>"'`]*))"#
    ));
    let Some(file) = caps(to, &u).and_then(|m| m.get(1)) else {
        return false;
    };
    let of = caps(rx!(format!("workstreams/({WS})/")), &file).and_then(|m| wsn(m.get(1)));
    !(dw.defined() && of.is_some_and(|w| !util::eq(&w, &dw.text())))
}

/// Whether a skill text's code runs gsd-tools: its fenced blocks, then its code spans.
fn runs_gsd(t: &PStr) -> bool {
    if !has!(&t.b, "gsd_run") && !has!(&t.b, "gsd-tools") {
        return false;
    }
    let blocks = caps_of(t, blocks::fences(t));
    let mut code: Vec<PStr> = blocks.iter().map(|m| m.text(2)).collect();
    let t = put(t, &blocks, |_| PStr::ascii(""));
    code.extend(every(rx!(r"`([^`\n]+)`"), &t).iter().map(|m| m.text(1)));
    code.into_iter()
        .any(|c| !bash_calls(&Val::Str(c)).is_empty())
}

/// Arguments of a chained skill: up to the line end or the next `and`/`then` connector.
fn chain_args(rest: &PStr) -> PStr {
    let line = rest.b.iter().take_while(|c| **c != b'\n').count();
    let rest = slice(rest, 0, line);
    let rest = cut_first(rx!(r"(?:\A|[ \t,;])(?:and|then)[ \t]+.*\z", "s"), &rest);
    let edges = rx!(r"\A[\s.,;:!?]+|[\s.,;:!?]+\z");
    replace(edges, &rest, false, |_| PStr::ascii("")).0
}

/// Whether an answer ends on a question to the user (its last line, or the line before a closing
/// block of options).
fn asks(t: &PStr) -> bool {
    let is_ask = |s: Option<&PStr>| {
        let re = rx!(r#"[?\x{FF1F}][*_~`"'\x{201D}\x{2019}\x{BB})\]\s]*\z"#);
        s.is_some_and(|s| hit(re, s))
    };
    let line = |l: &[u8]| PStr {
        b: l.to_vec(),
        utf8: t.utf8,
    };
    let lines = util::split(&t.b, b'\n').into_iter().map(line);
    let mut l: Vec<PStr> = lines.filter(util::has_nonspace).collect();
    if is_ask(l.last()) {
        return true;
    }
    let opt = rx!(
        r"\A(?:[-*+\x{2022}]|\(?(?:[0-9]{1,2}|[A-Za-z])[.)]|option\s+(?:[0-9]{1,2}|[A-Za-z])[.):])\s",
        "i"
    );
    let n = l.len();
    let mut list = false;
    while let Some(o) = l.last() {
        let o = util::trim(o);
        let plain = slice(&o, 0, 0);
        let marks = |c: &&u8| !b"*_~`".contains(c);
        let plain = PStr {
            b: o.b.iter().filter(marks).copied().collect(),
            ..plain
        };
        if hit(opt, &o) || hit(opt, &plain) {
            list = true;
        } else if util::length(&o) > 120 || is_ask(Some(&o)) {
            break;
        } else if blocks::choices(&o) {
            list = true;
        } else if !hit(rx!(r"\A(?:[0-9]{1,2}|[A-Za-z]):\s"), &plain)
            && !hit(rx!(r"\A(?:\*{1,3}|_{1,3}|~~|`)[^\s*_~`]"), &o)
        {
            break;
        }
        l.pop();
    }
    if !list && n - l.len() <= 1 {
        return false;
    }
    l.len() < n && l.last().is_some_and(|q| !hit(rx!(r"\A\s*#{1,6}\s"), q)) && is_ask(l.last())
}

// ------------------------------------------------------------------ folders

/// A folder of this very name: Windows opens `x` by `x.` too, and a name from a text often ends in a dot.
fn is_dir(p: &PStr) -> bool {
    fs::path(&p.b).is_dir() && own_name(&fs::basename(&p.b), OsKind::HOST)
}

/// gsd::_gsd_root: the folder holding .planning/ at or above dir; never past a repository's root,
/// nor into the home folder.
fn gsd_root(dir: Option<&PStr>) -> Option<PStr> {
    let dir = dir?;
    let mut dir = PStr {
        b: util::posix_form(&dir.b),
        utf8: dir.utf8,
    };
    if !is_absolute(&dir.b, OsKind::HOST) {
        return None;
    }
    let mut home = PStr::bytes(&fs::home());
    while home.b.last() == Some(&b'/') {
        home.b.pop();
    }
    for _ in 0..24 {
        if is_dir(&cat!(dir, "/.planning")) {
            return Some(dir);
        }
        let git = cat!(dir, "/.git");
        if fs::path(&git.b).exists() || dir.b.is_empty() || util::is(&dir, "/") {
            break;
        }
        if let Some(at) = dir.b.iter().rposition(|c| *c == b'/') {
            dir.b.truncate(at);
        }
        if dir.b.is_empty() {
            dir.b.push(b'/');
        }
        if !home.b.is_empty() && util::eq(&dir, &home) {
            break;
        }
    }
    None
}

/// The GSD root and the path under its .planning/ of an edited file, both in this platform's form;
/// None for a file elsewhere. Perl under MSYS has a drive's root as `/c`, here it is `C:`.
fn planning_file(p: PStr, cwd: Option<PStr>, os: OsKind) -> Option<(PStr, PStr)> {
    let native = |p: PStr| PStr {
        b: util::root_form_for(&p.b, os).unwrap_or(p.b),
        utf8: p.utf8,
    };
    let mut p = native(p);
    if !has!(&p.b, ".planning/") {
        return None;
    }
    if let Some(base) = cwd.filter(|_| !is_absolute(&p.b, os)) {
        p = cat!(native(base), "/", p);
    }
    let split = match os {
        OsKind::Unix => rx!(r"\A(/.*?)/\.planning/(.+)\z"),
        OsKind::Windows => rx!(r"\A((?:/|[A-Za-z]:).*?)/\.planning/(.+)\z"),
    };
    let m = caps(split, &p)?;
    Some((m.text(1), m.text(2)))
}

/// The workstream folder of `name` under the GSD root at or above dir (a trailing dot of prose
/// dropped): the root and the name.
fn ws_dir(dir: &PStr, name: &PStr) -> Option<(PStr, PStr)> {
    let r = gsd_root(Some(dir))?;
    let short = wsn(Some(name.clone())).filter(|s| !s.b.is_empty() && s.b.len() < name.b.len());
    let there = |n: &PStr| !util::is(n, "none") && is_dir(&cat!(r, "/.planning/workstreams/", n));
    let n = [Some(name.clone()), short]
        .into_iter()
        .flatten()
        .find(there)?;
    Some((r, n))
}

/// gsd::transcript_path: this session's main transcript: the given file, else `<sid>.jsonl` in the
/// project folder of one of the dirs, else in the one project folder that holds it. (Perl asks the
/// hook's payload in between, which no command has.)
pub fn transcript_path(
    sid: Option<&[u8]>,
    given: Option<&[u8]>,
    dirs: &[Option<&[u8]>],
) -> Option<Vec<u8>> {
    let is_file = |p: &[u8]| fs::path(p).is_file();
    if let Some(g) = given.filter(|g| !g.is_empty() && is_file(g)) {
        return Some(g.to_vec());
    }
    let sid = sid.filter(|s| {
        let rest = |c: &u8| c.is_ascii_alphanumeric() || b"._-".contains(c);
        s.first().is_some_and(u8::is_ascii_alphanumeric) && s.len() <= 128 && s.iter().all(rest)
    })?;
    let cfg = util::env("CLAUDE_CONFIG_DIR").filter(|c| !c.is_empty());
    let cfg = cfg.unwrap_or_else(|| util::join(&[&fs::home(), b"/.claude"]));
    let at = |slug: &[u8]| util::join(&[&cfg, b"/projects/", slug, b"/", sid, b".jsonl"]);
    let given = dirs.iter().flatten().filter(|d| !d.is_empty());
    for d in given
        .flat_map(|d| [Some(d.to_vec()), fs::real_path(d)])
        .flatten()
    {
        let dash = |c: &u8| if c.is_ascii_alphanumeric() { *c } else { b'-' };
        let p = at(&d.iter().map(dash).collect::<Vec<u8>>());
        if is_file(&p) {
            return Some(p);
        }
    }
    let all = util::list_dir(&util::join(&[&cfg, b"/projects"]));
    let mut hits = all.iter().map(|n| at(n)).filter(|p| is_file(p));
    let one = hits.next()?;
    hits.next().is_none().then_some(one)
}

/// A set of loop names, by Perl's key order.
pub type Names = BTreeMap<Vec<u8>, PStr>;

/// gsd::driver_names: the listed loops and the user's `driver_skills`.
pub fn driver_names(setting: &Val) -> Names {
    let user = super::settings_rules::list(setting);
    let all = DRIVERS.iter().map(|d| PStr::ascii(d));
    all.chain(user.iter().map(norm))
        .map(|n| (n.key_form().into_owned(), n))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path in a command's words, and a workstream named before a full stop.
    #[cfg(windows)]
    #[test]
    fn command_words_on_windows() {
        let d = crate::testkit::fresh_dir("gsd-words").unwrap();
        std::fs::create_dir_all(d.join("workstream-b")).unwrap();
        let at = |n: &str| {
            let p = fs::os_text(d.join(n).as_os_str());
            is_dir(&PStr::bytes(&crate::plat::output_form(&p, OsKind::HOST)))
        };
        assert_eq!((at("workstream-b"), at("workstream-b.")), (true, false));
        std::fs::remove_dir_all(&d).unwrap();
        for w in [
            r"--cwd C:\work\repo",
            "--cwd=C:/work/repo",
            "--cwd '/c/work/repo'",
            r#"--project-dir "C:\work\repo""#,
            r"--cwd 'c:\work\repo'",
            "--repo c:/work/repo",
        ] {
            let got = root_from_args(&Val::Str(PStr::ascii(w)));
            assert_eq!(
                got.map(|p| p.b).as_deref(),
                Some(&b"C:/work/repo"[..]),
                "{w}"
            );
        }
        // (quoted text of a Bash command is blanked before, as in Perl)
        let found = Some(&b"C:/work/repo"[..]);
        for (w, want) in [
            (r"C:\work\repo", found),
            ("c:/work/repo", found),
            ("/c/work/repo", found),
            (r#""C:\work\repo""#, None),
            ("'/c/work/repo'", None),
        ] {
            let c = PStr::ascii(&format!("gsd_run query state.load --ws x --cwd {w}"));
            let got = bash_calls(&Val::Str(c));
            let cwd = got.first().and_then(|c| c.cwd.clone()).map(|p| p.b);
            assert_eq!(cwd.as_deref(), want, "{w}");
        }
        for (p, want) in [
            ("C:/a/b", true),
            ("/a/b", true),
            ("C:/a b", false),
            ("C:a", false),
            ("C:", false),
        ] {
            assert_eq!(plain_path(&PStr::ascii(p)), want, "{p}");
        }
    }

    #[test]
    fn a_planning_file_under_windows_rules() {
        let f = |p: &str, cwd: &str, os| {
            let r = planning_file(PStr::ascii(p), Some(PStr::ascii(cwd)), os);
            let s = |p: PStr| String::from_utf8(p.b).unwrap();
            r.map(|(root, rel)| (s(root), s(rel)))
        };
        let is = |root: &str, rel: &str| Some((root.to_string(), rel.to_string()));
        let w = |p: &str| f(p, r"C:\work", OsKind::Windows);
        let handoff = is("C:/work", "HANDOFF.json");
        assert_eq!(w(r"C:\work\.planning\HANDOFF.json"), handoff);
        assert_eq!(w("c:/work/.planning/HANDOFF.json"), handoff);
        assert_eq!(w(".planning/HANDOFF.json"), handoff);
        assert_eq!(w(r"C:\.planning\STATE.md"), is("C:", "STATE.md"));
        let deep = w(r"D:\a b\.planning\workstreams\x\STATE.md");
        assert_eq!(deep, is("D:/a b", "workstreams/x/STATE.md"));
        // as in Perl, a relative path with backslashes is not read in drive form
        assert_eq!(w(r".planning\HANDOFF.json"), None);
        assert_eq!(w(r"C:\work\HANDOFF.json"), None);
        let u = |p: &str| f(p, "/w", OsKind::Unix);
        assert_eq!(u("/w/.planning/STATE.md"), is("/w", "STATE.md"));
        assert_eq!(u(".planning/STATE.md"), is("/w", "STATE.md"));
        assert_eq!(u(r"C:\work\.planning\HANDOFF.json"), None);
    }

    #[test]
    fn a_value_of_the_wrong_kind_dies_as_in_perl() {
        let long = jsonc::s(&"y".repeat(40));
        let e = list_of(&long).unwrap_err();
        assert!(e.contains(&format!("(\"{}\"...)", "y".repeat(32))), "{e}");
        assert_eq!(object(&int(5)).unwrap_err().find("as a HASH ref"), Some(23));
    }
}
