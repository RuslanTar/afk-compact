//! rc: the run context of one helper call (plugin/helper/lib/rc.pm): session id, settings, paths,
//! root checks, the row envelope and the once-per-session markers.
//!
//! A value the callers pass by reference, where Perl keeps package globals. [`RunCtx::init`] reads
//! only: it writes nothing and leaves stdin alone, so a call that must run in Perl
//! ([`NeedsPerl`]) can still be handed over whole (handover.rs). Every command goes through
//! [`RunCtx::start`] (or args::init_sid, which adds the session-id checks and the preamble).
//!
//! Not here, as no command of slices A and B reaches them: `mode`, the old disposable root.
//! A hook reads its settings and roots before stdin, so it names its session later (`set_sid`), and its
//! root checks share one deadline (`init_by`).

use super::ctx::Ctx;
use super::log::{self, Envelope};
use super::paths::{self, Paths};
use super::roots::{Check, Checks, Roots};
use super::settings::{self, Resolved};
use super::settings_read::Flags;
use super::settings_rules::{Extra, Prod, Protected, prod, protected, secret_extra};
use super::spec::Spec;
use super::userre::{Session, Stopped, UserRe};
use super::util;
use crate::args::Stop;
use crate::jsonc::{self, Num, PStr, Val};
use crate::lock::{self, LockErr, Owner};
use crate::plat::fs;
use crate::proc::ident::{self, Claude};
use std::sync::Arc;

/// rc::init's arguments. `sub`: the subcommand, whose time limits the user's patterns get
/// (main.pl's `userre::limits`).
#[derive(Clone, Debug, Default)]
pub struct Init {
    pub sub: &'static str,
    pub sid: Option<Vec<u8>>,
    /// `helper` when not given.
    pub writer: Option<&'static str>,
    /// `unknown` when not given.
    pub actor: Option<PStr>,
    pub flags: Flags,
    /// No root is checked (no git runs), for a command that Perl runs without rc::init: `checks`
    /// refuses every root, and there is no watch folder or old root, so nothing is read or written there
    /// through this context. `roots` still answers the checks the command itself makes.
    pub no_roots: bool,
}

/// The settings hold patterns that Perl may take and this helper does not support: their keys
/// (`ticket_pattern`, `secret_extra_rules:<n>`, `prod_patterns:<n>`, `protected_branches:<n>`), or
/// the spec does in a key the command matches with (`spec:<key>`), or is not the shipped one's shape
/// (`spec:shape`, for `begin` and `publish`).
/// The whole call belongs to Perl.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NeedsPerl(pub Vec<String>);

/// The spec's keys whose patterns a subcommand matches with (`prod_classes` apart, which every run
/// reads).
fn spec_patterns(sub: &str) -> &'static [&'static str] {
    match sub {
        "handoff-state" => &["sentinel_re"],
        "log" | "queue-add" | "sweep" | "checkpoint" | "evidence" | "stash" | "report"
        | "trial-save" => &["secret_rules"],
        "locate" => LOCATE,
        "pin" => MEASURE,
        "save-copy" => SAVE_COPY,
        "reconcile" => RECONCILE,
        "measure" => MEASURE,
        // the hook events (hook/mod.rs)
        "hook.PreCompact" => PRECOMPACT,
        "hook.PostCompact" | "hook.Stop" | "hook.SessionEnd" | "hook.SessionStart" => RECONCILE,
        "risk" => RISK,
        "heal-check" | "inventory" => HEAL,
        "publish" => PUBLISH,
        _ => &[],
    }
}

/// What a document's integrity is read with (detect.pm summary).
const LOCATE: &[&str] = &[
    "marker_re",
    "marker_scopeless_re",
    "sentinel_re",
    "acuity_re",
    "copy_trailers",
];

