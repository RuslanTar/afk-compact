//! settings_write: the plugin's one writer of the user's settings file (plugin/helper/lib/
//! settings_write.pm, whose header has the rules, and settings_reset.pm). [`plan`] checks every request
//! and refuses the whole plan on any refusal; [`apply`] edits the text (settings_edit.rs), reads it back
//! as the old settings with exactly those changes, writes a backup, compares the file once more and
//! renames the new text over it.
//!
//! What it never does: write a consent key, loosen a protective one, write a file another program
//! changed, one with a second name (a hard link), or one that is not the user's own
//! ~/.claude/settings.json (`plat::fs::account_home`; no account home: every write is refused,
//! `home-foreign`). A link count that cannot be read counts as two.
//!
//! A pattern this helper cannot judge is no refusal: [`plan`] answers `Err(Stop::Perl)` before anything
//! is written, and Perl takes the call.

use super::cachestate::{self, float};
use super::ctx::Ctx;
use super::settings::{Class, KEYS, Key, Resolved, Rule, key, resolve};
use super::settings_edit::{self as text, Edit, Refusal};
use super::settings_read::{coerce, limits, switch_read, unset};
use super::settings_rules::{
    ENTRIES_MAX, PATTERN_MAX, Pat, Unsupported, branch_glob_ok, list, pattern_ok, semicolons,
};
use super::settings_source::{Kind, config_dir, inline_key, load_source, of_plugin};
use super::settings_view::{
    State, Text, clamped_keys, commas, config_key_info, default_number, form, is_ref, line,
    manifest_default, named, show_value, text_of, write_refused,
};
use super::spec::Spec;
use super::util;
use crate::args::Stop;
use crate::jsonc::{self, PStr, Val, fmt_num};
use crate::plat::{OsKind, fs};
use crate::rx::{Flags, Reads, Rx, RxErr};
use crate::{exit, seams, sha, timefmt};
use std::collections::BTreeSet;
use std::io::Write;

/// $VALUE_MAX: bytes of one value.
const VALUE_MAX: usize = 4096;
/// $NUM_MAX: larger numbers print as 1e+15, which the plugin does not read.
const NUM_MAX: f64 = 1e15;

const NO_PATTERN: &str =
    "not a pattern the plugin runs (at most 200 characters, compiling, no code or verb groups)";

/// What a caller asks for.
#[derive(Clone, Debug)]
pub struct Request {
    pub key: &'static Key,
    pub ask: Ask,
}

#[derive(Clone, Debug)]
pub enum Ask {
    Set(PStr),
    Remove,
}

/// A value that passed: as JSON data and as its text.
#[derive(Clone, Debug)]
pub struct Value {
    pub data: Val,
    pub json: Vec<u8>,
}

/// check_value's answer.
enum Checked {
    /// An empty value: the default.
    Unset,
    Value(Value),
    /// Why it is not taken.
    Bad(String),
}

/// One change the plan makes; `old` and `new` as they are shown, never a pattern's or a list's text.
#[derive(Clone, Debug)]
pub struct Change {
    pub key: &'static Key,
    /// None: the member is removed.
    pub set: Option<Value>,
    pub old: PStr,
    pub new: PStr,
    /// The saved value.
    pub raw: Option<Val>,
}

/// Why a plan is refused.
#[derive(Clone, Debug)]
pub enum Why {
    /// The file, or how the plugin is loaded: a word of cmd/settings.pl's %REFUSED.
    File(&'static str),
    Twice(PStr),
    /// A key: consent keys with the value given (when it is one) or why it is none.
    Consent {
        key: &'static Key,
        value: Option<Val>,
        detail: Option<String>,
    },
    Invalid {
        key: &'static Key,
        detail: String,
    },
    Loosen {
        key: &'static Key,
        detail: String,
    },
}

/// A request that changes nothing.
#[derive(Clone, Copy, Debug)]
pub struct Same {
    pub key: &'static Key,
    /// It is not saved; else it is saved as asked.
    pub not_saved: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Refused,
    Nothing,
    Ok,
}

/// plan's answer.
pub struct Plan {
    pub verdict: Verdict,
    pub refusals: Vec<Why>,
    pub changes: Vec<Change>,
    pub same: Vec<Same>,
    file: Vec<u8>,
    raw: Option<Vec<u8>>,
    pub sha: String,
    /// The plugin's key in pluginConfigs, and whether the file has it (else it is a new entry).
    pub ckey: Option<(PStr, bool)>,
    doc: Val,
    /// The plugin has saved options.
    pub any_saved: bool,
}

impl Plan {
    /// There is a settings file.
    pub fn file_there(&self) -> bool {
        self.raw.is_some()
    }

