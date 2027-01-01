//! settings, where the values come from (plugin/helper/lib/settings.pm): the settings folder, the
//! consent rule (whose settings file may grant consent), how the plugin copy was loaded, and the
//! plugin's saved options. settings_read.rs resolves the values.
//!
//! On Windows there is no account home until RW pins a source (`plat::fs::account_home`), so the
//! consent keys take their safe values there; a path is absolute by W-PATH-3's rule.

use super::ctx::Ctx;
use super::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::{self, OsKind, fs};

/// The file at a staged plugin copy's root that makes $HOME/.claude the consent folder in test
/// mode (settings.pm $TEST_CONSENT_MARK). No shipped plugin holds it.
pub const TEST_CONSENT_MARK: &str = ".test-consent-home";

/// settings::config_dir: CLAUDE_CONFIG_DIR with `~` expanded, else ~/.claude. `0` counts as not
/// given (Perl's truth test).
pub fn config_dir() -> Vec<u8> {
    let p = match util::env("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty() && d != b"0") {
        Some(d) => fs::expand_tilde(&d),
        None => util::join(&[&fs::home(), b"/.claude"]),
    };
    plat::output_form(&p, OsKind::HOST)
}

/// settings::consent_dir: the folder whose settings.json may grant consent: the account's
/// ~/.claude, by the user database and never by HOME; on a test stage with the mark,
/// $HOME/.claude. None: no account home, so nothing grants consent.
pub fn consent_dir(ctx: &Ctx) -> Option<Vec<u8>> {
    let mark = util::join(&[&ctx.root, b"/", TEST_CONSENT_MARK.as_bytes()]);
    let home = if crate::seams::test_mode() && fs::path(&mark).is_file() {
        fs::home()
    } else {
        fs::account_home()?
    };
    Some(util::join(&[&home, b"/.claude"]))
}

/// settings::config_dir_foreign: the settings folder `cd` is not the consent folder, nor is its
/// settings.json that folder's own file: the consent keys take their safe values.
pub fn config_dir_foreign(cd: &[u8], consent: Option<&[u8]>) -> bool {
    let Some(home) = consent else { return true };
    if !other_folder(cd, home) {
        return false;
    }
    let file = |d: &[u8]| util::join(&[d, b"/settings.json"]);
    !same_settings_file(&file(cd), &file(home))
}

/// settings::config_dir_other: two folders, by path, real path, or device and inode.
fn other_folder(cd: &[u8], home: &[u8]) -> bool {
    if fs::clean_path(cd, None) == fs::clean_path(home, None) {
        return false;
    }
    let real = (fs::real_path(cd), fs::real_path(home));
    if matches!(&real, (Some(a), Some(b)) if a == b) {
        return false;
    }
    !same_inode(cd, home)
}

fn same_inode(a: &[u8], b: &[u8]) -> bool {
    matches!((fs::dev_ino(a), fs::dev_ino(b)), (Some(x), Some(y)) if x == y)
}

/// settings::same_settings_file: both name one existing regular file: the same real path, or the
/// same device and inode. Equal bytes are not enough.
pub fn same_settings_file(a: &[u8], b: &[u8]) -> bool {
    let (pa, pb) = (fs::path(a), fs::path(b));
    if !pa.is_file() || !pb.is_file() {
        return false;
    }
    let real = (std::fs::canonicalize(pa), std::fs::canonicalize(pb));
    matches!(&real, (Ok(x), Ok(y)) if x == y) || same_inode(a, b)
}

/// How Claude Code loaded a plugin copy (settings.pm load_source, whose comment has the rules).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Cache,
    Synced,
    Marketplace,
    Config,
    Inline,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Cache => "cache",
            Kind::Synced => "synced",
            Kind::Marketplace => "marketplace",
            Kind::Config => "config",
            Kind::Inline => "inline",
        }
    }
}

/// load_source's answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Load {
    pub kind: Kind,
    pub mkt: PStr,
}

