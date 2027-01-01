//! wait: `wait --for <cond>... [--while <guard>...] [--max S] [--stall S] [--deadline EPOCH]`
//! (plugin/helper/lib/skills/wait.pm): a bounded wait, read-only, with one line at its end. Every grammar,
//! limit and exit code is the spec's `wait` object; a missing key refuses.
//!
//! A call with a pattern that only Perl takes (a marker's most often) goes to Perl before it waits.

use super::cli::{self, Cli, End};
use super::spec;
use super::sutil::{self, glue, join};
use super::wait_scan::{self as scan, Clock, Growing, Hit, Pid, State, Want};
use crate::corelib::ctx::Ctx;
use crate::corelib::idrange;
use crate::corelib::settings_rules::wildcard_prop;
use crate::corelib::spec::Spec;
use crate::corelib::util;
use crate::jsonc::{PStr, Val};
use crate::rx::{Flags, Hay, Reads, Rx, RxErr};
use std::ffi::OsString;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const NEED: [&str; 11] = [
    "wait.cond_res",
    "wait.guard_res",
    "wait.max_range_s",
    "wait.max_default_s",
    "wait.exit_markers",
    "wait.marker_regex_max_chars",
    "wait.marker_regex_forbidden",
    "wait.match_text_max_chars",
    "wait.first_scan_max_bytes",
    "wait.alarm_slack_s",
    "wait.exit_codes",
];

struct Codes {
    done: i32,
    pending: i32,
    stalled: i32,
    ended: i32,
    overdue: i32,
    internal: i32,
}

struct Real(Instant);

impl Clock for Real {
    fn now(&mut self) -> f64 {
        self.0.elapsed().as_secs_f64()
    }

    fn sleep(&mut self, s: f64) {
        if s > 0.0 {
            std::thread::sleep(Duration::from_secs_f64(s));
        }
    }
}

pub fn run(argv: &[OsString]) -> i32 {
    cli::main("wait", |out| {
        let ctx = Ctx::of_process().unwrap_or_else(|| Ctx::load(b""));
        body(out, &ctx, argv, &mut Real(Instant::now()))
    })
}

/// `_int_in`: whole digits within the bounds.
fn int_in(v: Option<&PStr>, lo: f64, hi: f64) -> Option<f64> {
    let v = v.filter(|v| !v.b.is_empty() && v.b.iter().all(u8::is_ascii_digit))?;
    let n: f64 = std::str::from_utf8(&v.b).ok()?.parse().ok()?;
    (n >= lo && n <= hi).then_some(n)
}

/// `_true`.
fn on(v: Option<&Val>) -> bool {
    match v {
        None | Some(Val::Null) => false,
        Some(Val::Bool(b)) => *b,
        Some(v) => util::truthy(Some(v)) && !util::scalar(v).is_some_and(|t| util::is(&t, "false")),
    }
}

/// The grammars of `cond_res` and `guard_res` as they shipped, which rx/shipped.rs does not list: these
/// texts run here (tests/cmd_wait.rs compares them with Perl), another one is Perl's.
const GRAMMARS: [&str; 5] = [
    r"^pid-exit:([0-9]+)(@([0-9]+))?$",
    r"^pid:([0-9]+)(@([0-9]+))?$",
    r"^file:((?:\\\\\?\\)?[A-Za-z]:[\\/][^:]*|[^:]+)$",
    r"^exit:((?:\\\\\?\\)?[A-Za-z]:[\\/][^:]*|[^:]+)$",
    r"^marker:((?:\\\\\?\\)?[A-Za-z]:[\\/][^:]*|[^:]+):(.+)$",
];

fn grammar(v: &Val) -> Result<Rx, End> {
    let src = util::plain(v).ok_or(End::Perl)?;
    let own = GRAMMARS.iter().any(|g| util::is(&src, g));
    let rx = own.then(|| Rx::new(&src, Flags::default()));
    rx.and_then(Result::ok).map_or_else(|| pattern(v), Ok)
}

/// A pattern of the spec; one that this helper does not run is Perl's, and so is one that Perl refuses.
fn pattern(v: &Val) -> Result<Rx, End> {
    let src = util::plain(v).ok_or(End::Perl)?;
    Rx::of_spec(&src).map_err(|_| End::Perl)
}