    fn refuse(mut self, why: Why) -> Plan {
        self.verdict = Verdict::Refused;
        self.refusals = vec![why];
        self
    }
}

fn is_consent(k: &Key) -> bool {
    matches!(k.rule, Rule::FileOnly { .. })
}

/// `pattern_ok` of an entry.
fn runs(p: &PStr) -> Result<bool, Unsupported> {
    match pattern_ok(p, PATTERN_MAX, Reads::Span) {
        Pat::Ok(_) => Ok(true),
        Pat::Invalid => Ok(false),
        Pat::Unsupported => Err(Unsupported),
    }
}

fn part(e: &PStr, from: usize) -> PStr {
    PStr {
        b: e.b[from..].to_vec(),
        utf8: e.utf8,
    }
}

/// window_floor: the spec's `clamp.window_floor`.
fn window_floor(ctx: &Ctx) -> f64 {
    let spec = Spec::load(ctx).ok();
    let v = spec
        .as_ref()
        .and_then(|s| s.get("clamp").ok()?.get("window_floor"));
    let digits = v
        .and_then(util::plain)
        .is_some_and(|t| !t.b.is_empty() && t.b.iter().all(u8::is_ascii_digit));
    let v = v.filter(|_| digits).map(|v| util::number_of(Some(v)));
    v.filter(|v| *v > 0.0).unwrap_or(100_000.0)
}

/// _entry_bad: why one entry of a list key is not read as written.
fn entry_bad(k: &Key, e: &PStr) -> Result<Option<&'static str>, Unsupported> {
    let bad = |ok: bool, why: &'static str| Ok((!ok).then_some(why));
    match k.name {
        "prod_patterns" => bad(runs(e)?, NO_PATTERN),
        "secret_extra_rules" => {
            let kind = e.b.get(..5).filter(|_| e.b.len() > 5);
            match kind {
                Some(b"NAME:") => {
                    let g = PStr {
                        b: semicolons(&e.b[5..]),
                        utf8: e.utf8,
                    };
                    let ok = !g.b.contains(&b'/') && util::length(&g) <= PATTERN_MAX;
                    bad(ok, "a NAME glob with a / or over 200 characters")
                }
                Some(b"HARD:" | b"WARN:") => bad(runs(&part(e, 5))?, NO_PATTERN),
                _ => bad(false, "not HARD:<pattern>, WARN:<pattern> or NAME:<glob>"),
            }
        }
        "protected_branches" => {
            let mut g = util::lc(e);
            if g.b.starts_with(b"refs/heads/") {
                g.b.drain(..11);
            }
            bad(
                branch_glob_ok(&g),
                "not a branch name or glob the plugin takes",
            )
        }
        "deny_class_patterns" => match deny_class(e) {
            None => bad(
                false,
                "not <class>=<pattern> (class sleep-poll, routing, secret, write-guard, scope or other)",
            ),
            Some(src) if src.b.is_empty() => bad(false, "an empty pattern"),
            Some(src) => {
                let i = Flags {
                    i: true,
                    ..Flags::default()
                };
                let ok = runs(&src)?
                    && match Rx::new(&src, i) {
                        Ok(_) => true,
                        Err(RxErr::Compile(_)) => false,
                        Err(_) => return Err(Unsupported),
                    };
                bad(ok, NO_PATTERN)
            }
        },
        "relaunch_allow" => bad(
            e.b.starts_with(b"^") && runs(e)?,
            "not a pattern starting ^ that the plugin runs",
        ),
        "repo_roots" | "prune_protected_roots" => {
            bad(util::root_form(&e.b).is_some(), "not an absolute path")
        }
        // driver_skills: names, any text
        _ => Ok(None),
    }
}

/// `<class>=<pattern>`: the pattern, trimmed.
fn deny_class(e: &PStr) -> Option<PStr> {
    let e = util::trim(e);
    const CLASSES: [&str; 6] = [
        "sleep-poll",
        "routing",
        "secret",
        "write-guard",
        "scope",
        "other",
    ];
    let class = CLASSES.iter().find(|c| e.b.starts_with(c.as_bytes()))?;
    let rest = util::trim(&part(&e, class.len()));
    rest.b
        .starts_with(b"=")
        .then(|| util::trim(&part(&rest, 1)))
}

