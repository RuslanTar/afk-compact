//! watch/hooks: the rows of a compaction's two hooks (plugin/helper/lib/watch/hooks.pm): `precompact` with
//! the shape of its instructions, and `postcompact` with the shape of its summary. Nothing here prints.
//!
//! `given` is what core passes beside the payload, by ctx.pm's names: `instructions` and `rec_nonce` at a
//! PreCompact, `detect` at a PostCompact; the older `instr`, and `dispatch`, `secret_hits`, `keyset_hash`
//! and `mod_alive_this_turn`, which core does not pass, are read as Perl reads them.
//!
//! Accepted: a match the engine gave up on (Perl has no such end) makes the call fail with `internal`, so
//! an error row stands where a wrong one would.

use super::ctx::{By, Ctx};
use super::files;
use super::io::{self, Die, find};
use super::ledger_shape::uncarried;
use super::rows::{self, SUMMARY_HEAD};
use super::shape::{self, Known, Times};
use super::spec::{self, Lit, Spec, lit};
use crate::corelib::detect;
use crate::corelib::rc::RunCtx;
use crate::corelib::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
use crate::proc::ident;
use std::collections::BTreeSet;

const OPEN: &[u8] = "\u{27ea}".as_bytes();
const CLOSE: &[u8] = "\u{27eb}".as_bytes();
/// The most of a saved copy or a stamps file that is read, and of a transcript's end.
const FILE_MAX: usize = 1 << 20;
const SUMMARY_TAIL: u64 = 5 << 20;

static CHECK_TIME: Lit = Lit::new(|| lit("", r"\bchecked |\[verified "));

/// A row's fields, and who it is written for.
pub struct Fields {
    pub fields: Vec<(&'static str, Val)>,
    pub actor: Option<Vec<u8>>,
}

/// hooks.pm `_nonce_ok`.
pub fn nonce_ok(n: &[u8]) -> bool {
    n.len() == 8 && n.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

/// `$v->{key}` when it is a nonce.
fn nonce_at(v: Option<&Val>, key: &str) -> Option<Vec<u8>> {
    io::text_at(v?, key).filter(|n| nonce_ok(n))
}

fn known<'a>(v: &'a Val, key: &str) -> Option<&'a Val> {
    v.get(key).filter(|v| !matches!(v, Val::Null))
}

fn hash_at<'a>(v: &'a Val, key: &str) -> Option<&'a Val> {
    v.get(key).filter(|v| util::is_hash(v))
}

fn or_null(b: Option<&[u8]>) -> Val {
    b.map_or(Val::Null, io::bstr)
}

/// hooks.pm `dispatch_record`.
fn dispatch_record(ctx: &Ctx, nonce: Option<&[u8]>) -> Option<Val> {
    let n = nonce.filter(|n| nonce_ok(n))?;
    let path = ctx.in_dir(&util::join(&[b"dispatch/", n, b".json"]));
    io::read_json_file(&path).filter(util::is_hash)
}

/// hooks.pm `_keyset_hash`: 8 hex digits for the payload's key names.
fn keyset_hash(ctx: &Ctx, given: &Val) -> Val {
    if let Some(h) = known(given, "keyset_hash") {
        return h.clone();
    }
    let Val::Map(kv) = &ctx.payload else {
        return Val::Null;
    };
    let keys: BTreeSet<&[u8]> = kv.iter().map(|(k, _)| &k.b[..]).collect();
    let keys: Vec<&[u8]> = keys.into_iter().collect();
    jsonc::s(&files::sha256_hex(&keys.join(&b','))[..8])
}

/// hooks.pm `foreign_header`: a line holds a bracketed header that is not the plugin's.
pub fn foreign_header(text: &[u8], spec: &Spec) -> bool {
    if find(text, OPEN).is_none() {
        return false;
    }
    let own = [
        "instr_marker_re",
        "marker_re",
        "marker_scopeless_re",
        "sentinel_re",
    ];
    let own: Vec<_> = own.iter().filter_map(|k| spec.regex(k)).collect();
    shape::lines(text).into_iter().any(|line| {
        if find(line, OPEN).is_none() {
            return false;
        }
        let mut l = line.to_vec();
        for re in &own {
            l = re.cut_all(&l);
        }
        find(&l, OPEN).is_some_and(|i| find(&l[i + OPEN.len()..], CLOSE).is_some())
    })
}

