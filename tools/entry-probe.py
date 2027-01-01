"""probe.py DIR: the Windows entry of DIR (built with windows_routed true) in a copy of this checkout's plugin, with the
real native helper and Git Bash's real Perl; no test mode, a home of its own, nothing of the account's read.
Prints one PASS or FAIL line a check, and the times of 10 starts. Exit 1 on a FAIL."""
import json, os, shutil, statistics, subprocess, sys, time

REPO = os.getcwd()
sys.path.insert(0, os.path.join(REPO, "tools", "lib"))
import win_owner  # noqa: E402

win_owner.own_new_files()
bins = os.path.abspath(sys.argv[1])
NAME = json.load(open("brand.json", encoding="utf-8"))["name"]
W = "C:\\ew"
shutil.rmtree(W, ignore_errors=True)
P = W + "\\a b\\plug"
shutil.copytree("plugin", P, ignore=shutil.ignore_patterns("tests", "native"))
S = P + "\\scripts"
os.makedirs(S + "\\native")
shutil.copyfile(bins + "\\" + NAME + "-store", S + "\\" + NAME + "-store")    # the sh shim, built routed too
E = S + "\\" + NAME + "-store.exe"
shutil.copyfile(bins + "\\afk-compact-store.exe", E)
shutil.copyfile(bins + "\\store.exe", S + "\\native\\store-windows-amd64.exe")
MF = S + "\\native\\MANIFEST"


def manifest(amd="store-windows-amd64.exe", arm="store-windows-amd64.exe"):
    open(MF, "w", newline="\n").write("windows-amd64 exe {}\nwindows-arm64 exe {}\n".format(amd, arm))


manifest()
H = W + "\\home"
PROJ = W + "\\proj"
os.makedirs(H)
os.makedirs(PROJ)
SYS = os.environ["SystemRoot"]
ENV = {"SystemRoot": SYS, "SystemDrive": "C:", "ProgramFiles": os.environ["ProgramFiles"], "USERPROFILE": H, "HOME": H,
       "TEMP": W + "\\t", "TMP": W + "\\t", "PATH": SYS + "\\System32;" + SYS, "OS": "Windows_NT",
       "PROCESSOR_ARCHITECTURE": "AMD64"}
os.makedirs(ENV["TEMP"])
SID = "0f0f0f0f-1111-4222-8333-444444444444"
bad = 0


def run(args, env=None, stdin=b"", prog=None):
    e = dict(ENV, **(env or {}))
    t = time.monotonic()
    r = subprocess.run((prog or [E]) + args, input=stdin, capture_output=True, env=e, cwd=PROJ, timeout=60)
    return r.returncode, r.stdout, r.stderr, int((time.monotonic() - t) * 1000)


def check(what, ok, got):
    global bad
    bad += not ok
    print("{} {}{}".format("PASS" if ok else "FAIL", what, "" if ok else ": " + repr(got)[:1500]), flush=True)


def log():
    out = []
    for d, _, fs in os.walk(H):
        for f in fs:
            if f.endswith(".classic.jsonl"):
                out += open(os.path.join(d, f), encoding="utf-8").read().splitlines()
    return out


pay = json.dumps({"session_id": SID, "cwd": PROJ, "hook_event_name": "SessionStart", "source": "startup",
                  "transcript_path": W + "\\t\\x.jsonl"}).encode()
perl = {"STORE_HELPER": "perl"}

r = run(["ident", "--sid", SID])
check("ident, native", r[0] == 0 and r[1].startswith(b"{") and r[2] == b"", r)
p = run(["ident", "--sid", SID], perl)
check("ident, Git Bash's Perl", p[0] == 0 and p[1].startswith(b"{") and p[2] == b"", p)
for how, env in (("native", {}), ("Perl", perl)):
    for a in (["status"], ["settings", "show"]):
        r = run(a, env)
        check("{}, {}: answers and no refusal".format(a[0], how), r[0] in (0, 1) and r[1] and b"REFUSED" not in r[1], r)
    for ev in ("SessionStart", "UserPromptSubmit", "Stop", "SessionEnd", "PreCompact"):
        r = run(["hook", ev], env, pay.replace(b"SessionStart", ev.encode()))
        check("hook {}, {}: exit 0, no stderr".format(ev, how), r[0] == 0 and r[2] == b"", r)
        print("     {} ms, {} bytes".format(r[3], len(r[1])))
    r = run(["cache", "--bar", "--sid", SID], env)
    check("cache --bar, {}".format(how), r[0] == 0 and r[2] == b"", r)
    r = run(["no-such-sub"], env)
    check("an unknown subcommand, {}: 64".format(how), r[0] == 64, r)
rows = log()
check("the hooks left rows", len(rows) > 0, rows)
check("no row says that a helper was missing or fell back", not [x for x in rows if "runtime_missing" in x or "native_fallback" in x], rows)
marks = [os.path.join(d, f) for d, _, fs in os.walk(H + "\\.local\\state") if "\\native" in d for f in fs]
check("no marker after good starts", marks == [], marks)