/// check_value: a value that passes is read as written on its own: no clamp, no fallback. The clamp
/// against the other keys is no refusal: `clamp_notes` tells it.
fn check_value(ctx: &Ctx, k: &Key, t: &PStr) -> Result<Checked, Unsupported> {
    let t = crate::rx::text(t);
    let trimmed = util::trim(&t);
    let bad = |why: &str| Ok(Checked::Bad(why.to_string()));
    if trimmed.b.is_empty() {
        return Ok(Checked::Unset);
    }
    if t.b.iter().any(|c| *c < 0x20 || *c == 0x7f) {
        return bad("it holds a control character");
    }
    if t.b.len() > VALUE_MAX {
        return Ok(Checked::Bad(format!("it is longer than {VALUE_MAX} bytes")));
    }
    let text = |p: PStr| {
        let data = Val::Str(p);
        let json = jsonc::encode_bytes(&data);
        Ok(Checked::Value(Value { data, json }))
    };
    match k.class {
        Class::Bool => {
            let x = util::lc(&trimmed);
            let one_of = |l: [&str; 4]| l.iter().any(|w| util::is(&x, w));
            let on = one_of(["true", "yes", "on", "1"]);
            if !on && !one_of(["false", "no", "off", "0"]) {
                return bad("not true or false");
            }
            let json = if on { "true" } else { "false" };
            Ok(Checked::Value(Value {
                data: Val::Bool(on),
                json: json.into(),
            }))
        }
        Class::Num => {
            let own = Val::Str(trimmed);
            let n = cachestate::decimal(&own, false).filter(|_| !text_of(&own).b.starts_with(b"-"));
            let Some(n) = n else {
                return bad("not a number of 0 or more");
            };
            let f = float(n);
            if f >= NUM_MAX {
                return bad("too large");
            }
            if k.whole && f.fract() != 0.0 {
                return bad("not a whole number (the plugin rounds it down)");
            }
            let (lo, hi) = limits(ctx, k.name);
            if let Some(lo) = lo.filter(|lo| f < float(*lo)) {
                return Ok(Checked::Bad(format!("below its minimum {}", fmt_num(lo))));
            }
            if let Some(hi) = hi.filter(|hi| f > float(*hi)) {
                return Ok(Checked::Bad(format!("above its maximum {}", fmt_num(hi))));
            }
            let floor = window_floor(ctx);
            if k.name == "native_window_tokens" && f > 0.0 && f < floor {
                return Ok(Checked::Bad(format!(
                    "0 (the window Claude Code reports) or at least {}",
                    jsonc::fmt_nv(floor)
                )));
            }
            // the JSON text must read back as the same number
            let json = fmt_num(n);
            if cachestate::decimal(&jsonc::s(&json), false).is_none() {
                return bad("too many digits");
            }
            Ok(Checked::Value(Value {
                data: Val::Num(n),
                json: json.into(),
            }))
        }
        Class::Enum => {
            let word = util::lc(&trimmed);
            // a switch key takes true or false and its words from before 0.1.6
            let own = form(k, &Val::Str(t)).map(PStr::ascii);
            let x = own.unwrap_or(word);
            if k.options.iter().any(|o| util::is(&x, o)) {
                return text(x);
            }
            let (last, first) = k.options.split_last().expect("an enum key has options");
            Ok(Checked::Bad(format!("not {} or {last}", first.join(", "))))
        }
        Class::Path => {
            if !util::eq(&t, &trimmed) {
                return bad("it starts or ends with a space");
            }
            if !full_path(&t.b, OsKind::HOST) {
                return bad(match OsKind::HOST {
                    OsKind::Unix => "not an absolute path (/\u{2026} or ~/\u{2026})",
                    OsKind::Windows => "not an absolute path (C:/\u{2026} or ~/\u{2026})",
                });
            }
            text(t)
        }
        Class::List => {
            let own = list(&Val::Str(t.clone()));
            if k.name != "driver_skills" && own.len() > ENTRIES_MAX {
                return Ok(Checked::Bad(format!("more than {ENTRIES_MAX} entries")));
            }
            for (i, e) in own.iter().enumerate() {
                if let Some(why) = entry_bad(k, e)? {
                    return Ok(Checked::Bad(format!("entry {}: {why}", i + 1)));
                }
            }
            text(t)
        }
        Class::Drop => {
            if k.name == "ticket_pattern" {
                match pattern_ok(&t, PATTERN_MAX, Reads::Groups) {
                    Pat::Ok(_) => {}
                    Pat::Invalid => return bad(NO_PATTERN),
                    Pat::Unsupported => return Err(Unsupported),
                }
            }
            text(t)
        }
    }
}

/// A path as its reader takes it. On Windows that is one with a drive or a share (`util::root_form`): Git
/// Bash's `/d/x` would be saved and then refused as root-invalid by every call.
fn full_path(t: &[u8], os: OsKind) -> bool {
    let own = match os {
        OsKind::Unix => t.starts_with(b"/"),
        OsKind::Windows => util::root_form_for(t, os).is_some(),
    };
    own || t.starts_with(b"~/") || t == b"~"
}

/// same_as_default: the plugin reads the value as its default.
fn same_as_default(ctx: &Ctx, k: &Key, data: &Val) -> bool {
    let d = manifest_default(ctx, k);
    if unset(&d) && !is_ref(data) && util::trim(&text_of(data)).b.is_empty() {
        return true;
    }
    if d == Val::Null {
        return false;
    }
    match k.class {
        Class::Bool => {
            let on = coerce(k, &d);
            util::truthy(on.as_ref()) == util::truthy(Some(data))
        }
        Class::Num => {
            cachestate::decimal(&d, false).is_some_and(|d| float(d) == util::number_of(Some(data)))
        }
        Class::Enum => {
            let d = util::lc(&util::trim(&text_of(&d)));
            util::eq(&d, &text_of(data))
        }
        Class::Path => {
            let d = fs::clean_path(&named(ctx, &d), None);
            d.unwrap_or_default() == fs::clean_path(&text_of(data).b, None).unwrap_or_default()
        }
        Class::List => same_entries(&list(&d), &list(data)),
        Class::Drop => util::eq(&text_of(&d), &text_of(data)),
    }
}

fn same_entries(a: &[PStr], b: &[PStr]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| util::eq(a, b))
}

/// _saved_list: the entries of a saved list value; a JSON list's strings and numbers are its entries.
fn saved_list(v: &Val) -> Vec<PStr> {
    match v {
        Val::Arr(l) => l
            .iter()
            .filter_map(util::plain)
            .map(|e| util::trim(&e))
            .collect(),
        v => list(v),
    }
}

/// loosens: why the change makes a protective key looser. `new`: None is the default.
fn loosens(ctx: &Ctx, k: &Key, saved: &Val, new: Option<&Val>) -> Option<String> {
    match k.rule {
        Rule::NoFlag => {
            let now = new.map_or(Vec::new(), saved_list);
            let gone = saved_list(saved);
            let gone = gone.iter().filter(|e| !now.iter().any(|n| util::eq(n, e)));
            let gone = gone.count();
            (gone > 0).then(|| {
                format!(
                    "a protective list only gains entries here; {gone} of its saved entries would go"
                )
            })
        }
        Rule::Tighten { order } => {
            // a switch key's values rank as the word they read as
            let word = |v: &Val| {
                if k.switch.is_some() {
                    return switch_read(k, v).map(|(w, _)| w);
                }
                (!is_ref(v)).then(|| util::lc(&util::trim(&text_of(v))))
            };
            let rank = |w: &PStr| order.iter().position(|o| util::is(w, o));
            let shown = |w: &PStr| match form(k, &Val::Str(w.clone())) {
                Some(f) => f.to_string(),
                None => String::from_utf8_lossy(&w.b).into_owned(),
            };
            let s = word(saved)?;
            let was = rank(&s)?;
            let default = match manifest_default(ctx, k) {
                Val::Null => jsonc::s(order[0]),
                d => d,
            };
            let to = word(new.unwrap_or(&default)).and_then(|w| rank(&w))?;
            let strict = PStr::ascii(order.last()?);
            (to < was).then(|| {
                format!(
                    "it only goes towards {} here (saved {})",
                    shown(&strict),
                    shown(&s)
                )
            })
        }
        _ => None,
    }
}

