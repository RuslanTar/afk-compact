//! begin: `begin` (plugin/helper/lib/skills/begin.pm): makes the stage `<bucket>/.staging/<sid8>-<nonce>/`
//! with its settings.json, and prints one JSON object of at most 3 KB (begin_fit.rs). The whole reply is in
//! the stage's begin-full.json.

use super::begin_fit::{fit, json_lines, num};
use super::cli::{self, End, Opts};
use super::core_queue::Mode;
use super::perl::{self, S};
use super::sctx::{self, Identity, Link, Sctx};
use super::store_lists::{self, Listed};
use super::sutil::{self, glue, str_at};
use super::workfacts::{self, Where, Work};
use super::{core, core_calls, gitfacts, live, pins, spec, stamp, stamps, store};
use crate::corelib::gsd::Hash;
use crate::corelib::{handoff_turn, lock_view, nonce, plugver, repomode, settings_read, util};
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::OsKind;
use crate::plat::fs::{self, Died};
use std::collections::HashSet;
use std::ffi::OsString;
use std::io::{BufRead, Read, Seek, SeekFrom};

/// $REUSE_WINDOW_MIN.
const REUSE_WINDOW_MIN: i64 = 15;
/// $FULL_NAME.
const FULL_NAME: &str = "begin-full.json";
const INFLIGHT_SHOW: usize = 8;
const TMP_SHOW: usize = 20;
/// paths.jsonl is read from its last this many bytes.
const PATHS_READ_MAX: u64 = 1024 * 1024;

/// The settings a flag may give, and the ones the reply shows.
const FLAGS: [(&str, &str); 5] = [
    ("root", "handoff_root"),
    ("disposable-root", "disposable_root"),
    ("keep-days", "disposable_keep_days"),
    ("quota-mb", "evidence_quota_mb"),
    ("queue-cmd", "queue_cmd"),
];

pub fn text(p: &PStr) -> Val {
    Val::Str(p.clone())
}

fn opt(p: Option<&PStr>) -> Val {
    p.map_or(Val::Null, text)
}

fn int(n: Option<i64>) -> Val {
    n.map_or(Val::Null, |n| Val::Num(Num::Iv(n)))
}

/// `defined $v && $v`.
fn on(p: Option<&PStr>) -> Option<&PStr> {
    p.filter(|p| !p.b.is_empty() && p.b != b"0")
}

/// skills::begin::slug.
fn slug(t: Option<&PStr>) -> Option<String> {
    let t = t.filter(|t| !sutil::unset_value(Some(t)))?;
    let s = crate::corelib::bucket::slug(t);
    let s = s.trim_end_matches('-').to_string();
    (!s.is_empty()).then_some(s)
}

pub fn run(argv: &[OsString]) -> i32 {
    cli::main("begin", |out| {
        let o = cli::opts("begin", None, argv)?;
        if let Some(a) = o.rest().first() {
            return Err(stamp::unexpected(a));
        }
        let reply = begin(&o)?;
        out.say(&reply);
        Ok(0)
    })
}

/// Where the handoff goes.
#[derive(Clone)]
struct Bucket {
    path: PStr,
    source: Val,
}

/// The stage and its handoff's name.
struct Place {
    stage: PStr,
    nonce: PStr,
    stem: PStr,
    /// An open handoff turn's own stage, bound before this call.
    resumed: bool,
}

/// What the call is about.
struct Base {
    now: i64,
    cwd: PStr,
    id: Identity,
    chain: Vec<Link>,
    lineage: Val,
    w: Where,
    work: Option<Work>,
    topic: Option<String>,
}

fn begin(o: &Opts) -> Result<PStr, End> {
    let flags: Vec<_> = FLAGS.iter().map(|(f, k)| (*k, o.text(f))).collect();
    let mut c = Sctx::new("begin", &flags)?;
    if let Some(why) = core::roots_check(&c) {
        return Err(End::refuse(why));
    }
    let now = sutil::now();
    let cwd = o.text("cwd").cloned().unwrap_or_else(sutil::cwd);
    if cwd.b.is_empty() {
        // Perl dies later, in File::Basename and with a line of its own code
        return Err(End::die("fileparse(): need a valid pathname"));
    }
    let cwd = sutil::abs_or(&cwd);
    let id = c.resolve_sid(o.text("sid"));
    let lineage = c.lineage_of(&id.sid).unwrap_or(Val::Map(Vec::new()));
    let chain = c.chain(&id.sid, 3);
    let (w, work) = workfacts::facts(&cwd);
    let b = Base {
        now,
        cwd,
        id,
        chain,
        lineage,
        w,
        work,
        topic: slug(o.text("topic")),
    };
    let (mut bucket, repin) = bucket_of(&mut c, &b, o.flag("topic-explicit"))?;
    let sid_dir = core_calls::sid_dir(&c);
    let ht = sid_dir
        .as_ref()
        .and_then(|d| handoff_turn::open_for_begin(&d.b));
    let ht = ht.map(|h| sutil::text_deep(&h));
    let place = stage_of(&c, &b, &mut bucket, sid_dir.as_ref(), ht.as_ref())?;
    reply(&mut c, &b, &bucket, repin, &place, ht.as_ref(), &flags)
}

