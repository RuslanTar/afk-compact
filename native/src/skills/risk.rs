//! risk: whether a command from a handoff may run again without a question
//! (plugin/helper/lib/skills/risk.pm; its head states the rules). It never runs the command.
//!
//! **What cannot be told asks.** A git call that failed, ran out of time or was cut off, and a pattern that
//! could not run ([`Risk::unsure`]) never give a milder answer than Perl's. `risk` hands a call with such a
//! pattern to Perl; [`classify`]'s other callers get an answer that asks.
//!
//! Stricter than Perl: a git that a signal ended has failed (Perl reads its exit code as 0), an output of
//! 4 MiB or more is cut off, and a push is `protected-push` when git could not say where it goes.

use super::cli::{self, End};
use super::gitfacts;
use super::perl::{self, Cap, Re, S, cat, fmt, s};
use super::risk_paths::{Place, defined_target, read_outside, words, write_outside};
use super::sctx::{Record, Sctx, time_of};
use super::sutil::{self, abs_or, glue, str_at};
use super::{approvals, core, spec};
use crate::corelib::rc::RunCtx;
use crate::corelib::settings_rules::{self, PROD_FALLBACK};
use crate::corelib::util;
use crate::jsonc::{self, PStr, Val};
use std::collections::{BTreeSet, HashSet};
use std::ffi::OsString;
use std::rc::Rc;

const CMD_MAX: usize = 8192;
const JOBS_MAX: usize = 16 * 1024 * 1024;

/// The class ids, in the order they are printed.
pub const ORDER: [&str; 10] = [
    "gate",
    "outward",
    "production",
    "credential-value",
    "credential-read",
    "network",
    "opaque",
    "write-outside",
    "read-outside",
    "not-read-only",
];
/// What asks for a command of the session's own.
const OWN_ASKS: [&str; 4] = ["gate", "outward", "production", "credential-value"];
/// The gate families: the first that matches names the gate.
const GATE_FAMILY: [&str; 3] = ["env-write", "infra-write", "deploy"];

/// `$BUILD_DEF_RE`: the files that say what a test or build run executes.
const BUILD_DEF: &str = r"(?:\A|/)(?:GNUmakefile|[Mm]akefile(?:\.[^/]*)?|[^/]*\.mk|package\.json|\.npmrc|\.yarnrc(?:\.yml)?|\.pnpmfile\.c?js|[^/]*\.config\.[cm]?[jt]s|\.babelrc(?:\.[^/]*)?|[Rr]akefile(?:\.rb)?|[^/]*\.rake|Gemfile|gems\.rb|\.bundle/config|[^/]*\.gradle(?:\.kts)?|gradle\.properties|gradle-wrapper\.properties|gradlew|buildSrc/.*|conftest\.py|pytest\.ini|tox\.ini|setup\.cfg|pyproject\.toml|Cargo\.toml|build\.rs|\.cargo/config(?:\.toml)?|rust-toolchain(?:\.toml)?|go\.mod|go\.work|\.envrc|\.gitlab-ci\.yml|\.husky/.*|\.github/workflows/.*|\.circleci/.*)\z";
/// `$SEG_SPLIT`.
const SEGMENTS: &str = r"\|\||&&|[|;&\n]";

const NOT_CHECKED: &str =
    "the test and build definitions could not be checked; a test or build run asks";
const NO_TREE: &str = "outside a git work tree the test and build definitions cannot be checked; a test or build run asks";
const NO_START: &str =
    "the HEAD this session started on is not known for this work tree; a test or build run asks";

/// Whose command it is: `own` comes from an own handoff or this session's summary, and runs under the
/// usual permission rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Own,
    Foreign,
}

/// What [`classify`] is asked beside the command.
#[derive(Clone, Copy)]
pub struct Ask<'a> {
    pub source: Source,
    /// The folder it runs in: absolute.
    pub cwd: &'a PStr,
    /// The log folder with each session's jobs.jsonl.
    pub watch: Option<&'a PStr>,
    /// [`start_heads`]' answer; None: not known, so a test or build run asks.
    pub start_heads: Option<&'a StartHeads>,
}

