//! project_cmd: `project status|init` (plugin/helper/lib/skills/project_cmd.pm). Neither writes consent: a
//! repository is accepted by a person, in the settings. `project copy` goes to Perl until publish's export
//! is here (export.rs).

use super::cli::{self, Cli, End, Opts};
use super::sctx::Sctx;
use super::sutil::{self, abs_or, glue};
use super::{stamp, stamps, workfacts};
use crate::corelib::repomode::{self, DECL, DEFAULT_ROOT, Mode};
use crate::corelib::util;
use crate::jsonc::{self, Num, PStr, Val};
use std::ffi::OsString;

const README: &str = "\
# Handoff exports

This folder holds portable exports of published session handoffs. The handoff plugin
writes one here when this repository is in repo mode: it is declared in
`.claude/handoffs.json` and accepted by the person in their own settings.

- Only reviewed, secret-scanned handoffs belong here. The plugin writes each export
  once, never overwrites one and never commits: review an export, then commit it
  yourself.
- Drafts, compaction copies, evidence, restart recipes, logs and locks stay in each
  person's private store and are never written here.
- Each person's own resume reads their private copy; an export read here is treated as
  another person's handoff: its approvals do not carry and its pids are not probed.
";

pub fn run(argv: &[OsString]) -> i32 {
    cli::main("project", |out| {
        let (verb, rest) = match argv.split_first() {
            Some((v, rest)) => (v.to_string_lossy().into_owned(), rest),
            None => (String::new(), argv),
        };
        match &verb[..] {
            "copy" => Err(End::Perl),
            "status" => status(&cli::opts("project", Some("status"), rest)?, out),
            "init" => init(&cli::opts("project", Some("init"), rest)?, out),
            _ => Err(End::usage("project status|init|copy")),
        }
    })
}

/// The folder asked about, after the words that are no option.
fn cwd_of(o: &Opts) -> Result<PStr, End> {
    if let Some(a) = o.rest().first() {
        return Err(stamp::unexpected(a));
    }
    let c = o.text("cwd").filter(|c| !c.b.is_empty());
    let c = c.cloned().unwrap_or_else(sutil::cwd);
    if !sutil::is_dir(&c) {
        return Err(End::Usage(glue(&[&"--cwd ", &c, &" is not a directory"])));
    }
    Ok(abs_or(&c))
}

fn opt(p: &Option<Vec<u8>>) -> Val {
    p.as_ref().map_or(Val::Null, |p| Val::Str(util::text(p)))
}

/// skills::project_cmd::mode_lines: the handoff-root mode of a work tree.
pub fn mode_lines(m: &Mode) -> Vec<PStr> {
    let mut l = vec![glue(&[
        &"handoff mode: ",
        &m.label(),
        &" (",
        &m.reason,
        &")",
    ])];
    let rel = m.root_rel.as_ref().map(|r| util::text(r));
    let shown = rel.clone().unwrap_or_else(|| PStr::ascii(""));
    if m.reason == "not-accepted" {
        let at = m.main_checkout.as_ref().or(m.toplevel.as_ref());
        let at = at.map_or_else(|| PStr::ascii("this repository"), |p| util::text(p));
        let how = " to repo_roots in /config (nothing here writes it)";
        l.push(glue(&[&"accept: add ", &at, &how]));
    }
    if m.ignored {
        let why = "exports here are git-ignored; they will not be committed";
        l.push(PStr::ascii(why));
    }
    if m.gitignore_drift {
        let what = "/.gitignore lacks generated lines; it is never edited";
        l.push(glue(&[&"repo_gitignore_drift: ", &shown, &what]));
    }
    if rel.is_some() {
        l.push(glue(&[&format!("exports: {} under ", m.exports), &shown]));
    }
    l
}

