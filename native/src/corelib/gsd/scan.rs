//! gsd's scan: one session's transcript read row by row into the driver's state (gsd.pm `scan`, `_row`
//! and what they call). What each state key means is told at gsd.pm's `_start` and `_bg_user`.

use super::background::{KEEP, trim};
use super::*;
use crate::corelib::cachestate;
use crate::corelib::transcript_person::{NO_ORIGIN, person_input};
use crate::timefmt;
use std::io::{BufRead, Read, Seek, SeekFrom};

/// One scan's time budget.
pub const SCAN_MS: i64 = 1500;
/// A longer row is never decoded.
const ROW_MAX: usize = 4 * 1024 * 1024;
/// The newest workstream names, GSD roots and gsd-running skills kept.
const WS_KEEP: usize = 8;
const ROOTS_KEEP: usize = 8;
const LOOPS_KEEP: usize = 32;
pub(in crate::corelib) const CACHE_V: i64 = 18;
const CACHE_MAX: usize = 256 * 1024;

/// The state of one scan (Perl's `$st`), and what the patterns of this plugin's own notes need.
pub struct Scan {
    pub(super) st: Val,
    names: Names,
    /// `lc(brand):`, how this plugin's own skills start.
    own: PStr,
    note: Rx,
    nudge: Rx,
    note_lead: Rx,
}

/// util::parse_iso of a value's text.
pub(super) fn epoch(t: &PStr) -> Option<f64> {
    cachestate::epoch(t)
}

fn when(row: &Val) -> Option<f64> {
    epoch(&row.at("timestamp").text())
}

/// ` <stamp>` of a time that is set.
fn stamped(ts: Option<f64>) -> String {
    match ts {
        Some(t) if t != 0.0 => format!(" {}", timefmt::stamp(t)),
        _ => String::new(),
    }
}

fn is_text(i: &&Val) -> bool {
    i.is_hash() && i.at("type").is("text")
}

/// gsd::_text: a string, or an array's text parts joined.
pub(super) fn content_text(c: &Val) -> PStr {
    match c {
        Val::Arr(l) => {
            let l: Vec<PStr> = l
                .iter()
                .filter(is_text)
                .map(|i| i.at("text").text())
                .collect();
            join("\n", &l)
        }
        c => c.plain().unwrap_or_else(|| PStr::ascii("")),
    }
}

/// gsd::_att: whether a content holds an image or a document.
fn attached(c: &Val) -> bool {
    let kinds = |i: &Val| i.at("type").is("image") || i.at("type").is("document");
    c.items().iter().any(|i| i.is_hash() && kinds(i))
}

fn has_result(c: &Val) -> bool {
    let l = c.items().iter();
    l.clone()
        .any(|i| i.is_hash() && i.at("type").is("tool_result"))
}

/// gsd::_agents_stopped: Claude Code's notice that the person stopped background agents.
pub(super) fn agents_stopped(t: &PStr) -> bool {
    let re = rx!(
        r#"\A\s*(?:[0-9]+ background agents were|Background agent "[^\n]*?" was) stopped by the user\b"#
    );
    hit(re, t)
}

fn one() -> Val {
    int(1)
}

fn flag(b: bool) -> Val {
    int(i64::from(b))
}

fn ascii(s: &str) -> Val {
    Val::Str(PStr::ascii(s))
}

const TURN_KEYS: [&str; 5] = ["own", "oskill", "nudged", "nmid", "ask"];

impl Scan {
    pub(super) fn new(st: Val, names: Names, brand: &PStr) -> Scan {
        let b = Scan::quoted_brand(brand);
        let re = |src: PStr| Rx::new(&src, Flags::default()).expect("a quoted name");
        let note = cat!(
            r"\A\s*(?:The ",
            b,
            r" plugin sent a message:\s*)?Note from the user's ",
            b,
            r" plugin: ([^\n]{0,60})"
        );
        let nudge = cat!(r"\A\s*Note from the user's ", b, " plugin: context is at ");
        let lead = cat!(
            r"\A\s*(?:Note from the user's|The) ",
            b,
            " plugin(?: sent a message)?: "
        );
        Scan {
            st,
            names,
            own: cat!(util::lc(brand), ":"),
            note: re(note),
            nudge: re(nudge),
            note_lead: re(lead),
        }
    }

    pub(super) fn drv(&self) -> &Val {
        self.st.at("drv")
    }

    /// Only while there is a driver.
    fn d(&mut self) -> &mut Val {
        self.st.hash("drv")
    }

    /// `$D && $D->{mode} ne 'ended'`.
    pub(super) fn open(&self) -> bool {
        self.drv().on() && !self.drv().at("mode").is("ended")
    }

    /// `++$st->{k}`.
    pub(super) fn bump(&mut self, k: &str) -> Val {
        let n = number(Some(self.st.at(k).num().unwrap_or(0.0) + 1.0));
        self.st.set(k, n.clone());
        n
    }

    /// What this plugin does: a turn of its own, or one of its skills inside the loop's turn.
    fn plug(&self) -> bool {
        self.drv().at("own").on() || self.drv().at("oskill").on()
    }

    /// The loop's own work in its own context.
    fn mine(&self) -> bool {
        let d = self.drv();
        d.on() && d.at("mode").is("active") && d.at("lv").on() && !self.plug()
    }

    fn driver_is(&self, set: &[&str]) -> bool {
        among(set, &self.drv().at("e").at("name").text())
    }

    // -------------------------------------------------------------- names and roots

    /// gsd::_push_ws.
    fn push_ws(&mut self, name: Option<PStr>, root: &Val, ts: Option<f64>, seq: Val, look: bool) {
        let Some(name) = name.filter(|n| is_ws(n) && !util::is(n, "none")) else {
            return;
        };
        let same = |w: &Val| {
            util::eq(&w.at("name").text(), &name) && util::eq(&w.at("root").text(), &root.text())
        };
        let all = self.st.at("ws").items();
        // named by work before
        let look = look && !all.iter().any(|w| same(w) && !w.at("look").on());
        let mut l: Vec<Val> = all.iter().filter(|w| !same(w)).cloned().collect();
        let mut e = map(vec![
            ("name", Val::Str(name.clone())),
            ("root", root.clone()),
            ("ts", number(ts)),
            ("seq", seq),
        ]);
        if look {
            e.set("look", one());
        }
        l.push(e);
        l.drain(..l.len().saturating_sub(WS_KEEP));
        self.st.set("ws", Val::Arr(l));
    }

    fn push_root(&mut self, dir: &Val) {
        let Some(r) = gsd_root(dir.plain().as_ref()) else {
            return;
        };
        let all = self.st.at("roots").items().iter();
        let mut l: Vec<Val> = all.filter(|x| !util::eq(&x.text(), &r)).cloned().collect();
        l.push(Val::Str(r));
        l.drain(..l.len().saturating_sub(ROOTS_KEEP));
        self.st.set("roots", Val::Arr(l));
    }

    /// The newest workstream the session's own work named.
    fn own_ws(&self) -> Option<PStr> {
        let l = self.st.at("ws").items().iter().rev();
        wsn(l.clone().find(|w| !w.at("look").on())?.at("name").plain())
    }

    // -------------------------------------------------------------- the driver

