"""Tests of tools/lib/launcher_cases.py (tools/helper-replay --cases): the branch's spec and
cases pass the static check; each planted fault in a temp copy of what the check reads is
reported with its line; the cases catch planted faults in a copy of the sh shim (and pass on the
unplanted copy); --entry runs a program as it is and skips the sh-only cases; windows-tagged cases
are not run against the sh shim; the targets table expands with the entry's windows_routed flag;
the stub helper keeps its contract (SPEC.md §11)."""
import contextlib, importlib.machinery, importlib.util, io, json, os, re, shutil, stat, subprocess, sys, tempfile, time, unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, HERE)
import launcher_cases as LC  # noqa: E402

NAME = json.loads(LC.read(REPO, "brand.json"))["name"]
LAUNCHER = "plugin/scripts/{}-store".format(NAME)
OPERANDS = "tests/launcher/path-operands.tsv"
PARTS = ["brand.json", LAUNCHER, LC.HOOKS, LC.SPEC, LC.STUB, LC.TARGETS, LC.PLATFORM, LC.CASES]

# What the sh shim does only once windows_routed is 1 (tests/launcher/SPEC.md, "With the windows_routed
# flip"), and wrong forms of it, as edits of the generated shim
FLIP_CASES = "^(targets-windows-rows|helper-missing|shim-paths|shim-known-bad-rows)$"
KNOWN = "  ! store_known 2>/dev/null || store_why=exec-failed\n"
ROWS = "for store_tgt in windows-amd64 windows-arm64; do"
CHECK = "store_manifest || { store_tgt=$store_own; return 1; }"
FLIP_WRONG = (
    ("the other row's file runs", ("      store_tgt=$store_own ;;\n", "      store_tgt=$store_own; return 0 ;;\n"),
     r"^FAIL targets-windows-rows step 5 \(ident\): (exit|stdout) "),
    ("one row alone", ("store_pick || return 1\n", "store_manifest || return 1\n"),
     r"^FAIL targets-windows-rows step 1 \(ident\): stdout \[stub ident "),
    ("SessionStart checks one row", ('store_pick && store_fits "$@"; }; then', 'store_manifest && store_fits "$@"; }; then'),
     r"^FAIL targets-windows-rows step 9 \(hook SessionStart\): stdout \[perl \S+ hook SessionStart fallback=\n"),
    ("own row first", (ROWS, ROWS.replace("in windows", 'in "$store_own" windows')),
     r"^FAIL targets-windows-rows step 10 \(ident\): stdout \[perl \S+ ident fallback=no-binary"),
    ("the other row's line and file only",
     (CHECK, "if ! store_manifest; then if [ \"$store_tgt\" = \"$store_own\" ] || [ \"$store_why\" = no-binary ]; "
             "then store_tgt=$store_own; return 1; fi; fi"),
     r"^FAIL targets-windows-rows step 1[01] \(ident\): stdout "),
    ("the payload's rest stays unread", ('[ "$store_windows_routed" != 1 ] || cat >/dev/null; } 2>/dev/null |', "} 2>/dev/null |"),
     r"^FAIL helper-missing step 21 \(hook Stop\): the entry did not read its stdin to the end"),
    ("the other file's marker is not looked for", ("store_bin=${store_other:-$store_bin}\n" + KNOWN, "\n"),
     r"^FAIL shim-known-bad-rows step 1 \(status\): stdout \[stub status "),
    ("the other file's marker alone", (KNOWN + "  # A marker", "  # A marker"),
     r"^FAIL shim-known-bad-rows step 3 \(status\): stdout \[stub status "),
)


def routed_launcher():
    """The launcher as tools/build renders it once src/native/routing.json routes Windows."""
    loader = importlib.machinery.SourceFileLoader("build_for_cases", os.path.join(REPO, "tools", "build"))
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader(loader.name, loader))
    loader.exec_module(mod)
    subs = mod.routing()[0]
    mod.routing = lambda: (subs, 1)
    return mod.launcher_text(json.loads(LC.read(REPO, "brand.json")))


class Args:
    def __init__(self, **kw):
        self.files, self.list, self.check, self.only, self.verbose, self.keep = (), False, False, None, False, False
        self.entry = self.shell = self.stub = self.test_entry = self.windows_routed = None
        self.expect_target = None
        self.__dict__.update(kw)


def run(root, **kw):
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        code = LC.main(Args(**kw), root)
    return code, out.getvalue()


class Copy(unittest.TestCase):
    """A temp copy of the parts the cases read."""

    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="test-launcher-cases-")
        for rel in PARTS:
            src = os.path.join(REPO, *rel.split("/"))
            dst = os.path.join(self.root, *rel.split("/"))
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            if os.path.isdir(src):
                shutil.copytree(src, dst)
            else:
                shutil.copy2(src, dst)

    def tearDown(self):
        shutil.rmtree(self.root, ignore_errors=True)

    def path(self, rel):
        return os.path.join(self.root, *rel.split("/"))

    def edit(self, rel, old, new, count=1):
        with open(self.path(rel), encoding="utf-8", newline="") as f:
            text = f.read()
        self.assertEqual(text.count(old), count, "{!r} in {}".format(old, rel))
        with open(self.path(rel), "w", encoding="utf-8", newline="") as f:
            f.write(text.replace(old, new))

    def route(self, subs):
        """The launcher copy's generated routing table, whatever this repo's holds, as subs."""
        with open(self.path(LAUNCHER), encoding="utf-8", newline="") as f:
            old = re.findall(r"(?m)^store_native='[^']*'$", f.read())
        self.assertEqual(len(old), 1)
        self.edit(LAUNCHER, "\n" + old[0] + "\n", "\nstore_native='{}'\n".format(subs))

    def case(self, cid):
        with open(self.path(LC.CASES + "/" + cid + ".json"), encoding="utf-8") as f:
            return json.load(f)

    def save_case(self, c, name=None):
        with open(self.path(LC.CASES + "/" + (name or c["id"]) + ".json"), "w", encoding="utf-8") as f:
            f.write(json.dumps(c, indent=1, ensure_ascii=False) + "\n")

    def assertLines(self, out, *patterns):
        for p in patterns:
            self.assertRegex(out, "(?m)" + p, out[-3000:])


class ProbeTimes(unittest.TestCase):
    """The rule beside the numbers in src/native-probe.pl: a probe leaves the hook that follows its own
    budget, the helpers' wait for a child that ignores TERM and 0.2 s, and the script 0.2 s more than
    the file. What the native hook keeps of the limit it is told (KEEP_MS in limit.rs) holds that wait and
    0.3 s, and takes nothing from its budget after a quick probe."""

    def numbers(self):
        def one(rel, rx):
            got = re.findall(rx, LC.read(REPO, rel), re.M)
            self.assertEqual(len(got), 1, rel + ": " + rx)
            return float(got[0])
        hooks = json.loads(LC.read(REPO, "src/hooks.json"))["hooks"]["SessionStart"]
        timeouts = {h["timeout"] for g in hooks for h in g["hooks"]}
        self.assertEqual(len(timeouts), 1)
        return {"timeout": timeouts.pop(),
                "native": one("native/src/corelib/hook/start_compact.rs", r"^const BUDGET_MS: i64 = (\d+);") / 1000,
                "keep": one("native/src/corelib/hook/limit.rs", r"^const KEEP_MS: i64 = (\d+);") / 1000,
                "perl": one("plugin/helper/cmd/hook.pl", r"^our \$SESSION_COMPACT_MS = (\d+);") / 1000,
                "native wait": one("native/src/proc/run.rs", r"^const REAP_WAIT_MS: u64 = (\d+);") / 1000,
                "perl wait": one("plugin/helper/lib/util.pm", r"^ +my \$gone = poll\((\d+), 20, sub") / 1000,
                "limit": one("src/native-probe.pl", r"^our \$LIMIT_DS = (\d+);") / 10,
                "run": one("src/native-probe.pl", r"^my \$RUN_S = ([\d.]+);")}

    @staticmethod
    def broken(n):
        left = n["timeout"] - 0.3 - n["limit"]    # the watchdog is the timeout less 0.3 s (HOOK-4)
        return [what for what, bad in (
            ("the native hook has less than it needs", left + 1e-9 < n["native"] + n["native wait"] + 0.2),
            ("the native hook keeps too little for its end", n["keep"] + 1e-9 < n["native wait"] + 0.3),
            ("a quick probe costs the native hook's budget", n["timeout"] - 0.4 + 1e-9 < n["native"] + n["keep"]),
            ("Perl after a bad probe has less than it needs", left + 1e-9 < n["perl"] + n["perl wait"] + 0.2),
            ("the script has less than 0.2 s beside the file", n["limit"] + 1e-9 < n["run"] + 0.2)) if bad]

    def test_the_hook_keeps_its_budget(self):
        n = self.numbers()
        self.assertEqual(self.broken(n), [], n)
        for key, by in (("limit", 0.1), ("run", 0.1), ("native", 0.1), ("perl", 0.1),
                        ("native wait", 0.1), ("keep", -0.1), ("keep", 0.6), ("perl wait", 0.1), ("timeout", -0.1)):
            with self.subTest(key, by=by):    # no number can move alone
                self.assertNotEqual(self.broken(dict(n, **{key: n[key] + by})), [])


class FallbackReasons(unittest.TestCase):
    """One helper case per reason the launcher gives a call it runs in Perl (tests/helper/cases/core/NF-01-*):
    one helper_native_fallback row a session, which `report` exports. run.pl runs them."""

    def test_every_reason_has_its_case(self):
        sh = LC.read(REPO, LAUNCHER)
        given = set(re.findall(r"\bstore_why=([a-z][a-z-]*)", sh)) | set(re.findall(r"\bSTORE_NATIVE_FALLBACK=([a-z][a-z-]*)", sh))
        self.assertIn("exec-failed", given)
        hook = LC.read(REPO, "plugin/helper/cmd/hook.pl")
        listed = set(re.search(r"%NATIVE_FALLBACK = map \{ \$_ => 1 \} qw\(([^)]*)\)", hook).group(1).split())
        self.assertEqual(listed - given, {"quarantine"}, "quarantine is reserved: no launcher gives it")
        for why in sorted(given):
            with self.subTest(why):
                c = json.loads(LC.read(REPO, "tests/helper/cases/core/NF-01-{}/case.json".format(why)))
                start = next(s for s in c["steps"] if s.get("argv") == ["hook", "SessionStart"])
                rows = [r for r in start["expect"]["rows"] if r["ev"] == "helper_native_fallback"]
                self.assertEqual([(r["fields"], r["count"]) for r in rows], [({"reason": why}, 1)])
                self.assertIn(["report", "--out", "$TMP/out"], [s.get("argv") for s in c["steps"]])
                self.assertEqual(c["steps"][-1]["expect"], {"exit": 0, "stdout": "helper_native_fallback {} -\n".format(why)})


class Branch(unittest.TestCase):
    def test_check_passes(self):
        code, out = run(REPO, check=True)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^CASES CHECK: PASS \(\d+ requirements, \d+ cases \(\d+ windows, \d+ sh\), \d+ items\)$")

    def test_platform_case_ids_resolve(self):
        items = LC.platform_items(REPO)
        names = {os.path.basename(p)[:-5] for p in LC.case_files(REPO)}
        for w, cids in items.items():
            for cid in cids:
                self.assertIn(cid, names, w)

    def test_list_names_the_windows_cases(self):
        code, out = run(REPO, list=True)
        self.assertEqual(code, 0, out)
        spec = LC.parse_spec(LC.read(REPO, LC.SPEC))
        self.assertTrue(spec["lists"]["windows"])
        for cid in spec["lists"]["windows"]:
            self.assertRegex(out, r"(?m)^{}\t[^\t]*windows".format(re.escape(cid)))

    def test_every_plan_section_is_cited(self):
        spec = LC.parse_spec(LC.read(REPO, LC.SPEC))
        for sec in LC.PLAN_SECTIONS:
            self.assertIn(sec, spec["table"])

    def test_expand_follows_windows_routed(self):
        class E:
            root = REPO
        case = {"id": "t", "steps": [{"table": "targets.tsv"}]}
        with open(os.path.join(REPO, *LC.TARGETS.split("/")), encoding="utf-8") as f:
            rows = [ln for ln in f if ln.strip() and not ln.startswith(("#", "uname\t"))]
        for flag in (0, 1, None):
            E.windows_routed = flag
            steps = LC.expand(case, E)
            self.assertEqual(len(steps), 2 * len(rows))
            routed = [st for label, st in steps if label.startswith("row 19 routed")]
            self.assertEqual(len(routed), 1)
            want = "fallback=windows-not-routed" if flag == 0 else "stub ident --sid x"
            self.assertIn(want, routed[0]["expect"]["stdout"])
            # flag not given (--entry without --windows-routed): only the Windows routed rows wait
            skipped = [label for label, st in steps if st.get("_not_run")]
            if flag is None:
                self.assertTrue(skipped)
                self.assertTrue(all(" routed (" in x and "-> windows-" in x for x in skipped), skipped)
                self.assertRegex(LC.step_not_run(routed[0], E, case), r"give --windows-routed 0\|1$")
            else:
                self.assertEqual(skipped, [])

    def test_no_step_depends_on_the_routing_table(self):
        # finding of a review: the steps that expect Perl ran outside test mode, so a
        # routing table (R1, the Windows entry's compiled-in one) changed what they saw
        for path, case in LC.load(LC.case_files(REPO)):
            for i, st in enumerate(case["steps"], 1):
                if "table" not in st:
                    self.assertIsNone(LC.table_bound(case, st), "{} step {}".format(case["id"], i))

    def test_subst_and_win_form(self):
        self.assertEqual(LC.subst("$PLUGIN/x $SIDE $x", {"PLUGIN": "/p", "SID": "s"}), "/p/x $SIDE $x")
        self.assertEqual(LC.subst("$P.", {"P": "a.b"}, rx=True), "a\\.b.")
        self.assertEqual(LC.win_form("c:\\Users\\x"), "C:/Users/x")
        self.assertEqual(LC.win_form("\\\\?\\C:\\x"), "C:/x")
        self.assertEqual(LC.win_form("\\\\srv\\share\\x"), "//srv/share/x")


