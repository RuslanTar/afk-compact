//! The entry's Windows calls: what it reads of its own process, the programs it starts, the console.

use super::end::End;
use super::words::Env;
use super::{paths, words};
use std::fs::{File, OpenOptions};
use std::io::{Error, Read, Result};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use windows_sys::Win32::Foundation::{
    DUPLICATE_SAME_ACCESS, DuplicateHandle, ERROR_COMMITMENT_LIMIT, ERROR_FILENAME_EXCED_RANGE,
    ERROR_INVALID_HANDLE, ERROR_INVALID_PARAMETER, ERROR_MAX_THRDS_REACHED,
    ERROR_NO_SYSTEM_RESOURCES, ERROR_NOT_ENOUGH_MEMORY, ERROR_NOT_ENOUGH_QUOTA, ERROR_OUTOFMEMORY,
    ERROR_PAGEFILE_QUOTA, ERROR_TOO_MANY_OPEN_FILES, ERROR_WORKING_SET_QUOTA, FILETIME, HANDLE,
    INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE, GetFileInformationByHandle,
};
use windows_sys::Win32::System::Console::{
    CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, CTRL_SHUTDOWN_EVENT, GetConsoleCP,
    GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetConsoleCtrlHandler,
};
use windows_sys::Win32::System::JobObjects::{
    CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicAccountingInformation,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
    TerminateJobObject,
};
use windows_sys::Win32::System::SystemInformation::{
    GetSystemTimeAsFileTime, IMAGE_FILE_MACHINE, IMAGE_FILE_MACHINE_AMD64, IMAGE_FILE_MACHINE_ARM64,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, ExitProcess, GetCurrentProcess, GetExitCodeProcess,
    GetProcessTimes, InitializeProcThreadAttributeList, IsWow64Process2,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST, PROCESS_INFORMATION,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, UpdateProcThreadAttribute, WaitForSingleObject,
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

/// What tells one state of a file from another: its volume and number, its size, both times.
pub type FileId = [u64; 5];

/// None: it cannot be opened.
pub fn file_id(p: &str) -> Option<FileId> {
    let f = File::open(p).ok()?;
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: a live handle and a structure of ours to fill.
    if unsafe { GetFileInformationByHandle(raw(&f), &mut i) } == 0 {
        return None;
    }
    let two = |high: u32, low: u32| (u64::from(high) << 32) | u64::from(low);
    Some([
        i.dwVolumeSerialNumber.into(),
        two(i.nFileIndexHigh, i.nFileIndexLow),
        two(i.nFileSizeHigh, i.nFileSizeLow),
        ticks(i.ftLastWriteTime) as u64,
        ticks(i.ftCreationTime) as u64,
    ])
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
    /// A pipe, read while the program runs (stdout only).
    Pipe,
}

pub struct Start<'a> {
    pub file: &'a str,
    pub line: Vec<u16>,
    pub env: &'a Env,
    /// stdin, stdout, stderr
    pub io: [Io; 3],
    /// The helper of this call: a console event ends a hook's job from here on.
    pub helper: bool,
}

/// Why a program did not start.
#[derive(Debug)]
pub enum Fail {
    /// Its file does not run here.
    File(Error),
    /// This call could not start it, whatever the file is: memory, handles, a command line too long.
    Here(Error),
}

impl Fail {
    fn of(e: Error) -> Fail {
        // Anything else counts as the file's: then Perl answers, where the other mistake would leave
        // every call with a file that cannot run.
        const HERE: [u32; 12] = [
            ERROR_COMMITMENT_LIMIT,
            ERROR_FILENAME_EXCED_RANGE,
            ERROR_INVALID_HANDLE,
            ERROR_INVALID_PARAMETER,
            ERROR_MAX_THRDS_REACHED,
            ERROR_NO_SYSTEM_RESOURCES,
            ERROR_NOT_ENOUGH_MEMORY,
            ERROR_NOT_ENOUGH_QUOTA,
            ERROR_OUTOFMEMORY,
            ERROR_PAGEFILE_QUOTA,
            ERROR_TOO_MANY_OPEN_FILES,
            ERROR_WORKING_SET_QUOTA,
        ];
        if HERE.iter().any(|&c| e.raw_os_error() == Some(c as i32)) {
            Fail::Here(e)
        } else {
            Fail::File(e)
        }
    }

    pub fn why(&self) -> &Error {
        let (Fail::File(e) | Fail::Here(e)) = self;
        e
    }
}

/// How a wait for a program ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    Code(u32),
    /// It ran longer than it may, and was ended.
    Late,
    /// The system did not say: nothing follows for the file.
    Unknown,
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
/// The console event that came, and one; 0: none.
static EVENT: AtomicU32 = AtomicU32::new(0);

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
            or_null(unsafe { GetStdHandle(std) }, inheritable)
        }
    }
}