/// [`classify`]'s answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Risk {
    /// The ids of [`ORDER`] that ask; none: it may run without a question.
    pub classes: Vec<&'static str>,
    /// The outward, gate, production and secret rule ids.
    pub ids: Vec<PStr>,
    /// `read-only`, `recorded`, `test-build` or `own`, for one that asks nothing.
    pub why: Option<&'static str>,
    pub notes: Vec<PStr>,
    /// A pattern could not run: the classes ask, and may not be Perl's.
    pub unsure: Option<String>,
}

impl Risk {
    pub fn asks(&self) -> bool {
        !self.classes.is_empty()
    }
}

/// The commit a session began on, by work tree (its real path); None: the record names none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StartHeads(pub Vec<(PStr, Option<String>)>);

impl StartHeads {
    pub fn of(&self, top: &PStr) -> Option<&str> {
        let one = self.0.iter().find(|(t, _)| util::eq(t, top))?;
        one.1.as_deref()
    }
}

/// `risk`.
pub fn run(argv: &[OsString]) -> i32 {
    cli::main("risk", |out| body(argv, out))
}

fn body(argv: &[OsString], out: &mut cli::Cli) -> Result<i32, End> {
    // no run on Windows has shown its path checks to hold
    if cfg!(windows) {
        return Err(End::Perl);
    }
    let o = cli::opts("risk", None, argv)?;
    if let Some(x) = o.rest().first() {
        return Err(End::Usage(glue(&[&"unexpected argument ", x])));
    }
    let given = |key: &str| o.text(key).filter(|p| !p.b.is_empty());
    let file = given("cmd-file").ok_or_else(|| {
        End::usage(
            "--cmd-file FILE (Write the command to a file first; never pass it on the shell line)",
        )
    })?;
    let source = match o.text("source") {
        None => Source::Foreign,
        Some(x) if util::is(x, "foreign") => Source::Foreign,
        Some(x) if util::is(x, "own") => Source::Own,
        Some(_) => return Err(End::usage("--source own|foreign")),
    };
    let file = sutil::abs_path(file).filter(sutil::is_file);
    let raw = file.and_then(|f| sutil::read_file(&f, Some(CMD_MAX + 1)));
    let raw = raw.ok_or_else(|| End::usage("--cmd-file: not a readable file"))?;
    let cwd = given("cwd").map_or_else(|| Some(sutil::cwd()), sutil::abs_path);
    let cwd = cwd.filter(sutil::is_dir);
    let cwd = cwd.ok_or_else(|| End::usage("--cwd: not a folder"))?;
    let mut c = Sctx::new("risk", &[])?;
    let id = c.resolve_sid(None);
    let r = if raw.len() > CMD_MAX || raw.contains(&0) {
        Risk {
            classes: vec!["opaque"],
            ids: Vec::new(),
            why: None,
            notes: Vec::new(),
            unsure: None,
        }
    } else {
        let cmd = S::text(&raw).with(r"\r?\n\z", "", "");
        if !util::has_nonspace(&cmd.0) {
            return Err(End::usage("--cmd-file: empty command"));
        }
        let sid = (id.degraded != Some("no-session-id")).then_some(&id.sid);
        let heads = start_heads(&c, sid);
        let ask = Ask {
            source,
            cwd: &cwd,
            watch: c.watch.as_ref(),
            start_heads: Some(&heads),
        };
        classify(&mut c.rc, &cmd.0, &ask)?
    };
    // nothing is written yet
    if r.unsure.is_some() {
        return Err(End::Perl);
    }
    let classes: Vec<PStr> = r.classes.iter().map(|x| PStr::ascii(x)).collect();
    if r.asks() {
        out.say(&glue(&[&"risk: ask (", &sutil::join(", ", &classes), &")"]));
        if !r.ids.is_empty() {
            out.say(&glue(&[&"classes: ", &sutil::join(", ", &r.ids)]));
        }
        for n in &r.notes {
            out.say(&glue(&[&"note: ", n]));
        }
    } else {
        out.say_str(&format!("risk: none ({})", r.why.unwrap_or_default()));
    }
    let word = |on: bool, a: &str, b: &str| jsonc::s(if on { a } else { b });
    let row = vec![
        ("source", word(source == Source::Own, "own", "foreign")),
        ("result", word(r.asks(), "ask", "none")),
        (
            "classes",
            Val::Arr(classes.into_iter().map(Val::Str).collect()),
        ),
    ];
    c.log("risk", row);
    Ok(0)
}

// ------------------------------------------------------------------ the spec's patterns

