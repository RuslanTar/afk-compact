//! `__test repo_check` and `__test handoff_turn_api` (tests/vectors/README.md): roots::repo_check over a
//! tree the line describes, and the handoff turn's calls over a session's folder.

use super::git::{Call, Git, Host as HostGit};
use super::handoff_turn;
use super::roots::{Host, Roots};
use super::util;
use crate::jsonc;
use crate::plat::fs;
use crate::proc::run::{self, Outcome};
use crate::testkit::{Ctx, Tv, fresh_dir};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// A temp folder, removed at the end.
struct Tmp(PathBuf);

impl Tmp {
    fn new(tag: &str) -> Result<Tmp, String> {
        let d = fresh_dir(tag).map_err(|e| e.to_string())?;
        // its real path: a tree is compared by real paths
        let real = fs::real_path(&fs::os_text(d.as_os_str()));
        Ok(Tmp(real.map_or(d, |r| fs::path(&r))))
    }

    fn put(&self, rel: &str, text: &str) -> Result<(), String> {
        let p = self.0.join(rel);
        let made = p.parent().map_or(Ok(()), std::fs::create_dir_all);
        made.and_then(|()| std::fs::write(&p, text))
            .map_err(|e| format!("{rel}: {e}"))
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn str_of<'a>(v: &'a Tv, key: &str) -> Result<&'a str, String> {
    let s = v.get(key).and_then(Tv::as_str);
    s.ok_or_else(|| format!("{key}: not a string"))
}

/// The machine's git without any configuration but the repository's own.
struct Quiet {
    home: OsString,
}

impl Quiet {
    fn run(&self, cwd: &Path, args: &[OsString], c: Option<&Call>) -> Outcome {
        let mut argv = vec!["git".into(), "-C".into(), cwd.as_os_str().to_owned()];
        argv.extend_from_slice(args);
        let env = vec![
            ("HOME".into(), Some(self.home.clone())),
            ("XDG_CONFIG_HOME".into(), Some(self.home.clone())),
            ("GIT_CONFIG_NOSYSTEM".into(), Some("1".into())),
            ("LC_ALL".into(), Some("C".into())),
        ];
        run::run(
            &argv,
            &run::Opts {
                timeout_ms: 20_000,
                stdin: c.and_then(|c| c.stdin.clone()),
                env,
                ..run::Opts::default()
            },
        )
    }
}

impl Git for Quiet {
    fn available(&self) -> bool {
        HostGit.available()
    }

    fn call(&self, c: &Call) -> Option<Outcome> {
        let args: Vec<OsString> = c.args.iter().map(|a| util::os_word(a)).collect();
        Some(self.run(&fs::path(&c.cwd), &args, Some(c)))
    }
}

fn link(at: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(to, at);
    #[cfg(windows)]
    return std::os::windows::fs::symlink_dir(to, at);
}

/// One action of `in.tree`.
fn grow(w: &Tmp, git: &Quiet, a: &Tv) -> Result<(), String> {
    let fail = |e: std::io::Error| e.to_string();
    if let Ok(d) = str_of(a, "mkdir") {
        return std::fs::create_dir_all(w.0.join(d)).map_err(fail);
    }
    if let Ok(l) = str_of(a, "symlink") {
        let at = w.0.join(l);
        at.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .map_err(fail)?;
        return link(&at, &w.0.join(str_of(a, "to")?)).map_err(fail);
    }
    let repo = str_of(a, "repo")?;
    let dir = w.0.join(repo);
    std::fs::create_dir_all(&dir).map_err(fail)?;
    let run = |args: &[&str]| {
        let l: Vec<OsString> = args.iter().map(OsString::from).collect();
        let r = git.run(&dir, &l, None);
        (r.exit == 0)
            .then_some(())
            .ok_or_else(|| format!("git {args:?}: {}", r.exit))
    };
    run(&["init", "-q", "-b", "main"])?;
    if let Some(files) = a.get("files") {
        for k in files.keys() {
            w.put(&format!("{repo}/{k}"), str_of(files, k)?)?;
        }
    }
    if let Some(l) = a.get("ignore").and_then(Tv::as_arr) {
        let l: Vec<&str> = l.iter().filter_map(Tv::as_str).collect();
        w.put(&format!("{repo}/.gitignore"), &(l.join("\n") + "\n"))?;
    }
    run(&["add", "-A"])?;
    let who = ["-c", "user.name=t", "-c", "user.email=t@t"];
    run(&[&who[..], &["commit", "-q", "-m", "fixture"]].concat())
}

/// `__test repo_check`.
pub fn repo_check(_ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    let w = Tmp::new("repo-check")?;
    let git = Quiet {
        home: w.0.as_os_str().to_owned(),
    };
    for a in input.get("tree").and_then(Tv::as_arr).unwrap_or(&[]) {
        grow(&w, &git, a)?;
    }
    let top = fs::os_text(w.0.join(str_of(input, "top")?).as_os_str());
    let root = str_of(input, "root")?.as_bytes();
    let r = Roots::new(&Host, &git).repo_check(Some(&top), Some(root));
    Ok(Tv::Obj(match r {
        Ok(r) => vec![
            ("ignored".into(), Tv::num(u8::from(r.ignored))),
            ("result".into(), Tv::Str("ok".into())),
        ],
        Err(why) => vec![("result".into(), Tv::Str(why.into()))],
    }))
}

/// `__test handoff_turn_api`.
pub fn handoff_turn_api(_ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    let w = Tmp::new("turn-api")?;
    if let Some(files) = input.get("files") {
        for k in files.keys() {
            w.put(&format!("handoff-turn/{k}"), str_of(files, k)?)?;
        }
    }
    let now = util::epoch_of(Some(&jsonc::s(str_of(input, "now")?))).ok_or("in.now: no time")?;
    let dir = fs::os_text(w.0.as_os_str());
    let bytes = |k: &str| str_of(input, k).map(str::as_bytes);
    let died = |e: fs::Died| String::from_utf8_lossy(&e.0).into_owned();
    let mut out: Vec<(String, Tv)> = match str_of(input, "op")? {
        "open_for_begin" => {
            let r = handoff_turn::open_for_begin_at(&dir, now);
            let ht = r.and_then(|r| util::plain_at(&r, "ht"));
            vec![("ht".into(), ht.map_or(Tv::Null, |h| Tv::text(&h.b)))]
        }
        "bind_stage" => {
            let r = handoff_turn::bind_stage(&dir, bytes("ht")?, bytes("arg")?);
            let (stage, resumed) = r.map_err(died)?;
            vec![
                ("resumed".into(), Tv::num(u8::from(resumed))),
                ("stage".into(), Tv::text(&stage)),
            ]
        }
        "mark_published" => {
            let r = handoff_turn::mark_published(&dir, bytes("ht")?, bytes("arg")?);
            let (created, path) = r.map_err(died)?;
            vec![
                ("created".into(), Tv::num(u8::from(created))),
                ("path".into(), Tv::text(&path)),
            ]
        }
        op => return Err(format!("in.op: unknown {op}")),
    };
    let turn = util::join(&[&dir, b"/handoff-turn"]);
    let left = util::list_dir(&turn).into_iter().map(|f| {
        let data = fs::read_file(&util::join(&[&turn, b"/", &f]), None);
        let name = String::from_utf8_lossy(&f).into_owned();
        (name, Tv::text(&data.unwrap_or_default()))
    });
    out.push(("files".into(), Tv::Obj(left.collect())));
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(Tv::Obj(out))
}
