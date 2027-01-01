//! settings, the read side (plugin/helper/lib/settings.pm `resolve` and what it reads values with).
//!
//! A key's value comes from the flag, the environment (CLAUDE_PLUGIN_OPTION_<KEY>), the settings
//! file or the manifest's default, by the key's `Rule` (settings.rs): a consent key from the
//! file alone, and its safe value while that file is not the account's own; a protective key from
//! the file alone; a tighten key the strictest of all.
//!
//! The one difference from Perl's rules is PF-8 (tests/contract/cli.json): a flag whose value
//! starts with `${` counts as not given ([`flags_from`]); the environment and the file keep
//! `_unset`'s narrower `${user_config.`.

use super::ctx::Ctx;
use super::paths;
use super::settings::{Class, FLAG_ALIAS, KEYS, Key, Kind, Rule, Source, key};
use super::settings_rules::{TicketRe, secret_extra, ticket_re, unset_text};
use super::settings_source::{
    Options, config_dir, config_dir_foreign, consent_dir, options_source,
};
use super::util;
use crate::args::{AVal, Parsed};
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs;

/// The flags of a command line that are settings, by key.
pub type Flags = Vec<(&'static str, Val)>;

/// One key as it is in force.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: &'static Key,
    /// A bool is the number 1 or 0, a path bytes, a text characters (util::text).
    pub value: Val,
    pub source: Source,
    /// The default used, as written.
    pub default: Val,
}

/// settings::resolve's answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    /// One row per key, in KEYS' order.
    pub rows: Vec<Row>,
    pub notes: Vec<String>,
    /// The settings file has two or more keys for the plugin: its options are not read.
    pub ambiguous: bool,
    /// The plugin's key in pluginConfigs.
    pub config_key: Option<PStr>,
    /// The switch keys with a value from before 0.1.6 in a source read for them, and its note,
    /// `legacy-word` or `legacy-on`.
    pub legacy: Vec<(&'static str, &'static str)>,
    /// `ticket_pattern`, `secret_extra_rules:<n>`: patterns Perl may take and this helper does not
    /// support (settings_rules.rs). Perl has no such answer: a command with an entry here must not
    /// go on as if the pattern were absent.
    pub unsupported: Vec<String>,
}

impl Resolved {
    pub fn row(&self, name: &str) -> &Row {
        self.rows
            .iter()
            .find(|r| r.key.name == name)
            .unwrap_or_else(|| panic!("no settings key {name}"))
    }

    pub fn value(&self, name: &str) -> &Val {
        &self.row(name).value
    }

    pub fn source(&self, name: &str) -> Source {
        self.row(name).source
    }

    /// The value as Perl prints it; empty for undef.
    pub fn text(&self, name: &str) -> PStr {
        text_of(self.value(name))
    }

    /// `text`'s bytes: a path.
    pub fn bytes(&self, name: &str) -> Vec<u8> {
        self.text(name).b
    }

    /// Another value of a key for this call.
    pub fn put(&mut self, name: &str, value: Val) {
        if let Some(r) = self.rows.iter_mut().find(|r| r.key.name == name) {
            r.value = value;
        }
    }

    fn set(&mut self, name: &str, value: PStr, source: Option<Source>) {
        if let Some(r) = self.rows.iter_mut().find(|r| r.key.name == name) {
            r.value = Val::Str(value);
            r.source = source.unwrap_or(r.source);
        }
    }
}

fn text_of(v: &Val) -> PStr {
    util::scalar(v).unwrap_or_else(|| PStr::ascii(""))
}

