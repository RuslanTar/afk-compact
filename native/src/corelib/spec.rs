//! spec: the spec literals of `<root>/assets/handoff-spec.json` (plugin/helper/lib/spec.pm). No
//! heading, marker or pattern of the spec is written in the code.
//!
//! Load it once per command and pass it on, where Perl keeps it in a file variable. The errors are
//! spec.pm's die texts without the newline.

use super::ctx::Ctx;
use super::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
use crate::rx::{Rx, RxErr};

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

    /// Whether a string key is a pattern that Perl may take and this helper does not run, or
    /// `secret_rules` has one, its deny names included. That is no damaged spec: what Perl does
    /// without a pattern is not its answer.
    pub fn unsupported(&self, key: &str) -> bool {
        if key == "secret_rules" {
            return crate::secrets::left_to_perl(&self.doc);
        }
        self.pattern(key).is_ok_and(|p| Rx::left_to_perl(&p))
    }

    /// spec::secret_rules, with its deny names (`secrets::rules_from_spec`).
    pub fn secret_rules(&self) -> Result<crate::secrets::Rules, String> {
        crate::secrets::rules_from_spec(&self.doc)
    }
}
