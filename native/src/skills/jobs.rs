//! jobs: the re-verification of a lost background shell for `heal-check` and `inventory`
//! (plugin/helper/lib/skills/jobs.pm, whose head tells the signals V1 to V7, the effects classes and the
//! statuses). Reads only: nothing is run, and in doubt a job's effects ask.

use super::cli::End;
use super::core;
use super::core_calls;
use super::heal::Recipe;
use super::live::{self, PidState};
use super::perl::{self, S};
use super::prune_paths::plain;
use super::risk;
use super::sctx::{self, Record, Sctx};
use super::spec;
use super::stamps::stamp;
use super::sutil::{self, glue, iso_to_epoch, str_at};
use crate::corelib::jobrec;
use crate::corelib::session_path;
use crate::corelib::sessions;
use crate::corelib::settings_rules::{self, Relaunch};
use crate::corelib::util;
use crate::jsonc::{PStr, Val};
use crate::plat::fs;
use crate::proc::run::executable;
use std::io::{BufRead, BufReader, Seek, SeekFrom};

const TAIL_BYTES: u64 = 200;
const TRANSCRIPT_MAX: u64 = 64 * 1024 * 1024;
const END_SLACK_S: i64 = 5;
const NAMES: [&str; 7] = [
    "record",
    "owner-ended",
    "in-flight",
    "no-completion",
    "quiet",
    "no-effect",
    "runnable",
];
const BUILTIN: [&str; 16] = [
    "cd", "export", "source", ".", "test", "[", "echo", "exec", "set", "true", "false", ":",
    "printf", "eval", "command", "env",
];

/// One signal: `pass`, `fail` or `unmeasured`, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Signal {
    pub state: &'static str,
    pub detail: PStr,
    /// Another name than the signal's own.
    pub name: Option<&'static str>,
}

fn sig(state: &'static str, detail: &str) -> Signal {
    Signal {
        state,
        detail: PStr::ascii(detail),
        name: None,
    }
}

impl Signal {
    fn pass(&self) -> bool {
        self.state == "pass"
    }

    fn fail(&self) -> bool {
        self.state == "fail"
    }
}

/// The session that asks.
pub struct Current {
    /// None for a degraded identity.
    pub sid: Option<PStr>,
    pub pid: Option<i64>,
    pub lstart: Option<PStr>,
}

/// An own handoff's recipe in the place of a record that is missing.
pub struct RecipeRun {
    pub command: PStr,
    pub cwd: Option<PStr>,
    /// The caller's check of the recipe.
    pub v1: (&'static str, String),
    pub effects: &'static str,
}

pub struct Ask<'a> {
    pub origin: &'a PStr,
    pub task: &'a PStr,
    pub recipe: Option<&'a Recipe>,
    pub relaunch: &'a Relaunch,
    pub cwd: &'a PStr,
    pub current: &'a Current,
    pub recipe_run: Option<RecipeRun>,
}