/// settings::load_source for a plugin root (default CLAUDE_PLUGIN_ROOT; one that is not absolute
/// is the helper's own). Not kept between calls, as Perl's %LOAD is.
pub fn load_source(ctx: &Ctx, root: Option<&[u8]>) -> Load {
    let root = root
        .map(<[u8]>::to_vec)
        .or_else(|| util::env("CLAUDE_PLUGIN_ROOT"))
        .map(|r| plat::output_form(&r, OsKind::HOST))
        .filter(|r| util::is_abs(r))
        .unwrap_or_else(|| ctx.root.clone());
    let cfg = fs::clean_path(&config_dir(), None).unwrap_or_default();
    let load = |kind: Kind, mkt: PStr| Load { kind, mkt };
    let s: Vec<&[u8]> = root
        .split(|&c| c == b'/')
        .filter(|p| !p.is_empty())
        .collect();
    let back = |i: usize| s.len().checked_sub(i).map_or(&b""[..], |k| s[k]);
    let brand = latin1(&ctx.brand);
    let is_brand = |p: &[u8]| brand.as_deref() == Some(p);
    if back(5) == b"plugins" && back(4) == b"cache" && is_brand(back(2)) {
        return load(Kind::Cache, PStr::bytes(back(3)));
    }
    if back(4) == b"plugins" && back(3) == b"synced" {
        let tail = brand.as_deref().and_then(|b| back(1).strip_prefix(b));
        if tail.is_some_and(synced_tail) {
            return load(Kind::Synced, PStr::ascii("synced"));
        }
    }
    let data = util::env("CLAUDE_PLUGIN_DATA").unwrap_or_default();
    let data = plat::output_form(&data, OsKind::HOST);
    let dn = data_name(&data);
    let inline = dn.is_some_and(|d| d.strip_suffix(b"-inline").is_some_and(is_brand));
    if !inline {
        let m = marketplace_of(ctx, &root, &cfg)
            .or_else(|| dn.and_then(|d| install_of_data(ctx, d, &cfg)));
        if let Some(m) = m {
            return load(Kind::Marketplace, m);
        }
        let plugins = fs::clean_path(&util::join(&[&cfg, b"/plugins"]), None);
        if let (Some(p), Some(c)) = (plugins, fs::clean_path(&root, None))
            && plat::is_inside(&c, &p, OsKind::HOST)
        {
            return load(Kind::Config, PStr::ascii("inline"));
        }
    }
    load(Kind::Inline, PStr::ascii("inline"))
}

/// `(?:~g[0-9]+)?` to the end.
fn synced_tail(t: &[u8]) -> bool {
    t.is_empty()
        || t.strip_prefix(b"~g")
            .is_some_and(|d| !d.is_empty() && d.iter().all(u8::is_ascii_digit))
}

/// The plugin data folder's name: `s{(?<=.)/+\z}{}`, then `m{/data/([^/]+)\z}`.
fn data_name(data: &[u8]) -> Option<&[u8]> {
    let mut end = data.len();
    // `.` is any byte but a newline: the slash after one stays
    while end > 1 && data[end - 1] == b'/' && data[end - 2] != b'\n' {
        end -= 1;
    }
    let d = &data[..end];
    let at = d.iter().rposition(|&c| c == b'/')?;
    (d[..at].ends_with(b"/data") && at + 1 < d.len()).then(|| &d[at + 1..])
}

/// A string's characters as Latin-1 bytes, the way Perl compares it with a byte string; None when
/// one has no such byte.
fn latin1(s: &PStr) -> Option<Vec<u8>> {
    if !s.utf8 {
        return Some(s.b.clone());
    }
    s.code_points()
        .iter()
        .map(|&c| u8::try_from(c).ok())
        .collect()
}

