//! heal: `heal-check --origin SID --item ID [--bump]` (plugin/helper/lib/skills/heal.pm, whose head tells the
//! rules): whether a lost shell may be started again by itself, once per resume and twice per chain. It
//! never runs the command.
//!
//! An own handoff's recipe with no job record is judged by the risk classifier (jobs.rs `recipe_effects`).

use super::cli::{self, Cli, End};
use super::core_calls;
use super::jobs::{self, Current, RecipeRun, Verified};
use super::live::with_lock;
use super::perl::S;
use super::prune_paths::plain;
use super::sctx::{self, Identity, Sctx};
use super::stamps::{json_encode, sha256_file};
use super::store::{self, read_manifest};
use super::store_lists::{self as lists, Listed};
use super::sutil::{self, glue};
use super::workfacts;
use crate::corelib::repomode;
use crate::corelib::settings_rules::{self, Auto, Relaunch};
use crate::corelib::{spelled, util};
use crate::jsonc::{self, Num, PStr, Val};
use std::ffi::OsString;

const PER_RESUME: f64 = 1.0;
const PER_CHAIN: f64 = 2.0;

/// A restart recipe below a handoff's evidence.
#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    pub bn: PStr,
    /// The runtime id.
    pub rid: Option<PStr>,
    /// `auto`, `ask` or `never`.
    pub class: Option<PStr>,
    pub path: PStr,
    pub script: Option<PStr>,
    pub text: PStr,
}

impl Recipe {
    pub fn class_or_ask(&self) -> PStr {
        self.class.clone().unwrap_or_else(|| PStr::ascii("ask"))
    }

    fn auto(&self) -> bool {
        self.class.as_ref().is_some_and(|c| util::is(c, "auto"))
    }

    /// The `command:` line's text; None without the line.
    fn command(&self) -> Option<PStr> {
        let t = S(self.text.clone());
        let m = t.cap(r"^\s*command:[ \t]*(.*?)[ \t]*$", "m")?;
        Some(m.s(1).0)
    }
}

/// skills::heal::recipes_in.
pub fn recipes_in(edir: &PStr) -> Vec<Recipe> {
    let dir = glue(&[edir, &"/restart"]);
    let one = |f: PStr| {
        let path = glue(&[&dir, &"/", &f]);
        let text = sutil::read_text(&path, Some(65536))?;
        let t = S(text.clone());
        let m = t.cap(r"^\s*item:\s*(B-\d+)(.*)$", "m")?;
        let (bn, rest) = (m.s(1).0, m.s(2));
        let rid = rest.cap(r"runtime id\s+([^\s\x{b7}]+)", "");
        let class = rest.cap(r"class\s+(auto|ask|never)\b", "");
        let script = t.cap(r"^\s*script:\s*(\S+)", "m").map(|m| m.s(1));
        Some(Recipe {
            bn,
            rid: rid.map(|m| m.s(1).0),
            class: class.map(|m| m.s(1).0),
            script: script.filter(|s| !s.m(r"\Anone\z", "i")).map(|s| s.0),
            path,
            text,
        })
    };
    let l = sutil::list_dir(&dir).into_iter();
    l.filter(|f| f.b.ends_with(b".md"))
        .filter_map(one)
        .collect()
}

/// The sum MANIFEST.tsv holds for a path.
fn listed_sum(edir: &PStr, path: &PStr) -> Option<PStr> {
    let rows = read_manifest(&glue(&[edir, &"/MANIFEST.tsv"])).unwrap_or_default();
    let own = |r: &&store::Row| r.get("copy_path").is_some_and(|p| util::eq(p, path));
    let row = rows.iter().find(own)?;
    Some(
        row.get("sha256")
            .cloned()
            .unwrap_or_else(|| PStr::ascii("")),
    )
}

