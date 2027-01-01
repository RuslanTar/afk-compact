//! publish: `publish --stage DIR --slug S --status ... [--ledger-full]` (plugin/helper/lib/skills/publish.pm). The draft is
//! linted and scanned for secrets; then, in this order: the stage goes into `evidence/<stem>/` with its
//! MANIFEST.tsv, the handoff is created exclusively and read back, the approvals' hashes are recorded, the
//! session's pin is written under its lock, and in repo mode the export is made. publish.pm's comments say
//! why each rule is there.
//!
//! With the setting `rulings_pages` on the call goes to Perl before anything is written.

use super::approvals::carry::{Chain, chain_doc, quote_floor, restore_standing};
use super::approvals::lint::refused;
use super::approvals::moved::{Item, Moved, move_lines};
use super::approvals::past::{Past, past};
use super::approvals::records::{Forms, record_hashes};
use super::approvals::{Ap, Asked, denied::Key};
use super::cli::{self, Cli, End, lit};
use super::export::{self, Front, Plan, Source};
use super::lint::ledger::{Base, Refused};
use super::lint::{self, Found, In, Known, fix::Fix, script_path};
use super::perl::{Cap, S, cat, fmt, join, s};
use super::publish_base::{LedgerBase, Older, ledger_base, newer_own, past_files, saved_copy};
use super::publish_place::{attempt, claimed_free, job_lines, place, recorded, template_rev};
use super::sctx::Sctx;
use super::spec_read::{frontmatter_keys, marker_re, sentinel_re};
use super::stage::{self, Stage};
use super::stamps::{iso_local, sha256_file, unique_path};
use super::store::{MANIFEST_COLS, Row, read_doc};
use super::store_lists::{manifest_line, under};
use super::sutil::{self, glue, str_at};
use super::{core, core_calls, gitfacts, pins, spec_texts, stamp, workfacts};
use crate::corelib::ledgermerge::{self, Lost, With};
use crate::corelib::repomode::{self, Mode};
use crate::corelib::{handoff_turn, lock_view, session_path, util};
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs::{self, Died};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsString;
use std::rc::Rc;

/// The `handoff_publish` row.
type Fields = BTreeMap<&'static str, Val>;

fn count(n: usize) -> Val {
    Val::Num(Num::Iv(i64::try_from(n).unwrap_or(i64::MAX)))
}

fn text(p: Option<&PStr>) -> Val {
    p.map_or(Val::Null, |p| Val::Str(p.clone()))
}

fn texts<'a>(l: impl IntoIterator<Item = &'a S>) -> Val {
    Val::Arr(l.into_iter().map(|x| Val::Str(x.0.clone())).collect())
}

/// A string that is there and true.
fn on(v: &Val, key: &str) -> Option<PStr> {
    str_at(v, key).filter(|_| util::truthy(v.get(key)))
}

pub fn run(argv: &[OsString]) -> i32 {
    cli::main("publish", |out| {
        let o = cli::opts("publish", None, argv)?;
        if let Some(a) = o.rest().first() {
            return Err(stamp::unexpected(a));
        }
        let status = o
            .text("status")
            .filter(|v| {
                ["in-progress", "blocked", "completed"]
                    .iter()
                    .any(|w| util::is(v, w))
            })
            .ok_or_else(|| End::usage("--status in-progress|blocked|completed"))?;
        o.text("slug")
            .filter(|v| S((*v).clone()).m(r"\A[a-z0-9]+(?:-[a-z0-9]+)*\z", ""))
            .ok_or_else(|| End::usage("--slug must be kebab-case"))?;
        let st = stage::open_stage("publish", o.text("stage"))?;
        if util::truthy(Some(st.ctx.rc.settings.value("rulings_pages"))) {
            return Err(End::Perl);
        }
        Publish::new(st, o.flag("ledger-full"))?.run(out, status)
    })
}

/// One call.
struct Publish {
    dir: PStr,
    /// The stage's settings.json.
    s: Val,
    c: Sctx,
    sid: PStr,
    bucket: PStr,
    stem: PStr,
    nonce: PStr,
    row: Fields,
    /// The plugin's handoff turn the stage is bound to, and the session's folder.
    ht: Option<PStr>,
    sid_dir: Option<PStr>,
    now: i64,
    /// What the checks of the approvals asked git: once in a call, as in Perl.
    git: Rc<Asked>,
    /// `--ledger-full`: the draft is the whole ledger, so it may go without its base.
    full: bool,
    /// The rules whose `why` and `fix` were printed.
    told: BTreeSet<(&'static str, &'static str)>,
}

/// What the stage holds beside the draft, and what the lint is held against.
struct Material {
    recipes: BTreeMap<S, S>,
    extra: BTreeMap<S, S>,
    previous: Option<S>,
    own_previous: Option<S>,
    foreign: bool,
    ledger: LedgerBase,
    /// The base with its withheld lines as they were.
    known: Option<S>,
    /// The base's file, by name.
    from: S,
    /// The saved summary copy begin recorded.
    copy: Option<(S, PStr)>,
    past: Past,
    mode: Rc<Mode>,
    plan: Option<Plan>,
    jobs: HashMap<S, Val>,
    evidence: Vec<Val>,
    chain: Vec<Chain>,
    transcript: Option<PStr>,
    times: BTreeSet<S>,
    floor: Option<Option<f64>>,
}

/// The draft as it is written, and what the lints said.
struct Checked {
    body: S,
    res: Found,
    keep: Vec<Item>,
    moved: Vec<Moved>,
    fixes: Vec<Fix>,
    rules: BTreeSet<&'static str>,
}

/// The approvals the frontmatter lists.
#[derive(Default)]
struct Listed {
    checked: Vec<S>,
    origins: BTreeMap<S, &'static str>,
    words: BTreeSet<S>,
}

impl Publish {
    fn new(st: Stage, full: bool) -> Result<Publish, End> {
        let Stage {
            dir,
            settings: s,
            mut ctx,
        } = st;
        let at = |k: &str| str_at(&s, k).unwrap_or_else(|| PStr::ascii(""));
        let (sid, bucket, stem, nonce) = (at("session_id"), at("bucket"), at("stem"), at("nonce"));
        // a ticket pattern only Perl takes sends the call there while nothing is written yet
        let here = str_at(&s, "cwd").or_else(|| str_at(&s, "worktree"));
        let here = here.unwrap_or_else(|| bucket.clone());
        let branch = gitfacts::git(&here.b, &["rev-parse", "--abbrev-ref", "HEAD"]);
        let branch = gitfacts::line(branch).map(|b| b.0);
        for n in [branch, str_at(&s, "branch"), Some(sutil::basename(&bucket))] {
            core_calls::ticket(&mut ctx.rc, n.as_ref())?;
        }
        let number = attempt(&dir);
        let rev = template_rev(&ctx.rc.ctx.root);
        let floor = str_at(&s, "acuity_floor").filter(|f| S(f.clone()).m(r"\A[a-z]+\z", ""));
        let row = Fields::from([
            ("kind", jsonc::s("handoff")),
            ("writer", jsonc::s("handoff")),
            ("bytes", count(0)),
            ("lint_rules", Val::Arr(Vec::new())),
            ("size_band", Val::Null),
            ("attempt", number.map_or(Val::Null, count)),
            ("template_rev", rev.map_or(Val::Null, |r| jsonc::s(&r))),
            (
                "acuity_floor",
                Val::Str(floor.unwrap_or_else(|| PStr::ascii("-"))),
            ),
        ]);
        Ok(Publish {
            sid_dir: core_calls::sid_dir(&ctx),
            dir,
            s,
            c: ctx,
            sid,
            bucket,
            stem,
            nonce,
            row,
            ht: None,
            now: 0,
            git: Rc::default(),
            full,
            told: BTreeSet::new(),
        })
    }

