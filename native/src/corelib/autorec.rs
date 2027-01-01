//! autorec: the one record of a session's automatic work, `<watch>/<sid>/auto.json`
//! (plugin/helper/lib/autorec.pm, whose header has the record's fields and the rules). Every change
//! goes through [`run`], under one lock; the mod only reads the file.
//!
//! The record stays a decoded JSON value, so a field this version does not know is kept. Times are
//! whole milliseconds and counts whole numbers, exact in a float; a number written as a text in the
//! record is read as Perl reads it.
//!
//! PostCompact's own step (postcompact::_go_on) calls [`run`] with `compacted`; `status` reads with
//! [`load`], [`in_hour`], [`days`] and [`lost_day`].

use super::{gsd, util};
use crate::jsonc::{self, Num, PStr, Val};
use crate::lock::{self, LockErr, Owner};
use crate::plat::fs::{self, Died};
use crate::timefmt;
use std::cell::RefCell;
use std::collections::HashMap;

const V: f64 = 2.0;
pub const HOUR: f64 = 3_600_000.0;
pub const DAY: f64 = 24.0 * HOUR;
/// @WAITS: the wait before each resume, by the resumes of the last day.
pub const WAITS: [f64; 3] = [900_000.0, HOUR, 4.0 * HOUR];
/// $OLD: work this far past its last look, of a process that is gone.
const OLD: f64 = HOUR;
/// $EARLY: how long what stands in for lost work waits.
const EARLY: f64 = 600_000.0;
/// $PROCS: the processes kept, the newest first.
const PROCS: usize = 12;
/// How much of a transcript `found` reads.
const TAIL: u64 = 8_000_000;

// ------------------------------------------------------------------ a Perl hash

static NULL: Val = Val::Null;

/// `$v->{k}`, undef for a missing one.
fn g<'a>(v: &'a Val, k: &str) -> &'a Val {
    v.get(k).unwrap_or(&NULL)
}

/// The slot of `$v->{k}`, made when missing; a value that is no hash becomes one.
fn at<'a>(v: &'a mut Val, k: &str) -> &'a mut Val {
    if !matches!(v, Val::Map(_) | Val::Obj(_)) {
        *v = Val::Map(Vec::new());
    }
    let (Val::Map(kv) | Val::Obj(kv)) = v else {
        unreachable!("a hash by now")
    };
    let i = kv.iter().position(|(n, _)| util::is(n, k));
    let i = i.unwrap_or_else(|| {
        kv.push((PStr::ascii(k), Val::Null));
        kv.len() - 1
    });
    &mut kv[i].1
}

fn set(v: &mut Val, k: &str, x: Val) {
    *at(v, k) = x;
}

fn delete(v: &mut Val, k: &str) {
    if let Val::Map(kv) = v {
        kv.retain(|(n, _)| !util::is(n, k));
    }
}

/// `$v->{k}` in a truth test.
fn on(v: &Val, k: &str) -> bool {
    util::truthy(v.get(k))
}

fn defined(v: &Val, k: &str) -> bool {
    *g(v, k) != Val::Null
}

/// `$v->{k}` as a number.
fn n(v: &Val, k: &str) -> f64 {
    util::number_of(v.get(k))
}

fn number(x: f64) -> Val {
    // every whole number a float holds exactly
    let whole = x.fract() == 0.0 && x.abs() < 9_007_199_254_740_992.0;
    Val::Num(if whole { Num::Iv(x as i64) } else { Num::Nv(x) })
}

fn flag(on: bool) -> Val {
    number(f64::from(u8::from(on)))
}

/// `"$v"`, empty for undef; a list or an object is a text no field of the record holds.
fn text(v: &Val) -> PStr {
    match v {
        Val::Null => PStr::ascii(""),
        v => util::scalar(v).unwrap_or_else(|| PStr::ascii("\0ref")),
    }
}

/// `$v->{k} eq LITERAL`
fn is(v: &Val, k: &str, lit: &str) -> bool {
    util::is(&text(g(v, k)), lit)
}

/// `$a->{k} eq $b->{j}`
fn eq(a: &Val, k: &str, b: &Val, j: &str) -> bool {
    util::eq(&text(g(a, k)), &text(g(b, j)))
}

fn list<'a>(v: &'a Val, k: &str) -> &'a [Val] {
    match g(v, k) {
        Val::Arr(l) => l,
        _ => &[],
    }
}

fn list_mut<'a>(v: &'a mut Val, k: &str) -> &'a mut Vec<Val> {
    let slot = at(v, k);
    if !matches!(slot, Val::Arr(_)) {
        *slot = Val::Arr(Vec::new());
    }
    match slot {
        Val::Arr(l) => l,
        _ => unreachable!("a list by now"),
    }
}

/// `{r => WORD}`
fn say(r: &str) -> Val {
    jsonc::map(vec![("r", jsonc::s(r))])
}

/// `{r => WORD, more}`
fn say_with(r: &str, more: Vec<(&str, Val)>) -> Val {
    let mut all = vec![("r", jsonc::s(r))];
    all.extend(more);
    jsonc::map(all)
}