struct Rules {
    gates: Vec<S>,
    outward: Vec<(S, Rc<Re>)>,
    risk: Vec<(S, Rc<Re>)>,
    readonly: Rc<Re>,
    test_build: Rc<Re>,
    protected: Option<Rc<Re>>,
}

fn rules(rc: &RunCtx) -> Result<Rules, End> {
    let sp = rc.spec.as_ref().map_err(|e| {
        let gone = e.ends_with("handoff-spec.json missing");
        End::die(if gone { "spec-missing" } else { "spec-invalid" })
    })?;
    let sp = Some(sp);
    let keys = [
        "readonly_cmd_re",
        "test_build_re",
        "risk_classes",
        "outward_classes",
        "explicit_gate_classes",
        "protected_branch_re",
    ];
    let missing = |k: &str| End::die(&format!("spec-missing {k}"));
    if let Some(k) = keys.into_iter().find(|k| !spec::need(sp, k)) {
        return Err(missing(k));
    }
    let list = |key: &str| -> Vec<(S, Rc<Re>)> {
        let l = match spec::get(sp, key) {
            Some(Val::Arr(l)) => l.as_slice(),
            _ => &[],
        };
        let one = |c: &Val| Some((S(str_at(c, "id")?), spec::pattern(c.get("re")?)?));
        l.iter().filter_map(one).collect()
    };
    let at = |k: &str| spec::regex_at(sp, k);
    // one that is there and does not run here is Perl's
    let must = |k: &str| {
        at(k).ok_or_else(|| match perl::take_failure() {
            Some(_) => End::Perl,
            None => missing(k),
        })
    };
    Ok(Rules {
        gates: spec::strings(sp, "explicit_gate_classes"),
        outward: list("outward_classes"),
        risk: list("risk_classes"),
        readonly: must("readonly_cmd_re")?,
        test_build: must("test_build_re")?,
        protected: at("protected_branch_re"),
    })
}

// ------------------------------------------------------------------ the classes

/// skills::risk::classify: what a command would do that needs a question. Nothing is run or written.
pub fn classify(rc: &mut RunCtx, cmd: &PStr, a: &Ask) -> Result<Risk, End> {
    let before = perl::take_failure();
    let mut r = read(rc, &S(cmd.clone()), a);
    if let (Some(why), Ok(r)) = (perl::take_failure(), &mut r) {
        // no answer can be taken from what was read
        let more = match a.source {
            Source::Own => "gate",
            Source::Foreign => "opaque",
        };
        let has = |x: &&str| *x == more || r.classes.contains(x);
        r.classes = ORDER.into_iter().filter(has).collect();
        (r.why, r.unsure) = (None, Some(why));
    }
    if let Some(why) = before {
        perl::failed(&why);
    }
    r
}

