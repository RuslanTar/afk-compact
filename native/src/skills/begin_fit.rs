//! begin_fit: `begin`'s reply within 3 KB (plugin/helper/lib/skills/begin.pm `_fit`, `_json_lines`). What the
//! cuts are, their order and why each is counted: the comment above `_fit` there.

use super::stamps::{blen, json_encode};
use super::sutil::{glue, join};
use crate::corelib::gsd::Hash;
use crate::jsonc::{Num, PStr, Val};
use std::collections::BTreeSet;

/// $MAX_BYTES.
const MAX_BYTES: usize = 3072;

/// The lists the reply may shorten, by its keys.
const LISTS: [(&str, &[&str]); 4] = [
    ("newer_foreign", &["newer_foreign"]),
    ("tmp_candidates", &["tmp_candidates"]),
    ("porcelain", &["porcelain", "first"]),
    ("inflight_measured", &["inflight_measured", "tasks"]),
];

pub fn num(n: usize) -> Val {
    Val::Num(Num::Iv(n as i64))
}

fn dig<'a>(v: &'a mut Val, path: &[&str]) -> Option<&'a mut Val> {
    path.iter().try_fold(v, |v, k| match v {
        Val::Map(kv) => kv
            .iter_mut()
            .find(|(n, _)| crate::corelib::util::is(n, k))
            .map(|(_, v)| v),
        _ => None,
    })
}

fn list<'a>(out: &'a mut Val, key: &str) -> Option<&'a mut Vec<Val>> {
    let (_, path) = LISTS.iter().find(|(k, _)| *k == key)?;
    match dig(out, path)? {
        Val::Arr(l) => Some(l),
        _ => None,
    }
}

