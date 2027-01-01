//! spec: the spec literals of `<root>/assets/handoff-spec.json` (plugin/helper/lib/spec.pm). No
//! heading, marker or pattern of the spec is written in the code.
//!
//! Load it once per command and pass it on, where Perl keeps it in a file variable. The errors are
//! spec.pm's die texts without the newline.

use super::ctx::Ctx;
use super::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
use crate::rx::{Flags, Rx, RxErr};

/// `^`, a text of printable ASCII and perhaps `$`: the lists of whole lines the spec and
/// canary-baseline.json hold (`copy_trailers`, `none_forms_compaction`). Such a text means the same
/// in Perl and in the whole translation.
fn is_line_form(p: &PStr) -> bool {
    let Some(mut b) = p.b.strip_prefix(b"^") else {
        return false;
    };
    b = b.strip_suffix(b"$").unwrap_or(b);
    let mut i = 0;
    while let Some(&c) = b.get(i) {
        let quoted = c == b'\\' && b.get(i + 1).is_some_and(u8::is_ascii_punctuation);
        let own = c == b' ' || c.is_ascii_alphanumeric() || b"/-'\",:;<>=_&%~!".contains(&c);
        if !quoted && !own {
            return false;
        }
        i += if quoted { 2 } else { 1 };
    }
    true
}

/// `qr/$p/` of a pattern the spec or canary-baseline.json holds: [`Rx::of_spec`], and the forms of
/// whole lines beside.
pub fn rx(p: &PStr) -> Result<Rx, RxErr> {
    if is_line_form(p) {
        Rx::new(p, Flags::default())
    } else {
        Rx::of_spec(p)
    }
}

/// Whether [`rx`] leaves one of a value's patterns to Perl.
pub fn left_to_perl(v: &Val) -> bool {
    match v {
        Val::Arr(l) => l.iter().any(left_to_perl),
        Val::Obj(kv) | Val::Map(kv) => match v.get("re") {
            Some(re) => left_to_perl(re),
            None => kv.iter().any(|(_, v)| left_to_perl(v)),
        },
        v => util::plain(v).is_some_and(|p| !is_line_form(&p) && Rx::left_to_perl(&p)),
    }
}

/// The decoded spec (always an object).
#[derive(Clone, Debug)]
pub struct Spec {
    doc: Val,
}

impl Spec {
    /// spec::load.
    pub fn load(ctx: &Ctx) -> Result<Spec, String> {
        let raw = fs::read_file(&ctx.asset_path("handoff-spec.json"), None)
            .ok_or("spec: assets/handoff-spec.json missing")?;
        let doc = jsonc::decode(&raw).map_err(|e| e.0)?;
        if !util::is_hash(&doc) {
            return Err("spec: not an object".into());
        }
        Ok(Spec { doc })
    }

    /// spec::get: a key's value, a JSON null included.
    pub fn get(&self, key: &str) -> Result<&Val, String> {
        self.doc
            .get(key)
            .ok_or_else(|| format!("spec: key {key} missing"))
    }

    /// spec::has.
    /// The whole document.
    pub fn doc(&self) -> &Val {
        &self.doc
    }

    pub fn has(&self, key: &str) -> bool {
        self.doc.get(key).is_some()
    }

    /// spec::list: a list key's items; none for a missing key or another type.
    pub fn list(&self, key: &str) -> &[Val] {
        match self.doc.get(key) {
            Some(Val::Arr(a)) => a,
            _ => &[],
        }
    }

    /// spec::re: a string key as a pattern. Not kept: a caller that asks twice keeps the answer.
    pub fn re(&self, key: &str) -> Result<Rx, String> {
        Rx::of_spec(&self.pattern(key)?).map_err(|e| match e {
            RxErr::Compile(_) => format!("spec: {key} does not compile"),
            e => format!("spec: {key}: {}", e.message()),
        })
    }

    fn pattern(&self, key: &str) -> Result<PStr, String> {
        match self.get(key)? {
            Val::Null => Ok(PStr::ascii("")),
            v => util::plain(v).ok_or_else(|| format!("spec: {key} is not a string")),
        }
    }

    /// Whether a key holds a pattern that Perl may take and this helper does not run: a string; a
    /// list's or an object's strings, or the `re` of its objects; `secret_rules` with its deny names. A
    /// dotted key goes into an object. That is no damaged spec: what Perl does without a pattern is
    /// not its answer.
    pub fn unsupported(&self, key: &str) -> bool {
        if key == "secret_rules" {
            return crate::secrets::left_to_perl(&self.doc);
        }
        let v = key.split('.').try_fold(&self.doc, |v, part| v.get(part));
        v.is_some_and(left_to_perl)
    }

    /// spec::deny_names and deny_except alone (`secrets::names_from_spec`).
    pub fn deny_names(&self) -> Result<crate::secrets::Rules, String> {
        crate::secrets::names_from_spec(&self.doc)
    }

    /// spec::secret_rules, with its deny names (`secrets::rules_from_spec`).
    pub fn secret_rules(&self) -> Result<crate::secrets::Rules, String> {
        crate::secrets::rules_from_spec(&self.doc)
    }
}