fn read(rc: &mut RunCtx, cmd: &S, a: &Ask) -> Result<Risk, End> {
    let rules = rules(rc)?;
    let forms = forms(cmd);
    let any = |re: &Rc<Re>| forms.iter().any(|f| f.m(re, ""));
    let mut hit: BTreeSet<&'static str> = BTreeSet::new();

    let matched = rules.outward.iter().filter(|(_, re)| any(re));
    let (gates, sent): (Vec<&S>, Vec<&S>) = matched
        .map(|(id, _)| id)
        .partition(|id| rules.gates.contains(id));
    let prod = prod_id(rc, &forms);
    if prod.is_some() {
        hit.insert("production");
    }
    let mut hard: Vec<S> = Vec::new();
    for f in &forms {
        for h in core::secrets_scan(rc, &f.0)?
            .into_iter()
            .filter(|h| h.hard())
        {
            let rule = S(h.rule);
            if !hard.contains(&rule) {
                hard.push(rule);
            }
        }
    }
    if !hard.is_empty() {
        hit.insert("credential-value");
    }
    for (id, re) in &rules.risk {
        if any(re) {
            hit.extend(ORDER.into_iter().find(|x| *id == *x));
        }
    }

    // each segment: read-only, a defined test or build target, or recorded; else not-read-only
    let tree = tree(a.cwd);
    let at = Place {
        cwd: a.cwd,
        top: tree.top.as_ref(),
    };
    let mut build = Build {
        top: at.top,
        heads: a.start_heads,
        note: None,
    };
    let mut recorded: Option<HashSet<S>> = None;
    let mut why: BTreeSet<&'static str> = BTreeSet::new();
    let mut notes: Vec<S> = Vec::new();
    for seg in cmd.split(SEGMENTS, "") {
        let seg = seg.with_all(r"\A\s+|\s+\z", "", "");
        if seg.is_empty() {
            continue;
        }
        if seg.m(&rules.readonly, "") {
            why.insert("read-only");
            if read_outside(&seg, at) {
                hit.insert("read-outside");
            }
            continue;
        }
        if seg.m(&rules.test_build, "") {
            // no record lifts a run that fails a check. The build state comes first: with an index that
            // cannot be read the file is not tracked either, and "could not be checked" is the true note
            let none = "the repository defines no such test or build target here";
            let note = build
                .state()
                .or_else(|| (!defined_target(&seg, at)).then(|| s(none)));
            let Some(note) = note else {
                why.insert("test-build");
                continue;
            };
            notes.push(note);
        } else {
            let known = recorded.get_or_insert_with(|| recorded_commands(a.watch));
            if known.contains(&seg) || known.contains(cmd) {
                // a record lifts not-read-only alone, and nothing while the build state is not clean
                let Some(note) = build.state() else {
                    why.insert("recorded");
                    if write_outside(&seg, at) {
                        hit.insert("write-outside");
                    }
                    continue;
                };
                let too = "; a recorded command asks too";
                notes.push(note.with(r"; a test or build run asks\z", "", too));
            }
        }
        hit.insert("not-read-only");
        if write_outside(&seg, at) {
            hit.insert("write-outside");
        }
    }
    if at.top.is_none() && why.contains("read-only") {
        hit.insert("read-outside");
    }

    let mut ids: Vec<S> = Vec::new();
    let mut id = |x: &S| {
        if !ids.contains(x) {
            ids.push(x.clone());
        }
    };
    let family = GATE_FAMILY
        .iter()
        .find_map(|g| gates.iter().find(|x| ***x == **g));
    if let Some(g) = family.or(gates.first()) {
        hit.insert("gate");
        id(g);
    }
    // about production it is a write, unless it is exactly one read
    if prod.is_some()
        && (!sent.is_empty()
            || !gates.is_empty()
            || forms.iter().any(|f| f.m(approvals::prod::RISK_WRITE, "i"))
            || !prod_read_cmd(cmd, &rules.readonly))
    {
        hit.insert("gate");
        id(&s("prod-write"));
    }
    let push = sent.iter().any(|x| **x == "push" || **x == "force-push");
    if push && (!tree.sure || protected_push(rc, cmd, at, rules.protected.as_ref())) {
        hit.insert("gate");
        id(&s("protected-push"));
    }
    if !sent.is_empty() {
        hit.insert("outward");
        sent.iter().for_each(|x| id(x));
    }
    prod.iter().chain(&hard).for_each(&mut id);

    let own = a.source == Source::Own;
    let asks = |x: &&str| hit.contains(*x) && (!own || OWN_ASKS.contains(x));
    let classes: Vec<&'static str> = ORDER.into_iter().filter(asks).collect();
    if classes.is_empty() {
        let mut lifted = ["recorded", "test-build"].into_iter();
        let lifted = lifted.find(|w| why.contains(w)).unwrap_or("read-only");
        return Ok(Risk {
            classes,
            ids: Vec::new(),
            why: Some(if own { "own" } else { lifted }),
            notes: Vec::new(),
            unsure: None,
        });
    }
    if !classes.contains(&"not-read-only") {
        notes.clear();
    }
    Ok(Risk {
        classes,
        ids: ids.into_iter().map(|x| x.0).collect(),
        why: None,
        notes: notes.into_iter().map(|x| x.0).collect(),
        unsure: None,
    })
}

/// `settings::prod_class(\@forms, skills::core::prod())`: the first class that one of the forms matches.
fn prod_id(rc: &mut RunCtx, forms: &[S]) -> Option<S> {
    if rc.prod.classes.is_empty() {
        let (id, re) = PROD_FALLBACK;
        return forms.iter().any(|f| f.m(re, "")).then(|| s(id));
    }
    let ids = forms
        .iter()
        .filter_map(|f| settings_rules::prod_class(rc, &f.0));
    let ids: Vec<PStr> = ids.collect();
    let place = |id: &PStr| rc.prod.classes.iter().position(|c| util::eq(&c.id, id));
    ids.into_iter().min_by_key(place).map(S)
}