class Helpers(unittest.TestCase):
    """The runner's pure parts: routing, step tags, row fields, argv bytes, watchdog bounds,
    the bounded kill after a timeout."""

    class E:
        direct = False

    def test_table_bound(self):
        case = {"id": "t"}
        tm = {"STORE_TEST_MODE": "1"}
        self.assertRegex(LC.table_bound(case, {"argv": ["ident"]}), r"^outside test mode the entry's generated routing table")
        self.assertRegex(LC.table_bound(case, {"argv": ["hook", "SessionStart"]}), r"^outside test mode")
        self.assertRegex(LC.table_bound(case, {"argv": ["ident"], "env": tm}), r"^test mode without STORE_NATIVE_SUBS")
        self.assertRegex(LC.table_bound(case, {"argv": ["ident"], "env": dict(tm, STORE_NATIVE_SUBS=None)}),
                         r"^test mode without")
        self.assertIsNone(LC.table_bound(case, {"argv": ["ident"], "env": dict(tm, STORE_NATIVE_SUBS="")}))
        self.assertIsNone(LC.table_bound({"id": "t", "env": dict(tm, STORE_NATIVE_SUBS="")}, {"argv": ["ident"]}))
        self.assertIsNone(LC.table_bound(case, {"argv": ["ident"], "env": dict(tm, STORE_HELPER="native")}))
        self.assertIsNone(LC.table_bound(case, {"argv": ["ident"], "env": {"STORE_HELPER": "perl"}}))
        self.assertIsNone(LC.table_bound(case, {"argv": ["ident"], "routing": "ident"}))
        self.assertIsNone(LC.table_bound(case, {"argv": [LC.UNROUTABLE, "x"], "env": {"STORE_NATIVE_SUBS": "x"}}))
        # outside test mode STORE_HELPER=native and STORE_NATIVE_SUBS are ignored: the table decides
        self.assertRegex(LC.table_bound(case, {"argv": ["ident"], "env": {"STORE_HELPER": "native"}}), r"^outside")
        self.assertRegex(LC.table_bound(case, {"argv": ["ident"], "env": {"STORE_NATIVE_SUBS": ""}}), r"^outside")
        # 0.1.17: STORE_TEST_MODE=1 in a tree without the test-stage marker is no test mode either
        unmarked = {"test_stage": False}
        for env in (dict(tm, STORE_NATIVE_SUBS=""), dict(tm, STORE_HELPER="native")):
            self.assertRegex(LC.table_bound(case, {"argv": ["ident"], "env": env, "plugin": unmarked}), r"^outside", env)
            self.assertIsNone(LC.table_bound(case, {"argv": ["ident"], "env": env, "plugin": {"test_stage": True}}))
        self.assertIsNone(LC.table_bound(case, {"argv": [LC.UNROUTABLE], "env": dict(tm, STORE_NATIVE_SUBS=LC.UNROUTABLE),
                                                "plugin": unmarked}))
        self.assertIsNone(LC.table_bound(case, {"argv": ["ident"], "env": tm, "plugin": unmarked, "routing": ""}))
        # review: a forced hook outside test mode with no manifest is table-free when its
        # stdout_re admits any fallback reason (the table can change only the reason)
        free = {"argv": ["hook", "Stop"], "env": {"STORE_HELPER": "native"},
                "expect": {"stdout_re": "^perl $PLUGIN/helper/main\\.pl hook Stop fallback=[a-z-]*\\n"}}
        self.assertIsNone(LC.table_bound(case, free))
        self.assertIsNone(LC.table_bound({"id": "t", "env": {"STORE_HELPER": "native"}}, dict(free, env={})))
        # review: the narrower form for a step whose STORE_TEST_UNAME names a machine with no target
        narrow = dict(free, expect={"stdout_re": "^perl x hook Stop fallback=(no-binary|windows-not-routed)?\\n"})
        self.assertIsNone(LC.table_bound(case, narrow))
        for bad in (dict(free, manifest=["* exe stub"]), dict(free, manifest_text="* exe stub\n"),
                    dict(free, expect={"stdout_re": "fallback=\\n"}),
                    dict(free, expect=dict(free["expect"], stdout="perl x fallback=\n")),
                    dict(free, env={"STORE_NATIVE_SUBS": "hook"})):
            self.assertRegex(LC.table_bound(case, bad), r"^outside test mode", bad)

    def test_step_not_run(self):
        e = self.E()
        case = {"id": "t"}
        self.assertIsNone(LC.step_not_run({"argv": ["ident"]}, e, case))
        self.assertEqual(LC.step_not_run({"argv": ["ident"], "_not_run": "why"}, e, case), "why")
        self.assertRegex(LC.step_not_run({"argv": ["x"], "tags": ["windows"]}, e, case), r"^step tagged windows: ")
        self.assertIsNone(LC.step_not_run({"argv": ["x"], "tags": ["sh"]}, e, case))
        e.direct = True
        self.assertRegex(LC.step_not_run({"argv": ["x"], "tags": ["sh"]}, e, case), r"^step tagged sh: ")

    def test_row_problems(self):
        row = {"v": 1, "ts": "2026-10-26T01:02:03+02:00", "pid": 42, "cc_version": None, "sid": "s1"}
        ok = {"v": 1, "ts": {"re": r"^\d{4}-"}, "pid": {"type": "int"}, "cc_version": None, "sid": "$SID"}
        self.assertEqual(LC.row_problems(row, ok, {"SID": "s1"}), [])
        bad = LC.row_problems(dict(row, pid="42", v=True), dict(ok, actor="unknown", v={"type": "int"}), {"SID": "s1"})
        self.assertEqual(sorted(bad), ["row actor: missing, want 'unknown'", "row pid: '42', want a JSON int",
                                       "row v: True, want a JSON int"])
        self.assertEqual(LC.row_problems(dict(row, extra=1), ok, {"SID": "s1"}), [])
        self.assertEqual(LC.row_problems(dict(row, extra=1), ok, {"SID": "s1"}, exact=True),
                         ["row extra: a key the row must not have (1)"])
        self.assertEqual(LC.row_problems(row, ok, {"SID": "s1"}, exact=True), [])

    def test_git_bash_for_perl_real(self):
        self.assertEqual(LC.git_folder("C:/Git/bin/bash.exe"), "C:/Git")
        self.assertEqual(LC.git_folder("C:\\Program Files\\Git\\usr\\bin\\bash.exe"), "C:\\Program Files\\Git")
        self.assertIsNone(LC.git_folder("C:/Git/bash.exe"))
        self.assertIsNone(LC.git_folder(None))
        have = {os.path.join("C:/Git", "usr", "bin", "perl.exe"), os.path.join("D:/PF", "Git", "usr", "bin", "perl.exe")}
        isfile = have.__contains__
        self.assertEqual(LC.real_git_bash({"CLAUDE_CODE_GIT_BASH_PATH": "C:/Git/bin/bash.exe"}, isfile), "C:/Git/bin/bash.exe")
        self.assertIsNone(LC.real_git_bash({"CLAUDE_CODE_GIT_BASH_PATH": "E:/None/bin/bash.exe", "ProgramFiles": "D:/PF"}, isfile))
        self.assertEqual(LC.real_git_bash({"ProgramFiles": "D:/PF"}, isfile), "D:/PF/Git/bin/bash.exe")
        self.assertIsNone(LC.real_git_bash({}, isfile))

    def test_argv_bytes(self):
        if not LC.WINDOWS:
            self.assertEqual(LC.argv_bytes(["a\udc80", "\u00e9"]), b"a\x80\x00\xc3\xa9\x00")
            with self.assertRaises(LC.Malformed):
                LC.argv_bytes(["\ud800"])
        with mock.patch.object(LC, "WINDOWS", True):
            self.assertEqual(LC.argv_bytes(["a\ud800b", "\udfff"]), b"a\xef\xbf\xbdb\x00\xef\xbf\xbd\x00")

    def test_msys_shell(self):
        """FX-05: Git's bin wrapper maps to usr/bin's shell (sh or bash, either separator), a usr/bin
        one stays; MSYSTEM is CLANGARM64 where Git has clangarm64/bin, else MINGW64."""
        have = {"C:/Git/usr/bin/sh.exe", "C:/Git/usr/bin/bash.exe"}
        isfile, nodir = have.__contains__, lambda d: False
        self.assertEqual(LC.msys_shell("C:/Git/bin/sh.exe", isfile, nodir),
                         (["C:/Git/usr/bin/sh.exe"], "C:/Git", "MINGW64", "C:/Git/bin/sh.exe"))
        self.assertEqual(LC.msys_shell("C:\\Git\\bin\\bash.exe", isfile, nodir)[0], ["C:/Git/usr/bin/bash.exe"])
        self.assertEqual(LC.msys_shell("C:/Git/usr/bin/sh.exe", isfile, nodir),
                         (["C:/Git/usr/bin/sh.exe"], "C:/Git", "MINGW64", None))
        self.assertEqual(LC.msys_shell("C:/Git/bin/sh.exe", isfile, lambda d: d.replace("\\", "/").endswith("clangarm64/bin"))[2],
                         "CLANGARM64")
        for bad in ("C:/Git/sh.exe", "C:/Other/bin/sh.exe"):
            with self.assertRaises(LC.Malformed):
                LC.msys_shell(bad, isfile, nodir)

    def test_machine_arch_env(self):
        """FX-18: the runner's arch variables go to a step whose target comes from the machine
        (outside test mode, or in test mode with no STORE_TEST_UNAME), unless the step sets or
        nulls them; a STORE_TEST_UNAME step (every targets.tsv row) gets neither."""
        environ = {"PROCESSOR_ARCHITECTURE": "AMD64", "PROCESSOR_ARCHITEW6432": ""}
        f = LC.machine_arch_env
        self.assertEqual(f({"STORE_TEST_MODE": "1"}, {}, environ), {"PROCESSOR_ARCHITECTURE": "AMD64"})
        self.assertEqual(f({}, {}, environ), {"PROCESSOR_ARCHITECTURE": "AMD64"})
        self.assertEqual(f({"STORE_TEST_MODE": "1", "STORE_TEST_UNAME": ""}, {}, environ), {})
        self.assertEqual(f({"STORE_TEST_UNAME": "x"}, {}, environ), {"PROCESSOR_ARCHITECTURE": "AMD64"})
        self.assertEqual(f({}, {"PROCESSOR_ARCHITECTURE": None}, environ), {})
        self.assertEqual(f({}, {"PROCESSOR_ARCHITECTURE": "x86"}, environ), {})
        # a tree without the test-stage marker: the seam is ignored, so the machine's arch counts
        self.assertEqual(f({"STORE_TEST_MODE": "1", "STORE_TEST_UNAME": ""}, {}, environ, staged=False),
                         {"PROCESSOR_ARCHITECTURE": "AMD64"})

    def test_junction_step(self):
        """FX-30: a junction step runs on Windows only, against either entry; elsewhere it is NOT
        RUN by design (a platform skip: no WARN, and --strict takes it)."""
        e = self.E()
        st = {"argv": ["ident"], "plugin": {"link": "junction"}}
        why = LC.step_not_run(st, e, {"id": "t"})
        self.assertEqual(why, LC.JUNCTION_ONLY)
        self.assertEqual(LC.skip_kind(why), "tag")
        self.assertTrue(LC.platform_skip(why))
        self.assertTrue(LC.platform_skip("every step: " + why))
        with mock.patch.object(LC, "WINDOWS", True):
            self.assertIsNone(LC.step_not_run(st, e, {"id": "t"}))
        self.assertEqual(LC.strict_problems("pass", ["2 steps", "step 3 (ident): NOT RUN: " + why]), [])
        self.assertIn("step 1: plugin link is one of dir, entry, junction, arrow",
                      LC.shape_problems({"id": "t", "spec": ["ENT-2"], "steps": [dict(st, plugin={"link": "hard"}, expect={})]},
                                        "t.json"))

    def test_skip_kind_and_msys_form(self):
        self.assertEqual(LC.skip_kind("step tagged windows: the Windows entry only"), "windows")
        self.assertEqual(LC.skip_kind("windows: the Windows entry only"), "windows")
        self.assertEqual(LC.skip_kind("step tagged unix: needs a unix entry"), "tag")
        self.assertEqual(LC.skip_kind("sh: the sh shim only"), "tag")
        self.assertEqual(LC.skip_kind("perl real: no perl on /usr/bin"), "here")
        self.assertEqual(LC.skip_kind("test-build: no --test-entry (a test build of this entry)"), "here")
        self.assertEqual(LC.msys_form("/tmp/x"), "/tmp/x")
        with mock.patch.object(LC, "WINDOWS", True):
            self.assertEqual(LC.msys_form("c:\\Users\\x y"), "/c/Users/x y")
            self.assertEqual(LC.msys_form("\\\\srv\\share"), "//srv/share")

    def test_new_shapes(self):
        st = {"argv": ["hook", "Stop"], "env": {"STORE_HELPER": "perl"}, "plugin": {"main_pl": False, "bogus": 1},
              "expect": {"row": {"file": "f", "fields": {}, "lines": 0}, "modes": {"f": "755"}}}
        bad = LC.shape_problems({"id": "t", "spec": ["MISS-1"], "steps": [st]}, "t.json")
        self.assertEqual(sorted(bad), ["step 1: modes is {\"<path>\": \"0700\", ...}",
                                       "step 1: row lines is the file's line count, 1 or more",
                                       "step 1: unknown plugin key bogus"])

    def test_test_stage_values(self):
        # plugin.test_stage: true, false, link, folder, foreign; link and foreign are unix steps
        st = {"argv": ["no-such-sub"], "expect": {}}
        for ts in (True, False, "folder"):
            self.assertEqual(LC.shape_problems({"id": "t", "spec": ["SEAM-1"], "steps": [dict(st, plugin={"test_stage": ts})]},
                                               "t.json"), [], ts)
        for ts in ("link", "foreign"):
            bad = LC.shape_problems({"id": "t", "spec": ["SEAM-1"], "steps": [dict(st, plugin={"test_stage": ts})]}, "t.json")
            self.assertEqual(bad, ["step 1: plugin test_stage {} is a unix step (tag the case or the step unix)".format(ts)])
            self.assertEqual(LC.shape_problems({"id": "t", "spec": ["SEAM-1"], "steps": [
                dict(st, plugin={"test_stage": ts}, tags=["unix"])]}, "t.json"), [], ts)
            self.assertEqual(LC.shape_problems({"id": "t", "spec": ["SEAM-1"], "tags": ["unix"], "steps": [
                dict(st, plugin={"test_stage": ts})]}, "t.json"), [], ts)
            self.assertFalse(LC.test_mode_on({"STORE_TEST_MODE": "1"}, {"plugin": {"test_stage": ts}}))
        self.assertEqual(LC.shape_problems({"id": "t", "spec": ["SEAM-1"], "steps": [dict(st, plugin={"test_stage": "hard"})]},
                                           "t.json"),
                         ["step 1: plugin test_stage is true, false, \"link\", \"folder\" or \"foreign\""])
        # a foreign marker no file links to: an environment NOT RUN (--strict fails it), except where
        # Linux's fs.protected_hardlinks is on, a NOT RUN by design
        d = tempfile.mkdtemp(prefix="test-launcher-cases-")
        self.addCleanup(shutil.rmtree, d, True)
        flag = os.path.join(d, "protected_hardlinks")
        with open(flag, "w") as f:
            f.write("1\n")
        with mock.patch.object(LC.stagegate, "foreign_marker", return_value="no file another user owns links here (x)"):
            with mock.patch.object(LC, "PROTECTED_HARDLINKS", flag):
                why = LC.foreign_marker(d, platform="linux")
                if os.name != "nt" and os.geteuid() != 0:
                    self.assertTrue(why.startswith(LC.FOREIGN_POLICY), why)
                    self.assertTrue(LC.platform_skip(why))
                    self.assertEqual(LC.strict_problems("pass", ["1 step", "step 1 (ident): NOT RUN: " + why]), [])
                why = LC.foreign_marker(d, platform="darwin")
                self.assertEqual(why, "no file another user owns links here (x)")
                self.assertFalse(LC.platform_skip(why))
            with open(flag, "w") as f:
                f.write("0\n")
            with mock.patch.object(LC, "PROTECTED_HARDLINKS", flag):
                self.assertFalse(LC.platform_skip(LC.foreign_marker(d, platform="linux")))
        with mock.patch.object(LC.stagegate, "foreign_marker", return_value=None):
            self.assertIsNone(LC.foreign_marker(d, platform="linux"))

    @unittest.skipIf(os.name == "nt", "a unix stage")
    def test_foreign_marker_is_not_ours(self):
        # the real link: a regular file another user owns as the marker, which the gate's -O refuses
        d = tempfile.mkdtemp(prefix="test-launcher-cases-")
        self.addCleanup(shutil.rmtree, d, True)
        why = LC.foreign_marker(d)
        if why:
            self.skipTest(why)
        st = os.lstat(os.path.join(d, LC.MARK))
        self.assertTrue(stat.S_ISREG(st.st_mode))
        self.assertNotEqual(st.st_uid, os.getuid())

    def test_flag_expect_and_session_log_rows(self):
        st = {"argv": ["ident"], "env": {"STORE_TEST_MODE": "1", "STORE_NATIVE_SUBS": ""}, "expect": {"exit": 0},
              "flag_expect": {"0": {"stdout": "a\n"}, "1": {"stdout": "b\n", "stdin_drained": True}}}
        case = {"id": "t", "spec": ["TGT-1"], "steps": [st]}
        self.assertEqual(LC.shape_problems(case, "t.json"), [])
        for flag, want in ((0, {"exit": 0, "stdout": "a\n"}), (1, {"exit": 0, "stdout": "b\n", "stdin_drained": True})):
            class E:
                windows_routed = flag
            (label, got), = LC.expand(case, E)
            self.assertEqual((label, got["expect"], "flag_expect" in got, got.get("_not_run")), ("step 1 (ident)", want, False, None))

        class N:
            windows_routed = None
        (_, got), = LC.expand(case, N)
        self.assertRegex(got["_not_run"], r"^flag_expect follows the entry's windows_routed flag: give --windows-routed 0\|1$")
        self.assertEqual(st["flag_expect"]["0"], {"stdout": "a\n"})    # the case itself is not changed
        for fe, msg in (({"0": {}}, r"^step 1: flag_expect is "), ({"0": {}, "1": []}, r"^step 1: flag_expect is "),
                        ({"0": {}, "1": {"bogus": 1}}, r"^step 1 \(flag_expect 1\): unknown expect key bogus$")):
            bad = LC.shape_problems(dict(case, steps=[dict(st, flag_expect=fe)]), "t.json")
            self.assertEqual(len(bad), 1, bad)
            self.assertRegex(bad[0], msg)
        # MISS-1: a row check on a session log needs lines and lf, also when a flag_expect gives it
        row = {"file": "$HOME/x/$SID.classic.jsonl", "fields": {}, "lines": 1, "lf": True}
        self.assertEqual(LC.expect_problems({"row": row}), [])
        self.assertEqual(LC.expect_problems({"row": dict(row, file="$WORK/rec/raw/*")}), [])
        for r in (dict(row, lf=False), {k: v for k, v in row.items() if k != "lines"}):
            self.assertEqual(LC.expect_problems({"row": r}), [
                "row in a .classic.jsonl file needs \"lines\" and \"lf\": true (MISS-1: appended, one line ended by LF)"])
        bad = LC.shape_problems(dict(case, steps=[dict(st, flag_expect={"0": {}, "1": {"row": dict(row, lf=False)}})]), "t.json")
        self.assertEqual(len(bad), 1, bad)
        self.assertRegex(bad[0], r"^step 1 \(flag_expect 1\): row in a \.classic\.jsonl file needs ")
        self.assertRegex(LC.expect_problems({"row": dict(row, lf="yes")})[0], r"^row is ")
        # a step that pre-seeds the session log it checks wants the old rows kept
        seeded = dict(st, files={row["file"]: "{}\n"}, expect={"exit": 0, "row": dict(row, lines=2)})
        bad = LC.shape_problems(dict(case, steps=[seeded]), "t.json")
        self.assertEqual(bad, ["step 1: row in a pre-seeded .classic.jsonl file needs \"keeps\": true "
                               "(MISS-1: the rows already there stay)"])
        seeded["expect"]["row"]["keeps"] = True
        self.assertEqual(LC.shape_problems(dict(case, steps=[seeded]), "t.json"), [])
        bad = LC.shape_problems(dict(case, steps=[dict(seeded, files={})]), "t.json")
        self.assertEqual(bad, ["step 1: row keeps: the step's files do not write $HOME/x/$SID.classic.jsonl"])
        self.assertRegex(LC.expect_problems({"row": dict(row, keeps=1)})[0], r"^row is ")

    def test_table_rule_holds_for_each_flag(self):
        # a flag_expect entry cannot bring back an exact stdout that only the
        # generated routing table decides (outside test mode, forced, no manifest)
        st = {"argv": ["ident"], "env": {"STORE_HELPER": "native"},
              "expect": {"exit": 0, "stdout_re": "^perl \\S+ ident fallback=[a-z-]*\\n$"}}
        case = {"id": "t", "spec": ["SEL-2"], "steps": [st]}
        self.assertEqual(LC.shape_problems(case, "t.json"), [])
        fe = {"0": {"stdout": "perl $PLUGIN/helper/main.pl ident fallback=\n"}, "1": {}}
        bad = LC.shape_problems(dict(case, steps=[dict(st, flag_expect=fe)]), "t.json")
        self.assertEqual(len(bad), 1, bad)
        self.assertRegex(bad[0], r"^step 1 \(flag_expect 0\): outside test mode the entry's generated routing table ")

    def test_watchdog_timeout(self):
        self.assertEqual(LC.watchdog_timeout({"Stop": 8, "StopFailure": 2}, "Stop"), 8)
        self.assertEqual(LC.watchdog_timeout({"Stop": 8, "StopFailure": 2}, "NoSuchEvent"), 2)

    def test_kill_tree_is_bounded_on_windows(self):
        class Proc:
            pid = 4242
            killed = False
            waits = []

            def kill(self):
                self.killed = True

            def wait(self, timeout=None):
                self.waits.append(timeout)
                raise subprocess.TimeoutExpired("entry", timeout)
        p = Proc()
        with mock.patch.object(LC, "WINDOWS", True), mock.patch.object(LC.subprocess, "run") as run_:
            self.assertFalse(LC.kill_tree(p))
        self.assertEqual(run_.call_args[0][0], ["taskkill", "/T", "/F", "/PID", "4242"])
        self.assertTrue(p.killed)
        self.assertEqual(p.waits, [30])

    def test_ctrl_c_goes_through_the_entry_console(self):
        # mocked: CTRL_C never goes to the runner's own console (GenerateConsoleCtrlEvent(0, 0) in
        # this process); a sender attaches to the entry's console instead, and a failure is a reason
        class Proc:
            pid = 4242

            def poll(self):
                return None
        for rc, want in ((0, None), (2, r"^CTRL_C: could not reach the entry's console \(the sender exited 2\)$")):
            with mock.patch.object(LC, "WINDOWS", True), mock.patch.object(LC.subprocess, "run") as run_:
                run_.return_value = subprocess.CompletedProcess([], rc, b"", b"")
                why = LC.send(Proc(), "CTRL_C")
            argv = run_.call_args[0][0]
            self.assertEqual(argv[1:4], ["-I", "-c", LC.CTRL_C_SENDER])
            self.assertEqual(argv[4], "4242")
            self.assertEqual(run_.call_args[1]["creationflags"], 0x08000000)
            if want is None:
                self.assertIsNone(why)
            else:
                self.assertRegex(why, want)
        self.assertIn("AttachConsole(int(sys.argv[1]))", LC.CTRL_C_SENDER)
        self.assertIn("SetConsoleCtrlHandler(None, True)", LC.CTRL_C_SENDER)
        compile(LC.CTRL_C_SENDER, "sender", "exec")

    @unittest.skipIf(LC.WINDOWS, "uname")
    def test_machine_target_unix(self):
        t = LC.machine_target()
        if os.uname().sysname in ("Darwin", "Linux") and os.uname().machine in ("arm64", "aarch64", "x86_64"):
            self.assertRegex(t, r"^(darwin|linux)-(amd64|arm64)$")


