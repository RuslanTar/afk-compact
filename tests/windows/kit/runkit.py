r"""tests/windows/kit/runkit.py: the step runner of the Windows PC kit (helper port Windows kit; the
runbook is tests/windows/WINDOWS-PC-RUNBOOK.md). Python 3.9+, standard library
only, because it runs with whatever Python the PC has (a real Windows PC).

run.ps1 (the one script the tester starts, through run.cmd) finds a Python and calls:

  runkit.py --kit DIR [--git-root DIR] [--ps-facts FILE] [--arch ARCH] [--quick] [--only IDS]
            [--skip IDS] [--accept-times] [--probes --model M --effort E [--max-turns N]]
            [--steps FILE] [--tmp DIR] [--session] [--budget-s N]

--session lets the steps that need optin:session run (tools/native-pc-session: real Claude Code sessions with
a stand-in model, no sign-in, in the stand-in home). --budget-s N is the port's round: no step runs past N
seconds, and each step's row and masked log go to logs-out/stream.txt as soon as it ends, which pc-round.ps1
prints at once, so a round that is cut short still gave what was done.

The kit folder DIR (C:\winkit) is the run folder: run.cmd, run.ps1 and README.txt at its top,
the snapshot of the repo in DIR/r (a git work tree of its own, with KIT.json, kit/ and the
records; the steps run there and {kit} names it), and what a run adds beside r: w (w/t, the
steps' temp root, and w/rt, the Perl suite's folder for its tmp_base "repo" cases and the
replay's copy of the recording's fixture tree), logs,
logs-out, gb (run.ps1's junction to Git for Windows) and python-<arch>. So the temp roots lie
inside the kit folder but outside the snapshot's work tree: a helper call there finds no repo
above its folder, as on a user's PC. kit-verify fails when a .git sits in a temp root or in any
folder above it (a kit unpacked inside some repo's work tree, or a --tmp in one), and then no
step runs. Every step gets w/t as TEMP, TMP and TMPDIR (a Windows run found
the suite's kept case folders in r/tmp). The Perl suite gets w/rt as its --repo-tmp
({repo_tmp}, in MSYS spelling for an MSYS program), so its tmp_base "repo" cases, and the two
child runs of its BH-6 self-test, which it passes on, keep no folder in the snapshot; each
replay step gets w/rt as helper-replay's --fixtures-tmp ({fixtures_tmp}, the C:/ form, for
the kit's own Python), so its copy of the recording's fixture tree ($FIX, about 1,039 files,
written for the whole step since the kit's fixtures always differ from recording.json in their
times) goes there too. w/rt lies beside w/t, not in it: Git for Windows mounts the temp root on
/tmp, and the helper's publish lint calls paths under /tmp ephemeral, which is why those cases
sit outside the system temp folder at all, as the fixtures sit outside it in the repo. One
writer still works in r/tmp, because it must: the replay, for the temp folder of each record
whose case's temp folder lay in the recording repo's tmp/ (flag tmp_in_repo, 378 of the d5
pair's 1,126; golden FORMAT.md). The helper runs git there and the record's test trace holds
those git lines, so that folder must lie in a git work tree whose tmp/ git ignores, as it did
when the records were made: the snapshot is such a work tree, the one they were made in (outside one, 23 of 27 such records failed on a missing
`git` trace line; the runbook's "Why the kit's snapshot is a git work tree").
helper-replay names each such folder replay-<8 characters> and removes it after its record
(kept only with --keep, which no kit step gives a tmp_in_repo record). Kept case folders pile
up in w until the tester deletes the kit folder; kit-verify's log counts the entries under w/t,
w/rt and r/tmp (outside r/tmp/golden) at each run's start, and the dry run watches r/tmp while
the steps run (only tmp/golden and replay-* folders may appear) and checks that nothing is left
there after them.

One run at a time: runkit.py holds a lock on DIR/w/run.lock while it runs (an OS lock that ends
with the process, so a closed window leaves none behind) and refuses a second run in the same
kit (exit 4); run.ps1 also refuses a second run of any kit while one runs (a named mutex of the
logon session), because Git for Windows' MSYS runtime shares its mount table and process table
between every MSYS process of the user.

It reads the kit's KIT.json and steps.json (this folder), checks every kit file against
kit/files.sha256 and its modification time against kit/files.mtime (to the second: the replay
compares fixture times) and that every file of the zip is here, the snapshot's .git files too
(KIT.json's zip_files and git_files: an unpack that stopped early fails), writes
the host facts, runs each step of steps.json once per variant it names (git-bash: Git for
Windows' bash, sh and Perl first on PATH; no-git-bash: every folder of a Git for Windows
install dropped from PATH), each with its own log and a time limit that
ends the whole process tree, masks the PC user's name, profile path, host and domain names
and SIDs in every file under logs/<run id>/ (sub-folders too: a step may write there through
{logs}, as the probes' PROBE_OUT does), and zips that folder into
logs-out/<name>-winkit-logs-<kit id>-<run id>.zip, the file the tester brings back. When the kit
check fails, no step runs (each is NOT RUN with that reason): the facts and the check's log are
zipped and the tester copies the zip again. With --accept-times (run.cmd -AcceptTimes) a kit
whose files all match their sums but not all their times still runs: kit-verify is WARN, the
run says how many times differ, and the baseline reads failures of records that read fixture times
with that in mind (for an unpack that loses times every time). Exit 0 when the run finished
(whatever the steps' results), 1 when the kit check failed, 2 on a usage error, 4 when another
run of this kit is running. Ctrl-C (or SIGTERM, or Ctrl-Break)
ends the running step's process tree, marks it STOPPED and the rest NOT RUN, and still masks and
zips the logs; closing the window instead loses that run's zip.

The {py} steps run as `{py} -X utf8`: python.org's embeddable Python has a ._pth file, which
makes it ignore the environment (PYTHONUTF8 too), and -X still works there.

--tmp DIR is the steps' temp root (TEMP, TMP, TMPDIR; default <kit>/w/t, beside the snapshot).
The replay pads its temp folders to the recorded path lengths, which works only from a root
shorter than the recorded one: on the PC <kit>/w/t is short (C:\winkit\w\t). The Mac dry run
(tools/windows-kit --dry-run) gives no --tmp either: its steps run under the unpacked kit's
<kit>/w/t, as the PC's do. The records were made under the Mac's system temp folder, and the
Perl helper takes only paths under its temp prefixes (macOS's /tmp and its per-user temp
folders) for temp paths, which neither machine's <kit>/w/t is [I: the likely cause]: the
records that fail under <kit>/w/t fail on both (a Windows run failed the same 9 the Mac fails, with
the same first FAIL line); steps.json's mac_fails lists them, each with a regex of each line
its failure prints (the replay runs with -v, so every difference prints), and the runbook lists
them as expected PC failures.

--mask-profile DIR is a folder masked as <PROFILE> besides the profile this process's own
environment names: the Mac dry run starts this file with a fake home (tools/windows-kit
--dry-run) and gives the real one here, so the masking matches the PC's. run.ps1 gives none.

--arch ARCH (amd64 or arm64) is the PC's own architecture as run.ps1 reads it from
Win32_Processor; without it, the environment's PROCESSOR_ARCHITEW6432, else
PROCESSOR_ARCHITECTURE. Those name the native architecture for a 32-bit (WOW64) Python only:
an x64 Python under emulation on an ARM64 PC reads amd64 there [I]. A difference between the
two is a note in the facts.

The same file runs on macOS or Linux for the kit builder's dry run (tools/windows-kit --dry-run):
there git-bash means /bin/sh, /bin/bash and the perl on PATH, and no-git-bash leaves PATH as it
is (the run says so: the variant is not simulated off Windows). Of Claude Code, runkit.py itself
runs `claude --version` alone (facts, on Windows; a version line, never a session); the probe
step is the only one that may start a Claude Code session, through the probe kit's own script,
and only with --probes and a model and an effort given (tools/windows-kit --check rule PROBES:
a step whose argv names claude or the probe kit needs optin:probes).

Nothing outside the kit folder is written or changed by the kit itself: temp folders go to
<kit>/w/t (TEMP, TMP and TMPDIR of every step) and <kit>/w/rt (the Perl suite's --repo-tmp and
the replay's --fixtures-tmp), but for the tmp_in_repo records' folders in r/tmp,
and the run reads the registry and the environment only. Every step but an opt-in one runs with
a home of its own (isolated_env: HOME, USERPROFILE and XDG_CONFIG_HOME in <kit>/w/iso/home, no
CLAUDE_* or ANTHROPIC_* name but CLAUDE_CODE_GIT_BASH_PATH, a stub claude first on PATH; on
Windows also APPDATA and LOCALAPPDATA in that home, no other value naming the tester's profile
but PATH, and the profile passed on as ISOLATE_REAL_PROFILE, which the home rule of
tools/lib/isolate.py and tests/helper/Isolate.pm adds to its real homes), so no
step's code can reach the tester's Claude Code settings or start a session. The opt-in probes run
the tester's normal Claude Code install and login; what the probe sessions write is
Claude Code's own doing. On Windows the run asks
that the PC not sleep while it lasts (keep_awake: a request of this process, no setting changes).

kit-verify also fails on a file the kit does not list outside r/tmp/ or under r/tmp/golden/ (an
older kit unpacked into the same folder leaves cases and records a step would run).

After each step whose log names a kept folder (helper-replay's, the scenario and case runners'
`# kept <path>`, run.pl's `# kept: <path> ...` and `# work dirs kept: <path> ...` in MSYS
spelling; only absolute paths count, kept_paths), the run lists each such folder
that lies in the kit folder (names, sizes, times; links and junctions not followed, a .git
folder's top level alone) in logs/<run id>/kept/, and quotes the start of the files the step's
kept_quote regexes name (write_kept); and at the end it
reads the System event log's power, clock-change and boot events from 120 s before the run's
start to its end with wevtutil qe (read-only) into logs/<run id>/events.txt (system_events; off
Windows a NOT READ line), each event's local Date labelled with its offset and its UTC SystemTime
(the same query in /f:xml) below it (utc_events). Both ride in the zip, masked as every log is, so the triage needs no
read on the PC (a run's kept folders and event log once never came back). RESULT.txt repeats the
events line and each listing's folder count.

Facts for the triage (01-facts.json): besides the host and its tools, the CPU count, the
device and inode numbers Python's os.stat gives the kit and the temp root against those Git
for Windows' stat prints (the replay keys files on them), Git Bash's mount table (its /tmp
mount and the noacl option), how the temp root reads as an MSYS path, the live MSYS processes,
and where a Claude Code that is not on PATH sits (the usual install folders, whether each
exists); before each git-bash step its log head names the live MSYS processes and the /tmp
mount again, with a WARN when the temp root does not read /tmp/... (another MSYS process set
the mount table first). A step whose REPLAY, SCENARIOS or CASES line passed with nothing run
(0 pass, 0 fail, no known red) shows PASS (0 run) in RESULT.txt.
"""
import base64, calendar, hashlib, io, json, ntpath, os, platform, re, shutil, signal, socket, subprocess, sys, time, zipfile, zlib

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
WINDOWS = os.name == "nt"
KIT_FORMAT = 1

VARIANTS = ("git-bash", "no-git-bash")
MAC = ("pass", "known-red", "run", "skip")    # what the kit builder's dry run on macOS expects of a step
TOKENS = ("py", "kit", "logs", "records", "name", "bash", "sh", "perl", "arch", "model", "effort", "max_turns", "variant",
          "windows_routed", "reference", "repo_tmp", "fixtures_tmp")
STEP_KEYS = {"id", "title", "variants", "argv", "env", "needs", "timeout_s", "long", "mac", "mac_fails", "mac_skipped",
             "kept_quote", "serves"}
NEED_KINDS = ("file:", "optin:")
OPTINS = ("probes", "session")    # session: run.ps1 -Session (the port's round): real Claude Code, a stand-in model
RECORDS = "tmp/golden"
SNAPSHOT = "r"    # the kit folder's snapshot of the repo: a git work tree of its own, where the steps run
SKIP_TOP = ("logs", "logs-out", "w", "gb")   # a run's additions beside the snapshot (gb: run.ps1's junction)
LOCK_EXIT = 4


# ------------------------------------------------------------------------- steps.json

def scenarios_kind_problems(where, a):
    """A --scenarios step with a cmd= --helper gives the --helper-kind of that helper: perl for
    Git for Windows' bash.exe running the sh shim ({bash} ...), native for a .exe. With none, or
    the wrong one, the native-only scenarios (w-lock-4-native-meets-perl-record, from R2;
    pf-run-ms-deadline) would print NOT RUN in the native step, or run under Perl, and the step
    would stay green. A native step gives --round (the round of the build the kit carries), which
    gates the scenarios written ahead and makes a lost subcommand FAIL (tools/lib/scenarios.py
    expected_ported); a Perl step gives none, or RW (which runs every scenario, the RW W-LOCK-4
    ones included)."""
    i = a.index("--helper") + 1
    h = a[i] if i < len(a) else ""
    if not h.startswith("cmd="):
        return []
    first = (h[4:].split() or [""])[0]
    want = "perl" if first == "{bash}" else "native" if first.lower().endswith(".exe") else None
    k = a.index("--helper-kind") + 1 if "--helper-kind" in a else None
    got = a[k] if k is not None and k < len(a) else None
    if want is None:
        return ["STEPS {}: --scenarios with --helper {!r}: the kit cannot tell its kind (want {{bash}} <the sh shim> "
                "for perl, or a .exe for native)".format(where, h)]
    if got is None:
        return ["STEPS {}: --scenarios with a cmd= --helper and no --helper-kind perl|native (want {}): a scenario "
                "that needs the native helper would never run, or would run under Perl".format(where, want)]
    if got != want:
        return ["STEPS {}: --helper-kind {} for --helper {!r}, want {} ({{bash}} runs the Perl helper through the "
                "sh shim, a .exe is the native helper)".format(where, got, h, want)]
    rnd = step_round(a)
    if want == "native" and not rnd:
        return ["STEPS {}: --scenarios with a native helper and no --round R (the round of the build the kit carries): "
                "a subcommand the build should port that answers `not yet ported` would print NOT RUN, and the "
                "scenarios that drive only hook would FAIL before slice C".format(where)]
    if want == "perl" and rnd and rnd != "RW":
        return ["STEPS {}: --round {} with the Perl helper: Perl runs every scenario now, and a round below RW would "
                "leave those written ahead for a later round NOT RUN".format(where, rnd)]
    return []


def step_round(a):
    """The value of a step argv's --round, or None."""
    r = a.index("--round") + 1 if "--round" in a else None
    return a[r] if r is not None and r < len(a) else None


def native_helper(a):
    """True when a step argv's --helper is the kit's native .exe (cmd=<...>.exe)."""
    i = a.index("--helper") + 1 if "--helper" in a else None
    h = a[i] if i is not None and i < len(a) else ""
    return h.startswith("cmd=") and (h[4:].split() or [""])[0].lower().endswith(".exe")


def records_round_problems(where, a):
    """A --records step against the native .exe gives --round (the round of the build the kit
    carries): without it every record replays, and a build that ports only its round's slices
    FAILs all the others with `<sub>: not yet ported` (R0b's ports none: about 1,100 tool-made
    FAILs). A Perl replay gives none (it replays every record), or RW."""
    rnd = step_round(a)
    if native_helper(a) and not rnd:
        return ["STEPS {}: --records with the native helper and no --round R (the round of the build the kit "
                "carries): every record outside the round's slices would FAIL with `not yet ported`".format(where)]
    if not native_helper(a) and rnd and rnd != "RW":
        return ["STEPS {}: --round {} with the Perl helper: a Perl replay replays every record, and a round below RW "
                "would leave records out".format(where, rnd)]
    return []


def regex_ok(text):
    """Whether text is a regular expression Python can compile."""
    try:
        re.compile(text)
    except re.error:
        return False
    return True


