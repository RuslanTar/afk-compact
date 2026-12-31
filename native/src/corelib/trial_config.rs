//! The local shadow trial, its config and the texts it names (plugin/helper/lib/trial.pm, whose header has
//! the rules): `<home>/.cache/<brand>-trial/trial.json`, the checks that keep it to the account's own
//! config, the old skill's two files and the native prompt's two parts, each read against its sum. No file
//! there: no trial, and nothing of this runs.
//!
//! Perl's `$` takes a final newline and its `\d` any script's digits: the newline is taken here too, the
//! digits are ASCII alone.

use super::ctx::Ctx;
use super::gsd::{Hash, cat};
use super::rc::RunCtx;
use super::{settings_source as source, util};
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs;
use crate::watch::io;
use crate::{sha, timefmt};

const CONFIG_MAX: usize = 65536;
const SKILL_MAX: usize = 262_144;
const PROMPT_MAX: usize = 131_072;
/// The two files of the old skill, under its folder.
const OLD_FILES: [&str; 2] = [
    "create-handoff/SKILL.md",
    "create-handoff/references/handoff-template.md",
];
const KEYS: [&str; 12] = [
    "v",
    "on",
    "trial_until",
    "installed",
    "handoff_root",
    "log_dir",
    "cc_versions",
    "skip_repos",
    "m3",
    "native_tail",
    "old_skill",
    "native_prompt",
];
/// The first Claude Code version whose served prompt [`served`] can read.
const PAYLOAD_FROM: [u32; 3] = [2, 1, 321];

/// A folder of the owner's and the sums of the files that may be read there.
#[derive(Clone, Debug)]
pub struct Files {
    dir: PStr,
    sums: Val,
}

impl Files {
    fn sum(&self, rel: &str) -> Option<PStr> {
        util::plain_at(&self.sums, rel)
    }
}

/// A trial that is on.
#[derive(Clone, Debug)]
pub struct Config {
    pub installed: Option<PStr>,
    pub handoff_root: PStr,
    log_dir: PStr,
    pub cc_versions: Vec<PStr>,
    skip_repos: Vec<PStr>,
    pub m3: bool,
    pub native_tail: bool,
    old_skill: Option<Files>,
    native_prompt: Option<Files>,
}