class StaticFaults(Copy):
    def test_planted_faults_are_reported(self):
        self.edit(LC.SPEC, "| §3.4 | ENT-2 |\n", "")
        c = self.case("sel-flag-route")
        c["spec"].append("XXX-1")
        c["covers"] = ["W-HOOK-2"]
        self.save_case(c)
        c = self.case("hook-ctrl-break")
        c["tags"].remove("windows")
        self.save_case(c)
        self.edit(LC.PLATFORM, '"case:hook-exit-0-empty-stderr"', '"case:hook-exit-0-gone"')
        self.save_case({"id": "other", "spec": ["SEL-1"], "bogus": 1, "steps": [{"argv": [], "expect": {}}]}, name="planted")
        os.unlink(self.path(LC.CASES + "/perl-env-cleanup.json"))
        c = self.case("helper-missing")
        c["steps"][0]["tags"] = ["mac"]
        c["steps"][0]["expect"]["row"]["fields"]["pid"] = {"type": "number"}
        self.save_case(c)
        code, out = run(self.root, check=True)
        self.assertEqual(code, 1, out)
        self.assertLines(out, r"^SPEC TABLE §3\.4: no row \(the spec must cite each §3 item\)$",
                         r"^SPEC TABLE §3\.4: ENT-2 cites it, the §10 table row does not list ENT-2$",
                         r"^CASE sel-flag-route: spec XXX-1 is not a SPEC\.md requirement$",
                         r"^CASE sel-flag-route: covers W-HOOK-2, which none of its requirements cites$",
                         r"^SPEC LIST windows: §12 lists \[.*hook-ctrl-break.*\], the cases tagged windows are \[",
                         r"^COVERS W-HOOK-1 case:hook-exit-0-gone: no tests/launcher/cases/hook-exit-0-gone\.json$",
                         r"^COVERS W-HOOK-1 hook-exit-0-empty-stderr: the case covers it, platform\.json's tests do not name",
                         r"^CASE planted\.json: unknown key bogus$",
                         r"^CASE planted\.json: id 'other' is not the file name 'planted'$",
                         r"^SPEC PERL-1: no case names it, and it gives no `\(no case: \.\.\.\)` reason$",
                         r"^CASE helper-missing\.json: step 1: unknown step tag mac ",
                         r"^CASE helper-missing\.json: step 1: row field pid is a value, ",
                         r"^CASES CHECK: FAIL \(")

    def test_table_and_list_faults_are_reported(self):
        # a step that leaves the helper to the generated table, a routing.json that names the
        # seam steps' subcommand, §12's list of cases with windows steps out of date, a bad row
        # and a step with both manifest forms
        c = self.case("perl-env-cleanup")
        del c["steps"][0]["env"]["STORE_NATIVE_SUBS"]
        self.save_case(c)
        c = self.case("helper-missing")
        c["env"] = {}
        c["steps"][0]["expect"]["row"]["exact"] = "yes"
        self.save_case(c)
        c = self.case("manifest-exe-rows")
        c["steps"][0]["manifest_text"] = "* exe stub\n"
        self.save_case(c)
        os.makedirs(self.path("src/native"))
        with open(self.path(LC.ROUTING_SRC), "w", encoding="utf-8") as f:
            json.dump({"native": ["ident", "no-such-sub+--x"], "windows_routed": False}, f)
        self.edit(LC.SPEC, "`cmd-exec-failed`, ", "")
        code, out = run(self.root, check=True)
        self.assertEqual(code, 1, out)
        self.assertLines(out, r"^CASE perl-env-cleanup\.json: step 1: test mode without STORE_NATIVE_SUBS or STORE_HELPER=native ",
                         r"^CASE helper-missing\.json: step 2: outside test mode the entry's generated routing table picks the helper",
                         r"^CASE helper-missing\.json: step 1: row is ",
                         r"^CASE manifest-exe-rows\.json: step 1: manifest_text is the MANIFEST's exact text, instead of manifest$",
                         r"^ROUTING src/native/routing\.json: routes no-such-sub, ",
                         r"^SPEC LIST windows-steps: §12 lists \[argv-non-ascii, manifest-bad-paths, manifest-interp, "
                         r"seams-need-test-stage, sel-unrouted-to-perl, targets-from-os\], "
                         r"the cases with steps tagged windows are \[argv-non-ascii, cmd-exec-failed, manifest-bad-paths, manifest-interp, "
                         r"seams-need-test-stage, sel-unrouted-to-perl, targets-from-os\]$",
                         r"^CASES CHECK: FAIL \(")
        self.edit(LC.SPEC, "Cases with steps tagged `windows`: ", "Steps: ")
        code, out = run(self.root, check=True)
        self.assertLines(out, r"^SPEC LIST windows-steps: §12 has no line ")

    def test_a_run_stops_at_a_check_problem(self):
        self.edit(LC.SPEC, "(items: §3.4, W-PATH-1, W-HOOK-5, W-PATH-6)", "")
        code, out = run(self.root, only="^sel-flag-route$")
        self.assertEqual(code, 1, out)
        self.assertLines(out, r"^SPEC ENT-2 \(line \d+\): cites no item", r"^CASES CHECK: FAIL")
        self.assertNotIn("PASS sel-flag-route", out)


SUBSET = "^(hook-exit-0-empty-stderr|hook-watchdog|sel-fallback-reasons|targets-table)$"