type More = Vec<(&'static str, Val)>;

// ------------------------------------------------------------------ the file

/// autorec::fresh.
pub fn fresh() -> Val {
    let zero = || number(0.0);
    let none = || Val::Arr(Vec::new());
    jsonc::map(vec![
        ("v", number(V)),
        ("rev", zero()),
        ("gen", zero()),
        ("acted", zero()),
        ("actor", Val::Null),
        ("procs", none()),
        ("op", Val::Null),
        ("turn", Val::Null),
        ("halt", Val::Null),
        ("nonok", zero()),
        ("refills", none()),
        ("noted", zero()),
        ("sends", none()),
        ("floor", zero()),
        ("lost", zero()),
    ])
}

/// autorec::path.
pub fn path(dir: &[u8], sid: &[u8]) -> Vec<u8> {
    util::join(&[dir, b"/", sid, b"/auto.json"])
}

/// autorec::parse: the record, or None: cut, of another version, or not of the form apply needs.
pub fn parse(raw: &[u8]) -> Option<Val> {
    let r = jsonc::decode(raw).ok().filter(util::is_hash)?;
    if !util::is(&util::plain_at(&r, "v")?, "2") {
        return None;
    }
    for k in ["rev", "gen", "acted", "nonok", "noted", "floor", "lost"] {
        let t = util::plain_at(&r, k)?.b;
        if t.is_empty() || !t.iter().all(u8::is_ascii_digit) {
            return None;
        }
    }
    for k in ["sends", "procs", "refills"] {
        match g(&r, k) {
            Val::Arr(l) if l.iter().all(util::is_hash) => {}
            _ => return None,
        }
    }
    for k in ["actor", "op", "turn", "halt"] {
        let v = r.get(k)?;
        if *v != Val::Null && !util::is_hash(v) {
            return None;
        }
    }
    let dialogs = |p: &Val| matches!(g(p, "dialogs"), Val::Arr(_));
    if !list(&r, "procs").iter().all(dialogs) {
        return None;
    }
    let op = g(&r, "op");
    let one = |k: &str, words: &[&str]| words.iter().any(|w| is(op, k, w));
    let ok = *op == Val::Null
        || one("state", &["pending", "reserved", "sending"])
            && one("kind", &["continue", "digest", "resume"]);
    ok.then_some(r)
}

/// autorec::load: the record, and whether it stands in for one that cannot be used.
pub fn load(path: &[u8], now: f64) -> (Val, bool) {
    let raw = fs::read_file(path, None);
    if raw.is_none() && !fs::path(path).exists() {
        return (fresh(), false);
    }
    if let Some(r) = raw.as_deref().and_then(parse) {
        return (r, false);
    }
    // above every count and generation a load may hold; one continue comes once the hour has room
    let count = (now / 1000.0).trunc();
    let was = raw.and_then(|t| jsonc::decode(&t).ok());
    let idle = was
        .is_some_and(|j| util::is_hash(&j) && !["op", "halt", "noted"].iter().any(|k| on(&j, k)));
    let mut r = fresh();
    set(&mut r, "rev", number(count));
    set(&mut r, "gen", number(count));
    set(&mut r, "lost", number(now));
    set(&mut r, "noted", number(if idle { 0.0 } else { now }));
    (r, true)
}

/// autorec::locked: `f` under the record's lock: the system's lock alone, which ends with its
/// holder. A file system without one takes lock::with, with its owner record.
fn locked<T>(path: &[u8], sid: &[u8], f: impl FnOnce() -> T) -> Result<T, Died> {
    const WAIT_MS: u64 = 1500;
    let t0 = timefmt::clock_ms();
    fs::mkdir_p(&fs::dirname(path))?;
    loop {
        let file = lock::open_rw(path).map_err(|e| Died::at("lock open", path, &e))?;
        match lock::os_lock(&file, false) {
            lock::Os::Locked if lock::named(&file, path) != Some(false) => {
                let out = f();
                drop(file);
                return Ok(out);
            }
            lock::Os::Locked | lock::Os::Busy => {}
            lock::Os::Unsupported => {
                drop(file);
                let owner = Owner {
                    sid: sid.to_vec(),
                    actor: b"auto".to_vec(),
                };
                return lock::with(path, &owner, WAIT_MS, |_| {}, f).map_err(|e| match e {
                    LockErr::Timeout => Died::from("lock-timeout".to_string()),
                    LockErr::Open(e) | LockErr::Write(e) => e,
                });
            }
        }
        drop(file);
        if timefmt::clock_ms() - t0 > WAIT_MS as i64 {
            return Err(Died::from("lock-timeout".to_string()));
        }
        timefmt::sleep_ms(5);
    }
}

/// What the rules ask of the machine.
pub trait Host {
    /// autorec::_alive: the process of an entry runs.
    fn alive(&self, who: &Val) -> bool;
    /// The same with proof: where `alive` is true only because nobody can tell (Windows, [`may_run`]), this
    /// is not. What is an hour overdue goes out by itself for no process that may long be gone.
    fn proven(&self, who: &Val) -> bool {
        self.alive(who)
    }
    /// autorec::_found: when the prompt that names this operation went into the session, in ms (1:
    /// it is there without a time), or 0: it is not in it.
    fn found(&self, id: &PStr) -> f64;
}

/// A process's id and start time, and whether it runs.
type Seen = HashMap<(Vec<u8>, Vec<u8>), bool>;

/// This machine, for one session.
struct Machine<'a> {
    sid: &'a [u8],
    seen: RefCell<Seen>,
}

/// Whether the process of an entry may run. On Windows an entry does not say which kind of pid it holds (the
/// mod passes on what a helper told it, and the Perl helper may tell an MSYS pid), so it is not `placed`
/// (corelib::sessions) and never counts as ended.
fn may_run((pid, start): &(Vec<u8>, Vec<u8>), placed: bool) -> bool {
    !placed || lock::alive(pid, Some(&String::from_utf8_lossy(start)))
}

impl Host for Machine<'_> {
    fn alive(&self, who: &Val) -> bool {
        let (pid, start) = (text(g(who, "pid")).b, text(g(who, "start")).b);
        if pid.is_empty() {
            return false;
        }
        let key = (pid, start);
        if let Some(known) = self.seen.borrow().get(&key) {
            return *known;
        }
        let alive = may_run(&key, super::sessions::placed(who));
        self.seen.borrow_mut().insert(key, alive);
        alive
    }

    fn proven(&self, who: &Val) -> bool {
        if super::sessions::placed(who) {
            return self.alive(who);
        }
        let (pid, start) = (text(g(who, "pid")).b, text(g(who, "start")).b);
        lock::alive_verified(&pid, &String::from_utf8_lossy(&start))
    }

    fn found(&self, id: &PStr) -> f64 {
        let Some(p) = gsd::transcript_path(Some(self.sid), None, &[]) else {
            return 0.0;
        };
        util::read_tail(&p, TAIL).map_or(0.0, |t| found_in(&t, &id.b))
    }
}

/// The first line that starts with `{` and holds `"type":"user"` with `[id]` after it: its
/// `timestamp` in ms, 1 without one; 0 for no such line.
fn found_in(tail: &[u8], id: &[u8]) -> f64 {
    let find = |hay: &[u8], what: &[u8]| hay.windows(what.len()).position(|w| w == what);
    let id = util::join(&[b"[", id, b"]"]);
    let user = b"\"type\":\"user\"";
    let names = |l: &&[u8]| {
        let Some(body) = l.strip_prefix(b"{") else {
            return false;
        };
        find(body, user).is_some_and(|i| find(&body[i + user.len()..], &id).is_some())
    };
    let Some(mut line) = tail.split(|c| *c == b'\n').find(names) else {
        return 0.0;
    };
    let key = b"\"timestamp\":\"";
    while let Some(i) = find(line, key) {
        line = &line[i + key.len()..];
        let end = line.iter().position(|c| *c == b'"').unwrap_or(0);
        if (1..=40).contains(&end) {
            let stamp = std::str::from_utf8(&line[..end]).ok();
            let at = stamp.and_then(timefmt::parse_iso);
            return at.map_or(1.0, |t| (t * 1000.0).trunc());
        }
    }
    1.0
}

/// autorec::run: one step on the session's record: the reply with the record as it is now under
/// `rec`; `halted`: the reason of a pause this step started or changed, `lifted`: of one it ended,
/// `lost`: the record is a new one.
pub fn run(dir: &[u8], sid: &[u8], verb: &str, o: &Val) -> Result<Val, Died> {
    let file = path(dir, sid);
    let own = util::join(&[dir, b"/", sid]);
    let host = Machine {
        sid,
        seen: RefCell::default(),
    };
    locked(&util::join(&[&own, b"/auto.lock"]), sid, || {
        let (mut rec, lost) = load(&file, n(o, "now"));
        let before = jsonc::encode_bytes(&rec);
        let mut reply = step(&mut rec, verb, o, &host)?;
        if lost || jsonc::encode_bytes(&rec) != before {
            if lost {
                let bad = util::join(&[&file, b".bad"]);
                let _ = fs::rename(&fs::path(&file), &fs::path(&bad));
            }
            let rev = n(&rec, "rev") + 1.0;
            set(&mut rec, "rev", number(rev));
            // a person's prompt waits for `interrupt`: the others clean up
            if verb != "interrupt" {
                sweep(&own);
            }
            let mut line = jsonc::encode_bytes(&rec);
            line.push(b'\n');
            util::write_atomic(&file, &line, 0o600)?;
        }
        if lost {
            set(&mut reply, "lost", number(1.0));
        }
        set(&mut reply, "rec", rec);
        Ok(reply)
    })?
}

