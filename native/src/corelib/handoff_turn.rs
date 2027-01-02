//! handoff_turn: the records of a handoff turn (plugin/helper/lib/handoff_turn.pm), files under
//! `<watch>/<sid>/handoff-turn/`, each made exclusively and never written again:
//!
//! - `<ht>.json`: the turn as `handoff-turn open` recorded it;
//! - `<ht>.stage`: the stage `begin` bound to it;
//! - `<ht>.published`: the handoff's path, which `publish` writes before the file is in place;
//! - `<ht>.superseded`: the nonce of a native compaction that ran during the turn;
//! - `<ht>.closed`: why the mod closed it.
//!
//! A path read from these files is bytes: it is printed as it is.

use super::bucket;
use super::ctx::Ctx;
use super::rc::RunCtx;
use super::{spelled, util};
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs::{self, Died};
use crate::rx::Hay;
use crate::timefmt;

/// %REASONS, sorted. `precompact`: the turn before a compaction; `idle`: the one before idling.
pub const REASONS: [&str; 6] = [
    "2-nonok",
    "cap",
    "continue-off",
    "idle",
    "precompact",
    "thrash",
];
pub const CLOSE_WHY: [&str; 2] = ["cancelled", "ended"];

/// handoff_turn::valid_ht: 8 lowercase hex digits.
pub fn valid_ht(ht: &[u8]) -> bool {
    ht.len() == 8 && ht.iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn file(sid_dir: &[u8], ht: &[u8], ext: &str) -> Vec<u8> {
    util::join(&[sid_dir, b"/handoff-turn/", ht, b".", ext.as_bytes()])
}

/// handoff_turn::_read_line: a file's text without the white space at its end; None when nothing
/// is left.
fn read_line(path: &[u8]) -> Option<Vec<u8>> {
    let raw = fs::read_file(path, Some(8192))?;
    let line = util::trim_end(&PStr::bytes(&raw)).b;
    (!line.is_empty()).then_some(line)
}

/// The path such a file holds, the stage's or the handoff's: the other helper's too (spelled.rs).
fn read_path(path: &[u8]) -> Option<Vec<u8>> {
    read_line(path).map(|p| spelled::own(&PStr::bytes(&p)).b)
}

/// A file made exclusively with one line; false when it is there already.
fn put(path: &[u8], line: &[u8]) -> Result<bool, Died> {
    crate::lock::write_excl(path, &util::join(&[line, b"\n"]), 0o600)
}

/// handoff_turn::open_ht: false when the ht is taken.
pub fn open_ht(
    sid_dir: &[u8],
    sid: &[u8],
    ht: &[u8],
    reason: &[u8],
    max_calls: Num,
    max_tokens: Num,
) -> Result<bool, Died> {
    let text = |b: &[u8]| Val::Str(PStr::bytes(b));
    let record = jsonc::obj(vec![
        ("v", Val::Num(Num::Iv(1))),
        ("ht", text(ht)),
        ("session_id", text(sid)),
        ("reason", text(reason)),
        ("max_calls", Val::Num(max_calls)),
        ("max_tokens", Val::Num(max_tokens)),
        ("opened_at", jsonc::s(&timefmt::iso(timefmt::now(), false))),
    ]);
    let dir = util::join(&[sid_dir, b"/handoff-turn"]);
    fs::mkdir_p(&dir)?;
    util::set_mode(&fs::path(&dir), 0o700);
    put(&file(sid_dir, ht, "json"), &jsonc::encode_bytes(&record))
}

/// Whether the ht has a record (handoff_turn::record: a JSON object).
pub fn has_record(sid_dir: &[u8], ht: &[u8]) -> bool {
    let raw = fs::read_file(&file(sid_dir, ht, "json"), None);
    raw.and_then(|r| jsonc::decode(&r).ok())
        .is_some_and(|j| util::is_hash(&j))
}

/// handoff_turn::record: the turn's record with `superseded_by` beside its own keys.
pub fn record(sid_dir: &[u8], ht: &[u8]) -> Option<Val> {
    if !valid_ht(ht) {
        return None;
    }
    let raw = fs::read_file(&file(sid_dir, ht, "json"), None)?;
    let Ok(Val::Map(mut kv)) = jsonc::decode(&raw) else {
        return None;
    };
    let by = read_line(&file(sid_dir, ht, "superseded"));
    kv.retain(|(k, _)| !util::is(k, "superseded_by"));
    let by = by.map_or(Val::Null, |b| Val::Str(PStr::bytes(&b)));
    kv.push((PStr::ascii("superseded_by"), by));
    Some(Val::Map(kv))
}

/// $OPEN_MAX_AGE_S: an older turn is not begin's to bind.
const OPEN_MAX_AGE_S: f64 = 3600.0;

/// handoff_turn::open_for_begin: the newest turn with a record that is neither published nor closed
/// and was opened at most an hour ago; begin binds it.
pub fn open_for_begin(sid_dir: &[u8]) -> Option<Val> {
    open_for_begin_at(sid_dir, timefmt::now())
}

/// `open_for_begin` at a time.
pub(super) fn open_for_begin_at(sid_dir: &[u8], now: f64) -> Option<Val> {
    let mut best: Option<(Val, f64)> = None;
    for f in util::list_dir(&util::join(&[sid_dir, b"/handoff-turn"])) {
        let Some(ht) = f.strip_suffix(b".json").filter(|h| valid_ht(h)) else {
            continue;
        };
        let there = |ext: &str| fs::path(&file(sid_dir, ht, ext)).exists();
        if there("published") || there("closed") {
            continue;
        }
        let Some(r) = record(sid_dir, ht) else {
            continue;
        };
        let Some(t) = util::epoch_of(r.get("opened_at")) else {
            continue;
        };
        if now - t > OPEN_MAX_AGE_S || t > now + 60.0 {
            continue;
        }
        if best.as_ref().is_none_or(|(_, b)| t > *b) {
            best = Some((r, t));
        }
    }
    best.map(|(r, _)| r)
}

fn checked(ht: &[u8]) -> Result<(), Died> {
    if valid_ht(ht) {
        return Ok(());
    }
    Err("handoff_turn: bad ht".to_string().into())
}

/// handoff_turn::bind_stage: the turn's stage, and whether it had one before (`resumed`: that one is
/// the answer, one handoff per turn).
pub fn bind_stage(sid_dir: &[u8], ht: &[u8], stage: &[u8]) -> Result<(Vec<u8>, bool), Died> {
    checked(ht)?;
    let f = file(sid_dir, ht, "stage");
    if put(&f, stage)? {
        return Ok((stage.to_vec(), false));
    }
    Ok((read_path(&f).unwrap_or_else(|| stage.to_vec()), true))
}

/// handoff_turn::mark_published: true and the path when this call claimed the turn, else false and
/// the path it was published as. The claim is made at its own place at once, as in Perl: one whose writing
/// failed stays, empty, and a second try is refused.
pub fn mark_published(sid_dir: &[u8], ht: &[u8], path: &[u8]) -> Result<(bool, Vec<u8>), Died> {
    checked(ht)?;
    let f = file(sid_dir, ht, "published");
    fs::mkdir_p(&fs::dirname(&f))?;
    let line = PStr::bytes(&util::join(&[path, b"\n"]));
    if crate::skills::sutil::write_excl(&PStr::bytes(&f), &line, 0o600)? {
        return Ok((true, path.to_vec()));
    }
    Ok((false, read_path(&f).unwrap_or_else(|| path.to_vec())))
}

/// handoff_turn::published_of.
pub fn published_of(sid_dir: &[u8], ht: &[u8]) -> Option<Vec<u8>> {
    valid_ht(ht).then(|| read_path(&file(sid_dir, ht, "published")))?
}

/// handoff_turn::close_ht, `why` one of CLOSE_WHY: false when it is closed already.
pub fn close_ht(sid_dir: &[u8], ht: &[u8], why: &[u8]) -> Result<bool, Died> {
    put(&file(sid_dir, ht, "closed"), why)
}

/// handoff_turn::supersede: false when a nonce is recorded already.
pub fn supersede(sid_dir: &[u8], ht: &[u8], nonce: &[u8]) -> Result<bool, Died> {
    put(&file(sid_dir, ht, "superseded"), nonce)
}

/// handoff_turn::stage_of.
pub fn stage_of(sid_dir: &[u8], ht: &[u8]) -> Option<Vec<u8>> {
    valid_ht(ht).then(|| read_path(&file(sid_dir, ht, "stage")))?
}

/// A stage's settings.json when it is a JSON object.
fn stage_meta(stage: &[u8]) -> Option<Val> {
    let raw = fs::read_file(&util::join(&[stage, b"/settings.json"]), Some(262_144))?;
    let mut m = jsonc::decode(&raw).ok().filter(util::is_hash)?;
    spelled::turn_stage(&mut m, spelled::To::Host);
    Some(m)
}

/// `[a-z0-9]+(?:-[a-z0-9]+)*`.
fn kebab(b: &[u8]) -> bool {
    b.split(|&c| c == b'-').all(|p| {
        !p.is_empty()
            && p.iter()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    })
}

/// handoff_turn::finish_command: the command that publishes a staged draft. The stage in single
/// quotes; the slug and the status as the stage's settings have them, else the bucket's name as a
/// slug and `in-progress`. None when the stage or the launcher's path cannot be quoted.
fn finish_command(ctx: &Ctx, stage: &[u8], meta: &Val) -> Option<Vec<u8>> {
    if stage.iter().any(|c| matches!(c, b'\'' | b'\n' | b'\r')) {
        return None;
    }
    let slug = util::plain_at(meta, "slug").filter(|s| kebab(&s.b));
    let slug = slug.map(|s| s.b).unwrap_or_else(|| {
        let name = match util::plain_at(meta, "bucket") {
            Some(b) => PStr {
                b: fs::basename(&b.b),
                utf8: b.utf8,
            },
            None => PStr::bytes(&fs::basename(&fs::dirname(&fs::dirname(stage)))),
        };
        match bucket::slug(&name) {
            s if s.is_empty() => b"handoff".to_vec(),
            s => s.into_bytes(),
        }
    });
    let known = |s: &PStr| matches!(s.b.as_slice(), b"in-progress" | b"blocked" | b"completed");
    let status = util::plain_at(meta, "status").filter(known);
    let status = status.map_or(b"in-progress".to_vec(), |s| s.b);
    ctx.store_cmd()?;
    Some(util::join(&[
        b"<store> publish --stage '",
        stage,
        b"' --slug ",
        &slug,
        b" --status ",
        &status,
    ]))
}

/// The last 4 KB of a regular file that is not a link.
fn tail_of(path: &[u8]) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let p = fs::path(path);
    let m = std::fs::symlink_metadata(&p).ok()?;
    if !m.is_file() {
        return None;
    }
    let mut f = std::fs::File::open(&p).ok()?;
    f.seek(SeekFrom::Start(m.len().saturating_sub(4096))).ok()?;
    let mut out = Vec::new();
    f.take(4096).read_to_end(&mut out).ok()?;
    Some(out)
}