@unittest.skipIf(LC.WINDOWS, "the sh shim's cases run on unix here")
class LauncherFaults(Copy):
    def test_unplanted_copy_passes(self):
        code, out = run(self.root, only=SUBSET)
        self.assertEqual(code, 0, out)
        self.assertLines(out, r"^CASES: PASS \(4 pass, 0 fail, 0 not run; sh shim under /bin/sh")

    def stand_in_home(self):
        """A stand-in for a real home in this test's copy (never a real home), and a function that
        gives the state of its tree."""
        h = os.path.join(self.root, "standin-home")
        os.makedirs(os.path.join(h, ".claude"))
        with open(os.path.join(h, ".claude", "settings.json"), "w") as f:
            f.write('{"keep": 1}\n')

        def tree():
            return sorted((os.path.relpath(os.path.join(t, n), h), os.lstat(os.path.join(t, n)).st_size)
                          for t, ds, fs in os.walk(h) for n in ds + fs)
        return h, tree

    def home_rule_plants(self, h, tree):
        """Each plant in helper-missing's step 1 is refused by the home rule before the entry
        starts, and the stand-in is left as it was; the case as it is passes."""
        before = tree()
        cid = "helper-missing"
        orig = self.case(cid)
        up = "../" * 40
        plants = [("HOME", {"env": {"HOME": h}}),
                  ("CLAUDE_CONFIG_DIR", {"env": {"CLAUDE_CONFIG_DIR": os.path.join(h, ".claude")}}),
                  ("a log folder", {"env": {"CLAUDE_PLUGIN_OPTION_LOG_DIR": os.path.join(h, ".claude", "logs")}}),
                  ("a seeded file", {"files": {os.path.join(h, ".claude", "settings.json"): "{}"}}),
                  # review: the launcher makes STORE_RECORD_NOTE's file in test
                  # mode, a relative name too (read from the step's cwd), and `/./` or `x/../`
                  # got a relative name past the text check of a real .claude
                  ("a relative STORE_RECORD_NOTE", {"env": {"STORE_RECORD_NOTE": up + h.lstrip("/") + "/.claude/planted-launcher-note"}}),
                  ("a relative STORE_RECORD_NOTE with /./",
                   {"env": {"STORE_RECORD_NOTE": up + h.lstrip("/") + "/./.claude/planted-launcher-note"}}),
                  ("an absolute STORE_RECORD_NOTE", {"env": {"STORE_RECORD_NOTE": os.path.join(h, ".claude", "planted-launcher-note")}})]
        for what, extra in plants:
            c = json.loads(json.dumps(orig))
            st = c["steps"][0]
            for k, v in extra.items():
                st[k] = dict(st.get(k) or {}, **v)
            self.save_case(c)
            code, out = run(self.root, only="^{}$".format(cid))
            self.assertEqual(code, 1, what + ": " + out)
            self.assertLines(out, r"^FAIL {} step 1 .*refused by the home rule \(tools/lib/isolate\.py\): ".format(cid))
            self.assertEqual(tree(), before, what + ": the stand-in home changed")
        self.save_case(orig)
        code, out = run(self.root, only="^{}$".format(cid))
        self.assertEqual(code, 0, out)
        return before, orig

    def test_home_rule_refuses_a_stand_in_home_outside_the_sandbox(self):
        """The same plants where the entry starts outside the OS write sandbox (Linux, Windows:
        isolate.helper_in_sandbox False, so the runner's checks are the only layer): each is
        refused, and the stand-in is left as it was."""
        import isolate
        h, tree = self.stand_in_home()
        with mock.patch.object(isolate, "helper_in_sandbox", return_value=False):
            self.home_rule_plants(h, tree)

    def test_home_rule_refuses_a_stand_in_home(self):
        """A case whose step sets HOME (or CLAUDE_CONFIG_DIR, a log folder, or the
        launcher's STORE_RECORD_NOTE) to a stand-in home outside the step's work folder, or seeds
        a file there, is refused before the entry starts (`refused by the home rule`), and the
        stand-in is left as it was. helper-missing's step 1 appends its row under
        ~/.claude/handoffs/.watch: with that HOME, in the stand-in."""
        h, tree = self.stand_in_home()
        before, orig = self.home_rule_plants(h, tree)
        cid = "helper-missing"
        # a native entry's name with `..` parts that lead out of the
        # work folder to the stand-in's settings.json, which the runner would truncate ("plain
        # text") and chmod. The case check refuses it statically; with that check passed by, the
        # runner's own guard refuses it before the folders, the write and the chmod
        c = json.loads(json.dumps(orig))
        c["steps"][0]["native"] = {"../" * 40 + os.path.join(h, ".claude", "settings.json").lstrip("/"): "text"}
        self.save_case(c)
        code, out = run(self.root, only="^{}$".format(cid))
        self.assertEqual(code, 1, out)
        self.assertLines(out, r"native '(\.\./)+\S+settings\.json' is not a plain name under scripts/native")
        self.assertEqual(tree(), before, "a native .. name (the case check): the stand-in home changed")
        with mock.patch.object(LC, "shape_problems", lambda case, path: []):
            code, out = run(self.root, only="^{}$".format(cid))
        self.assertEqual(code, 1, out)
        self.assertLines(out, r"^FAIL {} step 1 .*refused by the home rule \(tools/lib/isolate\.py\): a native entry ".format(cid))
        self.assertEqual(tree(), before, "a native .. name (the runner's guard): the stand-in home changed")
        self.save_case(orig)

    def test_planted_faults_fail_their_cases(self):
        # hook stderr reaches the caller; the fallback reason is not passed to Perl; Intel
        # macOS maps to the arm64 helper; the StopFailure watchdog fires at the timeout itself
        self.edit(LAUNCHER, "exec 2>/dev/null 3<&0", "exec 3<&0")
        self.edit(LAUNCHER, "  STORE_NATIVE_FALLBACK=$store_why\n  export STORE_NATIVE_FALLBACK\nelif", "  :\nelif")
        self.edit(LAUNCHER, "x86_64) store_tgt=darwin-amd64 ;;", "x86_64) store_tgt=darwin-arm64 ;;")
        self.edit(LAUNCHER, "StopFailure) store_wd=1.7 ;;", "StopFailure) store_wd=2 ;;")
        code, out = run(self.root, only=SUBSET)
        self.assertEqual(code, 1, out)
        self.assertLines(out, r"^FAIL hook-exit-0-empty-stderr step 1 \(hook PreCompact\): stderr not empty: \[stub stderr line",
                         r"^FAIL sel-fallback-reasons step 1 \(ident\): stdout \[perl \S+/helper/main\.pl ident fallback=\n?\], want",
                         r"^FAIL targets-table row \d+ forced \(Darwin 23\.6\.0 x86_64 -> darwin-amd64\): ",
                         r"^(?:FAIL hook-watchdog step 1 \(hook StopFailure\): |     )ended \d+ ms after the record note, want at most 2000$",
                         r"^CASES: FAIL \(0 pass, 4 fail, 0 not run;")

    def test_entry_runs_a_program_as_it_is(self):
        code, out = run(self.root, entry=self.path(LAUNCHER),
                        only="^(sel-native-forced|manifest-exe-rows|targets-seam-needs-test-mode|plugin-root-drive-form)$")
        self.assertEqual(code, 0, out)
        self.assertLines(out, r"^PASS sel-native-forced ", r"^PASS manifest-exe-rows ",
                         r"^NOT RUN targets-seam-needs-test-mode: sh: the sh shim only$",
                         r"^NOT RUN plugin-root-drive-form: windows: ",
                         r"^CASES: PASS \(2 pass, 0 fail, 2 not run, 1 of them windows; entry {}-store;".format(re.escape(NAME)))

    def test_steps_tagged_windows_are_not_run(self):
        code, out = run(self.root, only="^cmd-exec-failed$")
        self.assertEqual(code, 0, out)
        self.assertLines(out, r"^PASS cmd-exec-failed \(2 steps, 2 not run: step tagged windows: ",
                         r"^CASES: PASS \(1 pass, 0 fail, 0 not run; 2 windows steps not run in passing cases; sh shim")

    def test_cases_hold_against_a_routing_table(self):
        # a review's probe: a shim whose generated table routes calls (R1, R3), with a
        # stub helper in every manifest; the steps that expect Perl still see Perl, and no
        # step is NOT RUN because of the table
        self.route("ident smoke hook status")
        only = "^(perl-env-cleanup|hook-stdin-bytes|helper-missing|hook-perl-exit-0|seams-need-test-mode|argv-non-ascii)$"
        code, out = run(self.root, only=only)
        self.assertEqual(code, 0, out)
        self.assertNotIn("routing table", out)
        self.assertLines(out, r"^PASS helper-missing \(24 steps\)$", r"^PASS seams-need-test-mode \(3 steps\)$",
                         r"^CASES: PASS \(6 pass, 0 fail, 0 not run; ")

    def test_entry_without_windows_routed_waits_on_windows_routed_rows(self):
        code, out = run(self.root, entry=self.path(LAUNCHER), only="^targets-table$", verbose=True)
        self.assertEqual(code, 0, out)
        self.assertLines(out, r"^PASS targets-table \(\d+ steps, \d+ not run: the routed step of a Windows target follows "
                              r"the entry's windows_routed flag: give --windows-routed 0\|1\)$",
                         r"^     row \d+ routed \(MINGW64_NT-10\.0-19045 \S+ x86_64 -> windows-amd64\): NOT RUN: ",
                         r"^WARN NOT RUN targets-table row \d+ routed \(MINGW64_NT-10\.0-19045 \S+ x86_64 -> windows-amd64\): "
                         r"the routed step of a Windows target follows",
                         r"^CASES: PASS \(1 pass, 0 fail, 0 not run; \d+ steps not run here in passing cases \(WARN\); entry ")
        code, out = run(self.root, entry=self.path(LAUNCHER), only="^targets-table$", windows_routed=0)
        self.assertEqual(code, 0, out)
        self.assertLines(out, r"^PASS targets-table \(\d+ steps\)$")

    def test_planted_review_faults_fail_their_cases(self):
        # review: a shim that honours STORE_HELPER=native outside test mode for hooks (a
        # stray variable makes every hook a no-op); the SessionStart check with an empty table;
        # a tab beside the sid's ':' accepted; a manifest split on spaces only; a helper-missing
        # row with an extra key
        self.edit(LAUNCHER, 'elif [ "$store_test" = 1 ] && [ "${STORE_HELPER-}" = native ]; then',
                  'elif { [ "$store_test" = 1 ] || [ "${1-}" = hook ]; } && [ "${STORE_HELPER-}" = native ]; then')
        self.edit(LAUNCHER, 'if [ "$store_sel" = perl ] && [ "${1-}" = hook ] && [ "${2-}" = SessionStart ]; then store_check=1; fi\n  fi\nfi',
                  '  fi\n  if [ "$store_sel" = perl ] && [ "${1-}" = hook ] && [ "${2-}" = SessionStart ]; then store_check=1; fi\nfi')
        self.edit(LAUNCHER, '"session_id"[ ]*:[ ]*', '"session_id"[[:space:]]*:[[:space:]]*')
        self.edit(LAUNCHER, "    while read -r store_t", "    while IFS=' ' read -r store_t")
        self.edit(LAUNCHER, ',"event":"%s"}', ',"event":"%s","extra":1}')
        code, out = run(self.root, only="^(seams-need-test-mode|sel-sessionstart-check|helper-missing|manifest-exe-rows)$")
        self.assertEqual(code, 1, out)
        self.assertLines(out, r"^FAIL seams-need-test-mode step 3 \(hook Stop\): stdout \[\] does not match ",
                         r"^FAIL sel-sessionstart-check step 5 \(hook SessionStart\): stdout \[perl \S+ hook SessionStart fallback=platform",
                         r"^FAIL helper-missing step 1 \(hook Stop\): row extra: ",
                         r"^FAIL manifest-exe-rows step 9 \(ident\): exit 3, want 0$",
                         r"^CASES: FAIL \(0 pass, 4 fail, 0 not run;")

    def test_planted_sid_and_version_faults(self):
        # MISS-1: a tab beside ':' accepted, or the sid taken from the first line naming
        # session_id; PERL-1: where the version check lives
        self.edit(LAUNCHER, '"session_id"[ ]*:[ ]*', '"session_id"[[:space:]]*:[[:space:]]*')
        code, out = run(self.root, only="^helper-missing$")
        self.assertLines(out, r"^FAIL helper-missing step 13 \(hook Stop\): no row in \S+/unknown\.classic\.jsonl")
        self.edit(LAUNCHER, '"session_id"[[:space:]]*:[[:space:]]*', '"session_id"[ ]*:[ ]*')
        self.edit(LAUNCHER, '      { head -c 65536; [ "$store_windows_routed" != 1 ] || cat >/dev/null; } 2>/dev/null |\n',
                  "      head -c 65536 2>/dev/null | grep '\"session_id\"' | head -n 1 |\n")
        code, out = run(self.root, only="^helper-missing$")
        self.assertLines(out, r"^FAIL helper-missing step 12 \(hook Stop\): no row in \S+/11111111-2222-4333-8444-555555555555\.classic")
        # PERL-1's threshold: the sh shim of 0.1.11 runs no version check of its own (SPEC.md PERL-1);
        # main.pl's BEGIN guard refuses a perl older than 5.28, which the launcher cases' stub perl
        # never runs, so the Perl suite's AT-P-13 holds it (a stand-in perl at 5.026003 through the
        # STORE_TEST_PERL_V seam is refused; a guard at 5.010 would take it and fail that case)
        with open(self.path(LAUNCHER), encoding="utf-8") as f:
            self.assertNotIn("$]", f.read())
        with open(os.path.join(REPO, "plugin", "helper", "main.pl"), encoding="utf-8") as f:
            self.assertIn("    if ($v < 5.028) {", f.read())
        with open(os.path.join(REPO, "tests", "helper", "cases", "core", "AT-P-13", "case.json"), encoding="utf-8") as f:
            self.assertIn("STORE_TEST_PERL_V=5.026003", f.read())

    def test_manifest_line_ends(self):
        # MAN-1: a shim that also read an unended last line (`|| [ -n "$store_t" ]`) fails the case
        self.edit(LAUNCHER, "store_rest; do\n", "store_rest || [ -n \"$store_t\" ]; do\n")
        code, out = run(self.root, only="^manifest-exe-rows$")
        self.assertEqual(code, 1, out)
        self.assertLines(out, r"^FAIL manifest-exe-rows step 6 \(ident\): exit 0, want 3$")

    def plant_fails(self, cid, old, new, pattern, count=1):
        """One plant in a fresh copy of the shim fails case cid with a line matching pattern."""
        shutil.copy2(os.path.join(REPO, *LAUNCHER.split("/")), self.path(LAUNCHER))
        self.edit(LAUNCHER, old, new, count)
        code, out = run(self.root, only="^{}$".format(cid))
        self.assertEqual(code, 1, out)
        self.assertLines(out, pattern)

    def test_planted_helper_missing_faults(self):
        # review: MISS-1 rules that no step could fail before (umask, one row, the
        # sid's upper bound, a literal ${user_config. handoff root, an unreadable main.pl, the
        # first version line), and the sid under a UTF-8 locale
        sid = r"11111111-2222-4333-8444-555555555555"
        for old, new, pat in (
                ("    umask 077\n    store_safe", "    umask 022\n    store_safe", r"^FAIL helper-missing step 18 \(hook Stop\): mode of \$HOME/\.local/state/\$NAME: 0755, want 0700$"),
                ("\"$event\" >>\"$watch/$sid.classic.jsonl\"", "\"$event\" >>\"$watch/$sid.classic.jsonl\"; echo '{}' >>\"$watch/$sid.classic.jsonl\"",
                 r"^FAIL helper-missing step 1 \(hook Stop\): \S+ holds 2 lines, want 1$"),
                ("\\{8,64\\}", "\\{8,\\}", r"^FAIL helper-missing step 14 \(hook Stop\): no row in \S+/unknown\.classic\.jsonl"),
                # 0.1.11: a handoff root that is not absolute is root-invalid and its logs go to the
                # default folder (step 22); that line also covers a literal ${user_config. root, which is
                # never absolute, so the literal's own line is no fault alone (both gone: below)
                ("      case $hroot in /*|'~'|'~/'*) ;; *) hroot='~/.local/state/" + NAME + "/handoffs' ;; esac\n", "",
                 r"^FAIL helper-missing step 22 \(hook Stop\): no row in \S+/" + sid),
                ('[ -x "$perl" ] && [ -r "$root/helper/main.pl" ]', '[ -x "$perl" ] && [ -e "$root/helper/main.pl" ]', r"^FAIL helper-missing step 16 \(hook Stop\): "),
                ("plugin.json\" 2>/dev/null | head -n 1)", "plugin.json\" 2>/dev/null | tail -n 1)",
                 r"^FAIL helper-missing step 17 \(hook Stop\): row plugin_version: '1\.0\.0', want '9\.9\.9'$"),
                ("2>/dev/null |\n      LC_ALL=C sed -n", "2>/dev/null |\n      sed -n", r"^FAIL helper-missing step 19 \(hook Stop\): "),
                # PR #2 review finding 3: the payload read into a variable (a command substitution drops
                # NUL bytes, so abcd<NUL>efgh read as the id abcdefgh), and a NUL read as a line end
                ("sid=$(LC_ALL=C tr '\\000' '\\001' 2>/dev/null |\n" + '      { head -c 65536; [ "$store_windows_routed" != 1 ] || cat >/dev/null; } 2>/dev/null |\n',
                 "payload=$(cat 2>/dev/null | head -c 65536 2>/dev/null)\n    sid=$(printf '%s' \"$payload\" |\n",
                 r"^FAIL helper-missing step 23 \(hook Stop\): no row in \S+/unknown\.classic\.jsonl"),
                ("tr '\\000' '\\001'", "tr '\\000' '\\n'",
                 r"^FAIL helper-missing step 24 \(hook Stop\): no row in \S+/" + sid)):
            if "main.pl" in old and os.geteuid() == 0:
                continue    # root reads a mode-000 file: that step is NOT RUN
            if "LC_ALL=C sed" in old and not LC.utf8_locale():
                continue    # no UTF-8 locale here: that step is NOT RUN
            with self.subTest(plant=new[:40]):
                self.plant_fails("helper-missing", old, new, pat)
        # both lines that read a literal ${user_config. handoff root as unset gone: step 15 fails
        shutil.copy2(os.path.join(REPO, *LAUNCHER.split("/")), self.path(LAUNCHER))
        self.edit(LAUNCHER, "      case $hroot in '${user_config.'*) hroot= ;; esac\n", "")
        self.edit(LAUNCHER, "      case $hroot in /*|'~'|'~/'*) ;; *) hroot='~/.local/state/" + NAME + "/handoffs' ;; esac\n", "")
        code, out = run(self.root, only="^helper-missing$")
        self.assertEqual(code, 1, out)
        self.assertLines(out, r"^FAIL helper-missing step 15 \(hook Stop\): no row in \S+/" + sid)

    def test_planted_session_log_faults(self):
        # review (MISS-1): a shim that truncates the session's log (`>` for `>>`) or that
        # drops the row's final LF passed every case; step 20 pre-seeds the log, and every row
        # check wants the file to end in LF
        self.plant_fails("helper-missing", "\"$event\" >>\"$watch/$sid.classic.jsonl\"", "\"$event\" >\"$watch/$sid.classic.jsonl\"",
                         r"^FAIL helper-missing step 20 \(hook Stop\): \S+\.classic\.jsonl holds 1 lines, want 2$")
        self.plant_fails("helper-missing", ',"event":"%s"}\\n\' \\', ',"event":"%s"}\' \\',
                         r"^FAIL helper-missing step 1 \(hook Stop\): \S+\.classic\.jsonl does not end in LF ")
        # HOOK-7: a shim that runs a hook whose start failed again in Perl
        self.plant_fails("hook-exec-failed", '  exit 0\n}\n\n# store_native <arg>',
                         '  case $store_st in 126|127) exec <&3; store_perl "$@" ;; esac\n  exit 0\n}\n\n# store_native <arg>',
                         r"^FAIL hook-exec-failed step 1 \(hook Stop\): stdout \[perl ")
        self.plant_fails("helper-missing", ',"event":"%s"}\\n\' \\', ',"event":"%s"}\\r\\n\' \\',
                         r"^FAIL helper-missing step 1 \(hook Stop\): \S+\.classic\.jsonl holds a CR ")
        # a shim that rewrites the rows already there, then appends, keeps the
        # line count; step 20 wants the pre-seeded bytes unchanged (`keeps`)
        self.plant_fails("helper-missing", '    store_safe "$watch" && mkdir -p "$watch" 2>/dev/null &&\n',
                         '    store_safe "$watch" && mkdir -p "$watch" 2>/dev/null && { [ ! -s "$watch/$sid.classic.jsonl" ] || '
                         'printf \'{"rewritten":1}\\n\' >"$watch/$sid.classic.jsonl"; } &&\n',
                         r"^FAIL helper-missing step 20 \(hook Stop\): \S+\.classic\.jsonl does not start with the \d+ bytes ")

    def test_what_the_shim_does_once_windows_routes(self):
        # The steps that follow the flag pass in the launcher rendered with it, and each wrong form fails one
        text = routed_launcher()
        self.assertIn("\nstore_windows_routed=1\n", text)
        for label, edit, want in ((None, None, None),) + FLIP_WRONG:
            with self.subTest(label):
                with open(self.path(LAUNCHER), "w", encoding="utf-8", newline="") as f:
                    f.write(text)
                if edit:
                    self.edit(LAUNCHER, *edit)
                code, out = run(self.root, only=FLIP_CASES)
                self.assertEqual(code, 1 if want else 0, out)
                self.assertLines(out, want or r"^CASES: PASS \(4 pass, 0 fail, 0 not run;")
        # --entry with no --windows-routed: the flag is not known, so every step waits, with WARN lines
        code, out = run(self.root, entry=self.path(LAUNCHER), only="^targets-windows-rows$")
        self.assertEqual(code, 0, out)
        self.assertLines(out, r"^NOT RUN targets-windows-rows: every step: flag_expect follows the entry's windows_routed flag",
                         r"^WARN NOT RUN targets-windows-rows step 8 \(ident\): flag_expect follows ")

    def test_the_words_of_a_routed_launchers_fall_back(self):
        # CMD-3: path-operands.tsv, which the Windows entry's rule is held to, through the launcher's own loop;
        # its question for Git Bash is taken out, since only Windows answers it
        ask = "if [ -e /proc/cygdrive ] && [ $# -gt 1 ]; then"
        text = routed_launcher()
        self.assertEqual(text.count(ask), 1)
        with open(self.path(LAUNCHER), "w", encoding="utf-8", newline="") as f:
            f.write(text.replace(ask, "if [ $# -gt 1 ]; then"))
        home, out = self.path("home"), self.path("argv")
        for d in ("home", "bin", "plugin/helper"):
            os.makedirs(self.path(d))
        shutil.copy2(self.path(LC.STUB), self.path("bin/perl"))
        with open(self.path("plugin/helper/main.pl"), "w"):
            pass
        rows = [ln.split("\t") for ln in LC.read(REPO, OPERANDS).split("\n") if ln and not ln.startswith("#")][1:]
        self.assertGreater(len(rows), 30)
        turned = 0
        for shell in [["/bin/sh"]] + [[x] for x in map(shutil.which, ("dash", "bash", "ksh")) if x]:
            for given, want, _ in rows:
                want = given if want == "=" else want
                turned += want != given
                with self.subTest(given, shell=shell[0]):
                    env = {"PATH": self.path("bin") + ":" + LC.BASEPATH, "HOME": home, "STORE_HELPER": "perl", "STUB_DO": "argv:" + out}
                    r = subprocess.run(shell + [self.path(LAUNCHER)] + given.split("|"), env=env, cwd=home, stdin=subprocess.DEVNULL,
                                       capture_output=True, timeout=60)
                    self.assertEqual((r.returncode, r.stderr), (0, b""))
                    self.assertEqual(LC.slurp(out).decode("utf-8"), "".join(x + "\0" for x in want.split("|")))
        self.assertGreater(turned, 15)

    def test_a_fallback_from_the_environment_is_unset(self):
        # SEL-3: without the unset, a caller's STORE_NATIVE_FALLBACK reaches Perl (step 4) and the
        # native helper (step 5)
        self.edit(LAUNCHER, "\nunset STORE_NATIVE_FALLBACK\n", "\n")
        c = self.case("sel-unrouted-to-perl")
        for n, want in ((4, r"^FAIL sel-unrouted-to-perl step 1 \(status\): stdout \[perl \S+ status fallback=platform"),
                        (5, r"^FAIL sel-unrouted-to-perl step 1 \(ident\): stdout \[stub ident root=\S+ fallback=platform")):
            with self.subTest(step=n):
                self.save_case(dict(c, steps=c["steps"][n - 1:]))
                code, out = run(self.root, only="^sel-unrouted-to-perl$")
                self.assertEqual(code, 1, out)
                self.assertLines(out, want)

    def test_planted_selection_faults(self):
        # review: a forced hook that does not drain its stdin; `sub+--flag` matched as
        # a substring; a shipped shim that writes the recorder-named note outside test mode; a
        # shim that honours STORE_TEST_UNAME outside test mode, with a table that routes hook
        self.plant_fails("sel-forced-cannot-run", "\n      cat >/dev/null 2>&1\n", "\n",
                         r"^FAIL sel-forced-cannot-run step 5 \(hook Stop\): the entry did not read its stdin to the end")
        self.plant_fails("sel-flag-route", '[ "$store_fa" = "$store_fl" ] && return 0',
                         'case $store_fa in *"$store_fl"*) return 0 ;; esac',
                         r"^FAIL sel-flag-route step 3 \(measure --sid x --compactx\): stdout \[stub ")
        # PR #2 review finding 4: the flag searched in the arguments joined into one string
        self.plant_fails("sel-flag-route", 'store_flag "${store_r#*+}" "$@"',
                         '{ case " $* " in *" ${store_r#*+} "*) true ;; *) false ;; esac; }',
                         r"^FAIL sel-flag-route step 6 \(measure note --compact later\): stdout \[stub ")
        self.plant_fails("record-shipped-none", '    [ -n "$store_inner" ] || return 0\n', "",
                         r"^FAIL record-shipped-none step 3 \(no-such-sub --sid x\): 1 files match \$WORK/rec/raw/\.note-\*, want 0$")
        shutil.copy2(os.path.join(REPO, *LAUNCHER.split("/")), self.path(LAUNCHER))
        self.route("hook")
        code, out = run(self.root, only="^seams-need-test-mode$")
        self.assertEqual(code, 0, out)    # a table that routes hook: a correct shim still passes
        self.edit(LAUNCHER, '[ "$store_test" = 1 ] && [ "${STORE_TEST_UNAME+set}" = set ]',
                  '[ "${STORE_TEST_UNAME+set}" = set ]')
        code, out = run(self.root, only="^seams-need-test-mode$")
        self.assertEqual(code, 1, out)
        self.assertLines(out, r"^FAIL seams-need-test-mode step 3 \(hook Stop\): stdout \[perl \S+ hook Stop fallback=platform")

    def test_a_failed_test_build_fails(self):
        # review: the runner makes the sh shim's test build itself, so a tools/build that
        # fails is a FAIL, not a NOT RUN (this copy has no tools/build); with --entry and no
        # --test-entry the step cannot run here: NOT RUN, with a WARN line
        code, out = run(self.root, only="^record-test-build-hook$")
        self.assertEqual(code, 1, out)
        self.assertLines(out, r"^FAIL record-test-build-hook step 1 \(hook Stop\): the runner: test-build: tools/build --test-build failed",
                         r"^CASES: FAIL \(0 pass, 1 fail, 0 not run;")
        code, out = run(self.root, entry=self.path(LAUNCHER), only="^record-test-build-hook$")
        self.assertEqual(code, 0, out)
        self.assertLines(out, r"^NOT RUN record-test-build-hook: every step: test-build: no --test-entry",
                         r"^WARN NOT RUN record-test-build-hook step 1 \(hook Stop\): test-build: no --test-entry",
                         r"^CASES: PASS \(0 pass, 0 fail, 1 not run, 1 that could not run here; entry ")

    def test_windows_cases_wait_against_the_sh_shim(self):
        code, out = run(self.root, only="^(hook-ctrl-break|perl-needs-git-bash)$")
        self.assertEqual(code, 0, out)
        self.assertLines(out, r"^NOT RUN hook-ctrl-break: windows: the Windows entry only; waiting on the Windows route$",
                         r"^NOT RUN perl-needs-git-bash: windows: ")

    # --strict: X-port's docstring promises that a skipped
    # acceptance is not hidden, so a NOT RUN for any reason but a platform tag that does not match
    # the entry or OS (windows against the sh shim, sh against a direct entry, unix on Windows)
    # fails the run

    def test_strict_passes_the_windows_waits(self):
        code, out = run(self.root, only="^(hook-ctrl-break|perl-needs-git-bash|cmd-exec-failed)$", strict=True)
        self.assertEqual(code, 0, out)
        self.assertNotIn("STRICT", out)
        self.assertLines(out, r"^CASES: PASS \(1 pass, 0 fail, 2 not run, 2 of them windows; 2 windows steps")

    def test_strict_passes_an_sh_case_against_a_direct_entry(self):
        # an sh-tagged case against a direct entry is as much by design as a windows one against
        # the sh shim, so --strict can run against the RW entry too
        code, out = run(self.root, entry=self.path(LAUNCHER), only="^(targets-seam-needs-test-mode|plugin-root-drive-form)$",
                        strict=True)
        self.assertEqual(code, 0, out)
        self.assertLines(out, r"^NOT RUN targets-seam-needs-test-mode: sh: the sh shim only$",
                         r"^CASES: PASS \(0 pass, 0 fail, 2 not run, 1 of them windows; ")
        self.assertNotIn("STRICT", out)

    def test_strict_fails_a_case_not_run_for_another_reason(self):
        with mock.patch.object(LC.Runner, "run_case", lambda self, case: ("not-run", ["test-build: no test build"])):
            code, out = run(self.root, only="^targets-seam-needs-test-mode$", strict=True)
        self.assertEqual(code, 1, out)
        self.assertLines(out, r"^STRICT targets-seam-needs-test-mode: not run, and not for a platform tag: test-build: no test build$",
                         r"^CASES: FAIL \(0 pass, 0 fail, 1 not run; --strict: 1 not run for another reason")

    def test_strict_fails_a_step_not_run_here(self):
        # No step depends on the routing table any more (table_bound), so a step that
        # cannot run here (no perl, no UTF-8 locale, ...) is planted: --strict fails on it, and
        # the plain run gives it a WARN line
        real = LC.step_not_run
        calls = []

        def first_not_here(st, entry, case):
            calls.append(1)
            return "perl real: no perl on /usr/bin:/bin" if len(calls) == 1 else real(st, entry, case)
        with mock.patch.object(LC, "step_not_run", first_not_here):
            code, out = run(self.root, only="^seams-need-test-mode$", strict=True)
        self.assertEqual(code, 1, out)
        self.assertLines(out, r"^PASS seams-need-test-mode \(\d+ steps?, 1 not run: perl real: ",
                         r"^STRICT seams-need-test-mode: not run, and not for a platform tag: step \d+ .*: perl real: no perl",
                         r"^WARN NOT RUN seams-need-test-mode step \d+ .*: perl real: no perl",
                         r"^CASES: FAIL \(1 pass, 0 fail, 0 not run; 1 steps not run here in passing cases \(WARN\); "
                         r"--strict: 1 not run")

    def test_strict_checks_every_step_of_a_case_none_of_whose_steps_ran(self):
        # the first line names only the first step's reason: a routed step after a windows one
        # must not hide behind it (either order)
        win = "step tagged windows: the Windows entry only; waiting on the Windows route"
        routed = "outside test mode, and the entry's routing table [ident] routes ident --sid: the step expects Perl"
        for first, second in ((win, routed), (routed, win)):
            lines = ["every step: " + first, "step 1 (a): NOT RUN: " + first, "step 2 (b): NOT RUN: " + second]
            self.assertEqual(LC.strict_problems("not-run", lines), ["step {} ({}): {}".format(
                1 if first == routed else 2, "a" if first == routed else "b", routed)])
        both = ["every step: " + win, "step 1 (a): NOT RUN: " + win, "step 2 (b): NOT RUN: step tagged sh: the sh shim only"]
        self.assertEqual(LC.strict_problems("not-run", both), [])

    def test_native_target_tag(self):
        # FX-19: a case tagged native-target runs only where the real platform is a darwin or
        # linux native target (as shim-suite.sh's targets-seam-ignored); elsewhere it is NOT RUN by design
        e = Helpers.E()
        case = {"id": "t", "tags": ["sh", "native-target"]}
        for mt, runs in (("darwin-arm64", True), ("linux-amd64", True), ("windows-amd64", False), (None, False)):
            with mock.patch.object(LC, "machine_target", return_value=mt):
                why = LC.not_run_reason(case, e)
            if runs:
                self.assertIsNone(why, mt)
            else:
                self.assertRegex(why, r"^native-target: this machine is not a darwin or linux native target", mt)
                self.assertTrue(LC.platform_skip(why), why)
        e.direct = True    # the sh tag decides first
        self.assertRegex(LC.not_run_reason(case, e), r"^sh: ")

    def test_platform_skip_takes_every_declared_tag(self):
        for why in ("windows: x", "sh: the sh shim only", "unix: needs POSIX signals or mode bits",
                    "step tagged unix: needs a unix entry", "every step: step tagged sh: the sh shim only"):
            self.assertTrue(LC.platform_skip(why), why)
        for why in ("test-build: no test build", "perl real: no perl on /usr/bin:/bin",
                    "every step: outside test mode, and the entry's routing table [ident] routes ident"):
            self.assertFalse(LC.platform_skip(why), why)


