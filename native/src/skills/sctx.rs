//! sctx: the context of one skill command (plugin/helper/lib/skills/ctx.pm): the run context, the roots,
//! the session's identity, the per-process records and the lineage.
//!
//! [`Sctx`] holds the [`RunCtx`] that Perl keeps in rc.pm's globals, so a function of the core layer gets
//! `&mut c.rc`. Every string is characters (sutil.rs) but `legacy` and `legacy_path`, which stay
//! bytes, as in Perl.
//!
//! `Sctx::new` hands a call to Perl (`End::Perl`) under the run context's rules: before stdin is read or
//! anything is written.

use super::cli::End;
use super::core;
use super::sutil::{self, glue, iso_to_epoch, list_dir, str_at};
use crate::args::{self, SidForm};
use crate::corelib::paths;
use crate::corelib::rc::{Init, RunCtx};
use crate::corelib::settings::Source;
use crate::corelib::{spelled, util};
use crate::jsonc::{PStr, Val};
use crate::plat::fs;
use crate::proc::ident::{self, Claude};

pub struct Sctx {
    pub rc: RunCtx,
    /// The flags that count as not given, and why.
    pub notes: Vec<(&'static str, &'static str)>,
    pub root: PStr,
    /// log_dir as it is set, or `<root>/.watch`; not the core's fallback for one that is refused.
    pub watch: Option<PStr>,
    pub disposable: Option<PStr>,
    /// The old default root, to read; None when the root check refuses it.
    pub legacy: Option<PStr>,
    pub legacy_refused: Option<&'static str>,
    pub legacy_path: Option<PStr>,
    /// (old default, root) of each root that is the default ([`Sctx::follow`]).
    pub moved: Vec<(PStr, PStr)>,
    pub sid: PStr,
    pub actor: &'static str,
}

/// One file of `.sessions/by-pid`.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub pid: Vec<u8>,
    pub epoch: Vec<u8>,
    /// `live`, else `ended`.
    pub live: bool,
    pub sid8: Vec<u8>,
    pub path: PStr,
    /// An object: empty when the file holds none.
    pub data: Val,
}

/// The session's identity.
#[derive(Clone, Debug, PartialEq)]
pub struct Identity {
    pub sid: PStr,
    pub sid8: String,
    /// `record`, `flag+record`, `flag` or `token`.
    pub source: &'static str,
    /// `sid-mismatch` or `no-session-id`.
    pub degraded: Option<&'static str>,
    pub pid: Option<i64>,
    pub lstart: Option<Val>,
}

/// One predecessor.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub sid: PStr,
    pub reason: PStr,
}

/// The plugin's manifest; an empty object when it cannot be read.
fn manifest(rc: &RunCtx) -> Val {
    let file = util::join(&[&rc.ctx.root, b"/.claude-plugin/plugin.json"]);
    fs::read_file(&file, None)
        .and_then(|raw| sutil::json_decode(&raw))
        .filter(util::is_hash)
        .unwrap_or(Val::Map(Vec::new()))
}