def work_folder_problems(where, a):
    """D-15's rule for a step's work folders: a record replay (tools/helper-replay --records)
    gives --fixtures-tmp {fixtures_tmp}, so the copy of the recording's fixture tree goes to the
    kit's w/rt and not to the snapshot's r/tmp; {repo_tmp} (MSYS spelling under git-bash) goes
    only to an MSYS program (a {perl}, {sh} or {bash} step), {fixtures_tmp} (the C:/ form) only
    to a {py} one: Python reads /c/winkit/w/rt as C:\\c\\winkit\\w\\rt."""
    out = []
    first = a[0] if a else ""
    if any(w == "tools/helper-replay" for w in a) and "--records" in a:
        i = a.index("--fixtures-tmp") if "--fixtures-tmp" in a else -1
        if i < 0 or i + 1 >= len(a) or a[i + 1] != "{fixtures_tmp}":
            out.append("STEPS {}: a record replay gives --fixtures-tmp {{fixtures_tmp}} (D-15: its copy of the "
                       "recording's fixture tree goes to the kit's w/rt, not the snapshot's r/tmp)".format(where))
    if any("{repo_tmp}" in w for w in a) and first not in ("{perl}", "{sh}", "{bash}"):
        out.append("STEPS {}: {{repo_tmp}} is the MSYS spelling under git-bash, for a {{perl}}, {{sh}} or {{bash}} step; "
                   "a {{py}} step takes {{fixtures_tmp}}".format(where))
    if any("{fixtures_tmp}" in w for w in a) and first != "{py}":
        out.append("STEPS {}: {{fixtures_tmp}} is the C:/ form, for a {{py}} step; an MSYS program takes "
                   "{{repo_tmp}}".format(where))
    return out


def load_steps(path):
    """(steps, problems): the steps of steps.json and one 'STEPS ...' line per problem."""
    problems = []
    try:
        with open(path, encoding="utf-8") as f:
            doc = json.load(f)
    except (OSError, ValueError) as e:
        return [], ["STEPS {}: {}".format(os.path.basename(path), e)]
    steps = doc.get("steps") if isinstance(doc, dict) else None
    if not isinstance(steps, list) or not steps:
        return [], ["STEPS no 'steps' list"]
    seen = set()
    native_rounds = {}    # step id: the --round of a step that runs the native .exe
    for i, s in enumerate(steps):
        where = "step {}".format(i + 1)
        if not isinstance(s, dict):
            problems.append("STEPS {}: not an object".format(where))
            continue
        sid = s.get("id")
        if not isinstance(sid, str) or not re.match(r"^[a-z0-9][a-z0-9-]*$", sid):
            problems.append("STEPS {}: id {!r} is not lower-case words with -".format(where, sid))
            continue
        where = "step " + sid
        if sid in seen:
            problems.append("STEPS {}: id used twice".format(where))
        seen.add(sid)
        for k in sorted(set(s) - STEP_KEYS):
            problems.append("STEPS {}: unknown key {!r}".format(where, k))
        for k in ("title", "serves"):
            if not isinstance(s.get(k), str) or not s.get(k).strip():
                problems.append("STEPS {}: no {}".format(where, k))
        v = s.get("variants")
        if not isinstance(v, list) or not v or any(x not in VARIANTS for x in v) or len(set(v)) != len(v):
            problems.append("STEPS {}: variants {!r}: want a list of {}".format(where, v, " / ".join(VARIANTS)))
        a = s.get("argv")
        if not isinstance(a, list) or not a or not all(isinstance(x, str) and x for x in a):
            problems.append("STEPS {}: argv is not a list of words".format(where))
            a = []
        if "--scenarios" in a and "--helper" in a:
            problems += scenarios_kind_problems(where, a)
        if "--records" in a:
            problems += records_round_problems(where, a)
        problems += work_folder_problems(where, a)
        if native_helper(a) and step_round(a):
            native_rounds[sid] = step_round(a)
        env = s.get("env", {})
        if not isinstance(env, dict) or not all(isinstance(k, str) and isinstance(x, str) for k, x in env.items()):
            problems.append("STEPS {}: env is not an object of strings".format(where))
            env = {}
        for w in list(a) + list(env.values()):
            for t in re.findall(r"\{([^{}]*)\}", w):
                if t not in TOKENS:
                    problems.append("STEPS {}: unknown token {{{}}} in {!r}".format(where, t, w))
        needs = s.get("needs", [])
        if not isinstance(needs, list):
            problems.append("STEPS {}: needs is not a list".format(where))
            needs = []
        for n in needs:
            if not isinstance(n, str) or not n.startswith(NEED_KINDS):
                problems.append("STEPS {}: need {!r}: want file:<kit path> or optin:<word>".format(where, n))
            elif n.startswith("optin:") and n[6:] not in OPTINS:
                problems.append("STEPS {}: need {!r}: the opt-ins are {}".format(where, n, ", ".join(OPTINS)))
        t = s.get("timeout_s")
        if not isinstance(t, int) or isinstance(t, bool) or not 1 <= t <= 6 * 3600:
            problems.append("STEPS {}: timeout_s {!r}: want whole seconds, 1 to 21600".format(where, t))
        if s.get("mac") not in MAC:
            problems.append("STEPS {}: mac {!r}: want one of {}".format(where, s.get("mac"), ", ".join(MAC)))
        mf = s.get("mac_fails", {})
        replay = "--records" in a

        def one_regex(v):
            return isinstance(v, str) and bool(v) and regex_ok(v)

        def block_regexes(v):
            return isinstance(v, list) and bool(v) and all(one_regex(x) for x in v)
        if not isinstance(mf, dict) or not all(isinstance(x, str) and x.strip() == x and x for x in mf) \
                or not all(block_regexes(v) if replay else one_regex(v) for v in mf.values()):
            problems.append("STEPS {}: mac_fails is not an object of names, each with its failure (a replay step: a "
                            "list of regexes, one per line the record's failure prints, its FAIL line's text after "
                            "the id and then each continuation line; a known-red step: a regex of a line of its first "
                            "failing step)".format(where))
        elif mf and not ((s.get("mac") == "pass" and "--records" in a) or s.get("mac") == "known-red"):
            problems.append("STEPS {}: mac_fails is for a replay step (--records) whose mac is pass, or a known-red "
                            "step".format(where))
        elif mf and "--records" in a and any(not re.match(r"^.+/\d+/\d+p?$", x) or re.search(r"#\d+/\d+/\d+p?$", x)
                                             for x in mf):
            problems.append("STEPS {}: mac_fails of a replay step names records as <case>/<call>/<n> (the replay's "
                            "id without the case's #number)".format(where))
        ms = s.get("mac_skipped")
        if mf and replay and (not isinstance(ms, int) or isinstance(ms, bool) or ms < 0):
            problems.append("STEPS {}: mac_skipped {!r}: a replay step with mac_fails gives the number of records its "
                            "REPLAY line counts as skipped on the Mac, a whole number".format(where, ms))
        elif "mac_skipped" in s and not (mf and replay):
            problems.append("STEPS {}: mac_skipped is for a replay step with mac_fails".format(where))
        if not isinstance(s.get("long", False), bool):
            problems.append("STEPS {}: long is not true or false".format(where))
        kq = s.get("kept_quote", [])
        if not isinstance(kq, list) or not all(one_regex(x) for x in kq):
            problems.append("STEPS {}: kept_quote is not a list of regexes (each matched against a path below a kept "
                            "folder, / between parts: the files whose start the kept listing quotes)".format(where))
    if len(set(native_rounds.values())) > 1:
        # one build, one round: a run that raised one step's round and not the other's would
        # run a step fail-open (a lost subcommand NOT RUN) or fail-closed on what is not ported
        problems.append("STEPS the native steps give different rounds ({}): the kit carries one build, so every "
                        "native step gives its round".format(", ".join("{} {}".format(k, v) for k, v in sorted(native_rounds.items()))))
    return steps, problems


def fill(word, tokens):
    return re.sub(r"\{([a-z_]+)\}", lambda m: tokens[m.group(1)], word)


# ------------------------------------------------------------------------- masking

def env_get(env, key, default=""):
    """env[key], else the value of a key that differs only in letter case: on Windows
    os.environ's keys are upper case (ONEDRIVE, PROGRAMFILES), so a copy of it has no 'OneDrive'."""
    if key in env:
        return env[key]
    k = key.upper()
    if k in env:
        return env[k]
    for x, v in env.items():
        if x.upper() == k:
            return v
    return default


def _forms(value):
    """The case forms of a value that a masking pass looks for."""
    return sorted({value, value.lower(), value.upper()}, key=len, reverse=True)


def _short_path(p):
    if not WINDOWS:
        return None
    try:
        import ctypes
        buf = ctypes.create_unicode_buffer(1024)
        n = ctypes.windll.kernel32.GetShortPathNameW(p, buf, 1024)
        return buf.value if 0 < n < 1024 else None
    except Exception:
        return None


def code_pages():
    """The encodings a Windows tool may print in besides UTF-8: UTF-16LE, the ANSI and the OEM
    code page (cp1251 and cp866 for a Cyrillic user name, for example)."""
    out = ["utf-16-le"]
    if WINDOWS:
        try:
            import ctypes
            for f in (ctypes.windll.kernel32.GetACP, ctypes.windll.kernel32.GetOEMCP):
                out.append("cp{}".format(f()))
        except Exception:
            pass
    return out


# The boundary rule of a private name (Masker; run.ps1's Hide reads it the same way; the
# examples are for a user named mark):
# - everywhere, a name is masked as a whole word: no letter, digit, _ or - next to it
#   ("user" in "by user." and "D:\data\user\x"; not in "username", "user_x", "user-path",
#   "USERPROFILE", "is_admin", "trademark");
# - in a path-like token, every character but a letter or digit next to it is a boundary (a -,
#   a _, a .): "/tmp/claude-mark/x", "/tmp/claude_mark/x", "C:\x\build-DESKTOP-ABC123\y",
#   "x:-tmp-mark-p"; not "/x/marker/y", "/x/mark2/y", "/x/testing-y/z". So a file test_x.py in a
#   path is masked for a user named test: masking too much there is the price of masking a
#   folder name such as claude_<user> at all;
# - the dash spelling of each path (its profile above all: -Users-<user>, C--Users-<user>, and
#   without its head, Users-<user>) is a long, specific string, masked everywhere where no
#   letter or digit touches it ("id:-Users-<user>-proj", "cwd=Users-<user>-proj"; not
#   "-Users-<user>2-proj", another account). (The kit's LOCAL lint refuses a real name in the
#   dash spelling of a profile, so these examples spell the name <user>.)
# A token is a run of characters between blanks, quotes, `, <, >, |, comma, ;, brackets and =.
# It is path-like when it holds a / or \, or holds a path spelled in one folder name as Claude
# Code and other tools spell it, every character but a letter or digit as - (-Users-<user>-proj
# on macOS, C--Users-<user>-proj on Windows): a "-" or a drive letter and "--" at the token's
# start or after a character that is neither a letter, digit, _ nor - ("project:-Users-..."),
# not "--" (an option) and not a - inside a word ("native-mark").
# Besides, each path and each name is also looked for in that dash spelling itself (the profile
# folder of Zebulon Q as C--Users-<Zebulon-Q>, a name mark.smith as mark-smith), as a name.
# A Mac dry run found the gap: a scratch folder -Users-<user>-... kept the user name.
TOKEN_DELIMS = " \t\r\n\f\v\"'`<>|,;()[]{}="
PATH_HEAD = re.compile(r"(?<![\w-])(?:[A-Za-z]-)?-(?!-)")   # after a mask token too (its last byte is \x01)


def path_like(tok):
    """tok (str) is a path-like token of the boundary rule above: it holds a slash or a
    backslash, or a path spelled in one folder name (-Users-..., C--Users-...) at its start or
    after a character that is neither a letter, digit, _ nor - (a mask token's too)."""
    return "/" in tok or "\\" in tok or PATH_HEAD.search(tok) is not None


def headless(f):
    """A path's dash spelling f without its head (-Users-<user> and C--Users-<user>:
    Users-<user>), or None when what is left is one folder name (a name, not a path: the rule's
    whole-word part reads it)."""
    h = re.sub(r"\A(?:[A-Za-z]-)?-+", "", f)
    if h == f or len(h) < 4 or not re.search(r"[A-Za-z0-9]-+[A-Za-z0-9]", h):
        return None
    return h


def dash_form(v):
    """v as a path spelled in one folder name (every character but an ASCII letter or digit as -),
    or None when that is v itself or keeps no ASCII letter or digit of v's last part (a non-ASCII
    user name: the profile folder of Ivan in Cyrillic is C--Users-----, which names nobody)."""
    f = re.sub(r"[^A-Za-z0-9]", "-", v)
    last = re.split(r"[\\/]", v.rstrip("\\/"))[-1]
    if f == v or len(f) < 2 or not re.search(r"[A-Za-z0-9]", last):
        return None
    return f


class _Name:
    """One private name as the boundary rule reads it, in one encoding: word, the whole-word
    regex; loose, the regex that only a letter or digit next to it stops; tokens, a regex whose group 1 is a token (for
    UTF-16LE every other match is one 2-byte unit, so tokens stay aligned); decode, a token as
    text for path_like. subn and search answer as a compiled regex's do."""

    def __init__(self, word, loose, tokens, decode):
        self.word, self.loose, self.tokens, self.decode = word, loose, tokens, decode

    def _rx(self, tok):
        return self.loose if path_like(self.decode(tok)) else self.word

    def subn(self, repl, text):
        if not self.loose.search(text):
            return text, 0
        n = [0]

        def one(m):
            tok = m.group(1)
            if tok is None:
                return m.group(0)
            out, k = self._rx(tok).subn(lambda _m: repl, tok)
            n[0] += k
            return out
        return self.tokens.sub(one, text), n[0]

    def search(self, text):
        if not self.loose.search(text):
            return None
        for m in self.tokens.finditer(text):
            tok = m.group(1)
            if tok is not None:
                hit = self._rx(tok).search(tok)
                if hit:
                    return hit
        return None


_D = re.escape(TOKEN_DELIMS)
_DB = _D.encode("ascii")
TOKENS_TEXT = re.compile("([^{0}]+)".format(_D))
TOKENS_BYTE = re.compile(b"([^" + _DB + b"]+)")
TOKENS_U16 = re.compile(b"((?:(?![" + _DB + b"]\x00)..)+)|..", re.S)