/// skills::jobs::verify's answer.
pub struct Verified {
    pub record: Option<Val>,
    /// V1 to V7.
    pub signals: Vec<Signal>,
    pub status: &'static str,
    /// The confidence: high, else low.
    pub high: bool,
    pub effects: &'static str,
    pub prod_class: Option<Val>,
    pub command: Option<PStr>,
    pub output: Option<PStr>,
    /// The line a relaunch runs.
    pub run_line: Option<PStr>,
    /// The command is a recipe's, no record's.
    pub from_handoff: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Owned {
    Ended,
    This,
    Cleared,
    Elsewhere,
    Unverified,
    Unknown,
}

/// The origin session's process, and when it ended.
struct Owner {
    state: Owned,
    end: Option<i64>,
}

/// `$rec->{command}`; None for one that was withheld.
pub fn command_of(rec: &Val) -> Option<PStr> {
    rec.get("command").and_then(util::scalar)
}

/// `$x->{a} // $x->{b} // ''` is this text.
fn named(t: &Val, task: &PStr) -> bool {
    let id = str_at(t, "id").or_else(|| str_at(t, "task_id"));
    id.map_or(task.b.is_empty(), |id| util::eq(&id, task))
}

enum Slot {
    /// The session has no slot.
    None,
    /// The newest slot does not list the task.
    Absent,
    Task(Val),
}

/// `_sidecar_task`.
fn sidecar_task(odir: &PStr, task: &PStr) -> Slot {
    let Some((slot, _)) = core_calls::sidecar_newest(odir) else {
        return Slot::None;
    };
    for key in ["tasks", "background_tasks"] {
        let Some(Val::Arr(l)) = slot.get(key) else {
            continue;
        };
        if let Some(t) = l.iter().find(|t| util::is_hash(t) && named(t, task)) {
            return Slot::Task(t.clone());
        }
    }
    Slot::Absent
}

/// skills::jobs::verify.
pub fn verify(c: &mut Sctx, mut a: Ask) -> Result<Verified, End> {
    let watch = core_calls::watch_dir(c).or_else(|| c.watch.clone());
    let watch = watch.unwrap_or_else(|| PStr::ascii(""));
    let odir = glue(&[&watch, &"/", a.origin]);
    let rec = core_calls::job_record(&odir, a.task);
    let rr = a.recipe_run.take().filter(|_| rec.is_none());
    let rows = core_calls::job_rows(&odir);
    let stopped = rows.iter().any(|r| {
        let ev = str_at(r, "ev").is_some_and(|e| util::is(&e, "stop"));
        ev && str_at(r, "task_id").is_some_and(|t| util::eq(&t, a.task))
    });
    let cmd = match (&rec, &rr) {
        (Some(r), _) => command_of(r),
        (None, Some(rr)) => Some(rr.command.clone()),
        _ => None,
    };
    let cwd = match (&rec, &rr) {
        (Some(r), _) => str_at(r, "cwd"),
        (None, Some(rr)) => rr.cwd.clone(),
        _ => None,
    };

    let v1 = match (&rec, &rr) {
        (_, Some(rr)) => Signal {
            name: Some("recipe"),
            ..sig(rr.v1.0, &rr.v1.1)
        },
        (None, None) => sig("unmeasured", "no job record"),
        (Some(r), None) => recorded(c, &a, r, cmd.as_ref(), &odir),
    };

    let own = owner_state(c, a.origin, rec.as_ref(), a.current);
    let at = |end: Option<i64>| end.map(|e| format!(" {}", stamp(Some(e))));
    let v2 = match own.state {
        Owned::Unknown => sig("unmeasured", "no owner record"),
        Owned::Unverified => {
            let why = "owner pid alive; its start time could not be checked";
            sig("unmeasured", why)
        }
        Owned::Ended => {
            let end = at(own.end).unwrap_or_else(|| " (time unknown)".into());
            sig("pass", &format!("owner ended{end}"))
        }
        Owned::This => sig("fail", "owner is this process and session"),
        Owned::Cleared => {
            let end = at(own.end).unwrap_or_default();
            sig(
                "fail",
                &format!("owner process still live after /clear{end}"),
            )
        }
        Owned::Elsewhere => sig("fail", "owner session live in another process"),
    };

    let slot = sidecar_task(&odir, a.task);
    let v3 = match &slot {
        Slot::None => sig("unmeasured", "no sidecar slot"),
        Slot::Absent => sig("fail", "not in the last task list"),
        Slot::Task(t) => {
            let st = str_at(t, "status");
            let on = st.clone().is_some_and(|s| S(s).m("running|pending", "i"));
            if on {
                sig("pass", "listed running")
            } else {
                let st = st.unwrap_or_else(|| PStr::ascii("not running"));
                Signal {
                    detail: glue(&[&"listed ", &st]),
                    ..sig("fail", "")
                }
            }
        }
    };

    let output = match (&rec, &rr, &slot) {
        (Some(r), _, _) => str_at(r, "output_path"),
        (None, Some(_), Slot::Task(t)) => str_at(t, "output_path"),
        _ => None,
    };
    let (mut marker_rc, mut killed) = (None, false);
    let (v4, v5) = match output.as_ref().filter(|o| !o.b.is_empty()) {
        None => (
            sig("unmeasured", "no output path (source result-text)"),
            sig("unmeasured", "no output path"),
        ),
        Some(o) if !sutil::is_file(o) => {
            let gone = sig("unmeasured", "output file missing");
            (gone.clone(), gone)
        }
        Some(o) => {
            let m = exit_marker(c, o, cmd.as_ref())?;
            killed = m.killed;
            let v4 = if m.killed {
                sig("fail", "killed")
            } else if let Some(rc) = &m.rc {
                Signal {
                    detail: glue(&[&"exit marker rc=", rc]),
                    ..sig("fail", "")
                }
            } else if m.expected {
                sig("pass", "no exit marker")
            } else {
                sig("unmeasured", "no exit marker expected")
            };
            marker_rc = m.rc.filter(|_| !killed);
            let mt = std::fs::metadata(fs::path(&o.b)).map_or(0, |m| sutil::mtime(&m));
            let quiet = crate::corelib::cachestate::float(a.relaunch.quiet_s);
            let ok = match own.end {
                Some(e) => mt <= e + END_SLACK_S,
                None => mt as f64 <= sutil::now() as f64 - quiet,
            };
            let at = stamp(Some(mt));
            let v5 = if ok {
                sig("pass", &format!("quiet since {at}"))
            } else {
                sig("fail", &format!("written {at}"))
            };
            (v4, v5)
        }
    };

    let launched = match (&rec, &rr) {
        (Some(r), _) => str_at(r, "launched_at").and_then(|t| iso_to_epoch(&t)),
        (None, Some(_)) => origin_start(c, a.origin),
        _ => None,
    };
    let outs = a.recipe.and_then(|r| expected_outputs(&r.text));
    // None: the effects class decides
    let v6 = match (launched, &outs) {
        (None, _) => Some(sig("unmeasured", "launch time unknown")),
        (Some(at), Some(outs)) => {
            let newer = |p: &&PStr| {
                let m = std::fs::metadata(fs::path(&p.b));
                m.is_ok_and(|m| sutil::mtime(&m) >= at)
            };
            let n = outs.iter().filter(newer).count();
            Some(if n > 0 {
                let why = format!("{n} expected output(s) written since the launch");
                sig("fail", &why)
            } else {
                sig("pass", "no expected output newer than the launch")
            })
        }
        _ => None,
    };

    let v7 = match &cmd {
        _ if rec.is_none() && rr.is_none() => sig("unmeasured", "no job record"),
        None => sig("unmeasured", "command withheld"),
        Some(cmd) => match cwd.as_ref().filter(|d| sutil::is_dir(d)) {
            None => sig("fail", "cwd missing"),
            Some(d) if runnable(cmd, d) => sig("pass", "cwd and command found"),
            Some(_) => sig("fail", "command not found"),
        },
    };

    let effects = match &rr {
        Some(rr) => rr.effects,
        None => sure(|| effects(c, rec.as_ref(), a.recipe, a.relaunch))?,
    };
    let prod_class = match &cmd {
        Some(cmd) if effects.starts_with("prod-") => settings_rules::prod_class_row(&mut c.rc, cmd),
        _ => None,
    };
    let v6 = v6.unwrap_or_else(|| {
        let what = if rr.is_some() {
            "no expected outputs"
        } else {
            "no recipe"
        };
        if effects == "none" || effects == "prod-read" {
            sig("pass", &format!("class {effects}, {what}"))
        } else {
            sig("unmeasured", &format!("{what} and not read-only"))
        }
    });

    let signals = vec![v1, v2, v3, v4, v5, v6, v7];
    let counts = |i: usize| rr.is_none() || i != 2;
    let all = (0..7).all(|i| !counts(i) || signals[i].pass());
    let failed = signals.iter().any(Signal::fail);
    let here = a
        .current
        .sid
        .as_ref()
        .is_some_and(|s| util::eq(s, a.origin));
    let live_here = here && signals[2].pass() && own.state == Owned::This;
    let written = signals[4].fail();
    let zero = |rc: &PStr| String::from_utf8_lossy(&rc.b).parse::<f64>() == Ok(0.0);
    let status = if own.state == Owned::Elsewhere {
        "RUNNING-ELSEWHERE"
    } else if killed {
        "KILLED"
    } else if (own.state == Owned::Cleared && marker_rc.is_none())
        || live_here
        || (written && own.state != Owned::Ended)
    {
        "RUNNING"
    } else if own.state == Owned::This && marker_rc.is_none() {
        "ENDED-UNEXPLAINED"
    } else if own.state == Owned::Ended && written {
        "LEFTOVER"
    } else if let Some(rc) = &marker_rc {
        if zero(rc) {
            "DONE-UNREPORTED"
        } else {
            "FAILED"
        }
    } else if stopped {
        "STOPPED"
    } else if all || (signals[1].pass() && !failed) {
        "LOST"
    } else {
        "NOT-LOST"
    };

    let run_line = cmd.as_ref().and_then(|cmd| {
        let here = sutil::abs_path(a.cwd).unwrap_or_else(|| PStr::ascii(""));
        match &cwd {
            Some(d) if !util::eq(&sutil::abs_or(d), &here) => {
                let quoted = d.b.contains(&b'\'');
                (!quoted).then(|| glue(&[&"cd '", d, &"' && ", cmd]))
            }
            _ => Some(cmd.clone()),
        }
    });
    Ok(Verified {
        record: rec,
        signals,
        status,
        high: all,
        effects,
        prod_class,
        command: cmd,
        output,
        run_line,
        from_handoff: rr.is_some(),
    })
}

/// V1 of a job with a record.
fn recorded(c: &Sctx, a: &Ask, rec: &Val, cmd: Option<&PStr>, odir: &PStr) -> Signal {
    let sha = str_at(rec, "command_sha256");
    let empty = || PStr::ascii("");
    let own = sha.clone().unwrap_or_else(empty);
    if cmd.is_some_and(|c| !util::is(&own, &sutil::sha256_hex(c))) {
        return sig("fail", "command sha differs from its record");
    }
    if let Slot::Task(t) = sidecar_task(odir, a.task) {
        let whole = str_at(&t, "command_chars").is_some()
            && util::number_of(t.get("command_chars")) < 1000.0;
        let other = str_at(&t, "command_sha256").is_some_and(|s| !util::eq(&s, &own));
        if whole && other {
            return sig("fail", "the runtime task list names another command");
        }
    }
    let roots = c.rc.read_roots();
    let cwd = str_at(rec, "cwd");
    let Some(path) = session_path::transcript_of(&roots, &a.origin.b, cwd.as_ref()) else {
        return sig("unmeasured", "origin transcript not found");
    };
    match transcript_has(&path, sha.as_ref(), a.task) {
        None => sig("unmeasured", "transcript unreadable"),
        Some(Found::Partial) => {
            let why = "no matching Bash call in the scanned tail of the origin transcript";
            sig("unmeasured", why)
        }
        Some(Found::Yes) => sig("pass", "record, sha and transcript agree"),
        Some(Found::No) => sig("fail", "no matching Bash call in the origin transcript"),
    }
}

/// skills::jobs::signal_line of signal `i`, from 0.
pub fn signal_line(i: usize, s: &Signal) -> PStr {
    let head = format!(
        "signal: V{} {} {} (",
        i + 1,
        s.name.unwrap_or(NAMES[i]),
        s.state
    );
    glue(&[&head, &s.detail, &")"])
}

/// The spec's `wait.end_suffix`, when there is one.
fn end_suffix(c: &Sctx) -> Option<PStr> {
    let v = spec::get(c.rc.spec.as_ref().ok(), "wait.end_suffix")?;
    util::plain(v).filter(|p| !p.b.is_empty())
}

/// A command without the plugin's own end suffix.
fn without_suffix(c: &Sctx, cmd: &PStr) -> PStr {
    let cut = end_suffix(c).and_then(|s| cmd.b.strip_suffix(&s.b[..]).map(<[u8]>::to_vec));
    match cut.filter(|b| !b.is_empty()) {
        Some(b) => PStr { b, utf8: cmd.utf8 },
        None => cmd.clone(),
    }
}

/// What `read` answers. Where a pattern could not run in it, its answer is no answer (a command that is
/// outward would read as not outward) and the call is Perl's: nothing is written yet.
fn sure<T>(read: impl FnOnce() -> Result<T, End>) -> Result<T, End> {
    let before = perl::take_failure();
    let r = read();
    let now = perl::take_failure();
    if let Some(why) = before {
        perl::failed(&why);
    }
    match now {
        Some(_) => Err(End::Perl),
        None => r,
    }
}

/// skills::jobs::effects: the first class that fits.
fn effects(
    c: &mut Sctx,
    rec: Option<&Val>,
    recipe: Option<&Recipe>,
    rl: &Relaunch,
) -> Result<&'static str, End> {
    let Some(rec) = rec else { return Ok("unknown") };
    let withheld = matches!(rec.get("command_withheld"), Some(Val::Arr(l)) if !l.is_empty());
    let Some(cmd) = command_of(rec).filter(|_| !withheld) else {
        return Ok("unknown");
    };
    let text = S(cmd.clone());
    let out = spec::outward_classes(c.rc.spec.as_ref().ok());
    if out.iter().any(|(_, re)| text.m(re, "")) {
        return Ok("outward");
    }
    if !core::secrets_scan(&mut c.rc, &cmd)?.is_empty() {
        return Ok("outward");
    }
    let read_only =
        util::truthy(rec.get("is_read_only")) && !util::truthy(rec.get("sandbox_disabled"));
    if settings_rules::prod_class(&mut c.rc, &cmd).is_some() {
        return Ok(if read_only { "prod-read" } else { "prod-write" });
    }
    if read_only {
        return Ok("none");
    }
    Ok(if allowed(c, &cmd, recipe, rl) {
        "local"
    } else {
        "unknown"
    })
}

