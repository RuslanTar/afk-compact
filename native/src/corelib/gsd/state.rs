//! gsd's answer: the position in a STATE.md, and `session`: the GSD, re-entry and driver lines of one
//! session.

use super::scan::{Scan, Status, scan};
use super::*;
use crate::corelib::rc::RunCtx;
use crate::timefmt;

/// The scan's cache under the session's folder: its offset and the facts so far.
pub const CACHE: &str = "gsd-scan.json";
/// Characters of the GSD line.
const LINE_MAX: usize = 400;
const OTHER_CHECKOUT: &str =
    "its GSD root is another checkout whose path cannot be passed as --cwd";

/// gsd::_cut: one line of at most `n` characters.
fn cut(s: &PStr, n: usize) -> PStr {
    let s = squeeze(s);
    if util::length(&s) > n {
        cat!(util::head(&s, n - 1), "…")
    } else {
        s
    }
}

/// gsd::state's answer: the position a STATE.md records.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Position {
    pub status: Option<PStr>,
    pub phase: Option<PStr>,
    pub stopped_at: Option<PStr>,
    pub last_activity: Option<PStr>,
}

/// gsd::state: the frontmatter's keys, else the matching prose lines; None when it cannot be read.
pub fn state(path: &[u8]) -> Option<Position> {
    let raw = util::text(&fs::read_file(path, Some(256 * 1024))?);
    let raw = replace(rx!(r"\r\n?"), &raw, false, |_| PStr::ascii("\n")).0;
    let front = rx!(r"\A---\n(.*?)\n---\n", "s");
    let mut keys: Vec<(PStr, PStr)> = Vec::new();
    if let Some(m) = caps(front, &raw) {
        let block = m.text(1);
        for l in util::split(&block.b, b'\n') {
            let l = PStr {
                b: l.to_vec(),
                utf8: raw.utf8,
            };
            let Some(m) = caps(rx!(r"\A([a-z_]+):[ \t]*(.*?)[ \t]*\z"), &l) else {
                continue;
            };
            let (k, v) = (m.text(1), unquoted(m.text(2)));
            if !v.b.is_empty() && !keys.iter().any(|(n, _)| util::eq(n, &k)) {
                keys.push((k, v));
            }
        }
    }
    let body = cut_first(front, &raw);
    let find = |k: &str, re: &Rx| {
        let own = keys.iter().find(|(n, _)| util::is(n, k));
        own.map(|(_, v)| v.clone())
            .or_else(|| caps(re, &body)?.get(1))
    };
    macro_rules! prose {
        ($name:literal) => {
            rx!(
                concat!(
                    r"^[ \t>*-]*\**(?i:",
                    $name,
                    r")\**[ \t]*:\**[ \t]*(\S.*?)[ \t]*$"
                ),
                "m"
            )
        };
    }
    Some(Position {
        status: find("status", prose!("status")),
        phase: find("current_phase", prose!("(?:current )?phase")),
        stopped_at: find("stopped_at", prose!("stopped at")),
        last_activity: find("last_activity", prose!("last activity")),
    })
}

/// gsd::_state_text: the position in a STATE.md; `stop`: the stopped-at text's length.
pub fn state_text(path: &PStr, stop: usize) -> PStr {
    if !fs::path(&path.b).is_file() {
        return PStr::ascii("not found");
    }
    let Some(s) = state(&path.b) else {
        return PStr::ascii("unreadable");
    };
    let parts = [
        ("status ", s.status, 30),
        ("phase ", s.phase, 40),
        ("stopped at ", s.stopped_at, stop),
        ("last activity ", s.last_activity, 30),
    ];
    let parts = parts.into_iter();
    let l: Vec<PStr> = parts
        .filter_map(|(k, v, n)| Some(cat!(k, cut(&v?, n))))
        .collect();
    if l.is_empty() {
        return PStr::ascii("no position recorded");
    }
    join(" · ", &l)
}

/// gsd::_ws_any: the first workstream folder of `name` under one of the roots.
fn ws_any(name: &PStr, roots: &[Option<PStr>]) -> Option<(PStr, PStr)> {
    roots.iter().flatten().find_map(|r| ws_dir(r, name))
}

