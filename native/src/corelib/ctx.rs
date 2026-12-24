//! ctx: the plugin's facts for this process (plugin/helper/lib/ctx.pm): its root, its name and
//! version from `<root>/.claude-plugin/plugin.json`, and the userConfig defaults. No plugin name is
//! written in the code.
//!
//! A value the callers pass on, where Perl keeps package globals. Two differences:
//! - with no name in the manifest the name is `plugin`. Perl first takes the launcher's file name
//!   from the environment (STORE_LAUNCHER), which no launcher sets, so its answer is `plugin` too;
//! - a name that is a JSON list or object (Perl prints a memory address) is no name.

use super::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;

/// The launcher folder, as ctx.pm's $LAUNCHER_DIR.
pub const LAUNCHER_DIR: &str = "scripts";

/// The plugin this process belongs to.
#[derive(Clone, Debug)]
pub struct Ctx {
    pub root: Vec<u8>,
    /// ctx::brand: never empty.
    pub brand: PStr,
    /// ctx::version as the manifest has it (it need not be a string); `0.0.0` without one.
    pub version: Val,
    manifest: Val,
}

impl Ctx {
    /// ctx::init for a plugin root. A manifest that is missing, no JSON or no object counts as
    /// empty.
    pub fn load(root: &[u8]) -> Ctx {
        let file = util::join(&[root, b"/.claude-plugin/plugin.json"]);
        let manifest = fs::read_file(&file, None)
            .and_then(|raw| jsonc::decode(&raw).ok())
            .filter(util::is_hash)
            .unwrap_or(Val::Map(Vec::new()));
        let brand = manifest
            .get("name")
            .and_then(util::scalar)
            .filter(|b| !b.b.is_empty())
            .unwrap_or_else(|| PStr::ascii("plugin"));
        let version = match manifest.get("version") {
            None | Some(Val::Null) => jsonc::s("0.0.0"),
            Some(v) => v.clone(),
        };
        Ctx {
            root: root.to_vec(),
            brand,
            version,
            manifest,
        }
    }

    /// The running helper's plugin (main.rs `plugin_root`); None when no root can be found.
    pub fn of_process() -> Option<Ctx> {
        let root = crate::plugin_root()?;
        Some(Ctx::load(&fs::os_text(root.as_os_str())))
    }

    /// ctx::launcher: `<root>/scripts/<name>-store`.
    pub fn launcher(&self) -> PStr {
        util::cat(&[
            &PStr::bytes(&self.root),
            &PStr::ascii(&format!("/{LAUNCHER_DIR}/")),
            &self.brand,
            &PStr::ascii("-store"),
        ])
    }

    /// ctx::store_cmd: the word that starts every helper command the plugin writes; None when no
    /// quoting can hold the launcher's path.
    pub fn store_cmd(&self) -> Option<PStr> {
        store_word(&self.launcher())
    }

    /// ctx::asset_path: `<root>/assets/<name>`.
    pub fn asset_path(&self, name: &str) -> Vec<u8> {
        util::join(&[&self.root, b"/assets/", name.as_bytes()])
    }

    /// ctx::user_config()->{key}, when it is an object.
    pub fn user_config(&self, key: &str) -> Option<&Val> {
        self.manifest
            .get("userConfig")
            .filter(|c| util::is_hash(c))
            .and_then(|c| c.get(key))
            .filter(|c| util::is_hash(c))
    }

    /// The default the manifest gives a key; None when it has none (a JSON null is a default).
    pub fn default_of(&self, key: &str) -> Option<&Val> {
        self.user_config(key).and_then(|c| c.get("default"))
    }
}

/// ctx::store_word: a path as one shell word: double quotes; single quotes when it holds `"`,
/// `$`, a backquote or `\`; None when it holds `'` as well.
pub fn store_word(p: &PStr) -> Option<PStr> {
    let quoted = |q: &str| util::cat(&[&PStr::ascii(q), p, &PStr::ascii(q)]);
    if !p.b.iter().any(|c| matches!(c, b'"' | b'$' | b'`' | b'\\')) {
        return Some(quoted("\""));
    }
    (!p.b.contains(&b'\'')).then(|| quoted("'"))
}
