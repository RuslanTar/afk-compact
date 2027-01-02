"""A copy of the plugin with Windows switched on, for the port's round on the Windows PC
(tools/native-pc-entry, tools/native-pc-session). The repo's own plugin/ is only read.

make(repo, entry, native, dst) writes the copy: the files of plugin/, the sh launcher as tools/build makes
it once src/native/routing.json routes Windows, hooks/lib/platform.ts with WINDOWS_ROUTING true, hooks/hooks.json in the exec
form (`command` and `args`, no shell), the Windows entry scripts/<name>-store.exe, the native helper and a
manifest with both Windows rows. Each text it turns must be there exactly once, in its old or its new
form; anything else ends it, so a change of the launcher cannot leave a copy that is half on."""
import importlib.machinery
import importlib.util
import json
import os
import re
import shutil
import subprocess

HOOK_SHELL = re.compile(r'^"(\$\{CLAUDE_PLUGIN_ROOT\}/[^"]+)" (hook [A-Za-z]+(?: --page [0-9]+)?)$')
LONG = "\\\\?\\"


def brand(repo):
    with open(os.path.join(repo, "brand.json"), encoding="utf-8") as f:
        return json.load(f)["name"]


def wide(p):
    """p in the form that takes any length on Windows; p itself elsewhere."""
    p = os.path.abspath(p)
    return LONG + p if os.name == "nt" and not p.startswith(LONG) else p


def turn(text, off, on, what):
    """text with its one `off` line turned to `on`; one that is on already stays."""
    got = (len(re.findall(r"(?m)^" + re.escape(off) + r"$", text)), len(re.findall(r"(?m)^" + re.escape(on) + r"$", text)))
    if got not in ((1, 0), (0, 1)):
        raise ValueError("{}: {} lines off and {} on, want one".format(what, *got))
    return re.sub(r"(?m)^" + re.escape(off) + r"$", lambda _: on, text)


def exec_form(doc):
    """hooks.json with each command hook started without a shell."""
    for groups in doc["hooks"].values():
        for g in groups:
            for h in g["hooks"]:
                if h.get("type") != "command" or "args" in h:
                    continue
                m = HOOK_SHELL.match(h["command"])
                if not m:
                    raise ValueError("a hook that is not the launcher's: " + h["command"])
                h["command"], h["args"] = m.group(1), m.group(2).split(" ")
    return doc


def launcher(repo):
    """The sh launcher's text with Windows switched on, by the repo's own tools/build: some of its lines are there
    only then, so the flag alone is no switch. Nothing is written."""
    ld = importlib.machinery.SourceFileLoader("tools_build", os.path.join(repo, "tools", "build"))
    b = importlib.util.module_from_spec(importlib.util.spec_from_loader(ld.name, ld))
    ld.exec_module(b)
    subs = b.routing()[0]
    b.routing = lambda: (subs, 1)
    with open(os.path.join(repo, "brand.json"), encoding="utf-8") as f:
        text = b.launcher_text(json.load(f))
    if not re.search(r"(?m)^store_windows_routed=1$", text):
        raise ValueError("tools/build made a launcher that does not route Windows")
    return text


def _edit(path, how):
    with open(path, encoding="utf-8", newline="") as f:
        text = f.read()
    with open(path, "w", encoding="utf-8", newline="") as f:
        f.write(how(text))


def make(repo, entry, native, dst):
    """The routed copy at dst (must not exist). entry: the Windows entry, native: the helper. Returns dst."""
    name = brand(repo)
    top = wide(dst)
    shutil.copytree(os.path.join(repo, "plugin"), top, ignore=shutil.ignore_patterns("tests", "native", ".DS_Store"))
    scripts = os.path.join(top, "scripts")
    _edit(os.path.join(scripts, name + "-store"), lambda _: launcher(repo))
    line = "export const WINDOWS_ROUTING: boolean = "
    _edit(os.path.join(top, "hooks", "lib", "platform.ts"), lambda t: turn(t, line + "false", line + "true", "platform.ts"))
    _edit(os.path.join(top, "hooks", "hooks.json"), lambda t: json.dumps(exec_form(json.loads(t)), indent=2) + "\n")
    os.makedirs(os.path.join(scripts, "native"))
    shutil.copyfile(entry, os.path.join(scripts, name + "-store.exe"))
    shutil.copyfile(native, os.path.join(scripts, "native", "store-windows-amd64.exe"))
    manifest(dst)
    return dst


def manifest(plugin, amd="store-windows-amd64.exe", arm="store-windows-amd64.exe"):
    with open(os.path.join(wide(plugin), "scripts", "native", "MANIFEST"), "w", encoding="utf-8", newline="\n") as f:
        f.write("windows-amd64 exe {}\nwindows-arm64 exe {}\n".format(amd, arm))


def home_env(work, home):
    """The environment of an ordinary Windows program, with a home and a temp folder in work and no Git on PATH."""
    sysroot = os.environ.get("SystemRoot", "C:\\Windows")
    tmp = os.path.join(work, "t")
    local, roaming = (os.path.join(home, "AppData", x) for x in ("Local", "Roaming"))
    for d in (home, tmp, local, roaming):
        os.makedirs(d, exist_ok=True)
    return {"SystemRoot": sysroot, "windir": sysroot, "SystemDrive": sysroot[:2], "ComSpec": sysroot + "\\System32\\cmd.exe",
            "ProgramFiles": os.environ.get("ProgramFiles", ""), "ProgramData": os.environ.get("ProgramData", ""), "USERPROFILE": home,
            "HOME": home, "APPDATA": roaming, "LOCALAPPDATA": local, "TEMP": tmp, "TMP": tmp, "OS": "Windows_NT",
            "PATH": ";".join([sysroot + "\\System32", sysroot, sysroot + "\\System32\\WindowsPowerShell\\v1.0"]),
            "PATHEXT": ".COM;.EXE;.BAT;.CMD", "USERNAME": "round", "NUMBER_OF_PROCESSORS": str(os.cpu_count() or 1),
            "PROCESSOR_ARCHITECTURE": os.environ.get("PROCESSOR_ARCHITECTURE", "AMD64")}


