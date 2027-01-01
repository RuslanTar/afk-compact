//! plat::fs: util.pm's path and file helpers (plat: home, W-PATH-4), the
//! cross-module API lock.rs, secrets.rs and the R1 slices use. Paths are bytes, as in Perl
//! (`/` separated); `path` turns them into an OS path.
//!
//! `dirname`, `basename`, `mkdir_p`, `read_file`, `home`, `expand_tilde`, `clean_path`,
//! `real_path`, `path` and `dev_ino` are whole on every OS (step 9; `home`
//! W-PATH-4). `clean_path` and `real_path`'s walk follow W-PATH-2's resolve and W-PATH-3's
//! absolute rule on Windows (plat::resolve, plat::parent; pure, unit-tested on every OS, and
//! tests/vectors/w_path_3.jsonl through `__test w_path_3`). Left for a Windows run:
//! W-PATH-2's other input forms (probe P-W3; MSYS's `/c/x` is not accepted for now,
//! a settled choice).
//!
//! **W-ENC's byte-path form** (`path`, `os_text`): a path is bytes everywhere in the helper.
//! On unix they are the OS's bytes, both ways, never converted. On Windows the helper's bytes
//! are UTF-8 (W-ENC: argv and the environment arrive as UTF-16 and become UTF-8 lossily, a
//! lone surrogate U+FFFD; args::bytes_of reads argv so), so `path` decodes them as UTF-8, any
//! invalid sequence as U+FFFD (`String::from_utf8_lossy`, the same lossy rule the other way),
//! and writes each `/` as `\` (`windows_os_text`, pure, unit-tested on every OS): the
//! separator every Windows API takes, the verbatim `\\?\` form included, so a path std
//! lengthens past MAX_PATH stays well formed. Long paths (W-PATH-6): std's file calls add the
//! `\\?\` prefix themselves to a path of 248 UTF-16 units or more (after GetFullPathNameW),
//! so `path` adds none and no `\\?\` ever reaches output (`os_bytes`: W-PATH-1's form). The
//! other way, `os_text` gives an OS string's bytes: unix as they are, Windows its lossy UTF-8.
//! No byte path makes `path` fail: `path` passes every name through, and W-FS-5's call sites
//! escape the names they build from user data. Win32 then reads a last part that is a device
//! name (NUL, CON, COM1...) as the device, an `a:b` as a stream of `a`, and drops a trailing
//! dot or space; the other characters W-FS-5 lists fail at the file call with the OS's error.
//! MSYS Perl maps those names instead (Cygwin's private-use characters, NT paths for device
//! names [I]), so the two helpers can name different files there.
//!
//! **dev_ino** (H-5): Perl's
//! `"$s[0]:$s[1]"` of a stat, the file identity reconcile.pm (R1) stores and compares across
//! calls. Windows: the 32-bit volume serial number, then the file's 128-bit FILE_ID_INFO id,
//! written as Cygwin's decimal file index when it fits 64 bits (NTFS: the numbers Cygwin's
//! stat gives Git for Windows' MSYS Perl, tests/contract/platform.json W-LOCK-4's
//! file-identity note) and as `x` and 32 hex digits when it does not (ReFS, Dev Drive), so the
//! key is unique on both and a key either helper wrote on NTFS reads the same in the other
//! (what that does and does not carry over: the doc of `dev_ino`).
//!
//! **owned_by_me** (0.1.17's test-stage marker, seams.rs): lib/testgate.pm's owner check, the
//! real uid on unix and the token user's SID against the file's owner SID on Windows (stricter
//! there than MSYS Perl on a noacl mount: the doc of `owned_by_me`).
//!
//! A change of a signature is a change for every caller. libc or windows-sys calls of this file get
//! rows under its own netgate.tsv heading (windows-sys names need none: the gate's list is of
//! libc names; its refused windows-sys features stay off).

use std::path::PathBuf;

/// util::dirname: `.` without a `/`; the part before the last `/` run, `/` for a root child. On Windows never
/// shorter than the path's root: a walk up from `C:/x` ends at `C:/`, not at `C:` and then `.`, the current folder.
/// (`//a` names a server and no share, so it has no such root.)
pub fn dirname(p: &[u8]) -> Vec<u8> {
    let parts = p.split(|&c| c == b'/').filter(|x| !x.is_empty()).count();
    match super::OsKind::HOST {
        super::OsKind::Windows if !(p.starts_with(b"//") && parts < 2) => {
            super::parent(p, super::OsKind::Windows)
        }
        _ => cut_name(p),
    }
}

/// util::dirname's text rule alone.
pub(super) fn cut_name(p: &[u8]) -> Vec<u8> {
    if !p.contains(&b'/') {
        return b".".to_vec();
    }
    // s{/+[^/]*$}{}: drop the last component and the slashes before it.
    let mut end = p.len();
    while end > 0 && p[end - 1] != b'/' {
        end -= 1;
    }
    while end > 0 && p[end - 1] == b'/' {
        end -= 1;
    }
    if end == 0 {
        b"/".to_vec()
    } else {
        p[..end].to_vec()
    }
}

/// util::basename: trailing slashes dropped, then the part after the last `/`. As Perl's patterns
/// read a newline: slashes before one at the end count as trailing (it stays), and only a `/` on
/// the first line is looked for (`s{/+$}{}; s{^.*/}{}`).
pub fn basename(p: &[u8]) -> Vec<u8> {
    let (body, end) = match p.strip_suffix(b"\n") {
        Some(body) if body.ends_with(b"/") => (body, &b"\n"[..]),
        _ => (p, &b""[..]),
    };
    let keep = body.iter().rposition(|b| *b != b'/').map_or(0, |i| i + 1);
    let t = [&body[..keep], end].concat();
    let line = t.split(|b| *b == b'\n').next().unwrap_or(b"");
    let from = line.iter().rposition(|b| *b == b'/').map_or(0, |i| i + 1);
    t[from..].to_vec()
}

/// A byte path as an OS path.
#[cfg(unix)]
pub fn path(p: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(std::ffi::OsStr::from_bytes(p))
}

/// A byte path as an OS path (W-ENC's byte-path form, module text): UTF-8 decoded lossily,
/// each `/` written as `\`.
#[cfg(windows)]
pub fn path(p: &[u8]) -> PathBuf {
    PathBuf::from(windows_os_text(p))
}

/// The text `path` gives a byte path on Windows (pure, so unix tests run it): the bytes as
/// UTF-8, an invalid sequence U+FFFD (W-ENC), and `/` as `\`. Nothing else changes: a drive
/// letter's case, `.` and `..` parts and doubled separators are the OS's to read (clean_path
/// has already folded the paths the helper builds).
pub fn windows_os_text(p: &[u8]) -> String {
    String::from_utf8_lossy(p).replace('/', "\\")
}

/// An OS string's bytes (W-ENC): unix the bytes as they are; Windows its UTF-8, a lone
/// surrogate U+FFFD (`OsStr::to_string_lossy`, which reads std's WTF-8 by code point, so one
/// lone surrogate is one U+FFFD).
pub fn os_text(s: &std::ffi::OsStr) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        s.as_bytes().to_vec()
    }
    #[cfg(windows)]
    {
        s.to_string_lossy().into_owned().into_bytes()
    }
}

