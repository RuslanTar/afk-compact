//! The stub helper of the launcher cases on Windows: tests/launcher/SPEC.md section 11, as
//! tests/launcher/stub-helper is for a shell. Its own file name picks the role (helper, perl, node).

#![allow(clippy::disallowed_methods, clippy::zombie_processes)]

use std::io::{Read, Write};
use std::time::Duration;

const CHECK: &str = "exit($] < 5.028 ? 1 : 0)";

fn env(name: &str) -> String {
    std::env::var_os(name).map_or_else(String::new, |v| v.to_string_lossy().into_owned())
}

fn say(b: &[u8]) {
    let mut out = std::io::stdout();
    if out.write_all(b).and_then(|()| out.flush()).is_err() {
        std::process::exit(141);
    }
}

fn stdin() -> Vec<u8> {
    let mut b = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut b);
    b
}

fn append(file: &str, text: &str) {
    let f = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(file);
    f.and_then(|mut f| f.write_all(text.as_bytes())).unwrap();
}

fn helper(args: &[String]) {
    let (root, why) = (env("STORE_PLUGIN_ROOT"), env("STORE_NATIVE_FALLBACK"));
    say(format!("stub {} root={root} fallback={why}\n", args.join(" ")).as_bytes());
}

fn main() {
    let mut args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let me = std::env::current_exe().unwrap();
    let role = me.file_stem().unwrap().to_string_lossy().to_lowercase();
    if role == "perl" {
        args = msys::args().unwrap_or(args);
    }
    if args == ["sleep"] {
        // the child of `leave-child`, `slow-child` and `wait-signals`
        std::thread::sleep(Duration::from_secs(30));
        return;
    }
    let orders = env("STUB_DO");
    let orders: Vec<&str> = orders.split_whitespace().collect();
    let first = |args: &[String]| args.first().cloned().unwrap_or_default();
    let answers = env("STORE_TEST_ANSWER_OUT");
    if role != "perl" && env("STORE_TEST_MODE") == "1" && !answers.is_empty() {
        let new = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(answers);
        let _ = new.and_then(|mut f| f.write_all(b"native\n"));
    }
    match role.as_str() {
        "perl" => {
            let old = env("STUB_PERL_OLD") == "1";
            if first(&args) == "-e" {
                let code = args.get(1).cloned().unwrap_or_default();
                if code == CHECK {
                    if orders.contains(&"slow-check") {
                        if let Some(f) = orders.iter().find_map(|o| o.strip_prefix("pid:")) {
                            append(f, &format!("{}\n", std::process::id()));
                        }
                        std::thread::sleep(Duration::from_secs(5));
                    }
                    std::process::exit(i32::from(old));
                }
                if code.contains("$]") {
                    std::process::exit(2);
                }
                args.drain(..2.min(args.len()));
            } else if old {
                say(b"REFUSED: helper-runtime\n");
                std::process::exit(3);
            }
            let fallback = env("STORE_NATIVE_FALLBACK");
            say(format!("perl {} fallback={fallback}\n", args.join(" ")).as_bytes());
            args.drain(..1.min(args.len()));
        }
        "node" => {
            let version = env("STUB_NODE_VERSION");
            if first(&args) == "--version" {
                if let Some(n) = version.strip_prefix("exit:") {
                    std::process::exit(n.parse().unwrap());
                }
                let (version, more) = version.split_once(" flood:").unwrap_or((&version, "0"));
                let v = match version {
                    "" => "v20.11.1",
                    v => v,
                };
                say(format!("{v}\n").as_bytes());
                say(&vec![b'x'; more.parse().unwrap()]);
                return;
            }
            say(format!("node {}\n", first(&args)).as_bytes());
            args.drain(..1.min(args.len()));
            helper(&args);
        }
        // the probe's start (SEL-7): a usage line and 64, before anything is read or written
        _ if args.is_empty() => {
            let other = env("STUB_PROBE");
            if other == "hang" {
                std::thread::sleep(Duration::from_secs(30));
            }
            eprintln!("usage: stub <subcommand>");
            std::process::exit(other.parse().unwrap_or(64));
        }
        _ => helper(&args),
    }
    let copies = orders.iter().any(|o| o.starts_with("stdin:"));
    if first(&args) == "hook" && !copies {
        say(&[b"stdin=", stdin().as_slice(), b"\n"].concat());
    }
    let mut pids = None;
    for o in orders {
        let (word, arg) = o.split_once(':').unwrap_or((o, ""));
        match word {
            "pid" => {
                append(arg, &format!("{}\n", std::process::id()));
                pids = Some(arg);
            }
            "stdin" => std::fs::write(arg, stdin()).unwrap(),
            "argv" => {
                let all: String = args.iter().map(|a| format!("{a}\0")).collect();
                std::fs::write(arg, all).unwrap();
            }
            "cat" => say(&std::fs::read(arg).unwrap()),
            "env" => {
                for n in arg.split(',').filter(|n| !n.is_empty()) {
                    let text = match std::env::var_os(n) {
                        Some(v) => format!("env {n}={}\n", v.to_string_lossy()),
                        None => format!("env {n} unset\n"),
                    };
                    say(text.as_bytes());
                }
            }
            "stderr" => eprintln!("stub stderr line"),
            "exit" => std::process::exit(arg.parse().unwrap()),
            "sigpipe" => std::process::exit(141),
            "term" => std::process::exit(143),
            "kill" => std::process::exit(137),
            "hang" | "ignore-term" => std::thread::sleep(Duration::from_secs(30)),
            "slow-child" | "wait-signals" => wait(word == "wait-signals", pids),
            // it keeps this process's streams open
            "leave-child" => {
                let me = std::env::current_exe().unwrap();
                let c = std::process::Command::new(me).arg("sleep").spawn().unwrap();
                append(pids.unwrap(), &format!("{}\n", c.id()));
            }
            _ => {}
        }
    }
}