def find_claude():
    """The PC's installed Claude Code program (claude.exe), or None: on the PATH the PC keeps, where its installers
    put it, or behind npm's claude.cmd. Inside a kit step PATH holds a stand-in first, which is no .exe."""
    import winreg
    dirs = []
    for root, key in ((winreg.HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment"), (winreg.HKEY_CURRENT_USER, "Environment")):
        try:
            with winreg.OpenKey(root, key) as k:
                dirs += [winreg.ExpandEnvironmentStrings(x) for x in winreg.QueryValueEx(k, "Path")[0].split(";") if x]
        except OSError:
            pass
    prof = os.environ.get("ISOLATE_REAL_PROFILE") or os.environ.get("USERPROFILE", "")
    dirs += [os.path.join(prof, *x) for x in ((".local", "bin"), ("AppData", "Roaming", "npm"), ("AppData", "Local", "Microsoft", "WinGet", "Links"))]
    dirs += [d for d in os.environ.get("PATH", "").split(";") if d]
    for d in dirs:
        exe = os.path.join(d, "claude.exe")
        if os.path.isfile(exe):
            return exe
        if os.path.isfile(os.path.join(d, "claude.cmd")):
            for sub, _, fs in os.walk(os.path.join(d, "node_modules", "@anthropic-ai")):
                if "claude.exe" in fs:
                    return os.path.join(sub, "claude.exe")
    return None


def mod_rows(home):
    """The rows the mod wrote, as text: <sid>.jsonl through the helper, <sid>/events/*.json without one."""
    out = []
    for d, _, fs in os.walk(wide(home)):
        for f in sorted(fs):
            if re.match(r"^[0-9a-f-]{36}\.jsonl$", f) or (os.path.basename(d) == "events" and f.endswith(".json")):
                with open(os.path.join(d, f), encoding="utf-8", errors="replace") as fh:
                    out += [x for x in fh.read().splitlines() if x]
    return out


def rows(home):
    """Every row of the hooks' logs below home, as text."""
    out = []
    for d, _, fs in os.walk(wide(home)):
        for f in sorted(fs):
            if f.endswith(".classic.jsonl"):
                with open(os.path.join(d, f), encoding="utf-8", errors="replace") as fh:
                    out += fh.read().splitlines()
    return out


def markers(home):
    """The marker files (SEL-7) below home's state folder."""
    return [os.path.join(d, f) for d, _, fs in os.walk(wide(os.path.join(home, ".local", "state")))
            if os.sep + "native" in d for f in fs]


def processes(folder):
    """[(pid, parent, program)] of the running programs whose file or command line lies in folder (Windows)."""
    ps = ("Get-CimInstance Win32_Process | ForEach-Object { [string]$_.ProcessId + [char]9 + $_.ParentProcessId + [char]9 + "
          "$_.ExecutablePath + [char]9 + $_.CommandLine }")
    r = subprocess.run([os.path.join(os.environ["SystemRoot"], "System32", "WindowsPowerShell", "v1.0", "powershell.exe"),
                        "-NoLogo", "-NoProfile", "-NonInteractive", "-Command", ps], capture_output=True, timeout=120)
    low, out = folder.lower().replace("/", "\\"), []
    for ln in r.stdout.decode("utf-8", "replace").splitlines():
        f = (ln + "\t\t\t").split("\t")
        if f[0].isdigit() and int(f[0]) != os.getpid() and low in (f[2] + " " + f[3]).lower().replace("/", "\\"):
            out.append((int(f[0]), int(f[1] or 0), f[2] or f[3][:80]))
    return out


def remove(folder):
    """Takes a work folder away, paths of any length too; links in it go as links. '' or why it stayed."""
    def again(fn, p, _):
        os.chmod(p, 0o700)
        fn(p)
    for _ in range(3):
        try:
            shutil.rmtree(wide(folder), onerror=again)
            return ""
        except FileNotFoundError:
            return ""
        except OSError as e:
            why = str(e)
            subprocess.run(["ping", "-n", "3", "127.0.0.1"] if os.name == "nt" else ["true"], stdout=subprocess.DEVNULL)
    return why


class Report:
    """PASS, FAIL, NOT RUN and FACT lines, and the last line."""

    def __init__(self, word):
        self.word, self.n = word, {"PASS": 0, "FAIL": 0, "NOT RUN": 0}

    def line(self, verdict, what, why=""):
        self.n[verdict] += 1
        print("{} {}{}".format(verdict, what, ": " + str(why)[:1500] if why else ""), flush=True)

    def check(self, what, ok, got=""):
        self.line("PASS" if ok else "FAIL", what, "" if ok else repr(got))
        return bool(ok)

    def fact(self, text):
        print("FACT " + text, flush=True)

    def end(self):
        ok = not self.n["FAIL"] and self.n["PASS"]
        print("{}: {} ({} pass, {} fail, {} not run)".format(self.word, "PASS" if ok else "FAIL", self.n["PASS"],
                                                            self.n["FAIL"], self.n["NOT RUN"]), flush=True)
        return 0 if ok else 1
