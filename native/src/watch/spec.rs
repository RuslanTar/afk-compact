//! watch/spec: the spec-literals block (plugin/assets/handoff-spec.json) as the watcher reads it
//! (plugin/helper/lib/watch/spec.pm), and the watcher's patterns.
//!
//! The watcher holds every string as its UTF-8 bytes, the patterns of the spec too ([`Reading::Watch`]
//! in rx.rs), and matches them on bytes. A shipped pattern is compiled so. Any other one is taken only
//! where the list of rx/listed.rs says it means the same in Perl; one that is not there is Perl's, and
//! the caller must hand the call over before anything is written ([`left_to_perl`]).
//!
//! [`Reading::Watch`]: crate::rx::Reading::Watch

use super::ctx::Ctx;
use super::io;
use super::spec_lists;
use crate::corelib::rc::RunCtx;
use crate::corelib::settings_rules::{Extra, ExtraClass};
use crate::corelib::util;
use crate::jsonc::{PStr, Val};
use crate::rx::{Flags, Groups, Hay, Rx, RxErr};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether a match ended without an answer (an engine's limit), which Perl has not, or a pattern was asked
/// for that only Perl can match.
static GAVE_UP: AtomicBool = AtomicBool::new(false);

/// Whether a pattern gave up since the last call: what was read with it must not be written.
pub fn gave_up() -> bool {
    GAVE_UP.swap(false, Ordering::Relaxed)
}

/// A pattern over the watcher's bytes. A match that ends without an answer reads as none and is
/// remembered ([`gave_up`]).
pub struct Re(Rx);

impl Re {
    /// A pattern of the code, or one made of the spec's: ASCII, or bytes.
    pub fn new(src: &[u8], flags: &str) -> Result<Re, RxErr> {
        Rx::new(&PStr::bytes(src), Flags::parse(flags)?).map(Re)
    }

    /// The leftmost match at `pos` or later.
    pub fn at(&self, h: &Hay, pos: usize) -> Option<Groups> {
        self.0.captures_at(h, pos).unwrap_or_else(|_| {
            GAVE_UP.store(true, Ordering::Relaxed);
            None
        })
    }

    /// `/\G$re/`: a match that starts at `pos`, and where it ends.
    pub fn starts(&self, h: &Hay, pos: usize) -> Option<usize> {
        self.at(h, pos)
            .and_then(|g| g[0])
            .filter(|(from, _)| *from == pos)
            .map(|(_, to)| to)
    }

    /// `while ($s =~ /$re/g)`.
    pub fn all(&self, h: &Hay) -> Vec<Groups> {
        self.0.all(h).unwrap_or_else(|_| {
            GAVE_UP.store(true, Ordering::Relaxed);
            Vec::new()
        })
    }

    pub fn is(&self, s: &[u8]) -> bool {
        self.find(s).is_some()
    }

    /// The first match in a text of its own.
    pub fn find(&self, s: &[u8]) -> Option<Groups> {
        self.at(&Hay::new(&PStr::bytes(s)), 0)
    }

    /// The first match's text of a group.
    pub fn group<'a>(&self, s: &'a [u8], i: usize) -> Option<&'a [u8]> {
        let (from, to) = self.find(s)?.get(i).copied().flatten()?;
        Some(&s[from..to])
    }

    /// `s/$re//`.
    pub fn cut<'a>(&self, s: &'a [u8]) -> std::borrow::Cow<'a, [u8]> {
        match self.find(s).and_then(|g| g[0]) {
            Some((from, to)) if from < to => [&s[..from], &s[to..]].concat().into(),
            _ => s.into(),
        }
    }

    /// `s/$re//g`.
    pub fn cut_all(&self, s: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(s.len());
        let mut at = 0;
        for (from, to) in self
            .all(&Hay::new(&PStr::bytes(s)))
            .iter()
            .filter_map(|g| g[0])
        {
            out.extend(&s[at..from]);
            at = to;
        }
        out.extend(&s[at..]);
        out
    }
}

/// A pattern of the code, compiled on first use: `static NAME: Lit = Lit::new(|| lit("flags", r"..."));`.
pub type Lit = std::sync::LazyLock<Re>;