    fn at(&self, key: &str) -> Option<PStr> {
        str_at(&self.s, key)
    }

    /// `$s->{cwd} // $s->{worktree} // $s->{bucket}`.
    fn place(&self) -> PStr {
        let p = self.at("cwd").or_else(|| self.at("worktree"));
        p.unwrap_or_else(|| self.bucket.clone())
    }

    fn log_row(&self) {
        let row = self.row.iter().map(|(k, v)| (*k, v.clone())).collect();
        self.c.log("handoff_publish", row);
    }

    /// publish::_refuse.
    fn refuse(&mut self, why: PStr) -> End {
        let class = S(why.clone()).with(r"\s.*", "s", "");
        let r = fmt("REFUSED:{}", &[&class]);
        self.row.insert("result", Val::Str(r.0));
        self.log_row();
        End::Refused {
            why,
            after: Vec::new(),
        }
    }

    fn sized(&mut self, body: &S) {
        const K: usize = 1024;
        let n = body.size();
        let band = if n < 6 * K {
            "lt6k"
        } else if n <= 15 * K {
            "6-15k"
        } else if n <= 20 * K {
            "15-20k"
        } else {
            "gt20k"
        };
        self.row.insert("bytes", count(n));
        self.row.insert("size_band", jsonc::s(band));
    }

    fn run(mut self, out: &mut Cli, status: &PStr) -> Result<i32, End> {
        if sutil::exists(&glue(&[&self.dir, &"/published"])) {
            return Err(self.refuse(lit("already-published")));
        }
        if let Some(why) = core::roots_check(&self.c) {
            return Err(self.refuse(lit(why)));
        }
        let body = sutil::read_text(&glue(&[&self.dir, &"/body.md"]), None).map(S);
        let Some(body) = body.filter(|b| b.m(r"\S", "")) else {
            return Err(self.refuse(lit("no-draft")));
        };
        if self.c.rc.spec.is_err() {
            return Err(self.refuse(lit("spec-missing")));
        }
        let need = [
            "frontmatter_keys_handoff",
            "frontmatter_keys_export",
            "time_re",
            "lint_ids",
            "carry.tag_re",
            "private_path_classes",
        ];
        if let Some(k) = spec_texts::missing(self.c.rc.spec.as_ref().ok(), &need) {
            return Err(self.refuse(lit(&format!("spec-missing {k}"))));
        }
        self.ht = self
            .at("handoff_ht")
            .filter(|h| handoff_turn::valid_ht(&h.b));
        if let Some(h) = &self.ht {
            self.row.insert("ht", Val::Str(h.clone()));
        }
        // a claim whose file was never placed is filled by a retry of the same stage
        let mut claimed: Option<PStr> = None;
        if let (Some(ht), Some(d)) = (&self.ht, &self.sid_dir)
            && handoff_turn::record(&d.b, &ht.b).is_some()
            && let Some(done) = handoff_turn::published_of(&d.b, &ht.b)
            && !done.is_empty()
        {
            let done = util::text(&done);
            let stem = self.at("stem");
            if !claimed_free(&done, &self.bucket, stem.as_ref()) {
                let why = glue(&[&"handoff-exists ", &done]);
                return Err(self.refuse(why));
            }
            claimed = Some(done);
        }
        let m = self.material()?;
        let mut x = self.check(&m, body)?;
        let listed = self.report(out, &m, &mut x)?;
        let front = self.write(out, &m, x, listed, status, claimed)?;
        self.export(out, &m, front)?;
        Ok(0)
    }

    // -------------------------------------------------------------- what is there

    fn material(&mut self) -> Result<Material, End> {
        let restart = glue(&[&self.dir, &"/restart"]);
        let mut recipes = BTreeMap::new();
        for f in sutil::list_dir(&restart) {
            let p = glue(&[&restart, &"/", &f]);
            if f.b.ends_with(b".md") && sutil::is_file(&p) {
                let t = sutil::read_text(&p, None).unwrap_or_else(|| PStr::ascii(""));
                recipes.insert(S(f), S(t));
            }
        }
        let mut extra = BTreeMap::new();
        for f in ["ledger.md", "inflight.md"] {
            let p = glue(&[&self.dir, &"/", &f]);
            if let Some(t) = Some(&p).filter(|p| sutil::is_file(p)) {
                let t = sutil::read_text(t, None).unwrap_or_else(|| PStr::ascii(""));
                extra.insert(s(f), S(t));
            }
        }
        let read = |p: Option<PStr>| {
            let p = p.filter(sutil::is_file)?;
            read_doc(&p).map(|d| S(d.parsed.body))
        };
        let kind = self.at("previous_kind").unwrap_or_else(|| PStr::ascii(""));
        let foreign = util::is(&kind, "foreign");
        let own = util::is(&kind, "own") || util::is(&kind, "chain");
        let previous = read(on(&self.s, "previous_handoff"));
        let own_previous = read(on(&self.s, "own_previous_handoff").filter(|_| foreign));
        let here = self.place();
        let mode = repomode::mode(&mut self.c.rc, Some(&here.b));
        let private = glue(&[&self.bucket, &"/", &self.stem, &".md"]);
        let repo = mode.repo && mode.root_path.is_some();
        let plan = repo.then(|| export::plan(&mode, &private));
        // the own chain's file: its checked approvals carry when it is own by its links too
        let own_path = if own {
            self.at("previous_handoff")
        } else {
            self.at("own_previous_handoff").filter(|_| foreign)
        };
        let jobs = recorded(self.sid_dir.as_ref());
        let evidence = stage::evidence_rows(&self.dir);
        // a handoff this session saved after begin is the newest own one, so it decides, not begin's
        let newer = newer_own(&self.c, &self.s, &self.bucket, &self.sid, own_path.as_ref());
        let own_path = newer.as_ref().map(|d| d.path.clone()).or(own_path);
        let chain = chain_doc(&self.c, own_path.as_ref(), Some(&self.sid));
        // what a handoff of the own line holds as used or denied, or ends, no draft makes usable again
        super::perl::take_failure();
        let (files, last) = past_files(&self.c, &self.bucket, &self.sid, own_path.as_ref());
        let past = past(&self.c.rc, files, last);
        if let Some(e) = super::perl::take_failure() {
            return Err(End::die(&format!("an approval pattern did not run: {e}")));
        }
        let (cwd, wt) = (self.at("cwd"), self.at("worktree"));
        let cwds: Vec<&PStr> = [&cwd, &wt].into_iter().flatten().collect();
        let roots: Vec<&[u8]> = self.c.read_roots().into_iter().map(|r| &r.b[..]).collect();
        let transcript = session_path::transcript_path(Some(&roots), &self.sid.b, &cwds);
        // the draft holds only the ledger's changes: publishing without the file begin read would drop every
        // unchanged line
        let text = if own {
            previous.clone()
        } else {
            own_previous.clone()
        };
        let ledger = ledger_base(&self.c, &self.dir, &self.s, text, newer.as_ref());
        if let Some(why) = &ledger.why {
            if !self.full {
                let why = fmt(
                    "ledger-base {}; write every ledger line you still have into body.md, then publish with --ledger-full",
                    &[why],
                );
                return Err(self.refuse(why.0));
            }
            self.row.insert("ledger_full", Val::Bool(true));
        }
        let file = ledger.file.as_ref().or(own_path.as_ref());
        let from = file.map_or_else(|| s("the previous handoff"), |p| S(sutil::basename(p)));
        // a withheld line of the base stands in an older file of this folder: the reuse check reads it there
        let mut older = Older::new(&self.c, &self.bucket, own_path.as_ref());
        let base = ledger.text.as_ref();
        let known = base.map(|t| ledgermerge::unfold(t, |f, n| older.line(f, n)));
        Ok(Material {
            known,
            from,
            ledger,
            copy: saved_copy(&self.s),
            past,
            jobs,
            evidence,
            times: stage::printed_times(&self.dir, &self.s),
            floor: quote_floor(&self.c, &self.sid),
            chain: chain.into_iter().collect(),
            recipes,
            extra,
            previous,
            own_previous,
            foreign,
            mode,
            plan,
            transcript,
        })
    }

