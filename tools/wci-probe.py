"""Throwaway probe: runs a few calls on Windows and prints what they left."""
import ctypes, os, shutil, struct, subprocess, sys, tempfile
sys.path.insert(0, "tools/lib")
import win_owner
win_owner.own_new_files()
EXE = os.path.abspath("plugin/scripts/native/store-windows-amd64.exe").replace("\\", "/")
k = ctypes.WinDLL("kernel32", use_last_error=True)
k.CreateFileW.argtypes = [ctypes.c_wchar_p, ctypes.c_uint32, ctypes.c_uint32, ctypes.c_void_p, ctypes.c_uint32, ctypes.c_uint32, ctypes.c_void_p]
k.CreateFileW.restype = ctypes.c_void_p
k.SetFileInformationByHandle.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_void_p, ctypes.c_uint32]
k.CloseHandle.argtypes = [ctypes.c_void_p]
k.MoveFileExW.argtypes = [ctypes.c_wchar_p, ctypes.c_wchar_p, ctypes.c_uint32]


def posix_rename(old, new, flags):
    h = k.CreateFileW(old, 0x10000, 7, None, 3, 0x02200000, None)
    name = new.encode("utf-16-le")
    buf = struct.pack("<IIQI", flags, 0, 0, len(name)) + name + b"\0\0\0\0"
    ok = k.SetFileInformationByHandle(h, 22, buf, len(buf))
    e = ctypes.get_last_error()
    k.CloseHandle(h)
    return "ok" if ok else e


d = tempfile.mkdtemp(prefix="ren-")
for where in (d, tempfile.mkdtemp(prefix="ren-", dir=os.getcwd())):
    for share in (7, 3):
        for what in ("MoveFileExW", "posix", "posix+ro", "plain-ex"):
            new, old = os.path.join(where, "t"), os.path.join(where, "o")
            for p in (new, old):
                open(p, "w").write(p)
            h = k.CreateFileW(new, 0x80000000, share, None, 3, 0x80, None)
            if what == "MoveFileExW":
                r = "ok" if k.MoveFileExW(old, new, 1) else ctypes.get_last_error()
            else:
                r = posix_rename(old, new, {"posix": 3, "posix+ro": 0x43, "plain-ex": 1}[what])
            print("RENAME", where[:3], "share", share, what, r, flush=True)
            k.CloseHandle(h)


def run(argv, env=None, cwd=None):
    r = subprocess.run(argv, env=env, cwd=cwd, capture_output=True, text=True, encoding="utf-8", errors="replace", stdin=subprocess.DEVNULL)
    print("$", argv, r.returncode, flush=True)
    print(r.stdout[-3000:], r.stderr[-3000:], flush=True)


h = tempfile.mkdtemp(prefix="home-").replace("\\", "/")
os.makedirs(h + "/x/y")
base = dict(os.environ, HOME=h, USERPROFILE=h, STORE_PLUGIN_ROOT=os.path.abspath("plugin").replace("\\", "/"))
print("sh:", shutil.which("sh"), "perl:", shutil.which("perl"))
for first in (None, "C:\\gitbash\\usr\\bin", "C:\\gitbash\\bin"):
    e = dict(base)
    if first:
        e["PATH"] = first + os.pathsep + e["PATH"]
    print("== PATH first", first)
    run([EXE, "prune", "--root", h + "/x/y", "--protect", h + "/x"], e, h)
run(["C:/gitbash/bin/bash.exe", "plugin/scripts/afk-compact-store", "prune", "--root", h + "/x/y", "--protect", h + "/x"], base)
run(["C:/gitbash/usr/bin/sh.exe", "plugin/scripts/afk-compact-store", "prune", "--root", h + "/x/y", "--protect", h + "/x"], dict(base, STORE_HELPER="perl"))