/// skills::heal::script_state: `match`, `differs`, `missing` or `none`.
pub fn script_state(r: &Recipe, edir: &PStr) -> &'static str {
    let Some(script) = r.script.as_ref().filter(|s| !s.b.is_empty() && s.b != b"0") else {
        return "none";
    };
    let abs = if util::rooted(&script.b) {
        plain(script, crate::plat::OsKind::HOST)
    } else {
        let bucket = S(edir.clone()).with(r"/evidence/[^/]+\z", "", "").0;
        glue(&[&bucket, &"/", script])
    };
    match listed_sum(edir, &abs).filter(|_| sutil::is_file(&abs)) {
        None => "missing",
        Some(sum) if util::is(&sum, &sha256_file(&abs).unwrap_or_default()) => "match",
        Some(_) => "differs",
    }
}

/// skills::heal::recipe_state.
fn recipe_state(r: &Recipe, edir: &PStr) -> &'static str {
    match listed_sum(edir, &r.path) {
        None => "missing",
        Some(sum) if util::is(&sum, &sutil::sha256_hex(&r.text)) => "match",
        Some(_) => "differs",
    }
}

pub fn run(argv: &[OsString]) -> i32 {
    cli::main("heal-check", |out| body(out, argv))
}

/// The log row, and what every refusal does with it.
struct Row(Vec<(&'static str, Val)>);

impl Row {
    fn set(&mut self, key: &'static str, v: Val) {
        match self.0.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = v,
            None => self.0.push((key, v)),
        }
    }

    fn refuse(&mut self, c: &Sctx, why: &str, after: Vec<PStr>) -> End {
        self.set("result", jsonc::s(&format!("REFUSED:{why}")));
        c.log("heal", self.0.clone());
        End::refuse_with(why, after)
    }
}

fn body(out: &mut Cli, argv: &[OsString]) -> Result<i32, End> {
    let o = cli::opts("heal-check", None, argv)?;
    if let Some(w) = o.rest().first() {
        return Err(End::Usage(glue(&[&"unexpected argument ", w])));
    }
    let origin = o.text("origin").filter(|s| sctx::valid_sid(s));
    let origin = origin.ok_or_else(|| End::usage("--origin <session id>"))?;
    let word = |c: &u8| c.is_ascii_alphanumeric() || b"._:-".contains(c);
    let item = o.text("item");
    let item = item.filter(|i| (1..=64).contains(&i.b.len()) && i.b.iter().all(word));
    let item = item.ok_or_else(|| End::usage("--item <runtime id>"))?;
    let bump = o.flag("bump");
    let mut c = Sctx::new("heal-check", &[])?;
    let id = c.resolve_sid(None);
    let mut row = Row(vec![
        ("origin_sid", Val::Str(origin.clone())),
        ("item", Val::Str(item.clone())),
        ("bumped", Val::Bool(bump)),
        ("count", Val::Null),
    ]);
    let (found, docs) = find_recipe(&c, origin, item);
    if found.is_none() && not_local(origin, &docs) {
        return Err(row.refuse(&c, "recipe-not-local", Vec::new()));
    }
    let task = found.as_ref().and_then(|(r, _)| r.rid.clone());
    let task = task.unwrap_or_else(|| item.clone());
    shell(out, &mut c, &id, origin, &task, found, bump, &mut row)
}

#[allow(clippy::too_many_arguments)] // Perl's own
fn shell(
    out: &mut Cli,
    c: &mut Sctx,
    id: &Identity,
    origin: &PStr,
    task: &PStr,
    found: Option<(Recipe, PStr)>,
    bump: bool,
    row: &mut Row,
) -> Result<i32, End> {
    let rl = settings_rules::relaunch(&c.rc.ctx, &c.rc.settings);
    let rel = relation(c, id, origin);
    let recipe = found.as_ref().map(|(r, _)| r);
    let rr = recipe_run(c, origin, task, found.as_ref(), &rl, rel)?;
    let cwd = sutil::cwd();
    let current = current(id);
    let ask = jobs::Ask {
        origin,
        task,
        recipe,
        relaunch: &rl,
        cwd: &cwd,
        current: &current,
        recipe_run: rr,
    };
    let v = jobs::verify(c, ask)?;
    let source = if v.from_handoff {
        "handoff"
    } else {
        "recorded"
    };
    row.set("run_source", jsonc::s(source));
    let keys = [
        "relaunch_auto",
        "relaunch_allow",
        "unattended_prod_reads",
        "prod_patterns",
    ];
    for n in core_calls::settings_notes(c, &keys) {
        out.say(&glue(&[&"note: ", &n]));
    }
    for (i, s) in v.signals.iter().enumerate() {
        out.say(&jobs::signal_line(i, s));
    }
    let confidence = if v.high { "high" } else { "low" };
    row.set("verdict", jsonc::s(v.status));
    row.set("confidence", jsonc::s(confidence));
    row.set("effects", jsonc::s(v.effects));
    row.set("mode", jsonc::s(rl.auto.label()));
    row.set("relation", jsonc::s(rel));
    row.set("new_task_id", Val::Null);
    let states = v.signals.iter().enumerate();
    let states = states.map(|(i, s)| (PStr::ascii(&format!("V{}", i + 1)), jsonc::s(s.state)));
    row.set("signals", Val::Map(states.collect()));
    row.set("item", Val::Str(task.clone()));
    if let Some(p) = &v.prod_class {
        row.set("prod_class", p.clone());
    }

    let rcmd = recipe.and_then(Recipe::command);
    let withheld = v.record.is_some() && v.command.is_none();
    let ask: Vec<PStr> = match (&v.record, &v.command, &rcmd) {
        _ if withheld => vec![
            cli::lit(
                "ask-command: none (the command held a credential-like value; re-launch it yourself)",
            ),
            cli::lit("ask-source: recorded"),
        ],
        (Some(_), Some(cmd), _) => vec![
            glue(&[&"ask-command: ", v.run_line.as_ref().unwrap_or(cmd)]),
            cli::lit("ask-source: recorded"),
        ],
        (None, _, Some(r)) if !r.b.is_empty() => vec![
            glue(&[&"ask-command: ", r]),
            cli::lit("ask-source: handoff (written in the handoff, not recorded by the plugin)"),
        ],
        _ => Vec::new(),
    };
    let reads = c.rc.prod.allow;
    let gate = gate(&v, reads, found.as_ref(), rcmd.as_ref());
    let would = gate.is_none() && matches!(rl.auto, Auto::Shadow);
    out.say_str(&format!(
        "verdict: {} · confidence {confidence} · effects {}{}",
        v.status,
        v.effects,
        if would { " · would-relaunch" } else { "" }
    ));
    if rel == "other" {
        return Err(row.refuse(c, "relation", ask));
    }
    match rl.auto {
        Auto::Off => return Err(row.refuse(c, "mode-off", ask)),
        Auto::Shadow => return Err(row.refuse(c, "shadow", ask)),
        Auto::On => {}
    }
    if let Some(gate) = gate {
        let report = REPORT.iter().any(|(_, g)| *g == gate);
        let mut after = if report { Vec::new() } else { ask };
        if let Some(o) = v.output.as_ref().filter(|_| gate == "done-unreported") {
            after.push(glue(&[&"collect: ", o]));
        }
        return Err(row.refuse(c, &gate, after));
    }

    let ckey = recipe.map(|r| r.rid.clone().unwrap_or_else(|| r.bn.clone()));
    let ckey = ckey.unwrap_or_else(|| task.clone());
    let ckey = S(ckey).with_all(r"[^A-Za-z0-9._:-]", "", "_").0;
    let counted = count(c, id, origin, &ckey, bump)?;
    row.set("item", Val::Str(ckey));
    let Ok((refused, chain)) = counted else {
        return Err(row.refuse(c, "counter", ask));
    };
    row.set("count", chain);
    if refused {
        return Err(row.refuse(c, "counter", ask));
    }
    // the gate has seen that there is one
    let line = v.run_line.ok_or(End::Perl)?;
    if bump {
        jobs::add_pending(c, &line, origin, task, v.record.as_ref())?;
    }
    row.set("result", jsonc::s("ok"));
    c.log("heal", row.0.clone());
    match recipe {
        Some(r) => out.say(&glue(&[&"ok ", &r.path])),
        None => out.say(&glue(&[&"ok job:", task])),
    }
    out.say(&glue(&[&"run: ", &line]));
    if v.from_handoff {
        out.say_str("run-source: handoff");
    }
    Ok(0)
}

/// The identity as the job checks take it.
pub fn current(id: &Identity) -> Current {
    Current {
        sid: id.degraded.is_none().then(|| id.sid.clone()),
        pid: id.pid,
        lstart: id.lstart.as_ref().and_then(util::scalar),
    }
}

/// skills::heal::_recipe_run: an own handoff's recipe in the place of a missing record.
fn recipe_run(
    c: &mut Sctx,
    origin: &PStr,
    task: &PStr,
    found: Option<&(Recipe, PStr)>,
    rl: &Relaunch,
    rel: &str,
) -> Result<Option<RecipeRun>, End> {
    let Some((recipe, edir)) = found.filter(|_| rel != "other") else {
        return Ok(None);
    };
    let watch = core_calls::watch_dir(c).or_else(|| c.watch.clone());
    let watch = watch.unwrap_or_else(|| PStr::ascii(""));
    if core_calls::job_record(&glue(&[&watch, &"/", origin]), task).is_some() {
        return Ok(None);
    }
    let own = |c: &PStr| !c.b.is_empty() && !S(c.clone()).m(r"\A\(withheld\b", "");
    let Some(command) = recipe.command().filter(own) else {
        return Ok(None);
    };
    let text = S(recipe.text.clone());
    let cwd = text.cap(r"^\s*cwd:[ \t]*(\S.*?)[ \t]*$", "m");
    let cwd = cwd.map(|m| spelled::own(&m.s(1).0));
    let cwd = cwd.filter(|d| util::rooted(&d.b));
    let v1 = match recipe_state(recipe, edir) {
        "missing" => ("fail", "recipe not in MANIFEST".to_string()),
        "differs" => ("fail", "recipe differs from its MANIFEST sha".to_string()),
        _ if !recipe.auto() => {
            let class = recipe.class_or_ask();
            let class = String::from_utf8_lossy(&class.b).into_owned();
            ("fail", format!("recipe class {class}"))
        }
        _ => {
            let why = "no job record; the own handoff's recipe is in MANIFEST, class auto";
            ("pass", why.to_string())
        }
    };
    let dir = cwd.clone().unwrap_or_else(sutil::cwd);
    let effects = jobs::recipe_effects(c, &command, recipe, rl, &dir, &watch)?;
    Ok(Some(RecipeRun {
        command,
        cwd,
        v1,
        effects,
    }))
}

/// The statuses that are only reported.
const REPORT: [(&str, &str); 5] = [
    ("RUNNING-ELSEWHERE", "running-elsewhere"),
    ("RUNNING", "running"),
    ("LEFTOVER", "leftover"),
    ("DONE-UNREPORTED", "done-unreported"),
    ("STOPPED", "stopped"),
];

/// skills::heal::_gate: the first check that fails, or None.
fn gate(
    v: &Verified,
    prod_reads: bool,
    found: Option<&(Recipe, PStr)>,
    rcmd: Option<&PStr>,
) -> Option<String> {
    let no = |w: &str| Some(w.to_string());
    let recorded = v.command.as_ref().filter(|_| v.record.is_some());
    if let (Some(cmd), Some(r)) = (recorded, rcmd)
        && !util::eq(r, &core_calls::recipe_command(cmd))
    {
        return no("recipe-mismatch");
    }
    if let Some((_, g)) = REPORT.iter().find(|(s, _)| *s == v.status) {
        return no(g);
    }
    if v.record.is_some() && v.command.is_none() {
        return no("command-withheld");
    }
    match v.status {
        "ENDED-UNEXPLAINED" => return no("ended-unexplained"),
        "KILLED" => return no("killed"),
        "LOST" if !v.high => return no("lost-low"),
        "LOST" => {}
        "FAILED" => {
            let pass = |i: usize| v.signals[i].state == "pass";
            if !pass(0) || !pass(6) {
                return no("failed");
            }
        }
        _ => return no("not-lost"),
    }
    if recorded.is_none() && !v.from_handoff {
        return no("command-withheld");
    }
    match v.effects {
        "none" | "local" => {}
        "prod-read" if prod_reads => {}
        e => return Some(format!("effects-{e}")),
    }
    if let Some((r, edir)) = found {
        if !r.auto() {
            return no("class");
        }
        let script = script_state(r, edir);
        if recipe_state(r, edir) != "match" || !["match", "none"].contains(&script) {
            return no("sha");
        }
    }
    v.run_line.is_none().then(|| "cwd-quote".to_string())
}

/// skills::heal::relation of the origin to this session: `same-session`, `successor` or `other`.
fn relation(c: &Sctx, id: &Identity, origin: &PStr) -> &'static str {
    if id.degraded.is_some() {
        "other"
    } else if util::eq(&id.sid, origin) {
        "same-session"
    } else if c.chain(&id.sid, 3).iter().any(|l| util::eq(&l.sid, origin)) {
        "successor"
    } else {
        "other"
    }
}

