//! The entry's Windows calls: what it reads of its own process, the programs it starts, the console.

use super::words::Env;
use std::fs::{File, OpenOptions};
use std::io::{Error, Read, Result};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use windows_sys::Win32::Foundation::{
    DUPLICATE_SAME_ACCESS, DuplicateHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_SHARE_READ, FILE_SHARE_WRITE,
};
use windows_sys::Win32::System::Console::{
    CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, CTRL_SHUTDOWN_EVENT, GetConsoleCP,
    GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetConsoleCtrlHandler,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::SystemInformation::{
    GetSystemTimeAsFileTime, IMAGE_FILE_MACHINE, IMAGE_FILE_MACHINE_AMD64, IMAGE_FILE_MACHINE_ARM64,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, ExitProcess, GetCurrentProcess,
    GetExitCodeProcess, GetProcessTimes, INFINITE, InitializeProcThreadAttributeList,
    IsWow64Process2, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION, ResumeThread,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute,
    WaitForSingleObject,
};
use windows_sys::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
};
use windows_sys::core::BOOL;

/// Ends the process with the helper's whole 32-bit code.
pub fn leave(code: u32) -> ! {
    // SAFETY: no precondition; it does not return.
    unsafe { ExitProcess(code) }
}

// ------------------------------------------------------------------ what this process was given

/// The arguments after the program's name, a lone surrogate as U+FFFD (CMD-3).
pub fn args() -> Vec<String> {
    std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect()
}

/// The whole environment, in the same way.
#[allow(clippy::disallowed_methods)] // the entry's one reader of the environment
pub fn env() -> Env {
    Env::of(std::env::vars_os().map(|(k, v)| {
        (
            k.to_string_lossy().into_owned(),
            v.to_string_lossy().into_owned(),
        )
    }))
}

/// Reads stdin to its end; the first `keep` bytes. A closed stdin is an empty one.
pub fn drain(keep: usize) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut buf = vec![0u8; 65536];
    let mut stdin = std::io::stdin().lock();
    while let Ok(n @ 1..) = stdin.read(&mut buf) {
        let room = keep - kept.len();
        kept.extend_from_slice(&buf[..n.min(room)]);
    }
    kept
}

/// This machine's own processor, whatever this program was built for (TGT-1).
pub fn machine() -> Option<&'static str> {
    let (mut process, mut native): (IMAGE_FILE_MACHINE, IMAGE_FILE_MACHINE) = (0, 0);
    // SAFETY: the pseudo handle of this process; both results are ours.
    if unsafe { IsWow64Process2(GetCurrentProcess(), &mut process, &mut native) } == 0 {
        return None;
    }
    match native {
        IMAGE_FILE_MACHINE_AMD64 => Some(super::pick::WINDOWS[0]),
        IMAGE_FILE_MACHINE_ARM64 => Some(super::pick::WINDOWS[1]),
        _ => None,
    }
}

// ------------------------------------------------------------------ the clock

fn ticks(t: FILETIME) -> i64 {
    (i64::from(t.dwHighDateTime) << 32) | i64::from(t.dwLowDateTime)
}

fn now() -> FILETIME {
    let mut t = FILETIME::default();
    // SAFETY: fills the structure.
    unsafe { GetSystemTimeAsFileTime(&mut t) };
    t
}

/// How long this process has run, in ms; 0 when that cannot be told.
pub fn age_ms() -> i64 {
    let mut t = [FILETIME::default(); 4];
    let [born, ended, kernel, user] = &mut t;
    // SAFETY: the pseudo handle of this process; four structures to fill.
    let ok = unsafe { GetProcessTimes(GetCurrentProcess(), born, ended, kernel, user) };
    if ok == 0 {
        return 0;
    }
    ((ticks(now()) - ticks(t[0])) / 10_000).max(0)
}

/// Now, in this machine's zone: `2026-11-18T09:08:07+03:00`.
pub fn stamp() -> String {
    let (utc, mut u, mut l, mut local) = (
        now(),
        Default::default(),
        Default::default(),
        FILETIME::default(),
    );
    // SAFETY: every structure is ours; no zone given is the machine's own.
    unsafe {
        FileTimeToSystemTime(&utc, &mut u);
        if SystemTimeToTzSpecificLocalTime(std::ptr::null(), &u, &mut l) == 0 {
            l = u;
        }
        SystemTimeToFileTime(&l, &mut local);
    }
    // (the local time has no part of a millisecond)
    let off = ((ticks(local) - ticks(utc)) as f64 / 600_000_000.0).round() as i64;
    let (sign, off) = if off < 0 { ('-', -off) } else { ('+', off) };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{sign}{:02}:{:02}",
        l.wYear,
        l.wMonth,
        l.wDay,
        l.wHour,
        l.wMinute,
        l.wSecond,
        off / 60,
        off % 60
    )
}

