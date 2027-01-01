//! reconcile_state: `<watch>/<sid>/reconcile.json`, what the reconciler has read so far, and the
//! reading of what is new (plugin/helper/lib/reconcile.pm _load, _save, _new_lines, _ingest_classic,
//! _ingest_rolls, _ingest_bounds). reconcile.pm's header says what the file holds.
//!
//! Rows are kept as they are in the file, so a key another version wrote stays. A hash's keys are held
//! as their characters' UTF-8 (`PStr::key_form`).

use super::transcript_rows::{self as rows, IdlePrefixes};
use super::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::{self, OsKind, fs};
use crate::watch::io::{self, set};
use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Seek, SeekFrom};

/// reconcile.pm's $STATE.
const FILE: &[u8] = b"/reconcile.json";
/// reconcile.pm's $READ_MAX: the bytes read from one file in one run.
pub const READ_MAX: u64 = 32 * 1024 * 1024;
/// reconcile.pm's @OWN_ROWS.
pub const OWN_ROWS: [&str; 6] = [
    "copy_late",
    "compaction_unresolved",
    "precompute_not_reused",
    "order_anomaly",
    "resume_undelivered",
    "idle_mismatch",
];

/// A hash of the state.
pub type Hash = BTreeMap<Vec<u8>, Val>;

#[derive(Clone, Debug, Default)]
pub struct State {
    /// `{ino, off}` of the classic stream and of the rollup file.
    pub classic: Val2,
    pub rolls: Val2,
    /// `{path, ino, off}` of the main transcript.
    pub main: Val2,
    /// `{ino, off}` by a subagent transcript's path.
    pub subs: Hash,
    /// The paths this run looked up in `subs`, by their key. Perl looks up a path's bytes and reads back
    /// their text, which is another key when it is not ASCII: such a file is read from its start again.
    paths: BTreeMap<Vec<u8>, Vec<u8>>,
    /// The copy's path under the root by id6 and by `n:<nonce>`; empty for another text's copy.
    pub copied: Hash,
    /// The rows this session has, `<ev>:<nonce, uuid or id6>`.
    pub logged: Hash,
    pub done: Hash,
    /// The copy a mismatch row names.
    pub mism: Hash,
    pub fill: Hash,
    /// The nonces that have a compaction_boundary row.
    pub cbn: Hash,
    pub subc: Hash,
    /// The saved main compactions whose sweep had no time, by id6: `{nonce, stem, transcript, bucket}`. Perl
    /// keeps the key and does not know it. Written only while there is one.
    pub unswept: Hash,
    /// PreCompact times.
    pub pre: Vec<Val>,
    pub rolls_l: Vec<Val>,
    pub bounds: Vec<Val>,
    pub sbounds: Vec<Val>,
    rest: Vec<(PStr, Val)>,
}

/// How far a file was read: `{ino, off}` (a hash, kept as it is in the file).
#[derive(Clone, Debug)]
pub struct Val2(pub Val);

impl Default for Val2 {
    fn default() -> Val2 {
        Val2(Val::Map(Vec::new()))
    }
}

/// The number 1.
pub fn one() -> Val {
    Val::Num(Num::Iv(1))
}

/// An epoch as Perl keeps it: a whole one an integer.
pub fn epoch(e: f64) -> Val {
    Val::Num(jsonc::nv_add_zero(e))
}

/// `defined $v->{key}`.
pub fn has(v: &Val, key: &str) -> bool {
    !matches!(v.get(key), None | Some(Val::Null))
}

/// `$v->{key}` as Perl prints it; None for undef.
pub fn text(v: &Val, key: &str) -> Option<PStr> {
    text_of(v.get(key)?)
}

/// `"$v"`; None for undef. A list or a hash is its address in Perl: there, and equal to nothing.
pub fn text_of(v: &Val) -> Option<PStr> {
    match v {
        Val::Arr(_) => Some(PStr::ascii("ARRAY(0x0)")),
        Val::Obj(_) | Val::Map(_) => Some(PStr::ascii("HASH(0x0)")),
        v => util::scalar(v),
    }
}

/// `$a eq $b`: no address equals another.
pub fn same(a: &PStr, b: &PStr) -> bool {
    util::eq(a, b) && !matches!(a.b.as_slice(), b"ARRAY(0x0)" | b"HASH(0x0)")
}