/// An allowlisted single command with expected outputs.
fn allowed(c: &mut Sctx, cmd: &PStr, recipe: Option<&Recipe>, rl: &Relaunch) -> bool {
    let outs = recipe.and_then(|r| expected_outputs(&r.text));
    outs.is_some_and(|o| !o.is_empty())
        && !chained(&without_suffix(c, cmd))
        && settings_rules::relaunch_allowed(&mut c.rc, cmd, rl)
}

/// skills::jobs::recipe_effects: the effects class of an own handoff's recipe with no record, by the risk
/// classifier. A pattern that could not run hands the call to Perl: nothing is written yet. Where the
/// classifier is held back, a job that would start unasked asks.
pub fn recipe_effects(
    c: &mut Sctx,
    cmd: &PStr,
    recipe: &Recipe,
    rl: &Relaunch,
    cwd: &PStr,
    watch: &PStr,
) -> Result<&'static str, End> {
    let class = recipe_class(c, cmd, recipe, rl, cwd, watch)?;
    Ok(held(class, risk::HELD_BACK))
}

/// The class that counts while the classifier is held back (`back`): the ones that ask stay.
fn held(class: &'static str, back: bool) -> &'static str {
    match class {
        "none" | "local" if back => "unknown",
        _ => class,
    }
}

fn recipe_class(
    c: &mut Sctx,
    cmd: &PStr,
    recipe: &Recipe,
    rl: &Relaunch,
    cwd: &PStr,
    watch: &PStr,
) -> Result<&'static str, End> {
    if !util::has_nonspace(cmd) {
        return Ok("unknown");
    }
    // the plugin's own end marker is not part of the job
    let cmd = without_suffix(c, cmd);
    let mut classed = |source| {
        let ask = risk::Ask {
            source,
            cwd,
            watch: Some(watch),
            start_heads: None,
        };
        let r = risk::classify(&mut c.rc, &cmd, &ask)?;
        if r.unsure.is_some() {
            return Err(End::Perl);
        }
        Ok(r)
    };
    let own = classed(risk::Source::Own)?;
    if own.asks() {
        let has = |x: &str| own.classes.contains(&x);
        return Ok(if own.ids.iter().any(|x| util::is(x, "prod-write")) {
            "prod-write"
        } else if has("gate") || has("outward") || has("credential-value") {
            "outward"
        } else if has("production") {
            "prod-read"
        } else {
            "unknown"
        });
    }
    if classed(risk::Source::Foreign)?.why == Some("read-only") {
        return Ok("none");
    }
    Ok(if allowed(c, &cmd, Some(recipe), rl) {
        "local"
    } else {
        "unknown"
    })
}