/// What the config says. A config that is not valid never counts as on.
#[derive(Clone, Debug)]
pub enum Trial {
    Absent,
    Off(&'static str),
    Bad(PStr),
    On(Box<Config>),
}

impl Trial {
    /// Its state and why, for one that is not on.
    pub fn told(&self) -> (&'static str, Option<PStr>) {
        match self {
            Trial::Absent => ("absent", None),
            Trial::Off(why) => ("off", Some(PStr::ascii(why))),
            Trial::Bad(why) => ("bad", Some(why.clone())),
            Trial::On(_) => ("on", None),
        }
    }
}

// ------------------------------------------------------------------ places and forms

/// trial::dir: `<home>/.cache/<brand>-trial`.
pub fn dir(ctx: &Ctx) -> PStr {
    let home = PStr::bytes(&fs::home());
    cat!(home, "/.cache/", ctx.brand, "-trial")
}

/// `$` before a final newline.
pub fn line(b: &[u8]) -> &[u8] {
    b.strip_suffix(b"\n").unwrap_or(b)
}

/// inside: a path at a root or below it, by whole parts.
pub fn inside(p: &[u8], root: &[u8]) -> bool {
    if p.is_empty() || root.is_empty() {
        return false;
    }
    let cut = |b: &[u8]| b[..b.iter().rposition(|c| *c != b'/').map_or(0, |i| i + 1)].to_vec();
    let (p, root) = (cut(p), cut(root));
    let below = p.strip_prefix(root.as_slice());
    root.is_empty() || below.is_some_and(|r| r.is_empty() || r[0] == b'/')
}

/// _real: a path's real one; None for an empty path.
pub fn real(p: &[u8]) -> Option<Vec<u8>> {
    fs::real_path(p)
}

/// _hex64.
pub fn hex64(b: &[u8]) -> bool {
    let b = line(b);
    b.len() == 64 && b.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

/// _date.
fn date(b: &[u8]) -> bool {
    let b = line(b);
    let at = |(i, c): (usize, &u8)| match i {
        4 | 7 => *c == b'-',
        _ => c.is_ascii_digit(),
    };
    b.len() == 10 && b.iter().enumerate().all(at)
}

/// _abs.
fn abs(b: &[u8]) -> bool {
    b.starts_with(b"/") && !b.iter().any(|c| matches!(c, 0 | b'\n'))
}

/// _rel: a path below a folder, with no `.` or `..` part.
pub fn rel(b: &[u8]) -> bool {
    let dots = |p: &[u8]| p == b"." || p == b"..";
    !b.is_empty()
        && !b.starts_with(b"/")
        && !b.split(|c| *c == b'/').any(dots)
        && !b.iter().any(|c| matches!(c, 0 | b'\n' | b'\\'))
}

/// `$v` when it is defined, no reference and of this form.
fn form(v: &Val, ok: fn(&[u8]) -> bool) -> Option<PStr> {
    v.plain().filter(|p| ok(&p.b))
}

/// An object's keys as `sort keys` gives them.
fn keys(v: &Val) -> Vec<&PStr> {
    let mut k: Vec<&PStr> = v.entries().iter().map(|(k, _)| k).collect();
    k.sort_by(|a, b| a.key_form().cmp(&b.key_form()));
    k
}

// ------------------------------------------------------------------ the config

/// _sums: what is wrong with a list of sums.
fn sums(h: &Val, what: &str) -> Option<String> {
    if !Hash::is_hash(h) {
        return Some(format!("{what}.sha256 is not an object"));
    }
    keys(h).into_iter().find_map(|k| {
        if !rel(&k.b) {
            return Some(format!("{what}.sha256 has a bad path"));
        }
        let bad = form(h.at_key(k), hex64).is_none();
        bad.then(|| format!("{what}.sha256 has a bad sum"))
    })
}

/// `old_skill` and `native_prompt`.
fn files(j: &Val, key: &str) -> Result<Option<Files>, PStr> {
    if j.get(key).is_none() {
        return Ok(None);
    }
    let o = j.at(key);
    let Some(dir) = form(o.at("dir"), abs) else {
        return Err(PStr::ascii(key));
    };
    let known = |k: &&PStr| util::is(k, "dir") || util::is(k, "sha256");
    if let Some(k) = keys(o).into_iter().find(|k| !known(k)) {
        return Err(cat!("unknown-key:", key, ".", k));
    }
    let list = o.at("sha256");
    match sums(list, key) {
        Some(e) => Err(PStr::ascii(&e)),
        None => Ok(Some(Files {
            dir,
            sums: list.clone(),
        })),
    }
}

/// parse: the config on `today`. A key it does not know is refused, so a typo never passes as a setting.
fn parse(raw: &[u8], today: &str) -> Trial {
    let bad = |why: &str| Trial::Bad(PStr::ascii(why));
    let j = jsonc::decode_str(&util::text(raw)).unwrap_or(Val::Null);
    if !Hash::is_hash(&j) {
        return bad("not-json");
    }
    let known = |k: &PStr| KEYS.iter().any(|n| util::is(k, n));
    if let Some(k) = keys(&j).into_iter().find(|k| !known(k)) {
        return Trial::Bad(cat!("unknown-key:", k));
    }
    if !j.at("v").plain().is_some_and(|v| util::is(&v, "1")) {
        return bad("version");
    }
    match j.at("on") {
        Val::Bool(true) => {}
        Val::Bool(false) => return Trial::Off("off"),
        _ => return bad("on"),
    }
    let Some(until) = form(j.at("trial_until"), date) else {
        return bad("trial_until");
    };
    if today.as_bytes() > until.b.as_slice() {
        return Trial::Off("ended");
    }
    let installed = form(j.at("installed"), date);
    if j.get("installed").is_some() && installed.is_none() {
        return bad("installed");
    }
    let Some(handoff_root) = form(j.at("handoff_root"), abs) else {
        return bad("handoff_root");
    };
    let Some(log_dir) = form(j.at("log_dir"), abs) else {
        return bad("log_dir");
    };
    let texts = |key: &str, ok: fn(&[u8]) -> bool| match j.at(key) {
        Val::Arr(l) => l.iter().map(|v| form(v, ok)).collect::<Option<Vec<_>>>(),
        _ => None,
    };
    let Some(cc_versions) = texts("cc_versions", super::rc::version_ok) else {
        return bad("cc_versions");
    };
    let skip_repos = match j.get("skip_repos") {
        None => Some(Vec::new()),
        Some(_) => texts("skip_repos", |b| !b.is_empty()),
    };
    let Some(skip_repos) = skip_repos else {
        return bad("skip_repos");
    };
    for k in ["m3", "native_tail"] {
        if !matches!(j.get(k), None | Some(Val::Bool(_))) {
            return bad(k);
        }
    }
    let both = files(&j, "old_skill").and_then(|o| Ok((o, files(&j, "native_prompt")?)));
    let (old_skill, native_prompt) = match both {
        Ok(both) => both,
        Err(why) => return Trial::Bad(why),
    };
    if let Some(o) = &old_skill
        && let Some(f) = OLD_FILES.iter().find(|f| o.sum(f).is_none())
    {
        return bad(&format!("old_skill.sha256 lacks {f}"));
    }
    Trial::On(Box::new(Config {
        installed,
        handoff_root,
        log_dir,
        cc_versions,
        skip_repos,
        m3: j.at("m3").on(),
        native_tail: j.at("native_tail").on(),
        old_skill,
        native_prompt,
    }))
}

/// load: the config, or why the trial does not run. Its folder may not lie in the handoff root, the log
/// folder, a git work tree or Claude Code's config folder.
pub fn load(ctx: &Ctx) -> Trial {
    let bad = |why: &str| Trial::Bad(PStr::ascii(why));
    let p = cat!(dir(ctx), "/trial.json").b;
    let at = fs::path(&p);
    if !at.exists() {
        return Trial::Absent;
    }
    if !std::fs::symlink_metadata(&at).is_ok_and(|m| m.is_file()) {
        return bad("not-a-file");
    }
    let Some(raw) = fs::read_file(&p, Some(CONFIG_MAX + 1)) else {
        return bad("unreadable");
    };
    if raw.len() > CONFIG_MAX {
        return bad("too-large");
    }
    match parse(&raw, &timefmt::day(timefmt::now())) {
        Trial::On(cfg) => match dir_refused(ctx, &cfg) {
            Some(why) => bad(why),
            None => Trial::On(cfg),
        },
        other => other,
    }
}

/// dir_refused.
fn dir_refused(ctx: &Ctx, cfg: &Config) -> Option<&'static str> {
    let Some(d) = real(&dir(ctx).b) else {
        return Some("dir-unresolved");
    };
    let within = |p: &[u8]| real(p).is_some_and(|r| inside(&d, &r));
    if within(&cfg.handoff_root.b) {
        return Some("dir-in-handoff_root");
    }
    if within(&cfg.log_dir.b) {
        return Some("dir-in-log_dir");
    }
    if within(&source::config_dir()) {
        return Some("dir-in-config");
    }
    let mut p = d;
    loop {
        if fs::path(&util::join(&[&p, b"/.git"])).exists() {
            return Some("dir-in-git");
        }
        let up = fs::dirname(&p);
        if up.is_empty() || up == b"/" || up == p {
            return None;
        }
        p = up;
    }
}

/// owner_skip: why this session is not in the account's own config; None when it is.
pub fn owner_skip(rc: &RunCtx, cfg: &Config) -> Option<&'static str> {
    let own = source::consent_dir(&rc.ctx);
    if source::config_dir_foreign(&source::config_dir(), own.as_deref()) {
        return Some("config-dir");
    }
    let home = own.and_then(|a| real(&fs::dirname(&a)));
    if home.is_none() || home != real(&fs::home()) {
        return Some("home");
    }
    let same = |p: Option<&[u8]>, set: &PStr| {
        let p = p.and_then(real);
        p.is_some() && p == real(&set.b)
    };
    if !same(rc.root(), &cfg.handoff_root) {
        return Some("handoff-root");
    }
    (!same(rc.watch(), &cfg.log_dir)).then_some("log-dir")
}