# a broken native file: the session start finds it, and every later call runs in Perl, by both entries
GIT = os.environ["ProgramFiles"] + "\\Git"
SH = [GIT + "\\bin\\sh.exe", (S + "\\" + NAME + "-store").replace("\\", "/")]
SHENV = {"PATH": GIT + "\\usr\\bin;" + ENV["PATH"]}
r = run(["ident", "--sid", SID], SHENV, prog=SH)
check("ident by the sh shim, routed: native", r[0] == 0 and r[2] == b"", r)
good = S + "\\native\\store-windows-amd64.exe"
shutil.move(good, good + ".good")
open(good, "wb").write(b"not a program")
t = time.time() - 60
os.utime(good, (t, t))
r = run(["hook", "SessionStart"], {}, pay)
check("a broken file, SessionStart: exit 0", r[0] == 0 and r[2] == b"", r)
marks = [os.path.join(d, f) for d, _, fs in os.walk(H + "\\.local\\state") if "\\native" in d for f in fs]
check("a broken file: one marker, below native\\c\\", len(marks) == 1 and "\\native\\c\\ew\\a b\\plug\\" in marks[0], marks)
check("a broken file: the session's row names it", any("native_fallback" in x and "exec-failed" in x for x in log()), log()[-3:])
r = run(["ident", "--sid", SID])
check("a broken file, then ident by the entry: Perl answers", r[0] == 0 and r[1].startswith(b"{"), r)
r = run(["ident", "--sid", SID], SHENV, prog=SH)
check("a broken file, then ident by the sh shim: the same marker, Perl answers", r[0] == 0 and r[1].startswith(b"{"), r)
os.remove(good)
shutil.move(good + ".good", good)
run(["hook", "SessionStart"], {}, pay)
marks = [os.path.join(d, f) for d, _, fs in os.walk(H + "\\.local\\state") if "\\native" in d for f in fs]
check("the good file is back: the next session start takes the marker away", marks == [], marks)

# a call the native helper hands to Perl, with no sh on PATH: through the entry
q = W + "\\cmd file.txt"
open(q, "w").write("git status\n")
r = run(["risk", "--cmd-file", q])
check("risk (Perl's by design on Windows), no sh on PATH: answered", b"REFUSED" not in r[1] and r[0] in (0, 1), r)
# the same, asked as Git Bash's side spells the operand, and as a mod call does while Perl answers
note = W + "\\note a.txt"
open(note, "w").write("plain words\n")
for how, env in (("native", {}), ("Perl", perl)):
    for p in (note, note.replace("\\", "/"), "/c" + note[2:].replace("\\", "/")):
        r = run(["stash", p], env)
        last = r[1].decode("utf-8", "replace").strip().split("\n")[-1]
        there = last if not last.startswith("/c/") else "C:" + last[2:]
        check("stash {}, {}: copied".format(p[:2], how), r[0] == 0 and os.path.isfile(there), r)
# with an sh on PATH the hand-over runs the launcher's script, though the .exe is there (here one that would say so)
shutil.move(E, E + ".kept")
shutil.copyfile(SYS + "\\System32\\where.exe", E)
r = run(["risk", "--cmd-file", q], SHENV, prog=SH)
check("risk with an sh on PATH: by the script, not by the .exe", b"REFUSED" not in r[1] and r[0] in (0, 1) and b"where" not in r[1] + r[2].lower(), r)
os.remove(E)
shutil.move(E + ".kept", E)
# one row without a helper: both entries refuse native for both
manifest(arm="gone.exe")
r = run(["hook", "SessionStart"], {}, pay)
check("one Windows row without its file: the session's row says no-binary", any("no-binary" in x for x in log()), log()[-2:])
manifest()

if "--mod" in sys.argv:
    node = shutil.which("node")
    t = subprocess.run([node, "--import", "./tools/two-helpers-reg.mjs", "tools/two-helpers.mjs", P, W + "\\two"], capture_output=True)
    print(t.stdout.decode("utf-8", "replace") + t.stderr.decode("utf-8", "replace")[-2000:], flush=True)
    bad += t.returncode != 0

for what, env, a, i in (("ident native", {}, ["ident", "--sid", SID], b""), ("ident Perl", perl, ["ident", "--sid", SID], b""),
                        ("hook Stop native", {}, ["hook", "Stop"], pay), ("hook SessionStart native", {}, ["hook", "SessionStart"], pay),
                        ("hook Stop Perl", perl, ["hook", "Stop"], pay)):
    ms = sorted(run(a, env, i)[3] for _ in range(10))
    print("TIME {}: median {} ms, {} to {}".format(what, int(statistics.median(ms)), ms[0], ms[-1]), flush=True)
ms = sorted(run(["ident", "--sid", SID], {}, prog=[good])[3] for _ in range(10))
print("TIME the native file alone: median {} ms, {} to {}".format(int(statistics.median(ms)), ms[0], ms[-1]))
sys.exit(1 if bad else 0)
