//! settings, what a person is shown (plugin/helper/lib/settings.pm): a value as `/status` and `settings
//! show` print it, the rows, their warnings, the settings flow's view, why a write would be refused, and
//! the report's export of the values with the flags of the clamp (watch/export.pm `clamped_keys`).
//! Read-only.
//!
//! A pattern of the user's that this helper cannot judge ([`Pat::Unsupported`]) has no text here:
//! [`show_value`] answers `Err(Unsupported)`, and a command hands the call to Perl.

use super::cachestate::{self, float};
use super::ctx::Ctx;
use super::settings::{Class, KEYS, Key, Kind, Resolved, Rule, SECTIONS, Source, key};
use super::settings_read::{coerce, decimal, limits, num_clamped, switch_read, unset, whole};
use super::settings_rules::{PATTERN_MAX, Pat, TICKET_DEFAULT, Unsupported, list, pattern_ok};
use super::settings_source::{
    Options, config_dir, config_dir_foreign, consent_dir, inline_key, of_plugin, options_source,
};
use super::spec::Spec;
use super::{paths, util};
use crate::jsonc::{self, Num, PStr, Val, fmt_num};
use crate::plat::fs;
use crate::rx::Reads;
use crate::watch::thresholds::{Constants, Points, Thresholds, fallback};
use std::collections::BTreeSet;

/// A part of a line.
pub trait Text {
    fn p(&self) -> PStr;
}

impl Text for str {
    /// A literal of the source: characters only when it is not ASCII, as under Perl's `use utf8`.
    fn p(&self) -> PStr {
        PStr {
            b: self.as_bytes().to_vec(),
            utf8: !self.is_ascii(),
        }
    }
}

impl Text for String {
    fn p(&self) -> PStr {
        self.as_str().p()
    }
}

impl Text for PStr {
    fn p(&self) -> PStr {
        self.clone()
    }
}

impl<T: Text + ?Sized> Text for &T {
    fn p(&self) -> PStr {
        (**self).p()
    }
}

/// Texts joined as Perl's `.` joins them.
macro_rules! line {
    ($($x:expr),* $(,)?) => {
        $crate::corelib::util::cat(&[$(&$crate::corelib::settings_view::Text::p(&$x)),*])
    };
}
pub(crate) use line;

/// Perl's `join(', ', @parts)`.
pub fn commas(parts: &[PStr]) -> PStr {
    util::join_with(", ", parts)
}

/// `"$v"`; empty for undef, a list and an object.
pub fn text_of(v: &Val) -> PStr {
    util::scalar(v).unwrap_or_else(|| PStr::ascii(""))
}

pub(super) fn is_ref(v: &Val) -> bool {
    matches!(v, Val::Bool(_) | Val::Arr(_) | Val::Obj(_) | Val::Map(_))
}

fn control(c: u8) -> bool {
    c < 0x20 || c == 0x7f
}

/// `s/[\x00-\x1f\x7f]/ /g`
fn no_control(p: PStr) -> PStr {
    let b =
        p.b.into_iter()
            .map(|c| if control(c) { b' ' } else { c })
            .collect();
    PStr { b, utf8: p.utf8 }
}

/// `/\A-?[0-9]+(\.[0-9]+)?\z/`: the number.
fn plain_number(v: &Val) -> Option<Num> {
    cachestate::decimal(v, false)
}

/// `0 + $v` of a number key's value in force: the number itself, never read back from its text (`1e+20`).
fn perl_number(v: &Val) -> Num {
    match v {
        Val::Num(n) => jsonc_zero(*n),
        v => Num::Nv(util::number_of(Some(v))),
    }
}

/// settings::manifest_default: the manifest's, else the table's.
pub fn manifest_default(ctx: &Ctx, k: &Key) -> Val {
    if let Some(d) = ctx.default_of(k.name) {
        return d.clone();
    }
    match k.kind {
        Kind::Num | Kind::Bool => Val::Num(jsonc::perl_num_from_literal(k.fallback)),
        // (as the table writes it: Perl's manifest_default leaves `<plugin>` in)
        _ => jsonc::s(k.fallback),
    }
}