/// old_form: a saved value of an enum key that is not one of its options as written.
pub fn old_form(k: &Key, v: &Val) -> bool {
    match v {
        _ if k.options.is_empty() => false,
        Val::Bool(_) => true,
        Val::Null | Val::Arr(_) | Val::Obj(_) | Val::Map(_) => false,
        v => !k.options.iter().any(|o| util::is(&text_of(v), o)),
    }
}

/// shown: a saved or a new value as it is printed. A saved object under a bool key has no text: Perl
/// ends there too.
fn shown(k: &Key, v: &Val) -> Result<PStr, Stop> {
    let v = match v {
        Val::Str(p) if p.b.is_empty() => return Ok("saved empty".p()),
        Val::Arr(l) => {
            let l: Vec<PStr> = l.iter().map(text_of).collect();
            Val::Str(util::join_with(";", &l))
        }
        Val::Map(_) if k.class == Class::Bool => {
            return Err(Stop::die("Not a SCALAR reference"));
        }
        v => v.clone(),
    };
    show_value(k, &v).map_err(|_| Stop::Perl)
}

// ------------------------------------------------------------------ the clamp's notes

/// _clamp_flags: the numbers the clamp changes with these settings: `clamped_keys`, and, with no window
/// configured, the target over a soft max the user set, or the default soft max under a target.
fn clamp_flags(ctx: &Ctx, r: &Resolved, spec: Option<&Spec>) -> BTreeSet<&'static str> {
    let mut out = clamped_keys(ctx, r, spec);
    let number = |n: &str| {
        let v = r.value(n);
        coerce(key(n)?, v).map(|v| util::number_of(Some(&v)))
    };
    let soft = number("compact_soft_max_tokens");
    let target = number("compact_target_tokens");
    let default = default_number(ctx, "compact_soft_max_tokens").unwrap_or(600_000.0);
    let window = r.value("native_window_tokens");
    let digits = |t: PStr| {
        let ok = |c: &u8| c.is_ascii_digit() || *c == b'.';
        !t.b.is_empty() && t.b.iter().all(ok)
    };
    let configured = util::plain(window).is_some_and(digits) && util::number_of(Some(window)) > 0.0;
    let off = ["0", "false"]
        .iter()
        .any(|w| util::is(&util::lc(&r.text("triggers")), w));
    if let (Some(soft), Some(target)) = (soft, target)
        && !configured
        && soft < target
        && !off
    {
        out.insert(if soft != default {
            "compact_target_tokens"
        } else {
            "compact_soft_max_tokens"
        });
    }
    out
}

/// clamp_notes: a note per number the clamp changes once the changes are in place and did not before, or
/// that the plan changes. The value is written all the same.
pub fn clamp_notes(ctx: &Ctx, p: &Plan) -> Vec<PStr> {
    let r = resolve(ctx, &Vec::new());
    let spec = Spec::load(ctx).ok();
    let mut after = r.clone();
    for c in &p.changes {
        let Some(row) = after.rows.iter_mut().find(|x| x.key == c.key) else {
            continue;
        };
        let raw = c.set.as_ref().map_or(&row.default, |v| &v.data);
        if *raw != Val::Null
            && let Some(x) = coerce(c.key, raw)
        {
            row.value = x;
        }
    }
    let before = clamp_flags(ctx, &r, spec.as_ref());
    let now = clamp_flags(ctx, &after, spec.as_ref());
    let one = |k: &Key| {
        let change = p.changes.iter().find(|c| c.key.name == k.name);
        let tell = now.contains(k.name) && (change.is_some() || !before.contains(k.name));
        if k.class != Class::Num || !tell {
            return None;
        }
        let what = match change {
            None => "not changed",
            Some(Change { set: None, .. }) => "put back to its default",
            Some(_) => "written as given",
        };
        Some(line!(
            format!(
                "  note: {}: {what}, but with these settings the plugin's ",
                k.name
            ),
            "clamp changes it (both points stay below the one where Claude Code compacts, and the ",
            "nudge never comes before the planned compaction); /",
            ctx.brand,
            ":status shows the value it uses"
        ))
    };
    KEYS.iter().filter_map(one).collect()
}

/// settings_reset::notes: what the default of each protective key or resume_proceed being removed does.
pub fn reset_notes(p: &Plan) -> Vec<PStr> {
    let removed = p.changes.iter().filter(|c| c.set.is_none());
    let one = |c: &Change| {
        let e = reset_effect(c.key)?;
        Some(format!("  note: {}: {e}", c.key.name).p())
    };
    removed.filter_map(one).collect()
}