/// Perl's `my @s = stat $p; "$s[0]:$s[1]"` (the target of a link, as stat follows it), or
/// None when stat fails. What reconcile.pm keys a stream on (R1), and how wait.pm, repomode.pm
/// and skills/publish.pm tell files apart.
/// - unix: st_dev and st_ino as Perl prints them: macOS's dev_t is a signed 32-bit number
///   (Perl's IV of it), Linux's an unsigned 64-bit one; st_ino unsigned.
/// - Windows (H-5), on a handle
///   opened for attributes only, with every sharing mode and FILE_FLAG_BACKUP_SEMANTICS (so a
///   folder opens too): BY_HANDLE_FILE_INFORMATION's dwVolumeSerialNumber (unsigned 32-bit),
///   `:`, then the file's id (`win_key`, pure, unit-tested on every OS). The id is FILE_ID_INFO's
///   128-bit FileId (GetFileInformationByHandleEx FileIdInfo): in decimal when its high 64 bits
///   are zero (NTFS, whose FileId is the 64-bit file reference number, the nFileIndexHigh:Low
///   and FileInternalInformation index Cygwin's stat gives MSYS Perl [I]), else `x` and its 32
///   lowercase hex digits (ReFS, Windows 11's Dev Drive: there the 64-bit nFileIndex is not
///   unique, so two files or folders could share a key built from it). Where FileIdInfo is
///   refused (FAT, some network file systems), nFileIndexHigh:Low in decimal. The `x` form
///   never equals a decimal key, so a ReFS key the Perl helper wrote (Cygwin's rule there is
///   [I]) never falsely matches a native one: it costs one re-read, as a changed file does.
///   This is the id Python 3.12 and later give as st_ino (st_ino in hex is the `x` form [I]).
///   Not taken: nFileIndex alone (Cygwin's on every volume: a false match is possible on
///   ReFS, and repomode's same_dir and accepted-roots listing, R1, would then take a folder
///   nobody accepted for an accepted one); Python's and FILE_ID_INFO's 64-bit serial (every
///   key the Perl helper wrote differs: each stream it keyed so is read again from 0, with
///   duplicate rows); ignoring a device change alone (a change of format kept from Perl, and
///   a file replaced across volumes missed).
///
///   What carries over between the Perl and the native helper on dev:ino alone is only what
///   reconcile.pm keys by role: the classic and rolls streams (`$st->{classic}`,
///   `$st->{rolls}`). The main and sub-agent streams are keyed on path strings too
///   (reconcile.pm:354 `$st->{main} = { path => $tp }`, :402 `$st->{subs}{ $f->{path} }`), so
///   those carry over only if both helpers spell the path the same way, and the MSYS Perl
///   helper's raw or MSYS-cleaned spelling against native's W-PATH-1 `C:/` form is open
///   (W-PATH-2 accepts no `/c/` form for now; FX-25 makes MSYS parsing depend on whether state
///   an MSYS Perl helper wrote is in scope). For R1's reconcile port: compare
///   stored paths in W-PATH-1's form, case-folded per W-PATH-3, not as raw bytes.
///
///   [I], not run: Cygwin's numbers, from its source, and its ReFS rule; the sign of a serial:
///   Cygwin's dev_t is an unsigned 32-bit type, so MSYS Perl prints a serial of 2^31 or more as
///   it is, here too. The R0b `native-test` step compares this with MSYS Perl's stat
///   of the same file (`dev-ino-perl`) and with Python's (`dev-ino-python`), and prints whether
///   the serial's high bit is set: a measured C: serial has it clear, so the sign
///   stays [I] until a volume whose serial has it set is checked. On FAT Cygwin hashes the path
///   for st_ino, so keys differ there (no helper state is expected on such a volume; a
///   differing key costs one re-read).
pub fn dev_ino(p: &[u8]) -> Option<String> {
    size_and_id(p, &std::fs::metadata(path(p)).ok()?).map(|(_, id)| id)
}

/// A file's size and its `dev_ino`, both of one look: on unix the metadata given; on Windows, where these
/// do not name the file, both of one open handle.
pub fn size_and_id(p: &[u8], m: &std::fs::Metadata) -> Option<(u64, String)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let _ = p;
        #[cfg(target_os = "macos")]
        let dev = i64::from(m.dev() as i32).to_string();
        #[cfg(not(target_os = "macos"))]
        let dev = m.dev().to_string();
        Some((m.len(), format!("{dev}:{}", m.ino())))
    }
    #[cfg(windows)]
    {
        let _ = m;
        let f = open_to_look(p).ok()?;
        Some((f.metadata().ok()?.len(), open_id(&f).ok()?))
    }
}

/// dev_ino's key with the error of a look-up that failed (Windows; unix compares the device and
/// inode themselves).
#[cfg(windows)]
pub fn name_id(p: &[u8]) -> std::io::Result<String> {
    open_id(&open_to_look(p)?)
}

/// How many names the file at `p`, whose metadata is `m`, has; None when that cannot be read.
pub fn links(m: &std::fs::Metadata, p: &[u8]) -> Option<u64> {
    #[cfg(unix)]
    {
        let _ = p;
        Some(std::os::unix::fs::MetadataExt::nlink(m))
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::HANDLE;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
        };
        // (std's metadata has the count only on a nightly compiler)
        let _ = m;
        let f = open_to_look(p).ok()?;
        // SAFETY: plain data, filled by the call.
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: the handle is f's, open for the call; info lives across it.
        let got = unsafe { GetFileInformationByHandle(f.as_raw_handle() as HANDLE, &mut info) };
        (got != 0).then(|| u64::from(info.nNumberOfLinks))
    }
}

/// A handle for a file's attributes alone.
#[cfg(windows)]
fn open_to_look(p: &[u8]) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE,
    };
    std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path(p))
}

/// `name_id` of an open file.
#[cfg(windows)]
pub fn open_id(f: &std::fs::File) -> std::io::Result<String> {
    let (serial, file_id, index) = win_open_id(f)?;
    Ok(win_key(serial, file_id, index))
}

/// dev_ino's Windows key from its numbers (pure, so unix tests run it): the volume serial, then
/// the 128-bit FileId in decimal when it fits 64 bits, else `x` and 32 lowercase hex digits;
/// with no FileId (FileIdInfo refused) the 64-bit file index in decimal.
#[cfg(any(windows, test))]
fn win_key(serial: u32, file_id: Option<u128>, index: u64) -> String {
    match file_id {
        Some(id) => match u64::try_from(id) {
            Ok(low) => format!("{serial}:{low}"),
            Err(_) => format!("{serial}:x{id:032x}"),
        },
        None => format!("{serial}:{index}"),
    }
}

/// dev_ino's Windows numbers: (dwVolumeSerialNumber, FILE_ID_INFO's FileId when the file
/// system gives one, nFileIndexHigh << 32 | nFileIndexLow).
#[cfg(windows)]
fn win_open_id(f: &std::fs::File) -> std::io::Result<(u32, Option<u128>, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ID_INFO, FileIdInfo, GetFileInformationByHandle,
        GetFileInformationByHandleEx,
    };
    let h = f.as_raw_handle() as HANDLE;
    // SAFETY: plain data, filled by the call.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is f's, open for the call; info lives across it.
    if unsafe { GetFileInformationByHandle(h, &mut info) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    // SAFETY: plain data, filled by the call.
    let mut id: FILE_ID_INFO = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is f's, open for the call; id lives across it and the size is its own.
    let got = unsafe {
        GetFileInformationByHandleEx(
            h,
            FileIdInfo,
            (&raw mut id).cast(),
            std::mem::size_of::<FILE_ID_INFO>() as u32,
        )
    };
    let file_id = (got != 0).then(|| u128::from_le_bytes(id.FileId.Identifier));
    Ok((info.dwVolumeSerialNumber, file_id, index))
}

/// Whether the file at `p` itself (a last part that is a link is not followed) is owned by the
/// user this process runs as: lib/testgate.pm's `(lstat)[4] == $<`, for the test-stage marker
/// (seams.rs). Unix: the file's uid is the real uid (`$<`). Windows: the owner SID of the file's
/// security descriptor is the user SID of this process's token (a file owned by the
/// Administrators group, or by another user, is not this user's). That is stricter than
/// testgate.pm under Git for Windows' MSYS Perl wherever the volume is mounted noacl, as the
/// kit's are (tools/lib/replay_os.py): there Cygwin's stat reports the calling user as every
/// file's owner, so Perl's `$l[4] == $<` holds whoever owns the marker (not yet seen on the PC;
/// the runbook's next Windows check settles it). The native helper keeps the stricter rule.
/// false when the file cannot be read so (missing, no right to read its owner).
pub fn owned_by_me(p: &std::path::Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let Ok(m) = std::fs::symlink_metadata(p) else {
            return false;
        };
        Some(m.uid()) == real_uid()
    }
    #[cfg(windows)]
    {
        win_owner_is_token_user(p).unwrap_or(false)
    }
}

/// owned_by_me's Windows comparison: None when a call fails.
#[cfg(windows)]
fn win_owner_is_token_user(p: &std::path::Path) -> Option<bool> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        EqualSid, GetKernelObjectSecurity, GetSecurityDescriptorOwner, GetTokenInformation,
        OWNER_SECURITY_INFORMATION, PSID, TOKEN_QUERY, TOKEN_USER, TokenUser,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, READ_CONTROL,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    // READ_CONTROL reads the security descriptor; OPEN_REPARSE_POINT opens a link itself.
    let f = std::fs::OpenOptions::new()
        .access_mode(READ_CONTROL)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(p)
        .ok()?;
    let h = f.as_raw_handle() as HANDLE;
    let mut need = 0u32;
    // SAFETY: a size query (no buffer); the handle is f's, open for the call.
    unsafe {
        GetKernelObjectSecurity(
            h,
            OWNER_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            0,
            &mut need,
        )
    };
    if need == 0 {
        return None;
    }
    // u64 words: the descriptor's and its SID's alignment.
    let mut sd = vec![0u64; (need as usize).div_ceil(8)];
    // SAFETY: sd holds `need` bytes and lives across the call; the handle is f's.
    if unsafe {
        GetKernelObjectSecurity(
            h,
            OWNER_SECURITY_INFORMATION,
            sd.as_mut_ptr().cast(),
            need,
            &mut need,
        )
    } == 0
    {
        return None;
    }
    let mut owner: PSID = std::ptr::null_mut();
    let mut defaulted = 0;
    // SAFETY: sd is the descriptor just read; owner points into it while sd lives.
    if unsafe { GetSecurityDescriptorOwner(sd.as_mut_ptr().cast(), &mut owner, &mut defaulted) }
        == 0
        || owner.is_null()
    {
        return None;
    }
    let mut tok: HANDLE = std::ptr::null_mut();
    // SAFETY: the current process's pseudo handle; tok is filled by the call.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) } == 0 {
        return None;
    }
    let mut tneed = 0u32;
    // SAFETY: a size query (no buffer); tok is open.
    unsafe { GetTokenInformation(tok, TokenUser, std::ptr::null_mut(), 0, &mut tneed) };
    let mut tu = vec![0u64; (tneed as usize).div_ceil(8)];
    // SAFETY: tu holds `tneed` bytes and lives across the call; tok is open.
    let got = tneed != 0
        && unsafe {
            GetTokenInformation(tok, TokenUser, tu.as_mut_ptr().cast(), tneed, &mut tneed)
        } != 0;
    // SAFETY: tok is this function's own handle, closed once.
    unsafe { CloseHandle(tok) };
    if !got {
        return None;
    }
    // SAFETY: GetTokenInformation(TokenUser) wrote a TOKEN_USER at tu's start (8-byte aligned);
    // its SID points into tu, which lives across EqualSid.
    let user = unsafe { &*tu.as_ptr().cast::<TOKEN_USER>() }.User.Sid;
    // SAFETY: both SIDs are valid while sd and tu live.
    Some(unsafe { EqualSid(owner, user) } != 0)
}