/// settings::show_value: true or false; a number; a path (`~` for the home) or `empty`; a list's entry
/// count, never its entries; ticket_pattern `built-in`, `custom` or `invalid`; any other text cut to
/// 40 characters.
pub fn show_value(k: &Key, v: &Val) -> Result<PStr, Unsupported> {
    let lit = |s: &str| Ok(s.p());
    if k.kind == Kind::Bool {
        let on = match v {
            Val::Null => false,
            v => coerce(k, v).is_some_and(|v| util::truthy(Some(&v))),
        };
        return lit(if on { "true" } else { "false" });
    }
    if k.name == "ticket_pattern" {
        let own = util::plain(v).filter(|p| !unset(v) && !util::is(p, TICKET_DEFAULT));
        let Some(p) = own else {
            return lit("built-in");
        };
        return match pattern_ok(&p, PATTERN_MAX, Reads::Groups) {
            Pat::Ok(_) => lit("custom"),
            Pat::Invalid => lit("invalid"),
            Pat::Unsupported => Err(Unsupported),
        };
    }
    if k.class == Class::List {
        return Ok(match list(v).len() {
            0 => "empty".p(),
            1 => "1 entry".p(),
            n => format!("{n} entries").p(),
        });
    }
    if unset(v) || is_ref(v) {
        return lit("empty");
    }
    match k.kind {
        Kind::Dir | Kind::File => {
            let p = fs::expand_tilde(&text_of(v).b);
            Ok(no_control(util::abbrev(&p)))
        }
        Kind::Num => Ok(plain_number(v).map_or("not a number".p(), |n| {
            fmt_num(whole(k.name, jsonc_zero(n))).p()
        })),
        _ => {
            if let Some(f) = form(k, v) {
                return lit(f);
            }
            let s = no_control(util::trim(&crate::rx::text(&text_of(v))));
            Ok(if util::length(&s) > 40 {
                line!(util::head(&s, 39), "\u{2026}")
            } else {
                s
            })
        }
    }
}

/// `0 + $v`
fn jsonc_zero(n: Num) -> Num {
    match n {
        Num::Nv(f) => jsonc::nv_add_zero(f),
        n => n,
    }
}

/// settings::switch_form of any value.
pub fn form(k: &Key, v: &Val) -> Option<&'static str> {
    let (word, _) = switch_read(k, v)?;
    let (on, _) = k.switch?;
    Some(if util::is(&word, on) { "true" } else { "false" })
}

/// One of effective_rows' rows; the texts as `show_value` prints them.
#[derive(Clone, Debug)]
pub struct Shown {
    pub key: &'static Key,
    pub value: PStr,
    pub source: Source,
    pub default: PStr,
    /// By the value alone.
    pub at_default: bool,
    /// What a number outside its min and max was clamped from.
    pub clamped_from: Option<Num>,
    /// Among the saved options.
    pub saved: bool,
    pub saved_empty: bool,
}

/// %SOURCE_LABEL.
pub fn source_label(s: Source) -> &'static str {
    match s {
        Source::Settings => "your settings.json",
        Source::Default => "default",
        Source::Env => "plugin option",
        Source::Flag => "flag",
        Source::Safe => "safe value",
    }
}

/// settings::effective_rows: the value each key has for the plugin, where it comes from and the
/// manifest's default, in KEYS' order.
pub fn effective_rows(ctx: &Ctx, r: &Resolved, o: &Options) -> Result<Vec<Shown>, Unsupported> {
    let mut rows = Vec::new();
    for row in &r.rows {
        let k = row.key;
        let saved = o.get(k.name).filter(|_| !o.ambiguous);
        // a hidden key (not in /config) only once a value is saved or given for it
        if k.hidden && matches!(row.source, Source::Default | Source::Safe) && saved.is_none() {
            continue;
        }
        let (mut value, mut from) = (None, None);
        if k.kind == Kind::Num
            && row.value != Val::Null
            && let Some((used, clamped)) = num_clamped(ctx, r, k.name)
        {
            value = Some(fmt_num(used).p());
            from = clamped.then(|| whole(k.name, perl_number(&row.value)));
        }
        let value = match value {
            Some(v) => v,
            None => show_value(k, &row.value)?,
        };
        let default = show_value(k, &manifest_default(ctx, k))?;
        rows.push(Shown {
            key: k,
            source: row.source,
            at_default: from.is_none() && util::eq(&value, &default),
            value,
            default,
            clamped_from: from,
            saved: saved.is_some(),
            saved_empty: saved.is_some_and(|v| matches!(v, Val::Str(p) if p.b.is_empty())),
        });
    }
    Ok(rows)
}

