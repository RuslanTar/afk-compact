"""tools/lib/launcher_cases.py: the launcher conformance cases of tools/helper-replay --cases
(the Windows entry's conformance). Python 3.9+, standard library only.

The cases (tests/launcher/cases/*.json) are written once and run against either entry: this
repo's sh shim (scripts/<name>-store, under --shell) or another entry given with --entry, such as
the Windows <name>-store.exe of round RW. The spec they check is tests/launcher/SPEC.md, and its
§11 gives the case format and the stub contract.

  --cases [FILE...]   the static check below, then every case (or the files given)
  --cases --check     the static check alone
  --cases --list      one line per case: id, tags, requirements, covered Windows items
  --shell CMD         the shell that runs the sh shim (default /bin/sh; words split on spaces;
                      on Windows one path, Git Bash's sh.exe)
  --entry PATH        run this entry instead of the sh shim; it is copied into each case's plugin
                      tree as scripts/<name>-store.exe on Windows, scripts/<name>-store elsewhere
  --windows-routed 0|1  the entry's generated windows_routed flag (default: read from the sh
                      shim). For --entry give it: without it, the routed targets.tsv steps of a
                      Windows target and the flag_expect steps are NOT RUN, because their
                      expectation follows the flag
  --expect-target T   the target this machine has (`windows-arm64`, ...) for $MACHINE_TARGET
                      (default: from the OS: IsWow64Process2 on Windows, uname elsewhere)
  --stub PATH         the stub helper (default tests/launcher/stub-helper; on Windows an .exe that
                      implements SPEC.md §11)
  --test-entry PATH   a test build's entry for the test-build cases (default for the sh shim: one
                      that `tools/build --test-build` makes in a temp folder)
  --strict            a case or a step NOT RUN for any reason but a platform tag that does not
                      match this entry or OS (windows against the sh shim, sh against a direct
                      entry, unix on Windows): a test build that failed, a check this machine
                      cannot make (no perl, no UTF-8 locale, ...) fails the run:
                      `STRICT <id>: ...` (tools/check X-port; usable against any entry)

The static check (also part of every run):
  - SPEC.md: every requirement (`- **ID** ...`) cites items as `(items: ...)`: §3.1-§3.7, §6.8
    or a W item of tests/contract/platform.json; its §10 table lists the same pairs both ways and
    names all of §3.1-§3.7; a requirement with no case says `(no case: ...)`, and one with a case
    does not;
  - every case has a known shape, its id is its file name, its spec ids exist, its covers are W
    items that one of its requirements cites, and its tags are known;
  - the cases tagged windows and sh are exactly SPEC.md §12 and §13, and §12's list of cases with
    windows-tagged steps is exactly the cases (not tagged windows) that have such steps;
  - platform.json's case: test ids and the cases' covers agree both ways;
  - no step depends on the entry's generated routing table (SPEC.md §11): a step runs in test
    mode with STORE_NATIVE_SUBS set (it replaces the table) or STORE_HELPER=native, or has
    STORE_HELPER=perl, or edits the table (`routing`, sh cases), or calls no-such-sub, which
    src/native/routing.json must not name, or runs outside test mode with STORE_HELPER=native
    and no manifest and checks stdout with a stdout_re that admits any fallback reason; this holds
    for the expect that each flag_expect entry gives too;
  - every row check on a session log (`<sid>.classic.jsonl`, MISS-1) has `lines` and `"lf": true`,
    and one on a log that the step pre-seeds (`files`) has `"keeps": true`.
A step's `flag_expect` ({"0": {...}, "1": {...}}) adds expect keys by the entry's windows_routed
flag, as the routed targets.tsv steps follow it: such a step holds today's behaviour at 0 and the
behaviour due at the flip at 1 (SPEC.md §11); without a known flag it is NOT RUN.
A step whose run is NOT RUN here (`perl: real` with no perl, a symlink that cannot be made, ...)
is skipped and listed, as a tagged step is; the case keeps the result of its other steps, and a
`WARN NOT RUN <id> <step>: <why>` line says that an acceptance did not run (tools/check X-port
repeats it). Where the step should run and the runner itself fails (the sh shim's test build that
tools/build cannot make, a CTRL_C or CTRL_BREAK it cannot send) the step FAILs. A step whose only
problems are timing bounds (`ended ...`) runs once more, and the PASS line says so.
Result lines: `PASS <id> (...)`, `FAIL <id> step <n> (...): <first problem>` (more with -v),
`NOT RUN <id>: <reason>`, `STRICT <id>: <reason>` (with --strict), the WARN lines, then
`CASES: PASS|FAIL (...)`, which counts the skipped steps of passing cases by kind (tagged windows,
tagged sh or unix, not run here). Exit 0, 1 on a FAIL, a STRICT line or a check problem, 2 on a
usage error or a case that is not JSON.
The home rule (tools/lib/isolate.py; after an earlier incident): a step's work folder is the one
place a case may make the runner or the entry write. The files a step seeds and its native
entries (a name with a `.`, `..` or empty part, a backslash or a `:` is a case check problem too) lie in
it by their text and their real path (Runner.guard_path), and each start is held to the checks
tools/helper-replay's record replays make (Runner.guarded_start, isolate.start_problems: a HOME,
USERPROFILE, XDG_CONFIG_HOME or CLAUDE_CONFIG_DIR outside the work folder, a write root outside
it (STORE_RECORD_NOTE too: the entry makes that file in test mode), a value or argv word in a real
home or its .claude or .config, a relative one read from the step's cwd, but the entry, stub and
Git folders the runner reads, a link out of it): such a step FAILs with `refused by the home rule`
before anything starts. Where the host runs the helper in the OS write sandbox (macOS:
isolate.helper_in_sandbox) the entry starts in it, writable in the work folder alone, and each
step ends by killing every process its sandbox left (isolate.reap_marked); elsewhere (Linux,
Windows) the work folder's tree is checked before the start too.
On Windows without --entry the sh shim runs under Git Bash's MSYS shell, <git>/usr/bin/sh.exe
(--shell <git>/bin/sh.exe, Git's wrapper, is mapped to it: msys_shell; default: the runner's Git
Bash), with the MSYSTEM the wrapper sets, and is staged the unix way: the sh stub, a fake `perl`
first on PATH, then Git's usr/bin (SPEC.md). A step whose target comes from the machine gets the
runner's PROCESSOR_ARCHITECTURE and PROCESSOR_ARCHITEW6432 (machine_arch_env). A step's words
that the MSYS runtime would parse again go to the shell through an argv file (Runner.start_argv,
FX-09).
"""
import glob, json, os, re, shutil, signal, subprocess, sys, tempfile, threading, time

sys.dont_write_bytecode = True
import scenarios  # noqa: E402  (alive, k32: the same process checks as the portable scenarios)
import stagegate  # noqa: E402  (plugin.test_stage foreign: the native gate check's foreign-owner marker)

WINDOWS = os.name == "nt"
CASES = "tests/launcher/cases"
SPEC = "tests/launcher/SPEC.md"
PLATFORM = "tests/contract/platform.json"
TARGETS = "tests/launcher/targets.tsv"
STUB = "tests/launcher/stub-helper"
HOOKS = "plugin/hooks/hooks.json"
ROUTING_SRC = "src/native/routing.json"
UNROUTABLE = "no-such-sub"    # the subcommand of the steps outside test mode: no table may name it
DEFAULT_UNAME = "Darwin 23.6.0 arm64"
DEFAULT_TARGET = "darwin-arm64"
DEFAULT_SID = "11111111-2222-4333-8444-555555555555"
BASEPATH = "/usr/bin:/bin:/usr/sbin:/sbin"
TIMEOUT_S = 60
PLAN_SECTIONS = ["§3.%d" % i for i in range(1, 8)]
PLAN_OTHER = ["§6.8"]
TAGS = {"windows", "sh", "unix", "native-target", "test-build", "slow"}
TOP_KEYS = {"id", "spec", "covers", "tags", "note", "env", "steps"}
STEP_TAGS = {"windows", "sh", "unix"}
PERL_KINDS = ("fake", "fake-backslash", "programfiles", "git-path", "path", "real", "none")
ROW_TYPES = {"int": int, "string": str, "null": type(None)}
WATCHDOG_EARLY_S = 0.45    # the watchdog bounds: timeout - 0.45 s .. the timeout itself (SPEC.md §11)
WATCHDOG_LATE_S = 0.0
LATE_RUNS = 5    # runs of a step that only ended too late: a loaded host delays some runs, a late watchdog every one
STEP_KEYS = {"argv", "env", "uname", "manifest", "manifest_text", "native", "plugin", "perl", "node", "routing", "stdin",
             "stdin_hex", "stdin_repeat", "stdout_mode", "signal", "table", "files", "links", "ages", "foreign", "expect", "flag_expect", "note", "tags"}
FLAGS = ("0", "1")    # flag_expect's keys: the entry's windows_routed flag (SPEC.md §11)
EXPECT_KEYS = {"exit", "stdout", "stdout_hex", "stdout_re", "stderr", "stderr_empty", "note", "ms_min",
               "ms_max", "watchdog", "stdin_copy", "stdin_drained", "argv_copy", "pids_gone_ms", "pids_stay", "group_empty", "row",
               "untouched", "glob_count", "modes"}
PLUGIN_KEYS = {"main_pl", "main_pl_mode", "plugin_json", "link", "test_stage"}
MARK = ".store-test-stage"    # the test-stage marker (plugin/helper/lib/testgate.pm's $MARK)
STAGES = (True, False, "link", "folder", "foreign")    # plugin.test_stage: the marker, none, a symlink to a file, a
# folder, a hard link to a regular file another user owns (stagegate.FOREIGN: the gate's owner half)
UNIX_STAGES = ("link", "foreign")    # the test_stage values only a unix step makes (the case or the step tagged unix)
# a foreign step where Linux's fs.protected_hardlinks refuses a hard link to another user's file: NOT
# RUN by design there (no such file can be linked without root), as a junction step is off Windows
FOREIGN_POLICY = "step hard-links another user's file as the marker: Linux's fs.protected_hardlinks refuses that"
PROTECTED_HARDLINKS = "/proc/sys/fs/protected_hardlinks"
LINKS = ("dir", "entry", "junction", "arrow")    # plugin.link: a symlinked plugin folder, a symlinked entry, a junction
# (Windows), a symlinked entry reached through a folder whose name holds " -> " (beside a decoy tree)
NATIVE_KINDS = {"stub", "broken", "broken-126", "text", "folder"}
SIGNALS = {"TERM", "INT", "HUP", "KILL", "CTRL_C", "CTRL_BREAK"}
REQ_LINE = re.compile(r"^- \*\*([A-Z]+-\d+)\*\* (.*)$")
PLAN_REF = re.compile(r"\(items: ([^)]*)\)")
NO_CASE = re.compile(r"\(no case: [^)]+\)")
TABLE_ROW = re.compile(r"^\| (§\d+\.\d+|W-[A-Z]+(?:-\d+)?) \| ([A-Z0-9, -]+) \|$")
LIST_HEAD = re.compile(r"^## \d+\. Cases tagged (windows|sh)$")
LIST_ITEM = re.compile(r"^- `([a-z0-9-]+)`")
STEP_LIST = re.compile(r"^Cases with steps tagged `windows`: (.*)\.$")
ROW_KEYS = {"file", "fields", "exact", "lines", "lf", "keeps"}
# MISS-1's row file, the session's event log: every step that checks a row there also checks that
# the row was appended (`lines`, with a pre-seeded file in some steps) and ends in LF (`lf`), and a
# step that pre-seeds the log (`files`) checks that the rows already there stay byte for byte (`keeps`)
SESSION_LOG = ".classic.jsonl"
# The forms of a table-free forced hook's stdout_re (SPEC.md §11): any fallback reason, or, with
# STORE_TEST_UNAME naming a machine with no target, only the reasons a correct entry can give on
# a machine that has one
FREE_FALLBACKS = ("fallback=[a-z-]*", "fallback=(no-binary|windows-not-routed)?")


class Malformed(Exception):
    pass


class NotHere(Exception):
    """The case cannot run against this entry or on this machine (NOT RUN, with the reason)."""


class HarnessFail(Exception):
    """The runner itself failed where the step should run: a FAIL, not a NOT RUN (a test build that
    tools/build cannot make for the sh shim, a CTRL_C or CTRL_BREAK that cannot be sent)."""


def foreign_marker(root, platform=sys.platform):
    """Plant root's test-stage marker as a hard link to a regular file another user owns
    (stagegate.foreign_marker: the FOREIGN list, made without root), which testgate.pm's owner
    rule refuses. None when made, else why not; where Linux's fs.protected_hardlinks is on (and the
    runner is not root) the reason starts with FOREIGN_POLICY, a NOT RUN by design."""
    why = stagegate.foreign_marker(root)
    if why and platform.startswith("linux") and os.geteuid() != 0:
        try:
            with open(PROTECTED_HARDLINKS, encoding="ascii") as f:
                on = f.read().strip() == "1"
        except OSError:
            on = False
        if on:
            return "{} ({})".format(FOREIGN_POLICY, why)
    return why


def safe(text):
    """Text that prints in UTF-8: a lone surrogate (an argv byte on unix) as a \\u escape."""
    return text.encode("utf-8", "backslashreplace").decode("utf-8")