fn status(o: &Opts, out: &mut Cli) -> Result<i32, End> {
    let cwd = cwd_of(o)?;
    let mut c = Sctx::new("project", &[])?;
    let m = repomode::mode(&mut c.rc, Some(&cwd.b));
    if !o.flag("json") {
        mode_lines(&m).iter().for_each(|l| out.say(l));
        return Ok(0);
    }
    let d = m.decl.clone().unwrap_or_default();
    let v = jsonc::map(vec![
        ("mode", jsonc::s(m.label())),
        ("reason", jsonc::s(m.reason)),
        ("toplevel", opt(&m.toplevel)),
        ("main_checkout", opt(&m.main_checkout)),
        (
            "decl",
            jsonc::map(vec![
                ("present", Val::Bool(d.present)),
                ("valid", Val::Bool(d.valid)),
                ("root", opt(&d.root)),
            ]),
        ),
        ("accepted", Val::Bool(m.accepted)),
        ("ignored", Val::Bool(m.ignored)),
        ("exports", Val::Num(Num::Iv(m.exports as i64))),
    ]);
    out.say(&stamps::json_encode(&v));
    Ok(0)
}

/// What `init` did, for its row.
#[derive(Default)]
struct Made {
    root: Option<PStr>,
    created: Vec<PStr>,
    exists: Vec<PStr>,
}

impl Made {
    fn log(&self, c: &Sctx, result: &str) {
        let list = |l: &[PStr]| Val::Arr(l.iter().cloned().map(Val::Str).collect());
        let mut row = vec![
            ("result", jsonc::s(result)),
            ("created", list(&self.created)),
            ("exists", list(&self.exists)),
        ];
        if let Some(r) = &self.root {
            row.push(("root", Val::Str(r.clone())));
        }
        c.log("project_init", row);
    }

    fn refuse(&self, c: &Sctx, why: &str) -> End {
        self.log(c, &format!("REFUSED:{why}"));
        End::refuse(why)
    }
}

/// The declaration and the export root's README.md and .gitignore, each made only when it is not there.
fn init(o: &Opts, out: &mut Cli) -> Result<i32, End> {
    let cwd = cwd_of(o)?;
    let mut c = Sctx::new("project", &[])?;
    let mut made = Made::default();
    let Some(top) = workfacts::where_is(&cwd).worktree else {
        return Err(made.refuse(&c, "not-in-git"));
    };
    let d = repomode::declaration(&top.b);
    if d.present && !d.valid {
        return Err(made.refuse(&c, "repo-decl-invalid"));
    }
    let root = d.root.unwrap_or_else(|| DEFAULT_ROOT.as_bytes().to_vec());
    let shown = util::text(&root);
    made.root = Some(shown.clone());
    if let Err(why) = c.rc.roots.repo_check(Some(&top.b), Some(&root)) {
        return Err(made.refuse(&c, why));
    }
    // valid_root: no letter of it needs an escape
    let decl = glue(&[
        &"{\"version\": 1, \"mode\": \"repo\", \"root\": \"",
        &shown,
        &"\"}\n",
    ]);
    let files = [
        (PStr::ascii(DECL), decl),
        (glue(&[&shown, &"/README.md"]), PStr::ascii(README)),
        (
            glue(&[&shown, &"/.gitignore"]),
            PStr::ascii(&repomode::gitignore_text()),
        ),
    ];
    for (rel, text) in files {
        let at = glue(&[&top, &"/", &rel]);
        sutil::mkdir_p(&sutil::dirname(&at))?;
        let there = sutil::exists(&at) || sutil::is_link(&at);
        let new = !there && sutil::write_excl(&at, &text, 0o600)?;
        out.say(&glue(&[&if new { "created " } else { "exists " }, &rel]));
        let l = if new {
            &mut made.created
        } else {
            &mut made.exists
        };
        l.push(rel);
    }
    let any = !made.created.is_empty();
    made.log(&c, if any { "created" } else { "exists" });
    let m = repomode::mode(&mut c.rc, Some(&cwd.b));
    mode_lines(&m).iter().for_each(|l| out.say(l));
    out.say(&glue(&[
        &"nothing is committed: review and commit ",
        &DECL,
        &", ",
        &shown,
        &"/README.md and ",
        &shown,
        &"/.gitignore yourself",
    ]));
    Ok(0)
}