/// Perl's die for a row that is no hash (`$_->{x}` under strict): the run ends there, its stashes and its
/// state as they were. An undef row becomes an empty hash, which `State::load` does.
pub fn rows(l: &[Val]) -> Result<(), String> {
    if l.iter().all(util::is_hash) {
        return Ok(());
    }
    Err("a row of reconcile.json is no hash".into())
}

/// `text` as a key of a [`Hash`].
pub fn key(v: &Val, name: &str) -> Option<Vec<u8>> {
    text(v, name).map(|p| p.key_form().into_owned())
}

/// `($v->{key} // '') eq word`.
pub fn is(v: &Val, name: &str, word: &str) -> bool {
    text(v, name).map_or(word.is_empty(), |p| util::is(&p, word))
}

pub fn number(v: &Val, key: &str) -> f64 {
    match v.get(key) {
        // an address
        Some(Val::Arr(_) | Val::Obj(_) | Val::Map(_)) => 1e14,
        v => util::number_of(v),
    }
}

fn nkey(nonce: &[u8]) -> Vec<u8> {
    util::join(&[b"n:", nonce])
}

/// `1` in a hash, true.
pub fn on(h: &Hash, k: &[u8]) -> bool {
    util::truthy(h.get(k))
}

/// `!$h{k}++`: whether the key was not set before; it is counted.
pub fn first(h: &mut Hash, k: Vec<u8>) -> bool {
    let n = util::number_of(h.get(&k));
    let was = on(h, &k);
    h.insert(k, epoch(n + 1.0));
    !was
}

/// `/_[0-9a-z]{8}-a/`: a subagent copy's name that names its agent.
pub fn names_agent(base: &[u8]) -> bool {
    let word = |c: &u8| c.is_ascii_digit() || c.is_ascii_lowercase();
    base.windows(11)
        .any(|w| w[0] == b'_' && w[1..9].iter().all(word) && &w[9..] == b"-a")
}

/// Windows: two spellings of one path (W-PATH-1, W-PATH-3), so a file the other spelling was read by goes
/// on where that ended. Never on unix, where a path is its bytes.
pub fn same_windows_path(a: &[u8], b: &[u8]) -> bool {
    let os = OsKind::HOST;
    os == OsKind::Windows && plat::same_path(a, b, os) == Some(true)
}

impl State {
    /// reconcile::_load.
    pub fn load(sid_dir: &[u8]) -> State {
        let raw = fs::read_file(&util::join(&[sid_dir, FILE]), None);
        let j = raw.and_then(|r| jsonc::decode(&r).ok());
        let mut st = State::default();
        let Some(Val::Map(kv)) = j.filter(|j| number(j, "v") == 1.0) else {
            return st;
        };
        for (k, v) in kv {
            let map = |to: &mut Val2, v: Val| {
                if util::is_hash(&v) {
                    to.0 = v;
                }
            };
            let hash = |to: &mut Hash, v: Val| {
                if let Val::Map(kv) = v {
                    *to = kv
                        .into_iter()
                        .map(|(k, v)| (k.key_form().into_owned(), v))
                        .collect();
                }
            };
            let list = |to: &mut Vec<Val>, v: Val| {
                if let Val::Arr(a) = v {
                    let row = |v| match v {
                        Val::Null => Val::Map(Vec::new()),
                        v => v,
                    };
                    *to = a.into_iter().map(row).collect();
                }
            };
            match k.b.as_slice() {
                b"v" => {}
                b"classic" => map(&mut st.classic, v),
                b"rolls" => map(&mut st.rolls, v),
                b"main" => map(&mut st.main, v),
                b"subs" => hash(&mut st.subs, v),
                b"copied" => hash(&mut st.copied, v),
                b"logged" => hash(&mut st.logged, v),
                b"done" => hash(&mut st.done, v),
                b"mism" => hash(&mut st.mism, v),
                b"fill" => hash(&mut st.fill, v),
                b"cbn" => hash(&mut st.cbn, v),
                b"subc" => hash(&mut st.subc, v),
                b"unswept" => hash(&mut st.unswept, v),
                b"pre" => {
                    if let Val::Arr(a) = v {
                        st.pre = a;
                    }
                }
                b"rolls_l" => list(&mut st.rolls_l, v),
                b"bounds" => list(&mut st.bounds, v),
                b"sbounds" => list(&mut st.sbounds, v),
                _ => st.rest.push((k, v)),
            }
        }
        st
    }