/// settings::flags_from: the settings among a command's flags: a short form, or the key with
/// dashes. PF-8: a flag whose value counts as not given (`args::unset_value`) is left out. When
/// two spellings name one key the last flag wins (Perl: either, by its hash order).
pub fn flags_from(opt: &Parsed) -> Flags {
    let mut out: Flags = Vec::new();
    for (flag, v) in &opt.opt {
        let alias = FLAG_ALIAS.iter().find(|(f, _)| f == flag).map(|(_, k)| *k);
        let name = alias.map_or_else(|| flag.replace('-', "_"), String::from);
        let Some(k) = key(&name) else { continue };
        let val = match v {
            AVal::One => Val::Num(Num::Iv(1)),
            AVal::Str(s) if crate::args::unset_value(Some(s)) => continue,
            AVal::Str(s) => Val::Str(PStr::bytes(s)),
            AVal::Multi(l) => Val::Arr(l.iter().map(|s| Val::Str(PStr::bytes(s))).collect()),
        };
        out.retain(|(n, _)| *n != k.name);
        out.push((k.name, val));
    }
    out
}

/// settings::_unset.
pub fn unset(v: &Val) -> bool {
    match v {
        Val::Null => true,
        Val::Str(p) | Val::NumStr(p) => unset_text(p),
        _ => false,
    }
}

/// settings::whole: a number key's value as the plugin reads it: these keys rounded down, any other as
/// it is.
pub fn whole(key: &str, v: Num) -> Num {
    const WHOLE: [&str; 3] = [
        "max_auto_continues_per_hour",
        "handoff_turn_max_tokens",
        "idle_handoff_min_tokens",
    ];
    match v {
        Num::Nv(f) if WHOLE.contains(&key) => jsonc::nv_add_zero(f.floor()),
        v => v,
    }
}

/// settings::limits: the manifest's min and max of a key.
pub fn limits(ctx: &Ctx, key: &str) -> (Option<Num>, Option<Num>) {
    let row = ctx.user_config(key);
    // `/^-?\d+(\.\d+)?$/`
    let limit = |k: &str| super::cachestate::decimal(row?.get(k)?, false);
    (limit("min"), limit("max"))
}

/// settings::num_clamped: a number key's value within the manifest's limits, and whether that changed
/// it. Unset or no number: the key's default.
pub fn num_clamped(ctx: &Ctx, r: &Resolved, name: &str) -> Option<(Num, bool)> {
    let float = super::cachestate::float;
    let own = ctx
        .default_of(name)
        .filter(|d| !matches!(d, Val::Null | Val::Bool(_)) && !is_ref(d));
    let fallback = || match own {
        Some(d) => decimal(d),
        None => decimal(&jsonc::s(key(name)?.fallback)),
    };
    let v = whole(name, decimal(r.value(name)).or_else(fallback)?);
    let (lo, hi) = limits(ctx, name);
    let used = match (lo, hi) {
        (Some(lo), _) if float(v) < float(lo) => lo,
        (_, Some(hi)) if float(v) > float(hi) => hi,
        _ => v,
    };
    Some((used, float(used) != float(v)))
}

fn is_ref(v: &Val) -> bool {
    matches!(v, Val::Arr(_) | Val::Obj(_) | Val::Map(_))
}

/// Perl's `$` allows one final newline where `\z` does not.
fn word(p: &PStr, words: [&str; 4], final_newline: bool) -> bool {
    let b = match p.b.strip_suffix(b"\n") {
        Some(b) if final_newline => b,
        _ => &p.b,
    };
    // `/i` over characters: U+017F (long s) is an s
    let folded = if p.utf8 {
        String::from_utf8_lossy(b)
            .replace('\u{17f}', "s")
            .into_bytes()
    } else {
        b.to_vec()
    };
    words
        .iter()
        .any(|w| folded.eq_ignore_ascii_case(w.as_bytes()))
}

/// settings::_coerce; None: not a value of the key's kind.
pub(super) fn coerce(k: &Key, v: &Val) -> Option<Val> {
    let flag = |on: bool| Some(Val::Num(Num::Iv(i64::from(on))));
    match k.kind {
        Kind::Bool => {
            if let Val::Bool(b) = v {
                return flag(*b);
            }
            if is_ref(v) {
                return flag(true);
            }
            let t = text_of(v);
            let yes = word(&t, ["1", "true", "yes", "on"], !k.onoff);
            if k.onoff && !yes && !word(&t, ["0", "false", "no", "off"], false) {
                return None;
            }
            flag(yes)
        }
        Kind::Num => decimal(v).map(Val::Num),
        Kind::Dir | Kind::File => {
            // (Windows: one form, whatever /config wrote)
            let form = |p: &[u8]| crate::plat::output_form(p, crate::plat::OsKind::HOST);
            let p = form(&fs::expand_tilde(&form(&text_of(v).b)));
            Some(Val::Str(PStr::bytes(&p)))
        }
        Kind::Str => Some(Val::Str(crate::rx::text(&text_of(v)))),
    }
}

