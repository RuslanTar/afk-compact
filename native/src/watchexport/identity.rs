//! watchexport/identity: the names no exported file may hold (plugin/helper/lib/watch/export.pm
//! `identity_list`, `vocabulary`, `identity_hits`): the user's and the host's names, the home folder, the
//! repositories' and buckets' folders and the git remotes. A file with any of them is withheld.
//!
//! The words the export itself writes (`vocabulary`) are left off the list for the files whose every value
//! went through a class; a summary or a handoff is held against the whole list.

use super::readme::{With, readme};
use super::schema::{self, CONTENT, Class, Fields, SECTION_KEEP};
use super::transform::heading_ids;
use crate::corelib::settings::KEYS;
use crate::corelib::util;
use crate::jsonc::Val;
use crate::plat::fs;
use crate::proc::run;
use crate::watch::io;
use crate::watch::spec::{Lit, lit};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::time::{Duration, Instant};

/// $IDENTITY_MIN: a shorter name is in too many words.
const MIN: usize = 4;
/// $GIT_REPOS_MAX.
const REPOS_MAX: usize = 20;
/// $GIT_BUDGET_S.
const GIT_BUDGET: Duration = Duration::from_secs(2);
/// The same for `getent`: a directory service may be slow to answer.
#[cfg(unix)]
const ACCOUNT_BUDGET: Duration = Duration::from_secs(5);

/// What uname says: the system's name, the host's, the release and the architecture.
#[derive(Clone, Debug, Default)]
pub struct System {
    pub name: Vec<u8>,
    pub host: Option<Vec<u8>>,
    pub release: Vec<u8>,
    pub arch: Vec<u8>,
}

/// POSIX::uname.
#[cfg(unix)]
pub fn system() -> System {
    // SAFETY: utsname is plain data that uname fills.
    let mut u: libc::utsname = unsafe { std::mem::zeroed() };
    // SAFETY: u is live across the call.
    if unsafe { libc::uname(&mut u) } != 0 {
        return System::default();
    }
    let text = |f: &[libc::c_char]| -> Vec<u8> {
        let used = f.iter().take_while(|c| **c != 0);
        used.map(|c| c.to_ne_bytes()[0]).collect()
    };
    System {
        name: text(&u.sysname),
        host: Some(text(&u.nodename)),
        release: text(&u.release),
        arch: text(&u.machine),
    }
}

#[cfg(windows)]
pub fn system() -> System {
    System {
        name: b"Windows".to_vec(),
        host: Some(crate::proc::ident::host().into_bytes()),
        release: Vec::new(),
        arch: std::env::consts::ARCH.as_bytes().to_vec(),
    }
}

/// An account's name, its home and its full name.
type Account = [Vec<u8>; 3];

/// The real user's. The Linux builds read /etc/passwd and nscd alone (musl); the system's own `getent`
/// asks every service that a glibc Perl's getpwuid asks.
#[cfg(unix)]
fn account() -> Option<Account> {
    // SAFETY: getuid takes nothing and cannot fail.
    let uid = unsafe { libc::getuid() }.to_string();
    let ask = || capture(&[b"getent", b"passwd", uid.as_bytes()], ACCOUNT_BUDGET);
    looked_up().or_else(|| of_line(&ask()?, uid.as_bytes()))
}

/// The account of `getent passwd <uid>`'s line.
#[cfg(unix)]
fn of_line(text: &[u8], uid: &[u8]) -> Option<Account> {
    let line = text.split(|c| *c == b'\n').next()?;
    let f: Vec<&[u8]> = line.split(|c| *c == b':').collect();
    (f.len() == 7 && f[2] == uid && !f[0].is_empty())
        .then(|| [f[0], f[5], f[4]].map(<[u8]>::to_vec))
}

