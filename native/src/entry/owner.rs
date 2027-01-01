//! Who owns a file on Windows, for the Windows entry and for the helper (plat/fs.rs).

/// owned_by_me's Windows comparison: None when a call fails.
pub fn is_token_user(p: &std::path::Path) -> Option<bool> {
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