/// This process's own stream for a child, or the null device when there is none.
fn or_null(h: HANDLE, copy: fn(HANDLE) -> Result<OwnedHandle>) -> Result<OwnedHandle> {
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        return null_device();
    }
    // a number left from a closed handle; any other failure is the start's
    let closed = |e: &Error| e.raw_os_error() == Some(ERROR_INVALID_HANDLE as i32);
    match copy(h) {
        Err(e) if closed(&e) => null_device(),
        h => h,
    }
}

/// The attribute list of a start, freed on drop.
struct List(Vec<usize>);

impl List {
    /// Two attributes: the handles the child inherits, and no other; the job it is born in. Both must
    /// outlive the list.
    fn of(handles: &[HANDLE; 3], job: &[HANDLE; 1]) -> Result<List> {
        let mut size = 0;
        // SAFETY: with no list the call says only how large one is.
        unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), 2, 0, &mut size) };
        let mut l = vec![0usize; size.div_ceil(size_of::<usize>()).max(1)];
        // SAFETY: `l` holds `size` bytes, writable through this pointer.
        if unsafe { InitializeProcThreadAttributeList(l.as_mut_ptr().cast(), 2, 0, &mut size) } == 0
        {
            return Err(Error::last_os_error());
        }
        let mut l = List(l);
        l.add(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, handles)?;
        l.add(PROC_THREAD_ATTRIBUTE_JOB_LIST, job)?;
        Ok(l)
    }

    fn add(&mut self, what: u32, handles: &[HANDLE]) -> Result<()> {
        // SAFETY: an initialized list, written through its own pointer; the caller keeps `handles`.
        let ok = unsafe {
            UpdateProcThreadAttribute(
                self.ptr(),
                0,
                what as usize,
                handles.as_ptr().cast(),
                size_of_val(handles),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        if ok == 0 {
            return Err(Error::last_os_error());
        }
        Ok(())
    }

    fn ptr(&mut self) -> *mut core::ffi::c_void {
        self.0.as_mut_ptr().cast()
    }
}

impl Drop for List {
    fn drop(&mut self) {
        // SAFETY: `of` initialized it.
        unsafe { DeleteProcThreadAttributeList(self.ptr()) };
    }
}

/// A job that ends with its last handle.
fn new_job() -> Result<OwnedHandle> {
    // SAFETY: a new job without a name, checked before it is owned.
    let job = unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return Err(Error::last_os_error());
        }
        OwnedHandle::from_raw_handle(job.cast())
    };
    if !ends_with_handle(&job, true) {
        return Err(Error::last_os_error());
    }
    Ok(job)
}

/// Starts the program inside a job of its own: it is in it from its first moment, so this process's end
/// is always its end too. An error: it has not run.
pub fn start(s: Start) -> std::result::Result<Kid, Fail> {
    if s.line.len() > words::LINE_MAX {
        let e = Error::from_raw_os_error(ERROR_FILENAME_EXCED_RANGE as i32);
        return Err(Fail::Here(e));
    }
    let mut out = None;
    let io = [
        stream(s.io[0], STD_INPUT_HANDLE, &mut out).map_err(Fail::Here)?,
        stream(s.io[1], STD_OUTPUT_HANDLE, &mut out).map_err(Fail::Here)?,
        stream(s.io[2], STD_ERROR_HANDLE, &mut out).map_err(Fail::Here)?,
    ];
    let job = new_job().map_err(Fail::Here)?;
    if s.helper {
        JOB.store(raw(&job) as usize, Ordering::SeqCst);
    }
    let handles = [raw(&io[0]), raw(&io[1]), raw(&io[2])];
    let jobs = [raw(&job)];
    let mut list = List::of(&handles, &jobs).map_err(Fail::Here)?;
    let name: Vec<u16> = paths::for_system(s.file)
        .encode_utf16()
        .chain([0])
        .collect();
    let (block, mut line) = (s.env.block(), s.line);
    let mut si = STARTUPINFOEXW::default();
    si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput = handles[0];
    si.StartupInfo.hStdOutput = handles[1];
    si.StartupInfo.hStdError = handles[2];
    si.lpAttributeList = list.ptr();
    let mut flags = CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT;
    // SAFETY: no precondition. 0: this process has no console, and a program of the console kind would
    // open a window of its own.
    if unsafe { GetConsoleCP() } == 0 {
        flags |= CREATE_NO_WINDOW;
    }
    let mut pi = PROCESS_INFORMATION::default();
    // SAFETY: every text is NUL-ended and lives past the call, `line` is ours to write, the block has
    // its two NULs, and the whole extended startup info, its list, the handles and the job live past it.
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
            (&raw const si).cast(),
            &mut pi,
        )
    };
    if ok == 0 {
        let e = Error::last_os_error();
        if s.helper {
            // the job's handle closes now
            JOB.store(0, Ordering::SeqCst);
        }
        return Err(Fail::of(e));
    }
    // SAFETY: both handles are this function's own from here on.
    let (process, _thread) = unsafe {
        (
            OwnedHandle::from_raw_handle(pi.hProcess.cast()),
            OwnedHandle::from_raw_handle(pi.hThread.cast()),
        )
    };
    Ok(Kid { process, job, out })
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

