//! hook/precompact: PreCompact (plugin/helper/cmd/hook.pl on_PreCompact and its helpers): the plugin's
//! fallback text for a compaction no mod shaped, nothing for one the mod did or one that keeps Claude
//! Code's own form, or that form's one added instruction. Only with `rulings_pages` off, where the texts
//! are those of the setting off whatever the rulings' counts say, so none is read here.

use super::{Call, Done, actor};
use crate::corelib::dispatch::{self, Dated, Dispatch, is_mod, is_native};
use crate::corelib::dispatch_open::{has_agent, is_plus, nonce_of, of_actor, text_at};
use crate::corelib::rc::{RunCtx, number};
use crate::corelib::summary_form::{native_form, plus_form};
use crate::corelib::{assemble, copies, detect, nonce, rollup, util, watchcall};
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs::Died;
use crate::proc::ident::{Claude, same_start_text};
use crate::timefmt;

/// How old the mod's record of the compaction under way can be ($NATIVE_RECORD_S).
const NATIVE_RECORD_S: f64 = 120.0;

/// The payload's trigger, or `unknown` (`/^(manual|auto)$/`).
fn trigger(p: &Val) -> PStr {
    let known = |t: &PStr| {
        let t = t.b.strip_suffix(b"\n").unwrap_or(&t.b);
        t == b"manual" || t == b"auto"
    };
    let said = util::plain_at(p, "trigger").filter(known);
    said.unwrap_or_else(|| PStr::ascii("unknown"))
}

fn lossy(v: Option<&Val>) -> Option<String> {
    let t = v.and_then(util::scalar)?;
    Some(String::from_utf8_lossy(&t.b).into_owned())
}

/// The record's process is this one, where either side may not know it.
fn same_process(r: &Val, own: &Claude) -> bool {
    let pid = text_at(r, "pid").is_none_or(|p| p.b == own.pid.to_string().as_bytes());
    let start = match (lossy(own.lstart.as_ref()), lossy(r.get("pid_lstart"))) {
        (Some(a), Some(b)) => same_start_text(&a, &b),
        _ => true,
    };
    pid && start
}

/// The records of the session, oldest first; none without a watch folder.
fn records(rc: &RunCtx) -> Vec<Dated> {
    match (rc.watch(), rc.sid()) {
        (Some(w), Some(s)) => dispatch::all(w, s),
        _ => Vec::new(),
    }
}

/// `/\A([0-9]+)-[0-9a-f]+\.json\z/`: the time in it.
fn event_ms(name: &[u8]) -> Option<f64> {
    let (n, rest) = util::digits(name);
    let hex = rest.strip_prefix(b"-")?.strip_suffix(b".json")?;
    let ok = !n.is_empty() && !hex.is_empty();
    let ok = ok && hex.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'));
    ok.then(|| crate::lock::perl_numify(n))
}

/// hook.pl _open_mod: the mod's records a PreCompact running now can belong to, oldest first: of this very
/// process, young, and with no row of the mod's yet that says the compaction ended, in its stream or in a
/// file of its own under events/.
fn open_mod(rc: &mut RunCtx) -> Vec<Val> {
    let Some(dir) = rc.sid_dir() else {
        return Vec::new();
    };
    let own = rc.claude().clone();
    let from = timefmt::now() - NATIVE_RECORD_S;
    let mut all = records(rc);
    all.retain(|r| is_mod(Some(&r.rec)) && r.epoch >= from && same_process(&r.rec, &own));
    let Some(first) = all.first() else {
        return Vec::new();
    };
    let from = (first.epoch - 1.0) * 1000.0;
    let dir = util::join(&[&dir, b"/events"]);
    let files = util::list_dir(&dir);
    let files = files
        .iter()
        .filter(|f| event_ms(f).is_some_and(|t| t >= from));
    let files = files.map(|f| Some(util::join(&[&dir, b"/", f])));
    let ends = [
        "compacted",
        "compact_rejected",
        "compact_command",
        "precompute_dispatched",
    ];
    let ended: Vec<Vec<u8>> = std::iter::once(rc.stream_path(b"mod"))
        .chain(files)
        .flat_map(|f| rollup::stream_rows(f.as_deref(), &ends))
        .map(|r| nonce_of(&r))
        .collect();
    let open = all.into_iter().map(|r| r.rec);
    open.filter(|r| !ended.contains(&nonce_of(r))).collect()
}

/// hook.pl _native_record: the mod's record of this compaction when it keeps Claude Code's own form: of the
/// open ones the payload's actor's or, when it names none, the main session's before a subagent's.
fn native_record(rc: &mut RunCtx, p: &Val) -> Option<Val> {
    let who = actor::who(p);
    let mut own = open_mod(rc);
    own.retain(|r| of_actor(r, who.as_ref()));
    let main = own.iter().rev().find(|r| who.is_none() && !has_agent(r));
    let r = main.or(own.last())?;
    is_native(Some(r)).then(|| r.clone())
}