/// settings::_decimal: a number as the plugin's `Number()` reads one: a decimal, or an unsigned
/// 0x, 0o or 0b integer; blanks around are allowed, a value past the double range is none.
pub fn decimal(v: &Val) -> Option<Num> {
    let t = util::trim(&util::plain(v)?);
    let t = std::str::from_utf8(&t.b).ok().filter(|t| t.is_ascii())?;
    let n = match t.as_bytes() {
        [b'0', p, d @ ..] if p.is_ascii_alphabetic() && !matches!(p, b'e' | b'E') => {
            let radix = match p.to_ascii_lowercase() {
                b'x' => 16,
                b'o' => 8,
                b'b' => 2,
                _ => return None,
            };
            whole_number(d, radix)?
        }
        b => {
            if !is_decimal(b) {
                return None;
            }
            jsonc::perl_num_from_literal(t)
        }
    };
    match n {
        Num::Nv(f) if !f.is_finite() => None,
        n => Some(n),
    }
}

/// Perl's hex and oct: exact up to 64 bits, then a double.
fn whole_number(d: &[u8], radix: u32) -> Option<Num> {
    if d.is_empty() {
        return None;
    }
    let mut exact = Some(0u64);
    let mut double = 0f64;
    for &c in d {
        let x = char::from(c).to_digit(radix)?;
        let next = exact.and_then(|n| n.checked_mul(u64::from(radix))?.checked_add(u64::from(x)));
        double = match (next, exact) {
            (Some(n), _) => n as f64,
            (None, Some(n)) => n as f64 * f64::from(radix) + f64::from(x),
            (None, None) => double * f64::from(radix) + f64::from(x),
        };
        exact = next;
    }
    Some(match exact {
        Some(n) => i64::try_from(n).map_or(Num::Uv(n), Num::Iv),
        None => Num::Nv(double),
    })
}

/// `[-+]?(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[eE][-+]?[0-9]+)?`, the whole text.
fn is_decimal(b: &[u8]) -> bool {
    fn digits(b: &[u8]) -> (usize, &[u8]) {
        let n = b.iter().take_while(|c| c.is_ascii_digit()).count();
        (n, &b[n..])
    }
    fn sign(b: &[u8]) -> &[u8] {
        match b {
            [b'+' | b'-', r @ ..] => r,
            _ => b,
        }
    }
    let (whole, mut r) = digits(sign(b));
    let mut frac = 0;
    if let [b'.', f @ ..] = r {
        (frac, r) = digits(f);
    }
    if whole + frac == 0 {
        return false;
    }
    if let [b'e' | b'E', e @ ..] = r {
        let (n, rest) = digits(sign(e));
        return n > 0 && rest.is_empty();
    }
    r.is_empty()
}

const IDLE_OFF_WORDS: [&str; 6] = ["off", "false", "no", "none", "disabled", "0"];
const IDLE_AUTO_WORDS: [&str; 5] = ["auto", "true", "yes", "1", "on"];
/// What another word of the two idle keys reads as.
const IDLE_INVALID: &str = "off";

/// settings::switch_read: the word a switch key's value reads as, and whether the value is not
/// exactly `true` or `false` (the old form); None for an unset value or any other word.
pub fn switch_read(k: &Key, v: &Val) -> Option<(PStr, bool)> {
    let (on, off) = k.switch?;
    if unset(v) || is_ref(v) {
        return None;
    }
    let raw = util::scalar(v)?;
    let x = util::trim(&util::lc(&raw));
    let one_of = |words: &[&str]| words.iter().any(|w| util::is(&x, w));
    let idle = matches!(k.name, "idle_handoff_turn" | "idle_compact");
    let word = if util::is(&x, "true") {
        PStr::ascii(on)
    } else if util::is(&x, "false") {
        PStr::ascii(off)
    } else if one_of(&[on, off]) {
        x.clone()
    } else if idle && one_of(&IDLE_AUTO_WORDS) {
        PStr::ascii(on)
    } else if idle && one_of(&IDLE_OFF_WORDS) {
        PStr::ascii(off)
    } else {
        return None;
    };
    let exact = util::is(&raw, "true") || util::is(&raw, "false");
    Some((word, matches!(v, Val::Bool(_)) || !exact))
}