/// settings::_marketplace_of: the one known marketplace whose folder holds the root and that the
/// plugin is installed from.
fn marketplace_of(ctx: &Ctx, root: &[u8], cfg: &[u8]) -> Option<PStr> {
    if !util::is_abs(cfg) {
        return None;
    }
    let raw = fs::read_file(
        &util::join(&[cfg, b"/plugins/known_marketplaces.json"]),
        Some(4 << 20),
    )?;
    let Ok(Val::Map(mut km)) = jsonc::decode_as_perl(&raw) else {
        return None;
    };
    km.sort_by(|a, b| a.0.key_form().cmp(&b.0.key_form()));
    let real = fs::real_path(root)?;
    let mut installed: Option<Vec<u8>> = None;
    let mut hit = Vec::new();
    for (name, e) in km {
        if !util::is_hash(&e) || name.b.is_empty() || name.b.iter().any(|&c| c == b'/' || c < 0x20)
        {
            continue;
        }
        let mut loc = Vec::new();
        loc.extend(util::plain_at(&e, "installLocation").map(|p| p.b));
        if let Some(src) = e.get("source").filter(|s| util::is_hash(s))
            && let Some(path) = util::plain_at(src, "path").map(|p| p.b)
        {
            match util::plain_at(src, "source") {
                Some(k) if util::is(&k, "directory") => loc.push(path),
                Some(k) if util::is(&k, "file") => {
                    let d = fs::dirname(&path);
                    loc.push(if fs::basename(&d) == b".claude-plugin" {
                        fs::dirname(&d)
                    } else {
                        d
                    });
                }
                _ => {}
            }
        }
        let holds = loc.iter().filter(|l| util::is_abs(l)).any(|l| {
            fs::real_path(l).is_some_and(|mut l| {
                while l.last() == Some(&b'/') {
                    l.pop();
                }
                !l.is_empty() && plat::is_inside(&real, &l, OsKind::HOST)
            })
        });
        if !holds {
            continue;
        }
        let inst = installed.get_or_insert_with(|| installed_plugins(cfg).unwrap_or_default());
        let id = util::cat(&[&ctx.brand, &PStr::ascii("@"), &name]);
        if latin1(&id).is_some_and(|id| !entries(inst, &quote(&id)).is_empty()) {
            hit.push(name);
        }
    }
    let [one] = <[PStr; 1]>::try_from(hit).ok()?;
    Some(one)
}

fn installed_plugins(cfg: &[u8]) -> Option<Vec<u8>> {
    fs::read_file(
        &util::join(&[cfg, b"/plugins/installed_plugins.json"]),
        Some(16 << 20),
    )
}

/// settings::_install_of_data: the marketplace of the one install whose data folder has this name
/// (the id, each byte but A-Za-z0-9_- as `-`).
fn install_of_data(ctx: &Ctx, dn: &[u8], cfg: &[u8]) -> Option<PStr> {
    if !util::is_abs(cfg) {
        return None;
    }
    let inst = installed_plugins(cfg)?;
    let brand = latin1(&ctx.brand)?;
    let mut hit: Vec<&[u8]> = Vec::new();
    for m in entries(&inst, &format!("{}@([^\"\\\\\\x00-\\x1f]+)", quote(&brand))) {
        if m == b"inline" || hit.contains(&m) {
            continue;
        }
        let id: Vec<u8> = [brand.as_slice(), b"@", m]
            .concat()
            .iter()
            .map(|&c| match c {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' => c,
                _ => b'-',
            })
            .collect();
        if id == dn {
            hit.push(m);
        }
    }
    match hit[..] {
        [m] => Some(PStr::bytes(m)),
        _ => None,
    }
}

/// Bytes as a literal of a byte pattern.
fn quote(b: &[u8]) -> String {
    b.iter()
        .map(|&c| {
            if c.is_ascii_alphanumeric() {
                char::from(c).to_string()
            } else {
                format!("\\x{c:02x}")
            }
        })
        .collect()
}