    // -------------------------------------------------------------- the checks

    fn lint(&mut self, m: &Material, body: &S, known: &Known) -> Result<Found, End> {
        let brand = S(self.c.brand());
        let floor = self.row.get("acuity_floor").and_then(util::plain).map(S);
        let floor = floor.filter(|f| *f != "-");
        let queue_off = self.at("queue_mode").is_some_and(|q| util::is(&q, "off"));
        let r = lint::lint(
            &mut self.c.rc,
            &In {
                body,
                recipes: &m.recipes,
                extra: &m.extra,
                previous: m.previous.as_ref(),
                foreign: m.foreign,
                own_previous: m.own_previous.as_ref(),
                repo: m.plan.as_ref().map(|p| (&*m.mode, p)),
                jobs: &m.jobs,
                times: &m.times,
                evidence: &m.evidence,
                bucket: &self.bucket,
                brand: &brand,
                acuity_floor: floor.as_ref(),
                queue_off,
                chain: &m.chain,
                past: &m.past,
                transcript: m.transcript.as_ref(),
                sid: &self.sid,
                floor: m.floor,
                context_only: self.ht.is_some(),
                ledger: Base {
                    text: m.ledger.text.as_ref(),
                    known: m.known.as_ref(),
                    file: &m.from,
                    at: m.ledger.at,
                    newer: m.ledger.newer.as_ref(),
                    expected: m.ledger.expected.as_ref(),
                    copy: m.copy.as_ref().map(|(t, p)| (t, p)),
                },
                known,
                cwd: &sutil::cwd(),
                git: &self.git,
            },
        );
        match r {
            Err(End::Die(e)) if e.b.starts_with(b"spec-missing ") => Err(self.refuse(e)),
            r => r,
        }
    }

    /// The lints, what publish mends itself, and the approval lines that go to Open questions.
    fn check(&mut self, m: &Material, draft: S) -> Result<Checked, End> {
        let mut res = self.lint(m, &draft, &Known::new())?;
        let fx = lint::fix::fix(&self.c.rc, &draft, &res.blocking);
        let mut body = fx.body;
        if !fx.fixes.is_empty() {
            res = self.lint(m, &body, &fx.was)?;
        }
        let drafted = |n: usize| fx.map.get(&n).copied().unwrap_or(n);
        let forms = Forms::of(&self.c.rc);
        let mv = move_lines(
            &forms,
            &body,
            &res.blocking,
            &res.approvals.why,
            &[
                m.previous.as_ref(),
                m.own_previous.as_ref(),
                m.ledger.text.as_ref(),
                m.extra.get(&s("ledger.md")),
            ],
        );
        let mut rules: BTreeSet<&'static str> = mv.moved.iter().map(|x| x.rule).collect();
        let (mut keep, mut moved, mut map) = (mv.keep, mv.moved, fx.map.clone());
        if !moved.is_empty() {
            if keep.is_empty() {
                body = mv.body;
                // a line that was rewritten reads through to its draft text
                let mut known = fx.was.clone();
                for (new, old) in mv.was {
                    let d = fx.was.get(&old).cloned().unwrap_or_else(|| vec![old]);
                    known.insert(new, d);
                }
                res = self.lint(m, &body, &known)?;
                map = mv.map.iter().map(|(k, n)| (*k, drafted(*n))).collect();
                keep = res.blocking.clone();
            }
            for x in &mut moved {
                x.line = drafted(x.line);
                for l in [&mut x.refs, &mut x.see, &mut x.see_both] {
                    l.iter_mut().for_each(|n| *n = drafted(*n));
                }
            }
        }
        res.advisory = draft_lines(res.advisory, &map);
        let keep = draft_lines(keep, &map);
        rules.extend(fx.fixes.iter().map(|f| f.rule));
        Ok(Checked {
            body,
            res,
            keep,
            moved,
            fixes: fx.fixes,
            rules,
        })
    }