/// skills::risk::_prod_read_cmd: the command is exactly one read: one segment, of the approvals' read
/// grammar or read-only.
fn prod_read_cmd(cmd: &S, readonly: &Rc<Re>) -> bool {
    let c = cmd.with_all(r"\A\s+|\s+\z", "", "");
    let quoted = c.0.b.first().is_none_or(|x| b"`\"'".contains(x));
    !quoted && !c.m(SEGMENTS, "") && (c.m(readonly, "") || approvals::prod::tool_read(&c))
}

/// skills::risk::_forms: the command as written; without quotes and backslashes, as the shell runs it; and
/// that with the first two words of each segment in small letters.
pub fn forms(cmd: &S) -> Vec<S> {
    let mut plain = cmd.with_all(r"\\(.)", "s", "$1");
    plain.0.b.retain(|c| !matches!(c, b'"' | b'\''));
    let mut lower = S(PStr {
        b: Vec::new(),
        utf8: plain.0.utf8,
    });
    // a separator has no letters
    for x in plain.split(r"(\|\||&&|[|;&\n])", "") {
        lower.push(&x.with(r"\A(\s*)(\S+)((?:\s+\S+)?)", "", |c: &Cap<'_>| {
            cat(&[&c.s(1), &c.s(2).lc(), &c.s(3).lc()])
        }));
    }
    let mut out = vec![cmd.clone()];
    for x in [plain, lower] {
        if !out.contains(&x) {
            out.push(x);
        }
    }
    out
}

// ------------------------------------------------------------------ git

/// The work tree a folder is in. `sure`: git said so, or said that there is none.
struct Tree {
    top: Option<PStr>,
    sure: bool,
}

/// `in_git` and `worktree` of skills::gitfacts::where, the latter as a real path.
fn tree(cwd: &PStr) -> Tree {
    let r = gitfacts::ran(&cwd.b, &["rev-parse", "--show-toplevel"], None);
    let top = r.line().map(|l| {
        abs_or(&PStr {
            b: util::posix_form(&l.0.b),
            utf8: l.0.utf8,
        })
    });
    Tree {
        top,
        sure: r.whole() && matches!(r.exit, 0 | 128),
    }
}

/// The state of the test and build definitions, read once.
struct Build<'a> {
    top: Option<&'a PStr>,
    heads: Option<&'a StartHeads>,
    note: Option<Option<S>>,
}

impl Build<'_> {
    /// Why a test or build run asks; None: the definitions are HEAD's and those the session began on.
    fn state(&mut self) -> Option<S> {
        if self.note.is_none() {
            self.note = Some(self.look());
        }
        self.note.clone().flatten()
    }

    fn look(&self) -> Option<S> {
        let Some(top) = self.top else {
            return Some(s(NO_TREE));
        };
        let said = |t: &str, l: &[S]| {
            let l = perl::join(", ", l.iter().take(3));
            let form = "a test or build definition {} ({}); a test or build run asks";
            Some(fmt(form, &[&s(t), &l]))
        };
        match build_dirty(top) {
            None => return Some(s(NOT_CHECKED)),
            Some(l) if !l.is_empty() => return said("differs from HEAD", &l),
            Some(_) => {}
        }
        match start_changed(top, self.heads) {
            Start::Failed => Some(s(NOT_CHECKED)),
            Start::Unknown => Some(s(NO_START)),
            Start::Changed(l) if l.is_empty() => None,
            Start::Changed(l) => said("changed since this session started", &l),
        }
    }
}

