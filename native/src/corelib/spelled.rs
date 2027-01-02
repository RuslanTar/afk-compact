//! The paths in the records that both helpers read and write: a stage's settings.json and evidence.jsonl, a
//! handoff's MANIFEST.tsv, a session's pin and its process records. On Windows a handoff that one helper began
//! the other may publish, and the Perl helper under Git Bash takes only a path that starts with `/` for a whole
//! one. So such a record holds Git Bash's `/c/x`, whoever wrote it: a path is turned as it is written
//! ([`kept`]) and turned back as it is read ([`own`]). On unix a path is the same in both, and nothing changes.

use super::util;
use crate::entry::border;
use crate::jsonc::{PStr, Val};
use crate::plat::OsKind;

/// The fields of a stage's settings.json that hold a path, beside the folders among its `settings` and the
/// `path` of its ledger's base and of the copy begin recorded (0.1.29).
const STAGE: [&str; 6] = [
    "bucket",
    "cwd",
    "gsd_state",
    "own_previous_handoff",
    "previous_handoff",
    "worktree",
];
const STAGE_BELOW: [(&str, &[&str]); 3] = [
    ("ledger_base", &["path"]),
    ("ledger_copy", &["path"]),
    ("settings", &["disposable_root", "handoff_root", "log_dir"]),
];

/// Those of a row of a stage's evidence.jsonl.
pub const EVIDENCE: [&str; 3] = ["copy", "origin", "src"];

/// Those of a process record, as it is read. Its `cwd` is written as Claude Code names it: Perl makes the
/// name of a project's folder from that text (`C:/w` gives `C--w`).
pub const RECORD: [&str; 2] = ["cwd", "worktree"];

/// Which way a path is turned.
#[derive(Clone, Copy)]
pub enum To {
    Record,
    Host,
}

/// A path as a record holds it.
pub fn kept(p: &PStr) -> PStr {
    turned(p, To::Record, OsKind::HOST)
}

/// A record's path as this program names it.
pub fn own(p: &PStr) -> PStr {
    turned(p, To::Host, OsKind::HOST)
}

/// The same for these fields of an object.
pub fn turn(v: &mut Val, keys: &[&str], to: To) {
    turn_for(v, keys, to, OsKind::HOST);
}

/// The same for every path of a stage's settings.json.
pub fn turn_stage(v: &mut Val, to: To) {
    turn_stage_for(v, to, OsKind::HOST);
}

fn turned(p: &PStr, to: To, os: OsKind) -> PStr {
    let b = match (os, to) {
        (OsKind::Unix, _) => None,
        (_, To::Record) => border::posix(&p.b),
        (_, To::Host) => border::windows(&p.b),
    };
    b.map_or_else(|| p.clone(), |b| PStr { b, utf8: p.utf8 })
}

fn turn_for(v: &mut Val, keys: &[&str], to: To, os: OsKind) {
    if let Val::Map(kv) | Val::Obj(kv) = v {
        for (k, v) in kv {
            if let Val::Str(p) = v
                && keys.iter().any(|w| util::is(k, w))
            {
                *p = turned(p, to, os);
            }
        }
    }
}

fn turn_stage_for(v: &mut Val, to: To, os: OsKind) {
    turn_for(v, &STAGE, to, os);
    if let Val::Map(kv) | Val::Obj(kv) = v {
        for (k, v) in kv {
            if let Some((_, keys)) = STAGE_BELOW.iter().find(|(w, _)| util::is(k, w)) {
                turn_for(v, keys, to, os);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jsonc;

    #[test]
    fn a_stage_is_kept_as_git_bash_spells_it_and_read_as_windows_does() {
        let ours = r#"{"bucket":"C:/s/r/b","bucket_rel":"r/b","cwd":"D:/w \u00e9","gsd_state":"D:/w/.planning/STATE.md","ledger_base":{"ids":["U-1"],"path":"C:/s/r/b/a.md"},"ledger_copy":null,"own_previous_handoff":null,"previous_handoff":"C:/s/r/b/a.md","settings":{"disposable_root":"C:/d","handoff_root":"C:/s","log_dir":"C:/l","queue_cmd":"C:/q x"},"slug":"C:/x","worktree":"D:/w"}"#;
        let perls = r#"{"bucket":"/c/s/r/b","bucket_rel":"r/b","cwd":"/d/w \u00e9","gsd_state":"/d/w/.planning/STATE.md","ledger_base":{"ids":["U-1"],"path":"/c/s/r/b/a.md"},"ledger_copy":null,"own_previous_handoff":null,"previous_handoff":"/c/s/r/b/a.md","settings":{"disposable_root":"/c/d","handoff_root":"/c/s","log_dir":"/c/l","queue_cmd":"C:/q x"},"slug":"C:/x","worktree":"/d/w"}"#;
        for (os, text, to, want) in [
            (OsKind::Windows, ours, To::Record, perls),
            (OsKind::Windows, perls, To::Record, perls),
            (OsKind::Windows, perls, To::Host, ours),
            (OsKind::Windows, ours, To::Host, ours),
            (OsKind::Unix, ours, To::Record, ours),
            (OsKind::Unix, perls, To::Host, perls),
        ] {
            let mut v = jsonc::decode(text.as_bytes()).unwrap();
            turn_stage_for(&mut v, to, os);
            let want = jsonc::encode_bytes(&jsonc::decode(want.as_bytes()).unwrap());
            assert_eq!(jsonc::encode_bytes(&v), want, "{os:?}");
        }
    }

    #[test]
    fn what_is_no_drives_path_stays() {
        for p in [
            "/tmp/x",
            "//srv/share/x",
            "r/b",
            "clone C:/x: patch",
            "-",
            "",
        ] {
            for to in [To::Record, To::Host] {
                let p = PStr::ascii(p);
                assert_eq!(turned(&p, to, OsKind::Windows).b, p.b);
            }
        }
    }
}