    /// How far a subagent's transcript was read.
    /// Err: something else is there, which ends Perl's run.
    pub fn sub_at(&mut self, path: &[u8]) -> Result<&mut Val, String> {
        let mut k = PStr::bytes(path).key_form().into_owned();
        match self.subs.keys().find(|k| same_windows_path(k, path)) {
            Some(own) => k = own.clone(),
            None => {
                self.paths.insert(k.clone(), path.to_vec());
            }
        }
        let at = self.subs.entry(k).or_insert(Val::Null);
        if !util::is_hash(at) {
            if util::truthy(Some(at)) {
                return Err("a place in reconcile.json is no hash".into());
            }
            *at = Val::Map(Vec::new());
        }
        Ok(at)
    }

    /// reconcile::_save. A file that cannot be written is left as it was.
    pub fn save(self, sid_dir: &[u8]) {
        let hash = |h: Hash| {
            let k = |b: Vec<u8>| PStr {
                utf8: !b.is_ascii(),
                b,
            };
            Val::Map(h.into_iter().map(|(b, v)| (k(b), v)).collect())
        };
        let paths = self.paths;
        let subs = self.subs.into_iter().map(|(b, v)| {
            let k = match paths.get(&b) {
                Some(path) => PStr::bytes(path),
                None => PStr {
                    utf8: !b.is_ascii(),
                    b,
                },
            };
            (k, v)
        });
        let subs = Val::Map(subs.collect());
        let mut kv = self.rest;
        for (name, v) in [
            ("v", one()),
            ("classic", self.classic.0),
            ("rolls", self.rolls.0),
            ("main", self.main.0),
            ("subs", subs),
            ("copied", hash(self.copied)),
            ("logged", hash(self.logged)),
            ("done", hash(self.done)),
            ("mism", hash(self.mism)),
            ("fill", hash(self.fill)),
            ("cbn", hash(self.cbn)),
            ("subc", hash(self.subc)),
            ("pre", Val::Arr(self.pre)),
            ("rolls_l", Val::Arr(self.rolls_l)),
            ("bounds", Val::Arr(self.bounds)),
            ("sbounds", Val::Arr(self.sbounds)),
        ] {
            kv.push((PStr::ascii(name), v));
        }
        if !self.unswept.is_empty() {
            kv.push((PStr::ascii("unswept"), hash(self.unswept)));
        }
        let mut line = jsonc::encode_bytes(&Val::Map(kv));
        line.push(b'\n');
        let _ = util::write_atomic(&util::join(&[sid_dir, FILE]), &line, 0o600);
    }
}

/// The whole lines that are new in a file, and whether it was read to its end.
struct New {
    data: Vec<u8>,
    to_end: bool,
}

impl New {
    fn lines(&self) -> Vec<&[u8]> {
        util::split(&self.data, b'\n')
    }
}

/// reconcile::_new_lines: past `at.off`; a new inode or a shorter file starts again at 0.
fn new_lines(path: &[u8], at: &mut Val, max: u64) -> New {
    new_lines_with(path, at, max, || {})
}

/// `new_lines`; `between` runs after the look at the file and before it is opened (the unit test).
fn new_lines_with(path: &[u8], at: &mut Val, max: u64, between: impl FnOnce()) -> New {
    let none = |to_end| New {
        data: Vec::new(),
        to_end,
    };
    let meta = std::fs::metadata(fs::path(path)).ok();
    let meta = meta.filter(|m| m.is_file() && !path.is_empty());
    let Some(meta) = meta else {
        return none(true); // no such file: nothing to read
    };
    // from here on the file was there: whatever fails now, it was not read to its end
    let Some((size, ino)) = fs::size_and_id(path, &meta) else {
        return none(false);
    };
    between();
    if !is(at, "ino", &ino) || number(at, "off") > size as f64 {
        set(at, "ino", jsonc::s(&ino));
        set(at, "off", Val::Num(Num::Iv(0)));
    }
    let off = number(at, "off") as u64;
    if off >= size {
        return none(true);
    }
    let Ok(mut f) = std::fs::File::open(fs::path(path)) else {
        return none(false);
    };
    let _ = f.seek(SeekFrom::Start(off));
    let to_end = size - off <= max;
    let mut data = Vec::new();
    // what came before an error counts
    let _ = f.take((size - off).min(max)).read_to_end(&mut data);
    let Some(nl) = data.iter().rposition(|c| *c == b'\n') else {
        if !to_end {
            // one line longer than a whole read: step over it
            set(at, "off", epoch((off + data.len() as u64) as f64));
        }
        return none(to_end);
    };
    data.truncate(nl + 1);
    set(at, "off", epoch((off + data.len() as u64) as f64));
    New { data, to_end }
}

