//! inventory: `inventory <handoff>` (plugin/helper/lib/skills/inventory.pm): what a handoff's session left on
//! this machine: its last task list, the In-flight rows with the paths they name, its processes, its
//! recorded jobs, recipes and restart counters. A document that is not local is never probed.
//!
//! The one place that opens a socket (tools/native-netgate): a connect to a port of this machine, where
//! nothing is sent.

use super::cli::{self, Cli, End};
use super::core_calls;
use super::heal;
use super::jobs;
use super::live::{self, Liveness, PidState};
use super::perl::S;
use super::prune_paths::plain;
use super::sctx::{self, Sctx};
use super::stamps::iso_local;
use super::store::{self, Doc};
use super::store_lists as lists;
use super::sutil::{self, glue, join, str_at};
use crate::corelib::{sessions, util};
use crate::jsonc::{PStr, Val};
use crate::plat::OsKind;
use crate::plat::fs;
use std::ffi::OsString;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

const DOT: &str = " · ";

pub fn run(argv: &[OsString]) -> i32 {
    cli::main("inventory", |out| body(out, argv))
}

fn or(p: Option<PStr>, other: &str) -> PStr {
    p.unwrap_or_else(|| PStr::ascii(other))
}

fn body(out: &mut Cli, argv: &[OsString]) -> Result<i32, End> {
    let o = cli::opts("inventory", None, argv)?;
    let [word] = o.rest() else {
        return Err(End::usage("inventory <handoff>"));
    };
    let path = sutil::abs_path(word).filter(sutil::is_file);
    let path = path.ok_or_else(|| End::refuse("not-found"))?;
    let doc = store::read_doc(&path);
    let mut c = Sctx::new("inventory", &[])?;
    let Some(d) = doc else {
        // Perl reads fields of nothing there: a file that is, but cannot be read
        return Err(End::Perl);
    };
    let hs = d.parsed.get("session_id").filter(|s| sctx::valid_sid(s));
    let hs = hs.cloned();
    let imported = lists::imported(&d);
    if lists::is_export(&d) || imported || !lists::in_store(&c, &path) {
        out.say_str(if imported {
            "not local: an imported copy of a repository export"
        } else {
            "not local: a repository export or a file outside the handoff store"
        });
        out.say_str("in-flight: other machine: not probed");
        out.say_str("evidence: not on this machine");
        return Ok(0);
    }
    let watch = core_calls::watch_dir(&c).or_else(|| c.watch.clone());
    let watch = or(watch, "");
    sidecar(out, hs.as_ref().map(|s| glue(&[&watch, &"/", s])));
    in_flight(out, &d);
    if let Some(hs) = &hs {
        processes(out, &c, hs);
    }
    let pid = d.parsed.get("claude_pid");
    if let Some(pid) = pid.filter(|p| !p.b.is_empty() && p.b.iter().all(u8::is_ascii_digit)) {
        // a handoff does not say which kind of pid it holds
        let state = match live::liveness(&pid.b, sessions::placed(&Val::Null)) {
            Liveness::Runs => " (running; match by record above)",
            Liveness::Unknown => {
                " (unverified: a Windows pid with no start time here; match by record above)"
            }
            Liveness::Gone => " (not running)",
        };
        out.say(&glue(&[&"claude_pid: ", pid, &state]));
    }
    let edir = heal::evidence_dir(&path);
    let recipes = heal::recipes_in(&edir);
    if let Some(hs) = &hs {
        recorded(out, &mut c, hs, &watch, &recipes)?;
    }
    for r in &recipes {
        let l = [
            glue(&[&"recipe: ", &r.bn]),
            glue(&[&"runtime id ", &or(r.rid.clone(), "?")]),
            glue(&[&"class ", &r.class_or_ask()]),
            r.path.clone(),
            glue(&[&"script sha ", &heal::script_state(r, &edir)]),
        ];
        out.say(&join(DOT, &l));
    }
    if let Some(hs) = &hs {
        let dir = glue(&[&or(c.watch.clone(), ""), &"/heal/", hs]);
        for f in sutil::list_dir(&dir) {
            let Some(item) = f.b.strip_suffix(b".count") else {
                continue;
            };
            let item = PStr {
                b: item.to_vec(),
                utf8: f.utf8,
            };
            let raw = sutil::read_file(&glue(&[&dir, &"/", &f]), Some(65536));
            let v = raw.and_then(|r| sutil::json_decode(&r));
            let chain = or(v.and_then(|v| str_at(&v, "chain")), "0");
            out.say(&glue(&[&"counter: ", &item, &" chain=", &chain]));
        }
    }
    Ok(0)
}

