"""tools/lib/scenarios.py: the portable scenarios of tools/helper-replay --scenarios (the Windows
items W-LOCK, W-PROC-4, W-PROC-5, W-PATH-6, W-FS-2, W-FS-7). Python 3.9+,
standard library only.

A scenario (tests/scenarios/<id>.json, format in tests/scenarios/README.md) runs helper calls
side by side in a fresh temp root: N parallel callers, callers that repeat, callers killed after
M ms (KILL, TERM, INT or HUP on unix; TerminateProcess on Windows, whatever the signal) or killed
the moment a lock record names them or has a given form, and three stand-in processes the runner
provides itself: a lock holder (takes the lock the way the contract says and writes the owner
record with its own pid), a reader that holds a file open, and a peek that reads a file once
while others hold it. Then it asserts on exit codes, stdout, the final files and the log rows.
The per-call replay cannot show any of this (records flagged `concurrent` are skipped there; a
scenario's `golden` names the golden case steps it stands for, see golden_cover()).

Result lines: `PASS <id> (...)`, `FAIL <id> round <r>: <first failed assertion>` (the rest
indented), `NOT RUN <id>: <reason>` (a scenario written now for another OS, helper or round,
run later; also one whose call a native build answers `<sub>: not yet ported`, exit 70: see
not_ported(); a FAIL when --ported or the run's --round says the build ports <sub>, and
when the run gives neither: see expected_ported(); in a mixed run each call is judged by its own helper: Runner.kind_of()),
`KNOWN RED <id>: <why>` (a scenario its `known_red` says Perl fails on this OS, and it did, every
failure line matching the mark's `fails` patterns; each line follows, indented; a failure the mark
does not name is a FAIL), then `SCENARIOS: PASS|FAIL (...)`. Exit 0, 1 on a FAIL, 2 on a malformed scenario.
Placeholders inside JSON text a helper reads (stdin_text, setup text and lines) are JSON-escaped
(subst_text), and a round fails when a hook logged a payload it could not read (payload_problems).

The stand-in processes are this file run as a script: `scenarios.py --stand-in <json>`.

The home rule (tools/lib/isolate.py; after an earlier incident): a round's $TMP (Round.tmp) is the
one place a scenario may make the runner or a helper call write. Every path the runner writes,
opens or reads for it (a setup mkdir, write or stub and its pidfile, a stand-in's hold lock, open
or peek file) lies in that folder by its text and its real path (Round.guard_path), and the
runner's own writes there go through isolate.open_guarded (no link followed at the last part, the
file opened checked to be the one at its real path there, no hard link to a file outside; a
stand-in opens its lock so too). Every start (a setup run, a caller, a peek) is held to the checks
tools/helper-replay's record replays make (Round.guarded_start, isolate.start_problems): a HOME,
USERPROFILE, XDG_CONFIG_HOME or CLAUDE_CONFIG_DIR outside $TMP (a scenario's or a caller's env
naming a stand-in or a real home), a write root outside it, a value or argv word in a real home
or its .claude or .config (but the runner's own staged plugin, read only), a link out of it. Such
a scenario FAILs with `refused by the home rule` before anything starts. Where the host runs the
helper in the OS write sandbox (macOS: isolate.helper_in_sandbox) every helper call and setup run
starts in it, writable in $TMP alone, and each round ends by killing every process its sandboxes
left (isolate.reap_marked); elsewhere (Linux, Windows: the kit's x-steps on the PC) $TMP's tree is
checked before each start too (every link in it resolves inside it, every folder in it can be
listed, no file there has a name outside it). The runner's own files of a call (its stdin,
stdout and stderr files under io/, an MSYS argv file under argv/) lie beside $TMP in the round's
folder, out of a sandbox's reach, each a fresh name opened with O_EXCL (a link or file put there
first refuses it) and read back through the same handle. The runner kills only processes it can
show it started: a pid a no_children or children_left pidfile names is killed only when its
round's sandbox mark is on it (macOS) or its environment holds the run's mark (Linux); else it is
named and left running (Windows: never killed).
"""
import glob, json, os, re, shutil, signal, socket, subprocess, sys, tempfile, threading, time

sys.dont_write_bytecode = True
WINDOWS = os.name == "nt"
TIMEOUT_S = 60
DEFAULT_SID = "11111111-2222-4333-8444-555555555555"
DEFAULT_CLAUDE_PID = "424242:Tue Oct 21 09:00:00 2026"   # tests/helper/run.pl $DEFAULT_PID
WINDOWS_LOCK_OFFSET = 1 << 62                            # W-LOCK-1

TOP_KEYS = {"id", "note", "covers", "golden", "runs_on", "needs", "round", "sid", "now", "tz", "env",
            "path_prepend", "vars", "stage_overlay", "rounds", "setup", "callers", "expect", "expect_on",
            "report_delay", "known_red", "rule"}
CALLER_KEYS = {"name", "argv", "hold", "open", "peek", "share", "count", "repeat", "start_ms", "after",
               "kill_after_ms", "kill_when", "kill_tree", "signal", "env", "cwd", "stdin_text", "helper", "note"}
HOLD_KEYS = {"lock", "record", "primitive", "release_after_ms"}
EXPECT_KEYS = {"exit", "stderr_empty", "callers", "stdout_count", "files", "rows", "no_children", "children_left",
               "lock_released"}
PER_CALLER_KEYS = {"exit", "stdout", "stdout_re", "stdout_lacks_re", "stdout_line_count", "stdout_has_bytes", "stderr",
                   "stderr_as",
                   "stderr_re", "stderr_empty", "killed", "exit_after_kill", "min_ms", "max_ms", "record_of"}
HEX = re.compile(r"\A(?:[0-9a-f]{2})+\Z")
FILE_KEYS = {"path", "count", "min", "max", "lines", "json_lines", "mode", "contains", "lacks", "empty", "distinct"}
ROW_KEYS = {"file", "ev", "count", "min", "max", "fields", "distinct"}
OS_NAMES = {"unix", "darwin", "linux", "windows"}
NEEDS = {"native", "msys-perl", "console-signals", "stand-in-hold", "account-word"}
SIGNALS = {"KILL", "TERM", "INT", "HUP"}
KILL_WHEN = {"lock_holder", "lock_record", "file_nonempty"}
SHARES = {"rw", "rwd"}    # Windows share modes of a stand-in reader: read+write, read+write+delete
# a case id as run.pl names it, which may hold spaces, commas and parentheses (0.1.11:
# "RF-10 (watch report picks its file name by exclusive create)")
GOLDEN_STEP = re.compile(r"^[A-Za-z0-9](?:[^\n]*[^\s])? step [1-9][0-9]*$")
ROUND = re.compile(r"^(R0a|R0b|R[1-9][0-9]*|RW)(?![A-Za-z0-9])")    # a scenario's round: its first word
DEFAULT_UPTO = "R99"    # no --round: every round but RW runs (RW scenarios wait on the Windows route)
NOT_PORTED_EXIT = 70    # the native helper's answer for a subcommand its build does not port yet
HOME_RULE = "refused by the home rule (tools/lib/isolate.py): "
RUN_MARK = "SCENARIOS_RUN_MARK"    # the run's mark in each call's environment (Round.env, Runner.ours)
NOT_PORTED = re.compile(rb"\A([a-z][a-z0-9-]*): not yet ported\r?\n?\Z")
# The port's slices (the subcommands each one ports) and the round that lands each. A
# run given --round R expects the slices of R and earlier rounds to be ported, so a
# `not yet ported` answer from one of them is a FAIL, not NOT RUN (see expected_ported).
# `measure` is slice B's (`measure --compact`; D adds `measure <handoff>`). The union is every
# subcommand of tests/contract/cli.json plus `hook` (test_scenarios pins that).
SLICES = (
    ("R1", "A", ("ident", "dispatch", "handoff-turn", "handoff-state", "log", "notice", "claim", "prev-copy",
                 "queue-add", "smoke", "usage")),
    ("R2", "B", ("checkpoint", "save-copy", "sweep", "reconcile", "measure")),
    ("R3", "C", ("hook", "status")),
    ("R3", "D", ("begin", "stamp", "evidence", "publish", "locate", "inventory", "heal-check", "verify",
                 "restore-evidence", "stash", "lane", "pin", "receipt", "wait", "project")),
    ("R4", "E", ("watch", "report")),
    # usage moved from F to A when R1 was planned again (2026-12-23: the mod calls it)
    # 0.1.x subcommands merged with 0.1.11, rulings, ledger and handoff with 0.1.22, and auto with 0.1.26 (slice F: R4 until a slice places them)
    ("R4", "F", ("trial-measure", "trial-save", "restart", "settings", "migrate", "prune", "queue", "cache", "risk",
                 "rulings", "ledger", "handoff", "auto")),
)
SUBCOMMANDS = frozenset(s for _, _, subs in SLICES for s in subs)


def round_key(r):
    """Order of the port's rounds: R0a < R0b < R1 < R2 < ... < RW; None for a text with no round."""
    m = ROUND.match(r or "")
    if not m:
        return None
    w = m.group(1)
    return (10 ** 6,) if w == "RW" else (0, 0) if w == "R0a" else (0, 1) if w == "R0b" else (int(w[1:]), 0)


def slice_of(argv):
    """The port's slice (A to E) that ports argv's call, or None for a call that names no
    subcommand of the slices (an unknown or missing one: the dispatcher's usage answer). The
    subcommand (argv[0]) names it, except that slice B ports only `measure --compact` and slice D
    the rest of measure (measure is native only with --compact until slice D)."""
    if not argv:
        return None
    if argv[0] == "measure" and "--compact" not in argv[1:]:
        return "D"
    return next((sl for _, sl, subs in SLICES if argv[0] in subs), None)


def round_slices(r):
    """The slices a build of round r holds: none in R0a and R0b, A from R1, B from R2,
    C and D from R3, E from R4 (and RW)."""
    return {sl for at, sl, _ in SLICES if round_key(at) <= round_key(r)}


def ported_by(r):
    """{subcommand: slice} of the slices a build of round r holds: none in R0a and
    R0b, slice A from R1, B from R2, C and D from R3, E from R4 (and RW)."""
    return {s: sl for at, sl, subs in SLICES if round_key(at) <= round_key(r) for s in subs}


def not_ported(argv, code, out, err):
    """The subcommand a native build said it does not port yet, or None. The native helper answers
    a subcommand with no code yet the way Perl answers a missing cmd/<sub>.pl (main.pl:71-74), with
    its own text: `<sub>: not yet ported` alone on stderr, nothing on stdout, exit 70 (R0b's
    native/src/main.rs). Perl says `not implemented` there, so a Perl run never matches. Only that
    exact answer, for the subcommand the call names, counts: any other exit 70 is a failure. An
    unported `hook` cannot be told this way (it drains stdin and exits 0, as Perl's does). Whether
    the answer makes the scenario NOT RUN or FAIL is expected_ported's call."""
    if code != NOT_PORTED_EXIT or out or not argv:
        return None
    m = NOT_PORTED.match(err or b"")
    return m.group(1).decode() if m and m.group(1).decode() == argv[0] else None



def default_root(plugin, brand, home):
    """The default handoff root a call in the round writes under: the plugin manifest's
    handoff_root default (0.1.2: ~/.local/state/<brand>/handoffs; the calls get no XDG_STATE_HOME),
    `~/` read from the round's HOME, as tests/helper/run.pl reads its $ROOT."""
    d = None
    try:
        with open(os.path.join(plugin, ".claude-plugin", "plugin.json"), encoding="utf-8") as f:
            m = json.load(f)
        uc = m.get("userConfig") if isinstance(m, dict) else None
        hr = uc.get("handoff_root") if isinstance(uc, dict) else None
        d = hr.get("default") if isinstance(hr, dict) else None
    except (OSError, ValueError):
        d = None
    if not isinstance(d, str) or not d:
        d = "~/.local/state/" + brand + "/handoffs"
    if d == "~" or d.startswith("~/"):
        d = home + d[1:]
    return os.path.normpath(d)

class Malformed(Exception):
    pass


# ---------------------------------------------------------------- placeholders

_PH = re.compile(r"\$\{([A-Z][A-Z0-9_]*)(?::0(\d+))?\}|\$([A-Z][A-Z0-9_]*)")


def subst(s, values):
    """$NAME and ${NAME} filled from values (longest name: $SID8 is not $SID + 8); ${K:02} zero
    pads a number to 2 places. Unknown names stay as written."""
    def one(m):
        name = m.group(1) or m.group(3)
        if name not in values:
            return m.group(0)
        v = values[name]
        if m.group(2):
            return "{:0{}d}".format(int(v), int(m.group(2)))
        return str(v)
    return _PH.sub(one, s)


def subst_deep(x, values):
    if isinstance(x, str):
        return subst(x, values)
    if isinstance(x, list):
        return [subst_deep(v, values) for v in x]
    if isinstance(x, dict):
        return {subst(k, values): subst_deep(v, values) for k, v in x.items()}
    return x


def is_json_text(t):
    """Is the text JSON: one JSON value (a hook payload), or JSON lines (every line that is not
    blank one JSON value)? Placeholders inside JSON strings keep it JSON."""
    try:
        json.loads(t)
        return True
    except ValueError:
        pass
    lines = [ln for ln in t.splitlines() if ln.strip()]
    if not lines:
        return False
    try:
        for ln in lines:
            json.loads(ln)
    except ValueError:
        return False
    return True


def subst_text(s, values):
    """subst for a text a helper reads (a caller's or a setup run's stdin_text, a setup file's
    text or lines): inside JSON text (is_json_text) each value goes in JSON-escaped (json.dumps
    without its quotes), so a Windows path's backslashes stay valid JSON, as Claude Code sends a
    Windows hook payload (`"cwd":"C:\\\\Users\\\\..."`); unix paths come out the same either way.
    Any other text gets the values as they are."""
    if not is_json_text(s):
        return subst(s, values)
    return subst(s, {k: json.dumps(str(v), ensure_ascii=False)[1:-1] for k, v in values.items()})


# ---------------------------------------------------------------- loading and shape

def this_os():
    if WINDOWS:
        return "windows"
    return "darwin" if sys.platform == "darwin" else "linux"


