//! copies, the half that writes (plugin/helper/lib/copies.pm, whose header and comments have the
//! rules): one read-only file per summary, its name from the nonce or the text's sha256, never
//! replaced; a pointer in place of a summary that is not provably in the plugin's own form; and what
//! becomes of a raw summary in the session's pending/ once a copy holds it. Finding the copies is in
//! copies.rs.

use super::bucket::{self, Bucket};
use super::copies::{
    NO_TEXT, after_stamp, find, is_pointer, prev_copy, session_copies, session_handoffs,
};
use super::detect::{self, Facts, Grammar, Scan};
use super::git::{self, Where};
use super::hook::limit;
use super::idrange::{pat, re};
use super::ledger::{self, Opts};
use super::rc::{RunCtx, number};
use super::{
    copy_status, dispatch, frontmatter, nonce, session_path, sessions, transcript_tail, util,
};
use crate::args::Stop;
use crate::jsonc::{self, Num, PStr, Val};
use crate::lock::{self, LockErr, Owner};
use crate::plat::fs;
use crate::{seams, secrets, sha, timefmt};

/// The writer of a copy saved by the plugin's main saver. Copies before 0.1.3 name it
/// `postcompact-fallback`.
pub const POSTCOMPACT: &str = "postcompact";

/// copies::postcompact_writer.
pub fn postcompact_writer(w: &[u8]) -> bool {
    matches!(w, b"postcompact" | b"postcompact-fallback")
}

fn bytes(b: &[u8]) -> Val {
    Val::Str(PStr::bytes(b))
}

fn text(p: &PStr) -> Val {
    Val::Str(p.clone())
}

fn opt<T>(v: Option<T>, f: impl FnOnce(T) -> Val) -> Val {
    v.map_or(Val::Null, f)
}

/// `$fm->{key} // ''`
fn said(front: &Val, key: &str) -> PStr {
    util::defined_at(front, key).unwrap_or_else(|| PStr::ascii(""))
}

fn is_file(p: &[u8]) -> bool {
    fs::path(p).is_file()
}

/// copies::slot_dir under a bucket.
fn slot_dir(scope: &str) -> &'static str {
    match scope {
        "main" => "/compact",
        "sub" => "/compact/subagents",
        _ => "/compact/unattributed",
    }
}

/// copies::id6: the name's part for one summary.
pub fn id6(nonce: Option<&str>, sha: &str) -> String {
    match nonce.filter(|n| nonce::valid(n.as_bytes())) {
        Some(n) => n[..6].to_string(),
        None => format!("h{}", &sha[..5]),
    }
}

/// copies::copy_sha: the sha256 of the summary a saved file is for, and its frontmatter (empty for a
/// file with none).
pub fn copy_sha(path: &[u8]) -> (Option<PStr>, Val) {
    let none = (None, Val::Map(Vec::new()));
    let Some(raw) = fs::read_file(path, None) else {
        return none;
    };
    let Some((front, body)) = frontmatter::read_text(&PStr::bytes(&raw)) else {
        return none;
    };
    if is_pointer(&front) {
        return (util::defined_at(&front, "summary_sha256"), front);
    }
    // a redacted copy, and one with carried ledger lines, record the summary's own
    let noted = [
        front.get("redacted").and_then(util::scalar),
        util::plain_at(&front, "ledger_carried"),
    ];
    if let Some(sha) = noted.iter().flatten().find_map(noted_sha) {
        return (Some(sha), front);
    }
    // an empty body is written as one newline
    let body: &[u8] = if body.b == b"\n" { b"" } else { &body.b };
    (Some(PStr::ascii(&sha::hex256(body))), front)
}

/// `/sha256 ([0-9a-f]{64})/`
fn noted_sha(note: &PStr) -> Option<PStr> {
    const WORD: &[u8] = b"sha256 ";
    let hex = |s: &[u8]| s.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'));
    let mut at = note.b.windows(WORD.len() + 64);
    let hit = at.find(|w| w.starts_with(WORD) && hex(&w[WORD.len()..]))?;
    Some(PStr::bytes(&hit[WORD.len()..]))
}

fn is_sha(have: &Option<PStr>, sha: &str) -> bool {
    have.as_ref().is_some_and(|h| util::is(h, sha))
}

/// copies::ours: the summary is provably in the plugin's own form: its marker names a dispatch record
/// of this session that asked for that form, and no other compaction's. Only such a text is ever
/// written to a file.
pub fn ours(rc: &RunCtx, sid: &[u8], s: &Scan, nonce: Option<&str>) -> bool {
    if s.native || s.stub {
        return false;
    }
    let Some(own) = s.nonce.as_deref().filter(|n| nonce::valid(n.as_bytes())) else {
        return false;
    };
    if nonce.is_some_and(|n| n != own) {
        return false;
    }
    let rec = dispatch::read(rc.watch(), sid, Some(own.as_bytes()));
    rec.is_some() && !dispatch::is_native(rec.as_ref())
}

/// copies::others: that file, of this nonce, is another compaction's.
pub fn others(
    rc: &RunCtx,
    g: &Grammar,
    path: &[u8],
    s: &Scan,
    nonce: Option<&str>,
) -> Result<bool, String> {
    if s.native {
        return Ok(false);
    }
    let (have, front) = copy_sha(path);
    if have.is_none() || is_sha(&have, &s.sha256) || util::is(&said(&front, "verdict"), "native") {
        return Ok(false);
    }
    let own = util::defined_at(&front, "nonce");
    let own = own.map(|n| String::from_utf8_lossy(&n.b).into_owned());
    let n = nonce.map(String::from).or(own);
    if is_pointer(&front) {
        let marked = s.nonce.is_some() && s.nonce == n;
        return Ok(marked || !one_hook(rc, n.as_deref(), &front));
    }
    let raw = fs::read_file(path, None).unwrap_or_default();
    let body = frontmatter::read_text(&PStr::bytes(&raw)).map(|(_, body)| body);
    let marker = match body {
        Some(b) => detect::scan(g, &b, true)?.nonce,
        None => None,
    };
    Ok(marker.is_none_or(|m| m != n.unwrap_or_default()))
}

