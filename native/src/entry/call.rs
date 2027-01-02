//! One call, from its start to its exit code (SPEC.md; the sh launcher's order, src/launcher.tmpl).

use super::end::End;
use super::pick::{self, Line, Why};
use super::sys::{self, Ended, Fail, Io, Start};
use super::words::{Env, Reader, command_line};
use super::{border, known, missing, off, paths, perl, table};
use std::io::Write;
use std::path::Path;

/// The marker of a test stage in the plugin root (helper/lib/testgate.pm).
const STAGE: &str = ".store-test-stage";

/// An interpreter's time for `--version`, a hook's own end before it.
const VERSION_MS: u64 = 5000;
/// What a hook still does after its end, which comes 0.3 s before Claude Code's timeout: the marker.
const AFTER_MS: u64 = 200;
/// A hook's Perl (HOOK-8): only one that ran main.pl to its end leaves 0, as under the sh shim.
const HOOK_PERL: &str = "END { $? = 0 } my $main = shift @ARGV; do $main;";

struct Call {
    args: Vec<String>,
    env: Env,
    /// The plugin root in W-PATH-1's form, and the plugin's name.
    root: String,
    name: String,
    /// Test mode: STORE_TEST_MODE=1 on a test stage (SEAM-1).
    test: bool,
    hook: bool,
    /// The status-line meter: `cache` with `--bar` (CMD-5).
    bar: bool,
    /// When a hook must be over; a command never.
    end: End,
}

/// The native file a call starts, as the manifest names it.
#[derive(Clone)]
struct Native {
    program: String,
    script: Option<String>,
}

pub fn run() -> u32 {
    // (in the program's bytes, for tools/gates)
    std::hint::black_box(table::MARK);
    let mut args = sys::args();
    // (as the sh shim: the fallback of a hook whose perl was too old)
    let fallback = args.first().is_some_and(|a| a == "--fallback-hook");
    if fallback {
        args.remove(0);
    }
    let hook = args.first().is_some_and(|a| a == "hook");
    sys::guard(hook);
    let end = if hook {
        let ms = table::watchdog_ms(args.get(1).map_or("", String::as_str));
        End::of_process(ms, sys::age_ms())
    } else {
        End::NEVER
    };
    let mut env = sys::env();
    if !fallback && off::ends(&args, &env) {
        sys::drain(0);
        return 0;
    }
    for n in [
        "STORE_LAUNCHER_PARENT",
        "STORE_HOOK_LIMIT",
        "STORE_NATIVE_FALLBACK",
    ] {
        env.unset(n);
    }
    let bar = args.first().is_some_and(|a| a == "cache") && args.iter().any(|a| a == "--bar");
    let (root, name) = place().unwrap_or_default();
    let mark = Path::new(&root).join(STAGE);
    let test = env.text("STORE_TEST_MODE") == "1"
        && std::fs::symlink_metadata(&mark).is_ok_and(|m| m.is_file() && !sys::is_link(&m))
        && sys::owned(&mark);
    let call = Call {
        args,
        env,
        root,
        name,
        test,
        hook,
        bar,
        end,
    };
    if fallback || call.root.is_empty() {
        return call.missing();
    }
    call.start()
}

/// The plugin root and the plugin's name, from this file's own real path, `<root>/scripts/` and the name with
/// `-store.exe` (ENT-2, ENT-3).
fn place() -> Option<(String, String)> {
    let me = std::env::current_exe().ok()?;
    let me = std::fs::canonicalize(&me).unwrap_or(me);
    let name = me
        .file_stem()?
        .to_str()?
        .strip_suffix("-store")?
        .to_string();
    let root = me.parent()?.parent()?.to_str()?;
    Some((
        paths::one_form(root).trim_end_matches('/').to_string(),
        name,
    ))
}

impl Call {
    fn arg(&self, i: usize) -> &str {
        self.args.get(i).map_or("", String::as_str)
    }

    /// The selection, in the sh shim's order (SEL-1 to SEL-5).
    fn start(mut self) -> u32 {
        let switch = self.env.text("STORE_HELPER");
        let forced = self.test && switch == "native";
        let (mut native, mut check) = (forced, false);
        if switch != "perl" && !forced {
            let list: Vec<&str> = match self.env.get("STORE_NATIVE_SUBS") {
                Some(l) if self.test => l.split_ascii_whitespace().collect(),
                _ => table::NATIVE.to_vec(),
            };
            native = pick::routed(list.iter().copied(), &self.args);
            // so that a fallback the routed calls take is told once a session
            check = !native && !list.is_empty() && self.hook && self.arg(1) == "SessionStart";
        }
        if native || check {
            let why = match self.native(forced) {
                Ok((target, file, asked)) if native => {
                    return self.run_native(target, &file, asked.as_ref());
                }
                Ok(_) => None,
                Err(why) => Some(why),
            };
            if let Some(why) = why {
                if forced {
                    return self.refused(why);
                }
                self.env.set("STORE_NATIVE_FALLBACK", why);
            }
        }
        self.run_perl()
    }