// ------------------------------------------------------------------ the texts

/// _read_checked: a file whose sum is the one listed.
fn read_checked(f: &Files, rel: &str, max: usize) -> Result<Vec<u8>, String> {
    let p = cat!(f.dir, "/", rel).b;
    let raw = Some(&p).filter(|p| fs::path(p).is_file());
    let raw = raw.and_then(|p| fs::read_file(p, Some(max + 1)));
    let raw = raw.ok_or_else(|| format!("missing:{rel}"))?;
    if raw.len() > max {
        return Err(format!("too-large:{rel}"));
    }
    let sum = sha::hex256(&raw);
    match f.sum(rel) {
        Some(s) if s.b == sum.as_bytes() => Ok(raw),
        _ => Err(format!("sum:{rel}")),
    }
}

/// `s/<token>/$with/g`.
fn filled(t: &PStr, token: &[u8], with: &PStr) -> PStr {
    let part = |b: &[u8]| PStr {
        b: b.to_vec(),
        utf8: t.utf8,
    };
    let (mut out, mut rest) = (part(b""), t.b.as_slice());
    while let Some(i) = io::find(rest, token) {
        out = cat!(out, part(&rest[..i]), with);
        rest = &rest[i + token.len()..];
    }
    cat!(out, part(rest))
}