/// copies::one_hook: the hook's summary and the after-step's of that nonce are of one compaction,
/// whatever their checksums. `front`: of a file under the nonce.
pub fn one_hook(rc: &RunCtx, nonce: Option<&str>, front: &Val) -> bool {
    let Some(sd) = rc.sid_dir() else { return false };
    let Some(nonce) = nonce.filter(|n| nonce::valid(n.as_bytes())) else {
        return false;
    };
    let dir = util::join(&[&sd, b"/pending"]);
    let mut metas = Vec::new();
    for f in util::list_dir(&dir) {
        if !f.ends_with(b".post.json") {
            continue;
        }
        let raw = fs::read_file(&util::join(&[&dir, b"/", &f]), None).unwrap_or_default();
        let Some(j) = jsonc::decode(&raw).ok().filter(util::is_hash) else {
            continue;
        };
        let Some(at) = util::epoch_of(j.get("ts")) else {
            continue;
        };
        let own = util::defined_at(&j, "nonce");
        let took = !util::truthy(j.get("unsure"))
            && own.is_none()
            && util::is(&said(&j, "deferred"), nonce);
        metas.push((at, own, took));
    }
    let mut took = metas.iter().filter(|m| m.2);
    let (Some(first), None) = (took.next(), took.next()) else {
        return false;
    };
    let till = if util::is(&said(front, "writer"), "mod") {
        match util::epoch_of(front.get("date")) {
            Some(t) => t + 1.0,
            None => return false,
        }
    } else {
        timefmt::now()
    };
    let between = |(at, own, took): &(f64, Option<PStr>, bool)| {
        let same = own.as_ref().is_none_or(|n| util::is(n, nonce));
        !took && *at >= first.0 && *at <= till && same
    };
    !metas.iter().any(between)
}

/// copies::stub_scan: the scan that a stub in place of a summary stands for; None for a text.
pub fn stub_scan(raw: &[u8]) -> Option<Scan> {
    let line = raw.strip_suffix(b"\n").unwrap_or(raw);
    let head = format!("{{\"v\":1,\"summary\":\"{NO_TEXT}\",");
    if !line.starts_with(head.as_bytes()) || !line.ends_with(b"}") || line.contains(&b'\n') {
        return None;
    }
    if line.len() <= head.len() {
        return None;
    }
    let j = jsonc::decode(raw).ok().filter(util::is_hash)?;
    let hex = |s: &str, n: usize| {
        s.len() == n && s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
    };
    let digits =
        |s: &str, n: usize| (1..=n).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_digit());
    let word = |k: &str, ok: &dyn Fn(&str) -> bool| {
        let v = String::from_utf8(util::plain_at(&j, k)?.b).ok()?;
        ok(&v).then_some(v)
    };
    let count = |k: &str, n: usize| {
        word(k, &|s| digits(s, n))?;
        j.get(k).cloned()
    };
    let on = |k: &str| util::truthy(j.get(k));
    let mut s = Scan::of_body(Vec::new(), PStr::bytes(b""));
    s.stub = true;
    s.sha256 = word("sha256", &|s| hex(s, 64))?;
    s.chars = word("chars", &|s| digits(s, 9)).map_or(0, |n| n.parse().unwrap_or(0));
    s.nonce = word("nonce", &|s| hex(s, 8));
    s.sentinel_nonce = word("sentinel_nonce", &|s| hex(s, 8));
    s.scope = word("scope", &|s| matches!(s, "main" | "sub" | "manual"));
    s.sentinel_place = word("sentinel_place", &|s| matches!(s, "inside" | "after-close"));
    s.marker_line = count("marker_line", 3).unwrap_or(Val::Null);
    s.sentinel_from_end = count("sentinel_from_end", 6).unwrap_or(Val::Null);
    s.shape = word("shape", &|s| {
        matches!(s, "ours" | "numbered" | "headings" | "prose")
    });
    s.check_tokens = count("check_tokens", 6);
    s.verdict = word("verdict", &|s| {
        (2..=12).contains(&s.len()) && s.bytes().all(|c| c == b'-' || c.is_ascii_lowercase())
    });
    s.native = on("native");
    s.empty = on("empty");
    s.scope_missing = on("scope_missing");
    s.has_main_heading = on("has_main_heading");
    s.unclosed = on("unclosed");
    Some(s)
}

/// copies::where_full: the transcript that has the whole summary, and a pointer's text.
fn where_full(
    sid: &[u8],
    scope: &str,
    agent: Option<&PStr>,
    transcript: Option<&PStr>,
) -> (Option<PStr>, PStr) {
    let mut at = transcript.filter(|t| !t.b.is_empty()).cloned();
    if let (Some(main), Some(agent), "sub") = (&at, agent, scope) {
        let files = transcript_tail::subagent_files(Some(&main.b), Some(sid));
        let own = files.into_iter().find(|f| f.agent_id == agent.b);
        at = own.map(|f| PStr::bytes(&f.path)).or(at);
    }
    let named = match &at {
        Some(p) => util::text(&p.b),
        None => util::cat(&[&PStr::ascii("of session "), &PStr::bytes(sid)]),
    };
    let sub = if scope == "main" {
        ""
    } else {
        ", or in a file of its subagents/ folder"
    };
    let sentence = util::cat(&[
        &PStr::ascii(
            "This file holds no summary text: the full summary is in Claude Code's transcript ",
        ),
        &named,
        &PStr::ascii(sub),
        &PStr::ascii(concat!(
            ", in the row marked isCompactSummary, until Claude Code deletes that file.\n",
            "summary_sha256 and summary_chars are of the text below its opening lines (down to \"Summary:\") ",
            "and above \"If you need specific details\", without blank lines at either end, plus one newline.\n"
        )),
    ]);
    (at, sentence)
}

// ------------------------------------------------------------------ a raw summary in pending/

/// `<id6>.post.md` and `<nonce>.mod.md`, as own_stash takes a name: the stem and `post` or `mod`.
fn stash_name(name: &[u8]) -> Option<(String, &'static str)> {
    let name = std::str::from_utf8(name).ok()?;
    let hex = |s: &str, n: usize| {
        s.len() == n && s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
    };
    if let Some(stem) = name.strip_suffix(".mod.md") {
        return hex(stem, 8).then(|| (stem.to_string(), "mod"));
    }
    let stem = name.strip_suffix(".post.md")?;
    let own = match stem.strip_prefix('h') {
        Some(rest) => {
            let (id, n) = rest.split_once('-').unwrap_or((rest, "1"));
            hex(id, 5) && !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit())
        }
        None => hex(stem, 6),
    };
    own.then(|| (stem.to_string(), "post"))
}

/// copies::own_stash: one of the plugin's own raw summaries of this session.
fn own_stash(rc: &RunCtx, path: &[u8]) -> bool {
    let Some(sd) = rc.sid_dir() else { return false };
    let p = fs::path(path);
    if !p.is_file() || p.is_symlink() || stash_name(&fs::basename(path)).is_none() {
        return false;
    }
    let pending = fs::real_path(&util::join(&[&sd, b"/pending"]));
    let real = fs::real_path(path);
    matches!((real, pending), (Some(r), Some(d)) if fs::dirname(&r) == d)
}

/// What a save's answer says of a raw summary: the save's own, or a caller's.
#[derive(Clone, Debug, Default)]
pub struct Held {
    pub id6: Option<String>,
    pub nonce: Option<String>,
    /// The copy's path under the handoff root, and its whole path.
    pub rel: Option<PStr>,
    pub path: Option<PStr>,
    pub verdict: Option<String>,
    /// The text is not in the plugin's own form: no text of it is kept.
    pub not_ours: bool,
}