/// settings::row_text: `<value>[, clamped from N] (<source>; default <default>)`, or `(default)`.
pub fn row_text(w: &Shown) -> PStr {
    let from = w
        .clamped_from
        .map_or(String::new(), |n| format!(", clamped from {}", fmt_num(n)));
    if w.at_default && w.source == Source::Default {
        return line!(w.value, from, " (default)");
    }
    let label = source_label(w.source);
    line!(w.value, from, " (", label, "; default ", w.default, ")")
}

/// `"<key>", "<key>"`: the plugin's keys in pluginConfigs.
pub fn quoted_keys(keys: &[PStr]) -> PStr {
    let quoted = |k: &PStr| line!("\"", crate::rx::text(k), "\"");
    commas(&keys.iter().map(quoted).collect::<Vec<_>>())
}

/// settings::value_warnings: the lines about an ambiguous options key, a saved "" and a value saved in
/// a form Claude Code reads as unset. `store`: ctx::store_cmd.
pub fn value_warnings(ctx: &Ctx, rows: &[Shown], o: &Options, store: Option<&PStr>) -> Vec<PStr> {
    let mut l = Vec::new();
    let store = store.map(crate::rx::text);
    if o.ambiguous {
        l.push(line!(
            "warning: several plugin option keys in your settings.json (",
            quoted_keys(&o.candidates),
            "): every key is at its default; remove the one no longer used"
        ));
    }
    for w in rows.iter().filter(|w| w.saved_empty) {
        let n = w.key.name;
        // a hidden key is not in the manifest: no /config row, nothing passed to the hooks
        let hooks = if w.key.hidden {
            ""
        } else {
            "Claude Code passes \"\" to the hooks; "
        };
        let how = match (&w.key.rule, &store) {
            (Rule::FileOnly { .. }, _) => {
                "/config or by hand (a consent key: the plugin never writes it)".p()
            }
            (_, Some(s)) => line!("! ", s, format!(" settings reset {n} --apply")),
            _ => format!("a settings reset of {n}").p(),
        };
        let lead = format!("warning: {n}: saved empty, the plugin uses the default; {hooks}");
        l.push(line!(lead, "clear it with ", how));
    }
    let old = old_values(ctx, o);
    let names = |want: &dyn Fn(&Old) -> bool| {
        let all = old.iter().filter(|x| want(x));
        all.map(|x| x.key.name).collect::<Vec<_>>()
    };
    let form = "saved in a form from before 0.1.6; Claude Code reads such a value as unset";
    let own = names(&|x| x.to.is_some() && !x.consent);
    if !own.is_empty() {
        let how = match &store {
            Some(s) => line!("! ", s, " settings migrate --apply"),
            None => "a settings migrate --apply".p(),
        };
        l.push(line!(
            format!("warning: {}: {form}, so the hooks run the ", own.join(", ")),
            "default (only /status and the skills read it as before); ",
            how,
            " saves the new form"
        ));
    }
    let consent = names(&|x| x.to.is_some() && x.consent);
    if !consent.is_empty() {
        let what = if consent.len() > 1 {
            "consent keys"
        } else {
            "a consent key"
        };
        let keys = consent.join(", ");
        let lead = format!("warning: {keys}: {form} (the default); {what}");
        l.push(line!(lead, ": pick the value again in /config"));
    }
    let other = names(&|x| x.to.is_none());
    if !other.is_empty() {
        l.push(line!(
            format!(
                "warning: {}: saved as a value not on its ",
                other.join(", ")
            ),
            "list; Claude Code reads it as unset, so the hooks run the default ",
            "(/status reads it by its own rule); pick a value in /config"
        ));
    }
    l
}