/// hooks.pm `_ci_nonce`: core's own reading of the instructions, else their last marker.
fn ci_nonce(given: &Val, ci: Option<&[u8]>, spec: &Spec) -> Option<Vec<u8>> {
    let own = hash_at(given, "instr").or_else(|| hash_at(given, "instructions"));
    if own.is_some() {
        return nonce_at(own, "nonce");
    }
    let ci = PStr::bytes(ci.filter(|c| !c.is_empty())?);
    let re = spec.regex("instr_marker_re")?;
    let last = re.all(&crate::rx::Hay::new(&ci)).pop()?;
    let (from, to) = last.get(1).copied().flatten()?;
    Some(ci.b[from..to].to_vec()).filter(|n| nonce_ok(n))
}

/// hooks.pm `_enum` of a compaction's trigger.
fn trigger(payload: &Val) -> Val {
    match io::text_at(payload, "trigger").as_deref() {
        None => Val::Null,
        Some(b"manual") => jsonc::s("manual"),
        Some(b"auto") => jsonc::s("auto"),
        Some(_) => jsonc::s("unknown"),
    }
}

/// Fails when a pattern gave up while the row was made.
fn sure(f: Fields) -> Result<Fields, Die> {
    if spec::gave_up() {
        return Err(Die("internal"));
    }
    Ok(f)
}

/// hooks.pm `pre_compact`: the `precompact` row's fields.
pub fn pre_compact(ctx: &Ctx, spec: &Spec, given: &Val) -> Result<Fields, Die> {
    spec::gave_up();
    let ci = io::text_at(&ctx.payload, "custom_instructions");
    let nonce = ci_nonce(given, ci.as_deref(), spec);
    let foreign = ci.as_deref().is_some_and(|c| foreign_header(c, spec));
    let mut fields = vec![
        ("trigger", trigger(&ctx.payload)),
        ("ci_bytes", shape::count(ci.map_or(0, |c| c.len()))),
        ("ci_has_nonce", Val::Bool(nonce.is_some())),
        ("ci_nonce", or_null(nonce.as_deref())),
        ("ci_foreign_header", Val::Bool(foreign)),
        ("keyset_hash", keyset_hash(ctx, given)),
    ];
    if let Some(n) = nonce_at(Some(given), "rec_nonce") {
        fields.push(("rec_nonce", io::bstr(&n)));
    }
    sure(Fields {
        fields,
        actor: None,
    })
}

// ------------------------------------------------------------------ the previous summary

/// hooks.pm `_copy_rows`: the `copy` and `copy_attributed` rows of both streams.
pub fn copy_rows(ctx: &Ctx) -> Vec<Val> {
    let own = |line: &[u8]| io::has_ev(line, |ev| ev == b"copy" || ev == b"copy_attributed");
    let logs = [ctx.classic_log(), ctx.mod_log()];
    let logs = logs.iter().filter(|p| fs::path(p).is_file());
    logs.flat_map(|p| io::read_jsonl(p, Some(&own)).0).collect()
}

pub fn time_at(v: &Val, key: &str) -> f64 {
    let t = io::text_at(v, key);
    t.and_then(|t| io::parse_iso(&t)).unwrap_or(0.0)
}

/// hooks.pm `_attributed_path`: where a reconcile moved the copy with this id6, by the newest row.
pub fn attributed_path<'a>(rows: &'a [Val], id6: Option<&Val>) -> Option<&'a Val> {
    let id6 = id6.and_then(util::plain)?.b;
    let own = rows
        .iter()
        .filter(|r| io::word_at(r, "ev") == b"copy_attributed" && io::word_at(r, "id6") == id6);
    let mut best: Option<(&Val, f64)> = None;
    for r in own {
        let t = time_at(r, "ts");
        if best.is_none_or(|(_, b)| t >= b) {
            best = Some((r, t));
        }
    }
    known(best?.0, "rel_path")
}

/// Where a saved file's frontmatter ends: the place of the newline before its closing line.
fn head_end(t: &[u8]) -> Option<usize> {
    if !t.starts_with(b"---\n") {
        return None;
    }
    find(&t[4..], b"\n---\n").map(|i| i + 4)
}

/// hooks.pm `is_pointer`: a saved file that holds no summary text.
pub fn is_pointer(t: &[u8]) -> bool {
    let is = |l: &[u8]| l == b"summary_text: not saved" || l == b"summary_text: \"not saved\"";
    // one quote alone passes the pattern too
    let odd = |l: &[u8]| l == b"summary_text: \"not saved" || l == b"summary_text: not saved\"";
    head_end(t).is_some_and(|i| t[..i].split(|c| *c == b'\n').any(|l| is(l) || odd(l)))
}

