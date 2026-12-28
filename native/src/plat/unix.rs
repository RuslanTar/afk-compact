//! unix (macOS, Linux musl) side of the platform layer. Every `libc::` name here is on the
//! no-network gate's libc allow list for this file (native/netgate.tsv).

/// umask 077 before anything is written (plugin/helper/main.pl:29).
pub fn set_umask_077() {
    // SAFETY: umask only swaps the process's file mode mask.
    unsafe {
        libc::umask(0o077);
    }
}

/// Hook mode: fd 2 becomes /dev/null, so nothing at all reaches the caller's stderr.
pub fn stderr_to_null() {
    // SAFETY: plain fd calls on a path literal; a failure leaves stderr as it was, and
    // exit::err_line writes nothing in hook mode anyway.
    unsafe {
        let fd = libc::open(c"/dev/null".as_ptr(), libc::O_WRONLY | libc::O_CLOEXEC);
        if fd >= 0 && fd != 2 {
            libc::dup2(fd, 2);
            libc::close(fd);
        }
    }
}

/// Hook mode: a write to a closed pipe fails with EPIPE instead of killing the process.
pub fn sigpipe_ignore() {
    // SAFETY: sets the disposition of one signal.
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
    }
}

/// Command mode: SIGPIPE at its default, as Perl has it (`store status | head -1` ends the
/// helper by the signal, with no stderr line). Rust starts every program with SIGPIPE ignored.
pub fn sigpipe_default() {
    // SAFETY: sets the disposition of one signal.
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
}

/// The write end of the signal pipe; the handler's only state.
static SIG_PIPE_W: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

/// The handler for TERM, INT and HUP: one byte (the signal number) into the pipe. write(2) is
/// async-signal-safe; a full pipe drops the byte (the first signal is already on its way).
extern "C" fn on_exit_signal(sig: libc::c_int) {
    let fd = SIG_PIPE_W.load(std::sync::atomic::Ordering::Relaxed);
    if fd >= 0 {
        let b = sig as u8;
        // SAFETY: writes one byte from a live stack slot to an fd this module owns.
        unsafe {
            libc::write(fd, (&b as *const u8).cast(), 1);
        }
    }
}

/// Catches TERM, INT and HUP (each one not ignored at start) with a handler that writes the
/// signal number to a pipe, and
/// starts one thread that reads the pipe and calls `on` with the number. `on` runs in a normal
/// thread, not in the handler, so it may lock, allocate and exit.
///
/// A handler, not a blocked mask with sigwait: a child started with std::process::Command
/// keeps the parent's blocked mask (probed with Rust 1.99.1 on macOS, a `process_group(0)`
/// child: TERM, INT and HUP stayed blocked, so util::run's TERM to the group did nothing),
/// while a caught signal is back at its default in the child after exec.
pub fn signal_thread(on: fn(i32)) {
    let mut fds = [0 as libc::c_int; 2];
    // SAFETY: pipe fills two fds; fcntl only sets flags on them.
    unsafe {
        if libc::pipe(fds.as_mut_ptr()) != 0 {
            return;
        }
        for fd in fds {
            libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
        }
        let fl = libc::fcntl(fds[1], libc::F_GETFL);
        libc::fcntl(fds[1], libc::F_SETFL, fl | libc::O_NONBLOCK);
    }
    SIG_PIPE_W.store(fds[1], std::sync::atomic::Ordering::Relaxed);
    let rd = fds[0];
    let started = std::thread::Builder::new()
        .name("signals".into())
        .spawn(move || {
            loop {
                let mut b = 0u8;
                // SAFETY: reads one byte into a live stack slot.
                let n = unsafe { libc::read(rd, (&mut b as *mut u8).cast(), 1) };
                if n == 1 {
                    on(i32::from(b));
                } else if n == 0 {
                    return;
                }
            }
        });
    if started.is_err() {
        return;
    }
    let mut ignored = 0u32;
    for (bit, sig) in EXIT_SIGNALS.iter().enumerate() {
        // A signal ignored at start (INT in a background job) stays ignored, as in Perl,
        // which changes a disposition only where its code sets %SIG.
        // SAFETY: sigaction is plain data; a null new action only reads the old one.
        let was_ignored = unsafe {
            let mut old: libc::sigaction = std::mem::zeroed();
            libc::sigaction(*sig, std::ptr::null(), &mut old) == 0
                && old.sa_sigaction == libc::SIG_IGN
        };
        if was_ignored {
            ignored |= 1 << bit;
        } else {
            catch(*sig);
        }
    }
    IGNORED_AT_START.store(ignored, std::sync::atomic::Ordering::Relaxed);
    HANDLERS_READY.store(true, std::sync::atomic::Ordering::Relaxed);
}