/// settings::switch_form: `true` or `false`, the form the user is shown.
pub fn switch_form(k: &Key, v: &PStr) -> Option<&'static str> {
    let (word, _) = switch_read(k, &Val::Str(v.clone()))?;
    let (on, _) = k.switch?;
    Some(if util::is(&word, on) { "true" } else { "false" })
}

/// `trim(lc "$v")` as text; only a word this file knows is ever printed.
fn shown(v: &Val) -> String {
    String::from_utf8_lossy(&util::trim(&util::lc(&text_of(v))).b).into_owned()
}

/// The sources of one run.
struct Sources<'a> {
    flags: &'a Flags,
    file: &'a Options,
}

impl Sources<'_> {
    fn flag(&self, k: &Key) -> Val {
        self.flags
            .iter()
            .rev()
            .find(|(n, _)| *n == k.name)
            .map_or(Val::Null, |(_, v)| v.clone())
    }

    fn env(&self, k: &Key) -> Val {
        util::env(&k.env_name()).map_or(Val::Null, |v| Val::Str(PStr::bytes(&v)))
    }

    fn file(&self, k: &Key) -> Val {
        self.file.get(k.name).cloned().unwrap_or(Val::Null)
    }
}

/// settings::resolve.
pub fn resolve(ctx: &Ctx, flags: &Flags) -> Resolved {
    let file = options_source(ctx);
    let foreign = config_dir_foreign(&config_dir(), consent_dir(ctx).as_deref());
    let from = Sources { flags, file: &file };
    let mut r = Resolved {
        rows: Vec::with_capacity(KEYS.len()),
        notes: Vec::new(),
        ambiguous: file.ambiguous,
        config_key: file.key.clone(),
        legacy: Vec::new(),
        unsupported: Vec::new(),
    };
    for k in KEYS {
        let row = first_value(ctx, k, &from, foreign, &mut r.notes);
        r.rows.push(row);
    }
    old_words(&from, &mut r);
    for k in KEYS {
        if let Rule::Tighten { order } = k.rule {
            strictest(ctx, k, order, &from, &mut r);
        }
    }
    own_words(ctx, &mut r);
    match ticket_re(r.value("ticket_pattern")) {
        TicketRe::Invalid => r
            .notes
            .push("ticket_pattern: invalid, the default is used".into()),
        TicketRe::Unsupported => r.unsupported.push("ticket_pattern".into()),
        TicketRe::Default | TicketRe::Custom(_) => {}
    }
    let x = secret_extra(r.value("secret_extra_rules"));
    for n in x.invalid {
        r.notes
            .push(format!("secret_extra_rules: entry {n} dropped (invalid)"));
    }
    for (n, _) in x.unsupported {
        r.unsupported.push(format!("secret_extra_rules:{n}"));
    }
    r
}

/// watch::export::_default_values: every key at its default, as the report compares the settings in
/// force with them.
pub fn defaults(ctx: &Ctx) -> Resolved {
    let one = |key: &'static Key| {
        let default = super::settings_view::manifest_default(ctx, key);
        Row {
            key,
            value: coerce(key, &default).unwrap_or_else(|| default.clone()),
            source: Source::Default,
            default,
        }
    };
    Resolved {
        rows: KEYS.iter().map(one).collect(),
        notes: Vec::new(),
        ambiguous: false,
        config_key: None,
        legacy: Vec::new(),
        unsupported: Vec::new(),
    }
}