impl From<&Saved> for Held {
    fn from(s: &Saved) -> Held {
        Held {
            id6: Some(s.id6.clone()),
            nonce: s.nonce.clone(),
            rel: s.rel.clone(),
            path: s.path.clone(),
            verdict: Some(s.verdict.clone()),
            not_ours: s.not_ours,
        }
    }
}

fn unlink(path: &[u8]) -> bool {
    std::fs::remove_file(fs::path(path)).is_ok()
}

/// Text after `</summary>`, which no copy takes.
fn left_out(g: &Grammar, raw: &[u8]) -> Result<bool, String> {
    Ok(detect::normalize(g, &PStr::bytes(raw))?.left)
}

/// copies::drop_stash: true when the raw summary went: a copy holds it. Text after its `</summary>`
/// is kept redacted first, and the raw summary stays when that fails.
pub fn drop_stash(
    rc: &mut RunCtx,
    g: &Grammar,
    path: &[u8],
    result: &str,
    save: &Held,
) -> Result<bool, String> {
    let held = matches!(result, "saved" | "unattributed" | "late" | "exists");
    if !held || !own_stash(rc, path) {
        return Ok(false);
    }
    if let Some(raw) = fs::read_file(path, None)
        && !save.not_ours
        && left_out(g, &raw)?
    {
        return keep(rc, g, path, &raw, "after-close", save, None);
    }
    Ok(unlink(path))
}

/// copies::trailer_only: the text is the copy with this body sha256, plus lines after the copy's end.
pub fn trailer_only(s: &Scan, verdict: &str, sha: Option<&PStr>) -> bool {
    let Some(sha) = sha.filter(|_| verdict == "ok-trailer" && s.sentinel_from_end != Val::Null)
    else {
        return false;
    };
    let last = util::number_of(Some(&s.sentinel_from_end));
    let mut k = 0.0;
    for (j, l) in s.lines.iter().enumerate().rev() {
        if k >= last {
            break;
        }
        if !util::has_nonspace(l) {
            continue;
        }
        k += 1.0;
        let mut body = detect::joined(&s.lines[..=j]);
        body.b.push(b'\n');
        if util::is(sha, &sha::hex256(&body.b)) {
            return true;
        }
    }
    false
}

/// copies::settle_mismatch's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settled {
    Dropped,
    Kept,
}

/// copies::settle_mismatch, for a save whose result is `mismatch` (`EXISTS sha-differs`): the raw
/// summary goes when the copy holds all of it or no text of it may be kept, else it is kept redacted.
/// None: not one of the plugin's own, or it could not be settled.
pub fn settle_mismatch(
    rc: &mut RunCtx,
    g: &Grammar,
    path: &[u8],
    save: &Held,
    scan: Option<&Scan>,
) -> Result<Option<Settled>, String> {
    if !own_stash(rc, path) {
        return Ok(None);
    }
    let Some(raw) = fs::read_file(path, None) else {
        return Ok(None);
    };
    let dropped = |rc: &mut RunCtx, why: &str| {
        if !unlink(path) {
            return None;
        }
        let (id6, nonce) = stash_ids(path, save)?;
        let row = vec![
            ("id6", jsonc::s(&id6)),
            ("nonce", jsonc::opt_str(nonce.as_deref())),
            ("why", jsonc::s(why)),
            ("copy_rel", opt(save.rel.as_ref(), text)),
        ];
        rc.emit("stash_dropped", row);
        Some(Settled::Dropped)
    };
    if save.not_ours {
        return Ok(dropped(rc, "pointer"));
    }
    let own;
    let s = match scan {
        Some(s) => s,
        None => {
            own = detect::scan(g, &PStr::bytes(&raw), true)?;
            &own
        }
    };
    let sha = save.path.as_ref().and_then(|p| copy_sha(&p.b).0);
    let only = trailer_only(s, save.verdict.as_deref().unwrap_or(""), sha.as_ref());
    if only && !left_out(g, &raw)? {
        return Ok(dropped(rc, "redundant"));
    }
    let why = if only { "after-close" } else { "mismatch" };
    let kept = keep(rc, g, path, &raw, why, save, Some(s))?;
    Ok(kept.then_some(Settled::Kept))
}

/// copies::_stash_ids: the save's own ids, else those in the file's name.
fn stash_ids(path: &[u8], save: &Held) -> Option<(String, Option<String>)> {
    let (stem, kind) = stash_name(&fs::basename(path))?;
    let is_mod = kind == "mod";
    let id6 = if is_mod { &stem[..6] } else { &stem };
    Some((
        save.id6.clone().unwrap_or_else(|| id6.to_string()),
        save.nonce.clone().or(is_mod.then(|| stem.clone())),
    ))
}