/// What a saved copy is read with (detect.pm, copies.pm ledger_opts).
const SAVE_COPY: &[&str] = &[
    "secret_rules",
    "marker_re",
    "marker_scopeless_re",
    "sentinel_re",
    "fold_line_re",
    "copy_trailers",
    "none_forms_compaction",
    "carry.tag_re",
];
const RECONCILE: &[&str] = &[
    "secret_rules",
    "marker_re",
    "marker_scopeless_re",
    "sentinel_re",
    "fold_line_re",
    "copy_trailers",
    "none_forms_compaction",
    "carry.tag_re",
    "acuity_re",
];
const PRECOMPACT: &[&str] = &["instr_marker_re", "secret_rules"];
/// The approvals of `measure --compact --copy` (skills/approvals.pm).
///
/// `measure <handoff>` reads a document's integrity and its commands too.
const MEASURE: &[&str] = &[
    "secret_rules",
    "marker_re",
    "marker_scopeless_re",
    "sentinel_re",
    "acuity_re",
    "copy_trailers",
    "approval_re",
    "approval_context_re",
    "carry.tag_re",
    "standing_words_re",
    "readonly_cmd_re",
    "protected_branch_re",
    "outward_classes",
];

/// What a draft is linted with (skills/lint.pm, approvals.pm) and a handoff written with.
const PUBLISH: &[&str] = &[
    "secret_rules",
    "marker_re",
    "marker_scopeless_re",
    "sentinel_re",
    "fold_line_re",
    "copy_trailers",
    "none_forms_compaction",
    "acuity_re",
    "time_re",
    "id_range_re",
    "claim_tags.verified_re",
    "carry.tag_re",
    "private_path_classes",
    "clutter_classes",
    "approval_re",
    "approval_context_re",
    "standing_words_re",
    "readonly_cmd_re",
    "protected_branch_re",
    "outward_classes",
];

/// What skills/risk.rs `classify` reads; `prod_classes` is asked for every command.
const RISK: &[&str] = &[
    "secret_rules",
    "readonly_cmd_re",
    "test_build_re",
    "protected_branch_re",
    "risk_classes",
    "outward_classes",
];

/// What a lost job is judged by (skills/jobs.pm), with `RISK` for a recipe that has no job record.
const HEAL: &[&str] = &[
    "secret_rules",
    "readonly_cmd_re",
    "test_build_re",
    "protected_branch_re",
    "risk_classes",
    "outward_classes",
    "wait.exit_markers",
];

/// Whether canary-baseline.json's `copy_trailers`, which is read beside the spec's, holds a pattern
/// that is Perl's.
fn baseline_trailers_unsupported(ctx: &Ctx) -> bool {
    let raw = fs::read_file(&ctx.asset_path("canary-baseline.json"), None);
    let doc = raw.and_then(|r| jsonc::decode(&r).ok());
    let list = doc.as_ref().and_then(|d| d.get("copy_trailers"));
    list.is_some_and(|l| matches!(l, Val::Arr(_)) && super::spec::left_to_perl(l))
}

/// The run context (module text).
pub struct RunCtx {
    pub ctx: Ctx,
    /// rc::settings; `value(name)` is rc::val.
    pub settings: Resolved,
    pub paths: Paths,
    pub checks: Checks,
    /// The root checks' kept answers, for a check of another path in the same run.
    pub roots: Roots<'static>,
    /// The spec, or spec::load's die text.
    pub spec: Result<Spec, String>,
    pub prod: Prod,
    pub protected: Protected,
    pub extra: Arc<Extra>,
    pub(crate) sid: Option<Vec<u8>>,
    writer: PStr,
    actor: PStr,
    watch: Option<Vec<u8>>,
    legacy: Option<Vec<u8>>,
    legacy_refused: Option<&'static str>,
    claude: Option<Claude>,
    cc: Option<Option<(PStr, &'static str)>>,
    user: UserRe,
    pub(super) rules: Option<Arc<crate::secrets::Rules>>,
    /// Set while this run works in another session's context ([`RunCtx::as_session`]).
    other: Option<Other>,
    /// secrets.pm's $DEADLINE, which the sweep sets while it runs.
    pub scan_deadline: crate::secrets::By,
    noted: Noted,
}

/// What a hook noted for cc_version: the dispatch record it matched and the payload's transcript path.
#[derive(Default)]
struct Noted {
    dispatch: Option<Val>,
    transcript: Option<PStr>,
}

/// The cross-session finish: whose rows are written.
struct Other {
    finished_by: Option<PStr>,
    /// The session's Claude Code process id as its record has it.
    pid: Val,
}

/// rc::emit's options.
#[derive(Clone, Debug)]
pub struct Emit<'a> {
    /// A stream's name (`stream_path`) or a path.
    pub stream: &'a [u8],
    pub actor: Option<PStr>,
    pub writer: Option<PStr>,
    /// A row written later for an earlier event; null: now.
    pub ts: Val,
    /// None: `cc_version`; a null is written as null.
    pub cc_version: Option<Val>,
}