    /// Prints every finding, puts back what publish restores, and refuses a draft that still breaks a rule.
    fn report(&mut self, out: &mut Cli, m: &Material, x: &mut Checked) -> Result<Listed, End> {
        let ap = &x.res.approvals;
        let mut listed = Listed {
            checked: ap.checked.clone(),
            origins: ap.origins.clone(),
            words: ap.words.clone(),
        };
        let (mut classes, mut context) = (ap.classes.clone(), ap.context);
        if self.ht.is_some() {
            // nothing of a plugin's handoff counts as checked but the standing approvals put back from the
            // own chain's file
            (listed, classes) = (Listed::default(), Vec::new());
            if x.keep.is_empty() {
                let forms = Forms::of(&self.c.rc);
                let cwd = sutil::cwd();
                super::perl::take_failure();
                let ended = core_calls::ledger_ended(&self.c.rc, &x.body);
                let ap = Ap::sharing(&mut self.c.rc, cwd, self.git.clone());
                let (keys, whole): (Vec<Key>, bool) = if forms.denied_enabled {
                    refused(&ap, m.transcript.as_ref(), &self.sid)
                } else {
                    (Vec::new(), true)
                };
                // a refusal may stand in what was not read
                let keys = whole.then_some(&keys[..]);
                let r = restore_standing(&ap, &forms, &x.body, &m.chain, keys, (&m.past, &ended));
                let all = r.lines.iter().flat_map(|l| ap.classes(&l.e).outward);
                let all: BTreeSet<S> = all.collect();
                // what a lost answer of git's leaves open was not put back; the classes ask git for the gate only
                super::perl::take_lost();
                if let Some(e) = super::perl::take_failure() {
                    // in doubt an approval is not put back
                    return Err(End::die(&format!("an approval pattern did not run: {e}")));
                }
                context = context.saturating_sub(r.ids.len());
                if !r.ids.is_empty() {
                    x.body = r.body;
                }
                classes = all.into_iter().collect();
                listed = Listed {
                    checked: r.ids,
                    origins: r.origins,
                    words: r.words,
                };
            }
        }
        // an approval moved to Open questions or put back here is not a dropped one
        let back = |id: &S| listed.checked.contains(id) && self.ht.is_some();
        let gone = |id: &S| back(id) || x.moved.iter().any(|m| m.id == *id);
        x.res
            .advisory
            .retain(|(rule, at)| *rule != "approval-dropped" || !gone(at));
        self.sized(&x.body);
        let all = x.keep.iter().chain(&x.res.advisory);
        x.rules.extend(all.map(|i| i.0));
        let rules = x.rules.iter().map(|r| jsonc::s(r)).collect();
        self.row.insert("lint_rules", Val::Arr(rules));
        let acuity = x.res.acuity.as_ref().map(|a| a.0.clone());
        let acuity = acuity.unwrap_or_else(|| PStr::ascii("-"));
        self.row.insert("acuity", Val::Str(acuity));
        let lg = &x.res.ledger;
        let n = [
            ("carried", lg.merged.carried.len()),
            ("changed", lg.merged.changed.len()),
            ("reused", lg.reused.len()),
            ("in_copy", lg.in_copy.len()),
            ("withheld", lg.merged.withheld.len()),
        ];
        if n.iter().any(|(_, n)| *n > 0) {
            let l = n.into_iter().enumerate();
            let l = l.filter(|(i, (_, n))| *i < 3 || *n > 0);
            let l = l.map(|(_, (k, n))| (k, count(n))).collect();
            self.row.insert("ledger", jsonc::map(l));
        }
        let ap = &x.res.approvals;
        if ap.lines > 0 {
            let mut l = vec![
                ("lines", count(ap.lines)),
                ("checked", count(listed.checked.len())),
                ("unchecked", count(ap.unchecked)),
            ];
            if context > 0 {
                l.push(("context", count(context)));
            }
            self.row.insert("approvals", jsonc::map(l));
            self.row.insert("approval_classes", texts(&classes));
        }
        let left = self.left_out(x)?;
        self.say(out, x, x.keep.is_empty() && left.is_empty())?;
        if !x.keep.is_empty() || !left.is_empty() {
            self.unwritten(
                out,
                m,
                lg.merged.withheld.iter().map(|h| (&h.name[..], h.n)),
            );
        }
        if !x.keep.is_empty() {
            self.row.insert("result", jsonc::s("REFUSED:lint"));
            self.row.insert("blocking", count(x.keep.len()));
            self.log_row();
            let n = x.keep.len().to_string();
            return Err(End::Refused {
                why: glue(&[
                    &"lint (",
                    &n,
                    &" blocking); draft kept at ",
                    &self.dir,
                    &"/body.md",
                ]),
                after: Vec::new(),
            });
        }
        if !left.is_empty() {
            let why = format!(
                "ledger-approvals {}: not in the draft; write each into ## Approvals of body.md with its present state (not yet used, used <stamp>, or context only when denied), or end it with a Superseded line, then publish again; a second publish saves without them",
                left.join(", ")
            );
            return Err(self.refuse(lit(&why)));
        }
        if !x.moved.is_empty() {
            self.row.insert("approvals_moved", count(x.moved.len()));
        }
        self.put_back(out, m, x)?;
        if !x.fixes.is_empty() {
            self.row.insert("lint_fixed", count(x.fixes.len()));
        }
        Ok(listed)
    }

    /// The usable approvals the draft neither holds nor ends, each named once before anything is written: the
    /// next call saves without them. Not in a plugin's turn: an approval written there is context only.
    fn left_out(&self, x: &Checked) -> Result<Vec<String>, End> {
        let file = glue(&[&self.dir, &"/", &stage::APPR_TOLD]);
        let was = sutil::read_text(&file, None).map(|t| S(t).lines());
        let was = was.unwrap_or_default();
        if self.ht.is_some() {
            return Ok(Vec::new());
        }
        let all = x.res.advisory.iter();
        let left = all.filter(|(rule, at)| {
            *rule == "approval-dropped" && at.m(r"\AU-[0-9]+\z", "") && !was.contains(at)
        });
        let left: Vec<String> = left
            .map(|(_, at)| String::from_utf8_lossy(&at.0.b).into_owned())
            .collect();
        for i in &left {
            stamp::append_line(&file, &PStr::ascii(&format!("{i}\n")))?;
        }
        Ok(left)
    }

    /// Old lines that may not be written (a secret or a private path is in them), with every refusal.
    fn unwritten<'a>(
        &self,
        out: &mut Cli,
        m: &Material,
        l: impl Iterator<Item = (&'a str, usize)>,
    ) {
        for (name, n) in l {
            let (name, file) = (s(&named(name, n, m)), &m.from);
            let at = s(&(n + m.ledger.at).to_string());
            out.say(&fmt("LOST {}: its text holds a secret or a private path, so publish may not write it; write it out again without that (line {} of {})", &[&name, &at, file]).0);
        }
    }