/// copies::_keep: the raw summary rewritten with the copies' redaction to
/// pending/<id>.<post|mod>.mismatch.md, a side file beside it, then the raw one goes. True when kept.
fn keep(
    rc: &mut RunCtx,
    g: &Grammar,
    path: &[u8],
    raw: &[u8],
    why: &str,
    save: &Held,
    scan: Option<&Scan>,
) -> Result<bool, String> {
    let Some((stem, kind)) = stash_name(&fs::basename(path)) else {
        return Ok(false);
    };
    let Some((id6, nonce)) = stash_ids(path, save) else {
        return Ok(false);
    };
    let raw_sha = match scan {
        Some(s) => sha::hex256(&s.normalized.b),
        None => detect::scan(g, &PStr::bytes(raw), true)?.sha256,
    };
    let sha = save
        .path
        .as_ref()
        .map_or(Val::Null, |p| match copy_sha(&p.b) {
            // as the file has it, whatever it is
            (_, front) if is_pointer(&front) => {
                front.get("summary_sha256").cloned().unwrap_or(Val::Null)
            }
            (sha, _) => opt(sha, Val::Str),
        });
    let (kept, hits) = rc.redact(&util::text(raw), Some(&["HARD"]))?;
    let n: usize = hits.iter().map(|h| h.count).sum();
    let dir = fs::dirname(path);
    let at = |name: String| util::join(&[&dir, b"/", name.as_bytes()]);
    let tmp = at(format!(
        ".{stem}.{kind}.mismatch.tmp-{}-{}",
        std::process::id(),
        sha::rand_hex(4)
    ));
    if !lock::write_excl(&tmp, &kept.b, 0o600).unwrap_or(false) {
        return Ok(false);
    }
    let mut target = None;
    for i in 1..=9 {
        let more = if i > 1 {
            format!("-{i}")
        } else {
            String::new()
        };
        let name = format!("{stem}.{kind}{more}.mismatch");
        match std::fs::hard_link(fs::path(&tmp), fs::path(&at(format!("{name}.md")))) {
            Ok(()) => {
                target = Some(name);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => break,
        }
    }
    unlink(&tmp);
    let Some(name) = target else { return Ok(false) };
    let rules = if n > 0 {
        secrets::rule_ids(&hits)
    } else {
        PStr::ascii("-")
    };
    let redacted = util::cat(&[&PStr::ascii(&format!("{n} (")), &rules, &PStr::ascii(")")]);
    let mut side = jsonc::encode_bytes(&jsonc::obj(vec![
        ("v", number(1)),
        ("id6", jsonc::s(&id6)),
        ("nonce", jsonc::opt_str(nonce.as_deref())),
        ("kind", jsonc::s(kind)),
        ("raw_sha256", jsonc::s(&raw_sha)),
        ("kept_sha256", jsonc::s(&sha::hex256(&kept.b))),
        ("redacted", Val::Str(redacted)),
        ("copy_rel", opt(save.rel.as_ref(), text)),
        ("copy_sha256", sha),
        ("ts", jsonc::s(&timefmt::iso(timefmt::now(), true))),
    ]));
    side.push(b'\n');
    let _ = lock::write_excl(&at(format!("{name}.json")), &side, 0o600);
    unlink(path);
    let row = vec![
        ("id6", jsonc::s(&id6)),
        ("nonce", jsonc::opt_str(nonce.as_deref())),
        ("why", jsonc::s(why)),
        ("redacted_n", number(n)),
    ];
    rc.emit("stash_kept", row);
    Ok(true)
}

// ------------------------------------------------------------------ attribution

pat! {
    SUB_COPY = re("", r"\A([0-9]{4}-[0-9]{2}-[0-9]{2}_[0-9]{2}-[0-9]{2}-[0-9]{2})_([0-9a-z]{8})_c[0-9]+-([0-9a-z-]+)\.md\z");
}

/// copies::attribute's answer: the file under its new name.
#[derive(Clone, Debug, PartialEq)]
pub struct Attributed {
    pub path: PStr,
    pub rel: PStr,
    pub seq: usize,
}

/// `<block>` and what follows it, of `---\n<block>\n---\n<rest>`.
fn split_front(raw: &[u8]) -> Option<(&[u8], &[u8])> {
    let rest = raw.strip_prefix(b"---\n")?;
    let end = rest.windows(5).position(|w| w == b"\n---\n")?;
    Some((&rest[..end], &rest[end + 5..]))
}

/// copies::attribute: a sub-agent's copy of an unknown agent made anew under the agent's name, the
/// body byte for byte; the old file goes once the new one reads back. Err: why not, Perl's `why`.
pub fn attribute(
    rc: &mut RunCtx,
    path: &[u8],
    agent: Option<&PStr>,
    proof: &str,
) -> Result<Attributed, &'static str> {
    let base = PStr::bytes(&fs::basename(path));
    let g = SUB_COPY.find(&base).ok_or("not-sub-unknown")?;
    let of = |i| super::idrange::word(&base, &g, i).unwrap_or_default();
    let (stamp, sid8, id6) = (of(1), of(2), of(3));
    let dir = fs::dirname(path);
    if fs::basename(&dir) != b"subagents" || fs::basename(&fs::dirname(&dir)) != b"compact" {
        return Err("not-subagents");
    }
    let word = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-');
    let agent = agent
        .filter(|a| a.b.first().is_some_and(u8::is_ascii_alphanumeric) && a.b.iter().all(word))
        .ok_or("agent")?;
    let raw = fs::read_file(path, None).ok_or("unreadable")?;
    let (head, body) = split_front(&raw).ok_or("frontmatter")?;
    let front = frontmatter::read(&raw).ok_or("frontmatter")?;
    if !util::is(&said(&front, "actor"), "sub-unknown") {
        return Err("frontmatter");
    }
    let sid = util::defined_at(&front, "session_id").ok_or("frontmatter")?;
    let tag = util::join(&[b"-a", &agent.b[..agent.b.len().min(8)]]);
    let sd = rc.sid_dir().ok_or("no-watch")?;
    let owner = Owner {
        sid: sid.b,
        actor: agent.b.clone(),
    };
    let line = |k: &str, v: Val| {
        let block = frontmatter::write(&[(k, v)]);
        block[4..block.len() - 5].to_vec()
    };
    let make = || -> Result<(Vec<u8>, usize), &'static str> {
        let seq = seq(&dir, sid8.as_bytes(), &tag);
        let name = [
            format!("{stamp}_{sid8}").as_bytes(),
            &tag,
            format!("_c{seq}-{id6}.md").as_bytes(),
        ]
        .concat();
        let new = util::join(&[&dir, b"/", &name]);
        let count = format!("compaction_seq: {seq}").into_bytes();
        let mut lines: Vec<Vec<u8>> = Vec::new();
        let mut counted = false;
        for l in util::split(head, b'\n') {
            lines.push(if l.starts_with(b"actor: ") {
                line("actor", text(agent))
            } else if l.starts_with(b"compaction_seq: ") {
                counted = true;
                count.clone()
            } else {
                l.to_vec()
            });
        }
        if !counted {
            lines.push(count);
        }
        let now = timefmt::iso(timefmt::now(), false);
        lines.push(line(
            "attributed_by",
            jsonc::s(&format!("reconcile-{proof}")),
        ));
        lines.push(line("attributed_at", jsonc::s(&now)));
        lines.push(line("renamed_from", text(&base)));
        let data = util::join(&[b"---\n", &lines.join(&b'\n'), b"\n---\n", body]);
        match lock::write_excl(&new, &data, 0o400) {
            Ok(true) => {}
            Ok(false) => return Err("exists"),
            Err(e) => return Err(failed(&e.to_string())),
        }
        corrupt_for_a_test(&new);
        let back = fs::read_file(&new, None).unwrap_or_default();
        let named = frontmatter::read(&back).is_some_and(|f| util::eq(&said(&f, "actor"), agent));
        if !named || split_front(&back).is_none_or(|(_, b)| b != body) {
            unlink(&new);
            return Err("verify");
        }
        if !unlink(path) {
            unlink(&new);
            return Err("unlink");
        }
        Ok((new, seq))
    };
    let file = util::join(&[&sd, b"/seq.lock"]);
    let made = rc.with_lock(&file, &owner, 500, |_| make());
    let (new, seq) = match made {
        Ok(made) => made?,
        Err(e) => return Err(lock_failed(&e)),
    };
    let path = PStr::bytes(&new);
    Ok(Attributed {
        rel: under_root(rc, &path),
        path,
        seq,
    })
}

/// Test seam STORE_TEST_FILL_CORRUPT=1: one byte of a new file changed before it is read back.
fn corrupt_for_a_test(path: &[u8]) {
    if !seams::get("STORE_TEST_FILL_CORRUPT").is_some_and(|v| v == "1") {
        return;
    }
    let p = fs::path(path);
    util::set_mode(&p, 0o600);
    if let Some(mut d) = fs::read_file(path, None).filter(|d| d.len() > 1) {
        let at = d.len() - 2;
        d[at] = if d[at] == b'x' { b'y' } else { b'x' };
        let _ = std::fs::write(&p, d);
        util::set_mode(&p, 0o400);
    }
}