impl Default for Emit<'_> {
    fn default() -> Self {
        Emit {
            stream: b"classic",
            actor: None,
            writer: None,
            ts: Val::Null,
            cc_version: None,
        }
    }
}

/// rc::_ver_ok, exec_version's pattern: `^[0-9]+\.[0-9]+\.[0-9]+([.+-][0-9A-Za-z.+-]*)?\z`.
pub(super) fn version_ok(v: &[u8]) -> bool {
    let mut b = v;
    for part in 0..3 {
        if part > 0 {
            let Some(rest) = b.strip_prefix(b".") else {
                return false;
            };
            b = rest;
        }
        let n = b.iter().take_while(|c| c.is_ascii_digit()).count();
        if n == 0 {
            return false;
        }
        b = &b[n..];
    }
    b.first().is_none_or(|c| matches!(c, b'.' | b'+' | b'-'))
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'+' | b'-'))
}

/// rc::exec_version: the file name of CLAUDE_CODE_EXECPATH when it looks like a version.
pub fn exec_version() -> Option<PStr> {
    let e = util::env("CLAUDE_CODE_EXECPATH").filter(|e| !e.is_empty())?;
    let b = fs::basename(&e);
    version_ok(&b).then(|| PStr::bytes(&b))
}

impl RunCtx {
    /// rc::init for this process's plugin; a call that needs Perl is [`Stop::Perl`], which
    /// args::main hands over.
    pub fn start(a: Init) -> Result<RunCtx, Stop> {
        let ctx = Ctx::of_process().ok_or_else(|| "no plugin root".to_string())?;
        RunCtx::init(ctx, a).map_err(|NeedsPerl(_)| Stop::Perl)
    }

    /// rc::init.
    pub fn init(ctx: Ctx, a: Init) -> Result<RunCtx, NeedsPerl> {
        RunCtx::init_by(ctx, a, None)
    }

    /// rc::init with roots.pm's $DEADLINE, in `timefmt::clock_ms` time: a hook's root checks share it.
    pub fn init_by(ctx: Ctx, a: Init, deadline: Option<i64>) -> Result<RunCtx, NeedsPerl> {
        let read = Read::now(&ctx, &a, Spec::load(&ctx));
        if !read.unsupported.is_empty() {
            return Err(NeedsPerl(read.unsupported));
        }
        Ok(RunCtx::of(ctx, a, deadline, read))
    }

    /// Whose call a hook is, before its stdin is read: the spec it goes on with here, or NeedsPerl. `perls`
    /// names a reason of the caller's own. The settings and the spec alone say it: no root check spends
    /// the call's time on git.
    pub fn route(ctx: &Ctx, a: &Init, perls: Perls) -> Result<Result<Spec, String>, NeedsPerl> {
        let read = Read::now(ctx, a, Spec::load(ctx));
        if !read.unsupported.is_empty() {
            return Err(NeedsPerl(read.unsupported));
        }
        match perls(&read.settings, read.spec.as_ref().ok()) {
            Some(why) => Err(NeedsPerl(vec![why.into()])),
            None => Ok(read.spec),
        }
    }

    /// rc::init of a hook that has read its stdin: the settings and the root checks as they are by now, as
    /// Perl's, and the spec it was routed by. Settings that would make the call Perl's can no longer: it
    /// does less then ([`Read::less`]).
    pub fn init_routed(
        ctx: Ctx,
        a: Init,
        deadline: Option<i64>,
        spec: Result<Spec, String>,
        perls: Perls,
    ) -> RunCtx {
        let mut read = Read::now(&ctx, &a, spec);
        if !read.unsupported.is_empty() || perls(&read.settings, read.spec.as_ref().ok()).is_some()
        {
            read.less();
        }
        RunCtx::of(ctx, a, deadline, read)
    }
}

/// A hook's own reason to be Perl's, by the settings and the spec.
pub type Perls<'a> = &'a dyn Fn(&Resolved, Option<&Spec>) -> Option<&'static str>;

/// The settings and the spec as a call reads them, and what of them only Perl can apply.
struct Read {
    settings: Resolved,
    spec: Result<Spec, String>,
    prod: Prod,
    protected: Protected,
    unsupported: Vec<String>,
}