def slurp(path):
    with open(path, "rb") as f:
        return f.read()


def read(root, rel):
    with open(os.path.join(root, *rel.split("/")), encoding="utf-8") as f:
        return f.read()


# ---------------------------------------------------------------- the spec and the static check

def parse_spec(text):
    """{'reqs': {id: {'plan': [items], 'no_case': bool, 'line': n}}, 'table': {item: [ids]},
    'lists': {'windows': [ids], 'sh': [ids], 'windows-steps': [ids] or None}, 'dups': [ids]}"""
    reqs, table, lists, dups = {}, {}, {"windows": [], "sh": [], "windows-steps": None}, []
    in_list = None
    for n, ln in enumerate(text.splitlines(), 1):
        if ln.startswith("## "):
            m = LIST_HEAD.match(ln)
            in_list = m.group(1) if m else None
            continue
        if in_list:
            m = STEP_LIST.match(ln)
            if m and in_list == "windows":
                lists["windows-steps"] = re.findall(r"`([a-z0-9-]+)`", m.group(1))
                continue
            m = LIST_ITEM.match(ln)
            if m:
                lists[in_list].append(m.group(1))
            continue
        m = REQ_LINE.match(ln)
        if m:
            rid, body = m.group(1), m.group(2)
            if rid in reqs:
                dups.append(rid)
            refs = PLAN_REF.findall(body)
            items = [x.strip() for r in refs for x in r.split(",") if x.strip()]
            reqs[rid] = {"plan": items, "no_case": bool(NO_CASE.search(body)), "line": n}
            continue
        m = TABLE_ROW.match(ln)
        if m:
            table.setdefault(m.group(1), []).extend(x.strip() for x in m.group(2).split(",") if x.strip())
    return {"reqs": reqs, "table": table, "lists": lists, "dups": dups}


def platform_items(root):
    """{W id: [case ids its tests name]} from platform.json."""
    doc = json.loads(read(root, PLATFORM))
    return {it["id"]: [t[5:] for t in it.get("tests", []) if t.startswith("case:")] for it in doc["items"]}


def case_files(root):
    return sorted(glob.glob(os.path.join(root, *CASES.split("/"), "*.json")))


def load(paths):
    out = []
    for p in paths:
        try:
            with open(p, encoding="utf-8") as f:
                out.append((p, json.load(f)))
        except (OSError, ValueError) as e:
            raise Malformed("{}: {}".format(os.path.basename(p), e))
    return out


def shape_problems(case, path):
    """What is wrong with one case's shape (a list of texts)."""
    bad = []
    if not isinstance(case, dict):
        return ["not a JSON object"]
    for k in sorted(set(case) - TOP_KEYS):
        bad.append("unknown key " + k)
    stem = os.path.basename(path)[:-5]
    if case.get("id") != stem:
        bad.append("id {!r} is not the file name {!r}".format(case.get("id"), stem))
    if not case.get("spec") or not isinstance(case.get("spec"), list):
        bad.append("no spec list")
    for t in case.get("tags", []):
        if t not in TAGS:
            bad.append("unknown tag " + t)
    steps = case.get("steps")
    if not steps or not isinstance(steps, list):
        return bad + ["no steps"]
    for i, st in enumerate(steps, 1):
        if not isinstance(st, dict):
            bad.append("step {}: not an object".format(i))
            continue
        for k in sorted(set(st) - STEP_KEYS):
            bad.append("step {}: unknown key {}".format(i, k))
        if "table" in st:
            if st["table"] != "targets.tsv":
                bad.append("step {}: table is targets.tsv only".format(i))
            continue
        if not isinstance(st.get("argv"), list):
            bad.append("step {}: no argv list".format(i))
        if not isinstance(st.get("expect"), dict):
            bad.append("step {}: no expect".format(i))
            continue
        fe = st.get("flag_expect")
        if fe is not None and not (isinstance(fe, dict) and sorted(fe) == list(FLAGS)
                                   and all(isinstance(v, dict) for v in fe.values())):
            bad.append("step {}: flag_expect is {{\"0\": {{...}}, \"1\": {{...}}}}, expect keys per windows_routed flag".format(i))
            fe = None
        exps = [("", st["expect"])]
        exps += [(" (flag_expect {})".format(f), dict(st["expect"], **fe[f])) for f in FLAGS] if fe else []
        seen = set()    # a problem of the base expect is not repeated for each flag's
        for where, exp in exps:
            bad += ["step {}{}: {}".format(i, where, b) for b in expect_problems(exp)]
            for b in seeded_row_problems(st, exp):
                if b not in seen:
                    seen.add(b)
                    bad.append("step {}{}: {}".format(i, where, b))
        for name, kind in (st.get("native") or {}).items():
            if not name.endswith(":mode") and kind not in NATIVE_KINDS:
                bad.append("step {}: native {} is {!r}, not one of {}".format(i, name, kind, sorted(NATIVE_KINDS)))
            # a name under the staged scripts/native: plain parts joined by `/` (the home rule: no
            # `.` or `..` part, no empty one, no `\` or drive `:` that would lead out of it)
            nm = name[:-len(":mode")] if name.endswith(":mode") else name
            if not isinstance(nm, str) or any(x in ("", ".", "..") for x in nm.split("/")) or "\\" in nm or ":" in nm:
                bad.append("step {}: native {!r} is not a plain name under scripts/native (no `.`, `..` or empty part, "
                           "no `\\` or `:`)".format(i, name))
        for k, kind in (("links", dict), ("ages", dict), ("foreign", list)):
            if k in st and not isinstance(st[k], kind):
                bad.append("step {}: {} is a JSON {}".format(i, k, "object" if kind is dict else "list"))
        sig = st.get("signal")
        if sig is not None and (not isinstance(sig, dict) or sig.get("sig") not in SIGNALS):
            bad.append("step {}: signal needs sig, one of {}".format(i, sorted(SIGNALS)))
        if st.get("perl", "fake") not in PERL_KINDS:
            bad.append("step {}: perl is one of {}".format(i, ", ".join(PERL_KINDS)))
        for t in st.get("tags", []):
            if t not in STEP_TAGS:
                bad.append("step {}: unknown step tag {} (one of {})".format(i, t, sorted(STEP_TAGS)))
        for k in sorted(set(st.get("plugin") or {}) - PLUGIN_KEYS):
            bad.append("step {}: unknown plugin key {}".format(i, k))
        if (st.get("plugin") or {}).get("link", "dir") not in LINKS:
            bad.append("step {}: plugin link is one of {}".format(i, ", ".join(LINKS)))
        ts = (st.get("plugin") or {}).get("test_stage", True)
        if not (isinstance(ts, bool) or ts in STAGES[2:]):
            bad.append("step {}: plugin test_stage is true, false, \"link\", \"folder\" or \"foreign\"".format(i))
        elif ts in UNIX_STAGES and "unix" not in list(st.get("tags", [])) + list(case.get("tags", [])):
            bad.append("step {}: plugin test_stage {} is a unix step (tag the case or the step unix)".format(i, ts))
        if "manifest_text" in st and ("manifest" in st or not isinstance(st["manifest_text"], str)):
            bad.append("step {}: manifest_text is the MANIFEST's exact text, instead of manifest".format(i))
        if st.get("stdout_mode") not in (None, "closed", "first-line"):
            bad.append("step {}: stdout_mode is closed or first-line".format(i))
        if "routing" in st and "sh" not in case.get("tags", []):
            bad.append("step {}: routing edits the sh shim, so the case is tagged sh".format(i))
        # the routing-table rule holds for the expect that each flag gives too, so a flag_expect
        # entry cannot bring back an exact stdout that only the generated table decides
        whys = []
        for where, exp in exps:
            why = table_bound(case, dict(st, expect=exp))
            if why and why not in whys:
                whys.append(why)
                bad.append("step {}{}: {}".format(i, where, why))
    return bad


def seeded_row_problems(st, exp):
    """MISS-1: a step that pre-seeds the session log it checks a row in (`files`) also checks that
    the rows already there stay byte for byte (`keeps`), or an entry that rewrote the file and then
    appended would pass; `keeps` names no file the step does not write."""
    row = exp.get("row")
    if not isinstance(row, dict):
        return []
    seeded = row.get("file") in (st.get("files") or {})
    if row.get("keeps") and not seeded:
        return ["row keeps: the step's files do not write {}".format(row.get("file"))]
    if seeded and str(row.get("file")).endswith(SESSION_LOG) and row.get("keeps") is not True:
        return ["row in a pre-seeded {} file needs \"keeps\": true (MISS-1: the rows already there stay)".format(
            SESSION_LOG)]
    return []


def expect_problems(exp):
    """What is wrong with one step's expect (or the expect that a flag_expect entry gives)."""
    bad = ["unknown expect key " + k for k in sorted(set(exp) - EXPECT_KEYS)]
    row = exp.get("row")
    if row is not None and (not isinstance(row, dict) or set(row) - ROW_KEYS or "file" not in row
                            or not isinstance(row.get("fields"), dict) or row.get("exact", False) not in (True, False)
                            or row.get("lf", False) not in (True, False) or not isinstance(row.get("keeps", False), bool)):
        bad.append("row is {\"file\": ..., \"fields\": {...}, \"exact\": true|false, \"lines\": N, \"lf\": true|false, "
                   "\"keeps\": true|false}")
        row = None
    if row is not None and "lines" in row and (not isinstance(row["lines"], int) or isinstance(row["lines"], bool)
                                               or row["lines"] < 1):
        bad.append("row lines is the file's line count, 1 or more")
    if row is not None and str(row["file"]).endswith(SESSION_LOG) and not ("lines" in row and row.get("lf") is True):
        # MISS-1: the row is appended to the session's log and ends in LF; a step that checks a
        # row there checks both, or a truncating or unended write would pass it
        bad.append("row in a {} file needs \"lines\" and \"lf\": true (MISS-1: appended, one line ended by LF)".format(
            SESSION_LOG))
    modes = exp.get("modes")
    if modes is not None and not (isinstance(modes, dict) and all(
            isinstance(v, str) and re.match(r"^0[0-7]{3}$", v) for v in modes.values())):
        bad.append("modes is {\"<path>\": \"0700\", ...}")
    for k, v in ((row or {}).get("fields") or {}).items():
        if isinstance(v, dict) and not (set(v) == {"type"} and v["type"] in ROW_TYPES or set(v) == {"re"}):
            bad.append("row field {} is a value, {{\"type\": one of {}}} or {{\"re\": ...}}".format(k, sorted(ROW_TYPES)))
    return bad


def test_mode_on(env, st):
    """Whether the entry runs this step in test mode: STORE_TEST_MODE=1 in its environment and a
    staged tree that holds the test-stage marker (the default; `"plugin": {"test_stage": false}`
    leaves it out, and "link", "folder" or "foreign" plant one testgate refuses: then every test
    switch is ignored, 0.1.17's testgate rule). A step without the marker is held to the rules of a
    step outside test mode."""
    return env.get("STORE_TEST_MODE") == "1" and (st.get("plugin") or {}).get("test_stage", True) is True


def table_bound(case, st):
    """Why this step's outcome would depend on the entry's generated routing table (None: it does
    not). The R0a table is empty; R1 and the Windows entry's compiled-in table route calls, so a
    step that expects Perl must not leave the choice to that table (SPEC.md §11)."""
    if "routing" in st:    # the step writes the table itself (sh cases)
        return None
    env = dict(case.get("env") or {})
    env.update(st.get("env") or {})
    st = dict(st, env=env)
    if env.get("STORE_HELPER") == "perl":
        return None
    if test_mode_on(env, st):
        if env.get("STORE_HELPER") == "native" or env.get("STORE_NATIVE_SUBS") is not None:
            return None
        return ("test mode without STORE_NATIVE_SUBS or STORE_HELPER=native leaves the call to the entry's "
                "generated routing table (set STORE_NATIVE_SUBS, \"\" for Perl)")
    if (st.get("argv") or [None])[0] == UNROUTABLE:
        return None
    if table_free_forced(st):
        return None
    return ("outside test mode the entry's generated routing table picks the helper: use STORE_TEST_MODE=1 "
            "with STORE_NATIVE_SUBS, call {}, or force native with no manifest and a stdout_re that admits "
            "any fallback reason (seam checks)".format(UNROUTABLE))


def table_free_forced(st):
    """A step outside test mode with STORE_HELPER=native (which the entry must ignore there) and no
    manifest: whatever the table holds, a correct entry runs Perl, unrouted (`fallback=`) or routed
    and failing its checks (no-binary, windows-not-routed, platform, ...), so the table can change
    only the fallback reason. The step must then check stdout with a stdout_re whose `fallback=`
    admits any reason (`fallback=[a-z-]*`), or every reason a correct entry gives on a machine with
    a target (`fallback=(no-binary|windows-not-routed)?`, with STORE_TEST_UNAME naming a machine with
    none and the step needing $MACHINE_TARGET), and no exact stdout (SPEC.md §11)."""
    env = st.get("env") or {}
    exp = st.get("expect") or {}
    return (env.get("STORE_HELPER") == "native" and "manifest" not in st and "manifest_text" not in st
            and "stdout" not in exp and "stdout_hex" not in exp
            and any(f in str(exp.get("stdout_re", "")) for f in FREE_FALLBACKS))


