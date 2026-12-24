//! The settings keys: what plugin/helper/lib/settings.pm's tables say about each one. The rows are
//! settings_table.rs, which tools/build makes from settings.pm (`tools/build --check` fails when
//! they differ), so settings.pm stays the one source and nothing here is typed by hand.
//!
//! The table is this file; the rest of settings.pm that slice A reaches is beside it:
//! settings_source.rs (which settings file, and whether it may grant consent), settings_read.rs
//! (`resolve`, `flags_from`) and settings_rules.rs (the values that are lists or patterns). Not
//! here: the writer, the report's view and `prod_class`.
//! - `fallback` counts only for a key the plugin manifest gives no default; the default, and the
//!   min and max of a number, come from its userConfig at run time, as in Perl.
//! - `<plugin>` in a fallback stands for the plugin's name (paths::named).

pub use super::settings_read::{Resolved, Row, flags_from, resolve};
pub use super::settings_table::*;

/// @KEYS column 2: how a value is read (settings.pm _coerce).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dir,
    File,
    Num,
    Bool,
    Str,
}

/// @KEYS column 4: how a report exports the value (settings.pm export_view); `Drop`: not at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Num,
    Bool,
    Enum,
    Path,
    List,
    Drop,
}

/// Where a value came from, with resolve's labels (`Source::label`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Flag,
    Env,
    Settings,
    Default,
    /// A consent key's `safe` value, while the settings folder is not the account's own.
    Safe,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Flag => "flag",
            Source::Env => "env",
            Source::Settings => "settings",
            Source::Default => "default",
            Source::Safe => "safe",
        }
    }
}

/// Which sources count for a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// Every source; the first of `Key::sources` that has a value wins.
    Open,
    /// %FILE_ONLY, a consent key: the settings file only, and `safe` (%SAFE) whatever the file
    /// says while the settings folder is not the account's own (config_dir_foreign).
    FileOnly { safe: &'static str },
    /// %NO_FLAG, a protective key: the settings file only.
    NoFlag,
    /// %TIGHTEN: every source, and the strictest value wins; `order` runs from loose to strict.
    Tighten { order: &'static [&'static str] },
}

/// One row of settings.pm's @KEYS, with what its other tables say about the key.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    pub name: &'static str,
    pub kind: Kind,
    /// @KEYS column 3 as text; a bool's is `1` or `0`.
    pub fallback: &'static str,
    pub class: Class,
    pub rule: Rule,
    /// The sources that count, the first one that has a value first (`Tighten`: see there).
    pub sources: &'static [Source],
    /// %ENUM: the values an enum key takes, else empty.
    pub options: &'static [&'static str],
    /// %SWITCH: the word `true` reads as, then the word `false` reads as.
    pub switch: Option<(&'static str, &'static str)>,
    /// %SECTION: the settings flow's section (an id of SECTIONS) and tier, `common` or `advanced`;
    /// None for a hidden key.
    pub section: Option<(&'static str, &'static str)>,
    /// %ONOFF: a bool that is neither a true nor a false word reads as its default.
    pub onoff: bool,
    /// %WHOLE: a number rounded down.
    pub whole: bool,
    /// %HIDDEN: a key the plugin manifest leaves out.
    pub hidden: bool,
}

impl Key {
    /// The environment variable Claude Code passes this plugin option in.
    pub fn env_name(&self) -> String {
        format!("CLAUDE_PLUGIN_OPTION_{}", self.name.to_ascii_uppercase())
    }
}

