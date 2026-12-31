//! The root checks over canned git answers (tests/vectors/README.md): `__test w_root_check`, and,
//! as unit tests, the lines of roots_guard and settings_prod that slice A's functions answer (those
//! files also hold lines of later slices, so neither is a builtin yet).
//!
//! A line's paths live under a temp folder that stands for the root of the OS its rules are read
//! by (`C:/` or `/`), so the Windows lines run on any host.

use super::git::{Call, Git};
use super::roots::{Check, Disk, Roots};
use super::util;
use crate::plat::{self, OsKind, fs};
use crate::proc::run::Outcome;
use crate::testkit::{Ctx, Tv};
use std::cell::RefCell;
use std::path::PathBuf;

/// git with one answer for every call, and the calls it got.
struct Canned {
    answer: Outcome,
    calls: RefCell<Vec<Call>>,
}

impl Canned {
    /// A line's `git`: `{exit, stdout, timed_out?}`.
    fn of(git: &Tv) -> Result<Canned, String> {
        let exit = git
            .get("exit")
            .and_then(Tv::as_i64)
            .ok_or("git.exit: not a number")?;
        let out = git
            .get("stdout")
            .and_then(Tv::as_str)
            .ok_or("git.stdout: not a string")?;
        let timed_out = git.get("timed_out").and_then(Tv::as_i64) == Some(1);
        Ok(Canned {
            answer: Outcome {
                exit: if timed_out { -1 } else { exit as i32 },
                out: out.as_bytes().to_vec(),
                timed_out,
                ms: 0,
                started: true,
            },
            calls: RefCell::new(Vec::new()),
        })
    }

    /// The calls as the vectors write them, the work tree as `<wt>`.
    fn calls(&self, wt: &[u8]) -> Tv {
        let name = |b: &[u8]| match b.strip_prefix(wt) {
            Some(rest) => Tv::text(&util::join(&[b"<wt>", rest])),
            None => Tv::text(b),
        };
        let call = |c: &Call| {
            Tv::Obj(vec![
                (
                    "args".into(),
                    Tv::Arr(c.args.iter().map(|a| name(a)).collect()),
                ),
                ("cwd".into(), name(&c.cwd)),
                (
                    "stdin".into(),
                    c.stdin.as_deref().map_or(Tv::Null, Tv::text),
                ),
            ])
        };
        Tv::Arr(self.calls.borrow().iter().map(call).collect())
    }
}

impl Git for Canned {
    fn available(&self) -> bool {
        true
    }
    fn call(&self, c: &Call) -> Option<Outcome> {
        self.calls.borrow_mut().push(c.clone());
        Some(self.answer.clone())
    }
}

/// A folder that stands for an OS's root, with the current folder `<root>elsewhere`.
struct Mapped {
    os: OsKind,
    base: PathBuf,
}

impl Mapped {
    fn new(os: OsKind) -> Result<Mapped, String> {
        let base = crate::testkit::fresh_dir("roots").map_err(|e| e.to_string())?;
        Ok(Mapped { os, base })
    }

    fn root(&self) -> &'static str {
        match self.os {
            OsKind::Windows => "C:/",
            OsKind::Unix => "/",
        }
    }

    /// Where a path of the line's OS is on this disk.
    fn at(&self, p: &[u8]) -> PathBuf {
        let rest = p.strip_prefix(self.root().as_bytes()).unwrap_or(p);
        rest.split(|&c| c == b'/')
            .filter(|c| !c.is_empty())
            .fold(self.base.clone(), |b, c| b.join(fs::path(c)))
    }
}