class Masker:
    """Replaces the private values of this machine in log bytes: the profile path in every
    spelling a log may hold (\\ or /, doubled \\ as in JSON, C: or MSYS /c, 8.3 short form, the
    dash spelling of a folder name, which is masked wherever no letter or digit touches it), the
    user, host and domain names (case-insensitive, by the boundary rule above: a whole word, and
    in a path-like token also next to a -, _ or other mark, so a user named User leaves
    USERPROFILE, user_x and a plain user-path alone, one named Admin leaves is_admin alone, and
    one named mark is masked in /tmp/claude_mark/x but not in /x/marker; a one-character name is
    not masked, the profile path still is), and Windows SIDs. Values are looked for in
    UTF-8 and, as bytes, in UTF-16LE and the ANSI and OEM code pages. counts holds how many of each token the last mask() call put in.

    The profile path (USERPROFILE, HOME, HOMEPATH and the 8.3 form) is <PROFILE>. A folder of
    LOCALAPPDATA or APPDATA that lies under the profile is masked through it, so the rest of its
    path stays written out (<PROFILE>\\AppData\\Local\\Programs\\...); one outside the profile
    gets a token of its own (<LOCALAPPDATA>, <APPDATA>), so a masked path never reads as if it sat
    right under the profile. A OneDrive folder (OneDrive, OneDriveConsumer, OneDriveCommercial) is
    <ONEDRIVE> whole wherever it lies: OneDrive for Business names its folder "OneDrive - <the
    organization>", a name the logs must not keep; so that folder's own name alone is <ONEDRIVE>
    too, as a whole word (a plain "OneDrive" is not masked so). A path or name with a blank is
    also masked as a URL spells it (%20 for each blank, as in a file:// link)."""

    SID = re.compile(r"S-1-5-21(?:-\d+){3,4}")
    WORD = r"[\w-]"    # what a whole-word name may not touch (\w is Unicode in a str pattern)
    WORD_B = rb"[A-Za-z0-9_\-]"
    LOOSE = r"[^\W_]"   # what a name in a path-like token may not touch: a letter or digit (the boundary rule)
    LOOSE_B = rb"[A-Za-z0-9]"
    PROFILE_KEYS = ("USERPROFILE", "HOME", "HOMEPATH")
    OWN_TOKEN = (("LOCALAPPDATA", "<LOCALAPPDATA>"), ("APPDATA", "<APPDATA>"), ("OneDrive", "<ONEDRIVE>"),
                 ("OneDriveConsumer", "<ONEDRIVE>"), ("OneDriveCommercial", "<ONEDRIVE>"))

    @staticmethod
    def _under(p, folder):
        """p is folder or lies under it (any separator, any letter case)."""
        a = re.sub(r"[\\/]+", "/", p).rstrip("/").lower()
        b = re.sub(r"[\\/]+", "/", folder).rstrip("/").lower()
        return bool(b) and (a == b or a.startswith(b + "/"))

    def __init__(self, env=None, extra_names=(), extra_paths=(), encodings=None):
        env = os.environ if env is None else env
        paths, names = {p: "<PROFILE>" for p in extra_paths}, {}

        def usable(v):
            return len(v.strip("\\/")) >= 4 and re.search(r"[\\/]", v)
        for k in self.PROFILE_KEYS:
            v = env_get(env, k)
            if usable(v):
                paths.setdefault(v.rstrip("\\/"), "<PROFILE>")
        prof = env_get(env, "USERPROFILE") or env_get(env, "HOME")
        sp = _short_path(prof) if prof else None
        if sp and sp != prof:
            paths.setdefault(sp.rstrip("\\/"), "<PROFILE>")
        profiles = [p for p, t in paths.items() if t == "<PROFILE>"]
        for k, tok in self.OWN_TOKEN:
            v = env_get(env, k)
            whole = tok == "<ONEDRIVE>"   # its folder name may hold the organization's name
            if usable(v) and (whole or not any(self._under(v, p) for p in profiles)):
                paths.setdefault(v.rstrip("\\/"), tok)
                sv = _short_path(v) if whole else None
                if sv and sv != v:
                    paths.setdefault(sv.rstrip("\\/"), tok)
        for k, tok in (("USERNAME", "<USER>"), ("USER", "<USER>"), ("LOGNAME", "<USER>"),
                       ("COMPUTERNAME", "<HOST>"), ("HOSTNAME", "<HOST>"), ("USERDOMAIN", "<DOMAIN>"),
                       ("USERDNSDOMAIN", "<DOMAIN>"), ("LOGONSERVER", "<HOST>")):
            v = env_get(env, k).strip("\\")
            if v and v.upper() != "WORKGROUP":
                names.setdefault(v, tok)
        for v, tok in extra_names:
            names.setdefault(v, tok)
        for k, tok in self.OWN_TOKEN:   # a OneDrive folder's own name alone
            seg = re.split(r"[\\/]", env_get(env, k).rstrip("\\/"))[-1] if tok == "<ONEDRIVE>" else ""
            if seg and seg.lower() not in ("onedrive", "onedriveconsumer", "onedrivecommercial"):
                names.setdefault(seg, tok)
        # each value with a blank also as a URL spells it (a file:// link: %20), longest first below
        for d in (paths, names):
            for v, tok in list(d.items()):
                if " " in v:
                    d.setdefault(v.replace("%", "%25").replace(" ", "%20"), tok)
        if prof:
            base = re.split(r"[\\/]", prof.rstrip("\\/"))[-1]
            if base:
                names.setdefault(base, "<USER>")
        # each path and name also in its dash spelling (the boundary rule above), as a name; a
        # path's, with and without its head, wherever no letter or digit touches it
        self.everywhere = set()
        for d in (paths, names):
            for v, tok in list(d.items()):
                f = dash_form(v) if "%" not in v else None
                if f:
                    names.setdefault(f, tok)
                    if d is paths:
                        h = headless(f)
                        for x in (f, h) if h else (f,):
                            names.setdefault(x, tok)
                            self.everywhere.add(x.lower())
        self.paths = sorted(((p, t) for p, t in paths.items() if p), key=lambda x: -len(x[0]))
        self.names = sorted(((v, t) for v, t in names.items() if len(v) >= 2), key=lambda x: -len(x[0]))
        self.encodings = code_pages() if encodings is None else list(encodings)
        self.rx = []
        # a OneDrive folder's paths, then its own name, before any other path or name: a shorter
        # path (the profile, a consumer OneDrive folder) must not cut a business folder's name in two
        # (the OneDrive ones longest first, paths and names together)
        ev = self.everywhere
        od = sorted([(len(p), self._path_rx(p), tok) for p, tok in self.paths if tok == "<ONEDRIVE>"] +
                    [(len(v), self._name_rx(v, v.lower() in ev), tok) for v, tok in self.names if tok == "<ONEDRIVE>"],
                    key=lambda x: -x[0])
        self.rx = [(rx, tok) for _n, rx, tok in od]
        self.rx += [(self._path_rx(p), tok) for p, tok in self.paths if tok != "<ONEDRIVE>"]
        self.rx += [(self._name_rx(v, v.lower() in ev), tok) for v, tok in self.names if tok != "<ONEDRIVE>"]
        self.counts = {}

    @classmethod
    def _name_rx(cls, v, everywhere=False):
        """A name by the boundary rule above, in any letter case: a whole word (not next to a
        letter, digit, _ or -), and in a path-like token also next to a -, _ or other mark. A name
        that holds a token's delimiter (a blank: "Zebulon Q") stands in no one token: a whole word
        only. everywhere (a path's dash spelling): wherever no letter or digit touches it."""
        loose = re.compile(r"(?<!{0}){1}(?!{0})".format(cls.LOOSE, re.escape(v)), re.I)
        if everywhere:
            return loose
        word = re.compile(r"(?<!{0}){1}(?!{0})".format(cls.WORD, re.escape(v)), re.I)
        if any(c in TOKEN_DELIMS for c in v):
            return word
        return _Name(word, loose, TOKENS_TEXT, lambda t: t)

    @staticmethod
    def _path_rx(p):
        parts = [x for x in re.split(r"[\\/]+", p) if x]
        sep = r"[\\/]+"
        head = ""
        if parts and re.match(r"^[A-Za-z]:$", parts[0]):
            d = parts.pop(0)[0]
            head = r"(?:{0}:|/{0}(?=[\\/]))".format("[{}{}]".format(d.lower(), d.upper()))
        body = sep.join(re.escape(x) for x in parts)
        lead = "" if head else r"[\\/]*"
        return re.compile(head + (sep if head else lead) + body + r"(?![A-Za-z0-9_.~-])", re.I)

    def _byte_pairs(self):
        """(bytes regex, token bytes, token) for the encodings other than UTF-8: a path as it is,
        a name by the boundary rule above (no ASCII letter, digit, _ or - next to it, in UTF-16LE
        one followed by a zero byte; in a path-like token only a letter or digit stops it; a path's
        dash spelling everywhere so)."""
        out = set()
        for enc in self.encodings:
            u16 = enc == "utf-16-le"
            for v, tok, is_name in [(p, t, False) for p, t in self.paths] + [(n, t, True) for n, t in self.names]:
                ev = is_name and v.lower() in self.everywhere
                for form in _forms(v):
                    try:
                        b, t = form.encode(enc), tok.encode(enc)
                    except (UnicodeError, LookupError):
                        continue
                    if enc != "utf-16-le" and b == form.encode("utf-8"):
                        continue    # an ASCII value: the UTF-8 pass has it
                    z = b"\x00" if u16 else b""
                    w, lw = self.WORD_B + z, self.LOOSE_B + z
                    whole = not is_name or ev or any(c in TOKEN_DELIMS for c in form)
                    looser = b"(?<!" + lw + b")" + re.escape(b) + b"(?!" + lw + b")"
                    out.add((looser if ev else b"(?<!" + w + b")" + re.escape(b) + b"(?!" + w + b")" if is_name
                             else re.escape(b),
                             None if whole else looser, u16, t, tok, len(b)))
        pairs = []
        for rx, loose, u16, t, tok, _ in sorted(out, key=lambda x: -x[5]):
            if loose is None:
                pairs.append((re.compile(rx), t, tok))
            else:
                dec = (lambda x: x.decode("utf-16-le", "replace")) if u16 else (lambda x: x.decode("latin-1"))
                pairs.append((_Name(re.compile(rx), re.compile(loose), TOKENS_U16 if u16 else TOKENS_BYTE, dec), t, tok))
        return pairs

    TOKENS = ("<PROFILE>", "<USER>", "<HOST>", "<DOMAIN>", "<SID>", "<LOCALAPPDATA>", "<APPDATA>", "<ONEDRIVE>")

    def mask(self, data):
        # Each pass writes a sentinel of control bytes, not the token: a later pass for a name
        # such as USER or Host must not match inside a token an earlier one wrote.
        counts = {}
        sent = {}
        text = data.decode("utf-8", "surrogateescape")
        for rx, tok in self.rx + [(self.SID, "<SID>")]:
            k = "\x01\x02" + chr(3 + self.TOKENS.index(tok)) + "\x0f\x02\x01"
            sent[k.encode("ascii")] = tok.encode("utf-8")
            text, n = rx.subn(k, text)
            counts[tok] = counts.get(tok, 0) + n
        data = text.encode("utf-8", "surrogateescape")
        encs = list(self.encodings)
        for rx, t, tok in self._byte_pairs():
            k = None
            for i, enc in enumerate(encs):
                try:
                    if tok.encode(enc) == t:
                        k = b"\x01\x02" + bytes([3 + self.TOKENS.index(tok), 0x10 + i]) + b"\x02\x01"
                        break
                except (UnicodeError, LookupError):
                    pass
            k = k or b"\x01\x02" + bytes([3 + self.TOKENS.index(tok), 0x0e]) + b"\x02\x01"
            sent.setdefault(k, t)
            data, n = rx.subn(k, data)
            counts[tok] = counts.get(tok, 0) + n
        for k, t in sent.items():
            data = data.replace(k, t)
        self.counts = {k: v for k, v in counts.items() if v}
        return data

    def leaks(self, data):
        """The labels of the private values still in data after mask(): none, unless a value
        hides in a form the masker does not know."""
        found = []
        toks = self.TOKENS
        text = data.decode("utf-8", "surrogateescape")
        for t in toks:    # a name such as USER is part of a token: look past the tokens
            text = text.replace(t, "\x00")
        for rx, tok in self.rx:
            if rx.search(text):
                found.append(tok)
        if self.SID.search(text):
            found.append("<SID>")
        for t in toks:
            for enc in ["utf-8"] + self.encodings:
                try:
                    data = data.replace(t.encode(enc), b"\x00")
                except (UnicodeError, LookupError):
                    pass
        for rx, t, tok in self._byte_pairs():
            if rx.search(data):
                found.append(tok)
        return sorted(set(found))


# ------------------------------------------------------------------------- the host

def which(cmd, path):
    return shutil.which(cmd, path=path)


def norm_dir(p, mod=os.path):
    """p normalised by the path module mod (ntpath on Windows: \\ for /, lower case)."""
    return mod.normcase(mod.normpath(p)).rstrip("\\/")


def drop_dirs(path, roots, sep=None, mod=os.path):
    """PATH without every entry that is one of roots or under one. mod is the path module
    (os.path here; the unit tests pass ntpath to run the Windows form on any host: ; between
    entries, \\ or /, any letter case); sep defaults to mod.pathsep."""
    sep = sep or mod.pathsep
    rs = [norm_dir(r, mod) for r in roots if r]
    keep = []
    for e in path.split(sep):
        if not e:
            continue
        n = norm_dir(e.strip('"'), mod)
        if any(n == r or n.startswith(r + mod.sep) or n.startswith(r + "/") for r in rs):
            continue
        keep.append(e)
    return sep.join(keep)


ARCHES = ("amd64", "arm64")


def machine_arch(env):
    """amd64 or arm64 (or the raw word). On Windows from PROCESSOR_ARCHITEW6432, else
    PROCESSOR_ARCHITECTURE: the native one for a WOW64 (32-bit) Python only; an x64 Python under
    emulation on ARM64 reads amd64 [I], so run.ps1 passes --arch from Win32_Processor."""
    if WINDOWS:
        a = env.get("PROCESSOR_ARCHITEW6432") or env.get("PROCESSOR_ARCHITECTURE") or ""
    else:
        a = platform.machine()
    a = a.lower()
    return {"x86_64": "amd64", "amd64": "amd64", "aarch64": "arm64", "arm64": "arm64"}.get(a, a or "unknown")


def git_roots(env, given=None):
    """Folders that may hold a Git for Windows install, the given one first."""
    out = []
    for r in [given, os.path.join(env_get(env, "ProgramFiles", r"C:\Program Files"), "Git"),
              os.path.join(env_get(env, "ProgramFiles(x86)", r"C:\Program Files (x86)"), "Git"),
              os.path.join(env_get(env, "LOCALAPPDATA"), "Programs", "Git") if env_get(env, "LOCALAPPDATA") else None]:
        if r and r not in out:
            out.append(r)
    return out


# what a step that is not opt-in never inherits (an earlier incident: a planted hook run
# with the real HOME wiped the tester's user settings): CLAUDE_CONFIG_DIR, CLAUDECODE and every
# other CLAUDE_* and ANTHROPIC_* name; CLAUDE_CODE_GIT_BASH_PATH stays (a program's place, which
# the cases' Windows entry reads, not a setting)
STEP_STRIP = re.compile(r"^(?:CLAUDE_|ANTHROPIC_|CLAUDECODE$)")
STEP_KEEP = ("CLAUDE_CODE_GIT_BASH_PATH",)
STUB_TAG = "winkit stub: a claude call from a step ends here"
# the tester's profile, passed on to a step (tools/lib/isolate.py and tests/helper/Isolate.pm add
# it to their real homes: inside a step HOME and USERPROFILE name only the stand-in home)
REAL_PROFILE_KEY = "ISOLATE_REAL_PROFILE"


def real_profile(env):
    """The tester's profile folder on Windows: this runkit's own USERPROFILE (run.ps1 starts it
    with the tester's environment; NOCHANGE allows no registry module here, and the step's
    isolate.py and Isolate.pm read the profile Windows keeps themselves); None off Windows or
    when it names none."""
    return (env_get(env, "USERPROFILE") or None) if WINDOWS else None


def drop_profile_parts(value, prof, sep=";"):
    """value without the sep-separated parts that name a path in prof (its text, any letter case,
    \\ or /, at a part boundary; a path inside a longer word too: --x=<prof>\\y), or None when no
    part is left: what the home rule inside a step would refuse once it knows the profile."""
    low = prof.replace("/", "\\").rstrip("\\").lower()
    rx = re.compile(re.escape(low) + r"(?=$|[\\\"' ;,=])")
    keep = [x for x in value.split(sep) if not rx.search(x.replace("/", "\\").lower())]
    return sep.join(keep) if keep else None