class XPortStrict(unittest.TestCase):
    """The --strict wiring: tools/check's X-port runs the cases with --strict, and helper-replay
    hands that flag to launcher_cases (nothing here runs a check: run and main are stood in)."""

    @staticmethod
    def load(rel, name):
        loader = importlib.machinery.SourceFileLoader(name, os.path.join(REPO, rel))
        spec = importlib.util.spec_from_loader(name, loader)
        mod = importlib.util.module_from_spec(spec)
        loader.exec_module(mod)
        return mod

    def test_x_port_runs_the_cases_strict(self):
        check = self.load("tools/check", "tools_check")
        argvs = []

        class Done:
            stdout, returncode = "", 0
        with mock.patch.object(check, "run", lambda argv, label, **kw: argvs.append(list(argv)) or Done()), \
                contextlib.redirect_stdout(io.StringIO()):
            check.x_port()
        replay = os.path.join(REPO, "tools", "helper-replay")
        cases = [a[1:] for a in argvs if a[:1] == [replay] and "--cases" in a]
        self.assertEqual(cases, [["--cases", "--strict"]], argvs)
        hr = self.load("tools/helper-replay", "helper_replay_strict")
        seen = []
        # main forks away from a pid below 1000 (away_from_short_pid): in this process that fork
        # would go on to run the rest of the suite twice and hand its exit code back here, so it is
        # stood in too; the pid is made short and a fork fails the test, whatever pid the run got
        with mock.patch.object(LC, "main", lambda a, root: seen.append(a) or 0), \
                mock.patch.object(hr, "install_cleanup", lambda: None), \
                mock.patch.object(hr, "away_from_short_pid", lambda: None), \
                mock.patch.object(hr.os, "getpid", return_value=731), \
                mock.patch.object(hr.os, "fork", side_effect=AssertionError("main forked the test process"),
                                  create=True), \
                contextlib.redirect_stdout(io.TextIOWrapper(io.BytesIO())):   # main reconfigures stdout
            self.assertEqual(hr.main(cases[0]), 0)
        self.assertTrue(seen and seen[0].strict and seen[0].cases, seen)