/// `substr($path, length(rc::root()) + 1)`
fn under_root(rc: &RunCtx, path: &PStr) -> PStr {
    let n = rc.root().map_or(0, <[u8]>::len) + 1;
    let mut rest = Vec::new();
    if !path.utf8 {
        return PStr::bytes(path.b.get(n..).unwrap_or(b""));
    }
    for cp in path.code_points().into_iter().skip(n) {
        jsonc::push_utf8(&mut rest, cp);
    }
    PStr {
        b: rest,
        utf8: true,
    }
}

/// copies::_seq: one more than the copies this actor has in the folder.
fn seq(dir: &[u8], sid8: &[u8], tag: &[u8]) -> usize {
    let own = |f: &Vec<u8>| {
        let rest = after_stamp(f).and_then(|r| r.strip_prefix(sid8)?.strip_prefix(tag));
        let rest = rest.and_then(|r| r.strip_prefix(b"_c")).map(util::digits);
        rest.is_some_and(|(n, rest)| !n.is_empty() && rest.starts_with(b"-"))
    };
    util::list_dir(dir).iter().filter(|f| own(f)).count() + 1
}

// ------------------------------------------------------------------ the ledger's base

/// copies::ledger_base: the file whose ledger lines a new main copy must not lose: the session's
/// newest earlier ok copy, or its newest published handoff when that is as new or newer. None when a
/// copy of this very summary comes first.
fn ledger_base(
    rc: &RunCtx,
    sid: &[u8],
    bucket: &PStr,
    nonce: Option<&str>,
    sha: &str,
    ok: &[PStr],
) -> Option<PStr> {
    let mut copy = None;
    for c in session_copies(rc, sid, "main", Some(bucket))
        .into_iter()
        .rev()
    {
        if nonce.is_some_and(|n| util::is(&said(&c.front, "nonce"), n)) {
            return None;
        }
        if is_sha(&copy_sha(&c.path.b).0, sha) {
            return None;
        }
        let verdict = util::defined_at(&c.front, "verdict");
        if verdict.is_none_or(|v| ok.iter().any(|o| util::eq(o, &v))) {
            copy = Some(c);
            break;
        }
    }
    let handoff = session_handoffs(rc, sid, Some(bucket)).pop();
    match (handoff, copy) {
        (Some(h), Some(c)) if h.epoch < c.epoch => Some(c.path),
        (Some(h), _) => Some(h.path),
        (None, c) => c.map(|c| c.path),
    }
}

/// How many ledger lines a copy got back, and how many its summary changed or gave a used id.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub carried: usize,
    pub changed: usize,
    pub reused: usize,
}

struct Carried {
    /// The body with the lines, and the frontmatter's note.
    text: Option<(PStr, String)>,
    counts: Option<Counts>,
}

/// copies::_ledger for a main copy of the plugin's own form.
fn carried(
    rc: &RunCtx,
    sid: &[u8],
    bucket: &PStr,
    verdict: &str,
    s: &Scan,
    nonce: Option<&str>,
    body: &PStr,
) -> Option<Carried> {
    let spec = rc.spec.as_ref().ok()?;
    let ok: Vec<PStr> = spec
        .list("ok_verdicts")
        .iter()
        .filter_map(util::scalar)
        .collect();
    let prev = ledger_base(rc, sid, bucket, nonce, &s.sha256, &ok)?;
    if !ok.iter().any(|o| util::is(o, verdict)) {
        return None;
    }
    let (sha, front) = copy_sha(&prev.b);
    let empty = matches!(&front, Val::Map(kv) if kv.is_empty());
    let same = nonce.is_some_and(|n| util::is(&said(&front, "nonce"), n));
    if empty || is_sha(&sha, &s.sha256) || same {
        return None;
    }
    let raw = fs::read_file(&prev.b, None).unwrap_or_default();
    let (_, base) = frontmatter::read_text(&PStr::bytes(&raw))?;
    let o = Opts::of_spec(spec);
    let r = ledger::check(&base, body, &o);
    let counts = Counts {
        carried: r.ids.len(),
        changed: r.changed.len(),
        reused: r.reused.len(),
    };
    let text = (!r.carry.is_empty()).then(|| {
        (
            ledger::carry(body, &r, &o),
            ledger::copy_note(&r, &s.sha256),
        )
    });
    Some(Carried {
        text,
        counts: Some(counts).filter(|c| *c != Counts::default()),
    })
}

// ------------------------------------------------------------------ save

/// copies::save's arguments. A null value is one that was not given.
pub struct Save<'a> {
    pub sid: &'a [u8],
    pub nonce: Option<String>,
    /// `mod` or [`POSTCOMPACT`].
    pub writer: &'a str,
    /// `main`, `sub` or `unknown`.
    pub scope: &'a str,
    pub agent: Option<PStr>,
    /// The tokens before and after.
    pub tokens: (Val, Val),
    /// Characters from a hook's payload, bytes from an argument: it names the transcript's folder.
    pub cwd: Option<PStr>,
    /// The caller's git::where.
    pub at: Option<Where>,
    pub transcript: Option<PStr>,
    pub trigger: Val,
    /// The dispatch record; None: read by the nonce.
    pub dispatch: Option<Val>,
    pub seat_state: Val,
    /// Null: the record's, else `none`.
    pub channel: Val,
    /// None: detect::verdict with `facts`.
    pub verdict: Option<String>,
    pub facts: Facts,
    /// Saved by reconcile, from a stash: a newer copy may exist, so nothing is carried.
    pub late: bool,
    pub queue_lane: Val,
    pub evidence: Val,
    /// The summary repeats an earlier marker: saved under its text's name, with no nonce.
    pub content_name: bool,
    pub proof: Val,
    /// The ms a hook needs after the save (limit.rs); with less the save waits.
    pub after_ms: i64,
}

/// `Saved::result` of a save that a hook has no time for: nothing is written and no row says so. The
/// stash waits for the session's next reconcile, as when the hook is ended here.
pub const WAITS: &str = "waits";