/// A path in an item's text; on Windows with its drive, or Git Bash's `/c/x`.
const PATHS: &str = if cfg!(windows) {
    r#"((?:(?<![A-Za-z0-9])[A-Za-z]:[\\/]|/)[^\s`'"|<>()]+)"#
} else {
    r#"(/[^\s`'"|<>()]+)"#
};

/// The newest task list of the handoff's session.
fn sidecar(out: &mut Cli, sid_dir: Option<PStr>) {
    let Some((slot, path)) = sid_dir.and_then(|d| core_calls::sidecar_newest(&d)) else {
        out.say_str("sidecar: none");
        return;
    };
    let tasks = core_calls::sidecar_tasks(&slot);
    let ts = or(str_at(&slot, "ts"), "?");
    let n = format!(" tasks={}", tasks.len());
    out.say(&glue(&[&"sidecar: ", &path, &" ts=", &ts, &n]));
    for t in tasks {
        let mut l = vec![
            glue(&[&"task: ", &or(t.id, "?")]),
            t.kind,
            or(t.status, "?"),
        ];
        l.extend(t.output.as_ref().map(file));
        out.say(&join(DOT, &l));
    }
}

/// The rows of `## In flight`, and the processes, ports and paths their probes name.
fn in_flight(out: &mut Cli, d: &Doc) {
    let mut on = false;
    let mut seen: Vec<PStr> = Vec::new();
    for l in S(d.parsed.body.clone()).lines() {
        if let Some(m) = l.cap(r"\A##\s+(.*)", "") {
            on = m.s(1).m(r"\AIn flight", "");
            continue;
        }
        if !on {
            continue;
        }
        let cells = r"\A\|\s*(B-\d+)\s*(?:\x{b7}\s*([^|]*?))?\s*\|([^|]*)\|";
        if let Some(m) = l.cap(cells, "") {
            let kind = m.s(3).cap(r"\A\s*([a-z]+)", "").map(|m| m.s(1).0);
            let restart = l.fields(b'|').into_iter().nth(7).unwrap_or_default();
            let class = restart.cap(r"\b(auto|ask|never)\b", "").map(|m| m.s(1).0);
            let id = Some(m.s(2).0).filter(|r| !r.b.is_empty());
            let row = [
                glue(&[&"row: ", &m.s(1).0]),
                or(id, "?"),
                or(kind, "?"),
                glue(&[&"class ", &or(class, "ask")]),
            ];
            out.say(&join(DOT, &row));
        }
        if let Some(m) = l.cap(r"\ALeftover:\s*([0-9]+)\s*\x{b7}\s*([0-9]*)", "") {
            let (pid, port) = (m.s(1).0, m.s(2).0);
            // the row does not say which kind of pid it holds
            let alive = match live::liveness(&pid.b, sessions::placed(&Val::Null)) {
                Liveness::Runs => "yes",
                Liveness::Gone => "no",
                Liveness::Unknown => "unverified",
            };
            let end = format!(" alive={alive} (start time not recorded)");
            out.say(&glue(&[&"leftover pid: ", &pid, &end]));
            if !port.b.is_empty() {
                out.say(&glue(&[
                    &"port: ",
                    &port,
                    &" listening=",
                    &listening(&port),
                ]));
            }
        }
        for p in l.firsts(PATHS, "") {
            let p = p.with(r"[.,:;]+\z", "", "").0;
            if cfg!(windows) && p.b.starts_with(b"//") {
                // a web address, which Windows would ask the network for
                continue;
            }
            let p = plain(&p, OsKind::HOST);
            if seen.iter().any(|s| util::eq(s, &p)) {
                continue;
            }
            seen.push(p.clone());
            if !util::is(&p, "/clear") && !util::is(&p, "/exit") {
                out.say(&glue(&[&"path: ", &file(&p)]));
            }
        }
    }
}

/// The recorded processes of the handoff's session, told apart by their start time.
fn processes(out: &mut Cli, c: &Sctx, hs: &PStr) {
    let all = c.records(None);
    let own = all
        .iter()
        .filter(|r| r.live && util::eq(&live::sid_of(r), hs));
    for r in own {
        let placed = sessions::placed(&r.data);
        let state = if live::record_live(r, &all) {
            let started = str_at(&r.data, "pid_lstart");
            // only on Windows does one that cannot be placed count as live
            match live::pid_state(&r.pid, started.as_ref(), placed) {
                PidState::Unverified => "unverified",
                _ => "yes",
            }
        } else {
            match live::liveness(&r.pid, placed) {
                Liveness::Runs => "start-differs",
                Liveness::Unknown => "unverified",
                Liveness::Gone => "no",
            }
        };
        let end = format!(" session {} live={state}", sctx::sid8(hs));
        out.say(&glue(&[&"pid: ", &PStr::bytes(&r.pid), &end]));
    }
}