/// getpwuid.
#[cfg(unix)]
fn looked_up() -> Option<Account> {
    let mut size = 1024;
    loop {
        // SAFETY: plain data, filled by the call.
        let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
        let mut buf: Vec<libc::c_char> = vec![0; size];
        let mut found: *mut libc::passwd = std::ptr::null_mut();
        // SAFETY: pw, buf (of the length given) and found live across the call.
        let rc = unsafe {
            let uid = libc::getuid();
            libc::getpwuid_r(uid, &mut pw, buf.as_mut_ptr(), buf.len(), &mut found)
        };
        if rc == libc::ERANGE && size < 1 << 20 {
            size *= 4;
            continue;
        }
        if rc != 0 || found.is_null() {
            return None;
        }
        let l = [pw.pw_name, pw.pw_dir, pw.pw_gecos].map(|p| {
            if p.is_null() {
                return Vec::new();
            }
            // SAFETY: the call set each to a NUL-terminated string inside buf, still alive.
            unsafe { std::ffi::CStr::from_ptr(p) }.to_bytes().to_vec()
        });
        return Some(l);
    }
}

/// Windows: the account's name as the system gives it (W-FS-7), whatever the environment holds; its
/// home and the computer by the names a process is given.
#[cfg(windows)]
fn account() -> Option<Account> {
    let of = |k: &str| util::env(k).unwrap_or_default();
    let name = user_name().unwrap_or_else(|| of("USERNAME"));
    Some([name, of("USERPROFILE"), of("COMPUTERNAME")])
}

/// GetUserNameW.
#[cfg(windows)]
fn user_name() -> Option<Vec<u8>> {
    // UNLEN + 1
    let mut buf = [0u16; 257];
    let mut n = buf.len() as u32;
    // SAFETY: buf holds n characters and both live across the call.
    let ok = unsafe {
        windows_sys::Win32::System::WindowsProgramming::GetUserNameW(buf.as_mut_ptr(), &mut n)
    };
    let name = buf.iter().take_while(|c| **c != 0).copied();
    let name = String::from_utf16_lossy(&name.collect::<Vec<u16>>()).into_bytes();
    (ok != 0 && !name.is_empty()).then_some(name)
}

/// _run_capture: a program's stdout; None when it failed or took longer.
fn capture(argv: &[&[u8]], time: Duration) -> Option<Vec<u8>> {
    let argv: Vec<OsString> = argv.iter().map(|a| util::os_word(a)).collect();
    // (Perl's alarm: whole seconds, one at least)
    let secs = time.as_secs_f64().ceil().max(1.0) as u64;
    let o = run::Opts {
        timeout_ms: secs * 1000,
        env: run::perl_route_env(),
        max_out: 64 << 20,
        ..run::Opts::default()
    };
    let r = run::run(&argv, &o);
    (r.exit == 0 && !r.timed_out).then_some(r.out)
}

static URL: Lit = Lit::new(|| {
    lit(
        "i",
        r"\A[a-z+]+://(?:[^@/]+@)?([^/:]+)(?::[0-9]+)?/(.+?)(?:\.git)?/?\z",
    )
});
static SCP: Lit = Lit::new(|| lit("", r"\A(?:[^@/]+@)?([^/:]+):(.+?)(?:\.git)?/?\z"));

/// The host, the path and its parts of each remote in `git remote -v`'s lines.
fn remote_names(text: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for l in text.split(|c| *c == b'\n') {
        // the second word, after the remote's name
        let from = l.iter().position(|c| io::space(*c)).unwrap_or(l.len());
        let rest = &l[from..];
        let blank = rest.iter().take_while(|c| io::space(**c)).count();
        let url = &rest[blank..];
        let end = url.iter().position(|c| io::space(*c)).unwrap_or(url.len());
        let url = &url[..end];
        if url.is_empty() {
            continue;
        }
        let Some(g) = URL.find(url).or_else(|| SCP.find(url)) else {
            continue;
        };
        let part = |i: usize| {
            let span = g.get(i).copied().flatten();
            span.map_or(&[][..], |(a, b)| &url[a..b])
        };
        let (host, path) = (part(1), part(2));
        out.extend([host.to_vec(), path.to_vec()]);
        out.extend(path.split(|c| *c == b'/').map(<[u8]>::to_vec));
    }
    out
}

