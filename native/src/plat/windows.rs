//! Windows side of the platform layer (x86_64-pc-windows-gnu, aarch64-pc-windows-gnullvm).
//! Built on every step; every run waits for a Windows machine.
//!
//! - stderr in hook mode: SetStdHandle points the process's stderr at NUL (exit::err_line
//!   already writes nothing and the panic hook prints nothing; this covers a child that
//!   inherits it).
//! - Console events (W-PROC-4's console half): SetConsoleCtrlHandler. Ctrl-C stands for INT and
//!   Ctrl-Break, close and shutdown for TERM; logoff goes on to the next handler
//!   (plat::console_event_signal, pure, unit tested on every OS). Then exit.rs's signal path
//!   gives the codes: 143 for all of them while util::run waits (`child_wait`), 130 and 143 in
//!   `wait`, 130 and 143 anywhere else, 0 in hook mode. A registration that fails gives one
//!   stderr line in command mode.
//! - util::run's children (proc/run.rs): CREATE_NEW_PROCESS_GROUP, as unix's setpgrp, so a
//!   Ctrl-C at the console and a Ctrl-Break sent to this process's group do not reach them, and
//!   Job Objects with kill-on-close as their group. Keyboard Ctrl-Break and close still reach
//!   every process on the console: the handler marks the event (EVENT_SEEN) before it reads the
//!   catch, and proc::run waits for it (`await_console_event`) before it drops util::run's
//!   catch, so a child the event ended first does not turn 143 into 130 or the subcommand's exit.

