//! PERL-1, PERL-2: Git Bash's Perl, and no other.

use super::end::End;
use super::sys::{self, Ended, Io, Start};
use super::words::{Env, Reader};
use super::{paths, words};
use std::path::Path;

/// PERL-1's check; the stub of the conformance cases answers this text alone.
const CHECK: &str = "exit($] < 5.028 ? 1 : 0)";

/// Git Bash's Perl: its file and the folders Git Bash puts in front of PATH.
pub struct Perl {
    pub file: String,
    dirs: String,
}

/// The Perl of the Git folder CLAUDE_CODE_GIT_BASH_PATH names, else of %ProgramFiles%/Git, else of the
/// Git that a folder of PATH shows: the first whose file is there.
pub fn find(env: &Env) -> Option<Perl> {
    let installed = paths::whole(env.text("ProgramFiles"))
        .map(|p| p.trim_end_matches('/').to_string() + "/Git");
    let named = paths::git_of_bash(env.text("CLAUDE_CODE_GIT_BASH_PATH"));
    let (git, file) = named
        .into_iter()
        .chain(installed)
        .chain(on_path(env))
        .map(|git| (git.clone(), git + "/usr/bin/perl.exe"))
        .find(|(_, file)| Path::new(file).is_file())?;
    let own = ["clangarm64", "mingw64"]
        .into_iter()
        .find(|m| Path::new(&format!("{git}/{m}/bin")).is_dir())
        .unwrap_or("mingw64");
    let dirs = format!("{git}/{own}/bin;{git}/usr/bin").replace('/', "\\");
    Some(Perl { file, dirs })
}

/// The Git folders that PATH shows by their git.exe or sh.exe, in its order. A link (a folder of links that
/// an installer keeps) is read where it leads. A perl.exe there shows nothing.
fn on_path(env: &Env) -> impl Iterator<Item = String> {
    let dirs = env.text("PATH").split(';');
    dirs.filter_map(|d| paths::whole(d.trim_matches('"')))
        .flat_map(|d| {
            let d = d.trim_end_matches('/').to_string();
            ["git.exe", "sh.exe"].map(|f| format!("{d}/{f}"))
        })
        .filter(|f| Path::new(f).is_file())
        .flat_map(|f| {
            let real = std::fs::canonicalize(&f).ok();
            [Some(f.into()), real]
        })
        .filter_map(|f: Option<std::path::PathBuf>| {
            paths::git_of_folder(&f?.parent()?.to_string_lossy())
        })
}

impl Perl {
    /// The environment a Perl helper gets: no variable that loads a module or changes how bytes are
    /// read, the user's library paths kept aside for a queue program (src/launcher.tmpl, store_perl).
    pub fn env(&self, env: &Env) -> Env {
        let mut e = env.clone();
        for (was, kept) in [
            ("PERL5LIB", "STORE_ORIG_PERL5LIB"),
            ("PERLLIB", "STORE_ORIG_PERLLIB"),
        ] {
            e.set(kept, env.text(was));
        }
        for n in [
            "PERL5OPT",
            "PERL5LIB",
            "PERLLIB",
            "PERL5DB",
            "PERL_UNICODE",
            "PERLIO",
        ] {
            e.unset(n);
        }
        e.set("PERL_BADLANG", "0");
        let path = env.text("PATH");
        e.set(
            "PATH",
            &format!(
                "{}{}{path}",
                self.dirs,
                if path.is_empty() { "" } else { ";" }
            ),
        );
        e
    }

    /// Whether it starts and is 5.28 or later, told before `end`.
    pub fn usable(&self, env: &Env, end: End) -> bool {
        let args = ["-e".to_string(), CHECK.to_string()];
        words::command_line(&self.file, &args, Reader::Msys).is_some_and(|line| {
            let start = Start {
                file: &self.file,
                line,
                env,
                io: [Io::Nul; 3],
                helper: false,
            };
            sys::start(start).is_ok_and(|kid| kid.answers(end.sooner(10_000)) == Ended::Code(0))
        })
    }
}