/// _git_remotes.
fn git_remotes(roots: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let end = Instant::now() + GIT_BUDGET;
    let mut out = Vec::new();
    for r in roots.iter().take(REPOS_MAX) {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        if fs::path(r).is_dir()
            && let Some(text) = capture(&[b"git", b"-C", r, b"remote", b"-v"], left)
        {
            out.extend(remote_names(&text));
        }
    }
    out
}

fn dirs(d: &[u8]) -> Vec<Vec<u8>> {
    let names = util::list_dir(d).into_iter();
    names
        .filter(|n| !n.starts_with(b"."))
        .filter(|n| fs::path(&util::join(&[d, b"/", n])).is_dir())
        .collect()
}

/// Where the names come from.
pub struct From<'a> {
    /// The handoff root.
    pub root: &'a [u8],
    /// The repo_roots setting.
    pub repo_roots: &'a [Vec<u8>],
    pub no_git: bool,
    pub system: &'a System,
}

/// identity_list's candidates, in their order: not yet cut by length or vocabulary; and whether the
/// account's own are among them.
pub fn names(f: &From) -> (Vec<Vec<u8>>, bool) {
    let mut c: Vec<Vec<u8>> = Vec::new();
    let home = util::env("HOME");
    c.extend(home.clone());
    let account = account();
    let known = account.is_some();
    let [name, dir, full] = account.unwrap_or_default();
    c.extend([name, dir]);
    let parts = full.split(|c| matches!(c, b' ' | b','));
    c.extend(parts.map(<[u8]>::to_vec));
    c.extend(["USER", "LOGNAME"].iter().filter_map(|k| util::env(k)));
    let short = |h: &[u8]| h.split(|c| *c == b'.').next().unwrap_or(b"").to_vec();
    if let Some(h) = &f.system.host {
        c.extend([h.clone(), short(h)]);
    }
    if let Some(h) = capture(&[b"hostname", b"-s"], GIT_BUDGET) {
        let h = h.trim_ascii();
        if !h.contains(&b'\n') {
            c.push(h.to_vec());
        }
    }
    for r in f.repo_roots {
        let end = r.len() - r.iter().rev().take_while(|c| **c == b'/').count();
        let base = r[..end].rsplit(|c| *c == b'/').next().unwrap_or(b"");
        c.extend([r.clone(), base.to_vec()]);
    }
    // the default root before 0.1.2 too: rows written before the update name its folders
    let legacy = home
        .filter(|h| !h.is_empty())
        .map(|h| util::join(&[&h, b"/.claude/handoffs"]));
    let roots = std::iter::once(f.root.to_vec()).chain(legacy.filter(|l| l != f.root));
    for root in roots {
        for repo in dirs(&root) {
            let buckets = dirs(&util::join(&[&root, b"/", &repo]));
            c.push(repo);
            c.extend(buckets);
        }
    }
    if !f.no_git {
        c.extend(git_remotes(f.repo_roots));
    }
    (c, known)
}

/// identity_list: the names of [`MIN`] bytes or more, each once by its lower case, and none that is one
/// of the export's own words. A name's letters outside ASCII keep their case, as Perl's lc of bytes.
pub fn list(names: &[Vec<u8>], vocabulary: &BTreeSet<Vec<u8>>) -> Vec<Vec<u8>> {
    let mut seen = BTreeSet::new();
    let low = names.iter().map(|n| n.to_ascii_lowercase());
    low.filter(|n| n.len() >= MIN && !vocabulary.contains(n) && seen.insert(n.clone()))
        .collect()
}

/// identity_hits: how many of the names (`list`) the text holds, in any case.
pub fn hits(data: &[u8], list: &[Vec<u8>]) -> usize {
    let low = data.to_ascii_lowercase();
    list.iter().filter(|n| io::find(&low, n).is_some()).count()
}

/// $export::FIXED: the files every bundle has.
pub const FIXED: [&str; 6] = [
    "README.txt",
    "manifest.json",
    "config.json",
    "probes.json",
    "sizes.json",
    "keep-warm.json",
];