const EXIT_SIGNALS: [libc::c_int; 3] = [libc::SIGTERM, libc::SIGINT, libc::SIGHUP];
static IGNORED_AT_START: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static HANDLERS_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn catch(sig: libc::c_int) {
    // SAFETY: sigaction is plain data, filled before use; the handler only calls write.
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = on_exit_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
        libc::sigemptyset(&mut sa.sa_mask);
        sa.sa_flags = libc::SA_RESTART;
        libc::sigaction(sig, &sa, std::ptr::null_mut());
    }
}

/// `mask` bit i set: EXIT_SIGNALS[i] (TERM, INT, HUP, the order of exit::SIGNALS) is named by a
/// live exit::SignalCatch, so one ignored at start is caught now (util::run's and wait's
/// `local $SIG{...}`); bit clear: one ignored at start is ignored again.
pub fn catch_ignored_exit_signals(mask: u32) {
    if !HANDLERS_READY.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let ignored = IGNORED_AT_START.load(std::sync::atomic::Ordering::Relaxed);
    for (bit, sig) in EXIT_SIGNALS.iter().enumerate() {
        if ignored & (1 << bit) == 0 {
            continue;
        }
        if mask & (1 << bit) != 0 {
            catch(*sig);
        } else {
            // SAFETY: sets the disposition of one signal back to ignored.
            unsafe {
                libc::signal(*sig, libc::SIG_IGN);
            }
        }
    }
}

/// Ends the process now with `code`: no clean-ups, no atexit handlers, no stdout flush (the
/// exit routine's last resort, as Perl's POSIX::_exit).
pub fn hard_exit(code: i32) -> ! {
    // SAFETY: _exit ends the process; it cannot fail.
    unsafe { libc::_exit(code) }
}

/// After the clean-ups: TERM, INT or HUP back at its default and sent again to this process,
/// so the caller sees a death by that signal, as with Perl. Returns only if the process
/// outlives it (then the caller exits with 128 + the signal).
pub fn die_by_signal(sig: i32) {
    // SAFETY: sets one signal's disposition and sends it to this process.
    unsafe {
        libc::signal(sig, libc::SIG_DFL);
        libc::kill(libc::getpid(), sig);
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
}

/// TERM to a process group, then to its leader (exit.rs `Cleanup::KillGroup`; util::run's
/// `$reap`: `kill 'TERM', -$pid; kill 'TERM', $pid`). The group is the child's own
/// (`process_group(0)`), so its id is the leader's pid; the second kill reaches a leader that
/// has left the group.
pub fn term_group(pgid: i32) {
    if pgid > 1 {
        // SAFETY: sends signals; a group or process that is gone gives ESRCH, ignored.
        unsafe {
            libc::kill(-pgid, libc::SIGTERM);
            libc::kill(pgid, libc::SIGTERM);
        }
    }
}

/// proc::run's wait for a console event's handler after a child ended: Windows only.
pub fn await_console_event(_child_exit: i32) {}

/// Sends a signal to this whole process (not one thread), by name: PIPE, TERM, INT, HUP,
/// KILL. The test seam's `signal=` action (seams.rs). False for another name.
pub fn signal_self(name: &str) -> bool {
    let sig = match name {
        "PIPE" => libc::SIGPIPE,
        "TERM" => libc::SIGTERM,
        "INT" => libc::SIGINT,
        "HUP" => libc::SIGHUP,
        "KILL" => libc::SIGKILL,
        _ => return false,
    };
    // SAFETY: getpid cannot fail; kill sends the signal to this process.
    unsafe {
        libc::kill(libc::getpid(), sig);
    }
    true
}

#[cfg(test)]
mod tests {
    #[test]
    fn exit_signals_follow_exit_rs() {
        let ours: Vec<i32> = super::EXIT_SIGNALS.to_vec();
        assert_eq!(ours, crate::exit::SIGNALS);
    }
}