impl Sctx {
    /// skills::ctx::new. `sub`: the subcommand; `flags`: settings by key, as the command line gave
    /// them.
    pub fn new(sub: &'static str, flags: &[(&'static str, Option<&PStr>)]) -> Result<Sctx, End> {
        let (mut clean, mut notes) = (Vec::new(), Vec::new());
        let mut flags: Vec<_> = flags.to_vec();
        flags.sort_by_key(|(k, _)| *k);
        for (k, v) in flags {
            let Some(v) = v else { continue };
            if sutil::unset_value(Some(v)) {
                let left = v.b.starts_with(b"${");
                let why = ["empty; default used", "unsubstituted; default used"];
                notes.push((k, why[usize::from(left)]));
                continue;
            }
            let path = ["_root", "_dir", "_cmd"].iter().any(|e| k.ends_with(e));
            let v = if path {
                sutil::expand_tilde(v)
            } else {
                v.clone()
            };
            clean.push((k, Val::Str(v)));
        }
        let mut rc = RunCtx::start(Init {
            sub,
            sid: Some(b"unknown".to_vec()),
            writer: None,
            actor: Some(PStr::ascii("main")),
            flags: clean,
            no_roots: false,
        })?;
        rc.prod.fall_back();
        // skills::core::paths reads the values without their sources: a default is told by its value
        let mut plain = rc.settings.clone();
        for r in &mut plain.rows {
            if r.source == Source::Default {
                r.source = Source::Flag;
            }
        }
        let p = paths::for_settings(&rc.ctx, &plain);
        let path = |p: Option<Vec<u8>>| p.map(|p| util::text(&p));
        let root = path(p.root).filter(|r| !r.b.is_empty() && r.b != b"0");
        let root = root.ok_or_else(|| End::die("paths: no result"))?;
        let text = |p: &Vec<u8>| util::text(p);
        Ok(Sctx {
            notes,
            root,
            watch: path(p.watch),
            disposable: path(p.disposable),
            legacy: rc.legacy().map(PStr::bytes),
            legacy_refused: rc.legacy_refused(),
            legacy_path: rc.paths.legacy.as_deref().map(PStr::bytes),
            moved: rc
                .paths
                .moved
                .iter()
                .map(|(a, b)| (text(a), text(b)))
                .collect(),
            sid: PStr::ascii("unknown"),
            actor: "main",
            rc,
        })
    }

    /// `$ctx->{settings}{key}`: the value in force, a text in characters.
    pub fn setting(&self, key: &str) -> Val {
        sutil::text_deep(self.rc.settings.value(key))
    }

    /// `setting` as a string; None for an undefined one.
    pub fn setting_text(&self, key: &str) -> Option<PStr> {
        util::scalar(&self.setting(key))
    }

    /// skills::ctx::brand: `store` without a name in the manifest.
    pub fn brand(&self) -> PStr {
        str_at(&manifest(&self.rc), "name").unwrap_or_else(|| PStr::ascii("store"))
    }

    /// skills::ctx::version.
    pub fn version(&self) -> PStr {
        str_at(&manifest(&self.rc), "version").unwrap_or_else(|| PStr::ascii("0.0.0"))
    }

    /// skills::ctx::set_sid: the session that the context, the run context and the rows are for.
    pub fn set_sid(&mut self, sid: &PStr) {
        self.sid = sid.clone();
        if !sid.b.is_empty() {
            self.rc.sid = Some(sid.b.clone());
        }
    }

    /// `$ctx->log(ev, {...})`: one row; false when it was not written.
    pub fn log(&self, ev: &str, fields: Vec<(&str, Val)>) -> bool {
        core::log_event(self, ev, fields)
    }

    /// skills::ctx::read_roots: the store root, then the old one. For one name the first wins.
    pub fn read_roots(&self) -> Vec<&PStr> {
        let l = [Some(&self.root), self.legacy.as_ref()];
        l.into_iter()
            .flatten()
            .filter(|r| !r.b.is_empty())
            .collect()
    }

    /// skills::ctx::follow.
    pub fn follow(&self, path: &PStr) -> PStr {
        follow(&self.moved, path)
    }

    /// skills::ctx::records: the per-process records of every read root, a file name once; with `sid8`
    /// that session's files alone, before any is read.
    pub fn records(&self, sid8: Option<&[u8]>) -> Vec<Record> {
        let mut out: Vec<Record> = Vec::new();
        let mut seen: Vec<PStr> = Vec::new();
        for r in self.read_roots() {
            let dir = glue(&[r, &"/.sessions/by-pid"]);
            for f in list_dir(&dir) {
                let Some((pid, epoch, live, s8)) = record_name(&f.b) else {
                    continue;
                };
                if sid8.is_some_and(|w| w != s8) || seen.contains(&f) {
                    continue;
                }
                let path = glue(&[&dir, &"/", &f]);
                let mut data = sutil::read_object(&path).unwrap_or(Val::Map(Vec::new()));
                spelled::turn(&mut data, &spelled::RECORD, spelled::To::Host);
                out.push(Record {
                    pid: pid.to_vec(),
                    epoch: epoch.to_vec(),
                    live,
                    sid8: s8.to_vec(),
                    data,
                    path,
                });
                seen.push(f);
            }
        }
        out
    }

    /// skills::ctx::own_record: the live record of the Claude Code process this helper runs under, the
    /// newest one, and that process.
    pub fn own_record(&mut self) -> (Option<Record>, Option<Claude>) {
        let Some(cp) = core::claude_pid(&mut self.rc) else {
            return (None, None);
        };
        let all = self.records(None);
        let id = |r: &Record| (r.pid.clone(), r.epoch.clone(), r.sid8.clone());
        let ended: Vec<_> = all.iter().filter(|r| !r.live).map(id).collect();
        let pid = cp.pid.to_string().into_bytes();
        let start = norm_ls(cp.lstart.as_ref());
        let mut mine: Vec<Record> = all
            .into_iter()
            .filter(|r| {
                r.live
                    && r.pid == pid
                    && ident::same_start_text(&start, &norm_ls(r.data.get("pid_lstart")))
                    && !ended.contains(&id(r))
            })
            .collect();
        mine.sort_by_key(|r| std::cmp::Reverse(time_of(&r.data)));
        (mine.into_iter().next(), Some(cp))
    }

    /// skills::ctx::resolve_sid: who the session is, by its record, with the passed id as a cross-check;
    /// a fresh `anon-` id without either. Sets the session.
    pub fn resolve_sid(&mut self, flag: Option<&PStr>) -> Identity {
        let given = flag.filter(|f| !args::unset_value(Some(&f.b)) && !args::placeholder_sid(f));
        let given = given.filter(|f| valid_sid(f)).cloned();
        let (rec, cp) = self.own_record();
        let rsid = rec
            .and_then(|r| str_at(&r.data, "session_id"))
            .filter(valid_sid);
        let (sid, source, degraded) = match (given, rsid) {
            (Some(g), Some(r)) if !util::eq(&g, &r) => (r, "record", Some("sid-mismatch")),
            (Some(g), Some(_)) => (g, "flag+record", None),
            (Some(g), None) => (g, "flag", None),
            (None, Some(r)) => (r, "record", None),
            (None, None) => {
                let id = format!("anon-{}", sutil::rand_hex(8));
                (PStr::ascii(&id), "token", Some("no-session-id"))
            }
        };
        self.set_sid(&sid);
        Identity {
            sid8: sid8(&sid),
            sid,
            source,
            degraded,
            pid: cp.as_ref().map(|c| c.pid),
            lstart: cp.and_then(|c| c.lstart),
        }
    }

    /// skills::ctx::lineage_of: the lineage link of a session, from the first read root that has one.
    pub fn lineage_of(&self, sid: &PStr) -> Option<Val> {
        let file = |r: &PStr| glue(&[r, &"/.sessions/", sid, &".lineage.json"]);
        let mut l = self.read_roots().into_iter().map(file);
        sutil::read_object(&l.find(sutil::exists)?)
    }

    /// skills::ctx::chain: the predecessors, nearest first, `max` hops at most (3 in Perl's callers).
    pub fn chain(&self, sid: &PStr, max: usize) -> Vec<Link> {
        let mut out: Vec<Link> = Vec::new();
        let mut cur = sid.clone();
        for _ in 0..max {
            let Some(l) = self.lineage_of(&cur) else {
                break;
            };
            let p = str_at(&l, "previous_session_id").filter(valid_sid);
            let new = |p: &PStr| !util::eq(p, sid) && !out.iter().any(|l| util::eq(&l.sid, p));
            let Some(p) = p.filter(new) else { break };
            let reason = str_at(&l, "lineage_reason").unwrap_or_else(|| PStr::ascii("none"));
            cur = p.clone();
            out.push(Link { sid: p, reason });
        }
        out
    }
}