/// handoff_turn::published_ok: the handoff publish claimed is in place: a regular file whose last
/// line that is not blank is a sentinel, with the nonce of the stage bound to this ht when that
/// stage has one. Without a readable spec the file alone counts, but a pattern that this helper
/// cannot run never passes a file (such a call is Perl's before it starts: rc.rs `spec_patterns`).
fn published_ok(rc: &RunCtx, sid_dir: &[u8], ht: &[u8], path: &[u8]) -> bool {
    let Some(tail) = tail_of(path) else {
        return false;
    };
    let mut lines = tail.split(|&c| c == b'\n').rev().map(PStr::bytes);
    let Some(last) = lines.find(util::has_nonspace) else {
        return false;
    };
    let last = util::text(last.b.strip_suffix(b"\r").unwrap_or(&last.b));
    let Ok(spec) = &rc.spec else {
        return true;
    };
    let Ok(re) = spec.re("sentinel_re") else {
        return !spec.unsupported("sentinel_re");
    };
    let Ok(Some(groups)) = re.captures_at(&Hay::new(&last), 0) else {
        return false;
    };
    let got = groups.get(1).copied().flatten().map(|(s, e)| PStr {
        b: last.b[s..e].to_vec(),
        utf8: last.utf8,
    });
    let meta = stage_of(sid_dir, ht).and_then(|s| stage_meta(&s));
    let want = meta.and_then(|m| util::plain_at(&m, "nonce"));
    want.is_none_or(|w| got.is_some_and(|g| util::eq(&g, &w)))
}