/// hook.pl _surely_main: the payload names no subagent, and no subagent's compaction is still open.
fn surely_main(rc: &mut RunCtx, p: &Val) -> bool {
    actor::who(p).is_none() && rc.watch().is_some() && !open_mod(rc).iter().any(has_agent)
}

/// hook.pl _plus_text: the instruction native-plus adds; none beside instructions the compaction has, nor
/// for a file that cannot be read.
fn plus_text(rc: &RunCtx, p: &Val) -> PStr {
    let given = util::plain_at(p, "custom_instructions");
    if given.is_some_and(|c| util::has_nonspace(&c)) {
        return PStr::ascii("");
    }
    assemble::text(&rc.ctx, "summary-instruction").unwrap_or_else(|_| PStr::ascii(""))
}

/// hook.pl _mod_last: the newest record the mod of this very process wrote; `main`: the main session's.
fn mod_last(rc: &mut RunCtx, main: bool) -> Option<Val> {
    let own = rc.claude().clone();
    let start = lossy(own.lstart.as_ref()).unwrap_or_default();
    let ours = |r: &Val| {
        let pid = r.get("pid").filter(|p| **p != Val::Null);
        let pid = pid.map_or(-1.0, |p| util::number_of(Some(p)));
        is_mod(Some(r))
            && pid == own.pid as f64
            && same_start_text(&start, &lossy(r.get("pid_lstart")).unwrap_or_default())
            && !(main && has_agent(r))
    };
    let mut all = records(rc).into_iter().rev().map(|r| r.rec);
    all.find(ours)
}

/// What a classic record says of its compaction.
struct Classic<'a> {
    nonce: &'a str,
    trigger: &'a PStr,
    actor: &'a [u8],
    text: &'a PStr,
    tags: Vec<&'a [u8]>,
}

/// hook.pl _classic_record: the classic dispatch record and its row; the text's size in bytes. A record that
/// cannot be written does not cost the shaping: one `watch_error` row.
fn classic_record(rc: &mut RunCtx, a: Classic) -> Val {
    let text = a.text.key_form().into_owned();
    let bytes = text.len().to_string();
    let count = number(text.len());
    let (watch, sid) = (rc.watch().map(<[u8]>::to_vec), rc.sid().map(<[u8]>::to_vec));
    let (Some(watch), Some(sid)) = (watch, sid) else {
        return count;
    };
    let own = rc.claude().clone();
    let cc = rc.cc_version();
    let sha = crate::sha::hex256(&text);
    let rec = Dispatch {
        nonce: a.nonce.as_bytes(),
        sid: &sid,
        actor: a.actor,
        trigger: &a.trigger.b,
        channel: b"classic",
        resume_pref: b"sessionstart",
        tags: a.tags.clone(),
        instructions_sha8: Some(&sha.as_bytes()[..8]),
        instructions_bytes: Some(bytes.as_bytes()),
        cc_version: cc.as_ref().map(|c| c.0.b.as_slice()),
        cc_version_src: cc.as_ref().map(|c| c.1),
        pid: own.pid,
        pid_lstart: own.lstart.as_ref(),
        ..Dispatch::default()
    }
    .record();
    match dispatch::write(&watch, &sid, a.nonce.as_bytes(), &rec) {
        Err(e) => super::error_row(rc, "hook.PreCompact.dispatch", watchcall::error_class(&e.0)),
        Ok(_) => {
            let at = |k: &str| rec.get(k).cloned().unwrap_or(Val::Null);
            let row = vec![
                ("nonce", jsonc::s(a.nonce)),
                ("trigger", Val::Str(a.trigger.clone())),
                ("agent_id", at("agent_id")),
                ("compaction_seq", Val::Null),
                ("channel", jsonc::s("classic")),
                ("resume_pref", jsonc::s("sessionstart")),
                ("midturn", Val::Bool(false)),
                ("tags", at("tags")),
                ("instructions_bytes", count.clone()),
            ];
            rc.emit("dispatch", row);
        }
    }
    count
}

/// What the watcher is given: the marker found in the instructions, and the record's nonce.
fn done(text: PStr, marker: &detect::Instructions, rec_nonce: Option<Val>) -> Done {
    let mut given = vec![("instructions", marker.value())];
    given.extend(rec_nonce.map(|n| ("rec_nonce", n)));
    Done {
        out: Some(text),
        given: jsonc::map(given),
    }
}

