//! plugver: whether this session runs an older plugin copy than the sessions started later
//! (plugin/helper/lib/plugver.pm `line` and what it asks). The load records under
//! `<root>/.sessions/loads/` are only read here; writing and pruning them comes with the hooks.

use super::gsd::{Hash, caps, cat, hit, rx};
use super::rc::RunCtx;
use super::settings_source::{self, Kind};
use super::{queue, sessions, util};
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
use crate::proc::ident;
use crate::timefmt;

/// A newest load older than this no longer says what is installed.
pub(super) const WINDOW_S: f64 = 7.0 * 86400.0;
/// A load dated further ahead than this is not read.
pub(super) const FUTURE_S: f64 = 600.0;
const READ_MAX: usize = 8;
const NAME_MAX: usize = 64;
pub(super) const RECORD_MAX: usize = 64 * 1024;

/// plugver::dir.
pub(super) fn dir(rc: &RunCtx) -> Vec<u8> {
    util::join(&[rc.root().unwrap_or(b""), b"/.sessions/loads"])
}

/// `[0-9A-Za-z][0-9A-Za-z.+-]{0,39}`.
fn is_version(v: &[u8]) -> bool {
    let rest = |c: &u8| c.is_ascii_alphanumeric() || b".+-".contains(c);
    v.first().is_some_and(u8::is_ascii_alphanumeric) && v.len() <= 40 && v.iter().all(rest)
}

/// This copy's version, when it reads as one.
pub(super) fn own_version(rc: &RunCtx) -> Option<PStr> {
    rc.ctx.version.plain().filter(|v| is_version(&v.b))
}

/// One load record's name: `<epoch>_<pid>-<start>_<version>_<scope tag>.json`.
pub(super) struct Load {
    pub(super) epoch: f64,
    pub(super) key: Vec<u8>,
    pub(super) version: Vec<u8>,
    pub(super) tag: Vec<u8>,
    pub(super) name: Vec<u8>,
}

pub(super) fn load(name: &[u8]) -> Option<Load> {
    let digits = |b: &[u8]| !b.is_empty() && b.iter().all(u8::is_ascii_digit);
    let p: Vec<&[u8]> = name.strip_suffix(b".json")?.split(|c| *c == b'_').collect();
    let [epoch, key, version, tag] = p[..] else {
        return None;
    };
    let dash = key.iter().position(|c| *c == b'-')?;
    let hex = |c: &u8| matches!(c, b'0'..=b'9' | b'a'..=b'f');
    let ok = digits(epoch)
        && epoch.len() <= 12
        && digits(&key[..dash])
        && digits(&key[dash + 1..])
        && is_version(version)
        && tag.len() == 8
        && tag.iter().all(hex);
    ok.then(|| Load {
        epoch: std::str::from_utf8(epoch)
            .ok()
            .and_then(|e| e.parse().ok())
            .unwrap_or(0.0),
        key: key.to_vec(),
        version: version.to_vec(),
        tag: tag.to_vec(),
        name: name.to_vec(),
    })
}

/// plugver::_loads: newest first; of one time the last name first.
pub(super) fn loads(rc: &RunCtx) -> Vec<Load> {
    let names = util::list_dir(&dir(rc));
    let mut l: Vec<Load> = names.iter().filter_map(|n| load(n)).collect();
    l.sort_by(|a, b| b.epoch.total_cmp(&a.epoch).then(b.name.cmp(&a.name)));
    l
}

fn record(rc: &RunCtx, l: &Load) -> Option<Val> {
    let raw = fs::read_file(&util::join(&[&dir(rc), b"/", &l.name]), Some(RECORD_MAX))?;
    jsonc::decode(&raw).ok().filter(util::is_hash)
}

/// plugver::_same_path.
fn same_path(a: &Val, b: &PStr) -> bool {
    let Some(a) = a.plain() else {
        return false;
    };
    let real = |p: &PStr| {
        let at: Option<Vec<u8>> = p.b.starts_with(b"/").then(|| util::abs_path(&p.b))?;
        Some(at.map_or_else(|| p.clone(), |r| PStr::bytes(&r)))
    };
    util::eq(&a, b) || matches!((real(&a), real(b)), (Some(x), Some(y)) if util::eq(&x, &y))
}

/// `<cfg>/plugins/cache/<marketplace>/<name>/<version>`: its first three parts.
fn cache_parts(root: &[u8]) -> Option<(PStr, PStr, PStr)> {
    let mut end = root.len();
    let mut parts = Vec::new();
    for _ in 0..3 {
        let at = root[..end].iter().rposition(|c| *c == b'/')?;
        parts.push(&root[at + 1..end]);
        end = at;
    }
    let cfg = root[..end].strip_suffix(b"/plugins/cache")?;
    let ok = !cfg.is_empty() && !cfg.contains(&b'\n') && parts.iter().all(|p| !p.is_empty());
    ok.then(|| {
        let own = |b: &[u8]| PStr::bytes(b);
        (own(cfg), own(parts[2]), own(parts[1]))
    })
}