/// The entries of installed_plugins.json, read as text (it can hold megabytes): each match of
/// `(?<!\\)"<id>"\s*:\s*\[\s*\{`, as its group 1 (the whole match without one).
fn entries<'a>(inst: &'a [u8], id: &str) -> Vec<&'a [u8]> {
    const WS: &str = "[\\x09-\\x0d\\x20]*";
    let re = regex::bytes::RegexBuilder::new(&format!("\"{id}\"{WS}:{WS}\\[{WS}\\{{"))
        .unicode(false)
        .size_limit(1 << 27)
        .build();
    let Ok(re) = re else { return Vec::new() };
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(c) = re.captures_at(inst, at) {
        let Some(whole) = c.get(0) else { break };
        if whole.start() > 0 && inst[whole.start() - 1] == b'\\' {
            at = whole.start() + 1;
            continue;
        }
        out.push(c.get(1).unwrap_or(whole).as_bytes());
        at = whole.end();
    }
    out
}

/// settings::inline_key: `<name>@inline` when CLAUDE_PLUGIN_ROOT is set and names a --plugin-dir
/// load.
pub fn inline_key(ctx: &Ctx) -> Option<PStr> {
    let root = util::env("CLAUDE_PLUGIN_ROOT").filter(|r| !r.is_empty())?;
    (load_source(ctx, Some(&root)).kind == Kind::Inline)
        .then(|| util::cat(&[&ctx.brand, &PStr::ascii("@inline")]))
}

/// settings::options_source's answer: the plugin's saved options, read-only.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub file: Vec<u8>,
    pub exists: bool,
    /// The file decodes as a JSON object.
    pub json: bool,
    /// The plugin's key in pluginConfigs.
    pub key: Option<PStr>,
    pub candidates: Vec<PStr>,
    /// Two or more keys for the plugin: none is read.
    pub ambiguous: bool,
    /// The options object under `key`.
    pub options: Option<Val>,
}

impl Options {
    /// A saved value; None when there is none or the keys are ambiguous.
    pub fn get(&self, key: &str) -> Option<&Val> {
        self.options.as_ref().and_then(|o| o.get(key))
    }
}

/// settings::options_source.
pub fn options_source(ctx: &Ctx) -> Options {
    let file = util::join(&[&config_dir(), b"/settings.json"]);
    let mut o = Options {
        exists: fs::path(&file).exists(),
        json: false,
        key: None,
        candidates: Vec::new(),
        ambiguous: false,
        options: None,
        file,
    };
    let doc = fs::read_file(&o.file, None).and_then(|raw| jsonc::decode_as_perl(&raw).ok());
    let Some(doc) = doc.filter(util::is_hash) else {
        return o;
    };
    o.json = true;
    let Some(Val::Map(pc)) = doc.get("pluginConfigs") else {
        return o;
    };
    if let Some(k) = inline_key(ctx) {
        // the key also when the file has no such entry
        o.candidates = vec![k.clone()];
        o.key = Some(k);
    } else {
        let mut cand: Vec<&PStr> = pc
            .iter()
            .map(|(k, _)| k)
            .filter(|k| of_plugin(k, &ctx.brand))
            .collect();
        cand.sort_by(|a, b| a.key_form().cmp(&b.key_form()));
        o.candidates = cand.into_iter().cloned().collect();
        o.ambiguous = o.candidates.len() > 1;
        if let [k] = &o.candidates[..] {
            o.key = Some(k.clone());
        }
    }
    if let Some(k) = &o.key {
        o.options = pc
            .iter()
            .rev()
            .find(|(n, _)| util::eq(n, k))
            .and_then(|(_, e)| e.get("options"))
            .filter(|v| util::is_hash(v))
            .cloned();
    }
    o
}

/// The part of a pluginConfigs key before its first `@` is the plugin's name.
pub(super) fn of_plugin(key: &PStr, brand: &PStr) -> bool {
    let end = key.b.iter().position(|&c| c == b'@').unwrap_or(key.b.len());
    let name = PStr {
        b: key.b[..end].to_vec(),
        utf8: key.utf8,
    };
    util::eq(&name, brand)
}