    /// The ledger lines the draft left out go back into the written text, never into body.md. Then a second
    /// reader checks the result against the base: every line of it stands in the text, or a line that is
    /// printed names it. It refuses once, with each line to write again; from then on publish puts them back
    /// itself. An approval is only named, and for a line that may not be written a note stands.
    fn put_back(&mut self, out: &mut Cli, m: &Material, x: &mut Checked) -> Result<(), End> {
        let Some(base) = &m.ledger.text else {
            return Ok(());
        };
        super::perl::take_failure();
        let o = core_calls::ledger_opts(&self.c.rc);
        let repo = m.plan.as_ref().map(|p| (&*m.mode, p));
        let bad = Refused::new(&mut self.c.rc, repo);
        let w = With {
            o: &o,
            bad: &|t| bad.is(t),
            file: &m.from,
            at: m.ledger.at,
        };
        let mg = ledgermerge::merge(Some(base), &x.body, &w);
        let text = fault(&mg);
        let lost = ledgermerge::verify(Some(base), &text, &mg, &w);
        let (appr, rest): (Vec<Lost>, Vec<Lost>) = lost.into_iter().partition(|l| l.appr);
        let (hidden, back): (Vec<&Lost>, Vec<&Lost>) = rest.iter().partition(|l| bad.is(&l.text));
        let mut seen = BTreeSet::new();
        let held = mg.withheld.iter().map(|h| (h.name.clone(), h.n));
        let held = held.chain(hidden.iter().map(|l| (l.name.clone(), l.n)));
        let held: Vec<(String, usize)> = held.filter(|h| seen.insert(h.clone())).collect();
        let put = (!rest.is_empty()).then(|| ledgermerge::restore(&text, &rest, &w));
        bad.end()?;
        if let Some(e) = super::perl::take_failure() {
            return Err(End::die(&format!("a ledger pattern did not run: {e}")));
        }
        let name = |l: &Lost| named(&l.name, l.n, m);
        let back_names: Vec<String> = back.iter().map(|l| name(l)).collect();
        let appr_names: Vec<String> = appr.iter().map(name).collect();
        let held_names: Vec<String> = held.iter().map(|(i, n)| named(i, *n, m)).collect();
        let file = glue(&[&self.dir, &"/", &stage::LOST_TOLD]);
        let any = !back.is_empty() || !appr.is_empty() || !held.is_empty();
        if any && !sutil::exists(&file) {
            for (l, name) in back.iter().zip(&back_names) {
                for t in l.text.lines() {
                    out.say(&fmt("LOST {}: {}", &[&s(name), &t]).0);
                }
            }
            for l in &appr {
                out.say_str(&format!(
                    "LOST {}: an approval; write it with its present state",
                    l.name
                ));
            }
            self.unwritten(out, m, held.iter().map(|(i, n)| (&i[..], *n)));
            let mut seen = BTreeSet::new();
            let all = [back_names, appr_names, held_names].concat();
            let all: Vec<String> = all.into_iter().filter(|n| seen.insert(n.clone())).collect();
            for n in &all {
                stamp::append_line(&file, &PStr::ascii(&format!("{n}\n")))?;
            }
            let why = format!("ledger-lost {}; draft kept at ", all.join(", "));
            return Err(self.refuse(glue(&[&lit(&why), &self.dir, &"/body.md"])));
        }
        let text = put.unwrap_or(text);
        for (rule, l) in [
            ("ledger-restored", &back_names),
            ("approval-dropped", &appr_names),
            ("ledger-withheld", &held_names),
        ] {
            if l.is_empty() {
                continue;
            }
            if rule == "ledger-withheld" {
                for (name, (_, n)) in l.iter().zip(&held) {
                    let at = ledger_place(*n, m);
                    out.say(
                        &fmt(
                            "LOST {}: only a note stands for it; the old text is {}",
                            &[&s(name), &at],
                        )
                        .0,
                    );
                }
            } else {
                out.say_str(&format!("ADVISORY {rule} {}", l.join(", ")));
            }
            self.why(out, "", rule, None, true)?;
            x.rules.insert(rule);
            let rules = x.rules.iter().map(|r| jsonc::s(r)).collect();
            self.row.insert("lint_rules", Val::Arr(rules));
        }
        if text != x.body {
            x.body = text;
            let body = x.body.clone();
            self.sized(&body);
        }
        Ok(())
    }

    /// Under the first line of a rule its `why` and `fix` from the spec. `saved`: the file is written then, and a
    /// saved stage is never published again, so the fix is one for the report or the next handoff.
    fn why(
        &mut self,
        out: &mut Cli,
        kind: &'static str,
        id: &'static str,
        fix: Option<&str>,
        saved: bool,
    ) -> Result<(), End> {
        let all = spec_texts::lint_texts(self.c.rc.spec.as_ref().ok());
        if all.is_empty() || !self.told.insert((kind, id)) {
            return Ok(());
        }
        let none = || End::die(&format!("lint id {id} has no lint_texts entry in the spec"));
        let (w, f) = all.get(&s(id)).ok_or_else(none)?;
        let f = match fix {
            Some(f) => s(f),
            None if saved
                && !f.m(r"\breport\b", "")
                && !(f.m(r"\A(?:none needed|nothing to do)\b", "") && !f.m(r";\s*else\b", "")) =>
            {
                fmt(
                    "none for this handoff, it is saved; in the next one: {}",
                    &[f],
                )
            }
            None => f.clone(),
        };
        out.say(&fmt("  why: {} · fix: {}", &[w, &f]).0);
        Ok(())
    }

    /// One line per finding; under the first one of each kind its `why` and `fix`.
    fn say(&mut self, out: &mut Cli, x: &Checked, saved: bool) -> Result<(), End> {
        for (id, at) in &x.keep {
            out.say(&fmt("LINT {} {}", &[&s(id), at]).0);
            self.why(out, "", id, None, saved)?;
        }
        let blocked = !x.keep.is_empty();
        let fix = if blocked {
            "none needed: publish moves the line once the LINT lines are fixed"
        } else {
            "none needed: the handoff is written with the line moved; list it in the report"
        };
        for m in &x.moved {
            out.say(&moved_line(m).0);
            self.why(out, "moved", m.rule, Some(fix), saved)?;
        }
        let fix = if blocked {
            "none needed: publish makes this change once the LINT lines are fixed"
        } else {
            "none needed: the handoff is written with this change"
        };
        for f in &x.fixes {
            let head = format!("ADVISORY {} line {}: ", f.rule, f.line);
            out.say(&fmt("{}{}", &[&s(&head), &f.text]).0);
            self.why(out, "fixed", f.rule, Some(fix), saved)?;
        }
        for (id, at) in &x.res.advisory {
            out.say(&fmt("ADVISORY {} {}", &[&s(id), at]).0);
            self.why(out, "", id, None, saved)?;
        }
        Ok(())
    }

    // -------------------------------------------------------------- the files