    /// gsd::_start: a loop invoked: a step of the open driver's, or the driver from here on.
    fn start(&mut self, e: &Val) {
        let open = self.open();
        let d = self.drv().clone();
        let name = e.at("name").text();
        let same = d.on() && util::eq(&d.at("e").at("name").text(), &name);
        let ws = wsn(e.at("ws").plain());
        let nested = !e.at("via").is("typed") || e.at("stacked").on();
        if open && !same && nested && !self.driver_is(LEAF) {
            let active = d.at("mode").is("active");
            if active && d.at("lv").on() {
                self.d().set("mt", one());
                return;
            }
            let p = d.at("pause");
            let pend = d.at("mode").is("paused") && !(p.at("done").on() && p.at("prompted").on());
            let own = match (&ws, d.at("ws").defined()) {
                (Some(ws), true) => util::eq(ws, &d.at("ws").text()),
                _ => true,
            };
            if (active || pend) && name.b.starts_with(b"gsd-") && own {
                let keys = ["via", "name", "args", "hidden", "keep", "ws", "root"];
                let step = keys.iter().filter(|k| e.at(k).defined());
                let step = map(step.map(|k| (*k, e.at(k).clone())).collect());
                self.d().set("step", step);
                if pend && !self.plug() {
                    self.d().set("after", one());
                }
                return;
            }
        }
        let ws = ws.or_else(|| d.at("ws").plain().filter(|_| same));
        let ws = ws.or_else(|| self.own_ws());
        let root = gsd_root(e.at("root").plain().as_ref());
        let root = root.or_else(|| d.at("root").plain().filter(|_| same));
        let seq = e.at("seq");
        let id = if seq.defined() { seq.clone() } else { int(0) };
        let mut n = map(vec![
            ("e", e.clone()),
            ("mode", ascii("active")),
            ("ws", string(ws)),
            ("id", id.clone()),
            ("lv", one()),
            ("mt", one()),
        ]);
        if root.is_some() {
            n.set("root", string(root));
        }
        // the turn this plugin's checkpoint nudge asked to close stays that turn
        for k in ["nudged", "nmid"] {
            if open && d.at(k).defined() {
                n.set(k, d.at(k).clone());
            }
        }
        self.st.set("drv", n);
        self.st.set("wseq", seq.clone());
        // the same loop invoked again still owns the background work it launched before
        let Some(was) = d.at("id").num().filter(|_| same && open) else {
            return;
        };
        for t in ["bg", "bgend"] {
            for (k, mut x) in self.st.at(t).entries().to_vec() {
                if x.is_hash() && x.at("d").num() == Some(was) {
                    x.set("d", id.clone());
                    self.st.hash(t).set_key(&k, x);
                }
            }
        }
    }

    /// gsd::_kill: the driver's own context ends: at most a hint from here on.
    fn kill(&mut self, why: &str, ts: Option<f64>, tail: &str) {
        if !self.open() {
            return;
        }
        self.d().del("mt");
        if self.drv().at("lv").on() {
            self.d().set("lv", int(0));
            let why = format!("{why}{}{tail}", stamped(ts));
            self.d().set("why", ascii(&why));
        }
    }

    /// gsd::_droot: the driver's GSD root from its own loop work.
    fn droot(&mut self, dir: &Val) {
        if let Some(r) = gsd_root(dir.plain().as_ref()) {
            self.d().set("root", Val::Str(r));
        }
    }

    /// gsd::_pause.
    fn pause(&mut self, seq: Val, ts: Val, by_itself: bool) {
        let mut p = map(vec![("seq", seq), ("ts", ts)]);
        if by_itself {
            p.set("done", one());
            p.set("self", one());
        }
        let d = self.d();
        d.set("mode", ascii("paused"));
        d.set("lv", int(0));
        d.del("after");
        d.del("mt");
        d.set("pause", p);
    }

    fn end(&mut self) {
        self.d().set("mode", ascii("ended"));
    }

    /// gsd::_opened: a row that opens a turn of the loop's (`why` None), or one that is not.
    fn opened(&mut self, ts: Option<f64>, why: Option<&str>) {
        if !self.open() {
            return;
        }
        for k in TURN_KEYS {
            self.d().del(k);
        }
        match why {
            Some(why) => self.kill(why, ts, ""),
            None if self.drv().at("lv").on() => self.d().set("mt", one()),
            None => {}
        }
    }

    /// gsd::_prompt: a prompt ends the driver's context; `mid`: one delivered inside the running turn.
    fn prompt(&mut self, ts: Option<f64>, why: &str, mid: bool) {
        self.st.del("look");
        if !self.open() {
            return;
        }
        if !mid {
            for k in TURN_KEYS {
                self.d().del(k);
            }
        }
        let why = format!("{why}{}", stamped(ts));
        let paused = self.drv().at("mode").is("paused");
        if paused && !self.drv().at("pause").at("done").on() {
            // a pause asked for whose files are not written yet holds only until the next prompt
            let d = self.d();
            d.set("mode", ascii("active"));
            d.set("lv", int(0));
            for k in ["pause", "after", "mt"] {
                d.del(k);
            }
            if !d.at("why").defined() {
                d.set("why", ascii(&why));
            }
            return;
        }
        if paused {
            self.d().hash("pause").set("prompted", one());
        }
        self.kill(&why, None, "");
    }