/// autorec::_sweep: what a write that was cut off left behind, more than a minute old.
fn sweep(dir: &[u8]) {
    let now = std::time::SystemTime::now();
    let old = |p: &std::path::Path| {
        let m = std::fs::metadata(p).and_then(|m| m.modified()).ok()?;
        now.duration_since(m).ok()
    };
    for f in util::list_dir(dir) {
        let p = fs::path(&util::join(&[dir, b"/", &f]));
        if f.starts_with(b"auto.json.tmp") && old(&p).is_some_and(|d| d.as_secs() > 60) {
            let _ = std::fs::remove_file(&p);
        }
    }
}

/// autorec::step.
fn step(rec: &mut Val, verb: &str, o: &Val, h: &dyn Host) -> Result<Val, Died> {
    let reason = |r: &Val| text(g(g(r, "halt"), "reason"));
    let was = reason(rec);
    let mut bad = None;
    let mut reply = apply(rec, verb, o, h, &mut bad);
    if let Some(why) = bad {
        return Err(why);
    }
    let is = reason(rec);
    if !is.b.is_empty() && !util::eq(&is, &was) {
        let why = g(g(rec, "halt"), "reason").clone();
        set(&mut reply, "halted", why);
    }
    if !was.b.is_empty() && is.b.is_empty() {
        set(&mut reply, "lifted", Val::Str(was));
    }
    Ok(reply)
}

// ------------------------------------------------------------------ the rules

/// autorec::apply: the record changed in place, and the answer. `o`: load, pid, start, born (who
/// asks), now, max (continues an hour), rnd (8 hex) and the verb's own. `bad`: why the call ends here
/// with nothing written.
fn apply(r: &mut Val, verb: &str, o: &Val, h: &dyn Host, bad: &mut Option<Died>) -> Val {
    let now = n(o, "now");
    let max = n(o, "max");
    let of = |k: &'static str| (k, g(o, k).clone());
    let me = jsonc::map(vec![of("load"), of("pid"), of("start"), of("born")]);
    if verb == "compacted" {
        return compacted(r, o, now);
    }
    list_mut(r, "sends").retain(|s| on(s, "open") || now - n(s, "at") < DAY + HOUR);
    let leaves = verb == "interrupt" && (is(o, "how", "clear") || is(o, "how", "exit"));
    let p = seat(r, &me, now, leaves);
    // the actor is this process, and this its newest load
    let mine = p && on(r, "actor") && same(g(r, "actor"), &me);
    if mine {
        set(r, "actor", me.clone());
    }
    if verb == "interrupt" {
        return interrupt(r, o, &me, p, mine);
    }
    if verb == "sent" {
        // what became of one that was handed over
        let found = |s: &Val| on(s, "open") && eq(s, "id", o, "id");
        let Some(i) = list(r, "sends").iter().position(found) else {
            return say("stale");
        };
        if on(o, "unsure") {
            set(at(&mut list_mut(r, "sends")[i], "by"), "load", jsonc::s(""));
        } else {
            settled(r, o, i, g(o, "at").clone(), on(o, "refused"));
        }
        return say("ok");
    }
    if !p {
        return say("other");
    }
    // who is gone has nothing open any more
    list_mut(r, "procs").retain(|x| same(x, &me) || h.alive(x));
    if verb == "open" {
        return opened(r, o, &me, mine, h, bad);
    }
    let more = if mine { recover(r, o, h) } else { More::new() };
    if mine && n(r, "lost") == now {
        owed(r, o);
    }
    if verb == "there" {
        return there_step(r, o, &me, mine, h);
    }
    if verb == "done" {
        return done(r, o, &me, mine, more);
    }
    if !mine {
        return say("other");
    }
    let has_op = on(r, "op");
    let same_op = has_op && defined(o, "id") && eq(g(r, "op"), "id", o, "id");
    let state = |r: &Val, w: &str| is(g(r, "op"), "state", w);
    // an operation this load has under way, by the token of its place
    let by = same_op
        && on(g(r, "op"), "by")
        && eq(g(r, "op"), "by", &me, "load")
        && defined(g(r, "op"), "token")
        && eq(g(r, "op"), "token", o, "token");

    match verb {
        "lift" => {
            // told late, it ends no pause that began after the message
            if !on(r, "halt") || n(g(r, "halt"), "since") > n(o, "at") {
                return say("none");
            }
            set(r, "nonok", number(0.0));
            set(r, "refills", Val::Arr(Vec::new()));
            cancel(r);
            set(r, "halt", Val::Null);
            set(r, "floor", number(now));
            say("ok")
        }
        "turn" => {
            if defined(o, "calls") || on(o, "note") {
                let t = runs(r);
                if defined(o, "calls") {
                    set(t, "calls", g(o, "calls").clone());
                }
                if on(o, "note") {
                    set(t, "note", number(1.0));
                }
                return say("ok");
            }
            let turn = jsonc::map(vec![
                of("kind"),
                of("why"),
                ("calls", Val::Null),
                ("note", number(0.0)),
                ("id", g(o, "turn").clone()),
                ("led", flag(on(o, "led"))),
            ]);
            set(r, "turn", turn);
            if let Some(last) = list_mut(r, "refills").last_mut()
                && !defined(last, "refilled")
            {
                let turns = n(last, "turns") + 1.0;
                set(last, "turns", number(turns));
            }
            // a waiting continue gives way to any turn that is no automatic one's; a pause's end waits
            let led = is(o, "kind", "person") || is(o, "kind", "other");
            if has_op && led && !state(r, "sending") {
                if is(g(r, "op"), "kind", "resume") {
                    waiting(at(r, "op"));
                } else {
                    cancel(r);
                }
            }
            say_with("ok", more)
        }
        "seen" => {
            if !same_op {
                return say_with("stale", more);
            }
            set(at(r, "op"), "seen", number(now));
            say_with("ok", more)
        }
        "settle" => {
            // nothing is left to do: what waited is over, and its pause with it
            let ours = same_op || (on(o, "early") && on(g(r, "op"), "early"));
            if !has_op || !state(r, "pending") || !ours {
                return say("stale");
            }
            let resume = is(g(r, "op"), "kind", "resume");
            cancel(r);
            if resume {
                ended(r);
            }
            say("ok")
        }
        "pend" => {
            if n(o, "gen") != n(r, "gen") {
                return say("stale");
            }
            if on(r, "halt") {
                return say("halted");
            }
            // one that waits already is not given up for a compaction that may still fail
            let kept = on(o, "early") && !on(g(r, "op"), "early") && !same_op;
            if has_op && (!state(r, "pending") || kept) || booked(r, o) {
                return say("taken");
            }
            // a full hour is the same pause however it is found (`early`: it is asked after)
            if !on(o, "early") && !lost_hour(r, now) && room(r, now, max) > now {
                let a = jsonc::map(vec![("reason", jsonc::s("cap")), of("left")]);
                return begin_pause(r, &a, o);
            }
            let op = newop(
                r,
                o,
                vec![
                    of("kind"),
                    of("id"),
                    of("after"),
                    of("due"),
                    of("left"),
                    of("early"),
                    of("asks"),
                ],
            );
            set(r, "op", op);
            say("ok")
        }
        "reserve" => reserve(r, o, &me, same_op, more, h),
        "authorise" => {
            if is(o, "kind", "handoff") {
                if n(o, "gen") != n(r, "gen") {
                    return say("stale");
                }
                if has_op && !state(r, "pending") || booked(r, o) {
                    return say("taken");
                }
                if elsewhere(r, &me) || held(r) {
                    return say("open");
                }
                let send = jsonc::map(vec![
                    of("id"),
                    ("kind", jsonc::s("handoff")),
                    ("at", number(now)),
                    ("day", number(0.0)),
                    ("open", number(1.0)),
                    ("by", me),
                    of("why"),
                    ("led", flag(on(o, "led"))),
                ]);
                list_mut(r, "sends").push(send);
                return say("ok");
            }
            let gen_now = n(r, "gen");
            let ok = by
                && state(r, "reserved")
                && n(g(r, "op"), "gen") == gen_now
                && n(o, "gen") == gen_now;
            if !ok {
                return say("stale");
            }
            if elsewhere(r, &me) {
                waiting(at(r, "op"));
                return say("open");
            }
            let op = at(r, "op");
            set(op, "state", jsonc::s("sending"));
            set(op, "at", number(now));
            let send = jsonc::map(vec![
                ("id", g(op, "id").clone()),
                ("kind", g(op, "kind").clone()),
                ("at", number(now)),
                ("day", flag(counts_for_day(op))),
                ("open", number(1.0)),
                ("by", me),
            ]);
            list_mut(r, "sends").push(send);
            say("ok")
        }
        "unsent" => {
            // this load's own last look said no, so nothing was handed over: the place is free again
            if !by || state(r, "pending") {
                return say("stale");
            }
            list_mut(r, "sends").retain(|s| !(on(s, "open") && eq(s, "id", o, "id")));
            if on(o, "drop") && !is(g(r, "op"), "kind", "resume") {
                cancel(r);
            } else {
                waiting(at(r, "op"));
            }
            say("ok")
        }
        "pause" => begin_pause(r, o, o),
        "cycle" => {
            // the one last cycle of a pause: its handoff turn, and the compaction after it
            if !on(r, "halt") {
                return say("none");
            }
            if on(g(r, "halt"), "cycle") {
                return say("used");
            }
            set(at(r, "halt"), "cycle", number(1.0));
            say("ok")
        }
        _ => evidence(r, o),
    }
}