/// %RESET_EFFECT of a key `reset --all` leaves, without its `(looser than now)`: the writer removes one
/// only when that loosens nothing.
fn reset_effect(k: &Key) -> Option<&'static str> {
    Some(match k.name {
        "repo_roots" => "its default accepts no repository for exports",
        "relaunch_auto" => "its default on lets a lost background job start again by itself",
        "relaunch_allow" => "its default allows no command to start again by itself",
        "unattended_prod_reads" => "its default false asks before production reads",
        "queue_cmd" => "its default runs no queue program",
        "restart_on_update" => "its default off restarts nothing on an update",
        "prod_patterns" => "its default leaves only the built-in production rule",
        "secret_extra_rules" => "its default leaves only the built-in secret rules",
        "protected_branches" => "its default leaves only the built-in protected branches",
        "prune_protected_roots" => "its default protects no folder from prune",
        "resume_proceed" => "its default true lets a resume you start go on after its report",
        _ => return None,
    })
}

/// settings_reset::requests for `--all`: a removal of every saved key, but the consent and protective keys
/// and resume_proceed, which are kept.
pub fn reset_all(saved: Option<&Val>) -> (Vec<Request>, Vec<&'static Key>) {
    let has = |k: &&Key| saved.is_some_and(|o| o.get(k.name).is_some());
    let keep = |k: &&'static Key| {
        matches!(k.rule, Rule::FileOnly { .. } | Rule::NoFlag) || k.name == "resume_proceed"
    };
    let (kept, gone): (Vec<_>, Vec<_>) = KEYS.iter().filter(has).partition(keep);
    let one = |key| Request {
        key,
        ask: Ask::Remove,
    };
    (gone.into_iter().map(one).collect(), kept)
}

// ------------------------------------------------------------------ the plugin's key

/// plugin_key: the key in use and whether the file has it, else `<plugin>@<marketplace>` from the
/// installed copy's folder, else the one enabledPlugins key for the plugin. Err: why there is none.
fn plugin_key(ctx: &Ctx, doc: Option<&Val>) -> Result<(PStr, bool), &'static str> {
    if inline_key(ctx).is_some() {
        return Err("inline");
    }
    let own = |v: Option<&Val>| -> Vec<PStr> {
        let Some(Val::Map(kv)) = v else {
            return Vec::new();
        };
        let keys = kv.iter().map(|(k, _)| k);
        keys.filter(|k| of_plugin(k, &ctx.brand)).cloned().collect()
    };
    let found = own(doc.and_then(|d| d.get("pluginConfigs")));
    match &found[..] {
        [k] => return Ok((k.clone(), true)),
        [] => {}
        _ => return Err("ambiguous"),
    }
    let at = |mkt: PStr| Ok((line!(ctx.brand, "@", mkt), false));
    if let Some(mkt) = installed_from(ctx) {
        return at(PStr::bytes(&mkt));
    }
    // read in place from a marketplace's folder (a directory marketplace)
    let load = load_source(ctx, Some(&ctx.root));
    if load.kind == Kind::Marketplace {
        return at(load.mkt);
    }
    // `/\@./`: a marketplace after an `@`
    let named = |k: &PStr| {
        let pairs = k.b.windows(2);
        pairs.into_iter().any(|w| w[0] == b'@' && w[1] != b'\n')
    };
    let enabled = own(doc.and_then(|d| d.get("enabledPlugins")));
    let mut enabled = enabled.into_iter().filter(named);
    match (enabled.next(), enabled.next()) {
        (Some(k), None) => Ok((k, false)),
        _ => Err("no-key"),
    }
}

/// The marketplace of a copy at `<config dir>/plugins/cache/<marketplace>/<plugin>/...`.
fn installed_from(ctx: &Ctx) -> Option<Vec<u8>> {
    let root = util::abs_path(&ctx.root)?;
    let cache = util::abs_path(&util::join(&[&config_dir(), b"/plugins/cache"]))?;
    let rest = root.strip_prefix(&cache[..])?.strip_prefix(b"/")?;
    let mut parts = rest.split(|c| *c == b'/');
    let (mkt, name) = (parts.next()?, parts.next()?);
    (!mkt.is_empty() && util::eq(&PStr::bytes(name), &ctx.brand)).then(|| mkt.to_vec())
}

/// _sq: the text as one single-quoted shell word.
pub fn shell_word(p: &PStr) -> PStr {
    let mut b = b"'".to_vec();
    for c in &p.b {
        match c {
            b'\'' => b.extend_from_slice(b"'\\''"),
            c => b.push(*c),
        }
    }
    b.push(b'\'');
    PStr { b, utf8: p.utf8 }
}

/// consent_lines: how the user changes a consent key themselves: /config or the file by hand, and for a
/// valid new value Claude Code's own `plugin configure`, a line the user types.
pub fn consent_lines(
    ctx: &Ctx,
    k: &Key,
    value: Option<&Val>,
    detail: Option<&str>,
    ckey: Option<&PStr>,
) -> Vec<PStr> {
    let n = k.name;
    let mut l = vec![line!(
        format!("  {n}: a consent key; the plugin never writes it, whoever runs this. "),
        "Change it yourself in /config (the row ",
        ctx.brand,
        format!(".{n}) or in your settings.json by hand")
    )];
    if let Some(d) = detail {
        l.push(line!(format!("  {n}: the value given: "), d));
    }
    if let Some(v) = value {
        let json = jsonc::encode_bytes(&jsonc::obj(vec![(n, v.clone())]));
        let own = line!(ctx.brand, "@<marketplace>");
        l.push(line!(
            format!("  {n}: or type: ! printf '%s' "),
            shell_word(&PStr::bytes(&json)),
            " | claude plugin configure ",
            shell_word(ckey.unwrap_or(&own)),
            " --values-stdin"
        ));
    }
    l
}

