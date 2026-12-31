//! gsd's background work: what runs on after a turn, and the notifications that end it.
//!
//! `bg`: its tool call id => {n, k (`a` an agent, workflow or teammate; `b` a Bash command; `m` a
//! Monitor, p: persistent; `w` a ScheduleWakeup; `c` a CronCreate task), d (the driver that launched
//! it), ts, u (the time it is over at the latest), wk (the SendMessage call that woke it)}; `bgid`: its
//! other names => {k, n}; `bgend`: the ended ones, so a later message of theirs is still the loop's.

use super::scan::{Scan, epoch};
use super::{Hash, caps, cat, every, hit, int, map, number, rx, string};
use crate::corelib::util;
use crate::jsonc::{PStr, Val};

/// The newest background tasks kept while no notification names them.
pub(super) const KEEP: usize = 32;

/// `defined $v && !ref $v && $v =~ /\A[0-9]+(?:\.[0-9]+)?\z/`: its number.
fn decimal(v: &Val) -> Option<f64> {
    let p = v.plain()?;
    if !hit(rx!(r"\A[0-9]+(?:\.[0-9]+)?\z"), &p) {
        return None;
    }
    std::str::from_utf8(&p.b).ok()?.parse().ok()
}

/// The keys of a table with more than `max` entries that go, the oldest first by `n`.
fn oldest(table: &Val, max: usize, n: impl Fn(&Val) -> f64) -> Vec<PStr> {
    let mut l: Vec<(f64, &PStr)> = table.entries().iter().map(|(k, v)| (n(v), k)).collect();
    l.sort_by(|a, b| a.0.total_cmp(&b.0));
    let over = l.len().saturating_sub(max);
    l[..over].iter().map(|(_, k)| (*k).clone()).collect()
}

/// Drops the oldest entries of `st[name]` over `max`.
pub(super) fn trim(st: &mut Val, name: &str, max: usize, n: impl Fn(&Val) -> f64) {
    for k in oldest(st.at(name), max, n) {
        st.hash(name).del_key(&k);
    }
}

fn order(v: &Val) -> f64 {
    v.at("n").num().unwrap_or(0.0)
}

impl Scan {
    /// Whether any background work runs, or ended work whose later messages are still the loop's.
    pub(super) fn any_background(&self) -> bool {
        ["bg", "bgend"]
            .iter()
            .any(|k| !self.st.at(k).entries().is_empty())
    }

    /// gsd::_bg_user: a tool result that launches, wakes or stops background work; then the text.
    pub(super) fn bg_user(&mut self, j: &Val, c: &Val, ts: Option<f64>) {
        let r = j.at("toolUseResult");
        let is_result = |i: &&Val| {
            i.is_hash() && i.at("type").is("tool_result") && i.at("tool_use_id").plain().is_some()
        };
        let tr = c.items().iter().find(is_result).filter(|_| r.is_hash());
        if let Some(k) = tr.and_then(|t| t.at("tool_use_id").plain())
            && self.launched(&k, r, ts)
        {
            return;
        }
        self.bg_text(&super::scan::content_text(c), true, None);
    }