// ------------------------------------------------------------------ files

pub fn is_link(m: &std::fs::Metadata) -> bool {
    m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

/// The file itself, not what a link there names, is owned by this user.
pub fn owned(p: &Path) -> bool {
    super::owner::is_token_user(p).unwrap_or(false)
}

/// The folder opened so that it can be neither renamed nor deleted while the handle lives.
pub fn hold_dir(p: &Path) -> Result<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(p)
}

/// The file opened for additions alone: one write goes to its end whole, beside another writer's.
pub fn append_to(p: &Path) -> Result<File> {
    OpenOptions::new()
        .append(true)
        .create(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(p)
}

// ------------------------------------------------------------------ the programs it starts

/// What a started program gets as one of its three streams.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Io {
    /// This process's own, as it is: no byte passes through the entry (HOOK-2, HOOK-3). One that is
    /// closed is the null device.
    Own,
    Nul,
    /// A pipe, read after the program's end (stdout only).
    Pipe,
}

pub struct Start<'a> {
    pub file: &'a str,
    pub line: Vec<u16>,
    pub env: &'a Env,
    /// stdin, stdout, stderr
    pub io: [Io; 3],
}

/// A started program in a job of its own, which ends all of it when this process ends (HOOK-6, CMD-4)
/// or when the last handle of the job is closed: on drop.
pub struct Kid {
    process: OwnedHandle,
    job: OwnedHandle,
    out: Option<File>,
}

/// The job a console event ends (`guard`); 0: none yet.
static JOB: AtomicUsize = AtomicUsize::new(0);
static HOOK: AtomicBool = AtomicBool::new(false);
static EVENT: AtomicBool = AtomicBool::new(false);

fn raw(h: &impl AsRawHandle) -> HANDLE {
    h.as_raw_handle().cast()
}

/// A handle a child may inherit: a copy of `h`.
fn inheritable(h: HANDLE) -> Result<OwnedHandle> {
    let mut out: HANDLE = std::ptr::null_mut();
    // SAFETY: both process handles are this process's pseudo handle; `out` is filled on success and is
    // then this function's own.
    unsafe {
        let me = GetCurrentProcess();
        if DuplicateHandle(me, h, me, &mut out, 0, 1, DUPLICATE_SAME_ACCESS) == 0 {
            return Err(Error::last_os_error());
        }
        Ok(OwnedHandle::from_raw_handle(out.cast()))
    }
}

fn null_device() -> Result<OwnedHandle> {
    let nul = OpenOptions::new().read(true).write(true).open("NUL")?;
    inheritable(raw(&nul))
}

fn stream(io: Io, std: u32, out: &mut Option<File>) -> Result<OwnedHandle> {
    match io {
        Io::Nul => null_device(),
        Io::Pipe => {
            let (r, w) = std::io::pipe()?;
            *out = Some(File::from(OwnedHandle::from(r)));
            inheritable(raw(&w))
        }
        Io::Own => {
            // SAFETY: asks for one of this process's three handles; not ours to close.
            let h = unsafe { GetStdHandle(std) };
            if h.is_null() || h == INVALID_HANDLE_VALUE {
                return null_device();
            }
            inheritable(h).or_else(|_| null_device())
        }
    }
}

/// A file's name for the system: one past the 260 characters of old takes the `\\?\` form (W-PATH-6).
fn name_of(file: &str) -> Vec<u16> {
    let long = file.encode_utf16().count() >= 248;
    let p = file.replace('/', "\\");
    let p = match p.strip_prefix(r"\\") {
        Some(share) if long => format!(r"\\?\UNC\{share}"),
        None if long => format!(r"\\?\{p}"),
        _ => p,
    };
    p.encode_utf16().chain([0]).collect()
}

/// The attribute list of a start, freed on drop.
struct List(Vec<usize>);