/// A line for each job the plugin recorded, with what its signals say.
fn recorded(
    out: &mut Cli,
    c: &mut Sctx,
    hs: &PStr,
    watch: &PStr,
    recipes: &[heal::Recipe],
) -> Result<(), End> {
    let id = c.resolve_sid(None);
    let rl = heal::relaunch_of(c);
    let current = heal::current(&id);
    let cwd = sutil::cwd();
    let rows = core_calls::job_rows(&glue(&[watch, &"/", hs]));
    for (task, r) in jobs::newest_jobs(&rows) {
        // of two recipes with one id the last counts
        let own = |x: &&heal::Recipe| util::eq(x.rid.as_ref().unwrap_or(&x.bn), &task);
        let ask = jobs::Ask {
            origin: hs,
            task: &task,
            recipe: recipes.iter().rev().find(own),
            relaunch: &rl,
            cwd: &cwd,
            current: &current,
            recipe_run: None,
        };
        let v = jobs::verify(c, ask)?;
        let states = v.signals.iter().enumerate();
        let states: Vec<String> = states
            .map(|(i, s)| format!("V{}={}", i + 1, s.state))
            .collect();
        let read = |r: &Val| util::truthy(r.get("is_read_only"));
        let l = [
            glue(&[&"job: ", &task]),
            PStr::ascii("recorded"),
            PStr::ascii(if read(r) {
                "read-only yes"
            } else {
                "read-only no"
            }),
            PStr::ascii(&format!("effects {}", v.effects)),
            glue(&[&"output ", &or(str_at(r, "output_path"), "none")]),
            PStr::ascii(&format!(
                "verdict {} {}",
                v.status,
                if v.high { "high" } else { "low" }
            )),
            PStr::ascii(&format!("signals {}", states.join(" "))),
        ];
        out.say(&join(DOT, &l));
    }
    Ok(())
}

/// `_file`: a path with its size and time.
fn file(p: &PStr) -> PStr {
    match std::fs::metadata(fs::path(&p.b)) {
        Err(_) => glue(&[p, &" missing"]),
        Ok(m) => {
            let at = iso_local(Some(sutil::mtime(&m)));
            glue(&[p, &format!(" {} B mtime {at}", m.len())])
        }
    }
}

/// `_listening`: whether something answers on a port of this machine, within a second.
fn listening(port: &PStr) -> &'static str {
    let n = std::str::from_utf8(&port.b)
        .ok()
        .and_then(|p| p.parse().ok());
    let Some(n) = n.filter(|n: &u16| *n > 0) else {
        return "unknown";
    };
    let at = SocketAddr::from((Ipv4Addr::LOCALHOST, n));
    match TcpStream::connect_timeout(&at, Duration::from_secs(1)) {
        Ok(_) => "yes",
        Err(e) => unanswered(&e),
    }
}

/// `no` for what the connect itself says; any other error (no socket to be had, first of all) tells nothing of
/// the port. Perl says `no` too when a system rule forbids the connect, which looks here as one that forbids
/// the socket.
fn unanswered(e: &std::io::Error) -> &'static str {
    use std::io::ErrorKind as K;
    match e.kind() {
        K::ConnectionRefused
        | K::ConnectionReset
        | K::ConnectionAborted
        | K::TimedOut
        | K::WouldBlock
        | K::AddrNotAvailable
        | K::HostUnreachable
        | K::NetworkUnreachable
        | K::NetworkDown => "no",
        _ => "unknown",
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn no_socket_says_nothing_of_a_port() {
        // EPERM, EACCES, EMFILE and ENFILE have these numbers on Linux and macOS
        for n in [1, 13, 24, 23] {
            let e = std::io::Error::from_raw_os_error(n);
            assert_eq!(unanswered(&e), "unknown", "{e}");
        }
        // a port that was free a moment ago
        let l = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let at = PStr::ascii(&l.local_addr().unwrap().port().to_string());
        assert_eq!(listening(&at), "yes");
        drop(l);
        assert_eq!(listening(&at), "no");
    }
}
