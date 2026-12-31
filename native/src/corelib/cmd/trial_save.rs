//! `trial-save --sid S` with one JSON object on stdin (plugin/helper/cmd/trial-save.pl, whose header has
//! the object and the files): a moment's record under the trial's folder and, for a finished arm, its
//! reply with every secret replaced. A trial that is not on writes nothing.

use crate::args::{self, Stop};
use crate::corelib::gsd::{Hash, cat};
use crate::corelib::rc::RunCtx;
use crate::corelib::trial_config::{self as trial, Trial, line};
use crate::corelib::trial_facts::OLD_EXT;
use crate::corelib::trial_save::{self as save, NATIVE_EXT, Old, REPLY_MAX};
use crate::corelib::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs;
use crate::{lock, sha, timefmt};
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

fn say(kv: Vec<(&str, Val)>) -> Result<i32, Stop> {
    args::out(&jsonc::encode(&jsonc::map(kv)));
    Ok(0)
}

/// Nothing was written, and why.
fn none(why: &PStr) -> Result<i32, Stop> {
    let why = Val::Str(why.clone());
    say(vec![("written", Val::Bool(false)), ("why", why)])
}

/// _reply: an arm's reply when it holds something.
fn reply_of(a: &Val) -> Option<PStr> {
    let r = Some(a).filter(|a| util::is_hash(a))?.at("reply").plain()?;
    let r = if r.utf8 { r } else { util::text(&r.b) };
    Some(r).filter(|r| !r.b.is_empty())
}

/// The moment's file; false when it is there.
fn record(p: &PStr, rec: &Val) -> Result<bool, Stop> {
    let mut text = save::pretty(rec, "").b;
    text.push(b'\n');
    Ok(lock::write_excl(&p.b, &text, 0o600)?)
}

fn run(argv: &[OsString]) -> i32 {
    args::main(|| {
        let argv = args::bytes_of(argv);
        let opt = super::parse("trial-save", None, &argv)?;
        let mut rc = args::init_sid("trial-save", &opt, None)?;
        let sid = PStr::bytes(rc.sid().unwrap_or(b""));
        let raw = super::read_stdin(4 * REPLY_MAX + 1);
        if raw.len() > 4 * REPLY_MAX {
            return Err(Stop::die("usage: stdin is too large"));
        }
        let given = jsonc::decode_str(&util::text(&raw)).ok();
        let given = given.filter(util::is_hash);
        let given = given.ok_or_else(|| Stop::die("usage: stdin is not a JSON object"))?;
        let kind = given.at("kind").plain().unwrap_or_else(|| PStr::ascii(""));
        let kinds: [&[u8]; 4] = [b"moment", b"skip", b"late", b"failed"];
        if !kinds.contains(&line(&kind.b)) {
            return Err(Stop::die("usage: kind is moment, skip, late or failed"));
        }
        let id = given.at("moment_id").plain();
        let own = &sid.b[..sid.b.len().min(8)];
        let id = id.filter(|id| save::valid_moment_id(&id.b) && &id.b[..8] == own);
        let id = id.ok_or_else(|| Stop::die("usage: bad moment_id"))?;
        let cfg = match trial::load(&rc.ctx) {
            Trial::On(cfg) => cfg,
            other => {
                return none(&match other.told() {
                    (state, Some(why)) => cat!(state, ":", why),
                    (state, None) => PStr::ascii(state),
                });
            }
        };
        let mut m = save::moment_meta(given.at("moment"));
        Hash::set(&mut m, "session_id", Val::Str(sid));
        // the time before the replies are scanned and saved
        let written_at = jsonc::s(&timefmt::iso(timefmt::now(), false));
        Hash::set(&mut m, "v", Val::Num(Num::Iv(1)));
        Hash::set(&mut m, "moment_id", Val::Str(id.clone()));
        let is = |k: &str| util::is(&kind, k);
        if is("skip") || is("failed") {
            return no_shadow(&rc, &given, &id, m, is("failed"), written_at);
        }
        // shadows: only in the account's own config, outside the skip-list
        if trial::owner_skip(&rc, &cfg).is_some() {
            return none(&PStr::ascii("not-owner-config"));
        }
        let text = |k: &str| given.at(k).plain().filter(|t| !t.b.is_empty());
        let (Some(name), Some(ticket)) = (text("repo"), text("ticket")) else {
            return Err(Stop::die("usage: bad repo or ticket"));
        };
        let place = Place {
            repo: trial::bucket(&name),
            ticket: trial::bucket(&ticket),
        };
        if trial::skipped_repo(&cfg, &place.repo, &name) {
            return none(&PStr::ascii("repo-skipped"));
        }
        // a name that is one safe path part is recorded as it was given
        let named = |k: &str, bucket: &PStr| match given.at(k) {
            v if v.plain().is_some_and(|p| p.b == bucket.b) => v.clone(),
            _ => Val::Str(bucket.clone()),
        };
        Hash::set(&mut m, "repo", named("repo", &place.repo));
        Hash::set(&mut m, "ticket", named("ticket", &place.ticket));
        let arm = given.at("arm").text();
        let suffix = if is("late") {
            cat!(".late-", arm)
        } else {
            PStr::ascii("")
        };
        let to = save::record_path(&rc.ctx, &id, &suffix);
        if fs::path(&to.b).exists() {
            return none(&PStr::ascii("exists"));
        }
        let which = match line(&arm.b) {
            _ if !is("late") => vec!["old", "native"],
            b"old" => vec!["old"],
            b"native" => vec!["native"],
            _ => return Err(Stop::die("usage: arm is old or native")),
        };
        let stem = cat!(
            timefmt::file_stamp(timefmt::now()),
            "_",
            PStr::bytes(own_of(&id)),
            "_"
        );
        let mut out = vec![];
        for arm in which {
            let meta = shadow(&mut rc, arm, given.at(arm), &place, &stem, &m)?;
            let told = ["status", "path"].map(|k| (k, meta.at(k).clone()));
            out.push((arm, jsonc::map(told.to_vec())));
            Hash::set(&mut m, arm, meta);
        }
        Hash::set(&mut m, "written_at", written_at);
        let made = record(&to, &m)?;
        out.push(("written", Val::Bool(made)));
        out.push(("record", if made { Val::Str(to) } else { Val::Null }));
        say(out)
    })
}