def check_shape(sc, path):
    """Raise Malformed for a scenario this runner cannot run as written."""
    def bad(msg):
        raise Malformed("{}: {}".format(os.path.basename(path), msg))
    if not isinstance(sc, dict):
        bad("not a JSON object")
    extra = set(sc) - TOP_KEYS
    if extra:
        bad("unknown keys " + ", ".join(sorted(extra)))
    stem = os.path.splitext(os.path.basename(path))[0]
    if sc.get("id") != stem:
        bad("id {!r} is not the file name {!r}".format(sc.get("id"), stem))
    for k in ("runs_on", "needs", "covers", "path_prepend", "golden"):
        if k in sc and not (isinstance(sc[k], list) and all(isinstance(v, str) for v in sc[k])):
            bad(k + " is a list of strings")
    for g in sc.get("golden", []):
        if not GOLDEN_STEP.match(g):
            bad("golden entry {!r} is not '<case id> step <n>'".format(g))
    if set(sc.get("runs_on", [])) - OS_NAMES:
        bad("runs_on names " + ", ".join(sorted(set(sc["runs_on"]) - OS_NAMES)))
    if set(sc.get("needs", [])) - NEEDS:
        bad("needs names " + ", ".join(sorted(set(sc["needs"]) - NEEDS)))
    if not isinstance(sc.get("rounds", 1), int) or sc.get("rounds", 1) < 1:
        bad("rounds is a positive number")
    if "round" in sc and not (isinstance(sc["round"], str) and round_key(sc["round"])):
        bad("round {!r} does not start with a round of the port (R0a, R0b, R1, R2, ..., RW)".format(sc["round"]))
    for rel in (sc.get("stage_overlay") or {}):
        if rel.startswith("/") or ".." in rel.split("/"):
            bad("stage_overlay path {!r} leaves plugin/".format(rel))
    callers = sc.get("callers")
    if not isinstance(callers, list) or not callers:
        bad("callers is a non-empty list")
    names = set()
    for i, c in enumerate(callers):
        where = "callers[{}]".format(i)
        if not isinstance(c, dict):
            bad(where + " is not an object")
        extra = set(c) - CALLER_KEYS
        if extra:
            bad(where + ": unknown keys " + ", ".join(sorted(extra)))
        kinds = [k for k in ("argv", "hold", "open", "peek") if k in c]
        if len(kinds) != 1:
            bad(where + ": exactly one of argv, hold, open, peek")
        if "share" in c and (kinds[0] != "open" or c["share"] not in SHARES):
            bad(where + ": share is rw or rwd, on an open stand-in")
        if c.get("kill_tree") and kinds[0] != "argv":
            bad(where + ": kill_tree is for a helper call")
        name = c.get("name", "c{}".format(i + 1))
        if name in names:
            bad(where + ": name {!r} used twice".format(name))
        names.add(name)
        if "hold" in c:
            h = c["hold"]
            if not isinstance(h, dict) or "lock" not in h or set(h) - HOLD_KEYS:
                bad(where + ": hold is {lock, record?, primitive?, release_after_ms?}")
            if h.get("primitive", "flock") not in ("flock", "none"):
                bad(where + ": hold primitive is flock or none")
        if kinds[0] != "argv" and (c.get("count", 1) != 1 or c.get("repeat", 1) != 1):
            bad(where + ": a stand-in has no count or repeat")
        if c.get("repeat", 1) != 1 and ("kill_after_ms" in c or "kill_when" in c):
            bad(where + ": a repeating caller is not killed")
        if c.get("signal", "KILL") not in SIGNALS:
            bad(where + ": signal is KILL, TERM, INT or HUP")
        kw = c.get("kill_when")
        if "kill_when" in c and (kinds[0] != "argv" or not isinstance(kw, dict) or len(kw) != 1 or set(kw) - KILL_WHEN
                                 or ("lock_record" in kw and not (isinstance(kw["lock_record"], dict)
                                                                 and set(kw["lock_record"]) == {"file", "impl"}))):
            bad(where + ": kill_when is {lock_holder: <lock file>}, {lock_record: {file, impl}} or "
                "{file_nonempty: <file>} on a helper call")
        if c.get("helper") not in (None, "perl", "native", "msys-perl"):
            bad(where + ": helper is perl, native or msys-perl")
    holders = {c.get("name", "c{}".format(i + 1)) for i, c in enumerate(callers) if "hold" in c}
    for c in callers:
        if "after" in c and c["after"] not in names:
            bad("after names an unknown caller {!r}".format(c["after"]))
    expects = [("expect", sc.get("expect"))]
    eo = sc.get("expect_on", {})
    if not isinstance(eo, dict) or set(eo) - OS_NAMES:
        bad("expect_on is {<os>: <expect>} with os from " + ", ".join(sorted(OS_NAMES)))
    expects += [("expect_on." + k, v) for k, v in sorted(eo.items())]
    for label, ex in expects:
        if not isinstance(ex, dict) or set(ex) - EXPECT_KEYS:
            bad(label + " is an object with keys from " + ", ".join(sorted(EXPECT_KEYS)))
        for k, w in (ex.get("callers") or {}).items():
            if k not in names:
                bad("{}.callers names an unknown caller {!r}".format(label, k))
            if not isinstance(w, dict) or set(w) - PER_CALLER_KEYS:
                bad("{}.callers.{} has keys outside {}".format(label, k, sorted(PER_CALLER_KEYS)))
            if "record_of" in w and w["record_of"] not in holders:
                bad("{}.callers.{}.record_of names no hold stand-in".format(label, k))
            for key in ("stdout", "stderr"):
                if key in w and not isinstance(w[key], str):
                    bad("{}.callers.{}.{} is the whole text, a string".format(label, k, key))
            lc = w.get("stdout_line_count", {})
            if not (isinstance(lc, dict) and all(isinstance(n, int) and not isinstance(n, bool) and n >= 0
                                                 for n in lc.values())):
                bad("{}.callers.{}.stdout_line_count is {{<regex>: n}} with n a count from 0".format(label, k))
            for rx in lc if isinstance(lc, dict) else []:
                try:
                    re.compile(rx)
                except re.error as e:
                    bad("{}.callers.{}.stdout_line_count {!r}: {}".format(label, k, rx, e))
            hb = w.get("stdout_has_bytes", [])
            if not (isinstance(hb, list) and all(isinstance(x, str) and HEX.match(x) for x in hb)):
                bad("{}.callers.{}.stdout_has_bytes is a list of lower-case hex strings".format(label, k))
            if "stderr_as" in w and (w["stderr_as"] == k or not any(c.get("name") == w["stderr_as"] and "argv" in c
                                                                     for c in callers)):
                bad("{}.callers.{}.stderr_as names another helper caller (by its name)".format(label, k))
            if "stderr" in w and w.get("stderr_empty", ex.get("stderr_empty", True)) and w["stderr"] != "":
                bad("{}.callers.{}: set stderr_empty false with a non-empty stderr".format(label, k))
        for f in ex.get("files", []):
            if "path" not in f or set(f) - FILE_KEYS:
                bad("{}.files entry {} has keys outside {}".format(label, f, sorted(FILE_KEYS)))
        for r in ex.get("rows", []):
            if "file" not in r or set(r) - ROW_KEYS:
                bad("{}.rows entry {} has keys outside {}".format(label, r, sorted(ROW_KEYS)))
    kr = sc.get("known_red", {})
    if not (isinstance(kr, dict) and not set(kr) - OS_NAMES and all(
            isinstance(m, dict) and set(m) == {"why", "fails"} and isinstance(m["why"], str) and m["why"]
            and isinstance(m["fails"], list) and m["fails"] and all(isinstance(x, str) and x for x in m["fails"])
            for m in kr.values())):
        bad("known_red is {<os>: {why: <why Perl fails it there>, fails: [<regex of an expected failure line>, ...]}}")
    for o, m in sorted(kr.items()):
        for x in m["fails"]:
            try:
                re.compile(x)
            except re.error as e:
                bad("known_red.{}.fails {!r} is not a regular expression: {}".format(o, x, e))
    rd = sc.get("report_delay")
    if rd is not None and not (isinstance(rd, dict) and set(rd) == {"from_kill", "to_end"}
                               and rd["from_kill"] in names and rd["to_end"] in names):
        bad("report_delay is {from_kill: <caller>, to_end: <caller>}")
    for s in sc.get("setup", []):
        if not isinstance(s, dict) or not ({"mkdir", "write", "stub", "run"} & set(s)):
            bad("setup action {} is not mkdir, write, stub or run".format(s))


def load(paths):
    out = []
    for p in paths:
        try:
            with open(p, encoding="utf-8") as f:
                sc = json.load(f)
        except (OSError, ValueError) as e:
            raise Malformed("{}: {}".format(os.path.basename(p), e))
        check_shape(sc, p)
        out.append((p, sc))
    return out


def helper_kind(helper, kind=None):
    """What the run's helper is, perl or native, or None when unknown: perl (and no --helper) is
    perl, native is native, and a cmd= helper is what --helper-kind says (the runner cannot tell
    `bash.exe <the sh shim>`, which runs Perl, from a native .exe or `node /x/store.js`)."""
    if helper is None or helper == "perl":
        return "perl"
    if helper == "native":
        return "native"
    return kind


def expected_ported(args):
    """{subcommand: why the build must port it}: the ones --ported names, else, given --round R,
    the slices of R and the rounds before it (ported_by). A `not yet ported` answer from one of
    them fails the scenario; from any other it is NOT RUN. With neither option the run has not
    said what the build ports, so every subcommand counts as ported and every such answer FAILs
    (fail-closed: a check run without a round cannot pass on a build that lacks the subcommand it
    checks). The table binds every call that may be native: a call Perl ran (Runner.unported)
    never takes the answer as NOT RUN, and a cmd= helper of no kind is held to the round as a
    native one is (Perl says `not implemented`, so that costs a Perl helper nothing)."""
    named = getattr(args, "ported", None)
    if named is not None:
        return {s: "--ported names it" for s in named}
    r = getattr(args, "round", None)
    if not r:
        return {s: "the run gives no --round or --ported, so every subcommand counts as ported" for s in SUBCOMMANDS}
    return {s: "--round {} holds slice {} (the port's slices)".format(r, sl) for s, sl in ported_by(r).items()}


def not_run_reason(sc, helper, all_os=False, kind=None, upto=None):
    """Why this scenario does not run here, or None. kind is --helper-kind (see helper_kind),
    upto is --round: a scenario written ahead for a later round (its round field) does not run;
    with no --round only the RW ones wait. needs says what the scenario needs, never its round."""
    runs_on = sc.get("runs_on")
    here = this_os()
    if runs_on and not all_os and here not in runs_on and not ("unix" in runs_on and here != "windows"):
        return "runs on {} only{}".format(", ".join(runs_on), " (round {})".format(sc["round"]) if sc.get("round") else "")
    rk = round_key(sc.get("round"))
    if rk and rk > round_key(upto or DEFAULT_UPTO):
        word = ROUND.match(sc["round"]).group(1)
        return "written ahead for round {} (the first round that runs it, its round field); --round {} runs it".format(word, word)
    needs = sc.get("needs", [])
    if "msys-perl" in needs and not WINDOWS:
        return "needs an MSYS Perl (Git Bash on Windows)"
    if "msys-perl" in needs and "native" in needs:
        return ("needs an MSYS Perl and a native helper side by side; the runner has no two-helper "
                "invocation on Windows yet (RW work)")
    if "msys-perl" in needs and helper_kind(helper, kind) != "perl":
        return "needs an MSYS Perl helper (--helper cmd=<bash.exe> <the sh shim> with --helper-kind perl)"
    if "native" in needs and helper_kind(helper, kind) != "native":
        return "needs a native helper (--helper native, or --helper cmd=... with --helper-kind native)"
    if WINDOWS and ("console-signals" in needs or any(c.get("signal") in ("INT", "HUP") for c in sc["callers"])):
        return ("needs a signal the helper can catch (Ctrl-C for INT, Ctrl-Break or close for TERM and HUP, "
                "W-PROC-4); the runner has only TerminateProcess on Windows so far (RW)")
    if WINDOWS and "stand-in-hold" in needs and helper_kind(helper, kind) == "perl":
        # the result was decided by how fast the save ran, not by the helper
        return ("needs a helper that sees the stand-in's hold: Git Bash's MSYS Perl sees neither its LockFileEx "
                "lock (P-W7) nor its Windows pid (S6), so the save takes the lock at once whatever the holder "
                "does, and pass or fail is a race with the holder's kill timer; a native helper runs it here "
                "(--helper-kind native), and so does an MSYS Perl once R1's W-LOCK-4 (b) rule makes it wait on "
                "an impl native-win record (then drop the need)")
    # account-word is Runner.account_word's, after staging and before the run (the runner's own
    # words: account_words); Runner.account_check after each round adds only FAIL lines
    if WINDOWS and sc.get("path_prepend"):
        # env() keeps the system PATH on Windows: a stub the scenario puts on PATH would never run,
        # and the scenario would pass or fail on what the real tool does
        return ("path_prepend: on Windows the runner keeps the system PATH, and no stub of this scenario has "
                "a Windows form yet (a #! script, and a real tool at a unix path; a follow-up)")
    if WINDOWS and (helper is None or not helper.startswith("cmd=")):
        return "on Windows name the entry with --helper cmd=... (bash.exe and the sh shim, or the .exe)"
    return None


# ---------------------------------------------------------------- processes

def lstart_of(pid, tz=None):
    """`ps -o lstart=` of pid in the C locale and the zone tz (the helper's TZ: lstart is local
    time), spaces collapsed (identity.pm's form), or None."""
    if WINDOWS or not shutil.which("ps"):
        return None
    env = dict(os.environ, LC_ALL="C", LANG="C")
    if tz:
        env["TZ"] = tz
    try:
        r = subprocess.run(["ps", "-o", "lstart=", "-p", str(pid)], capture_output=True, text=True,
                           env=env, timeout=10)
    except (OSError, subprocess.TimeoutExpired):
        return None
    return " ".join(r.stdout.split()) or None


def proc_start_of(pid, tz=None):
    """Linux: the start time as the contract says the helper reads it (W-PROC-1:
    /proc/<pid>/stat field 22, clock ticks after boot, plus /proc/stat btime), as local time in
    the zone tz in the form `%a %b %e %H:%M:%S %Y` with double spaces made single; or None. It
    equals `ps -o lstart`, and it is what Perl's identity.pm reads since bfaccb3 (before it, the
    pattern read field 23, vsize: tests/scenarios/README.md, Facts for R0b)."""
    try:
        with open("/proc/{}/stat".format(pid), "rb") as f:
            raw = f.read().decode("ascii", "replace")
        with open("/proc/stat", "rb") as f:
            m = re.search(r"^btime (\d+)", f.read().decode("ascii", "replace"), re.M)
    except OSError:
        return None
    rest = raw[raw.rfind(")") + 2:].split()    # fields from 3 (state) on
    if not m or len(rest) < 20:
        return None
    epoch = int(m.group(1)) + int(rest[19]) // os.sysconf("SC_CLK_TCK")
    old = os.environ.get("TZ")
    try:
        if tz:
            os.environ["TZ"] = tz
            time.tzset()
        s = time.strftime("%a %b %e %H:%M:%S %Y", time.localtime(epoch))
    finally:
        if tz:
            if old is None:
                os.environ.pop("TZ", None)
            else:
                os.environ["TZ"] = old
            time.tzset()
    return s.replace("  ", " ")


def start_time_of(pid, tz=None):
    """The true start time of pid in the helper's form: /proc on Linux, else ps."""
    if sys.platform.startswith("linux") and os.path.exists("/proc/{}/stat".format(pid)):
        return proc_start_of(pid, tz)
    return lstart_of(pid, tz)


def dead_pid():
    """A pid that ran and has ended (a process started and reaped here): no process has it now,
    unless the OS reused it at once."""
    p = subprocess.Popen([sys.executable, "-I", "-B", "-c", "pass"])
    p.wait()
    return p.pid


def host():
    return socket.gethostname() if WINDOWS else os.uname().nodename