// ------------------------------------------------------------------ plan and apply

fn sha12(b: &[u8]) -> String {
    sha::hex256(b)[..12].to_string()
}

fn real(f: &[u8]) -> Vec<u8> {
    util::abs_path(f).unwrap_or_else(|| f.to_vec())
}

/// The file has another name, or nobody can say that it has none.
fn other_names(m: &std::fs::Metadata, p: &[u8]) -> bool {
    fs::links(m, p).is_none_or(|n| n > 1)
}

/// plan: every request checked; any refusal refuses the whole plan. Nothing is written.
pub fn plan(ctx: &Ctx, reqs: &[Request]) -> Result<Plan, Stop> {
    let mut p = Plan {
        verdict: Verdict::Nothing,
        refusals: Vec::new(),
        changes: Vec::new(),
        same: Vec::new(),
        file: util::join(&[&config_dir(), b"/settings.json"]),
        raw: None,
        sha: String::new(),
        ckey: None,
        doc: Val::Null,
        any_saved: false,
    };
    let check = |r: &Request| match &r.ask {
        Ask::Set(t) => check_value(ctx, r.key, t).map(Some).map_err(|_| Stop::Perl),
        Ask::Remove => Ok(None),
    };
    // the consent keys first, on every path: nothing about the file decides it
    for r in reqs.iter().filter(|r| is_consent(r.key)) {
        let (value, detail) = match check(r)? {
            Some(Checked::Value(v)) => (Some(v.data), None),
            Some(Checked::Bad(why)) => (None, Some(why)),
            _ => (None, None),
        };
        p.refusals.push(Why::Consent {
            key: r.key,
            value,
            detail,
        });
    }
    let mut asked: Vec<(&Request, Option<Value>)> = Vec::new();
    for r in reqs.iter().filter(|r| !is_consent(r.key)) {
        match check(r)? {
            Some(Checked::Bad(detail)) => p.refusals.push(Why::Invalid { key: r.key, detail }),
            Some(Checked::Value(v)) => asked.push((r, Some(v))),
            Some(Checked::Unset) | None => asked.push((r, None)),
        }
    }
    let raw = fs::read_file(&p.file, None);
    let doc = raw.as_ref().and_then(|r| jsonc::decode_as_perl(r).ok());
    let doc = doc.filter(util::is_hash);
    let found = plugin_key(ctx, doc.as_ref());
    p.ckey = found.as_ref().ok().cloned();
    if !p.refusals.is_empty() {
        p.verdict = Verdict::Refused;
        return Ok(p);
    }
    let (state, _) = config_key_info(ctx);
    if let Some(mut why) = write_refused(ctx, state) {
        // a file that is not plain JSON at all (comments, a trailing comma) says so
        if why == State::Unparseable.label() && raw.is_some() && doc.is_none() {
            why = "not-json";
        }
        return Ok(p.refuse(Why::File(why)));
    }
    let entry = p.ckey.as_ref().and_then(|(k, _)| {
        let Some(Val::Map(kv)) = doc.as_ref()?.get("pluginConfigs") else {
            return None;
        };
        let e = kv.iter().rev().find(|(n, _)| util::eq(n, k));
        e.map(|(_, e)| e).filter(|e| util::is_hash(e)).cloned()
    });
    // only removals and no saved options (no file, no entry for the plugin): nothing to do
    let sets = reqs.iter().any(|r| matches!(r.ask, Ask::Set(_)));
    let none_saved = raw.is_none() || (doc.is_some() && entry.is_none());
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    if none_saved && !sets {
        p.raw = raw;
        for r in reqs.iter().filter(|r| seen.insert(r.key.name)) {
            p.same.push(Same {
                key: r.key,
                not_saved: true,
            });
        }
        return Ok(p);
    }
    let Some(raw) = raw else {
        return Ok(p.refuse(Why::File("no-file")));
    };
    p.sha = sha12(&raw);
    p.raw = Some(raw.clone());
    let Some(doc) = doc else {
        return Ok(p.refuse(Why::File("not-json")));
    };
    let ckey = match found {
        Ok((k, _)) => k,
        Err(why) => return Ok(p.refuse(Why::File(why))),
    };
    match text::check(&raw, &ckey) {
        Ok(()) => {}
        Err(e) => {
            let why = refusal(e)?;
            return Ok(p.refuse(why));
        }
    }
    p.doc = doc;
    let options = entry.as_ref().and_then(|e| e.get("options"));
    let options = options.filter(|o| util::is_hash(o));
    p.any_saved = matches!(options, Some(Val::Map(kv)) if !kv.is_empty());
    for (r, value) in asked {
        let k = r.key;
        if !seen.insert(k.name) {
            continue;
        }
        let saved = options.and_then(|o| o.get(k.name));
        // None: back to the default
        let value = value.filter(|v| !same_as_default(ctx, k, &v.data));
        let data = value.as_ref().map(|v| &v.data);
        if let Some(detail) = loosens(ctx, k, saved.unwrap_or(&Val::Null), data) {
            p.refusals.push(Why::Loosen { key: k, detail });
            continue;
        }
        let default = || {
            let d = show_value(k, &manifest_default(ctx, k)).map_err(|_| Stop::Perl)?;
            Ok::<PStr, Stop>(line!("default ", d))
        };
        let Some(value) = value else {
            match saved {
                None => p.same.push(Same {
                    key: k,
                    not_saved: true,
                }),
                Some(s) => p.changes.push(Change {
                    key: k,
                    set: None,
                    old: shown(k, s)?,
                    new: default()?,
                    raw: Some(s.clone()),
                }),
            }
            continue;
        };
        if saved.is_some_and(|s| same_json(s, &value.data)) {
            p.same.push(Same {
                key: k,
                not_saved: false,
            });
            continue;
        }
        p.changes.push(Change {
            key: k,
            old: saved.map_or_else(default, |s| shown(k, s))?,
            new: shown(k, &value.data)?,
            raw: saved.cloned(),
            set: Some(value),
        });
    }
    if !p.refusals.is_empty() {
        p.verdict = Verdict::Refused;
        return Ok(p);
    }
    if p.changes.is_empty() {
        return Ok(p);
    }
    let real = real(&p.file);
    if std::fs::metadata(fs::path(&real)).is_ok_and(|m| other_names(&m, &real)) {
        return Ok(p.refuse(Why::File("hard-link")));
    }
    p.verdict = Verdict::Ok;
    Ok(p)
}