/// The key named `name`.
pub fn key(name: &str) -> Option<&'static Key> {
    KEYS.iter().find(|k| k.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{Tv, repo_dir};

    /// Every key against the built plugin manifest, which Claude Code reads the options from: the
    /// same keys (but the hidden ones), types, defaults and pick lists.
    #[test]
    fn every_key_matches_the_manifest() {
        let p = repo_dir().join("plugin/.claude-plugin/plugin.json");
        let doc = Tv::parse(&std::fs::read(&p).unwrap()).unwrap();
        let brand = doc.get("name").and_then(Tv::as_str).unwrap();
        let config = doc.get("userConfig").expect("userConfig");
        for name in config.keys() {
            assert!(key(name).is_some(), "{name} is not in the table");
        }
        for k in KEYS {
            let Some(row) = config.get(k.name) else {
                assert!(k.hidden, "{} is not in the manifest", k.name);
                continue;
            };
            assert!(!k.hidden, "{} is hidden and in the manifest", k.name);
            let want = k.fallback.replace("<plugin>", brand);
            let (default, kind) = match row.get("default") {
                Some(Tv::Bool(b)) => ((*b as u8).to_string(), "boolean"),
                Some(Tv::Num(n)) => (n.clone(), "number"),
                Some(Tv::Str(s)) => (s.clone(), "string"),
                other => panic!("{}: default {other:?}", k.name),
            };
            assert_eq!(default, want, "{}", k.name);
            let of = match k.kind {
                Kind::Bool => "boolean",
                Kind::Num => "number",
                _ => "string",
            };
            assert_eq!(kind, of, "{}", k.name);
            let options: Vec<&str> = row
                .get("options")
                .and_then(Tv::as_arr)
                .unwrap_or(&[])
                .iter()
                .filter_map(Tv::as_str)
                .collect();
            assert_eq!(options, k.options, "{}", k.name);
        }
    }

    /// Every key's row holds together, and each is found by its name.
    #[test]
    fn every_key_is_well_formed() {
        for (i, k) in KEYS.iter().enumerate() {
            let n = k.name;
            assert!(std::ptr::eq(key(n).unwrap(), &KEYS[i]), "{n} twice");
            assert_eq!(
                k.env_name(),
                format!("CLAUDE_PLUGIN_OPTION_{}", n.to_uppercase())
            );
            match k.kind {
                Kind::Num => assert!(k.fallback.parse::<f64>().is_ok(), "{n}"),
                Kind::Bool => assert!(["0", "1"].contains(&k.fallback), "{n}"),
                _ => {}
            }
            match k.kind {
                Kind::Dir | Kind::File => assert_eq!(k.class, Class::Path, "{n}"),
                Kind::Num => assert_eq!(k.class, Class::Num, "{n}"),
                Kind::Bool => assert_eq!(k.class, Class::Bool, "{n}"),
                Kind::Str => assert!(
                    [Class::Enum, Class::List, Class::Drop].contains(&k.class),
                    "{n}"
                ),
            }
            assert_eq!(k.class == Class::Enum, !k.options.is_empty(), "{n}");
            if k.class == Class::Enum {
                assert!(k.options.contains(&k.fallback), "{n}");
            }
            if k.switch.is_some() {
                assert_eq!(k.options, ["true", "false"], "{n}");
            }
            assert_eq!(k.section.is_none(), k.hidden, "{n}");
            if let Some((id, tier)) = k.section {
                assert!(SECTIONS.iter().any(|(s, _)| *s == id), "{n}: {id}");
                assert!(["common", "advanced"].contains(&tier), "{n}: {tier}");
            }
            assert!(!k.onoff || k.kind == Kind::Bool, "{n}");
            assert!(!k.whole || k.kind == Kind::Num, "{n}");
            assert_eq!(k.sources.last(), Some(&Source::Default), "{n}");
        }
        assert!(key("no_such_key").is_none());
        for (flag, name) in FLAG_ALIAS {
            assert!(key(name).is_some(), "--{flag} names {name}");
        }
    }

    /// The keys a flag or the environment must never set, written out: a key that leaves one of
    /// these lists would let a command the model runs loosen it.
    #[test]
    fn consent_and_protective_keys_come_from_the_file_only() {
        let consent = [
            ("queue_cmd", ""),
            ("relaunch_allow", ""),
            ("relaunch_auto", "off"),
            ("repo_roots", ""),
            ("restart_on_update", "off"),
            ("unattended_prod_reads", "false"),
        ];
        let protective = [
            "prod_patterns",
            "protected_branches",
            "prune_protected_roots",
            "secret_extra_rules",
        ];
        for k in KEYS {
            let safe = consent.iter().find(|(n, _)| *n == k.name).map(|(_, s)| *s);
            match k.rule {
                Rule::FileOnly { safe: s } => assert_eq!(safe, Some(s), "{}", k.name),
                _ => assert_eq!(safe, None, "{}", k.name),
            }
            assert_eq!(
                k.rule == Rule::NoFlag,
                protective.contains(&k.name),
                "{}",
                k.name
            );
            let file_only = matches!(k.rule, Rule::FileOnly { .. } | Rule::NoFlag);
            let outside = k
                .sources
                .iter()
                .any(|s| [Source::Flag, Source::Env].contains(s));
            assert_eq!(outside, !file_only, "{}", k.name);
        }
        let tighten = Rule::Tighten {
            order: &["auto", "confirm"],
        };
        assert_eq!(key("resume_proceed").unwrap().rule, tighten);
    }
}