/// A saved value that Claude Code reads as unset, being none of the key's options as written.
#[derive(Clone, Debug)]
pub struct Old {
    pub key: &'static Key,
    /// The form to save when the plugin reads the value as one of the options.
    pub to: Option<PStr>,
    pub consent: bool,
}

/// settings::old_values.
pub fn old_values(ctx: &Ctx, o: &Options) -> Vec<Old> {
    let mut out = Vec::new();
    if o.ambiguous {
        return out;
    }
    for k in KEYS {
        let Some(v) = o.get(k.name) else { continue };
        let Some(Val::Arr(opts)) = ctx.user_config(k.name).and_then(|c| c.get("options")) else {
            continue;
        };
        let has = |t: &PStr| opts.iter().any(|x| util::eq(&text_of(x), t));
        if unset(v) || (!is_ref(v) && has(&text_of(v))) {
            continue;
        }
        let to = if k.switch.is_some() {
            form(k, v).map(PStr::ascii)
        } else if is_ref(v) {
            None
        } else {
            Some(util::trim(&util::lc(&text_of(v))))
        };
        out.push(Old {
            key: k,
            to: to.filter(has),
            consent: matches!(k.rule, Rule::FileOnly { .. }),
        });
    }
    out
}

/// config_key_info's states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// No file, no pluginConfigs or no key for the plugin.
    Absent,
    /// The path exists but cannot be read as a file.
    Unreadable,
    /// The file, its pluginConfigs, the plugin's entry or that entry's options is no object.
    Unparseable,
    /// Two or more keys for the plugin.
    Ambiguous,
    Found,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            State::Absent => "absent",
            State::Unreadable => "unreadable",
            State::Unparseable => "unparseable",
            State::Ambiguous => "ambiguous",
            State::Found => "found",
        }
    }
}

/// settings::config_key_info: what a writer finds, and the plugin's key.
pub fn config_key_info(ctx: &Ctx) -> (State, Option<PStr>) {
    let inline = inline_key(ctx);
    let file = util::join(&[&config_dir(), b"/settings.json"]);
    let Some(raw) = fs::read_file(&file, None) else {
        let p = fs::path(&file);
        if p.exists() || p.is_symlink() {
            return (State::Unreadable, None);
        }
        return (State::Absent, inline);
    };
    let doc = jsonc::decode_as_perl(&raw).ok().filter(util::is_hash);
    let configs = match doc.as_ref().map(|d| d.get("pluginConfigs")) {
        Some(None | Some(Val::Null)) => &[][..],
        Some(Some(Val::Map(kv))) => kv,
        _ => return (State::Unparseable, None),
    };
    let entry = |k: &PStr| {
        let e = configs.iter().rev().find(|(n, _)| util::eq(n, k))?;
        let options = e.1.get("options");
        let ok = util::is_hash(&e.1) && options.is_none_or(util::is_hash);
        Some(if ok { State::Found } else { State::Unparseable })
    };
    if let Some(k) = inline {
        return (entry(&k).unwrap_or(State::Absent), Some(k));
    }
    let mut own = configs.iter().filter(|(k, _)| of_plugin(k, &ctx.brand));
    match (own.next(), own.next()) {
        (None, _) => (State::Absent, None),
        (Some((k, _)), None) => (entry(k).unwrap_or(State::Absent), Some(k.clone())),
        _ => (State::Ambiguous, None),
    }
}

/// settings::write_refused: why the settings writer refuses the settings file, the first that holds.
pub fn write_refused(ctx: &Ctx, state: State) -> Option<&'static str> {
    if config_dir_foreign(&config_dir(), consent_dir(ctx).as_deref()) {
        let given = util::env("CLAUDE_CONFIG_DIR").is_some_and(|d| !d.is_empty());
        return Some(if given {
            "config-dir-foreign"
        } else {
            "home-foreign"
        });
    }
    match state {
        State::Unreadable | State::Unparseable => Some(state.label()),
        _ if inline_key(ctx).is_some() => Some("inline"),
        State::Ambiguous => Some(state.label()),
        _ => None,
    }
}

// ------------------------------------------------------------------ the export

