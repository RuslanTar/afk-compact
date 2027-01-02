"""stages.py DIR: a handoff that one helper begins and the other publishes, on Windows, with the real native helper and
Git Bash's real Perl, through the Windows entry and through the sh launcher (DIR: built with windows_routed true).
For each pair of helpers, in a home and a repository of its own (nothing of the account's is read): a handoff turn is
opened and begun by the first, begun once more by the second (the same stage), given evidence by both and a recipe whose
script is the first one's copy, stamped and published by the second; then the other helper reads what was written
(handoff-state, verify, locate), and a second handoff, begun by the first and published by the second, names the first one.
One line a check; the files that both read hold Git Bash's spelling, whoever wrote them. Exit 1 on a FAIL."""
import json, os, re, shutil, subprocess, sys, time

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
                 GIT + "\\cmd;" + GIT + "\\usr\\bin;" + GIT + "\\mingw64\\bin;" + SYS + "\\System32;" + SYS)}


HT = "0a1b2c3d"
bad = 0


def check(ok, what, more=""):
    global bad
    bad += not ok
    print("{} {}{}".format("PASS" if ok else "FAIL", what, "" if ok or not more else ": " + more), flush=True)
    return ok


def win(p):
    """A path of either spelling as Windows names it, for a comparison."""
    p = p.replace("\\", "/")
    return (p[1].upper() + ":" + p[2:] if re.match("/[a-zA-Z](/|$)", p) else p).lower()


def spelled(v):
    """The paths in a JSON value or a text that are spelled with a drive."""
    if isinstance(v, dict):
        return [x for k, y in v.items() if k not in ("checked_at", "slug") for x in spelled(y)]
    return [v] if isinstance(v, str) and re.match("[A-Za-z]:[/\\\\]", v) else []


