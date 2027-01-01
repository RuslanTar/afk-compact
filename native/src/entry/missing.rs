//! MISS-1: no helper can run. A hook then leaves one row without content in its session's log.

use super::paths;
use super::words::Env;

/// What the row says besides its constant parts.
pub struct Row<'a> {
    pub ts: &'a str,
    pub sid: &'a str,
    pub pid: u32,
    pub version: &'a str,
    pub event: &'a str,
}

impl Row<'_> {
    /// The line with its LF: one text, for one write (every value is plain ASCII without a quote).
    pub fn line(&self) -> String {
        let Row { ts, sid, pid, .. } = self;
        let (version, event) = (self.version, self.event);
        format!(
            "{{\"v\":1,\"ts\":\"{ts}\",\"ev\":\"helper_runtime_missing\",\"sid\":\"{sid}\",\
             \"actor\":\"unknown\",\"writer\":\"helper\",\"pid\":{pid},\"plugin_version\":\"{version}\",\
             \"cc_version\":null,\"turn_seq\":null,\"event\":\"{event}\"}}\n"
        )
    }
}

/// The value of `"<name>" : "<value>"`, only blanks around the colon: the last one on the first line
/// that holds one whose value is all `ok` and `len` long (the sh shim's sed).
fn value(
    text: &[u8],
    name: &str,
    ok: fn(u8) -> bool,
    len: std::ops::RangeInclusive<usize>,
) -> Option<String> {
    let key = format!("\"{name}\"");
    let at = |l: &[u8], i: usize| -> Option<String> {
        let rest = l[i..].strip_prefix(key.as_bytes())?;
        let rest = rest.trim_ascii_start_blanks().strip_prefix(b":")?;
        let rest = rest.trim_ascii_start_blanks().strip_prefix(b"\"")?;
        let n = rest.iter().take_while(|&&c| ok(c)).count();
        (rest.get(n) == Some(&b'"') && len.contains(&n))
            .then(|| String::from_utf8_lossy(&rest[..n]).into_owned())
    };
    text.split(|&c| c == b'\n')
        .find_map(|l| (0..l.len()).rev().find_map(|i| at(l, i)))
}

trait Blanks {
    fn trim_ascii_start_blanks(&self) -> &[u8];
}

impl Blanks for [u8] {
    /// Spaces alone, no tab.
    fn trim_ascii_start_blanks(&self) -> &[u8] {
        &self[self.iter().take_while(|&&c| c == b' ').count()..]
    }
}

/// The session id of a payload's first 64 KiB, or `unknown`.
pub fn sid(payload: &[u8]) -> String {
    let ok = |c: u8| c.is_ascii_alphanumeric() || c == b'-';
    value(payload, "session_id", ok, 8..=64).unwrap_or_else(|| "unknown".into())
}

/// plugin.json's version, or nothing.
pub fn version(plugin_json: &[u8]) -> String {
    let ok = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'+' | b'-');
    value(plugin_json, "version", ok, 0..=usize::MAX).unwrap_or_default()
}

/// The hook's event, its letters alone.
pub fn event(arg: &str) -> String {
    arg.chars().filter(char::is_ascii_alphabetic).collect()
}

/// The folder of the logs: log_dir, else the handoff root's `.watch`, else the default root's. None:
/// no whole path, so no row.
pub fn watch(env: &Env, name: &str) -> Option<String> {
    let home = paths::home(env);
    // an option as W-PATH-2 reads it: a value it does not read counts as unset
    let option = |key: &str| -> Option<String> {
        let v = env.text(key);
        if v.is_empty() || v.starts_with("${user_config.") {
            return None;
        }
        match v.strip_prefix('~') {
            Some(r) if r.is_empty() || r.starts_with(['/', '\\']) => {
                home.as_ref().map(|h| h.clone() + &paths::one_form(r))
            }
            _ => paths::whole(v),
        }
    };
    if let Some(w) = option("CLAUDE_PLUGIN_OPTION_LOG_DIR") {
        return Some(w);
    }
    let below = format!("/.local/state/{name}/handoffs");
    let default = home.as_ref().map(|h| h.clone() + &below);
    let root = option("CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT")
        .map(|r| r.trim_end_matches('/').to_string())
        .filter(|r| default.as_ref() != Some(r));
    let root = root
        .or_else(|| paths::xdg(env).map(|x| format!("{x}/{name}/handoffs")))
        .or(default)?;
    Some(root + "/.watch")
}