/// The compaction this continue follows has ended (the PostCompact hook): the load that asked for it
/// may not see that, nor what its summary leaves to do (`finished`, `free`, `user`).
fn compacted(r: &mut Val, o: &Val, now: f64) -> Val {
    let op = g(r, "op");
    if !util::truthy(Some(op)) || !eq(op, "id", o, "id") || !is(op, "state", "pending") {
        return say("stale");
    }
    let asks = n(op, "asks");
    let left = if on(o, "finished") {
        jsonc::s("finished")
    } else if (asks == 1.0 || (asks == 2.0 && on(o, "user"))) && !on(o, "free") {
        jsonc::s("asks-user")
    } else {
        Val::Null
    };
    let op = at(r, "op");
    if n(op, "due") > now {
        set(op, "due", number(now));
        set(op, "seen", number(now));
    }
    set(op, "early", number(0.0));
    set(op, "left", left);
    say("ok")
}

/// The `there` step: what a person has open in this process, and an answer they gave to a dialog.
fn there_step(r: &mut Val, o: &Val, me: &Val, mine: bool, h: &dyn Host) -> Val {
    there(own(r, me), g(o, "there"));
    let answered = on(o, "answered");
    let later = answered && late(r, me, n(o, "answered"));
    if answered {
        used(own(r, me), g(o, "answered"));
    }
    if answered && !mine && !later {
        // a turn that runs where the person was before has the result in view
        let turn = g(r, "turn");
        let runs_there = util::truthy(Some(turn)) && !is(turn, "kind", "handoff");
        if runs_there && h.alive(g(r, "actor")) {
            set(r, "noted", number(0.0));
        }
        takes(r, me, true);
        if on(o, "runs") {
            runs(r);
        }
        return say("took");
    }
    if mine
        && on(r, "op")
        && let Some(left) = o.get("left")
    {
        set(at(r, "op"), "left", left.clone());
    }
    say(if mine { "ok" } else { "other" })
}

/// The main turn ended. What it was told of, or left undone by a handoff turn, is written down in the
/// same step, so no reload from here on loses it.
fn done(r: &mut Val, o: &Val, me: &Val, mine: bool, more: More) -> Val {
    let now = n(o, "now");
    let p = own(r, me);
    set(p, "turn", number(0.0));
    there(p, g(o, "there"));
    if !mine {
        return say("other");
    }
    let t = std::mem::replace(at(r, "turn"), Val::Null);
    let ran = util::truthy(Some(&t));
    let handoff = ran && is(&t, "kind", "handoff");
    if on(o, "answer") && !handoff {
        set(r, "noted", number(0.0));
    }
    let led = ran && on(&t, "led") || on(o, "led");
    let resume_waits = {
        let op = g(r, "op");
        util::truthy(Some(op)) && is(op, "kind", "resume") && !is(op, "state", "sending")
    };
    if led && !on(o, "closes") && !on(r, "noted") && on(r, "halt") && resume_waits {
        // the pause was told after the person's act, though it began before it: nothing resumes over them
        cancel(r);
        set(at(r, "halt"), "held", number(1.0));
    }
    let told = on(&t, "note") || (handoff && is(&t, "why", "precompact"));
    let goes =
        ran && ((handoff && n(r, "noted") > n(r, "acted")) || (told && (!led || on(o, "closes"))));
    if goes
        && on(o, "answer")
        && n(o, "gen") == n(r, "gen")
        && !on(r, "halt")
        && !on(r, "op")
        && n(o, "max") > 0.0
    {
        let id = util::cat(&[&PStr::ascii("o-"), &text(g(o, "rnd"))]);
        let op = newop(
            r,
            o,
            vec![
                ("kind", jsonc::s("continue")),
                ("id", Val::Str(id)),
                ("after", jsonc::s("handoff")),
                ("due", number(now + EARLY)),
                ("left", g(o, "left").clone()),
                ("early", number(1.0)),
            ],
        );
        set(r, "op", op);
    }
    let mut all = vec![("turn", t)];
    all.extend(more);
    say_with("ok", all)
}