impl Drop for Mapped {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

impl Disk for Mapped {
    fn os(&self) -> OsKind {
        self.os
    }
    fn clean(&self, p: &[u8]) -> Option<Vec<u8>> {
        plat::resolve(p, format!("{}elsewhere", self.root()).as_bytes(), self.os)
    }
    fn real(&self, p: &[u8]) -> Option<Vec<u8>> {
        // no links are made here, so an existing path is its own real path
        Some(fs::real_with(
            self.clean(p)?,
            self.os,
            |h| self.exists(h),
            |h| Some(h.to_vec()),
        ))
    }
    fn exists(&self, p: &[u8]) -> bool {
        self.at(p).exists()
    }
    fn is_dir(&self, p: &[u8]) -> bool {
        self.at(p).is_dir()
    }
}

/// Checks the root `<wt>/<rel>` spelled by `form` against a new work tree.
fn check_line(input: &Tv, os: OsKind, form: &str) -> Result<Tv, String> {
    let rel = input
        .get("rel")
        .and_then(Tv::as_str)
        .ok_or("in.rel: not a string")?;
    let git = Canned::of(input.get("git").ok_or("in.git missing")?)?;
    let disk = Mapped::new(os)?;
    let wt = format!("{}work/tree", disk.root());
    let made = |p: &str| {
        let p = disk.at(p.as_bytes());
        std::fs::create_dir_all(&p).map_err(|e| format!("{}: {e}", p.display()))
    };
    made(&format!("{wt}/.git"))?;
    made(&format!("{}elsewhere", disk.root()))?;
    let path = format!("{wt}/{rel}");
    if input.get("made").and_then(Tv::as_i64) == Some(1) {
        made(&path)?;
    }
    let below = path.strip_prefix("C:/").unwrap_or(&path);
    let back = below.replace('/', "\\");
    let spelled = match form {
        "slash" => path.clone(),
        "backslash" => format!("C:\\{back}"),
        "msys" => format!("/c/{below}"),
        "rooted" => format!("\\{back}"),
        "drive-relative" => format!("C:{back}"),
        f => return Err(format!("in.form: unknown {f}")),
    };
    let check = match util::root_form_for(spelled.as_bytes(), os) {
        Some(p) => Roots::new(&disk, &git).check_path(Some(&p)),
        None => Check::refused("root-invalid"),
    };
    Ok(Tv::Obj(vec![
        ("git".into(), git.calls(wt.as_bytes())),
        (
            "result".into(),
            Tv::Str(check.reason.unwrap_or("ok").into()),
        ),
    ]))
}

/// `__test w_root_check`.
pub fn w_root_check(_ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    let text = |k: &str| {
        input
            .get(k)
            .and_then(Tv::as_str)
            .ok_or_else(|| format!("in.{k}: not a string"))
    };
    let os = OsKind::parse(text("os")?).ok_or("in.os: unknown")?;
    check_line(input, os, text("form")?)
}

#[cfg(test)]
mod tests {
    use super::super::git::{Forms, check_ignore_forms};
    use super::super::settings_rules::prod;
    use super::*;
    use crate::jsonc::{Val, decode};
    use crate::testkit::repo_dir;

    /// The lines of a vector file, as they are.
    fn lines(file: &str) -> Vec<String> {
        let p = repo_dir().join("tests/vectors").join(file);
        std::fs::read_to_string(p)
            .unwrap()
            .lines()
            .map(String::from)
            .collect()
    }

    /// An object's keys in one order, so two answers compare.
    fn sorted(v: &Tv) -> Tv {
        match v {
            Tv::Arr(a) => Tv::Arr(a.iter().map(sorted).collect()),
            Tv::Obj(kv) => {
                let mut kv: Vec<_> = kv.iter().map(|(k, v)| (k.clone(), sorted(v))).collect();
                kv.sort_by(|a, b| a.0.cmp(&b.0));
                Tv::Obj(kv)
            }
            v => v.clone(),
        }
    }

    fn forms_line(input: &Tv) -> Tv {
        let git = Canned::of(input.get("git").unwrap()).unwrap();
        let paths: Vec<Vec<u8>> = input
            .get("paths")
            .and_then(Tv::as_arr)
            .unwrap()
            .iter()
            .map(|p| p.as_str().unwrap().as_bytes().to_vec())
            .collect();
        let (status, answers) = match check_ignore_forms(&git, b"/work/tree", &paths, 2000) {
            Forms::TimedOut => ("timeout", Tv::Null),
            Forms::Unknown => ("unknown", Tv::Null),
            Forms::Answers(a) => {
                let one = |m: &Option<Vec<u8>>| match m {
                    None => Tv::Obj(vec![("ignored".into(), Tv::num(0))]),
                    Some(m) => Tv::Obj(vec![
                        ("ignored".into(), Tv::num(1)),
                        (
                            "match".into(),
                            Tv::Arr(m.split(|&c| c == 0).map(Tv::text).collect()),
                        ),
                    ]),
                };
                ("ok", Tv::Arr(a.iter().map(one).collect()))
            }
        };
        Tv::Obj(vec![
            ("answers".into(), answers),
            ("git".into(), git.calls(b"/work/tree")),
            ("status".into(), Tv::Str(status.into())),
        ])
    }