/// hooks.pm `copy_text`: a saved copy's text as its summary had it, without the frontmatter and the
/// ledger lines the helper carried into it.
pub fn copy_text(t: &[u8], spec: &Spec) -> Vec<u8> {
    let Some(i) = head_end(t) else {
        return t.to_vec();
    };
    let body = &t[i + 5..];
    let mut head = t[..i].split(|c| *c == b'\n');
    match head.find_map(|l| l.strip_prefix(b"ledger_carried: ")) {
        Some(note) => uncarried(body, note, spec),
        None => body.to_vec(),
    }
}

/// A relative path that climbs out: a part of it is `..`.
fn climbs(p: &[u8]) -> bool {
    p.split(|c| *c == b'/').any(|part| part == b"..")
}

/// hooks.pm `previous_summary`: the newest saved copy of the same slot that holds a text, else the newest
/// earlier summary in the transcript; and which of them.
fn previous_summary(
    ctx: &Ctx,
    spec: &Spec,
    is_main: bool,
    nonce: Option<&[u8]>,
    body: &[u8],
) -> (Option<Vec<u8>>, &'static str) {
    let rows = copy_rows(ctx);
    let mut saved: Vec<(f64, &Val)> = rows
        .iter()
        .filter(|r| {
            let result = io::word_at(r, "result");
            io::word_at(r, "ev") == b"copy"
                && [&b"saved"[..], b"exists", b"late"].contains(&&result[..])
                && (io::word_at(r, "slot") == b"main") == is_main
                && !(nonce.is_some() && known(r, "nonce").map(io::text_of).as_deref() == nonce)
        })
        .map(|r| (time_at(r, "ts"), r))
        .collect();
    // the newest first; of two at one time the later row
    saved.reverse();
    saved.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, r) in saved {
        let keys = ["rel_path", "copy_path", "path"];
        let own = || keys.iter().find_map(|k| known(r, k));
        let rel = attributed_path(&rows, r.get("id6")).or_else(own);
        if let Some(rel) = rel.and_then(util::plain).filter(|p| !climbs(&p.b)) {
            let path = if rel.b.starts_with(b"/") {
                rel.b
            } else {
                util::join(&[&ctx.root, b"/", &rel.b])
            };
            if let Some(t) = fs::read_file(&path, Some(FILE_MAX)) {
                if is_pointer(&t) {
                    continue;
                }
                return (Some(copy_text(&t, spec)), "copy");
            }
        }
        break;
    }
    let tp = io::text_at(&ctx.payload, "transcript_path").filter(|p| fs::path(p).is_file());
    let Some(tp) = tp else {
        return (None, "none");
    };
    // this summary itself may be there already
    let probe = if body.len() > 120 {
        let mid = body.len() / 2;
        &body[mid..mid + 60]
    } else {
        body
    };
    let other = |t: &Vec<u8>| probe.is_empty() || find(t, probe).is_none();
    let mut texts = summary_texts(&tp);
    texts.reverse();
    match texts.into_iter().find(other) {
        Some(t) => (Some(t), "transcript"),
        None => (None, "none"),
    }
}

/// hooks.pm `_summary_texts`: the last three summary rows' texts near a transcript's end.
fn summary_texts(path: &[u8]) -> Vec<Vec<u8>> {
    let data = rows::tail_bytes(path, SUMMARY_TAIL).unwrap_or_default();
    let mut out = Vec::new();
    for line in data.split_inclusive(|c| *c == b'\n') {
        if find(line, SUMMARY_HEAD).is_none() {
            continue;
        }
        let r = io::decode(line).filter(|r| io::word_at(r, "type") == b"user");
        let content = r
            .as_ref()
            .and_then(|r| hash_at(r, "message")?.get("content"));
        let text = match content {
            Some(Val::Arr(l)) => {
                let parts = l.iter().filter(|c| util::is_hash(c));
                parts.flat_map(|c| io::word_at(c, "text")).collect()
            }
            Some(Val::Map(_)) => Vec::new(),
            Some(c) => match util::plain(c) {
                Some(p) => p.b,
                None => continue,
            },
            None => continue,
        };
        if text.starts_with(SUMMARY_HEAD) {
            out.push(text);
        }
        if out.len() > 3 {
            out.remove(0);
        }
    }
    out
}

// ------------------------------------------------------------------ the postcompact row