/// A die text of the file helpers, without its newline: bytes, as the path in it need not be UTF-8
/// and Perl prints it as it is. As a String it is lossy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Died(pub Vec<u8>);

impl Died {
    /// `<what> <path>: <reason>`.
    pub fn at(what: &str, path: &[u8], e: &std::io::Error) -> Died {
        Died([what.as_bytes(), b" ", path, b": ", os_reason(e).as_bytes()].concat())
    }

    pub fn starts_with(&self, text: &str) -> bool {
        self.0.starts_with(text.as_bytes())
    }
}

impl std::fmt::Display for Died {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&String::from_utf8_lossy(&self.0))
    }
}

impl From<String> for Died {
    fn from(text: String) -> Died {
        Died(text.into_bytes())
    }
}

impl From<Died> for String {
    fn from(e: Died) -> String {
        e.to_string()
    }
}

/// util::mkdir_p: the folder and its missing parents, each made with mode 0700 (unix), walked
/// as Perl walks them (parent first, by `dirname`). Err `mkdir <dir>: <reason>` for the first
/// component that could not be made, as Perl dies: `<reason>` is the OS's error text alone
/// (Perl's `$!`), without Rust's ` (os error N)`; it is what the look for a folder after the
/// failed mkdir met (no such file, when the parent takes no new entry), else mkdir's own.
pub fn mkdir_p(dir: &[u8]) -> Result<(), Died> {
    mkdir_p_then(dir, |_| {})
}

/// mkdir_p, with `made` called on each folder it makes, before the next one.
pub fn mkdir_p_then(dir: &[u8], made: fn(&std::path::Path)) -> Result<(), Died> {
    if path(dir).is_dir() {
        return Ok(());
    }
    let parent = dirname(dir);
    if !path(&parent).is_dir() && parent != dir {
        mkdir_p_then(&parent, made)?;
    }
    #[cfg(unix)]
    let b = {
        use std::os::unix::fs::DirBuilderExt;
        let mut b = std::fs::DirBuilder::new();
        b.mode(0o700);
        b
    };
    #[cfg(not(unix))]
    let b = std::fs::DirBuilder::new();
    match b.create(path(dir)) {
        Ok(()) => {
            made(&path(dir));
            Ok(())
        }
        Err(e) => {
            // Perl's `-d` after the failed mkdir sets `$!` anew when there is nothing to look at
            let e = match std::fs::metadata(path(dir)) {
                Ok(m) if m.is_dir() => return Ok(()),
                Ok(_) => e,
                Err(gone) => gone,
            };
            Err(Died::at("mkdir", dir, &e))
        }
    }
}

/// How long a rename waits on Windows for a file that somebody holds open (W-FS-2).
#[cfg(any(windows, test))]
const RENAME_WAIT: std::time::Duration = std::time::Duration::from_millis(500);

/// std::fs::rename, over a file that is there too. Windows refuses it while a reader holds either file
/// open without delete sharing (a virus scanner, an editor): then again for up to 500 ms (W-FS-2).
pub fn rename(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    rename_while(from, to, || true).map(|_| ())
}

/// [`rename`] of a text made from what `to` held: `still` says whether it holds that yet, and is asked
/// before every further try, since whoever held the file may have written it. Ok(false): it does not, and
/// nothing was renamed. The caller asks before the first try.
pub fn rename_while(
    from: &std::path::Path,
    to: &std::path::Path,
    still: impl FnMut() -> bool,
) -> std::io::Result<bool> {
    #[cfg(windows)]
    {
        // no wait helps against a folder in the way
        if !to.is_dir() {
            let plain = || std::fs::rename(from, to);
            return tries(plain, || posix_rename(from, to), still, RENAME_WAIT);
        }
    }
    let _ = still;
    std::fs::rename(from, to).map(|()| true)
}

/// Both ways to rename in turn while the file is held, `still` asked before each but the very first. The
/// error is the one that says "held", when either does: a disk without the second way (FAT) has another.
#[cfg(any(windows, test))]
fn tries(
    plain: impl Fn() -> std::io::Result<()>,
    posix: impl Fn() -> std::io::Result<()>,
    mut still: impl FnMut() -> bool,
    wait: std::time::Duration,
) -> std::io::Result<bool> {
    let mut first = true;
    let act = || {
        if !std::mem::take(&mut first) && !still() {
            return Ok(false);
        }
        let Err(e) = plain() else { return Ok(true) };
        if !still() {
            return Ok(false);
        }
        match posix() {
            Ok(()) => Ok(true),
            Err(own) if held(&own) => Err(own),
            Err(_) => Err(e),
        }
    };
    while_held(act, wait)
}

/// A rename over a file that others hold open with delete sharing: they keep the old one until they
/// close it, as on unix (Windows 10 1607 on, NTFS). MoveFileEx refuses such a file.
#[cfg(windows)]
fn posix_rename(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_RENAME_INFO,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileRenameInfoEx,
        SetFileInformationByHandle,
    };
    // FILE_RENAME_FLAG_REPLACE_IF_EXISTS, FILE_RENAME_FLAG_POSIX_SEMANTICS
    const FLAGS: u32 = 0x1 | 0x2;
    // (a relative name would be read against the file, not this process's folder)
    let name: Vec<u16> = std::path::absolute(to)?.as_os_str().encode_wide().collect();
    let at = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
    let size = at + (name.len() + 1) * 2;
    // u64 words: the structure's alignment
    let mut buf = vec![0u64; size.max(size_of::<FILE_RENAME_INFO>()).div_ceil(8)];
    let info = buf.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // SAFETY: buf is zeroed, aligned and holds the structure with the whole name and its end.
    unsafe {
        (*info).Anonymous.Flags = FLAGS;
        (*info).FileNameLength = (name.len() * 2) as u32;
        let to = buf.as_mut_ptr().cast::<u8>().add(at).cast::<u16>();
        std::ptr::copy_nonoverlapping(name.as_ptr(), to, name.len());
    }
    let f = std::fs::OpenOptions::new()
        .access_mode(DELETE)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(from)?;
    // SAFETY: f is open for the call, which reads `size` bytes of buf.
    let ok = unsafe {
        SetFileInformationByHandle(
            f.as_raw_handle() as HANDLE,
            FileRenameInfoEx,
            buf.as_ptr().cast(),
            size as u32,
        )
    };
    if ok != 0 {
        return Ok(());
    }
    Err(std::io::Error::last_os_error())
}

/// Whether an error says that somebody else holds the file: ERROR_ACCESS_DENIED (a replace of an open
/// file), ERROR_SHARING_VIOLATION.
#[cfg(any(windows, test))]
fn held(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(5 | 32))
}