/// settings::export_view: the exported value of every key whose class is not `Drop`: a number or a bool
/// as it is; an enum's value when it is on its list, else `other`; a path `unset`, `default`,
/// `custom-in-home` or `custom`; a list's entry count.
pub fn export_view(ctx: &Ctx, r: &Resolved) -> Vec<(&'static Key, Val)> {
    let clean = |p: &[u8]| fs::clean_path(p, None);
    let home = fs::home();
    let one = |k: &'static Key| {
        let v = r.value(k.name);
        let out = match k.class {
            Class::Drop => return None,
            Class::Num => util::plain(v).map_or(Val::Null, |_| {
                Val::Num(
                    plain_number(v).map_or_else(|| Num::Nv(util::number_of(Some(v))), jsonc_zero),
                )
            }),
            Class::Bool => Val::Bool(util::truthy(Some(v))),
            Class::Enum => {
                let c = if k.switch.is_some() {
                    form(k, v).map(PStr::ascii)
                } else {
                    Some(util::trim(&util::lc(&text_of(v))))
                };
                let c = c.filter(|c| k.options.iter().any(|o| util::is(c, o)));
                Val::Str(c.unwrap_or_else(|| PStr::ascii("other")))
            }
            Class::List => Val::Num(Num::Iv(list(v).len() as i64)),
            Class::Path => {
                let default = fs::expand_tilde(&text_of(&manifest_default(ctx, k)).b);
                let p = text_of(v).b;
                let inside = || {
                    let under = clean(&p).map(|c| util::join(&[&c, b"/"]));
                    let home = util::join(&[&home, b"/"]);
                    under.is_some_and(|u| u.starts_with(&home))
                };
                jsonc::s(if p.is_empty() {
                    "unset"
                } else if !default.is_empty() && clean(&p) == clean(&default) {
                    "default"
                } else if !home.is_empty() && home != b"/" && inside() {
                    "custom-in-home"
                } else {
                    "custom"
                })
            }
        };
        Some((k, out))
    };
    KEYS.iter().filter_map(one).collect()
}

/// watch::export::clamped_keys: the number keys the clamp moves: a value outside the manifest's min and
/// max, a window below the floor, a handoff turn's tokens outside their bounds, and the soft max and
/// the target when they are not what the clamp gives for the configured window.
pub fn clamped_keys(ctx: &Ctx, r: &Resolved, spec: Option<&Spec>) -> BTreeSet<&'static str> {
    let all = export_view(ctx, r);
    let value = |name: &str| all.iter().find(|(k, _)| k.name == name).map(|(_, v)| v);
    // a whole-number key rounded down first, as config.ts reads it
    let number = |name: &str| plain_number(value(name)?).map(|n| float(whole(name, n)));
    let mut out = BTreeSet::new();
    for k in KEYS.iter().filter(|k| k.class == Class::Num) {
        let Some(x) = number(k.name) else { continue };
        let (lo, hi) = limits(ctx, k.name);
        if lo.is_some_and(|lo| x < float(lo)) || hi.is_some_and(|hi| x > float(hi)) {
            out.insert(k.name);
        }
    }
    let c = Constants::of(spec);
    if number("native_window_tokens").is_some_and(|w| w > 0.0 && w < c.window_floor) {
        out.insert("native_window_tokens");
    }
    let outside = |h: f64| h < c.handoff_tokens_min || h > c.handoff_tokens_max;
    if number("handoff_turn_max_tokens").is_some_and(outside) {
        out.insert("handoff_turn_max_tokens");
    }
    let (soft, target) = (
        number("compact_soft_max_tokens"),
        number("compact_target_tokens"),
    );
    let (Some(soft), Some(target)) = (soft, target) else {
        return out;
    };
    let raw = |name: &str| value(name).and_then(plain_number).map(float);
    let word = |name: &str, w: &str| value(name).is_some_and(|v| util::is(&text_of(v), w));
    let points = Points {
        triggers_off: word("triggers", "false"),
        window: raw("native_window_tokens"),
        handoff_off: word("handoff_turn", "false") || word("handoff_turn", "off"),
        handoff_max: raw("handoff_turn_max_tokens"),
        soft_max: raw("compact_soft_max_tokens").unwrap_or(soft),
        target: raw("compact_target_tokens").unwrap_or(target),
    };
    if let Some(Thresholds::On {
        soft_max,
        target: used,
        ..
    }) = fallback(&points, &c, None)
    {
        if soft_max != soft {
            out.insert("compact_soft_max_tokens");
        }
        if used < target {
            out.insert("compact_target_tokens");
        }
    }
    out
}