/// hooks.pm `mod_alive_this_turn`: the mod wrote its liveness file in this turn, from this process.
fn mod_alive_this_turn(ctx: &Ctx, given: &Val) -> bool {
    if let Some(v) = given.get("mod_alive_this_turn") {
        return util::truthy(Some(v));
    }
    let alive = io::read_json_file(&ctx.in_dir(b"mod-alive.json")).filter(util::is_hash);
    let Some(alive) = alive else { return false };
    if let (Some(pid), true) = (known(&alive, "pid"), ctx.pid != Val::Null) {
        if io::number(pid) != io::number(&ctx.pid) {
            return false;
        }
        let text = |v: &Val| String::from_utf8_lossy(&io::text_of(v)).into_owned();
        if let (own @ (Val::Str(_) | Val::NumStr(_) | Val::Num(_)), Some(his)) =
            (&ctx.pid_lstart, known(&alive, "pid_lstart"))
            && !ident::same_start_text(&text(own), &text(his))
        {
            return false;
        }
    }
    // the mod's turn id and the payload's prompt id are not the same thing: equal ids prove the turn,
    // different ones nothing
    if let Some(turn) = known(&alive, "turn_id")
        && io::text_at(&ctx.payload, "prompt_id") == Some(io::text_of(turn))
    {
        return true;
    }
    let Some(at) = io::text_at(&alive, "ts").and_then(|t| io::parse_iso(&t)) else {
        return false;
    };
    let tp = io::text_at(&ctx.payload, "transcript_path");
    let tail = rows::tail_rows(ctx, tp.as_deref(), 1 << 20);
    let mut turns = tail
        .iter()
        .rev()
        .filter(|f| matches!(f.kind, rows::Kind::Prompt | rows::Kind::Continue) && f.ts.is_some());
    turns
        .next()
        .and_then(|f| f.ts)
        .is_some_and(|start| at >= start - 2.0)
}

/// hooks.pm `printed_stamps`: the whole stamps the helper printed in this session for the model to copy,
/// from the files it writes itself: the session's stamps.log, and each of its handoff stages' settings.json
/// and stamps.log.
fn printed_stamps(ctx: &Ctx) -> Vec<Vec<u8>> {
    let mut t: BTreeSet<Vec<u8>> = BTreeSet::new();
    let note = |t: &mut BTreeSet<Vec<u8>>, path: &[u8]| {
        let data = fs::read_file(path, Some(FILE_MAX)).unwrap_or_default();
        for l in shape::lines(&data) {
            if let Some(i) = l.iter().position(|c| *c == b'\t') {
                t.insert(l[i + 1..].to_vec());
            }
        }
    };
    note(&mut t, &ctx.in_dir(b"stamps.log"));
    let sid = ctx.sid.as_deref().unwrap_or(b"");
    if sid.len() >= 8 {
        let pre = util::join(&[&sid[..8].to_ascii_lowercase(), b"-"]);
        let shown = |dir: &[u8]| {
            let l = util::list_dir(dir)
                .into_iter()
                .filter(|e| !e.starts_with(b"."));
            l.map(|e| util::join(&[dir, b"/", &e])).collect::<Vec<_>>()
        };
        for bucket in shown(&ctx.root).iter().flat_map(|repo| shown(repo)) {
            let dir = util::join(&[&bucket, b"/.staging"]);
            for e in util::list_dir(&dir).iter().filter(|e| e.starts_with(&pre)) {
                let at = |name: &[u8]| util::join(&[&dir, b"/", e, name]);
                let s = io::read_json_file(&at(b"/settings.json")).filter(util::is_hash);
                let Some(s) = s.filter(|s| io::text_at(s, "session_id").as_deref() == Some(sid))
                else {
                    continue;
                };
                t.extend(io::text_at(&s, "checked_at"));
                note(&mut t, &at(b"/stamps.log"));
            }
        }
    }
    t.into_iter().collect()
}

/// hooks.pm `_detect`: core's scan with its final verdict on top, or the older flat form.
fn detected(given: &Val) -> Option<Val> {
    let d = hash_at(given, "detect")?;
    let Some(scan) = hash_at(d, "scan") else {
        return Some(d.clone());
    };
    let mut scan = scan.clone();
    if let Some(v) = known(d, "verdict") {
        io::set(&mut scan, "verdict", v.clone());
    }
    Some(scan)
}

/// detect::summary of a text core has not read (its own run failed), as the fields read here.
fn detect_here(rc: &RunCtx, text: &[u8]) -> Option<Val> {
    let g = detect::Grammar::of(rc).ok()?;
    let s = detect::summary(&g, &PStr::bytes(text), &detect::Facts::default()).ok()?;
    Some(io::plain(scan_value(&s)))
}