    /// What a tool result says of background work; true: it was that, and its text is not read.
    fn launched(&mut self, k: &PStr, r: &Val, ts: Option<f64>) -> bool {
        let id = |n: &str| r.at(n).clone();
        let until = |u: Option<f64>| match u {
            Some(_) => vec![("u", number(u))],
            None => Vec::new(),
        };
        if r.at("backgroundTaskId").defined() {
            self.bg_add(k, "b", ts, &[id("backgroundTaskId")], Vec::new());
            return true;
        }
        if ["async_launched", "teammate_spawned"]
            .iter()
            .any(|s| r.at("status").is(s))
        {
            // the name it was given
            let given = if self.st.at("bgnm").is_hash() {
                self.st.hash("bgnm").del_key(k)
            } else {
                Val::Null
            };
            let mut ids: Vec<Val> = ["agentId", "taskId", "name", "teammate_id", "agent_id"]
                .iter()
                .map(|n| id(n))
                .collect();
            ids.push(given);
            self.bg_add(k, "a", ts, &ids, Vec::new());
            return true;
        }
        if let Some(ms) = decimal(r.at("timeoutMs"))
            && r.at("taskId").defined()
        {
            let lasts = r.at("persistent").on();
            let mut x = if lasts {
                vec![("p", int(1))]
            } else {
                Vec::new()
            };
            x.extend(until(ts.filter(|_| !lasts).map(|t| t + ms / 1000.0)));
            self.bg_add(k, "m", ts, &[id("taskId")], x);
            return true;
        }
        let due = decimal(r.at("scheduledFor")).filter(|d| *d > 0.0);
        if let Some(due) = due.filter(|_| !r.at("stopped").on()) {
            self.bg_add(k, "w", ts, &[], until(Some(due / 1000.0)));
            return true;
        }
        if r.at("humanSchedule").defined() && r.at("id").plain().is_some() {
            let next = decimal(r.at("nextFireAt")).filter(|_| !r.at("recurring").on());
            let x = until(next.map(|n| n / 1000.0));
            self.bg_add(k, "c", ts, &[id("id")], x);
            return true;
        }
        if r.at("task_type").defined()
            && let Some(t) = r.at("task_id").plain()
        {
            self.bg_close(&t);
            return true;
        }
        // a SendMessage that was sent woke its agent; one that resumed a stopped agent starts a new
        // run, whose notification names this call
        let sent = if self.st.at("bgsm").is_hash() {
            self.st.hash("bgsm").del_key(k)
        } else {
            Val::Null
        };
        let resumed = r.at("resumedAgentId");
        if (sent.defined() || resumed.defined())
            && r.at("success").on()
            && !r.at("request_id").defined()
        {
            let key = match sent.defined() {
                true => Some(sent.text()),
                false => resumed.plain().and_then(|r| self.bg_key(&r)),
            };
            let said = r.at("message").plain();
            let wake = resumed.defined()
                || said.is_some_and(|m| hit(rx!(r"\bresum(?:ed|ing)\b", "i"), &m));
            if let Some(key) = key {
                let x = wake.then(|| ("wk", Val::Str(k.clone())));
                let ids = [Val::Str(k.clone())];
                self.bg_add(&key, "a", ts, &ids, x.into_iter().collect());
                return true;
            }
        }
        false
    }

    /// The live entry an id names, woken by a SendMessage.
    fn woken(&self, id: &PStr) -> Option<Val> {
        let x = self.st.at("bg").at_key(&self.bg_key(id)?);
        (x.is_hash() && x.at("wk").defined()).then(|| x.clone())
    }