def rule_host():
    """$HOSTNAME: the computer name as W-PROC-5's rule names it. On Windows the one line
    hostname.exe prints (%SYSTEMROOT%\\System32\\hostname.exe, the rule's own test); a runner
    error when it fails or prints anything but one ASCII word. Elsewhere host(): uname's node
    name, which the Perl helper reads (identity.pm host)."""
    if not WINDOWS:
        return host()
    exe = os.path.join(os.environ.get("SYSTEMROOT", "C:\\Windows"), "System32", "hostname.exe")
    r = subprocess.run([exe], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=30)
    words = r.stdout.decode("ascii", "replace").split()
    if r.returncode != 0 or len(words) != 1 or "\ufffd" in words[0]:
        raise RuntimeError("{}: exit {}, stdout {!r}, stderr {!r}: not one ASCII word".format(
            exe, r.returncode, r.stdout[:200], r.stderr[:200]))
    return words[0]


ACCOUNT_WORD = re.compile(r"\A[a-z][a-z0-9_-]{3,31}\Z")    # export.pm: the word class, IDENTITY_MIN 4
# a name of hex digits (h and hex: id6's h-form; a -<n> suffix: id6's): the form of every hash,
# nonce, id, sha256 value and install id the export writes
HEX_LIKE = re.compile(r"\Ah?[0-9a-f]+(?:-[0-9]+)?\Z")
# a name of hex digits this long or shorter may sit in one of those values by chance (about 5,000
# hex digits in a report: 8 digits, about 1 in 10^6; 9, about 1 in 10^7), so it is NOT RUN; a
# longer one runs, and a coincidence there is a FAIL, never a hidden leak
HEX_MAX = 8
IDENTITY_MIN = 4                                           # export.pm: a shorter name is not looked for
EXPORT_WORDS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "export_words.txt")
# Windows: the operating system's name and architecture as a helper there may state them (an MSYS
# Perl's POSIX::uname gives MSYS_NT-10.0-<build> and x86_64; Python's platform gives Windows, AMD64)
WINDOWS_OS_WORDS = ("windows", "windows_nt", "msys_nt", "mingw64_nt", "mingw32_nt", "cygwin_nt", "x86_64", "amd64",
                    "arm64", "aarch64", "i686")
_EXPORT_WORDS = None
_WORD_RUN = re.compile(r"[a-z0-9_-]+")
_LETTER = re.compile(r"[a-z]")


def text_runs(text):
    """The words of text a name can be part of, as the export's identity scan finds a name
    (identity_hits: index(lc $data, lc $s)) and the account-word need predicts it: each run of
    a-z, 0-9, _ and - of the case-folded text, cut to start at its first letter (a name the scan
    keeps starts with one: ACCOUNT_WORD), of IDENTITY_MIN characters or more, and not made of hex
    digits (HEX_LIKE: a hash, nonce, sha256 value or install id, which differs from run to run; a
    name of hex digits is HEX_MAX's). A set of words."""
    out = set()
    for run in _WORD_RUN.findall(text.lower()):
        m = _LETTER.search(run)
        if not m:
            continue
        run = run[m.start():]
        if len(run) >= IDENTITY_MIN and not HEX_LIKE.match(run):
            out.add(run)
    return out


def export_words():
    """The runner's own copy of what the report export writes (tools/lib/export_words.txt, written
    from the repo's plugin/helper by tools/lib/export_words.py with a stand-in for every name the
    OS gives, never when its reference export holds one, and pinned by test_scenarios ExportWords): {section: frozenset of lower-case words}, `vocabulary` (the words the export's
    identity scan leaves out, but the brand and the OS name and architecture) and `scenario <id>`
    (the words of that scenario's reference export, the brand as `{brand}`). The account-word need
    reads it, never the staged plugin: the helper under test decides no NOT RUN. A runner error
    (RuntimeError) when the file is missing, has a word outside a section or has no vocabulary."""
    global _EXPORT_WORDS
    if _EXPORT_WORDS is None:
        out, sec = {}, None
        try:
            with open(EXPORT_WORDS, encoding="utf-8") as f:
                for ln in f:
                    ln = ln.strip()
                    if not ln or ln.startswith("#"):
                        continue
                    if ln.startswith("[") and ln.endswith("]"):
                        sec = ln[1:-1]
                        out.setdefault(sec, set())
                    elif sec is None:
                        raise RuntimeError("{}: the word {!r} is in no section".format(EXPORT_WORDS, ln))
                    else:
                        out[sec].add(ln.lower())
        except OSError as e:
            raise RuntimeError("{}: {}".format(EXPORT_WORDS, e))
        if not out.get("vocabulary"):
            raise RuntimeError("{}: no [vocabulary] word".format(EXPORT_WORDS))
        _EXPORT_WORDS = {k: frozenset(v) for k, v in out.items()}
    return _EXPORT_WORDS


def os_words():
    """The operating system's name and architecture, lower-cased, as words the export's manifest
    states (os.name, os.arch) and its vocabulary holds (POSIX::uname's sysname and machine)."""
    if WINDOWS:
        import platform
        return (set(WINDOWS_OS_WORDS) | {platform.machine().lower()}) - {""}
    u = os.uname()
    return {u.sysname.lower(), u.machine.lower()} - {""}


def account_name():
    """$ACCOUNT: the runner's account name as the OS gives it (W-FS-7), lower-cased, since the
    export's identity scan folds case: the user database's name for the runner's uid on unix
    (getpwuid, as the Perl helper reads it), GetUserNameW on Windows (os.getlogin there)."""
    if WINDOWS:
        return os.getlogin().lower()
    import pwd
    return pwd.getpwuid(os.getuid()).pw_name.lower()


def windows_full_name():
    """Windows: the account's display name (GetUserNameExW NameDisplay), on the assumption that an
    MSYS getpwuid puts it in the gecos field the export splits into real-name words; None when it
    cannot be read. [I: not run on Windows; MSYS2 and Cygwin often give a gecos of the form
    U-<DOMAIN>\\<user>,<SID>, the full name only where Windows has one set, so the other names
    here may not be the ones MSYS Perl's identity_list looks for. That cannot hide a leak (the zip
    scan looks for the account name), but it can make a PC NOT RUN for a display-name word the
    export never looks for; a later Windows run records Git Bash Perl's (getpwuid($<))[6] to settle it.]"""
    try:
        import ctypes
        from ctypes import wintypes
        f = ctypes.WinDLL("secur32").GetUserNameExW
        f.argtypes, f.restype = [ctypes.c_int, wintypes.LPWSTR, ctypes.POINTER(wintypes.ULONG)], wintypes.BOOLEAN
        n = wintypes.ULONG(256)
        buf = ctypes.create_unicode_buffer(n.value)
        return buf.value if f(3, buf, ctypes.byref(n)) else None    # 3: NameDisplay
    except (OSError, AttributeError, ValueError):
        return None


def hostname_s():
    """`hostname -s` as the export runs it (watch/export.pm identity_list, through PATH: here the
    system folders, never a scenario's path_prepend), its one line trimmed, or None (unix only; on
    Windows host() stands for it)."""
    if WINDOWS:
        return None
    exe = shutil.which("hostname", path="/usr/bin:/bin:/usr/sbin:/sbin")
    if not exe:
        return None
    try:
        r = subprocess.run([exe, "-s"], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                           timeout=10)
    except (OSError, subprocess.SubprocessError):
        return None
    out = r.stdout.decode("utf-8", "replace").strip()
    return out if r.returncode == 0 and out and "\n" not in out else None


def os_names(env):
    """The names the OS gives that the export's identity scan looks for (watch/export.pm
    identity_list), as the runner reads them itself: (what it is, the name lower-cased) pairs, the
    account name first, each name once. The account name (account_name), the user database's
    real-name words (the gecos split at spaces and commas; on Windows the display name, as an MSYS
    getpwuid is taken to give it: windows_full_name's [I]) and home folder, USER and LOGNAME of env, env's HOME, the host name and its
    short form (host()) and `hostname -s`. A KeyError when the uid has no user-database entry."""
    out = [("the account name", account_name())]
    if WINDOWS:
        full = windows_full_name()
        out += [("a real-name word of the user database", w) for w in re.split(r"[ ,]+", full or "") if w]
    else:
        import pwd
        pw = pwd.getpwuid(os.getuid())
        out += [("a real-name word of the user database", w) for w in re.split(r"[ ,]+", pw.pw_gecos or "") if w]
        out.append(("the user database's home folder", pw.pw_dir))
    out += [("the account name in " + k, env[k]) for k in ("USER", "LOGNAME") if env.get(k)]
    if env.get("HOME"):
        out.append(("the home folder", env["HOME"]))
    h = host()
    out += [("the host name", h), ("the short host name", h.split(".")[0])]
    hs = hostname_s()
    if hs:
        out.append(("the host name of hostname -s", hs))
    seen, res = set(), []
    for what, n in out:
        n = (n or "").lower()
        if n and n not in seen:
            seen.add(n)
            res.append((what, n))
    return res


def kept_names(names, vocab):
    """The names of os_names the export's identity scan keeps (identity_list: 4 bytes or more and
    no word of its own vocabulary, vocab: export_words' [vocabulary], the brand and os_words)."""
    return [(what, n) for what, n in names if len(n.encode("utf-8")) >= IDENTITY_MIN and n not in vocab]


def part_of(name, words):
    """(word, where) for the first word (in sorted order, so a run names the same one each time) of
    words ({word: where}) that holds name as a case-folded substring, as the export's identity
    scan finds a name (identity_hits: index(lc $data, lc $s)); else None. A name with a character
    outside a-z, 0-9, _ and - (a path, a dotted host name) is part of no word (text_runs): the
    runner never predicts it, so a hit of one is a FAIL."""
    hits = sorted(w for w in words if name in w)
    return (hits[0], words[hits[0]]) if hits else None


def account_word_reason(name, words, vocab):
    """Why the `account-word` need is not met for the account name (lower-cased), or None, by the
    runner's own rules alone: words is {word: where} for what the scenario's export writes whatever
    the OS names are (Runner.account_words: its reference export, the OS name and architecture and
    the plugin version) and vocab {word: where} for the words its identity scan leaves out. The
    export carries $ACCOUNT as itself only as a word (export.pm xvalue: any other value becomes
    `other`); its identity scan skips names under 4 bytes (IDENTITY_MIN) and drops a name that is
    one of its vocabulary words (identity_list's !$vocab->{lc $_}: `root`, `main`, `mod`, the brand,
    ...), so with such a name it withholds nothing; and its scan is a case-folded substring search
    (identity_hits), so a name that is part of a word it writes in another file, or a short name of
    hex digits that a hash can hold by chance, makes it withhold that file too or refuse its
    manifest."""
    if not ACCOUNT_WORD.match(name):
        return ("needs an account name the export carries as itself: {!r}, lower-cased, is not a word of 4 to 32 "
                "of a-z, 0-9, _ and - starting with a letter (watch/export.pm's word class and IDENTITY_MIN)".format(name))
    if name in vocab:
        return ("needs an account name the export's identity scan keeps: {!r} is {}, which identity_list leaves "
                "out, so the report would withhold nothing".format(name, vocab[name]))
    if HEX_LIKE.match(name) and len(name) <= HEX_MAX:
        return ("needs an account name no hash the export writes can hold by chance: {!r} is made of hex digits and "
                "{} or fewer long, and the identity scan is a case-folded substring search (identity_hits)".format(
                    name, HEX_MAX))
    hit = part_of(name, words)
    if hit:
        return ("needs an account name that is part of no word the export writes whatever the OS names are: {!r} is "
                "part of {!r} ({}), and the identity scan is a case-folded substring search (identity_hits), so the "
                "report would withhold that file too or refuse its manifest".format(name, hit[0], hit[1]))
    return None


def other_name_reason(what, name, words):
    """account_word_reason's part for another name the OS gives (os_names, kept_names): NOT RUN
    when it is a short name of hex digits or part of a word in words, naming what the name is and
    the word, never the name (the kit's logs leave the PC); else None. Such a name in the account's
    own rows file only is no matter: that file is withheld anyway."""
    if HEX_LIKE.match(name) and len(name) <= HEX_MAX:
        return ("needs names the OS gives that no hash the export writes can hold by chance: {} is made of hex digits "
                "and {} or fewer long, and the identity scan is a case-folded substring search (identity_hits)".format(
                    what, HEX_MAX))
    hit = part_of(name, words)
    if hit:
        return ("needs names the OS gives that are part of no word the export writes whatever they are: {} is part "
                "of {!r} ({}), and the identity scan is a case-folded substring search (identity_hits), so the report "
                "would withhold that file too or refuse its manifest".format(what, hit[0], hit[1]))
    return None


# a `report` call's line naming its zip (watch/export.pm cli: 'REPORT <path> <size>', a dry run's
# with its note)
REPORT_LINE = re.compile(r"^REPORT (.+) [0-9]+(?:\.[0-9])? (?:B|KB|MB)( \(dry run: nothing written\))?\r?$", re.M)


def mount_note(msys):
    """What a helper's MSYS mount table gave local_path, for a line about a path it mapped outside
    the round's folder: on Windows `; mount.exe: <why>` when mount.exe did not answer, else
    the table's size, or that no table was read (not an MSYS helper, or no cygpath.exe beside it);
    elsewhere nothing."""
    if msys is None:
        return "; no MSYS mount table read for this helper" if WINDOWS else ""
    n = len(msys.mounts())
    if msys.mounts_failed:
        return "; mount.exe: " + msys.mounts_failed
    return "; the mount table has {} entr{}".format(n, "y" if n == 1 else "ies")


def local_path(p, msys=None):
    """A path a helper printed as this OS's path. On Windows a POSIX path an MSYS helper printed
    is mapped by its runtime's mount table (msys: that helper's replay_os.MsysPaths, whose
    mounts() reads Git's mount.exe once): `/tmp/...` under Git's usertemp /tmp mount (the temp
    folder; w-fs-7-devices printed its zip so), `/` under the Git root, `/c/...`
    under the drive. Without msys, or when the table maps nothing, the cygdrive form `/c/...` is
    read as C:/... and any other text is kept."""
    if WINDOWS:
        import replay_os    # here, not at the top: the stand-in runs this file under -I, without its folder on sys.path
        w = msys.windows_path(p) if msys is not None else None
        return w or replay_os.msys_windows_path(p, []) or p
    return p


def report_zip_hits(zips, names):
    """The runner's own scan of report zips after a round: zips is [(path, how to name it)], names
    kept_names; (zip, where, what) for each name found, case-folded, by the identity scan's own
    rule, in what leaves the machine with the file the user attaches: the zip's own file name
    (`its file name`; the zip is then shown by its folder alone, never the name), its end-record
    comment (`its comment`), and of each member its name and bytes (the member's name), its
    comment and its extra fields, the central directory's and the local header's (`<member>'s
    comment`, `<member>'s extra field`); and (zip, None, why) for a zip it cannot read. A member
    holding one is a file the export's identity scan should have withheld (it looks for the same
    names in the same bytes); the rest is metadata the export writes itself."""
    import struct, zipfile
    out = []
    for z, label in zips:
        base = os.path.basename(z).lower()
        held = [what for what, n in names if n in base]
        if held:
            label = label.rsplit("/", 1)[0] + "/(a zip whose file name holds {})".format(held[0])
        out += [(label, "its file name", what) for what in held]
        try:
            with zipfile.ZipFile(z) as zf, open(z, "rb") as raw:
                parts = [("its comment", zf.comment)]
                for info in zf.infolist():
                    parts.append((info.filename, (info.filename + "\n").encode("utf-8") + zf.read(info)))
                    raw.seek(info.header_offset)
                    head = raw.read(30)
                    local = b""
                    if len(head) == 30 and head[:4] == b"PK\x03\x04":
                        n, m = struct.unpack("<HH", head[26:30])
                        raw.seek(info.header_offset + 30 + n)
                        local = raw.read(m)
                    parts += [(info.filename + "'s comment", info.comment),
                              (info.filename + "'s extra field", info.extra + b"\n" + local)]
                for where, data in parts:
                    low = data.decode("utf-8", "replace").lower()
                    for what, n in names:
                        if n in low:
                            out.append((label, where, what))
        except OSError as e:
            out.append((label, None, e.strerror or type(e).__name__))
        except (zipfile.BadZipFile, ValueError, RuntimeError) as e:
            out.append((label, None, str(e)[:200]))
    return out