    /// SEL-2: a forced call that cannot run.
    fn refused(&self, why: Why) -> u32 {
        if self.hook {
            sys::drain(0);
        } else if !self.bar {
            say(&format!("REFUSED: helper-native {why}\n"));
            return 3;
        }
        0
    }

    // -------------------------------------------------------------- native

    /// Every check before a native start: the target, both Windows rows, the last probe's answer. What
    /// SEL-7 asks, too, when that applies.
    #[allow(clippy::type_complexity)]
    fn native(&self, forced: bool) -> Result<(&'static str, Native, Option<known::Native>), Why> {
        let target = self.target(forced)?;
        let (file, other) = self.files_for(target)?;
        if forced || !self.perl_there() {
            return Ok((target, file, None));
        }
        let known =
            |n: &Native| known::native(&self.env, &self.name, &n.program, n.script.as_deref());
        let own = known(&file);
        let other = other.map(|n| known(&n)).filter(|o| !o.same(&own));
        if self.known_bad(target, &own, other) {
            return Err(pick::EXEC_FAILED);
        }
        Ok((target, file, Some(own)))
    }

    /// SEL-7. A marker of either Windows file counts for both, so that this entry and the sh shim, which may
    /// see another processor, never run two kinds of helper on one machine. The main session start asks its
    /// own file, and the other one only to lift a marker of it, where this machine can run it: an ARM64
    /// Windows runs the amd64 file too. Each question ends with the hook's own time.
    fn known_bad(&self, target: &str, own: &known::Native, other: Option<known::Native>) -> bool {
        let asks = self.hook && self.arg(1) == "SessionStart" && self.arg(2) != "--page";
        let end = if self.hook {
            self.end.sooner(known::ALL_MS)
        } else {
            End::NEVER
        };
        let (a, b) = (own.clone(), other.clone());
        let marked = end.ask(move || (a.bad(), b.is_some_and(|b| b.bad())));
        let (own_bad, other_bad) = marked.unwrap_or_default();
        let mut bad = own_bad || other_bad;
        if asks {
            let (a, env) = (own.clone(), self.env.clone());
            bad |= end.ask(move || a.ask(&env, end)).unwrap_or(false);
            if let Some(o) = other.filter(|_| other_bad && target == pick::WINDOWS[1]) {
                let env = self.env.clone();
                end.ask(move || o.ask(&env, end));
            }
        }
        bad
    }