/// The pin, its lineage, the branch, the topic; `--topic-explicit` takes the topic's unless another live
/// session holds it.
fn bucket_of(c: &mut Sctx, b: &Base, explicit: bool) -> Result<(Bucket, Option<Val>), End> {
    let topic = b.topic.as_deref().map(PStr::ascii);
    let r = core_calls::bucket_resolve(&mut c.rc, &b.id.sid, &b.cwd, topic.as_ref())?;
    let now = Bucket {
        path: r.path,
        source: jsonc::s(r.source.label()),
    };
    // a topic `0` is none to Perl's test
    let Some(topic) = topic.filter(|t| explicit && t.b != b"0") else {
        return Ok((now, None));
    };
    let want = glue(&[&c.root, &"/", &b.w.repo, &"/", &topic]);
    if util::eq(&want, &now.path) {
        return Ok((now, None));
    }
    if let Some(holder) = bucket_holder(c, &want, &b.id.sid) {
        let r = vec![
            ("result", jsonc::s("refused")),
            ("held_by", jsonc::s(&holder)),
        ];
        return Ok((now, Some(jsonc::map(r))));
    }
    let from = text(&rel(c, &now.path));
    let to = Bucket {
        path: want,
        source: jsonc::s("topic-explicit"),
    };
    let r = vec![("result", jsonc::s("ok")), ("from", from)];
    Ok((to, Some(jsonc::map(r))))
}

/// The stage bound to the open handoff turn (one handoff a turn), else a new one.
fn stage_of(
    c: &Sctx,
    b: &Base,
    bucket: &mut Bucket,
    sid_dir: Option<&PStr>,
    ht: Option<&Val>,
) -> Result<Place, End> {
    let turn = sid_dir.zip(ht.and_then(|h| str_at(h, "ht")));
    if let Some((d, ht)) = &turn
        && let Some(s) = handoff_turn::stage_of(&d.b, &ht.b)
        && let Some(p) = bound(util::text(&s), bucket)
    {
        return Ok(p);
    }
    let staging = glue(&[&bucket.path, &"/.staging"]);
    let mut new = None;
    for _ in 0..5 {
        let n = nonce::draw(Some(&b.id.sid.b), c.rc.watch())?;
        let s = glue(&[&staging, &"/", &b.id.sid8, &"-", &n]);
        if !sutil::exists(&s) {
            new = Some((n, s));
            break;
        }
    }
    let (n, stage) = new.ok_or_else(|| End::die("stage: no free nonce"))?;
    sutil::mkdir_p(&staging)?;
    let made = fs::path(&stage.b);
    #[cfg_attr(windows, allow(unused_mut))]
    let mut dir = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
    dir.create(&made)
        .map_err(|e| Died::at("stage", &stage.b, &e))?;
    util::set_mode(&made, 0o700);
    let own = || slug(Some(&sutil::basename(&bucket.path)));
    let name = b.topic.clone().or_else(own);
    let name = name.unwrap_or_else(|| "handoff".into());
    let stem = format!("{}_{}_{name}", stamps::stem_time(Some(b.now)), b.id.sid8);
    if let Some((d, ht)) = &turn {
        let (s, was) = handoff_turn::bind_stage(&d.b, &ht.b, &stage.b)?;
        // another begin bound this turn first: its stage is used, and this one stays empty
        if was && let Some(p) = bound(util::text(&s), bucket) {
            return Ok(p);
        }
    }
    Ok(Place {
        stage,
        nonce: PStr::ascii(&n),
        stem: PStr::ascii(&stem),
        resumed: false,
    })
}

/// A stage that a handoff turn is bound to, and its bucket; None when it holds no settings of begin's.
fn bound(stage: PStr, bucket: &mut Bucket) -> Option<Place> {
    let m = stage_meta(&stage)?;
    let word = |k: &str| str_at(&m, k).unwrap_or_else(|| PStr::ascii(""));
    bucket.path = word("bucket");
    if m.at("bucket_source").defined() {
        bucket.source = m.at("bucket_source").clone();
    }
    Some(Place {
        nonce: word("nonce"),
        stem: word("stem"),
        stage,
        resumed: true,
    })
}

/// skills::begin::_stage_meta.
fn stage_meta(stage: &PStr) -> Option<Val> {
    if !sutil::is_dir(stage) {
        return None;
    }
    let raw = sutil::read_file(&glue(&[stage, &"/settings.json"]), Some(262_144))?;
    let d = sutil::json_decode(&raw).filter(util::is_hash)?;
    ["nonce", "stem", "bucket"]
        .iter()
        .all(|k| util::truthy(d.get(k)))
        .then_some(d)
}