/// old_skill: the old skill and its template with the trial's folder and the queue command filled in.
pub fn old_skill(ctx: &Ctx, cfg: &Config, queue_cmd: Option<&PStr>) -> Val {
    let none = |why: &str| {
        let status = jsonc::s("no-old-skill");
        jsonc::map(vec![("status", status), ("why", jsonc::s(why))])
    };
    let Some(o) = &cfg.old_skill else {
        return none("not-configured");
    };
    let root = cat!(dir(ctx), "/old");
    let queue = match queue_cmd.filter(|q| !q.b.is_empty()) {
        Some(q) if !q.utf8 => util::text(&q.b),
        Some(q) => q.clone(),
        None => PStr::ascii("(no queue command is set: treat the list as empty)"),
    };
    let mut texts = Vec::new();
    let mut sums = Val::Map(Vec::new());
    for f in OLD_FILES {
        let raw = match read_checked(o, f, SKILL_MAX) {
            Ok(raw) => raw,
            Err(why) => return none(&why),
        };
        let t = filled(&util::text(&raw), b"{RUN_HANDOFFS}", &root);
        texts.push(filled(&t, b"{RUN_QUEUE_CMD}", &queue));
        Hash::set(&mut sums, f, o.sums.at(f).clone());
    }
    let sum = sha::hex256(&cat!(texts[0], "\0", texts[1]).b);
    let mut texts = texts.into_iter();
    let mut text = || texts.next().map_or(Val::Null, Val::Str);
    jsonc::map(vec![
        ("status", jsonc::s("ok")),
        ("skill", text()),
        ("template", text()),
        ("sums", sums),
        ("filled_sha256", jsonc::s(&sum)),
    ])
}

/// What JavaScript's String.prototype.trim removes.
fn js_space(c: u64) -> bool {
    matches!(
        c,
        0x09..=0x0d
            | 0x20
            | 0xa0
            | 0x1680
            | 0x2000..=0x200a
            | 0x2028
            | 0x2029
            | 0x202f
            | 0x205f
            | 0x3000
            | 0xfeff
    )
}

