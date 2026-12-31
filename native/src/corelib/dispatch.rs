//! dispatch: the dispatch records `<watch>/<sid>/dispatch/<nonce>.json`
//! (plugin/helper/lib/dispatch.pm): made exclusively, 0600 in a 0700 folder, every key always there
//! but `handoff_ht` and `model`; and its readers. `is_plus`, `of_actor`, `open_native`, `open_record`
//! and `is_main` come with the hooks.

use super::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs::{self, Died};
use crate::timefmt;

pub const TRIGGERS: [&str; 5] = ["manual", "auto", "plugin", "precompute", "unknown"];
pub const CHANNELS: [&str; 3] = ["mod-hook", "mod-self", "classic"];
pub const PREFS: [&str; 4] = ["prompt.context", "sessionstart", "prompt.submit", "none"];
/// `queue`: the queue lines. `native`: the compaction keeps Claude Code's own summary form;
/// `native-plus` (beside `native`, a main record only): one instruction is added to it.
pub const TAGS: [&str; 8] = [
    "midturn",
    "auto",
    "chain",
    "measured",
    "handoff",
    "queue",
    "native",
    "native-plus",
];

/// What a record is made of; the numbers are digits as they were given.
#[derive(Clone, Debug, Default)]
pub struct Dispatch<'a> {
    pub nonce: &'a [u8],
    pub sid: &'a [u8],
    /// `main`, `unknown` or an agent's id.
    pub actor: &'a [u8],
    pub trigger: &'a [u8],
    pub channel: &'a [u8],
    pub resume_pref: &'a [u8],
    pub midturn: bool,
    pub idle: Option<bool>,
    pub idle_gap_s: Option<&'a [u8]>,
    pub tags: Vec<&'a [u8]>,
    pub instructions_sha8: Option<&'a [u8]>,
    pub instructions_bytes: Option<&'a [u8]>,
    pub cc_version: Option<&'a [u8]>,
    pub cc_version_src: Option<&'a str>,
    pub load_id: Option<&'a [u8]>,
    pub pid: i64,
    pub pid_lstart: Option<&'a Val>,
    pub handoff_ht: Option<&'a [u8]>,
    pub model: Option<&'a [u8]>,
}

fn text(b: &[u8]) -> Val {
    Val::Str(PStr::bytes(b))
}

fn opt(b: Option<&[u8]>) -> Val {
    b.map_or(Val::Null, text)
}

/// `0 + $digits`.
fn count(b: Option<&[u8]>) -> Val {
    let digits = b.and_then(|b| std::str::from_utf8(b).ok());
    digits.map_or(Val::Null, |d| Val::Num(jsonc::perl_num_from_literal(d)))
}

impl Dispatch<'_> {
    /// dispatch::record: the record, dated now.
    pub fn record(&self) -> Val {
        let agent = !matches!(self.actor, b"main" | b"unknown");
        let mut kv = vec![
            ("v", Val::Num(Num::Iv(1))),
            ("nonce", text(self.nonce)),
            ("session_id", text(self.sid)),
            ("actor", text(self.actor)),
            ("agent_id", opt(agent.then_some(self.actor))),
            ("trigger", text(self.trigger)),
            ("channel", text(self.channel)),
            ("resume_pref", text(self.resume_pref)),
            ("midturn", Val::Bool(self.midturn)),
            ("idle", self.idle.map_or(Val::Null, Val::Bool)),
            ("idle_gap_s", count(self.idle_gap_s)),
            (
                "tags",
                Val::Arr(self.tags.iter().map(|t| text(t)).collect()),
            ),
            ("instructions_sha8", opt(self.instructions_sha8)),
            ("instructions_bytes", count(self.instructions_bytes)),
            ("cc_version", opt(self.cc_version)),
            ("cc_version_src", jsonc::opt_str(self.cc_version_src)),
            ("load_id", opt(self.load_id)),
            ("pid", Val::Num(Num::Iv(self.pid))),
            ("pid_lstart", self.pid_lstart.cloned().unwrap_or(Val::Null)),
            ("ts", jsonc::s(&timefmt::iso(timefmt::now(), false))),
        ];
        kv.extend(self.handoff_ht.map(|h| ("handoff_ht", text(h))));
        kv.extend(self.model.map(|m| ("model", text(m))));
        jsonc::obj(kv)
    }
}