/// `first`, then the other roots.
fn before(first: Option<PStr>, roots: &[Option<PStr>]) -> Vec<Option<PStr>> {
    let mut all = vec![first];
    all.extend_from_slice(roots);
    all
}

/// gsd::_fix_ws: each `--ws <name>` written as the folder it resolves to.
fn fix_ws(a: &Val, roots: &[Option<PStr>]) -> Val {
    let Some(a) = a.plain().filter(|a| !a.b.is_empty()) else {
        return a.clone();
    };
    let re = rx!(format!(r"(\A|\s)--ws(\s+|=)({WS})(?![A-Za-z0-9._-])"));
    let one = |m: &Caps| {
        let n = m.text(3);
        let v = ws_any(&n, roots).map_or(n, |(_, v)| v);
        cat!(m.text(1), "--ws", m.text(2), v)
    };
    Val::Str(replace(re, &a, false, one).0)
}

/// An invocation with its workstreams as their folders.
fn resolved(e: &Val, roots: &[Option<PStr>]) -> Val {
    let all = before(e.at("root").plain(), roots);
    let mut e = e.clone();
    for k in ["args", "keep"] {
        if e.at(k).defined() {
            let v = fix_ws(e.at(k), &all);
            e.set(k, v);
        }
    }
    if let Some((_, v)) = e.at("ws").plain().and_then(|w| ws_any(&w, &all)) {
        e.set("ws", Val::Str(v));
    }
    e
}

/// gsd::_cmd: a command as invoked (`shown`), or as re-entered.
fn command(e: &Val, shown: bool) -> PStr {
    let c = cat!("/", e.at("name"));
    let has = |k: &str| e.at(k).defined() && !e.at(k).is("");
    let hidden = e.at("hidden").on();
    if has("args") {
        cat!(c, " ", e.at("args"))
    } else if hidden && shown {
        cat!(c, " (arguments not shown)")
    } else if hidden && has("keep") {
        cat!(c, " ", e.at("keep"))
    } else if e.at("ws").defined() {
        cat!(c, " --ws ", e.at("ws"))
    } else {
        c
    }
}

/// gsd::_when.
fn invoked_at(e: &Val) -> PStr {
    match e.at("ts").num() {
        Some(t) => cat!(e.at("via"), ", ", timefmt::stamp(t)),
        None => e.at("via").text(),
    }
}

/// gsd::_shared: the workstream the shared .planning/active-workstream pointer names.
fn shared(root: Option<&PStr>) -> Option<PStr> {
    let root = root?;
    let file = cat!(root, "/.planning/active-workstream");
    let raw = PStr::bytes(&fs::read_file(&file.b, Some(256))?);
    let n = caps(rx!(format!(r"\A\s*({WS})\s*\z")), &raw)?.text(1);
    let there = is_dir(&cat!(root, "/.planning/workstreams/", n));
    (!util::is(&n, "none") && there).then_some(n)
}

/// The cautions beside a re-enter command: GSD sends a flat one to the shared pointer's workstream,
/// and one for another checkout may have to be run there.
fn cautions(pointer: Option<PStr>, no_cwd: bool) -> Vec<PStr> {
    let pointer = pointer.map(|n| {
        cat!(
            "caution: .planning/active-workstream names ",
            n,
            ", and GSD uses it"
        )
    });
    let away = no_cwd.then(|| cat!("caution: ", OTHER_CHECKOUT, ": run it there"));
    pointer.into_iter().chain(away).collect()
}

/// ` --cwd <root>` for a root that is not this checkout's; None when its path cannot be passed so.
fn cwd_flag(root: Option<&PStr>, here: Option<&PStr>) -> Option<PStr> {
    match root {
        Some(r) if !here.is_some_and(|h| util::eq(h, r)) => {
            plain_path(r).then(|| cat!(" --cwd ", r))
        }
        _ => Some(PStr::ascii("")),
    }
}

/// What `session` is asked.
#[derive(Clone, Debug, Default)]
pub struct Ask<'a> {
    pub sid: Option<&'a [u8]>,
    pub transcript: Option<&'a [u8]>,
    pub cwd: Option<&'a [u8]>,
    pub worktree: Option<&'a [u8]>,
    /// Where the scan keeps its cache; None: none.
    pub cache_dir: Option<&'a [u8]>,
    pub budget_ms: Option<i64>,
}