    /// Files the stage into evidence/<stem>/: the recipes with their job, the stage's own lists, and the
    /// MANIFEST.tsv of all.
    fn file_stage(&self, m: &Material) -> Result<(), End> {
        let edir = glue(&[&self.bucket, &"/evidence/", &self.stem]);
        let mut rows: Vec<Row> = Vec::new();
        for r in &m.evidence {
            if str_at(r, "status").is_some_and(|v| util::is(&v, "missing")) {
                continue;
            }
            let at = |k: &str| str_at(r, k);
            let meaning = at("meaning").or_else(|| {
                let away = at("where").is_some_and(|w| util::is(&w, "dispose"));
                away.then(|| PStr::ascii("disposable"))
            });
            rows.push(Row([
                at("copy"),
                at("origin"),
                at("bytes"),
                at("sha256"),
                at("mtime"),
                at("ts"),
                on(r, "copy").map(|_| PStr::ascii("0600")),
                Some(PStr::ascii(scan_word(r))),
                None,
                meaning,
            ]));
        }
        let copied: HashMap<S, Option<PStr>> = m
            .evidence
            .iter()
            .filter_map(|r| Some((S(on(r, "copy")?), str_at(r, "sha256"))))
            .collect();
        // (its name below the folder, the text, what it is, where it was)
        let mut files: Vec<(S, S, S, PStr)> = Vec::new();
        for (f, t) in &m.recipes {
            let script = t.cap(r"^\s*script:\s*(\S+)", "m").map(|c| c.s(1));
            let script = script.filter(|p| !p.m(r"\Anone\z", "i"));
            let sha = script.map(|p| {
                let p = script_path(&p, &self.bucket);
                match copied.get(&p) {
                    Some(sha) => sha.clone().unwrap_or_else(|| PStr::ascii("")),
                    None => PStr::ascii(&sha256_file(&p.0).unwrap_or_else(|| "none".into())),
                }
            });
            let sha = sha.unwrap_or_else(|| PStr::ascii("none"));
            let mut t = job_lines(t, &m.jobs);
            if !t.0.b.ends_with(b"\n") {
                t.add("\n");
            }
            let sid = S(self.sid.clone());
            t.push(&fmt(
                "sha256: {}\norigin_session_id: {}\n",
                &[&S(sha), &sid],
            ));
            let item = f.with(r"\.md\z", "", "");
            files.push((
                fmt("restart/{}", &[f]),
                t,
                fmt("restart recipe {}", &[&item]),
                glue(&[&self.dir, &"/restart/", &f.0]),
            ));
        }
        for (f, t) in &m.extra {
            let what = if *f == "ledger.md" {
                "ledger"
            } else {
                "in-flight overflow"
            };
            let from = glue(&[&self.dir, &"/", &f.0]);
            files.push((f.clone(), t.clone(), s(what), from));
        }
        let own = |r: &Row| {
            r.get("copy_path")
                .is_some_and(|p| under(p, &edir).is_some())
        };
        if !files.is_empty() || rows.iter().any(own) {
            sutil::mkdir_p(&edir)?;
        }
        let new = |p: &PStr, t: &PStr| -> Result<(), End> {
            if sutil::write_excl(p, t, 0o600)? {
                return Ok(());
            }
            Err(Died(glue(&[&"exists: ", p]).b).into())
        };
        for (rel, t, what, from) in files {
            let dest = glue(&[&edir, &"/", &rel.0]);
            sutil::mkdir_p(&sutil::dirname(&dest))?;
            new(&dest, &t.0)?;
            let sum = sha256_file(&dest).map(|h| PStr::ascii(&h));
            let changed = std::fs::metadata(fs::path(&dest.b)).ok();
            let changed = changed.map(|m| sutil::mtime(&m));
            let ascii = |t: String| Some(PStr::ascii(&t));
            rows.push(Row([
                Some(dest.clone()),
                Some(from),
                ascii(t.size().to_string()),
                sum,
                ascii(iso_local(changed)),
                ascii(iso_local(Some(self.now))),
                Some(PStr::ascii("0600")),
                Some(PStr::ascii("full")),
                None,
                Some(what.0),
            ]));
        }
        if !rows.is_empty() {
            sutil::mkdir_p(&edir)?;
            let head = PStr::ascii(&format!("{}\n", MANIFEST_COLS.join("\t")));
            let l = std::iter::once(head).chain(rows.iter().map(manifest_line));
            let all: Vec<PStr> = l.collect();
            let all = util::cat(&all.iter().collect::<Vec<_>>());
            new(&glue(&[&edir, &"/MANIFEST.tsv"]), &all)?;
        }
        Ok(())
    }

    /// The handoff's frontmatter, every key that is set.
    fn front(
        &mut self,
        listed: &Listed,
        status: &PStr,
        w: &workfacts::Where,
        g: Option<&workfacts::Work>,
    ) -> Front {
        let branch = g.and_then(|g| g.branch.clone()).or(self.at("branch"));
        let pid = core::claude_pid(&mut self.c.rc).map(|p| p.pid);
        let bucket = sutil::basename(&self.bucket);
        // asked for before the first file was written: no pattern of Perl's gets here
        let mut ticket = |n: Option<&PStr>| core_calls::ticket(&mut self.c.rc, n).ok().flatten();
        let ticket = ticket(branch.as_ref()).or_else(|| ticket(Some(&bucket)));
        let lane = self
            .at("queue_lane")
            .filter(|l| S(l.clone()).m(r"\A(?:lane|auto):[A-Za-z0-9._\/-]+\z", ""));
        let foreign = self
            .at("previous_kind")
            .is_some_and(|k| util::is(&k, "foreign"));
        let ascii = |t: &str| Some(PStr::ascii(t));
        let checked = join(", ", &listed.checked);
        let head = g.and_then(|g| g.head_full.clone());
        let l = [
            ("kind", ascii("handoff")),
            ("writer", ascii("handoff")),
            ("nonce", Some(self.nonce.clone())),
            ("date", ascii(&iso_local(Some(self.now)))),
            ("session_id", Some(self.sid.clone())),
            ("actor", ascii("main")),
            ("previous_session_id", self.at("previous_session_id")),
            ("lineage_reason", self.at("lineage_reason")),
            ("claude_pid", pid.and_then(|p| ascii(&p.to_string()))),
            ("cc_version", self.cc_version()),
            ("plugin_version", Some(self.c.version())),
            ("plugin_root", Some(util::text(&self.c.rc.ctx.root))),
            ("repository", self.at("repo")),
            ("bucket", self.at("bucket_rel")),
            ("worktree", w.worktree.clone().or(self.at("worktree"))),
            ("branch", branch),
            ("git_commit", head.or(self.at("head"))),
            ("status", Some(status.clone())),
            ("ticket", ticket),
            ("queue_lane", lane),
            ("previous_handoff", self.at("previous_handoff")),
            ("gsd", self.at("gsd_state")),
            ("previous_kind", self.at("previous_kind")),
            (
                "own_previous_handoff",
                self.at("own_previous_handoff").filter(|_| foreign),
            ),
            (
                "approvals_checked",
                (!listed.checked.is_empty()).then_some(checked.0),
            ),
            (
                "requested_by",
                self.ht.as_ref().and_then(|_| ascii("plugin")),
            ),
        ];
        l.into_iter()
            .filter_map(|(k, v)| Some((k.to_string(), v?)))
            .collect()
    }

    /// publish::_cc_version: the last version the mod recorded.
    fn cc_version(&self) -> Option<PStr> {
        let watch = self.c.watch.clone().unwrap_or_else(|| PStr::ascii(""));
        let d = sutil::read_object(&glue(&[&watch, &"/version.json"]))?;
        let v = util::plain_at(&d, "lastVersion").or_else(|| util::plain_at(&d, "version"))?;
        S(v.clone()).m(r"\A[0-9A-Za-z.+-]{1,32}\z", "").then_some(v)
    }

    /// Creates the handoff: written and read back under another name first, then claimed for its handoff
    /// turn, then linked into place.
    fn create(
        &mut self,
        head: &PStr,
        body: &S,
        sentinel: &PStr,
        claimed: Option<&PStr>,
    ) -> Result<PStr, End> {
        for _ in 0..5 {
            let path = match claimed {
                Some(p) => p.clone(),
                None => unique_path(&self.bucket, &self.stem, ".md")?,
            };
            let text = export::with_self(body, &path);
            let content = glue(&[head, &text.0, &"\n", sentinel, &"\n"]);
            let n = u32::from_str_radix(&crate::sha::rand_hex(7), 16).unwrap_or(0) % 1_000_000;
            let more = format!(".md.publish-{}-{n}", std::process::id());
            let tmp = glue(&[&self.bucket, &"/.", &self.stem, &more]);
            let r = self.create_at(&tmp, &path, &content, sentinel, claimed.is_some());
            if sutil::exists(&tmp) {
                let _ = std::fs::remove_file(fs::path(&tmp.b));
            }
            if r? {
                return Ok(path);
            }
        }
        Err(End::die("no free handoff name"))
    }