impl<'a> Save<'a> {
    /// The arguments every caller has, the others not given.
    pub fn new(sid: &'a [u8], writer: &'a str, scope: &'a str) -> Save<'a> {
        Save {
            sid,
            nonce: None,
            writer,
            scope,
            agent: None,
            tokens: (Val::Null, Val::Null),
            cwd: None,
            at: None,
            transcript: None,
            trigger: Val::Null,
            dispatch: None,
            seat_state: Val::Null,
            channel: Val::Null,
            verdict: None,
            facts: Facts::default(),
            late: false,
            queue_lane: Val::Null,
            evidence: Val::Null,
            content_name: false,
            proof: Val::Null,
            after_ms: 0,
        }
    }
}

/// copies::save's answer.
#[derive(Clone, Debug)]
pub struct Saved {
    pub exit: i32,
    pub line1: PStr,
    pub line2: PStr,
    /// `saved`, `unattributed`, `late`, `exists`, `mismatch`, `failed:<why>` or [`WAITS`].
    pub result: String,
    pub path: Option<PStr>,
    pub rel: Option<PStr>,
    pub verdict: String,
    pub id6: String,
    pub sha256: String,
    pub nonce: Option<String>,
    pub seq: Option<usize>,
    pub not_ours: bool,
    /// Where the full summary is, for a file that is a pointer: a path or `-`.
    pub transcript: Option<PStr>,
    pub secret_hits: Vec<PStr>,
    pub ledger: Option<Counts>,
    /// The text is the copy plus lines after the copy's own end.
    pub trailer: bool,
    pub bucket: Option<Bucket>,
}

/// What the save did under seq.lock.
enum Done {
    Exists {
        path: PStr,
        matches: bool,
        front: Val,
        sha: Option<PStr>,
    },
    Saved {
        path: PStr,
        seq: Option<usize>,
        id6: String,
    },
    Failed(&'static str),
}

/// Why a write under the lock failed, as Perl reads it from the error's text (`/lock-timeout/`), which
/// can have a path in it.
fn failed(e: &str) -> &'static str {
    if e.contains("lock-timeout") {
        "lock-timeout"
    } else {
        "write-error"
    }
}

fn lock_failed(e: &LockErr) -> &'static str {
    match e {
        LockErr::Timeout => "lock-timeout",
        LockErr::Open(e) | LockErr::Write(e) => failed(&e.to_string()),
    }
}

fn refused(rc: &mut RunCtx, a: &Save, mut r: Saved, why: &str) -> Saved {
    r.result = format!("failed:{why}");
    let row = vec![
        ("nonce", jsonc::opt_str(r.nonce.as_deref())),
        ("id6", jsonc::s(&r.id6)),
        ("result", jsonc::s(&r.result)),
        ("slot", Val::Null),
        ("rel_path", Val::Null),
        ("writer", jsonc::s(a.writer)),
    ];
    rc.emit("copy", row);
    r.exit = 3;
    r.line2 = PStr::ascii(&format!("REFUSED: {why}"));
    r
}

/// copies::_transcript: the transcript of a compaction whose saver was not told it: what its
/// PostCompact hook got, else Claude Code's file for this session and folder.
fn transcript_of(rc: &RunCtx, sid: &[u8], id6: &str, cwd: Option<&PStr>) -> Option<PStr> {
    let noted = rc.sid_dir().and_then(|d| {
        let file = util::join(&[&d, b"/pending/", id6.as_bytes(), b".post.json"]);
        let j = jsonc::decode(&fs::read_file(&file, None)?).ok()?;
        util::plain_at(&j, "transcript").filter(|t| !t.b.is_empty())
    });
    let here: Vec<&PStr> = cwd.into_iter().collect();
    noted.or_else(|| session_path::transcript_path(None, sid, &here))
}