def static_check(root, cases):
    """Problem lines (empty: the check passes) and a summary text."""
    out = []
    spec = parse_spec(read(root, SPEC))
    items = platform_items(root)
    valid = set(PLAN_SECTIONS) | set(PLAN_OTHER) | set(items)
    reqs = spec["reqs"]
    for rid in spec["dups"]:
        out.append("SPEC {}: defined twice".format(rid))
    for rid, r in sorted(reqs.items()):
        if not r["plan"]:
            out.append("SPEC {} (line {}): cites no item `(items: ...)`".format(rid, r["line"]))
        for it in r["plan"]:
            if it not in valid:
                out.append("SPEC {}: cites {}, not a §3 item, §6.8 or a platform.json W item".format(rid, it))
            elif rid not in spec["table"].get(it, []):
                out.append("SPEC TABLE {}: {} cites it, the §10 table row does not list {}".format(it, rid, rid))
    for it, rids in sorted(spec["table"].items()):
        if it not in valid:
            out.append("SPEC TABLE {}: not an item".format(it))
        for rid in rids:
            if rid not in reqs:
                out.append("SPEC TABLE {}: names {}, no such requirement".format(it, rid))
            elif it not in reqs[rid]["plan"]:
                out.append("SPEC TABLE {}: lists {}, which does not cite it".format(it, rid))
    for sec in PLAN_SECTIONS:
        if sec not in spec["table"]:
            out.append("SPEC TABLE {}: no row (the spec must cite each §3 item)".format(sec))
    by_req = {rid: [] for rid in reqs}
    tagged = {"windows": [], "sh": [], "windows-steps": []}
    ids = {}
    rp = os.path.join(root, *ROUTING_SRC.split("/"))
    if os.path.exists(rp):
        try:
            with open(rp, encoding="utf-8") as f:
                listed = json.load(f).get("native", [])
        except (OSError, ValueError, AttributeError) as e:
            listed = []
            out.append("ROUTING {}: not readable: {}".format(ROUTING_SRC, e))
        if any(isinstance(r, str) and r.split("+", 1)[0] == UNROUTABLE for r in listed):
            out.append("ROUTING {}: routes {}, the subcommand the steps outside test mode call".format(
                ROUTING_SRC, UNROUTABLE))
    for path, case in cases:
        for b in shape_problems(case, path):
            out.append("CASE {}: {}".format(os.path.basename(path), b))
        cid = case.get("id") if isinstance(case, dict) else None
        if not isinstance(case, dict) or not cid:
            continue
        ids[cid] = case
        cited = set()
        for rid in case.get("spec", []):
            if rid not in reqs:
                out.append("CASE {}: spec {} is not a SPEC.md requirement".format(cid, rid))
            else:
                by_req[rid].append(cid)
                cited |= set(reqs[rid]["plan"])
        for w in case.get("covers", []):
            if w not in items:
                out.append("CASE {}: covers {}, not a platform.json item".format(cid, w))
            elif w not in cited:
                out.append("CASE {}: covers {}, which none of its requirements cites".format(cid, w))
            elif cid not in items[w]:
                out.append("COVERS {} {}: the case covers it, platform.json's tests do not name case:{}".format(w, cid, cid))
        for t in ("windows", "sh"):
            if t in case.get("tags", []):
                tagged[t].append(cid)
        if "windows" not in case.get("tags", []) and any(
                isinstance(st, dict) and "windows" in (st.get("tags") or []) for st in case.get("steps") or []):
            tagged["windows-steps"].append(cid)
    for w, cids in sorted(items.items()):
        for cid in cids:
            if cid not in ids:
                out.append("COVERS {} case:{}: no {}/{}.json".format(w, cid, CASES, cid))
            elif w not in ids[cid].get("covers", []):
                out.append("COVERS {} case:{}: platform.json names it, its covers do not list {}".format(w, cid, w))
    for rid, cids in sorted(by_req.items()):
        if not cids and not reqs[rid]["no_case"]:
            out.append("SPEC {}: no case names it, and it gives no `(no case: ...)` reason".format(rid))
        if cids and reqs[rid]["no_case"]:
            out.append("SPEC {}: says no case, but {} name it".format(rid, ", ".join(cids)))
    for t in ("windows", "sh"):
        if sorted(tagged[t]) != sorted(spec["lists"][t]):
            out.append("SPEC LIST {}: §{} lists [{}], the cases tagged {} are [{}]".format(
                t, 12 if t == "windows" else 13, ", ".join(sorted(spec["lists"][t])), t, ", ".join(sorted(tagged[t]))))
    if spec["lists"]["windows-steps"] is None:
        out.append("SPEC LIST windows-steps: §12 has no line `Cases with steps tagged `windows`: ...`")
    elif sorted(spec["lists"]["windows-steps"]) != sorted(tagged["windows-steps"]):
        out.append("SPEC LIST windows-steps: §12 lists [{}], the cases with steps tagged windows are [{}]".format(
            ", ".join(sorted(spec["lists"]["windows-steps"])), ", ".join(sorted(tagged["windows-steps"]))))
    summary = "{} requirements, {} cases ({} windows, {} sh), {} items".format(
        len(reqs), len(ids), len(tagged["windows"]), len(tagged["sh"]), len(spec["table"]))
    return out, summary


# ---------------------------------------------------------------- placeholders

_PH = re.compile(r"\$([A-Z][A-Z0-9_]*)")


def subst(s, values, rx=False):
    """$NAME filled from values (longest name first: unknown names stay); rx: values escaped for a
    regular expression."""
    def one(m):
        n = m.group(1)
        if n not in values:
            return m.group(0)
        return re.escape(values[n]) if rx else values[n]
    return _PH.sub(one, s)


def win_form(p):
    """W-PATH-1: forward slashes, an upper-case drive letter, no \\\\?\\ prefix."""
    p = p.replace("\\", "/")
    if p.startswith("//?/"):
        p = p[4:]
    if re.match(r"^[a-z]:/", p):
        p = p[0].upper() + p[1:]
    return p


# Git Bash's MSYS runtime keeps a character Windows refuses in a name (`"*:<>?|`) in the Unicode
# private use area, U+F000 plus its code, and shows it as the character again: the name an MSYS
# program reads as `d -> decoy` is `d -\uf03e decoy` on disk (Cygwin's rule for special file names)
MSYS_GT = "\uf03e"


def arrow_plan(work, entry, windows):
    """root-link-arrow's links (ENT-2): (the folder that holds the link to the entry, the target
    of <work>/L, what `ls -ld <work>/L` shows after `<work>/L -> `). A read of that text up to its
    last ` -> ` gives <work>/decoy/scripts/<entry>, a plugin tree with no helper; the read after
    `<link> -> ` (cf80f8ec) gives the folder of the link to the real entry.
    unix: L -> `<work>/d -> <work>/decoy/scripts/<entry>` (the folder `d -> ` holds a copy of the
    decoy's absolute path as folders).
    Windows: NTFS refuses `:` and `>` in a name and Win32 drops a part's trailing blank, so that
    absolute form cannot be made (`[WinError 123] ... 'd -> C:'`, a NOT RUN that blamed
    symlinks). L's target is relative there, `d -> decoy\\scripts\\<entry>` with the `>` in MSYS's
    spelling (MSYS_GT), which Windows and the MSYS runtime both read against L's folder: the read
    after `<link> -> ` reaches the link in `d -> decoy/scripts`, a read up to the last ` -> ` the
    decoy beside L."""
    if windows:
        name = "d -" + MSYS_GT + " decoy"
        return (os.path.join(work, name, "scripts"), name + "\\scripts\\" + entry,
                "d -> decoy/scripts/" + entry)
    arrow = os.path.join(work, "d -> " + os.path.join(work, "decoy", "scripts"))
    return arrow, os.path.join(arrow, entry), os.path.join(arrow, entry)


# ---------------------------------------------------------------- the runner

class Entry:
    """The entry under test: the sh shim under a shell, or a program run as it is."""

    def __init__(self, root, args):
        self.root = root
        self.name = json.loads(read(root, "brand.json"))["name"]
        self.direct = bool(args.entry)
        if args.entry:
            self.path = args.entry
            if not os.path.isfile(self.path):
                raise Malformed("--entry {}: no such file".format(self.path))
            self.shell = []
            self.windows_routed = args.windows_routed    # None: not given (SPEC.md §11 `table`)
            self.file = self.name + "-store" + (".exe" if WINDOWS else "")
            self.desc = "entry " + os.path.basename(self.path)
        else:
            self.path = os.path.join(root, "plugin", "scripts", self.name + "-store")
            if not os.path.isfile(self.path):
                raise Malformed("no launcher at plugin/scripts/{}-store (run tools/build)".format(self.name))
            shell = args.shell
            if WINDOWS and not shell:    # the sh shim on Windows runs under Git Bash's sh.exe
                bash = real_git_bash()
                if not bash:
                    raise Malformed("on Windows the sh shim runs under Git Bash: give --shell <git>\\bin\\sh.exe")
                shell = win_form(os.path.join(git_folder(bash), "bin", "sh.exe"))
            self.shell = (shell or "/bin/sh").split() if not WINDOWS else [shell]
            text = read(root, "plugin/scripts/" + self.name + "-store")
            m = re.search(r"^store_windows_routed=(\d)$", text, re.M)
            flag = int(m.group(1)) if m else 0
            self.windows_routed = args.windows_routed if args.windows_routed is not None else flag
            self.file = self.name + "-store"
            self.desc = "sh shim under " + " ".join(self.shell)
        self.expect_target = getattr(args, "expect_target", None)
        self.stub = args.stub or os.path.join(root, *STUB.split("/"))
        if WINDOWS and self.direct and not args.stub:
            raise Malformed("on Windows give --stub: an .exe that implements tests/launcher/SPEC.md §11")
        # The Windows entry's staging (an .exe stub, Git Bash's Perl named by CLAUDE_CODE_GIT_BASH_PATH);
        # the sh shim is staged the unix way everywhere, under Git Bash on Windows (SPEC.md §11)
        self.win_entry = WINDOWS and self.direct
        self.exe = ".exe" if self.win_entry else ""
        self.git = None    # the sh shim on Windows: Git's folder, whose usr\bin goes on PATH
        self.msystem = None    # the sh shim on Windows: the MSYSTEM Git's wrapper would set
        if WINDOWS and not self.direct:
            self.shell, self.git, self.msystem, wrapper = msys_shell(self.shell[0])
            self.desc = "sh shim under " + self.shell[0]
            if wrapper:
                self.desc += (" (given --shell {}: Git's bin wrapper puts <git>\\{}\\bin and <git>\\usr\\bin ahead of "
                              "the PATH it is given, so the step's fake perl would lose to Git's own)".format(
                                  wrapper, self.msystem.lower()))
        self.test_entry = args.test_entry
        self.test_entry_why = None
        with open(os.path.join(root, *HOOKS.split("/")), encoding="utf-8") as f:
            hj = json.load(f)
        self.timeouts = {ev: g[0]["hooks"][0]["timeout"] for ev, g in hj["hooks"].items()}

    def test_build(self, work_base):
        """The test build's entry (made once with tools/build --test-build for the sh shim)."""
        if self.test_entry or self.test_entry_why:
            return self.test_entry
        if self.direct:
            self.test_entry_why = "no --test-entry (a test build of this entry)"
            return None
        out = os.path.join(work_base, "test-build")
        r = subprocess.run([sys.executable, "-B", os.path.join(self.root, "tools", "build"), "--test-build", "--out", out],
                           capture_output=True, text=True, timeout=300)
        p = os.path.join(out, "plugin", "scripts", self.name + "-store")
        if r.returncode != 0 or not os.path.isfile(p):
            self.test_entry_why = "tools/build --test-build failed: " + (r.stdout + r.stderr).strip()[-300:]
            return None
        self.test_entry = p
        return p


def msys_form(p):
    """A Windows path as Git Bash writes it (W-PATH-2: `C:/x` -> `/c/x`); unix paths unchanged."""
    w = win_form(p) if WINDOWS else p
    m = re.match(r"^([A-Za-z]):/(.*)$", w)
    return "/{}/{}".format(m.group(1).lower(), m.group(2)) if m else w


def msys_spellings(d, temps):
    """Every way Git Bash may write the Windows folder d: `/c/...`, and `/tmp/...` under each folder of
    temps. Its /tmp is the TEMP of whichever MSYS program of this user started first and still runs, so
    two shells of one step can spell one folder differently."""
    out, w = [msys_form(d)], win_form(d)
    for t in temps:
        t = win_form(t).rstrip("/") if t else ""
        if t and w.lower().startswith(t.lower() + "/"):
            out.append("/tmp" + w[len(t):])
    return list(dict.fromkeys(out))


def one_spelling(out, forms, want):
    """out (bytes) with a whole path that starts with one of forms (another spelling of the folder
    want) written as want."""
    for f in sorted(set(forms) - {want}, key=len, reverse=True):
        out = re.sub(rb"(?<![^\s=\"'])" + re.escape(f.encode("utf-8")) + rb"(?=[/\s\"']|\Z)", lambda m: want.encode("utf-8"), out)
    return out


_LOCALE = []