/// skills::heal::not_local: the origin's handoffs here are imported copies alone, or it has none here
/// but an export in this repository.
fn not_local(origin: &PStr, docs: &[Listed]) -> bool {
    if !docs.is_empty() {
        return docs.iter().all(|d| lists::imported(d));
    }
    let Some(top) = workfacts::where_is(&sutil::cwd()).worktree else {
        return false;
    };
    let d = repomode::declaration(&top.b);
    let Some(root) = d.root.filter(|_| d.present && d.valid) else {
        return false;
    };
    let own = |d: &Listed| {
        d.parsed
            .get("session_id")
            .is_some_and(|s| util::eq(s, origin))
    };
    let all = lists::export_docs(&top, &util::text(&root), &PStr::ascii(""));
    all.iter().any(own)
}

/// skills::heal::_count: one restart counted under the lock, only looked at without `bump`. Inner Err:
/// the lock was not taken; else whether it is refused, and the chain's count.
fn count(
    c: &mut Sctx,
    id: &Identity,
    origin: &PStr,
    ckey: &PStr,
    bump: bool,
) -> Result<Result<(bool, Val), PStr>, End> {
    let key = match id.pid {
        Some(pid) if pid != 0 => {
            let ls = id.lstart.as_ref().and_then(util::scalar);
            let ls = ls.unwrap_or_else(|| PStr::ascii(""));
            glue(&[&format!("pid:{pid}:"), &ls])
        }
        _ => id.sid.clone(),
    };
    let watch = c.watch.clone().unwrap_or_else(|| PStr::ascii(""));
    let dir = glue(&[&watch, &"/heal/", origin]);
    sutil::mkdir_p(&dir)?;
    let file = glue(&[&dir, &"/", ckey, &".count"]);
    let lock = glue(&[&file, &".lock"]);
    let done = with_lock(c, &lock, &id.sid, |_| {
        let raw = sutil::read_file(&file, Some(65536));
        let old = raw.and_then(|r| sutil::json_decode(&r));
        let old = old.filter(util::is_hash).unwrap_or(Val::Map(Vec::new()));
        let chain = old
            .get("chain")
            .filter(|v| !matches!(v, Val::Null))
            .cloned();
        let chain = chain.unwrap_or(Val::Num(Num::Iv(0)));
        let by = old.get("by_resume").filter(|v| util::is_hash(v)).cloned();
        let mut by = by.unwrap_or(Val::Map(Vec::new()));
        let (Val::Map(kv) | Val::Obj(kv)) = &mut by else {
            return Ok((true, chain));
        };
        let mine = kv.iter().find(|(k, _)| util::eq(k, &key));
        let mine = mine.map_or(0.0, |(_, v)| util::number_of(Some(v)));
        let n = util::number_of(Some(&chain));
        if n >= PER_CHAIN || mine >= PER_RESUME {
            return Ok((true, chain));
        }
        if !bump {
            return Ok((false, chain));
        }
        let more = |n: f64| Val::Num(Num::Iv(n as i64 + 1));
        match kv.iter_mut().find(|(k, _)| util::eq(k, &key)) {
            Some(slot) => slot.1 = more(mine),
            None => kv.push((key.clone(), more(mine))),
        }
        let mut new = old;
        super::pins::set(&mut new, "chain", more(n));
        super::pins::set(&mut new, "by_resume", by);
        let text = glue(&[&json_encode(&new), &"\n"]);
        sutil::write_replace(&file, &text, 0o600)
            .map(|()| (false, more(n)))
            .map_err(|e| PStr::bytes(&e.0))
    });
    Ok(done.and_then(|r| r))
}