/// What an ht stands at, and what `handoff-state` tells of it.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    None,
    Published(Vec<u8>),
    /// publish claimed the ht, but its file is not in place.
    PublishFailed(Vec<u8>),
    Staged {
        stage: Vec<u8>,
        /// The stage's body has text.
        draft: bool,
        finish: Option<Vec<u8>>,
    },
    Superseded(Vec<u8>),
}

/// The turn's stage and the nonce that superseded it, read by `line` in Perl's order: `record`
/// reads `superseded` along with the record, before `stage_of` reads the stage. So where begin
/// binds a stage and the mod then writes `superseded`, both between the two reads, the answer is
/// the staged draft, never a supersession with nothing staged, which was at no moment so.
fn turn_lines(mut line: impl FnMut(&str) -> Option<Vec<u8>>) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    let superseded = line("superseded");
    (line("stage"), superseded)
}

/// handoff_turn::state. A staged draft comes before `superseded`: the next window still needs its
/// finish command.
pub fn state(rc: &RunCtx, sid_dir: &[u8], ht: &[u8]) -> State {
    if let Some(p) = read_path(&file(sid_dir, ht, "published")) {
        return if published_ok(rc, sid_dir, ht, &p) {
            State::Published(p)
        } else {
            State::PublishFailed(p)
        };
    }
    if !has_record(sid_dir, ht) {
        return State::None;
    }
    let (bound, superseded) = turn_lines(|ext| read_line(&file(sid_dir, ht, ext)));
    let bound = bound.map(|s| spelled::own(&PStr::bytes(&s)).b);
    if let Some(stage) = bound.filter(|s| fs::path(s).is_dir()) {
        let body = fs::read_file(&util::join(&[&stage, b"/body.md"]), Some(1 << 20));
        let meta = stage_meta(&stage).unwrap_or(Val::Map(Vec::new()));
        return State::Staged {
            draft: body.is_some_and(|b| util::has_nonspace(&PStr::bytes(&b))),
            finish: finish_command(&rc.ctx, &stage, &meta),
            stage,
        };
    }
    superseded.map_or(State::None, State::Superseded)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// begin binds a stage and the mod then writes `superseded`, both after the first of the two
    /// reads.
    #[test]
    fn a_stage_bound_between_the_reads_is_seen() {
        if crate::seams::env("STORE_NO_PERL").is_some_and(|v| v == "1") {
            eprintln!("skipped: STORE_NO_PERL=1");
            return;
        }
        let mut order = Vec::new();
        let read = |ext: &str| {
            order.push(ext.to_string());
            (order.len() > 1).then(|| ext.as_bytes().to_vec())
        };
        assert_eq!(turn_lines(read), (Some(b"stage".to_vec()), None));
        assert_eq!(
            perl_reads(),
            ["published", order[0].as_str(), order[1].as_str()]
        );
    }

    /// The files handoff_turn.pm's `state` reads a line of, for a turn that has a record alone.
    fn perl_reads() -> Vec<String> {
        let dir = crate::testkit::fresh_dir("turn-reads").unwrap();
        std::fs::create_dir(dir.join("handoff-turn")).unwrap();
        std::fs::write(dir.join("handoff-turn/89abcdef.json"), b"{}").unwrap();
        let script = "require \"$_.pm\" for qw(util jsonc handoff_turn); my $read = \\&handoff_turn::_read_line; \
            no warnings 'redefine'; *handoff_turn::_read_line = sub { print $_[0] =~ /(\\w+)\\z/, \"\\n\"; $read->(@_) }; \
            handoff_turn::state($ARGV[0], '89abcdef')";
        let o = std::process::Command::new("perl")
            .arg("-I")
            .arg(crate::testkit::repo_dir().join("plugin/helper/lib"))
            .args(["-we", script])
            .arg(&dir)
            .output()
            .unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let out = String::from_utf8(o.stdout).unwrap();
        out.lines().map(String::from).collect()
    }
}