impl List {
    /// One attribute: the handles the child inherits, and no other.
    fn of(handles: &[HANDLE; 3]) -> Result<List> {
        let mut size = 0;
        // SAFETY: with no list the call says only how large one is.
        unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size) };
        let mut l = vec![0usize; size.div_ceil(size_of::<usize>()).max(1)];
        // SAFETY: `l` holds `size` bytes; `handles` lives until the start is made (the caller's).
        unsafe {
            if InitializeProcThreadAttributeList(l.as_mut_ptr().cast(), 1, 0, &mut size) == 0 {
                return Err(Error::last_os_error());
            }
            let l = List(l);
            let ok = UpdateProcThreadAttribute(
                l.0.as_ptr().cast_mut().cast(),
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                handles.as_ptr().cast(),
                size_of_val(handles),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if ok == 0 {
                Err(Error::last_os_error())
            } else {
                Ok(l)
            }
        }
    }
}

impl Drop for List {
    fn drop(&mut self) {
        // SAFETY: `of` initialized it.
        unsafe { DeleteProcThreadAttributeList(self.0.as_mut_ptr().cast()) };
    }
}

/// Starts the program suspended, puts it into its job, lets it run. An error: it has not run.
pub fn start(s: Start) -> Result<Kid> {
    let mut out = None;
    let io = [
        stream(s.io[0], STD_INPUT_HANDLE, &mut out)?,
        stream(s.io[1], STD_OUTPUT_HANDLE, &mut out)?,
        stream(s.io[2], STD_ERROR_HANDLE, &mut out)?,
    ];
    let handles = [raw(&io[0]), raw(&io[1]), raw(&io[2])];
    let list = List::of(&handles)?;
    let (name, block, mut line) = (name_of(s.file), s.env.block(), s.line);
    let mut si = STARTUPINFOEXW::default();
    si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput = handles[0];
    si.StartupInfo.hStdOutput = handles[1];
    si.StartupInfo.hStdError = handles[2];
    si.lpAttributeList = list.0.as_ptr().cast_mut().cast();
    let mut flags = CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT;
    // SAFETY: no precondition. 0: this process has no console, and a program of the console kind would
    // open a window of its own.
    if unsafe { GetConsoleCP() } == 0 {
        flags |= CREATE_NO_WINDOW;
    }
    let mut pi = PROCESS_INFORMATION::default();
    // SAFETY: every text is NUL-ended and lives past the call, `line` is ours to write, the block has
    // its two NULs, and the startup info, its list and the handles live past the call too.
    let ok = unsafe {
        CreateProcessW(
            name.as_ptr(),
            line.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            flags,
            block.as_ptr().cast(),
            std::ptr::null(),
            &si.StartupInfo,
            &mut pi,
        )
    };
    if ok == 0 {
        return Err(Error::last_os_error());
    }
    // SAFETY: both handles are this function's own from here on.
    let (process, thread) = unsafe {
        (
            OwnedHandle::from_raw_handle(pi.hProcess.cast()),
            OwnedHandle::from_raw_handle(pi.hThread.cast()),
        )
    };
    let run = || -> Result<OwnedHandle> {
        // SAFETY: a new job without a name, checked before it is owned; the handles are live.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Err(Error::last_os_error());
            }
            let job = OwnedHandle::from_raw_handle(job.cast());
            let inside = ends_with_handle(&job, true)
                && AssignProcessToJobObject(raw(&job), raw(&process)) != 0;
            if !inside || ResumeThread(raw(&thread)) == u32::MAX {
                return Err(Error::last_os_error());
            }
            Ok(job)
        }
    };
    match run() {
        Ok(job) => Ok(Kid { process, job, out }),
        Err(e) => {
            // SAFETY: the process is ours and has run nothing.
            unsafe { TerminateProcess(raw(&process), 1) };
            Err(e)
        }
    }
}

fn ends_with_handle(job: &OwnedHandle, on: bool) -> bool {
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    if on {
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    }
    // SAFETY: the structure of this class, with its size.
    unsafe {
        SetInformationJobObject(
            raw(job),
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            size_of_val(&info) as u32,
        ) != 0
    }
}

impl Kid {
    /// Its exit code, once it has ended within `ms`; None: it still runs.
    fn code(&self, ms: u32) -> Option<u32> {
        let mut code = 0;
        // SAFETY: the handle is the program's and lives as long as `self`.
        unsafe {
            (WaitForSingleObject(raw(&self.process), ms) == WAIT_OBJECT_0
                && GetExitCodeProcess(raw(&self.process), &mut code) != 0)
                .then_some(code)
        }
    }