/// The words of the manifest, probes, sizes, keep-warm and config files, by watch/export.pm
/// `vocabulary`'s lists; `native` is this helper's word for `runtime`.
const OWN_WORDS: &str = "rows other none true false null report \
    schema plugin plugin_version created install_id cc_versions_seen os name release_major arch runtime \
    window from to truncated since notice_shown watcher files bytes sha256 withheld dropped scan \
    secret_rules_version identity_list_size export_schema ms file reason count rules identity secret \
    shadow off perl native available why no-export-classes export-view-failed \
    smoke result check version smokeDue last_version canaries seat_state mod_alive yes no keyset_hashes \
    triggers idle idle_source output_path_source runtime_trailer_active alert_delivery status-only \
    system-message watch_error_classes PASS FAIL total kinds classic_stream alerts mod_stream rollup events \
    dispatch pending bg handoff-turn checkpoint watch-cache offsets heal resume-claimed jobs fingerprints \
    keyset notice reports .orphans key \
    v gaps armed warmed refused open refused_by stops_by pings sent hit missed late failed ping_results \
    handovers next_request miss not_seen miss_reasons gap_list gap_list_truncated outcome next handover \
    keys class value default clamped num bool enum path list unset custom custom-in-home unknown \
    spec_version";

/// Every word of a class as it is written.
fn class_words(c: &'static Class, add: &mut dyn FnMut(&[u8])) {
    let mut all = |l: &'static [&'static str]| l.iter().for_each(|w| add(w.as_bytes()));
    match c {
        Class::Enum(l) => all(l),
        Class::Pre(l, p) => {
            all(l);
            all(p);
        }
        Class::List(c) | Class::Counts(c) => class_words(c, add),
        Class::Or(c, l) => {
            all(l);
            class_words(c, add);
        }
        Class::Obj(f) => field_words(f, add),
        _ => {}
    }
}

fn field_words(f: Fields, add: &mut dyn FnMut(&[u8])) {
    for (name, c) in f {
        add(name.as_bytes());
        class_words(c, add);
    }
}

/// `/([A-Za-z][A-Za-z0-9_-]{3,})/g`.
fn text_words(text: &str, add: &mut dyn FnMut(&[u8])) {
    let part = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-');
    for run in text.as_bytes().split(|c| !part(c)) {
        let from = run.iter().position(u8::is_ascii_alphabetic);
        if let Some(w) = from.map(|i| &run[i..]).filter(|w| w.len() >= 4) {
            add(w);
        }
    }
}