    /// gsd::_bg_text: a notification's text closes the background work it names. `turn`: its sender may
    /// make the row the loop's own (`ntfhit`); `at`: when it was queued.
    pub(super) fn bg_text(&mut self, t: &PStr, turn: bool, at: Option<f64>) {
        if !self.any_background() {
            return;
        }
        let old = |x: &Val| matches!((at, x.at("ts").num()), (Some(a), Some(b)) if a < b);
        if hit(rx!(r"\A\s*<task-notification>"), t) {
            let note = rx!(r"<task-notification>(.*?)(?:</task-notification>|\z)", "s");
            for m in every(note, t) {
                let b = m.text(1);
                if hit(rx!(r"<summary>\s*Monitor event\b"), &b) {
                    continue;
                }
                let tu = caps(rx!(r"<tool-use-id>([^<\s]+)</tool-use-id>"), &b);
                let tu = tu.and_then(|c| c.get(1));
                let id = caps(rx!(r"<task-id>([^<\s]+)</task-id>"), &b).and_then(|c| c.get(1));
                let woken = |i: &Option<PStr>| i.as_ref().and_then(|i| self.woken(i));
                // its earlier run's
                if let Some(w) = woken(&tu).or_else(|| woken(&id))
                    && tu
                        .as_ref()
                        .map_or_else(|| old(&w), |tu| !util::eq(tu, &w.at("wk").text()))
                {
                    continue;
                }
                if let Some(tu) = &tu {
                    self.bg_close(tu);
                }
                if let Some(id) = id.filter(|_| super::has!(&b.b, "<status>")) {
                    self.bg_close(&id);
                }
            }
            return;
        }
        for m in every(rx!(r#"<agent-message from="([^"\s]+)""#), t) {
            let who = m.text(1);
            // its earlier run's hand-back, queued before the wake
            let x = match self.woken(&who).filter(old) {
                Some(w) => w,
                None => self.close_or_ended(&who),
            };
            self.finished(turn, &x);
        }
        // a message of one of its teammates (a report, a question; not a shutdown)
        let mate = rx!(r#"<teammate-message teammate_id="([^"\s]+)"[^>]*>\s*([^\n]{0,80})"#);
        for m in every(mate, t) {
            let (who, head) = (m.text(1), m.text(2));
            let over = rx!(r#""type"\s*:\s*"(?:shutdown_approved|teammate_terminated)""#);
            if hit(over, &head) {
                continue;
            }
            let Some(k) = self.bg_key(&who) else {
                continue;
            };
            let x = self.st.at("bg").at_key(&k).clone();
            let x = if x.is_hash() { x } else { self.ended(&who) };
            self.finished(turn, &x);
        }
        let down = [
            rx!(
                r#"<teammate-message teammate_id="([^"\s]+)"[^>]*>\s*\{\s*"type"\s*:\s*"shutdown_approved""#
            ),
            rx!(
                r#"\{\s*"type"\s*:\s*"teammate_terminated"\s*,\s*"message"\s*:\s*"([^"\s]+) has shut down"#
            ),
        ];
        for re in down {
            for m in every(re, t) {
                let x = self.close_or_ended(&m.text(1));
                self.finished(turn, &x);
            }
        }
        let idle = rx!(
            r#"<teammate-message teammate_id="([^"\s]+)"[^>]*>\s*(\{\s*"type"\s*:\s*"idle_notification"[^\n]*)"#
        );
        for m in every(idle, t) {
            let (who, js) = (m.text(1), m.text(2));
            let Some(k) = self.bg_key(&who) else {
                continue;
            };
            // an idle report sent before a SendMessage woke the teammate again is old
            let sent = caps(rx!(r#""timestamp"\s*:\s*"([^"]+)""#), &js);
            let sent = sent.and_then(|c| epoch(&c.text(1)));
            let since = self.st.at("bg").at_key(&k).at("ts").num();
            if matches!((sent, since), (Some(a), Some(b)) if a < b) {
                continue;
            }
            let x = self.close_or_ended(&who);
            self.finished(turn, &x);
        }
    }

    fn close_or_ended(&mut self, who: &PStr) -> Val {
        match self.bg_close(who) {
            Val::Null => self.ended(who),
            x => x,
        }
    }

    /// The row's sender is an agent, workflow or teammate of the driver's.
    fn finished(&mut self, turn: bool, x: &Val) {
        if turn && self.own_live(x) {
            self.st.set("ntfhit", int(1));
        }
    }

    /// gsd::_bg_key: the tool call id of the background work an id names.
    pub(super) fn bg_key(&self, id: &PStr) -> Option<PStr> {
        if id.b.is_empty() {
            return None;
        }
        let x = self.st.at("bgid").at_key(id);
        if x.is_hash() {
            return x.at("k").defined().then(|| x.at("k").text());
        }
        let known = |t: &str| self.st.at(t).at_key(id).on();
        (known("bg") || known("bgend")).then(|| id.clone())
    }

    /// gsd::_bg_close: background work ends; who it was is kept. What it was, or null.
    pub(super) fn bg_close(&mut self, id: &PStr) -> Val {
        let Some(k) = self.bg_key(id).filter(|_| self.st.at("bg").is_hash()) else {
            return Val::Null;
        };
        let x = self.st.hash("bg").del_key(&k);
        if x.is_hash() && x.at("d").defined() {
            let kind = Some(x.at("k")).filter(|k| k.defined()).cloned();
            let n = self.bump("bgn");
            let e = map(vec![
                ("d", x.at("d").clone()),
                ("k", kind.unwrap_or_else(|| string(Some(PStr::ascii("a"))))),
                ("n", n),
            ]);
            self.st.hash("bgend").set_key(&k, e);
            trim(&mut self.st, "bgend", 4 * KEEP, order);
        }
        x
    }

    /// gsd::_ended.
    fn ended(&self, id: &PStr) -> Val {
        let e = self.bg_key(id).map(|k| self.st.at("bgend").at_key(&k));
        e.filter(|e| e.is_hash()).cloned().unwrap_or(Val::Null)
    }

    /// gsd::_own_sender: one of the ids names background work of the open driver's, running or
    /// finished.
    pub(super) fn own_sender(&self, o: &Val) -> bool {
        ["senderTaskId", "from"].iter().any(|k| {
            let Some(id) = o.at(k).plain() else {
                return false;
            };
            let Some(k) = self.bg_key(&id) else {
                return false;
            };
            let x = self.st.at("bg").at_key(&k);
            match x.is_hash() {
                true => self.own_live(x),
                false => self.own_live(&self.ended(&id)),
            }
        })
    }

    /// gsd::_own_live.
    fn own_live(&self, x: &Val) -> bool {
        let agent = !x.at("k").defined() || x.at("k").is("a");
        x.is_hash() && self.is_drivers(x) && agent
    }

    /// `$x->{d} == $D->{id}`, both defined.
    pub(super) fn is_drivers(&self, x: &Val) -> bool {
        let id = self.st.at("drv").at("id").num();
        id.is_some() && x.at("d").num() == id
    }

    /// gsd::_bg_add: background work launched or woken. It is the loop's when the loop launched it in
    /// its own context; a task woken again keeps its owner.
    fn bg_add(
        &mut self,
        key: &PStr,
        kind: &str,
        ts: Option<f64>,
        ids: &[Val],
        x: Vec<(&str, Val)>,
    ) {
        if !self.open() {
            return;
        }
        self.st.hash("bg");
        let old = self.st.at("bg").at_key(key).clone();
        let d = self.st.at("drv");
        let own = d.at("mode").is("active") && d.at("lv").on() && !d.at("own").on();
        if !old.is_hash() && !own {
            return;
        }
        let owner = match old.is_hash() {
            true => old.at("d").clone(),
            false => Some(d.at("id"))
                .filter(|i| i.defined())
                .cloned()
                .unwrap_or(int(0)),
        };
        let mut e = if old.is_hash() {
            old.clone()
        } else {
            map(Vec::new())
        };
        // a woken task keeps its kind
        let was = old.at("k");
        let kind = match was.defined() && kind == "a" {
            true => was.clone(),
            false => string(Some(PStr::ascii(kind))),
        };
        let n = self.bump("bgn");
        e.set("k", kind);
        e.set("n", n.clone());
        e.set("d", owner);
        if ts.is_some() {
            e.set("ts", number(ts));
        }
        for (k, v) in x {
            e.set(k, v);
        }
        self.st.hash("bg").set_key(key, e);
        trim(&mut self.st, "bg", KEEP, order);
        self.st.hash("bgid");
        for id in ids.iter().filter_map(Hash::plain) {
            if !id.b.is_empty() && !util::eq(&id, key) {
                let e = map(vec![("k", Val::Str(key.clone())), ("n", n.clone())]);
                self.st.hash("bgid").set_key(&id, e);
            }
        }
        trim(&mut self.st, "bgid", 4 * KEEP, order);
    }

    /// gsd::_running at time ts: whether an agent, workflow or teammate of the driver's still runs, and
    /// what else of its own does.
    pub(super) fn running(&mut self, ts: Option<f64>) -> (bool, Option<String>) {
        let mut live = false;
        let mut loose: Vec<&str> = Vec::new();
        for (k, x) in self.st.at("bg").entries().to_vec() {
            if !x.is_hash() || !self.is_drivers(&x) {
                continue;
            }
            // its time is up
            if matches!((ts, x.at("u").num()), (Some(t), Some(u)) if t > u) {
                self.st.hash("bg").del_key(&k);
                continue;
            }
            let kind = x.at("k");
            loose.push(match kind {
                k if !k.defined() || k.is("a") => {
                    live = true;
                    continue;
                }
                k if k.is("m") => "monitor",
                k if k.is("c") => "scheduled task",
                k if k.is("w") => "wake-up",
                _ => "background command",
            });
        }
        loose.sort_unstable();
        loose.dedup();
        (live, (!loose.is_empty()).then(|| loose.join(" or ")))
    }

    /// gsd::_team_notice: Claude Code's notices of this session's own teammates, alone in a text.
    pub(super) fn team_notice(t: &PStr) -> bool {
        if !super::has!(&t.b, "<teammate-message") {
            return false;
        }
        let lead = rx!(r"\A\s*Another Claude session sent a message:\s*");
        let r = super::cut_first(lead, t);
        let tail = rx!(r"\n\s*This came from another Claude session\b.*\z", "s");
        let r = super::cut_first(tail, &r);
        let notice = rx!(concat!(
            r#"<teammate-message\b[^>\n]*>\s*\{\s*"type"\s*:\s*"(?:idle_notification|shutdown_approved|"#,
            r#"teammate_terminated)"[^\n]*\s*</teammate-message>"#
        ));
        let (r, n) = super::replace(notice, &r, false, |_| PStr::ascii(""));
        n > 0 && !util::has_nonspace(&r)
    }

    /// The name a note of this plugin's own starts with, as pattern text.
    pub(super) fn quoted_brand(brand: &PStr) -> PStr {
        let mut b = Vec::new();
        for c in &brand.b {
            if c.is_ascii() && !c.is_ascii_alphanumeric() && *c != b'_' {
                b.push(b'\\');
            }
            b.push(*c);
        }
        cat!(PStr {
            b,
            utf8: brand.utf8
        })
    }
}