/// A place in the hour for what goes out next.
fn reserve(r: &mut Val, o: &Val, me: &Val, same_op: bool, more: More, h: &dyn Host) -> Val {
    let (now, max) = (n(o, "now"), n(o, "max"));
    if n(o, "gen") != n(r, "gen") {
        return say_with("stale", more);
    }
    let state = |w: &str| is(g(r, "op"), "state", w);
    let under_way = on(r, "op") && !state("pending") && !(same_op && state("reserved"));
    if booked(r, o) || under_way {
        return say_with("taken", more);
    }
    if !same_op && is(o, "kind", "resume") {
        return say("stale");
    }
    if on(r, "halt") && !(same_op && is(g(r, "op"), "kind", "resume")) {
        return say("halted");
    }
    let before = g(g(r, "op"), "of");
    if same_op && *before != Val::Null && h.found(&text(before)) != 0.0 {
        // the try before this one went out after all: no second one
        let resume = is(g(r, "op"), "kind", "resume");
        cancel(r);
        if resume {
            ended(r);
        }
        return say("taken");
    }
    let mut op = if same_op {
        g(r, "op").clone()
    } else {
        let of = |k: &'static str| (k, g(o, k).clone());
        let own = vec![of("kind"), of("id"), of("after"), ("due", number(now))];
        newop(r, o, own)
    };
    waiting(&mut op);
    // asked for before its time (`early`): it is due now, for a load that takes over too
    if n(&op, "due") > now {
        set(&mut op, "due", number(now));
    }
    if same_op {
        set(r, "op", op.clone());
    }
    let wait_until = |r: &mut Val, mut op: Val, t: f64| {
        set(&mut op, "due", number(t));
        set(&mut op, "seen", number(t));
        set(r, "op", op);
        say_with("cap", vec![("due", number(t))])
    };
    let day = counts_for_day(&op);
    if day && days(r, now) >= WAITS.len() {
        if let Some(later) = due(r, now, max) {
            return wait_until(r, op, later);
        }
        cancel(r);
        if on(r, "halt") {
            set(at(r, "halt"), "spent", number(1.0));
        }
        return say("spent");
    }
    let free = room(r, now, max);
    if free > now {
        // a digest is no work: it is not asked again, so it starts no pause either
        if is(&op, "kind", "digest") {
            return say_with("cap", vec![("due", number(free))]);
        }
        if day || lost_hour(r, now) {
            return wait_until(r, op, free);
        }
        let left = g(&op, "left").clone();
        let a = jsonc::map(vec![("reason", jsonc::s("cap")), ("left", left)]);
        return begin_pause(r, &a, o);
    }
    set(r, "op", op);
    if elsewhere(r, me) || held(r) {
        return say("open");
    }
    let op = at(r, "op");
    set(op, "state", jsonc::s("reserved"));
    set(op, "token", g(o, "rnd").clone());
    set(op, "by", g(me, "load").clone());
    set(op, "at", number(now));
    say_with("ok", vec![("token", g(o, "rnd").clone())])
}

/// What speaks for the next pause, and a background result that was noted.
fn evidence(r: &mut Val, o: &Val) -> Val {
    let (now, max) = (n(o, "now"), n(o, "max"));
    let pause = |r: &mut Val, why: &str| {
        let a = jsonc::map(vec![
            ("reason", jsonc::s(why)),
            ("gen", g(o, "gen").clone()),
        ]);
        begin_pause(r, &a, o)
    };
    if on(o, "noted") {
        if !on(r, "noted") {
            set(r, "noted", number(now));
        }
        let h = g(r, "halt");
        let resumes = util::truthy(Some(h))
            && on(h, "held")
            && !on(h, "spent")
            && !on(r, "op")
            && n(h, "since") > n(r, "acted")
            && max > 0.0;
        if resumes {
            // the pause had no resume since the person led the turn before it, but this is work all the same
            set(at(r, "halt"), "held", number(0.0));
            let due = due(r, now, max).map_or(Val::Null, number);
            let own = vec![
                ("kind", jsonc::s("resume")),
                ("after", jsonc::s("pause")),
                ("due", due),
            ];
            let op = newop(r, o, own);
            set(r, "op", op);
        }
    }
    if defined(o, "verdict") {
        let nonok = if on(o, "verdict") {
            0.0
        } else {
            n(r, "nonok") + 1.0
        };
        set(r, "nonok", number(nonok));
        if nonok >= 2.0 {
            return pause(r, "2-nonok");
        }
    }
    if on(o, "compacted") {
        let f = list_mut(r, "refills");
        f.push(jsonc::map(vec![
            ("turns", number(0.0)),
            ("refilled", Val::Null),
        ]));
        f.drain(..f.len().saturating_sub(2));
    }
    if defined(o, "target") {
        if let Some(last) = list_mut(r, "refills").last_mut()
            && !defined(last, "refilled")
        {
            let turns = n(last, "turns");
            if turns >= 3.0 {
                set(last, "refilled", number(0.0));
            } else if turns >= 1.0 && on(o, "target") {
                set(last, "refilled", number(1.0));
            }
        }
        if looped(r) && (!on(r, "halt") || is(g(r, "halt"), "reason", "cap")) {
            return pause(r, "thrash");
        }
    }
    say("ok")
}

/// The entry of the process that asks. (`seat` made or found it, and no step before its use drops it.)
fn own<'a>(r: &'a mut Val, me: &Val) -> &'a mut Val {
    let procs = list_mut(r, "procs");
    let i = procs.iter().position(|x| same(x, me)).unwrap_or_else(|| {
        procs.push(me.clone());
        procs.len() - 1
    });
    &mut procs[i]
}

/// autorec::seat: whether the process that asks has an entry, of its newest load; none for an older
/// load of it that comes back. The first process of a new record acts for the session.
fn seat(r: &mut Val, me: &Val, now: f64, leaves: bool) -> bool {
    if let Some(p) = list_mut(r, "procs").iter_mut().find(|p| same(p, me)) {
        if !eq(p, "load", me, "load") && n(me, "born") < n(p, "born") {
            return false;
        }
        for k in ["load", "pid", "start", "born"] {
            set(p, k, g(me, k).clone());
        }
        return true;
    }
    if leaves {
        return false;
    }
    let mut p = me.clone();
    for k in ["at", "opened", "turn", "draft"] {
        set(&mut p, k, number(0.0));
    }
    set(&mut p, "dialogs", Val::Arr(Vec::new()));
    let procs = list_mut(r, "procs");
    procs.insert(0, p);
    procs.truncate(PROCS);
    // (so does the first to ask after a record was lost)
    if !on(r, "actor") && (!on(r, "rev") || n(r, "lost") == now) {
        set(r, "actor", me.clone());
    }
    true
}

/// autorec::interrupt: a person's message, Esc, or the end of the conversation in this process.
fn interrupt(r: &mut Val, o: &Val, me: &Val, p: bool, mine: bool) -> Val {
    let raise = |r: &mut Val| {
        let gen_next = n(r, "gen") + 1.0;
        set(r, "gen", number(gen_next));
    };
    if is(o, "how", "clear") || is(o, "how", "exit") {
        list_mut(r, "procs").retain(|x| !same(x, me));
        // another process's work is not over, nor that of a newer load of this one
        let actor = g(r, "actor");
        let acts = util::truthy(Some(actor)) && same(actor, me);
        if !acts || n(me, "born") < n(actor, "born") {
            return say("other");
        }
        raise(r);
        cancel(r);
        for k in ["actor", "turn", "halt"] {
            set(r, k, Val::Null);
        }
        set(r, "nonok", number(0.0));
        set(r, "refills", Val::Arr(Vec::new()));
        set(r, "noted", number(0.0));
        return say("ok");
    }
    let message = is(o, "how", "message");
    // told late, after what a person did later in another process
    if n(r, "acted") > n(o, "at") && !mine {
        if p && message {
            set(own(r, me), "turn", number(1.0));
        }
        return say("late");
    }
    if n(r, "acted") < n(o, "at") {
        set(r, "acted", g(o, "at").clone());
    }
    raise(r);
    cancel(r);
    if on(r, "halt") {
        set(at(r, "halt"), "held", number(1.0));
    }
    let later = late(r, me, n(o, "at"));
    if p {
        let e = own(r, me);
        set(e, "turn", flag(message));
        if message {
            set(e, "draft", number(0.0));
        }
        used(e, g(o, "at"));
        // they opened the session elsewhere since: what waited is void all the same, but that place acts
        if later {
            return say("late");
        }
        if !mine {
            set(r, "turn", Val::Null);
        }
        // their Esc ends the running turn: nothing goes on after it
        if on(r, "turn") && is(o, "how", "esc") {
            set(at(r, "turn"), "led", number(1.0));
        }
        if on(o, "runs") {
            // it joined the running turn: they lead it from here on
            let t = runs(r);
            set(t, "led", number(1.0));
            if is(t, "kind", "handoff") {
                set(t, "kind", jsonc::s("person"));
            }
        }
        set(r, "actor", me.clone());
    }
    say("ok")
}