// ------------------------------------------------------------------ the settings flow's view

/// Which keys the view has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    All,
    Common,
    Advanced,
}

/// settings::view: the data of the settings flow. (Perl's section `other`, for a key without one, has no
/// key: a test of settings.rs holds every key to a section.)
pub struct View {
    pub config_key: Option<PStr>,
    pub state: State,
    pub inline: bool,
    pub foreign: bool,
    pub write_refused: Option<&'static str>,
    /// A section's id and title, and its keys' rows.
    pub sections: Vec<(&'static str, &'static str, Vec<ViewRow>)>,
    pub notes: Vec<String>,
    pub old_form: Vec<&'static str>,
}

/// One key of the view.
pub struct ViewRow {
    pub key: &'static Key,
    pub tier: &'static str,
    pub title: Val,
    pub default: Val,
    pub limits: (Option<Num>, Option<Num>),
    pub value: Val,
    pub source: Source,
    pub clamped: bool,
}

impl ViewRow {
    /// The key's class: `consent`, `protective` or none.
    pub fn class(&self) -> Option<&'static str> {
        match self.key.rule {
            Rule::FileOnly { .. } => Some("consent"),
            Rule::NoFlag => Some("protective"),
            _ => None,
        }
    }

    fn val(&self) -> Val {
        let k = self.key;
        let kind = match k.class {
            Class::Num => "number",
            Class::Bool => "boolean",
            Class::Enum => "enum",
            Class::Path => "path",
            Class::List => "list",
            Class::Drop => "text",
        };
        let num = |n: Option<Num>| n.map_or(Val::Null, Val::Num);
        let options = k.options.iter().map(|o| jsonc::s(o)).collect();
        jsonc::obj(vec![
            ("key", jsonc::s(k.name)),
            ("title", self.title.clone()),
            ("section", jsonc::opt_str(k.section.map(|s| s.0))),
            ("tier", jsonc::s(self.tier)),
            ("kind", jsonc::s(kind)),
            ("default", self.default.clone()),
            ("min", num(self.limits.0)),
            ("max", num(self.limits.1)),
            (
                "values",
                if k.options.is_empty() {
                    Val::Null
                } else {
                    Val::Arr(options)
                },
            ),
            ("value", self.value.clone()),
            ("source", jsonc::s(self.source.label())),
            ("clamped", Val::Bool(self.clamped)),
            ("class", jsonc::opt_str(self.class())),
        ])
    }
}

/// settings::view of the resolved settings.
pub fn view(ctx: &Ctx, r: &Resolved, tier: Tier) -> View {
    let spec = Spec::load(ctx).ok();
    let clamped = clamped_keys(ctx, r, spec.as_ref());
    let wanted = |t: &str| match tier {
        Tier::All => true,
        Tier::Common => t == "common",
        Tier::Advanced => t == "advanced",
    };
    let row = |k: &'static Key, tier: &'static str| {
        let own = r.row(k.name);
        let (mut default, mut value) = (own.default.clone(), own.value.clone());
        let switch = |v: Val| match form(k, &v) {
            Some(f) => jsonc::s(f),
            None => v,
        };
        match k.kind {
            Kind::Bool => {
                let on = coerce(k, &default);
                default = Val::Bool(util::truthy(on.as_ref()));
                value = Val::Bool(util::truthy(Some(&value)));
            }
            _ if k.switch.is_some() => (default, value) = (switch(default), switch(value)),
            Kind::Num => {
                if let Some(n) = plain_number(&default) {
                    default = Val::Num(jsonc_zero(n));
                }
                if let Some(n) = decimal(&value) {
                    value = Val::Num(whole(k.name, n));
                }
            }
            _ => {}
        }
        let title = ctx.user_config(k.name).and_then(|c| c.get("title"));
        ViewRow {
            key: k,
            tier,
            title: title.cloned().unwrap_or(Val::Null),
            default,
            limits: limits(ctx, k.name),
            value,
            source: own.source,
            clamped: clamped.contains(k.name),
        }
    };
    let section = |&(id, title): &(&'static str, &'static str)| {
        let own = KEYS.iter().filter(|k| !k.hidden);
        let own = own.filter_map(|k| Some((k, k.section.filter(|s| s.0 == id && wanted(s.1))?.1)));
        let rows: Vec<ViewRow> = own.map(|(k, t)| row(k, t)).collect();
        (!rows.is_empty()).then_some((id, title, rows))
    };
    let (state, config_key) = config_key_info(ctx);
    let old = old_values(ctx, &options_source(ctx));
    View {
        config_key,
        state,
        inline: inline_key(ctx).is_some(),
        foreign: config_dir_foreign(&config_dir(), consent_dir(ctx).as_deref()),
        write_refused: write_refused(ctx, state),
        sections: SECTIONS.iter().filter_map(section).collect(),
        notes: r.notes.clone(),
        old_form: old
            .iter()
            .filter(|x| x.to.is_some())
            .map(|x| x.key.name)
            .collect(),
    }
}