/// The manifest's default for a key, else its fallback, a number or text as @KEYS writes it.
fn default_of(ctx: &Ctx, k: &Key) -> Val {
    if let Some(d) = ctx.default_of(k.name) {
        return d.clone();
    }
    match k.kind {
        Kind::Num | Kind::Bool => Val::Num(jsonc::perl_num_from_literal(k.fallback)),
        _ => Val::Str(paths::named(ctx, k.fallback)),
    }
}

/// One key from its first source that has a value.
fn first_value(
    ctx: &Ctx,
    k: &'static Key,
    from: &Sources,
    foreign: bool,
    notes: &mut Vec<String>,
) -> Row {
    let n = k.name;
    let default = default_of(ctx, k);
    let (flag, env, saved) = (from.flag(k), from.env(k), from.file(k));
    let file_only = matches!(k.rule, Rule::FileOnly { .. } | Rule::NoFlag);
    if file_only && !(unset(&flag) && unset(&env)) {
        notes.push(format!("{n}: settings file only"));
    }
    let (mut v, mut s) = match k.rule {
        Rule::FileOnly { safe } if foreign => {
            let why = if util::env("CLAUDE_CONFIG_DIR").is_some_and(|d| !d.is_empty()) {
                "CLAUDE_CONFIG_DIR is not ~/.claude"
            } else {
                "HOME is not the account home"
            };
            notes.push(format!("{n}: {why}, safe value used"));
            (jsonc::s(safe), Source::Safe)
        }
        _ if !file_only && !unset(&flag) => (flag, Source::Flag),
        _ if !file_only && !unset(&env) => (env, Source::Env),
        _ if !unset(&saved) => (saved, Source::Settings),
        _ => (default.clone(), Source::Default),
    };
    // only the settings file (or a flag given more than once) holds a list or an object
    if let Val::Arr(l) = &v
        && k.class == Class::List
        && let Some(parts) = l.iter().map(util::plain).collect::<Option<Vec<PStr>>>()
    {
        notes.push(format!(
            "{n}: a JSON list, read as its entries joined with ;"
        ));
        let sep = PStr::ascii(";");
        let mut joined: Vec<&PStr> = Vec::new();
        for (i, p) in parts.iter().enumerate() {
            if i > 0 {
                joined.push(&sep);
            }
            joined.push(p);
        }
        v = Val::Str(util::cat(&joined));
    } else if is_ref(&v) {
        notes.push(format!("{n}: not a single value, default used"));
        (v, s) = (default.clone(), Source::Default);
    }
    let value = coerce(k, &v).unwrap_or_else(|| {
        let what = if k.kind == Kind::Bool {
            "true or false"
        } else {
            "a number"
        };
        notes.push(format!("{n}: not {what}, default used"));
        s = Source::Default;
        coerce(k, &default).unwrap_or(Val::Null)
    });
    Row {
        key: k,
        value,
        source: s,
        default,
    }
}

/// The switch keys as the word the plugin runs, and which of them still have an old form.
fn old_words(from: &Sources, r: &mut Resolved) {
    for k in KEYS.iter().filter(|k| k.switch.is_some()) {
        let mut vals = vec![from.file(k)];
        if !matches!(k.rule, Rule::FileOnly { .. } | Rule::NoFlag) {
            vals.extend([from.flag(k), from.env(k)]);
        }
        let mut note = None;
        for v in &vals {
            if !switch_read(k, v).is_some_and(|(_, old)| old) {
                continue;
            }
            let on =
                k.name == "idle_handoff_turn" && !matches!(v, Val::Bool(_)) && shown(v) == "on";
            note = Some(if on {
                "legacy-on"
            } else {
                note.unwrap_or("legacy-word")
            });
        }
        r.legacy.extend(note.map(|n| (k.name, n)));
    }
    for k in KEYS
        .iter()
        .filter(|k| k.switch.is_some() && !matches!(k.rule, Rule::Tighten { .. }))
    {
        let row = r.row(k.name);
        let Some((word, old)) = switch_read(k, &row.value) else {
            continue;
        };
        if old && matches!(row.source, Source::Flag | Source::Env) {
            let note = old_note(k, &row.value, &word);
            r.notes.push(note);
        }
        r.set(k.name, word, None);
    }
}