    /// TGT-1 to TGT-3.
    fn target(&self, forced: bool) -> Result<&'static str, Why> {
        let target = match self.env.get("STORE_TEST_UNAME") {
            Some(u) if self.test => pick::uname_target(
                u,
                self.env.text("PROCESSOR_ARCHITEW6432"),
                self.env.text("PROCESSOR_ARCHITECTURE"),
            )?,
            _ => sys::machine().ok_or(pick::PLATFORM)?,
        };
        if pick::WINDOWS.contains(&target) && !table::WINDOWS_ROUTED && !forced {
            return Err(pick::NOT_ROUTED);
        }
        Ok(target)
    }

    /// The target's file, and on Windows the other row's. There both rows must hold, checked in one order, so that this entry and
    /// the sh shim, which may see another processor, never pick two helpers on one machine (TGT-1).
    fn files_for(&self, target: &str) -> Result<(Native, Option<Native>), Why> {
        let file = format!("{}/scripts/native/MANIFEST", self.root);
        let text = std::fs::read(file).map_err(|_| pick::NO_BINARY)?;
        if !pick::WINDOWS.contains(&target) {
            return Ok((self.checked(&pick::line_for(&text, target)?)?, None));
        }
        let (mut own, mut other) = (None, None);
        let mut last: Option<(Line, Native)> = None;
        for t in pick::WINDOWS {
            let line = pick::line_for(&text, t)?;
            let native = match &last {
                Some((l, n)) if *l == line => n.clone(),
                _ => self.checked(&line)?,
            };
            *(if t == target { &mut own } else { &mut other }) = Some(native.clone());
            last = Some((line, native));
        }
        Ok((own.ok_or(pick::NO_BINARY)?, other))
    }

    /// MAN-2, MAN-3: the line's file is there and can be started by its name.
    fn checked(&self, line: &Line) -> Result<Native, Why> {
        let (Line::Exe { file } | Line::Interp { file, .. }) = line;
        let path = format!("{}/scripts/native/{file}", self.root);
        if !Path::new(&path).is_file() {
            return Err(pick::NO_BINARY);
        }
        let Line::Interp { command, min, .. } = line else {
            return if pick::named_exe(file) {
                Ok(Native {
                    program: path,
                    script: None,
                })
            } else {
                Err(pick::NOT_EXECUTABLE)
            };
        };
        let program = on_path(&self.env, command).ok_or(pick::NO_RUNTIME)?;
        let line = command_line(&program, &["--version".into()], Reader::Native);
        let start = Start {
            file: &program,
            line: line.ok_or(pick::NO_RUNTIME)?,
            env: &self.env,
            io: [Io::Nul, Io::Pipe, Io::Nul],
            helper: false,
        };
        let said = sys::start(start)
            .ok()
            .and_then(|k| k.says(self.end.sooner(VERSION_MS)));
        match said {
            Some(v) if pick::version_ge(&String::from_utf8_lossy(&v), min) => Ok(Native {
                program,
                script: Some(path),
            }),
            _ => Err(pick::NO_RUNTIME),
        }
    }

    fn run_native(&self, target: &str, file: &Native, asked: Option<&known::Native>) -> u32 {
        let mut env = self.env.clone();
        env.set("STORE_PLUGIN_ROOT", &self.root);
        env.set("STORE_ORIG_PERL5LIB", self.env.text("PERL5LIB"));
        env.set("STORE_ORIG_PERLLIB", self.env.text("PERLLIB"));
        if !self.test {
            env.unset("STORE_TEST_MODE");
        }
        if let Some(code) = self.stopped() {
            return code;
        }
        self.note(&format!("helper=native target={target}"));
        if self.hook {
            if let Some(parent) = parent_of_me() {
                let me = std::process::id();
                env.set("STORE_LAUNCHER_PARENT", &format!("{me}:{parent}"));
            }
            // what the helper has; its wait below counts again
            let left = self.end.left();
            if left == 0 {
                return 0;
            }
            let text = format!("{}.{}", left / 1000, left % 1000 / 100);
            env.set("STORE_HOOK_LIMIT", &text);
        }
        let args: Vec<String> = file.script.iter().chain(&self.args).cloned().collect();
        let Some(line) = command_line(&file.program, &args, Reader::Native) else {
            return self.not_started(&file.program, "an argument holds a NUL");
        };
        let quiet = if self.hook || self.bar {
            Io::Nul
        } else {
            Io::Own
        };
        let io = [Io::Own, Io::Own, quiet];
        let had = self.end.left();
        let kid = match sys::start(Start {
            file: &file.program,
            line,
            env: &env,
            io,
            helper: true,
        }) {
            Ok(kid) => kid,
            Err(e) => {
                if self.hook && matches!(e, Fail::File(_)) {
                    self.mark(asked);
                }
                return self.not_started(&file.program, &e.why().to_string());
            }
        };
        let ended = kid.helper(self.end);
        if self.hook {
            // the helper ends every hook with 0: any other end is the file's (HOOK-7, SEL-7), but for one
            // that this process's own slow start left no time to work in
            let its_own = match ended {
                Ended::Code(c) => c != 0,
                Ended::Late => u64::from(had) >= known::RUN_MS,
                Ended::Unknown => false,
            };
            if its_own && !sys::event_seen() {
                self.mark(asked);
            }
            return 0;
        }
        self.code(ended)
    }

    /// The marker of a hook's bad end, in the time a hook has for it.
    fn mark(&self, asked: Option<&known::Native>) {
        if let Some(a) = asked.cloned() {
            self.end.later(AFTER_MS).ask(move || a.mark());
        }
    }

    /// A command's exit code.
    fn code(&self, ended: Ended) -> u32 {
        match ended {
            _ if self.bar => 0,
            Ended::Code(c) => c,
            Ended::Late | Ended::Unknown => 1,
        }
    }

    /// A console event came before any helper ran: nothing is started (HOOK-5, CMD-2).
    fn stopped(&self) -> Option<u32> {
        let code = sys::stopped()?;
        Some(if self.hook || self.bar { 0 } else { code })
    }

    /// SEL-6, HOOK-7: a start that failed is never made up for in Perl.
    fn not_started(&self, file: &str, why: &str) -> u32 {
        if self.hook {
            sys::drain(0);
        }
        if self.hook || self.bar {
            return 0;
        }
        let me = self.name.clone() + "-store";
        let _ = writeln!(std::io::stderr(), "{me}: cannot start {file}: {why}");
        if Path::new(file).exists() { 126 } else { 127 }
    }

    // -------------------------------------------------------------- Perl

    fn main_pl(&self) -> String {
        format!("{}/helper/main.pl", self.root)
    }

    /// There is a Perl to fall back to, as far as its files say.
    fn perl_there(&self) -> bool {
        std::fs::File::open(self.main_pl()).is_ok() && perl::find(&self.env).is_some()
    }

    /// The arguments with each path as Perl takes one (CMD-3).
    fn posix(&self) -> Vec<String> {
        let words: Vec<Vec<u8>> = self.args.iter().map(|a| a.clone().into_bytes()).collect();
        let new = border::to_git_bash(&words).into_iter().zip(&self.args);
        let text = |b: Vec<u8>| String::from_utf8_lossy(&b).into_owned();
        new.map(|(new, was)| new.map_or_else(|| was.clone(), text))
            .collect()
    }

    fn run_perl(&self) -> u32 {
        let main_pl = self.main_pl();
        if std::fs::File::open(&main_pl).is_err() {
            return self.missing();
        }
        let Some(perl) = perl::find(&self.env) else {
            return self.missing();
        };
        let env = perl.env(&self.env);
        let usable = perl.usable(&env, self.end);
        if let Some(code) = self.stopped() {
            return code;
        }
        if !usable {
            return self.missing();
        }
        self.note(&format!(
            "helper=perl reason={}",
            env.text("STORE_NATIVE_FALLBACK")
        ));
        let mut args: Vec<String> = Vec::new();
        if self.hook {
            args.extend(["-e".into(), HOOK_PERL.into()]);
        }
        args.push(main_pl);
        args.extend(self.posix());
        let quiet = if self.hook || self.bar {
            Io::Nul
        } else {
            Io::Own
        };
        let started = command_line(&perl.file, &args, Reader::Msys).and_then(|line| {
            let io = [Io::Own, Io::Own, quiet];
            sys::start(Start {
                file: &perl.file,
                line,
                env: &env,
                io,
                helper: true,
            })
            .ok()
        });
        let Some(kid) = started else {
            return self.missing();
        };
        // no watchdog: Claude Code's own timeout ends a Perl hook (HOOK-8)
        let ended = kid.helper(End::NEVER);
        if !self.hook {
            return self.code(ended);
        }
        // one that did not run main.pl to its end leaves the row of a missing helper
        if ended == Ended::Code(0) || sys::event_seen() {
            0
        } else {
            self.missing()
        }
    }

    // -------------------------------------------------------------- no helper

    /// MISS-1.
    fn missing(&self) -> u32 {
        if self.hook {
            let payload = sys::drain(65536);
            let _ = self.row(&payload);
            return 0;
        }
        if self.bar {
            return 0;
        }
        say("REFUSED: helper-runtime\n");
        3
    }

    fn row(&self, payload: &[u8]) -> Option<()> {
        let watch = missing::watch(&self.env, &self.name)?;
        let dir = Path::new(&watch);
        if !missing::safe(&watch) {
            return None;
        }
        let plugin = std::fs::read(format!("{}/.claude-plugin/plugin.json", self.root));
        let sid = missing::sid(payload);
        let line = missing::Row {
            ts: &sys::stamp(),
            sid: &sid,
            pid: std::process::id(),
            version: &missing::version(&plugin.unwrap_or_default()),
            event: &missing::event(self.arg(1)),
        }
        .line();
        std::fs::create_dir_all(dir).ok()?;
        let file = dir.join(format!("{sid}.classic.jsonl"));
        // a new file, or this user's own regular one
        if let Ok(m) = std::fs::symlink_metadata(&file)
            && (!m.is_file() || sys::is_link(&m) || !sys::owned(&file))
        {
            return None;
        }
        sys::append_to(&file).ok()?.write_all(line.as_bytes()).ok()
    }

    /// SEAM-1: which helper the call picked, into a new file, in test mode only.
    fn note(&self, text: &str) {
        let file = self.env.text("STORE_RECORD_NOTE");
        if self.test && !file.is_empty() {
            let new = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(file);
            let _ = new.and_then(|mut f| f.write_all(format!("{text}\n").as_bytes()));
        }
    }
}

fn say(text: &str) {
    let mut out = std::io::stdout();
    let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
}

/// `<command>.exe` in a whole folder of PATH, never in the working folder.
fn on_path(env: &Env, command: &str) -> Option<String> {
    if command.is_empty() || command.contains(['/', '\\', ':']) {
        return None;
    }
    let file = if pick::named_exe(command) {
        command.to_string()
    } else {
        format!("{command}.exe")
    };
    env.text("PATH")
        .split(';')
        .filter_map(|d| paths::whole(d.trim_matches('"')))
        .map(|d| format!("{}/{file}", d.trim_end_matches('/')))
        .find(|p| Path::new(p).is_file())
}

fn parent_of_me() -> Option<u32> {
    sys::parent(std::process::id())
}