    #[test]
    fn roots_guard_forms_and_check_lines() {
        let (mut forms, mut checks) = (0, 0);
        for l in lines("roots_guard.jsonl") {
            let v = Tv::parse(l.as_bytes()).unwrap();
            let input = v.get("in").unwrap();
            let got = match input.get("fn").and_then(Tv::as_str) {
                Some("forms") => {
                    forms += 1;
                    forms_line(input)
                }
                Some("check") => {
                    checks += 1;
                    check_line(input, OsKind::Unix, "slash").unwrap()
                }
                // watch::ctx's guard, slice C
                Some("refused") => continue,
                f => panic!("fn {f:?}"),
            };
            assert_eq!(sorted(&got), sorted(v.get("out").unwrap()), "{l}");
        }
        assert!(
            forms >= 13 && checks >= 30,
            "{forms} forms, {checks} checks"
        );
    }

    #[test]
    fn settings_prod_prod_lines() {
        let ctx =
            super::super::ctx::Ctx::load(repo_dir().join("plugin").to_str().unwrap().as_bytes());
        let spec = super::super::spec::Spec::load(&ctx).unwrap();
        let (mut n, mut left) = (0, 0);
        for l in lines("settings_prod.jsonl") {
            let doc = decode(l.as_bytes()).unwrap();
            let input = doc.get("in").unwrap();
            // prod_class: the next test
            if util::plain_at(input, "fn").is_none_or(|f| !util::is(&f, "prod")) {
                continue;
            }
            n += 1;
            let values = input.get("values").unwrap();
            let at = |k: &str| values.get(k).cloned().unwrap_or(Val::Null);
            let p = prod(
                &at("unattended_prod_reads"),
                &at("prod_patterns"),
                Some(&spec),
            );
            let mut invalid = Vec::new();
            if p.reads_invalid {
                invalid.push("unattended_prod_reads".to_string());
            }
            invalid.extend(p.invalid.iter().map(|i| format!("prod_patterns:{i}")));
            // an entry left to Perl is one it applies: never invalid, never dropped
            left += p.unsupported.len();
            let got = Tv::Obj(vec![
                (
                    "invalid".into(),
                    Tv::Arr(invalid.into_iter().map(Tv::Str).collect()),
                ),
                ("reads".into(), Tv::Str(p.reads().into())),
                ("user".into(), Tv::num(p.user() + p.unsupported.len())),
            ]);
            let want = Tv::parse(l.as_bytes()).unwrap();
            assert_eq!(got, sorted(want.get("out").unwrap()), "{l}");
        }
        // one line has 32 patterns that end in `$`
        assert_eq!((n, left), (4, 32));
    }

    #[test]
    fn settings_prod_prod_class_lines() {
        use super::super::settings_rules::prod_places;
        use super::super::userre::{Entry, Pattern, UserRe};
        let ctx =
            super::super::ctx::Ctx::load(repo_dir().join("plugin").to_str().unwrap().as_bytes());
        let spec = super::super::spec::Spec::load(&ctx).unwrap();
        let (mut n, mut left) = (0, 0);
        for l in lines("settings_prod.jsonl") {
            let doc = decode(l.as_bytes()).unwrap();
            let input = doc.get("in").unwrap();
            if util::plain_at(input, "fn").is_none_or(|f| !util::is(&f, "prod_class")) {
                continue;
            }
            n += 1;
            let values = input.get("values").unwrap();
            let at = |k: &str| values.get(k).cloned().unwrap_or(Val::Null);
            let p = prod(
                &at("unattended_prod_reads"),
                &at("prod_patterns"),
                Some(&spec),
            );
            // a call with such a pattern is Perl's from its start
            if !p.unsupported.is_empty() {
                left += 1;
                continue;
            }
            let text = util::plain_at(input, "text").unwrap();
            let (ship, places, own) = prod_places(&p, &text);
            let own: Vec<Entry> = own
                .into_iter()
                .map(|(rx, at)| Entry {
                    re: Pattern::Re(rx),
                    at,
                })
                .collect();
            let hit = UserRe::default().first(&mut (), "prod_patterns", &own, &text);
            let got = hit
                .map(|k| places[k])
                .or(ship)
                .map(|i| p.classes[i].id.clone());
            let want = doc.get("out").and_then(|o| util::plain_at(o, "class"));
            assert_eq!(got.map(|g| g.b), want.map(|w| w.b), "{l}");
        }
        assert_eq!(n, 14);
        assert!(left < 14, "{left} lines left to Perl");
    }
}