use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::{GENERIC_WRITE, GetLastError, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Console::{
    CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT,
    STD_ERROR_HANDLE, SetConsoleCtrlHandler, SetStdHandle,
};
use windows_sys::core::BOOL;

// plat::console's numbers are wincon.h's (checked on every Windows build, so clippy's
// Windows targets in X-native hold them).
const _: () = assert!(
    super::console::CTRL_C == CTRL_C_EVENT
        && super::console::CTRL_BREAK == CTRL_BREAK_EVENT
        && super::console::CTRL_CLOSE == CTRL_CLOSE_EVENT
        && super::console::CTRL_LOGOFF == CTRL_LOGOFF_EVENT
        && super::console::CTRL_SHUTDOWN == CTRL_SHUTDOWN_EVENT
);

/// ACLs replace the umask (W-FS-1), in RW.
pub fn set_umask_077() {}

/// Hook mode: the process's stderr handle becomes NUL, so nothing reaches the caller's stderr
/// (std's stderr reads the handle on each write; a child started with an inherited stderr
/// gets NUL too, as fd 2 on unix). A failure leaves stderr as it was.
pub fn stderr_to_null() {
    let name: Vec<u16> = "NUL\0".encode_utf16().collect();
    // SAFETY: a NUL-terminated wide string that outlives the call; no security attributes,
    // no template. The handle is checked, then handed to SetStdHandle, which keeps it for the
    // life of the process.
    unsafe {
        let h = CreateFileW(
            name.as_ptr(),
            GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        );
        if h != INVALID_HANDLE_VALUE && !h.is_null() {
            SetStdHandle(STD_ERROR_HANDLE, h);
        }
    }
}

pub fn sigpipe_ignore() {}

pub fn sigpipe_default() {}

/// exit.rs's `on_signal`, for the console handler.
static ON_EVENT: std::sync::OnceLock<fn(i32)> = std::sync::OnceLock::new();

/// Set by the console handler, first thing, for an event it takes; read by
/// `await_console_event`. Never cleared: the handler ends the process.
static EVENT_SEEN: AtomicBool = AtomicBool::new(false);

/// The console handler. The system runs it on a new thread of this process, so it may lock,
/// allocate and exit, as unix's signal thread does. An event that stands for INT or TERM is
/// marked (EVENT_SEEN), then goes to exit.rs's signal path, which ends the process (it does
/// not return); any other event, or one before `signal_thread`, goes on to the next handler
/// (the system's default).
unsafe extern "system" fn on_console_event(event: u32) -> BOOL {
    match (super::console_event_signal(event), ON_EVENT.get()) {
        (Some(sig), Some(on)) => {
            EVENT_SEEN.store(true, Ordering::SeqCst);
            on(sig);
            1
        }
        _ => 0,
    }
}

/// Installs the console handler for Ctrl-C, Ctrl-Break, close and shutdown (W-PROC-4). A
/// Ctrl-C ignored at start (a parent's CREATE_NEW_PROCESS_GROUP or
/// `SetConsoleCtrlHandler(NULL, TRUE)`, inherited) stays ignored: the system then calls no
/// handler for it, and this file never clears that flag (no API reads it, so it could not be
/// put back). Ctrl-Break and close cannot be ignored. A registration the system refuses gives
/// one stderr line (command mode; exit::err_line writes nothing in hook mode), and the events
/// then take the system's default (the process ends, no clean-ups).
pub fn signal_thread(on: fn(i32)) {
    let _ = ON_EVENT.set(on);
    // SAFETY: registers a handler with the system's signature; it stays registered for the
    // life of the process. GetLastError reads this thread's last error, right after the call.
    let failed = unsafe {
        if SetConsoleCtrlHandler(Some(on_console_event), 1) == 0 {
            Some(GetLastError())
        } else {
            None
        }
    };
    if let Some(e) = failed {
        crate::exit::err_line(&format!(
            "{}: cannot install the console handler (SetConsoleCtrlHandler error {e})",
            crate::exit::sub_name()
        ));
    }
}

/// proc::run, after the child ended and before it drops util::run's catch: waits while
/// plat::console_wait_more says so (this process's handler has started, or the child ended
/// with STATUS_CONTROL_C_EXIT and the handler may still come), in 10 ms steps.
pub fn await_console_event(child_exit: i32) {
    let t0 = std::time::Instant::now();
    while super::console_wait_more(child_exit, EVENT_SEEN.load(Ordering::SeqCst), t0.elapsed()) {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// unix catches an exit signal ignored at start while a catch names it; Windows keeps an
/// ignored Ctrl-C ignored (see `signal_thread`).
pub fn catch_ignored_exit_signals(_mask: u32) {}

/// Ends the process now with `code` (exit.rs's last resort): TerminateProcess on this
/// process, no DLL detach, no clean-ups.
pub fn hard_exit(code: i32) -> ! {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
    // SAFETY: the pseudo handle of this process; TerminateProcess ends it.
    unsafe {
        TerminateProcess(GetCurrentProcess(), code as u32);
    }
    crate::exit::abort_after_terminate()
}

/// A console event outside a catch (command mode): no signal to die by on Windows, so the
/// process ends now with 128 + the signal it stands for (130 for Ctrl-C, 143 for the others,
/// W-PROC-4's "anywhere else"), as a death by the signal: no stdout flush.
pub fn die_by_signal(sig: i32) {
    hard_exit(128 + sig)
}

/// No process groups on Windows: proc::run's Job Object is its clean-up.
pub fn term_group(_pgid: i32) {}

/// The test seam's `signal=` with a unix signal name: none on Windows.
pub fn signal_self(_name: &str) -> bool {
    false
}

/// The test seam's `signal=CTRL_C` (and CTRL_BREAK, CTRL_CLOSE, ...): the console handler runs
/// on a new thread of this process, as the system runs it. False for an event the handler
/// does not take (the seam then panics rather than end the process another way). Since the
/// seam calls the handler itself, it first checks that the system holds it: removing a handler
/// the system's list does not hold fails, so a removal that works (the handler is then added
/// back) shows `signal_thread` registered it; a check that fails panics (exit 70, not the
/// event's code). The OS's own delivery is the runbook's Ctrl-Break line
/// (tools/native-console-check).
pub fn console_event_self(event: u32) -> bool {
    if super::console_event_signal(event).is_none() || ON_EVENT.get().is_none() {
        return false;
    }
    // SAFETY: removes, then adds back, the handler `signal_thread` registered.
    let held = unsafe {
        SetConsoleCtrlHandler(Some(on_console_event), 0) != 0
            && SetConsoleCtrlHandler(Some(on_console_event), 1) != 0
    };
    if !held {
        panic!("STORE_TEST_NATIVE_DO: the console handler is not registered with the system");
    }
    std::thread::Builder::new()
        .name("console-event".into())
        // SAFETY: the handler takes any event value; it is the one SetConsoleCtrlHandler holds.
        .spawn(move || unsafe { on_console_event(event) })
        .is_ok()
}