/// copies::save: the summary, or a pointer for one that is not ours, as a new read-only file; or what
/// is there already. `s`: the scan of the text, or of the stub that stands for it. An error is a
/// damaged spec's, before anything is written.
pub fn save(rc: &mut RunCtx, g: &Grammar, s: &mut Scan, a: &Save) -> Result<Saved, Stop> {
    let valid = |n: &Option<String>| n.clone().filter(|n| nonce::valid(n.as_bytes()));
    let nonce = if a.content_name {
        None
    } else {
        valid(&a.nonce).or_else(|| valid(&s.nonce))
    };
    let nonce_ref = nonce.as_deref();
    let ptr = a.content_name || !ours(rc, a.sid, s, nonce_ref);
    let rec = match &a.dispatch {
        Some(r) => Some(r.clone()),
        None => dispatch::read(rc.watch(), a.sid, nonce_ref.map(str::as_bytes)),
    };
    let mut facts = a.facts.clone();
    facts.scope.get_or_insert_with(|| a.scope.to_string());
    let verdict = match &a.verdict {
        Some(v) => v.clone(),
        None => detect::verdict(g, s, &facts)?,
    };
    let id6 = id6(nonce_ref, &s.sha256);
    let mut ret = Saved {
        exit: 0,
        line1: detect::verdict_line(s, &verdict),
        line2: PStr::ascii(""),
        result: String::new(),
        path: None,
        rel: None,
        verdict: verdict.clone(),
        id6: id6.clone(),
        sha256: s.sha256.clone(),
        nonce: nonce.clone(),
        seq: None,
        not_ours: ptr,
        transcript: None,
        secret_hits: Vec::new(),
        ledger: None,
        trailer: false,
        bucket: None,
    };
    if !rc.root_ok("handoff_root") {
        let why = rc.root_reason("handoff_root").unwrap_or("root-unsafe");
        return Ok(refused(rc, a, ret, why));
    }
    let Some(sid_dir) = rc.sid_dir() else {
        return Ok(refused(rc, a, ret, "no-watch"));
    };

    let cwd = a.cwd.as_ref().map(|c| c.b.as_slice());
    let at = match &a.at {
        Some(at) => at.clone(),
        None => git::where_is(&limit::Timed, cwd, git::TIMEOUT_MS),
    };
    // git's answer names the folder: a copy is never filed by half of it
    if limit::cut() || limit::within(a.after_ms) < a.after_ms {
        ret.result = WAITS.into();
        ret.exit = 3;
        return Ok(ret);
    }
    let bk = bucket::resolve(rc, a.sid, cwd, None, Some(at.clone()))?;
    let main = a.scope == "main";
    let actor = match a.scope {
        "main" => PStr::ascii("main"),
        "sub" => a
            .agent
            .clone()
            .unwrap_or_else(|| PStr::ascii("sub-unknown")),
        _ => PStr::ascii("unknown"),
    };
    let own = |p: &&PStr| a.scope == "sub" && p.b.first().is_some_and(u8::is_ascii_alphanumeric);
    let tag = match a.agent.as_ref().filter(own) {
        Some(p) => util::cat(&[&PStr::ascii("-a"), &util::head(p, 8)]),
        None => PStr::ascii(""),
    };

    // the secret scan of the summary before anything is written
    let mut body = s.normalized.clone();
    let mut tp = a.transcript.clone();
    if ptr && tp.is_none() {
        tp = transcript_of(rc, a.sid, &id6, a.cwd.as_ref());
    }
    let hits = rc.scan(&body)?;
    let mut redacted = None;
    if ptr {
        let (full, sentence) = where_full(a.sid, a.scope, a.agent.as_ref(), tp.as_ref());
        ret.transcript = Some(full.unwrap_or_else(|| PStr::ascii("-")));
        body = sentence;
    } else if secrets::has_hard(&hits) {
        let (red, rh) = rc.redact(&body, Some(&["HARD"]))?;
        let n: usize = rh.iter().map(|h| h.count).sum();
        redacted = Some(util::cat(&[
            &PStr::ascii(&format!("{n} (")),
            &secrets::rule_ids(&rh),
            &PStr::ascii(&format!("); sha256 {}", s.sha256)),
        ]));
        body = red;
    }
    ret.secret_hits = hits.iter().map(|h| secrets::name_of(&h.id)).collect();

    let prev = prev_copy(rc, a.sid, &bk.path, false);
    let lineage = sessions::lineage(rc, a.sid);
    let line_of = |k: &str| lineage.as_ref().and_then(|l| l.get(k)).cloned();
    let of_rec = |k: &str| rec.as_ref().and_then(|r| r.get(k)).cloned();
    let given = |v: &Val| Some(v.clone()).filter(|v| *v != Val::Null);
    let mut w = Writing {
        a,
        s,
        g,
        nonce: nonce_ref,
        ptr,
        verdict: &verdict,
        bk: &bk,
        at: &at,
        dir: util::cat(&[&bk.path, &PStr::ascii(slot_dir(a.scope))]),
        tag,
        id6: &id6,
        body,
        prev,
        previous_session: line_of("previous_session_id").unwrap_or(Val::Null),
        lineage_reason: line_of("lineage_reason").unwrap_or(Val::Null),
        // (the version is asked for under the lock, and kept from then on)
        pid: rc.process_id(),
        actor: &actor,
        transcript: tp,
        trigger: given(&a.trigger)
            .or_else(|| of_rec("trigger"))
            .unwrap_or(Val::Null),
        channel: given(&a.channel).unwrap_or_else(|| match &rec {
            Some(_) => of_rec("channel").unwrap_or(Val::Null),
            None => jsonc::s("none"),
        }),
        redacted: redacted.clone(),
        ledger: None,
    };
    let owner = Owner {
        sid: a.sid.to_vec(),
        actor: actor.b.clone(),
    };
    let file = util::join(&[&sid_dir, b"/seq.lock"]);
    let wait_ms = limit::for_child(5000).unwrap_or(0);
    let done = rc.with_lock(&file, &owner, wait_ms, |rc| w.under_lock(rc));
    ret.ledger = w.ledger;
    let done = match done {
        Err(e) => Done::Failed(lock_failed(&e)),
        Ok(Err(e)) => Done::Failed(failed(&e)),
        Ok(Ok(done)) => done,
    };
    let slot = match a.scope {
        "main" => "main",
        "sub" => "subagents",
        _ => "unattributed",
    };
    match done {
        Done::Failed(why) => Ok(refused(rc, a, ret, why)),
        Done::Exists {
            path,
            matches,
            front,
            sha,
        } => {
            ret.result = if matches { "exists" } else { "mismatch" }.into();
            // a difference that is only lines after the copy's own end: the copy is complete
            ret.trailer = !matches && trailer_only(s, &verdict, sha.as_ref());
            let rel = under_root(rc, &path);
            let on = |k, yes: bool| yes.then_some((k, Val::Bool(true)));
            let mut row = vec![
                ("nonce", jsonc::opt_str(nonce_ref)),
                ("id6", jsonc::s(&id6)),
                ("result", jsonc::s(&ret.result)),
                ("slot", jsonc::s(slot)),
                ("rel_path", text(&rel)),
                ("writer", jsonc::s(a.writer)),
            ];
            row.extend(on("trailer", ret.trailer));
            row.extend(on("pointer", is_pointer(&front)));
            rc.emit("copy", row);
            let before = front.get("verdict").filter(|v| **v != Val::Null);
            let theirs = util::plain_at(&front, "writer");
            if a.writer == "mod"
                && theirs.is_some_and(|w| postcompact_writer(&w.b))
                && let Some(v) = before
                && !util::scalar(v).is_some_and(|v| util::is(&v, &verdict))
            {
                let mut row = vec![
                    ("nonce", jsonc::opt_str(nonce_ref)),
                    ("postcompact", v.clone()),
                    ("after_step", jsonc::s(&verdict)),
                ];
                row.extend(on("trailer", ret.trailer));
                rc.emit("verdict_mismatch", row);
            }
            ret.transcript = is_pointer(&front).then(|| {
                let tp = util::plain_at(&front, "transcript_path");
                let (full, _) = where_full(a.sid, a.scope, a.agent.as_ref(), tp.as_ref());
                full.unwrap_or_else(|| PStr::ascii("-"))
            });
            let how = match (matches, ret.trailer) {
                (true, _) => " sha-match",
                (_, true) => " sha-differs-trailer",
                _ => " sha-differs",
            };
            ret.line2 = util::cat(&[
                &PStr::ascii("EXISTS: "),
                &util::abbrev(&path.b),
                &PStr::ascii(how),
            ]);
            (ret.path, ret.rel) = (Some(path), Some(rel));
            Ok(ret)
        }
        Done::Saved { path, seq, id6 } => {
            ret.result = match a.scope {
                _ if a.late => "late",
                "unknown" => "unattributed",
                _ => "saved",
            }
            .into();
            let rel = under_root(rc, &path);
            let mut row = vec![
                ("nonce", jsonc::opt_str(nonce_ref)),
                ("id6", jsonc::s(&id6)),
                ("result", jsonc::s(&ret.result)),
                ("slot", jsonc::s(slot)),
                ("rel_path", text(&rel)),
                ("writer", jsonc::s(a.writer)),
                ("seq", opt(seq, number)),
                ("redacted", Val::Bool(redacted.is_some())),
            ];
            if ptr {
                row.push(("pointer", Val::Bool(true)));
            }
            if a.proof != Val::Null {
                row.push(("proof", a.proof.clone()));
            }
            if let Some(c) = ret.ledger {
                let counts = vec![
                    ("carried", number(c.carried)),
                    ("changed", number(c.changed)),
                    ("reused", number(c.reused)),
                ];
                row.push(("ledger", jsonc::obj(counts)));
            }
            rc.emit("copy", row);
            let source = if a.writer == "mod" {
                "after-step"
            } else {
                "postcompact"
            };
            let row = vec![
                ("nonce", jsonc::opt_str(nonce_ref)),
                ("verdict", jsonc::s(&verdict)),
                ("verdict_source", jsonc::s(source)),
                ("marker_line", s.marker_line.clone()),
                ("sentinel_from_end", s.sentinel_from_end.clone()),
            ];
            rc.emit("verdict", row);
            debug_assert!(main || ret.ledger.is_none());
            ret.line2 = util::cat(&[&PStr::ascii("Saved copy: "), &util::abbrev(&path.b)]);
            (ret.path, ret.rel, ret.seq, ret.id6) = (Some(path), Some(rel), seq, id6);
            ret.bucket = Some(bk);
            Ok(ret)
        }
    }
}