impl Read {
    /// No use of what only Perl can apply, in a call that has read its stdin: the queue's command is not
    /// run, the rulings' pages and the user's words for a denied call are off, a ticket is read by the
    /// shipped pattern, and with a spec the watcher cannot match it is off. An entry of prod_patterns or
    /// protected_branches that cannot be applied holds for everything: it only asks more. One of
    /// secret_extra_rules withholds already (user_secrets.rs).
    fn less(&mut self) {
        let empty = || Val::Str(PStr::ascii(""));
        for key in ["queue_cmd", "deny_class_patterns", "ticket_pattern"] {
            self.settings.put(key, empty());
        }
        self.settings.put("rulings_pages", Val::Num(Num::Iv(0)));
        let watch = |s: &Spec| crate::watch::spec::left_to_perl(s.doc()).is_empty();
        if !self.spec.as_ref().is_ok_and(watch) {
            self.settings.put("watcher", jsonc::s("off"));
        }
        self.prod.hold_unsupported();
        self.protected.hold_unsupported();
    }

    fn now(ctx: &Ctx, a: &Init, spec: Result<Spec, String>) -> Read {
        let settings = settings::resolve(ctx, &a.flags);
        let prod = prod(
            settings.value("unattended_prod_reads"),
            settings.value("prod_patterns"),
            spec.as_ref().ok(),
        );
        let protected = protected(settings.value("protected_branches"));
        let places = |key: &str, l: &[usize]| -> Vec<String> {
            l.iter().map(|n| format!("{key}:{n}")).collect()
        };
        let mut unsupported = settings.unsupported.clone();
        unsupported.extend(places("prod_patterns", &prod.unsupported));
        unsupported.extend(places("protected_branches", &protected.unsupported));
        if prod.spec_unsupported {
            unsupported.push("spec:prod_classes".into());
        }
        // these two hold the user's ledger: nothing of a spec that is not the shipped one's shape is answered here
        let whole = || spec.as_ref().is_ok_and(Spec::as_shipped);
        if matches!(a.sub, "begin" | "publish") && !whole() {
            unsupported.push("spec:shape".into());
        }
        if let Ok(s) = &spec {
            let keys = spec_patterns(a.sub).iter().filter(|k| s.unsupported(k));
            unsupported.extend(keys.map(|k| format!("spec:{k}")));
            if spec_patterns(a.sub).contains(&"copy_trailers") && baseline_trailers_unsupported(ctx)
            {
                unsupported.push("baseline:copy_trailers".into());
            }
            // a mark of a rule with no text for an id can decide whether a draft fits
            let rules = s.get("secret_rules");
            if a.sub == "queue-add" && rules.is_ok_and(crate::secrets::has_nameless_rule) {
                unsupported.push("spec:secret_rules".into());
            }
        }
        // the commands that match relaunch_allow (jobs.pm) or count its entries (status)
        if matches!(a.sub, "heal-check" | "inventory" | "status") {
            let r = super::settings_rules::relaunch(ctx, &settings);
            unsupported.extend(places("relaunch_allow", &r.unsupported));
        }
        Read {
            settings,
            spec,
            prod,
            protected,
            unsupported,
        }
    }
}

impl RunCtx {
    fn of(ctx: Ctx, a: Init, deadline: Option<i64>, read: Read) -> RunCtx {
        let Read {
            settings,
            spec,
            prod,
            protected,
            ..
        } = read;
        let extra = Arc::new(secret_extra(settings.value("secret_extra_rules")));
        let paths = paths::for_settings(&ctx, &settings);
        let mut roots = Roots::host();
        roots.deadline = deadline;
        let checks = if a.no_roots {
            let none = || Check::refused("root-unchecked");
            Checks {
                handoff_root: none(),
                log_dir: none(),
                disposable_root: none(),
            }
        } else {
            roots.check(&paths)
        };
        // the watch folder in force: log_dir, else the default root's when log_dir is refused
        let mut watch = paths.watch.clone();
        if a.no_roots {
            watch = None;
        } else if !checks.log_dir.ok {
            let def = &paths.watch_default;
            let ok = roots.check_path(Some(def)).ok && watch.as_deref().unwrap_or(b"") != def;
            watch = ok.then(|| def.clone());
        }
        // the old default root: read, never written, and only when the checks take it
        let (mut legacy, mut legacy_refused) = (None, None);
        if let Some(l) = paths.legacy.as_ref().filter(|_| !a.no_roots) {
            let c = roots.check_path(Some(l));
            if c.ok {
                legacy = Some(l.clone());
            } else {
                legacy_refused = c.reason;
            }
        }
        RunCtx {
            ctx,
            settings,
            paths,
            checks,
            roots,
            spec,
            prod,
            protected,
            extra,
            sid: a.sid,
            writer: PStr::ascii(a.writer.unwrap_or("helper")),
            actor: a.actor.unwrap_or_else(|| PStr::ascii("unknown")),
            watch,
            legacy,
            legacy_refused,
            claude: None,
            cc: None,
            user: UserRe::for_sub(a.sub),
            rules: None,
            other: None,
            noted: Noted::default(),
            scan_deadline: None,
        }
    }

