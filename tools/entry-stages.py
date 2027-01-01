"""stages.py DIR: `begin` by one helper and `stamp`, `evidence`, `publish` by the other, on Windows, with the real native
helper and Git Bash's real Perl, through the Windows entry and through the sh launcher (DIR: built with windows_routed true).
A home and a repository of its own for each pair; nothing of the account's is read. One line a pair: PASS when the handoff
is there, else FAIL with what was said. Then, for each pair that fails, which text inside the stage's settings.json keeps it
from working: the same again with the stage's paths respelled for the second helper. Exit 1 on a FAIL of a pair."""
import json, os, re, shutil, subprocess, sys

REPO = os.getcwd()
sys.path.insert(0, os.path.join(REPO, "tools", "lib"))
import win_owner  # noqa: E402

win_owner.own_new_files()
bins = os.path.abspath(sys.argv[1])
NAME = json.load(open("brand.json", encoding="utf-8"))["name"]
W = "C:\\st"
shutil.rmtree(W, ignore_errors=True)
P = W + "\\plug"
shutil.copytree("plugin", P, ignore=shutil.ignore_patterns("tests", "native"))
S = P + "\\scripts"
os.makedirs(S + "\\native")
shutil.copyfile(bins + "\\" + NAME + "-store", S + "\\" + NAME + "-store")
E = S + "\\" + NAME + "-store.exe"
shutil.copyfile(bins + "\\afk-compact-store.exe", E)
shutil.copyfile(bins + "\\store.exe", S + "\\native\\store-windows-amd64.exe")
with open(S + "\\native\\MANIFEST", "w", newline="\n") as f:
    f.write("windows-amd64 exe store-windows-amd64.exe\nwindows-arm64 exe store-windows-amd64.exe\n")
SYS = os.environ["SystemRoot"]
GIT = os.environ["ProgramFiles"] + "\\Git"
SID = "11111111-2222-4333-8444-555555555555"
BODY = """# LAB-7 \u2014 retry fix drafted, suite pending
## Resume here
Status: active \u00b7 Acuity: stable \u00b7 State: retry window fix drafted for LAB-7 (checkpoint: clean)
Step 1: `bin/test retry` \u2014 for "fix the retry window"
Gate: none \u00b7 Don't: change the window size
Live: nothing running (checked {at})
## User constraints
- U-1: "keep the 45 s window" \u2014 scope retry window; user, 11111111
## Decisions and do-not-re-raise
- D-1: keep 45 s \u2014 because upstream retries at 40 s (user)
## In flight
Nothing in flight \u2014 checked {at} via task list
## Live state
| claim | as of | re-check | tag |
|---|---|---|---|
| HEAD on main, clean | {at} | `git status -sb` | measured |
## Open questions
none
## Location
repo repo \u00b7 branch main \u00b7 this handoff: @self@
## Work done and findings
- retry fix: implemented \u2014 `app/retry.rb#retry_window`
## Next steps
1. `bin/test retry` \u2014 done when the suite passes
"""
LAUNCH = {"entry": ([E], SYS + "\\System32;" + SYS + ";" + GIT + "\\cmd"),
          "sh": ([GIT + "\\usr\\bin\\sh.exe", (S + "\\" + NAME + "-store").replace("\\", "/")],
                 GIT + "\\usr\\bin;" + GIT + "\\mingw64\\bin;" + SYS + "\\System32;" + SYS)}


def respelled(text, to):
    """Every drive path of a JSON text as the helper `to` spells it."""
    if to == "perl":
        return re.sub(r'"([A-Za-z]):/', lambda m: '"/' + m.group(1).lower() + "/", text)
    return re.sub(r'"/([a-z])/', lambda m: '"' + m.group(1).upper() + ":/", text)