/// What `save` hands to its part under the lock.
struct Writing<'a> {
    a: &'a Save<'a>,
    s: &'a Scan,
    g: &'a Grammar,
    nonce: Option<&'a str>,
    ptr: bool,
    verdict: &'a str,
    bk: &'a Bucket,
    at: &'a Where,
    dir: PStr,
    /// `-a<agent8>` in a sub-agent's file name.
    tag: PStr,
    id6: &'a str,
    body: PStr,
    prev: Option<PStr>,
    previous_session: Val,
    lineage_reason: Val,
    pid: Val,
    actor: &'a PStr,
    transcript: Option<PStr>,
    trigger: Val,
    channel: Val,
    redacted: Option<PStr>,
    ledger: Option<Counts>,
}

impl Writing<'_> {
    /// The file of this summary when there is one; `cur`: the first id that is free.
    fn existing(&self, rc: &RunCtx, cur: &mut String) -> Result<Option<Done>, String> {
        for i in 1..=9 {
            let Some(path) = find(&self.bk.path, cur.as_bytes()) else {
                break;
            };
            let next = format!("{}-{}", self.id6, i + 1);
            let (sha, front) = copy_sha(&path.b);
            // the same id of another session or another nonce is a collision, never "already saved"
            let same = util::eq(&said(&front, "session_id"), &PStr::bytes(self.a.sid))
                && util::is(&said(&front, "nonce"), self.nonce.unwrap_or(""));
            let named = self.nonce.is_some();
            if same && named && others(rc, self.g, &path.b, self.s, self.nonce)? {
                *cur = next;
                continue;
            }
            let matches =
                same && sha.is_some() && (is_sha(&sha, &self.s.sha256) || (self.ptr && named));
            if !matches && (!same || cur.starts_with('h')) {
                *cur = next;
                continue;
            }
            return Ok(Some(Done::Exists {
                path,
                matches,
                front,
                sha,
            }));
        }
        Ok(None)
    }

    fn under_lock(&mut self, rc: &mut RunCtx) -> Result<Done, String> {
        let (a, s) = (self.a, self.s);
        let mut cur = self.id6.to_string();
        if let Some(done) = self.existing(rc, &mut cur)? {
            return Ok(done);
        }
        let sid8 = &a.sid[..a.sid.len().min(8)];
        let known = a.scope != "unknown";
        let seq = known.then(|| seq(&self.dir.b, sid8, &self.tag.b));
        let mut note = None;
        if a.scope == "main" && !a.late && !self.ptr {
            let l = carried(
                rc,
                a.sid,
                &self.bk.path,
                self.verdict,
                s,
                self.nonce,
                &self.body,
            );
            if let Some(l) = l {
                self.ledger = l.counts;
                if let Some((body, n)) = l.text {
                    (self.body, note) = (body, Some(n));
                }
            }
        }
        let end = match seq {
            Some(n) => format!("_c{n}-{cur}.md"),
            None => format!("_{cur}.md"),
        };
        let path = util::cat(&[
            &self.dir,
            &PStr::ascii(&format!("/{}_", timefmt::file_stamp(timefmt::now()))),
            &PStr::bytes(sid8),
            &self.tag,
            &PStr::ascii(&end),
        ]);
        let front = self.front(rc, seq, note);
        fs::mkdir_p(&self.dir.b).map_err(|e| e.to_string())?;
        let mut data = [front, self.body.b.clone()].concat();
        if self.body.b.last() != Some(&b'\n') {
            data.push(b'\n');
        }
        if !lock::write_excl(&path.b, &data, 0o400).map_err(|e| e.to_string())? {
            return Ok(Done::Failed("race"));
        }
        let back = fs::read_file(&path.b, None);
        let back = back.and_then(|b| frontmatter::read(&b));
        let own = |f: &Val| util::eq(&said(f, "session_id"), &PStr::bytes(a.sid));
        if !back.as_ref().is_some_and(own) {
            return Ok(Done::Failed("frontmatter-parse"));
        }
        Ok(Done::Saved {
            path,
            seq,
            id6: cur,
        })
    }

    fn front(&self, rc: &mut RunCtx, seq: Option<usize>, note: Option<String>) -> Vec<u8> {
        let (a, s, at) = (self.a, self.s, self.at);
        let status = || jsonc::s(copy_status::copy_status(&self.body));
        let kind = match a.scope {
            "sub" => "subagent-summary",
            _ => "compact-summary",
        };
        let cc = rc.cc_version().map(|(v, _)| v);
        let mut kv = vec![
            ("kind", jsonc::s(kind)),
            ("writer", jsonc::s(a.writer)),
            ("nonce", jsonc::opt_str(self.nonce)),
            ("date", jsonc::s(&timefmt::iso(timefmt::now(), false))),
            ("session_id", bytes(a.sid)),
            ("actor", text(self.actor)),
            ("previous_session_id", self.previous_session.clone()),
            ("lineage_reason", self.lineage_reason.clone()),
            ("transcript_path", opt(self.transcript.as_ref(), text)),
            ("claude_pid", self.pid.clone()),
            ("cc_version", opt(cc, Val::Str)),
            ("plugin_version", rc.ctx.version.clone()),
            ("plugin_root", bytes(&rc.ctx.root)),
            ("repository", bytes(&self.bk.repo)),
            ("bucket", text(&self.bk.rel)),
            ("bucket_source", jsonc::s(self.bk.source.label())),
            ("worktree", opt(at.toplevel.as_deref(), bytes)),
            ("branch", opt(at.branch.as_ref(), text)),
            ("git_commit", opt(at.head.as_deref(), bytes)),
            ("status", if self.ptr { Val::Null } else { status() }),
            ("queue_lane", a.queue_lane.clone()),
            (
                "previous_handoff",
                opt(self.prev.as_ref(), |p| Val::Str(util::abbrev(&p.b))),
            ),
            ("trigger", self.trigger.clone()),
            ("compaction_seq", opt(seq, number)),
            ("tokens_before", a.tokens.0.clone()),
            ("tokens_after", a.tokens.1.clone()),
            ("verdict", jsonc::s(self.verdict)),
            ("channel", self.channel.clone()),
            ("seat_state", a.seat_state.clone()),
            ("evidence", a.evidence.clone()),
            ("redacted", opt(self.redacted.as_ref(), text)),
        ];
        if self.ptr {
            let chars = i64::try_from(s.chars).unwrap_or(i64::MAX);
            kv.push(("summary_text", jsonc::s(NO_TEXT)));
            kv.push(("summary_sha256", jsonc::s(&s.sha256)));
            kv.push(("summary_chars", Val::Num(Num::Iv(chars))));
        }
        kv.push(("ledger_carried", jsonc::opt_str(note.as_deref())));
        kv.push(("finished_by", opt(rc.finished_by(), text)));
        frontmatter::write(&kv)
    }
}