impl View {
    /// The object `settings show --json` prints.
    pub fn val(&self) -> Val {
        let names = |l: &[&str]| Val::Arr(l.iter().map(|n| jsonc::s(n)).collect());
        let section = |(id, title, rows): &(&str, &str, Vec<ViewRow>)| {
            let keys: Vec<&str> = rows.iter().map(|r| r.key.name).collect();
            jsonc::obj(vec![
                ("id", jsonc::s(id)),
                ("title", jsonc::s(title)),
                ("keys", names(&keys)),
            ])
        };
        let rows = self.sections.iter().flat_map(|s| &s.2);
        let rows = rows.map(|r| (r.key.name, r.val())).collect();
        let file = util::join(&[&config_dir(), b"/settings.json"]);
        let note = |n: &String| Val::Str(n.p());
        jsonc::obj(vec![
            ("config_file", Val::Str(PStr::bytes(&file))),
            (
                "config_key",
                self.config_key.clone().map_or(Val::Null, Val::Str),
            ),
            ("config_key_state", jsonc::s(self.state.label())),
            ("inline", Val::Bool(self.inline)),
            ("config_dir_foreign", Val::Bool(self.foreign)),
            ("write_refused", jsonc::opt_str(self.write_refused)),
            (
                "sections",
                Val::Arr(self.sections.iter().map(section).collect()),
            ),
            ("settings", jsonc::obj(rows)),
            ("unsectioned", Val::Arr(Vec::new())),
            ("notes", Val::Arr(self.notes.iter().map(note).collect())),
            ("old_form", names(&self.old_form)),
        ])
    }

    /// The text of `settings show --tier`: a heading per section, a line per key, then the notes.
    pub fn lines(&self) -> Vec<PStr> {
        let mut out = Vec::new();
        for (_, title, rows) in &self.sections {
            out.push(title.p());
            for r in rows {
                let why = r
                    .class()
                    .map_or(String::new(), |c| format!("; {c} key, settings file only"));
                let value = text_of(&r.value);
                let value = if value.b.is_empty() {
                    "(empty)".p()
                } else {
                    value
                };
                let (name, source) = (r.key.name, r.source.label());
                out.push(line!("  ", name, " = ", value, format!(" ({source}{why})")));
            }
        }
        out.push(match &self.config_key {
            Some(k) => line!("pluginConfigs key: ", k),
            None => format!("pluginConfigs key: none ({})", self.state.label()).p(),
        });
        out.extend(self.write_refused.map(|w| line!("writes refused: ", w)));
        out.extend(self.notes.iter().map(|n| line!("note: ", n)));
        out
    }
}

/// A number key's default as `clamp_notes` compares it.
pub fn default_number(ctx: &Ctx, name: &str) -> Option<f64> {
    let k = key(name)?;
    decimal(&manifest_default(ctx, k)).map(float)
}

/// paths::named of a default's text.
pub fn named(ctx: &Ctx, v: &Val) -> Vec<u8> {
    match std::str::from_utf8(&text_of(v).b) {
        Ok(s) => paths::named(ctx, s).b,
        Err(_) => text_of(v).b,
    }
}