    pub fn sid(&self) -> Option<&[u8]> {
        self.sid.as_deref()
    }

    /// rc::set_sid.
    pub fn set_sid(&mut self, sid: &[u8]) {
        self.sid = Some(sid.to_vec());
    }

    /// rc::note_dispatch: the dispatch record this call matched, the first source of cc_version when the
    /// mod wrote it.
    pub fn note_dispatch(&mut self, rec: Option<&Val>) {
        self.noted.dispatch = rec.cloned();
        self.cc = None;
    }

    /// rc::note_transcript: the payload's transcript path, a source of cc_version; an empty one, a list
    /// and an object note nothing.
    pub fn note_transcript(&mut self, path: Option<&Val>) {
        if let Some(p) = path.and_then(util::plain).filter(|p| !p.b.is_empty()) {
            self.noted.transcript = Some(p);
            self.cc = None;
        }
    }

    /// rc::root: the effective handoff root, which writers use.
    pub fn root(&self) -> Option<&[u8]> {
        self.paths.root.as_deref()
    }

    /// rc::watch: None when neither log_dir nor its default may hold logs.
    pub fn watch(&self) -> Option<&[u8]> {
        self.watch.as_deref()
    }

    /// rc::sid_dir: `<watch>/<sid>`.
    pub fn sid_dir(&self) -> Option<Vec<u8>> {
        Some(util::join(&[self.watch()?, b"/", self.sid()?]))
    }

    /// The check of a root key: `handoff_root`, `log_dir` or `disposable_root`.
    pub fn check(&self, key: &str) -> &Check {
        match key {
            "handoff_root" => &self.checks.handoff_root,
            "log_dir" => &self.checks.log_dir,
            "disposable_root" => &self.checks.disposable_root,
            _ => panic!("no root key {key}"),
        }
    }

    pub fn root_ok(&self, key: &str) -> bool {
        self.check(key).ok
    }