/// The document the new handoff carries on from, and the ones beside it.
struct Carry {
    /// Every handoff of the bucket, the newest first.
    docs: Vec<Listed>,
    /// Indexes into `docs`: the newest that is no import, this session's newest, the newest of its
    /// chain (this session or a predecessor), and all of the chain.
    base: Option<usize>,
    own: Option<usize>,
    chain: Vec<usize>,
    kind: Option<&'static str>,
}

fn sid_of(d: &Listed) -> PStr {
    let s = d.parsed.get("session_id").cloned();
    s.unwrap_or_else(|| PStr::ascii(""))
}

fn carry(c: &Sctx, b: &Base, bucket: &PStr) -> Carry {
    let mut docs: Vec<Listed> = store_lists::twin_buckets(c, bucket)
        .iter()
        .flat_map(|p| store_lists::docs_in(p, false))
        .filter(|d| store_lists::is_handoff(d))
        .collect();
    docs.sort_by(|x, y| {
        let t = y.epoch.unwrap_or(0).cmp(&x.epoch.unwrap_or(0));
        t.then_with(|| y.path.key_form().cmp(&x.path.key_form()))
    });
    let is_own = |d: &Listed| util::eq(&sid_of(d), &b.id.sid);
    let is_pred = |d: &Listed| b.chain.iter().any(|l| util::eq(&l.sid, &sid_of(d)));
    let cands: Vec<usize> = (0..docs.len())
        .filter(|&i| !store_lists::imported(&docs[i]))
        .collect();
    let of = |f: &dyn Fn(&Listed) -> bool| -> Vec<usize> {
        cands.iter().copied().filter(|&i| f(&docs[i])).collect()
    };
    let own = of(&is_own).first().copied();
    let chain = of(&|d| is_own(d) || is_pred(d));
    let base = cands.first().copied();
    let kind = base.map(|i| match &docs[i] {
        d if is_own(d) => "own",
        d if is_pred(d) => "chain",
        _ => "foreign",
    });
    Carry {
        base,
        own,
        chain,
        kind,
        docs,
    }
}

/// skills::begin::_doc_stamp.
fn doc_stamp(d: &Listed) -> Option<PStr> {
    match d.epoch {
        Some(e) => Some(PStr::ascii(&stamps::stamp(Some(e)))),
        None => d.parsed.get("date").cloned(),
    }
}

/// skills::begin::next_ids: of each prefix the highest number in the documents plus 1.
fn next_ids(docs: &[&Listed]) -> Val {
    let mut max = [("U", 0), ("D", 0), ("X", 0)];
    for d in docs {
        let t = S(d.parsed.body.clone());
        for m in t.all(r"(?<![A-Za-z0-9])([UDX])-([0-9]{1,6})(?![0-9])", "") {
            let slot = max.iter_mut().find(|(k, _)| m.s(1) == *k);
            if let Some(slot) = slot {
                slot.1 = slot.1.max(m.s(2).num());
            }
        }
    }
    jsonc::map(max.iter().map(|(k, n)| (*k, int(Some(n + 1)))).collect())
}

/// skills::begin::_rel: a path relative to the store root; one outside it whole.
fn rel(c: &Sctx, p: &PStr) -> PStr {
    store_lists::under(p, &c.root).unwrap_or_else(|| p.clone())
}

/// skills::begin::_bucket_holder: the live session that is pinned to this bucket.
fn bucket_holder(c: &Sctx, bucket: &PStr, sid: &PStr) -> Option<String> {
    let live: Vec<PStr> = live::live_peers(c, None, Some(sid))
        .into_iter()
        .map(|p| p.session_id)
        .collect();
    let mut seen: Vec<PStr> = Vec::new();
    let dirs = c.read_roots().into_iter();
    let names = dirs.flat_map(|r| sutil::list_dir(&glue(&[r, &"/.sessions"])));
    for f in names.map(S) {
        let Some(other) = f.cap(r"\A(.+)\.json\z", "").map(|m| m.s(1).0) else {
            continue;
        };
        if f.0.b.ends_with(b".lineage.json")
            || util::eq(&other, sid)
            || !live.iter().any(|l| util::eq(l, &other))
            || seen.iter().any(|s| util::eq(s, &other))
        {
            continue;
        }
        seen.push(other.clone());
        let Some(pin) = pins::pin_read(c, &other) else {
            continue;
        };
        let named = str_at(&pin, "bucket");
        let named = named.map(|b| glue(&[&c.root, &"/", &b]));
        let path = str_at(&pin, "bucket_path").or_else(|| {
            let there = util::truthy(pin.get("bucket"));
            named.clone().filter(|_| there)
        });
        let path = c.follow(&path.unwrap_or_else(|| PStr::ascii("")));
        if util::eq(&path, bucket) || named.is_some_and(|n| util::eq(&n, bucket)) {
            return Some(sctx::sid8(&other));
        }
    }
    None
}

