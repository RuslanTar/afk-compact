"""Throwaway probe: XDG_STATE_HOME on Windows: what each helper is given and which folder it takes."""
import os, subprocess, sys
sys.path.insert(0, "tools/lib")
import win_owner
win_owner.own_new_files()
GIT = "C:/gitbash/usr/bin/"
PLUGIN = os.path.abspath("plugin").replace("\\", "/")
EXE = PLUGIN + "/scripts/native/store-windows-amd64.exe"
home = os.path.join(os.environ["RUNNER_TEMP"], "xh")
os.makedirs(home, exist_ok=True)
SHOW = "import os;print(repr(os.environ.get('XDG_STATE_HOME')))"


def run(argv, **env):
    e = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "STORE", "XDG"))}
    e.update(HOME=home, USERPROFILE=home, PATH=GIT.replace("/", "\\") + ";" + e["PATH"], **env)
    p = subprocess.run(argv, env=e, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=120)
    return p.returncode, p.stdout + p.stderr


def root(t):
    return [x for x in t[1].split("\n") if "state" in x.lower()][:4] or t[1][:200]


for v in ("C:\\state", "C:/state", "/c/state", "c:\\state", "/c/state/", "/state", "state"):
    print("VALUE", v)
    print("  python started by sh sees ", run([GIT + "sh.exe", "-c", 'python -c "$1"', "sh", SHOW], XDG_STATE_HOME=v)[1].strip())
    print("  perl started by sh sees   ", run([GIT + "sh.exe", "-c", "perl -e 'print $ENV{XDG_STATE_HOME}'"], XDG_STATE_HOME=v)[1].strip())
    print("  python, kept by EXCL      ", run([GIT + "sh.exe", "-c", 'MSYS2_ENV_CONV_EXCL=XDG_STATE_HOME python -c "$1"', "sh", SHOW], XDG_STATE_HOME=v)[1].strip())
    for name, argv, more in (("native alone   ", [EXE], {"STORE_PLUGIN_ROOT": PLUGIN}),
                             ("sh, native     ", [GIT + "sh.exe", PLUGIN + "/scripts/afk-compact-store"], {"STORE_HELPER": "native"}),
                             ("sh, perl       ", [GIT + "sh.exe", PLUGIN + "/scripts/afk-compact-store"], {"STORE_HELPER": "perl"})):
        for cmd in (["status"], ["settings"]):
            print("  ", name, cmd[0], root(run(argv + cmd, XDG_STATE_HOME=v, **more)))
    sys.stdout.flush()