/// gsd::session's answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    /// `gsd`, `driver`, `none`, `timeout` or `unread`.
    pub status: &'static str,
    /// The GSD line, the re-entry line and the driver line, those there are.
    pub lines: Vec<PStr>,
    pub line: Option<PStr>,
    pub reentry: Option<PStr>,
    pub driver: Option<PStr>,
    /// The driver's: `active`, `paused` or `hint`.
    pub mode: Option<&'static str>,
    /// The STATE.md, when there is one.
    pub state: Option<PStr>,
    pub workstream: Option<PStr>,
    pub root: Option<PStr>,
    /// The re-enter command.
    pub reenter: Option<PStr>,
}

impl Session {
    fn only(status: &'static str) -> Session {
        Session {
            status,
            ..Session::default()
        }
    }

    pub fn unread() -> Session {
        Session::only("unread")
    }

    /// An engine came to its limit. It says so in a line, as a scan without time does: without one each caller
    /// takes the session for one that worked with no GSD.
    pub fn gave_up() -> Session {
        Session {
            lines: vec![PStr::ascii("GSD: not measured (a pattern gave up)")],
            ..Session::unread()
        }
    }

    pub fn timeout() -> Session {
        Session {
            lines: vec![PStr::ascii("GSD: not measured (timeout)")],
            ..Session::only("timeout")
        }
    }
}

/// gsd::session: what this session worked with, from its own transcript.
pub fn session(rc: &RunCtx, a: &Ask) -> Session {
    let Some(path) = transcript_path(a.sid, a.transcript, &[a.cwd, a.worktree]) else {
        return Session::unread();
    };
    let cache = a
        .cache_dir
        .map(|d| util::join(&[d, b"/", CACHE.as_bytes()]));
    let names = driver_names(rc.settings.value("driver_skills"));
    let budget = a.budget_ms.unwrap_or(SCAN_MS);
    let scanned = scan(&path, cache.as_deref(), budget, names, &rc.ctx.brand);
    session_of(scanned, a.worktree.or(a.cwd))
}

/// What a scan says of the session in this folder.
pub(crate) fn session_of((st, status): (Scan, Status), here: Option<&[u8]>) -> Session {
    match status {
        Status::Unread => Session::unread(),
        Status::GaveUp => Session::gave_up(),
        Status::Timeout => Session::timeout(),
        Status::Ok => {
            let s = answer_of(st, here.map(PStr::bytes));
            if gave_up() { Session::gave_up() } else { s }
        }
    }
}

/// Where the session works: its folder, that folder's GSD root, and every root to look in.
struct Place {
    here: Option<PStr>,
    here_root: Option<PStr>,
    roots: Vec<Option<PStr>>,
}

/// The GSD work's half of the answer.
struct Work {
    ws: Option<PStr>,
    /// The flag of a re-enter command, and what is told after it.
    cwd_flag: PStr,
    caution: PStr,
}

/// What a scan's state says of a session that works in `here`.
pub(super) fn answer_of(mut scan: Scan, here: Option<PStr>) -> Session {
    let st = scan.st.clone();
    let mut roots: Vec<Option<PStr>> = st.at("roots").items().iter().map(Hash::plain).collect();
    roots.reverse();
    roots.push(here.clone());
    let place = Place {
        here_root: gsd_root(here.as_ref()),
        here,
        roots,
    };
    let driver = Some(st.at("drv")).filter(|d| d.is_hash() && !d.at("mode").is("ended"));
    let d = driver.map(|d| d.at("e"));
    // a driver invoked with an existing workstream drives GSD work
    let drives = |d: &&Val| {
        let all = before(d.at("root").plain(), &place.roots);
        let ws = d.at("ws").plain();
        ws.is_some_and(|w| ws_any(&w, &all).is_some())
    };
    let g = Some(st.at("gsd")).filter(|g| g.on()).or(d.filter(drives));
    if g.is_none() && d.is_none() {
        return Session::only("none");
    }
    let mut out = Session::only(if g.is_some() { "gsd" } else { "driver" });
    let work = g.map(|g| gsd_line(&mut out, &st, g, d, &place));
    let again = driver.map(|d| driver_line(&mut out, &mut scan, d, work.as_ref(), &place));
    let ws = match work.as_ref().and_then(|w| w.ws.as_ref()) {
        Some(ws) => cat!(" --ws ", ws),
        None => PStr::ascii(""),
    };
    let mut resume = cat!("/gsd-resume-work", ws);
    let active = out.mode == Some("active");
    if let Some(w) = work {
        resume = cat!(resume, w.cwd_flag);
        // the passive re-entry: beside no driver, one that is not active, or one that is no GSD
        // command
        let gsd = d.is_some_and(|d| d.at("name").text().b.starts_with(b"gsd-"));
        if !active || !gsd {
            let lead = "GSD re-entry (new session only): ";
            out.reentry = Some(cat!(lead, resume, w.caution));
        }
    }
    out.reenter = Some(again.filter(|_| active).unwrap_or(resume));
    let lines = [&out.line, &out.reentry, &out.driver];
    out.lines = lines.into_iter().flatten().cloned().collect();
    out
}