def utf8_locale():
    """A UTF-8 locale that this machine has (`locale -a`), or None; Windows: C.UTF-8 (the Windows
    entry reads no locale)."""
    if WINDOWS:
        return "C.UTF-8"
    if not _LOCALE:
        try:
            have = subprocess.run(["locale", "-a"], capture_output=True, text=True, timeout=10).stdout.split()
        except (OSError, subprocess.SubprocessError):
            have = []
        pick = [x for x in ("C.UTF-8", "C.utf8", "en_US.UTF-8", "en_US.utf8") if x in have]
        pick += [x for x in have if re.search(r"\.(UTF-8|utf8)$", x)]
        _LOCALE.append(pick[0] if pick else None)
    return _LOCALE[0]


def machine_target():
    """This machine's <os>-<arch> (the native arch), or None: on Windows from IsWow64Process2
    (Windows 10 1709+; else the runner's PROCESSOR_ARCHITEW6432 / PROCESSOR_ARCHITECTURE), on unix
    from uname as the sh shim maps it (SPEC.md TGT-1)."""
    if WINDOWS:    # written, not run here: waits on the Windows route
        import ctypes
        from ctypes import wintypes
        k32 = ctypes.WinDLL("kernel32", use_last_error=True)
        arch = None
        fn = getattr(k32, "IsWow64Process2", None)
        if fn is not None:
            k32.GetCurrentProcess.restype = wintypes.HANDLE
            fn.argtypes = [wintypes.HANDLE, ctypes.POINTER(wintypes.USHORT), ctypes.POINTER(wintypes.USHORT)]
            fn.restype = wintypes.BOOL
            proc_m, native_m = wintypes.USHORT(), wintypes.USHORT()
            if fn(k32.GetCurrentProcess(), ctypes.byref(proc_m), ctypes.byref(native_m)):
                arch = {0x8664: "amd64", 0xAA64: "arm64"}.get(native_m.value)
        if arch is None:
            a = os.environ.get("PROCESSOR_ARCHITEW6432") or os.environ.get("PROCESSOR_ARCHITECTURE") or ""
            arch = {"AMD64": "amd64", "ARM64": "arm64"}.get(a.upper())
        return "windows-" + arch if arch else None
    u = os.uname()
    m = u.machine
    if u.sysname == "Darwin":
        major = u.release.split(".")[0]
        if not major.isdigit() or int(major) < 22:
            return None
        return {"arm64": "darwin-arm64", "aarch64": "darwin-arm64", "x86_64": "darwin-amd64"}.get(m)
    if u.sysname == "Linux":
        return {"x86_64": "linux-amd64", "amd64": "linux-amd64", "aarch64": "linux-arm64", "arm64": "linux-arm64"}.get(m)
    return None


ARCH_VARS = ("PROCESSOR_ARCHITECTURE", "PROCESSOR_ARCHITEW6432")


def machine_arch_env(env, given, environ=None, staged=True):
    """Windows: the runner's PROCESSOR_ARCHITECTURE and PROCESSOR_ARCHITEW6432 (when set) for a
    step whose target comes from the machine: outside test mode (a tree without the test-stage
    marker, staged=False, too), or in test mode without STORE_TEST_UNAME (`"uname": null`), the sh
    shim runs the real `uname` and takes the arch from these (TGT-1), which every real Windows
    process inherits, a hook too. A step that sets or nulls one keeps its own; a
    STORE_TEST_UNAME step in test mode (every targets.tsv row, whose '-' columns mean unset) gets
    neither."""
    environ = os.environ if environ is None else environ
    if staged and env.get("STORE_TEST_MODE") == "1" and "STORE_TEST_UNAME" in env:
        return {}
    return {k: environ[k] for k in ARCH_VARS if k not in given and environ.get(k)}


def step_not_run(st, entry, case):
    """Why this step cannot run against this entry (None: it runs). No step depends on the entry's
    routing table (the static check, table_bound), so the table is not asked here."""
    for t in st.get("tags", []):
        if t == "windows" and not (entry.direct and WINDOWS):
            return "step tagged windows: the Windows entry only; waiting on the Windows route"
        if t == "sh" and entry.direct:
            return "step tagged sh: the sh shim only"
        if t == "unix" and WINDOWS:
            return "step tagged unix: needs a unix entry"
    if (st.get("plugin") or {}).get("link") == "junction" and not WINDOWS:
        return JUNCTION_ONLY
    return st.get("_not_run")


def msys_shell(shell, isfile=os.path.isfile, isdir=os.path.isdir):
    """([the MSYS shell], <git>, MSYSTEM, the wrapper given or None) for the sh shim's --shell on
    Windows: Git Bash's <git>/usr/bin/sh.exe or bash.exe as given, or for Git's <git>/bin/sh.exe
    or bash.exe the usr/bin one beside it. The bin one is Git for Windows' wrapper: before it
    starts usr/bin's shell it sets MSYSTEM and puts <git>/mingw64/bin, <git>/usr/bin and
    %HOME%/bin in front of the PATH it gets, so a step's own PATH order (its fake perl first)
    would not hold, and Git's perl would run instead (seen on Windows). The steps then set the
    MSYSTEM the wrapper would (CLANGARM64 for an ARM64 Git with clangarm64/bin, else MINGW64),
    so `uname` gives the same MINGW form as under Claude Code."""
    m = re.match(r"^(.+?)[\\/](usr[\\/])?bin[\\/]((?:ba)?sh)(?:\.exe)?$", shell, re.I)
    if not m:
        raise Malformed("--shell {}: not Git Bash's <git>\\bin\\sh.exe or bash.exe (or usr\\bin's)".format(shell))
    git, wrapper = m.group(1), None
    if not m.group(2):
        wrapper = shell
        shell = win_form(os.path.join(git, "usr", "bin", m.group(3).lower() + ".exe"))
        if not isfile(shell):
            raise Malformed("--shell {}: Git's wrapper, and {} beside it is missing (give --shell <git>\\usr\\bin\\sh.exe)".format(
                wrapper, shell))
    msystem = "CLANGARM64" if isdir(os.path.join(git, "clangarm64", "bin")) else "MINGW64"
    return [shell], git, msystem, wrapper


def git_folder(bash):
    """PERL-2: the Git folder of a CLAUDE_CODE_GIT_BASH_PATH value (`<git>/bin/bash.exe` or
    `<git>/usr/bin/bash.exe`, either separator), or None."""
    m = re.match(r"^(.+?)[\\/](?:usr[\\/])?bin[\\/]bash\.exe$", bash or "", re.I)
    return m.group(1) if m else None


def real_git_bash(environ=None, isfile=os.path.isfile):
    """The runner's Git Bash as a CLAUDE_CODE_GIT_BASH_PATH value whose <git>/usr/bin/perl.exe
    exists (its own variable, else %ProgramFiles%/Git), or None (SPEC.md §11 `perl: real`)."""
    environ = os.environ if environ is None else environ
    given = environ.get("CLAUDE_CODE_GIT_BASH_PATH")
    if given:
        git = git_folder(given)
        return given if git and isfile(os.path.join(git, "usr", "bin", "perl.exe")) else None
    pf = environ.get("ProgramFiles")
    if pf and isfile(os.path.join(pf, "Git", "usr", "bin", "perl.exe")):
        return win_form(os.path.join(pf, "Git", "bin", "bash.exe"))
    return None


def watchdog_timeout(timeouts, event):
    """The hooks.json timeout the watchdog of this event counts from: an event that hooks.json does
    not name gets the smallest timeout (HOOK-4)."""
    return timeouts.get(event, min(timeouts.values()))


def argv_bytes(argv):
    """The stub's argv copy that these arguments must give: each one NUL-ended, in UTF-8. On unix
    a lone surrogate in \\udc80-\\udcff is a raw byte (surrogateescape, as the runner passes it);
    on Windows any lone surrogate becomes U+FFFD (CMD-3)."""
    out = []
    for a in argv:
        if WINDOWS:
            out.append(re.sub("[\ud800-\udfff]", "�", a).encode("utf-8"))
        else:
            try:
                out.append(a.encode("utf-8", "surrogateescape"))
            except UnicodeEncodeError:
                raise Malformed("argv {!r}: a lone surrogate outside \\udc80-\\udcff is a windows-tagged step".format(a))
    return b"".join(x + b"\0" for x in out)


def row_problems(row, fields, vals, exact=False):
    """The row's fields against the expectation: a value (strings take placeholders), or
    {"type": "int" | "string" | "null"}, or {"re": PATTERN} for a string. Every key must be there;
    exact: and no other key (the key order is not checked: SPEC.md MISS-1)."""
    bad = []
    if exact:
        for k in sorted(set(row) - set(fields)):
            bad.append("row {}: a key the row must not have ({!r})".format(k, row[k]))
    for k, v in fields.items():
        if k not in row:
            bad.append("row {}: missing, want {!r}".format(k, v))
            continue
        have = row[k]
        if isinstance(v, dict) and "type" in v:
            t = ROW_TYPES[v["type"]]
            if not isinstance(have, t) or (t is int and isinstance(have, bool)):
                bad.append("row {}: {!r}, want a JSON {}".format(k, have, v["type"]))
        elif isinstance(v, dict) and "re" in v:    # placeholders are filled, escaped
            if not isinstance(have, str) or not re.search(subst(v["re"], vals, rx=True), have):
                bad.append("row {}: {!r} does not match {}".format(k, have, v["re"]))
        elif have != (subst(v, vals) if isinstance(v, str) else v):
            bad.append("row {}: {!r}, want {!r}".format(k, have, v))
    return bad


def kill_tree(proc):
    """End the entry and what it started, then reap it (bounded): unix kills the entry's process
    group; Windows has none, so `taskkill /T /F` ends the tree, then TerminateProcess. True when
    the entry is reaped."""
    if WINDOWS:
        try:
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(proc.pid)], capture_output=True, timeout=30)
        except (OSError, subprocess.SubprocessError):
            pass
        try:
            proc.kill()
        except OSError:
            pass
    else:
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except OSError:
            pass
    try:
        proc.wait(timeout=30)
        return True
    except subprocess.TimeoutExpired:
        return False


def expand(case, entry):
    """The case's steps, the targets.tsv table step expanded into a forced and a routed step per
    row: [(label, step)]."""
    out = []
    for i, st in enumerate(case["steps"], 1):
        if st.get("table") != "targets.tsv":
            fe = st.get("flag_expect")
            if fe is not None:    # the expectation follows the entry's windows_routed flag (SPEC.md §11)
                st = dict(st)
                del st["flag_expect"]
                if entry.windows_routed is None:
                    st["_not_run"] = "flag_expect follows the entry's windows_routed flag: give --windows-routed 0|1"
                else:
                    st["expect"] = dict(st["expect"], **fe[str(entry.windows_routed)])
            out.append(("step {} ({})".format(i, safe(" ".join(st["argv"])[:60])), st))
            continue
        with open(os.path.join(entry.root, *TARGETS.split("/")), encoding="utf-8") as f:
            rows = [ln.rstrip("\n").split("\t") for ln in f if ln.strip() and not ln.startswith(("#", "uname\t"))]
        for n, (u, w6432, arch, want, _src) in enumerate(rows, 1):
            env = {"STORE_TEST_MODE": "1"}
            if w6432 != "-":
                env["PROCESSOR_ARCHITEW6432"] = w6432
            if arch != "-":
                env["PROCESSOR_ARCHITECTURE"] = arch
            native = re.match(r"^[a-z]+-(amd64|arm64)$", want) is not None
            base = {"uname": u if u != "-" else "", "manifest": ["* exe stub$EXE"], "native": {"stub$EXE": "stub"}}
            if native:
                fexp = {"exit": 0, "stdout": "stub ident root=$PLUGIN fallback=\n", "note": "helper=native target=" + want}
            else:
                fexp = {"exit": 3, "stdout": "REFUSED: helper-native {}\n".format(want)}
            out.append(("row {} forced ({} -> {})".format(n, u, want),
                        dict(base, argv=["ident"], env=dict(env, STORE_HELPER="native"), expect=fexp)))
            routed = want
            extra = {}
            if want.startswith("windows-") and native and entry.windows_routed is None:
                extra["_not_run"] = ("the routed step of a Windows target follows the entry's windows_routed flag: "
                                     "give --windows-routed 0|1")
            elif want.startswith("windows-") and native and entry.windows_routed != 1:
                routed = "windows-not-routed"
            if re.match(r"^[a-z]+-(amd64|arm64)$", routed):
                rexp = {"exit": 0, "stdout": "stub ident --sid x root=$PLUGIN fallback=\n"}
            else:
                rexp = {"exit": 0, "stdout": "perl $PLUGIN/helper/main.pl ident --sid x fallback={}\n".format(routed)}
            out.append(("row {} routed ({} -> {})".format(n, u, routed),
                        dict(base, argv=["ident", "--sid", "x"], env=dict(env, STORE_NATIVE_SUBS="hook ident"), expect=rexp,
                             **extra)))
    return out


WINDOWS_WAIT = ("windows:", "every step: step tagged windows", "step tagged windows")
# a junction step (plugin.link junction) runs on Windows only, against either entry: no other OS
# has directory junctions, so its skip there is by design, as a platform tag's is
JUNCTION_ONLY = "step makes a directory junction: Windows only"
# the NOT RUN reasons a declared platform tag gives (not_run_reason, step_not_run): each one only
# when the tag does not match the entry or the OS, so the skip is by design
PLATFORM_TAG = ("windows:", "sh:", "unix:", "native-target:", "step tagged windows", "step tagged sh",
                "step tagged unix", JUNCTION_ONLY, FOREIGN_POLICY)