/// How long the end of a job is waited for.
const GONE_MS: u64 = 100;

impl Kid {
    fn wait(&self, end: End) -> Ended {
        let mut code = 0;
        // SAFETY: the handle is the program's and lives as long as `self`.
        unsafe {
            match WaitForSingleObject(raw(&self.process), end.left()) {
                WAIT_OBJECT_0 if GetExitCodeProcess(raw(&self.process), &mut code) != 0 => {
                    Ended::Code(code)
                }
                WAIT_TIMEOUT => Ended::Late,
                _ => Ended::Unknown,
            }
        }
    }

    /// Ends all of it, and waits a moment until nothing of it runs. Should the call fail, the job's last
    /// handle, which this process holds, still ends it.
    fn end(&self) {
        // SAFETY: the job's handle lives as long as `self`.
        unsafe { TerminateJobObject(raw(&self.job), 1) };
        let end = End::NEVER.sooner(GONE_MS);
        while self.runs() && end.left() > 0 {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    fn runs(&self) -> bool {
        let mut a = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: the structure of this class, with its size; no length is asked back.
        let ok = unsafe {
            QueryInformationJobObject(
                raw(&self.job),
                JobObjectBasicAccountingInformation,
                (&raw mut a).cast(),
                size_of_val(&a) as u32,
                std::ptr::null_mut(),
            )
        };
        ok != 0 && a.ActiveProcesses > 0
    }

    /// For a question: how it ended. Nothing of it runs afterwards.
    pub fn answers(self, end: End) -> Ended {
        let ended = self.wait(end);
        self.end();
        ended
    }

    /// For a question with an answer on stdout, of which the first 64 KiB count: what it said when it
    /// ended with 0.
    pub fn says(mut self, end: End) -> Option<Vec<u8>> {
        const KEEP: usize = 65536;
        let mut out = self.out.take()?;
        let (tx, rx) = std::sync::mpsc::channel();
        // read while it runs: a pipe holds little, and a program that fills it waits
        let read = move || {
            let (mut kept, mut buf) = (Vec::new(), vec![0u8; 4096]);
            while let Ok(n @ 1..) = out.read(&mut buf) {
                let room = KEEP - kept.len();
                kept.extend_from_slice(&buf[..n.min(room)]);
            }
            let _ = tx.send(kept);
        };
        std::thread::Builder::new().spawn(read).ok()?;
        let ended = self.wait(end);
        // what still holds the other end goes first
        self.end();
        let text = rx.recv_timeout(std::time::Duration::from_millis(500)).ok();
        text.filter(|_| ended == Ended::Code(0))
    }

    /// For the helper of this call: waits for its end, at most until `end`. A hook leaves nothing behind,
    /// however it ended: no helper starts anything there that is meant to outlive it. What a command that
    /// ended left running on purpose goes on.
    pub fn helper(self, end: End) -> Ended {
        // an event that came before the program could hear it
        if event_seen() {
            self.end();
        }
        let ended = self.wait(end);
        if HOOK.load(Ordering::SeqCst) || !matches!(ended, Ended::Code(_)) {
            self.end();
        } else {
            ends_with_handle(&self.job, false);
        }
        // the handler may still hold the job's number: it stays open until the process ends
        std::mem::forget(self);
        ended
    }
}

// ------------------------------------------------------------------ the console, a panic

/// A console event reached this process.
pub fn event_seen() -> bool {
    EVENT.load(Ordering::SeqCst) != 0
}

/// The exit code of a command that such an event ended before its helper ran (CMD-2); None: none came.
pub fn stopped() -> Option<u32> {
    match EVENT.load(Ordering::SeqCst) {
        0 => None,
        e if e == CTRL_C_EVENT + 1 => Some(130),
        _ => Some(143),
    }
}

/// Before anything else: a hook ends with 0 whatever happens to the entry itself, and a console event
/// does not end the entry before its helper (HOOK-5, CMD-2).
pub fn guard(hook: bool) {
    HOOK.store(hook, Ordering::SeqCst);
    std::panic::set_hook(Box::new(move |_| leave(if hook { 0 } else { 70 })));
    // SAFETY: registers a handler with the system's signature, for the life of the process. Should that
    // fail, an event ends this process as it is, and its job with it.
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
    EVENT.store(event + 1, Ordering::SeqCst);
    let job = JOB.load(Ordering::SeqCst);
    if HOOK.load(Ordering::SeqCst) && job != 0 {
        // SAFETY: the helper's `Kid` keeps the job's handle open for the life of the process.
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

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_BAD_EXE_FORMAT, ERROR_FILE_NOT_FOUND, ERROR_VIRUS_INFECTED,
    };

    fn of(code: u32) -> Fail {
        Fail::of(Error::from_raw_os_error(code as i32))
    }

    /// SEL-7: a failed start is the file's fault, but for what this machine or this call lacked.
    #[test]
    fn whose_fault_a_failed_start_is() {
        for c in [
            ERROR_BAD_EXE_FORMAT,
            ERROR_ACCESS_DENIED,
            ERROR_FILE_NOT_FOUND,
            ERROR_VIRUS_INFECTED,
        ] {
            assert!(matches!(of(c), Fail::File(_)), "{c}");
        }
        for c in [
            ERROR_NOT_ENOUGH_MEMORY,
            ERROR_COMMITMENT_LIMIT,
            ERROR_TOO_MANY_OPEN_FILES,
            ERROR_INVALID_PARAMETER,
        ] {
            assert!(matches!(of(c), Fail::Here(_)), "{c}");
        }
    }

    #[test]
    fn real_starts_say_whose_fault_it_is() {
        let env = env();
        let go = |file: &str, n: usize| {
            let start = Start {
                file,
                line: vec![u16::from(b'x'); n].into_iter().chain([0]).collect(),
                env: &env,
                io: [Io::Nul; 3],
                helper: false,
            };
            start_of(start)
        };
        let text =
            std::env::temp_dir().join(format!("entry-no-program-{}.exe", std::process::id()));
        std::fs::write(&text, "not a program").unwrap();
        let name = text.to_string_lossy().into_owned();
        assert!(matches!(go(&name, 1), Some(Fail::File(_))));
        // (the line is too long whatever the file is)
        assert!(matches!(go(&name, words::LINE_MAX), Some(Fail::Here(_))));
        std::fs::remove_file(&text).unwrap();
        assert!(matches!(go(&name, 1), Some(Fail::File(_))));
    }

    fn start_of(s: Start) -> Option<Fail> {
        start(s).err()
    }

    /// A stream that is there and cannot be copied fails the start; only a closed one is the null device.
    #[test]
    fn a_stream_that_cannot_be_copied_is_no_empty_one() {
        let fails = |code: u32| {
            let copy: fn(HANDLE) -> Result<OwnedHandle> = match code {
                ERROR_INVALID_HANDLE => {
                    |_| Err(Error::from_raw_os_error(ERROR_INVALID_HANDLE as i32))
                }
                _ => |_| Err(Error::from_raw_os_error(ERROR_NOT_ENOUGH_MEMORY as i32)),
            };
            let f = File::open(std::env::current_exe().unwrap()).unwrap();
            or_null(raw(&f), copy).err().and_then(|e| e.raw_os_error())
        };
        assert_eq!(fails(ERROR_INVALID_HANDLE), None);
        assert_eq!(
            fails(ERROR_NOT_ENOUGH_MEMORY),
            Some(ERROR_NOT_ENOUGH_MEMORY as i32)
        );
        assert!(or_null(std::ptr::null_mut(), inheritable).is_ok());
        // no process has a handle of this number
        assert!(or_null(0x7fff_fff0 as HANDLE, inheritable).is_ok());
    }

    /// This process, by a handle with these rights alone.
    fn me(rights: u32) -> Kid {
        use windows_sys::Win32::System::Threading::OpenProcess;
        // SAFETY: both handles are checked and this function's own.
        unsafe {
            let p = OpenProcess(rights, 0, std::process::id());
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            assert!(!p.is_null() && !job.is_null());
            Kid {
                process: OwnedHandle::from_raw_handle(p.cast()),
                job: OwnedHandle::from_raw_handle(job.cast()),
                out: None,
            }
        }
    }

    /// A wait that the system does not answer is not the file's fault, as a late end is.
    #[test]
    fn a_wait_that_fails_says_nothing_of_the_file() {
        use windows_sys::Win32::System::Threading::{
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        };
        let end = || End::NEVER.sooner(20);
        let kid = me(PROCESS_QUERY_LIMITED_INFORMATION);
        assert!(matches!(kid.answers(end()), Ended::Unknown));
        let kid = me(PROCESS_SYNCHRONIZE);
        assert!(matches!(kid.answers(end()), Ended::Late));
    }
}