/// A record's name in parts: pid, start, whether live, sid8.
type Named<'a> = (&'a [u8], &'a [u8], bool, &'a [u8]);

/// `<digits>-<digits>.<live|ended>-<sid8>.json`.
fn record_name(name: &[u8]) -> Option<Named<'_>> {
    let (pid, rest) = util::digits(name);
    let (epoch, rest) = util::digits(rest.strip_prefix(b"-")?);
    let (live, rest) = match rest.strip_prefix(b".live-") {
        Some(r) => (true, r),
        None => (false, rest.strip_prefix(b".ended-")?),
    };
    let s8 = rest.strip_suffix(b".json")?;
    let own = |c: &u8| c.is_ascii_digit() || c.is_ascii_lowercase();
    let ok = !pid.is_empty() && !epoch.is_empty() && !s8.is_empty() && s8.iter().all(own);
    ok.then_some((pid, epoch, live, s8))
}

/// `skills::util::iso_to_epoch($data->{ts}) // 0`.
pub fn time_of(data: &Val) -> i64 {
    str_at(data, "ts")
        .and_then(|t| iso_to_epoch(&t))
        .unwrap_or(0)
}

/// skills::ctx::_norm_ls: runs of white space as one space, none at the ends.
fn norm_ls(v: Option<&Val>) -> String {
    let p = v.and_then(util::scalar).unwrap_or_else(|| PStr::ascii(""));
    let t = String::from_utf8_lossy(&p.b).into_owned();
    let words: Vec<&str> = t.split_whitespace().collect();
    words.join(" ")
}

/// skills::ctx::sid8: the first 8 letters and digits, in small letters.
pub fn sid8(sid: &PStr) -> String {
    let own = sid.b.iter().filter(|c| c.is_ascii_alphanumeric());
    own.take(8)
        .map(|c| char::from(c.to_ascii_lowercase()))
        .collect()
}

/// skills::ctx::valid_sid.
pub fn valid_sid(v: &PStr) -> bool {
    SidForm::Ctx.valid(&v.b)
}

/// paths::follow: a recorded path, or, when it is missing under an old default root, the same path under
/// the new one where a copy of it is.
pub fn follow(moved: &[(PStr, PStr)], path: &PStr) -> PStr {
    if path.b.is_empty() || sutil::exists(path) || sutil::is_link(path) {
        return path.clone();
    }
    for (old, new) in moved {
        // the old folder as written, and through the real path of its parent
        let real = sutil::core_real_path(&fs::dirname(&old.b)).map(|r| {
            let b = fs::basename(&old.b);
            glue(&[&PStr::bytes(&r), &"/", &PStr { b, utf8: old.utf8 }])
        });
        for o in [Some(old.clone()), real].into_iter().flatten() {
            let Some(rest) = after(path, &glue(&[&o, &"/"])) else {
                continue;
            };
            let cand = glue(&[new, &"/", &rest]);
            if sutil::exists(&cand) {
                return cand;
            }
        }
    }
    path.clone()
}

/// What stands behind `head` in a string that starts with it.
pub fn after(s: &PStr, head: &PStr) -> Option<PStr> {
    let first = util::head(s, util::length(head));
    util::eq(&first, head).then(|| PStr {
        b: s.b[first.b.len()..].to_vec(),
        utf8: s.utf8,
    })
}