/// What a scan holds, as the `scan` of `given`'s `detect`.
fn scan_value(s: &detect::Scan) -> Val {
    let text = |t: &Option<String>| t.as_deref().map_or(Val::Null, jsonc::s);
    jsonc::map(vec![
        ("normalized", Val::Str(s.normalized.clone())),
        ("native", Val::Bool(s.native)),
        ("nonce", text(&s.nonce)),
        ("scope", text(&s.scope)),
        ("marker_line", s.marker_line.clone()),
        ("sentinel_from_end", s.sentinel_from_end.clone()),
        ("verdict", text(&s.verdict)),
    ])
}

/// `given` of a PostCompact, from core's result: its scan, its final verdict and the nonce of the record of
/// a summary in Claude Code's own form.
pub fn given_of(scan: &detect::Scan, verdict: &str, rec_nonce: Option<&str>) -> Val {
    let d = jsonc::map(vec![
        ("scan", scan_value(scan)),
        ("verdict", jsonc::s(verdict)),
        ("rec_nonce", jsonc::opt_str(rec_nonce)),
    ]);
    jsonc::map(vec![("detect", d)])
}

/// hooks.pm `_main_headings`: how many of the main form's headings the text has.
fn main_headings(body: &[u8], spec: &Spec) -> Option<usize> {
    let main = spec.list("sections_main");
    if main.is_empty() {
        return None;
    }
    Some(
        main.iter()
            .flatten()
            .filter(|h| has_heading(body, h))
            .count(),
    )
}

/// `/^\Q$h\E/m`.
fn has_heading(body: &[u8], h: &[u8]) -> bool {
    !h.is_empty() && (body.starts_with(h) || find(body, &util::join(&[b"\n", h])).is_some())
}

/// hooks.pm `_looks_main`: no heading of the subagent form alone.
fn looks_main(body: &[u8], spec: &Spec) -> bool {
    let has = |k: &str| {
        let l = spec.list(k);
        l.iter().flatten().any(|h| has_heading(body, h))
    };
    !has("sections_subagent") || has("sections_main")
}

/// The ids of the secrets in a text, by the run's rules; none when there is no run or a rule cannot be
/// read.
fn secrets_here(rc: Option<&mut RunCtx>, text: &[u8]) -> Vec<Vec<u8>> {
    let hits = rc.and_then(|rc| rc.scan(&PStr::bytes(text)).ok());
    let hits = hits.unwrap_or_default().into_iter();
    hits.map(|h| h.rule.into_bytes()).collect()
}