/// autorec::runs: a main turn runs in the acting process, whatever the record knew of it.
fn runs(r: &mut Val) -> &mut Val {
    if !defined(r, "turn") {
        let turn = jsonc::map(vec![
            ("kind", jsonc::s("other")),
            ("why", Val::Null),
            ("calls", Val::Null),
            ("note", number(0.0)),
            ("id", Val::Null),
            ("led", number(0.0)),
        ]);
        set(r, "turn", turn);
    }
    at(r, "turn")
}

/// autorec::opened: a load begins. One that said so before had its plugin reloaded. Any other process
/// is where the person opened the session: it acts from now on, unless a turn runs in the one that acts.
fn opened(r: &mut Val, o: &Val, me: &Val, mine: bool, h: &dyn Host, bad: &mut Option<Died>) -> Val {
    let now = n(o, "now");
    let import = g(o, "import");
    if util::truthy(Some(import)) && list(r, "sends").is_empty() && !on(r, "halt") && mine {
        // Perl dies on such a one, and takes nothing for an empty list
        let odd = |v: &Val, ok: bool| util::truthy(Some(v)) && !ok;
        let (stamps, halt) = (g(import, "stamps"), g(import, "halt"));
        if !util::is_hash(import)
            || odd(stamps, matches!(stamps, Val::Arr(_)))
            || odd(halt, util::is_hash(halt))
        {
            *bad = Some(Died::from("auto: the import is damaged".to_string()));
            return Val::Null;
        }
        for s in list(import, "stamps") {
            let id = util::cat(&[&PStr::ascii("old-"), &text(s)]);
            let send = jsonc::map(vec![
                ("id", Val::Str(id)),
                ("kind", jsonc::s("continue")),
                ("at", number(util::number_of(Some(s)))),
                ("day", number(0.0)),
                ("open", number(0.0)),
            ]);
            list_mut(r, "sends").push(send);
        }
        if on(import, "halt") {
            begin_pause(r, g(import, "halt"), o);
        }
    }
    let p = own(r, me);
    if on(p, "opened") {
        let of = |k: &'static str| (k, g(p, k).clone());
        let there = jsonc::map(vec![of("turn"), of("dialogs"), of("draft")]);
        if !mine {
            return say_with("other", vec![("there", there)]);
        }
        let more = recover(r, o, h);
        owed(r, o);
        let mut all = vec![("there", there), ("turn", g(r, "turn").clone())];
        all.extend(more);
        return say_with("mine", all);
    }
    set(p, "opened", number(1.0));
    let later = late(r, me, n(o, "at"));
    used(own(r, me), g(o, "at"));
    // told late, after what the person did in the process that acts
    if later {
        return say("other");
    }
    let lives = on(r, "actor") && !mine && h.alive(g(r, "actor"));
    let proven = lives && h.proven(g(r, "actor"));
    // a handoff prompt that Claude Code still holds there (a menu is open) is the turn that comes next
    let holds = |s: &Val| {
        let by = g(s, "by");
        on(s, "open") && is(s, "kind", "handoff") && !is(by, "load", "") && same(by, g(r, "actor"))
    };
    if lives && (on(r, "turn") || list(r, "sends").iter().any(holds)) {
        return say("other");
    }
    if !mine {
        takes(r, me, false);
    }
    let more = recover(r, o, h);
    if !mine && !proven {
        // the session was closed: what is long past there does not start by itself now
        if now - n(r, "noted") > OLD {
            set(r, "noted", number(0.0));
        }
        let op = g(r, "op");
        let last = n(op, "due").max(n(op, "seen"));
        if util::truthy(Some(op)) && is(op, "state", "pending") && now - last > OLD {
            cancel(r);
            if on(r, "halt") {
                ended(r);
            }
            return say_with("old", more);
        }
    }
    owed(r, o);
    say_with("ok", more)
}

/// autorec::takes: this process acts for the session from now on. What waits goes along, but with
/// `void` (the person answered a dialog here) only the pause does.
fn takes(r: &mut Val, me: &Val, void: bool) {
    let next = number(n(r, "gen") + 1.0);
    set(r, "gen", next.clone());
    set(r, "actor", me.clone());
    set(r, "turn", Val::Null);
    if !defined(r, "op") {
        return;
    }
    let op = at(r, "op");
    if void && !is(op, "kind", "resume") {
        cancel(r);
    } else if !is(op, "state", "sending") {
        waiting(op);
        set(op, "gen", next);
    }
}

/// autorec::owed: a background result that no turn has acted on, and nothing under way for it: a
/// continue.
fn owed(r: &mut Val, o: &Val) {
    let (now, max) = (n(o, "now"), n(o, "max"));
    let busy = ["op", "halt", "turn"].iter().any(|k| on(r, k));
    if !on(r, "noted") || n(r, "noted") <= n(r, "acted") || busy || max <= 0.0 {
        return;
    }
    let own = vec![
        ("kind", jsonc::s("continue")),
        ("after", jsonc::s("handoff")),
        ("due", number(room(r, now, max))),
    ];
    let op = newop(r, o, own);
    set(r, "op", op);
}

/// autorec::there: told only by a load that opened the session.
fn there(p: &mut Val, x: &Val) {
    if !util::truthy(Some(x)) {
        return;
    }
    set(p, "opened", number(1.0));
    set(p, "turn", flag(on(x, "turn")));
    set(p, "dialogs", g(x, "dialogs").clone());
    set(p, "draft", flag(on(x, "draft")));
}

/// autorec::used: the person used this process at that time.
fn used(p: &mut Val, t: &Val) {
    if n(p, "at") < util::number_of(Some(t)) {
        set(p, "at", t.clone());
    }
}

/// autorec::late: whether they used the acting process, which is another, after that time.
fn late(r: &Val, me: &Val, t: f64) -> bool {
    let actor = g(r, "actor");
    let acts = |x: &Val| same(x, actor) && !same(x, me) && n(x, "at") > t;
    util::truthy(Some(actor)) && list(r, "procs").iter().any(acts)
}

/// autorec::booked, of `o`'s id.
fn booked(r: &Val, o: &Val) -> bool {
    list(r, "sends").iter().any(|s| eq(s, "id", o, "id"))
}