def pair(how, first, second):
    d = W + "\\" + "-".join([how, first, second])
    home, repo = d + "\\home", d + "\\repo"
    for x in (home, repo + "\\app", d + "\\t"):
        os.makedirs(x)
    prog, path = LAUNCH[how]
    env = {"SystemRoot": SYS, "SystemDrive": "C:", "ProgramFiles": os.environ["ProgramFiles"], "USERPROFILE": home, "HOME": home, "TEMP": d + "\\t",
           "TMP": d + "\\t", "PATH": path, "OS": "Windows_NT", "PROCESSOR_ARCHITECTURE": "AMD64", "MSYSTEM": "MINGW64", "GIT_CONFIG_NOSYSTEM": "1"}
    for name, text in (("app\\retry.rb", "x = 1\n"), ("app\\run.sh", "echo run\n"), ("app\\two.sh", "echo two\n")):
        with open(repo + "\\" + name, "w", newline="\n") as f:
            f.write(text)
    for a in (["init", "-q", "-b", "main"], ["add", "."], ["-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "-m", "seed"]):
        subprocess.run([GIT + "\\cmd\\git.exe"] + a, cwd=repo, env=env, check=True)
    here = "{} {}>{}".format(how, first, second)

    def call(who, *args):
        e = dict(env, **({"STORE_HELPER": "perl"} if who == "perl" else {}))
        r = subprocess.run(prog + list(args), capture_output=True, env=e, cwd=repo, stdin=subprocess.DEVNULL, timeout=90)
        out, err = r.stdout.decode("utf-8", "replace").strip(), r.stderr.decode("utf-8", "replace").strip()
        return r.returncode, out, "{} {}: exit {}, {!r} {!r}".format(who, args[0], r.returncode, out[-900:], err[-300:])

    def begin(who, what):
        code, out, said = call(who, "begin", "--sid", SID, "--topic", "retry")
        try:
            return json.loads(out)
        except ValueError:
            check(False, here + " " + what, said)
            return None

    def disk(p):
        return win(p)

    def load(p):
        with open(p, encoding="utf-8") as f:
            return f.read()

    def draft(b, stage):
        with open(stage + "/body.md", "w", encoding="utf-8", newline="\n") as f:
            f.write(BODY.format(at=b["checked_at"]))

    def publish(who, stage, slug):
        code, out, said = call(who, "publish", "--stage", stage, "--slug", slug, "--status", "in-progress")
        m = re.search("^Wrote handoff to: (.*)$", out, re.M)
        check(code == 0 and m is not None, "{} publish by {}".format(here, who), said)
        return m and m.group(1).strip()

    code, out, said = call(first, "handoff-turn", "open", "--sid", SID, "--ht", HT, "--reason", "precompact", "--max-calls", "9", "--max-tokens", "90000")
    check(out == "ok", here + " a handoff turn opened", said)
    b = begin(first, "begin")
    if not b:
        return
    stage = b["stage"]
    at = disk(stage)
    sj = json.loads(load(at + "/settings.json"))
    flat = spelled(sj) + spelled(sj["settings"])
    check(not flat, here + " settings.json holds no drive", repr(flat))
    again = begin(second, "begin once more")
    if again:
        check(again.get("resumed") is True and win(again["stage"]) == at and again["stem"] == b["stem"], here + " the turn's stage is taken up by the other helper",
              json.dumps({k: again.get(k) for k in ("resumed", "stage", "stem")}) + " for " + stage)
    code, out, said = call(second, "handoff-state", "--sid", SID, "--ht", HT)
    check(out.startswith("staged ") and "draft=0" in out and "--slug retry " in out, here + " handoff-state: staged", said)
    code, out, said = call(first, "evidence", "--stage", stage, "--keep", repo + "\\app\\run.sh")
    check(code == 0 and out.startswith("copied "), here + " evidence by the first", said)
    code, out, said = call(second, "evidence", "--stage", stage, "--keep", repo + "\\app\\two.sh")
    check(code == 0 and out.startswith("copied ") and "(2 files" in out, here + " evidence by the second", said)
    rows = [json.loads(x) for x in load(at + "/evidence.jsonl").splitlines()] if os.path.exists(at + "/evidence.jsonl") else []
    flat = [x for r in rows for x in spelled(r)]
    check(len(rows) == 2 and not flat, here + " evidence.jsonl holds no drive", repr(flat or rows))
    os.makedirs(at + "/restart")
    for n, script in ((1, "evidence/{}/run.sh".format(b["stem"])), (2, rows[0]["copy"] if rows else "none")):
        # the second one names the copy as both helpers' records do
        with open(at + "/restart/B-%d.md" % n, "w", encoding="utf-8", newline="\n") as f:
            f.write("item: B-{} \u00b7 runtime id b889{} \u00b7 class auto\nscript: {}\ncommand: sh run.sh\ncwd: {}\nspawns: none\nexpected outputs: out.txt\n"
                    "finished parts: none yet\nidempotency check: ls out.txt\n".format(n, n, script, repo.replace("\\", "/")))
    code, out, said = call(second, "stamp", "--stage", stage)
    check(code == 0, here + " stamp by the second", said)
    draft(b, at)
    wrote = publish(second, stage, "retry")
    if not wrote:
        return
    for who in (first, second):
        code, out, said = call(who, "handoff-state", "--sid", SID, "--ht", HT)
        check(out.startswith("published ") and win(out[10:]) == win(wrote), "{} handoff-state by {}: published".format(here, who), said)
        code, out, said = call(who, "verify", wrote)
        lines = out.splitlines()
        check(code == 0 and len(lines) == 4 and all(x.startswith("ok ") for x in lines), "{} verify by {}: every copy is there".format(here, who), said)
    edir = at.split("/.staging/")[0] + "/evidence/" + b["stem"]
    cells = [c for l in load(edir + "/MANIFEST.tsv").splitlines()[1:] for c in l.split("\t")[:2]]
    check(len(cells) == 8 and all(c.startswith("/") for c in cells), here + " MANIFEST.tsv holds no drive", repr(cells))
    sums = [re.search("^sha256: (.*)$", load(edir + "/restart/B-%d.md" % n), re.M).group(1) for n in (1, 2)]
    check(sums[0] == sums[1] and len(sums[0]) == 64, here + " a recipe's script has its sum", repr(sums))
    root = at.split("/.staging/")[0].rsplit("/", 2)[0]

    def pin():
        p = json.loads(load(root + "/.sessions/" + SID + ".json"))
        return p, spelled(p) + spelled(p["last_handoff"])
    p, flat = pin()
    check(not flat and win(p["last_handoff"]["path"]) == win(wrote), here + " the pin holds no drive", repr(flat or p))
    # a second handoff of the session, which names the first one; of a later second, which is what a date holds
    time.sleep(1.5)
    b2 = begin(first, "a second begin")
    if not b2:
        return
    check(b2.get("previous_kind") == "own" and (b2.get("previous_handoff") or "").endswith(b["stem"] + ".md") and not b2.get("resumed"), here + " the second handoff finds the first one",
          json.dumps({k: b2.get(k) for k in ("previous_kind", "previous_handoff", "resumed")}))
    draft(b2, disk(b2["stage"]))
    wrote2 = publish(second, b2["stage"], "retry")
    if not wrote2:
        return
    stem = lambda p: p.replace("\\", "/").rsplit("/", 1)[1][:-3]
    for who in (first, second):
        code, out, said = call(who, "measure", wrote2)
        check("chain: {} <- {}".format(stem(wrote2), stem(wrote)) in out and "missing" not in out.split("handoff worktree:")[-1].splitlines()[0], "{} measure by {}: the chain of both".format(here, who), said)
        code, out, said = call(who, "locate", "--sid", SID, "--cwd", repo)
        check(code == 0 and stem(wrote2) in out, "{} locate by {}: the newest".format(here, who), said)
    p, flat = pin()
    check(not flat and win(p["last_handoff"]["path"]) == win(wrote2), here + " the pin follows", repr(flat or p))


for how in LAUNCH:
    for first, second in (("native", "native"), ("perl", "perl"), ("native", "perl"), ("perl", "native")):
        try:
            pair(how, first, second)
        except Exception as e:  # noqa: BLE001: the next pair still counts
            check(False, "{} {}>{} ran to its end".format(how, first, second), repr(e))
sys.exit(1 if bad else 0)