class RunCase(unittest.TestCase):
    """run_case's step results, with run_step mocked: a step that cannot run here is skipped and
    listed, and a step that misses only a timing bound runs again."""

    def runner(self, results):
        r = LC.Runner.__new__(LC.Runner)
        r.entry = Helpers.E()
        seq = iter(results)

        def step(case, label, st):
            x = next(seq)
            if isinstance(x, Exception):
                raise x
            return x
        r.run_step = step
        return r

    CASE = {"id": "t", "steps": [{"argv": ["a"], "expect": {}}, {"argv": ["b"], "expect": {}}, {"argv": ["c"], "expect": {}}]}

    def test_step_not_here_keeps_the_case(self):
        state, lines = self.runner([[], LC.NotHere("perl real: no perl"), []]).run_case(self.CASE)
        self.assertEqual(state, "pass")
        self.assertEqual(lines[0], "2 steps, 1 not run: perl real: no perl")
        self.assertEqual(lines[1], "step 2 (b): NOT RUN: perl real: no perl")
        state, lines = self.runner([[], LC.NotHere("x"), ["stdout [], want [y]"]]).run_case(self.CASE)
        self.assertEqual((state, lines[0]), ("fail", "step 3 (c): stdout [], want [y]"))
        state, lines = self.runner([LC.NotHere("x")] * 3).run_case(self.CASE)
        self.assertEqual((state, lines[0]), ("not-run", "every step: x"))

    def test_runner_failure_is_a_fail(self):
        # review: where the step should run, the runner's own failure (a test build it
        # cannot make, a CTRL_C it cannot send) FAILs the case instead of a NOT RUN
        state, lines = self.runner([[], LC.HarnessFail("CTRL_C: could not reach the entry's console")]).run_case(self.CASE)
        self.assertEqual((state, lines), ("fail", ["step 2 (b): the runner: CTRL_C: could not reach the entry's console"]))

    def test_timing_miss_reruns(self):
        late = "ended 3360 ms after the record note, want at most 3000"
        state, lines = self.runner([[], [late], [], []]).run_case(self.CASE)
        self.assertEqual(state, "pass")
        self.assertEqual(lines[0], "3 steps, 1 rerun after a timing miss: step 2 (b): " + late)
        # late four times, in time at the fifth run
        state, lines = self.runner([[]] + [[late]] * 4 + [[], []]).run_case(self.CASE)
        self.assertEqual((state, lines[0]), ("pass", "3 steps, 1 rerun after a timing miss: step 2 (b): " + late))
        # late every time: no sixth run
        state, lines = self.runner([[]] + [[late]] * 5).run_case(self.CASE)
        self.assertEqual(state, "fail")
        self.assertEqual(lines, ["step 2 (b): " + late, "the first run missed too: " + late])
        # too early is no matter of load: one rerun
        early = "ended 900 ms after the record note, want at least 1550"
        state, lines = self.runner([[], [early], [early]]).run_case(self.CASE)
        self.assertEqual((state, lines), ("fail", ["step 2 (b): " + early, "the first run missed too: " + early]))
        # another problem in a rerun ends it
        state, lines = self.runner([[], [late], ["exit 1, want 0", late]]).run_case(self.CASE)
        self.assertEqual((state, lines[0]), ("fail", "step 2 (b): exit 1, want 0"))
        # another problem beside the timing bound: no rerun
        state, lines = self.runner([["exit 1, want 0", late]]).run_case(self.CASE)
        self.assertEqual((state, lines[0]), ("fail", "step 1 (a): exit 1, want 0"))


class GitBashNames(unittest.TestCase):
    """What Git Bash names otherwise than Windows: a process (the sh stub's `$$`) and a folder (/tmp)."""

    def setUp(self):
        d = tempfile.TemporaryDirectory(prefix="lc-names-")
        self.addCleanup(d.cleanup)
        self.work = d.name

    def runner(self, **vals):
        class E:
            direct, shell = False, ["/bin/sh"]
        r = LC.Runner.__new__(LC.Runner)
        r.entry, r.drain = E(), None
        return r, dict({"WORK": self.work, "PLUGIN": "/c/t/x/p"}, **vals)

    def check(self, r, vals, exp, out=b""):
        for n, b in ((".stdout", out), (".stderr", b"")):
            with open(os.path.join(self.work, n), "wb") as f:
                f.write(b)
        return r.check(exp, self.work, vals, [], b"", 0, 1.0, None, time.monotonic(), {})

    def stub_wrote(self, pid):
        with open(os.path.join(self.work, "pids"), "w") as f:
            f.write("{}\n".format(pid))

    @unittest.skipIf(LC.WINDOWS, "/bin/sh stands in for Git Bash's")
    def test_the_stubs_pid_is_git_bashs(self):
        # hook-watchdog step 1: pid 1788 was Git Bash's number, and some Windows process had it too
        r, vals = self.runner()
        gone = subprocess.Popen(["/bin/sh", "-c", "exit 0"])
        gone.wait()
        self.stub_wrote(gone.pid)
        ended = []
        with mock.patch.object(LC.scenarios, "alive", lambda pid: True), mock.patch.object(LC, "WINDOWS", True), \
                mock.patch.object(LC.os, "kill", lambda *a: ended.append(a[0])):
            self.assertEqual(self.check(r, vals, {"pids_gone_ms": 200}), [])
            self.assertEqual(ended, [], "another program's process is left alone")
            # a Windows entry's stub writes Windows's own number
            r.entry.direct = True
            self.assertRegex(" ".join(self.check(r, vals, {"pids_gone_ms": 50})), r"helper processes \[\d+\] still run")
            self.assertEqual(ended, [gone.pid])

    @unittest.skipIf(LC.WINDOWS, "/bin/sh stands in for Git Bash's")
    def test_a_helper_that_still_runs_is_found_and_ended(self):
        r, vals = self.runner()
        p = subprocess.Popen(["/bin/sh", "-c", "exec sleep 30"])
        self.addCleanup(p.wait)
        self.addCleanup(p.kill)
        self.stub_wrote(p.pid)
        with mock.patch.object(LC, "WINDOWS", True), mock.patch.object(LC.scenarios, "alive", lambda pid: False):
            bad = self.check(r, vals, {"pids_gone_ms": 100})
        self.assertRegex(" ".join(bad), r"helper processes \[\d+\] still run")
        self.assertNotEqual(p.wait(10), 0)

    def test_one_folder_two_spellings(self):
        # hook-exit-0-empty-stderr step 7: the shim's shell saw /tmp on the step's TEMP, the runner's did not
        work = "C:\\t\\launcher-cases-1\\c-2"
        with mock.patch.object(LC, "WINDOWS", True):
            forms = LC.msys_spellings(work + "\\p", [work, "C:\\t", None])
        self.assertEqual(forms, ["/c/t/launcher-cases-1/c-2/p", "/tmp/p", "/tmp/launcher-cases-1/c-2/p"])
        want = forms[0]
        r, vals = self.runner(PLUGIN=want)
        r.plugin_forms = forms
        exp, line = {"stdout": "stub hook Stop root=$PLUGIN fallback=\n"}, "stub hook Stop root={} fallback=\n"
        for root in forms:
            self.assertEqual(self.check(r, vals, exp, line.format(root).encode()), [], root)
        # another folder stays another folder
        for root in ("/tmp/pp", "/tmp/q/p", "/x/tmp/p", "/tmp"):
            self.assertTrue(self.check(r, vals, exp, line.format(root).encode()), root)
        self.assertEqual(LC.one_spelling(b"perl /tmp/p/helper/main.pl", forms, want),
                         "perl {}/helper/main.pl".format(want).encode())


