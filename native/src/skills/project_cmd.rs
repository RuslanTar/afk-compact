//! project_cmd: `project status|init` (plugin/helper/lib/skills/project_cmd.pm). Neither writes consent: a
//! repository is accepted by a person, in the settings. `project copy` takes handoffs between the private store and the
//! repository: nothing is overwritten, and an import with a hard secret hit is left out.

use super::cli::{self, Cli, End, Opts};
use super::export::{self, Source};
use super::perl::{Cap, S, quote, re};
use super::sctx::Sctx;
use super::store_lists::{self, Listed};
use super::sutil::{self, abs_or, glue};
use super::{stamp, stamps, store, workfacts};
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
            "copy" => copy(&cli::opts("project", Some("copy"), rest)?, out),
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

/// `@order`: the words of a line's result, as the total lists them.
const RESULTS: [&str; 6] = [
    "would-export",
    "exported",
    "would-import",
    "imported",
    "exists",
    "skip",
];

/// The lines of `project copy`, each result counted by its first word.
struct Tally<'a> {
    out: &'a mut Cli,
    n: [usize; 6],
}

impl Tally<'_> {
    fn say(&mut self, what: &str, rest: &[&dyn sutil::Part]) {
        let word = what.split(' ').next().unwrap_or(what);
        if let Some(i) = RESULTS.iter().position(|r| *r == word) {
            self.n[i] += 1;
        }
        let mut l: Vec<&dyn sutil::Part> = vec![&what];
        for r in rest {
            l.push(&" ");
            l.push(*r);
        }
        self.out.say(&glue(&l));
    }
}

fn rules(l: &[PStr]) -> PStr {
    glue(&[&"(rules ", &sutil::join(",", l), &")"])
}

/// `copy`: exports of the published private handoffs, or imports of the repository's exports; without
/// --apply it only says what it would do.
fn copy(o: &Opts, out: &mut Cli) -> Result<i32, End> {
    if let Some(a) = o.rest().first() {
        return Err(stamp::unexpected(a));
    }
    let from = o.text("from");
    let private = from.is_some_and(|f| util::is(f, "private"));
    if !private && !from.is_some_and(|f| util::is(f, "repo")) {
        return Err(End::usage("--from private|repo"));
    }
    let (all, ticket) = (o.flag("all"), o.text("ticket"));
    if all == ticket.is_some() {
        return Err(End::usage("--ticket T or --all, not both"));
    }
    if ticket.is_some_and(|t| !S(t.clone()).m(r"\A[A-Za-z0-9._-]{1,64}\z", "")) {
        return Err(End::usage("--ticket T"));
    }
    let cwd = cwd_of(o)?;
    let mut c = Sctx::new("project", &[])?;
    let m = repomode::mode(&mut c.rc, Some(&cwd.b));
    if !m.repo || m.root_path.is_none() {
        return Err(End::refuse(&format!("not-repo-mode {}", m.reason)));
    }
    let w = workfacts::where_is(&cwd);
    let apply = o.flag("apply");
    let empty = PStr::ascii("");
    let want = |d: &Listed| {
        ticket.is_none_or(|t| {
            let topic = sutil::basename(&store::bucket_of(&d.path));
            util::eq(d.parsed.get("ticket").unwrap_or(&empty), t) || util::eq(&topic, t)
        })
    };
    // this repository's private buckets; an imported copy is a twin, and never exported again
    let buckets = store_lists::buckets(&c.root, &w.repo);
    let docs = buckets.iter().flat_map(|b| store_lists::docs_in(b, false));
    let docs: Vec<Listed> = docs
        .filter(|d| store_lists::is_handoff(d) && !d.is_copy)
        .collect();
    let mut t = Tally { out, n: [0; 6] };
    let by_path = |mut l: Vec<Listed>| {
        l.sort_by_key(|d| S(d.path.clone()));
        l
    };
    if private {
        let l = docs.into_iter().filter(|d| !store_lists::is_export(d));
        for d in by_path(l.filter(|d| want(d)).collect()) {
            export_one(&mut c, &m, &d, !apply, &mut t)?;
        }
    } else {
        let id = |d: &Listed| {
            let of = |k: &str| S(d.parsed.get(k).cloned().unwrap_or(PStr::ascii("")));
            (of("nonce"), of("session_id"))
        };
        let truthy = |n: &S| !n.is_empty() && *n != "0";
        let twins: Vec<(S, S)> = docs.iter().map(id).filter(|i| truthy(&i.0)).collect();
        let word = |p: &Option<Vec<u8>>| p.as_ref().map_or(empty.clone(), |p| util::text(p));
        let top = word(&m.toplevel);
        let l = store_lists::export_docs(&top, &word(&m.root_rel), &empty);
        for d in by_path(l.into_iter().filter(|d| want(d)).collect()) {
            let rel = store_lists::under(&d.path, &top).unwrap_or_else(|| d.path.clone());
            if twins.contains(&id(&d)) {
                t.say("exists", &[&rel, &"(private twin)"]);
                continue;
            }
            import_one(&mut c, &w.repo, &d, &rel, apply, &mut t)?;
        }
    }
    let n = t.n;
    let mut l = format!("TOTAL {}", n.iter().sum::<usize>());
    for (word, n) in RESULTS.iter().zip(n).filter(|(_, n)| *n > 0) {
        l.push_str(&format!(" · {word} {n}"));
    }
    if !apply {
        l.push_str(" (dry run; nothing written)");
    }
    out.say_str(&l);
    if apply {
        let count = |n: usize| Val::Num(Num::Iv(i64::try_from(n).unwrap_or(i64::MAX)));
        let counts = RESULTS.iter().zip(n).map(|(w, n)| (*w, count(n))).collect();
        let text = |p: Option<&PStr>| p.map_or(Val::Null, |p| Val::Str(p.clone()));
        c.log(
            "project_copy",
            vec![
                ("from", text(from)),
                ("ticket", text(ticket)),
                ("apply", Val::Bool(true)),
                ("counts", jsonc::map(counts)),
            ],
        );
    }
    Ok(0)
}