/// `act` again every 10 ms while Windows says that somebody else holds the file, for `wait` at most.
#[cfg(any(windows, test))]
fn while_held<T>(
    mut act: impl FnMut() -> std::io::Result<T>,
    wait: std::time::Duration,
) -> std::io::Result<T> {
    let start = std::time::Instant::now();
    loop {
        match act() {
            Err(e) if held(&e) && start.elapsed() < wait => {}
            done => return done,
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// An io::Error's text as Perl's `$!` gives it: Rust's ` (os error N)` dropped. On Linux an OS
/// error's text is glibc's (`glibc_strerror`), whatever C library this binary links: the
/// shipped Linux binary links musl statically, whose strerror texts differ from the glibc ones
/// Perl prints on a glibc system (ELOOP: musl `Symbolic link loop`, glibc `Too many levels of
/// symbolic links`; ENAMETOOLONG: `Filename too long` against `File name too long`;
/// ROOT 4). A Linux Perl built on musl (Alpine) prints musl's
/// texts, which this does not copy (an accepted gap, native/README.md). macOS keeps the
/// system's own text, which is the one Perl prints there. Windows keeps it too for now, which
/// is not Perl's: Rust's text there is FormatMessageW's for the Win32 code (`The system cannot
/// find the file specified.`), while the Windows Perl, Git for Windows' MSYS perl, prints a
/// newlib errno text (`No such file or directory`); an open item of the plat/Windows step
/// (native/README.md).
pub fn os_reason(e: &std::io::Error) -> String {
    #[cfg(target_os = "linux")]
    if let Some(n) = e.raw_os_error() {
        return glibc_strerror(n);
    }
    let t = e.to_string();
    match (e.raw_os_error(), t.rfind(" (os error ")) {
        (Some(_), Some(at)) if t.ends_with(')') => t[..at].to_string(),
        _ => t,
    }
}

/// glibc's strerror text of a Linux errno (glibc 2.43, `perl -e '$! = N; print $!'` in a
/// Fedora 44 image for N in 1..=134; glibc 2.36 and 2.31 give the same texts for 1..=133 and
/// `Unknown error 134`); `Unknown error N` for a number it has no text for, as glibc prints it.
/// Linux's errno numbers are the generic ones on x86_64 and aarch64 alike (the const asserts
/// below refuse to build for an arch whose numbers differ: mips, sparc, alpha, powerpc).
pub fn glibc_strerror(n: i32) -> String {
    match usize::try_from(n).ok().and_then(|i| GLIBC_STRERROR.get(i)) {
        Some(t) if !t.is_empty() => (*t).to_string(),
        _ => format!("Unknown error {n}"),
    }
}

/// glibc 2.43's texts by errno; an empty entry has none (41, 58: `Unknown error N`). A newer
/// glibc that names a new errno goes here (`glibc_table_matches_glibc_perl` reports it).
const GLIBC_STRERROR: [&str; 135] = [
    "Success",
    "Operation not permitted",
    "No such file or directory",
    "No such process",
    "Interrupted system call",
    "Input/output error",
    "No such device or address",
    "Argument list too long",
    "Exec format error",
    "Bad file descriptor",
    "No child processes",
    "Resource temporarily unavailable",
    "Cannot allocate memory",
    "Permission denied",
    "Bad address",
    "Block device required",
    "Device or resource busy",
    "File exists",
    "Invalid cross-device link",
    "No such device",
    "Not a directory",
    "Is a directory",
    "Invalid argument",
    "Too many open files in system",
    "Too many open files",
    "Inappropriate ioctl for device",
    "Text file busy",
    "File too large",
    "No space left on device",
    "Illegal seek",
    "Read-only file system",
    "Too many links",
    "Broken pipe",
    "Numerical argument out of domain",
    "Numerical result out of range",
    "Resource deadlock avoided",
    "File name too long",
    "No locks available",
    "Function not implemented",
    "Directory not empty",
    "Too many levels of symbolic links",
    "",
    "No message of desired type",
    "Identifier removed",
    "Channel number out of range",
    "Level 2 not synchronized",
    "Level 3 halted",
    "Level 3 reset",
    "Link number out of range",
    "Protocol driver not attached",
    "No CSI structure available",
    "Level 2 halted",
    "Invalid exchange",
    "Invalid request descriptor",
    "Exchange full",
    "No anode",
    "Invalid request code",
    "Invalid slot",
    "",
    "Bad font file format",
    "Device not a stream",
    "No data available",
    "Timer expired",
    "Out of streams resources",
    "Machine is not on the network",
    "Package not installed",
    "Object is remote",
    "Link has been severed",
    "Advertise error",
    "Srmount error",
    "Communication error on send",
    "Protocol error",
    "Multihop attempted",
    "RFS specific error",
    "Bad message",
    "Value too large for defined data type",
    "Name not unique on network",
    "File descriptor in bad state",
    "Remote address changed",
    "Can not access a needed shared library",
    "Accessing a corrupted shared library",
    ".lib section in a.out corrupted",
    "Attempting to link in too many shared libraries",
    "Cannot exec a shared library directly",
    "Invalid or incomplete multibyte or wide character",
    "Interrupted system call should be restarted",
    "Streams pipe error",
    "Too many users",
    "Socket operation on non-socket",
    "Destination address required",
    "Message too long",
    "Protocol wrong type for socket",
    "Protocol not available",
    "Protocol not supported",
    "Socket type not supported",
    "Operation not supported",
    "Protocol family not supported",
    "Address family not supported by protocol",
    "Address already in use",
    "Cannot assign requested address",
    "Network is down",
    "Network is unreachable",
    "Network dropped connection on reset",
    "Software caused connection abort",
    "Connection reset by peer",
    "No buffer space available",
    "Transport endpoint is already connected",
    "Transport endpoint is not connected",
    "Cannot send after transport endpoint shutdown",
    "Too many references: cannot splice",
    "Connection timed out",
    "Connection refused",
    "Host is down",
    "No route to host",
    "Operation already in progress",
    "Operation now in progress",
    "Stale file handle",
    "Structure needs cleaning",
    "Not a XENIX named type file",
    "No XENIX semaphores available",
    "Is a named type file",
    "Remote I/O error",
    "Disk quota exceeded",
    "No medium found",
    "Wrong medium type",
    "Operation canceled",
    "Required key not available",
    "Key has expired",
    "Key has been revoked",
    "Key was rejected by service",
    "Owner died",
    "State not recoverable",
    "Operation not possible due to RF-kill",
    "Memory page has hardware error",
    "Inappropriate file type or format",
];

/// The errno numbers the table is indexed by are the generic Linux ones (asm-generic/errno.h)
/// on every target this builds for. Each name checked here has another number on an arch with
/// its own errno list (alpha: EAGAIN 35; mips: ELOOP 90, ENAMETOOLONG 78, EHWPOISON 168;
/// sparc: ELOOP 62, EDEADLK 78; powerpc: EDEADLOCK 58), so a build for one fails here.
#[cfg(target_os = "linux")]
const _: () = assert!(
    libc::EAGAIN == 11
        && libc::EDEADLK == 35
        && libc::EDEADLOCK == 35
        && libc::ENAMETOOLONG == 36
        && libc::ELOOP == 40
        && libc::EHWPOISON == 133
);

/// util::read_file: the file's bytes (at most `max` when given), None when it cannot be opened,
/// is a folder (PF-5, 0.1.11's `-d $fh` after the open: macOS opens a folder for reading and
/// the read gives '', which save-copy saved as a copy; Windows does not open one at all), or
/// (with `max`) cannot be read. With no `max`, a read that fails after the open gives empty
/// bytes, as Perl's `<$fh>` gives undef there and read_file returns ''.
pub fn read_file(p: &[u8], max: Option<usize>) -> Option<Vec<u8>> {
    read_opened(p, max, true)
}

/// skills::util::read_file (skills/util.pm:341): util::read_file without PF-5's folder rule
/// (0.1.11 kept it out of the skills' copy), so a folder that opens (unix) reads as empty bytes;
/// skills::util::sha256_file hashes what it gives.
pub fn read_file_skills(p: &[u8], max: Option<usize>) -> Option<Vec<u8>> {
    read_opened(p, max, false)
}

fn read_opened(p: &[u8], max: Option<usize>, folder_none: bool) -> Option<Vec<u8>> {
    use std::io::Read;
    let f = std::fs::File::open(path(p)).ok()?;
    if folder_none && f.metadata().ok().is_some_and(|m| m.is_dir()) {
        return None;
    }
    let mut data = Vec::new();
    match max {
        Some(n) => {
            f.take(n as u64).read_to_end(&mut data).ok()?;
        }
        None => {
            let mut f = f;
            if f.read_to_end(&mut data).is_err() {
                data.clear();
            }
        }
    }
    Some(data)
}

/// util::home (util.pm:123): `$ENV{HOME} // (getpwuid($<))[7] // ''`. HOME when set (an
/// empty HOME too, as Perl's `//` keeps it), else the password database's home of the real
/// uid, else empty. The fallback is std::env::home_dir, which reads HOME (unset here, so
/// skipped) and then calls getpwuid_r for getuid(), Perl's getpwuid($<), with no libc name in
/// this file. Windows (W-PATH-4): `windows_home` over HOME and USERPROFILE; settings' account
/// home (the OS's profile folder) is another function, settings' slice's.
pub fn home() -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        if let Some(h) = crate::seams::env("HOME") {
            return h.as_bytes().to_vec();
        }
        std::env::home_dir()
            .map(|h| h.as_os_str().as_bytes().to_vec())
            .unwrap_or_default()
    }
    #[cfg(windows)]
    {
        windows_home(crate::seams::env("HOME"), crate::seams::env("USERPROFILE"))
    }
}

/// Perl's `$<`: the real uid. None on Windows.
pub fn real_uid() -> Option<u32> {
    #[cfg(unix)]
    {
        // SAFETY: getuid has no preconditions and cannot fail.
        Some(unsafe { libc::getuid() })
    }
    #[cfg(windows)]
    {
        None
    }
}

/// settings::account_home (`(getpwuid($<))[7]`): the account's home folder in the user
/// database, whatever HOME says, or None (no entry, or an empty folder). The consent keys rest on
/// it, so it never falls back to HOME; std's home_dir reads HOME first, hence the libc call.
/// The Linux builds are musl, whose getpwuid_r reads /etc/passwd (and asks nscd), not the name
/// services of a glibc perl: an account known only to those has no home here, and the consent
/// keys take their safe values. Windows: the profile folder of this process's own token
/// (GetUserProfileDirectoryW), in W-PATH-1's form, never USERPROFILE; None when the system does not say
/// or names no absolute path.
pub fn account_home() -> Option<Vec<u8>> {
    #[cfg(unix)]
    {
        let mut size = 1024;
        loop {
            // SAFETY: plain data, filled by the call.
            let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
            let mut buf: Vec<libc::c_char> = vec![0; size];
            let mut found: *mut libc::passwd = std::ptr::null_mut();
            // SAFETY: pw, buf (of the length given) and found live across the call.
            let rc = unsafe {
                libc::getpwuid_r(
                    libc::getuid(),
                    &mut pw,
                    buf.as_mut_ptr(),
                    buf.len(),
                    &mut found,
                )
            };
            if rc == libc::ERANGE && size < 1 << 20 {
                size *= 4;
                continue;
            }
            if rc != 0 || found.is_null() || pw.pw_dir.is_null() {
                return None;
            }
            // SAFETY: the call set pw_dir to a NUL-terminated string inside buf, still alive.
            let dir = unsafe { std::ffi::CStr::from_ptr(pw.pw_dir) }.to_bytes();
            return (!dir.is_empty()).then(|| dir.to_vec());
        }
    }
    #[cfg(windows)]
    {
        let dir = super::output_form(&win_profile_dir()?, super::OsKind::Windows);
        // (a name that is not Unicode has no faithful form here)
        let told = super::is_absolute(&dir, super::OsKind::Windows)
            && !dir.windows(3).any(|c| c == "\u{fffd}".as_bytes());
        told.then_some(dir)
    }
}

/// The profile folder of the user this process runs as, as the system writes it.
#[cfg(windows)]
fn win_profile_dir() -> Option<Vec<u8>> {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::TOKEN_QUERY;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows_sys::Win32::UI::Shell::GetUserProfileDirectoryW;
    let mut tok: HANDLE = std::ptr::null_mut();
    // SAFETY: the current process's pseudo handle; tok is filled by the call.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) } == 0 {
        return None;
    }
    let mut len = 0u32;
    // SAFETY: a size query (no buffer); tok is open.
    unsafe { GetUserProfileDirectoryW(tok, std::ptr::null_mut(), &mut len) };
    let mut buf = vec![0u16; len as usize];
    // SAFETY: buf holds `len` units and lives across the call; tok is open.
    let got = len != 0 && unsafe { GetUserProfileDirectoryW(tok, buf.as_mut_ptr(), &mut len) } != 0;
    // SAFETY: tok is this function's own handle, closed once.
    unsafe { CloseHandle(tok) };
    if !got {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0)?;
    Some(String::from_utf16_lossy(&buf[..end]).into_bytes())
}