/// vocabulary: the words the export can write only as themselves, lower-cased: a folder with such a name
/// (`main`, the plugin's own) is no leak.
pub fn vocabulary(brand: &str, spec: &Val, system: &System) -> BTreeSet<Vec<u8>> {
    let mut out: BTreeSet<Vec<u8>> = BTreeSet::new();
    let mut add = |w: &[u8]| {
        if !w.is_empty() {
            out.insert(w.to_ascii_lowercase());
        }
    };
    for (ev, fields) in schema::schema() {
        add(ev.as_bytes());
        field_words(fields, &mut add);
    }
    schema::envelope()
        .iter()
        .for_each(|(f, _)| add(f.as_bytes()));
    add(brand.as_bytes());
    FIXED.iter().for_each(|f| add(f.as_bytes()));
    OWN_WORDS
        .split_ascii_whitespace()
        .for_each(|w| add(w.as_bytes()));
    for k in KEYS {
        add(k.name.as_bytes());
        k.options.iter().for_each(|o| add(o.as_bytes()));
    }
    add(&system.name);
    add(&system.arch);
    for (kind, flag) in CONTENT {
        add(flag.as_bytes());
        add(kind.as_bytes());
        add(format!("{kind}_n").as_bytes());
        add(format!("{kind}_withheld").as_bytes());
    }
    for with in With::ALL {
        text_words(&readme(brand, with), &mut add);
    }
    SECTION_KEEP.iter().for_each(|w| add(w.as_bytes()));
    for id in heading_ids(Some(spec)).values() {
        add(id);
        add(id.splitn(2, |c| *c == b':').nth(1).unwrap_or(b""));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words left off the list are Perl's, no more and no less: one too many would let a name out.
    #[cfg(unix)]
    #[test]
    fn the_vocabulary_is_perls() {
        const WORDS: &str = r#"
            use strict; use warnings; use utf8;
            my ($root) = @ARGV;
            unshift @INC, "$root/helper/lib";
            require "$_.pm" for qw(util jsonc ctx spec settings);
            require watch::export;
            my $spec = watch::io::read_json_file("$root/assets/handoff-spec.json");
            print "$_\n" for sort keys %{ watch::export::vocabulary('plug-in', $spec) };
        "#;
        let root = crate::testkit::repo_dir().join("plugin");
        let spec = std::fs::read(root.join("assets/handoff-spec.json")).unwrap();
        let mut c = std::process::Command::new("perl");
        let o = c.arg("-e").arg(WORDS).arg(&root).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let own = vocabulary("plug-in", &io::decode(&spec).unwrap(), &system());
        let perl = o.stdout.split(|c| *c == b'\n').filter(|w| !w.is_empty());
        let perl: BTreeSet<Vec<u8>> = perl.map(<[u8]>::to_vec).collect();
        let text = |a: &BTreeSet<Vec<u8>>, b: &BTreeSet<Vec<u8>>| -> Vec<String> {
            let l = a.difference(b);
            l.map(|w| String::from_utf8_lossy(w).into_owned()).collect()
        };
        assert_eq!((text(&own, &perl), text(&perl, &own)), (vec![], vec![]));
        assert!(perl.len() > 500);
    }

    #[cfg(unix)]
    #[test]
    fn an_account_by_its_line() {
        let line = b"rsmith:*:1204:100:Elizabeth Smith,,:/srv/u/rsmith:/bin/sh\n";
        let own = of_line(line, b"1204").unwrap();
        let want: [&[u8]; 3] = [b"rsmith", b"/srv/u/rsmith", b"Elizabeth Smith,,"];
        assert_eq!(own, want.map(<[u8]>::to_vec));
        for (l, uid) in [
            (&line[..], &b"120"[..]),
            (b"", b"1204"),
            (b"rsmith:*:1204\n", b"1204"),
            (b":*:1204:100::/:/bin/sh\n", b"1204"),
        ] {
            assert_eq!(of_line(l, uid), None);
        }
        // this machine's own user is found
        assert!(account().is_some_and(|a| !a[0].is_empty()));
    }

    #[test]
    fn names_of_remotes() {
        let all = |t: &str| -> Vec<String> {
            let l = remote_names(t.as_bytes()).into_iter();
            l.map(|b| String::from_utf8(b).unwrap()).collect()
        };
        assert_eq!(
            all("origin\thttps://me@Git.example:8443/Team/repo.git (fetch)\n"),
            ["Git.example", "Team/repo", "Team", "repo"]
        );
        assert_eq!(
            all("o\tgit@host.example:team/x/ (push)\n"),
            ["host.example", "team/x", "team", "x"]
        );
        assert_eq!(all("o\n\no\t/srv/git/x (push)\n"), Vec::<String>::new());
    }

    #[test]
    fn short_names_and_words_are_left_out() {
        let names: Vec<Vec<u8>> = ["Anna", "anna", "bob", "main", "caf\u{e9}"]
            .iter()
            .map(|n| n.as_bytes().to_vec())
            .collect();
        let v = vocabulary("plug", &Val::Null, &System::default());
        let l = list(&names, &v);
        assert_eq!(l, [b"anna".to_vec(), "caf\u{e9}".into()]);
        assert_eq!(hits(b"{\"x\":\"/h/ANNA/y\"}", &l), 1);
        assert_eq!(hits("CAF\u{e9}".as_bytes(), &l), 1);
        assert_eq!(list(&names, &BTreeSet::new()).len(), 3);
    }
}