/// plugver::scope: the install this copy belongs to: its kind (`dir`, `user`, `project`) and its tag. `cwd`:
/// the project's folder where CLAUDE_PROJECT_DIR names none; else this process's.
pub(super) fn scope(rc: &RunCtx, cwd: Option<&[u8]>) -> (&'static str, Vec<u8>) {
    let root = &rc.ctx.root;
    let place = cache_parts(root).or_else(|| {
        // read in place from a marketplace's folder: the scope of that install's cache folder
        let l = settings_source::load_source(&rc.ctx, Some(root));
        let cfg = fs::real_path(&settings_source::config_dir()).unwrap_or_default();
        (l.kind == Kind::Marketplace).then(|| (PStr::bytes(&cfg), l.mkt, rc.ctx.brand.clone()))
    });
    let (mut kind, mut key) = ("dir", cat!("dir\n", PStr::bytes(root)));
    if let Some((cfg, mkt, name)) = place {
        let parent = cat!(cfg, "/plugins/cache/", mkt, "/", name);
        (kind, key) = ("user", cat!("user\n", parent));
        let project = util::env("CLAUDE_PROJECT_DIR").filter(|p| p.starts_with(b"/"));
        let given = cwd.filter(|c| c.starts_with(b"/")).map(<[u8]>::to_vec);
        let project = project.or(given).or_else(super::measure::here);
        let project = project.unwrap_or_default();
        let project = PStr::bytes(&project);
        let file = cat!(cfg, "/plugins/installed_plugins.json");
        let raw = fs::read_file(&file.b, Some(16 << 20));
        let j = raw
            .and_then(|r| jsonc::decode(&r).ok())
            .unwrap_or(Val::Null);
        let entries = j.at("plugins").at_key(&cat!(name, "@", mkt)).clone();
        let pinned = entries.items().iter().find(|e| {
            let scope = e.at("scope");
            let own = scope.is("project") || scope.is("local");
            e.is_hash() && own && same_path(e.at("projectPath"), &project)
        });
        if let Some(e) = pinned {
            kind = "project";
            key = cat!("project\n", parent, "\n", e.at("projectPath"));
        }
    }
    (kind, crate::sha::hex256(&key.b).as_bytes()[..8].to_vec())
}

/// plugver::machine: 16 hex of the machine id's sha256; None when none is readable.
pub(super) fn machine() -> Option<String> {
    let id = |b: &[u8]| {
        let ok = |c: &u8| c.is_ascii_alphanumeric() || *c == b'-';
        ((1..=64).contains(&b.len()) && b.iter().all(ok)).then(|| b.to_ascii_lowercase())
    };
    let raw = match crate::seams::get("STORE_TEST_MACHINE_ID") {
        Some(v) => id(&fs::os_text(&v)),
        None => machine_id().as_deref().and_then(id),
    }?;
    Some(crate::sha::hex256(&[b"machine\n", &raw[..]].concat())[..16].to_string())
}

/// macOS's ioreg: its own place, else the first of that name on PATH; never its whole path under a
/// folder of PATH, as run::which looks for a name with a `/`.
pub(super) fn ioreg(own: &std::path::Path) -> Option<std::path::PathBuf> {
    if crate::proc::run::executable(own) {
        return Some(own.to_path_buf());
    }
    crate::proc::run::which("ioreg")
}