_K32 = None


def k32():
    """kernel32 with argtypes and restype declared for the calls used here (Windows only; a
    HANDLE is pointer-sized, so undeclared calls would cut it to 32 bits)."""
    global _K32
    if _K32 is None:
        import ctypes
        from ctypes import wintypes as w
        k = ctypes.WinDLL("kernel32", use_last_error=True)
        k.OpenProcess.argtypes, k.OpenProcess.restype = [w.DWORD, w.BOOL, w.DWORD], w.HANDLE
        k.GetExitCodeProcess.argtypes, k.GetExitCodeProcess.restype = [w.HANDLE, ctypes.POINTER(w.DWORD)], w.BOOL
        k.CloseHandle.argtypes, k.CloseHandle.restype = [w.HANDLE], w.BOOL
        k.CreateFileW.argtypes = [w.LPCWSTR, w.DWORD, w.DWORD, ctypes.c_void_p, w.DWORD, w.DWORD, w.HANDLE]
        k.CreateFileW.restype = w.HANDLE
        k.LockFileEx.argtypes = [w.HANDLE, w.DWORD, w.DWORD, w.DWORD, w.DWORD, ctypes.c_void_p]
        k.LockFileEx.restype = w.BOOL
        k.UnlockFileEx.argtypes = [w.HANDLE, w.DWORD, w.DWORD, w.DWORD, ctypes.c_void_p]
        k.UnlockFileEx.restype = w.BOOL
        _K32 = k
    return _K32


def win_open(path, write, share):
    """Windows: CreateFileW with the share flags named (r, w, d: FILE_SHARE_READ, _WRITE,
    _DELETE), opened for read (and write), created if write; a C runtime fd over the handle."""
    import ctypes, msvcrt
    flags = (0x1 if "r" in share else 0) | (0x2 if "w" in share else 0) | (0x4 if "d" in share else 0)
    access = 0x80000000 | (0x40000000 if write else 0)    # GENERIC_READ, GENERIC_WRITE
    h = k32().CreateFileW(path, access, flags, None, 4 if write else 3, 0x80, None)   # OPEN_ALWAYS / OPEN_EXISTING
    if h in (None, ctypes.c_void_p(-1).value):
        raise OSError("CreateFileW {}: error {}".format(path, ctypes.get_last_error()))
    return msvcrt.open_osfhandle(h, os.O_RDWR if write else os.O_RDONLY)


def alive(pid):
    """Does pid run (a zombie does not count)? On Windows (W-PROC-3) access denied counts as
    alive, as EPERM does on unix; only a pid with no process (or one that has exited) is dead."""
    if WINDOWS:
        import ctypes
        from ctypes import wintypes
        k = k32()
        h = k.OpenProcess(0x1000, False, pid)    # PROCESS_QUERY_LIMITED_INFORMATION
        if not h:
            return ctypes.get_last_error() == 5    # ERROR_ACCESS_DENIED: it runs; 87: no such pid
        code = wintypes.DWORD()
        ok = k.GetExitCodeProcess(h, ctypes.byref(code))
        k.CloseHandle(h)
        return not ok or code.value == 259    # STILL_ACTIVE; a failed query counts as alive
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    except PermissionError:
        return True
    try:
        r = subprocess.run(["ps", "-o", "stat=", "-p", str(pid)], capture_output=True, text=True, timeout=10)
        return not r.stdout.strip().startswith("Z") and r.stdout.strip() != ""
    except (OSError, subprocess.TimeoutExpired):
        return True


def _taskkill_tree(proc):
    try:
        subprocess.run(["taskkill", "/F", "/T", "/PID", str(proc.pid)], capture_output=True, timeout=30)
    except (OSError, subprocess.SubprocessError):
        pass
    try:
        proc.kill()
    except OSError:
        pass


def send(proc, sig, tree=False, watch=None):
    """KILL, TERM, INT or HUP on unix (tree: to the call's own process group); TerminateProcess
    on Windows, which has none of them (tree: the process and every process below it, for an
    entry such as bash.exe and the shim that starts another process, in this process and leaves
    first, so the kill lands within milliseconds: watch.end(), the replay_os.TreeWatch that
    kill_when kept listing while it polled, else replay_os.terminate_tree). `taskkill /F /T`
    runs only when that cannot be done: the processes cannot be listed, the root was not ended,
    or the in-process code raised anything at all (its ctypes calls have run on no PC yet, and an
    error out of here would end kill_when's thread and leave the call unkilled); its start-up
    outlasts an MSYS Perl's lock hold. Returns how many processes an
    in-process tree kill ended, -1 when taskkill ran instead, else None."""
    if proc.poll() is not None:
        return None
    try:
        if WINDOWS:
            if tree:
                try:
                    if watch is not None:
                        n = watch.end()
                    else:
                        import replay_os
                        n = replay_os.terminate_tree(proc.pid)
                except Exception:
                    n = None
                if n is None or (n == 0 and proc.poll() is None):
                    _taskkill_tree(proc)
                    return -1
                return n
            proc.kill()
            return None
        num = {"KILL": signal.SIGKILL, "TERM": signal.SIGTERM, "INT": signal.SIGINT, "HUP": signal.SIGHUP}[sig]
        if tree:
            os.killpg(proc.pid, num)
        else:
            proc.send_signal(num)
    except (OSError, subprocess.SubprocessError):
        pass
    return None


def _lock_fd(fd, primitive):
    """The lock the contract names (W-LOCK-1): flock(LOCK_EX) on unix, LockFileEx on one
    byte at 2^62 on Windows; polled every 10 ms. Returns the unlock function (None: no lock)."""
    if primitive == "none":
        return None
    if WINDOWS:
        import ctypes, ctypes.wintypes, msvcrt

        class OVERLAPPED(ctypes.Structure):
            _fields_ = [("Internal", ctypes.c_void_p), ("InternalHigh", ctypes.c_void_p),
                        ("Offset", ctypes.wintypes.DWORD), ("OffsetHigh", ctypes.wintypes.DWORD),
                        ("hEvent", ctypes.wintypes.HANDLE)]
        ov = OVERLAPPED()
        ov.Offset, ov.OffsetHigh = WINDOWS_LOCK_OFFSET & 0xFFFFFFFF, WINDOWS_LOCK_OFFSET >> 32
        h = msvcrt.get_osfhandle(fd)
        # LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY, polled
        while not k32().LockFileEx(h, 0x2 | 0x1, 0, 1, 0, ctypes.byref(ov)):
            time.sleep(0.01)
        return lambda: k32().UnlockFileEx(h, 0, 1, 0, ctypes.byref(ov))
    import fcntl
    while True:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return lambda: fcntl.flock(fd, fcntl.LOCK_UN)
        except BlockingIOError:
            time.sleep(0.01)


def stand_in(spec):
    """The stand-in process: `hold` a lock (lock it, write the owner record with this process's
    pid, start time and host, say READY, then wait to be killed; with release_after_ms, unlock
    after that long but keep the record and keep running), `open` a file for reading and keep it
    open (Windows: with the share flags `share` names), or `peek`: read a file once (Windows:
    with read, write and delete sharing), print its bytes and end. Prints READY once in place
    (not peek)."""
    # the runner held every path here to the home rule before the start (Round.guard_path); the
    # lock a hold writes is opened through isolate (this file runs under -I: its folder is not on
    # sys.path), so a link or hard link swapped in since then is refused, not written through
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import isolate
    if "peek" in spec:
        if WINDOWS:
            fd = win_open(spec["peek"], False, "rwd")
            with os.fdopen(fd, "rb") as f:
                data = f.read()
        else:
            with open(spec["peek"], "rb") as f:
                data = f.read()
        sys.stdout.buffer.write(data)
        sys.stdout.flush()
        return
    if "open" in spec:
        if WINDOWS:
            f = os.fdopen(win_open(spec["open"], False, spec.get("share", "rw")), "rb")
        else:
            f = open(spec["open"], "rb")
        print("READY", flush=True)
        while True:
            time.sleep(3600)
        f.close()
    h = spec["hold"]
    path = h["lock"]
    base = [spec["base"]]
    if spec.get("base_pin"):    # $TMP as the runner pinned it: a swap since then is refused
        isolate.pin_root(spec["base"], known=spec["base_pin"])
    if WINDOWS:
        why = isolate.path_problems(path, base, "a stand-in's lock")
        if why:
            raise SystemExit(HOME_RULE + "; ".join(why))
        os.makedirs(os.path.dirname(path), exist_ok=True)
        fd = win_open(path, True, "rwd")    # W-LOCK-1: read, write and delete sharing
        why = isolate.opened_problems(fd, path, base, "a stand-in's lock")
        if why:
            os.close(fd)
            raise SystemExit(HOME_RULE + "; ".join(why))
    else:
        try:    # opened for reading and writing, not truncated until the lock is held
            fd = isolate.open_guarded(path, base, "a stand-in's lock", rw=True, truncate=False)
        except isolate.IsolationError as e:
            raise SystemExit(HOME_RULE + str(e))
    unlock = _lock_fd(fd, h.get("primitive", "flock"))
    rec = {"sid": None, "actor": "main", "pid": os.getpid(), "pid_lstart": start_time_of(os.getpid(), spec.get("tz")),
           "host": host(), "ts": time.strftime("%Y-%m-%dT%H:%M:%S+00:00", time.gmtime())}
    if h.get("record") is False:
        data = b""    # the lock alone, no owner record
    else:
        if WINDOWS and h.get("primitive", "flock") == "flock":
            rec["impl"] = "native-win"    # it locks as a native helper does, so it writes as one (W-LOCK-4 b)
        rec.update(h.get("record") or {})
        if rec.get("impl", "") is None:
            del rec["impl"]    # "impl": null in the record: none
        if isinstance(rec.get("pid"), str) and rec["pid"].isdigit():
            rec["pid"] = int(rec["pid"])    # a placeholder ($DEAD_PID) filled as text
        data = (json.dumps(rec, sort_keys=True, separators=(",", ":")) + "\n").encode()
    os.lseek(fd, 0, 0)
    os.ftruncate(fd, 0)
    os.write(fd, data)
    print("READY", flush=True)
    if h.get("release_after_ms") is not None:
        time.sleep(h["release_after_ms"] / 1000)
        if unlock:
            unlock()
        print("RELEASED", flush=True)
    while True:
        time.sleep(3600)


# ---------------------------------------------------------------- one round

class Call:
    """One helper call or stand-in of a round, with what happened to it."""

    def __init__(self, caller, name, k, n):
        self.caller, self.name, self.k, self.n = caller, name, k, n
        self.proc = None
        self.results = []         # [(exit, stdout, stderr)] per repeat; exit "killed:<sig>"
        self.killed = None        # the signal it was killed with
        self.killed_at = None     # time.time() of the kill
        self.ended_at = None      # time.time() when its last repeat ended
        self.kill_caught = None   # kill_when: True caught in the lock, False missed
        self.kill_miss = None     # kill_when missed: "unseen" (no matching record while it ran) or "late"
        self.kill_ms = None       # kill_when: ms from the matching read until the kill had gone out
        self.kill_procs = None    # how many processes a Windows tree kill ended (send), else None
        self.helper = None        # the helper the call runs (Round.helper_of), once it started
        self.not_ported = None    # the subcommand a native build answered `not yet ported` for
        self.lost = None          # why the build must port it (Runner.must_port), or None: NOT RUN
        self.started = threading.Event()
        self.done = threading.Event()
        self.error = None