fn old_note(k: &Key, v: &Val, word: &PStr) -> String {
    format!(
        "{}: the old value {} reads as {}",
        k.name,
        shown(v),
        switch_form(k, word).unwrap_or("")
    )
}

/// A tighten key: the strictest valid value of every source wins; an invalid one counts as unset.
/// Every such key is a switch key (settings_table.rs; a test holds it).
fn strictest(ctx: &Ctx, k: &Key, order: &[&str], from: &Sources, r: &mut Resolved) {
    let default = match ctx.default_of(k.name) {
        None | Some(Val::Null) => Val::Str(paths::named(ctx, k.fallback)),
        Some(d) => d.clone(),
    };
    let mut best: Option<(usize, PStr, Source)> = None;
    for (s, v) in [
        (Source::Settings, from.file(k)),
        (Source::Flag, from.flag(k)),
        (Source::Env, from.env(k)),
        (Source::Default, default),
    ] {
        if unset(&v) || is_ref(&v) {
            continue;
        }
        let read = switch_read(k, &v);
        if let Some((word, true)) = &read
            && matches!(s, Source::Flag | Source::Env)
        {
            r.notes.push(old_note(k, &v, word));
        }
        let rank = read
            .as_ref()
            .and_then(|(w, _)| order.iter().position(|o| util::is(w, o)));
        let (Some((word, _)), Some(rank)) = (read, rank) else {
            if s != Source::Default {
                r.notes.push(format!(
                    "{}: '{}' value is not true or false, ignored",
                    k.name,
                    s.label()
                ));
            }
            continue;
        };
        if best.as_ref().is_none_or(|(b, _, _)| rank > *b) {
            best = Some((rank, word, s));
        }
    }
    let was = r.source(k.name);
    match best {
        Some((_, word, s)) => {
            if s != was && was != Source::Default {
                r.notes.push(format!(
                    "{}: the stricter {} ({}) is used",
                    k.name,
                    switch_form(k, &word).unwrap_or(""),
                    s.label()
                ));
            }
            r.set(k.name, word, Some(s));
        }
        None => r.set(k.name, PStr::ascii(order[0]), Some(Source::Default)),
    }
}

/// The keys with words of their own, read trimmed and case-folded: a blank value is the default,
/// another word is a fixed one with a note (never the value).
fn own_words(ctx: &Ctx, r: &mut Resolved) {
    for name in ["idle_handoff_turn", "idle_compact"] {
        let k = r.row(name).key;
        let mut x = util::trim(&util::lc(&r.text(name)));
        let mut source = None;
        if x.b.is_empty() {
            let d = match default_of(ctx, k) {
                Val::Null => jsonc::s("true"),
                d => d,
            };
            x = switch_read(k, &d).map_or_else(|| PStr::ascii("auto"), |(w, _)| w);
            source = Some(Source::Default);
        }
        if !util::is(&x, "auto") && !util::is(&x, "off") {
            let used = switch_form(k, &PStr::ascii(IDLE_INVALID)).unwrap_or("");
            r.notes.push(format!(
                "{name}: not true, false or a yes/no word, {used} used"
            ));
            x = PStr::ascii(IDLE_INVALID);
        }
        r.set(name, x, source);
    }
    for (name, words, blank) in [
        (
            "idle_handoff_near_limit",
            ["run", "skip-spend", "skip"],
            "run",
        ),
        (
            "summary_form",
            ["handoff", "native", "native-plus"],
            "handoff",
        ),
        ("restart_on_update", ["off", "shadow", "on"], "off"),
    ] {
        let mut x = util::trim(&util::lc(&r.text(name)));
        let mut source = None;
        if x.b.is_empty() {
            x = PStr::ascii(blank);
            source = Some(Source::Default);
        }
        if !words.iter().any(|w| util::is(&x, w)) {
            r.notes.push(format!(
                "{name}: not {}, {} or {}, {blank} used",
                words[0], words[1], words[2]
            ));
            x = PStr::ascii(blank);
        }
        r.set(name, x, source);
    }
}