/// skills::jobs::chained of a command without its end suffix: whether it may chain or substitute
/// commands. Unsure means it does: the job then asks.
fn chained(cmd: &PStr) -> bool {
    let Ok(text) = std::str::from_utf8(&cmd.b) else {
        return true;
    };
    let c: Vec<char> = text.chars().collect();
    let at = |i: usize| c.get(i).copied().unwrap_or('\0');
    let (mut sq, mut aq, mut dq) = (false, false, false);
    let mut i = 0;
    while i < c.len() {
        let (ch, next) = (c[i], at(i + 1));
        let prev = if i > 0 { c[i - 1] } else { '\0' };
        i += 1;
        if sq {
            sq = ch != '\'';
            continue;
        }
        if aq {
            match ch {
                '\\' => i += 1,
                '\'' => aq = false,
                _ => {}
            }
            continue;
        }
        if ch == '\\' {
            i += 1;
            continue;
        }
        if ch == '`' || (ch == '$' && next == '(') {
            return true;
        }
        if ch == '$' && next == '{' {
            let after = at(i + 1);
            if after.is_whitespace() || after == '|' || after == '(' {
                return true;
            }
        }
        if dq {
            dq = ch != '"';
            continue;
        }
        match ch {
            '$' if next == '\'' => {
                aq = true;
                i += 1;
            }
            '\'' => sq = true,
            '"' => dq = true,
            ';' | '|' | '\n' | '\r' | '(' | ')' => return true,
            '&' if prev != '>' && prev != '<' && next != '>' => return true,
            _ => {}
        }
    }
    sq || aq || dq
}