def isolated_env(env, kit, report=None):
    """env for a step that is not opt-in: HOME, USERPROFILE and XDG_CONFIG_HOME in
    <kit>/w/iso/home (made), no STEP_STRIP name but STEP_KEEP, and <kit>/w/iso/stub-bin first on
    PATH, whose claude (and claude.cmd on Windows) appends a line to stub-bin/claude-called there
    and exits 1; on Windows the PATH folders holding a claude.exe are dropped (CreateProcess finds
    no claude.cmd). On Windows also: the tester's profile (real_profile) passed on as
    ISOLATE_REAL_PROFILE, so the home rule inside the step knows it as a real home; APPDATA and
    LOCALAPPDATA in w/iso/home/AppData/Roaming and Local (made), HOMEDRIVE and HOMEPATH naming
    w/iso/home; and every other value's part that names a path in the profile dropped (PATH,
    STEP_KEEP, the stand-in home's names and the temp root's stay), as tools/lib/isolate.py's
    env() drops one in a real home. All of it in the kit folder (fixed names: windows-kit's
    KITONLY wants literal parts; the kit deletes nothing, so the home carries over from one run to
    the next). report, a dict when given, gets what was done for the profile (step_env_note):
    profile (one was passed on), dropped (the names whose value named only the profile) and cut
    (the names that kept their other parts)."""
    home = os.path.join(kit, "w", "iso", "home")
    stubs = os.path.join(kit, "w", "iso", "stub-bin")
    os.makedirs(os.path.join(kit, "w", "iso", "home", ".config"), exist_ok=True)
    os.makedirs(os.path.join(kit, "w", "iso", "stub-bin"), exist_ok=True)
    mark = os.path.join(stubs, "claude-called")
    # made executable as it is made (os.open's mode; a later run keeps it): a PATH lookup wants the x bit
    fd = os.open(os.path.join(kit, "w", "iso", "stub-bin", "claude"), os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o755)
    with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as f:
        f.write("#!/bin/sh\n# {}\nprintf 'claude %s\\n' \"$*\" >> '{}'\nexit 1\n".format(STUB_TAG, fwd(mark).replace("'", "'\\''")))
    if WINDOWS:
        with open(os.path.join(kit, "w", "iso", "stub-bin", "claude.cmd"), "w", encoding="ascii", errors="replace",
                  newline="\r\n") as f:
            f.write("@echo off\nrem {}\necho claude %*>> \"{}\"\nexit /b 1\n".format(STUB_TAG, mark))
    keep = {k.upper() for k in STEP_KEEP}
    out = {k: v for k, v in env.items() if k.upper() in keep or not STEP_STRIP.match(k.upper())}
    for k in [k for k in out if k.upper() in ("HOME", "USERPROFILE", "XDG_CONFIG_HOME", "PATH")]:
        val = out.pop(k)
        if k.upper() == "PATH":
            out["PATH"] = val
    out.update(HOME=home, USERPROFILE=home, XDG_CONFIG_HOME=os.path.join(home, ".config"))
    if WINDOWS:
        prof = real_profile(env)
        for k in [k for k in out if k.upper() in ("APPDATA", "LOCALAPPDATA", "HOMEDRIVE", "HOMEPATH", REAL_PROFILE_KEY)]:
            del out[k]
        rep = report if isinstance(report, dict) else {}
        rep.update(profile=bool(prof), dropped=[], cut=[])
        if prof:
            # (the names runkit sets itself stay: the stand-in home, the kit's temp root)
            stay = ("PATH", "HOME", "USERPROFILE", "XDG_CONFIG_HOME", "TEMP", "TMP", "TMPDIR") + tuple(x.upper() for x in STEP_KEEP)
            for k in [k for k, v in out.items() if k.upper() not in stay and isinstance(v, str)]:
                left = drop_profile_parts(out[k], prof)
                if left is None:
                    del out[k]
                    rep["dropped"].append(k)
                elif left != out[k]:
                    out[k] = left
                    rep["cut"].append(k)
            out[REAL_PROFILE_KEY] = prof
        os.makedirs(os.path.join(kit, "w", "iso", "home", "AppData", "Roaming"), exist_ok=True)
        os.makedirs(os.path.join(kit, "w", "iso", "home", "AppData", "Local"), exist_ok=True)
        drive, rest = ntpath.splitdrive(home)
        out.update(APPDATA=os.path.join(home, "AppData", "Roaming"), LOCALAPPDATA=os.path.join(home, "AppData", "Local"),
                   HOMEDRIVE=drive, HOMEPATH=rest or "\\")
    if WINDOWS and out.get("PATH"):
        # CreateProcess (a step's argv-list call) appends only .exe, so it would walk past the
        # stub's claude.cmd to a real claude.exe later on PATH: the folders holding one are dropped
        out["PATH"] = os.pathsep.join(d for d in out["PATH"].split(os.pathsep)
                                      if not (d and os.path.isfile(os.path.join(d, "claude.exe"))))
    out["PATH"] = stubs + (os.pathsep + out["PATH"] if out.get("PATH") else "")
    return out


def opt_in(step):
    """A step that runs in the tester's own environment: the probes. The session step has an opt-in of its own, but
    the stand-in home and the stripped environment of every other step."""
    return "optin:probes" in step.get("needs", [])


def default_tmp(kit):
    """The steps' temp root when --tmp gives none: <kit>/w/t, beside the snapshot (r), so it lies
    in the kit folder but outside the snapshot's git work tree."""
    return os.path.join(kit, "w", "t")


def default_repo_tmp(kit):
    """The Perl suite's --repo-tmp ({repo_tmp}) and the replay's --fixtures-tmp ({fixtures_tmp}):
    <kit>/w/rt, the folder its tmp_base "repo" cases and the copy of the recording's fixture
    tree get in place of the snapshot's r/tmp (D-15). Beside w/t, not in it: Git for Windows
    mounts the temp root on /tmp, and the publish lint those cases meet calls /tmp paths
    ephemeral."""
    return os.path.join(kit, "w", "rt")


def git_above(path):
    """The first folder, path itself or one above it up to the root, that holds a .git (a folder,
    or the file of a linked work tree or submodule), or None. git and the helper's root checks
    (roots.pm) walk up the same way, so a temp root with one above it lies in a work tree."""
    d = os.path.realpath(path)
    while True:
        if os.path.lexists(os.path.join(d, ".git")):
            return d
        up = os.path.dirname(d)
        if up == d:
            return None
        d = up


def planning_above(path):
    """The first folder named .planning (any letter case), path itself or one above it, of path's
    real path, or None. The helper refuses every root with such a part (roots.pm: root-in-planning),
    so a temp root under one would refuse every case's roots."""
    d = os.path.realpath(path)
    while True:
        if os.path.basename(d).lower() == ".planning":
            return d
        up = os.path.dirname(d)
        if up == d:
            return None
        d = up


def temp_root_problem(tmp):
    """Why the steps' temp root cannot hold the steps' folders, or None: a .git in it or above it
    (git_above: the place is in a git work tree) or a .planning folder in its real path
    (planning_above)."""
    top = git_above(tmp)
    if top is not None:
        return "the temp root {} lies in a git work tree ({} holds a .git)".format(fwd(tmp), fwd(top))
    pl = planning_above(tmp)
    if pl is not None:
        return "the temp root {} lies in a .planning folder ({}), whose roots the helper refuses".format(fwd(tmp), fwd(pl))
    return None


# the variables that tell git where its repository is (git rev-parse --local-env-vars has most of
# them) and where its search for one stops: inherited from the tester's environment they would
# point every git call of the steps at another repo, or hide the cases' own; the steps never get
# them (Host notes the names it dropped)
GIT_REPO_ENV = ("GIT_DIR", "GIT_WORK_TREE", "GIT_COMMON_DIR", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY",
                "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_CEILING_DIRECTORIES", "GIT_DISCOVERY_ACROSS_FILESYSTEM",
                "GIT_NAMESPACE", "GIT_PREFIX", "GIT_IMPLICIT_WORK_TREE")


class Host:
    def __init__(self, kit, git_root=None, real_git_root=None, env=None, args=None, tmp=None):
        self.kit = kit
        self.repo = os.path.join(kit, SNAPSHOT)
        self.env = dict(os.environ if env is None else env)
        self.arch = machine_arch(self.env)
        self.git = git_root
        self.real_git = real_git_root or git_root
        self.notes = []
        given = (args or {}).get("arch")
        if given:
            if given != self.arch:
                self.notes.append("architecture: run.ps1 read {} from Win32_Processor, this Python's environment says {} "
                                  "(an emulated Python); the run uses {}".format(given, self.arch, given))
            self.arch = given
        tmp = tmp or default_tmp(kit)
        os.makedirs(tmp, exist_ok=True)
        self.tmp = tmp
        self.repo_tmp = default_repo_tmp(kit)
        os.makedirs(os.path.join(kit, "w", "rt"), exist_ok=True)    # default_repo_tmp(kit)
        base = dict(self.env)
        dropped = sorted(k for k in base if k.upper() in GIT_REPO_ENV)
        for k in dropped:
            del base[k]
        if dropped:
            self.notes.append("the steps run without {} from this environment (they would point git at another "
                              "repo)".format(", ".join(dropped)))
        for k in ("TEMP", "TMP", "TMPDIR"):
            base[k] = tmp
        base["PYTHONUTF8"] = "1"
        base["PYTHONDONTWRITEBYTECODE"] = "1"
        name = read_json(os.path.join(self.repo, "brand.json")).get("name", "")
        a = args or {}
        # {kit}: the snapshot, the steps' working folder (its kit/bin holds the native builds)
        common = {"py": fwd(sys.executable), "kit": fwd(self.repo), "records": RECORDS, "name": name, "arch": self.arch,
                  "model": a.get("model") or "", "effort": a.get("effort") or "", "max_turns": a.get("max_turns") or "",
                  "repo_tmp": fwd(self.repo_tmp), "fixtures_tmp": fwd(self.repo_tmp)}
        # {windows_routed}: the kit's generated flag (src/native/routing.json), what tools/helper-replay
        # --cases --windows-routed wants for the Windows entry
        routing = read_json(os.path.join(self.repo, "src", "native", "routing.json"))
        routing = routing if isinstance(routing, dict) else {}
        if not isinstance(routing.get("windows_routed"), bool):
            self.notes.append("src/native/routing.json has no windows_routed true or false; {windows_routed} is 0")
        common["windows_routed"] = "1" if routing.get("windows_routed") is True else "0"
        self.tokens, self.envs, self.missing = {}, {}, {}
        path = base.get("PATH", "")
        if WINDOWS:
            gb = git_root
            ok = gb and all(os.path.isfile(os.path.join(gb, *p)) for p in (("bin", "bash.exe"), ("bin", "sh.exe"),
                                                                             ("usr", "bin", "perl.exe")))
            if ok:
                e = dict(base)
                e["PATH"] = os.pathsep.join([os.path.join(gb, "usr", "bin"), os.path.join(gb, "bin"), path])
                self.envs["git-bash"] = e
                self.tokens["git-bash"] = dict(common, bash=fwd(os.path.join(gb, "bin", "bash.exe")),
                                               sh=fwd(os.path.join(gb, "bin", "sh.exe")),
                                               perl=fwd(os.path.join(gb, "usr", "bin", "perl.exe")),
                                               repo_tmp=self.msys_spelling(gb, e, self.repo_tmp))
            else:
                self.missing["git-bash"] = ("no Git for Windows with bin/bash.exe, bin/sh.exe and usr/bin/perl.exe "
                                            "(run.ps1 looked in {}; give -GitRoot)".format(
                                                ", ".join(fwd(r) for r in git_roots(self.env)) if not gb else fwd(gb)))
            e = dict(base)
            roots = git_roots(self.env, self.real_git) + ([git_root] if git_root else [])
            e["PATH"] = drop_dirs(path, roots)
            e.pop("CLAUDE_CODE_GIT_BASH_PATH", None)
            self.envs["no-git-bash"] = e
            self.tokens["no-git-bash"] = dict(common, bash="", sh="", perl="")
            # {reference}: how stock Perl runs here, for tools/helper-replay --reference (the oracle
            # of a refresh call's git index): Git for Windows' bash with this kit's launcher, in
            # both variants (the oracle is not the helper under test; the replay gives it the
            # record's own environment), else none
            ref = "cmd={} $PLUGIN/scripts/{}-store".format(fwd(os.path.join(gb, "bin", "bash.exe")), name) if ok else "none"
            for v in self.tokens:
                self.tokens[v]["reference"] = ref
            on_disk = [fwd(r) for r in git_roots(self.env, self.real_git) if os.path.isdir(r)]
            if on_disk:
                self.notes.append("no-git-bash drops Git from PATH only; Git for Windows stays on disk at {} "
                                  "(the run uninstalls nothing), so anything that looks at that fixed path still "
                                  "finds it".format(", ".join(on_disk)))
        else:
            perl = which("perl", path) or "/usr/bin/perl"
            t = dict(common, bash=which("bash", path) or "/bin/bash", sh="/bin/sh", perl=perl)
            t["reference"] = "cmd={} $PLUGIN/scripts/{}-store".format(t["bash"], name)
            for v in VARIANTS:
                self.envs[v] = dict(base)
                self.tokens[v] = dict(t)
            self.notes.append("dry run on {}: git-bash is this host's /bin/sh, bash and perl; no-git-bash is "
                              "not simulated (PATH as it is)".format(platform.system()))
        for v in self.tokens:   # {variant}: each variant's output folder differs (the probes' PROBE_OUT)
            self.tokens[v]["variant"] = v

    def msys_spelling(self, gb, env, p):
        """p as Git for Windows' MSYS programs spell it (cygpath -u: /c/winkit/w/rt), for an
        argument an MSYS program takes as a path: MSYS converts TMPDIR, TEMP and TMP from the
        environment, never an argument, and the Perl suite builds its case paths from the
        --repo-tmp text as given (its own paths are MSYS ones, so a C:/ text there would mix two
        spellings). The C:/ form, with a note, when cygpath gives no /... answer."""
        got = ""
        try:
            r = subprocess.run([os.path.join(gb, "usr", "bin", "cygpath.exe"), "-u", p], env=env, capture_output=True,
                               timeout=30)
            got = r.stdout.decode("utf-8", "replace").strip()
        except (OSError, subprocess.TimeoutExpired) as e:
            got = "error: {}".format(e)
        if got.startswith("/") and "\n" not in got:
            return got
        self.notes.append("cygpath -u gave {!r} for {}: the git-bash steps get it as {}".format(got[:200], fwd(p), fwd(p)))
        return fwd(p)


def fwd(p):
    return p.replace("\\", "/") if WINDOWS else p


def read_json(p):
    try:
        with open(p, encoding="utf-8-sig") as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


ES_CONTINUOUS, ES_SYSTEM_REQUIRED = 0x80000000, 0x00000001


def keep_awake(kernel32=None):
    """Windows: ask that the PC not go to sleep while this process runs (one call of
    SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) on the main thread, which runs
    every step: a request of this process that ends with it, not a power setting; the screen may
    still turn off, and a closed laptop lid or a pressed power button still sleeps). Windows'
    idle timer does not count CPU or disk work [D: SetThreadExecutionState docs, from memory].
    Returns a line for the facts' notes. kernel32 is for the unit test."""
    if kernel32 is None:
        if not WINDOWS:
            return None
        try:
            import ctypes
            kernel32 = ctypes.windll.kernel32
            kernel32.SetThreadExecutionState.argtypes = [ctypes.c_uint32]   # EXECUTION_STATE: a DWORD
            kernel32.SetThreadExecutionState.restype = ctypes.c_uint32
        except Exception as e:   # noqa: BLE001
            return "keep-awake: not asked ({})".format(e)
    try:
        prev = kernel32.SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED)
    except Exception as e:   # noqa: BLE001
        return "keep-awake: not asked ({})".format(e)
    return ("keep-awake: asked Windows not to sleep while the run lasts (SetThreadExecutionState)" if prev
            else "keep-awake: SetThreadExecutionState refused (the PC may sleep during the run)")


# ------------------------------------------------------------------------- the kit