/// hooks.pm `post_compact`: the `postcompact` row's fields. It marks a new summary shape as seen in
/// fingerprints/. `rc`: the run, for what core did not pass.
pub fn post_compact(
    ctx: &Ctx,
    spec: &Spec,
    given: &Val,
    rc: Option<&mut RunCtx>,
) -> Result<Fields, Die> {
    spec::gave_up();
    let p = &ctx.payload;
    let text = io::text_at(p, "compact_summary").unwrap_or_default();
    let here = || rc.as_deref().and_then(|rc| detect_here(rc, &text));
    let det = detected(given).or_else(here).unwrap_or(Val::Null);
    let own = known(&det, "normalized").map(io::text_of);
    let body = own.as_deref().unwrap_or(&text);
    let nonce = nonce_at(Some(&det), "nonce");
    // Claude Code's own form: nothing of the plugin's form is read in it
    let native = util::truthy(det.get("native"));
    let rec_nonce = nonce_at(hash_at(given, "detect"), "rec_nonce");
    let disp = hash_at(given, "dispatch")
        .cloned()
        .or_else(|| dispatch_record(ctx, rec_nonce.as_deref().or(nonce.as_deref())));
    let disp = disp.as_ref();
    let scope = known(&det, "scope").map(io::text_of);
    let is_main = if disp.is_some_and(|d| known(d, "agent_id").is_some()) {
        false
    } else {
        match scope.as_deref() {
            Some(b"sub") => false,
            Some(b"main" | b"manual") => true,
            _ => looks_main(body, spec),
        }
    };
    let measured = match disp.and_then(|d| d.get("tags")) {
        Some(Val::Arr(l)) => l.iter().any(|t| io::text_of(t) == b"measured"),
        _ => false,
    };
    let times = Times::of(spec);
    let mut stamps = Vec::new();
    if let Some(n) = nonce.as_deref().filter(|_| measured) {
        let path = ctx.in_dir(&util::join(&[b"checkpoint/", n, b".json"]));
        let cp = io::read_json_file(&path).filter(util::is_hash);
        stamps = shape::measured_stamps(cp.as_ref().and_then(|c| c.get("measured_block")), &times);
    }
    let printed = if CHECK_TIME.is(body) {
        printed_stamps(ctx)
    } else {
        Vec::new()
    };
    let (prev, prev_src) = if native {
        (None, "none")
    } else {
        previous_summary(ctx, spec, is_main, nonce.as_deref(), body)
    };
    let day = files::local_date(ctx.now);
    let m = shape::metrics(&shape::Input {
        body,
        spec,
        times: &times,
        is_main,
        known: Known {
            measured,
            stamps: &stamps,
            printed: &printed,
            day: Some(day.as_bytes()),
        },
        prev: prev.as_deref(),
        prev_src,
    });
    let verdict = det.get("verdict").cloned().unwrap_or(Val::Null);
    let unshaped = matches!(verdict, Val::Null) || io::text_of(&verdict) == b"unshaped";
    let (mut arm_fp, mut arm_new) = (Val::Null, Val::Null);
    if !native && nonce.is_none() && unshaped {
        let fp = shape::arm_fp(body);
        let seen = util::join(&[&ctx.watch, b"/fingerprints/", fp.as_bytes(), b".seen"]);
        arm_new = Val::Bool(io::excl_create(&seen, b"")?);
        arm_fp = jsonc::s(&fp);
    }
    let hits = match known(given, "secret_hits") {
        Some(Val::Arr(l)) => {
            let l = l.iter().filter_map(util::plain);
            l.map(|p| p.b).collect()
        }
        Some(_) => Vec::new(),
        None => secrets_here(rc, &text),
    };
    let id = |h: &Vec<u8>| {
        let part = |c: &u8| c.is_ascii_alphanumeric() || b"_.:-".contains(c);
        (1..=40).contains(&h.len()) && h.iter().all(part)
    };
    let mut seen = BTreeSet::new();
    let hits = hits.into_iter().filter(id);
    let hits = hits.filter(|h| seen.insert(h.clone()));
    let hits: Vec<Val> = hits.map(|h| io::bstr(&h)).collect();
    let field = |k: &str| det.get(k).cloned().unwrap_or(Val::Null);
    let scope = scope.filter(|s| [&b"main"[..], b"sub", b"manual"].contains(&&s[..]));
    // counts of the plugin's own form are none in Claude Code's
    let ours = |n: usize| shape::count(if native { 0 } else { n });
    let headings = if native {
        Some(0)
    } else {
        main_headings(body, spec)
    };
    let mut fields = vec![
        ("trigger", trigger(p)),
        ("nonce_found", or_null(nonce.as_deref())),
        ("scope_found", or_null(scope.as_deref())),
        ("verdict", verdict),
        ("marker_line", field("marker_line")),
        ("sentinel_from_end", field("sentinel_from_end")),
        ("summary_chars", shape::count(m.summary_chars)),
        ("size_band", jsonc::s(m.size_band)),
        ("form", jsonc::s(if is_main { "main" } else { "sub" })),
        ("main_headings", headings.map_or(Val::Null, shape::count)),
        ("section_chars", m.section_chars),
        ("elements", m.elements),
        ("fabricated_check_tokens", ours(m.fabricated)),
        ("untimed_check_marks", ours(m.untimed)),
        ("measured", Val::Bool(measured)),
        ("measured_stamp", or_null(stamps.first().map(Vec::as_slice))),
        ("ledger", m.ledger),
        ("clutter", m.clutter),
        ("tmp_paths", m.tmp_paths),
        ("arm_fp", arm_fp),
        ("arm_new", arm_new),
        ("secret_hits", Val::Arr(hits)),
        ("keyset_hash", keyset_hash(ctx, given)),
        (
            "mod_alive_this_turn",
            Val::Bool(mod_alive_this_turn(ctx, given)),
        ),
    ];
    if let Some(n) = &rec_nonce {
        fields.push(("rec_nonce", io::bstr(n)));
    }
    let actor = disp.and_then(|d| known(d, "actor")).map(io::text_of);
    sure(Fields { fields, actor })
}

/// The row to the classic log.
pub fn write(ctx: &Ctx, ev: &str, row: Fields) -> bool {
    let by = By {
        actor: row.actor.as_deref(),
        writer: None,
    };
    ctx.log_row(ev, row.fields, by)
}