fn gsd_line(out: &mut Session, st: &Val, g: &Val, d: Option<&Val>, place: &Place) -> Work {
    // the newest workstream named by GSD work, or by the driver's own --ws; a status look's only
    // while no other GSD work followed it
    let wseq = st.at("wseq").num().unwrap_or(-1.0);
    let seq = |w: &Val| w.at("seq").num().unwrap_or(0.0);
    let one = |w: &Val| (seq(w), w.at("name").text(), w.at("root").plain());
    let all = st.at("ws").items().iter();
    let mut named: Vec<(f64, PStr, Option<PStr>)> = all
        .filter(|w| !w.at("look").on() || seq(w) > wseq)
        .map(one)
        .collect();
    if let Some(d) = d.filter(|d| d.at("ws").defined()) {
        named.push((seq(d), d.at("ws").text(), d.at("root").plain()));
    }
    named.sort_by(|a, b| b.0.total_cmp(&a.0));
    let found = named
        .into_iter()
        .find_map(|(_, name, root)| ws_any(&name, &before(root, &place.roots)));
    let (root, ws) = match found {
        Some((r, w)) => (Some(r), Some(w)),
        None => {
            let own = g.at("root").plain();
            let own = gsd_root(own.as_ref().or(place.here.as_ref()));
            (own.or_else(|| place.here_root.clone()), None)
        }
    };
    let file = root.as_ref().map(|r| match &ws {
        Some(ws) => cat!(r, "/.planning/workstreams/", ws, "/STATE.md"),
        None => cat!(r, "/.planning/STATE.md"),
    });
    let make = |stop: usize| {
        let which = match &ws {
            Some(ws) => cat!("workstream ", ws),
            None => PStr::ascii("no workstream named"),
        };
        let at = match &file {
            Some(f) => cat!(util::abbrev(&f.b), ": ", state_text(f, stop)),
            None => PStr::ascii("no .planning folder found"),
        };
        cat!("GSD (this session): ", which, " · ", at)
    };
    let mut line = make(60);
    // a long path shortens the stopped-at text first, so the last-activity stamp stays whole
    let over = util::length(&line).saturating_sub(LINE_MAX);
    if over > 0 {
        line = make(60usize.saturating_sub(over).max(10));
    }
    out.line = Some(cut(&line, LINE_MAX));
    out.workstream = ws.clone();
    out.root = root.clone();
    out.state = file.filter(|f| fs::path(&f.b).is_file());
    // GSD work in another checkout than this session's: its commands need --cwd
    let flag = cwd_flag(root.as_ref(), place.here_root.as_ref());
    // read for flat work alone, as in Perl: the file may be one that blocks its reader
    let pointer = root.as_ref().filter(|_| ws.is_none());
    let pointer = shared(pointer);
    let caution = cautions(pointer, flag.is_none());
    let caution = caution.iter().map(|c| cat!(" (", c, ")"));
    Work {
        ws,
        cwd_flag: flag.unwrap_or_else(|| PStr::ascii("")),
        caution: caution.fold(PStr::ascii(""), |all, c| cat!(all, c)),
    }
}