#[cfg(target_os = "macos")]
fn machine_id() -> Option<Vec<u8>> {
    use crate::proc::run;
    let io = ioreg(std::path::Path::new("/usr/sbin/ioreg"))?;
    let mut env = run::perl_route_env();
    env.push(("LC_ALL".into(), Some("C".into())));
    let argv = [
        io.into_os_string(),
        "-rd1".into(),
        "-c".into(),
        "IOPlatformExpertDevice".into(),
    ];
    let o = run::Opts {
        timeout_ms: super::hook::limit::for_child(2000)?,
        env,
        ..run::Opts::default()
    };
    let r = run::run(&argv, &o);
    let re = rx!(r#""IOPlatformUUID"\s*=\s*"([0-9A-Fa-f-]{16,64})""#);
    let out = PStr::bytes(&r.out);
    Some(caps(re, &out).filter(|_| r.exit == 0)?.text(1).b)
}

#[cfg(not(target_os = "macos"))]
fn machine_id() -> Option<Vec<u8>> {
    let files: [&[u8]; 2] = [b"/etc/machine-id", b"/var/lib/dbus/machine-id"];
    files.into_iter().find_map(|f| {
        let t = PStr::bytes(&fs::read_file(f, Some(4096))?);
        Some(caps(rx!(r"\A\s*([0-9A-Fa-f]{16,64})\s*\z"), &t)?.text(1).b)
    })
}

/// plugver::_same_machine: by its machine id, else by the host's name.
pub(super) fn same_machine(j: &Val, machine: Option<&str>) -> bool {
    on_machine(j, machine, &ident::host())
}

fn on_machine(j: &Val, machine: Option<&str>, host: &str) -> bool {
    if let (Some(rm), Some(m)) = (j.at("machine").plain(), machine) {
        return util::is(&rm, m);
    }
    let host = PStr::chars(host);
    j.at("host").plain().is_some_and(|h| util::eq(&h, &host))
}

/// plugver::_self: this process's scope tag and machine, from its own load record when it has one.
fn own(rc: &mut RunCtx, all: &[Load], version: &PStr) -> (Vec<u8>, Option<String>) {
    let key = sessions::key(rc.claude());
    let mine = |l: &&Load| l.key == key.as_bytes() && l.version == version.b;
    let Some(l) = all.iter().find(mine) else {
        return (scope(rc, None).1, machine());
    };
    let kept = record(rc, l).and_then(|j| j.at("machine").plain());
    let kept = kept.map(|m| String::from_utf8_lossy(&m.b).into_owned());
    (l.tag.clone(), kept.or_else(machine))
}

/// plugver::skew: the version sessions run that started since this one, and since when.
fn skew(rc: &mut RunCtx, version: &PStr) -> Option<(Vec<u8>, f64)> {
    if !rc.root_ok("handoff_root") {
        return None;
    }
    let now = timefmt::now();
    let mut all = loads(rc);
    let (tag, machine) = own(rc, &all, version);
    all.retain(|l| l.tag == tag && l.epoch <= now + FUTURE_S);
    all.truncate(NAME_MAX);
    let at = all.iter().take(READ_MAX).position(|l| {
        record(rc, l).is_some_and(|j| {
            let v = j.at("plugin_version").text();
            same_machine(&j, machine.as_deref()) && v.b == l.version
        })
    })?;
    let newest = &all[at];
    if newest.version == version.b || now - newest.epoch > WINDOW_S {
        return None;
    }
    // a copy installed later than that load is the newer one
    let manifest = util::join(&[&rc.ctx.root, b"/.claude-plugin/plugin.json"]);
    let installed = std::fs::metadata(fs::path(&manifest)).ok();
    if installed.is_some_and(|m| queue::mtime(&m) as f64 >= newest.epoch) {
        return None;
    }
    let same = all[at..].iter().take_while(|l| l.version == newest.version);
    let since = same.last().map_or(newest.epoch, |l| l.epoch);
    Some((newest.version.clone(), since))
}

/// plugver::orphaned: when Claude Code marked this copy replaced.
fn orphaned(rc: &RunCtx) -> Option<f64> {
    let raw = fs::read_file(&util::join(&[&rc.ctx.root, b"/.orphaned_at"]), Some(64))?;
    let raw = PStr::bytes(&raw);
    if !hit(rx!(r"\A\s*[1-9][0-9]{8,15}\s*\z"), &raw) {
        return None;
    }
    let t: f64 = std::str::from_utf8(&raw.b)
        .ok()?
        .trim_matches(|c: char| !c.is_ascii_digit())
        .parse()
        .ok()?;
    Some(if t >= 1e11 { (t / 1000.0).trunc() } else { t })
}

/// plugver::line: `this session runs <own>[, replaced by an install at <stamp>][; sessions started
/// since <stamp> run <ref>]: /reload-plugins`, or None.
pub fn line(rc: &mut RunCtx) -> Option<PStr> {
    let version = own_version(rc)?;
    let replaced = orphaned(rc);
    let newer = skew(rc, &version);
    if replaced.is_none() && newer.is_none() {
        return None;
    }
    let mut l = cat!("this session runs ", version);
    if let Some(t) = replaced {
        l = cat!(l, ", replaced by an install at ", timefmt::stamp(t));
    }
    if let Some((v, since)) = newer {
        let since = timefmt::stamp(since);
        l = cat!(
            l,
            "; sessions started since ",
            since,
            " run ",
            PStr::bytes(&v)
        );
    }
    Some(cat!(l, ": /reload-plugins"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_name_outside_ascii_is_compared_as_text() {
        let rec = |t: &str| jsonc::decode(t.as_bytes()).unwrap();
        let here = "{\"host\":\"m\u{fc}nchen\"}";
        assert!(on_machine(&rec(here), Some("ab"), "m\u{fc}nchen"));
        assert!(!on_machine(&rec(here), None, "munchen"));
        let id = r#"{"host":"x","machine":"ab"}"#;
        assert!(on_machine(&rec(id), Some("ab"), "y") && !on_machine(&rec(id), Some("cd"), "x"));
        assert!(on_machine(&rec(id), None, "x"));
    }
}