fn object(line: &[u8]) -> Option<Val> {
    jsonc::decode(line).ok().filter(util::is_hash)
}

impl State {
    /// reconcile::_ingest_classic.
    pub fn ingest_classic(&mut self, path: Option<&[u8]>, max: u64) {
        let Some(path) = path else { return };
        let new = new_lines(path, &mut self.classic.0, max);
        let wanted = |ev: &[u8]| {
            matches!(
                ev,
                b"copy"
                    | b"precompact"
                    | b"precompact_shaped"
                    | b"precompact_marker_orphan"
                    | b"precompact_fallback"
            ) || OWN_ROWS.iter().any(|o| o.as_bytes() == ev)
        };
        for l in new.lines() {
            if !io::has_ev(l, wanted) {
                continue;
            }
            let Some(r) = object(l) else { continue };
            let ev = key(&r, "ev").unwrap_or_default();
            if ev == b"copy" {
                self.ingest_copy(&r);
            } else if ev.starts_with(b"precompact") {
                self.pre.extend(util::epoch_of(r.get("ts")).map(epoch));
            } else {
                let id = ["nonce", "uuid", "id6"].iter().find_map(|k| key(&r, k));
                let k = util::join(&[&ev, b":", &id.unwrap_or_default()]);
                self.logged.insert(k, one());
            }
        }
    }

    fn ingest_copy(&mut self, r: &Val) {
        let result = key(r, "result").unwrap_or_default();
        if result.starts_with(b"failed") {
            return;
        }
        // the copy's path under <root>, empty for a mismatch: that copy holds another body
        let mism = result == b"mismatch";
        let path = r.get("rel_path").filter(|p| **p != Val::Null);
        let rel = path.filter(|_| !mism).cloned().unwrap_or(jsonc::s(""));
        let (id6, nonce) = (key(r, "id6"), key(r, "nonce"));
        if let Some(id6) = &id6 {
            self.copied.insert(id6.clone(), rel.clone());
        }
        if let Some(n) = &nonce {
            self.copied.insert(nkey(n), rel.clone());
        }
        // a subagent copy that names no agent can be filled later, its PostCompact pending or not
        let word = util::scalar(&rel).map_or_else(Vec::new, |p| p.b);
        if let Some(id6) = id6
            .as_ref()
            .filter(|_| util::plain_at(r, "id6").is_some())
            .filter(|_| is(r, "slot", "subagents") && !word.is_empty())
            .filter(|i| !names_agent(&fs::basename(&word)) && !on(&self.fill, i))
            && let Some(e) = util::epoch_of(r.get("ts"))
        {
            let mut c = vec![("e", epoch(e))];
            if util::plain_at(r, "nonce").is_some() {
                c.extend(r.get("nonce").map(|n| ("nonce", n.clone())));
            }
            self.subc.insert(id6.clone(), jsonc::map(c));
        }
        // the copy a mismatch row names: a stash still beside it is settled once
        if let Some(p) = path.filter(|p| mism && util::plain(p).is_some()) {
            if let Some(id6) = id6 {
                self.mism.insert(id6, p.clone());
            }
            if let Some(n) = nonce {
                self.mism.insert(nkey(&n), p.clone());
            }
        }
    }

