"""Windows: the files a test tool and its children make belong to the user who runs it.

An elevated administrator's token gives new files the Administrators group as their owner (GitHub's
Windows runners are such an account), and the native helper takes a test-stage marker only from its
own user (plat::fs::owned_by_me). own_new_files() sets this process's default owner to its user, as
Cygwin's start does; a child process starts with a copy of the token, so its files follow. In a
session that is not elevated the owner is the user already and nothing changes."""
import os


def own_new_files():
    """True when new files of this process and its children belong to its user; elsewhere than on
    Windows, True with nothing done. OSError when Windows refuses."""
    if os.name != "nt":
        return True
    import ctypes
    from ctypes import wintypes
    adv = ctypes.WinDLL("advapi32", use_last_error=True)
    k = ctypes.WinDLL("kernel32", use_last_error=True)
    k.GetCurrentProcess.restype = wintypes.HANDLE
    k.CloseHandle.argtypes = (wintypes.HANDLE,)
    adv.OpenProcessToken.argtypes = (wintypes.HANDLE, wintypes.DWORD, ctypes.POINTER(wintypes.HANDLE))
    adv.GetTokenInformation.argtypes = (wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD,
                                        ctypes.POINTER(wintypes.DWORD))
    adv.SetTokenInformation.argtypes = (wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD)

    def ok(done):
        if not done:
            raise ctypes.WinError(ctypes.get_last_error())
    query, adjust_default, token_user, token_owner = 0x8, 0x80, 1, 4
    tok = wintypes.HANDLE()
    ok(adv.OpenProcessToken(k.GetCurrentProcess(), query | adjust_default, ctypes.byref(tok)))
    try:
        need = wintypes.DWORD()
        adv.GetTokenInformation(tok, token_user, None, 0, ctypes.byref(need))
        buf = ctypes.create_string_buffer(need.value)
        ok(adv.GetTokenInformation(tok, token_user, buf, need, ctypes.byref(need)))
        # TOKEN_USER starts with the pointer to the user's SID; TOKEN_OWNER is such a pointer
        sid = ctypes.c_void_p.from_buffer(buf)
        ok(adv.SetTokenInformation(tok, token_owner, ctypes.byref(sid), ctypes.sizeof(sid)))
    finally:
        k.CloseHandle(tok)
    return True