/// _prompt: the sum of the prompt a served value gives: a text that holds `<summary>`, trimmed.
fn prompt_sum(v: &PStr) -> Option<String> {
    io::find(&v.b, b"<summary>")?;
    let all = v.code_points();
    let from = all.iter().take_while(|c| js_space(**c)).count();
    let end = all.iter().rev().take_while(|c| js_space(**c)).count();
    let own = &all[from..all.len() - end];
    let mut b = Vec::new();
    if v.utf8 {
        own.iter().for_each(|c| jsonc::push_utf8(&mut b, *c));
    } else {
        b.extend(own.iter().map(|c| *c as u8));
    }
    Some(sha::hex256(&b))
}

/// payload_rule: whether [`served`] can read this version's prompt; None for no version number.
fn payload_rule(ver: &[u8]) -> Option<bool> {
    let mut rest = ver;
    let mut v = [0u32; 3];
    for (i, slot) in v.iter_mut().enumerate() {
        if i > 0 {
            rest = rest.strip_prefix(b".")?;
        }
        let (d, more) = util::digits(rest);
        if !(1..=6).contains(&d.len()) {
            return None;
        }
        *slot = d.iter().fold(0, |n, c| n * 10 + u32::from(c - b'0'));
        rest = more;
    }
    let end = rest.first().is_none_or(|c| b".+-".contains(c));
    end.then_some(v >= PAYLOAD_FROM)
}

/// The bytes after the first `"<key>"\s*:\s*` whose rest `ok` takes.
fn after<'a>(raw: &'a [u8], key: &str, ok: impl Fn(&[u8]) -> bool) -> Option<&'a [u8]> {
    let quoted = format!("\"{key}\"");
    let blank = |b: &'a [u8]| &b[b.iter().take_while(|c| io::space(**c)).count()..];
    let mut rest = raw;
    while let Some(i) = io::find(rest, quoted.as_bytes()) {
        rest = &rest[i + quoted.len()..];
        if let Some(v) = blank(rest).strip_prefix(b":") {
            let v = blank(v);
            if ok(v) {
                return Some(v);
            }
        }
    }
    None
}

/// The JSON string a text starts with.
fn string_at(raw: &[u8]) -> Option<PStr> {
    let mut i = 1;
    raw.strip_prefix(b"\"")?;
    while *raw.get(i)? != b'"' {
        i += if raw[i] == b'\\' { 2 } else { 1 };
    }
    let one = util::join(&[b"[", &raw[..=i], b"]"]);
    match jsonc::decode(&one).ok()? {
        Val::Arr(l) => l.first().and_then(util::plain),
        _ => None,
    }
}

/// The compaction prompt in force (served).
struct Served {
    /// None: a version whose prompt cannot be told.
    arm: Option<&'static str>,
    source: &'static str,
    prompt_sha256: Option<String>,
    cache_prefix: Option<bool>,
}