/// W-PATH-4's Windows home from the values of HOME and USERPROFILE (None: unset): HOME when
/// set and not empty, else USERPROFILE, in W-PATH-1's output form; empty when neither gives
/// one. An empty HOME falls through, as the mod's windowsHome (plugin/hooks/lib/platform.ts)
/// does, where unix keeps it (Perl's `//`). Pure, so unix tests check it.
#[cfg(any(windows, test))]
fn windows_home(home: Option<std::ffi::OsString>, profile: Option<std::ffi::OsString>) -> Vec<u8> {
    home.filter(|h| !h.is_empty())
        .or(profile)
        .map(|h| {
            let t = h.to_string_lossy();
            super::output_form(t.as_bytes(), super::OsKind::Windows)
        })
        .unwrap_or_default()
}

/// util::expand_tilde: `~` alone is home(), a leading `~/` is home() and `/`; anything else
/// (`~user`, a `~` later on) as given.
pub fn expand_tilde(p: &[u8]) -> Vec<u8> {
    if p == b"~" {
        return home();
    }
    match p.strip_prefix(b"~/") {
        Some(rest) => {
            let mut h = home();
            h.push(b'/');
            h.extend_from_slice(rest);
            h
        }
        None => p.to_vec(),
    }
}

/// util::clean_path (util.pm:161-176): absolute (from `base`, else the current folder, Perl's
/// Cwd::getcwd), `~` expanded, empty and `.` parts dropped, `..` folded (above the root it
/// stays at the root), no symlink resolution; None for an empty path. The fold is
/// `plat::resolve` under this host's rules (W-PATH-2). On unix that is `plat::clean_with`, so
/// a current folder that cannot be read is empty, as Perl's undef base gives `/<p>`. On
/// Windows, W-PATH-1's output form first and W-PATH-3's absolute rule (`X:/...`, `//...`), the
/// drive or UNC root kept, a drive-form path never joined to `base` (W-PATH-3); a
/// rooted path with no drive (`\x`, `/x`, the MSYS `/c/x`) and a drive-relative one (`C:x`)
/// give None, as does a relative path when the current folder cannot be read (unit-tested on
/// every OS through tests/vectors/w_path_3.jsonl; run on Windows in the R0b native-test step).
pub fn clean_path(p: &[u8], base: Option<&[u8]>) -> Option<Vec<u8>> {
    if p.is_empty() {
        return None;
    }
    let os = super::OsKind::HOST;
    let p = expand_tilde(p);
    let base = match base {
        Some(b) => b.to_vec(),
        None if super::is_absolute(&p, os) => Vec::new(),
        None => cwd(),
    };
    super::resolve(&p, &base, os)
}

/// The current folder's bytes (getcwd), empty when it cannot be read. Windows: in W-PATH-1's
/// output form, as UTF-8 (W-ENC: OS strings become UTF-8, a lone surrogate U+FFFD).
fn cwd() -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        std::env::current_dir()
            .map(|d| d.as_os_str().as_bytes().to_vec())
            .unwrap_or_default()
    }
    #[cfg(windows)]
    {
        std::env::current_dir()
            .map(|d| super::output_form(d.to_string_lossy().as_bytes(), super::OsKind::Windows))
            .unwrap_or_default()
    }
}

/// The current folder as a path of this helper's: unix its bytes, Windows W-PATH-1's form; None when
/// it cannot be read.
pub fn here() -> Option<Vec<u8>> {
    os_bytes(&std::env::current_dir().ok()?)
}

/// An OS path's bytes: unix as they are; Windows in W-PATH-1's output form (std's
/// canonicalize gives `\\?\C:\...`, printed `C:/...`), as UTF-8 (W-ENC, `os_text`).
fn os_bytes(p: &std::path::Path) -> Option<Vec<u8>> {
    let t = os_text(p.as_os_str());
    #[cfg(windows)]
    let t = super::output_form(&t, super::OsKind::Windows);
    Some(t)
}

/// util::real_path (util.pm:179-193): clean_path(p), then the real path of its nearest
/// existing ancestor (Perl's `-e`, a stat: a dangling symlink does not exist) by realpath
/// (Cwd::abs_path; when that fails, the ancestor as it is), then the parts that do not exist
/// appended. None for an empty path. Windows: the walk keeps W-PATH-3's root (`real_with`,
/// unit-tested on every OS), and the real path is in W-PATH-1's output form (`os_bytes`).
pub fn real_path(p: &[u8]) -> Option<Vec<u8>> {
    let p = clean_path(p, None)?;
    Some(real_with(
        p,
        super::OsKind::HOST,
        |h| path(h).exists(),
        |h| {
            std::fs::canonicalize(path(h))
                .ok()
                .and_then(|r| os_bytes(&r))
        },
    ))
}