/// skills::jobs::expected_outputs: the absolute paths of a recipe's `expected outputs:` line; None
/// without the line.
pub fn expected_outputs(text: &PStr) -> Option<Vec<PStr>> {
    let t = S(text.clone());
    let m = t.cap(r"^\s*expected outputs:[ \t]*(.*?)[ \t]*$", "m")?;
    let words = m.s(1).with_all(r"[\s,]+", "", "\n").lines();
    let words = words.into_iter().filter(|w| util::rooted(&w.0.b));
    Some(words.map(|w| w.with(r"[,;]+\z", "", "").0).collect())
}

struct Marker {
    rc: Option<PStr>,
    expected: bool,
    killed: bool,
}

/// skills::jobs::exit_marker: the last active end marker in the output's tail.
fn exit_marker(c: &Sctx, path: &PStr, cmd: Option<&PStr>) -> Result<Marker, End> {
    let list = spec::get(c.rc.spec.as_ref().ok(), "wait.exit_markers");
    let l = match list {
        Some(Val::Arr(l)) => &l[..],
        _ => &[],
    };
    let mut markers = Vec::new();
    let mut expected = false;
    for m in l.iter().filter(|m| util::truthy(m.get("active"))) {
        let Some(re) = m.get("re").and_then(util::plain) else {
            continue;
        };
        let is = |k: &str, w: &str| str_at(m, k).is_some_and(|v| util::is(&v, w));
        expected |= is("id", "runtime");
        match crate::corelib::spec::rx(&re) {
            Ok(_) => markers.push((re, is("means", "killed"))),
            Err(crate::rx::RxErr::Compile(_)) => {}
            Err(_) => return Err(End::Perl),
        }
    }
    let ends = |s: PStr| cmd.is_some_and(|c| c.b.ends_with(&s.b));
    expected |= end_suffix(c).is_some_and(ends);
    let mut out = Marker {
        rc: None,
        expected,
        killed: false,
    };
    let Ok(mut f) = std::fs::File::open(fs::path(&path.b)) else {
        return Ok(out);
    };
    let size = f.metadata().map_or(0, |m| m.len());
    let _ = f.seek(SeekFrom::Start(size.saturating_sub(TAIL_BYTES)));
    let mut tail = Vec::new();
    let _ = std::io::Read::read_to_end(&mut std::io::Read::take(f, TAIL_BYTES), &mut tail);
    for l in tail.split(|&c| c == b'\n') {
        let l = S(PStr::bytes(l.strip_suffix(b"\r").unwrap_or(l)));
        for (re, killed) in &markers {
            let Ok(rx) = crate::corelib::spec::rx(re) else {
                continue;
            };
            let hay = crate::rx::Hay::new(&l.0);
            let Some(m) = crate::corelib::idrange::captures(&rx, &hay, 0) else {
                continue;
            };
            if *killed {
                (out.rc, out.killed) = (None, true);
            } else if let Some(rc) = crate::corelib::idrange::group(&l.0, &m, 1) {
                (out.rc, out.killed) = (Some(rc), false);
            }
        }
    }
    Ok(out)
}