/// One private handoff into the repository.
fn export_one(c: &mut Sctx, m: &Mode, d: &Listed, dry: bool, t: &mut Tally) -> Result<(), End> {
    if store_lists::imported(d) {
        t.say("skip imported", &[&d.path]);
        return Ok(());
    }
    let Some(x) = export::split_doc(&c.rc, &d.text) else {
        t.say("skip unshaped", &[&d.path]);
        return Ok(());
    };
    // the published body holds its own path for @self@; the export gets its own there
    let own = re("{}", "", &[&quote(&S(d.path.clone()))]);
    let body = x.body.with_all(&own, "", |_: &Cap| S::from("@self@"));
    let from = Source {
        private: &d.path,
        front: &x.front,
        body: &body,
        marker: &x.marker,
        sentinel: &x.sentinel,
    };
    let r = export::export_one(c, m, &from, dry)?;
    if r.result != "refused" {
        t.say(r.result, &[&d.path, &"->", &r.rel]);
        return Ok(());
    }
    let why = r.reason.unwrap_or("unknown");
    let what = format!("skip {why}");
    if why.starts_with("secret") && !r.rules.is_empty() {
        t.say(&what, &[&d.path, &rules(&r.rules)]);
    } else {
        t.say(&what, &[&d.path]);
    }
    Ok(())
}

/// One export of the repository into the private store. Its text is not trusted: a hard secret hit is never
/// copied.
fn import_one(
    c: &mut Sctx,
    repo: &PStr,
    d: &Listed,
    rel: &PStr,
    apply: bool,
    t: &mut Tally,
) -> Result<(), End> {
    const TAKEN: &str = "skip private-exists";
    let topic = sutil::basename(&store::bucket_of(&d.path));
    let name = sutil::basename(&d.path);
    let dest = glue(&[&c.root, &"/", repo, &"/", &topic, &"/", &name]);
    let Some(text) = imported_text(&d.text, rel) else {
        t.say("skip unshaped", &[rel]);
        return Ok(());
    };
    if let Some(("secret", l)) = export::scan(&mut c.rc, &text)? {
        t.say("skip secret", &[rel, &rules(&l)]);
        return Ok(());
    }
    let link = sutil::is_link(&dest);
    if link || sutil::exists(&dest) {
        let same = !link && stamps::sha256_file(&dest) == Some(sutil::sha256_hex(&text));
        t.say(if same { "exists" } else { TAKEN }, &[rel, &"->", &dest]);
        return Ok(());
    }
    if !apply {
        t.say("would-import", &[rel, &"->", &dest]);
        return Ok(());
    }
    sutil::mkdir_p(&sutil::dirname(&dest))?;
    let made = sutil::write_excl(&dest, &text, 0o600)?;
    t.say(if made { "imported" } else { TAKEN }, &[rel, &"->", &dest]);
    Ok(())
}

/// `_imported_text`: the export with `imported_from: repo:<its path>` at the end of its frontmatter; None:
/// it has no frontmatter, or was imported before.
fn imported_text(text: &PStr, rel: &PStr) -> Option<PStr> {
    let t = S(text.clone());
    let c = t.cap(r"\A---\n(.*?\n)?---\n", "s")?;
    if c.s(1).m("^imported_from:", "m") {
        return None;
    }
    let at = "---\n".len() + c.s(1).size();
    let (head, rest) = (t.upto(at).0, t.rest(at).0);
    Some(glue(&[&head, &"imported_from: repo:", rel, &"\n", &rest]))
}