/// Whether an entry may write in the folder `dir`: no folder from it up to the drive, as written and
/// again with its links followed, is a git work tree's or a `.planning` one (the sh shim's store_safe).
pub fn safe(dir: &str) -> bool {
    let t = dir.trim_end_matches('/');
    let path = std::path::Path::new(t);
    let there = path.ancestors().find(|p| p.is_dir());
    let real = there.and_then(|e| {
        let r = std::fs::canonicalize(e).ok()?;
        Some(r.join(path.strip_prefix(e).ok()?))
    });
    std::iter::once(path.to_path_buf()).chain(real).all(|p| {
        let text = p.to_string_lossy().to_ascii_lowercase();
        !text.split(['/', '\\']).any(|c| c == ".planning")
            && p.ancestors().take(65).count() <= 64
            && !p.ancestors().any(|d| {
                [".git", ".planning"]
                    .iter()
                    .any(|m| std::fs::symlink_metadata(d.join(m)).is_ok())
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_id_as_sed_finds_it() {
        let id = "0f0f0f0f-1111-4222-8333-444444444444";
        let other = "11111111-2222";
        for (text, want) in [
            (format!("{{\"session_id\":\"{id}\"}}"), id),
            (format!("{{\"session_id\"  :  \"{id}\"}}"), id),
            (
                format!("{{\"session_id\":\"{other}\",\"session_id\":\"{id}\"}}"),
                id,
            ),
            (
                format!("\"session_id\":1\n\"session_id\":\"{id}\"\n\"session_id\":\"{other}\""),
                id,
            ),
            (format!("{{\"session_id\":\t\"{id}\"}}"), "unknown"),
            ("{\"session_id\":\"short\"}".into(), "unknown"),
            ("{\"session_id\":\"abcd\0efgh\"}".into(), "unknown"),
            (
                format!("{{\"session_id\":\"{}\"}}", "a".repeat(65)),
                "unknown",
            ),
            (String::new(), "unknown"),
        ] {
            assert_eq!(sid(text.as_bytes()), want, "{text:?}");
        }
        assert_eq!(
            version(b"{\n \"version\": \"1.2.3-b+4\",\n\"version\":\"9\"}"),
            "1.2.3-b+4"
        );
        assert_eq!(version(b"{}"), "");
        assert_eq!(event("St\"op \u{e9}1"), "Stop");
    }

    #[test]
    fn one_row_one_line() {
        let r = Row {
            ts: "t",
            sid: "s",
            pid: 7,
            version: "1",
            event: "Stop",
        };
        assert_eq!(
            r.line(),
            "{\"v\":1,\"ts\":\"t\",\"ev\":\"helper_runtime_missing\",\"sid\":\"s\",\"actor\":\"unknown\",\"writer\":\"helper\",\"pid\":7,\"plugin_version\":\"1\",\"cc_version\":null,\"turn_seq\":null,\"event\":\"Stop\"}\n"
        );
    }

    #[test]
    fn where_the_logs_are() {
        let w = |l: &[(&str, &str)]| {
            let l = l.iter().map(|(k, v)| (k.to_string(), v.to_string()));
            watch(&Env::of(l), "n")
        };
        let home = ("USERPROFILE", r"C:\u");
        let (log, root) = (
            "CLAUDE_PLUGIN_OPTION_LOG_DIR",
            "CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT",
        );
        let default = "C:/u/.local/state/n/handoffs/.watch";
        for (l, want) in [
            (vec![], default),
            (vec![(log, "")], default),
            (
                vec![(log, "${user_config.log_dir}"), (root, "${user_config.x}")],
                default,
            ),
            (vec![(log, "/c/logs")], default),
            (vec![(log, r"D:\logs")], "D:/logs"),
            (vec![(log, r"~\l")], "C:/u/l"),
            (vec![(root, "~/r/")], "C:/u/r/.watch"),
            (vec![(root, "r/x")], default),
            (vec![("XDG_STATE_HOME", "/d/s")], "D:/s/n/handoffs/.watch"),
            (
                vec![
                    ("XDG_STATE_HOME", "/d/s"),
                    (root, "~/.local/state/n/handoffs/"),
                ],
                "D:/s/n/handoffs/.watch",
            ),
            (
                vec![("XDG_STATE_HOME", "/d/s"), (root, "D:/r")],
                "D:/r/.watch",
            ),
            (vec![("XDG_STATE_HOME", "D:/s")], default),
        ] {
            let l: Vec<(&str, &str)> = l.into_iter().chain([home]).collect();
            assert_eq!(w(&l).as_deref(), Some(want), "{l:?}");
        }
        assert_eq!(w(&[]), None);
    }
}