/// skills::jobs::runnable: the command's first word is a builtin, a program, or on PATH.
fn runnable(cmd: &PStr, cwd: &PStr) -> bool {
    let words = S(cmd.clone()).with_all(r"\s+", "", "\n").lines();
    let words = words.into_iter().filter(|w| !w.is_empty());
    let mut words = words.skip_while(|w| w.m(r"\A[A-Za-z_][A-Za-z0-9_]*=", ""));
    let Some(first) = words.next() else {
        return false;
    };
    let first = first.with_all(r#"\A['"]|['"]\z"#, "", "").0;
    if BUILTIN.iter().any(|b| util::is(&first, b)) {
        return true;
    }
    let first = plain(&first, crate::plat::OsKind::HOST);
    if first.b.contains(&b'/') {
        let p = if util::rooted(&first.b) {
            first
        } else {
            glue(&[cwd, &"/", &first])
        };
        return executable(&fs::path(&p.b));
    }
    super::gitfacts::which(&String::from_utf8_lossy(&first.b)).is_some()
}

fn same_ls(a: Option<&PStr>, b: Option<&PStr>) -> bool {
    a.zip(b).is_some_and(|(a, b)| live::same_start(a, b))
}

fn of_session(r: &Record, sid: &PStr) -> bool {
    util::eq(&live::sid_of(r), sid)
}

/// skills::jobs::owner_state: what became of the process that ran the origin session.
fn owner_state(c: &Sctx, origin: &PStr, rec: Option<&Val>, cur: &Current) -> Owner {
    let of = |state, end| Owner { state, end };
    let all = c.records(None);
    let live: Vec<&Record> = all
        .iter()
        .filter(|r| r.live && of_session(r, origin))
        .collect();
    let ts = |r: &Record| str_at(&r.data, "ts").and_then(|t| iso_to_epoch(&t));
    let started = |r: &Record| str_at(&r.data, "pid_lstart");
    let o = rec
        .and_then(|r| r.get("owner"))
        .filter(|o| util::is_hash(o));
    let pid = o.and_then(|o| o.get("pid")).and_then(util::scalar);
    let (pid, lstart, placed) = match pid {
        Some(pid) => {
            let placed = o.is_some_and(sessions::placed);
            (pid, o.and_then(|o| str_at(o, "lstart")), placed)
        }
        None => {
            // no record of the job: the origin's newest process record, the first of equal ones
            let newest = live.iter().rev().max_by_key(|r| ts(r).unwrap_or(0));
            let Some(l) = newest else {
                return of(Owned::Unknown, None);
            };
            (PStr::bytes(&l.pid), started(l), sessions::placed(&l.data))
        }
    };
    let same = |r: &Record| r.pid == pid.b;
    let own = live
        .iter()
        .find(|r| same(r) && same_ls(started(r).as_ref(), lstart.as_ref()));
    if let Some(own) = own {
        let s8 = sctx::sid8(origin);
        let ended =
            |r: &&Record| !r.live && same(r) && r.epoch == own.epoch && r.sid8 == s8.as_bytes();
        if let Some(end) = all.iter().find(ended) {
            let why = |w: &str| str_at(&end.data, "reason").is_some_and(|r| util::is(&r, w));
            // a `gone` record is stamped when the session started again, not when its process ended
            let t = ts(end).filter(|_| !why("gone"));
            let after = why("clear").then(|| cleared(&pid, lstart.as_ref(), placed, cur, t));
            return after.flatten().unwrap_or_else(|| of(Owned::Ended, t));
        }
        let since = ts(own).unwrap_or(0);
        let later = all
            .iter()
            .filter(|r| r.live && same(r) && r.epoch == own.epoch && !of_session(r, origin));
        if let Some(t) = later.filter_map(ts).filter(|t| *t > since).min() {
            // /clear: the same process under a later session, whose shells survive
            let after = cleared(&pid, lstart.as_ref(), placed, cur, Some(t));
            return after.unwrap_or_else(|| of(Owned::Ended, Some(t)));
        }
    }
    match live::pid_state(&pid.b, lstart.as_ref(), placed) {
        PidState::Gone => return of(Owned::Ended, None),
        PidState::Unverified => return of(Owned::Unverified, None),
        PidState::Match => {}
    }
    let mine = cur.sid.as_ref().is_some_and(|s| util::eq(s, origin));
    let state = match is_this(&pid, lstart.as_ref(), cur) {
        true if mine => Owned::This,
        true => Owned::Cleared,
        false => Owned::Elsewhere,
    };
    of(state, None)
}

fn is_this(pid: &PStr, lstart: Option<&PStr>, cur: &Current) -> bool {
    cur.pid.is_some_and(|p| util::is(pid, &p.to_string())) && same_ls(cur.lstart.as_ref(), lstart)
}

/// `_cleared`: the origin's process after a /clear; None when it is gone.
fn cleared(
    pid: &PStr,
    lstart: Option<&PStr>,
    placed: bool,
    cur: &Current,
    end: Option<i64>,
) -> Option<Owner> {
    let state = match live::pid_state(&pid.b, lstart, placed) {
        PidState::Gone => return None,
        PidState::Unverified => Owned::Unverified,
        PidState::Match if is_this(pid, lstart, cur) => Owned::Cleared,
        PidState::Match => Owned::Elsewhere,
    };
    Some(Owner { state, end })
}

/// `_origin_start`: the earliest time a job of the origin can have started.
fn origin_start(c: &Sctx, origin: &PStr) -> Option<i64> {
    let all = c.records(None);
    let own = all.iter().filter(|r| of_session(r, origin));
    let ts = own.filter_map(|r| str_at(&r.data, "ts").and_then(|t| iso_to_epoch(&t)));
    ts.min()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Found {
    Yes,
    No,
    /// Not in the part that was read.
    Partial,
}

/// A message's content, when it is a list.
fn content(j: &Val) -> &[Val] {
    match j.get("message").and_then(|m| m.get("content")) {
        Some(Val::Arr(l)) => l,
        _ => &[],
    }
}

/// skills::jobs::transcript_has: a Bash call with this command's sum whose result names the task. None
/// when the file cannot be read.
fn transcript_has(path: &PStr, sha: Option<&PStr>, task: &PStr) -> Option<Found> {
    let Some(sha) = sha else {
        return Some(Found::No);
    };
    let mut f = std::fs::File::open(fs::path(&path.b)).ok()?;
    let size = f.metadata().map_or(0, |m| m.len());
    let seam = crate::seams::get("STORE_TEST_TRANSCRIPT_MAX");
    let seam = seam.and_then(|v| v.into_string().ok());
    let seam = seam.filter(|v| v.len() <= 10 && v.bytes().all(|c| c.is_ascii_digit()));
    let max = seam.and_then(|v| v.parse().ok()).filter(|n| *n > 0);
    let max: u64 = max.unwrap_or(TRANSCRIPT_MAX);
    let partial = size > max;
    if partial {
        f.seek(SeekFrom::Start(size - max)).ok()?;
    }
    let has = |l: &[u8], w: &[u8]| w.is_empty() || l.windows(w.len()).any(|x| x == w);
    let mut calls: Vec<PStr> = Vec::new();
    let mut r = BufReader::new(f);
    let mut l = Vec::new();
    loop {
        l.clear();
        if r.read_until(b'\n', &mut l).unwrap_or(0) == 0 {
            break;
        }
        if has(&l, b"\"tool_use\"") && has(&l, b"\"Bash\"") {
            let Some(j) = sutil::json_decode(&l) else {
                continue;
            };
            for c in content(&j) {
                let is = |k: &str, w: &str| str_at(c, k).is_some_and(|v| util::is(&v, w));
                if !is("type", "tool_use") || !is("name", "Bash") {
                    continue;
                }
                let cmd = c.get("input").and_then(|i| str_at(i, "command"));
                let hit = cmd.is_some_and(|c| util::is(sha, &sutil::sha256_hex(&c)));
                if let Some(id) = str_at(c, "id").filter(|_| hit) {
                    calls.push(id);
                }
            }
        }
        if !calls.is_empty() && has(&l, &task.b) && has(&l, b"backgroundTaskId") {
            let Some(j) = sutil::json_decode(&l) else {
                continue;
            };
            let id = j
                .get("toolUseResult")
                .and_then(|t| str_at(t, "backgroundTaskId"));
            if !id.is_some_and(|id| util::eq(&id, task)) {
                continue;
            }
            let of = |c: &Val| {
                let id = str_at(c, "tool_use_id");
                id.is_some_and(|id| calls.iter().any(|c| util::eq(c, &id)))
            };
            if content(&j).iter().any(of) {
                return Some(Found::Yes);
            }
        }
    }
    Some(if partial { Found::Partial } else { Found::No })
}

/// The job rows of a session, newest first, one for each task.
pub fn newest_jobs(rows: &[Val]) -> Vec<(PStr, &Val)> {
    let mut out: Vec<(PStr, &Val)> = Vec::new();
    for r in rows.iter().rev() {
        let job = str_at(r, "ev").is_some_and(|e| util::is(&e, "job"));
        let Some(id) = str_at(r, "task_id").filter(|_| job) else {
            continue;
        };
        if !out.iter().any(|(o, _)| util::eq(o, &id)) {
            out.push((id, r));
        }
    }
    out
}

/// What add_pending is told of a restart that begins.
pub fn add_pending(
    c: &mut Sctx,
    run_line: &PStr,
    origin: &PStr,
    task: &PStr,
    rec: Option<&Val>,
) -> Result<(), End> {
    let Some(dir) = core_calls::sid_dir(c) else {
        return Ok(());
    };
    let v = |p: &PStr| Val::Str(p.clone());
    let sha = sutil::sha256_hex(run_line);
    let epoch = rec.and_then(|r| r.get("epoch"));
    jobrec::add_pending(&mut c.rc, &dir.b, sha.as_bytes(), v(origin), v(task), epoch)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// While `risk` is held back (on Windows), no recipe's job starts on the classifier's word alone.
    #[test]
    fn a_recipe_asks_while_risk_is_held_back() {
        assert_eq!(risk::HELD_BACK, cfg!(windows));
        for class in ["none", "local"] {
            assert_eq!(held(class, true), "unknown");
            assert_eq!(held(class, false), class);
        }
        for class in ["unknown", "outward", "prod-read", "prod-write"] {
            assert_eq!(held(class, true), class);
        }
    }

    /// A pattern that could not run leaves the job to Perl, and an older failure to who asks for it.
    #[test]
    fn effects_read_with_a_failed_pattern_are_perls() {
        perl::take_failure();
        assert!(matches!(sure(|| Ok("none")), Ok("none")));
        let read = || {
            perl::failed("a limit");
            Ok("none")
        };
        assert!(matches!(sure(read), Err(End::Perl)));
        assert_eq!(perl::take_failure(), None);
        perl::failed("before");
        assert!(matches!(sure(|| Ok("none")), Ok("none")));
        assert_eq!(perl::take_failure().as_deref(), Some("before"));
    }
}