/// A moment id's first part, which is the session's.
fn own_of(id: &PStr) -> &[u8] {
    &id.b[..8]
}

/// The bucket the shadows go to.
struct Place {
    repo: PStr,
    ticket: PStr,
}

/// `skip` and `failed`: one row with no reply and no shadow.
fn no_shadow(
    rc: &RunCtx,
    given: &Val,
    id: &PStr,
    mut rec: Val,
    failed: bool,
    written_at: Val,
) -> Result<i32, Stop> {
    let status = rec.at("status").text();
    if failed && !util::is(&status, "save-failed") {
        return none(&PStr::ascii("bad-failed"));
    }
    if !failed && !save::skipped(&status.b) {
        return none(&PStr::ascii("bad-skip"));
    }
    if failed {
        for arm in ["old", "native"] {
            let meta = save::arm_meta(given.at(arm), arm == "old");
            Hash::set(&mut rec, arm, meta);
        }
    }
    Hash::set(&mut rec, "written_at", written_at);
    let p = save::record_path(&rc.ctx, id, &PStr::ascii(""));
    if !record(&p, &rec)? {
        return none(&PStr::ascii("exists"));
    }
    say(vec![("written", Val::Bool(true)), ("record", Val::Str(p))])
}

/// One arm: its fields, and its reply saved when it is finished and the secret scan ran.
fn shadow(
    rc: &mut RunCtx,
    arm: &str,
    given: &Val,
    to: &Place,
    stem: &PStr,
    moment: &Val,
) -> Result<Val, Stop> {
    let old = arm == "old";
    let mut meta = save::arm_meta(given, old);
    let Some(reply) = reply_of(given).filter(|_| meta.at("status").is("ok")) else {
        return Ok(meta);
    };
    let word = |s: &str| jsonc::s(s);
    if util::length(&reply) > REPLY_MAX {
        Hash::set(&mut meta, "status", word("rejected"));
        return Ok(meta);
    }
    let (slug, body) = if old {
        match save::old_reply(&rc.ctx, &reply, &to.repo, &to.ticket) {
            Old::BadReuse => {
                Hash::set(&mut meta, "status", word("bad-reuse"));
                return Ok(meta);
            }
            Old::Reuse(path) => {
                let name = PStr {
                    b: fs::basename(&path.b),
                    utf8: path.utf8,
                };
                Hash::set(&mut meta, "status", word("reuse"));
                Hash::set(&mut meta, "reused_of", Val::Str(name));
                return Ok(meta);
            }
            Old::File { slug, body } => (slug, body),
        }
    } else {
        let kind = moment.at("kind").text().b;
        let kind = Some(line(&kind)).filter(|k| save::kind(k));
        (kind.unwrap_or(b"moment").to_vec(), reply.clone())
    };
    let Some((red, ids)) = save::scan_redact(rc, &body) else {
        Hash::set(&mut meta, "status", word("no-scan"));
        return Ok(meta);
    };
    let (slug, ext) = if old {
        (save::clean_slug(rc, &slug), OLD_EXT)
    } else {
        (PStr::bytes(&slug), NATIVE_EXT)
    };
    let folder = cat!(trial::dir(&rc.ctx), "/", arm, "/", to.repo, "/", to.ticket);
    let path = save::write_shadow(&folder, &cat!(stem, slug), ext, &red)?;
    Hash::set(&mut meta, "path", Val::Str(path));
    Hash::set(&mut meta, "sha256", word(&sha::hex256(&red.b)));
    Hash::set(&mut meta, "bytes", Val::Num(Num::Iv(red.b.len() as i64)));
    Hash::set(&mut meta, "redacted", Val::Arr(ids));
    if old {
        Hash::set(&mut meta, "framed", Val::Bool(save::framed(&reply)));
    } else {
        let sum = sha::hex256(&save::native_body(&red).b);
        Hash::set(&mut meta, "body_sha256", word(&sum));
    }
    Ok(meta)
}