    fn create_at(
        &mut self,
        tmp: &PStr,
        path: &PStr,
        content: &PStr,
        sentinel: &PStr,
        claimed: bool,
    ) -> Result<bool, End> {
        if !sutil::write_excl(tmp, content, 0o600)? {
            return Err(Died(glue(&[&"publish tmp exists: ", tmp]).b).into());
        }
        let back = sutil::read_file(tmp, None).filter(|b| *b == content.b);
        let last = back.and_then(|b| {
            let l = S::text(&b).lines();
            l.into_iter().rev().find(|l| l.m(r"\S", ""))
        });
        if last.is_none_or(|l| !util::eq(&l.0, sentinel)) {
            return Err(Died(glue(&[&"read-back failed: ", path]).b).into());
        }
        if let (Some(ht), Some(d), false) = (&self.ht, &self.sid_dir, claimed) {
            // one handoff per plugin handoff turn: the claim comes before the file
            let (ok, have) = handoff_turn::mark_published(&d.b, &ht.b, &path.b)?;
            if !ok {
                let _ = std::fs::remove_file(fs::path(&tmp.b));
                let why = glue(&[&"handoff-exists ", &util::text(&have)]);
                return Err(self.refuse(why));
            }
        }
        Ok(place(tmp, path, content, self.ht.is_some())?)
    }

    fn write(
        &mut self,
        out: &mut Cli,
        m: &Material,
        x: Checked,
        listed: Listed,
        status: &PStr,
        claimed: Option<PStr>,
    ) -> Result<Written, End> {
        self.now = sutil::now();
        if !sutil::is_dir(&self.bucket) {
            sutil::mkdir_p(&self.bucket)?;
        }
        self.file_stage(m)?;
        let (w, g) = workfacts::facts(&self.place());
        let front = self.front(&listed, status, &w, g.as_ref());
        let brand = self.c.brand();
        let marker = glue(&[
            &"\u{27ea}",
            &brand,
            &" v1 n=",
            &self.nonce,
            &" s=manual\u{27eb}",
        ]);
        let sentinel = glue(&[&"\u{27ea}/", &brand, &" n=", &self.nonce, &"\u{27eb}"]);
        let doc = self.c.rc.spec.as_ref().ok();
        let fits =
            |r: Option<Rc<super::perl::Re>>, t: &PStr| r.is_none_or(|r| S(t.clone()).m(&r, ""));
        if !fits(marker_re(doc), &marker) || !fits(sentinel_re(doc), &sentinel) {
            return Err(End::die("marker does not match the spec grammar"));
        }
        let mut head = PStr::ascii("---\n");
        for k in frontmatter_keys(doc, "handoff") {
            let v = front.iter().find(|(n, _)| k == n.as_str());
            if let Some((_, v)) = v.filter(|(_, v)| !v.b.is_empty()) {
                head = glue(&[&head, &k.0, &": ", v, &"\n"]);
            }
        }
        let head = glue(&[&head, &"---\n", &marker, &"\n"]);
        let body = x.body.with(r"\s+\z", "", "");
        let path = self.create(&head, &body, &sentinel, claimed.as_ref())?;
        let note = glue(&[&path, &"\n"]);
        sutil::write_excl(&glue(&[&self.dir, &"/published"]), &note, 0o600)?;
        // the saved handoff holds its lines
        let kept = glue(&[&self.dir, &"/", &stage::LEDGER_BASE]);
        let _ = std::fs::remove_file(fs::path(&kept.b));
        let mut rules: Vec<&'static str> = x.rules.into_iter().collect();
        if !listed.checked.is_empty() {
            self.hash(out, &path, &listed, &mut rules);
        }
        self.pin(out, &path, &front, &w, g.as_ref(), &mut rules)?;
        rules.sort_unstable();
        let rules = rules.iter().map(|r| jsonc::s(r)).collect();
        self.row.insert("lint_rules", Val::Arr(rules));
        self.row.insert("result", jsonc::s("wrote"));
        let source = self.s.get("bucket_source").cloned();
        self.row
            .insert("bucket_source", source.unwrap_or(Val::Null));
        self.log_row();
        out.say(&glue(&[&"Wrote handoff to: ", &path]));
        Ok(Written {
            path,
            front,
            body,
            marker,
            sentinel,
        })
    }

    /// The hashes of the checked approval lines, read from the placed file; without them every line of the
    /// handoff is context only.
    fn hash(&mut self, out: &mut Cli, path: &PStr, listed: &Listed, rules: &mut Vec<&'static str>) {
        let r = match read_doc(path) {
            None => Err("read-back"),
            Some(d) => record_hashes(&self.c, &d, &listed.checked, &listed.origins, &listed.words),
        };
        if let Some(l) = self.row.get_mut("approvals") {
            pins::set(l, "hashed", count(r.unwrap_or(0)));
        }
        if let Err(why) = r {
            out.say_str(&format!("ADVISORY approval-hash-unrecorded {why} (the approvals of this handoff are context only)"));
            rules.push("approval-hash-unrecorded");
        }
    }

    /// The session's pin, under its lock.
    fn pin(
        &mut self,
        out: &mut Cli,
        path: &PStr,
        front: &Front,
        w: &workfacts::Where,
        g: Option<&workfacts::Work>,
        rules: &mut Vec<&'static str>,
    ) -> Result<(), End> {
        let hash = w.worktree.as_ref().filter(|_| w.in_git);
        let hash = hash.and_then(workfacts::work_hash);
        let at = |k: &str| front.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        let lane = at("queue_lane").filter(|l| l.b.starts_with(b"lane:"));
        let head = g.and_then(|g| g.head_full.as_ref());
        let last = jsonc::map(vec![
            ("path", Val::Str(path.clone())),
            ("date", text(at("date").as_ref())),
            ("head", text(head)),
            ("work_hash", hash.map_or(Val::Null, |h| jsonc::s(&h))),
        ]);
        let mut new = vec![
            ("bucket", text(self.at("bucket_rel").as_ref())),
            ("bucket_path", Val::Str(self.bucket.clone())),
            ("bucket_source", text(self.at("bucket_source").as_ref())),
            (
                "worktree",
                text(w.worktree.clone().or(self.at("worktree")).as_ref()),
            ),
        ];
        new.extend(lane.map(|l| ("lane", Val::Str(l))));
        new.push(("last_handoff", last));
        let sid = self.sid.clone();
        let done = pins::pin_update(&mut self.c, &sid, |mut pin| {
            for (k, v) in new {
                pins::set(&mut pin, k, v);
            }
            pin
        })?;
        if done.is_err() {
            let pin = pins::pin_path(&self.c, &sid);
            let mut l = glue(&[&"ADVISORY pin-locked ", &pin]);
            if let Some(b) = lock_view::blocker(&glue(&[&pin, &".lock"])) {
                l = glue(&[
                    &l,
                    &" (",
                    &b,
                    &"; this handoff is saved, do not publish it again: the session's next handoff writes the record)",
                ]);
            }
            out.say(&l);
            rules.push("pin-locked");
        }
        Ok(())
    }