/// autorec::recover: what was handed to Claude Code, and what became of it was not said: its prompt
/// is in the transcript, so it went in; or the process that took it is gone and it never will. A
/// place of an earlier load is free again.
fn recover(r: &mut Val, o: &Val, h: &dyn Host) -> More {
    let (mut went, mut digest) = (Vec::new(), Vec::new());
    let open = |s: &Val| on(s, "open") && !eq(g(s, "by"), "load", o, "load");
    let sends = list(r, "sends").iter().enumerate();
    let open: Vec<usize> = sends.filter(|(_, s)| open(s)).map(|(i, _)| i).collect();
    for i in open {
        let s = list(r, "sends")[i].clone();
        let by = g(&s, "by");
        let t = h.found(&text(g(&s, "id")));
        let gone = t == 0.0;
        if gone {
            let wait = if is(by, "pid", "") {
                n(o, "now") - n(&s, "at") < DAY
            } else {
                same(by, o) || h.alive(by)
            };
            if wait {
                continue;
            }
        } else {
            let op = g(r, "op");
            let ours = util::truthy(Some(op)) && eq(op, "id", &s, "id");
            let after = if ours {
                g(op, "after").clone()
            } else {
                Val::Null
            };
            went.push(jsonc::map(vec![
                ("id", g(&s, "id").clone()),
                ("kind", g(&s, "kind").clone()),
                ("after", after),
            ]));
        }
        if gone && is(&s, "kind", "digest") {
            digest.push(g(&s, "id").clone());
        }
        let when = if t > n(&s, "at") {
            number(t)
        } else {
            g(&s, "at").clone()
        };
        settled(r, o, i, when, gone);
    }
    let op = g(r, "op");
    if util::truthy(Some(op)) {
        let others = !eq(op, "by", o, "load");
        let digests = is(op, "kind", "digest") && !is(op, "state", "sending");
        if digests && (!on(op, "by") || others) {
            // it is no work: its block waits for the person
            digest.push(g(op, "id").clone());
            cancel(r);
        } else if is(op, "state", "reserved") && others {
            waiting(at(r, "op"));
        }
    }
    let mut more = More::new();
    if !went.is_empty() {
        more.push(("in", Val::Arr(went)));
    }
    more.extend(digest.pop().map(|d| ("digest", d)));
    more
}

/// autorec::settled: what became of the send at `i` is known: it went in at `t`, or it did not
/// (`not`): a continue has one more try then, a pause the day's next resume, each with its own id.
fn settled(r: &mut Val, o: &Val, i: usize, t: Val, not: bool) {
    let s = &mut list_mut(r, "sends")[i];
    set(s, "at", t);
    set(s, "open", number(0.0));
    delete(s, "by");
    let s = s.clone();
    let op = g(r, "op").clone();
    if !util::truthy(Some(&op)) || !eq(&op, "id", &s, "id") {
        return;
    }
    cancel(r);
    let resume = is(&op, "kind", "resume");
    if !not {
        if resume {
            ended(r);
        }
        return;
    }
    if is(&op, "kind", "digest") || on(&op, "retry") || (on(o, "drop") && !resume) {
        return;
    }
    let of = |k: &'static str| (k, g(&op, k).clone());
    if let Some(due) = due(r, n(o, "now"), n(o, "max")) {
        let own = vec![
            of("kind"),
            of("after"),
            ("due", number(due)),
            of("left"),
            ("retry", flag(is(&op, "kind", "continue"))),
            ("of", g(&op, "id").clone()),
        ];
        let next = newop(r, o, own);
        set(r, "op", next);
    } else if on(r, "halt") {
        set(at(r, "halt"), "spent", number(1.0));
    }
}

/// autorec::cancel: what waits is over. What was handed over already stays booked.
fn cancel(r: &mut Val) {
    set(r, "op", Val::Null);
}

/// autorec::begin_pause: the pause starts, or a graver reason takes over one for the hour's cap.
fn begin_pause(r: &mut Val, a: &Val, o: &Val) -> Val {
    if on(r, "halt") {
        let h = at(r, "halt");
        if is(a, "reason", "cap") || !is(h, "reason", "cap") {
            return say("on");
        }
        set(h, "reason", g(a, "reason").clone());
        return say("graver");
    }
    cancel(r);
    let max = n(o, "max");
    // a person acted since the work began that led here: nothing resumes over them
    let held = max <= 0.0 || (defined(a, "gen") && n(a, "gen") != n(r, "gen"));
    let due = due(r, n(o, "now"), max);
    // (`at`: when the evidence for it came, which may be told late)
    let since = if defined(o, "at") { "at" } else { "now" };
    let halt = jsonc::map(vec![
        ("reason", g(a, "reason").clone()),
        ("since", g(o, since).clone()),
        ("spent", flag(due.is_none())),
        ("held", flag(held)),
        ("cycle", number(0.0)),
    ]);
    set(r, "halt", halt);
    let due = due.filter(|_| !held).map(number);
    if let Some(due) = &due {
        let own = vec![
            ("kind", jsonc::s("resume")),
            ("after", jsonc::s("pause")),
            ("due", due.clone()),
            ("left", g(a, "left").clone()),
        ];
        let op = newop(r, o, own);
        set(r, "op", op);
    }
    say_with("paused", vec![("due", due.unwrap_or(Val::Null))])
}

/// autorec::ended: a pause that ends by itself keeps its evidence, one short of the next pause.
fn ended(r: &mut Val) {
    set(r, "halt", Val::Null);
    if n(r, "nonok") > 1.0 {
        set(r, "nonok", number(1.0));
    }
    if looped(r) {
        let f = list_mut(r, "refills");
        f.drain(..f.len() - 1);
    }
}

fn looped(r: &Val) -> bool {
    matches!(list(r, "refills"), [.., a, b] if on(a, "refilled") && on(b, "refilled"))
}

/// autorec::newop, of the fields `a` gives.
fn newop(r: &Val, o: &Val, a: Vec<(&str, Val)>) -> Val {
    let a = jsonc::map(a);
    let of = |k: &'static str| (k, g(&a, k).clone());
    let id = if defined(&a, "id") {
        g(&a, "id").clone()
    } else {
        let lead = if is(&a, "kind", "resume") { "p-" } else { "a-" };
        Val::Str(util::cat(&[&PStr::ascii(lead), &text(g(o, "rnd"))]))
    };
    let asks = if defined(&a, "asks") {
        g(&a, "asks").clone()
    } else {
        number(0.0)
    };
    jsonc::map(vec![
        ("id", id),
        of("kind"),
        of("after"),
        ("gen", g(r, "gen").clone()),
        ("state", jsonc::s("pending")),
        of("due"),
        ("seen", g(&a, "due").clone()),
        of("left"),
        ("retry", flag(on(&a, "retry"))),
        of("of"),
        ("early", flag(on(&a, "early"))),
        ("asks", asks),
        ("token", Val::Null),
        ("by", Val::Null),
        ("at", Val::Null),
    ])
}

fn waiting(op: &mut Val) {
    set(op, "state", jsonc::s("pending"));
    for k in ["token", "by", "at"] {
        set(op, k, Val::Null);
    }
}

/// A try that counts toward the day's resumes.
fn counts_for_day(op: &Val) -> bool {
    on(op, "retry") || is(op, "kind", "resume")
}

fn lost_hour(r: &Val, now: f64) -> bool {
    let lost = n(r, "lost");
    on(r, "lost") && now - lost < HOUR && n(r, "floor") < lost
}