def pair(how, first, second, change=None):
    """(published, lines that say what happened)."""
    d = W + "\\" + "-".join([how, first, second, change or "asis"])
    home, repo = d + "\\home", d + "\\repo"
    for x in (home, repo + "\\app", d + "\\t"):
        os.makedirs(x)
    prog, path = LAUNCH[how]
    env = {"SystemRoot": SYS, "SystemDrive": "C:", "ProgramFiles": os.environ["ProgramFiles"], "USERPROFILE": home, "HOME": home, "TEMP": d + "\\t",
           "TMP": d + "\\t", "PATH": path, "OS": "Windows_NT", "PROCESSOR_ARCHITECTURE": "AMD64", "MSYSTEM": "MINGW64", "GIT_CONFIG_NOSYSTEM": "1"}
    with open(repo + "\\app\\retry.rb", "w") as f:
        f.write("x = 1\n")
    for a in (["init", "-q", "-b", "main"], ["add", "."], ["-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "-m", "seed"]):
        subprocess.run([GIT + "\\cmd\\git.exe"] + a, cwd=repo, env=env, check=True)
    said = []

    def call(who, *args):
        e = dict(env, **({"STORE_HELPER": "perl"} if who == "perl" else {}))
        r = subprocess.run(prog + list(args), capture_output=True, env=e, cwd=repo, stdin=subprocess.DEVNULL, timeout=90)
        out = r.stdout.decode("utf-8", "replace")
        said.append("{} {}: exit {}, {!r}".format(who, args[0], r.returncode, (out if args[0] != "begin" else "")[-260:] + r.stderr.decode("utf-8", "replace")[-200:]))
        return r.returncode, out
    code, out = call(first, "begin", "--sid", SID, "--topic", "retry")
    try:
        b = json.loads(out)
    except ValueError:
        return False, said + [out[-600:]]
    stage = b["stage"]
    on_disk = stage if stage[1:2] == ":" else stage[1].upper() + ":" + stage[2:]
    said.append("stage " + stage)
    sj = on_disk + "/settings.json"
    with open(sj, encoding="utf-8", newline="") as f:
        text = f.read()
    said.append("paths in settings.json: " + "; ".join(sorted(set(re.findall(r'"(\w+)":"(?:[A-Za-z]:/|/[a-z]/)', text)))))
    if change:
        if change == "bucket":
            text = re.sub(r'"bucket":"[^"]*"', lambda m: respelled(m.group(0), second), text)
        else:
            text = respelled(text, second)
        with open(sj, "w", encoding="utf-8", newline="") as f:
            f.write(text)
    call(second, "stamp", "--stage", stage)
    call(second, "evidence", "--stage", stage, "--keep", stage.rsplit("/.staging/")[0].rsplit("/", 2)[0] + "/none.txt")
    with open(on_disk + "/body.md", "w", encoding="utf-8", newline="\n") as f:
        f.write(BODY.format(at=b["checked_at"]))
    code, out = call(second, "publish", "--stage", stage, "--slug", "retry", "--status", "in-progress")
    made = [os.path.join(a, x) for a, _, fs in os.walk(home) for x in fs if x == b["stem"] + ".md"]
    # what the first helper finds of it afterwards: the session's own handoff, or nothing
    code2, out2 = call(first, "begin", "--sid", SID, "--topic", "retry")
    try:
        n = json.loads(out2)
        said.append("then {} begin: previous_kind {!r}, previous_handoff {!r}".format(first, n.get("previous_kind"), n.get("previous_handoff")))
    except ValueError:
        pass
    return code == 0 and len(made) == 1, said


bad = 0
for how in LAUNCH:
    for first, second in (("native", "native"), ("perl", "perl"), ("native", "perl"), ("perl", "native")):
        ok, said = pair(how, first, second)
        bad += not ok
        print("{} {}: begin by {}, publish by {}".format("PASS" if ok else "FAIL", how, first, second), flush=True)
        print("".join("       " + x + "\n" for x in said), end="", flush=True)
        if not ok:
            for change in ("bucket", "all"):
                ok2, said2 = pair(how, first, second, change)
                print("     {} with {} of settings.json respelled: {}".format("works" if ok2 else "still fails", "the bucket alone" if change == "bucket" else "every path",
                                                                             "" if ok2 else said2[-2:]), flush=True)
sys.exit(1 if bad else 0)