EVERY_STEP = "every step: "


def windows_wait(reason):
    """The NOT RUN reason is the case's or the step's windows tag (it waits on the Windows entry)."""
    return reason.startswith(WINDOWS_WAIT)


def platform_skip(reason):
    """The NOT RUN reason is a case's or a step's platform tag (windows, sh, unix) that does not
    match this entry or OS: by design, not an environment skip."""
    if reason.startswith(EVERY_STEP):
        reason = reason[len(EVERY_STEP):]
    return reason.startswith(PLATFORM_TAG)


def strict_problems(state, lines):
    """--strict: the NOT RUN reasons of a case result that are not a platform tag (a test build
    that failed, NotHere). A case none of whose steps ran is checked step by step, as
    a passing one is: its first line names only the first step's reason."""
    if state not in ("not-run", "pass"):
        return []
    steps = [ln.partition(": NOT RUN: ") for ln in lines[1:]]
    steps = [(label, why) for label, sep, why in steps if sep]
    out = ["{}: {}".format(label, why) for label, why in steps if not platform_skip(why)]
    if state == "not-run" and not steps and not platform_skip(lines[0]):
        out.append(lines[0])
    return out


def not_run_reason(case, entry):
    tags = case.get("tags", [])
    if "windows" in tags and not (entry.direct and WINDOWS):
        return "windows: the Windows entry only; waiting on the Windows route"
    if "sh" in tags and entry.direct:
        return "sh: the sh shim only"
    if "unix" in tags and WINDOWS:
        return "unix: needs POSIX signals or mode bits"
    if "native-target" in tags and not unix_native_target():
        return "native-target: this machine is not a darwin or linux native target (the case runs outside test mode, so the real platform must route natively)"
    return None


def unix_native_target():
    """This machine is a darwin-* or linux-* native target (machine_target), as shim-suite.sh's
    targets-seam-ignored asks before it runs: a case tagged native-target runs outside test mode
    and needs the sh shim to route the real platform natively, which on Windows it does not
    (the sh shim reads no arch there before the windows_routed flip, and the runner passes it none)."""
    return (machine_target() or "").startswith(("darwin-", "linux-"))


def snapshot(d):
    out = []
    for base, dirs, files in os.walk(d):
        for x in sorted(dirs + files):
            out.append(os.path.relpath(os.path.join(base, x), d))
    return sorted(out)


def pg_count(pgid):
    try:
        r = subprocess.run(["ps", "-A", "-o", "pid=", "-o", "pgid=", "-o", "stat="], capture_output=True, text=True, timeout=10)
    except (OSError, subprocess.TimeoutExpired):
        return -1
    n = 0
    for ln in r.stdout.splitlines():
        f = ln.split()
        if len(f) >= 3 and f[1] == str(pgid) and not f[2].startswith("Z"):
            n += 1
    return n


# Run as `python -I -c CTRL_C_SENDER <pid>` with no console of its own: attach to the console of
# process <pid>, ignore Ctrl-C here, send CTRL_C_EVENT to group 0 of that console. Exit 0 when sent.
CTRL_C_SENDER = (
    "import ctypes, sys\n"
    "k = ctypes.WinDLL('kernel32', use_last_error=True)\n"
    "k.FreeConsole()\n"
    "if not k.AttachConsole(int(sys.argv[1])):\n"
    "    sys.exit(2)\n"
    "k.SetConsoleCtrlHandler(None, True)\n"
    "sys.exit(0 if k.GenerateConsoleCtrlEvent(0, 0) else 3)\n")


def send(proc, sig):
    """Send the step's signal to the entry. None, or why it could not be sent (the step FAILs:
    SPEC.md §11)."""
    if proc.poll() is not None:
        return None
    try:
        if WINDOWS:    # written, not run here: waits on the Windows route
            if sig == "CTRL_C":
                # CTRL_C_EVENT cannot be sent to one process group, and a group made with
                # CREATE_NEW_PROCESS_GROUP starts with Ctrl-C disabled. So a CTRL_C step starts the
                # entry in a console of its own (run_step), and a small process attaches to that
                # console, ignores Ctrl-C itself and sends the event to group 0 there: every
                # process on the entry's console, and nothing on the runner's (SPEC.md §11).
                try:
                    r = subprocess.run([sys.executable, "-I", "-c", CTRL_C_SENDER, str(proc.pid)],
                                       capture_output=True, timeout=30, creationflags=0x08000000)    # CREATE_NO_WINDOW
                except (OSError, subprocess.SubprocessError) as x:
                    return "CTRL_C: the sender did not run: {}".format(x)
                if r.returncode != 0:
                    return "CTRL_C: could not reach the entry's console (the sender exited {})".format(r.returncode)
            elif sig == "CTRL_BREAK":
                try:
                    os.kill(proc.pid, signal.CTRL_BREAK_EVENT)
                except OSError as x:
                    if proc.poll() is None:
                        return "CTRL_BREAK: could not be sent: {}".format(x)
            else:
                proc.kill()    # TerminateProcess
            return None
        if sig.startswith("CTRL_"):
            return None
        proc.send_signal({"TERM": signal.SIGTERM, "INT": signal.SIGINT, "HUP": signal.SIGHUP,
                          "KILL": signal.SIGKILL}[sig])
    except (OSError, subprocess.SubprocessError):
        pass
    return None