    /// reconcile::_ingest_rolls.
    pub fn ingest_rolls(&mut self, path: &[u8], max: u64) {
        let new = new_lines(path, &mut self.rolls.0, max);
        for l in new.lines() {
            let Some(r) = object(l) else { continue };
            let ev = key(&r, "ev").unwrap_or_else(|| b"compaction".to_vec());
            // the sizes appended for a nonce are no rollup row of their own
            if ev == b"compaction_boundary" {
                if let Some(n) = key(&r, "nonce") {
                    self.cbn.insert(n, one());
                }
                continue;
            }
            if ev != b"compaction" {
                continue;
            }
            let get = |k: &str| r.get(k).cloned().unwrap_or(Val::Null);
            let pc = util::truthy(r.get("precomputed"));
            self.rolls_l.push(jsonc::map(vec![
                ("id6", get("id6")),
                ("nonce", get("nonce")),
                ("e", epoch(util::epoch_of(r.get("ts")).unwrap_or(0.0))),
                ("actor", get("actor")),
                ("pc", Val::Num(Num::Iv(i64::from(pc)))),
                ("join", get("join")),
            ]));
        }
    }
}

/// What a summary row of a subagent's transcript gives: its marker's nonce and its body's sha256.
pub struct Summary {
    pub nonce: Val,
    pub sha256: String,
}

/// reconcile::_ingest_bounds: the boundary rows of one transcript into `list`, each uuid once. True when
/// the file was read to its end. `agent`: a subagent's file; `summary` reads its summary rows.
pub fn ingest_bounds(
    at: &mut Val,
    path: &[u8],
    max: u64,
    list: &mut Vec<Val>,
    agent: Option<&PStr>,
    idle: &mut dyn FnMut() -> IdlePrefixes,
    summary: &mut dyn FnMut(&PStr) -> Summary,
) -> bool {
    let new = new_lines(path, at, max);
    let mut prefixes = None;
    let uuid = |b: &Val| key(b, "u").unwrap_or_default();
    let mut seen: HashSet<Vec<u8>> = list.iter().map(uuid).collect();
    for l in new.lines() {
        // the first system row after a main boundary that starts as a native idle notice does marks
        // that compaction
        if agent.is_none()
            && let Some(last) = list.last_mut().filter(|b| !has(b, "ni"))
            && rows::may_be_system(l)
            && let Some(k) = prefixes.get_or_insert_with(&mut *idle).notice(l)
        {
            set(last, "ni", jsonc::s(k));
            continue;
        }
        // a subagent's summary row: the newest boundary of that agent that has none yet
        if let Some(agent) = agent
            && let Some(text) = rows::summary_text(l)
        {
            let s = summary(&text);
            let own = |b: &&mut Val| self::text(b, "a").is_some_and(|a| util::eq(&a, agent));
            if let Some(b) = list
                .iter_mut()
                .rev()
                .find(own)
                .filter(|b| !util::truthy(b.get("s")))
            {
                set(b, "s", one());
                set(b, "n", s.nonce);
                set(b, "h", jsonc::s(&s.sha256));
            }
            continue;
        }
        let Some(b) = rows::boundary(l) else { continue };
        let u = util::scalar(&b.uuid).map(|u| u.key_form().into_owned());
        if u.is_some_and(|u| !seen.insert(u)) {
            continue;
        }
        let mut row = vec![
            ("u", b.uuid),
            ("e", epoch(b.epoch)),
            ("pc", Val::Num(Num::Iv(i64::from(b.precomputed)))),
            ("pre", b.pre),
            ("post", b.post),
            ("ms", b.duration_ms),
            ("v", b.version),
            ("by", Val::Null),
        ];
        row.extend(agent.map(|a| ("a", Val::Str(a.clone()))));
        list.push(jsonc::map(row));
    }
    new.to_end
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file that goes between the look at it and its opening was not read to its end; one that never was
    /// has nothing to read.
    #[test]
    fn a_file_that_goes_is_not_read_to_its_end() {
        let dir = crate::testkit::fresh_dir("rec-gone").unwrap();
        let file = dir.join("t.jsonl");
        let path = fs::os_text(file.as_os_str());
        let mut at = Val::Map(Vec::new());
        assert!(new_lines(&path, &mut at, 100).to_end, "never there");
        std::fs::write(&file, b"{}\n").unwrap();
        let gone = new_lines_with(&path, &mut at, 100, || std::fs::remove_file(&file).unwrap());
        assert!(!gone.to_end && gone.data.is_empty(), "gone");
        std::fs::write(&file, b"{}\n").unwrap();
        let mut at = Val::Map(Vec::new());
        let new = new_lines(&path, &mut at, 100);
        assert!(new.to_end && new.data == b"{}\n", "there");
        let _ = std::fs::remove_dir_all(dir);
    }
}