    pub fn root_reason(&self, key: &str) -> Option<&'static str> {
        self.check(key).reason
    }

    /// rc::legacy: the old default root, to read.
    pub fn legacy(&self) -> Option<&[u8]> {
        self.legacy.as_deref()
    }

    /// rc::legacy_refused: why an old default root was skipped.
    pub fn legacy_refused(&self) -> Option<&'static str> {
        self.legacy_refused
    }

    /// rc::read_roots: the effective root, then the old one: for the same name the first wins.
    pub fn read_roots(&self) -> Vec<&[u8]> {
        [self.root(), self.legacy()].into_iter().flatten().collect()
    }

    /// rc::finished_by: the finisher's sid8 while this run works for another session: every row
    /// written then carries it.
    pub fn finished_by(&self) -> Option<&PStr> {
        self.other.as_ref()?.finished_by.as_ref()
    }

    /// rc::as_session: `f` in session `sid`'s context (its folder and streams), the Claude Code process
    /// taken from its record's `pid` and `pid_lstart` (None: neither); this run's own context is back
    /// afterwards, whatever `f` answers. [`RunCtx::claude`] gives pid 0 there when the record's is no number.
    pub fn as_session<T>(
        &mut self,
        sid: &[u8],
        finished_by: Option<&PStr>,
        process: Option<(Val, Val)>,
        f: impl FnOnce(&mut RunCtx) -> T,
    ) -> T {
        let (pid, lstart) = process.unwrap_or((Val::Null, Val::Null));
        let claude = Claude {
            pid: util::number_of(Some(&pid)) as i64,
            lstart: Some(lstart).filter(|l| *l != Val::Null),
            found: false,
        };
        let other = Other {
            finished_by: finished_by.cloned(),
            pid,
        };
        let sid = self.sid.replace(sid.to_vec());
        let claude = self.claude.replace(claude);
        let cc = std::mem::take(&mut self.cc);
        let noted = std::mem::take(&mut self.noted);
        let other = self.other.replace(other);
        let r = f(self);
        (self.sid, self.claude, self.cc, self.other) = (sid, claude, cc, other);
        self.noted = noted;
        r
    }

    /// lock::with for this run: its `lock_stale` row, then `f`, both with this context.
    pub fn with_lock<T>(
        &mut self,
        path: &[u8],
        owner: &Owner,
        wait_ms: u64,
        f: impl FnOnce(&mut RunCtx) -> T,
    ) -> Result<T, LockErr> {
        let name = Val::Str(PStr::bytes(&fs::basename(path)));
        let stale = |rc: &mut RunCtx, why: &str| {
            let row = vec![("lock", name.clone()), ("reason", jsonc::s(why))];
            rc.emit("lock_stale", row);
        };
        lock::with_ctx(self, path, owner, wait_ms, stale, f)
    }

    /// rc::claude.
    pub fn claude(&mut self) -> &Claude {
        if self.claude.is_none() {
            self.claude = Some(ident::claude_pid(self.sid_dir().as_deref()));
        }
        self.claude.as_ref().expect("set above")
    }

    /// rc::cc_version and cc_version_src: Claude Code's version and where it is from: `mod` (the noted
    /// dispatch record of the mod's), `exec` (CLAUDE_CODE_EXECPATH), `transcript` (the newest row of the
    /// noted one), else `mirror` (<watch>/version.json).
    pub fn cc_version(&mut self) -> Option<(PStr, &'static str)> {
        if self.cc.is_none() {
            self.cc = Some(self.read_cc_version());
        }
        self.cc.clone().flatten()
    }

    fn read_cc_version(&self) -> Option<(PStr, &'static str)> {
        if let Some(d) = &self.noted.dispatch {
            let channel = d.get("channel").and_then(util::scalar);
            let v = util::plain_at(d, "cc_version").filter(|v| version_ok(&v.b));
            if let Some(v) = v.filter(|_| channel.is_some_and(|c| c.b.starts_with(b"mod-"))) {
                return Some((v, "mod"));
            }
        }
        if let Some(v) = exec_version() {
            return Some((v, "exec"));
        }
        let noted = self.noted.transcript.as_ref();
        if let Some(v) = noted.and_then(|t| super::transcript_version::version(&t.b)) {
            return Some((v, "transcript"));
        }
        let raw = fs::read_file(&util::join(&[self.watch()?, b"/version.json"]), None)?;
        let j = jsonc::decode(&raw).ok().filter(util::is_hash)?;
        let v = util::plain_at(&j, "lastVersion").filter(|v| version_ok(&v.b))?;
        Some((v, "mirror"))
    }

    /// rc::stream_path: `classic`, `mod`, `compactions`, `paths`, `alerts`, or a path as given;
    /// None for another name and with no watch folder.
    pub fn stream_path(&self, stream: &[u8]) -> Option<Vec<u8>> {
        let watch = self.watch()?;
        if stream.contains(&b'/') {
            return Some(stream.to_vec());
        }
        let end: &[u8] = match stream {
            b"classic" => b".classic.jsonl",
            b"mod" => b".jsonl",
            b"compactions" => b"/compactions.jsonl",
            b"paths" => b"/paths.jsonl",
            b"alerts" => b".alerts.jsonl",
            _ => return None,
        };
        let sid = self.sid().unwrap_or(b"unknown");
        Some(util::join(&[watch, b"/", sid, end]))
    }

    /// A row's `pid`: this run's Claude Code process, or what another session's record has.
    pub fn process_id(&mut self) -> Val {
        match &self.other {
            Some(o) => o.pid.clone(),
            None => Val::Num(Num::Iv(self.claude().pid)),
        }
    }

    /// rc::envelope.
    pub fn envelope(&mut self, o: &Emit) -> Envelope {
        let pid = self.process_id();
        let cc_version = match &o.cc_version {
            Some(v) => v.clone(),
            None => self.cc_version().map_or(Val::Null, |(v, _)| Val::Str(v)),
        };
        let or = |v: &Option<PStr>, d: &PStr| Val::Str(v.clone().unwrap_or_else(|| d.clone()));
        Envelope {
            ts: o.ts.clone(),
            sid: self.sid().map_or(Val::Null, |s| Val::Str(PStr::bytes(s))),
            actor: or(&o.actor, &self.actor),
            writer: or(&o.writer, &self.writer),
            pid,
            cc_version,
            turn_seq: Val::Null,
        }
    }

    /// rc::emit to the classic stream: one row, its fields in order. False when it was not
    /// written (no watch folder, a row over 4 KB, a folder that cannot be written).
    pub fn emit(&mut self, ev: &str, fields: Vec<(&str, Val)>) -> bool {
        self.emit_with(ev, fields, &Emit::default())
    }

    /// rc::emit with its options.
    pub fn emit_with(&mut self, ev: &str, fields: Vec<(&str, Val)>, o: &Emit) -> bool {
        let Some(path) = self.stream_path(o.stream) else {
            return false;
        };
        let mut fields = fields;
        if let Some(by) = self.finished_by() {
            fields.push(("finished_by", Val::Str(by.clone())));
        }
        let c = self.envelope(o);
        let row = log::row(&self.ctx, ev, jsonc::obj(fields), c);
        log::append(&path, &row).is_ok()
    }

    /// rc::once: true the first time for this session (`<sid dir>/once/<name>` made exclusively).
    /// The name is ASCII.
    pub fn once(&self, name: &str) -> bool {
        let Some(d) = self.sid_dir() else {
            return false;
        };
        let name: String = name
            .chars()
            .map(|c| match c {
                '.' | '_' | '-' => c,
                c if c.is_ascii_alphanumeric() => c,
                _ => '_',
            })
            .collect();
        let path = util::join(&[&d, b"/once/", name.as_bytes()]);
        crate::lock::write_excl(&path, b"", 0o600).unwrap_or(false)
    }

    /// rc::preamble: the rows every command writes once a session: test mode, a root in git, two
    /// settings entries, the settings' notes, values that count for nothing.
    pub fn preamble(&mut self) {
        if self.sid_dir().is_none() {
            return;
        }
        if crate::seams::test_mode() && self.once("test_mode") {
            self.emit("test_mode", Vec::new());
        }
        for key in ["handoff_root", "log_dir", "disposable_root"] {
            let c = self.check(key);
            let (ok, reason) = (c.ok, c.reason);
            let tell = if ok {
                c.ignored
            } else {
                matches!(reason, Some("root-in-git" | "root-in-planning"))
            };
            if tell && self.once(&format!("root_in_git.{key}")) {
                let mut f = vec![("key", jsonc::s(key)), ("ignored", Val::Bool(ok))];
                if !ok {
                    f.push(("reason", jsonc::opt_str(reason)));
                }
                self.emit("root_in_git", f);
            }
        }
        if self.settings.ambiguous && self.once("config_ambiguous") {
            self.emit(
                "config_ambiguous",
                vec![("candidates", jsonc::s("several"))],
            );
        }
        let mut legacy = self.settings.legacy.clone();
        legacy.sort_unstable();
        for (key, note) in legacy {
            self.note(key, note, "legacy");
        }
        for n in self.settings.notes.clone() {
            let Some((key, what)) = n.split_once(": ") else {
                continue;
            };
            if key.is_empty() || !key.bytes().all(|c| c == b'_' || c.is_ascii_lowercase()) {
                continue;
            }
            match what {
                "settings file only" => self.note(key, "settings-file-only", ""),
                "CLAUDE_CONFIG_DIR is not ~/.claude, safe value used" => {
                    self.note(key, "config-dir-not-home", "config-dir");
                }
                "HOME is not the account home, safe value used" => {
                    self.note(key, "home-not-account", "home");
                }
                "not off, shadow or on, off used" if key == "restart_on_update" => {
                    self.invalid(key, None);
                }
                _ => {}
            }
        }
        if self.prod.reads_invalid {
            self.invalid("unattended_prod_reads", None);
        }
        for at in self.prod.invalid.clone() {
            self.invalid("prod_patterns", Some(at));
        }
        for at in self.protected.invalid.clone() {
            self.invalid("protected_branches", Some(at));
        }
    }

    /// A `config_note` row, once a session for the key and `mark`.
    fn note(&mut self, key: &str, note: &str, mark: &str) {
        let dot = if mark.is_empty() { "" } else { "." };
        if self.once(&format!("config_note.{key}{dot}{mark}")) {
            let f = vec![("key", jsonc::s(key)), ("note", jsonc::s(note))];
            self.emit("config_note", f);
        }
    }

    /// A `config_invalid` row: the key and the entry's place, never the value.
    fn invalid(&mut self, key: &str, at: Option<usize>) {
        let mut f = vec![("key", jsonc::s(key))];
        let mut tag = format!("config_invalid.{key}");
        if let Some(at) = at {
            f.push(("index", number(at)));
            tag.push_str(&format!(".{at}"));
        }
        if self.once(&tag) {
            self.emit("config_invalid", f);
        }
    }

    /// Runs `f` with the state of the user's patterns (userre) and this run as its session.
    pub fn with_re<T>(&mut self, f: impl FnOnce(&mut UserRe, &mut RunCtx) -> T) -> T {
        let mut user = std::mem::take(&mut self.user);
        let r = f(&mut user, self);
        self.user = user;
        r
    }
}