/// served: CLAUDE_CODE_CURRIED_TRINKET decides alone when set, else Claude Code's cached feature value; a
/// text that holds `<summary>` is a served prompt (arm `payload`), of which only the sum is kept.
fn served(ver: &[u8]) -> Served {
    let base = util::env("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty());
    let base = base.map_or_else(fs::home, |d| fs::expand_tilde(&d));
    let raw = fs::read_file(&util::join(&[&base, b"/.claude.json"]), Some(8_000_000));
    let raw = raw.unwrap_or_default();
    let mut source = "default";
    let mut value = None;
    if let Some(v) = util::env("CLAUDE_CODE_CURRIED_TRINKET") {
        source = "env";
        value = Some(util::text(&v));
    } else if let Some(v) = after(&raw, "tengu_curried_trinket", |_| true) {
        source = "cached";
        value = string_at(v);
    }
    let known = payload_rule(ver) == Some(true);
    let prompt_sha256 = value.filter(|_| known).and_then(|v| prompt_sum(&v));
    let arm = if prompt_sha256.is_some() {
        "payload"
    } else {
        "control"
    };
    let word = |v: &[u8]| v.starts_with(b"true") || v.starts_with(b"false");
    let prefix = after(&raw, "tengu_compact_cache_prefix", word);
    Served {
        arm: known.then_some(arm),
        source,
        prompt_sha256,
        cache_prefix: prefix.map(|v| v[0] == b't'),
    }
}

/// precompact_hooks: whether the user's settings list a PreCompact hook that is not this plugin's; None
/// when they cannot be read.
fn precompact_hooks(ctx: &Ctx) -> Option<bool> {
    let file = util::join(&[&source::config_dir(), b"/settings.json"]);
    let Some(raw) = fs::read_file(&file, Some(1 << 20)) else {
        return Some(false);
    };
    let j = jsonc::decode_str(&util::text(&raw)).ok();
    let j = j.filter(util::is_hash)?;
    // the plugin's own launcher, by its file name
    let own = util::join(&[b"/", &fs::basename(&ctx.launcher().b)]);
    let foreign = |h: &&Val| {
        let command = h.at("command");
        !command.defined() || io::find(&command.text().b, &own).is_none()
    };
    let all = j.at("hooks").at("PreCompact").items().iter();
    let mut hooks = all.flat_map(|m| m.at("hooks").items());
    Some(hooks.any(|h| Hash::is_hash(h) && foreign(&h)))
}

/// transcript_flag: whether the session has a transcript under the config folder.
fn transcript_flag(sid: &[u8]) -> bool {
    let base = util::join(&[&source::config_dir(), b"/projects"]);
    let file = |d: Vec<u8>| util::join(&[&base, b"/", &d, b"/", sid, b".jsonl"]);
    let mut dirs = util::list_dir_max(&base, 4096).into_iter();
    dirs.any(|d| fs::path(&file(d)).is_file())
}

/// native: the two parts of the source default prompt for this version, or why there are none; with what
/// Claude Code would use in a real compaction.
pub fn native(ctx: &Ctx, cfg: &Config, ver: &[u8], sid: &[u8]) -> Val {
    let sv = served(ver);
    let t = i64::from(transcript_flag(sid));
    let flag = |b: Option<bool>| b.map_or(Val::Null, Val::Bool);
    let mut r = jsonc::map(vec![
        ("cc_version", Val::Str(PStr::bytes(ver))),
        ("arm_source", jsonc::s(sv.source)),
        ("cache_prefix_flag", flag(sv.cache_prefix)),
        ("transcript_flag", Val::Num(Num::Iv(t))),
        ("precompact_hooks", flag(precompact_hooks(ctx))),
    ]);
    if let Some(arm) = sv.arm {
        Hash::set(&mut r, "prompt_arm", jsonc::s(arm));
    }
    if let Some(sum) = &sv.prompt_sha256 {
        Hash::set(&mut r, "prompt_sha256", jsonc::s(sum));
    }
    let done = parts(cfg, ver, &sv, t, &mut r);
    let status = if done.is_ok() {
        "ok"
    } else {
        "no-native-prompt"
    };
    Hash::set(&mut r, "status", jsonc::s(status));
    if let Err(why) = done {
        Hash::set(&mut r, "why", Val::Str(PStr::bytes(why.as_bytes())));
    }
    r
}

/// The head and the tail into `r`. The owner's files hold the source default alone, so a version whose
/// prompt is not known and a served prompt are refused before any is read.
fn parts(cfg: &Config, ver: &[u8], sv: &Served, t: i64, r: &mut Val) -> Result<(), String> {
    let word = |c: &u8| c.is_ascii_alphanumeric() || b".+-".contains(c);
    let form = (1..=40).contains(&ver.len()) && ver.iter().all(word);
    let known = payload_rule(ver).filter(|_| form).ok_or("no-version")?;
    if !known {
        return Err("cc-version-before-payload".into());
    }
    let arm = sv.arm.unwrap_or("control");
    if arm == "payload" {
        return Err("payload-prompt".into());
    }
    let n = cfg.native_prompt.as_ref().ok_or("not-configured")?;
    let ver = String::from_utf8_lossy(ver);
    let mut texts = Vec::new();
    for part in ["head", "tail"] {
        let rel = format!("{ver}/{arm}.t{t}.{part}.txt");
        if n.sum(&rel).is_none() {
            return Err(format!("unlisted:{rel}"));
        }
        let raw = read_checked(n, &rel, PROMPT_MAX)?;
        Hash::set(r, &format!("{part}_sha256"), n.sums.at(&rel).clone());
        texts.push((part, Val::Str(util::text(&raw))));
    }
    texts.into_iter().for_each(|(k, v)| Hash::set(r, k, v));
    Ok(())
}

// ------------------------------------------------------------------ the repo's folder name

/// component: a name that is one safe part of a path.
pub fn component(name: &PStr) -> bool {
    let b = line(&name.b);
    let ok = |c: &u8| c.is_ascii_alphanumeric() || b"._-".contains(c);
    (1..=100).contains(&b.len()) && b.iter().all(ok) && name.b != b"." && name.b != b".."
}

/// bucket: the name when it is a safe part of a path, else a slug of it and 8 digits of its sum.
pub fn bucket(name: &PStr) -> PStr {
    if component(name) {
        return name.clone();
    }
    let ok = |c: &u8| c.is_ascii_alphanumeric() || b"._-".contains(c);
    let mut s: Vec<u8> = Vec::new();
    let mut gap = false;
    for c in &name.b {
        if ok(c) {
            s.push(*c);
        } else if !gap {
            s.push(b'-');
        }
        gap = !ok(c);
    }
    let from = s.iter().take_while(|c| b".-".contains(c)).count();
    let cut = |b: &[u8]| b[..b.iter().rposition(|c| *c != b'-').map_or(0, |i| i + 1)].to_vec();
    let mut s = cut(&s[from..]);
    s.truncate(60);
    let mut s = cut(&s);
    if s.is_empty() {
        s = b"repo".to_vec();
    }
    s.push(b'-');
    s.extend(&sha::hex256(&name.b).as_bytes()[..8]);
    PStr::bytes(&s)
}

/// skipped_repo: whether the skip-list names the repo, as found or as its bucket.
pub fn skipped_repo(cfg: &Config, repo: &PStr, name: &PStr) -> bool {
    let hit = |x: &PStr| util::eq(x, name) || util::eq(x, repo) || util::eq(&bucket(x), repo);
    cfg.skip_repos.iter().any(hit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_inside_a_root_by_whole_parts() {
        for (p, root, want) in [
            ("/a/b", "/a", true),
            ("/a/b/", "/a/b//", true),
            ("/a", "/", true),
            ("/ab", "/a", false),
            ("/a", "/a/b", false),
            ("", "/", false),
            ("/a", "", false),
        ] {
            assert_eq!(
                inside(p.as_bytes(), root.as_bytes()),
                want,
                "{p:?} {root:?}"
            );
        }
    }

    #[test]
    fn a_versions_rule_is_known_from_its_number() {
        for (v, want) in [
            ("2.1.321", Some(true)),
            ("2.1.320", Some(false)),
            ("2.2.0-x", Some(true)),
            ("3.0.0.1", Some(true)),
            ("1.9.999999", Some(false)),
            ("2.1", None),
            ("2.1.321x", None),
            ("2.1.1234567", None),
            ("", None),
        ] {
            assert_eq!(payload_rule(v.as_bytes()), want, "{v:?}");
        }
    }

    #[test]
    fn a_cached_value_is_read_piece_by_piece() {
        let v = |raw: &str| string_at(raw.as_bytes()).map(|p| p.b);
        assert_eq!(v(r#""a\"b\\" , 1"#), Some(br#"a"b\"#.to_vec()));
        assert_eq!(v(r#""a\"#), None);
        assert_eq!(v(r#""a"#), None);
        assert_eq!(v("true"), None);
        let raw =
            br#"{"k":"x","tengu_compact_cache_prefix": 1,"tengu_compact_cache_prefix" : false}"#;
        let word = |v: &[u8]| v.starts_with(b"false");
        assert_eq!(
            after(raw, "tengu_compact_cache_prefix", word),
            Some(&b"false}"[..])
        );
    }
}