/// The pattern of a [`Lit`].
pub fn lit(flags: &str, src: &str) -> Re {
    Re::new(src.as_bytes(), flags).expect("a pattern of the code compiles")
}

/// A pattern that only Perl can match.
struct ForPerl;

/// watch::spec::compile of a value: `m` is Perl's modifier. None: Perl refuses it too, or it is no text.
fn take(v: Option<&Val>, m: bool) -> Result<Option<Re>, ForPerl> {
    let src = match v.and_then(util::plain) {
        Some(p) if !p.b.is_empty() => p.b,
        _ => return Ok(None),
    };
    // the shipped list holds a pattern as the core reads it: ASCII as bytes, any other as characters
    let core = PStr {
        utf8: !src.is_ascii(),
        b: src,
    };
    match Rx::of_spec(&core) {
        // a changed one: its anchors would mean another thing under /m
        Ok(rx) if rx.kind.0 == "plain" => {
            if m && core.b.contains(&b'^') {
                Err(ForPerl)
            } else {
                Ok(Some(Re(rx)))
            }
        }
        Ok(_) => Re::new(&core.b, if m { "m" } else { "" })
            .map(Some)
            .map_err(|_| ForPerl),
        Err(RxErr::Compile(_)) => Ok(None),
        Err(_) => Err(ForPerl),
    }
}

/// The first item of a list, else the value: how watch::spec::regex reads a key.
fn first(v: Option<&Val>) -> Option<&Val> {
    match v {
        Some(Val::Arr(l)) => l.first(),
        v => v,
    }
}

/// The spec's keys whose patterns the watcher matches with, and those that hold named classes.
const PATTERNS: [&str; 9] = [
    "instr_marker_re",
    "marker_re",
    "marker_scopeless_re",
    "sentinel_re",
    "time_re",
    "time_legacy_re",
    "fold_line_re",
    "inflight_compact_row_re",
    "more_compaction_re",
];
const CLASSES: [&str; 2] = ["clutter_classes", "outward_classes"];

/// The keys of a spec (in either codec's form) whose patterns only Perl can match: a hook call that
/// reaches the watcher with one of them is Perl's, and must go there before anything is written.
pub fn left_to_perl(spec: &Val) -> Vec<&'static str> {
    let perl = |v: Option<&Val>, m| take(v, m).is_err();
    let mut out: Vec<&'static str> = PATTERNS
        .into_iter()
        .filter(|k| perl(first(spec.get(k)), false))
        .collect();
    if perl(spec.get("protected_branch_re"), false) {
        out.push("protected_branch_re");
    }
    if perl(
        first(spec.get("carry").and_then(|c| c.get("tag_re"))),
        false,
    ) {
        out.push("carry.tag_re");
    }
    for k in CLASSES {
        if pairs(spec.get(k))
            .iter()
            .any(|(_, re)| perl(Some(re), true))
        {
            out.push(k);
        }
    }
    out
}