class Runner:
    def __init__(self, root, args, entry):
        self.root = root
        self.args = args
        self.entry = entry
        self.base = tempfile.mkdtemp(prefix="launcher-cases-")
        import isolate
        # the entry starts in the OS write sandbox where the host runs the helper in one (macOS)
        self.sandbox = isolate.helper_in_sandbox()
        self.mark = None

    HOME_RULE = "refused by the home rule (tools/lib/isolate.py): "

    def guard_path(self, p, work, what):
        """p, once it lies in the step's work folder by its text and its real path
        (isolate.path_problems: no link out on the way, no hard link to a file outside)."""
        import isolate
        why = isolate.path_problems(p, [work], what)
        if why:
            raise HarnessFail(self.HOME_RULE + "; ".join(why))
        return p

    def readonly(self):
        """The folders a step's values may name in a real home besides the work folder (read, never
        written): the entry's and the stub's folders and Git Bash's (an --entry built elsewhere, a
        Git installed in the user's profile)."""
        e = self.entry
        out = [os.path.dirname(os.path.abspath(x)) for x in (e.path, e.stub) if x]
        if getattr(e, "git", None):
            out.append(e.git)
        if WINDOWS:
            b = real_git_bash()
            if b:
                out.append(os.path.dirname(os.path.dirname(b)))
        return out

    def guarded_start(self, cmd, own, env, work):
        """cmd to start, once the step passes isolate.start_problems with its work folder as the
        one allowed place (env: the step's environment, PATH without a folder whose claude is no
        stub; own: the case's argv words after substitution), wrapped in the OS write sandbox,
        writable in the work folder alone, where the host runs the helper in one; elsewhere the
        work folder's tree is checked too (outside)."""
        import isolate
        if env.get("PATH"):
            env["PATH"] = isolate.drop_real_claude_dirs(env["PATH"], [work])
        chk = env
        if WINDOWS and not env.get("HOME") and env.get("USERPROFILE"):
            # HOME unset or empty on Windows (missing-home-userprofile): ~ is USERPROFILE (SPEC.md
            # MISS-1, W-PATH-4), so that is the home the rule holds
            chk = dict(env, HOME=env["USERPROFILE"])
        why = isolate.start_problems(chk, own, [work], work, readonly=self.readonly(), outside=not self.sandbox)
        if why:
            raise HarnessFail(self.HOME_RULE + "; ".join(why))
        if not self.sandbox:
            return cmd
        if self.mark is None:
            d = os.path.join(self.base, "mark")
            os.makedirs(d, exist_ok=True)
            self.mark = isolate.sandbox_mark(d)
        return isolate.sandboxed(cmd, [work], mark=self.mark, helper=True)

    def reap(self):
        """Every process a step's sandbox left, one that left its session too (macOS)."""
        if self.mark is None:
            return None
        import isolate
        try:
            isolate.reap_marked(self.mark)
        except (isolate.IsolationError, OSError) as x:
            return "sandboxed processes still run after the step: {}".format(x)
        return None

    def remove(self):
        if self.args.keep:
            print("# kept " + self.base)
            return
        shutil.rmtree(self.base, ignore_errors=True)

    # -- staging
    def stage(self, case, st, work, test_build):
        e = self.entry
        p = os.path.join(work, "p")
        os.makedirs(os.path.join(p, "scripts", "native"))
        os.makedirs(os.path.join(p, ".claude-plugin"))
        os.makedirs(os.path.join(work, "home"))
        exe = e.exe
        src = e.path
        if test_build:
            src = e.test_build(self.base)
            if not src:
                why = "test-build: " + (e.test_entry_why or "no test build")
                if e.direct:    # no --test-entry for this entry: the step cannot run here
                    raise NotHere(why)
                raise HarnessFail(why)    # the runner makes the sh shim's test build: a failure is a FAIL
        dst = os.path.join(p, "scripts", e.file)
        if "routing" in st:
            text = read(os.path.dirname(src), os.path.basename(src))
            text, n = re.subn(r"^store_native='[^']*'$", "store_native='{}'".format(st["routing"]), text, flags=re.M)
            if n != 1:
                raise Malformed("{}: no routing table line in {}".format(case["id"], src))
            with open(dst, "w", encoding="utf-8", newline="") as f:
                f.write(text)
        else:
            shutil.copyfile(src, dst)
        os.chmod(dst, 0o755)
        plug = st.get("plugin") or {}
        main_pl = plug.get("main_pl", True)
        if main_pl is not False:
            os.makedirs(os.path.join(p, "helper"))
            mp = os.path.join(p, "helper", "main.pl")
            with open(mp, "w", encoding="utf-8") as f:
                f.write("# placeholder\n" if main_pl is True else main_pl)
            if "main_pl_mode" in plug:    # a main.pl the entry cannot read (unix steps)
                if not WINDOWS and os.geteuid() == 0:
                    raise NotHere("main_pl_mode: the runner runs as root, which reads any file")
                os.chmod(mp, int(plug["main_pl_mode"], 8))
        real = os.path.realpath(p)
        self.plugin_forms = ()
        vals = {"WORK": work, "HOME": os.path.join(work, "home"), "SID": DEFAULT_SID, "NAME": e.name, "EXE": exe,
                "TARGET": DEFAULT_TARGET, "PLUGIN_BS": real.replace("/", "\\"), "WORK_MSYS": msys_form(work), "WORK_C": win_form(work) if WINDOWS else work,
                "MIRROR": msys_form(real).lstrip("/")}
        if e.win_entry or (WINDOWS and e.windows_routed == 1):
            # ENT-2's W-PATH-1 form: the Windows entry's, and from the windows_routed flip the sh
            # shim's under Git Bash too (it converts its root with `cygpath -m`, SPEC.md ENT-2)
            vals["PLUGIN"] = win_form(real)
        elif WINDOWS:
            self.step_tmp = work
            vals["PLUGIN"] = self.shell_pwd(real)    # the sh shim under Git Bash before the flip: its own `pwd -P`
            # (the shim's shell may see another /tmp than this one did: check() compares the folder)
            self.plugin_forms = msys_spellings(real, [work, os.environ.get("TEMP"), os.environ.get("TMP")])
        else:
            vals["PLUGIN"] = real
        with open(os.path.join(p, ".claude-plugin", "plugin.json"), "w", encoding="utf-8", newline="") as f:
            f.write(subst(plug["plugin_json"], vals) if "plugin_json" in plug
                    else json.dumps({"name": e.name, "version": "9.9.9"}) + "\n")
        # the test-stage marker (helper/lib/testgate.pm; the entry's test mode needs it too, 0.1.17):
        # every staged tree holds it unless the step's plugin says "test_stage": false; "link",
        # "folder" and "foreign" plant what testgate.pm refuses in its place: a symlink to a regular
        # file (in the work folder, outside the tree), a folder of that name, and a hard link to a
        # regular file another user owns (foreign_marker: stagegate.py's FOREIGN list, no root)
        stage = plug.get("test_stage", True)
        mark = os.path.join(p, MARK)
        if stage is True or stage == "link":
            with open(mark if stage is True else os.path.join(work, "stage-mark"), "w", encoding="utf-8", newline="") as f:
                f.write("launcher case test stage\n")
        if stage == "link":
            try:
                os.symlink(os.path.join(work, "stage-mark"), mark)
            except OSError as x:
                raise NotHere("cannot make a symlink here: {}".format(x))
        elif stage == "folder":
            os.makedirs(mark)
        elif stage == "foreign":
            why = foreign_marker(p)
            if why:
                raise NotHere(why)
        if "$UTF8_LOCALE" in json.dumps(st):
            loc = utf8_locale()
            if not loc:
                raise NotHere("$UTF8_LOCALE: no UTF-8 locale in `locale -a` here")
            vals["UTF8_LOCALE"] = loc
        if "$MACHINE_TARGET" in json.dumps(st):
            mt = e.expect_target or machine_target()
            if not mt:
                raise NotHere("$MACHINE_TARGET: this machine has no native target (give --expect-target)")
            vals["MACHINE_TARGET"] = mt
        if "$OTHER_WINDOWS_TARGET" in json.dumps(st):    # the Windows target that is not this machine's
            mt = e.expect_target or machine_target()
            other = {"windows-amd64": "windows-arm64", "windows-arm64": "windows-amd64"}.get(mt or "")
            if not other:
                raise NotHere("$OTHER_WINDOWS_TARGET: this machine's target {} is not a Windows one".format(mt))
            vals["OTHER_WINDOWS_TARGET"] = other
        if st.get("manifest") is not None:
            with open(os.path.join(p, "scripts", "native", "MANIFEST"), "w", encoding="utf-8", newline="\n") as f:
                f.write("# test manifest\n" + "".join(subst(x, vals) + "\n" for x in st["manifest"]))
        elif st.get("manifest_text") is not None:    # the exact bytes (MAN-1's line rules)
            with open(os.path.join(p, "scripts", "native", "MANIFEST"), "w", encoding="utf-8", newline="") as f:
                f.write(subst(st["manifest_text"], vals))
        native = st.get("native") or {}
        for name, kind in native.items():
            if name.endswith(":mode"):
                continue
            # in the work folder by its text and its real path, before the folders, the write and
            # the chmod (the home rule; shape_problems refuses a `..` name statically too)
            f = self.guard_path(os.path.join(p, "scripts", "native", *subst(name, vals).split("/")), work, "a native entry")
            os.makedirs(os.path.dirname(f), exist_ok=True)
            self.guard_path(f, work, "a native entry")
            if kind == "stub":
                shutil.copyfile(e.stub, f)
            elif kind == "folder":
                os.makedirs(f)
                continue
            elif kind in ("broken", "broken-126"):
                # broken: a #! interpreter that does not exist (the shell's 127); broken-126: one that
                # is a folder (126). Under Git Bash's MSYS shell the same: LF only (a CR would end the
                # interpreter's name and make broken-126 a 127) and the folder in the C:/ form, so the
                # sh shim's failed start of a hook (HOOK-7) meets both codes there too (FX-05)
                body = ("#!/no/such/interpreter\nexit 0\n" if kind == "broken"
                        else "#!{}\nexit 0\n".format(win_form(work) if WINDOWS else work))
                with open(f, "w", encoding="utf-8", newline="\n") as fh:
                    fh.write("not a program\n" if e.win_entry else body)
            else:
                with open(f, "w", encoding="utf-8") as fh:
                    fh.write("plain text\n")
            os.chmod(f, int(native.get(name + ":mode", "0755" if kind != "text" else "0644"), 8))
        path = []
        env = {}
        if st.get("node"):
            nb = os.path.join(work, "nodebin")
            os.makedirs(nb)
            shutil.copyfile(e.stub, os.path.join(nb, "node" + exe))
            os.chmod(os.path.join(nb, "node" + exe), 0o755)
            path.append(nb)
            env["STUB_NODE_VERSION"] = st["node"]
        perl = st.get("perl", "fake")
        if perl in ("path", "fake-backslash", "programfiles", "git-path") and not e.win_entry:
            perl = "fake"
        if perl == "path":    # Windows: a perl.exe on PATH that is not Git Bash's
            bd = os.path.join(work, "bin")
            os.makedirs(bd)
            shutil.copyfile(e.stub, os.path.join(bd, "perl.exe"))
            path.append(bd)
        elif perl in ("fake", "fake-backslash", "programfiles", "git-path"):
            if e.win_entry:
                # Git Bash's Perl: CLAUDE_CODE_GIT_BASH_PATH names <git>/bin/bash.exe (fake: in the
                # W-PATH-1 form; fake-backslash: as Windows writes it), or programfiles: the Git
                # folder is %ProgramFiles%/Git and the variable is unset (PERL-2)
                git = os.path.join(work, "programfiles", "Git") if perl == "programfiles" else os.path.join(work, "git")
                gb = os.path.join(git, "usr", "bin")
                os.makedirs(gb)
                shutil.copyfile(e.stub, os.path.join(gb, "perl.exe"))
                bash = os.path.join(git, "bin", "bash.exe")
                if perl == "fake":
                    env["CLAUDE_CODE_GIT_BASH_PATH"] = win_form(bash)
                elif perl == "fake-backslash":
                    env["CLAUDE_CODE_GIT_BASH_PATH"] = bash.replace("/", "\\")
                elif perl == "git-path":    # the Git that PATH shows by its git.exe (PERL-2)
                    os.makedirs(os.path.join(git, "cmd"))
                    shutil.copyfile(e.stub, os.path.join(git, "cmd", "git.exe"))
                    path.append(os.path.join(git, "cmd"))
            else:
                bd = os.path.join(work, "bin")
                os.makedirs(bd)
                shutil.copyfile(e.stub, os.path.join(bd, "perl"))
                os.chmod(os.path.join(bd, "perl"), 0o755)
                path.append(bd)
        elif perl == "real":
            if e.win_entry:
                # Git Bash's own perl.exe, found as PERL-2 finds it from the runner's environment;
                # the step's ProgramFiles is an empty folder, so the variable names it
                bash = real_git_bash()
                if not bash:
                    raise NotHere("perl real: no Git Bash perl.exe (set CLAUDE_CODE_GIT_BASH_PATH to Git's "
                                  "bin\\bash.exe, or install Git under %ProgramFiles%\\Git)")
                env["CLAUDE_CODE_GIT_BASH_PATH"] = bash
            elif WINDOWS:    # the sh shim under Git Bash: Git's usr\bin, on the step's PATH below
                if not os.path.isfile(os.path.join(e.git, "usr", "bin", "perl.exe")):
                    raise NotHere("perl real: no perl.exe in Git Bash's usr\\bin")
            elif not shutil.which("perl", path=BASEPATH):
                raise NotHere("perl real: no perl on " + BASEPATH)
        elif WINDOWS and not e.win_entry:
            raise NotHere("perl none: Git Bash's usr\\bin, on the sh shim's PATH, has a perl")
        elif not WINDOWS and (shutil.which("perl", path=BASEPATH) or os.path.exists("/usr/bin/perl")):
            raise NotHere("perl none: this machine has a perl the sh shim finds")
        if WINDOWS:
            if e.git:    # the sh shim: Git Bash's tools (uname, sed, head, ...) after the step's own
                path.append(os.path.join(e.git, "usr", "bin"))
            sysroot = os.environ.get("SystemRoot", r"C:\Windows")
            path += [os.path.join(sysroot, "System32"), sysroot]
            env.update({"SystemRoot": sysroot, "SYSTEMDRIVE": os.environ.get("SYSTEMDRIVE", "C:"),
                        "TEMP": work, "TMP": work, "ProgramFiles": os.path.join(work, "programfiles")})
            if e.msystem:    # the sh shim runs under usr/bin's shell, not Git's wrapper (msys_shell)
                env["MSYSTEM"] = e.msystem
            os.makedirs(os.path.join(work, "programfiles"), exist_ok=True)
        else:
            path += BASEPATH.split(":")
        env["PATH"] = os.pathsep.join(path)
        env["HOME"] = vals["HOME"]
        if WINDOWS:
            # a Windows program takes its profile from USERPROFILE (the home rule wants one in the
            # work folder; the entry reads ~ as HOME while HOME is set, SPEC.md MISS-1), so the
            # runner's own profile is never the step's; a case's env may set or unset it
            env["USERPROFILE"] = vals["HOME"]
        given = dict(case.get("env") or {})
        given.update(st.get("env") or {})
        for k, v in given.items():
            if v is None:    # null: unset (and no default below)
                env.pop(k, None)
            else:
                env[k] = subst(v, vals)
        # (in a tree without the test-stage marker these defaults are switches the entry must ignore)
        if env.get("STORE_TEST_MODE") == "1":
            u = st.get("uname", DEFAULT_UNAME)
            if u is not None and "STORE_TEST_UNAME" not in given:
                env["STORE_TEST_UNAME"] = u
            if "STORE_RECORD_NOTE" not in given:
                env["STORE_RECORD_NOTE"] = os.path.join(work, "note")
        if WINDOWS:
            env.update(machine_arch_env(env, given, staged=test_mode_on(env, st)))
        self.seeded = {}    # the files written before the call, by their path as given: their bytes (`keeps`)
        for rel, text in (st.get("files") or {}).items():
            f = self.guard_path(subst(rel, vals), work, "a seeded file")
            os.makedirs(os.path.dirname(f), exist_ok=True)
            self.guard_path(f, work, "a seeded file")
            if isinstance(text, dict):    # {"text": ..., "count": N}
                text = text["text"] * text["count"]
            data = subst(text, vals).encode("utf-8")
            with open(f, "wb") as fh:
                fh.write(data)
            self.seeded[rel] = data
        self.dress(st, vals, work)
        call = dst
        link = plug.get("link")
        links = []    # (target, link) pairs, made in order; only os.symlink's failure is NOT RUN
        if link == "dir":
            links = [(p, os.path.join(work, "plink"))]
            call = os.path.join(work, "plink", "scripts", e.file)
        elif link == "entry":
            links = [(dst, os.path.join(work, "link-" + e.file))]
            call = os.path.join(work, "link-" + e.file)
        elif link == "arrow":
            # ENT-2 with a " -> " in a link's target (arrow_plan): <work>/L -> "<work>/d -> <work>/decoy/
            # scripts/<entry>" (on Windows the relative "d -> decoy/scripts/<entry>"), a link in a
            # folder of that name to the entry; <work>/decoy holds a plugin tree of its own with no
            # helper, at the root an `ls -ld` read up to its last " -> " would take
            arrow, target, shown = arrow_plan(work, e.file, WINDOWS)
            decoy = os.path.join(work, "decoy")
            try:    # a folder name the file system refuses (WinError 123) fails this case
                os.makedirs(arrow, exist_ok=True)    # alone, as the runner's; the run goes on
                os.makedirs(os.path.join(decoy, "scripts", "native"), exist_ok=True)
                with open(os.path.join(decoy, "scripts", e.file), "w") as fh:
                    fh.write("not the entry\n")
            except OSError as x:
                raise HarnessFail("cannot make root-link-arrow's folders: {}".format(x))
            links = [(dst, os.path.join(arrow, e.file)), (target, os.path.join(work, "L"))]
            call = os.path.join(work, "L")
        for target, at in links:
            try:
                os.symlink(target, at)
            except (OSError, NotImplementedError) as x:
                raise NotHere("cannot make a symlink here: {}".format(x))
        if link == "arrow" and WINDOWS and not e.win_entry:
            self.arrow_shown(call, shown)
        if link == "junction":
            # a directory junction: the link a Windows user without Developer Mode or admin rights
            # can make (no privilege needed, unlike a symlink), so it runs wherever Windows does
            # (step_not_run: Windows only); ENT-2 wants the root it points to, as for a symlink
            try:
                import _winapi
                _winapi.CreateJunction(p, os.path.join(work, "pjunc"))
            except (ImportError, OSError) as x:
                raise HarnessFail("cannot make a directory junction: {}".format(x))
            call = os.path.join(work, "pjunc", "scripts", e.file)
        if WINDOWS and not e.win_entry:
            call = win_form(call)    # sh takes the shim's folder from $0 at its last `/`
        return call, env, vals

    def dress(self, st, vals, work):
        """The step's links, foreign and ages: what stands at a path before the call besides its text."""
        for rel, to in (st.get("links") or {}).items():
            at, to = (self.guard_path(subst(x, vals), work, "a seeded link") for x in (rel, to))
            os.makedirs(os.path.dirname(at), exist_ok=True)
            try:
                if WINDOWS and os.path.isdir(to):    # a junction needs no privilege
                    import _winapi
                    _winapi.CreateJunction(os.path.normpath(to), os.path.normpath(at))
                else:
                    os.symlink(to, at)
            except (OSError, NotImplementedError) as x:
                raise NotHere("cannot make a link here: {}".format(x))
        for rel in st.get("foreign") or []:
            f = self.guard_path(subst(rel, vals), work, "a file of another owner")
            if not WINDOWS:
                raise NotHere("a file of another owner: made on Windows only")
            # the Administrators group, which an elevated session may name as an owner
            r = subprocess.run(["icacls", os.path.normpath(f), "/setowner", "*S-1-5-32-544"], capture_output=True, text=True)
            if r.returncode != 0:
                raise NotHere("cannot give a file another owner here: {}".format((r.stdout + r.stderr).strip()[-200:]))
        for rel, s in (st.get("ages") or {}).items():    # seconds before now; below 0: ahead of it
            f = self.guard_path(subst(rel, vals), work, "a dated file")
            os.utime(f, (time.time() - s,) * 2)

    def arrow_shown(self, call, shown):
        """Windows, root-link-arrow (arrow_plan): the case tests the shim's read after `<link> -> `
        only when Git Bash's `ls -ld` (the shell's own usr/bin/ls.exe, the program the shim's
        `ls` finds there) shows <call> -> <shown>, the ` -> ` of the folder's name included; else
        it is NOT RUN with what ls showed, since a link whose target shows no ` -> ` would pass
        whichever way the shim reads it. [I: MSYS's private-use spelling of `>` in a link target
        is not yet seen on the PC]"""
        ls = os.path.join(os.path.dirname(self.entry.shell[0]), "ls.exe")
        if not os.path.isfile(ls):
            raise NotHere("no ls.exe beside the shell {} to check that Git Bash shows the planted link's ' -> '".format(
                self.entry.shell[0]))
        try:
            r = subprocess.run([ls, "-ld", win_form(call)], capture_output=True, timeout=30)
        except (OSError, subprocess.SubprocessError) as x:
            raise HarnessFail("ls -ld under {}: {}".format(ls, x))
        out = r.stdout.decode("utf-8", "replace").rstrip("\r\n")
        if r.returncode != 0 or not out.endswith(" {} -> {}".format(win_form(call), shown)):
            raise NotHere("Git Bash does not show the planted link as '<link> -> {}' (ls -ld exit {}: {!r}), so the "
                          "case would not test the read after '<link> -> '".format(shown, r.returncode, out[-200:]))

    def msys_pids(self):
        """Whether the stub's pids are Git Bash's own: the sh stub under the sh shim on Windows writes
        its `$$`, which names another process, or none, to Windows."""
        return WINDOWS and not self.entry.direct

    def msys_kill(self, sig, pids):
        """The pids (Git Bash's) that `kill <sig>` took, asked of Git Bash: it knows a process by one
        number through an `exec` (the stub's `hang`), which gives it a new Windows process."""
        try:
            r = subprocess.run(self.entry.shell + ["-c", 'for p in $1; do kill $0 "$p" 2>/dev/null && echo "$p"; done; :',
                                                   sig, " ".join(map(str, pids))], capture_output=True, text=True, timeout=30)
        except (OSError, subprocess.SubprocessError) as x:
            raise HarnessFail("kill {} under {}: {}".format(sig, self.entry.shell[0], x))
        if r.returncode != 0:
            raise HarnessFail("kill {} under {}: exit {}, {}".format(sig, self.entry.shell[0], r.returncode, r.stderr.strip()[-200:]))
        return [int(x) for x in r.stdout.split()]

    def running(self, pids):
        """Those of the stub's pids whose process still runs."""
        return self.msys_kill("-0", pids) if self.msys_pids() else [x for x in pids if scenarios.alive(x)]

    def end_pids(self, pids):
        if self.msys_pids():
            self.msys_kill("-KILL", pids)
            return
        for x in pids:
            try:
                os.kill(x, getattr(signal, "SIGKILL", signal.SIGTERM))
            except OSError:
                pass

    def shell_pwd(self, d):
        """Folder d as the sh shim's `pwd -P` gives it under Git Bash (/c/..., or a mount such as
        /tmp/...): the form of its STORE_PLUGIN_ROOT there. Git Bash mounts its /tmp on the TEMP a
        program starts with, so this one gets the step's (step_tmp).
        It is the one MSYS start of the runner that keeps the command line although
        msys_cmdline_safe calls its `-c` word unsafe: the words are the runner's own constant
        (blanks and double quotes only, no backslash, glob, brace, `@` or non-ASCII character)
        and a folder in win_form, which list2cmdline quotes and the runtime reads back as it is;
        it ran on the PC (FX-05). Through start_argv's file every case would depend
        on that route, not only the steps whose own words need it."""
        env = dict(os.environ)
        if getattr(self, "step_tmp", None):
            env.update({"TEMP": self.step_tmp, "TMP": self.step_tmp})
        try:
            r = subprocess.run(self.entry.shell + ["-c", 'cd "$1" && pwd -P', "sh", win_form(d)], env=env,
                               capture_output=True, text=True, timeout=30)
        except (OSError, subprocess.SubprocessError) as x:
            raise HarnessFail("pwd -P under {}: {}".format(self.entry.shell[0], x))
        if r.returncode != 0 or not r.stdout.strip():
            raise HarnessFail("pwd -P under {}: exit {}, {}".format(self.entry.shell[0], r.returncode, r.stderr.strip()[-200:]))
        return r.stdout.rstrip("\r\n")

    def start_argv(self, cmd, own, signalled=False):
        """(the command to start, the argv file to remove after the step or None). The sh shim
        on Windows runs under Git Bash's MSYS sh, whose runtime parses the Windows command line
        again by Cygwin rules (globbing, braces, response files): argv-non-ascii's `q"uote's`
        swallowed the rest of the line. So its words go
        NUL-separated through a file the runtime's shell reads back and execs
        (replay_os.msys_argv, FX-09, as helper-replay's records run) when one of the step's own
        words (own: its argv after substitution) would not pass the command line as it is
        (replay_os.msys_cmdline_safe). The runner's words before them (the shell, the staged
        shim) are left out of that check: list2cmdline quotes a path with a blank and the
        runtime reads a quoted word back as it is, so a temp root with a blank does not move
        every step onto the file. A step whose own words all pass keeps its command line, so a
        step that kills the entry (hook-entry-killed) still kills the shim's own shell; a
        signalled step (signalled) whose words would need the file is a HarnessFail, since its
        signal would meet the file's reader shell, not the shim's. The step's PATH stays as its
        env gives it. The Windows entry (an .exe) and unix keep the command line."""
        if not WINDOWS or self.entry.direct:
            return cmd, None
        import replay_os
        if replay_os.msys_cmdline_safe(own):
            return cmd, None
        if signalled:
            raise HarnessFail("a signalled step's words would need the MSYS argv file ({}), and its signal would "
                              "then meet the file's reader shell, not the shim's: give it words that pass the "
                              "Windows command line as they are".format(
                                  [w for w in own if not replay_os.msys_cmdline_safe([w])][:3]))
        where = os.path.join(self.base, "argv")
        os.makedirs(where, exist_ok=True)
        m = replay_os.msys_argv(cmd, where)
        return m if m is not None else (cmd, None)

    STUB_PID_WAIT_S = 10.0    # at most this long past after_ms for the stub's pid (a loaded host)
    STUB_PID_SETTLE_S = 0.2   # then this long, so the stub is past its start (its signal handlers set)

    def wait_stub_pid(self, env, vals, proc):
        """Before a step's signal: when the step's stub writes its pid (STUB_DO pid:<file>, every
        signalled case) and the file is still empty after after_ms, wait until it is not (at most
        STUB_PID_WAIT_S, while the entry runs), then STUB_PID_SETTLE_S more: the signal is meant to
        meet the helper while it runs, and on a loaded host (the gates share the machine; the
        macOS write sandbox the entry starts in adds its own start) the chain may not have reached
        the stub by after_ms. On an idle host the file is there first and nothing changes."""
        m = re.search(r"(?:^|\s)pid:(\S+)", env.get("STUB_DO") or "")
        if not m:
            return
        pf = subst(m.group(1), vals)
        deadline = time.monotonic() + self.STUB_PID_WAIT_S
        waited = False
        while proc.poll() is None and time.monotonic() < deadline:
            try:
                if os.path.getsize(pf) > 0:
                    break
            except OSError:
                pass
            waited = True
            time.sleep(0.02)
        if waited:
            time.sleep(self.STUB_PID_SETTLE_S)

    def stdin_bytes(self, st, vals):
        if "stdin_hex" in st:
            return bytes.fromhex(st["stdin_hex"])
        if "stdin_repeat" in st:
            r = st["stdin_repeat"]    # {"text": ..., "count": N, "then": a text after them}
            return (subst(r["text"], vals) * r["count"] + subst(r.get("then", ""), vals)).encode("utf-8")
        return subst(st.get("stdin", ""), vals).encode("utf-8")

    # -- one step
    def run_step(self, case, label, st):
        work = os.path.realpath(tempfile.mkdtemp(prefix="c-", dir=self.base))
        # the step's work folder, writable by the entry: pinned while the step runs
        # (isolate.pinned), so a step that swapped it for a link fails every later check in it
        import isolate
        with isolate.pinned(work):
            return self._run_step(case, label, st, work)

    def _run_step(self, case, label, st, work):
        call, env, vals = self.stage(case, st, work, "test-build" in case.get("tags", []))
        argv = [subst(a, vals) for a in st["argv"]]
        stdin = self.stdin_bytes(st, vals)
        exp = st["expect"]
        snaps = {d: snapshot(subst(d, vals)) for d in exp.get("untouched", [])}
        with open(os.path.join(work, ".stdin"), "wb") as f:
            f.write(stdin)
        sig = st.get("signal")
        cmd, argv_file = self.start_argv(self.entry.shell + [call] + argv, argv, signalled=sig is not None)
        try:
            cmd = self.guarded_start(cmd, argv, env, work)
        except HarnessFail:
            if argv_file:
                os.unlink(argv_file)
            raise
        kw = {"cwd": work, "env": env}
        ctrl_c = WINDOWS and sig is not None and sig.get("sig") == "CTRL_C"
        if WINDOWS:
            if ctrl_c:    # CREATE_NEW_CONSOLE, hidden: send() reaches it through that console
                kw["creationflags"] = 0x10
                # a runner started in a process group of its own has Ctrl-C switched off, and hands that on
                __import__("ctypes").windll.kernel32.SetConsoleCtrlHandler(None, False)
                si = subprocess.STARTUPINFO()
                si.dwFlags |= subprocess.STARTF_USESHOWWINDOW
                si.wShowWindow = 0    # SW_HIDE
                kw["startupinfo"] = si
            else:
                kw["creationflags"] = 0x200    # CREATE_NEW_PROCESS_GROUP (Ctrl-Break goes to it)
        else:
            kw["start_new_session"] = True
        mode = st.get("stdout_mode")
        fin = open(os.path.join(work, ".stdin"), "rb")
        fout = open(os.path.join(work, ".stdout"), "wb")
        ferr = open(os.path.join(work, ".stderr"), "wb")
        try:
            if mode == "closed":    # unix only (the case is tagged so): a new session, then fd 1 closed
                kw.pop("start_new_session")
                kw["preexec_fn"] = lambda: (os.setsid(), os.close(1))
            piped = bool(exp.get("stdin_drained"))
            t0 = time.monotonic()
            proc = subprocess.Popen(cmd, stdin=subprocess.PIPE if piped else fin,
                                    stdout=subprocess.PIPE if mode == "first-line" else (None if mode == "closed" else fout),
                                    stderr=ferr, **kw)
            writer = None
            self.drain = None
            if piped:    # stdin through a pipe: a writer that must get every byte in (SEL-2's drain)
                self.drain = "the writer did not finish"

                def write():
                    try:
                        proc.stdin.write(stdin)
                        proc.stdin.close()
                        self.drain = None
                    except (OSError, ValueError) as x:
                        self.drain = "the entry did not read its stdin to the end ({})".format(type(x).__name__)
                        try:
                            proc.stdin.close()
                        except (OSError, ValueError):
                            pass
                writer = threading.Thread(target=write, daemon=True)
                writer.start()
            if mode == "first-line":
                fout.write(proc.stdout.readline())
                proc.stdout.close()
            if sig:
                time.sleep(sig.get("after_ms", 0) / 1000.0)
                self.wait_stub_pid(env, vals, proc)
                why = send(proc, sig["sig"])
                if why:    # the step should run here: the runner's own failure is a FAIL
                    kill_tree(proc)
                    raise HarnessFail(why)
            try:
                rc = proc.wait(timeout=TIMEOUT_S)
            except subprocess.TimeoutExpired:
                reaped = kill_tree(proc)
                return ["timed out after {} s{}".format(TIMEOUT_S, "" if reaped else "; the entry could not be reaped")]
            ms = (time.monotonic() - t0) * 1000
            self.end_wall = time.time()
            if writer is not None:
                writer.join(10)
        finally:
            fin.close()
            fout.close()
            ferr.close()
            if argv_file:
                try:
                    os.unlink(argv_file)
                except OSError:
                    pass
        bad = self.check(exp, work, vals, argv, stdin, rc, ms, proc, t0, snaps)
        if not WINDOWS:
            kill_tree(proc)    # anything left in the entry's process group
        left = self.reap()
        return bad + [left] if left else bad

    def check(self, exp, work, vals, argv, stdin, rc, ms, proc, t0, snaps):
        bad = []
        vals = dict(vals, ENTRY_PID=str(getattr(proc, "pid", None)), RUNNER_PID=str(os.getpid()))
        with open(os.path.join(work, ".stdout"), "rb") as f:
            out = f.read()
        with open(os.path.join(work, ".stderr"), "rb") as f:
            err = f.read()
        out = one_spelling(out, getattr(self, "plugin_forms", ()), vals.get("PLUGIN", ""))
        show = lambda b: b.decode("utf-8", "backslashreplace")[:300]
        if "exit" in exp:
            want = exp["exit"] if isinstance(exp["exit"], list) else [exp["exit"]]
            if rc not in want:
                bad.append("exit {}, want {}".format(rc, " or ".join(map(str, want))))
        if "stdout" in exp and out != subst(exp["stdout"], vals).encode("utf-8", "surrogateescape"):
            bad.append("stdout [{}], want [{}]".format(show(out), subst(exp["stdout"], vals)[:300]))
        if "stdout_hex" in exp and out != bytes.fromhex(exp["stdout_hex"]):
            bad.append("stdout {}, want {}".format(out.hex()[:200], exp["stdout_hex"][:200]))
        if "stdout_re" in exp and not re.search(subst(exp["stdout_re"], vals, rx=True), out.decode("utf-8", "surrogateescape")):
            bad.append("stdout [{}] does not match {}".format(show(out), exp["stdout_re"]))
        if exp.get("stderr_empty") and err:
            bad.append("stderr not empty: [{}]".format(show(err)))
        if "stderr" in exp and err != subst(exp["stderr"], vals).encode("utf-8"):
            bad.append("stderr [{}], want [{}]".format(show(err), exp["stderr"]))
        if "note" in exp:
            np = os.path.join(work, "note")
            have = slurp(np).decode("utf-8").rstrip("\n") if os.path.exists(np) else None
            want = subst(exp["note"], vals) if exp["note"] is not None else None
            if have != want:
                bad.append("note {!r}, want {!r}".format(have, want))
        lo, hi = exp.get("ms_min"), exp.get("ms_max")
        if exp.get("watchdog"):
            # Both bounds count from the record note, which the entry writes just before it starts
            # the helper (SEAM-1), so the entry's own start-up under load does not count; with no
            # note they count from the entry's start.
            t = watchdog_timeout(self.entry.timeouts, exp["watchdog"])
            np = os.path.join(work, "note")
            if os.path.exists(np):
                ms = (self.end_wall - os.stat(np).st_mtime) * 1000
                what = "after the record note"
            else:
                what = "after the entry started"
            for bound, ok, word in (((t - WATCHDOG_EARLY_S) * 1000, lambda b: ms >= b, "least"),
                                    ((t - WATCHDOG_LATE_S) * 1000, lambda b: ms <= b, "most")):
                if not ok(bound):
                    bad.append("ended {:.0f} ms {}, want at {} {:.0f}".format(ms, what, word, bound))
        if lo is not None and ms < lo:
            bad.append("ended after {:.0f} ms, want at least {:.0f}".format(ms, lo))
        if hi is not None and ms > hi:
            bad.append("ended after {:.0f} ms, want at most {:.0f}".format(ms, hi))
        if "stdin_copy" in exp:
            p = subst(exp["stdin_copy"], vals)
            have = slurp(p) if os.path.exists(p) else None
            if have != stdin:
                bad.append("the helper's stdin: {} bytes{}, want the {} bytes sent".format(
                    "no" if have is None else len(have), "" if have is None else " (sha differs)", len(stdin)))
        if exp.get("stdin_drained") and self.drain:
            bad.append(self.drain)
        if "argv_copy" in exp:
            p = subst(exp["argv_copy"], vals)
            have = slurp(p) if os.path.exists(p) else None
            want = argv_bytes(argv)
            if have != want:
                bad.append("the helper's argv {!r}, want {!r}".format(have, want))
        if "pids_gone_ms" in exp:
            pf = os.path.join(work, "pids")
            pids = [int(x) for x in slurp(pf).split()] if os.path.exists(pf) else []
            if not pids:
                bad.append("the stub wrote no pid (STUB_DO pid:$WORK/pids)")
            deadline = t0 + exp["pids_gone_ms"] / 1000.0
            left = self.running(pids)
            while left and time.monotonic() < deadline:
                time.sleep(0.05)
                left = self.running(left)
            if left:
                bad.append("helper processes {} still run {} ms after the start".format(left, exp["pids_gone_ms"]))
                self.end_pids(left)
        if "pids_stay" in exp:    # what a command left running on purpose goes on; the runner ends it
            pf = os.path.join(work, "pids")
            left = self.running([int(x) for x in slurp(pf).split()] if os.path.exists(pf) else [])
            if len(left) != exp["pids_stay"]:
                bad.append("{} of the stub's processes still run after the entry, want {}".format(len(left), exp["pids_stay"]))
            self.end_pids(left)
        if exp.get("group_empty") and not WINDOWS:
            n = pg_count(proc.pid)
            end = time.monotonic() + 1.0
            while n > 0 and time.monotonic() < end:
                time.sleep(0.1)
                n = pg_count(proc.pid)
            if n:
                bad.append("{} processes left in the entry's process group".format(n))
        if "row" in exp:
            p = subst(exp["row"]["file"], vals)
            last = None
            if glob.has_magic(p):    # a glob form: exactly one file matches (a raw capture)
                hits = glob.glob(p)
                if len(hits) != 1:
                    bad.append("{} files match {}, want 1 for the row".format(len(hits), p))
                    p = None
                else:
                    p = hits[0]
            try:
                if p is not None:
                    raw = slurp(p)
                    lines = raw.decode("utf-8").splitlines()
                    last = json.loads(lines[-1])
                    if "lines" in exp["row"] and len(lines) != exp["row"]["lines"]:
                        bad.append("{} holds {} lines, want {}".format(p, len(lines), exp["row"]["lines"]))
                    if exp["row"].get("lf") and (not raw.endswith(b"\n") or b"\r" in raw):
                        bad.append("{} {} (its last bytes: {!r})".format(
                            p, "holds a CR" if b"\r" in raw else "does not end in LF", raw[-20:]))
                    kept = getattr(self, "seeded", {}).get(exp["row"]["file"])
                    if exp["row"].get("keeps") and (kept is None or not raw.startswith(kept)):
                        bad.append("{} does not start with the {} bytes written before the call (its first bytes: {!r})".format(
                            p, len(kept or b""), raw[:60]))
            except (OSError, ValueError, IndexError) as x:
                last = None
                bad.append("no row in {}: {}".format(p, x))
            if last is not None:
                bad += row_problems(last, exp["row"]["fields"], vals, exp["row"].get("exact", False))
        for rel, want in (exp.get("modes") or {}).items():    # unix mode bits (umask 077: MISS-1)
            if WINDOWS:
                break
            p = subst(rel, vals)
            have = "{:04o}".format(os.stat(p).st_mode & 0o7777) if os.path.exists(p) else None
            if have != want:
                bad.append("mode of {}: {}, want {}".format(rel, have or "no such file", want))
        for pat, n in (exp.get("glob_count") or {}).items():
            have = len(glob.glob(subst(pat, vals)))
            if have != n:
                bad.append("{} files match {}, want {}".format(have, pat, n))
        for d, before in snaps.items():
            after = snapshot(subst(d, vals))
            if after != before:
                bad.append("{} changed: {} -> {}".format(d, before, after))
        return bad

    def run_case(self, case):
        why = not_run_reason(case, self.entry)
        self.last_skipped = []    # [(label, why)] of this case, for main()'s counts and WARN lines
        if why:
            self.last_skipped = [("the case", why)]
            return "not-run", [why]
        steps = expand(case, self.entry)
        skipped = []
        reruns = []
        for label, st in steps:
            why = step_not_run(st, self.entry, case)
            if why:
                skipped.append((label, why))
                continue
            try:
                bad = self.run_step(case, label, st)
                if bad and all(timing_only(b) for b in bad):
                    # Only a timing bound missed: run the step again, once after an early end, and
                    # until LATE_RUNS runs while it only ends too late (a loaded machine can delay
                    # the end by a few hundred ms); a late watchdog misses every time.
                    first = bad[0]
                    runs = 1
                    while bad and runs < (LATE_RUNS if all(late_only(b) for b in bad) else 2):
                        bad = self.run_step(case, label, st)
                        runs += 1
                        if not all(timing_only(b) for b in bad):
                            break
                    if bad:
                        bad = bad + ["the first run missed too: " + first]
                    else:
                        reruns.append((label, first))
            except NotHere as x:    # this step cannot run here: the others still count
                skipped.append((label, str(x)))
                continue
            except HarnessFail as x:    # the runner failed where the step should run
                self.last_skipped = skipped
                return "fail", ["{}: the runner: {}".format(label, x)]
            if bad:
                return "fail", ["{}: {}".format(label, bad[0])] + bad[1:]
        ran = len(steps) - len(skipped)
        self.last_skipped = skipped
        lines = ["{}: NOT RUN: {}".format(label, why) for label, why in skipped]
        lines += ["{}: passed on a rerun; the first run: {}".format(label, first) for label, first in reruns]
        if not ran:
            return "not-run", ["every step: " + skipped[0][1]] + lines
        text = "{} step{}".format(ran, "" if ran == 1 else "s")
        if skipped:
            text += ", {} not run: {}".format(len(skipped), "; ".join(sorted({why for _, why in skipped})))
        if reruns:
            text += ", {} rerun after a timing miss: {}".format(
                len(reruns), "; ".join("{}: {}".format(label, first) for label, first in reruns))
        return "pass", [text] + lines