class GitBashStaging(Copy):
    """The sh shim under Git Bash on Windows is staged the unix way (review), mocked here:
    the sh stub and a fake `perl` first on PATH, Git's usr/bin after it, no .exe and no
    CLAUDE_CODE_GIT_BASH_PATH, $PLUGIN from the shell's own `pwd -P`, the call with `/`."""

    def test_stage(self):
        git = os.path.join(self.root, "Git")
        os.makedirs(os.path.join(git, "usr", "bin"))
        with open(os.path.join(git, "usr", "bin", "sh.exe"), "w") as f:
            f.write("")
        with mock.patch.object(LC, "WINDOWS", True):
            e = LC.Entry(self.root, Args(shell=os.path.join(git, "bin", "sh.exe")))
            self.assertEqual((e.win_entry, e.exe, e.git), (False, "", git))
            # FX-05: Git's bin\sh.exe wrapper is mapped to usr/bin's shell, with the wrapper's MSYSTEM
            self.assertEqual(e.shell, [LC.win_form(os.path.join(git, "usr", "bin", "sh.exe"))])
            self.assertEqual(e.msystem, "MINGW64")
            self.assertRegex(e.desc, r"^sh shim under \S+/Git/usr/bin/sh\.exe \(given --shell \S+sh\.exe: Git's bin wrapper")
            r = LC.Runner(self.root, Args(), e)
            try:
                r.shell_pwd = lambda d: "/c/pwd-p"
                case = {"id": "t", "env": {"STORE_TEST_MODE": "1", "STORE_NATIVE_SUBS": ""}}
                st = {"argv": ["ident"], "manifest": ["* exe stub$EXE"], "native": {"stub$EXE": "broken"}}
                work = os.path.realpath(tempfile.mkdtemp(dir=r.base))
                call, env, vals = r.stage(case, st, work, False)
                path = env["PATH"].split(os.pathsep)
                self.assertEqual(path[:2], [os.path.join(work, "bin"), os.path.join(git, "usr", "bin")])
                self.assertEqual(env["MSYSTEM"], "MINGW64")
                # FX-18: a STORE_TEST_UNAME step gets no arch from the runner; a real-uname one does
                arch = {"PROCESSOR_ARCHITECTURE": "AMD64", "PROCESSOR_ARCHITEW6432": "ARM64"}
                with mock.patch.dict(os.environ, arch):
                    self.assertNotIn("PROCESSOR_ARCHITECTURE", env)
                    _, env2, _ = r.stage(case, dict(st, uname=None), os.path.realpath(tempfile.mkdtemp(dir=r.base)), False)
                    self.assertEqual((env2["PROCESSOR_ARCHITECTURE"], env2["PROCESSOR_ARCHITEW6432"]), ("AMD64", "ARM64"))
                    _, env3, _ = r.stage(case, dict(st, uname=None, env={"PROCESSOR_ARCHITEW6432": None}),
                                         os.path.realpath(tempfile.mkdtemp(dir=r.base)), False)
                    self.assertNotIn("PROCESSOR_ARCHITEW6432", env3)
                self.assertTrue(os.path.isfile(os.path.join(work, "bin", "perl")))
                self.assertNotIn("CLAUDE_CODE_GIT_BASH_PATH", env)
                self.assertEqual(vals["PLUGIN"], "/c/pwd-p")
                self.assertEqual(vals["EXE"], "")
                with open(os.path.join(work, "p", "scripts", "native", "stub"), encoding="utf-8") as f:
                    self.assertTrue(f.read().startswith("#!/no/such/interpreter"))
                # FX-05: broken-126's interpreter is a folder in the C:/ form, LF only, so MSYS's
                # exec fails with 126 (a CR or a backslash path would make it a 127)
                w126 = os.path.realpath(tempfile.mkdtemp(dir=r.base))
                r.stage(case, dict(st, native={"stub$EXE": "broken-126"}), w126, False)
                with open(os.path.join(w126, "p", "scripts", "native", "stub"), "rb") as f:
                    self.assertEqual(f.read(), "#!{}\nexit 0\n".format(LC.win_form(w126)).encode())
                # ... and every hook whose start fails (HOOK-7) runs against the sh shim there
                exec_failed = 0
                for p, c in LC.load(LC.case_files(self.root)):
                    self.assertIsNone(LC.not_run_reason(c, e) if c["id"] == "hook-exec-failed" else None, p)
                    for label, s in LC.expand(c, e):
                        if c["id"] in ("hook-exec-failed", "sel-forced-cannot-run") and "broken" in json.dumps(s.get("native")):
                            self.assertIsNone(LC.step_not_run(s, e, c), "{} {}".format(c["id"], label))
                            exec_failed += 1
                self.assertGreaterEqual(exec_failed, 4)
                self.assertNotIn("\\", call)
                with self.assertRaises(LC.NotHere):
                    r.stage(case, dict(st, perl="none"), os.path.realpath(tempfile.mkdtemp(dir=r.base)), False)
                # from the windows_routed flip the shim converts its root (`cygpath -m`), so
                # $PLUGIN is the W-PATH-1 form, as for the Windows entry
                e.windows_routed = 1
                work = os.path.realpath(tempfile.mkdtemp(dir=r.base))
                call, env, vals = r.stage(case, st, work, False)
                self.assertEqual(vals["PLUGIN"], LC.win_form(os.path.realpath(os.path.join(work, "p"))))
            finally:
                r.remove()
            with self.assertRaises(LC.Malformed):
                LC.Entry(self.root, Args(shell="C:/x/sh.exe"))
            with self.assertRaises(LC.Malformed):    # a wrapper with no usr/bin shell beside it
                LC.Entry(self.root, Args(shell=os.path.join(self.root, "NoGit", "bin", "sh.exe")))
            with self.assertRaises(LC.Malformed):
                LC.Entry(self.root, Args(entry=self.path(LAUNCHER)))    # the Windows entry needs --stub


@unittest.skipIf(LC.WINDOWS, "a Python script stands in for Git's ls.exe")
class ArrowOnWindows(Copy):
    """Root-link-arrow NOT RUN with `[WinError 123] ... 'd -> C:'`, blamed on
    symlinks): on Windows the arrow folder's name holds no `:`, no part ends in a blank and its `>`
    is MSYS's private-use spelling, L's target is relative; the case runs only when Git Bash's ls
    shows `<L> -> d -> decoy/scripts/<entry>`; only os.symlink's failure is NOT RUN (cannot make a
    symlink here), any other error stays the runner's."""

    def setUp(self):
        super().setUp()
        self.git = os.path.join(self.root, "Git")
        ub = os.path.join(self.git, "usr", "bin")
        os.makedirs(ub)
        open(os.path.join(ub, "sh.exe"), "w").close()
        self.ls = os.path.join(ub, "ls.exe")
        self.shows("d -> decoy/scripts/")

    def shows(self, text):
        # ls -ld <path>: the line Git Bash's ls prints for a link, with text before the entry's name
        with open(self.ls, "w") as f:
            f.write("#!{}\nimport sys\nprint('lrwxrwxrwx 1 o o 9 Nov 12 09:00 ' + sys.argv[2] + ' -> {}' + {!r})\n".format(
                sys.executable, text, self.entry_file))
        os.chmod(self.ls, 0o755)

    entry_file = NAME + "-store"

    def stage(self):
        with mock.patch.object(LC, "WINDOWS", True):
            e = LC.Entry(self.root, Args(shell=os.path.join(self.git, "bin", "sh.exe")))
            r = LC.Runner(self.root, Args(), e)
            self.addCleanup(r.remove)
            r.shell_pwd = lambda d: "/c/pwd-p"
            case = {"id": "t", "env": {"STORE_TEST_MODE": "1", "STORE_HELPER": "native"}}
            st = {"argv": ["ident"], "manifest": ["* exe stub$EXE"], "native": {"stub$EXE": "stub"},
                  "plugin": {"link": "arrow"}}
            work = os.path.realpath(tempfile.mkdtemp(dir=r.base))
            return work, r.stage(case, st, work, False)

    def test_plan(self):
        arrow, target, shown = LC.arrow_plan("C:\\w", "x-store", True)
        name = "d -" + LC.MSYS_GT + " decoy"
        self.assertEqual((target, shown), (name + "\\scripts\\x-store", "d -> decoy/scripts/x-store"))
        for part in re.split(r"[\\/]", arrow[len("C:\\"):] + "/" + target):
            self.assertFalse(set(part) & set(':<>"|?*'), part)
            self.assertFalse(part.endswith((" ", ".")), part)
        unix = LC.arrow_plan("/w", "x-store", False)
        self.assertEqual(unix, ("/w/d -> /w/decoy/scripts", "/w/d -> /w/decoy/scripts/x-store",
                                "/w/d -> /w/decoy/scripts/x-store"))

    def test_staged_links(self):
        work, (call, env, vals) = self.stage()
        name = "d -" + LC.MSYS_GT + " decoy"
        self.assertEqual(call, LC.win_form(os.path.join(work, "L")))
        self.assertEqual(os.readlink(os.path.join(work, "L")), name + "\\scripts\\" + self.entry_file)
        self.assertEqual(os.readlink(os.path.join(work, name, "scripts", self.entry_file)),
                         os.path.join(work, "p", "scripts", self.entry_file))
        with open(os.path.join(work, "decoy", "scripts", self.entry_file)) as f:
            self.assertEqual(f.read(), "not the entry\n")

    def test_not_shown_is_not_run(self):
        # an MSYS that shows the private-use character as it is: the shim would pass either way
        self.shows("d -" + LC.MSYS_GT + " decoy/scripts/")
        with self.assertRaisesRegex(LC.NotHere, r"^Git Bash does not show the planted link as '<link> -> d -> decoy/"):
            self.stage()
        os.remove(self.ls)
        with self.assertRaisesRegex(LC.NotHere, r"^no ls\.exe beside the shell "):
            self.stage()

    def test_only_symlink_failures_are_not_run(self):
        with mock.patch.object(LC.os, "symlink", side_effect=OSError(1314, "A required privilege is not held")):
            with self.assertRaisesRegex(LC.NotHere, r"^cannot make a symlink here: "):
                self.stage()
        # a name Windows refuses (WinError 123) is the runner's failure of this case
        # (HarnessFail: FAIL '<step>: the runner: ...'), not NOT RUN and not a crash of the run
        bad = OSError(22, "[WinError 123] The filename, directory name, or volume label syntax is incorrect")
        real = os.makedirs

        def makedirs(p, *a, **k):
            if "d -" in p:
                raise bad
            return real(p, *a, **k)
        with mock.patch.object(LC.os, "makedirs", makedirs):
            with self.assertRaisesRegex(LC.HarnessFail, r"^cannot make root-link-arrow's folders: .*WinError 123"):
                self.stage()
        # the decoy's entry file that cannot be written: the same
        real_open = open

        def opener(p, *a, **k):
            if os.path.basename(os.path.dirname(os.path.dirname(str(p)))) == "decoy":
                raise PermissionError(13, "Permission denied", p)
            return real_open(p, *a, **k)
        with mock.patch("builtins.open", opener):
            with self.assertRaisesRegex(LC.HarnessFail, r"^cannot make root-link-arrow's folders: .*Permission denied"):
                self.stage()


class ArrowStagingFails(Copy):
    """(a review's crash probe): a root-link-arrow whose folders cannot be made fails
    that case alone with the runner's reason; the cases after it still run and report, and the
    run ends with its CASES line."""

    def test_later_cases_still_report(self):
        real = os.makedirs

        def makedirs(p, *a, **k):
            if "d -> " in p:
                raise OSError(22, "[WinError 123] The filename, directory name, or volume label syntax is incorrect")
            return real(p, *a, **k)
        with mock.patch.object(LC.os, "makedirs", makedirs):
            code, out = run(self.root, only="^(root-link-arrow|root-physical|seams-need-test-mode)$")
        self.assertEqual(code, 1, out)
        self.assertLines(out, r"^FAIL root-link-arrow .*: the runner: cannot make root-link-arrow's folders: .*WinError 123",
                         r"^PASS root-physical ", r"^PASS seams-need-test-mode ", r"^CASES: FAIL")
        self.assertNotIn("Traceback", out)


@unittest.skipIf(LC.WINDOWS, "the MSYS argv script runs under /bin/bash here")
class MsysArgvFile(unittest.TestCase):
    """FX-09 in the cases runner (argv-non-ascii's `q"uote's`
    swallowed the rest of the line): the sh shim's words that MSYS would parse again go through
    a file the runtime's shell reads back and execs; plain words, the Windows entry and unix keep
    the command line."""

    def test_start_argv(self):
        import replay_os
        d = os.path.realpath(tempfile.mkdtemp(prefix="lc-argv-"))
        self.addCleanup(shutil.rmtree, d, True)
        ub = os.path.join(d, "Git", "usr", "bin")
        os.makedirs(ub)
        open(os.path.join(ub, replay_os.MSYS_DLL), "w").close()
        os.symlink("/bin/bash", os.path.join(ub, "sh.exe"))
        shim = os.path.join(d, "shim")
        with open(shim, "w") as f:
            f.write("exec {} -I -c 'import json, os, sys; sys.stdout.write(json.dumps([os.fsdecode(a) for a in "
                    "sys.argv[1:]]))' \"$@\"\n".format(sys.executable))
        words = ["ident", "--note", "h\u00e9llo \u65e5\u672c\u8a9e \U0001f642", "", "two words",
                 "q\"uote's * $x --sid=a;b \\back\\slash", "line\nbreak", "{a,b}"]
        r = LC.Runner(REPO, Args(), mock.Mock(direct=False))
        self.addCleanup(r.remove)
        cmd = [os.path.join(ub, "sh.exe"), shim] + words
        with mock.patch.object(LC, "WINDOWS", True):
            argv, path = r.start_argv(cmd, words)
            self.assertEqual(argv[0], os.path.join(ub, "sh.exe"), "the MSYS shell still starts first")
            self.assertEqual(argv[1:], [os.path.join(r.base, "argv", "msys-argv.sh"), path])
            plain = cmd[:2] + ["hook", "StopFailure"]
            self.assertEqual(r.start_argv(plain, plain[2:], signalled=True), (plain, None),
                             "plain words keep the command line (hook-entry-killed)")
            # the runner's own words (a temp root with a blank in the shim's path) are not checked
            blank = [cmd[0], os.path.join(d, "a b", "shim"), "hook", "StopFailure"]
            self.assertEqual(r.start_argv(blank, blank[2:]), (blank, None))
            with self.assertRaisesRegex(LC.HarnessFail, r"^a signalled step's words would need the MSYS argv file"):
                r.start_argv(cmd, words, signalled=True)
            direct = LC.Runner(REPO, Args(), mock.Mock(direct=True))
            self.addCleanup(direct.remove)
            self.assertEqual(direct.start_argv(cmd, words), (cmd, None), "the Windows entry (an .exe) keeps its command line")
        self.assertEqual(r.start_argv(cmd, words), (cmd, None), "unix keeps the command line")
        p = subprocess.run(argv, capture_output=True, timeout=30)
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertEqual(json.loads(p.stdout.decode()), words)