    /// The export, after the private handoff is safe.
    fn export(&mut self, out: &mut Cli, m: &Material, x: Written) -> Result<(), End> {
        let row = |result: &str, reason: Option<&str>, bytes: usize, rules: &[PStr]| {
            let rules = rules.iter().map(|r| Val::Str(r.clone())).collect();
            vec![
                ("result", jsonc::s(result)),
                ("reason", reason.map_or(Val::Null, jsonc::s)),
                ("bytes", count(bytes)),
                ("rules", Val::Arr(rules)),
            ]
        };
        if m.plan.is_none() {
            if m.mode.reason == "not-accepted" {
                let main = m.mode.main_checkout.as_ref().or(m.mode.toplevel.as_ref());
                let main = main.map_or_else(|| lit("this repository"), |p| util::text(p));
                self.c.log(
                    "handoff_export",
                    row("not-exported", Some("not-accepted"), 0, &[]),
                );
                out.say(&glue(&[
                    &"Not exported: repository asks for repo mode; accept it by adding ",
                    &main,
                    &" to repo_roots in /config",
                ]));
            }
            return Ok(());
        }
        let from = Source {
            private: &x.path,
            front: &x.front,
            body: &x.body,
            marker: &x.marker,
            sentinel: &x.sentinel,
        };
        let r = export::export_one(&mut self.c, &m.mode, &from, false)?;
        self.c
            .log("handoff_export", row(r.result, r.reason, r.bytes, &r.rules));
        if r.result == "refused" {
            let mut why = lit(r.reason.unwrap_or("unknown"));
            if why.b.starts_with(b"secret") && !r.rules.is_empty() {
                why = glue(&[&why, &" ", &sutil::join(",", &r.rules)]);
            }
            out.say(&glue(&[&"Export refused: ", &why]));
        } else {
            out.say(&glue(&[
                &"Exported to repository: ",
                &r.rel,
                &" (untracked; review and commit it yourself)",
            ]));
        }
        Ok(())
    }
}

/// The handoff as it was written.
struct Written {
    path: PStr,
    front: Front,
    /// The draft's text, `@self@` unfilled.
    body: S,
    marker: PStr,
    sentinel: PStr,
}

/// publish::_scan: how an evidence row's file was scanned.
fn scan_word(r: &Val) -> &'static str {
    let is = |k: &str, w: &str| str_at(r, k).is_some_and(|v| util::is(&v, w));
    for w in ["withheld", "ref-only", "redacted"] {
        if is("status", w) {
            return w;
        }
    }
    if is("scan", "excerpt") {
        "excerpt"
    } else {
        "full"
    }
}

/// What a line of the base is called: its id, or its number in that file.
fn named(name: &str, n: usize, m: &Material) -> String {
    if name.starts_with("line ") {
        format!("line {}", n + m.ledger.at)
    } else {
        name.to_string()
    }
}

fn ledger_place(n: usize, m: &Material) -> S {
    fmt(
        "line {} of {}",
        &[&s(&(n + m.ledger.at).to_string()), &m.from],
    )
}

/// The merged text; in test mode a line, a mark or kept words can go missing, as a fault of the merge would
/// leave it.
fn fault(mg: &ledgermerge::Merged) -> S {
    let text = &mg.text;
    let v = crate::seams::get("STORE_TEST_PUBLISH_FAIL");
    let what = v.as_ref().and_then(|v| v.to_str()?.strip_prefix("lose-"));
    match what {
        Some("words") => text.with(" \u{2014} words kept: .*", "", ""),
        Some("mark") => text.with(r"^- Superseded: .*\n", "m", ""),
        Some("line") => match mg.last_added() {
            Some(t) => {
                let all = fmt("\n{}", &[text]);
                match all.index(&fmt("\n{}\n", &[t])) {
                    Some(at) => cat(&[&text.upto(at), &text.rest(at + t.size() + 1)]),
                    None => text.clone(),
                }
            }
            None => text.clone(),
        },
        _ => text.clone(),
    }
}

/// The ADVISORY line of an approval that goes to Open questions.
fn moved_line(m: &Moved) -> S {
    let all = |l: &[usize]| {
        let l: Vec<String> = l.iter().map(usize::to_string).collect();
        s(&l.join(", "))
    };
    // `line 3 cites`, `lines 3, 4 cite`
    let verb = |l: &[usize], v: &str| match l {
        [one] => s(&format!("; line {one} {v}s ")),
        l => fmt("; lines {} {} ", &[&all(l), &s(v)]),
    };
    let mut t = fmt(
        "ADVISORY {} line {}: {} goes to Open questions as {}, a re-ask; {}",
        &[&s(m.rule), &s(&m.line.to_string()), &m.id, &m.q, &s(m.why)],
    );
    if !m.refs.is_empty() {
        t.push(&fmt("{}{} instead", &[&verb(&m.refs, "cite"), &m.q]));
    }
    for (l, to) in [
        (&m.see, "Open questions"),
        (&m.see_both, "Approvals and Open questions"),
    ] {
        if !l.is_empty() {
            t.push(&fmt("{}see {} instead", &[&verb(l, "say"), &s(to)]));
        }
    }
    t
}

/// publish::_draft_lines: the findings with the line numbers of the draft; a list of them is sorted anew.
fn draft_lines(l: Vec<Item>, map: &BTreeMap<usize, usize>) -> Vec<Item> {
    if map.is_empty() {
        return l;
    }
    let of = |x: &S| {
        let n = usize::try_from(x.num()).ok();
        n.and_then(|n| map.get(&n)).copied()
    };
    let read = |x: S| of(&x).map_or(x, |n| s(&n.to_string()));
    let one = |(rule, at): Item| {
        let at = at.with(r"\A(line )([0-9]+)\b", "", |c: &Cap| {
            fmt("{}{}", &[&c.s(1), &read(c.s(2))])
        });
        let at = at.with(r"(\blines=)(\S+)", "", |c: &Cap| {
            let (n, rest): (Vec<S>, Vec<S>) = c
                .s(2)
                .fields(b',')
                .into_iter()
                .partition(|x| x.m(r"\A[0-9]+\z", ""));
            let n: BTreeSet<i64> = n.into_iter().map(|x| read(x).num()).collect();
            let n = n.iter().map(|n| s(&n.to_string()));
            let all: Vec<S> = n.chain(rest).collect();
            fmt("{}{}", &[&c.s(1), &join(",", &all)])
        });
        (rule, at)
    };
    l.into_iter().map(one).collect()
}