def skip_kind(why):
    """Why a case or a step did not run: `windows` (tagged windows: waits on the Windows route),
    `tag` (tagged sh or unix: not this entry's) or `here` (it should run, but this machine or
    entry lacks what it needs: perl, a symlink, a UTF-8 locale, --windows-routed, ...). Only
    `here` is a skipped acceptance, so it gets a WARN line."""
    if why.startswith(("step tagged windows", "windows:")):
        return "windows"
    if why.startswith(("step tagged ", "sh:", "unix:", JUNCTION_ONLY)):
        return "tag"
    return "here"


def timing_only(problem):
    """A problem line from a timing bound (`watchdog`, `ms_min`, `ms_max`): these, and only these,
    start with `ended `."""
    return problem.startswith("ended ")


def late_only(problem):
    """A timing problem of a step that ended after its upper bound, which load alone can cause."""
    return timing_only(problem) and ", want at most " in problem


def list_cases(cases):
    for path, case in cases:
        print("{}\t{}\t{}\t{}".format(case.get("id"), ",".join(case.get("tags", [])) or "-",
                                       ",".join(case.get("spec", [])), ",".join(case.get("covers", [])) or "-"))


def main(args, root):
    files = list(args.files) or case_files(root)
    try:
        cases = load(files)
    except Malformed as e:
        print("CASE MALFORMED " + str(e))
        return 2
    if not cases:
        print("CASES: no case files")
        return 2
    if getattr(args, "list", False):
        list_cases(cases)
        return 0
    probs, summary = static_check(root, load(case_files(root)) if args.files else cases)
    for p in probs:
        print(p)
    if getattr(args, "check", False) or probs:
        print("CASES CHECK: {} ({}{})".format("FAIL" if probs else "PASS", summary,
                                              "; {} problems".format(len(probs)) if probs else ""))
        return 1 if probs else 0
    try:
        entry = Entry(root, args)
    except Malformed as e:
        print("helper-replay --cases: " + str(e))
        return 2
    r = Runner(root, args, entry)
    counts = {"pass": 0, "fail": 0, "not-run": 0}
    windows_waiting = 0
    cases_here = 0
    steps = {"windows": 0, "tag": 0, "here": 0}    # steps not run in passing cases, by kind
    warns = []
    strict = []
    try:
        for path, case in cases:
            if args.only and not re.search(args.only, case["id"]):
                continue
            try:
                state, lines = r.run_case(case)
            except Malformed as e:
                print("CASE MALFORMED " + str(e))
                return 2
            counts[state] += 1
            kinds = [(label, why, skip_kind(why)) for label, why in getattr(r, "last_skipped", [])]
            warns += ["WARN NOT RUN {} {}: {}".format(case["id"], label, why) for label, why, k in kinds if k == "here"]
            if state == "pass":
                for _, _, k in kinds:
                    steps[k] += 1
            if state == "pass":
                print(safe("PASS {} ({})".format(case["id"], lines[0])))
                if args.verbose:
                    for ln in lines[1:]:
                        print(safe("     " + ln))
            elif state == "not-run":
                print(safe("NOT RUN {}: {}".format(case["id"], lines[0])))
                windows_waiting += lines[0].startswith(("windows:", "every step: step tagged windows"))
                cases_here += any(k == "here" for _, _, k in kinds)
            else:
                print(safe("FAIL {} {}".format(case["id"], lines[0])))
                for ln in lines[1:None if args.verbose else 4]:
                    print(safe("     " + ln))
            if getattr(args, "strict", False):
                for why in strict_problems(state, lines):
                    strict.append(case["id"])
                    print(safe("STRICT {}: not run, and not for a platform tag: {}".format(case["id"], why)))
    finally:
        r.remove()
    # A step or case that should run but could not here is a skipped acceptance: a WARN line
    # each (tools/check X-port repeats them), and the CASES line counts every skipped step
    for w in warns:
        print(safe(w))
    print("CASES: {} ({} pass, {} fail, {} not run{}{}{}{}{}{}; {}; {})".format(
        "PASS" if not counts["fail"] and not strict else "FAIL", counts["pass"], counts["fail"], counts["not-run"],
        ", {} of them windows".format(windows_waiting) if windows_waiting else "",
        ", {} that could not run here".format(cases_here) if cases_here else "",
        "; {} windows steps not run in passing cases".format(steps["windows"]) if steps["windows"] else "",
        "; {} sh, unix or junction steps not run in passing cases".format(steps["tag"]) if steps["tag"] else "",
        "; {} steps not run here in passing cases (WARN)".format(steps["here"]) if steps["here"] else "",
        "; --strict: {} not run for another reason than a platform tag (STRICT lines)".format(len(strict)) if strict else "",
        entry.desc, summary))
    return 1 if counts["fail"] or strict else 0