@unittest.skipIf(LC.WINDOWS, "a stand-in Git Bash under /bin/bash")
class MsysArgvRunStep(Copy):
    """FX-09 where run_step starts the step: argv-non-ascii under a stand-in
    Git whose bin/sh.exe launcher mangles its words as the MSYS runtime does when a native parent
    starts it with a command line (it drops double quotes and braces) and runs them as given only
    when it starts the argv file's reader; usr/bin/sh.exe beside msys-2.0.dll is /bin/sh. The
    case passes only when run_step starts the step through start_argv's file: a run that ignores
    the file fails it."""

    def test_run_step_starts_through_the_file(self):
        import replay_os
        git = os.path.join(self.root, "Git")
        ub, b = os.path.join(git, "usr", "bin"), os.path.join(git, "bin")
        os.makedirs(ub)
        os.makedirs(b)
        open(os.path.join(ub, replay_os.MSYS_DLL), "w").close()
        os.symlink("/bin/sh", os.path.join(ub, "sh.exe"))
        log = os.path.join(self.root, "mangled.txt")
        launcher = os.path.join(b, "sh.exe")
        with open(launcher, "w") as f:
            f.write('#!/bin/bash\n'
                    'case "$1" in *msys-argv.sh) exec /bin/bash "$@" ;; esac\n'
                    'echo "$*" >> "{}"\n'
                    'a=(); for x in "$@"; do x=${{x//\\"/}}; x=${{x//\\{{/}}; x=${{x//\\}}/}}; a+=("$x"); done\n'
                    'exec /bin/sh "${{a[@]}}"\n'.format(log))
        os.chmod(launcher, 0o755)
        real = LC.Runner.start_argv
        starts = []

        def forced(runner, cmd, own, signalled=False):    # the Windows rule, in start_argv only
            with mock.patch.object(LC, "WINDOWS", True):
                out = real(runner, cmd, own, signalled)
            starts.append(out)
            return out

        def bypass(runner, cmd, own, signalled=False):
            _argv, path = forced(runner, cmd, own, signalled)
            return cmd, path
        # the stand-in launcher logs its words outside the step's work folder (this test reads
        # them), which the OS write sandbox would refuse: the steps start outside it here, held
        # by the home rule's checks alone, as on Windows
        import isolate
        nosb = mock.patch.object(isolate, "helper_in_sandbox", return_value=False)
        nosb.start()
        self.addCleanup(nosb.stop)
        with mock.patch.object(LC.Runner, "start_argv", forced):
            code, out = run(self.root, only="^argv-non-ascii$", shell=launcher)
        self.assertEqual(code, 0, out)
        self.assertLines(out, r"^PASS argv-non-ascii ")
        filed = [a for a, path in starts if path]
        self.assertTrue(filed, "argv-non-ascii's words go through the file")
        for a in filed:
            self.assertEqual(a[0], launcher)
            self.assertTrue(a[1].endswith("/msys-argv.sh"), a)
        with mock.patch.object(LC.Runner, "start_argv", bypass):
            code, out = run(self.root, only="^argv-non-ascii$", shell=launcher)
        self.assertEqual(code, 1, out)
        self.assertLines(out, r"^FAIL argv-non-ascii ")
        with open(log, encoding="utf-8", errors="replace") as f:
            self.assertIn('q"uote', f.read(), "the bypass run met the mangling launcher")


@unittest.skipIf(LC.WINDOWS, "the sh stub")
class Stub(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="test-stub-")
        for role in ("stub", "perl", "node"):
            shutil.copy2(os.path.join(REPO, *LC.STUB.split("/")), os.path.join(self.d, role))

    def tearDown(self):
        shutil.rmtree(self.d, ignore_errors=True)

    def sh(self, role, *args, stdin=b"", **env):
        e = {"PATH": LC.BASEPATH, "HOME": os.path.join(self.d, "home")}   # never the real HOME (no HOME: the account's)
        e.update(env)
        return subprocess.run(["/bin/sh", os.path.join(self.d, role)] + list(args), input=stdin, capture_output=True, env=e, timeout=30)

    def test_roles(self):
        r = self.sh("stub", "hook", "Stop", stdin=b"{}", STORE_PLUGIN_ROOT="/r", STORE_NATIVE_FALLBACK="no-binary")
        self.assertEqual(r.stdout, b"stub hook Stop root=/r fallback=no-binary\nstdin={}\n")
        self.assertEqual(self.sh("perl", "-e", "exit($] < 5.028 ? 1 : 0)").returncode, 0)
        r = self.sh("perl", "-e", "END { $? = 0 } do $x;", "/r/helper/main.pl", "hook", "Stop", stdin=b"{}")
        self.assertEqual(r.stdout, b"perl /r/helper/main.pl hook Stop fallback=\nstdin={}\n")
        self.assertEqual(self.sh("node", "--version", STUB_NODE_VERSION="v9.1").stdout, b"v9.1\n")
        self.assertEqual(len(self.sh("node", "--version", STUB_NODE_VERSION="v9.1 flood:70000").stdout), 70005)
        r = self.sh("node", "--version", STUB_NODE_VERSION="exit:4")
        self.assertEqual((r.returncode, r.stdout), (4, b""))
        self.assertEqual(self.sh("node", "/s.js", "ident").stdout, b"node /s.js\nstub ident root= fallback=\n")

    def test_perl_old(self):
        self.assertEqual(self.sh("perl", "-e", "exit($] < 5.028 ? 1 : 0)", STUB_PERL_OLD="1").returncode, 1)
        self.assertEqual(self.sh("perl", "-e", "exit($] < 5.028 ? 1 : 0)", STUB_PERL_OLD="0").returncode, 0)
        # only PERL-1's exact check is answered; another threshold is a wrong check (exit 2)
        for code in ("exit($] < 5.010 ? 1 : 0)", "exit($] < 5.028 ? 1 : 0);", "print $]"):
            r = self.sh("perl", "-e", code)
            self.assertEqual((r.returncode, r.stdout), (2, b""), code)

    def test_ignore_term(self):
        # SPEC.md §11: ignore-term outlives TERM (same pid), and KILL ends it
        p = subprocess.Popen(["/bin/sh", os.path.join(self.d, "stub"), "ident"], stdout=subprocess.DEVNULL,
                             env={"PATH": LC.BASEPATH, "HOME": os.path.join(self.d, "home"), "STUB_DO": "ignore-term"},
                             start_new_session=True)
        try:
            time.sleep(0.3)
            p.terminate()
            with self.assertRaises(subprocess.TimeoutExpired):
                p.wait(timeout=0.5)
        finally:
            p.kill()
            p.wait(timeout=30)
        self.assertEqual(p.returncode, -9)

    def test_ready_and_waiting(self):
        # SPEC.md §11: slow-child prints `ready`, wait-signals `waiting`, on stdout before they wait
        for word, line in (("slow-child", b"ready\n"), ("wait-signals", b"waiting\n")):
            p = subprocess.Popen(["/bin/sh", os.path.join(self.d, "stub"), "ident"], stdout=subprocess.PIPE,
                                 env={"PATH": LC.BASEPATH, "HOME": os.path.join(self.d, "home"), "STUB_DO": word},
                                 start_new_session=True)
            try:
                self.assertEqual(p.stdout.readline(), b"stub ident root= fallback=\n")
                self.assertEqual(p.stdout.readline(), line)
            finally:
                os.killpg(p.pid, 9)
                p.wait(timeout=30)
                p.stdout.close()

    def test_words(self):
        a = os.path.join(self.d, "argv")
        i = os.path.join(self.d, "in")
        r = self.sh("perl", "/m.pl", "x", "", "\u00e9 y", stdin=b"\x00\xff",
                    STUB_DO="argv:{} stdin:{} env:A,B stderr exit:7".format(a, i), A="1")
        self.assertEqual(r.returncode, 7)
        self.assertEqual(r.stdout, b"perl /m.pl x  \xc3\xa9 y fallback=\nenv A=1\nenv B unset\n")
        self.assertEqual(r.stderr, b"stub stderr line\n")
        self.assertEqual(LC.slurp(a), b"x\x00\x00\xc3\xa9 y\x00")
        self.assertEqual(LC.slurp(i), b"\x00\xff")
        r = self.sh("stub", "hook", "Stop", stdin=b"\x00\xff", STUB_DO="stdin:" + i)
        self.assertEqual(r.stdout, b"stub hook Stop root= fallback=\n")
        self.assertEqual(LC.slurp(i), b"\x00\xff")


class BuildManifest(unittest.TestCase):
    """tools/build refuses a src/native/MANIFEST with a CR or with no final LF (SPEC.md MAN-1)."""

    def setUp(self):
        loader = importlib.machinery.SourceFileLoader("tools_build", os.path.join(REPO, "tools", "build"))
        spec = importlib.util.spec_from_loader("tools_build", loader)
        self.build = importlib.util.module_from_spec(spec)
        loader.exec_module(self.build)
        self.d = tempfile.mkdtemp(prefix="test-build-manifest-")
        os.makedirs(os.path.join(self.d, "src", "native"))
        self.build.REPO = self.d

    def tearDown(self):
        shutil.rmtree(self.d, ignore_errors=True)

    def manifest(self, raw):
        with open(os.path.join(self.d, "src", "native", "MANIFEST"), "wb") as f:
            f.write(raw)
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            try:
                return self.build.native_manifest(), err.getvalue()
            except SystemExit as e:
                return e.code, err.getvalue()

    def test_missing_is_none(self):
        self.assertIsNone(self.build.native_manifest())

    def test_lf_passes_unchanged(self):
        self.assertEqual(self.manifest(b"# m\n* exe stub\n"), ("# m\n* exe stub\n", ""))
        self.assertEqual(self.manifest(b""), ("", ""))

    def test_cr_and_unended_line_are_refused(self):
        code, err = self.manifest(b"* exe stub\r\n")
        self.assertEqual(code, 2)
        self.assertIn("has a CR", err)
        code, err = self.manifest(b"# m\n* exe stub")
        self.assertEqual(code, 2)
        self.assertIn("the last line has no LF", err)

    def windows_rows(self, text, flag=1):
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            try:
                with mock.patch.object(self.build, "routing", return_value=("", flag)), \
                        mock.patch.object(self.build.winswitch, "source_problems", return_value=[]):
                    self.build.check_windows(text, "{}")
                return None, err.getvalue()
            except SystemExit as e:
                return e.code, err.getvalue()

    def test_windows_rows_as_one_unit(self):
        # TGT-1: while windows_routed is 1 the manifest gives both Windows targets a
        # usable line; at 0 anything goes
        for ok in ("windows-amd64 exe a.exe\nwindows-arm64 exe b.exe\n", "* exe stub.exe\n",
                   "# c\n\n  windows-arm64\tinterp node 20 s.js\nwindows-amd64 exe a.exe extra\n",
                   "windows-amd64 exe a.exe\n* exe b.EXE\n", "* exe sub/x..y/a.exe\n",
                   "windows-amd64 exe sub\\a.exe\nwindows-arm64 interp node 20 lib/s.js\n"):
            self.assertEqual(self.windows_rows(ok), (None, ""), ok)
        for text, want in (("windows-amd64 exe a.exe\n", "no line for windows-arm64"),
                           ("windows-arm64 exe a.exe\nlinux-amd64 exe x\n", "no line for windows-amd64"),
                           ("#windows-arm64 exe b\nwindows-amd64 exe a.exe\n", "no line for windows-arm64"),
                           ("windows-amd64 exe a.exe\nwindows-arm64 exe\n* exe b.exe\n", "the line for windows-arm64 is not"),
                           ("windows-amd64 exe a.exe\nwindows-arm64 interp node 20\n", "the line for windows-arm64 is not"),
                           ("windows-amd64 exe a.exe\nwindows-arm64 dll b\n", "the line for windows-arm64 is not"),
                           # a file field that every entry refuses (MAN-4, MAN-2's .exe name)
                           ("windows-amd64 exe /abs/a.exe\nwindows-arm64 exe b.exe\n", "names /abs/a.exe: an absolute path"),
                           ("windows-amd64 exe a.exe\nwindows-arm64 exe ../b.exe\n", "names ../b.exe: a path with a `..` part"),
                           ("windows-amd64 exe C:\\x\\a.exe\nwindows-arm64 exe b.exe\n", "a path with a drive"),
                           ("windows-amd64 exe C:a.exe\nwindows-arm64 exe b.exe\n", "a path with a drive"),
                           ("windows-amd64 exe a.exe\nwindows-arm64 exe sub/../../b.exe\n", "a path with a `..` part"),
                           ("windows-amd64 exe a.exe\nwindows-arm64 exe sub\\..\\b.exe\n", "a path with a `..` part"),
                           ("windows-amd64 exe \\\\srv\\s\\a.exe\nwindows-arm64 exe b.exe\n", "an absolute path"),
                           ("* exe ..\n", "a path with a `..` part"),
                           ("windows-amd64 exe a.exe\nwindows-arm64 interp node 20 /s.js\n", "names /s.js: an absolute path"),
                           ("windows-amd64 exe a\nwindows-arm64 exe b.exe\n", "names a: a name that does not end in .exe"),
                           ("* exe stub\n", "a name that does not end in .exe")):
            code, err = self.windows_rows(text)
            self.assertEqual(code, 2, text)
            self.assertIn(want, err)
            self.assertEqual(self.windows_rows(text, 0), (None, ""))

    def test_the_build_runs_the_windows_rows_check(self):
        # plan() itself refuses the manifest, so dropping the call fails here
        self.build.REPO = REPO
        brand = json.loads(LC.read(REPO, "brand.json"))
        err = io.StringIO()
        on = mock.patch.object(self.build.winswitch, "source_problems", return_value=[])    # (test_winswitch's)
        on.start()
        self.addCleanup(on.stop)
        with mock.patch.object(self.build, "routing", return_value=("", 1)), \
                mock.patch.object(self.build, "native_manifest", return_value="windows-amd64 exe a.exe\n"), \
                contextlib.redirect_stderr(err):
            with self.assertRaises(SystemExit) as cm:
                self.build.plan(brand)
        self.assertEqual(cm.exception.code, 2)
        self.assertIn("no line for windows-arm64", err.getvalue())
        with mock.patch.object(self.build, "routing", return_value=("", 1)), \
                mock.patch.object(self.build, "native_manifest", return_value="* exe stub.exe\n"):
            gen, _docs = self.build.plan(brand)   # ({path: (text, mode)}, docs problems)
        self.assertEqual(gen["plugin/" + self.build.NATIVE_MANIFEST][0], "* exe stub.exe\n")


if __name__ == "__main__":
    unittest.main()