/// skills::risk::_build_dirty: the test and build definitions that differ from HEAD in the work tree; None
/// when git could not tell.
fn build_dirty(top: &PStr) -> Option<Vec<S>> {
    let args = ["status", "--porcelain", "--untracked-files=all"];
    let r = gitfacts::ran(&top.b, &args, None);
    if r.exit != 0 || !r.whole() {
        return None;
    }
    let path = |l: S| {
        let p = l.rest(l.offset(3)).with(r"\A.* -> ", "", "");
        p.with_all(r#"\A"|"\z"#, "", "")
    };
    let l = r.out.lines().into_iter().filter(|l| l.len() > 3).map(path);
    Some(l.filter(|p| p.m(BUILD_DEF, "")).collect())
}

enum Start {
    Unknown,
    Failed,
    Changed(Vec<S>),
}

/// skills::risk::_start_changed: the test and build definitions that differ between the commit the session
/// began on and HEAD. A commit git no longer has is an unknown start.
fn start_changed(top: &PStr, heads: Option<&StartHeads>) -> Start {
    let Some(head) = heads.and_then(|h| h.of(top)) else {
        return Start::Unknown;
    };
    let args = [
        "diff",
        "--name-only",
        "--no-renames",
        "-z",
        head,
        "HEAD",
        "--",
    ];
    let r = gitfacts::ran(&top.b, &args, None);
    match r.exit {
        0 if r.whole() => {
            let l = r.out.fields(0).into_iter().filter(|p| !p.is_empty());
            Start::Changed(l.filter(|p| p.m(BUILD_DEF, "")).collect())
        }
        128 if r.whole() => Start::Unknown,
        _ => Start::Failed,
    }
}

/// skills::risk::start_heads: for each work tree the commit of the oldest record that names it, among this
/// session's live records and those of its predecessors through `clear` and `handoff-resume`. Empty
/// without a session, and when a file on the way is one that only Perl's reader takes ([`perls_json`]).
pub fn start_heads(c: &Sctx, sid: Option<&PStr>) -> StartHeads {
    let mut out = StartHeads::default();
    let Some(sid) = sid.filter(|s| !s.b.is_empty()) else {
        return out;
    };
    let mut whole = true;
    let mut of = |sid: &PStr, live: bool| {
        let link = |r: &PStr| glue(&[r, &"/.sessions/", sid, &".lineage.json"]);
        let mut links = c.read_roots().into_iter().map(link);
        whole &= !links.find(sutil::exists).is_some_and(|f| perls_json(&f));
        let named = |r: &Record| {
            let own = str_at(&r.data, "session_id").is_some_and(|x| util::eq(&x, sid));
            own && (r.live || !live) && str_at(&r.data, "worktree").is_some()
        };
        let mut l = c.records(Some(&util::head(sid, 8).b));
        whole &= !l.iter().any(|r| perls_json(&r.path));
        l.retain(named);
        l
    };
    let mut l = of(sid, true);
    let on = |r: &PStr| util::is(r, "clear") || util::is(r, "handoff-resume");
    for p in c.chain(sid, 3).iter().take_while(|p| on(&p.reason)) {
        l.extend(of(&p.sid, false));
    }
    if !whole {
        return out;
    }
    l.sort_by_key(|r| time_of(&r.data));
    for r in l {
        let Some(tree) = str_at(&r.data, "worktree") else {
            continue;
        };
        let tree = abs_or(&tree);
        if out.0.iter().any(|(t, _)| util::eq(t, &tree)) {
            continue;
        }
        let digit = |c: &u8| matches!(c, b'0'..=b'9' | b'a'..=b'f');
        let head = str_at(&r.data, "head").and_then(|h| String::from_utf8(h.b).ok());
        let head = head.filter(|h| (7..=64).contains(&h.len()) && h.as_bytes().iter().all(digit));
        out.0.push((tree, head));
    }
    out
}

/// A file this helper's JSON reader refuses and the skills' Perl one may take: one with a control character
/// written raw. An older start commit may stand in it.
fn perls_json(path: &PStr) -> bool {
    sutil::read_file(path, Some(65536)).is_some_and(|raw| {
        let line = raw.strip_suffix(b"\n").unwrap_or(&raw);
        line.iter().any(|c| *c < 0x20) && sutil::json_decode(&raw).is_none()
    })
}

/// skills::risk::_recorded_commands: the commands of every session's jobs.jsonl.
fn recorded_commands(watch: Option<&PStr>) -> HashSet<S> {
    let mut out = HashSet::new();
    let Some(watch) = watch.filter(|w| sutil::is_dir(w)) else {
        return out;
    };
    let mut left = JOBS_MAX;
    for d in sutil::list_dir(watch) {
        let f = glue(&[watch, &"/", &d, &"/jobs.jsonl"]);
        if !sutil::is_file(&f) {
            continue;
        }
        let Some(t) = sutil::read_text(&f, Some(left)) else {
            continue;
        };
        left = left.saturating_sub(util::length(&t));
        for l in S(t).lines() {
            let row = sutil::json_decode(&l.0.b).filter(util::is_hash);
            let cmd = row.and_then(|r| str_at(&r, "command"));
            out.extend(cmd.filter(|c| !c.b.is_empty()).map(S));
        }
        if left == 0 {
            break;
        }
    }
    out
}

/// git could not say.
struct NotSaid;

/// A name git prints: None when it has none.
fn ask_line(cwd: &PStr, args: &[&str]) -> Result<Option<S>, NotSaid> {
    let r = gitfacts::ran(&cwd.b, args, None);
    if r.whole() && matches!(r.exit, 0 | 1 | 128) {
        Ok(r.line())
    } else {
        Err(NotSaid)
    }
}

/// skills::risk::_protected_push: a push goes to the remote's default branch, a protected one of the spec's
/// or the user's, or to one that cannot be told.
fn protected_push(rc: &mut RunCtx, cmd: &S, at: Place, shipped: Option<&Rc<Re>>) -> bool {
    let segs = cmd.split(SEGMENTS, "");
    segs.iter()
        .any(|seg| to_protected(rc, &words(seg), at, shipped).unwrap_or(true))
}

/// `protected_push` of one segment's words.
fn to_protected(
    rc: &mut RunCtx,
    w: &[S],
    at: Place,
    shipped: Option<&Rc<Re>>,
) -> Result<bool, NotSaid> {
    let Some(git) = w.iter().position(|x| x.lc() == "git") else {
        return Ok(false);
    };
    let Some(push) = w[git + 1..].iter().position(|x| *x == "push") else {
        return Ok(false);
    };
    let args = &w[git + push + 2..];
    if args
        .iter()
        .any(|t| t.m(r"\A--(?:all|mirror|branches)\z", ""))
    {
        return Ok(true);
    }
    let mut pos = args.iter().filter(|t| !t.0.b.starts_with(b"-"));
    let remote = pos.next().cloned().unwrap_or_else(|| s("origin"));
    let refs: Vec<&S> = pos.collect();
    let mut to: Vec<S> = Vec::new();
    for r in &refs {
        let colon = r.0.b.iter().position(|&c| c == b':');
        let mut d = colon.map_or_else(|| (*r).clone(), |i| r.rest(i + 1));
        d.sub(r"\A\+", "", "");
        d.sub(r"\Arefs/heads/", "", "");
        if d.is_empty() && colon != Some(0) {
            return Ok(true);
        }
        if !d.is_empty() && !d.0.b.starts_with(b"refs/tags/") {
            to.push(d);
        }
    }
    if refs.is_empty() {
        to.push(s("HEAD"));
        // the push may go to the upstream's branch under another name
        if at.top.is_some() {
            let args = [
                "rev-parse",
                "--abbrev-ref",
                "--symbolic-full-name",
                "@{upstream}",
            ];
            if let Some(up) = ask_line(at.cwd, &args)? {
                to.extend(up.cap(r"\A[^/]+/(.+)\z", "").map(|c| c.s(1)));
            }
        }
    }
    if to.is_empty() {
        return Ok(false);
    }
    let mut default = None;
    if at.top.is_some() && remote.m(r"\A[A-Za-z0-9._-]+\z", "") {
        let name = String::from_utf8_lossy(&remote.0.b).into_owned();
        let head = format!("refs/remotes/{name}/HEAD");
        let d = ask_line(at.cwd, &["symbolic-ref", "--short", "-q", &head])?;
        let lead = format!("{name}/");
        default = d.map(|d| match d.0.b.strip_prefix(lead.as_bytes()) {
            Some(_) => d.rest(lead.len()),
            None => d,
        });
    }
    for d in to {
        let d = if d == "HEAD" || d == "@" {
            // a detached HEAD or no repository cannot be told
            let head = ["symbolic-ref", "--short", "-q", "HEAD"];
            let now = match at.top {
                Some(_) => ask_line(at.cwd, &head)?,
                None => None,
            };
            let Some(now) = now else { return Ok(true) };
            now
        } else {
            d
        };
        if default.as_ref() == Some(&d)
            || shipped.is_none_or(|re| d.lc().m(re, ""))
            || settings_rules::protected_user(rc, &d.0).is_some()
        {
            return Ok(true);
        }
    }
    Ok(false)
}