/// One cut, to be put back or made again.
enum Cut {
    Entry(&'static str, Val),
    Config(PStr, &'static str, Val),
    Gsd(Vec<(&'static str, Val)>),
}

struct Fit<'a> {
    out: Val,
    total: Vec<(&'static str, usize)>,
    config_cut: usize,
    gsd_cut: usize,
    unread: Vec<(PStr, Val)>,
    all: &'a PStr,
    done: Vec<Cut>,
}

/// What gives a cut when it is asked again and again.
enum Trim {
    Config(&'static str),
    Pop(&'static str, usize),
    Gsd,
    Foreign,
}

impl Fit<'_> {
    fn encode(&mut self) -> PStr {
        let mut cut = Vec::new();
        for (k, total) in self.total.clone() {
            let n = total.saturating_sub(list(&mut self.out, k).map_or(0, |l| l.len()));
            if n > 0 {
                cut.push((PStr::ascii(k), num(n)));
            }
        }
        for (k, n) in [("config", self.config_cut), ("gsd", self.gsd_cut)] {
            if n > 0 {
                cut.push((PStr::ascii(k), num(n)));
            }
        }
        let mut t = Vec::new();
        for (k, l) in [("cut", cut), ("unread", self.unread.clone())] {
            if !l.is_empty() {
                t.push((PStr::ascii(k), Val::Map(l)));
            }
        }
        if t.is_empty() {
            self.out.del("trimmed");
        } else {
            t.push((PStr::ascii("all"), Val::Str(self.all.clone())));
            self.out.set("trimmed", Val::Map(t));
        }
        json_encode(&self.out)
    }

    fn fits(&mut self) -> bool {
        blen(&self.encode()) <= MAX_BYTES
    }

    fn pop(&mut self, key: &'static str, floor: usize) -> bool {
        let Some(l) = list(&mut self.out, key).filter(|l| l.len() > floor) else {
            return false;
        };
        let e = l.pop().expect("longer than the floor");
        self.done.push(Cut::Entry(key, e));
        true
    }

    /// One field of every config entry; of `value`, the two roots' alone.
    fn drop_config(&mut self, field: &'static str) -> bool {
        let mut keys: Vec<PStr> = self
            .out
            .at("config")
            .entries()
            .iter()
            .map(|e| e.0.clone())
            .collect();
        keys.sort_by(|a, b| a.key_form().cmp(&b.key_form()));
        let mut did = false;
        for k in keys {
            let name = String::from_utf8_lossy(&k.b).into_owned();
            let c = self.out.hash("config").hash(&name);
            let root = matches!(name.as_str(), "handoff_root" | "disposable_root");
            if c.get(field).is_none() || (field == "value" && !root) {
                continue;
            }
            let v = c.del(field);
            self.config_cut += 1;
            self.done.push(Cut::Config(k, field, v));
            did = true;
        }
        did
    }

    fn drop_gsd(&mut self) -> bool {
        let Some(g) = dig(&mut self.out, &["gsd"]).filter(|g| g.is_hash()) else {
            return false;
        };
        let there = ["workstream", "state"]
            .into_iter()
            .filter(|k| g.get(k).is_some());
        let there: Vec<&'static str> = there.collect();
        if there.is_empty() {
            return false;
        }
        let l: Vec<_> = there.into_iter().map(|k| (k, g.del(k))).collect();
        self.gsd_cut += l.len();
        self.done.push(Cut::Gsd(l));
        true
    }

    /// The newest of newer_foreign alone, only when that brings the reply within its size.
    fn drop_foreign(&mut self) -> bool {
        let Some(l) = list(&mut self.out, "newer_foreign").filter(|l| l.len() > 1) else {
            return false;
        };
        let had = l.split_off(1);
        let fits = self.fits();
        if let Some(l) = list(&mut self.out, "newer_foreign") {
            l.extend(had);
        }
        fits && self.pop("newer_foreign", 1)
    }

    fn trim(&mut self, t: &Trim) -> bool {
        match t {
            Trim::Config(field) => self.drop_config(field),
            Trim::Pop(key, floor) => self.pop(key, *floor),
            Trim::Gsd => self.drop_gsd(),
            Trim::Foreign => self.drop_foreign(),
        }
    }

    fn put(&mut self, c: &Cut) {
        match c {
            Cut::Entry(key, e) => {
                if let Some(l) = list(&mut self.out, key) {
                    l.push(e.clone());
                }
            }
            Cut::Config(k, field, v) => {
                let k = String::from_utf8_lossy(&k.b).into_owned();
                self.out.hash("config").hash(&k).set(field, v.clone());
                self.config_cut -= 1;
            }
            Cut::Gsd(l) => {
                for (k, v) in l {
                    self.out.hash("gsd").set(k, v.clone());
                }
                self.gsd_cut -= l.len();
            }
        }
    }

    fn cut_again(&mut self, c: &Cut) {
        match c {
            Cut::Entry(key, _) => {
                if let Some(l) = list(&mut self.out, key) {
                    l.pop();
                }
            }
            Cut::Config(k, field, _) => {
                let k = String::from_utf8_lossy(&k.b).into_owned();
                self.out.hash("config").hash(&k).del(field);
                self.config_cut += 1;
            }
            Cut::Gsd(l) => {
                for (k, _) in l {
                    self.out.hash("gsd").del(k);
                }
                self.gsd_cut += l.len();
            }
        }
    }
}

/// The group a cut is stuck with, once one of it does not fit back.
fn group(c: &Cut) -> String {
    match c {
        Cut::Entry(k, _) => (*k).to_string(),
        Cut::Config(k, f, _) => format!("config.{}.{f}", String::from_utf8_lossy(&k.b)),
        Cut::Gsd(_) => "gsd".to_string(),
    }
}

/// skills::begin::_fit: `found`, how many entries of a list begin found; `all`, the file that holds them;
/// `unread`, what begin did not read.
pub fn fit(out: Val, found: &[(&str, usize)], all: &PStr, unread: &[(&str, usize)]) -> PStr {
    let unread = unread.iter().filter(|(_, n)| *n > 0);
    let mut f = Fit {
        out,
        total: Vec::new(),
        config_cut: 0,
        gsd_cut: 0,
        unread: unread.map(|(k, n)| (PStr::ascii(k), num(*n))).collect(),
        all,
        done: Vec::new(),
    };
    for (k, _) in LISTS {
        let here = list(&mut f.out, k).map_or(0, |l| l.len());
        let more = found.iter().find(|(n, _)| *n == k).map_or(0, |(_, n)| *n);
        f.total.push((k, here.max(more)));
    }
    let trims = [
        Trim::Config("source"),
        Trim::Config("value"),
        Trim::Pop("tmp_candidates", 3),
        Trim::Pop("porcelain", 5),
        Trim::Pop("inflight_measured", 3),
        Trim::Gsd,
        Trim::Pop("tmp_candidates", 0),
        Trim::Pop("porcelain", 0),
        Trim::Foreign,
    ];
    for t in &trims {
        while !f.fits() && f.trim(t) {}
        if f.fits() {
            break;
        }
    }
    if f.fits() {
        let mut stuck = BTreeSet::new();
        for c in std::mem::take(&mut f.done).iter().rev() {
            if stuck.contains(&group(c)) {
                continue;
            }
            f.put(c);
            if !f.fits() {
                f.cut_again(c);
                stuck.insert(group(c));
            }
        }
    }
    f.encode()
}

/// skills::begin::_json_lines: every key of an object and every entry of a list on a line of its own.
pub fn json_lines(v: &Val, ind: &str) -> PStr {
    let inner = format!("{ind} ");
    match v {
        Val::Map(kv) if !kv.is_empty() => {
            let mut kv: Vec<&(PStr, Val)> = kv.iter().collect();
            kv.sort_by(|a, b| a.0.key_form().cmp(&b.0.key_form()));
            let line = |(k, v): &&(PStr, Val)| {
                let k = json_encode(&Val::Str(k.clone()));
                glue(&[&inner, &k, &":", &json_lines(v, &inner)])
            };
            let l: Vec<PStr> = kv.iter().map(line).collect();
            glue(&[&"{\n", &join(",\n", &l), &"\n", &ind, &"}"])
        }
        Val::Arr(l) if !l.is_empty() => {
            let l: Vec<PStr> = l.iter().map(|v| glue(&[&inner, &json_encode(v)])).collect();
            glue(&[&"[\n", &join(",\n", &l), &"\n", &ind, &"]"])
        }
        v => json_encode(v),
    }
}