class Round:
    def __init__(self, runner, sc, path, plugin):
        self.r, self.sc, self.path, self.plugin = runner, sc, path, plugin
        self.base = os.path.realpath(tempfile.mkdtemp(prefix="scen-"))
        runner.track(self.base)
        # $TMP, the one folder the round's calls may write (the module's note); the runner's own
        # files of each call lie beside it (io/, argv/), made now, before any call runs
        self.tmp = os.path.join(self.base, "t")
        os.makedirs(os.path.join(self.tmp, "home"))
        os.makedirs(os.path.join(self.tmp, "tmpdir"))
        os.makedirs(os.path.join(self.base, "io"))
        # the round's folder and $TMP pinned (isolate.pin_root): a check of a path in either refuses
        # once it is no longer the folder made here (a setup run that swapped $TMP for a link)
        import isolate
        isolate.pin_root(self.base)
        isolate.pin_root(self.tmp)
        sid = sc.get("sid", DEFAULT_SID)
        home = os.path.join(self.tmp, "home")
        root = default_root(plugin, runner.brand, home)
        self.values = {"TMP": self.tmp, "HOME": home, "ROOT": root, "WATCH": os.path.join(root, ".watch"),
                       "SID": sid, "SID8": sid[:8], "HOST": host(), "PLUGIN": plugin, "BRAND": runner.brand,
                       "STORE": os.path.join(plugin, "scripts", runner.brand + "-store")}
        if "$DEAD_PID" in json.dumps(sc):
            self.values["DEAD_PID"] = dead_pid()
        if "$HOSTNAME" in json.dumps(sc):
            self.values["HOSTNAME"] = rule_host()
        if "$ACCOUNT" in json.dumps(sc):
            self.values["ACCOUNT"] = account_name()
        for k, v in (sc.get("vars") or {}).items():
            if isinstance(v, dict) and set(v) == {"repeat", "times"}:
                self.values[k] = v["repeat"] * v["times"]
            else:
                self.values[k] = subst(str(v), self.values)
        self.calls = []
        self.stand_ins = []

    # ---- environment

    def env(self, caller, values, helper):
        sc = self.sc
        if WINDOWS:
            # what every Windows process inherits that the entries read: PROCESSOR_ARCHITECTURE and
            # PROCESSOR_ARCHITEW6432 give the sh shim's target under Git Bash (TGT-1)
            e = {k: os.environ[k] for k in ("SYSTEMROOT", "COMSPEC", "PATHEXT", "WINDIR", "PATH", "PROCESSOR_ARCHITECTURE",
                                            "PROCESSOR_ARCHITEW6432") if k in os.environ}
        else:
            pre = [subst(p, values) for p in sc.get("path_prepend", [])]
            e = {"PATH": ":".join(pre + ["/usr/bin", "/bin", "/usr/sbin", "/sbin"])}
        e.update({"HOME": values["HOME"], "TMPDIR": os.path.join(self.tmp, "tmpdir"), "TZ": sc.get("tz", "UTC"),
                  "STORE_TEST_MODE": "1", "STORE_TEST_CLAUDE_PID": DEFAULT_CLAUDE_PID})
        if sc.get("now"):
            e["STORE_TEST_NOW"] = sc["now"]
        # the run's mark in every call's environment, which its children inherit: on Linux the
        # one sign (/proc/<pid>/environ) that a pid a pidfile names is one this run started
        # (Runner.ours); set before the scenario's env, which may not drop it (below)
        e[RUN_MARK] = self.r.token
        if helper in ("perl", "native"):
            e["STORE_HELPER"] = helper
        for src in (sc.get("env") or {}, caller.get("env") or {}):
            for k, v in src.items():
                if v is None:
                    e.pop(k, None)
                else:
                    e[k] = subst(v, values)
        e[RUN_MARK] = self.r.token
        # a cmd= helper's STORE_PLUGIN_ROOT (the staged plugin, as the sh shim exports it to a
        # native helper); on Windows TEMP, TMP and USERPROFILE (tools/lib/replay_os.py)
        import replay_os    # here, not at the top: the stand-in runs this file under -I, without its folder on sys.path
        return replay_os.helper_env(e, helper, self.plugin, WINDOWS)

    def command(self, helper, values):
        if helper and helper.startswith("cmd="):
            return [subst(w, values) for w in helper[4:].split(" ") if w]
        return [values["STORE"]]

    # ---- the home rule (the module's note)

    def guard_path(self, p, what):
        """p, once it lies in $TMP by its text and its real path (isolate.path_problems: no link
        out on the way, no hard link to a file outside, no real home or its config)."""
        import isolate
        why = isolate.path_problems(p, [self.tmp], what)
        if why:
            raise RuntimeError(HOME_RULE + "; ".join(why))
        return p

    def open_guarded(self, p, what, mode=0o600):
        """A raw fd to write p in $TMP from the start (isolate.open_guarded: the home rule before
        and after its folders are made, no link followed at the last part, the file opened the
        one at its real path there, no hard link to a file outside), mode set on it."""
        import isolate
        try:
            fd = isolate.open_guarded(p, [self.tmp], what, mode=mode)
        except isolate.IsolationError as e:
            raise RuntimeError(HOME_RULE + str(e))
        try:
            if hasattr(os, "fchmod"):
                os.fchmod(fd, mode)
            else:
                os.chmod(p, mode)
        except BaseException:
            os.close(fd)
            raise
        return fd

    def io_file(self, name, data=None):
        """A fresh file of the runner's own for one call (its stdin, stdout or stderr) under the
        round's io/, beside $TMP and out of a sandbox's reach: O_EXCL (anything put at that name
        first refuses it), no link followed, opened for reading too so the runner reads it back
        through the same handle. data: written, then the handle rewound (a call's stdin)."""
        import isolate
        p = os.path.join(self.base, "io", name)
        try:
            fd = isolate.open_guarded(p, [self.base], "a call's io file", new=True, rw=True)
        except isolate.IsolationError as e:
            raise RuntimeError(HOME_RULE + str(e))
        except FileExistsError:
            raise RuntimeError(HOME_RULE + "a call's io file {} was there before the runner made it "
                               "(a link or file a child put there is never written through)".format(p))
        if data:
            os.write(fd, data)
            os.lseek(fd, 0, 0)
        return fd

    @staticmethod
    def read_back(fd):
        """What a call wrote to an io_file, read through the runner's own handle, then closed."""
        try:
            os.lseek(fd, 0, 0)
            chunks = []
            while True:
                b = os.read(fd, 1 << 20)
                if not b:
                    return b"".join(chunks)
                chunks.append(b)
        finally:
            os.close(fd)

    def guarded_start(self, argv, own, env, cwd, helper=True):
        """argv to start, once the start passes isolate.start_problems with $TMP as the one
        allowed place (env: the call's environment, PATH without a folder whose claude is no stub;
        own: the scenario's own argv words, not the runner's program words; the runner's staged
        plugin read only), wrapped in the OS write sandbox, writable in $TMP alone, where the host
        runs the helper in one (a helper call or setup run: helper); elsewhere $TMP's tree is
        checked too (outside)."""
        import isolate
        if env.get("PATH"):
            env["PATH"] = isolate.drop_real_claude_dirs(env["PATH"], [self.tmp])
        sandbox = helper and self.r.sandbox
        why = isolate.start_problems(env, own, [self.tmp], cwd, readonly=self.readonly(), outside=not sandbox)
        if why:
            raise RuntimeError(HOME_RULE + "; ".join(why))
        return isolate.sandboxed(argv, [self.tmp], mark=self.r.sandbox_mark(), helper=True) if sandbox else argv

    def readonly(self):
        """The runner's own trees a call's values may name wherever they lie (a TMPDIR or kit
        folder in a home: windows-kit's Mac dry run): the staged plugin's folder (a cmd= helper's
        STORE_PLUGIN_ROOT), read, never a write root."""
        return [os.path.dirname(self.plugin)]

    def start_argv(self, helper, argv, own, killed=False):
        """(the argv to start, the argv file to remove after the call or None). When the program
        the call starts is an MSYS one (replay_os.msys_helper, as helper-replay decides: Git
        Bash's bash.exe or sh.exe, or any program beside msys-2.0.dll, whatever --helper-kind
        says, so a native helper behind an MSYS sh entry is covered too), its argv goes past the
        Windows command line, which the MSYS runtime would parse again by Cygwin rules (globbing,
        braces, response files: S3): NUL-separated in a file under the
        round's folder that the runtime's bash reads back and execs (replay_os.msys_argv, FX-09,
        as helper-replay's records run), when one of the call's own words (own: the scenario's
        argv after substitution) would not pass the command line as it is
        (replay_os.msys_cmdline_safe). The runner's own words before them (the program, the
        staged $STORE) are left out of that check: list2cmdline quotes a path with a blank, and
        the runtime reads a quoted word back as it is. A call whose words all pass keeps its
        command line, so the processes a kill meets stay as they were; a call the scenario kills
        (killed: kill_after_ms or kill_when) whose words would need the file is a runner error,
        not a silent change of the process a kill meets (the reader bash above the helper). The
        PATH stays as the call's env gives it."""
        import replay_os
        if not replay_os.msys_helper(helper, WINDOWS):
            return argv, None
        if replay_os.msys_cmdline_safe(own):
            return argv, None
        if killed:
            raise RuntimeError("a killed caller's words would need the MSYS argv file ({}), which puts the "
                               "file's reader bash where the kill lands: give it words that pass the Windows "
                               "command line as they are".format(
                                   [w for w in own if not replay_os.msys_cmdline_safe([w])][:3]))
        where = os.path.join(self.base, "argv")
        os.makedirs(where, exist_ok=True)
        m = replay_os.msys_argv(argv, where)
        return m if m is not None else (argv, None)

    # ---- setup

    def setup(self):
        for s in self.sc.get("setup", []):
            v = self.values
            if "mkdir" in s:
                os.makedirs(self.guard_path(subst(s["mkdir"], v), "a setup mkdir"), exist_ok=True)
            elif "write" in s:
                p = subst(s["write"], v)
                if "json" in s:
                    data = (json.dumps(subst_deep(s["json"], v), ensure_ascii=False) + "\n").encode()
                elif "lines" in s:
                    data = "".join(subst_text(x, v) + "\n" for x in s["lines"]).encode()
                else:
                    data = subst_text(s.get("text", ""), v).encode()
                fd = self.open_guarded(p, "a setup write", int(s.get("mode", "0600"), 8))
                with os.fdopen(fd, "wb") as f:
                    f.write(data)
            elif "stub" in s:
                self.stub(s)
            elif "run" in s:
                helper = self.r.helper
                run_own = [subst(a, v) for a in s["run"]]
                argv, argv_file = self.start_argv(helper, self.command(helper, v) + run_own, run_own)
                env = self.env({}, v, helper)
                try:
                    argv = self.guarded_start(argv, run_own, env, self.tmp)
                    r = subprocess.run(argv, input=subst_text(s.get("stdin_text", ""), v).encode(), capture_output=True,
                                       env=env, cwd=self.tmp, timeout=TIMEOUT_S)
                finally:
                    if argv_file:
                        os.unlink(argv_file)
                run_argv = [subst(a, v) for a in s["run"]]
                sub = self.r.unported(run_argv, r.returncode, r.stdout, r.stderr, helper)
                why = self.r.must_port(run_argv) if sub else None
                if why:
                    raise LostSubcommand("setup run {}: {}".format(s["run"], self.r.lost(sub, why)))
                if sub:
                    raise NotPorted(sub)
                if "exit" in s and r.returncode != s["exit"]:
                    raise RuntimeError("setup run {}: exit {}, want {}".format(s["run"], r.returncode, s["exit"]))

    def stub(self, s):
        """An executable stand-in for a child the helper runs (git, a queue command): `sleeper`
        appends its pid to pidfile, then sleeps `seconds` in the same process."""
        if WINDOWS:
            raise NotOnThisOS("a sleeper stub for Windows is not written yet (a follow-up)")
        p = subst(s["stub"], self.values)
        pidfile = self.guard_path(subst(s["pidfile"], self.values), "a stub's pidfile")
        fd = self.open_guarded(p, "a setup stub", 0o755)
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            f.write("#!/bin/sh\necho $$ >> '{}'\nexec sleep {}\n".format(pidfile.replace("'", "'\\''"), int(s.get("seconds", 30))))

    # ---- callers

    def instances(self):
        """Expand count: [(caller, name, k)], k from 1 within a caller."""
        out = []
        for i, c in enumerate(self.sc["callers"]):
            name = c.get("name", "c{}".format(i + 1))
            for k in range(1, c.get("count", 1) + 1):
                out.append((c, name if c.get("count", 1) == 1 else "{}#{}".format(name, k), k))
        return out

    def start_stand_in(self, call):
        """A stand-in (stand_in), once the file it holds or keeps open lies in $TMP by its text
        and its real path (guard_path): it runs outside any sandbox with the runner's own
        environment, so a scenario's path is never the one place that decides what it opens."""
        c = call.caller
        spec = {k: subst_deep(c[k], self.values) for k in ("hold", "open") if k in c}
        if "hold" in spec:
            self.guard_path((spec["hold"] or {}).get("lock"), "a stand-in's lock")
        if "open" in spec:
            self.guard_path(spec["open"], "a stand-in's open file")
        spec["base"] = self.tmp
        # $TMP's pinned identity: the stand-in, another process, checks its lock against it too
        import isolate
        spec["base_pin"] = list(isolate.pin_of(self.tmp))
        spec["tz"] = self.sc.get("tz", "UTC")
        p = subprocess.Popen([sys.executable, "-I", "-B", os.path.abspath(__file__), "--stand-in", json.dumps(spec)],
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        call.proc = p
        self.r.children.append(p)
        box = []
        t = threading.Thread(target=lambda: box.append(p.stdout.readline()), daemon=True)
        t.start()
        t.join(10)    # a stand-in that cannot take its lock in 10 s never gets READY out
        line = box[0] if box else ""
        if line.strip() != "READY":
            p.kill()
            p.wait()
            raise RuntimeError("stand-in {} did not start: {}".format(call.name, (line + p.stderr.read())[-400:]))
        call.started.set()

    def helper_of(self, call):
        """The helper a call runs: a caller's own "native" is the run's helper when that is a
        native one (a cmd= .exe on Windows, with --helper-kind native), else the launcher with
        STORE_HELPER=native; "msys-perl" is likewise the run's helper when that is a Perl one
        (`cmd=bash.exe <the sh shim>` with --helper-kind perl), else the launcher with
        STORE_HELPER=perl (a live MSYS Perl beside the native helper is RW's two-helper work)."""
        own = call.caller.get("helper")
        if own == "msys-perl":
            return (self.r.helper or "perl") if self.r.kind == "perl" else "perl"
        if own == "native" and self.r.kind == "native":
            return self.r.helper
        if own:
            return own
        if self.r.helper_b and call.n % 2 == 0:
            return self.r.helper_b
        return self.r.helper or "perl"

    def run_call(self, call, t0):
        c = call.caller
        try:
            if "after" in c:
                other = next(x for x in self.calls + self.stand_ins if x.name == c["after"] or x.name.startswith(c["after"] + "#"))
                other.done.wait(TIMEOUT_S)
            delay = t0 + c.get("start_ms", 0) / 1000 - time.time()
            if delay > 0:
                time.sleep(delay)
            for i in range(1, c.get("repeat", 1) + 1):
                if self.r.stopping.is_set():
                    break
                v = dict(self.values, K=call.k, N=call.n, I=i)
                argv_file = None
                if "peek" in c:    # a second process that reads the file once, while others hold it
                    helper = None
                    argv = [sys.executable, "-I", "-B", os.path.abspath(__file__), "--stand-in",
                            json.dumps({"peek": self.guard_path(subst(c["peek"], v), "a peek's file")})]
                else:
                    helper = call.helper = self.helper_of(call)
                    argv = self.command(helper, v) + [subst(a, v) for a in c["argv"]]
                own = argv[len(argv) - len(c["argv"]):] if helper is not None else None
                if helper is not None:
                    argv, argv_file = self.start_argv(helper, argv, own,
                                                      killed="kill_after_ms" in c or "kill_when" in c)
                cwd = subst(c["cwd"], v) if c.get("cwd") else self.tmp
                env = self.env(c, v, helper)
                # the home rule first (where no sandbox runs, $TMP's tree is checked before the
                # runner's own writes too)
                try:
                    argv = self.guarded_start(argv, own or [], env, cwd, helper=helper is not None)
                except RuntimeError:
                    if argv_file:
                        os.unlink(argv_file)
                    raise
                # stdin from a file and stdout, stderr to files (as tests/helper/run.pl does):
                # a child the call leaves behind keeps no pipe of the runner's open, so the
                # round ends when the call does. Each is a fresh name under io/, beside $TMP
                # (io_file), read back through its own handle
                io = "{}-{}".format(call.n, i)
                fds = []
                try:
                    fds.append(self.io_file(io + ".in", subst_text(c.get("stdin_text", ""), v).encode()))
                    fds.append(self.io_file(io + ".out"))
                    fds.append(self.io_file(io + ".err"))
                    # kill_tree on unix: the call leads its own process group, so the signal
                    # can go to the whole group
                    p = subprocess.Popen(argv, stdin=fds[0], stdout=fds[1], stderr=fds[2], env=env, cwd=cwd,
                                         start_new_session=bool(c.get("kill_tree")) and not WINDOWS)
                except BaseException:
                    for fd in fds:
                        os.close(fd)
                    if argv_file:
                        os.unlink(argv_file)
                    raise
                os.close(fds[0])
                call.proc = p
                self.r.children.append(p)
                call.started.set()
                timers = []
                if "kill_after_ms" in c:
                    t = threading.Timer(c["kill_after_ms"] / 1000, self.kill, (call, c.get("signal", "KILL")))
                    t.start()
                    timers.append(t)
                if "kill_when" in c:
                    (kind, target), = c["kill_when"].items()
                    t = threading.Thread(target=self.kill_when,
                                         args=(call, kind, target if isinstance(target, dict) else subst(target, v)))
                    t.start()
                    timers.append(t)
                t1 = time.time()
                try:
                    code = p.wait(timeout=TIMEOUT_S)
                except subprocess.TimeoutExpired:
                    p.kill()
                    p.wait()
                    code = "timeout"
                out, err = (self.read_back(fd) for fd in fds[1:])
                for t in timers:
                    if isinstance(t, threading.Timer):
                        t.cancel()
                    t.join()
                if argv_file:
                    os.unlink(argv_file)
                if isinstance(code, int) and code < 0:
                    code = 128 - code    # death by a signal reads as the shell shows it
                call.ended_at = time.time()
                call.results.append((code, out, err, int((call.ended_at - t1) * 1000)))
                if helper is not None and not call.not_ported:
                    call.not_ported = self.r.unported(own, code, out, err, helper)
                    call.lost = self.r.must_port(own) if call.not_ported else None
        except NotOnThisOS:
            raise
        except Exception as e:    # a runner bug is this scenario's failure, not the run's
            call.error = repr(e)
        finally:
            call.done.set()

    def kill(self, call, sig, tree=False, watch=None):
        if call.proc and call.proc.poll() is None:
            call.killed = sig
            call.killed_at = time.time()
            call.kill_procs = send(call.proc, sig, tree=tree or bool(call.caller.get("kill_tree")), watch=watch)

    def kill_when(self, call, kind, lock):
        """Kill the call the moment the lock record names its pid (lock_holder: it holds the
        lock), the moment the lock record has a given form (lock_record {file, impl}: a record
        with a pid whose impl is that value, null for none; for an entry whose pid is not the
        call's own, such as bash.exe and the shim on Windows, or an MSYS pid), or the moment a
        file is not empty (file_nonempty: a child it runs has started). For an MSYS entry
        (Runner.msys_entry: bash.exe and the sh shim on Windows) lock_holder cannot match pids:
        the record holds Perl's MSYS $$, Popen the Windows pid of bash.exe, several processes
        above Perl. There it takes the lock_record rule with impl null (the first record with a
        pid and no impl, which only the one call the trigger watches may write) and kills the
        whole tree (send: in-process, leaves first), since ending bash.exe alone leaves Perl
        running. A miss is kept with its kind for the FAIL line (Runner._run): `unseen`, no
        matching record while the call ran, or `late`, the kill went out but the record was gone
        after it (the call had left the lock first), with the kill's time in ms. A Windows tree
        kill keeps the call's process tree listed while it polls (replay_os.TreeWatch), so the
        kill after a hit is only TerminateProcess on handles it holds, the deepest (perl.exe)
        first, then a sweep for what started since."""
        tree = (kind == "lock_holder" and self.r.msys_entry(call.helper)) or bool(call.caller.get("kill_tree"))
        watch = None
        if WINDOWS and tree:
            try:
                import replay_os
                watch = replay_os.TreeWatch(call.proc.pid).start()
            except Exception:    # send() then lists the tree after the hit (terminate_tree)
                watch = None
        try:
            self._kill_when(call, kind, lock, watch)
        except Exception as e:    # a runner bug here would leave the call unkilled and a FAIL about something else
            call.error = call.error or "kill_when: {!r}".format(e)    # not a miss: the round is not retried
        finally:
            if watch is not None:
                try:
                    watch.close()
                except Exception:
                    pass

    def _kill_when(self, call, kind, lock, watch):
        p = call.proc
        want_impl = None
        msys = kind == "lock_holder" and self.r.msys_entry(call.helper)
        if kind == "lock_record":
            lock, want_impl = subst(lock["file"], self.values), lock["impl"]
        by_pid = kind == "lock_holder" and not msys

        def holds(rec):
            if not isinstance(rec, dict):
                return False
            if not by_pid:
                return rec.get("pid") is not None and rec.get("impl") == want_impl
            return rec.get("pid") == p.pid
        while p.poll() is None:
            if kind == "file_nonempty":
                try:
                    full = os.path.getsize(lock) > 0
                except OSError:
                    full = False
                if full:
                    self.kill(call, call.caller.get("signal", "KILL"), watch=watch)
                    call.kill_caught = True
                    return
                time.sleep(0.0005)
                continue
            try:
                with open(lock, "rb") as f:
                    raw = f.read()
                rec = json.loads(raw) if raw.strip() else None
            except (OSError, ValueError):
                rec = None
            if holds(rec):
                t_hit = time.monotonic()
                self.kill(call, call.caller.get("signal", "KILL"), tree=msys, watch=watch)
                call.kill_ms = (time.monotonic() - t_hit) * 1000
                p.wait()
                # caught inside only if the dead call's record is still there: it may have
                # cleared it between the read and the kill
                try:
                    with open(lock, "rb") as f:
                        after = json.loads(f.read() or b"null")
                except (OSError, ValueError):
                    after = None
                call.kill_caught = holds(after) and (by_pid or after.get("pid") == rec.get("pid"))
                if not call.kill_caught:
                    call.kill_miss = "late"
                return
            time.sleep(0.0005)
        if call.kill_caught is None:
            call.kill_caught = False
            call.kill_miss = "unseen"

    def run(self):
        """Set up, run every caller, return the list of failed assertions."""
        self.setup()
        n = 0
        for c, name, k in self.instances():
            n += 1
            call = Call(c, name, k, n)
            (self.stand_ins if ("hold" in c or "open" in c) else self.calls).append(call)
        for s in self.stand_ins:
            self.start_stand_in(s)
        t0 = time.time()
        for s in self.stand_ins:
            if "kill_after_ms" in s.caller:
                threading.Timer(s.caller["kill_after_ms"] / 1000, self.kill_stand_in, (s,)).start()
        threads = [threading.Thread(target=self.run_call, args=(call, t0)) for call in self.calls]
        for t in threads:
            t.start()
        for t in threads:
            t.join(TIMEOUT_S * 2)
        for s in self.stand_ins:
            if s.proc.poll() is None:
                s.proc.kill()
            s.proc.wait()
            s.proc.stdout.close()
            s.proc.stderr.close()
            s.done.set()
        lost = ["caller {}: {}".format(c.name, self.r.lost(c.not_ported, c.lost)) for c in self.calls
                if c.not_ported and c.lost]
        if lost:    # a subcommand the build should port answered `not yet ported`: fail-closed
            raise LostSubcommand("\n".join(lost))
        for call in self.calls:
            if call.not_ported:
                raise NotPorted(call.not_ported)
        return check(self)

    def kill_stand_in(self, s):
        if s.proc.poll() is None:
            s.killed = s.caller.get("signal", "KILL")
            s.killed_at = time.time()
            send(s.proc, s.killed)
        s.proc.wait()    # reaped at once: a zombie still answers kill 0 and would read alive
        s.done.set()

    def missed(self):
        return any(c.kill_caught is False for c in self.calls)

    def delay(self):
        """report_delay: ms from the kill of one caller to the end of another, or None."""
        rd = self.sc.get("report_delay")
        if not rd:
            return None
        by = {c.caller.get("name"): c for c in self.calls + self.stand_ins}
        a, b = by.get(rd["from_kill"]), by.get(rd["to_end"])
        if not (a and b and a.killed_at and b.ended_at):
            return None
        return int((b.ended_at - a.killed_at) * 1000)

    def close(self, keep):
        # every process the round's sandboxes left, one that left its session too (macOS)
        if self.r.mark is not None:
            import isolate
            try:
                isolate.reap_marked(self.r.mark)
            except (isolate.IsolationError, OSError) as e:
                print("# sandboxed processes of {} still run: {}".format(self.sc.get("id"), e))
        try:
            if keep:
                print("# kept {}".format(self.base))
                self.r.untrack(self.base)
            else:
                self.r.remove(self.base)
        finally:
            import isolate
            isolate.unpin_root(self.tmp)
            isolate.unpin_root(self.base)


class NotOnThisOS(Exception):
    pass


class LostSubcommand(Exception):
    """A call's native build answered `not yet ported` for a subcommand it should port (--ported, or
    a native run's --round: expected_ported()): the scenario FAILs at once, before any retry."""


class NotPorted(NotOnThisOS):
    """A call's native build does not port its subcommand yet (not_ported()): the scenario is NOT
    RUN, not failed, and runs from the slice that ports it."""

    def __init__(self, sub):
        super().__init__("the native helper does not port {} yet (it answered `{}: not yet ported`, exit {}); "
                         "the scenario runs from the slice that ports it".format(sub, sub, NOT_PORTED_EXIT))


# ---------------------------------------------------------------- assertions

def _count_ok(spec, n):
    if "count" in spec and n != spec["count"]:
        return "{} found, want {}".format(n, spec["count"])
    if "min" in spec and n < spec["min"]:
        return "{} found, want at least {}".format(n, spec["min"])
    if "max" in spec and n > spec["max"]:
        return "{} found, want at most {}".format(n, spec["max"])
    return None


def _jsonl(path):
    """(rows, problems): every line of a log file, which must be a JSON object ending in \\n."""
    with open(path, "rb") as f:
        raw = f.read()
    rows, bad = [], []
    if raw and not raw.endswith(b"\n"):
        bad.append("{}: the last line has no newline (a torn row)".format(path))
    for i, ln in enumerate(raw.split(b"\n")[:-1] if raw.endswith(b"\n") else raw.split(b"\n"), 1):
        try:
            j = json.loads(ln)
        except ValueError:
            bad.append("{}: line {} is not JSON (a torn or merged row): {!r}".format(path, i, ln[:120]))
            continue
        if not isinstance(j, dict):
            bad.append("{}: line {} is not a JSON object".format(path, i))
            continue
        rows.append(j)
    return rows, bad


def expect_here(sc):
    """The scenario's expect, or its expect_on entry for this OS (darwin or linux before unix)."""
    eo = sc.get("expect_on") or {}
    here = this_os()
    for k in (here, "unix" if here != "windows" else None):
        if k and k in eo:
            return eo[k]
    return sc["expect"]


PAYLOAD_LOG = "unknown.classic.jsonl"    # where a hook logs a payload it cannot read (hook.pl, sid unknown)


def payload_problems(ex, v, show):
    """Every round: a hook that got a payload it could not read (not JSON, not an object, or no
    valid session id) drops it, logs one watch_error row with error_class payload under the sid
    `unknown` and exits 0 (hook.pl), so the scenario's checks would test a hook that did nothing.
    Such a row fails the round, unless the expect's rows check that file itself (a scenario that
    sends a bad payload on purpose)."""
    p = os.path.join(v["WATCH"], PAYLOAD_LOG)
    norm = lambda x: os.path.normcase(os.path.normpath(x))
    if not os.path.isfile(p) or any(norm(subst(r["file"], v)) == norm(p) for r in ex.get("rows", [])):
        return []
    rows, _ = _jsonl(p)
    bad = [r for r in rows if r.get("ev") == "watch_error" and r.get("error_class") == "payload"]
    if not bad:
        return []
    return ["rows {}: {} watch_error row{} with error_class payload (stage {}): a hook could not read the payload "
            "it was sent (not JSON, or no valid session id), so it did nothing".format(
                show(p), len(bad), "" if len(bad) == 1 else "s", ", ".join(sorted({str(r.get("stage")) for r in bad})))]


def stdout_lines(out, rx):
    """The lines of the output out (bytes, decoded as UTF-8 as stdout_re reads it) that the regex
    rx finds a match in (stdout_line_count counts them); a last line with no newline counts too."""
    lines = out.decode("utf-8", "replace").split("\n")
    if lines and lines[-1] == "":
        lines.pop()
    return [ln for ln in lines if re.search(rx, ln)]


def check(rd):
    sc, v = rd.sc, rd.values
    ex = expect_here(sc)
    errs = []
    def show(p):
        for name in ("WATCH", "ROOT", "HOME", "TMP"):
            p = p.replace(v[name], "$" + name)
        return p
    for c in rd.calls + rd.stand_ins:
        if c.error:
            errs.append("caller {}: runner error {}".format(c.name, c.error))
    per = ex.get("callers") or {}
    holder_pid = {s.caller.get("name"): s.proc.pid for s in rd.stand_ins if s.proc}
    first_err = {}    # a caller's (its first instance's) first stderr, for stderr_as
    for c in rd.calls:
        if c.results and not c.killed:
            first_err.setdefault(c.caller.get("name", ""), c.results[0][2])
    for c in rd.calls + rd.stand_ins:
        own = per.get(c.caller.get("name", ""), {})
        if "peek" in c.caller:    # a peek ends 0 whatever the helper calls do
            want = {"exit": 0, "stderr_empty": True}
        else:
            want = {"exit": ex.get("exit", 0), "stderr_empty": ex.get("stderr_empty", True)}
        want.update(own)
        if want.get("killed") and not c.killed:
            errs.append("caller {}: was not killed (it ended first)".format(c.name))
        if c in rd.stand_ins:
            continue
        for i, (code, out, err, ms) in enumerate(c.results, 1):
            tag = c.name + ("/{}".format(i) if len(c.results) > 1 else "")
            if c.killed:
                # after a kill only what the caller's own entry names is checked
                if "exit_after_kill" in want and code != want["exit_after_kill"]:
                    errs.append("caller {}: exit {} after the {} signal, want {}".format(tag, code, c.killed, want["exit_after_kill"]))
                if "stdout_re" in own and not re.search(own["stdout_re"], out.decode("utf-8", "replace"), re.M):
                    errs.append("caller {}: stdout {!r} after the {} signal does not match {!r}".format(tag, out[-200:], c.killed, own["stdout_re"]))
                if own.get("stderr_empty") and err:
                    errs.append("caller {}: stderr {!r} after the {} signal".format(tag, err[-200:], c.killed))
                if "max_ms" in own and ms > own["max_ms"]:
                    errs.append("caller {}: ended after {} ms, want at most {}".format(tag, ms, own["max_ms"]))
                continue
            if "record_of" in want:
                try:
                    rec = json.loads(out)
                except ValueError:
                    rec = None
                pid = holder_pid.get(want["record_of"])
                if not (isinstance(rec, dict) and rec.get("pid") == pid):
                    errs.append("caller {}: read {!r}, want the record of {} (pid {}) while it holds the lock".format(
                        tag, out[:200], want["record_of"], pid))
            w = want["exit"]
            if (code not in w) if isinstance(w, list) else code != w:
                errs.append("caller {}: exit {}, want {}; stdout {!r}".format(tag, code, w, out[-200:]))
            if "stdout" in want and out != subst(want["stdout"], v).encode("utf-8"):
                errs.append("caller {}: stdout {!r} is not {!r}".format(tag, out[-200:], subst(want["stdout"], v)))
            if "stderr" in want and err != subst(want["stderr"], v).encode("utf-8"):
                errs.append("caller {}: stderr {!r} is not {!r}".format(tag, err[-200:], subst(want["stderr"], v)))
            if "stderr_as" in want:
                ref = first_err.get(want["stderr_as"])
                if ref is None:
                    errs.append("caller {}: stderr_as {}, which gave no result".format(tag, want["stderr_as"]))
                elif err != ref:
                    errs.append("caller {}: stderr {!r} is not {}'s {!r}".format(tag, err[-200:], want["stderr_as"], ref[-200:]))
            for hx in want.get("stdout_has_bytes", []):
                if bytes.fromhex(hx) not in out:
                    errs.append("caller {}: stdout {!r} lacks the bytes {!r}".format(tag, out[-200:], bytes.fromhex(hx)))
            if "stdout_re" in want and not re.search(want["stdout_re"], out.decode("utf-8", "replace"), re.M):
                errs.append("caller {}: stdout {!r} does not match {!r}".format(tag, out[-200:], want["stdout_re"]))
            if "stdout_lacks_re" in want and re.search(want["stdout_lacks_re"], out.decode("utf-8", "replace"), re.M):
                errs.append("caller {}: stdout {!r} matches {!r}, which it must not".format(tag, out[-200:], want["stdout_lacks_re"]))
            for rx, n in (want.get("stdout_line_count") or {}).items():
                got = stdout_lines(out, rx)
                if len(got) != n:
                    errs.append("caller {}: {} stdout lines match {!r}, want exactly {}{}".format(
                        tag, len(got), rx, n, "".join("; " + repr(ln[:160]) for ln in got[:5])))
            if "stderr_re" in want and not re.search(want["stderr_re"], err.decode("utf-8", "replace"), re.M):
                errs.append("caller {}: stderr {!r} does not match {!r}".format(tag, err[-200:], want["stderr_re"]))
            if want["stderr_empty"] and err:
                errs.append("caller {}: stderr {!r}".format(tag, err[-200:]))
            if "min_ms" in want and ms < want["min_ms"]:
                errs.append("caller {}: ended after {} ms, want at least {} (it did not wait)".format(tag, ms, want["min_ms"]))
            if "max_ms" in want and ms > want["max_ms"]:
                errs.append("caller {}: ended after {} ms, want at most {}".format(tag, ms, want["max_ms"]))
    outs = [r[1].decode("utf-8", "replace") for c in rd.calls if not c.killed and "peek" not in c.caller
            for r in c.results]
    for rx, n in (ex.get("stdout_count") or {}).items():
        got = sum(1 for o in outs if re.search(rx, o, re.M))
        if got != n:
            errs.append("stdout_count {!r}: {} calls, want {}".format(rx, got, n))
    for f in ex.get("files", []):
        pat = subst(f["path"], v)
        hits = sorted(glob.glob(pat))
        why = _count_ok(f, len(hits)) if any(k in f for k in ("count", "min", "max")) else (
            None if hits else "no file")
        if why:
            errs.append("files {}: {}".format(show(pat), why))
            continue
        if "distinct" in f:
            seen = {}
            for h in hits:
                m = re.search(f["distinct"], os.path.basename(h))
                key = m.group(1) if m else None
                seen.setdefault(key, []).append(os.path.basename(h))
            for key, names in sorted(seen.items(), key=lambda x: str(x[0])):
                if key is None:
                    errs.append("files {}: {} do not match {!r}".format(show(pat), names, f["distinct"]))
                elif len(names) > 1:
                    errs.append("files {}: {!r} appears {} times: {}".format(show(pat), key, len(names), names))
        for h in hits:
            st = os.lstat(h)
            if "mode" in f and not WINDOWS and "{:04o}".format(st.st_mode & 0o7777) != f["mode"]:
                errs.append("files {}: mode {:04o}, want {}".format(show(h), st.st_mode & 0o7777, f["mode"]))
            with open(h, "rb") as fh:
                data = fh.read()
            if "lines" in f and data.count(b"\n") != f["lines"]:
                errs.append("files {}: {} lines, want {}".format(show(h), data.count(b"\n"), f["lines"]))
            if f.get("empty") is True and data.strip():
                errs.append("files {}: not empty: {!r}".format(show(h), data[:200]))
            for s in f.get("contains", []):
                if subst(s, v).encode() not in data:
                    errs.append("files {}: does not contain {!r}".format(show(h), s))
            for s in f.get("lacks", []):
                if subst(s, v).encode() in data:
                    errs.append("files {}: contains {!r}, which it must not".format(show(h), s))
            if f.get("json_lines"):
                errs += [show(x) for x in _jsonl(h)[1]]
    for r in ex.get("rows", []):
        p = subst(r["file"], v)
        if not os.path.exists(p):
            if _count_ok(r, 0):
                errs.append("rows {}: no such file".format(show(p)))
            continue
        rows, bad = _jsonl(p)
        errs += [show(x) for x in bad]
        sel = [x for x in rows if "ev" not in r or x.get("ev") == r["ev"]]
        flds = subst_deep(r.get("fields") or {}, v)
        sel = [x for x in sel if all(x.get(k) == want for k, want in flds.items())]
        why = _count_ok(r, len(sel))
        if why:
            errs.append("rows {} ev={} {}: {}".format(show(p), r.get("ev"), json.dumps(flds) if flds else "", why))
        for k in r.get("distinct", []):
            vals = [json.dumps(x.get(k)) for x in sel]
            dup = sorted({x for x in vals if vals.count(x) > 1})
            if dup:
                errs.append("rows {} ev={}: field {} repeats {}".format(show(p), r.get("ev"), k, ", ".join(dup[:5])))
    errs += payload_problems(ex, v, show)
    nc = ex.get("no_children")
    if nc:
        pidfile = subst(nc["pidfile"], v)
        try:
            with open(pidfile) as f:
                pids = [int(x) for x in f.read().split()]
        except OSError:
            pids = []
        if not pids and nc.get("started", True):
            errs.append("no_children: {} is empty: the slow child never started".format(show(pidfile)))
        deadline = time.time() + nc.get("grace_ms", 1000) / 1000
        left = pids
        while left and time.time() < deadline:
            time.sleep(0.05)
            left = [p for p in left if alive(p)]
        for p in left:
            errs.append("no_children: child pid {} still runs {} ms after the helper ended".format(p, nc.get("grace_ms", 1000)))
            rd.r.leftovers.append(p)
    cl = ex.get("children_left")
    if cl:
        # today's behaviour pinned: the child outlives the helper (a run with no process group);
        # the runner ends it afterwards either way
        pidfile = subst(cl["pidfile"], v)
        try:
            with open(pidfile) as f:
                pids = [int(x) for x in f.read().split()]
        except OSError:
            pids = []
        if not pids:
            errs.append("children_left: {} is empty: the slow child never started".format(show(pidfile)))
        time.sleep(cl.get("grace_ms", 1000) / 1000)
        for p in pids:
            if alive(p):
                rd.r.leftovers.append(p)
            else:
                errs.append("children_left: child pid {} ended within {} ms of the helper: something reaped it".format(
                    p, cl.get("grace_ms", 1000)))
    for lk in ([ex["lock_released"]] if isinstance(ex.get("lock_released"), str) else ex.get("lock_released", [])):
        p = subst(lk, v)
        try:
            with open(p, "rb") as f:
                data = f.read()
        except OSError:
            data = b""
        if data.strip():
            errs.append("lock_released {}: still holds a record: {!r}".format(show(p), data[:200]))
    return errs


# ---------------------------------------------------------------- the run

_ROUND_PREFIX = re.compile(r"^round \d+: ")
KNOWN_RED_OTHER = "is marked known red on "    # the first line of a known-red scenario's other failure (run_one)


def unexpected_failures(mark, lines):
    """The failure lines of a known-red scenario (a FAIL's lines: `round <n>: ` before the first)
    that none of its mark's `fails` patterns matches (re.search), so it fails for another reason
    than the one the mark gives: a test environment that broke the scenario, or a new flaw."""
    pats = [re.compile(x) for x in mark["fails"]]
    out = []
    for i, ln in enumerate(lines):
        text = _ROUND_PREFIX.sub("", ln, count=1) if i == 0 else ln
        if not any(p.search(text) for p in pats):
            out.append(text)
    return out


def miss_detail(misses, kill_ms, kill_procs=()):
    """The kill_when FAIL line's detail (Round.kill_when): how often no matching record showed
    while the call ran, how often the kill went out but the call had left the lock first, the
    kills' own time (ms from the matching read until the kill had gone out) and, for a Windows
    tree kill, how many processes each ended, so a PC log tells a record that never matches
    from a kill too slow for the hold and from one that did not reach Perl below bash.exe
    (an MSYS Perl's lock hold); a kill that fell back to taskkill (send: -1) is counted apart."""
    out = "{} with no matching record while the call ran, {} where the call had left the lock when the kill " \
          "landed".format(misses["unseen"], misses["late"])
    if kill_ms:
        ks = sorted(kill_ms)
        out += "; the kill took {:.1f}/{:.1f}/{:.1f} ms (min/median/max)".format(ks[0], ks[len(ks) // 2], ks[-1])
    own = [n for n in kill_procs if n >= 0]
    if own:
        out += "; it ended {}-{} processes".format(min(own), max(own))
    fell = len(kill_procs) - len(own)
    if fell:
        out += "; {} kill(s) fell back to taskkill /F /T (the in-process tree kill could not run)".format(fell)
    return out


class Runner:
    def __init__(self, args, repo):
        self.args, self.repo = args, repo
        self.helper = args.helper
        self.helper_b = getattr(args, "helper_b", None)
        self.kind = helper_kind(self.helper, getattr(args, "helper_kind", None))
        # --helper-b's kind: perl, native, or None for a cmd= helper (no option names its kind)
        self.kind_b = helper_kind(self.helper_b) if self.helper_b else None
        # every call that may be native (not Perl's: unported) is held to the round's slices
        self.ported = expected_ported(args)
        self.children = []
        self.leftovers = []
        self.stopping = threading.Event()
        self._temp = set()
        self._tl = threading.Lock()
        self.stages = {}
        self.brand = None
        import isolate
        # helper calls start in the OS write sandbox where the host runs the helper in one (macOS)
        self.sandbox = isolate.helper_in_sandbox()
        self.mark = None
        self.token = os.urandom(12).hex()    # RUN_MARK's value: this run's, in no other process's environment
        self._msys = {}                      # {helper: its replay_os.MsysPaths, or None}: msys_of

    def ours(self, pid):
        """pid is a process this run started (a child a call left, its pid read from a pidfile the
        scenario names, which could name any of the user's processes): it carries a sandbox mark
        of this run (macOS), or its environment holds this run's RUN_MARK (Linux: /proc). Else
        False: a pid that only a file names is never killed (Windows: no such sign here)."""
        if self.mark is not None:
            import isolate
            try:
                return pid in isolate.marked_pids(self.mark)
            except (isolate.IsolationError, OSError):
                return False
        if sys.platform.startswith("linux"):
            try:
                with open("/proc/{}/environ".format(int(pid)), "rb") as f:
                    return "{}={}".format(RUN_MARK, self.token).encode() in f.read().split(b"\0")
            except (OSError, ValueError):
                return False
        return False

    def sandbox_mark(self):
        """The run's sandbox mark (isolate.sandbox_mark), made once in a folder of its own that no
        round's sandbox may write."""
        if self.mark is None:
            import isolate
            d = os.path.realpath(tempfile.mkdtemp(prefix="scen-mark-"))
            self.track(d)
            self.mark = isolate.sandbox_mark(d)
        return self.mark

    def track(self, p):
        with self._tl:
            self._temp.add(p)

    def untrack(self, p):
        with self._tl:
            self._temp.discard(p)

    def remove(self, p):
        import replay_os
        replay_os.remove_tree(p)    # read-only entries too, on any OS
        self.untrack(p)

    def remove_all(self):
        for p in list(self._temp):
            self.remove(p)

    def stage(self, sc, path):
        """The staged plugin (as tests/helper/run.pl stages it), one per distinct stage_overlay."""
        ov = sc.get("stage_overlay") or {}
        key = json.dumps({k: os.path.abspath(os.path.join(os.path.dirname(path), f)) for k, f in sorted(ov.items())})
        if key in self.stages:
            return self.stages[key]
        base = os.path.realpath(tempfile.mkdtemp(prefix="scen-stage-"))
        self.track(base)
        dst = os.path.join(base, "plugin")
        src = self.args.plugin or os.path.join(self.repo, "plugin")
        shutil.copytree(src, dst, symlinks=True, ignore=shutil.ignore_patterns("node_modules"))
        for mark in (".test-consent-home", ".store-test-stage"):  # testgate.pm's test-stage marker too
            with open(os.path.join(dst, mark), "w", encoding="utf-8") as f:
                f.write("helper test stage\n")
        for rel, f in json.loads(key).items():
            if not os.path.isfile(f):
                raise Malformed("{}: stage_overlay file {} missing".format(os.path.basename(path), f))
            t = os.path.join(dst, rel)
            if not os.path.exists(t):
                raise Malformed("{}: stage_overlay target plugin/{} does not exist".format(os.path.basename(path), rel))
            shutil.copyfile(f, t)
        for f in os.listdir(os.path.join(dst, "scripts")):
            if f.endswith("-store"):
                self.brand = f[:-len("-store")]
        self.stages[key] = dst
        return dst

    def account_words(self, plugin, sc):
        """({word: where}, {word: where}) for the account-word need, from the runner's own sources
        alone: the words the scenario's export writes whatever the OS names are (export_words'
        `scenario <id>` section: its reference export, made from the repo's plugin/helper, with the
        staged brand for `{brand}`; os_words, which the manifest states; the staged plugin's
        version, a data file the runner reads, which the manifest states), and the words the
        export's identity scan leaves out (the `vocabulary` section, the brand, os_words). A runner
        error (RuntimeError) when the list has no section for the scenario."""
        ew = export_words()
        key = "scenario " + str(sc.get("id"))
        if key not in ew:
            raise RuntimeError("{}: no [{}] section (python3 -B tools/lib/export_words.py --write)".format(
                EXPORT_WORDS, key))
        brand = (self.brand or "").lower()
        osw = sorted(os_words())
        vocab = {}
        for ws, where in ((sorted(ew["vocabulary"]), "a word of the export's vocabulary (tools/lib/export_words.txt)"),
                          ([brand], "the brand"), (osw, "the operating system's name or architecture")):
            for w in ws:
                if w:
                    vocab.setdefault(w, where)
        try:
            with open(os.path.join(plugin, ".claude-plugin", "plugin.json"), encoding="utf-8") as f:
                version = str(json.load(f).get("version", ""))
        except (OSError, ValueError, AttributeError):
            version = ""
        words = {}
        for ws, where in ((sorted(w.replace("{brand}", brand) for w in ew[key]),
                           "a word of this scenario's reference export (tools/lib/export_words.txt)"),
                          (osw, "the operating system's name or architecture, which the manifest states"),
                          (sorted(text_runs(version)), "the plugin version, which the manifest states")):
            for w in ws:
                if w:
                    words.setdefault(w, where)
        return words, vocab

    def account_word(self, plugin, sc):
        """Why the `account-word` need is not met, or None, decided before the run by the runner's
        own rules and words alone (account_words, account_word_reason, other_name_reason), never by
        the staged plugin: the account name the OS gives, then each other name the OS gives that the
        identity scan keeps (os_names, kept_names). A uid with no user-database entry is NOT RUN.
        Nothing after the run makes a round NOT RUN (account_check)."""
        try:
            names = os_names(dict(sc.get("env") or {}))
        except KeyError:
            # a container run with a bare --user uid: the export's getpwuid finds no name either
            return "needs an account name: uid {} has no entry in the user database (getpwuid)".format(os.getuid())
        words, vocab = self.account_words(plugin, sc)
        why = account_word_reason(names[0][1], words, vocab)
        if why:
            return why
        for what, n in kept_names(names[1:], vocab):
            why = other_name_reason(what, n, words)
            if why:
                return why
        return None

    def account_check(self, rd):
        """After each round of an `account-word` scenario, the runner's own reading of the report:
        a FAIL line, naming the file, for each identity withholding and each name found that its
        prediction before the run (account_word) did not foresee, so never a NOT RUN: a `WITHHELD
        ... (identity` line of a report call but the one rows file, a manifest the report refused
        for identity, and each file of a report zip that holds a name the OS gives, and the zip's own
        file name, its comment and each member's comment and extra fields (report_zip_hits: the zip
        each report call's REPORT line names, which must lie in the round's folder, and any zip in
        $WATCH/reports). A report call that exits 0 with no zip the runner can read is a FAIL
        line too, so a zip written elsewhere cannot turn the scan off. Paths are shown from $TMP; a
        zip outside the round's folder by the path printed and the path read, each name the OS gives
        in them by what it is, and on Windows what the helper's MSYS mount table gave (mount_note)."""
        rep = [c for c in rd.calls if c.caller.get("argv", [])[:1] == ["report"]]
        c = rep[-1].caller if rep else {}
        v = dict(rd.values, K=rep[-1].k if rep else 1, N=rep[-1].n if rep else 0, I=1)
        env = rd.env(c, v, rd.helper_of(rep[-1]) if rep else (self.helper or "perl"))
        words, vocab = self.account_words(rd.plugin, rd.sc)
        names = os_names(env)
        names[0] = ("the account name", rd.values.get("ACCOUNT") or names[0][1])
        kept = kept_names(names, vocab)
        base = os.path.normcase(os.path.realpath(rd.base))

        def shown(p):
            return "$TMP/" + os.path.relpath(p, os.path.realpath(rd.tmp)).replace(os.sep, "/")

        def unnamed(p):    # a zip whose file name holds a name the OS gives: by its folder alone
            held = [what for what, n in kept if n in os.path.basename(p).lower()]
            return shown(os.path.dirname(p)) + "/(a zip whose file name holds {})".format(held[0]) if held else shown(p)

        def nameless(p):    # a path outside the round's folder, each name the OS gives in it by what it is
            for what, n in kept:
                p = re.sub(re.escape(n), lambda m: "<{}>".format(what), p, flags=re.I)
            return p
        lines, zips = [], {}
        for call in rep:
            for res in call.results:
                if not isinstance(res[0], int):
                    continue
                out = res[1].decode("utf-8", "replace")
                held = re.findall(r"^WITHHELD (\S+) \(identity;", out, re.M)
                rows = [f for f in held if f.startswith("rows/")]
                for f in held:
                    if not f.startswith("rows/"):
                        lines.append("account check: caller {} withheld {} for identity, which the runner did not "
                                     "predict before the run".format(call.name, f))
                if len(rows) > 1:
                    lines.append("account check: caller {} withheld {} rows files for identity ({}), want the "
                                 "account's own one".format(call.name, len(rows), ", ".join(rows)))
                if res[0] != 0 and b"identity in the manifest" in res[2]:
                    lines.append("account check: caller {} refused its manifest for identity (exit {}), which the "
                                 "runner did not predict before the run".format(call.name, res[0]))
                if res[0] != 0:
                    continue
                named = [m.group(1) for m in REPORT_LINE.finditer(out) if not m.group(2)]
                if not named and not any(m.group(2) for m in REPORT_LINE.finditer(out)):
                    lines.append("account check: caller {} exited 0 but printed no REPORT line naming its zip, so the "
                                 "runner has no zip to scan".format(call.name))
                for p in named:
                    msys = self.msys_of(rd.helper_of(call))
                    lp = os.path.realpath(local_path(p, msys))
                    if not os.path.normcase(lp).startswith(base + os.sep):
                        lines.append("account check: caller {} names its zip at a path outside the round's folder, "
                                     "which the runner does not read (printed {}, read as {}{})".format(
                                         call.name, nameless(p), nameless(lp), mount_note(msys)))
                    elif not os.path.isfile(lp):
                        lines.append("account check: caller {} exited 0 but the zip its REPORT line names ({}) is not "
                                     "there".format(call.name, unnamed(lp)))
                    else:
                        zips.setdefault(lp, shown(lp))
        for z in sorted(glob.glob(os.path.join(rd.values["WATCH"], "reports", "*.zip"))):
            zips.setdefault(os.path.realpath(z), shown(os.path.realpath(z)))
        for z, member, what in report_zip_hits(sorted(zips.items()), kept):
            if member is None:
                lines.append("account check: the report zip {} cannot be read: {}".format(z, what))
            elif member in ("its file name", "its comment") or member.endswith(("'s comment", "'s extra field")):
                lines.append("account check: the report zip {} holds {} in {}, which leaves the machine with the file "
                             "the user attaches".format(z, what, member))
            else:
                lines.append("account check: the report zip {} holds {} in {}, which the export's identity scan "
                             "should have withheld".format(z, what, member))
        return lines

    def msys_of(self, helper):
        """The replay_os.MsysPaths of the Git install a call's helper runs under (Windows, an MSYS
        helper: replay_os.msys_helper), one per helper for the run, so its mount table is read once;
        None for any other helper or OS, or when that Git install has no cygpath.exe."""
        if helper not in self._msys:
            import replay_os
            self._msys[helper] = (replay_os.MsysPaths.for_helper(helper)
                                  if replay_os.msys_helper(helper, WINDOWS) else None)
        return self._msys[helper]

    def kind_of(self, helper):
        """The kind of the helper one call ran (Round.helper_of): the run's --helper is the run's kind,
        --helper-b its own (perl, native, or None for cmd=), and a caller's pinned perl or native
        the launcher with that STORE_HELPER. So in a mixed run each call is judged by its own helper."""
        if helper == self.helper or (helper is None and self.helper is None):
            return self.kind
        if self.helper_b is not None and helper == self.helper_b:
            return self.kind_b
        return helper_kind(helper)

    def unported(self, argv, code, out, err, helper):
        """not_ported() for a call whose helper may be native (helper: the one the call ran, see
        kind_of): a Perl call never takes the answer as NOT RUN, so it fails on its own checks."""
        return None if self.kind_of(helper) == "perl" else not_ported(argv, code, out, err)

    def must_port(self, argv):
        """Why the build must port argv's call (expected_ported), or None: then a `not yet ported`
        answer is NOT RUN. A --round table counts measure without --compact as slice D's
        (slice_of), so an R2 build may answer `measure <handoff>` with it."""
        why = self.ported.get(argv[0]) if argv else None
        r = getattr(self.args, "round", None)
        if why and r and getattr(self.args, "ported", None) is None and slice_of(argv) not in round_slices(r):
            return None
        return why

    def lost(self, sub, why):
        return ("the native helper answered `{}: not yet ported` (exit {}), but {}, so it must port {}: a "
                "subcommand lost from the build fails, it is not NOT RUN".format(sub, NOT_PORTED_EXIT, why, sub))

    def msys_entry(self, helper):
        """Is the helper a call ran an MSYS entry: on Windows, a cmd= helper of kind perl (Git
        Bash's bash.exe and the sh shim, the only way Perl runs there)? Its lock records hold
        Perl's MSYS $$, never the Windows pid Popen gives (Round.kill_when)."""
        return WINDOWS and bool(helper) and helper.startswith("cmd=") and self.kind_of(helper) == "perl"

    def known_red(self, sc):
        """The `known_red` mark ({why, fails}) of this scenario on this OS, when the run is Perl
        alone: no --helper, perl, or a cmd= helper that --helper-kind says is Perl (Git Bash's
        bash.exe and the sh shim on Windows, the only way Perl runs there); else None. `unix`
        means macOS and Linux here as in runs_on and expect_on; Git Bash's MSYS Perl needs its own
        `windows` mark; a mark for one OS names it (darwin, linux, windows)."""
        kr = sc.get("known_red") or {}
        if self.kind != "perl" or self.helper_b:
            return None
        here = this_os()
        return kr.get(here) or (kr.get("unix") if here != "windows" else None)

    def run_one(self, path, sc):
        """('pass'|'fail'|'not-run'|'known-red', [lines]). A known-red scenario that fails the
        way its mark says (every failure line matches one of the mark's `fails` patterns) is
        counted apart, with every failure line; one that fails in any other way, or passes, fails
        (a pass: the mark is dropped once Perl is fixed)."""
        state, lines = self._run(path, sc)
        mark = self.known_red(sc) if state in ("pass", "fail") else None
        if mark and state == "fail":
            other = unexpected_failures(mark, lines)
            if other:
                return "fail", [KNOWN_RED_OTHER + "{} ({}), but fails for another reason too: {}".format(
                    this_os(), mark["why"], other[0])] +["(not in the mark) " + x for x in other[1:]] + \
                    ["(every failure line) " + x for x in lines]
            return "known-red", ["{} (it fails as expected: {})".format(mark["why"], lines[0])] + lines[1:]
        if mark:
            return "fail", ["is marked known red on {} ({}) but passes: drop the mark".format(this_os(), mark["why"])]
        return state, lines

    def _run(self, path, sc):
        why = not_run_reason(sc, self.helper, getattr(self.args, "all_os", False), self.kind,
                             getattr(self.args, "round", None))
        if why:
            return "not-run", [why]
        plugin = self.stage(sc, path)
        if "account-word" in sc.get("needs", []):
            try:
                why = self.account_word(plugin, sc)
            except (RuntimeError, OSError, subprocess.SubprocessError) as e:
                return "fail", ["runner: {}".format(e)]
            if why:
                return "not-run", [why]
        want = getattr(self.args, "rounds", None) or sc.get("rounds", 1)
        done, tries, t_start = 0, 0, time.time()
        caught_kills = 0
        delays = []
        misses = {"unseen": 0, "late": 0}
        kill_ms, kill_procs = [], []
        while done < want:
            tries += 1
            if tries > want * 5:
                return "fail", ["round {}: kill_when did not land while the call ran, {} times in {} tries ({})".format(
                    done + 1, tries - 1 - done, tries - 1, miss_detail(misses, kill_ms, kill_procs))]
            try:
                # the round's values may ask the OS ($HOSTNAME: hostname.exe; $ACCOUNT; $DEAD_PID):
                # a failure there is this scenario's runner error, never the whole run's
                rd = Round(self, sc, path, plugin)
            except (RuntimeError, OSError, subprocess.SubprocessError) as e:
                return "fail", ["round {}: runner: {}".format(done + 1, e)]
            failed = False
            try:
                try:
                    errs = rd.run()
                except NotOnThisOS as e:
                    return "not-run", [str(e)]
                except LostSubcommand as e:
                    failed = True
                    lines = str(e).split("\n")
                    return "fail", ["round {}: {}".format(done + 1, lines[0])] + lines[1:]
                except (RuntimeError, OSError, subprocess.SubprocessError) as e:
                    errs = ["runner: {}".format(e)]
                for c in rd.calls:
                    if c.kill_miss:
                        misses[c.kill_miss] += 1
                    if c.kill_ms is not None:
                        kill_ms.append(c.kill_ms)
                    if c.kill_procs is not None:
                        kill_procs.append(c.kill_procs)
                if rd.missed():
                    # the call left the lock before the kill landed: the round shows nothing
                    # (its expectations assume the kill inside), so it runs again
                    continue
                if "account-word" in sc.get("needs", []):
                    # judged as written, plus the runner's own account check, which can only add
                    # FAIL lines (account_check): the need's NOT RUN is decided before the run alone
                    try:
                        more = self.account_check(rd)
                    except (RuntimeError, OSError, subprocess.SubprocessError, KeyError) as e:
                        failed = True
                        return "fail", ["round {}: runner: {}".format(done + 1, e)]
                    errs = list(errs) + more
                caught_kills += sum(1 for c in rd.calls if c.kill_caught)
                if errs:
                    failed = True
                    return "fail", ["round {}: {}".format(done + 1, errs[0])] + errs[1:]
                if rd.delay() is not None:
                    delays.append(rd.delay())
                done += 1
            finally:
                rd.close(self.args.keep and failed)    # --keep keeps the failing round only
        ms = int((time.time() - t_start) * 1000)
        extra = ", {} kill_when hits".format(caught_kills) if caught_kills else ""
        extra += ", {} inconclusive retried".format(tries - done) if tries > done else ""
        if delays:
            ds = sorted(delays)
            rdl = sc["report_delay"]
            extra += ", {} ends {}/{}/{} ms after the kill of {} (min/median/max)".format(
                rdl["to_end"], ds[0], ds[len(ds) // 2], ds[-1], rdl["from_kill"])
        return "pass", ["{} round{}, {} ms{}".format(done, "" if done == 1 else "s", ms, extra)]


def golden_cover(repo):
    """{(case id, step): [scenario ids]} from the scenarios' `golden` lists: the golden case
    steps (parallel, or killed by the runner) that a scenario stands for."""
    out = {}
    for p in sorted(glob.glob(os.path.join(repo, "tests", "scenarios", "*.json"))):
        try:
            with open(p, encoding="utf-8") as f:
                sc = json.load(f)
        except (OSError, ValueError):
            continue
        for g in sc.get("golden", []) if isinstance(sc, dict) else []:
            if isinstance(g, str) and GOLDEN_STEP.match(g):
                case, _, n = g.rpartition(" step ")
                out.setdefault((case, int(n)), []).append(sc.get("id"))
    return out


def main(args, repo):
    files = list(args.files) or sorted(glob.glob(os.path.join(repo, "tests", "scenarios", "*.json")))
    try:
        scs = load(files)
    except Malformed as e:
        print("SCENARIO MALFORMED " + str(e))
        return 2
    if not scs:
        print("SCENARIOS: no scenario files")
        return 2
    r = Runner(args, repo)
    counts = {"pass": 0, "fail": 0, "not-run": 0, "known-red": 0}
    try:
        for path, sc in scs:
            try:
                state, lines = r.run_one(path, sc)
            except Malformed as e:
                print("SCENARIO MALFORMED " + str(e))
                return 2
            counts[state] += 1
            if state == "pass":
                print("PASS {} ({})".format(sc["id"], lines[0]))
            elif state == "not-run":
                print("NOT RUN {}: {}".format(sc["id"], lines[0]))
            elif state == "known-red":
                print("KNOWN RED {}: {}".format(sc["id"], lines[0]))
                for ln in lines[1:]:    # every failure line: each one matched the mark (run_one)
                    print("     " + ln)
            else:
                print("FAIL {} {}".format(sc["id"], lines[0]))
                # a known-red scenario that failed for another reason prints every line (run_one):
                # a Windows run must see which of its failures the mark names
                full = args.verbose or lines[0].startswith(KNOWN_RED_OTHER)
                for ln in lines[1:None if full else 6]:
                    print("     " + ln)
    finally:
        r.stopping.set()
        for p in r.children:
            if p.poll() is None:
                p.kill()
                p.wait()
        # a child a helper left behind (no_children failed, or children_left): ended when this run
        # can show it started it (Runner.ours); a pid only a pidfile names is never killed
        for pid in sorted(set(r.leftovers)):
            if not alive(pid):
                continue
            if r.ours(pid):
                try:
                    os.kill(pid, getattr(signal, "SIGKILL", signal.SIGTERM))
                except OSError:
                    pass
            else:
                print("# left running: pid {}, named by a scenario's pidfile, carries no mark of this run: not killed".format(pid))
        r.remove_all()
    print("SCENARIOS: {} ({} pass, {} fail, {} not run{}; helper {}{}{})".format(
        "PASS" if not counts["fail"] else "FAIL", counts["pass"], counts["fail"], counts["not-run"],
        ", {} known red".format(counts["known-red"]) if counts["known-red"] else "",
        args.helper or "perl", " (kind {})".format(r.kind) if (args.helper or "").startswith("cmd=") and r.kind else "",
        ", mixed with " + r.helper_b if r.helper_b else ""))
    return 1 if counts["fail"] else 0


if __name__ == "__main__" and len(sys.argv) == 3 and sys.argv[1] == "--stand-in":
    stand_in(json.loads(sys.argv[2]))