/// The named classes of a value: `{id: re}`, `[{id|class|name|rule, re|regex|pattern}]` or `[[id, re]]`.
fn pairs(v: Option<&Val>) -> Vec<(Val, Val)> {
    let one = |e: &Val, keys: &[&str]| {
        let mut l = keys.iter().filter_map(|k| e.get(k));
        l.find(|v| !matches!(v, Val::Null)).cloned()
    };
    match v {
        Some(Val::Map(kv) | Val::Obj(kv)) => {
            let mut kv: Vec<_> = kv.iter().collect();
            kv.sort_by(|a, b| a.0.key_form().cmp(&b.0.key_form()));
            kv.into_iter()
                .map(|(k, v)| (Val::Str(k.clone()), v.clone()))
                .collect()
        }
        Some(Val::Arr(l)) => l
            .iter()
            .filter_map(|e| match e {
                Val::Arr(p) if p.len() >= 2 => Some((p[0].clone(), p[1].clone())),
                Val::Map(_) | Val::Obj(_) => Some((
                    one(e, &["id", "class", "name", "rule"])?,
                    one(e, &["re", "regex", "pattern"])?,
                )),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// A class's id and pattern.
pub type Class = (Vec<u8>, Re);

/// The decoded block, in the watcher's form.
pub struct Spec {
    doc: Val,
    /// Take every pattern the translation takes, not the listed ones alone ([`Spec::translated`]).
    whole: bool,
}

impl Spec {
    /// watch::ctx::load_spec: an empty one when the file is missing or damaged.
    pub fn load(ctx: &Ctx) -> Spec {
        let path = util::join(&[&ctx.plugin_root, b"/assets/handoff-spec.json"]);
        Spec::of(io::read_json_file(&path).unwrap_or(Val::Null))
    }

    /// The spec this call was routed by ([`left_to_perl`] has read it), never the file as it is by now: an
    /// update under a running hook may have put another there. Where core has none, the file as Perl reads
    /// it.
    pub fn of_run(rc: &RunCtx, ctx: &Ctx) -> Spec {
        match &rc.spec {
            Ok(s) => Spec::of(s.doc().clone()),
            Err(_) => Spec::load(ctx),
        }
    }

    /// Of a decoded value; one that is no object is an empty spec.
    pub fn of(doc: Val) -> Spec {
        let doc = match io::plain(doc) {
            doc @ Val::Map(_) => doc,
            _ => Val::Map(Vec::new()),
        };
        Spec { doc, whole: false }
    }

    /// For the test calls alone (testcall.rs): the watcher's cases have a small spec of their own, whose
    /// patterns are not the shipped ones.
    pub fn translated(doc: Val) -> Spec {
        Spec {
            whole: true,
            ..Spec::of(doc)
        }
    }

    fn take(&self, v: Option<&Val>, m: bool) -> Option<Re> {
        if self.whole {
            let src = v.and_then(util::plain).filter(|p| !p.b.is_empty())?;
            return Re::new(&src.b, if m { "m" } else { "" }).ok();
        }
        take(v, m).unwrap_or_else(|ForPerl| {
            // never a rule less: what is read without it must not be kept
            GAVE_UP.store(true, Ordering::Relaxed);
            None
        })
    }

    /// watch::spec::compile of a key's value without modifiers; one that only Perl takes has sent the
    /// call there before ([`left_to_perl`]).
    pub fn pattern(&self, key: &str) -> Option<Re> {
        self.take(self.get(key), false)
    }

    pub fn get(&self, key: &str) -> Option<&Val> {
        self.doc.get(key)
    }

    /// watch::spec::list as texts; None for an item that is a list, an object or null, which no text
    /// holds.
    pub fn list(&self, key: &str) -> Vec<Option<Vec<u8>>> {
        let l = spec_lists::list(&self.doc, key);
        l.iter().map(|v| util::plain(v).map(|p| p.b)).collect()
    }

    /// watch::spec::classes, compiled with `/m`.
    pub fn classes(&self, key: &str) -> Vec<Class> {
        pairs(self.get(key))
            .iter()
            .filter_map(|(id, re)| {
                let re = self.take(Some(re), true)?;
                Some((util::plain(id)?.b, re))
            })
            .collect()
    }

    /// watch::spec::regex.
    pub fn regex(&self, key: &str) -> Option<Re> {
        self.take(first(self.get(key)), false)
    }

    /// The source of a pattern that compiles, to stand in a longer one.
    pub fn source(&self, key: &str) -> Option<Vec<u8>> {
        let v = first(self.get(key));
        self.take(v, false)?;
        util::plain(v?).map(|p| p.b)
    }

    /// watch::spec::ok_verdicts: the verdicts that count as ok.
    pub fn ok_verdicts(&self) -> BTreeSet<Vec<u8>> {
        self.verdicts("ok_verdicts", &["ok", "ok-trailer", "ok-unclosed"])
    }

    /// watch::spec::healthy_verdicts: those nothing warns about, `native` too.
    pub fn healthy_verdicts(&self) -> BTreeSet<Vec<u8>> {
        let own = ["ok", "ok-trailer", "ok-unclosed", "native"];
        self.verdicts("healthy_verdicts", &own)
    }

    fn verdicts(&self, key: &str, fallback: &[&str]) -> BTreeSet<Vec<u8>> {
        let word = |b: &Vec<u8>| {
            (1..=32).contains(&b.len())
                && b[0].is_ascii_lowercase()
                && b.iter()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
        };
        let own: BTreeSet<Vec<u8>> = match self.get(key) {
            Some(Val::Arr(l)) => l
                .iter()
                .filter_map(|v| util::plain(v).map(|p| p.b))
                .filter(word)
                .collect(),
            _ => BTreeSet::new(),
        };
        if own.is_empty() {
            return fallback.iter().map(|w| w.as_bytes().to_vec()).collect();
        }
        own
    }

    /// watch::spec::alert_text.
    pub fn alert_text(&self, rule: &str) -> Option<Vec<u8>> {
        let t = self.get("alert_texts").filter(|t| util::is_hash(t))?;
        util::plain_at(t, rule).map(|p| p.b)
    }

    /// watch::spec::secret_classes: a secret rule's id and its class (upper case), the user's rules
    /// (`RunCtx::extra`) among them.
    pub fn secret_classes(&self, extra: &Extra) -> BTreeMap<Vec<u8>, Vec<u8>> {
        let v = self.get("secret_rules");
        let inner = v
            .filter(|v| util::is_hash(v))
            .and_then(|v| v.get("rules"))
            .filter(|r| matches!(r, Val::Arr(_)));
        let mut out = BTreeMap::new();
        if let Some(Val::Arr(l)) = inner.or(v) {
            for e in l.iter().filter(|e| util::is_hash(e)) {
                if !matches!(e.get("id"), None | Some(Val::Null)) {
                    let class = io::word_at(e, "class").to_ascii_uppercase();
                    out.insert(io::word_at(e, "id"), class);
                }
            }
        }
        for r in &extra.rules {
            let class: &[u8] = match r.class {
                ExtraClass::Hard => b"HARD",
                ExtraClass::Warn => b"WARN",
            };
            out.insert(r.id().b, class.to_vec());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::repo_dir;

    fn shipped() -> Val {
        let raw = std::fs::read(repo_dir().join("plugin/assets/handoff-spec.json")).unwrap();
        io::decode(&raw).unwrap()
    }

    /// Every pattern the watcher asks for is there and runs, as bytes too.
    #[test]
    fn the_shipped_spec_is_ours() {
        assert_eq!(left_to_perl(&shipped()), Vec::<&str>::new());
        let s = Spec::of(shipped());
        for k in PATTERNS {
            assert!(s.regex(k).is_some(), "{k}");
        }
        assert_eq!(s.classes("outward_classes").len(), 11);
        assert_eq!(s.classes("clutter_classes").len(), 7);
        let marker = s.regex("instr_marker_re").unwrap();
        let line = "x \u{27ea}afk-compact v1 n=0123abcd s=main\u{27eb}";
        let own = line.replace("afk-compact", &brand());
        assert_eq!(marker.group(own.as_bytes(), 1), Some(&b"0123abcd"[..]));
    }

    fn brand() -> String {
        let raw = std::fs::read(repo_dir().join("plugin/.claude-plugin/plugin.json")).unwrap();
        let v = io::decode(&raw).unwrap();
        String::from_utf8(io::word_at(&v, "name")).unwrap()
    }

    #[test]
    fn a_changed_spec() {
        let doc = br#"{"time_re":"\\d+","fold_line_re":["(a|b)c","x"],"marker_re":"(","sentinel_re":"",
            "clutter_classes":[{"id":"a","re":"^x"},{"name":"b","regex":"xy+"},["c","z"],{"id":"d"},7],
            "ok_verdicts":["ok","NO",null,["x"]],"healthy_verdicts":["NO"]}"#;
        let doc = io::decode(doc).unwrap();
        assert_eq!(left_to_perl(&doc), ["time_re", "clutter_classes"]);
        let s = Spec::of(doc);
        assert!(s.regex("fold_line_re").unwrap().is(b"-bc-"));
        assert!(s.regex("marker_re").is_none() && s.regex("sentinel_re").is_none());
        let ids: Vec<_> = s
            .classes("clutter_classes")
            .into_iter()
            .map(|c| c.0)
            .collect();
        assert_eq!(ids, [b"b", b"c"]);
        assert_eq!(s.ok_verdicts().len(), 1);
        assert_eq!(s.healthy_verdicts().len(), 4);
    }
}