/// autorec::lost_day.
pub fn lost_day(r: &Val, now: f64) -> bool {
    on(r, "lost") && now - n(r, "lost") < DAY
}

/// autorec::days: the resumes of the last day.
pub fn days(r: &Val, now: f64) -> usize {
    if lost_day(r, now) {
        return WAITS.len();
    }
    let counts = |s: &&Val| on(s, "day") && (on(s, "open") || now - n(s, "at") < DAY);
    list(r, "sends").iter().filter(counts).count()
}

/// The sends that count toward the hour now.
fn hour_sends(r: &Val, now: f64) -> impl Iterator<Item = &Val> {
    let floor = n(r, "floor");
    list(r, "sends").iter().filter(move |s| {
        let at = n(s, "at");
        !is(s, "kind", "handoff") && (on(s, "open") || (at > floor && now - at < HOUR))
    })
}

/// autorec::in_hour: how many automatic submits count toward the hour now, or None: not known (the
/// record was lost).
pub fn in_hour(r: &Val, now: f64) -> Option<usize> {
    (!lost_hour(r, now)).then(|| hour_sends(r, now).count())
}

/// autorec::room: when the hour has room for one more: now, or when enough of its oldest have left it.
fn room(r: &Val, now: f64, max: f64) -> f64 {
    if lost_hour(r, now) {
        return n(r, "lost") + HOUR;
    }
    let time = |s: &Val| if on(s, "open") { now } else { n(s, "at") };
    let mut all: Vec<f64> = hour_sends(r, now).map(time).collect();
    all.sort_by(f64::total_cmp);
    if (all.len() as f64) < max {
        return now;
    }
    let first = if max > 0.0 {
        all[all.len() - max as usize]
    } else {
        now
    };
    first + HOUR
}

/// autorec::due: when the next resume may go out, or None: the day's are used up. After a lost
/// record: a day later.
fn due(r: &Val, now: f64, max: f64) -> Option<f64> {
    let room = room(r, now, max);
    if lost_day(r, now) {
        return Some((n(r, "lost") + DAY).max(room));
    }
    let wait = WAITS.get(days(r, now))?;
    Some((now + wait).max(room))
}

/// autorec::same: two loads of one process. A process with no name is its load.
fn same(x: &Val, y: &Val) -> bool {
    if is(x, "pid", "") {
        return eq(x, "load", y, "load");
    }
    eq(x, "pid", y, "pid") && eq(x, "start", y, "start")
}

/// autorec::held: Claude Code may still hold a prompt of ours: nothing more goes out beside it,
/// unless a person acted since.
fn held(r: &Val) -> bool {
    let acted = n(r, "acted");
    let sends = list(r, "sends");
    sends.iter().any(|s| on(s, "open") && n(s, "at") > acted)
}

/// autorec::elsewhere: a person has a turn, a dialog or a draft open in another process of the session.
fn elsewhere(r: &Val, me: &Val) -> bool {
    let busy = |p: &Val| on(p, "turn") || on(p, "draft") || !list(p, "dialogs").is_empty();
    list(r, "procs").iter().any(|p| !same(p, me) && busy(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prompt_of_an_operation_is_found_by_its_row() {
        let t = b"x [a-1] \"type\":\"user\"\n{\"x\":\"[a-1]\",\"type\":\"user\"}\n\
                  {\"type\":\"user\",\"text\":\"go [a-1]\",\"timestamp\":\"2026-10-21T11:05:12.345Z\"}\n\
                  {\"type\":\"user\",\"t\":\"[a-2]\"}\n";
        assert_eq!(found_in(t, b"a-1"), 1_792_580_712_345.0);
        assert_eq!(found_in(t, b"a-2"), 1.0);
        assert_eq!(found_in(t, b"a-3"), 0.0);
    }

    /// A process that is not placed (Windows) never counts as ended.
    #[test]
    fn an_unplaced_process_may_run() {
        let gone = (b"999999999".to_vec(), Vec::new());
        assert!(!may_run(&gone, true) && may_run(&gone, false));
        let me = std::process::id().to_string().into_bytes();
        let other = (me, b"Sat Jan 6 00:00:00 2001".to_vec());
        assert!(!may_run(&other, true) && may_run(&other, false));
    }

    /// Whether the process of the record may run, and whether that is proven.
    struct Told(bool, bool);

    impl Host for Told {
        fn alive(&self, _: &Val) -> bool {
            self.0
        }
        fn proven(&self, _: &Val) -> bool {
            self.1
        }
        fn found(&self, _: &PStr) -> f64 {
            0.0
        }
    }

    /// A session that is opened again takes over what waits there, but not what is an hour past its last
    /// look and whose process nobody can show to run (Windows: a crash leaves no end).
    #[test]
    fn what_is_long_overdue_goes_out_for_a_proven_process_alone() {
        let ask = |load: &str, pid: f64, now: f64, more: Vec<(&str, Val)>| {
            let mut all = vec![
                ("load", jsonc::s(load)),
                ("pid", number(pid)),
                ("start", jsonc::s("Fri Jan  1 10:00:00 2027")),
                ("born", number(now)),
                ("now", number(now)),
                ("at", number(now)),
                ("max", number(9.0)),
                ("rnd", jsonc::s("89abcdef")),
            ];
            all.extend(more);
            jsonc::map(all)
        };
        let t0 = 1_800_000_000_000.0;
        for (past, host, kept) in [
            (2.0 * HOUR, Told(true, false), false),
            (2.0 * HOUR, Told(false, false), false),
            (2.0 * HOUR, Told(true, true), true),
            (HOUR / 2.0, Told(true, false), true),
        ] {
            let mut r = fresh();
            let pend = vec![
                ("id", jsonc::s("op-1")),
                ("kind", jsonc::s("continue")),
                ("gen", number(0.0)),
                ("due", number(t0)),
            ];
            let first = Told(true, true);
            let got = step(&mut r, "open", &ask("a", 11.0, t0, Vec::new()), &first).unwrap();
            assert!(is(&got, "r", "ok"), "{got:?}");
            let got = step(&mut r, "pend", &ask("a", 11.0, t0, pend), &first).unwrap();
            assert!(
                is(&got, "r", "ok") && is(g(&r, "op"), "state", "pending"),
                "{got:?} {r:?}"
            );
            let got = step(
                &mut r,
                "open",
                &ask("b", 12.0, t0 + past, Vec::new()),
                &host,
            )
            .unwrap();
            assert!(is(&got, "r", if kept { "ok" } else { "old" }), "{got:?}");
            assert_eq!(on(&r, "op"), kept, "{r:?}");
            assert!(same(g(&r, "actor"), &ask("b", 12.0, 0.0, Vec::new())));
        }
    }

    /// This machine's own word on a record that names no kind of pid.
    #[test]
    fn a_process_is_proven_by_its_start_time() {
        let me = std::process::id();
        let start = crate::proc::ident::start_time(me).unwrap();
        let who = |pid: u32, start: &str| {
            jsonc::map(vec![
                ("pid", number(f64::from(pid))),
                ("start", jsonc::s(start)),
            ])
        };
        let m = Machine {
            sid: b"x",
            seen: RefCell::default(),
        };
        assert!(m.proven(&who(me, &start)));
        assert!(!m.proven(&who(me, "Sat Jan  6 00:00:00 2001")));
        assert!(!m.proven(&who(999_999_999, &start)));
    }
}