/// A 30 s child, its pid in the `pid:` file, a line once the handler stands; a console event ends the
/// child, and the code is 130 after Ctrl-C while `own` (wait-signals), else 143.
fn wait(own: bool, pids: Option<&str>) {
    console::watch();
    let mut c = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("sleep")
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    if let Some(f) = pids {
        append(f, &format!("{}\n", c.id()));
    }
    say(if own { b"waiting\n" } else { b"ready\n" });
    loop {
        let seen = console::seen();
        if seen != 0 {
            let _ = c.kill();
            let _ = c.wait();
            std::process::exit(if own && seen == 1 { 130 } else { 143 });
        }
        if !matches!(c.try_wait(), Ok(None)) && !console::soon() {
            std::process::exit(0);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The arguments as Git Bash's programs read their command line (Cygwin's start, for words in quotes): a
/// backslash stands before a quote or another one, and an empty pair of single quotes in front of a
/// word is nothing. argv-non-ascii shows the same words through the real Perl.
#[cfg(windows)]
mod msys {
    unsafe extern "system" {
        fn GetCommandLineW() -> *const u16;
    }

    pub fn args() -> Option<Vec<String>> {
        // SAFETY: the process's own command line, NUL-ended, never freed.
        let line = unsafe {
            let p = GetCommandLineW();
            let n = (0..).take_while(|&i| *p.add(i) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
        };
        let mut rest = line.strip_prefix('"')?.split_once('"')?.1;
        let mut out = Vec::new();
        while let Some(r) = rest.strip_prefix(' ') {
            let mut chars = r.strip_prefix("''").unwrap_or(r).strip_prefix('"')?.chars();
            let mut word = String::new();
            loop {
                match chars.next()? {
                    '"' => break,
                    '\\' if chars.as_str().starts_with(['\\', '"']) => word.push(chars.next()?),
                    c => word.push(c),
                }
            }
            out.push(word);
            rest = chars.as_str();
        }
        Some(out)
    }
}

#[cfg(not(windows))]
mod msys {
    pub fn args() -> Option<Vec<String>> {
        None
    }
}

#[cfg(windows)]
mod console {
    use std::sync::atomic::{AtomicU32, Ordering};
    use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
    use windows_sys::core::BOOL;

    static SEEN: AtomicU32 = AtomicU32::new(0);

    /// The event's number and one: Ctrl-C is 1, Ctrl-Break 2, close 3.
    unsafe extern "system" fn on_event(event: u32) -> BOOL {
        SEEN.store(event + 1, Ordering::SeqCst);
        1
    }

    pub fn watch() {
        // SAFETY: registers a handler with the system's signature, for the life of the process.
        unsafe { SetConsoleCtrlHandler(Some(on_event), 1) };
    }

    pub fn seen() -> u32 {
        SEEN.load(Ordering::SeqCst)
    }

    /// The child shares the console and may end by the event before this process's handler ran.
    pub fn soon() -> bool {
        std::thread::sleep(std::time::Duration::from_millis(500));
        seen() != 0
    }
}

#[cfg(not(windows))]
mod console {
    pub fn watch() {}

    pub fn seen() -> u32 {
        0
    }

    pub fn soon() -> bool {
        false
    }
}