/// The overrun timer: a wait that is still there `after` its cap ends the process. Dropped: disarmed.
struct Overrun(#[allow(dead_code)] mpsc::Sender<()>);

fn overrun(after: f64, max: &PStr, code: i32) -> Overrun {
    let (keep, gone) = mpsc::channel::<()>();
    let line = format!(
        "wait: overrun past --max {} s",
        String::from_utf8_lossy(&max.b)
    );
    let _ = std::thread::Builder::new()
        .name("overrun".into())
        .spawn(move || {
            let left = gone.recv_timeout(Duration::from_secs_f64(after));
            if left == Err(mpsc::RecvTimeoutError::Timeout) {
                crate::exit::err_line(&line);
                crate::exit::exit(code);
            }
        });
    Overrun(keep)
}

enum Look {
    Pid(Pid),
    File(PStr),
    Grow(Box<Growing>),
}

struct Cond {
    spec: PStr,
    look: Look,
}

/// The spec's grammars of one kind, by name in Perl's order: name, pattern.
fn grammars(w: &Val, key: &str) -> Vec<(String, Val)> {
    let mut l: Vec<(String, Val)> = match w.get(key) {
        Some(Val::Map(kv) | Val::Obj(kv)) => kv
            .iter()
            .map(|(k, v)| (String::from_utf8_lossy(&k.b).into_owned(), v.clone()))
            .collect(),
        _ => Vec::new(),
    };
    l.sort_by(|a, b| a.0.cmp(&b.0));
    l
}

/// A condition read: its kind, and the groups of its grammar.
type Read = (String, Vec<Option<PStr>>);

/// The first grammar a condition has.
fn read(w: &Val, key: &str, s: &PStr) -> Result<Option<Read>, End> {
    for (kind, src) in grammars(w, key) {
        let re = grammar(&src)?;
        if let Some(m) = idrange::captures(&re, &Hay::new(s), 0) {
            let groups = (1..4).map(|i| idrange::group(s, &m, i)).collect();
            return Ok(Some((kind, groups)));
        }
    }
    Ok(None)
}

fn usage_of(what: &str, s: &PStr) -> End {
    End::Usage(glue(&[&what, &" ", s]))
}

/// `_pid`.
fn pid_of(s: &PStr, g: &[Option<PStr>]) -> Result<Look, End> {
    let pid = g[0].clone().unwrap_or_else(|| PStr::ascii(""));
    let ok =
        (1..=10).contains(&pid.b.len()) && pid.b[0] != b'0' && pid.b.iter().all(u8::is_ascii_digit);
    if !ok {
        return Err(usage_of("bad pid in", s));
    }
    let start = g[2].as_ref().map(|d| String::from_utf8_lossy(&d.b).parse());
    Ok(Look::Pid(Pid {
        pid,
        given: start.is_some(),
        start: start.map(|s| s.unwrap_or(f64::INFINITY)),
    }))
}

/// `_marker_re`.
fn marker_re(w: &Val, src: &PStr) -> Result<Rx, End> {
    let lim = util::number_of(w.get("marker_regex_max_chars"));
    if util::length(src) as f64 > lim {
        return Err(End::usage(&format!("marker regex longer than {lim} chars")));
    }
    let bad = match w.get("marker_regex_forbidden") {
        Some(Val::Arr(l)) => l.iter().filter_map(util::plain).collect(),
        _ => Vec::new(),
    };
    for b in bad {
        if src.b.windows(b.b.len().max(1)).any(|w| w == &b.b[..]) {
            return Err(usage_of("marker regex holds", &b));
        }
    }
    if wildcard_prop(src) {
        return Err(End::usage("marker regex holds a wildcard property"));
    }
    Rx::user(src, Reads::Span).map_err(|e| match e {
        RxErr::Compile(_) => End::usage("marker regex does not compile"),
        _ => End::Perl,
    })
}

/// The active end markers.
fn exit_res(w: &Val) -> Result<Vec<(Rx, bool)>, End> {
    let Some(Val::Arr(l)) = w.get("exit_markers") else {
        return Err(End::Perl);
    };
    let mut out = Vec::new();
    for m in l.iter().filter(|m| util::is_hash(m) && on(m.get("active"))) {
        let Some(re) = m.get("re").filter(|r| !matches!(r, Val::Null)) else {
            continue;
        };
        let means = m.get("means").and_then(util::scalar);
        out.push((pattern(re)?, means.is_some_and(|m| util::is(&m, "killed"))));
    }
    Ok(out)
}

fn cond(w: &Val, s: &PStr) -> Result<Cond, End> {
    let Some((kind, g)) = read(w, "cond_res", s)? else {
        return Err(usage_of("bad condition", s));
    };
    let path = || g[0].clone().ok_or(End::Perl);
    let look = match kind.as_str() {
        "pid-exit" => pid_of(s, &g)?,
        "marker" => {
            let re = marker_re(w, g[1].as_ref().ok_or(End::Perl)?)?;
            Look::Grow(Box::new(Growing::new(path()?, Want::Marker(Box::new(re)))))
        }
        "exit" => Look::Grow(Box::new(Growing::new(path()?, Want::Exit(exit_res(w)?)))),
        "file" => Look::File(path()?),
        // a kind this helper does not know
        _ => return Err(End::Perl),
    };
    Ok(Cond {
        spec: s.clone(),
        look,
    })
}

fn guard(w: &Val, s: &PStr) -> Result<Cond, End> {
    let Some((kind, g)) = read(w, "guard_res", s)? else {
        return Err(usage_of("bad guard", s));
    };
    let look = match kind.as_str() {
        "pid" => pid_of(s, &g)?,
        "file" => Look::File(g[0].clone().ok_or(End::Perl)?),
        _ => return Err(End::Perl),
    };
    Ok(Cond {
        spec: s.clone(),
        look,
    })
}

/// `_cut`: at most `n` characters, nothing that is not printed.
fn cut(t: &PStr, n: usize) -> PStr {
    let t = sutil::text(t);
    let chars = t.utf8 || t.b.is_ascii();
    let mut out = util::head(&t, n);
    for c in &mut out.b {
        if *c < 0x20 || *c == 0x7f || (!chars && *c > 0x7e) {
            *c = b'?';
        }
    }
    out
}

impl Cond {
    /// `_check_cond`.
    fn met(
        &mut self,
        first: bool,
        first_max: u64,
        notes: &mut Vec<&'static str>,
        clock: &mut dyn Clock,
    ) -> Result<Option<Hit>, End> {
        let own = |notes| Hit {
            notes,
            ..Hit::default()
        };
        Ok(match &mut self.look {
            Look::Pid(p) => match scan::pid_state(p, notes, first) {
                State::Alive => None,
                State::Gone if first => Some(own(vec!["not-running-at-start"])),
                State::Gone => Some(own(Vec::new())),
                State::Reused => Some(own(vec!["reused"])),
            },
            Look::File(p) => scan::there(p)?.then(Hit::default),
            Look::Grow(g) => g.look(first_max, notes, clock)?,
        })
    }

    /// `_guard_broken`.
    fn broken(&mut self, first: bool, notes: &mut Vec<&'static str>) -> Result<Option<&str>, End> {
        Ok(match &mut self.look {
            Look::Pid(p) => match scan::pid_state(p, notes, first) {
                State::Alive => None,
                State::Gone => Some("gone"),
                State::Reused => Some("reused"),
            },
            Look::File(p) => (!scan::there(p)?).then_some("deleted"),
            Look::Grow(_) => None,
        })
    }
}

/// A condition with its path in this helper's form: on Windows `exit:C:\\x` is `exit:C:/x`. A marker's
/// pattern stays.
fn one_form(s: &PStr, os: crate::plat::OsKind) -> PStr {
    let mut kinds = ["file:", "exit:", "marker:"].iter();
    let Some(n) = kinds.find_map(|k| s.b.starts_with(k.as_bytes()).then_some(k.len())) else {
        return s.clone();
    };
    let path = &s.b[n..];
    if !crate::plat::is_absolute(path, os) {
        return s.clone();
    }
    // the pattern of a marker begins behind the first `:` that is not the drive's
    let verbatim = if path.starts_with(br"\\?\") { 4 } else { 0 };
    let drive = match &path[verbatim..] {
        [d, b':', ..] if d.is_ascii_alphabetic() => verbatim + 2,
        _ => 0,
    };
    let end = path[drive..]
        .iter()
        .position(|&c| c == b':')
        .filter(|_| s.b[0] == b'm');
    let end = end.map_or(path.len(), |i| drive + i);
    let path = crate::plat::output_form(&path[..end], os);
    PStr {
        b: [&s.b[..n], path.as_slice(), &s.b[n + end..]].concat(),
        utf8: s.utf8,
    }
}

/// The line of a condition that holds.
fn done_line(c: &PStr, el: f64, hit: &Hit, notes: &[&'static str], max: usize) -> PStr {
    let mut l = glue(&[&"wait: done ", c, &format!(" after {}s", el.trunc())]);
    let mut add = |p: &PStr| l = util::cat(&[&l, p]);
    if let Some(rc) = &hit.rc {
        add(&cli::lit(&format!(" rc={rc}")));
    }
    if hit.killed {
        add(&cli::lit(" killed"));
    }
    if let Some(n) = hit.line {
        add(&cli::lit(&format!(" line={n}")));
    }
    if let Some(m) = &hit.found {
        add(&glue(&[&" match=", &cut(m, max)]));
    }
    let mut all = Vec::new();
    for n in hit.notes.iter().chain(notes) {
        scan::note(&mut all, n);
    }
    if !all.is_empty() {
        add(&cli::lit(&format!(" note={}", all.join(","))));
    }
    l
}

/// skills::wait::run.
pub fn body(
    out: &mut Cli,
    ctx: &Ctx,
    argv: &[OsString],
    clock: &mut dyn Clock,
) -> Result<i32, End> {
    // Perl's own words for a spec that cannot be read
    let raw = crate::plat::fs::read_file(&ctx.asset_path("handoff-spec.json"), None);
    raw.ok_or_else(|| End::refuse("spec-missing"))?;
    let sp = Spec::load(ctx).map_err(|_| End::refuse("spec-invalid"))?;
    if let Some(k) = NEED.iter().find(|k| !spec::need(Some(&sp), k)) {
        return Err(End::refuse(&format!("spec-missing {k}")));
    }
    let w = spec::get(Some(&sp), "wait").ok_or(End::Perl)?;
    let code = |name: &str| {
        let v = w.get("exit_codes").and_then(|c| c.get(name));
        let n = int_in(v.and_then(util::plain).as_ref(), 0.0, 255.0);
        let why = || End::refuse(&format!("spec-missing wait.exit_codes.{name}"));
        n.map(|n| n as i32).ok_or_else(why)
    };
    let x = Codes {
        done: code("done")?,
        pending: code("pending")?,
        stalled: code("stalled")?,
        ended: code("ended")?,
        overdue: code("overdue")?,
        internal: {
            code("refused")?;
            code("usage")?;
            code("internal")?
        },
    };

    let o = cli::opts("wait", None, argv)?;
    if let Some(word) = o.rest().first() {
        return Err(usage_of("unexpected argument", word));
    }
    let wanted = o.list("for");
    if wanted.is_empty() {
        return Err(End::usage("--for <cond> is required"));
    }
    let range = match w.get("max_range_s") {
        Some(Val::Arr(l)) if l.len() == 2 => l,
        _ => return Err(End::Perl),
    };
    let (lo, hi) = (
        util::number_of(range.first()),
        util::number_of(range.get(1)),
    );
    let given = o.text("max").cloned();
    let max_text = given.or_else(|| util::plain(w.get("max_default_s")?));
    let max = int_in(max_text.as_ref(), lo, hi).ok_or_else(|| {
        End::usage(&format!(
            "--max must be a whole number of seconds from {lo} to {hi}"
        ))
    })?;
    let max_text = max_text.unwrap_or_else(|| PStr::ascii(""));
    let stall = match o.text("stall") {
        None => None,
        Some(s) => Some(int_in(Some(s), 1.0, hi).ok_or_else(|| {
            End::usage(&format!(
                "--stall must be a whole number of seconds from 1 to {hi}"
            ))
        })?),
    };
    let deadline = match o.text("deadline") {
        None => None,
        Some(d) if d.b.len() <= 12 && int_in(Some(d), 0.0, f64::MAX).is_some() => {
            String::from_utf8_lossy(&d.b).parse::<i64>().ok()
        }
        Some(_) => return Err(End::usage("--deadline must be an epoch in seconds")),
    };

    let slack = util::number_of(w.get("alarm_slack_s"));
    let _signals = crate::exit::catch_signals(crate::exit::WAIT_CODES);
    let _timer = overrun(max + slack, &max_text, x.internal);

    let os = crate::plat::OsKind::HOST;
    let conds = wanted.iter().map(|s| cond(w, &one_form(s, os)));
    let conds: Result<Vec<Cond>, End> = conds.collect();
    let mut conds = conds?;
    let guards = o.list("while");
    let guards = guards.iter().map(|s| guard(w, &one_form(s, os)));
    let guards: Result<Vec<Cond>, End> = guards.collect();
    let mut guards = guards?;
    let watched = |conds: &[Cond]| -> Option<(PStr, Vec<Option<f64>>)> {
        let mut l = conds.iter().filter_map(|c| match &c.look {
            Look::Grow(g) => Some(g),
            _ => None,
        });
        let first = l.next()?;
        let rest = l.map(|g| g.grew_at);
        Some((
            first.path.clone(),
            std::iter::once(first.grew_at).chain(rest).collect(),
        ))
    };
    if stall.is_some() && watched(&conds).is_none() {
        return Err(End::usage("--stall needs a marker: or exit: condition"));
    }
    exit_res(w)?;

    let text_max = util::number_of(w.get("match_text_max_chars")) as usize;
    let first_max = util::number_of(w.get("first_scan_max_bytes")) as u64;
    let mut notes = Vec::new();
    let t0 = clock.now();
    let mut first = true;
    loop {
        let el = clock.now() - t0;
        for c in &mut conds {
            if let Some(hit) = c.met(first, first_max, &mut notes, clock)? {
                out.say(&done_line(&c.spec, el, &hit, &notes, text_max));
                return Ok(x.done);
            }
        }
        for g in &mut guards {
            let spec = g.spec.clone();
            if let Some(why) = g.broken(first, &mut notes)? {
                let l: Vec<PStr> = conds.iter().map(|c| c.spec.clone()).collect();
                let why = format!(" ({why}) before ");
                out.say(&glue(&[&"wait: ended ", &spec, &why, &join(" or ", &l)]));
                return Ok(x.ended);
            }
        }
        first = false;
        if let Some(stall) = stall
            && let Some((path, grew)) = watched(&conds)
        {
            let last = grew
                .iter()
                .map(|g| g.unwrap_or(t0))
                .fold(f64::MIN, f64::max);
            let quiet = clock.now() - last;
            if quiet >= stall {
                let end = format!(" no growth for {}s", quiet.trunc());
                out.say(&glue(&[&"wait: stalled ", &path, &end]));
                return Ok(x.stalled);
            }
        }
        if let Some(d) = deadline
            && sutil::now() >= d
        {
            let at = super::stamps::iso_local(Some(d));
            out.say_str(&format!("wait: overdue deadline {at} passed"));
            return Ok(x.overdue);
        }
        let el = clock.now() - t0;
        if el >= max {
            out.say_str(&format!(
                "wait: pending after {}s (max {max}s); run the same command again",
                el.trunc()
            ));
            return Ok(x.pending);
        }
        let step: f64 = if el < 2.0 { 0.25 } else { 1.0 };
        clock.sleep(step.min(max - el));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// skills::wait::_cut, its answers as Perl gives them.
    #[test]
    fn a_condition_in_one_form() {
        use crate::plat::OsKind;
        let f = |c: &str| String::from_utf8(one_form(&PStr::ascii(c), OsKind::Windows).b).unwrap();
        assert_eq!(f(r"exit:c:\a\b.output"), "exit:C:/a/b.output");
        assert_eq!(f(r"marker:C:\a\b:x\d+:y"), r"marker:C:/a/b:x\d+:y");
        assert_eq!(
            f(r"marker:\\srv\s\b.log:done\s+"),
            r"marker://srv/s/b.log:done\s+"
        );
        assert_eq!(f(r"marker:\\?\C:\a:x\d:\w"), r"marker:C:/a:x\d:\w");
        assert_eq!(f(r"exit:\\srv\s\b"), "exit://srv/s/b");
        for c in [
            r"marker:a\b:\d",
            "pid:7@1",
            "file:C:/a",
            r"file:a\b",
            "exit:",
        ] {
            assert_eq!(f(c), c);
        }
        let u = PStr::ascii(r"exit:/a\b");
        assert_eq!(one_form(&u, OsKind::Unix).b, u.b);
    }

    #[test]
    fn a_match_is_cut_and_cleaned() {
        let t = |b: &[u8], n| String::from_utf8(cut(&PStr::bytes(b), n).b).unwrap();
        assert_eq!(t(b"abcdef", 3), "abc");
        assert_eq!(
            t("\u{e9}\u{e9}\u{e9}\t\u{7f}".as_bytes(), 4),
            "\u{e9}\u{e9}\u{e9}?"
        );
        assert_eq!(t("\u{e9}\t\u{7f}x".as_bytes(), 9), "\u{e9}??x");
        assert_eq!(t(b"x\xff\x01y\xc3", 9), "x??y?");
        assert_eq!(t(b"x\xff\x01y\xc3", 2), "x?");
    }
}