/// skills::heal::find_recipe: the newest handoff of the origin that has a recipe for the item: the
/// recipe and its evidence folder; and the origin's handoffs here, newest first.
fn find_recipe(c: &Sctx, origin: &PStr, item: &PStr) -> (Option<(Recipe, PStr)>, Vec<Listed>) {
    let mut buckets: Vec<PStr> = Vec::new();
    let pin = super::pins::pin_read(c, origin);
    let pinned = pin.and_then(|p| sutil::str_at(&p, "bucket_path"));
    if let Some(b) = pinned.filter(|b| !b.b.is_empty() && b.b != b"0") {
        let twins = lists::twin_buckets(c, &b).into_iter();
        buckets.extend(twins.filter(sutil::is_dir));
    }
    let repo = workfacts::where_is(&sutil::cwd()).repo;
    buckets.extend(lists::read_buckets(c, &repo));
    buckets.sort_by(|a, b| a.key_form().cmp(&b.key_form()));
    buckets.dedup_by(|a, b| util::eq(a, b));
    let docs = buckets.iter().flat_map(|b| lists::docs_in(b, false));
    let own = |d: &Listed| {
        d.parsed
            .get("session_id")
            .is_some_and(|s| util::eq(s, origin))
    };
    let mut docs: Vec<Listed> = docs.filter(own).collect();
    docs.sort_by_key(|d| std::cmp::Reverse(d.epoch.unwrap_or(0)));
    let mut found = None;
    for d in docs.iter().filter(|d| !lists::imported(d)) {
        let edir = evidence_dir(&d.path);
        let own =
            |r: &Recipe| util::eq(&r.bn, item) || r.rid.as_ref().is_some_and(|r| util::eq(r, item));
        if let Some(r) = recipes_in(&edir).into_iter().find(own) {
            found = Some((r, edir));
            break;
        }
    }
    (found, docs)
}

/// A handoff's evidence folder.
pub fn evidence_dir(path: &PStr) -> PStr {
    let stem = store::stem_of(path);
    glue(&[&store::bucket_of(path), &"/evidence/", &stem])
}

/// skills::core::relaunch, for a caller that only reads.
pub fn relaunch_of(c: &Sctx) -> Relaunch {
    settings_rules::relaunch(&c.rc.ctx, &c.rc.settings)
}