/// A count or a place as a JSON number.
pub fn number(n: usize) -> Val {
    Val::Num(Num::Iv(i64::try_from(n).unwrap_or(i64::MAX)))
}

/// userre's rows and markers go to this run's session.
impl Session for RunCtx {
    fn dir(&self) -> Option<Vec<u8>> {
        self.sid_dir()
    }

    fn stopped(&mut self, s: &Stopped) {
        let why = s.why.text();
        if self.once(&format!("regex_timeout.{}.{}.{why}", s.key, s.at)) {
            let f = vec![
                ("key", jsonc::s(&s.key)),
                ("index", number(s.at)),
                ("why", jsonc::s(why)),
            ];
            self.emit("regex_timeout", f);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shipped spec is this helper's for every command; a changed pattern of each kind that is on
    /// no list is Perl's.
    #[test]
    fn a_spec_only_perl_can_read_is_found() {
        let root = crate::testkit::repo_dir().join("plugin");
        let mut ctx = Ctx::load(&fs::os_text(root.as_os_str()));
        let spec = Spec::load(&ctx).unwrap();
        assert!(!baseline_trailers_unsupported(&ctx));
        for sub in [
            "handoff-state",
            "log",
            "sweep",
            "checkpoint",
            "save-copy",
            "reconcile",
            "measure",
        ] {
            assert!(!spec_patterns(sub).is_empty(), "{sub}");
            for key in spec_patterns(sub) {
                assert!(!spec.unsupported(key), "{sub}: {key}");
                let top = key.split('.').next().unwrap_or(key);
                assert!(spec.has(top), "{sub}: {key}");
            }
        }
        let d = crate::testkit::fresh_dir("rc-spec").unwrap();
        std::fs::create_dir(d.join("assets")).unwrap();
        ctx.root = fs::os_text(d.as_os_str());
        let odd = r#"{"marker_re":"(?i)x","copy_trailers":["^ok$","^x.*$"],"carry":{"tag_re":"\\d"},
            "none_forms_compaction":{"a":["^x$"],"b":["x$|y"]},"outward_classes":[{"id":"\\d","re":"a"},{"re":"\\d"}],
            "fold_line_re":"^a (b)$","acuity_re":"("}"#;
        std::fs::write(d.join("assets/handoff-spec.json"), odd).unwrap();
        std::fs::write(
            d.join("assets/canary-baseline.json"),
            r#"{"copy_trailers":["\\d"]}"#,
        )
        .unwrap();
        let spec = Spec::load(&ctx).unwrap();
        let mut left: Vec<&str> = [SAVE_COPY, RECONCILE, MEASURE].concat();
        left.retain(|k| spec.unsupported(k));
        left.sort_unstable();
        left.dedup();
        let want = ["carry.tag_re", "copy_trailers", "fold_line_re", "marker_re"];
        let more = ["none_forms_compaction", "outward_classes"];
        assert_eq!(left, [&want[..], &more[..]].concat());
        assert!(baseline_trailers_unsupported(&ctx));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