/// dispatch::valid_model: a model id as the session gives it (`claude-sonnet-4-5[1m]`); any other
/// text is not recorded.
pub fn valid_model(m: &[u8]) -> bool {
    let (id, window) = m.split_at(m.iter().position(|&c| c == b'[').unwrap_or(m.len()));
    let window_ok = window.is_empty()
        || window
            .strip_prefix(b"[")
            .and_then(|w| w.strip_suffix(b"]"))
            .is_some_and(|w| (1..=8).contains(&w.len()) && w.iter().all(u8::is_ascii_alphanumeric));
    window_ok
        && id.len() <= 80
        && id.first().is_some_and(u8::is_ascii_alphanumeric)
        && id
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || b"._:/@-".contains(c))
}

/// dispatch::path.
pub fn path(watch: &[u8], sid: &[u8], nonce: &[u8]) -> Vec<u8> {
    util::join(&[watch, b"/", sid, b"/dispatch/", nonce, b".json"])
}

/// dispatch::read: the record, or None without one that is an object.
pub fn read(watch: Option<&[u8]>, sid: &[u8], nonce: Option<&[u8]>) -> Option<Val> {
    let nonce = nonce.filter(|n| super::nonce::valid(n))?;
    let raw = fs::read_file(&path(watch?, sid, nonce), None)?;
    jsonc::decode(&raw).ok().filter(util::is_hash)
}

/// A record with its time in epoch seconds (Perl's `_epoch`; 0 when `ts` is none).
#[derive(Clone, Debug, PartialEq)]
pub struct Dated {
    pub rec: Val,
    pub epoch: f64,
}

/// dispatch::all: the session's records, oldest first.
pub fn all(watch: &[u8], sid: &[u8]) -> Vec<Dated> {
    let mut out: Vec<Dated> = Vec::new();
    for f in util::list_dir(&util::join(&[watch, b"/", sid, b"/dispatch"])) {
        // `$` takes a final newline
        let name = f.strip_suffix(b"\n").unwrap_or(&f);
        let nonce = name.strip_suffix(b".json").filter(|n| n.len() == 8);
        if let Some(rec) = read(Some(watch), sid, nonce) {
            let epoch = util::epoch_of(rec.get("ts")).unwrap_or(0.0);
            out.push(Dated { rec, epoch });
        }
    }
    let nonce = |d: &Dated| {
        let n = d.rec.get("nonce").and_then(util::scalar);
        n.map_or(Vec::new(), |n| n.key_form().into_owned())
    };
    out.sort_by(|a, b| {
        a.epoch
            .total_cmp(&b.epoch)
            .then_with(|| nonce(a).cmp(&nonce(b)))
    });
    out
}

/// dispatch::is_native: the compaction kept Claude Code's own summary form.
pub fn is_native(rec: Option<&Val>) -> bool {
    let tags = rec.filter(|r| util::is_hash(r)).and_then(|r| r.get("tags"));
    let native = |t: &Val| util::scalar(t).is_some_and(|t| util::is(&t, "native"));
    matches!(tags, Some(Val::Arr(l)) if l.iter().any(native))
}

/// dispatch::is_mod: the mod started it (`/^mod-(hook|self)$/`, a final newline allowed).
pub fn is_mod(rec: Option<&Val>) -> bool {
    let c = rec.and_then(|r| r.get("channel")).and_then(util::scalar);
    c.is_some_and(|c| {
        let c = c.b.strip_suffix(b"\n").unwrap_or(&c.b);
        c == b"mod-hook" || c == b"mod-self"
    })
}

/// dispatch::write: false when the nonce has a record already.
pub fn write(watch: &[u8], sid: &[u8], nonce: &[u8], record: &Val) -> Result<bool, Died> {
    let own = util::join(&[watch, b"/", sid]);
    let dir = util::join(&[&own, b"/dispatch"]);
    fs::mkdir_p(&dir)?;
    util::set_mode(&fs::path(&dir), 0o700);
    util::set_mode(&fs::path(&own), 0o700);
    let mut line = jsonc::encode_bytes(record);
    line.push(b'\n');
    crate::lock::write_excl(&util::join(&[&dir, b"/", nonce, b".json"]), &line, 0o600)
}