    /// gsd::_prose_pause: a prompt that names /gsd-pause-work in prose.
    fn prose_pause(&mut self, t: &PStr, ts: Option<f64>) {
        if !self.drv().at("mode").is("active") {
            return;
        }
        let re = rx!(r#"(?:\A|[\s(\[{"'`*_>])/gsd[-:]pause-work(?![A-Za-z0-9_-])([^\n]*)"#);
        let Some(rest) = caps(re, t).map(|c| Val::Str(c.text(1))) else {
            return;
        };
        let cw = wsn(ws_from_args(&PStr::ascii("gsd-pause-work"), &rest));
        let dw = self.drv().at("ws");
        if cw.is_some_and(|cw| dw.defined() && !util::eq(&cw, &dw.text())) {
            return;
        }
        let seq = self.seq();
        self.pause(seq, number(ts), false);
    }

    /// `$st->{seq} // 0`.
    fn seq(&self) -> Val {
        let s = self.st.at("seq");
        if s.defined() { s.clone() } else { int(0) }
    }

    /// gsd::_drv_cmd: a GSD command, not the driver itself.
    fn drv_cmd(&mut self, e: &Val) {
        let n = e.at("name").text();
        let ts = e.at("ts").num();
        if !self.open() || util::eq(&self.drv().at("e").at("name").text(), &n) {
            return;
        }
        let cw = wsn(e.at("ws").plain());
        let mut dw = self.drv().at("ws").plain();
        let other = |dw: &Option<PStr>| match (&cw, dw) {
            (Some(c), Some(d)) => !util::eq(c, d),
            _ => false,
        };
        if util::is(&n, "gsd-pause-work") {
            if !other(&dw) {
                self.pause(e.at("seq").clone(), e.at("ts").clone(), false);
            }
            return;
        }
        let status = among(STATUS, &n);
        let mine = self.mine();
        // a driver with no workstream takes the first one its own loop work names
        if cw.is_some() && dw.is_none() && !status {
            if mine && !self.drv().at("flat").on() {
                self.d().set("ws", string(cw.clone()));
                dw = cw.clone();
            } else {
                self.d().set("flat", one());
                let why = "a GSD command for a workstream it never named followed";
                return self.kill(why, ts, "");
            }
        }
        if other(&dw) {
            if status {
                return self.kill("a GSD command for another workstream followed", ts, "");
            }
            return self.end();
        }
        if self.drv().at("mode").is("paused") {
            if !status && !self.plug() {
                self.d().set("after", one());
            }
            return;
        }
        if status {
            return;
        }
        if mine {
            self.droot(e.at("root"));
        }
        if e.at("via").is("typed") && !e.at("stacked").on() {
            // a typed command is a prompt already
            if self.driver_is(STEP) {
                self.end();
            }
        } else if self.driver_is(STEP) {
            self.kill("another GSD command followed", ts, "");
        }
    }

    /// gsd::_drv_tool: a gsd-tools state run.
    fn drv_tool(&mut self, b: &BashCall, ts: Option<f64>, dir: &Val) {
        if !self.open() {
            return;
        }
        let (mine, read) = (self.mine(), b.reads());
        let cw = wsn(b.ws.clone());
        let mut dw = self.drv().at("ws").plain();
        if cw.is_some() && dw.is_none() {
            if mine && !self.drv().at("flat").on() && !(self.st.at("look").on() && read) {
                self.d().set("ws", string(cw.clone()));
                dw = cw.clone();
            } else if !read {
                self.d().set("flat", one());
            }
        }
        if let Some(cw) = &cw
            && match &dw {
                Some(dw) => !util::eq(cw, dw),
                None => self.drv().at("flat").on() && !read,
            }
        {
            return self.kill("gsd-tools ran for another workstream", ts, "");
        }
        if self.drv().at("mode").is("paused") {
            // the pause's own commit and reads are no work after it, nor anything of this plugin's own
            let commit = hit(rx!(r"\Acommit(?:\.|-|\z)"), &b.verb);
            let done = self.drv().at("pause").at("done").on();
            if !read && !self.plug() && !commit && (done || b.new_work()) {
                self.d().set("after", one());
            }
            return;
        }
        if mine && !read {
            self.droot(dir);
        }
        let verb = util::is(&b.verb, "phase") || util::is(&b.verb, "phase.complete");
        if !verb || !b.sub_is("complete") {
            return;
        }
        if self.driver_is(STEP) {
            self.kill("its phase was marked complete", ts, "");
        }
        // a bounded run's own end
        if let Some(n) =
            b.n.as_ref()
                .filter(|_| mine && self.driver_is(&["gsd-autonomous"]))
            && let Some(last) = self.drv().at("e").at("last").plain()
            && same_phase(&last, n)
        {
            self.last_phase_done(&last, ts);
        }
    }

    fn last_phase_done(&mut self, last: &PStr, ts: Option<f64>) {
        let last = String::from_utf8_lossy(&last.b);
        self.kill(
            &format!("its last phase ({last}) was marked complete"),
            ts,
            "",
        );
    }

    /// gsd::_pc_text: a Bash command of the driver's context that names phase.complete in any form.
    fn pc_text(&mut self, c: &Val, ts: Option<f64>) {
        let d = self.drv();
        if !d.on() || !d.at("mode").is("active") || !d.at("lv").on() {
            return;
        }
        let Some(c) = c.plain() else {
            return;
        };
        let runs = every(rx!(r"\bphase(?:\.|[ \t]+)complete\b([^\n;&|]*)"), &c);
        if runs.is_empty() {
            return;
        }
        if self.driver_is(STEP) {
            return self.kill("its phase was marked complete", ts, "");
        }
        let last = d.at("e").at("last").plain();
        let Some(last) = last.filter(|_| self.driver_is(&["gsd-autonomous"])) else {
            return;
        };
        for r in runs {
            let n = rx!(format!(r"\A[ \t]+{}(?=[\s;&|)]|\z)", quoted(PH)));
            match caps(n, &r.text(1)).and_then(|m| m.body(1)) {
                None => return self.kill("a phase it cannot read was marked complete", ts, ""),
                Some(n) if same_phase(&last, &n) => return self.last_phase_done(&last, ts),
                Some(_) => {}
            }
        }
    }

    /// gsd::_drv_write: a state-file write (`rel`: the path under .planning/).
    fn drv_write(
        &mut self,
        ws: Option<PStr>,
        rel: &PStr,
        ts: Option<f64>,
        tool: &PStr,
        root: &Val,
    ) {
        if !self.open() {
            return;
        }
        let dw = self.drv().at("ws").plain();
        if let (Some(cw), Some(dw)) = (wsn(ws), dw)
            && !util::eq(&cw, &dw)
        {
            return;
        }
        let paused = self.drv().at("mode").is("paused");
        let writes = util::is(tool, "Write");
        let done = self.drv().at("pause").at("done").on();
        // a pause's own files
        if hit(
            rx!(r"(?:\A|/)(?:HANDOFF\.json|\.continue-here[^/]*)\z"),
            rel,
        ) {
            let seq = self.st.at("seq").clone();
            if !paused {
                if writes {
                    self.pause(seq, number(ts), true);
                }
            } else if !done {
                self.paused_now();
            } else if self.drv().at("after").on() && writes {
                // a loop that paused, then went on, creates one again: it paused again
                let p = self.d().hash("pause");
                p.set("seq", seq);
                p.set("ts", number(ts));
                self.d().del("after");
            }
            return;
        }
        if paused {
            let state = hit(rx!(r"(?:\A|/)STATE\.md\z"), rel);
            let prompted = self.drv().at("pause").at("prompted").on();
            let phase = hit(rx!(r"(?:\A|/)phases/"), rel);
            if done && !state && !self.plug() && (!prompted || phase) {
                self.d().set("after", one());
            }
            return;
        }
        if self.mine() {
            self.droot(root);
        }
    }

    /// The files of a pause asked for are written.
    fn paused_now(&mut self) {
        self.d().hash("pause").set("done", one());
        self.d().del("after");
    }

    /// gsd::_turn_end: the end of an assistant turn; `err`: an API error ended it.
    fn turn_end(&mut self, ts: Option<f64>, mid: &Val, err: bool) {
        // one assistant message is written as several rows: its turn ends once
        let last = self.st.at("lastend");
        if mid.defined() && last.defined() && util::eq(&mid.text(), &last.text()) {
            return;
        }
        self.st.set("lastend", mid.clone());
        if !self.open() {
            return;
        }
        self.d().del("oskill");
        let ask = self.d().del("ask").on();
        let nudged = self.d().del("nudged").on();
        if !err {
            // a turn of this plugin's own: the driver stays what it was
            if self.d().del("own").on() {
                self.d().del("nmid");
                return;
            }
            // the turn the plugin's [continue] nudge closed: the plugin resumes the work by itself
            if nudged && !ask {
                let mid = if mid.defined() {
                    mid.clone()
                } else {
                    ascii("")
                };
                self.d().set("nmid", mid);
                return;
            }
        }
        self.d().del("own");
        self.d().del("nmid");
        let why = match err {
            true => "its turn stopped on an API error",
            false => "its turn ended",
        };
        let asked = " on a question to the user";
        self.stop(ts, why, if nudged && ask { asked } else { "" });
    }

    /// gsd::_stop: an ordinary end of the loop's turn.
    fn stop(&mut self, ts: Option<f64>, why: &str, tail: &str) {
        self.d().del("mt");
        if !self.drv().at("lv").on() {
            return;
        }
        let (live, loose) = self.running(ts);
        if live {
            return;
        }
        let with = match loose {
            Some(l) => format!("{tail} with only a {l} still running"),
            None => format!("{tail} with nothing of its own running"),
        };
        self.kill(why, ts, &with);
    }

    // -------------------------------------------------------------- invocations

    /// gsd::_own: this plugin's own skills are one-shot.
    fn own(&self, name: &PStr) -> bool {
        name.key_form().starts_with(&self.own.key_form())
    }

    fn is_loop(&self, name: &PStr) -> bool {
        self.names.contains_key(name.key_form().as_ref()) || self.st.at("loops").at_key(name).on()
    }

    /// The record of an invocation.
    fn invocation(&mut self, via: &str, name: &PStr, a: &Val, root: Val, ts: Option<f64>) -> Val {
        let shown = args(a);
        let hidden = shown.is_none();
        let mut e = map(vec![
            ("via", ascii(via)),
            ("name", Val::Str(name.clone())),
            ("args", string(shown)),
            ("hidden", flag(hidden)),
            ("ts", number(ts)),
            ("seq", self.bump("seq")),
            ("root", root),
        ]);
        if hidden {
            let (kept, more) = keep(a);
            e.set("keep", Val::Str(kept));
            e.set("more", flag(more));
        }
        if let Some(l) = last_phase(a) {
            e.set("last", Val::Str(l));
        }
        e
    }

    /// gsd::_invoked: one typed command or Skill call.
    fn invoked(
        &mut self,
        via: &str,
        raw: &PStr,
        a: &Val,
        cwd: &Val,
        ts: Option<f64>,
        stacked: bool,
    ) {
        let name = norm(raw);
        let low = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit();
        let rest = |c: &u8| low(c) || b":._-".contains(c);
        if !name.b.first().is_some_and(low) || !name.b.iter().all(rest) {
            return;
        }
        if via == "typed" && util::is(&name, "clear") {
            self.st = map(Vec::new());
            return;
        }
        self.st.del("last");
        let typed = via == "typed" && !stacked;
        if among(BUILTIN, &name) {
            if typed && among(TURN_BUILTIN, &name) {
                self.prompt(ts, "a prompt", false);
            }
            return;
        }
        if typed {
            self.prompt(ts, "a prompt", false);
        }
        let own = self.own(&name);
        if !own {
            self.st.del("look");
        }
        let ws = ws_from_args(&name, a);
        let named = root_from_args(a);
        let root = named.clone().map_or_else(|| cwd.clone(), Val::Str);
        let mut e = self.invocation(via, &name, a, root.clone(), ts);
        if ws.is_some() {
            e.set("ws", string(ws.clone()));
        }
        if stacked {
            e.set("stacked", one());
        }
        let gsd = is_gsd_cmd(&name, a);
        let look = among(LOOK, &name);
        let seq = e.at("seq").clone();
        if gsd {
            self.st.set("gsd", e.clone());
            self.push_root(&root);
            if look {
                self.st.set("look", one());
            } else {
                self.st.set("wseq", seq.clone());
                if let Some(r) = gsd_root(root.plain().as_ref()) {
                    self.st.set("wroot", Val::Str(r));
                }
            }
        } else if named.is_some() && ws.is_some() && !own {
            // where a loop's --ws resolves
            self.push_root(&root);
        }
        if among(FINISH, &name) {
            if self.drv().on() {
                self.end();
            }
        } else if gsd {
            self.drv_cmd(&e);
        }
        if gsd {
            self.push_ws(ws.clone(), &root, ts, seq, look);
        }
        if own {
            // one of this plugin's skills: typed, the rest of the turn is the plugin's; run by the model
            // inside the loop's own turn, its writes are not loop work
            if self.open() {
                if typed {
                    self.d().set("own", one());
                } else if !self.drv().at("own").on() {
                    self.d().set("oskill", one());
                }
            }
            return;
        }
        if among(NOT_WORK, &name) {
            return;
        }
        if self.is_loop(&name) {
            self.start(&e);
        } else if !name.b.starts_with(b"gsd-") {
            // its skill text comes next
            self.st.set("last", e.clone());
        }
        if gsd && via == "typed" {
            self.chained(&name, a, ws, &root, ts);
        }
    }

    /// The chained form `/gsd-resume-work --ws X and /<loop> <args>`.
    fn chained(&mut self, name: &PStr, a: &Val, ws: Option<PStr>, root: &Val, ts: Option<f64>) {
        let (Some(a), Some(ws)) = (a.plain(), ws) else {
            return;
        };
        let re = rx!(
            r"(?:\A|[ \t,;])(?:and|then)[ \t]+/([a-z][a-z0-9:._-]*?)(?=[\s,;!?)]|\.(?:\s|\z)|\z)"
        );
        for m in every(re, &a) {
            let n = norm(&m.text(1));
            let unlisted = n.b.starts_with(b"gsd-") && !among(DRIVERS, &n);
            if among(BUILTIN, &n)
                || among(NOT_WORK, &n)
                || util::eq(&n, name)
                || self.own(&n)
                || unlisted
            {
                continue;
            }
            if !self.is_loop(&n) {
                break;
            }
            let ca = Val::Str(chain_args(&slice(&a, m.end(), a.b.len())));
            let root = root_from_args(&ca).map_or_else(|| root.clone(), Val::Str);
            let mut c = self.invocation("typed", &n, &ca, root, ts);
            c.set("chained", one());
            c.set("ws", Val::Str(ws_from_args(&n, &ca).unwrap_or(ws)));
            self.start(&c);
            break;
        }
    }

    /// gsd::_skill_text: the text Claude Code loads right after an invocation: one whose code runs
    /// gsd-tools makes that skill a loop.
    fn skill_text(&mut self, l: &[u8]) {
        let e = self.st.at("last").clone();
        if !e.defined() || !(has!(l, "gsd_run") || has!(l, "gsd-tools")) || l.len() > ROW_MAX {
            return;
        }
        let Ok(j) = jsonc::decode(l) else {
            return;
        };
        if !j.at("isMeta").on() || j.at("isSidechain").on() || !j.at("message").is_hash() {
            return;
        }
        let t = content_text(j.at("message").at("content"));
        let head = rx!(r"\A\s*Base directory for this skill: ([^\n]+)");
        let Some(dir) = caps(head, &t).and_then(|c| c.get(1)) else {
            return;
        };
        let tail = b"\nARGUMENTS: ";
        let cut = t.b.windows(tail.len()).rposition(|w| w == tail);
        if !runs_gsd(&slice(&t, 0, cut.unwrap_or(t.b.len()))) {
            return;
        }
        let dir = cut_first(rx!(r"[/\s]+\z"), &dir);
        let dir = PStr {
            b: fs::basename(&dir.b),
            utf8: dir.utf8,
        };
        let n = e.at("name").text();
        if !util::eq(&util::lc(&dir), &cut_first(rx!(r"\A[^:]*:"), &n)) {
            return;
        }
        self.st.del("last");
        let seq = self.bump("seq");
        self.st.hash("loops").set_key(&n, seq);
        trim(&mut self.st, "loops", LOOPS_KEEP, |v| {
            v.num().unwrap_or(0.0)
        });
        self.start(&e);
    }

    // -------------------------------------------------------------- rows

    /// gsd::_row.
    fn row(&mut self, j: &Val, cwd0: &Val) {
        if !j.is_hash() || j.at("isSidechain").on() {
            return;
        }
        let ts = when(j);
        // the value itself: a number stays one in the state
        let cwd = Some(j.at("cwd")).filter(|c| c.plain().is_some_and(|c| !c.b.is_empty()));
        let cwd = cwd.unwrap_or(cwd0).clone();
        let message = j.at("message");
        let c = if message.is_hash() {
            message.at("content")
        } else {
            &NULL
        };
        if j.at("type").is("user") {
            self.user_row(j, c, &cwd, ts);
        } else if j.at("type").is("assistant") && matches!(c, Val::Arr(_)) {
            for it in c.items() {
                if it.is_hash() && it.at("type").is("tool_use") && it.at("input").is_hash() {
                    self.tool_use(it, &cwd, ts);
                }
            }
            self.stop_reason(message, c, ts);
        }
    }

    fn user_row(&mut self, j: &Val, c: &Val, cwd: &Val, ts: Option<f64>) {
        self.st.del("ntfhit");
        if self.open() || !self.st.at("bg").entries().is_empty() {
            self.bg_user(j, c, ts);
        }
        let t = content_text(c);
        let o = Some(j.at("origin")).filter(|o| o.is_hash());
        let mine = self.st.at("ntfhit").on();
        // a row shown in the transcript only keeps the mark in the state
        let shown_only = j.at("isCompactSummary").on() || j.at("isVisibleInTranscriptOnly").on();
        if j.at("isMeta").on() || !shown_only {
            self.st.del("ntfhit");
        }
        let came = |k: &str| o.is_some_and(|o| o.at("kind").is(k));
        if j.at("isMeta").on() {
            // a background agent's hand-back or message, another session's message or notice
            if (came("peer") || hit(rx!(r"\A\s*\[Cross-session "), &t))
                && !j.at("isCompactSummary").on()
            {
                let mine = mine || o.is_some_and(|o| self.own_sender(o));
                let back = o.is_some_and(|o| o.at("handback").on());
                let other = "another session's message";
                self.opened(ts, (!mine && !back).then_some(other));
            }
            return;
        }
        if shown_only {
            return;
        }
        let command = rx!(
            r"<command-name>/?([^<\s]+)</command-name>(?:\s*<command-args>(.*?)</command-args>)?",
            "s"
        );
        let typed = hit(rx!(r"\A\s*<command-(?:message|name)>"), &t);
        if let Some(m) = caps(command, &t).filter(|_| typed) {
            let stacked = j.at("stackedExpansion").on();
            self.invoked("typed", &m.text(1), &string(m.get(2)), cwd, ts, stacked);
            return;
        }
        let output = rx!(r"\A\s*<(?:local-command-(?:stdout|stderr)|bash-(?:stdout|stderr))>");
        if has_result(c) || hit(output, &t) {
            return;
        }
        if self.human(j, &t, attached(c)) {
            self.prompt(ts, "a prompt", false);
            self.prose_pause(&t, ts);
            return;
        }
        if let Some(kind) = self.own_note(&t) {
            if kind == Note::Turn {
                self.opened_by_plugin();
            } else {
                self.opened(ts, None);
            }
            return;
        }
        let peer = rx!(
            r"\A\s*(?:Another Claude session sent a message|Here is a note offered by a side agent:)"
        );
        let why = if hit(rx!(r"\A\s*\[Request interrupted by user"), &t) {
            Some("its turn was interrupted")
        } else if agents_stopped(&t) {
            Some("its background agents were stopped by the user")
        } else if hit(rx!(r"\A\s*<bash-input>"), &t) {
            Some("a prompt")
        } else if mine
            || hit(rx!(r"\A\s*<task-notification>"), &t)
            || came("task-notification")
            || Scan::team_notice(&t)
        {
            None
        } else if hit(peer, &t) {
            Some("another session's message")
        } else {
            Some("a message")
        };
        self.opened(ts, why);
    }

    /// `_opened($st, 'plugin')`.
    fn opened_by_plugin(&mut self) {
        if self.open() {
            for k in TURN_KEYS {
                self.d().del(k);
            }
            self.d().set("own", one());
        }
    }

    fn tool_use(&mut self, it: &Val, cwd: &Val, ts: Option<f64>) {
        let (n, input) = (it.at("name").text(), it.at("input"));
        let is = |l: &str| util::is(&n, l);
        // a prompt this session schedules itself is no person's prompt when it fires
        if (is("CronCreate") || is("ScheduleWakeup")) && !input.at("stop").on() {
            self.schedule(input.at("prompt"));
        }
        let id = it.at("id").plain();
        if is("Skill") {
            if let Some(skill) = input.at("skill").plain() {
                self.invoked("Skill", &skill, input.at("args"), cwd, ts, false);
            }
        } else if is("Bash") {
            self.bash(input.at("command"), cwd, ts);
        } else if among(EDIT, &n) {
            self.edit(&n, input, cwd, ts);
        } else if is("SendMessage") {
            let to = Some(input.at("to")).filter(|t| t.defined());
            let to = to.unwrap_or(input.at("recipient")).plain();
            let (Some(to), Some(id)) = (to, id) else {
                return;
            };
            let to = cut_first(rx!(r"\s*\[[0-9A-Za-z]+\]\z"), &to);
            if let Some(k) = self.bg_key(&to) {
                self.note_call("bgsm", &id, k);
            }
        } else if is("AskUserQuestion") {
            if self.open() {
                self.d().set("ask", one());
            }
        } else if is("TaskStop") || is("KillShell") {
            for k in ["task_id", "shell_id"] {
                if let Some(id) = input.at(k).plain() {
                    self.bg_close(&id);
                }
            }
        } else if is("CronDelete") {
            if let Some(id) = input.at("id").plain() {
                self.bg_close(&id);
            }
        } else if is("ScheduleWakeup") && input.at("stop").on() {
            if self.st.at("bg").is_hash() {
                for (k, x) in self.st.at("bg").entries().to_vec() {
                    if x.is_hash() && x.at("k").is("w") {
                        self.st.hash("bg").del_key(&k);
                    }
                }
            }
        } else if is("Agent") || is("Task") || is("Workflow") {
            if let (Some(name), Some(id)) = (input.at("name").plain(), id) {
                self.note_call("bgnm", &id, name);
            }
            // work after a pause: a spawn
            if self.drv().on() && self.drv().at("mode").is("paused") && !self.plug() {
                self.d().set("after", one());
            }
        }
    }

    /// A call's id and what it named, in a table emptied once it is over [`KEEP`].
    fn note_call(&mut self, table: &str, id: &PStr, what: PStr) {
        let t = self.st.hash(table);
        if t.entries().len() > KEEP {
            *t = map(Vec::new());
        }
        t.set_key(id, Val::Str(what));
    }

    fn bash(&mut self, c: &Val, cwd: &Val, ts: Option<f64>) {
        if self.drv().on() && self.drv().at("mode").is("paused") {
            if !self.drv().at("pause").at("done").on() && pause_write(c) {
                self.paused_now();
            }
        } else if self.open() && self_pause(c, self.drv().at("ws")) {
            let seq = self.st.at("seq").clone();
            self.pause(seq, number(ts), true);
        }
        for b in bash_calls(c) {
            let root = b.cwd.clone().map_or_else(|| cwd.clone(), Val::Str);
            let read = b.reads();
            // a read in a session with no GSD work so far and no driver open is a look
            let peek = read && !self.st.at("gsd").on() && !self.open();
            let there = gsd_root(root.plain().as_ref());
            if read && !peek {
                // so is one of another workstream than the session's own, or in another checkout
                let own = self.own_ws();
                let other =
                    matches!((wsn(b.ws.clone()), own), (Some(a), Some(b)) if !util::eq(&a, &b));
                let wroot = self.st.at("wroot");
                let away = there
                    .as_ref()
                    .is_some_and(|r| wroot.defined() && !util::eq(r, &wroot.text()));
                if other || away {
                    self.drv_tool(&b, ts, &root);
                    continue;
                }
            }
            if let Some(r) = there.filter(|_| !read) {
                self.st.set("wroot", Val::Str(r));
            }
            if !peek {
                let g = map(vec![
                    ("via", ascii("Bash")),
                    ("name", Val::Str(cat!("gsd-tools ", b.verb))),
                    ("args", ascii("")),
                    ("hidden", int(0)),
                    ("ts", number(ts)),
                    ("root", root.clone()),
                ]);
                self.st.set("gsd", g);
            }
            self.push_root(&root);
            // a status look's own reads name no workstream of the session's
            let look = (self.st.at("look").on() || peek) && read;
            if !look {
                self.next_wseq();
            }
            self.drv_tool(&b, ts, &root);
            let seq = self.bump("seq");
            self.push_ws(b.ws, &root, ts, seq, look);
        }
        // after the runs it reads: their own end, if any, is named first
        self.pc_text(c, ts);
    }

    /// `$st->{wseq} = ($st->{seq} // 0) + 1`.
    fn next_wseq(&mut self) {
        let n = self.st.at("seq").num().unwrap_or(0.0) + 1.0;
        self.st.set("wseq", number(Some(n)));
    }

    /// An Edit, Write, MultiEdit or NotebookEdit: a GSD state file's counts.
    fn edit(&mut self, tool: &PStr, input: &Val, cwd: &Val, ts: Option<f64>) {
        let p = Some(input.at("file_path")).filter(|p| p.defined());
        let Some(p) = p.unwrap_or(input.at("notebook_path")).plain() else {
            return;
        };
        let Some((root, rel)) = planning_file(p, cwd.plain(), OsKind::HOST) else {
            return;
        };
        let file = rx!(format!(
            r"\A(?:workstreams/({WS})/)?(?:STATE\.md|ROADMAP\.md|REQUIREMENTS\.md|PROJECT\.md|HANDOFF\.json|\.continue-here[^/]*|phases/.+)\z"
        ));
        let Some(ws) = caps(file, &rel).map(|m| m.get(1)) else {
            return;
        };
        let (pre, short) = match caps(rx!(r"\A(workstreams/[^/]+/)(.+)\z"), &rel) {
            Some(m) => (m.text(1), m.text(2)),
            None => (PStr::ascii(""), rel.clone()),
        };
        let (short, _) = replace(rx!(r"\A(?:[^/]+/)+"), &short, true, |_| lit("…/"));
        let at = Val::Str(root.clone());
        let g = map(vec![
            ("via", Val::Str(tool.clone())),
            ("name", Val::Str(cat!(".planning/", pre, short))),
            ("args", ascii("")),
            ("hidden", int(0)),
            ("ts", number(ts)),
            ("root", at.clone()),
            ("file", one()),
        ]);
        self.st.set("gsd", g);
        if is_dir(&cat!(root, "/.planning")) {
            self.st.set("wroot", at.clone());
        }
        self.push_root(&at);
        self.next_wseq();
        self.drv_write(ws.clone(), &rel, ts, tool, &at);
        let seq = self.bump("seq");
        self.push_ws(ws, &at, ts, seq, false);
    }

    /// The end of an assistant row: its turn may end here.
    fn stop_reason(&mut self, message: &Val, c: &Val, ts: Option<f64>) {
        let sr = message.at("stop_reason");
        if ["", "tool_use", "pause_turn"].iter().any(|r| sr.is(r)) {
            return;
        }
        let mid = string(message.at("id").plain());
        let is_nudged = |d: &Val| {
            let n = d.at("nmid");
            mid.defined() && n.defined() && util::eq(&mid.text(), &n.text())
        };
        // the checkpoint this plugin's nudge asked for, in the turn it closed
        let nudged = sr.is("end_turn")
            && self.open()
            && (self.drv().at("nudged").on() || is_nudged(self.drv()));
        let t = if nudged {
            content_text(c)
        } else {
            PStr::ascii("")
        };
        let done = rx!(
            r"(?:\A|\n)[ \t>*_-]*Checkpoint:[^\n]*?(?:\n[ \t>*_-]*)?\bStep 1:[ \t*_]*none\b[^\w\n]{0,8}task done"
        );
        if nudged && hit(done, &t) {
            self.kill("its checkpoint", ts, " said the task is done");
        }
        self.turn_end(ts, &mid, !sr.is("end_turn"));
        // the nudged turn's closing text asks the user: the plugin does not resume the work
        if nudged && is_nudged(self.drv()) && asks(&t) {
            self.d().del("nmid");
            self.stop(ts, "its turn ended", " on a question to the user");
        }
    }

    // -------------------------------------------------------------- notes and queued prompts

    /// gsd::_note: one of this plugin's own submitted notes.
    fn own_note(&self, t: &PStr) -> Option<Note> {
        let head = caps(&self.note, t)?.text(1);
        let go =
            rx!(r"\A(?:the session was compacted at the checkpoint|automatic work goes on now\.)");
        Some(if hit(go, &head) {
            Note::Continue
        } else {
            Note::Turn
        })
    }

    /// gsd::_nudge is `continue`: this plugin's checkpoint nudge, as Claude Code adds it to a tool
    /// call, in its [continue] form.
    fn nudged_on(&self, j: &Val) -> bool {
        let mut l: Vec<&Val> = Vec::new();
        if j.at("type").is("attachment") && j.at("attachment").is_hash() {
            let a = j.at("attachment");
            let hook = a.at("hookEvent").is("PostToolUse")
                || hit(rx!(r"\APostToolUse(?::|\z)"), &a.at("hookName").text());
            if !a.at("type").is("hook_additional_context") || !hook {
                return false;
            }
            fn part(v: &Val) -> &Val {
                if v.is_hash() { v.at("text") } else { v }
            }
            match a.at("content") {
                Val::Arr(c) => l.extend(c.iter().map(part)),
                c => l.push(part(c)),
            }
        } else if j.at("type").is("user") && !j.at("isMeta").on() && j.at("message").is_hash() {
            let c = j.at("message").at("content");
            if matches!(c, Val::Arr(_)) && !has_result(c) {
                return false;
            }
            l.extend(c.items().iter().filter(is_text).map(|i| i.at("text")));
        }
        let mut texts = l.into_iter().filter_map(Hash::plain);
        texts.find(|t| hit(&self.nudge, t)).is_some_and(|t| {
            hit(rx!(r"\bOnce this turn is over, the plugin compacts\b"), &t)
                && !hit(rx!(r"\bwill not resume the work\b"), &t)
        })
    }

    /// gsd::_human: a prompt a person wrote.
    fn human(&self, j: &Val, t: &PStr, attached: bool) -> bool {
        if j.at("stackedExpansion").on() || j.at("isCompactSummary").on() || hit(&self.note_lead, t)
        {
            return false;
        }
        person_input(j).is_some_and(|p| util::has_nonspace(t) || p.kind != NO_ORIGIN || attached)
    }

    /// gsd::_queued: what Claude Code delivers inside the running turn.
    fn queued(&mut self, j: &Val) {
        let a = j.at("attachment");
        if !a.is_hash() || !a.at("type").is("queued_command") {
            return;
        }
        let t = content_text(a.at("prompt"));
        let at = Some(j.at("timestamp")).filter(|t| t.defined());
        let ts = epoch(&at.unwrap_or(a.at("timestamp")).text());
        self.st.del("ntfhit");
        if agents_stopped(&t) {
            return self.kill("its background agents were stopped by the user", ts, "");
        }
        let note = a.at("commandMode").is("task-notification")
            || hit(rx!(r"\A\s*<task-notification>"), &t);
        if !note && self.human(j, &t, attached(a.at("prompt"))) {
            self.prompt(ts, "a prompt typed mid-turn", true);
            self.prose_pause(&t, ts);
            return;
        }
        self.bg_text(&t, true, ts);
        let mut mine = self.st.del("ntfhit").on();
        if a.at("origin").is_hash() {
            mine = mine || self.own_sender(a.at("origin"));
        }
        if note || mine || Scan::team_notice(&t) || self.own_note(&t).is_some() {
            return;
        }
        let peer = rx!(
            r"<(?:agent|teammate|cross-session)-message\b|\A\s*(?:Here is a note offered by a side agent:|Another Claude session sent a message)"
        );
        let from = |v: &Val| v.at("origin").is_hash() && v.at("origin").at("kind").is("peer");
        let why = match hit(peer, &t) || from(a) || from(j) {
            true => "another session's message",
            false => "a queued message",
        };
        self.kill(why, ts, "");
    }

    /// gsd::_enqueued: what was queued while a turn ran, until Claude Code delivers it.
    fn enqueued(&mut self, j: &Val) {
        let Some(t) = j.at("content").plain().filter(util::has_nonspace) else {
            return;
        };
        let none = rx!(
            r"\A\s*(?:<(?:task-notification|scheduled-task|agent-message|teammate-message|cross-session-message|local-command-[a-z]+|bash-(?:stdout|stderr))[\s>]|\[Cross-session |\[Request interrupted|Another Claude session sent a message)"
        );
        if hit(none, &t) || self.own_note(&t).is_some() || self.scheduled(&t) {
            return;
        }
        let ts = when(j);
        let why = if agents_stopped(&t) {
            "its background agents were stopped by the user"
        } else if hit(rx!(r"\A\s*Here is a note offered by a side agent:"), &t) {
            "another session's message"
        } else if hit(rx!(r"\A\s*Goal set: "), &t) {
            "a queued message"
        } else {
            let command = rx!(r"\A\s*/([A-Za-z0-9][A-Za-z0-9:._-]*)(?=\s|\z)");
            if let Some(n) = caps(command, &t).map(|m| norm(&m.text(1)))
                && among(BUILTIN, &n)
                && !among(TURN_BUILTIN, &n)
            {
                return;
            }
            "a prompt typed mid-turn"
        };
        self.kill(why, ts, "");
    }

    /// The short hash a scheduled prompt is kept by, never its text.
    fn schedule_key(t: &PStr) -> Option<PStr> {
        let k = one_line(t);
        let h = crate::sha::hex256(&util::head(&k, 400).b);
        (!k.b.is_empty()).then(|| PStr::ascii(&h[..16]))
    }

    fn scheduled(&self, t: &PStr) -> bool {
        Scan::schedule_key(t).is_some_and(|k| self.st.at("sched").at_key(&k).on())
    }

    fn schedule(&mut self, t: &Val) {
        if let Some(k) = t.plain().and_then(|t| Scan::schedule_key(&t)) {
            let n = self.bump("schedn");
            self.st.hash("sched").set_key(&k, n);
            trim(&mut self.st, "sched", 16, |v| v.num().unwrap_or(0.0));
        }
    }

    /// gsd::_resumed: the old process's turn and its background work are gone.
    fn resumed(&mut self, ts: Option<f64>) {
        for (k, _) in self.st.at("bg").entries().to_vec() {
            self.bg_close(&k);
        }
        self.opened(ts, Some("the session was resumed in a new process"));
    }

    /// A row too long to read that may open a turn: the driver's context ends, and its background work
    /// no longer counts as running.
    fn too_long(&mut self, l: &[u8]) {
        self.kill("a message too long to read", long_ts(l), "");
        for (k, x) in self.st.at("bg").entries().to_vec() {
            if x.is_hash() && self.is_drivers(&x) {
                self.bg_close(&k);
            }
        }
    }

    /// One line of the transcript.
    fn line(&mut self, l: &PStr, cwd0: &mut Val) {
        let b = l.b.as_slice();
        let short = b.len() <= ROW_MAX;
        let side = has!(b, r#""isSidechain":true"#);
        let decoded = || {
            let j = jsonc::decode(b).ok();
            j.filter(|j| j.is_hash() && !j.at("isSidechain").on())
        };
        // this plugin's checkpoint nudge as Claude Code adds it to a tool call
        if has!(b, " plugin: context is at ")
            && self.open()
            && !side
            && short
            && (has!(b, r#""hook_additional_context""#)
                || has!(b, r#""type":"user""#) && has!(b, r#""tool_result""#))
            && decoded().is_some_and(|j| self.nudged_on(&j))
        {
            self.d().set("nudged", one());
        }
        let bg = self.any_background();
        let open = self.open();
        if open && !short && !side && long_opener(l) {
            return self.too_long(b);
        }
        let attachment = |j: &Val| j.at("type").is("attachment");
        if has!(b, r#""queued_command""#)
            && (open || self.st.at("look").on() || bg)
            && short
            && !side
            && let Some(j) = decoded().filter(attachment)
        {
            return self.queued(&j);
        }
        if has!(b, r#""SessionStart:resume""#)
            && (open || bg)
            && !side
            && short
            && let Some(j) = decoded().filter(attachment)
            && j.at("attachment").is_hash()
            && j.at("attachment").at("hookName").is("SessionStart:resume")
        {
            return self.resumed(when(&j));
        }
        let user = has!(b, r#""type":"user""#);
        let assistant = has!(b, r#""type":"assistant""#);
        if (open || bg)
            && has!(b, r#""queue-operation""#)
            && has!(b, r#""enqueue""#)
            && !user
            && !assistant
            && short
            && let Some(j) = decoded()
            && j.at("type").is("queue-operation")
            && j.at("operation").is("enqueue")
        {
            if open {
                self.enqueued(&j);
            }
            if let Some(t) = j.at("content").plain().filter(|_| bg) {
                self.bg_text(&t, false, when(&j));
            }
        }
        // metadata rows lead with their type; message rows do not
        let leads = |k: &str| b.starts_with(format!("{{\"type\":\"{k}").as_bytes());
        if leads("") && !leads("user\"") && !leads("assistant\"") || side {
            return;
        }
        let look = self.st.at("look").on();
        if user {
            let meta = has!(b, r#""isMeta":true"#);
            // a skill text is a meta row, whatever it quotes
            if self.st.at("last").defined() && meta && has!(b, "Base directory for this skill:") {
                return self.skill_text(b);
            }
            let work = rx!(
                r#"_launched"|"teammate_spawned"|<agent-message from=|"backgroundTaskId"|idle_notification|shutdown_approved|teammate_terminated|"timeoutMs"|"scheduledFor"|"humanSchedule"|"task_type"|"resumedAgentId"|"success":true|<task-notification>"#
            );
            if !(has!(b, "<command-name>")
                || (open || look) && !meta && !has!(b, r#""type":"tool_result""#)
                || open && (has!(b, r#""kind":"peer""#) || has!(b, "[Cross-session "))
                || (open || bg) && hit(work, l))
            {
                return;
            }
        } else if !assistant || !self.reads_assistant(l, open, bg) {
            return;
        }
        if !short {
            return;
        }
        let Some(j) = jsonc::decode(b).ok().filter(Hash::on) else {
            return;
        };
        if !cwd0.defined() && j.at("cwd").plain().is_some() {
            *cwd0 = j.at("cwd").clone();
        }
        self.row(&j, cwd0);
    }

    /// Whether an assistant row may matter: spawns, a pause's files and turn ends only while a driver
    /// is open.
    fn reads_assistant(&self, l: &PStr, open: bool, bg: bool) -> bool {
        let b = l.b.as_slice();
        let ends = rx!(r#""stop_reason":"(?:end_turn|stop_sequence|max_tokens|refusal)""#);
        if open && hit(ends, l) {
            return true;
        }
        let work = rx!(
            r#""name":"(?:Agent|Task|Workflow|SendMessage|TaskStop|KillShell|CronDelete|ScheduleWakeup)""#
        );
        has!(b, r#""tool_use""#)
            && (has!(b, r#""Skill""#)
                || has!(b, "gsd")
                || has!(b, ".planning/")
                || cfg!(windows) && has!(b, r".planning\\")
                || (open || bg) && hit(work, l)
                || open && has!(b, r#""name":"AskUserQuestion""#)
                || has!(b, r#""name":"CronCreate""#)
                || has!(b, r#""name":"ScheduleWakeup""#)
                || open && (has!(b, "HANDOFF.json") || has!(b, ".continue-here"))
                || open && hit(rx!(r"phase(?:\.|(?: |\\t)+)complete"), l))
    }
}

/// What a note of this plugin's own opens.
#[derive(Clone, Copy, PartialEq)]
enum Note {
    /// The loop's next turn.
    Continue,
    /// A turn of the plugin's own.
    Turn,
}

/// gsd::_long_opener: whether a row too long to decode may open a turn or be delivered inside one.
fn long_opener(l: &PStr) -> bool {
    let b = l.b.as_slice();
    if has!(b, r#""type":"queued_command""#)
        || has!(b, r#""type":"queue-operation""#) && has!(b, r#""operation":"enqueue""#)
    {
        return true;
    }
    if hit(
        rx!(r#""type":"(?:assistant|progress|system|attachment)""#),
        l,
    ) || !has!(b, r#""type":"user""#)
        || has!(b, r#""tool_use_id""#)
        || has!(b, r#""isCompactSummary":true"#)
    {
        return false;
    }
    !has!(b, r#""isMeta":true"#) || has!(b, r#""kind":"peer""#) || has!(b, "[Cross-session ")
}

/// gsd::_long_ts: the time of such a row, its first timestamp key.
fn long_ts(l: &[u8]) -> Option<f64> {
    let key = br#""timestamp":""#;
    let at = l.windows(key.len()).position(|w| w == key)? + key.len();
    let v = &l[at..l.len().min(at + 40)];
    let v = &v[..v.iter().position(|c| *c == b'"')?];
    let ok = |c: &u8| c.is_ascii_digit() || b"T:.+Z-".contains(c);
    (!v.is_empty() && v.iter().all(ok)).then(|| epoch(&PStr::bytes(v)))?
}

/// gsd::_mark: the bytes just before an offset, hashed.
fn mark(f: &mut std::fs::File, off: u64) -> String {
    let n = off.min(256);
    let mut b = Vec::new();
    let read = f
        .seek(SeekFrom::Start(off - n))
        .and_then(|_| f.take(n).read_to_end(&mut b));
    if n == 0 || read.is_err() || b.len() as u64 != n {
        return String::new();
    }
    crate::sha::hex256(&b)
}

/// How a scan ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ok,
    Timeout,
    Unread,
    /// An engine came to its limit in a row: the cache stays as it was.
    GaveUp,
}

/// An open file's device and inode as Perl's stat gives them (Windows: `fs::open_id`'s parts): of the
/// file that is read, whatever its path names by now.
fn identity(f: &std::fs::File) -> (Val, Val) {
    #[cfg(unix)]
    let id = {
        use std::os::unix::fs::MetadataExt;
        let m = f.metadata();
        #[cfg(target_os = "macos")]
        let dev = |m: &std::fs::Metadata| i64::from(m.dev() as i32);
        #[cfg(not(target_os = "macos"))]
        let dev = |m: &std::fs::Metadata| m.dev();
        m.map(|m| format!("{}:{}", dev(&m), m.ino()))
            .unwrap_or_default()
    };
    #[cfg(windows)]
    let id = fs::open_id(f).unwrap_or_default();
    let part = |p: &str| match (p.parse::<i64>(), p.parse::<u64>()) {
        (Ok(n), _) => int(n),
        (_, Ok(n)) => Val::Num(Num::Uv(n)),
        _ => ascii(p),
    };
    let (dev, ino) = id.split_once(':').unwrap_or(("", ""));
    (part(dev), part(ino))
}

#[cfg(test)]
thread_local! {
    /// The row in which a test lets an engine come to its limit.
    pub static LIMIT_AT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Whether a test stops the scan at this row as a limit does.
fn injected(_row: u64) -> bool {
    #[cfg(test)]
    return LIMIT_AT.get() == _row;
    #[cfg(not(test))]
    false
}

/// Whether a cached state has the shape this module writes: hashes where hashes are kept, plain values
/// in them. Another one (a damaged file) is not read at all.
fn sound(st: &Val) -> bool {
    let plain = |v: &Val| !v.defined() || v.plain().is_some();
    let flat = |v: &Val| v.is_hash() && v.entries().iter().all(|(_, v)| plain(v));
    let none_or = |v: &Val, ok: &dyn Fn(&Val) -> bool| !v.defined() || ok(v);
    let list = |v: &Val, ok: &dyn Fn(&Val) -> bool| match v {
        Val::Arr(l) => l.iter().all(ok),
        v => !v.defined(),
    };
    let table = |v: &Val, ok: &dyn Fn(&Val) -> bool| {
        !v.defined() || v.is_hash() && v.entries().iter().all(|(_, v)| ok(v))
    };
    let driver = |d: &Val| {
        let nested = |k: &PStr| ["e", "pause", "step"].iter().any(|n| util::is(k, n));
        let own = |(k, v): &(PStr, Val)| nested(k) || plain(v);
        let paused = d.at("mode").is("paused");
        let known = ["active", "paused", "ended"]
            .iter()
            .any(|m| d.at("mode").is(m));
        d.is_hash()
            && known
            && flat(d.at("e"))
            && d.at("e").at("name").defined()
            && (flat(d.at("pause")) || !paused && !d.at("pause").defined())
            && none_or(d.at("step"), &flat)
            && d.entries().iter().all(own)
    };
    none_or(st.at("drv"), &driver)
        && none_or(st.at("gsd"), &flat)
        && none_or(st.at("last"), &flat)
        && list(st.at("ws"), &flat)
        && list(st.at("roots"), &|v| v.plain().is_some())
        && ["bg", "bgid", "bgend"]
            .iter()
            .all(|k| table(st.at(k), &flat))
        && ["bgnm", "bgsm", "loops", "sched"]
            .iter()
            .all(|k| table(st.at(k), &plain))
        && [
            "seq", "wseq", "bgn", "schedn", "look", "wroot", "lastend", "ntfhit",
        ]
        .iter()
        .all(|k| plain(st.at(k)))
}

/// gsd::scan: reads the transcript from the cached offset (the same file, not shorter, the same bytes
/// before it, the same listed loops), else from the start.
pub fn scan(
    path: &[u8],
    cache: Option<&[u8]>,
    budget_ms: i64,
    names: Names,
    brand: &PStr,
) -> (Scan, Status) {
    let deadline = timefmt::clock_ms() + budget_ms;
    gave_up();
    let keys: Vec<PStr> = names.values().cloned().collect();
    let dn = join(";", &keys);
    let mut s = Scan::new(map(Vec::new()), names, brand);
    let Ok(mut f) = std::fs::File::open(fs::path(path)) else {
        return (s, Status::Unread);
    };
    let Ok(size) = f.metadata().map(|m| m.len()) else {
        return (s, Status::Unread);
    };
    let (dev, ino) = identity(&f);
    let mut off = 0;
    let mut cwd = Val::Null;
    let text = Val::Str(PStr::bytes(path));
    let kept = cache.filter(|c| fs::path(c).is_file());
    let kept = kept.and_then(|c| fs::read_file(c, Some(CACHE_MAX)));
    if let Some(c) = kept.and_then(|raw| jsonc::decode(&raw).ok())
        && c.at("v").num() == Some(CACHE_V as f64)
        && util::eq(&c.at("path").text(), &text.text())
        && *c.at("dev") == dev
        && *c.at("ino") == ino
        && let Some(o) = c
            .at("offset")
            .num()
            .filter(|o| *o >= 0.0 && *o <= size as f64)
        && c.at("state").is_hash()
        && c.at("mark").is(&mark(&mut f, o as u64))
        && util::eq(&c.at("dn").text(), &dn)
    {
        s.st = c.at("state").clone();
        // Perl's scan dies on such a state: nothing is said of the session, and the cache stays
        if !sound(&s.st) {
            return (s, Status::Unread);
        }
        off = o as u64;
        cwd = c.at("cwd").clone();
    }
    // tests stop a scan after this many rows, as if its time ran out there
    let rows = crate::seams::get("STORE_TEST_GSD_SCAN_ROWS");
    let rows = rows
        .and_then(|r| r.into_string().ok())
        .filter(|r| r.len() <= 9 && !r.starts_with('0') && r.bytes().all(|c| c.is_ascii_digit()));
    let rows_max: u64 = rows.and_then(|r| r.parse().ok()).unwrap_or(0);
    let _ = f.seek(SeekFrom::Start(off));
    let mut status = Status::Ok;
    let mut n = 0u64;
    let mut r = std::io::BufReader::with_capacity(1 << 16, &mut f);
    let mut l = PStr::bytes(b"");
    loop {
        l.b.clear();
        // a row still being written: next time
        if r.read_until(b'\n', &mut l.b).is_err() || l.b.last() != Some(&b'\n') {
            break;
        }
        // checked before the row counts as read, so a scan that stops here reads it next time
        n += 1;
        if n.is_multiple_of(256) && timefmt::clock_ms() > deadline || rows_max > 0 && n > rows_max {
            status = Status::Timeout;
            break;
        }
        off += l.b.len() as u64;
        s.line(&l, &mut cwd);
        // the row is read again next time
        if gave_up() || injected(n) {
            return (s, Status::GaveUp);
        }
    }
    if let Some(c) = cache {
        let all = map(vec![
            ("v", int(CACHE_V)),
            ("path", text),
            ("dev", dev),
            ("ino", ino),
            ("offset", int(off as i64)),
            ("mark", ascii(&mark(&mut f, off))),
            ("dn", Val::Str(dn)),
            ("cwd", cwd),
            ("state", s.st.clone()),
        ]);
        let mut b = jsonc::encode_bytes(&all);
        b.push(b'\n');
        let _ = util::write_atomic(c, &b, 0o600);
    }
    (s, status)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// A file put in the transcript's place while it is read is not taken for the one that was read.
    #[test]
    fn the_identity_is_the_open_files() {
        let d = crate::testkit::fresh_dir("gsd-id").unwrap();
        let (a, b) = (d.join("a"), d.join("b"));
        std::fs::write(&a, b"one").unwrap();
        std::fs::write(&b, b"two").unwrap();
        let at = |p: &std::path::Path| fs::dev_ino(&fs::os_text(p.as_os_str())).unwrap();
        let was = at(&a);
        let f = std::fs::File::open(&a).unwrap();
        std::fs::rename(&b, &a).unwrap();
        let (dev, ino) = identity(&f);
        let id = |v: &Val| String::from_utf8(v.text().b).unwrap();
        assert_eq!(format!("{}:{}", id(&dev), id(&ino)), was);
        assert_ne!(was, at(&a));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