/// skills::begin::_inflight_line.
fn inflight_line(c: &Sctx, d: &Listed) -> Option<usize> {
    let l = spec::sections_main(c.rc.spec.as_ref().ok());
    let lit = l.iter().find(|h| h.m(r"\A#+ In flight", ""))?;
    store_lists::heading_line(&d.text, &lit.0)
}

/// skills::begin::_foreign_commits: the commits since the chain's last one that no document of it names.
fn foreign_commits(top: &PStr, base: &PStr, chain: &[&Listed]) -> Val {
    let Some(cs) = workfacts::commits_since(top, base, 200) else {
        return jsonc::map(vec![("measured", Val::Bool(false))]);
    };
    let named: Vec<S> = chain.iter().map(|d| S(d.text.clone())).collect();
    let named = perl::join("\n", &named);
    let foreign = cs.iter().filter(|c| !named.has(&S(util::head(&c.hash, 7))));
    let foreign: Vec<_> = foreign.collect();
    let shorts = foreign.iter().take(5).map(|c| opt(c.short.as_ref()));
    jsonc::map(vec![
        ("count", num(foreign.len())),
        ("since", text(&util::head(base, 12))),
        ("hashes", Val::Arr(shorts.collect())),
    ])
}

/// skills::begin::_queue: the `Queued:` line, the lane and the mode.
fn queue(c: &mut Sctx, sid: &PStr) -> (Val, Val, Val) {
    let cmd = c.setting_text("queue_cmd");
    let l = core_calls::queue_lane(&mut c.rc, sid, cmd.as_ref(), 5000);
    let mode = match core_calls::queue_mode(&l) {
        Mode::Off => vec![("mode", jsonc::s("off"))],
        Mode::On => vec![("mode", jsonc::s("on"))],
        Mode::Degraded(why) => vec![("mode", jsonc::s("degraded")), ("why", Val::Str(why))],
    };
    let (mut line, mut lane) = (None, None);
    if let Some(n) = l.named() {
        line = n.queued_line.as_ref().map(sutil::text);
        lane = Some(S(sutil::text(&n.lane)));
        lane = lane.filter(|l| l.m(r"\A(?:lane|auto):[A-Za-z0-9._\/-]+\z", ""));
    }
    let lane = lane.map(|l| l.0);
    (opt(line.as_ref()), opt(lane.as_ref()), jsonc::map(mode))
}

/// skills::begin::_inflight: the newest background slot of this session; `gitignored` is measured for the
/// tasks the reply shows.
fn inflight(c: &Sctx, sid: &PStr, w: &Where) -> (Vec<Val>, Option<PStr>, Val) {
    let dir = c.watch.as_ref().map(|d| glue(&[d, &"/", sid]));
    let Some((d, path)) = dir.and_then(|d| core_calls::sidecar_newest(&d)) else {
        return (Vec::new(), None, Val::Null);
    };
    let mut tasks = Vec::new();
    for t in core_calls::sidecar_tasks(&d) {
        let mut r = vec![
            ("id", opt(t.id.as_ref())),
            ("kind", text(&t.kind)),
            ("status", opt(t.status.as_ref())),
        ];
        if let Some(o) = &t.output {
            r.push(("output", text(o)));
            r.push(("exists", Val::Bool(sutil::exists(o))));
            let git = w.worktree.as_ref().filter(|_| w.in_git);
            let ignored = if git.is_some() && tasks.len() >= INFLIGHT_SHOW {
                jsonc::s("unmeasured")
            } else {
                gitfacts::check_ignore(git, o).map_or(Val::Null, Val::Bool)
            };
            r.push(("gitignored", ignored));
        }
        tasks.push(jsonc::map(r));
    }
    (tasks, Some(path), d.at("ts").clone())
}

/// The text of paths.jsonl to read, and how many older rows it leaves out.
fn paths_text(f: &PStr) -> Option<(Vec<u8>, usize)> {
    let max = crate::seams::get("STORE_TEST_PATHS_MAX").and_then(|v| {
        let v = v.to_str()?.to_string();
        let digits = v.bytes().all(|c| c.is_ascii_digit());
        let ok = digits && !v.starts_with('0') && (1..=10).contains(&v.len());
        ok.then(|| v.parse().ok())?
    });
    let max = max.unwrap_or(PATHS_READ_MAX);
    let size = std::fs::metadata(fs::path(&f.b)).map_or(0, |m| m.len());
    let file = std::fs::File::open(fs::path(&f.b)).ok()?;
    let mut r = std::io::BufReader::new(file);
    let (mut t, mut unread) = (Vec::new(), 0);
    if size <= max {
        let _ = r.read_to_end(&mut t);
        return Some((t, 0));
    }
    // the row the cut falls in, or the one it starts, is left out with the older ones
    let from = size - max;
    r.seek(SeekFrom::Start(from)).ok()?;
    let mut part = Vec::new();
    let _ = r.read_until(b'\n', &mut part);
    r.seek(SeekFrom::Start(0)).ok()?;
    let mut old = r.by_ref().take(from + part.len() as u64);
    let mut buf = vec![0; 1 << 20];
    while let Ok(n) = old.read(&mut buf) {
        if n == 0 {
            break;
        }
        unread += buf[..n].iter().filter(|c| **c == b'\n').count();
    }
    let _ = r.take(max).read_to_end(&mut t);
    Some((t, unread))
}