    fn end(&self) {
        // SAFETY: the job's handle lives as long as `self`.
        unsafe { TerminateJobObject(raw(&self.job), 1) };
    }

    /// For a question: its exit code when it ends within `ms`. Nothing of it runs afterwards.
    pub fn ends_within(self, ms: u32) -> Option<u32> {
        self.code(ms)
    }

    /// For a question with an answer on stdout (at most a pipe's worth).
    pub fn says_within(mut self, ms: u32) -> Option<(u32, Vec<u8>)> {
        let code = self.code(ms)?;
        // what still holds the other end goes first
        self.end();
        let mut text = Vec::new();
        self.out.take()?.read_to_end(&mut text).ok()?;
        Some((code, text))
    }

    /// For the helper of this call: waits for its end, at most `ms`, and then ends all of it. Its code,
    /// or None when the time was over. What a helper that ended left running on purpose goes on.
    pub fn helper(self, ms: Option<u32>) -> Option<u32> {
        JOB.store(raw(&self.job) as usize, Ordering::SeqCst);
        if HOOK.load(Ordering::SeqCst) && event_seen() {
            self.end();
        }
        let code = self.code(ms.unwrap_or(INFINITE));
        match code {
            Some(_) => {
                ends_with_handle(&self.job, false);
            }
            None => self.end(),
        }
        // the handler may still hold the job's number: it stays open until the process ends
        std::mem::forget(self);
        code
    }
}

// ------------------------------------------------------------------ the console, a panic

/// A console event reached this process.
pub fn event_seen() -> bool {
    EVENT.load(Ordering::SeqCst)
}

/// Before anything else: a hook ends with 0 whatever happens to the entry itself, and a console event
/// does not end the entry before its helper (HOOK-5, CMD-2).
pub fn guard(hook: bool) {
    HOOK.store(hook, Ordering::SeqCst);
    std::panic::set_hook(Box::new(move |_| leave(if hook { 0 } else { 70 })));
    // SAFETY: registers a handler with the system's signature, for the life of the process.
    unsafe { SetConsoleCtrlHandler(Some(on_event), 1) };
}

/// The system runs it on a thread of its own. The helper shares the console and gets the event itself;
/// a hook's is ended here too, whatever it makes of it. After a close or a shutdown the system ends this
/// process once the handler returns, so that waits for the helper's end and its code.
unsafe extern "system" fn on_event(event: u32) -> BOOL {
    if !matches!(
        event,
        CTRL_C_EVENT | CTRL_BREAK_EVENT | CTRL_CLOSE_EVENT | CTRL_SHUTDOWN_EVENT
    ) {
        return 0;
    }
    EVENT.store(true, Ordering::SeqCst);
    let job = JOB.load(Ordering::SeqCst);
    if HOOK.load(Ordering::SeqCst) && job != 0 {
        // SAFETY: `Kid::helper` keeps the job's handle open for the life of the process.
        unsafe { TerminateJobObject(job as HANDLE, 1) };
    }
    if matches!(event, CTRL_CLOSE_EVENT | CTRL_SHUTDOWN_EVENT) {
        std::thread::sleep(std::time::Duration::from_secs(10));
    }
    1
}

/// The parent's process id, from a snapshot: where the helper's walk to Claude Code starts (HOOK-8).
pub fn parent(pid: u32) -> Option<u32> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    // SAFETY: a snapshot of our own, checked before it is owned; the entry has its size set.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return None;
        }
        let snap = OwnedHandle::from_raw_handle(snap.cast());
        let mut e = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(raw(&snap), &mut e) != 0;
        while more {
            if e.th32ProcessID == pid {
                return Some(e.th32ParentProcessID);
            }
            more = Process32NextW(raw(&snap), &mut e) != 0;
        }
    }
    None
}

/// The parent's process id, from a snapshot: where the helper's walk to Claude Code starts (HOOK-8).
pub fn parent(pid: u32) -> Option<u32> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    // SAFETY: a snapshot of our own, checked before it is owned; the entry has its size set.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return None;
        }
        let snap = OwnedHandle::from_raw_handle(snap.cast());
        let mut e = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(raw(&snap), &mut e) != 0;
        while more {
            if e.th32ProcessID == pid {
                return Some(e.th32ParentProcessID);
            }
            more = Process32NextW(raw(&snap), &mut e) != 0;
        }
    }
    None
}