/// `jsonc::encode($a) eq jsonc::encode($b)`
fn same_json(a: &Val, b: &Val) -> bool {
    util::eq(&jsonc::encode(a), &jsonc::encode(b))
}

fn refusal(e: Refusal) -> Result<Why, Stop> {
    Ok(match e {
        Refusal::NotJson => Why::File("not-json"),
        Refusal::Unparseable => Why::File("unparseable"),
        Refusal::Twice(name) => Why::Twice(name),
        Refusal::Scan(text) => return Err(Stop::die(&text)),
    })
}

/// expected: the decoded settings with exactly the plan's changes.
fn expected(doc: &Val, ckey: &PStr, changes: &[Change]) -> Val {
    /// The object under `k`, an empty one when it is missing or no object.
    fn child<'a>(v: &'a mut Val, k: &PStr) -> &'a mut Val {
        let Val::Map(kv) = v else {
            unreachable!("an object")
        };
        // (decode keeps one member of a name)
        let i = kv.iter().position(|(n, _)| util::eq(n, k));
        let i = i.unwrap_or_else(|| {
            kv.push((k.clone(), Val::Null));
            kv.len() - 1
        });
        let slot = &mut kv[i].1;
        if !util::is_hash(slot) {
            *slot = Val::Map(Vec::new());
        }
        slot
    }
    let mut d = doc.clone();
    let configs = child(&mut d, &PStr::ascii("pluginConfigs"));
    let options = child(child(configs, ckey), &PStr::ascii("options"));
    if let Val::Map(kv) = options {
        for c in changes {
            kv.retain(|(n, _)| !util::is(n, c.key.name));
            if let Some(v) = &c.set {
                kv.push((PStr::ascii(c.key.name), v.data.clone()));
            }
        }
    }
    d
}

/// _put: a new file (never over another) created 0600, written in full, synced and closed, then given its
/// mode and handed to `then`. Ok(false): the name is taken. On an error what it made is removed. Test
/// seam STORE_TEST_SETTINGS_FAIL=<seam>: the write stops at half, as on a full disk.
fn put(
    path: &[u8],
    data: &[u8],
    mode: u32,
    seam: &str,
    then: impl FnOnce() -> Result<(), String>,
) -> Result<bool, String> {
    let at = fs::path(path);
    let reason = |what: &str, e: &std::io::Error| format!("{what}: {}", fs::os_reason(e));
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = match o.open(&at) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        Err(e) => return Err(reason("create", &e)),
    };
    let token = exit::register(exit::Cleanup::RemoveFile(at.clone()));
    let fails = seams::get("STORE_TEST_SETTINGS_FAIL").is_some_and(|s| s == seam);
    let part = if fails { &data[..data.len() / 2] } else { data };
    let mut write = || {
        f.write_all(part).map_err(|e| reason("write", &e))?;
        if fails {
            return Err("write: no space left on device (test)".to_string());
        }
        let _ = f.sync_all();
        Ok(())
    };
    let wrote = write();
    let closed = crate::lock::close(f).map_err(|e| reason("close", &e));
    let done = wrote.and(closed).and_then(|()| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(&at, mode).map_err(|e| reason("chmod", &e))?;
        }
        #[cfg(not(unix))]
        let _ = mode;
        then()
    });
    if done.is_err() {
        let _ = std::fs::remove_file(&at);
    }
    let _ = exit::unregister(token);
    done.map(|()| true)
}

/// _write: a temp file in the same folder, then a rename; on any error the file keeps its old bytes.
/// Ok(false): the rename had to wait for somebody who holds the file, and `still` then said that it is not
/// what `data` was made from.
fn write(
    ctx: &Ctx,
    real: &[u8],
    data: &[u8],
    mode: u32,
    still: impl Fn() -> bool,
) -> Result<bool, String> {
    let own = format!("-tmp-{}-{}", std::process::id(), sha::rand_hex(4));
    let tmp = util::join(&[real, b".", &ctx.brand.b, own.as_bytes()]);
    let other = std::cell::Cell::new(false);
    let rename = || {
        let done = fs::rename_while(&fs::path(&tmp), &fs::path(real), still);
        let done = done.map_err(|e| format!("rename: {}", fs::os_reason(&e)))?;
        other.set(!done);
        // (an error: the temp file goes)
        done.then_some(()).ok_or_else(String::new)
    };
    match put(&tmp, data, mode, "write", rename) {
        Err(_) if other.get() => Ok(false),
        Ok(false) => Err("create a temp file: it exists".into()),
        done => done,
    }
}