fn fallback_row(rc: &mut RunCtx, a: (&str, &PStr), bytes: Val, chain: bool, orphan: bool) {
    let row = vec![
        ("nonce", jsonc::s(a.0)),
        ("trigger", Val::Str(a.1.clone())),
        ("bytes", bytes),
        ("chain", Val::Bool(chain)),
        ("orphan", Val::Bool(orphan)),
    ];
    rc.emit("precompact_fallback", row);
}

/// hook.pl _native_fallback: a native compaction with no record of the mod's: a classic record tagged
/// native, and nothing printed but native-plus's instruction for the main session.
fn native_fallback(
    c: &mut Call,
    marker: &detect::Instructions,
    trigger: &PStr,
) -> Result<Done, Died> {
    let (rc, p) = (&mut c.rc, &c.payload);
    let nonce = nonce::draw(rc.sid(), rc.watch())?;
    let plus = match mod_last(rc, true) {
        Some(last) => is_plus(Some(&last)),
        None => plus_form(&rc.settings),
    };
    let plus = plus && surely_main(rc, p);
    let text = if plus {
        plus_text(rc, p)
    } else {
        PStr::ascii("")
    };
    let id = |w: &PStr| {
        let ok = |c: &u8| c.is_ascii_alphanumeric() || b"._-".contains(c);
        (1..=64).contains(&w.b.len()) && w.b.iter().all(ok)
    };
    let who = actor::who(p).filter(id);
    let mut tags: Vec<&[u8]> = vec![b"native"];
    tags.extend(plus.then_some(&b"native-plus"[..]));
    let rec = Classic {
        nonce: &nonce,
        trigger,
        actor: who.as_ref().map_or(b"unknown", |w| &w.b),
        text: &text,
        tags,
    };
    let bytes = classic_record(rc, rec);
    fallback_row(rc, (&nonce, trigger), bytes, false, marker.found());
    Ok(done(text, marker, Some(jsonc::s(&nonce))))
}

pub fn precompact(c: &mut Call) -> Result<Done, Died> {
    let trigger = trigger(&c.payload);
    let given = util::plain_at(&c.payload, "custom_instructions");
    let marker = detect::instructions(&c.rc, given.as_ref())?;
    let shaped = |n: Val| vec![("nonce", n), ("trigger", Val::Str(trigger.clone()))];
    if let Some(n) = marker.nonce() {
        if marker.has_record() {
            c.rc.emit("precompact_shaped", shaped(jsonc::s(n)));
            return Ok(done(PStr::ascii(""), &marker, None));
        }
        c.rc.emit("precompact_marker_orphan", shaped(jsonc::s(n)));
    }
    if let Some(r) = native_record(&mut c.rc, &c.payload) {
        let plus = is_plus(Some(&r)) && surely_main(&mut c.rc, &c.payload);
        let text = if plus {
            plus_text(&c.rc, &c.payload)
        } else {
            PStr::ascii("")
        };
        let n = r.get("nonce").cloned().unwrap_or(Val::Null);
        let mut row = shaped(n.clone());
        if !text.b.is_empty() {
            row.push(("bytes", number(util::length(&text))));
        }
        c.rc.emit("precompact_shaped", row);
        return Ok(done(text, &marker, Some(n)));
    }
    if native_form(&c.rc.settings) || is_native(mod_last(&mut c.rc, false).as_ref()) {
        return native_fallback(c, &marker, &trigger);
    }
    let rc = &mut c.rc;
    let nonce = nonce::draw(rc.sid(), rc.watch())?;
    let sid = rc.sid().unwrap_or(b"").to_vec();
    // the request calls it the full text: no pointer
    let last = match rc.root_ok("handoff_root") {
        true => copies::session_copies(rc, &sid, "main", None).pop(),
        false => None,
    };
    let last = last.filter(|c| !c.pointer);
    let prev = last.map(|c| util::abbrev_text(&c.path));
    let queue = util::plain(rc.settings.value("queue_cmd")).is_some_and(|q| !q.b.is_empty());
    let (auto, chain) = (util::is(&trigger, "auto"), prev.is_some());
    let text = assemble::classic_fallback(&rc.ctx, &nonce, auto, prev, queue)?;
    let tags = [("auto", auto), ("chain", chain), ("queue", queue)];
    let rec = Classic {
        nonce: &nonce,
        trigger: &trigger,
        actor: b"unknown",
        text: &text,
        tags: tags
            .iter()
            .filter(|t| t.1)
            .map(|t| t.0.as_bytes())
            .collect(),
    };
    let bytes = classic_record(rc, rec);
    fallback_row(rc, (&nonce, &trigger), bytes, chain, marker.found());
    Ok(done(text, &marker, None))
}