/// skills::begin::_tmp_candidates: the paths this session's tool calls named, the newest first.
fn tmp_candidates(c: &Sctx, sid: &PStr) -> (Vec<Val>, usize) {
    let f = c
        .watch
        .as_ref()
        .map(|d| glue(&[d, &"/", sid, &"/paths.jsonl"]));
    let Some((t, unread)) = f.and_then(|f| paths_text(&f)) else {
        return (Vec::new(), 0);
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for l in t.split(|&c| c == b'\n').rev().filter(|l| !l.is_empty()) {
        let d = sutil::json_decode(l).filter(util::is_hash);
        let p = d.and_then(|d| {
            let k = if d.at("path").defined() { "path" } else { "p" };
            util::plain_at(&d, k)
        });
        let Some(p) = p.map(|p| cut_prefix(&p, OsKind::HOST)) else {
            continue;
        };
        if !seen.insert(p.key_form().into_owned()) {
            continue;
        }
        // (Git Bash's `/tmp/x` and `/c/x` have another name on Windows)
        let at = crate::corelib::sweep::here(&p);
        let st = at
            .as_ref()
            .and_then(|p| std::fs::metadata(fs::path(&p.b)).ok());
        if st.is_none() && junk_path(&p) {
            continue;
        }
        let p = at.filter(|_| st.is_some()).unwrap_or(p);
        out.push(jsonc::map(vec![
            ("path", text(&p)),
            ("exists", Val::Bool(st.is_some())),
            ("bytes", int(st.map(|m| m.len() as i64))),
        ]));
    }
    (out, unread)
}

/// skills::begin::cut_prefix. On Windows a path's own drive is no prefix.
pub fn cut_prefix(p: &PStr, os: OsKind) -> PStr {
    if crate::plat::is_absolute(&p.b, os) {
        return p.clone();
    }
    let c = S(p.clone());
    let c = c.cap(r"\A[A-Za-z_][A-Za-z0-9_-]*[=:](/.*)\z", "s");
    c.map_or_else(|| p.clone(), |c| c.s(1).0)
}

/// skills::begin::junk_path: a piece of a command, not a file's name.
pub fn junk_path(p: &PStr) -> bool {
    const JUNK: [&str; 5] = [
        r"\$(?:[A-Za-z_{(\$]|\z)",
        r"[*\[\]{}\\]",
        r"(?:\A|/)\.\.\.(?:/|\z)",
        r"-\z",
        r"%[-+ #0]*[0-9]*(?:\.[0-9]+)?[sdifxXcu]",
    ];
    let p = S(p.clone());
    !util::rooted(&p.0.b) || JUNK.iter().any(|j| p.m(*j, ""))
}

/// This session's own newest handoff, and whether the work stands as it was then.
fn own_latest(c: &Sctx, b: &Base, d: &Listed) -> (PStr, Val) {
    let pin = pins::pin_read(c, &b.id.sid).unwrap_or(Val::Null);
    let last = pin.at("last_handoff");
    let wh = b.w.worktree.as_ref().and_then(workfacts::work_hash);
    let here = str_at(last, "path").is_some_and(|p| util::eq(&p, &d.path));
    let same = |k: &str, now: Option<PStr>| {
        let was = str_at(last, k);
        was.zip(now).is_some_and(|(a, b)| util::eq(&a, &b))
    };
    let head = b.work.as_ref().and_then(|w| w.head_full.clone());
    let wh = wh.map(|h| PStr::ascii(&h));
    let mut unchanged = here && same("head", head) && same("work_hash", wh);
    if !b.w.in_git && here && !last.at("head").defined() {
        unchanged = true;
    }
    let v = jsonc::map(vec![
        ("path", text(&rel(c, &d.path))),
        ("date", opt(d.parsed.get("date"))),
        ("age_min", int(d.epoch.map(|e| (b.now - e) / 60))),
        ("unchanged", Val::Bool(unchanged)),
    ]);
    (d.path.clone(), v)
}

/// This session's GSD line, re-entry line and driver line, its workstream and STATE.md.
fn gsd_of(c: &Sctx, b: &Base) -> (Val, Option<PStr>) {
    let s = core_calls::gsd(&c.rc, &b.id.sid, Some(&b.cwd), b.w.worktree.as_ref());
    gsd_value(s)
}

/// What begin writes of these facts, and the STATE.md.
pub(crate) fn gsd_value(s: Option<crate::corelib::gsd::Session>) -> (Val, Option<PStr>) {
    let Some(s) = s else {
        return (Val::Null, None);
    };
    let line = s.line.clone().or_else(|| {
        let first = s.lines.first().cloned();
        first.filter(|_| s.driver.is_none())
    });
    let l = [
        ("line", line),
        ("reentry", s.reentry.clone()),
        ("driver", s.driver.clone()),
        ("workstream", s.workstream.clone()),
        ("state", s.state.clone()),
    ];
    let l = l.into_iter().filter_map(|(k, v)| Some((k, Val::Str(v?))));
    let state = s.state.filter(sutil::is_file);
    (jsonc::map(l.collect()), state)
}

/// The reply; writes the stage's settings.json (or the printed time of one that is resumed) and its
/// begin-full.json.
fn reply(
    c: &mut Sctx,
    b: &Base,
    bucket: &Bucket,
    repin: Option<Val>,
    at: &Place,
    ht: Option<&Val>,
    flags: &[(&'static str, Option<&PStr>)],
) -> Result<PStr, End> {
    let ca = carry(c, b, &bucket.path);
    let doc = |i: Option<usize>| i.map(|i| &ca.docs[i]);
    let base = doc(ca.base);
    let foreign = ca.kind == Some("foreign");
    let prev = doc(ca.chain.first().copied());
    let own_prev = prev.filter(|_| foreign);
    let base_sid8 = base.map(|d| sctx::sid8(&sid_of(d)));
    let base_stamp = base.and_then(doc_stamp);
    let ids: Vec<&Listed> = base.into_iter().chain(own_prev).collect();
    let next = next_ids(&ids);
    let undated = || PStr::ascii("undated");
    let notice = foreign.then(|| {
        let who = base_sid8.clone().filter(|s| !s.is_empty() && s != "0");
        let who = who.unwrap_or_else(|| "unknown".into());
        let when = base_stamp.clone().unwrap_or_else(undated);
        let mut n = glue(&[
            &"not your chain: the newest handoff here is ",
            &who,
            &"'s (",
            &when,
            &")",
        ]);
        if let Some(d) = own_prev {
            let when = doc_stamp(d).unwrap_or_else(undated);
            let stem = store::stem_of(&d.path);
            n = glue(&[&n, &"; yours is ", &stem, &" (", &when, &")"]);
        }
        n
    });
    let own = doc(ca.own);
    let latest = own.map(|d| own_latest(c, b, d));
    // the other sessions' files since the chain's latest, but for the base
    let since = own.or(prev).and_then(|d| d.epoch);
    let others: Vec<Val> = ca
        .docs
        .iter()
        .filter(|d| {
            let s = sid_of(d);
            !util::eq(&s, &b.id.sid)
                && !b.chain.iter().any(|l| util::eq(&l.sid, &s))
                && since.is_none_or(|t| d.epoch.unwrap_or(0) > t)
                && !base.is_some_and(|b| util::eq(&b.path, &d.path))
        })
        .map(|d| {
            jsonc::map(vec![
                ("path", text(&rel(c, &d.path))),
                ("date", opt(d.parsed.get("date"))),
                ("sid8", jsonc::s(&sctx::sid8(&sid_of(d)))),
                ("inflight_line", inflight_line(c, d).map_or(Val::Null, num)),
            ])
        })
        .collect();

    let lock = glue(&[&pins::pin_path(c, &b.id.sid), &".lock"]);
    let mut ownership = vec![
        ("pin_lock", jsonc::s(lock_view::state(&lock.b).label())),
        ("live_peers", Val::Arr(Vec::new())),
        ("foreign_commits", Val::Null),
    ];
    if let Some(top) = &b.w.worktree {
        let l = live::live_peers(c, Some(top), Some(&b.id.sid)).into_iter();
        let l = l.map(|p| jsonc::map(vec![("sid8", jsonc::s(&p.sid8)), ("pid", int(Some(p.pid)))]));
        ownership[1].1 = Val::Arr(l.collect());
        if let Some(from) = prev.and_then(|d| on(d.parsed.get("git_commit"))) {
            let l: Vec<&Listed> = ca.chain.iter().map(|&i| &ca.docs[i]).collect();
            ownership[2].1 = foreign_commits(top, from, &l);
        }
    }
    if let Some(r) = repin {
        ownership.push(("repin", r));
    }

    let (gsd, gsd_state) = gsd_of(c, b);
    let (queued_line, lane, queue) = queue(c, &b.id.sid);
    let (tasks, sidecar, slot_ts) = inflight(c, &b.id.sid, &b.w);
    let (tmp, tmp_unread) = tmp_candidates(c, &b.id.sid);
    let plugin = plugver::line(&mut c.rc);

    let mut config = Vec::new();
    for (k, given) in flags {
        let set = given.is_some_and(|v| !sutil::unset_value(Some(v)));
        let mut r = vec![
            ("value", c.setting(k)),
            ("source", jsonc::s(if set { "flag" } else { "resolved" })),
        ];
        if let Some((_, note)) = c.notes.iter().find(|(n, _)| n == k) {
            r.push(("note", jsonc::s(note)));
        }
        config.push((*k, jsonc::map(r)));
    }

    let previous_sid = b.lineage.at("previous_session_id").clone();
    let reason = b.lineage.at("lineage_reason");
    let reason = if reason.defined() {
        reason.clone()
    } else {
        jsonc::s("none")
    };
    let mut session = vec![
        ("id", text(&b.id.sid)),
        ("sid8", jsonc::s(&b.id.sid8)),
        ("actor", jsonc::s("main")),
        ("pid", int(b.id.pid)),
        ("previous_session_id", previous_sid.clone()),
        ("lineage_reason", reason.clone()),
    ];
    if let Some(d) = b.id.degraded {
        session.push(("identity", jsonc::s(&format!("degraded ({d})"))));
    }

    let m = repomode::mode(&mut c.rc, Some(&b.cwd.b));
    let mode = vec![
        ("mode", jsonc::s(m.label())),
        ("reason", jsonc::s(m.reason)),
    ];
    let export = m.root_rel.as_ref().filter(|_| m.repo).map(|r| {
        let topic = sutil::basename(&bucket.path);
        glue(&[&util::text(r), &"/", &topic, &"/", &at.stem, &".md"])
    });

    let wh_now = b.w.worktree.as_ref().and_then(workfacts::work_hash);
    let wk = b.work.as_ref();
    let of = |f: fn(&Work) -> &Option<PStr>| opt(wk.and_then(|w| f(w).as_ref()));
    let (branch, head, head_full) = (of(|w| &w.branch), of(|w| &w.head), of(|w| &w.head_full));
    let progress = wk.map_or(Vec::new(), |w| w.in_progress.clone());
    let checked_at = stamps::stamp(Some(b.now));
    let window = settings_read::num_clamped(&c.rc.ctx, &c.rc.settings, "handoff_reuse_window_min");
    let window = window.map_or(Num::Iv(REUSE_WINDOW_MIN), |(n, _)| n);
    let porcelain = wk.map_or(Val::Null, |w| {
        jsonc::map(vec![
            ("first", Val::Arr(w.porcelain.iter().map(text).collect())),
            ("count", num(w.dirty_count)),
        ])
    });
    let kind = ca.kind.map_or(Val::Null, jsonc::s);
    let whole = |d: Option<&Listed>| opt(d.map(|d| &d.path));
    let short = |d: Option<&Listed>| opt(d.map(|d| rel(c, &d.path)).as_ref());
    let sid8 = base_sid8.as_deref().map_or(Val::Null, jsonc::s);
    let base_stamp = opt(base_stamp.as_ref());

    let mut stage_settings = vec![
        ("v", num(1)),
        ("session_id", text(&b.id.sid)),
        ("sid8", jsonc::s(&b.id.sid8)),
        ("actor", jsonc::s("main")),
        ("nonce", text(&at.nonce)),
        ("stem", text(&at.stem)),
        ("date", jsonc::s(&stamps::iso_local(Some(b.now)))),
        ("checked_at", jsonc::s(&checked_at)),
        ("bucket", text(&bucket.path)),
        ("bucket_rel", text(&rel(c, &bucket.path))),
        ("bucket_source", bucket.source.clone()),
        ("repo", text(&b.w.repo)),
        ("worktree", opt(b.w.worktree.as_ref())),
        ("branch", branch.clone()),
        ("head", head_full),
        ("work_hash", wh_now.map_or(Val::Null, |h| jsonc::s(&h))),
        ("cwd", text(&b.cwd)),
        ("previous_session_id", previous_sid),
        ("lineage_reason", reason),
        ("previous_handoff", whole(base)),
        ("previous_kind", kind.clone()),
        ("previous_sid8", sid8.clone()),
        ("previous_stamp", base_stamp.clone()),
        ("own_previous_handoff", whole(own_prev)),
        ("queue_lane", lane),
        ("queue_mode", queue.at("mode").clone()),
        ("handoff_ht", ht.map_or(Val::Null, |h| h.at("ht").clone())),
        ("slug", b.topic.as_deref().map_or(Val::Null, jsonc::s)),
        ("mode", jsonc::s(m.label())),
        ("mode_reason", jsonc::s(m.reason)),
        ("gsd_state", opt(gsd_state.as_ref())),
        (
            "identity_degraded",
            b.id.degraded.map_or(Val::Null, jsonc::s),
        ),
    ];
    // the Acuity floor code measured, which publish's acuity advisory reads
    let floor = match (progress.is_empty(), tasks.is_empty()) {
        (false, _) => "unstable",
        (true, false) => "watch",
        (true, true) => "stable",
    };
    stage_settings.push(("acuity_floor", jsonc::s(floor)));
    let rows = c.rc.settings.rows.iter();
    let all = rows.map(|r| (r.key.name, c.setting(r.key.name))).collect();
    stage_settings.push(("settings", jsonc::map(all)));

    if at.resumed {
        // the stage keeps its first settings.json; the time printed now is one more the lint takes
        stamp::note(&at.stage, b.now, &checked_at)?;
    } else {
        let t = glue(&[&stamps::json_encode(&jsonc::map(stage_settings)), &"\n"]);
        if !sutil::write_excl(&glue(&[&at.stage, &"/settings.json"]), &t, 0o600)? {
            return Err(End::die("stage settings exist"));
        }
    }

    let mut out = jsonc::map(vec![
        ("checked_at", jsonc::s(&checked_at)),
        ("session", jsonc::map(session)),
        ("repo", text(&b.w.repo)),
        ("worktree", opt(b.w.worktree.as_ref())),
        ("branch", branch),
        ("head", head),
        ("porcelain", porcelain),
        ("ahead", int(wk.and_then(|w| w.ahead))),
        ("behind", int(wk.and_then(|w| w.behind))),
        (
            "in_progress",
            Val::Arr(progress.iter().map(|p| jsonc::s(p)).collect()),
        ),
        ("store_root", text(&c.root)),
        (
            "bucket",
            jsonc::map(vec![
                ("path", text(&rel(c, &bucket.path))),
                ("source", bucket.source.clone()),
            ]),
        ),
        ("stem", text(&at.stem)),
        ("stage", text(&at.stage)),
        ("nonce", text(&at.nonce)),
        ("previous_handoff", short(base)),
        ("previous_kind", kind),
        ("previous_sid8", sid8),
        ("previous_stamp", base_stamp),
        ("own_previous_handoff", short(own_prev)),
        ("carry_notice", opt(notice.as_ref())),
        ("next_ids", next),
        ("own_latest", latest.map_or(Val::Null, |(_, v)| v)),
        ("newer_foreign", Val::Arr(others.clone())),
        ("ownership", jsonc::map(ownership)),
        ("gsd", gsd),
        ("queued_line", queued_line),
        ("queue", queue),
    ]);
    let mut slot = vec![("sidecar", opt(sidecar.as_ref().map(|p| rel(c, p)).as_ref()))];
    if sidecar.is_some() {
        slot.push(("ts", slot_ts));
    }
    slot.push(("tasks", Val::Arr(tasks.clone())));
    out.set("inflight_measured", jsonc::map(slot));
    out.set("tmp_candidates", Val::Arr(tmp.clone()));
    out.set("config", jsonc::map(config));
    out.set("reuse_window_min", Val::Num(window));
    out.set("mode", jsonc::map(mode));
    out.set("export_target", opt(export.as_ref()));
    if let Some(p) = plugin {
        out.set("plugin_notice", Val::Str(p));
    }
    if let Some(h) = ht {
        let l = vec![
            ("ht", h.at("ht").clone()),
            ("max_calls", h.at("max_calls").clone()),
        ];
        out.set("handoff_turn", jsonc::map(l));
        if at.resumed {
            out.set("resumed", Val::Bool(true));
        }
    }

    // every entry begin found, one a line, before the reply shortens a list
    let mut full = out.clone();
    if tmp_unread > 0 {
        full.set(
            "unread",
            jsonc::map(vec![("tmp_candidates", num(tmp_unread))]),
        );
    }
    let path = glue(&[&at.stage, &"/", &FULL_NAME]);
    sutil::write_replace(&path, &glue(&[&json_lines(&full, ""), &"\n"]), 0o600)?;
    let found = [
        ("newer_foreign", others.len()),
        ("inflight_measured", tasks.len()),
        ("tmp_candidates", tmp.len()),
    ];
    let first = |l: Vec<Val>, n: usize| Val::Arr(l.into_iter().take(n).collect());
    out.set("newer_foreign", first(others, if foreign { 2 } else { 3 }));
    out.hash("inflight_measured")
        .set("tasks", first(tasks, INFLIGHT_SHOW));
    out.set("tmp_candidates", first(tmp, TMP_SHOW));
    let unread = [("tmp_candidates", tmp_unread)];
    Ok(fit(out, &found, &rel(c, &path), &unread))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prefix_is_cut_and_a_drive_is_none() {
        let cut = |p: &str, os| String::from_utf8(cut_prefix(&PStr::ascii(p), os).b).unwrap();
        for (p, unix, windows) in [
            ("OUT=/tmp/a", "/tmp/a", "/tmp/a"),
            ("o:/tmp/a", "/tmp/a", "O:/tmp/a"),
            ("D:/temp/run.log", "/temp/run.log", "D:/temp/run.log"),
            ("/a=/b", "/a=/b", "/a=/b"),
        ] {
            assert_eq!(cut(p, OsKind::Unix), unix);
            assert!(cut(p, OsKind::Windows).eq_ignore_ascii_case(windows), "{p}");
        }
    }
}