/// apply's answer.
pub enum Applied {
    Done {
        backup: Vec<u8>,
    },
    Refused {
        why: Why,
        error: Option<String>,
        /// The backup, when it was written before.
        backup: Option<Vec<u8>>,
    },
}

fn refused(why: &'static str) -> Applied {
    Applied::Refused {
        why: Why::File(why),
        error: None,
        backup: None,
    }
}

/// The plan's changes as text edits.
fn edits(p: &Plan) -> Vec<Edit<'_>> {
    p.changes
        .iter()
        .map(|c| match &c.set {
            Some(v) => Edit::Set {
                key: c.key.name,
                json: &v.json,
            },
            None => Edit::Remove { key: c.key.name },
        })
        .collect()
}

/// apply: the edit, its read-back, the backup, the last compare and the rename.
pub fn apply(ctx: &Ctx, p: &Plan) -> Result<Applied, Stop> {
    let (Some(raw), Some((ckey, _))) = (&p.raw, &p.ckey) else {
        return Ok(refused("no-file"));
    };
    let new = match text::edit(raw, ckey, &edits(p)) {
        Ok(new) => new,
        Err(e) => {
            return Ok(Applied::Refused {
                why: refusal(e)?,
                error: None,
                backup: None,
            });
        }
    };
    let got = jsonc::decode_as_perl(&new).ok().filter(util::is_hash);
    if !got.is_some_and(|g| same_json(&g, &expected(&p.doc, ckey, &p.changes))) {
        return Ok(refused("verify"));
    }
    let real = real(&p.file);
    let at = fs::path(&real);
    let Some(st) = std::fs::metadata(&at)
        .ok()
        .filter(std::fs::Metadata::is_file)
    else {
        return Ok(refused("not-file"));
    };
    // the rename puts a new file under this name only: another name would keep the old text
    if other_names(&st, &real) {
        return Ok(refused("hard-link"));
    }
    #[cfg(unix)]
    let mode = std::os::unix::fs::MetadataExt::mode(&st) & 0o7777;
    #[cfg(not(unix))]
    let mode = {
        let _ = &st;
        0o600
    };
    let unchanged = || fs::read_file(&real, None).as_ref() == Some(raw);
    if !unchanged() {
        return Ok(refused("changed-now"));
    }
    let backup = match write_backup(ctx, raw) {
        Ok(b) => b,
        Err(error) => {
            return Ok(Applied::Refused {
                why: Why::File("backup"),
                error,
                backup: None,
            });
        }
    };
    if let Some(race) = seams::get("STORE_TEST_SETTINGS_RACE") {
        let wrote = std::fs::write(&at, fs::os_text(&race));
        wrote.map_err(|e| format!("race seam: {}", fs::os_reason(&e)))?;
    }
    let after = |why: &'static str, error: Option<String>| Applied::Refused {
        why: Why::File(why),
        error,
        backup: Some(backup.clone()),
    };
    // compared right before the rename: Claude Code writes this file too
    if !unchanged() {
        return Ok(after("changed-now", None));
    }
    match write(ctx, &real, &new, mode, unchanged) {
        Ok(true) => {}
        Ok(false) => return Ok(after("changed-now", None)),
        Err(e) => return Ok(after("write", Some(e))),
    }
    if fs::read_file(&real, None).as_ref() != Some(&new) {
        return Ok(after("after", None));
    }
    Ok(Applied::Done { backup })
}

/// The backup next to the settings file, `settings.json.<plugin>-<stamp>[-<n>].bak`; Err: the error, or
/// None when every name is taken.
fn write_backup(ctx: &Ctx, raw: &[u8]) -> Result<Vec<u8>, Option<String>> {
    let stamp = timefmt::file_stamp(timefmt::now());
    for n in 1..=99 {
        let more = if n > 1 {
            format!("-{n}")
        } else {
            String::new()
        };
        let own = format!("-{stamp}{more}.bak");
        let b = util::join(&[
            &config_dir(),
            b"/settings.json.",
            &ctx.brand.b,
            own.as_bytes(),
        ]);
        if put(&b, raw, 0o600, "backup", || Ok(())).map_err(Some)? {
            return Ok(b);
        }
    }
    Err(None)
}

/// The names of keys, joined.
pub fn names(keys: impl Iterator<Item = &'static Key>) -> PStr {
    commas(&keys.map(|k| k.name.p()).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is saved is what `paths::for_settings` takes: on Windows no path without a drive or a share.
    #[test]
    fn a_path_is_saved_in_a_form_that_is_read() {
        for (p, unix, windows) in [
            ("/d/handoffs", true, false),
            ("/tmp/x", true, false),
            ("D:/handoffs", false, true),
            (r"D:\handoffs", false, true),
            (r"\\srv\share\x", false, true),
            ("~/x", true, true),
            ("~", true, true),
            ("D:x", false, false),
            ("x", false, false),
        ] {
            for (os, want) in [(OsKind::Unix, unix), (OsKind::Windows, windows)] {
                assert_eq!(full_path(p.as_bytes(), os), want, "{p} {os:?}");
                let read = util::root_form_for(p.as_bytes(), os).is_some();
                assert!(p.starts_with('~') || want == read, "{p} {os:?}");
            }
        }
    }
}