/// real_path's walk over a clean path under either OS's rules (W-PATH-3), with the file
/// system as two functions (`exists`: Perl's `-e`; `canon`: Cwd::abs_path), so unix tests run
/// the Windows rules: up to the nearest existing ancestor, never above the root (`/`, `X:/`,
/// `//server/share/`), its real path, then the parts that do not exist appended (a root's own
/// final `/` is not doubled). Under unix rules this is util::real_path's walk exactly.
pub(crate) fn real_with(
    p: Vec<u8>,
    os: super::OsKind,
    exists: impl Fn(&[u8]) -> bool,
    canon: impl Fn(&[u8]) -> Option<Vec<u8>>,
) -> Vec<u8> {
    let mut head = p;
    let mut tail: Vec<Vec<u8>> = Vec::new();
    while !super::is_root(&head, os) && !exists(&head) {
        tail.insert(0, basename(&head));
        head = super::parent(&head, os);
    }
    let real = canon(&head).unwrap_or(head);
    if tail.is_empty() {
        return real;
    }
    let mut out = real;
    if super::is_root(&out, os) && out.ends_with(b"/") {
        out.pop();
    }
    for t in tail {
        out.push(b'/');
        out.extend_from_slice(&t);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(p: &str) -> String {
        String::from_utf8(dirname(p.as_bytes())).unwrap()
    }

    fn b(p: &str) -> String {
        String::from_utf8(basename(p.as_bytes())).unwrap()
    }

    /// W-PATH-4 on Windows, as the mod's windowsHome: HOME when set and not empty, else
    /// USERPROFILE, in W-PATH-1's form; an empty HOME (set, but empty) falls through too.
    #[test]
    fn windows_home_skips_an_empty_home() {
        let h = |home: Option<&str>, profile: Option<&str>| {
            String::from_utf8(windows_home(home.map(Into::into), profile.map(Into::into))).unwrap()
        };
        assert_eq!(h(None, Some(r"C:\Prof\u")), "C:/Prof/u");
        assert_eq!(h(Some(""), Some(r"C:\Prof\u")), "C:/Prof/u");
        assert_eq!(h(Some(r"d:\h"), Some(r"C:\Prof\u")), "D:/h");
        assert_eq!(h(Some(""), None), "");
        assert_eq!(h(None, None), "");
        assert_eq!(h(Some(""), Some("")), "");
    }

    #[cfg(windows)]
    #[test]
    fn a_walk_up_ends_at_the_drive() {
        for (p, want) in [
            ("C:/a/b", "C:/a"),
            ("C:/a", "C:/"),
            ("C:/", "C:/"),
            ("//s/t/a", "//s/t/"),
            ("//s/t/", "//s/t/"),
        ] {
            assert_eq!(d(p), want, "{p}");
        }
        assert_eq!((d("a/b"), d("a")), ("a".to_string(), ".".to_string()));
    }

    #[test]
    fn dirname_and_basename_follow_util_pm() {
        // Each pair as `perl -e 'require "util.pm"; print util::dirname($ARGV[0])'` gives it.
        for (p, want) in [
            ("a", "."),
            ("", "."),
            ("/a", "/"),
            ("/", "/"),
            ("//a", "/"),
            ("a/b", "a"),
            ("a//b", "a"),
            ("/a/b/c", "/a/b"),
            ("a/b/", "a/b"),
            ("a/", "a"),
        ] {
            assert_eq!(d(p), want, "dirname {p:?}");
        }
        for (p, want) in [
            ("a", "a"),
            ("", ""),
            ("/", ""),
            ("/a/b", "b"),
            ("a/b/", "b"),
            ("a//", "a"),
        ] {
            assert_eq!(b(p), want, "basename {p:?}");
        }
    }

    #[test]
    fn mkdir_p_and_read_file() {
        let base = crate::testkit::fresh_dir("fs-test").unwrap();
        let deep = base.join("x/y");
        let deep_b = deep.to_str().unwrap().as_bytes();
        mkdir_p(deep_b).unwrap();
        mkdir_p(deep_b).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let m = std::fs::metadata(base.join("x"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(m & 0o777, 0o700);
        }
        let f = deep.join("f");
        std::fs::write(&f, b"hello").unwrap();
        let fb = f.to_str().unwrap().as_bytes();
        assert_eq!(read_file(fb, None).unwrap(), b"hello");
        assert_eq!(read_file(fb, Some(2)).unwrap(), b"he");
        assert_eq!(
            read_file(deep.join("none").to_str().unwrap().as_bytes(), None),
            None
        );
        // The error names the deepest component that failed, with the OS text only (Perl:
        // `mkdir <base>/x/y/f: File exists`); a folder is no readable file (PF-5), with or
        // without max.
        let file_as_dir = f.join("z");
        let form = |p: &std::path::Path| {
            String::from_utf8(crate::plat::output_form(
                &os_text(p.as_os_str()),
                crate::plat::OsKind::HOST,
            ))
            .unwrap()
        };
        let err = mkdir_p(form(&file_as_dir).as_bytes())
            .unwrap_err()
            .to_string();
        let want = format!("mkdir {}: ", form(&f));
        assert!(err.starts_with(&want), "{err}");
        #[cfg(unix)]
        assert_eq!(err, format!("{want}File exists"));
        assert_eq!(read_file(deep_b, None), None);
        assert_eq!(read_file(deep_b, Some(10)), None);
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// The same cases through Perl's util.pm, when perl is on this machine.
    #[cfg(unix)]
    #[test]
    fn mkdir_p_and_read_file_match_perl() {
        let lib = crate::testkit::repo_dir().join("plugin/helper/lib");
        let perl = std::path::Path::new("/usr/bin/perl");
        if !perl.exists() || !lib.join("util.pm").exists() {
            eprintln!("skipped: no /usr/bin/perl or plugin/helper/lib/util.pm");
            return;
        }
        let base = crate::testkit::fresh_dir("fs-perl").unwrap();
        std::fs::create_dir(base.join("x")).unwrap();
        std::fs::write(base.join("x/file"), b"").unwrap();
        let cases: Vec<String> = ["x/file/z", "x/file/z/w", "x/new/deeper", "x"]
            .iter()
            .map(|r| base.join(r).display().to_string())
            .chain([String::new()])
            .collect();
        let script = "require 'util.pm'; for my $d (@ARGV) { eval { util::mkdir_p($d) }; \
            my $e = $@; $e =~ s/\\n\\z//; print \"$e\\n\" } \
            for my $m (undef, 10) { my $r = util::read_file($ARGV[3], $m); \
            print defined $r ? \"D\" . length($r) . \"\\n\" : \"U\\n\" }";
        let o = std::process::Command::new(perl)
            .arg("-I")
            .arg(&lib)
            .arg("-e")
            .arg(script)
            .args(&cases)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let perl_lines: Vec<String> = String::from_utf8(o.stdout)
            .unwrap()
            .lines()
            .map(String::from)
            .collect();
        std::fs::remove_dir_all(base.join("x")).unwrap();
        std::fs::create_dir(base.join("x")).unwrap();
        std::fs::write(base.join("x/file"), b"").unwrap();
        let mut ours: Vec<String> = cases
            .iter()
            .map(|d| mkdir_p(d.as_bytes()).err().unwrap_or_default().to_string())
            .collect();
        for m in [None, Some(10)] {
            ours.push(match read_file(cases[3].as_bytes(), m) {
                Some(d) => format!("D{}", d.len()),
                None => "U".to_string(),
            });
        }
        std::fs::remove_dir_all(&base).unwrap();
        assert_eq!(ours, perl_lines);
    }

    /// home, clean_path and real_path through Perl's util.pm, when perl is on this machine:
    /// the same HOME and current folder (both inherited), relative and absolute paths, `.`,
    /// `..` past the root, `~` forms, a symlinked folder with parts that do not exist under
    /// it, a dangling symlink, and a missing path under the root.
    #[cfg(unix)]
    #[test]
    fn home_clean_real_match_perl() {
        let lib = crate::testkit::repo_dir().join("plugin/helper/lib");
        let perl = std::path::Path::new("/usr/bin/perl");
        if !perl.exists() || !lib.join("util.pm").exists() {
            eprintln!("skipped: no /usr/bin/perl or plugin/helper/lib/util.pm");
            return;
        }
        let base = crate::testkit::fresh_dir("fs-real").unwrap();
        std::fs::create_dir_all(base.join("d/e")).unwrap();
        std::os::unix::fs::symlink(base.join("d"), base.join("l")).unwrap();
        std::os::unix::fs::symlink(base.join("nowhere"), base.join("dangling")).unwrap();
        let b = base.display().to_string();
        let clean: Vec<String> = [
            "a/./b/../c",
            "/x//y/",
            "/..",
            "/../..",
            "..",
            ".",
            "~",
            "~/q/../r",
            "~x",
            "a~/b",
            "/",
            "rel/x",
        ]
        .iter()
        .map(|x| x.to_string())
        .collect();
        let real: Vec<String> = [
            format!("{b}/l/e"),
            format!("{b}/l/new/x/.."),
            format!("{b}/l/../d/e/f"),
            format!("{b}/dangling/x"),
            format!("{b}/d"),
            "/no-such-store-root/a/b".to_string(),
            "/".to_string(),
            "~/no-such-store-file".to_string(),
        ]
        .to_vec();
        let script = "require 'util.pm'; my ($nc, @a) = @ARGV; print util::home(), \"\\n\"; \
            for my $i (0 .. $#a) { my $r = $i < $nc ? util::clean_path($a[$i], $i % 2 ? '/base/x' : undef) \
            : util::real_path($a[$i]); print defined $r ? \"D$r\\n\" : \"U\\n\" } \
            my $e = util::clean_path(''); print defined $e ? \"D$e\\n\" : \"U\\n\"";
        let o = std::process::Command::new(perl)
            .arg("-I")
            .arg(&lib)
            .arg("-e")
            .arg(script)
            .arg(clean.len().to_string())
            .args(&clean)
            .args(&real)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let perl_lines: Vec<String> = String::from_utf8(o.stdout)
            .unwrap()
            .lines()
            .map(String::from)
            .collect();
        let shown = |r: Option<Vec<u8>>| match r {
            Some(v) => format!("D{}", String::from_utf8(v).unwrap()),
            None => "U".to_string(),
        };
        let mut ours = vec![String::from_utf8(home()).unwrap()];
        for (i, c) in clean.iter().enumerate() {
            let base = if i % 2 == 1 {
                Some(&b"/base/x"[..])
            } else {
                None
            };
            ours.push(shown(clean_path(c.as_bytes(), base)));
        }
        for r in &real {
            ours.push(shown(real_path(r.as_bytes())));
        }
        ours.push(shown(clean_path(b"", None)));
        std::fs::remove_dir_all(&base).unwrap();
        assert_eq!(ours, perl_lines);
        // the symlink is resolved: the real temp folder, `d` in place of `l`
        let canon = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        assert!(ours[clean.len() + 2].starts_with(&format!("D{}", canon.display())));
        assert!(
            ours[clean.len() + 2].ends_with("/d/new"),
            "{}",
            ours[clean.len() + 2]
        );
    }

    #[test]
    fn glibc_texts_by_errno() {
        assert_eq!(glibc_strerror(2), "No such file or directory");
        assert_eq!(glibc_strerror(36), "File name too long");
        assert_eq!(glibc_strerror(40), "Too many levels of symbolic links");
        assert_eq!(glibc_strerror(41), "Unknown error 41");
        assert_eq!(glibc_strerror(58), "Unknown error 58");
        assert_eq!(glibc_strerror(133), "Memory page has hardware error");
        assert_eq!(glibc_strerror(134), "Inappropriate file type or format");
        assert_eq!(glibc_strerror(135), "Unknown error 135");
        assert_eq!(glibc_strerror(-1), "Unknown error -1");
        assert!(GLIBC_STRERROR.iter().filter(|t| t.is_empty()).count() == 2);
    }

    /// On Linux every OS error reads as glibc's text, whatever C library is linked (the musl
    /// build's own texts for ELOOP and ENAMETOOLONG differ); a text that is not an OS error's
    /// stays as it is.
    #[cfg(target_os = "linux")]
    #[test]
    fn linux_os_errors_read_as_glibc() {
        for (n, want) in [
            (40, "Too many levels of symbolic links"),
            (36, "File name too long"),
            (17, "File exists"),
        ] {
            assert_eq!(os_reason(&std::io::Error::from_raw_os_error(n)), want);
        }
        let long = format!("/tmp/{}", "a".repeat(300));
        let e = std::fs::File::open(&long).unwrap_err();
        assert_eq!(os_reason(&e), "File name too long");
        let other = std::io::Error::other("not an OS error");
        assert_eq!(os_reason(&other), "not an OS error");
    }

    /// The table against a glibc Perl's `$!` for 1..=140, where this Linux has one; skipped
    /// elsewhere (macOS, a musl Perl). A text both know must be the same. That glibc may be
    /// older than the table's (2.43) and lack the newest numbers: past the highest number it
    /// names, its `Unknown error N` is accepted. It may be newer and name a number the table
    /// lacks: reported on stderr (add it to the table), not failed, so a new distro does not
    /// turn this red. Run in glibc 2.43 (Fedora 44), 2.36 (node:20) and 2.31 (Ubuntu 20.04).
    #[cfg(target_os = "linux")]
    #[test]
    fn glibc_table_matches_glibc_perl() {
        let perl = std::path::Path::new("/usr/bin/perl");
        if !perl.exists() {
            eprintln!("skipped: no /usr/bin/perl");
            return;
        }
        let o = std::process::Command::new(perl)
            .args([
                "-MConfig",
                "-e",
                "exit 3 unless $Config{gnulibc_version}; \
                 print \"$Config{gnulibc_version}\\n\"; \
                 for (1..140) { $! = $_; print \"$_\\t$!\\n\" }",
            ])
            .output()
            .unwrap();
        if o.status.code() == Some(3) {
            eprintln!("skipped: this Perl is not built on glibc");
            return;
        }
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let text = String::from_utf8(o.stdout).unwrap();
        let mut lines = text.lines();
        let version = lines.next().unwrap().to_string();
        let perl: Vec<(i32, String)> = lines
            .map(|line| {
                let (num, want) = line.split_once('\t').unwrap();
                (num.parse().unwrap(), want.to_string())
            })
            .collect();
        assert_eq!(perl.len(), 140);
        let unknown = |n: i32, t: &str| t == format!("Unknown error {n}");
        let perl_top = perl
            .iter()
            .filter(|(n, t)| !unknown(*n, t))
            .map(|(n, _)| *n)
            .max()
            .unwrap();
        let mut newer = Vec::new();
        for (n, want) in &perl {
            let ours = glibc_strerror(*n);
            match (unknown(*n, &ours), unknown(*n, want)) {
                (true, false) => newer.push(format!("{n} {want:?}")),
                (false, true) => assert!(
                    *n > perl_top,
                    "errno {n}: glibc {version} has no text for it below its highest ({perl_top})"
                ),
                _ => assert_eq!(&ours, want, "errno {n} (glibc {version})"),
            }
        }
        if !newer.is_empty() {
            eprintln!(
                "glibc {version} names errno numbers GLIBC_STRERROR lacks (add them): {}",
                newer.join(", ")
            );
        }
    }

    /// real_path's walk under both rule sets, with a made-up file system: the existing
    /// folders and their real paths.
    #[test]
    fn w_path_3_real_walk() {
        use super::super::OsKind;
        let real = |p: &str, os: OsKind, have: &[(&str, &str)]| {
            let have: Vec<(Vec<u8>, Vec<u8>)> = have
                .iter()
                .map(|(a, b)| (a.as_bytes().to_vec(), b.as_bytes().to_vec()))
                .collect();
            let out = real_with(
                p.as_bytes().to_vec(),
                os,
                |h| have.iter().any(|(a, _)| a == h),
                |h| have.iter().find(|(a, _)| a == h).map(|(_, b)| b.clone()),
            );
            String::from_utf8(out).unwrap()
        };
        let u = OsKind::Unix;
        let w = OsKind::Windows;
        // unix: util::real_path's walk
        assert_eq!(real("/a/b/c", u, &[("/a", "/r/a")]), "/r/a/b/c");
        assert_eq!(real("/a/b", u, &[("/", "/")]), "/a/b");
        assert_eq!(real("/a", u, &[("/a", "/x")]), "/x");
        assert_eq!(real("/a/b", u, &[]), "/a/b");
        // Windows: the drive and UNC roots hold, and their final `/` is not doubled
        assert_eq!(real("C:/a/b", w, &[("C:/", "C:/")]), "C:/a/b");
        assert_eq!(real("C:/a/b", w, &[]), "C:/a/b");
        assert_eq!(real("C:/a/b", w, &[("C:/a", "C:/Real")]), "C:/Real/b");
        assert_eq!(real("C:/", w, &[]), "C:/");
        assert_eq!(real("//srv/share/a", w, &[]), "//srv/share/a");
        assert_eq!(
            real("//srv/share/a/b", w, &[("//srv/share/a", "//srv/share/A")]),
            "//srv/share/A/b"
        );
        // the drive-relative `C:` is never asked
        assert_eq!(real("C:/x", w, &[("C:", "C:/elsewhere")]), "C:/x");
    }

    #[test]
    fn w_enc_windows_os_text() {
        // W-ENC's byte-path form on Windows: UTF-8 (invalid bytes U+FFFD), `/` as `\`.
        for (p, want) in [
            (&b"C:/work/proj/x.lock"[..], r"C:\work\proj\x.lock"),
            (b"//srv/share/a", r"\\srv\share\a"),
            (b"//?/C:/x", r"\\?\C:\x"),
            (br"C:\a/b", r"C:\a\b"),
            (b"rel/x", r"rel\x"),
            (b"c:/x", r"c:\x"),
            (
                "C:/caf\u{e9}/\u{1f600}".as_bytes(),
                "C:\\caf\u{e9}\\\u{1f600}",
            ),
            (b"C:/a\xffb", "C:\\a\u{fffd}b"),
            // WTF-8's lone surrogate never reaches here (args::bytes_of reads it as U+FFFD);
            // bytes that spell one decode as invalid UTF-8
            (b"x\xed\xa0\x80", "x\u{fffd}\u{fffd}\u{fffd}"),
            (b"", ""),
        ] {
            assert_eq!(windows_os_text(p), want, "{p:?}");
        }
    }

    /// H-5's Windows key: the FileId in decimal when it fits 64 bits (NTFS, Cygwin's number),
    /// `x` and 32 hex digits when not (ReFS), the file index without a FileId; two ReFS ids
    /// that share their low 64 bits give two keys.
    #[test]
    fn h_5_win_key() {
        assert_eq!(
            win_key(305419896, Some(0x0001_0000_0000_1234), 7),
            "305419896:281474976715316"
        );
        assert_eq!(win_key(0, Some(0), 9), "0:0");
        assert_eq!(
            win_key(u32::MAX, Some(u128::from(u64::MAX)), 0),
            "4294967295:18446744073709551615"
        );
        let a = win_key(5, Some((1u128 << 64) | 0x1234), 0x1234);
        let b = win_key(5, Some((2u128 << 64) | 0x1234), 0x1234);
        assert_eq!(a, "5:x00000000000000010000000000001234");
        assert_eq!(b, "5:x00000000000000020000000000001234");
        assert_ne!(a, b);
        assert_eq!(
            win_key(5, Some(u128::MAX), 0),
            format!("5:x{}", "f".repeat(32))
        );
        assert_eq!(
            win_key(5, None, 0xFFFF_0000_0000_0001),
            "5:18446462598732840961"
        );
    }

    /// H-5's unix half against Perl's own stat. No skip: the helper's test machines all have
    /// a Perl (the Perl helper is the reference), so a missing one fails here rather than
    /// passing with nothing compared.
    #[cfg(unix)]
    #[test]
    fn dev_ino_matches_perl_stat() {
        let perl = crate::seams::env("PATH")
            .into_iter()
            .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
            .map(|d| d.join("perl"))
            .chain([std::path::PathBuf::from("/usr/bin/perl")])
            .find(|p| p.is_file())
            .expect("dev_ino_matches_perl_stat needs a perl on PATH or at /usr/bin/perl");
        let base = crate::testkit::fresh_dir("fs-devino").unwrap();
        std::fs::create_dir_all(base.join("d")).unwrap();
        std::fs::write(base.join("f"), b"x").unwrap();
        std::os::unix::fs::symlink(base.join("f"), base.join("l")).unwrap();
        let paths = ["f", "d", "l", "none"].map(|n| base.join(n).display().to_string());
        let out = std::process::Command::new(perl)
            .args([
                "-e",
                r#"for (@ARGV) { my @s = stat $_; print @s ? "$s[0]:$s[1]\n" : "undef\n" }"#,
            ])
            .args(&paths)
            .output()
            .unwrap();
        let want: Vec<String> = String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .map(String::from)
            .collect();
        let got: Vec<String> = paths
            .iter()
            .map(|p| dev_ino(p.as_bytes()).unwrap_or_else(|| "undef".into()))
            .collect();
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(got, want);
        assert_eq!(got[0], got[2], "stat follows the link");
        assert_eq!(got[3], "undef");
    }

    /// W-FS-2: a rename is tried again while a reader holds the file, and no longer than the wait;
    /// another error is the answer at once.
    #[test]
    fn a_rename_waits_for_a_reader() {
        use std::io::{Error, ErrorKind};
        use std::time::{Duration, Instant};
        for held in [5, 32] {
            let mut left = 3;
            let act = || {
                left -= 1;
                match left {
                    0 => Ok(()),
                    _ => Err(Error::from_raw_os_error(held)),
                }
            };
            assert!(while_held(act, RENAME_WAIT).is_ok(), "{held}");
            assert_eq!(left, 0);
        }
        let (t, wait) = (Instant::now(), Duration::from_millis(60));
        let e = while_held(|| Err::<(), _>(Error::from_raw_os_error(32)), wait).unwrap_err();
        assert_eq!(e.raw_os_error(), Some(32));
        assert!(t.elapsed() >= wait);
        let mut n = 0;
        let gone = || {
            n += 1;
            Err::<(), _>(Error::from(ErrorKind::NotFound))
        };
        assert!(while_held(gone, RENAME_WAIT).is_err());
        assert_eq!(n, 1);
    }

    /// Who held the file may have written it: before every try but the first the caller is asked whether
    /// it is still the text it knows, and a disk without the second way keeps the first one's error.
    #[test]
    fn a_rename_that_waited_asks_before_it_replaces() {
        use std::cell::Cell;
        use std::io::Error;
        let no = |n: i32| move || Err(Error::from_raw_os_error(n));
        let (asked, done) = (Cell::new(0), Cell::new(0));
        let does = || {
            done.set(done.get() + 1);
            Ok(())
        };
        // still the known text for the first n questions
        let after = |n: i32| {
            asked.set(0);
            let asked = &asked;
            move || {
                asked.set(asked.get() + 1);
                asked.get() <= n
            }
        };
        // changed before the other way of the first round, and before the second round
        for n in [0, 1] {
            let first = Cell::new(true);
            let plain = || {
                if first.replace(false) {
                    no(5)()
                } else {
                    does()
                }
            };
            let second = || if n == 0 { does() } else { no(32)() };
            assert!(!tries(plain, second, after(n), RENAME_WAIT).unwrap(), "{n}");
            assert_eq!((done.get(), asked.get()), (0, n + 1));
        }
        assert!(tries(no(5), does, after(9), RENAME_WAIT).unwrap());
        assert!(tries(does, no(5), after(0), RENAME_WAIT).unwrap());
        assert_eq!((done.get(), asked.get()), (2, 0));
        let wait = std::time::Duration::from_millis(40);
        for (own, want) in [(1, 32), (50, 32), (87, 32), (5, 5)] {
            let t = std::time::Instant::now();
            let e = tries(no(32), no(own), || true, wait).unwrap_err();
            assert_eq!(e.raw_os_error(), Some(want), "{own}");
            assert!(t.elapsed() >= wait, "{own}");
        }
    }

    /// The same on Windows: an editor holds the file, writes it and lets it go while the rename waits.
    #[cfg(windows)]
    #[test]
    fn a_rename_leaves_what_was_written_meanwhile() {
        use std::io::Write;
        use std::os::windows::fs::OpenOptionsExt;
        let d = crate::testkit::fresh_dir("rename-while").unwrap();
        let (new, file) = (d.join("new"), d.join("settings.json"));
        std::fs::write(&file, "old").unwrap();
        std::fs::write(&new, "new").unwrap();
        let mut o = std::fs::OpenOptions::new();
        let mut editor = o.append(true).share_mode(3).open(&file).unwrap();
        let writes = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            editor.write_all(b", edited").unwrap();
        });
        let still = || std::fs::read(&file).is_ok_and(|b| b == b"old");
        assert!(!rename_while(&new, &file, still).unwrap());
        writes.join().unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"old, edited");
        assert!(new.is_file());
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// W-FS-2 on Windows: a file that a reader holds open with delete sharing is replaced, and the reader
    /// keeps the old text; without that sharing the rename fails after its wait and the file stays.
    #[cfg(windows)]
    #[test]
    fn a_rename_over_an_open_file() {
        use std::io::Read;
        use std::os::windows::fs::OpenOptionsExt;
        let d = crate::testkit::fresh_dir("rename-open").unwrap();
        let (new, file) = (d.join("new"), d.join("caf\u{e9}"));
        let open = |share: u32| {
            let mut o = std::fs::OpenOptions::new();
            o.read(true).share_mode(share).open(&file).unwrap()
        };
        std::fs::write(&file, "old").unwrap();
        std::fs::write(&new, "new").unwrap();
        let mut reader = open(7);
        rename(&new, &file).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"new");
        let mut t = String::new();
        reader.read_to_string(&mut t).unwrap();
        assert_eq!(t, "old");
        drop(reader);
        std::fs::write(&new, "newer").unwrap();
        let held = open(3);
        let t = std::time::Instant::now();
        assert!(rename(&new, &file).is_err());
        assert!(t.elapsed() >= RENAME_WAIT);
        drop(held);
        assert_eq!(std::fs::read(&file).unwrap(), b"new");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// owned_by_me: a file this test makes is this user's; one the system owns is not (unix:
    /// `/`, root's, unless the test runs as root; Windows: kernel32.dll, TrustedInstaller's);
    /// a missing file is not.
    #[test]
    fn owned_by_me_compares_the_owner() {
        let base = crate::testkit::fresh_dir("owner-test").unwrap();
        let f = base.join("mine");
        std::fs::write(&f, b"x").unwrap();
        assert!(owned_by_me(&f), "a file this test made");
        assert!(!owned_by_me(&base.join("missing")), "a missing file");
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let root = std::fs::metadata(&f).unwrap().uid() == 0;
            assert_eq!(owned_by_me(std::path::Path::new("/")), root, "/ is root's");
        }
        #[cfg(windows)]
        {
            let sys = crate::seams::env("SystemRoot").expect("SystemRoot");
            let k = std::path::Path::new(&sys)
                .join("System32")
                .join("kernel32.dll");
            assert!(k.is_file(), "{k:?}");
            assert!(!owned_by_me(&k), "{k:?} is TrustedInstaller's");
        }
        std::fs::remove_dir_all(&base).unwrap();
    }
}