def sha256_file(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


KIT_LISTS = tuple(SNAPSHOT + "/" + x for x in ("KIT.json", "kit/files.sha256", "kit/files.mtime"))


def stale_extra(rel):
    """An unlisted file a run does not make: anywhere but under r/tmp/ (the replay-* folders of
    the replay's tmp_in_repo records, kept by a stopped run, and an older kit's work folders: that kit's
    replay and BH-6 still worked there), or under r/tmp/golden/ (the records). One there is
    most likely left by an older kit unpacked into the same folder, and a step would run or
    replay it."""
    t = SNAPSHOT + "/tmp/"
    return not rel.startswith(t) or rel.startswith(t + "golden/")


def verify_kit(kit, log):
    """Every file r/kit/files.sha256 lists (paths from the kit folder: run.cmd, r/brand.json) is
    there with its sum, and with the modification time r/kit/files.mtime gives it, to the second
    (the replay compares fixture times; tar -xf restores them from the zip, an unpack that does
    not shows here). Returns (problems, of them time differences alone)."""
    lst = os.path.join(kit, SNAPSHOT, "kit", "files.sha256")
    try:
        with open(lst, encoding="utf-8") as f:
            rows = [ln.rstrip("\n").split("  ", 1) for ln in f if ln.strip()]
    except OSError as e:
        log.write("MISSING {}/kit/files.sha256: {}\n".format(SNAPSHOT, e))
        return 1, 0
    times = {}
    try:
        with open(os.path.join(kit, SNAPSHOT, "kit", "files.mtime"), encoding="utf-8") as f:
            for ln in f:
                if ln.strip():
                    t, rel = ln.rstrip("\n").split("  ", 1)
                    times[rel] = int(t)
    except (OSError, ValueError) as e:
        log.write("MISSING {}/kit/files.mtime: {}\n".format(SNAPSHOT, e))
        return 1, 0
    bad, listed, timed = 0, set(), 0
    for sha, rel in rows:
        listed.add(rel)
        p = os.path.join(kit, *rel.split("/"))
        if not os.path.isfile(p):
            log.write("MISSING {}\n".format(rel))
            bad += 1
        elif sha256_file(p) != sha:
            log.write("CHANGED {}\n".format(rel))
            bad += 1
        elif rel not in times:
            log.write("NO TIME {} (not in kit/files.mtime)\n".format(rel))
            bad += 1
        elif int(os.stat(p).st_mtime) != times[rel]:
            timed += 1
            bad += 1
            if timed <= 20:
                log.write("TIME {}: {} here, {} built ({:+d} s)\n".format(rel, int(os.stat(p).st_mtime), times[rel],
                                                                         int(os.stat(p).st_mtime) - times[rel]))
    extra, stale = 0, 0
    for d, dirs, files in os.walk(kit):
        rel = os.path.relpath(d, kit).replace("\\", "/")
        if rel == ".":
            dirs[:] = [x for x in dirs if x not in SKIP_TOP and not x.startswith(("python-", "PortableGit"))]
        elif rel == SNAPSHOT:
            dirs[:] = [x for x in dirs if x != ".git"]    # the snapshot's repo
        for f in files:
            r = f if rel == "." else rel + "/" + f
            if r not in listed and r not in KIT_LISTS:
                extra += 1
                if stale_extra(r):
                    stale += 1
                if extra <= 20:
                    log.write("EXTRA {}{}\n".format(r, " (not listed, outside {0}/tmp/ or in {0}/tmp/golden/: a step would "
                                                       "read it)".format(SNAPSHOT) if stale_extra(r) else ""))
    if stale:
        log.write("STALE {} file(s) the kit does not list outside {s}/tmp/ or in {s}/tmp/golden/: an older kit unpacked "
                  "into this folder? Delete the folder (runbook O-11) and unpack the zip again (O-6)\n".format(stale, s=SNAPSHOT))
    bad += stale
    log.write("KIT FILES: {} ({} listed, {} missing, changed or with another time ({} times), {} extra, {} of them "
              "stale)\n".format("PASS" if not bad else "FAIL", len(rows), bad - stale, timed, extra, stale))
    bad += verify_unpack(kit, listed, log)
    return bad, timed


def verify_unpack(kit, listed, log):
    """The unpack is whole: every file the zip holds is here, the lists and the snapshot's .git
    files too, which kit/files.sha256 does not list (tar.exe stopped at an add-on
    zip's last entry, the snapshot's .git/refs/heads/<branch>, and its kit check passed). KIT.json
    gives the zip's file count (zip_files) and its .git files (git_files); a kit
    built before has neither and is not checked. Writes the UNPACK line; returns the count of
    files missing that KIT FILES did not count (a list or a .git file), plus 1 for an unreadable
    KIT.json or lists that do not add up to the count."""
    meta = read_json(os.path.join(kit, SNAPSHOT, "KIT.json"))
    if not meta:
        log.write("UNPACK: FAIL (no readable {}/KIT.json: the unpack stopped before it? Delete the kit folder (runbook "
                  "O-11) and unpack the zip again (O-6))\n".format(SNAPSHOT))
        return 1
    want, gits = meta.get("zip_files"), meta.get("git_files")
    if not isinstance(want, int) or not isinstance(gits, list):
        log.write("UNPACK: NOT CHECKED (KIT.json has no zip_files: an older kit)\n")
        return 0
    names = sorted(listed) + list(KIT_LISTS) + [str(g) for g in gits]
    gone = [r for r in names if not os.path.isfile(os.path.join(kit, *r.split("/")))]
    for r in gone[:20]:
        if r not in listed:    # KIT FILES wrote the listed ones
            log.write("MISSING {}\n".format(r))
    here = len(names) - len(gone)
    if not gone and len(names) == want:
        log.write("UNPACK: PASS (all {} files of the zip are here, {} of them in {}/.git)\n".format(want, len(gits), SNAPSHOT))
        return 0
    log.write("UNPACK: FAIL ({} of the zip's {} files are here{}: the unpack did not finish. Delete the kit folder "
              "(runbook O-11), unpack the zip again (O-6) and read the last lines tar prints)\n".format(
                  here, want, "" if len(names) == want else "; the kit's lists name {}".format(len(names))))
    return len([r for r in gone if r not in listed]) + (0 if len(names) == want else 1)


def verify_temp_root(tmp, log):
    """The steps' temp root lies in no git work tree and in no .planning folder (temp_root_problem):
    no .git in it or in a folder above it, no .planning part in its real path. With a .git, every
    case and replay folder there sits in that repo, and git and the helper find it: the project
    reads as that repo's name, a root is refused as root-in-git, tools/build refuses an --out in
    it (an early temp root, <kit>/w/t inside the kit's own work tree, did all three);
    with a .planning part, the helper refuses every root there (root-in-planning). Returns the
    problem's text, or None."""
    why = temp_root_problem(tmp)
    if why is None:
        log.write("TEMP ROOT: PASS ({}: no .git in it or in a folder above it, no .planning folder in its "
                  "path)\n".format(fwd(tmp)))
        return None
    log.write("TEMP ROOT: FAIL ({}): unpack the kit to a folder outside any repo and any .planning folder, such as "
              "C:\\winkit (O-6)\n".format(why))
    return why


def run_leftovers(kit, tmp, repo_tmp, log):
    """What earlier runs left where the steps work, read before this run's steps: the entries
    right under the temp root (w/t), w/rt (the Perl suite's and the replay's fixture copy) and the
    snapshot's r/tmp outside r/tmp/golden (a failed case's kept folder, a replay stopped mid-way,
    a --keep). A
    count only, never a removal: a kept folder is the triage's evidence (a failed case's folder was
    read by hand on the PC), so it stays until the tester deletes the kit folder. Returns the
    counts."""
    out = {}
    for label, d, skip in (("w/t", tmp, ()), ("w/rt", repo_tmp, ()), (SNAPSHOT + "/tmp", os.path.join(kit, SNAPSHOT, "tmp"), ("golden",))):
        try:
            out[label] = sum(1 for x in os.listdir(d) if x not in skip)
        except OSError:
            out[label] = 0
    log.write("RUN FOLDERS: {} (entries left by earlier runs, counted, not removed: kept case folders stay until the "
              "kit folder is deleted)\n".format(", ".join("{} {}".format(k, v) for k, v in out.items())))
    return out


LOCKS = []    # the open run lock: held while this process lives


def take_lock(kit):
    """Lock <kit>/w/run.lock for this run, or return False when another process holds it (a
    second run of this kit). An OS lock (msvcrt.locking on Windows, flock elsewhere) ends with
    the process, so a closed window or a killed run leaves no stale lock: the file stays, empty."""
    os.makedirs(os.path.join(kit, "w"), exist_ok=True)
    f = open(os.path.join(kit, "w", "run.lock"), "a+b")
    try:
        if WINDOWS:
            import msvcrt
            f.seek(0)
            msvcrt.locking(f.fileno(), msvcrt.LK_NBLCK, 1)
        else:
            import fcntl
            fcntl.flock(f.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        f.close()
        return False
    LOCKS.append(f)
    return True


def msys_view(host, env):
    """Windows, git-bash: how Git for Windows' MSYS runtime sees this run, read with that Git's
    own tools: how many processes have msys-2.0.dll loaded (tasklist /m, a count: the mount table
    and the process table are shared by every MSYS process of the user, so an open Git Bash
    window or another kit's run counts), the mount lines (/tmp's, the root's and the cygdrive
    prefix's, whose options say noacl or not), and the temp root as cygpath -u spells it. warn is
    set when that is not /tmp/...: another MSYS process set the mount table before this run (its
    /tmp is its own temp folder)."""
    out = {}
    try:
        r = subprocess.run(["tasklist", "/m", "msys-2.0.dll", "/fo", "csv", "/nh"], capture_output=True, timeout=60)
        out["msys_processes"] = sum(1 for ln in r.stdout.decode("utf-8", "replace").splitlines() if ln.startswith('"'))
    except (OSError, subprocess.TimeoutExpired) as e:
        out["msys_processes"] = "error: {}".format(e)
    ub = os.path.join(host.git, "usr", "bin") if host.git else None
    if not ub or not os.path.isfile(os.path.join(ub, "mount.exe")):
        out["mount"] = "no usr/bin/mount.exe under the Git root"
        return out
    try:
        r = subprocess.run([os.path.join(ub, "mount.exe")], env=env, capture_output=True, timeout=30)
        lines = r.stdout.decode("utf-8", "replace").splitlines()
        out["mount_lines"] = lines[:40]
        out["mount_tmp"] = next((ln for ln in lines if " on /tmp " in ln), None)
        out["mount_root"] = next((ln for ln in lines if " on / " in ln), None)
        out["mount_cygdrive"] = next((ln for ln in lines if re.search(r" on /[a-z] ", ln)), None)
    except (OSError, subprocess.TimeoutExpired) as e:
        out["mount"] = "error: {}".format(e)
    try:
        r = subprocess.run([os.path.join(ub, "cygpath.exe"), "-u", host.tmp], env=env, capture_output=True, timeout=30)
        out["tmp_as_msys"] = r.stdout.decode("utf-8", "replace").strip()
    except (OSError, subprocess.TimeoutExpired) as e:
        out["tmp_as_msys"] = "error: {}".format(e)
    if not str(out.get("tmp_as_msys", "")).startswith("/tmp"):
        out["warn"] = ("the temp root reads {!r} under MSYS, not /tmp/...: another MSYS process (a Git Bash window, "
                       "another kit's run) set the mount table first; close it and run again".format(out.get("tmp_as_msys")))
    return out


def device_numbers(host, env):
    """The device and inode numbers of the kit folder and the temp root as Python's os.stat gives
    them and, under Git for Windows, as its stat -c '%d %i' prints them: the replay writes Python's
    into the records' dev:ino keys, the Perl helper compares MSYS's (BASELINE R3, H-5)."""
    out = {}
    stat = os.path.join(host.git, "usr", "bin", "stat.exe") if WINDOWS and host.git else None
    for label, p in (("kit", host.kit), ("temp_root", host.tmp)):
        row = {}
        try:
            st = os.stat(p)
            row["python"] = "{} {}".format(st.st_dev, st.st_ino)
        except OSError as e:
            row["python"] = "error: {}".format(e)
        if stat and os.path.isfile(stat):
            try:
                r = subprocess.run([stat, "-c", "%d %i", fwd(p)], env=env, capture_output=True, timeout=30)
                row["git_stat"] = (r.stdout or r.stderr).decode("utf-8", "replace").strip()
            except (OSError, subprocess.TimeoutExpired) as e:
                row["git_stat"] = "error: {}".format(e)
        out[label] = row
    return out


def claude_places(env):
    """Every place the handoff's go.cmd and go-probes.cmd look for Claude Code's claude, in their
    order, and whether each holds it: this process's PATH (go.cmd's `where claude`; runkit.py
    runs with the PATH go.cmd started run.ps1 with), the native installer's
    %USERPROFILE%\\.local\\bin, npm's global folder (%APPDATA%\\npm) and WinGet's links folder.
    Labels and true or false only (the paths are the profile's). A claude in none of them is not
    found by go.cmd's probe part (its `noclaude` fact), whatever else the PC holds: the
    Claude desktop app's own copy of Claude Code is in none of them. run.ps1's facts add where a
    new PowerShell window would find one (claude_user_shell). Returns (places, the off-PATH
    files found)."""
    prof, appdata, local = env_get(env, "USERPROFILE"), env_get(env, "APPDATA"), env_get(env, "LOCALAPPDATA")
    out, found = {"PATH claude": bool(which("claude", env_get(env, "PATH")))}, []
    for key, base, rel in (("USERPROFILE", prof, ".local/bin/claude.exe"), ("APPDATA", appdata, "npm/claude.cmd"),
                           ("LOCALAPPDATA", local, "Microsoft/WinGet/Links/claude.exe")):
        label = key + " " + rel
        p = os.path.join(base, *rel.split("/")) if base else ""
        out[label] = bool(p) and os.path.isfile(p)
        if out[label]:
            found.append(p)
    return out, found


def claude_version(cl, env):
    """claude --version (a version line only, never a session); npm's claude.cmd needs cmd.exe
    (CreateProcess adds .exe alone)."""
    argv = ["cmd", "/c", cl, "--version"] if cl.lower().endswith((".cmd", ".bat")) else [cl, "--version"]
    try:
        r = subprocess.run(argv, env=env, capture_output=True, timeout=60)
        return r.stdout.decode("utf-8", "replace").strip()
    except (OSError, subprocess.TimeoutExpired) as e:
        return "error: {}".format(e)


# ------------------------------------------------------------------------- running

def kill_tree(p):
    if WINDOWS:
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(p.pid)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    else:
        for sig in (signal.SIGTERM, signal.SIGKILL):
            try:
                os.killpg(p.pid, sig)
            except OSError:
                return
            try:
                p.wait(timeout=10)
                return
            except subprocess.TimeoutExpired:
                pass


class Stop(Exception):
    """Ctrl-C, Ctrl-Break or SIGTERM during a run."""


STATE = {"stop": False, "in_child": False}


def _stop(signum, frame):
    """A stop asked for: raised in the step that runs, else seen before the next step."""
    STATE["stop"] = True
    if STATE["in_child"]:
        raise Stop()


def run_cmd(argv, env, cwd, timeout, log, say=print):
    """(status, exit code or None, seconds). The output goes to log (a binary file). Status
    PASS, FAIL, TIMEOUT (the tree ended at the limit), ERROR (could not start) or STOPPED."""
    t0 = time.time()
    kw = {"creationflags": subprocess.CREATE_NEW_PROCESS_GROUP} if WINDOWS else {"start_new_session": True}
    try:
        p = subprocess.Popen(argv, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT, **kw)
    except OSError as e:
        log.write("could not start: {}\n".format(e).encode("utf-8", "replace"))
        return "ERROR", None, time.time() - t0
    end = "TIMEOUT"
    STATE["in_child"] = True
    try:
        if STATE["stop"]:
            raise Stop()
        while True:
            left = timeout - (time.time() - t0)
            if left <= 0:
                break
            try:
                code = p.wait(timeout=min(60, left))
                return ("PASS" if code == 0 else "FAIL"), code, time.time() - t0
            except subprocess.TimeoutExpired:
                say("    ... still running ({} min)".format(int((time.time() - t0) // 60)))
    except (Stop, KeyboardInterrupt):
        end = "STOPPED"
    finally:
        STATE["in_child"] = False
    kill_tree(p)
    try:
        p.wait(timeout=30)
    except subprocess.TimeoutExpired:
        pass
    return end, p.returncode, time.time() - t0


SUMMARY = re.compile(r"^(REPLAY|SCENARIOS|CASES): PASS \((?:0 records replayed\b|(?:\d+ records: )?0 pass, 0 fail\b)")


def ran_nothing(log_path):
    """A step log's last REPLAY, SCENARIOS or CASES line when it passed with nothing run (0 pass,
    0 fail: every record or scenario NOT RUN, N/A or skipped), else None: a PASS that tests
    nothing reads as PASS (0 run), not as a pass (scenarios-native at R0b)."""
    last = None
    try:
        with open(log_path, encoding="utf-8", errors="replace") as f:
            for ln in f:
                if re.match(r"^(REPLAY|SCENARIOS|CASES): ", ln):
                    last = ln.strip()
    except OSError:
        return None
    # a scenario KNOWN RED ran (and failed as the mark says): that step ran something
    if not last or not SUMMARY.match(last) or re.search(r"\b[1-9]\d* known red\b", last):
        return None
    return "0 run: " + last[:200]


def step_env_note(env, kit):
    """facts' note on a step's environment (isolated_env, from runkit's own env): the stand-in
    home, the names stripped and kept, the stub; on Windows also the moved names, the tester's
    profile passed on, the names dropped or cut for naming the profile (names only, never a
    value), and the values left as they are, which may still name it."""
    note = ("the steps but the opt-in ones run with HOME, USERPROFILE and XDG_CONFIG_HOME in w/iso/home, no "
            "CLAUDE_* or ANTHROPIC_* name but {} and a stub claude first on PATH".format(", ".join(STEP_KEEP)))
    if not WINDOWS:
        return note
    rep = {}
    isolated_env(env, kit, rep)
    note += ("; APPDATA and LOCALAPPDATA in w/iso/home/AppData (Roaming, Local), HOMEDRIVE and HOMEPATH naming "
             "w/iso/home")
    if not rep.get("profile"):
        return note + "; runkit's USERPROFILE names no profile: none passed on as {}, no value dropped".format(REAL_PROFILE_KEY)
    return note + ("; the tester's profile passed on as {}; values dropped for naming it: {}; values cut to their other "
                   "parts: {}; left as they are (they may name it): PATH, {} and the temp root (TEMP, TMP, TMPDIR)").format(
        REAL_PROFILE_KEY, ", ".join(sorted(rep["dropped"], key=str.upper)) or "none",
        ", ".join(sorted(rep["cut"], key=str.upper)) or "none", ", ".join(STEP_KEEP))


def facts(host, ps_facts):
    f = {"kit_format": KIT_FORMAT, "python": sys.version.split()[0], "python_exe_kind": python_kind(),
         "platform": platform.platform(), "machine": platform.machine(), "arch": host.arch,
         "host_os": "windows" if WINDOWS else platform.system().lower(), "filesystem_encoding": sys.getfilesystemencoding(),
         "preferred_encoding": __import__("locale").getpreferredencoding(False), "notes": host.notes,
         "env": {k: host.env.get(k) for k in ("MSYS", "MSYSTEM", "LANG", "LC_ALL", "PATHEXT", "CLAUDE_CODE_GIT_BASH_PATH",
                                               "PROCESSOR_ARCHITECTURE", "PROCESSOR_ARCHITEW6432", "OS",
                                               "NUMBER_OF_PROCESSORS", "HOME", "GIT_DIR", "GIT_WORK_TREE", "TZ")
                 if host.env.get(k)},
         "cpu_count": os.cpu_count(), "temp_root": fwd(host.tmp), "snapshot": fwd(host.repo),
         "repo_tmp": {v: host.tokens[v]["repo_tmp"] for v in host.tokens},
         "devices": device_numbers(host, host.envs.get("git-bash") or host.env),
         "variants": {}}
    if WINDOWS and "git-bash" in host.envs:
        f["msys"] = msys_view(host, host.envs["git-bash"])
        if f["msys"].get("warn"):
            f["notes"].append("msys: " + f["msys"]["warn"])
    if WINDOWS:
        # where claude sits when it is not on PATH (a Windows run: not on PATH, no node, but
        # a .claude folder in the profile): the usual install folders, and the version of the first one there
        f["claude_places"], found = claude_places(host.env)
        if found and not any(which("claude", e.get("PATH", "")) for e in host.envs.values()):
            f["claude_off_path_version"] = claude_version(found[0], host.env)
    for v in VARIANTS:
        if v in host.missing:
            f["variants"][v] = {"not_available": host.missing[v]}
            continue
        path = host.envs[v].get("PATH", "")
        # which: what a step finds on its PATH (isolated_env's: the stand-in claude first, the
        # folders with a claude.exe dropped); owner_claude: the claude on the PATH runkit was
        # started with (the tester's install; only the opt-in probes run it). Once both
        # came from runkit's own PATH, so the PC's facts named the tester's claude as the step's.
        step_path = isolated_env(host.envs[v], host.kit).get("PATH", "")
        f["variants"][v] = {"which": {c: which(c, step_path) for c in ("bash", "sh", "perl", "git", "node", "claude",
                                                                       "pwsh", "powershell", "python", "py")},
                            "which_view": "the step's PATH (isolated_env: the stand-in claude first)",
                            "owner_claude": which("claude", path)}
        t = host.tokens[v]
        vers = {}
        for label, argv in (("bash", [t["bash"], "--version"]), ("perl", [t["perl"], "-e", "print qq{$^V $^O}"]),
                            ("git", ["git", "--version"]), ("node", ["node", "--version"])):
            if not argv[0] or not which(argv[0], path) and not os.path.isfile(argv[0]):
                continue
            try:
                r = subprocess.run(argv, env=host.envs[v], capture_output=True, timeout=30)
                vers[label] = (r.stdout or r.stderr).decode("utf-8", "replace").strip().splitlines()[:1]
            except (OSError, subprocess.TimeoutExpired) as e:
                vers[label] = "error: {}".format(e)
        cl = which("claude", path)    # the tester's (owner_claude): never the stand-in, whose call a step's mark would count
        if WINDOWS and cl:
            vers["claude"] = claude_version(cl, host.envs[v])
        elif cl:
            vers["claude"] = "not run (dry run off Windows)"
        f["variants"][v]["versions"] = vers
        if which("git", path):
            # the system config Git for Windows applies to every repo the helper runs git in
            # (its default install sets core.autocrlf true); the kit's own repo has core.filemode
            # and core.autocrlf false in its .git/config
            try:
                r = subprocess.run(["git", "config", "--system", "--list", "--show-origin"], env=host.envs[v],
                                   capture_output=True, timeout=30)
                f["variants"][v]["git_system_config"] = {
                    "exit": r.returncode, "lines": r.stdout.decode("utf-8", "replace").splitlines()[:200]}
            except (OSError, subprocess.TimeoutExpired) as e:
                f["variants"][v]["git_system_config"] = "error: {}".format(e)
    # The {py} steps run as `{py} -X utf8`: an embeddable Python's ._pth file makes it ignore the
    # environment, PYTHONUTF8 too. Both forms, with stdout to a pipe as a step's is to its log.
    f["python_flags"] = {"utf8_mode": sys.flags.utf8_mode, "isolated": sys.flags.isolated,
                         "ignore_environment": sys.flags.ignore_environment, "stdout_encoding": sys.stdout.encoding}
    env = next((host.envs[v] for v in VARIANTS if v in host.envs), dict(os.environ))
    code = "import json, sys; print(json.dumps([sys.flags.utf8_mode, sys.stdout.encoding, sys.flags.ignore_environment]))"
    f["step_python"] = {}
    for label, pre in (("with -X utf8", ["-X", "utf8"]), ("PYTHONUTF8=1 alone", [])):
        try:
            r = subprocess.run([sys.executable] + pre + ["-B", "-c", code], env=env, capture_output=True, timeout=60)
            got = json.loads(r.stdout.decode("ascii", "replace") or "null")
            f["step_python"][label] = {"utf8_mode": got[0], "stdout_encoding": got[1], "ignore_environment": got[2]} \
                if isinstance(got, list) else "exit {}".format(r.returncode)
        except (OSError, ValueError, subprocess.TimeoutExpired) as e:
            f["step_python"][label] = "error: {}".format(e)
    f["claude_setup"] = claude_setup(host.env)
    if ps_facts:
        f["windows"] = read_json(ps_facts)
    return f


def claude_setup(env):
    """Counts only (no names, paths or values) of the tester's own Claude Code setup the probe
    sessions run in (the tester's normal config): whether CLAUDE_CONFIG_DIR is set,
    whether the user settings file is there, how many plugins it enables and how many hook
    entries it has per event. The baseline reads them to tell an answer the tester's own plugins or hooks
    may have changed (P-W2 hook counts, P-W4 timing, P-W6 the parent chain). A read, no write."""
    out = {"claude_config_dir_set": bool(env_get(env, "CLAUDE_CONFIG_DIR"))}
    base = env_get(env, "CLAUDE_CONFIG_DIR") or os.path.join(env_get(env, "USERPROFILE") or env_get(env, "HOME"), ".claude")
    p = os.path.join(base, "settings.json")
    if not os.path.isfile(p):
        out["user_settings"] = "absent"
        return out
    try:
        with open(p, encoding="utf-8-sig") as f:
            doc = json.load(f)
    except (OSError, ValueError):
        out["user_settings"] = "unreadable"
        return out
    out["user_settings"] = "read"
    doc = doc if isinstance(doc, dict) else {}
    plugins = doc.get("enabledPlugins")
    out["enabled_plugins"] = sum(1 for v in plugins.values() if v) if isinstance(plugins, dict) else 0
    hooks, counts = doc.get("hooks"), {}
    for ev, groups in (hooks.items() if isinstance(hooks, dict) else []):
        key = ev if re.match(r"^[A-Z][A-Za-z]{1,40}$", str(ev)) else "other"
        n = 0
        for g in groups if isinstance(groups, list) else []:
            n += len(g.get("hooks") or []) if isinstance(g, dict) and isinstance(g.get("hooks"), list) else 0
        counts[key] = counts.get(key, 0) + n
    out["user_hook_entries"] = counts
    return out


def python_kind():
    d = os.path.dirname(sys.executable)
    try:
        if any(x.endswith("._pth") for x in os.listdir(d)):
            return "embeddable"
    except OSError:
        pass
    return "installed"


def write_text(p, s):
    with open(p, "w", encoding="utf-8", newline="\n") as f:
        f.write(s)


# ------------------------------------------------------------------------- kept folders, events

# A step log's kept-folder lines: helper-replay's and the scenario and case runners' `# kept
# <path>` (one path, the host's spelling), and run.pl's `# kept: <path> <path> ...` (failed
# cases) and `# work dirs kept: <path> <path> ...` (a --keep run's work dirs), MSYS spellings
# under Git Bash. Each path is absolute, `/...` or a drive's `X:/...` or `X:\...`; any other
# word is no path (run.pl's `# kept work dirs: <n> test-stage markers removed` note).
KEPT_LINE = re.compile(r"^# (kept|kept:|work dirs kept:) (.+?)\s*$")
KEPT_PATH = re.compile(r"^(?:/|[A-Za-z]:[\\/])")
KEPT_LISTED = re.compile(rb"^== kept .* \((?:runner|run\.pl)\): \d+ entries")   # a folder kept_listing listed
KEPT_MAX_ENTRIES = 4000    # entries listed per kept folder
KEPT_QUOTE_BYTES = 16384   # bytes quoted per file a step's kept_quote names
KEPT_QUOTE_FILES = 80      # files quoted per step


def kept_host_path(p, tmp):
    """The host path of a kept folder as a step log names it: under Git Bash on Windows run.pl
    prints MSYS spellings, /tmp/... (the temp root, which the kit's Git Bash mounts on /tmp) and
    /c/... (C:/...); any other path stays as it is. None for an MSYS path of another mount."""
    if not WINDOWS or not p.startswith("/"):
        return p
    if p == "/tmp" or p.startswith("/tmp/"):
        return os.path.join(tmp, *[x for x in p[5:].split("/") if x])
    m = re.match(r"^/([A-Za-z])(?:/(.*))?$", p)
    if m:
        return m.group(1).upper() + ":/" + (m.group(2) or "")
    return None


def kept_paths(log_path):
    """[(path as logged, kind)] of every kept-folder line in a step log, in order, each once."""
    out = []
    try:
        with open(log_path, encoding="utf-8", errors="surrogateescape") as f:
            for ln in f:
                m = KEPT_LINE.match(ln)
                if not m:
                    continue
                one = m.group(1) == "kept"    # the runners' line: one path, spaces and all
                for w in ([m.group(2)] if one else m.group(2).split()):
                    if KEPT_PATH.match(w) and w not in [x for x, _ in out]:
                        out.append((w, "runner" if one else "run.pl"))
    except OSError:
        pass
    return out


def _iso_ns(ns):
    return time.strftime("%Y-%m-%dT%H:%M:%S", time.gmtime(ns // 1000000000)) + ".{:06d}Z".format((ns // 1000) % 1000000)


def kept_listing(log_path, kit, tmp, quote):
    """The text of a step's kept-folder listing, or None when its log names no kept folder: for
    each folder it names that lies in the kit folder, every entry under it (a type letter: d
    folder, f file, l link with its target text, o other; the size; the modification time, UTC;
    the path below the folder, / between parts), links and junctions not followed, a .git
    folder's top level alone, at most KEPT_MAX_ENTRIES per folder; then, for the files whose path
    below the folder matches one of quote (the step's kept_quote regexes), listed or not, each
    one's first KEPT_QUOTE_BYTES bytes (a file with a NUL byte in them: its size and sha256
    alone). A folder outside the kit folder, or gone, gets a line saying so and nothing else:
    the kit reads no file outside its own folder; so does one inside another folder the log
    names, before or after it (its entries are in that folder's listing, once)."""
    named = kept_paths(log_path)
    if not named:
        return None
    root = os.path.realpath(kit)
    lines = ["# kept folders named by {} (runkit.py: names, sizes and times; quoted files only as the step's "
             "kept_quote names them)".format(os.path.basename(log_path))]
    # every named folder is resolved first: a log may name a kept sub-folder before its parent
    # (a perl-suite log named c89/rn09/... at line 125 and c89 itself at 474), and
    # the parent's listing holds the sub-folder's entries, so the sub-folder is never listed again
    res = []
    for w, kind in named:
        hp = kept_host_path(w, tmp)
        rp = os.path.realpath(hp) if hp else None
        if rp is None:
            why = "not listed, an MSYS path of no mount the kit knows"
        elif not _under(rp, root):
            why = "not listed, outside the kit folder"
        elif not os.path.isdir(rp) or _top_is_link(hp):
            why = "not listed, no such folder now"
        else:
            why = None
        res.append((w, kind, rp, why))
    listable = [(i, rp) for i, (_, _, rp, why) in enumerate(res) if why is None]
    # listed: no other named folder holds it, and no earlier name is the same folder
    tops = [(i, rp) for i, rp in listable
            if not any(_under(rp, t) and (rp != t or j < i) for j, t in listable if j != i)]
    for i, (w, kind, rp, why) in enumerate(res):
        if why is None and (i, rp) not in tops:
            holder = next(j for j, t in tops if _under(rp, t))
            why = "inside a folder listed {}".format("above" if holder < i else "below")
        if why:
            lines.append("== kept {} ({}): {}".format(w, kind, why))
        else:
            lines += _kept_tree(w, kind, rp, quote)
    return "\n".join(lines) + "\n"


# Windows: the file attribute of a reparse point (a symlink, a directory junction, a mount point).
# os.lstat gives a junction S_IFDIR and os.path.islink is False for it, and os.walk descends
# into whatever islink calls no link, so the kept walk asks this attribute (and
# os.path.isjunction, 3.12+) itself (tools/lib/isolate.py _is_link's rule)
FILE_ATTRIBUTE_REPARSE_POINT = 0x400
# os.path.isjunction exists from 3.12 (the Mac's /usr/bin/python3, the tools' shebang, is 3.9);
# a flag, not a getattr (the NOCHANGE rule refuses getattr on os.path), which the tests set
KEPT_ISJUNCTION = sys.version_info >= (3, 12)


def kept_is_link(p, st):
    """The entry p (os.lstat result st) is a link the kept walk lists as `l` and never enters: a
    symlink, or on Windows any reparse point (a directory junction too)."""
    if os.path.islink(p):
        return True
    if WINDOWS and st.st_file_attributes & FILE_ATTRIBUTE_REPARSE_POINT:
        return True
    return bool(KEPT_ISJUNCTION and os.path.isjunction(p))


def _top_is_link(p):
    try:
        return kept_is_link(p, os.lstat(p))
    except OSError:
        return True


def _under(p, top):
    return p == top or p.startswith(top.rstrip(os.sep) + os.sep)


def _kept_tree(w, kind, top, quote):
    """The rows of one kept folder (top: its real path): every entry, links (kept_is_link) listed
    with their target and never entered, a .git folder's top level alone (its objects would fill
    the cap and push the files the triage reads out); the files kept_quote names are quoted
    whether or not the cap let them be listed, and only while their real path stays under top."""
    rows, files, more = [], [], 0
    for d, dirs, fs in os.walk(top, followlinks=False):
        dirs.sort()
        keep = []
        for x in dirs + sorted(fs):
            full = os.path.join(d, x)
            rel = os.path.relpath(full, top).replace(os.sep, "/")
            try:
                st = os.lstat(full)
            except OSError as e:
                row = "? - - {} ({})".format(rel, e.strerror or e)
            else:
                if kept_is_link(full, st):
                    try:
                        tgt = os.readlink(full)
                    except (OSError, ValueError):
                        tgt = "?"
                    row = "l {} {} {} -> {}".format(st.st_size, _iso_ns(st.st_mtime_ns), rel, tgt)
                elif os.path.isdir(full):
                    row = "d - {} {}".format(_iso_ns(st.st_mtime_ns), rel)
                    if x in dirs:
                        keep.append(x)
                elif os.path.isfile(full):
                    row = "f {} {} {}".format(st.st_size, _iso_ns(st.st_mtime_ns), rel)
                    if any(re.search(rx, rel) for rx in quote):
                        files.append((rel, full, st.st_size))
                else:
                    row = "o {} {} {}".format(st.st_size, _iso_ns(st.st_mtime_ns), rel)
            if len(rows) >= KEPT_MAX_ENTRIES:
                more += 1
            else:
                rows.append(row)
        # never into a link or a junction; a .git folder's own entries only
        dirs[:] = [] if os.path.basename(d) == ".git" else keep
    out = ["== kept {} ({}): {} entries{}".format(w, kind, len(rows), ", {} more not listed".format(more) if more else "")]
    out += rows
    for rel, full, size in files[:KEPT_QUOTE_FILES]:
        if not _under(os.path.realpath(full), top):
            out.append("== quote {}: not read, its real path leaves the kept folder".format(rel))
            continue
        try:
            with open(full, "rb") as fh:
                data = fh.read(KEPT_QUOTE_BYTES)
        except OSError as e:
            out.append("== quote {}: unread ({})".format(rel, e.strerror or e))
            continue
        if b"\0" in data:
            out.append("== quote {}: binary, {} bytes, sha256 {}".format(rel, size, sha256_file(full)))
            continue
        out.append("== quote {} ({} bytes{})".format(rel, size, ", the first {} shown".format(len(data)) if size > len(data) else ""))
        text = data.decode("utf-8", "surrogateescape")
        out.append(text[:-1] if text.endswith("\n") else text)
        out.append("== end quote {}".format(rel))
    if len(files) > KEPT_QUOTE_FILES:
        out.append("== {} more files match kept_quote, not quoted".format(len(files) - KEPT_QUOTE_FILES))
    return out


def write_kept(logs, lp, kit, tmp, quote):
    """Write a step's kept-folder listing beside its log, in the logs folder's kept/ (the zip
    holds it, masked like every log). Returns the file's path under logs, or None."""
    text = kept_listing(lp, kit, tmp, quote)
    if text is None:
        return None
    os.makedirs(os.path.join(logs, "kept"), exist_ok=True)
    p = os.path.join(logs, "kept", os.path.splitext(os.path.basename(lp))[0] + ".txt")
    write_text(p, text)
    return "kept/" + os.path.basename(p)


# The System log's power, clock-change and boot events (once the handoff's events.ps1):
# Kernel-Power (sleep, wake, power loss), Time-Service (W32Time syncs) and Kernel-General 1 (the
# system time changed), 12 and 13 (OS start and shutdown)
EVENT_PROVIDERS = ("Microsoft-Windows-Kernel-Power", "Microsoft-Windows-Time-Service")
EVENT_GENERAL_IDS = (1, 12, 13)
EVENT_LEAD_S = 120         # the window starts this long before the run


def events_query(t_from, t_to):
    """wevtutil's XPath query for those events between two times (seconds since the epoch)."""
    ts = lambda t: time.strftime("%Y-%m-%dT%H:%M:%S.000Z", time.gmtime(t))
    prov = " or ".join("Provider[@Name='{}']".format(x) for x in EVENT_PROVIDERS)
    gen = "(Provider[@Name='Microsoft-Windows-Kernel-General'] and ({}))".format(
        " or ".join("EventID={}".format(i) for i in EVENT_GENERAL_IDS))
    return "*[System[({} or {}) and TimeCreated[@SystemTime>='{}' and @SystemTime<='{}']]]".format(prov, gen, ts(t_from), ts(t_to))


def tool_text(data):
    """A Windows tool's output as text: UTF-16 when it has a BOM or a NUL in every other byte of
    its start, else UTF-8, else the C runtime's code page."""
    if data[:2] == b"\xff\xfe" or (len(data) >= 4 and data[1:8:2] == b"\0" * len(data[1:8:2])):
        return data.decode("utf-16-le", "replace").lstrip("\ufeff")
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        return data.decode("latin-1")


def wevtutil_qe(q, fmt):
    """(text, stderr text, exit code or None) of `wevtutil qe System /q:<q> /f:<fmt>` (a query: read-only)."""
    try:
        r = subprocess.run([os.path.join(os.environ.get("SystemRoot") or "C:\\Windows", "System32", "wevtutil.exe"),
                            "qe", "System", "/q:" + q, "/f:" + fmt, "/uni:false"],
                           stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60)
        return tool_text(r.stdout or b""), tool_text(r.stderr or b""), r.returncode
    except (OSError, subprocess.SubprocessError) as e:
        return "", str(e), None


EVENT_XML = re.compile(r"<Event[ >].*?</Event>", re.S)


def event_keys(xml):
    """[(provider, event id, SystemTime)] of each event in wevtutil's /f:xml output, in its order (the same order as
    /f:text for the same query)."""
    out = []
    for ev in EVENT_XML.findall(xml or ""):
        pm = re.search(r"<Provider\b[^>]*\bName=['\"]([^'\"]*)['\"]", ev)
        im = re.search(r"<EventID\b[^>]*>\s*(\d+)\s*</EventID>", ev)
        tm = re.search(r"<TimeCreated\b[^>]*\bSystemTime=['\"]([^'\"]+)['\"]", ev)
        out.append((pm.group(1) if pm else "", im.group(1) if im else "", tm.group(1) if tm else ""))
    return out


def utc_offset(seconds):
    """UTC+hh:mm (or UTC-hh:mm) for an offset in seconds, rounded to the minute."""
    m = int(round(seconds / 60.0))
    return "UTC{}{:02d}:{:02d}".format("-" if m < 0 else "+", abs(m) // 60, abs(m) % 60)


def stamp_seconds(s):
    """Seconds since the epoch of a stamp's first 19 characters (YYYY-MM-DDTHH:MM:SS) read as UTC, or None."""
    try:
        return calendar.timegm(time.strptime((s or "")[:19], "%Y-%m-%dT%H:%M:%S"))
    except ValueError:
        return None


def stamp_fraction(s):
    """The digits after a stamp's seconds (`2026-11-18T09:21:37.4120000Z` -> `4120000`), or ''."""
    m = re.search(r"T\d\d:\d\d:\d\d\.(\d+)", s or "")
    return m.group(1) if m else ""


def stamp_ns(s):
    """The fraction of a second of a stamp in nanoseconds (`...37.4122345Z` -> 412234500; any number of digits, cut
    after the ninth), or 0 when it gives none."""
    f = stamp_fraction(s)[:9]
    return int(f.ljust(9, "0")) if f else 0


# two stamps of one event agree to this many nanoseconds: wevtutil's text Date has millisecond precision padded with
# zeros (`37.4120000Z`), its /f:xml SystemTime the event's own 100-ns digits (`37.4122345Z`), cut or rounded to the
# millisecond (a PC run's review: a digit-by-digit match never paired those)
SAME_INSTANT_NS = 1000000


def same_instant_offsets(evs, keys):
    """The local-minus-UTC offset of each (text block, /f:xml key) pair in whole seconds, or None when a pair cannot be
    the same event's two times: its Date or SystemTime does not read, or the two instants are not one whole quarter
    hour apart to within 1 ms (SAME_INSTANT_NS: the text Date's millisecond against SystemTime's 100-ns digits, cut or
    rounded). A misordered /f:xml of events alike in source and id (one PC run's five were all Time-Service 158)
    gives instants that are no quarter hour apart, or offsets that are not all the same."""
    offs = []
    for b, k in zip(evs, keys):
        m = re.search(r"(?m)^\s*Date: (\S+)", b)
        lt, st = stamp_seconds(m.group(1)) if m else None, stamp_seconds(k[2])
        if lt is None or st is None:
            return None
        d = (lt - st) * 10 ** 9 + stamp_ns(m.group(1)) - stamp_ns(k[2])
        q = int(round(d / (900.0 * 10 ** 9))) * 900
        if abs(d - q * 10 ** 9) > SAME_INSTANT_NS:
            return None
        offs.append(q)
    return offs


def utc_events(text, keys):
    """wevtutil's /f:text output with each event's true UTC time beside its Date: that Date is the PC's local time
    although it ends in Z (on a PC at UTC-05:00: events read as UTC, five hours off the step times). Each Event[n]
    block's `Date:` line becomes `Date (local time, UTC+hh:mm):` (its trailing Z cut) and a `SystemTime (UTC):` line
    from /f:xml follows it, the two paired by order and checked by source and event id, and by one offset for every
    event that is a whole quarter hour to within 1 ms (same_instant_offsets; a PC run's review: events alike in source
    and id, misordered, would otherwise pair with the wrong SystemTimes). (text, how): how says
    whether the pairing held; when it did not, each Date is labelled with this PC's own offset at that time instead."""
    blocks = re.split(r"(?m)^(?=Event\[\d+\])", text)
    evs = [b for b in blocks if re.match(r"Event\[\d+\]", b)]
    paired = len(evs) == len(keys) and all(
        re.search(r"(?m)^\s*Source: " + re.escape(k[0]) + r"\s*$", b) and re.search(r"(?m)^\s*Event ID: " + k[1] + r"\s*$", b)
        for b, k in zip(evs, keys))
    offs = same_instant_offsets(evs, keys) if paired else None
    times_ok = bool(offs) and len(set(offs)) == 1
    paired = paired and times_ok
    out, i = [], 0
    for b in blocks:
        if not re.match(r"Event\[\d+\]", b):
            out.append(b)
            continue
        k, ko = (keys[i], offs[i]) if paired else (None, None)
        i += 1

        def fix(m, k=k, ko=ko):
            local = m.group(2).rstrip()
            lt = stamp_seconds(local)
            if k and k[2] and ko is not None:
                return "{}Date (local time, {}): {}\n{}SystemTime (UTC): {}".format(
                    m.group(1), utc_offset(ko), local.rstrip("Z"), m.group(1), k[2])
            off = time.localtime(lt).tm_gmtoff if lt is not None else None
            return "{}Date (local time{}): {}".format(m.group(1), ", this PC's offset " + utc_offset(off) if off is not None
                                                      else "", local.rstrip("Z"))
        out.append(re.sub(r"(?m)^(\s*)Date: (.*)$", fix, b, count=1))
    if not evs:
        how = "no event"
    elif paired:
        how = "each Date is the PC's local time; its UTC time (SystemTime, from wevtutil /f:xml) is the line below it"
    else:
        how = ("each Date is the PC's local time, labelled with this PC's offset (wevtutil /f:xml gave {} event(s) for {} "
               "in the text, or another order, or times that are not the same instants at one quarter-hour offset: no "
               "SystemTime paired)".format(len(keys), len(evs)))
    return "".join(out), how


def system_events(logs, t_start, t_end=None):
    """Write events.txt in the run's logs folder: the System log's events above from
    EVENT_LEAD_S before the run's start to now, read with wevtutil (read-only: qe), so the zip
    brings them back with the logs. Each event's Date (wevtutil's text form: the PC's local time,
    though it ends in Z) is labelled with its offset, and its UTC SystemTime (the same query in
    /f:xml) is the line below it (utc_events). Off Windows (the dry run) it says NOT READ. Returns
    its first line, which RESULT.txt repeats."""
    t_end = time.time() if t_end is None else t_end
    head = "EVENTS: System log, Kernel-Power, Time-Service and Kernel-General ids {}, {} to {} (UTC)".format(
        ", ".join(str(i) for i in EVENT_GENERAL_IDS), time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(t_start - EVENT_LEAD_S)),
        time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(t_end)))
    if not WINDOWS:
        first = "EVENTS: NOT READ (not Windows: the kit builder's dry run)"
        write_text(os.path.join(logs, "events.txt"), first + "\n")
        return first
    q = events_query(t_start - EVENT_LEAD_S, t_end)
    out, err, code = wevtutil_qe(q, "text")
    n = len(re.findall(r"(?m)^Event\[\d+\]", out))
    if code != 0:
        first = "{}: NOT READ (wevtutil exit {}: {})".format(head, code, " ".join(err.split())[:300])
    else:
        first = "{}: {} event(s)".format(head, n)
    body, how = out.replace("\r\n", "\n"), ""
    if code == 0 and n:
        xml, xerr, xcode = wevtutil_qe(q, "xml")
        body, how = utc_events(body, event_keys(xml) if xcode == 0 else [])
        if xcode != 0:
            how += "; wevtutil /f:xml exit {}: {}".format(xcode, " ".join(xerr.split())[:200])
    write_text(os.path.join(logs, "events.txt"), first + "\n" + ("times: " + how + "\n" if how else "") +
               ("query: " + q + "\n") + (body if out.strip() else "none\n"))
    return first


def main(argv):
    a = {"kit": None, "git_root": None, "real_git_root": None, "ps_facts": None, "quick": False, "only": None,
         "skip": set(), "probes": False, "model": None, "effort": None, "max_turns": "3", "steps": None, "tmp": None,
         "arch": None, "accept_times": False, "mask_profile": None, "budget_s": None, "session": False}
    i = 0
    flags = {"--kit": "kit", "--git-root": "git_root", "--real-git-root": "real_git_root", "--ps-facts": "ps_facts",
             "--model": "model", "--effort": "effort", "--max-turns": "max_turns", "--steps": "steps", "--tmp": "tmp",
             "--arch": "arch", "--mask-profile": "mask_profile", "--budget-s": "budget_s"}
    while i < len(argv):
        x = argv[i]
        if x in flags and i + 1 < len(argv):
            a[flags[x]] = argv[i + 1] or None
            i += 2
            continue
        if x in ("--only", "--skip") and i + 1 < len(argv):
            ids = {s for s in argv[i + 1].split(",") if s}
            if x == "--only":
                a["only"] = ids
            else:
                a["skip"] = ids
            i += 2
            continue
        if x == "--quick":
            a["quick"] = True
        elif x == "--probes":
            a["probes"] = True
        elif x == "--session":
            a["session"] = True
        elif x == "--accept-times":
            a["accept_times"] = True
        else:
            print("runkit: unknown argument {!r}".format(x))
            return 2
        i += 1
    if not a["kit"]:
        print("runkit: --kit DIR is required")
        return 2
    kit = os.path.abspath(a["kit"])
    if a["probes"] and (not a["model"] or not a["effort"]):
        print("runkit: --probes needs --model and --effort (every probe session names both)")
        return 2
    if not re.match(r"^[1-9][0-9]?$", a["max_turns"] or ""):
        print("runkit: --max-turns is 1-99")
        return 2
    if a["budget_s"] is not None and not re.match(r"^[1-9][0-9]{0,5}$", a["budget_s"]):
        print("runkit: --budget-s is whole seconds, 1 or more")
        return 2
    if a["arch"] is not None:
        a["arch"] = a["arch"].lower()
        if a["arch"] not in ARCHES:
            print("runkit: --arch is {}".format(" or ".join(ARCHES)))
            return 2
    repo = os.path.join(kit, SNAPSHOT)
    kitj = read_json(os.path.join(repo, "KIT.json"))
    steps_path = a["steps"] or os.path.join(repo, "tests", "windows", "kit", "steps.json")
    steps, problems = load_steps(steps_path)
    if problems:
        print("\n".join(problems))
        return 2
    known = {s["id"] for s in steps}
    for ids in (a["only"] or set(), a["skip"]):
        for s in sorted(ids - known):
            print("runkit: no step {!r} (steps: {})".format(s, ", ".join(sorted(known))))
            return 2

    # one run at a time in this kit (runbook: runs never overlap): before anything is written
    if not take_lock(kit):
        print("runkit: another run of this kit is running (it holds {}): wait until it prints DONE, then start "
              "run.cmd again. Runs must not overlap, in this kit or in another one: they share Git for Windows' MSYS "
              "state".format(fwd(os.path.join(kit, "w", "run.lock"))))
        return LOCK_EXIT
    run_id = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime())
    logs = os.path.join(kit, "logs", run_id)
    os.makedirs(logs)
    host = Host(kit, a["git_root"], a["real_git_root"], args=a, tmp=a["tmp"] and os.path.abspath(a["tmp"]))
    host.mask_profile = a["mask_profile"] and os.path.abspath(a["mask_profile"])
    host.notes.append(step_env_note(host.env, kit))
    for v in host.tokens:   # {logs}: this run's log folder (the probes' PROBE_OUT is under it)
        host.tokens[v]["logs"] = fwd(logs)
    awake = keep_awake()
    if awake:
        host.notes.append(awake)
    for sig in (signal.SIGINT, signal.SIGTERM, getattr(signal, "SIGBREAK", None)):
        if sig is not None:
            signal.signal(sig, _stop)
    stopped = False
    def say(s):
        print(s, flush=True)
    say("winkit run {} (kit {}, commit {})".format(run_id, kitj.get("kit_id", "?"), kitj.get("commit", "?")[:12]))
    rows = []
    t_start = time.time()

    with open(os.path.join(logs, "00-kit-verify.log"), "w", encoding="utf-8", newline="\n") as log:
        say("[kit-verify] checking the kit's files against r/kit/files.sha256 and r/kit/files.mtime, that every file "
            "of the zip is here (KIT.json's count), and that its temp root lies in no git work tree")
        t0 = time.time()
        buf = io.StringIO()
        bad, timed = verify_kit(kit, buf)
        log.write(buf.getvalue())
        unpacked = [ln for ln in buf.getvalue().splitlines() if ln.startswith("UNPACK: FAIL")]
        placed = verify_temp_root(host.tmp, log) or verify_temp_root(host.repo_tmp, log)
        run_leftovers(kit, host.tmp, host.repo_tmp, log)
    times_only = bool(bad) and bad == timed
    if placed:
        # the place is not accepted by -AcceptTimes: every step would run in some repo
        rows.append(("kit-verify", "-", "FAIL", 1, time.time() - t0, placed))
        say("    FAIL: {}. Nothing else runs: unpack the kit to a folder outside any repo and any .planning "
            "folder, such as C:\\winkit (runbook step O-6), and start run.cmd there.".format(placed))
    elif times_only and a["accept_times"]:
        why = ("{} file time(s) differ, accepted with -AcceptTimes: records that read fixture times (the queue "
               "stub's) may fail for that reason".format(timed))
        rows.append(("kit-verify", "-", "WARN", 1, time.time() - t0, why))
        say("    WARN: " + why)
        bad = 0
    else:
        rows.append(("kit-verify", "-", "PASS" if not bad else "FAIL", 0 if not bad else 1, time.time() - t0, ""))
        say("    {}".format(rows[-1][2]))
    if bad and times_only and not a["accept_times"]:
        say("    Only file times differ ({} files; see 00-kit-verify.log). Copy the zip again and unpack it with "
            "Windows' own tar, in PowerShell & \"$env:SystemRoot\\System32\\tar.exe\" -xf <zip> -C C:\\ (runbook step "
            "O-6); if the times are lost again, start run.cmd -AcceptTimes to run the steps anyway.".format(timed))
    for ln in unpacked:
        say("    " + ln)
    if bad:
        say("    The kit's files are not the ones built ({} missing, changed, with another time or not listed; see "
            "00-kit-verify.log). Nothing else runs: delete the kit folder (runbook step O-11), copy the zip again and "
            "unpack it with Windows' own tar, in PowerShell & \"$env:SystemRoot\\System32\\tar.exe\" -xf <zip> -C C:\\ "
            "(O-6), then start run.cmd again.".format(bad))
    # the log's verdict, its last line (the KIT FILES and TEMP ROOT lines above it say why; the
    # RUN FOLDERS line is a count): what a reader checks, so a new line above it changes no check
    with open(os.path.join(logs, "00-kit-verify.log"), "a", encoding="utf-8", newline="\n") as log:
        log.write("KIT-VERIFY: {}\n".format(rows[-1][2]))

    say("[facts] host facts")
    t0 = time.time()
    f = facts(host, a["ps_facts"])
    f.update({"run_id": run_id, "kit_id": kitj.get("kit_id"), "commit": kitj.get("commit"),
              "kit_path_length": len(fwd(kit).encode("utf-8")), "snapshot_path_length": len(fwd(repo).encode("utf-8")),
              "records_repo_length": kitj.get("records_repo_length")})
    if kitj.get("records_repo_length") and f["snapshot_path_length"] > kitj["records_repo_length"]:
        f["notes"].append("the snapshot's path ({} bytes) is longer than the recording repo's ({}): records whose temp "
                          "folder lies in the repo cannot be padded to their recorded length and fail on byte counts".format(
                              f["snapshot_path_length"], kitj["records_repo_length"]))
    write_text(os.path.join(logs, "01-facts.json"), json.dumps(f, indent=2, sort_keys=True) + "\n")
    rows.append(("facts", "-", "PASS", 0, time.time() - t0, ""))
    if a["budget_s"]:
        stream_step(kit, host, "kit-verify", rows[0][2], rows[0][3], rows[0][4], rows[0][5], os.path.join(logs, "00-kit-verify.log"))
        stream_step(kit, host, "facts", "PASS", 0, rows[1][4], "", os.path.join(logs, "01-facts.json"))

    n = 1
    for s in steps:
        for v in s["variants"]:
            n += 1
            sid = s["id"]
            label = "{}@{}".format(sid, v)
            reason = None
            if placed:
                reason = "kit-verify failed: " + placed
            elif bad:
                reason = "kit-verify failed: copy the zip again and unpack it with tar (O-6)"
            elif stopped or STATE["stop"]:
                stopped = True
                reason = "the run was stopped (Ctrl-C or SIGTERM)"
            elif a["only"] is not None and sid not in a["only"]:
                reason = "not in --only"
            elif sid in a["skip"]:
                reason = "--skip"
            elif a["quick"] and s.get("long"):
                reason = "quick run (-Quick)"
            elif v in host.missing:
                reason = host.missing[v]
            else:
                for need in s.get("needs", []):
                    if need.startswith("optin:") and not a.get(need[6:]):
                        reason = "opt-in: run with " + ("-Session" if need == "optin:session" else "-Probes -Model M -Effort E")
                        break
                    if need.startswith("file:"):
                        rel = fill(need[5:], host.tokens[v])
                        if not os.path.isfile(os.path.join(repo, *rel.split("/"))):
                            reason = "not in the kit: " + rel
                            break
            limit = s["timeout_s"]
            if not reason and a["budget_s"]:
                # the run's own time budget (the port's round, which must end and bring its logs back
                # before the PC ends it): no step starts in its last minute, none runs past it
                left = int(int(a["budget_s"]) - (time.time() - t_start))
                if left < 60:
                    reason = "the run's time budget ({} s) is over".format(a["budget_s"])
                limit = min(limit, left)
            if reason:
                rows.append((sid, v, "NOT RUN", None, 0.0, reason))
                say("[{}] NOT RUN: {}".format(label, reason))
                if a["budget_s"]:
                    stream_step(kit, host, label, "NOT RUN", None, 0.0, reason, None)
                continue
            t = host.tokens[v]
            cmd = [fill(w, t) for w in s["argv"]]
            env = dict(host.envs[v]) if opt_in(s) else isolated_env(host.envs[v], kit)
            for k, x in s.get("env", {}).items():
                env[k] = fill(x, t)
            if a["budget_s"]:
                env["WINKIT_LEFT_S"] = str(limit)    # a step that can stop early reads it (tools/native-pc-suite)
            say("[{}] {} (limit {} min)".format(label, s["title"], limit // 60))
            lp = os.path.join(logs, "{:02d}-{}-{}.log".format(n, sid, v))
            with open(lp, "wb") as log:
                head = "# step {}\n# argv: {}\n# cwd: {}\n# started: {}\n".format(
                    label, json.dumps(cmd), fwd(repo), time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()))
                if WINDOWS and v == "git-bash":
                    # the MSYS state this step starts in: a Git Bash window or another run opened
                    # after the start shows here, not in the facts
                    m = msys_view(host, env)
                    head += "# msys: {} live msys-2.0.dll process(es); /tmp: {}; temp root as MSYS: {}\n".format(
                        m.get("msys_processes"), m.get("mount_tmp") or m.get("mount"), m.get("tmp_as_msys"))
                    if m.get("warn"):
                        head += "# WARN " + m["warn"] + "\n"
                        say("    WARN " + m["warn"])
                log.write(head.encode("utf-8"))
                log.flush()
                status, code, secs = run_cmd(cmd, env, repo, limit, log, say)
                log.write("\n# {} exit {} after {:.1f} s\n".format(status, code, secs).encode("utf-8"))
            note = ran_nothing(lp) if status == "PASS" else None
            rows.append((sid, v, status, code, secs, note or ""))
            try:
                kept = write_kept(logs, lp, kit, host.tmp, s.get("kept_quote", []))
            except (OSError, ValueError) as e:
                kept = None
                say("    kept folders not listed: {}".format(e))
            if kept:
                say("    kept folders listed in {}".format(kept))
            say("    {}{} (exit {}, {:.0f} s)".format(status, " (0 run)" if note else "", code, secs))
            if a["budget_s"]:
                stream_step(kit, host, label, status, code, secs, note or "", lp)
            if status == "STOPPED":
                stopped = True
                say("Stopped: the rest is NOT RUN; masking and zipping the logs (do not close the window)")

    say("[events] the System log's power, clock and boot events of this run (read-only)")
    say("    " + system_events(logs, t_start))
    with open(os.path.join(logs, "steps.tsv"), "w", encoding="utf-8", newline="\n") as tsv:
        tsv.write("step\tvariant\tstatus\texit\tseconds\treason\n")
        for r in rows:
            tsv.write("{}\t{}\t{}\t{}\t{:.1f}\t{}\n".format(r[0], r[1], r[2], "" if r[3] is None else r[3], r[4], r[5]))
    run = {"kit_format": KIT_FORMAT, "run_id": run_id, "kit_id": kitj.get("kit_id"), "commit": kitj.get("commit"),
           "name": kitj.get("name"), "host_os": "windows" if WINDOWS else platform.system().lower(), "arch": host.arch,
           "dry_run": not WINDOWS, "quick": a["quick"], "probes": a["probes"], "stopped": stopped,
           "accept_times": a["accept_times"],
           "seconds": round(time.time() - t_start, 1),
           "steps": [{"step": r[0], "variant": r[1], "status": r[2], "exit": r[3], "seconds": round(r[4], 1),
                      "reason": r[5]} for r in rows]}
    write_text(os.path.join(logs, "run.json"), json.dumps(run, indent=2) + "\n")
    for sig in (signal.SIGINT, signal.SIGTERM, getattr(signal, "SIGBREAK", None)):
        if sig is not None:
            signal.signal(sig, signal.SIG_IGN)
    finish(kit, logs, run, kitj, host, say)
    return 0 if not (bad or placed) else 1


def run_masker(host):
    hn = socket.gethostname() or ""
    return Masker(host.env, extra_names=[(hn, "<HOST>"), (hn.split(".")[0], "<HOST>")],
                  extra_paths=[x for x in (getattr(host, "mask_profile", None),) if x])


STREAM_MAX = 4 * 1024 * 1024    # bytes of one step's log that the stream carries: its start and its end


def stream_step(kit, host, label, status, code, secs, reason, log_path):
    """Append a step's row and its masked log (deflated, base64) to logs-out/stream.txt. A log that still holds a
    private value after masking is left out, as finish() holds it back."""
    m = run_masker(host)
    out_dir = os.path.join(kit, "logs-out")
    os.makedirs(out_dir, exist_ok=True)
    lines = [m.mask("PC-ROUND ROW\t{}\t{}\t{}\t{:.1f}\t{}".format(
        label, status, "" if code is None else code, secs, " ".join(reason.split())).encode("utf-8")).decode("utf-8", "replace")]
    if log_path:
        with open(log_path, "rb") as f:
            data = f.read()
        if len(data) > STREAM_MAX:
            half = STREAM_MAX // 2
            data = data[:half] + b"\n# ... cut here, see the zip ...\n" + data[-half:]
        data = m.mask(data)
        if m.leaks(data):
            lines.append("PC-ROUND HELD {}".format(os.path.basename(log_path)))
        else:
            z = zlib.compress(data, 9)
            text = base64.b64encode(z).decode("ascii")
            lines.append("PC-ROUND STEP {} {} {}".format(os.path.basename(log_path), len(z), hashlib.sha256(z).hexdigest()))
            lines += [text[i:i + 100] for i in range(0, len(text), 100)] + ["PC-ROUND STEP-END"]
    p = os.path.join(kit, "logs-out", "stream.txt")
    with open(p, "ab") as f:
        f.write(("\r\n".join(lines) + "\r\n").encode("utf-8"))


SAFE_NAME = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._@-]*$")   # a name tools/windows-kit --import takes


def log_files(logs):
    """The relative paths (with /) of the files under logs, sub-folders too (the probes write
    into {logs}/probes), and the links and odd names found there."""
    files, odd = [], []
    for d, dirs, fs in os.walk(logs):
        dirs.sort()
        for x in list(dirs):
            if os.path.islink(os.path.join(d, x)):
                dirs.remove(x)
                odd.append(os.path.relpath(os.path.join(d, x), logs).replace(os.sep, "/"))
        for x in sorted(fs):
            rel = os.path.relpath(os.path.join(d, x), logs).replace(os.sep, "/")
            if os.path.islink(os.path.join(d, x)) or not all(SAFE_NAME.match(seg) for seg in rel.split("/")):
                odd.append(rel)
            else:
                files.append(rel)
    return files, odd


def zip_leaks(zp, names, paths):
    """tools/windows-kit --dry-run's LEAK check, by the masker's own rule (the boundary rule
    above Masker, the one finish() holds a log back by): [[member, [labels]]] for each member of
    the logs zip zp that still holds one of names (as <USER>) or paths (as <PROFILE>, in every
    spelling Masker knows, the dash spelling of a folder name too)."""
    m = Masker({}, extra_names=[(v, "<USER>") for v in names], extra_paths=list(paths))
    out = []
    with zipfile.ZipFile(zp) as z:
        for nm in z.namelist():
            lk = m.leaks(z.read(nm))
            if lk:
                out.append([nm, lk])
    return out


def finish(kit, logs, run, kitj, host, say=print):
    """Mask every file under the run's log folder (sub-folders too), hold back a file that still
    holds a private value (or is a link, or has a name the import refuses), write RESULT.txt with
    each file's replacement counts and zip the folder, keeping relative paths. Returns the zip's
    path."""
    m = run_masker(host)
    held, masked = [], []
    files, odd = log_files(logs)
    for rel in odd:
        held.append((rel, ["a link or a name tools/windows-kit --import refuses"]))
    for rel in files:
        p = os.path.join(logs, *rel.split("/"))
        with open(p, "rb") as fh:
            data = fh.read()
        out = m.mask(data)
        if m.counts:
            masked.append((rel, dict(m.counts)))
        if out != data:
            with open(p, "wb") as fh:
                fh.write(out)
        lk = m.leaks(out)
        if lk:
            held.append((rel, ["still holds " + ", ".join(lk) + " after masking"]))
    counts = {}
    for st in run["steps"]:
        counts[st["status"]] = counts.get(st["status"], 0) + 1
    name = "{}-winkit-logs-{}-{}.zip".format(kitj.get("name") or "kit", (kitj.get("kit_id") or "nokit")[:8], run["run_id"])
    out_dir = os.path.join(kit, "logs-out")
    os.makedirs(out_dir, exist_ok=True)
    zp = os.path.join(out_dir, name)
    lines = ["winkit run {}".format(run["run_id"]), "kit {} at commit {}".format(kitj.get("kit_id"), kitj.get("commit")),
             "host {} {}{}".format(run["host_os"], run["arch"], " (dry run)" if run["dry_run"] else ""),
             "steps: " + ", ".join("{} {}".format(v, k) for k, v in sorted(counts.items())), ""]
    for st in run["steps"]:
        zero = st["status"] == "PASS" and (st["reason"] or "").startswith("0 run:")
        ran = "exit {} after {} s".format(st["exit"], st["seconds"])
        text = st["reason"] if st["status"] == "NOT RUN" else ran + ("; " + st["reason"] if st["reason"] else "")
        lines.append("{:<8} {:<28} {}".format("PASS (0 run)" if zero else st["status"],
                                              st["step"] + ("@" + st["variant"] if st["variant"] != "-" else ""), text))
    extra = []   # what the run wrote beside the step logs: the events and the kept-folder listings
    for rel in files:
        if rel == "events.txt" or rel.startswith("kept/"):
            with open(os.path.join(logs, *rel.split("/")), "rb") as fh:
                first = m.mask(fh.readline()).decode("utf-8", "replace").strip()
            n = 0
            if rel.startswith("kept/"):
                with open(os.path.join(logs, *rel.split("/")), "rb") as fh:
                    n = sum(1 for ln in fh if KEPT_LISTED.match(ln))
            extra.append(first if rel == "events.txt" else "KEPT {}: {} folder(s) listed".format(rel, n))
    if extra:
        lines.append("")
        lines += extra
    if masked:   # a name that is also a common word shows as a high count here
        lines.append("")
    for rel, c in masked:
        lines.append("MASKED {}: {}".format(rel, ", ".join("{} {}".format(k, v) for k, v in sorted(c.items()))))
    for rel, why in held:
        lines.append("HELD BACK {}: {}; not in the zip".format(rel, "; ".join(why)))
    lines += ["", "Bring back this run's zip, logs-out/" + name + ", and every other zip in logs-out"]
    # the summary holds step reasons (a Git folder under the profile, say): masked as the logs are
    write_text(os.path.join(logs, "RESULT.txt"),
               m.mask(("\n".join(lines) + "\n").encode("utf-8")).decode("utf-8", "surrogateescape"))
    skip = {rel for rel, _ in held}
    with zipfile.ZipFile(zp, "w", zipfile.ZIP_DEFLATED) as z:
        for rel in sorted(set(log_files(logs)[0]) - skip):
            z.write(os.path.join(logs, *rel.split("/")), "logs/{}/{}".format(run["run_id"], rel))
    say("")
    say("\n".join(lines[:4]))
    if held:
        say("{} log file(s) held back: see RESULT.txt".format(len(held)))
    say("")
    say("DONE. Bring back this zip (and every other zip in logs-out):")
    say("  " + zp)
    return zp


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