/// The driver's mode, and why it is a hint.
fn mode_of(
    scan: &mut Scan,
    driver: &Val,
    e: &Val,
    elsewhere: bool,
) -> (&'static str, Option<PStr>) {
    let pause = driver.at("pause");
    let at = pause.at("ts").num().map(timefmt::stamp);
    let at = at.map_or(String::new(), |a| format!(" {a}"));
    let after = driver.at("after").on();
    let hint = |why: &str| ("hint", Some(PStr::ascii(why)));
    let why = driver.at("why").plain();
    if driver.at("mode").is("paused") {
        if !pause.at("done").on() {
            // a pause asked for whose files are not written yet
            let then = if after { "then loop work, " } else { "" };
            return hint(&format!("pause asked{at}, {then}its files not written yet"));
        }
        if after {
            return hint(&format!("paused{at}, then other work"));
        }
        return ("paused", why);
    }
    // arguments that cannot be shown and that hold more than its re-enter command keeps
    let more = !e.at("more").defined() || e.at("more").on();
    if e.at("hidden").on() && more {
        return hint(
            "its arguments are not shown, and its re-enter command keeps only part of them",
        );
    }
    // active only while the loop is clearly live at the cut
    if !driver.at("lv").on() {
        return ("hint", why);
    }
    if !driver.at("mt").on() && !scan.running(None).0 {
        return hint("its own background work ended, and no turn of its own followed");
    }
    // a GSD loop whose GSD root is another checkout that --cwd cannot name would run here
    if elsewhere {
        return hint(OTHER_CHECKOUT);
    }
    ("active", why)
}

/// The driver's line and mode; its re-enter command.
fn driver_line(
    out: &mut Session,
    scan: &mut Scan,
    driver: &Val,
    work: Option<&Work>,
    place: &Place,
) -> PStr {
    let e = resolved(driver.at("e"), &place.roots);
    let mut re = command(&e, false);
    let name = e.at("name").text();
    let is_gsd = name.b.starts_with(b"gsd-");
    let takes_flags = is_gsd || !among(DRIVERS, &name);
    let has_root = |re: &PStr| hit(rx!(r"(?:\A|\s)--(?:cwd|repo|project-dir)(?:\s|=)"), re);
    let has_ws = |re: &PStr| hit(rx!(r"(?:\A|\s)--ws(?:\s|=)"), re);
    // its GSD root: the one its invocation named or its own loop work used, else this checkout's
    let own = driver.at("root").plain();
    let root = own.as_ref().or(place.here_root.as_ref());
    let flag = cwd_flag(root, place.here_root.as_ref());
    let caution = cautions(shared(root), flag.is_none());
    if let Some(work) = work.filter(|_| takes_flags) {
        // a driver with no workstream of its own gets none
        let all = before(e.at("root").plain(), &place.roots);
        let own = driver.at("ws").plain();
        let own = own.and_then(|w| ws_any(&w, &all).map(|(_, v)| v).or(work.ws.clone()));
        if let Some(w) = own.filter(|_| !has_ws(&re)) {
            re = cat!(re, " --ws ", w);
        }
        if let Some(f) = flag.as_ref().filter(|_| is_gsd && !has_root(&re)) {
            re = cat!(re, f);
        }
    }
    let elsewhere = flag.is_none() && is_gsd && !has_root(&re);
    let (mode, why) = mode_of(scan, driver, &e, elsewhere);
    let mut why = why.unwrap_or_else(|| PStr::ascii("unclear"));
    if mode == "hint" && driver.at("step").is_hash() {
        let step = resolved(driver.at("step"), &place.roots);
        why = cat!(why, "; later step: ", command(&step, true));
    }
    // a flat GSD re-enter command goes where GSD's shared pointer points
    let caution = if caution.is_empty() || has_ws(&re) || !takes_flags {
        PStr::ascii("")
    } else {
        cat!("; ", join(") (", &caution))
    };
    let was = cat!(command(&e, true), " (", invoked_at(&e));
    let line = match mode {
        "paused" => {
            let at = driver.at("pause").at("ts").num().map(timefmt::stamp);
            let at = at.map_or(String::new(), |a| format!(" {a}"));
            let end = ") · re-enter (new session only): ";
            cat!("Paused driver: ", was, "; paused", at, caution, end, re)
        }
        "hint" => {
            let end = ") · re-enter only if Step 1 belongs to it: ";
            cat!("Was driving: ", was, "; ", why, caution, end, re)
        }
        _ => cat!("Active driver: ", was, caution, ") · re-enter: ", re),
    };
    out.driver = Some(line);
    out.mode = Some(mode);
    re
}
