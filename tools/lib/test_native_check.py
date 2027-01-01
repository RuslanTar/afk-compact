"""Tests of tools/check's native gate (X-native, helper port R0b) and tools/native-linux: the
lists and argvs X-native runs are pinned (NATIVE_LINE_GATES, NATIVE_CLIPPY_TARGETS, the
vectors-check runs), the ported vector files are the INDEX.tsv files of native/src/testcmd.rs
PORTED (whose unit test holds each to a registration), and a builtin that answers `not yet
ported` fails the ported run. So a merge that drops a REGISTRIES line, a clippy target or an
`--all-ported` fails a check.

The gate's own wiring cannot fail open either: tools/check's phases are run with their steps
recorded (the native phase runs X-gates, X-name, X-native and, with --linux, tools/native-linux;
phase0 and integration run X-native unless --no-native), tools/native-linux's container script
runs on this machine against a fake checkout (each part's failure, one at a time, gives RC=1 and
exit 1), and its verdict (one(), main()) is checked with Docker stood in for. tools/check's run()
is checked on its own (any exit but 0 fails), and so are tools/native-console-check's lines and
tools/native-test-check's verdicts (a fake helper that answers wrong, answers nothing useful or
exits 70 fails it; a NOT RUN line its variant does not allow fails it).

The home rule (tools/lib/isolate.py) holds r0b's starts too (HomeRule): every start an X-tools
probe makes in a planted copy gets iso_env(), X-native's helper-starting steps get it, and the
native tools start the helper and stand-ins only under their own isolate.env."""
import ast, contextlib, importlib.machinery, importlib.util, io, json, os, re, shutil, stat, subprocess, sys, tempfile, unittest
from unittest import mock

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
VC_TOOL = os.path.join(REPO, "tools", "vectors-check")


def load(name, path):
    loader = importlib.machinery.SourceFileLoader(name, path)
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader(name, loader))
    loader.exec_module(mod)
    return mod


CHK = load("tools_check_native", os.path.join(REPO, "tools", "check"))
NL = load("tools_native_linux", os.path.join(REPO, "tools", "native-linux"))
NB = load("tools_native_build", os.path.join(REPO, "tools", "native-build"))
NCC = load("tools_native_console_check", os.path.join(REPO, "tools", "native-console-check"))
NTC = load("tools_native_test_check", os.path.join(REPO, "tools", "native-test-check"))
VC = load("tools_vectors_check", VC_TOOL)
import isolate  # noqa: E402  (tools/lib, on sys.path once tools/check is loaded)

PLANTED = {"CLAUDE_CONFIG_DIR": "/nonexistent-config", "ANTHROPIC_API_KEY": "planted", "CLAUDE_CODE_X": "planted"}


def assert_iso(test, env, base):
    """env is isolate.env's over base: HOME, USERPROFILE and XDG_CONFIG_HOME in base, no CLAUDE_*
    or ANTHROPIC_* name, the stub claude first on PATH, and nothing isolate.problems refuses."""
    test.assertIsNotNone(env, "the inherited environment (env=None)")
    for k in ("HOME", "USERPROFILE", "XDG_CONFIG_HOME"):
        test.assertEqual(os.path.commonpath([os.path.realpath(env[k]), os.path.realpath(base)]),
                         os.path.realpath(base), k)
    test.assertEqual([k for k in env if k.upper().startswith(("CLAUDE", "ANTHROPIC"))], [])
    test.assertEqual(env["PATH"].split(os.pathsep)[0], isolate.stub_dir(base))
    test.assertEqual(isolate.problems(env, [base]), [])


def bare_starts(path, func=None):
    """The subprocess.run/Popen calls in a tool's source (in function func only, if given) that
    pass no env=, as the source text of their argv."""
    with open(path, encoding="utf-8") as f:
        tree = ast.parse(f.read())
    if func:
        tree = next(n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == func)
    out = []
    for n in ast.walk(tree):
        if (isinstance(n, ast.Call) and isinstance(n.func, ast.Attribute) and n.func.attr in ("run", "Popen")
                and isinstance(n.func.value, ast.Name) and n.func.value.id == "subprocess"
                and not any(k.arg == "env" for k in n.keywords)):
            out.append(ast.unparse(n.args[0]) if n.args else "?")
    return out


def ported():
    """native/src/testcmd.rs PORTED, read from the source."""
    with open(os.path.join(REPO, "native", "src", "testcmd.rs"), encoding="utf-8") as f:
        src = f.read()
    m = re.search(r"pub const PORTED: &\[&str\] = &\[(.*?)\];", src, re.S)
    if not m:
        raise AssertionError("native/src/testcmd.rs has no PORTED list")
    return re.findall(r'"([a-z0-9_]+)"', m.group(1))


def twin_files():
    """INDEX.tsv's files with a native twin: {file stem: builtin}; a spec file's builtin is its stem."""
    out = {}
    for row in VC.read_index(VC.VECTORS):
        if row["twin"] == "yes":
            stem = row["file"][:-len(".jsonl")]
            out[stem] = stem if row["builtin"] == "-" else row["builtin"]
    return out


class NativeGate(unittest.TestCase):
    def test_line_gates(self):
        """gates.md "R0b: the gates to re-create" items 2-4 and 6, over native/"""
        self.assertEqual(CHK.NATIVE_LINE_GATES, ("names", "user-path", "attribution", "launcher", "export-schema"))

    def test_clippy_targets_are_the_six(self):
        """the host (None) and the five other targets of tools/native-build"""
        self.assertEqual(CHK.NATIVE_CLIPPY_TARGETS,
                         (None, "x86_64-apple-darwin", "aarch64-unknown-linux-musl", "x86_64-unknown-linux-musl",
                          "x86_64-pc-windows-gnu", "aarch64-pc-windows-gnullvm"))
        shipped = {t[1] for t in NB.TARGETS}
        self.assertEqual(set(CHK.NATIVE_CLIPPY_TARGETS[1:]) | {"aarch64-apple-darwin"}, shipped)

    def test_one_pinned_toolchain(self):
        """native/rust-toolchain.toml, tools/install-rust-toolchain and tools/rust-env name one
        Rust version, and the install the toml's targets and components"""
        def text(*parts):
            with open(os.path.join(REPO, *parts), encoding="utf-8") as f:
                return f.read()

        toml, inst = text("native", "rust-toolchain.toml"), text("tools", "install-rust-toolchain")
        channel = re.search(r'(?m)^channel = "([^"]+)"$', toml).group(1)
        for src in (inst, text("tools", "rust-env")):
            self.assertEqual(re.search(r"(?m)^RUST_VERSION=(.*)$", src).group(1), channel)
        for key in ("targets", "components"):
            want = re.findall(r'"([^"]+)"', re.search(r"(?ms)^" + key + r" = \[(.*?)\]", toml).group(1))
            self.assertEqual(re.search(r'(?m)^' + key.upper() + r'="([^"]*)"$', inst).group(1).split(), want)

    def test_the_ported_commands_are_one_list(self):
        """native/src/corelib/cmd/mod.rs PORTED (a unit test there holds it to the commands with a
        RUN) and tests/helper/run.pl @NATIVE_SLICE are one list, sorted; it holds slice A of
        tools/lib/scenarios.py SLICES and names no command the slices lack"""
        import scenarios
        with open(os.path.join(REPO, "native", "src", "corelib", "cmd", "mod.rs"), encoding="utf-8") as f:
            m = re.search(r"pub const PORTED: &\[&str\] = &\[(.*?)\];", f.read(), re.S)
        have = re.findall(r'"([a-z-]+)"', m.group(1))
        self.assertEqual(have, sorted(set(have)))
        self.assertLessEqual(set(next(subs for _, sl, subs in scenarios.SLICES if sl == "A")), set(have))
        self.assertLessEqual(set(have), scenarios.SUBCOMMANDS)
        with open(os.path.join(REPO, "tests", "helper", "run.pl"), encoding="utf-8") as f:
            m = re.search(r"(?m)^our @NATIVE_SLICE = qw\(([^)]*)\);$", f.read())
        self.assertEqual(m.group(1).split(), have)

    def test_only_ported_commands_are_routed(self):
        """src/native/routing.json sends no command to the native helper that has no RUN there"""
        import json
        with open(os.path.join(REPO, "src", "native", "routing.json"), encoding="utf-8") as f:
            subs = [r.split("+")[0] for r in json.load(f)["native"]]
        with open(os.path.join(REPO, "native", "src", "corelib", "cmd", "mod.rs"), encoding="utf-8") as f:
            m = re.search(r"pub const PORTED: &\[&str\] = &\[(.*?)\];", f.read(), re.S)
        self.assertEqual(sorted(set(subs) - set(re.findall(r'"([a-z-]+)"', m.group(1)))), [])

    def test_ported_files_are_testcmd_ported(self):
        p = ported()
        self.assertEqual(len(p), len(set(p)))
        self.assertIn("regex_spans", p)
        twins = twin_files()
        want = sorted(stem for stem, b in twins.items() if b in p)
        self.assertEqual(sorted(CHK.NATIVE_PORTED_VECTORS), want)
        self.assertEqual(sorted(CHK.NATIVE_PORTED_VECTORS + CHK.NATIVE_PENDING_VECTORS), sorted(twins))
        self.assertFalse(set(CHK.NATIVE_PORTED_VECTORS) & set(CHK.NATIVE_PENDING_VECTORS))

    def test_vector_argvs(self):
        vc = os.path.join(REPO, "tools", "vectors-check")
        self.assertEqual(CHK.native_vector_argvs("cmd=S"), [
            ("vectors-check --all-ported",
             [vc, "--helper", "cmd=S", "--all-ported", "--file", "json_roundtrip", "--file", "jsonc_bytes",
              "--file", "sha_vectors", "--file", "stamp_spec", "--file", "secret_corpus", "--file", "bd2_pins",
              "--file", "w_proc_1", "--file", "w_path_1", "--file", "w_fs_5", "--file", "w_path_3",
              "--file", "w_proc_4", "--file", "w_proc_2", "--file", "w_root_check", "--file", "assemble_goldens",
              "--file", "detect_tsv", "--file", "repo_check", "--file", "handoff_turn_api", "--file", "w_fs_2"]),
            ("vectors-check (not yet ported)",
             [vc, "--helper", "cmd=S", "--file", "settings_prod", "--file", "roots_guard",
              "--file", "w_enc_paths"]),
            ("vectors-check --regex-spans --all-ported", [vc, "--helper", "cmd=S", "--regex-spans", "--all-ported"]),
        ])

    def setUp(self):
        # a target folder of the test's own (cargo metadata is not asked); run() is recorded, so
        # the guard's cleans are recorded too and nothing is cleaned
        self.target = tempfile.mkdtemp(prefix="x-native-target-")
        self.addCleanup(shutil.rmtree, self.target)
        p = mock.patch.object(CHK, "native_target_dir", lambda native, environ=None: self.target)
        p.start()
        self.addCleanup(p.stop)

    def test_x_native_runs(self):
        """x_native's commands, in order, with run() recorded instead of run"""
        seen, envs = [], {}
        real = CHK.run

        def rec(argv, label, cwd=CHK.REPO, capture=False, env=None):
            seen.append((label, list(argv), cwd))
            envs[label] = env

        CHK.run = rec
        sentinel = lambda store, label="X-native tzdb-host sentinel": seen.append((label, [store], CHK.REPO))
        try:
            with mock.patch.object(CHK, "native_tzdb_sentinel", sentinel), contextlib.redirect_stdout(io.StringIO()):
                CHK.x_native()
        finally:
            CHK.run = real
        native = os.path.join(REPO, "native")
        env = os.path.join(REPO, "tools", "rust-env")
        want = [("X-native fmt", [env, "cargo", "fmt", "--check"], native)]
        for t in CHK.NATIVE_CLIPPY_TARGETS:
            want.append(("X-native clean " + (t or "host"),
                         [env, "cargo", "clean", "--locked", "-p", "store"] + (["--target", t] if t else []), native))
        for t in CHK.NATIVE_CLIPPY_TARGETS:
            want.append(("X-native clippy " + (t or "host"),
                         [env, "cargo", "clippy", "--locked", "--all-targets"] + (["--target", t] if t else [])
                         + ["--", "-D", "warnings"], native))
        want.append(("X-native cargo test", [env, "cargo", "test", "--locked"], native))
        want.append(("X-native native-netgate", [os.path.join(REPO, "tools", "native-netgate")], CHK.REPO))
        rel = [x for x in seen if x[0] == "X-native release stage gate"]
        self.assertEqual(len(rel), 1)
        out = rel[0][1][-1]
        self.assertFalse(os.path.exists(out), "the release binary's temp folder is removed")
        want.append(("X-native release stage gate", [os.path.join(REPO, "tools", "native-build"), "--host",
                                                     "--target-dir", self.target, "--out", out], CHK.REPO))
        store = os.path.join(self.target, "debug", "store")
        for label, argv in CHK.native_vector_argvs("cmd=" + store):
            want.append(("X-native " + label, argv, CHK.REPO))
        want.append(("X-native native-console-check",
                     [os.path.join(REPO, "tools", "native-console-check"), "--helper", store], CHK.REPO))
        want.append(("X-native native-test-check",
                     [os.path.join(REPO, "tools", "native-test-check"), "--helper", store, "--no-vectors"], CHK.REPO))
        feat = ["--features", "tzdb-host"]
        want.append(("X-native tzdb-host clippy",
                     [env, "cargo", "clippy", "--locked", "--all-targets"] + feat + ["--", "-D", "warnings"], native))
        want.append(("X-native tzdb-host cargo test", [env, "cargo", "test", "--locked"] + feat, native))
        want.append(("X-native tzdb-host vectors-check --all-ported",
                     [os.path.join(REPO, "tools", "vectors-check"), "--helper", "cmd=" + store, "--all-ported",
                      "--file", "stamp_spec", "--file", "w_proc_1"], CHK.REPO))
        want.append(("X-native tzdb-host sentinel", [store], CHK.REPO))
        want.append(("X-native cargo build (default)", [env, "cargo", "build", "--locked"], native))
        self.assertEqual(seen, want)
        self.assertEqual(len(seen), 26)
        # the home rule: a step that starts the built helper gets the fake home (iso_env); the
        # cargo steps and native-netgate (cargo metadata) find the toolchain from this environment
        starts = {"X-native " + label for label, _ in CHK.native_vector_argvs("cmd=" + store)} | {
            "X-native native-console-check", "X-native native-test-check", "X-native tzdb-host vectors-check --all-ported"}
        for label, env in envs.items():
            with self.subTest(label):
                if label in starts:
                    assert_iso(self, env, CHK._ISO[0])
                else:
                    self.assertIsNone(env)

    def test_tzdb_vectors_are_ported_tz_files(self):
        """W-TIME's tzdb-host leg: its files are ported ones whose every line sets a tz, and the
        feature is native/Cargo.toml's."""
        self.assertTrue(set(CHK.NATIVE_TZDB_VECTORS) <= set(CHK.NATIVE_PORTED_VECTORS))
        for f in CHK.NATIVE_TZDB_VECTORS:
            with open(os.path.join(REPO, "tests", "vectors", f + ".jsonl"), encoding="utf-8") as fh:
                rows = [json.loads(ln) for ln in fh if ln.strip()]
            self.assertTrue(rows and all(isinstance(r["in"].get("tz"), str) for r in rows), f)
        with open(os.path.join(REPO, "native", "Cargo.toml"), encoding="utf-8") as fh:
            self.assertIn('\n{} = ["dep:jiff"]\n'.format(CHK.NATIVE_TZDB_FEATURE), fh.read())

    def test_tzdb_sentinel(self):
        """the sentinel passes on the tzdb-host build's answers and fails on a default build's
        (macOS's today's offset for Almaty, Linux's UTC for asia/tokyo), a wrong exit or a
        malformed line; a stub store answers the lines as told"""
        jiff = [w for _, w in CHK.NATIVE_TZDB_SENTINEL]
        self.assertEqual([x["tz"] for x, _ in CHK.NATIVE_TZDB_SENTINEL], ["Asia/Almaty", "asia/tokyo"])
        with tempfile.TemporaryDirectory() as tmp:
            stub = os.path.join(tmp, "store")
            with open(stub, "w") as f:
                f.write("#!" + sys.executable + "\nimport json, os, sys\nassert sys.argv[1:3] == ['__test', 'timefmt']\n"
                        "assert os.environ.get('STORE_TEST_MODE') == '1'\nassert 'CLAUDE_CONFIG_DIR' not in os.environ\nans = json.loads(os.environ['STUB_ANS'])\n"
                        "for line in sys.stdin:\n    d = json.loads(line)\n"
                        "    print(ans['raw'] if 'raw' in ans else json.dumps({'id': d['id'], 'out': {'v': ans['v'][int(d['id'])]}}))\n"
                        "sys.exit(ans.get('rc', 0))\n")
            os.chmod(stub, 0o755)
            cases = [({"v": jiff}, True),
                     ({"v": ["2023-06-01 06:00 +0500", jiff[1]]}, False),
                     ({"v": [jiff[0], "2023-06-01 00:00 +0000"]}, False),
                     ({"v": jiff, "rc": 1}, False),
                     ({"raw": "not json"}, False)]
            for ans, ok in cases:
                with self.subTest(ans), mock.patch.dict(os.environ, {"STUB_ANS": json.dumps(ans),
                                                                     "CLAUDE_CONFIG_DIR": "/nonexistent-config"}), \
                        contextlib.redirect_stdout(io.StringIO()):
                    if ok:
                        CHK.native_tzdb_sentinel(stub)
                    else:
                        with self.assertRaises(CHK.Fail):
                            CHK.native_tzdb_sentinel(stub)

    def test_x_native_fails_at_each_step(self):
        """a step of x_native that fails (run raises Fail) fails x_native, and no later step runs"""
        labels = []
        real = CHK.run
        CHK.run = lambda argv, label, cwd=CHK.REPO, capture=False, env=None: labels.append(label)
        through = lambda store, label="X-native tzdb-host sentinel": CHK.run([store], label)
        try:
            with mock.patch.object(CHK, "native_tzdb_sentinel", through), contextlib.redirect_stdout(io.StringIO()):
                CHK.x_native()
        finally:
            CHK.run = real
        self.assertEqual(len(labels), len(set(labels)))
        self.assertIn("X-native clean host", labels)
        self.assertIn("X-native tzdb-host sentinel", labels)
        for at, bad in enumerate(labels):
            seen = []

            def rec(argv, label, cwd=CHK.REPO, capture=False, env=None):
                seen.append(label)
                if label == bad:
                    raise CHK.Fail("planted at " + label)

            CHK.run = rec
            try:
                with self.assertRaises(CHK.Fail, msg=bad) as e, mock.patch.object(CHK, "native_tzdb_sentinel", through), \
                        contextlib.redirect_stdout(io.StringIO()):
                    CHK.x_native()
            finally:
                CHK.run = real
            self.assertEqual(str(e.exception), "planted at " + bad)
            self.assertEqual(seen, labels[:at + 1], bad)


class HomeRule(unittest.TestCase):
    """The home rule (tools/lib/isolate.py) over r0b's starts: every start X-tools makes in a
    planted copy (tools/check probes(), r0b's native-lines probe too) gets iso_env(), and the
    native tools start the helper or a stand-in only under their own isolate.env (iso_env); a
    start without env= is one of the listed system tools (ps, tasklist, hostname, a Python that
    only runs `pass`)."""

    SYSTEM = {"native-console-check": ["['ps', '-o', 'stat=', '-p', str(pid)]"],
              "native-test-check": ["['ps', '-o', 'stat=', '-p', str(pid)]", "[sys.executable, '-c', 'pass']",
                                    "['tasklist', '/fo', 'csv', '/nh']", "['hostname']"],
              "vectors-check": []}

    # probes that run the copy's tools/check in this process, with every step stubbed: they
    # start nothing (canary-release-strict: the release path's C8 opt-in refusals)
    IN_PROCESS = {"canary-release-strict"}

    def test_every_probe_start_gets_the_fake_home(self):
        """each probe run through probe_run with subprocess.run recorded (nothing starts; an empty
        answer, and the files a planted copy has are missing, so a probe may stop early): each
        makes a start (but the IN_PROCESS ones) and every start has iso_env(), or iso_env(name),
        whose HOME is a home of its own in the same fake folder; and in probes()'s source every
        subprocess.run passes one of those, the ones a recorded run does not reach too"""
        seen = []

        def rec(argv, *a, **k):
            seen.append((argv, k.get("env")))
            return subprocess.CompletedProcess(argv, 0, "", "")

        name = CHK.brand()["name"]
        with tempfile.TemporaryDirectory(prefix="probe-env-") as tmp:
            d = os.path.join(tmp, "copy")
            os.makedirs(os.path.join(d, "plugin", "assets"))
            # the canary baseline, which canary-noc8-refusals reads before its first start
            shutil.copyfile(os.path.join(REPO, "plugin", "assets", "canary-baseline.json"),
                            os.path.join(d, "plugin", "assets", "canary-baseline.json"))
            with mock.patch.object(CHK.subprocess, "run", rec), contextlib.redirect_stdout(io.StringIO()):
                plist = CHK.probes(name)
                self.assertIn("native-lines", [p[0] for p in plist])
                for pid, _, argv, _, _, _ in plist:
                    n = len(seen)
                    try:
                        CHK.probe_run(argv, d)
                    except (OSError, ValueError, KeyError, CHK.Fail):
                        pass
                    with self.subTest(pid):
                        if pid in self.IN_PROCESS:
                            self.assertEqual(len(seen), n, "an in-process probe started a process")
                        else:
                            self.assertGreater(len(seen), n, "no start recorded")
                        for a, env in seen[n:]:
                            assert_iso(self, env, CHK._ISO[0])
        self.assertEqual(bare_starts(os.path.join(REPO, "tools", "check"), "probes"), [])
        with open(os.path.join(REPO, "tools", "check"), encoding="utf-8") as f:
            probes = next(n for n in ast.parse(f.read()).body if isinstance(n, ast.FunctionDef) and n.name == "probes")
        envs = [ast.unparse(k.value) for n in ast.walk(probes) if isinstance(n, ast.Call)
                for k in n.keywords if k.arg == "env"]
        self.assertTrue(envs)
        self.assertIn("iso_env()", envs)
        self.assertEqual([e for e in sorted(set(envs)) if not re.fullmatch(r"iso_env\((?:'[a-z0-9-]+')?\)", e)], [])
        self.assertEqual(os.path.dirname(os.path.dirname(CHK.iso_env("probe-test")["HOME"])), CHK._ISO[0])

    def test_the_native_tools_start_children_under_the_fake_home(self):
        for tool, mod in (("vectors-check", VC), ("native-console-check", NCC), ("native-test-check", NTC)):
            path = os.path.join(REPO, "tools", tool)
            with self.subTest(tool):
                with mock.patch.dict(os.environ, PLANTED):
                    env = mod.iso_env()
                assert_iso(self, env, mod._ISO[0])
                self.assertEqual(env["STORE_TEST_MODE"], "1")
                self.assertEqual(bare_starts(path), self.SYSTEM[tool])
                with open(path, encoding="utf-8") as f:
                    self.assertIsNone(re.search(r"dict\(os\.environ|os\.environ\.(items|copy)\(", f.read()))
        with mock.patch.dict(os.environ, PLANTED):
            self.assertNotIn("CLAUDE_CONFIG_DIR", NTC.env())
            self.assertEqual(NTC.env()["STORE_TEST_MODE"], "1")


class SharedTarget(unittest.TestCase):
    """tools/check's shared-target guard (native_target_guard): cargo's freshness of the crate's
    own units does not depend on the checkout, and a build by hand from another checkout leaves
    no mark, so every target is cleaned (`cargo clean -p store`) before any build, every run.
    Run with run() recorded."""

    def guard(self, targets=CHK.NATIVE_CLIPPY_TARGETS, fail_at=None, seen=None):
        seen = [] if seen is None else seen

        def rec(argv, label, cwd=CHK.REPO, capture=False, env=None):
            seen.append((label, list(argv), cwd))
            if label == fail_at:
                raise CHK.Fail("planted at " + label)

        with mock.patch.object(CHK, "run", rec), contextlib.redirect_stdout(io.StringIO()):
            CHK.native_target_guard(targets, "X-native")
        return seen

    def clean(self, t):
        return ("X-native clean " + (t or "host"),
                [os.path.join(REPO, "tools", "rust-env"), "cargo", "clean", "--locked", "-p", "store"]
                + (["--target", t] if t else []), os.path.join(REPO, "native"))

    def test_every_target_is_cleaned_every_run(self):
        """no state decides it: a second run cleans every target again, and a guard for some
        targets (tools/native-linux's) cleans exactly those"""
        for _ in range(2):
            self.assertEqual(self.guard(), [self.clean(t) for t in CHK.NATIVE_CLIPPY_TARGETS])
        self.assertEqual(self.guard(["x86_64-unknown-linux-musl"]), [self.clean("x86_64-unknown-linux-musl")])

    def test_a_failed_clean_stops_the_run(self):
        """a clean that fails raises Fail and no later target is cleaned (and x_native builds
        nothing after it: test_x_native_fails_at_each_step plants a failure at each clean too)"""
        seen = []
        with self.assertRaises(CHK.Fail):
            self.guard(fail_at="X-native clean x86_64-apple-darwin", seen=seen)
        self.assertEqual(seen, [self.clean(None), self.clean("x86_64-apple-darwin")])

    def test_x_native_cleans_after_fmt_and_before_the_first_clippy(self):
        seen = []
        with mock.patch.object(CHK, "run", lambda argv, label, cwd=CHK.REPO, capture=False, env=None: seen.append(label)), \
                mock.patch.object(CHK, "native_target_dir", lambda native, environ=None: "/nowhere"), \
                mock.patch.object(CHK, "native_tzdb_sentinel", lambda store, label="": seen.append(label)), \
                contextlib.redirect_stdout(io.StringIO()):
            CHK.x_native()
        n = len(CHK.NATIVE_CLIPPY_TARGETS)
        self.assertEqual(seen[:2 + n], ["X-native fmt"] + [self.clean(t)[0] for t in CHK.NATIVE_CLIPPY_TARGETS]
                         + ["X-native clippy host"])

    def test_native_linux_guard_is_a_setup_error(self):
        """tools/native-linux's guard: the musl target's clean, and a failed one exits 2"""
        seen = []
        with mock.patch.object(CHK, "run", lambda argv, label, cwd=CHK.REPO, capture=False, env=None: seen.append(label)), \
                mock.patch.object(NL, "load_check", lambda: CHK), contextlib.redirect_stdout(io.StringIO()):
            NL.guard("aarch64-unknown-linux-musl")
        self.assertEqual(seen, ["native-linux clean aarch64-unknown-linux-musl"])

        def bad(argv, label, cwd=CHK.REPO, capture=False):
            raise CHK.Fail(label + ": exit 101")

        with mock.patch.object(CHK, "run", bad), mock.patch.object(NL, "load_check", lambda: CHK), \
                contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()) as err:
            with self.assertRaises(SystemExit) as e:
                NL.guard("aarch64-unknown-linux-musl")
        self.assertEqual(e.exception.code, 2)
        self.assertIn("native-linux clean aarch64-unknown-linux-musl: exit 101", err.getvalue())


class TargetDir(unittest.TestCase):
    """native_target_dir: cargo's own answer (`cargo metadata`'s target_directory), links
    resolved, through a fake rust-env here and the real one when the port toolchain is there."""

    def fake(self, body):
        d = tempfile.mkdtemp(prefix="x-native-dir-")
        self.addCleanup(shutil.rmtree, d)
        p = os.path.join(d, "rust-env")
        with open(p, "w") as f:
            f.write("#!/bin/sh\n" + body + "\n")
        os.chmod(p, 0o755)
        return d, p

    def test_cargo_s_answer_with_links_resolved(self):
        d, env = self.fake('[ "$*" = "cargo metadata --format-version 1 --no-deps --locked --offline" ] || exit 9\n'
                           'printf \'{"packages":[],"target_directory":"%s"}\' "$T"')
        shared = os.path.join(d, "shared")
        os.makedirs(shared)
        os.symlink(shared, os.path.join(d, "link"))
        e = dict(os.environ, T=os.path.join(d, "link"))
        self.assertEqual(CHK.native_target_dir(d, e, rust_env=env), os.path.realpath(shared))

    def test_a_failed_or_empty_answer_fails(self):
        for body in ("echo boom >&2; exit 101", "echo not json", "echo '{}'", "echo '{\"target_directory\": 3}'",
                     "echo '{\"target_directory\": \"\"}'", "echo '[]'"):
            with self.subTest(body):
                d, env = self.fake(body)
                with self.assertRaises(CHK.Fail):
                    CHK.native_target_dir(d, rust_env=env)

    def test_real_cargo_reads_every_setting(self):
        """with the port toolchain: native/target by default, else CARGO_TARGET_DIR, and
        CARGO_BUILD_TARGET_DIR, which a copy of the lookup that read CARGO_TARGET_DIR alone missed"""
        rust_env = os.path.join(REPO, "tools", "rust-env")
        native = os.path.join(REPO, "native")
        base = {k: v for k, v in os.environ.items() if k not in ("CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR")}
        probe = subprocess.run([rust_env, "cargo", "--version"], cwd=native, env=base, capture_output=True)
        if probe.returncode != 0:
            self.skipTest("the port toolchain is not here (tools/rust-env exit {})".format(probe.returncode))
        self.assertEqual(CHK.native_target_dir(native, base), os.path.realpath(os.path.join(native, "target")))
        tmp = tempfile.mkdtemp(prefix="x-native-dir-")
        self.addCleanup(shutil.rmtree, tmp)
        for key in ("CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR"):
            with self.subTest(key):
                self.assertEqual(CHK.native_target_dir(native, dict(base, **{key: tmp})), os.path.realpath(tmp))


class RunHelper(unittest.TestCase):
    """tools/check's run(), which every step of X-native and X-native-linux goes through: any
    exit but 0 raises Fail (tools/native-linux's setup errors exit 2), with capture or not."""

    def call(self, code, capture):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            return CHK.run([sys.executable, "-c", "raise SystemExit({})".format(code)], "L", capture=capture)

    def test_run(self):
        for capture in (False, True):
            for code in (1, 2, 70):
                with self.assertRaises(CHK.Fail, msg=(code, capture)) as e:
                    self.call(code, capture)
                self.assertEqual(str(e.exception), "L: exit {}".format(code))
            self.assertEqual(self.call(0, capture).returncode, 0)

    @unittest.skipIf(os.name == "nt", "a death by a unix signal")
    def test_a_step_killed_by_a_signal_fails(self):
        """a negative return code (the step died by a signal) is not 0 either"""
        kill = "import os, signal; os.kill(os.getpid(), signal.SIGTERM)"
        for capture in (False, True):
            with self.assertRaises(CHK.Fail, msg=capture) as e:
                with contextlib.redirect_stdout(io.StringIO()):
                    CHK.run([sys.executable, "-c", kill], "L", capture=capture)
            self.assertEqual(str(e.exception), "L: exit -15")

    def test_native_linux_runs_the_same_vectors(self):
        script = NL.container_script("x86_64-unknown-linux-musl", ["/r/native/target/t/debug/deps/lock-0"], root="/r")
        for label, argv in CHK.native_vector_argvs("cmd=/r/native/target/x86_64-unknown-linux-musl/debug/store", root="/r"):
            self.assertIn("python3 -I " + " ".join(argv), script, label)
        self.assertIn("/r/native/target/t/debug/deps/lock-0 > /tmp/ct/out.txt", script)
        self.assertIn("python3 -I /r/tools/native-console-check --helper "
                      "/r/native/target/x86_64-unknown-linux-musl/debug/store > /tmp/ct/out.txt", script)
        self.assertIn("python3 -I /r/tools/native-test-check --helper "
                      "/r/native/target/x86_64-unknown-linux-musl/debug/store --no-vectors > /tmp/ct/out.txt", script)
        self.assertIn("tools/helper-replay --scenarios tests/scenarios/lock-*.json", script)
        self.assertEqual([t[0] for t in NL.TARGETS], ["aarch64-unknown-linux-musl", "x86_64-unknown-linux-musl"])
        # the bin's unit tests, two integration tests, a non-test bin, a test artifact with no
        # executable (a lib's rlib) and a repeat: every test executable comes back, in order
        msgs = "\n".join([
            '{"reason":"compiler-artifact","profile":{"test":true},"executable":"/t/deps/store-1"}',
            '{"reason":"compiler-artifact","profile":{"test":false},"executable":"/t/store"}',
            '{"reason":"compiler-artifact","profile":{"test":true},"executable":"/t/deps/lock-2"}',
            '{"reason":"compiler-artifact","profile":{"test":true},"executable":null}',
            '{"reason":"compiler-artifact","profile":{"test":true},"executable":"/t/deps/guard-3"}',
            '{"reason":"compiler-artifact","profile":{"test":true},"executable":"/t/deps/lock-2"}',
            '{"reason":"build-finished","success":true}', "not json"])
        self.assertEqual(NL.test_executables(msgs), ["/t/deps/store-1", "/t/deps/lock-2", "/t/deps/guard-3"])

    def test_expected_test_binaries(self):
        """one() needs a test binary for each of the crate's test targets, read from the files"""
        stems = NL.expected_test_stems()
        for s in ("store", "lock", "guard", "proc_run"):
            self.assertIn(s, stems)
        self.assertEqual(stems.count("store"), 1)     # src/main.rs, no src/lib.rs
        tmp = tempfile.mkdtemp(prefix="native-linux-stems-")
        try:
            for rel, text in [("Cargo.toml", '[package]\nname = "my-crate"\n\n[dependencies]\nname = "x"\n'),
                              ("src/lib.rs", ""), ("src/main.rs", ""), ("tests/b.rs", ""), ("tests/a.rs", ""),
                              ("tests/README", "")]:
                os.makedirs(os.path.dirname(os.path.join(tmp, rel)), exist_ok=True)
                with open(os.path.join(tmp, rel), "w") as f:
                    f.write(text)
            self.assertEqual(NL.expected_test_stems(tmp), ["my_crate", "my_crate", "a", "b"])
            full = ["/t/my_crate-1", "/t/my_crate-2.exe", "/t/a-3", "/t/b-4"]
            self.assertEqual(NL.missing_test_binaries(full, tmp), [])
            self.assertEqual(NL.missing_test_binaries(full[:1], tmp), ["my_crate", "a", "b"])
            self.assertEqual(NL.missing_test_binaries(full[1:], tmp), ["my_crate"])
            self.assertEqual(NL.missing_test_binaries(full[2:], tmp), ["my_crate", "my_crate"])
        finally:
            shutil.rmtree(tmp)


# A stand-in helper: answers every line `not yet ported` (a builtin dropped from REGISTRIES).
NOT_PORTED = r'''
import json, sys
args = sys.argv[1:]
if args == ["__test", "ping"]:
    print("ok"); sys.exit(0)
for line in sys.stdin:
    if line.strip():
        print(json.dumps({"id": json.loads(line)["id"], "error": "not yet ported: " + args[1]}))
sys.exit(1)
'''


class DroppedBuiltin(unittest.TestCase):
    """The review's probe: a helper whose builtins answer `not yet ported` passed the old
    argvs (NOT RUN, exit 0); the ported runs fail on it now, the pending run still does not."""

    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.mkdtemp(prefix="native-check-test-")
        cls.fake = os.path.join(cls.tmp, "fake.py")
        with open(cls.fake, "w") as f:
            f.write(NOT_PORTED)

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.tmp)

    def run_vc(self, argv):
        out = io.StringIO()
        rc = VC.main(argv[1:], out=out)
        return rc, out.getvalue()

    def test_not_ported_fails_the_ported_runs(self):
        runs = dict(CHK.native_vector_argvs("cmd={} -I {}".format(sys.executable, self.fake)))
        argv = runs["vectors-check --all-ported"]
        rc, out = self.run_vc(argv[:argv.index("--file") + 2])   # one file is enough: sha_vectors would do too
        self.assertEqual(rc, 1, out)
        self.assertRegex(out, r"vectors-check: FAIL")
        rc, out = self.run_vc(runs["vectors-check (not yet ported)"][:5])
        self.assertEqual(rc, 0, out)
        self.assertRegex(out, r"vectors-check: NOT RUN")
        rc, out = self.run_vc(runs["vectors-check --regex-spans --all-ported"] + ["--file", "time"])
        self.assertEqual(rc, 1, out)
        self.assertRegex(out, r"vectors-check --regex-spans: FAIL")


class CheckPhases(unittest.TestCase):
    """tools/check main() with each step recorded instead of run: the native gate's steps run,
    in order, and a failing step fails the phase."""

    def record(self, argv, fail=None):
        calls = []

        def stub(name):
            def f(*a, **k):
                calls.append((name,) + a + tuple(sorted(k.items())))
                label = a[1] if name == "run" and len(a) > 1 else name
                if fail and fail == label:
                    raise CHK.Fail("planted")
                return mock.Mock(stdout="")
            return f

        names = ["native_gates", "gates", "x_native", "run", "x_validate", "x_gen", "x_assemble",
                 "x_variants", "x_h", "x_port", "x_tools", "bt02"]
        out = io.StringIO()
        with contextlib.ExitStack() as st:
            for n in names:
                st.enter_context(mock.patch.object(CHK, n, stub(n)))
            st.enter_context(contextlib.redirect_stdout(out))
            rc = CHK.main(argv)
        return rc, calls, out.getvalue()

    def brand(self):
        return CHK.brand()["name"]

    def test_native_phase_steps(self):
        b = self.brand()
        linux = os.path.join(REPO, "tools", "native-linux")
        rc, calls, out = self.record(["native", "--names", "F", "--linux"])
        self.assertEqual(rc, 0, out)
        self.assertEqual(calls, [
            ("native_gates", "F", b),
            ("gates", ["native"], "F", b, ("git_log", False), ("only", "stale-name")),
            ("x_native",),
            ("run", [linux], "X-native-linux"),
        ])
        self.assertIn("CHECK native: PASS (X-gates, X-name, X-native, X-native-linux)", out)
        rc, calls, out = self.record(["native", "--names", "F"])
        self.assertEqual(rc, 0, out)
        self.assertEqual([c[0] for c in calls], ["native_gates", "gates", "x_native"])
        self.assertIn("CHECK native: PASS (X-gates, X-name, X-native)", out)

    def test_native_phase_fails_with_a_step(self):
        for fail, step in [("native_gates", "X-gates"), ("gates", "X-name"), ("x_native", "X-native"),
                           ("X-native-linux", "X-native-linux")]:
            rc, calls, out = self.record(["native", "--names", "F", "--linux"], fail=fail)
            self.assertEqual(rc, 1, fail)
            self.assertIn("CHECK native: FAIL at {} (planted)".format(step), out)
            self.assertNotIn("PASS", out)

    def test_phase0_and_integration_run_x_native(self):
        for phase in ("phase0", "integration"):
            rc, calls, out = self.record([phase, "--names", "F", "--no-drill"])
            self.assertEqual(rc, 0, out)
            seq = [c[0] if c[0] != "gates" else "gates " + "/".join(c[1]) for c in calls]
            at = seq.index("x_native")
            self.assertEqual(seq.count("x_native"), 1, phase)
            # after X-name (the stale-name gates over plugin, README.md, docs and native), before X-ledger
            self.assertEqual(seq[at - 1], "gates plugin/README.md/docs/native", phase)
            self.assertEqual(calls[at + 1][:3], ("run", [os.path.join(REPO, "tools", "port-debt")], "X-ledger"))
            self.assertIn("X-native, X-ledger", out)
            rc, calls, out = self.record([phase, "--names", "F", "--no-drill"], fail="x_native")
            self.assertEqual(rc, 1, phase)
            self.assertIn("CHECK {}: FAIL at X-native (planted)".format(phase), out)
            rc, calls, out = self.record([phase, "--names", "F", "--no-drill", "--no-native"])
            self.assertEqual(rc, 0, out)
            self.assertNotIn("x_native", [c[0] for c in calls])


FAKE_TEST = """#!/bin/sh
# a test binary: fails when the checkout has fail-test-<its name>
echo "test result: ok. 1 passed"
[ -e "{root}/fail-test-$(basename "$0")" ] && exit 1
# run as cargo test runs it: the tests read the repo through CARGO_MANIFEST_DIR
[ "${{CARGO_MANIFEST_DIR-}}" = "{root}/native" ] || {{ echo "FAILED: CARGO_MANIFEST_DIR is ${{CARGO_MANIFEST_DIR-unset}}"; exit 1; }}
exit 0
"""

FAKE_VC = """import os, sys
# tools/vectors-check: fails when the checkout's fail-vc holds this run's arguments after the helper
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
m = os.path.join(root, "fail-vc")
if os.path.exists(m) and open(m).read() == " ".join(sys.argv[3:]):
    print("vectors-check: FAIL (planted)"); sys.exit(1)
print("vectors-check: PASS (fake)")
"""

FAKE_NCC = """import os, sys
# tools/native-console-check: fails when the checkout has fail-ncc
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if os.path.exists(os.path.join(root, "fail-ncc")):
    print("FAIL os-run-child (planted)"); print("NATIVE-CONSOLE: FAIL (0 pass, 1 fail)"); sys.exit(1)
print("NATIVE-CONSOLE: PASS (fake)")
"""

FAKE_NTC = """import os, sys
# tools/native-test-check: fails when the checkout has fail-ntc
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if os.path.exists(os.path.join(root, "fail-ntc")):
    print("FAIL append-waits (planted)"); print("NATIVE-TEST: FAIL (0 pass, 1 fail, 0 not run)"); sys.exit(1)
print("PASS dev-ino-perl (fake)"); print("FACT dev-ino /x: native 1:2 perl 1:2"); print("NOTE hidden")
print("NATIVE-TEST: PASS (fake)")
"""

FAKE_RUNSH = """# tests/launcher/shim-suite.sh --shell SHELL --only crash- --native STORE: fails when the checkout's
# fail-crash holds SHELL; crash-none: exit 0 with no case passed
root=$(cd "$(dirname "$0")/../.." && pwd)
if [ -e "$root/fail-crash" ] && [ "$(cat "$root/fail-crash")" = "$2" ]; then
  echo "not ok - crash-hook-exit2 (planted)"; echo "# passed 0, failed 1, skipped 0"; exit 1
fi
if [ -e "$root/crash-none" ]; then echo "# passed 0, failed 0, skipped 1"; exit 0; fi
echo "ok - crash-hook-exit2"; echo "# skip crash-hook-exec-no-perl: planted"
echo "# passed 1, failed 0, skipped 1"
"""

FAKE_HR = """import os, sys
# tools/helper-replay --scenarios FILE..., run in the copy of the checkout. fail-hr: a failure
# (exit 1). hr-not-run, hr-known-red: the first scenario NOT RUN or KNOWN RED, exit 0 (as
# helper-replay does). hr-short: the last file is left out (a glob that matched fewer).
files = sys.argv[2:]
if os.path.exists("fail-hr"):
    print("FAIL lock-a planted")
    print("SCENARIOS: FAIL (%d pass, 1 fail, 0 not run; helper perl)" % (len(files) - 1)); sys.exit(1)
if os.path.exists("hr-short"):
    files = files[:-1]
c = {"pass": 0, "not-run": 0, "known-red": 0}
for i, f in enumerate(files):
    sid = os.path.basename(f)[:-5]
    if i == 0 and os.path.exists("hr-not-run"):
        print("NOT RUN %s: written ahead for round RW" % sid); c["not-run"] += 1
    elif i == 0 and os.path.exists("hr-known-red"):
        print("KNOWN RED %s: planted" % sid); c["known-red"] += 1
    else:
        print("PASS %s (fake)" % sid); c["pass"] += 1
print("SCENARIOS: PASS (%d pass, 0 fail, %d not run%s; helper perl)" % (
    c["pass"], c["not-run"], ", %d known red" % c["known-red"] if c["known-red"] else ""))
"""


class ContainerScript(unittest.TestCase):
    """tools/native-linux's container script, run under bash on this machine against a fake
    checkout with folders of its own: a failing test binary, vector run or lock-scenario run
    each gives RC=1 and exit 1 (one at a time); all passing gives RC=0 and exit 0."""

    TARGET = "x86_64-unknown-linux-musl"

    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.mkdtemp(prefix="native-linux-test-")
        cls.root = os.path.join(cls.tmp, "repo")
        cls.exes = []
        for rel, text in [("tools/vectors-check", FAKE_VC), ("tools/helper-replay", FAKE_HR),
                          ("tools/native-console-check", FAKE_NCC), ("tools/native-test-check", FAKE_NTC),
                          ("tests/launcher/shim-suite.sh", FAKE_RUNSH),
                          ("tests/scenarios/lock-a.json", "{}"), ("tests/scenarios/lock-b.json", "{}"),
                          ("tests/scenarios/other.json", "{}"),
                          ("native/target/t/debug/deps/lock-0", FAKE_TEST.format(root=cls.root)),
                          ("native/target/t/debug/deps/store-1", FAKE_TEST.format(root=cls.root))]:
            p = os.path.join(cls.root, rel)
            os.makedirs(os.path.dirname(p), exist_ok=True)
            with open(p, "w") as f:
                f.write(text)
            os.chmod(p, os.stat(p).st_mode | stat.S_IXUSR)
            if "/deps/" in rel:
                cls.exes.append(p)
        cls.n = 0

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.tmp)

    def run_script(self, marker=None, text=""):
        for f in os.listdir(self.root):
            if f.startswith(("fail-", "hr-", "crash-")):
                os.remove(os.path.join(self.root, f))
        if marker:
            with open(os.path.join(self.root, marker), "w") as f:
                f.write(text)
        ContainerScript.n += 1
        own = os.path.join(self.tmp, "run{}".format(self.n))
        script = NL.container_script(self.TARGET, self.exes, root=self.root, work=os.path.join(own, "w"),
                                     tmp=os.path.join(own, "ct"), home=os.path.join(own, "home"))
        r = subprocess.run(["/bin/bash", "-s"], input=script, capture_output=True, text=True, timeout=120,
                           env=isolate.env(os.path.join(own, "iso")))
        return r

    def assert_verdict(self, r, ok, what):
        want = 0 if ok else 1
        self.assertEqual(r.returncode, want, "{}: {}{}".format(what, r.stdout, r.stderr))
        self.assertEqual(re.findall(r"^RC=(\d+)$", r.stdout, re.M), [str(want)], what)
        self.assertIs(NL.container_rc(r.returncode, r.stdout), ok, what)

    def test_all_pass(self):
        r = self.run_script()
        self.assert_verdict(r, True, "all pass")
        self.assertIn("=== Perl portable lock scenarios", r.stdout)
        self.assertIn("SCENARIOS: PASS (2 pass, 0 fail, 0 not run; helper perl)", r.stdout)
        self.assertIn("=== native-console-check\nNATIVE-CONSOLE: PASS (fake)", r.stdout)
        self.assertIn("=== native-test-check\nPASS dev-ino-perl (fake)\nFACT dev-ino /x: native 1:2 perl 1:2\n"
                      "NATIVE-TEST: PASS (fake)", r.stdout)
        for shell in NL.CRASH_SHELLS:
            self.assertIn("=== launcher crash cases {}\n# skip crash-hook-exec-no-perl: planted\n"
                          "# passed 1, failed 0, skipped 1".format(shell), r.stdout)
        self.assertNotIn("FAIL", r.stdout)

    def test_crash_part_needs_a_pass(self):
        """shim-suite.sh exiting 0 with no crash case passed (all skipped) fails the part, once per shell"""
        r = self.run_script("crash-none")
        self.assert_verdict(r, False, "crash-none")
        self.assertEqual(r.stdout.count("FAIL no crash case passed"), len(NL.CRASH_SHELLS), r.stdout)
        self.assertNotIn("FAIL exit", r.stdout)

    def test_lock_part_needs_every_scenario(self):
        """helper-replay exits 0 for a scenario NOT RUN or KNOWN RED: the lock part fails all the
        same, as it does when fewer scenarios ran than there are lock-*.json files"""
        for marker, line in [("hr-not-run", "NOT RUN lock-a: written ahead"), ("hr-known-red", "KNOWN RED lock-a"),
                             ("hr-short", "SCENARIOS: PASS (1 pass, 0 fail, 0 not run")]:
            r = self.run_script(marker)
            self.assert_verdict(r, False, marker)
            self.assertIn(line, r.stdout, marker)
            self.assertNotIn("FAIL exit", r.stdout, marker)
            part = r.stdout.split("=== Perl portable lock scenarios\n", 1)[1]
            self.assertEqual(part.count("FAIL not every lock scenario ran and passed (2 lock-*.json files)"), 1,
                             "{}: {}".format(marker, r.stdout))

    def test_each_part_fails_the_run(self):
        cases = [("fail-test-" + os.path.basename(e), "", "test " + os.path.basename(e)) for e in self.exes]
        for label, argv in CHK.native_vector_argvs("cmd=" + os.path.join(self.root, "native", "target", self.TARGET,
                                                                          "debug", "store"), root=self.root):
            cases.append(("fail-vc", " ".join(argv[3:]), label))
        cases.append(("fail-ncc", "", "native-console-check"))
        cases.append(("fail-ntc", "", "native-test-check"))
        for shell in NL.CRASH_SHELLS:
            cases.append(("fail-crash", shell, "launcher crash cases " + shell))
        cases.append(("fail-hr", "", "Perl portable lock scenarios"))
        self.assertEqual(len(cases), 2 + len(CHK.native_vector_argvs("cmd=S")) + 3 + len(NL.CRASH_SHELLS))
        for marker, text, part in cases:
            r = self.run_script(marker, text)
            self.assert_verdict(r, False, part)
            self.assertEqual(r.stdout.count("FAIL exit 1"), 1, "{}: {}".format(part, r.stdout))
            after = r.stdout.split("=== " + part + "\n", 1)
            self.assertEqual(len(after), 2, part)
            self.assertTrue(after[1].split("=== ", 1)[0].count("FAIL exit 1") == 1, part)


class NativeLinuxVerdict(unittest.TestCase):
    """one() and main() with cargo and Docker stood in for: the container's exit and RC line
    decide, and anything else is a setup error, never a pass."""

    def one(self, rc, stdout, timeout=False, exes=None):
        seen = []

        def fake_run(argv, **k):
            seen.append(argv)
            if timeout and argv[:2] == ["docker", "run"]:
                raise subprocess.TimeoutExpired(argv, 5, output="partial\n")
            return subprocess.CompletedProcess(argv, rc, stdout, "")

        if exes is None:
            exes = ["/t/deps/{}-{}".format(s, i) for i, s in enumerate(NL.expected_test_stems())]
        msg = "".join('{"reason":"compiler-artifact","profile":{"test":true},"executable":"%s"}\n' % e for e in exes)
        out = io.StringIO()
        self.guarded = []
        with mock.patch.object(NL, "guard", self.guarded.append), \
                mock.patch.object(NL, "cargo", lambda argv, label: mock.Mock(stdout=msg)), \
                mock.patch.object(NL.subprocess, "run", fake_run), contextlib.redirect_stdout(out), \
                contextlib.redirect_stderr(io.StringIO()):
            try:
                got = NL.one("x86_64-unknown-linux-musl", "linux/amd64", "img", 5)
            except SystemExit as e:
                got = ("exit", e.code)
        return got, seen, out.getvalue()

    def test_one(self):
        got, seen, out = self.one(0, "=== x\nRC=0\n")
        self.assertIs(got, True, out)
        self.assertEqual(self.guarded, ["x86_64-unknown-linux-musl"])
        self.assertIn("NATIVE-LINUX x86_64-unknown-linux-musl: PASS", out)
        argv = seen[0]
        for pair in (["--network", "none"], ["--pull", "never"], ["--platform", "linux/amd64"]):
            self.assertIn(pair, [argv[i:i + 2] for i in range(len(argv) - 1)], pair)
        self.assertIn("--rm", argv)
        self.assertIn("{0}:{0}:ro".format(NL.REPO), argv)
        self.assertEqual(argv[-3:], ["img", "bash", "-s"])
        got, _, out = self.one(1, "FAIL exit 1\nRC=1\n")
        self.assertIs(got, False, out)
        self.assertIn("NATIVE-LINUX x86_64-unknown-linux-musl: FAIL", out)
        for rc, stdout in [(0, "no result line\n"), (1, "no result line\n"), (1, "RC=0\n"), (0, "RC=1\n"),
                           (0, "RC=0\nRC=0\n"), (125, ""), (137, "RC=0\n")]:
            got, _, out = self.one(rc, stdout)
            self.assertEqual(got, ("exit", 2), (rc, stdout, out))
        got, seen, out = self.one(0, "", timeout=True)
        self.assertIs(got, False, out)
        self.assertEqual(seen[-1][:2], ["docker", "kill"])

    def test_one_needs_every_test_binary(self):
        """cargo naming no test binary, or one fewer than the crate's test targets, is a setup
        error (exit 2) before any container runs, whatever the container would say"""
        stems = NL.expected_test_stems()
        all_exes = ["/t/deps/{}-{}".format(s, i) for i, s in enumerate(stems)]
        for exes in [[]] + [all_exes[:i] + all_exes[i + 1:] for i in range(len(all_exes))]:
            got, seen, out = self.one(0, "RC=0\n", exes=exes)
            self.assertEqual(got, ("exit", 2), (exes, out))
            self.assertEqual(seen, [], exes)
        got, _, out = self.one(0, "RC=0\n", exes=all_exes + ["/t/deps/extra-9"])
        self.assertIs(got, True, out)

    def test_main(self):
        def fake_run(argv, **k):
            return subprocess.CompletedProcess(argv, 0, "", "")
        for verdicts, want in [((True, True), 0), ((True, False), 1), ((False, True), 1), ((False, False), 1)]:
            it = iter(verdicts)
            out = io.StringIO()
            with mock.patch.object(NL, "one", lambda *a: next(it)), mock.patch.object(NL.subprocess, "run", fake_run), \
                    contextlib.redirect_stdout(out):
                self.assertEqual(NL.main([]), want, verdicts)
            self.assertIn("NATIVE-LINUX: " + ("PASS" if want == 0 else "FAIL"), out.getvalue())
        with mock.patch.object(NL.subprocess, "run", lambda argv, **k: subprocess.CompletedProcess(argv, 1, "", "")), \
                contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaises(SystemExit) as e:
                NL.main([])
        self.assertEqual(e.exception.code, 2)


# A stand-in helper for the os-run-child line: prints `ready`, starts `sleep 30` as util::run's
# child (in a group of its own unless the mode file next to it says `share`), writes the child's
# id where the seam's `pid=` says, and on TERM ends the child and exits 143 (`leave`: exits 143
# and leaves the child running).
FAKE_RUN_CHILD = r"""import os, signal, subprocess, sys, time
mode = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "mode")).read()
parts = os.environ["STORE_TEST_NATIVE_DO"].split("child=", 1)[1].split(";")
pidf = [p[4:] for p in parts if p.startswith("pid=")][0]
print("ready", flush=True)
c = subprocess.Popen(["sleep", "30"], start_new_session=mode != "share")
with open(pidf + ".tmp", "w") as f:
    f.write("%d\n" % c.pid)
os.rename(pidf + ".tmp", pidf)
def on_term(*a):
    if mode != "leave":
        c.kill(); c.wait()
    os._exit(143)
signal.signal(signal.SIGTERM, on_term)
time.sleep(30)
"""


class ConsoleCheck(unittest.TestCase):
    """tools/native-console-check: its lines are W-PROC-4's console rule (platform.json, the
    runbook's R0b row), and a helper that does not keep them fails (exit 1, never a pass): a
    wrong code, stderr in hook mode, an exit past the limit, and on the os-run-child line a
    child left running or one in the helper's process group."""

    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.mkdtemp(prefix="native-console-test-")

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.tmp)

    def fake(self, name, text):
        p = os.path.join(self.tmp, name)
        with open(p, "w") as f:
            f.write(text)
        os.chmod(p, 0o755)
        return p

    def check(self, argv):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            rc = NCC.main(argv)
        return rc, out.getvalue()

    def test_lines(self):
        got = {lid: (tail, seam, want, quiet, kind) for lid, tail, seam, _, want, quiet, kind in NCC.lines()}
        self.assertEqual(len(got), 24)
        for catch, seam, codes in [("run", "catch=TERM:143/INT:143/HUP:143,", (143, 143, 143)),
                                   ("wait", "catch=TERM:143/INT:130,", (130, 143, 143)), ("none", "", (130, 143, 143))]:
            for ev, code in zip(("CTRL_C", "CTRL_BREAK", "CTRL_CLOSE"), codes):
                self.assertEqual(got["seam-{}-{}".format(catch, ev)],
                                 (["status"], seam + "signal={},sleep=5".format(ev), code, False, ""))
                self.assertEqual(got["hook-{}-{}".format(catch, ev)],
                                 (["hook", "Stop"], "stderr=planted," + seam + "signal={},sleep=5".format(ev), 0, True,
                                  ""))
        self.assertEqual(got["seam-shutdown"][2], 143)
        self.assertEqual(got["seam-logoff"][2], 70)
        self.assertEqual(got["os-run"], (["status"], "catch=TERM:143/INT:143/HUP:143,print=ready,sleep=5", 143, False, "os"))
        self.assertEqual(got["os-none"], (["status"], "print=ready,sleep=5", 143, False, "os"))
        self.assertEqual(got["os-run-child"],
                         (["status"], "print=ready,child=30;pid={pid};eventmark={mark}", 143, False, "os-child"))
        self.assertEqual(got["os-hook"], (["hook", "Stop"], "print=ready,stderr=planted,sleep=5", 0, True, "os"))

    def test_a_helper_that_ignores_the_events_fails(self):
        fake = self.fake("ignores", "#!/bin/sh\necho ready\nexit 0\n")
        rc, out = self.check(["--helper", fake, "--only", "^(seam-run-CTRL_C|os-none|hook-none-CTRL_C)$"])
        self.assertEqual(rc, 1, out)
        self.assertIn("FAIL seam-run-CTRL_C", out)
        self.assertIn("FAIL os-none", out)
        self.assertIn("PASS hook-none-CTRL_C", out)     # 0 and no stderr: a pass
        self.assertIn("NATIVE-CONSOLE: FAIL (1 pass, 2 fail)", out)
        for argv in ([], ["--helper", os.path.join(self.tmp, "none")], ["--helper", fake, "--only", "^nothing$"]):
            with contextlib.redirect_stderr(io.StringIO()), contextlib.redirect_stdout(io.StringIO()):
                with self.assertRaises(SystemExit) as e:
                    NCC.main(argv)
            self.assertEqual(e.exception.code, 2, argv)

    def test_stderr_in_hook_mode_fails(self):
        fake = self.fake("loud", '#!/bin/sh\necho ready\n[ "$1" = hook ] && echo planted >&2\nexit 0\n')
        rc, out = self.check(["--helper", fake, "--only", "^(hook-none-CTRL_C|os-hook)$"])
        self.assertEqual(rc, 1, out)
        self.assertIn("FAIL hook-none-CTRL_C", out)
        self.assertIn("FAIL os-hook", out)
        self.assertIn("stderr not empty: b'planted\\n'", out)
        self.assertIn("NATIVE-CONSOLE: FAIL (0 pass, 2 fail)", out)

    def test_an_exit_past_the_limit_fails(self):
        """the right code, too late (the limit made shorter here: 0.5 s, the fake takes 0.8 s)"""
        fake = self.fake("slow", "#!/bin/sh\necho ready\nsleep 0.8\nexit 143\n")
        with mock.patch.object(NCC, "LIMIT", 0.5):
            rc, out = self.check(["--helper", fake, "--only", "^seam-run-CTRL_C$"])
        self.assertEqual(rc, 1, out)
        self.assertRegex(out, r"FAIL seam-run-CTRL_C .*: took \d+\.\d s, want under 0 s")
        self.assertIn("NATIVE-CONSOLE: FAIL (0 pass, 1 fail)", out)

    def test_read_pid_takes_only_a_process_id(self):
        """0 and negative ids name process groups to os.kill (the line ends a leftover child)"""
        p = os.path.join(self.tmp, "child.pid")
        for text, want in [("4242\n", 4242), ("0\n", None), ("1\n", None), ("-7\n", None), ("x\n", None)]:
            with open(p, "w") as f:
                f.write(text)
            self.assertEqual(NCC.read_pid(p, 0), want, text)
        for pid in (0, 1, -7):
            with self.assertRaises(ValueError):
                NCC.still_runs(pid, 0)

    def test_a_run_that_does_not_end_fails(self):
        """killed after the limit and its 2 s margin (the limit made shorter here: 0.3 s)"""
        fake = self.fake("hangs", "#!/bin/sh\necho ready\nexec sleep 30\n")
        with mock.patch.object(NCC, "LIMIT", 0.3):
            rc, out = self.check(["--helper", fake, "--only", "^seam-none-CTRL_C$"])
        self.assertEqual(rc, 1, out)
        self.assertIn("FAIL seam-none-CTRL_C", out)
        self.assertIn("still running after 2 s (killed)", out)

    @unittest.skipIf(os.name == "nt", "process groups, a unix sleep")
    def test_os_run_child(self):
        fake = self.fake("runchild", "#!{}\n{}".format(sys.executable, FAKE_RUN_CHILD))
        mode = os.path.join(self.tmp, "mode")
        for m, want in [("good", None), ("leave", r"util::run's child \(pid (\d+)\) still ran 2 s after the helper's exit"),
                        ("share", r"util::run's child is in the helper's process group")]:
            with open(mode, "w") as f:
                f.write(m)
            rc, out = self.check(["--helper", fake, "--only", "^os-run-child$"])
            if want is None:
                self.assertEqual(rc, 0, out)
                self.assertIn("PASS os-run-child", out)
                continue
            self.assertEqual(rc, 1, (m, out))
            hit = re.search(want, out)
            self.assertTrue(hit, (m, out))
            if m == "leave":
                # the line ends the child it found running
                pid = int(hit.group(1))
                self.assertFalse(NCC.still_runs(pid, 2.0), out)


FAKE_HELPER = """#!{py}
# a stand-in for `store __test <builtin> --root R`: its mode file says how it answers
import json, os, sys
mode = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "mode")).read().strip()
if mode == "exit70":
    sys.exit(70)
for line in sys.stdin:
    if not line.strip():
        continue
    d = json.loads(line)
    x = d["in"]
    out = {{}}
    if mode != "empty" and sys.argv[2] == "plat_fs" and x.get("fn") == "dev_ino":
        st = os.stat(x["path"])
        out = {{"v": "%d:%d" % (st.st_dev, st.st_ino + (1 if mode == "off-by-one" else 0))}}
    print(json.dumps({{"id": d["id"], "out": out}}), flush=True)
"""


class TestCheck(unittest.TestCase):
    """tools/native-test-check, the R0b `__test` kit step: its vector list is X-native's, the
    kit's steps.json step runs it over the .exe with every vector file Windows can run, and it
    fails closed: a wrong, empty or failed answer fails a line, and so does a NOT RUN line the
    variant does not allow."""

    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.mkdtemp(prefix="native-test-check-test-")
        cls.exe = os.path.join(cls.tmp, "store")
        with open(cls.exe, "w") as f:
            f.write(FAKE_HELPER.format(py=sys.executable))
        os.chmod(cls.exe, 0o755)

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.tmp)

    def run_ntc(self, mode, *args):
        with open(os.path.join(self.tmp, "mode"), "w") as f:
            f.write(mode)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            try:
                code = NTC.main(["--helper", self.exe] + list(args))
            except SystemExit as e:
                code = e.code
        return code, out.getvalue()

    @unittest.skipIf(os.name == "nt", "the fake helper is a #! script")
    def test_fails_closed_on_a_wrong_helper(self):
        code, out = self.run_ntc("right", "--only", "^dev-ino-python$")
        self.assertEqual(code, 0, out)
        self.assertIn("NATIVE-TEST: PASS (1 pass, 0 fail, 0 not run)", out)
        code, out = self.run_ntc("off-by-one", "--only", "^dev-ino-python$")
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^FAIL dev-ino-python ")
        code, out = self.run_ntc("empty", "--only", "^(dev-ino-python|lock-foreign-record|ident-host|run-exit)$")
        self.assertEqual(code, 1, out)
        self.assertIn("NATIVE-TEST: FAIL (0 pass, 4 fail, 0 not run)", out)
        code, out = self.run_ntc("exit70", "--only", "^dev-ino-python$")
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^FAIL dev-ino-python .*exit 70")

    @unittest.skipIf(os.name == "nt", "the fake helper is a #! script")
    def test_not_run_only_where_the_variant_allows(self):
        """dev-ino-perl with no Perl is NOT RUN only in no-git-bash; elsewhere it fails, and
        git-bash without a Perl is a usage error"""
        code, out = self.run_ntc("right", "--only", "^dev-ino-perl$", "--perl", "")
        self.assertEqual(code, 1, out)
        self.assertIn("FAIL dev-ino-perl (H-5", out)
        self.assertIn("not run, which variant unix does not allow", out)
        code, out = self.run_ntc("right", "--only", "^dev-ino-perl$", "--perl", "", "--variant", "no-git-bash")
        self.assertEqual(code, 0, out)
        self.assertIn("NATIVE-TEST: PASS (0 pass, 0 fail, 1 not run)", out)
        code, out = self.run_ntc("right", "--only", "^dev-ino-perl$", "--perl", "", "--variant", "git-bash")
        self.assertEqual(code, 2, out)
        code, out = self.run_ntc("right", "--only", "^ident-alive-denied$")
        self.assertEqual(code, 0, out)
        self.assertIn("NOT RUN ident-alive-denied", out)
        self.assertEqual(NTC.MAY_NOT_RUN, {"unix": ("ident-alive-denied", "stage-gate"), "git-bash": ("ident-alive-denied",),
                                           "no-git-bash": ("ident-alive-denied", "dev-ino-perl")})

    def test_stage_gate_line(self):
        """stage-gate: NOT RUN on unix (a dev build there); as Windows runs it, stagegate's lines
        over the helper, a release-like one passing and one whose stand-in answers unmarked failing"""
        code, out = self.run_ntc("right", "--only", "^stage-gate$")
        self.assertEqual(code, 0, out)
        self.assertIn("NOT RUN stage-gate", out)
        import test_stagegate
        d = tempfile.mkdtemp(prefix="ntc-stagegate-")
        self.addCleanup(shutil.rmtree, d, True)
        # WINDOWS is patched on a unix host: osp() would put `\\?\` before a unix path, which is
        # then a relative folder made under the current directory (the checkout). Run from an
        # empty folder and keep osp() as the host's, so nothing lands outside d.
        cwd = os.path.join(d, "cwd")
        os.makedirs(cwd)
        self.addCleanup(os.chdir, os.getcwd())
        os.chdir(cwd)
        for flaw, ok in (("", True), ("dev-build", False)):
            with self.subTest(flaw or "release"):
                b = os.path.join(d, "bin-" + (flaw or "good"))
                os.makedirs(b)
                ctx = NTC.Ctx(os.path.join(d, "ctx-" + (flaw or "good")), "")
                with mock.patch.object(NTC, "WINDOWS", True), mock.patch.object(NTC, "osp", lambda p: p), \
                        contextlib.redirect_stdout(io.StringIO()):
                    if ok:
                        self.assertRegex(NTC.l_stage_gate(NTC.Helper(test_stagegate.fake(b, flaw)), ctx), r"^\d+ lines hold")
                    else:
                        with self.assertRaisesRegex(NTC.Fail, "unmarked: exit 0"):
                            NTC.l_stage_gate(NTC.Helper(test_stagegate.fake(b, flaw)), ctx)
        self.assertEqual(os.listdir(cwd), [])

    def test_perl_script_survives_msys(self):
        """MSYS re-parses a native parent's command line: no double quote, glob or brace"""
        self.assertFalse(re.search(r'["*?\[\]{}]', NTC.PERL_DEV_INO), NTC.PERL_DEV_INO)

    def test_windows_dev_ino_rule(self):
        """dev-ino-python's Windows half (pure): the key's form, the volume serial, and the id
        against Python's st_ino by version; a null or empty answer fails, never passes"""
        p = NTC.win_dev_ino_problems
        refs = (1 << 64) | 0x1234
        for got, st_dev, st_ino, ver in [
                ("305419896:281474976715316", 9, 281474976715316, (3, 12)),
                ("305419896:x{:032x}".format(refs), 9, refs, (3, 13)),
                ("305419896:281474976715316", 305419896, 281474976715316, (3, 9)),
                ("305419896:x{:032x}".format(refs), 305419896, 0x1234, (3, 11))]:
            self.assertEqual(p(got, 305419896, st_dev, st_ino, ver), [], got)
        for got, st_dev, st_ino, ver, why in [
                (None, 0, 1, (3, 12), "is not"), ("", 0, 1, (3, 12), "is not"),
                ("305419896:x1234", 0, 1, (3, 12), "is not"), ("-1:5", 0, 5, (3, 12), "is not"),
                ("1486371951:5", 0, 5, (3, 12), "serial 1486371951"),
                ("305419896:6", 0, 5, (3, 12), "id 6, Python's st_ino gives 5"),
                ("305419896:{}".format(refs & 0xFFFF), 0, refs, (3, 12), "gives x"),
                ("305419896:5", 7, 5, (3, 11), "st_dev 7"),
                ("305419896:6", 305419896, 5, (3, 9), "st_ino (the file index) is 5")]:
            bad = p(got, 305419896, st_dev, st_ino, ver)
            self.assertTrue(bad and why in "; ".join(bad), "{!r}: {}".format(got, bad))

    def test_vectors_are_x_natives(self):
        self.assertEqual(NTC.PORTED_VECTORS, CHK.NATIVE_PORTED_VECTORS)

    def test_windows_runs_the_tz_vectors(self):
        """W-TIME is pinned: on Windows the vectors line sends every ported
        file, stamp_spec and w_proc_1 (each line sets a tz) included, and notes nothing left out."""
        calls, notes = [], []
        ok = mock.Mock(returncode=0, stdout="vectors-check: PASS\n", stderr="")
        ctx = mock.Mock(note=notes.append)
        with mock.patch.object(NTC, "WINDOWS", True), \
                mock.patch.object(NTC.subprocess, "run", side_effect=lambda a, **k: calls.append(a) or ok):
            NTC.l_vectors(mock.Mock(exe="C:/kit/store.exe"), ctx)
        files = [calls[0][i + 1] for i, a in enumerate(calls[0]) if a == "--file"]
        self.assertEqual(tuple(files), NTC.PORTED_VECTORS)
        self.assertIn("stamp_spec", files)
        self.assertIn("w_proc_1", files)
        self.assertFalse([n for n in notes if "left out" in n])

    def test_vectors_line_names_each_pending_line(self):
        """The vectors line notes each PENDING line vectors-check prints, then its summary (a
        Windows log gave `1 pending` alone, so which line it was had to be read from the files)."""
        notes = []
        summary = "vectors-check: PASS (1 files, 9 same, 0 differ, 0 not run, 0 ruling, 1 pending)"
        out = mock.Mock(returncode=0, stderr="",
                        stdout="PENDING P-W3 w_path_1 msys-drive: differs (out)\n" + summary + "\n")
        with mock.patch.object(NTC.subprocess, "run", return_value=out):
            NTC.l_vectors(mock.Mock(exe="/x/store"), mock.Mock(note=notes.append))
        pend = [n for n in notes if "PENDING" in n]
        self.assertEqual(pend, ["vectors: PENDING P-W3 w_path_1 msys-drive: differs (out)"] * 2, notes)
        self.assertLess(notes.index(pend[0]), notes.index(summary))

    def test_utc_epoch_of_an_lstart(self):
        self.assertEqual(NTC.utc_epoch_of("Wed Oct 21 11:05:12 2026"), 1792580712)
        self.assertEqual(NTC.utc_epoch_of("Thu Jan 1 00:00:00 1970"), 0)

    def test_lines_are_unique_and_named(self):
        ids = [lid for lid, _, _ in NTC.LINES]
        self.assertEqual(len(ids), len(set(ids)))
        self.assertEqual(ids[0], "vectors")
        for want in ("lock-contention-8", "lock-holder-killed", "lock-foreign-record", "append-8", "long-path",
                     "non-ascii-path", "dev-ino-perl", "ident-alive-denied", "run-helper-killed", "run-cwd-exe",
                     "run-batch-args", "run-batch-percent", "run-own-start-args", "stage-gate", "home-env",
                     "account-home"):
            self.assertIn(want, ids)

    def test_own_start_words_and_names(self):
        """run-own-start-args: each word goes as a `--root` value (the checkout's `--root` last, the
        one `__test` keeps); the words touch each quoting rule of std's command line and hold no
        NUL; under Windows rules the child's names fold to upper case, a name seen twice fails, and
        the changes replace and remove the parent's names whatever their case; under unix rules
        both spellings stay"""
        argv = NTC.own_child_argv("/x/argv.com")
        self.assertEqual(argv[:3], ["/x/argv.com", "__test", "plat_fs"])
        self.assertEqual(argv[3::2], ["--root"] * (len(NTC.OWN_ARGS) + 1))
        self.assertEqual(argv[4::2], NTC.OWN_ARGS + [NTC.REPO])
        self.assertFalse([w for w in NTC.OWN_ARGS if "\0" in w])
        for rule in ("", "a b", "\t", 'q"t', 'b\\"q', "tail\\", "caf\u00e9", "\U0001f600"):
            self.assertIn(rule, NTC.OWN_ARGS)
        pairs = [("=C:", "C:\\x"), ("AFK_OWN_START_X", "child"), ("AFK_OWN_START_NEW", "new"),
                 ("NoDefaultCurrentDirectoryInExePath", "1"), ("PATH", "p")]
        self.assertEqual(NTC.own_env_view(pairs, True), NTC.own_env_want(True))
        with self.assertRaises(NTC.Fail):
            NTC.own_env_view(pairs + [("afk_own_start_x", "parent")], True)
        unix = [("AFK_OWN_START_X", "parent"), ("AFK_OWN_START_GONE", "gone"), ("afk_own_start_x", "child"),
                ("AFK_OWN_START_NEW", "new"), ("NoDefaultCurrentDirectoryInExePath", "0")]
        self.assertEqual(NTC.own_env_view(unix, False), NTC.own_env_want(False))
        # a Windows child that kept the parent's value, or the unset name, fails the want
        self.assertNotEqual(NTC.own_env_view(unix[:1] + unix[3:], True), NTC.own_env_want(True))
        self.assertNotEqual(NTC.own_env_view(pairs + [("AFK_OWN_START_GONE", "gone")], True), NTC.own_env_want(True))
        for name in NTC.OWN_CHANGES:
            self.assertTrue(any(name.upper() == k.upper() for k in NTC.OWN_PARENT) or name.isupper())

    def test_own_start_parent_env(self):
        """run-own-start-args' helper runs with the check's own NoDefaultCurrentDirectoryInExePath=0,
        whatever the caller's: the agent's session the plugin runs in sets 1, which the unix child of
        std's start inherits, so the line failed there (the first review). Under unix rules that child keeps the
        parent's entries and the want holds the check's 0; under Windows rules a caller's entry in
        any spelling gives way, and the want holds the 1 W-PROC-4 sets"""
        caller = {"PATH": "p", NTC.NO_CWD_EXE: "1"}
        parent = NTC.own_parent_env(caller, windows=False)
        child = NTC.with_changes(parent, NTC.OWN_CHANGES, windows=False)
        self.assertEqual(NTC.own_env_view(child.items(), False), NTC.own_env_want(False))
        self.assertEqual(NTC.own_env_want(False)[NTC.NO_CWD_EXE], "0")
        self.assertEqual(caller, {"PATH": "p", NTC.NO_CWD_EXE: "1"})
        win = NTC.own_parent_env({"Path": "p", NTC.NO_CWD_EXE.upper(): "1"}, windows=True)
        self.assertEqual({k: v for k, v in win.items() if k.upper() == NTC.NO_CWD_EXE.upper()}, {NTC.NO_CWD_EXE: "0"})
        self.assertEqual(NTC.own_env_want(True)[NTC.NO_CWD_EXE.upper()], "1")

    def test_batch_args_script(self):
        """run-batch-args' script: `%*` (cmd.exe's own reading of the line) on Windows, "$@" on
        unix, the Python path quoted for each shell; the words hold no CR or LF (std's batch
        quoting refuses those, a separate check), and the plain words are among them"""
        self.assertEqual(NTC.batch_args_script(True, r"C:\Py 3\python.exe"),
                         ['"C:\\Py 3\\python.exe" -c "import json, sys; sys.stdout.write(json.dumps(sys.argv[1:]))" %*'])
        self.assertEqual(NTC.batch_args_script(False, "/usr/bin/python3"),
                         ["exec '/usr/bin/python3' -c 'import json, sys; sys.stdout.write(json.dumps(sys.argv[1:]))' "
                          '"$@"'])
        self.assertFalse([a for a in NTC.BATCH_ARGS if "\r" in a or "\n" in a])
        self.assertTrue(set(NTC.BATCH_PLAIN) <= set(NTC.BATCH_ARGS))
        for rule in ("a b", "", "tail\\", 'q"t', "100%", "a&b", "caf\u00e9"):
            self.assertIn(rule, NTC.BATCH_ARGS)

    def test_cwd_exe_scripts(self):
        """run-cwd-exe's scripts: a CRLF batch file calling the bare name on Windows (cmd.exe's
        search is what W-PROC-4's cwd rule closes), an executable sh script elsewhere. The bare
        name is the wrapper's last line: cmd.exe does not come back from a batch file started
        without `call`, so a line after it would never run on Windows."""
        self.assertEqual(NTC.cwd_exe_wrapper(True), ["echo var=%NoDefaultCurrentDirectoryInExePath%", "afkprobe"])
        self.assertEqual(NTC.cwd_exe_wrapper(False),
                         ['echo "var=${NoDefaultCurrentDirectoryInExePath-unset}"', "afkprobe"])
        for windows in (True, False):
            lines = NTC.cwd_exe_wrapper(windows)
            self.assertEqual([x for x in lines if "afkprobe" in x], ["afkprobe"])
            self.assertEqual(lines[-1], "afkprobe")
        tmp = tempfile.mkdtemp(prefix="native-test-check-cwd-")
        try:
            for windows, want in ((True, b"@echo off\r\nafkprobe\r\n"), (False, b"#!/bin/sh\nafkprobe\n")):
                p = os.path.join(tmp, "w{}".format(int(windows)))
                with mock.patch.object(NTC, "WINDOWS", windows), mock.patch.object(NTC, "osp", lambda x: x):
                    NTC.script(p, ["afkprobe"])
                with open(p, "rb") as f:
                    self.assertEqual(f.read(), want)
                if not windows and os.name != "nt":
                    self.assertTrue(os.access(p, os.X_OK))
        finally:
            shutil.rmtree(tmp)

    def test_env_changes_compare_names_as_the_os(self):
        """a change replaces or removes an entry by the OS's name rule (case-blind on Windows),
        None unsets, and the given environment is not changed"""
        e = {"Path": "p", "HOME": "h", "home": "x"}
        self.assertEqual(NTC.with_changes(e, {"PATH": "q", "Home": None}, windows=True), {"PATH": "q"})
        self.assertEqual(NTC.with_changes(e, {"PATH": "q", "HOME": None}, windows=False),
                         {"Path": "p", "PATH": "q", "home": "x"})
        self.assertEqual(NTC.with_changes(e, None), e)
        self.assertEqual(e, {"Path": "p", "HOME": "h", "home": "x"})

    def test_home_env_cases(self):
        """home-env: Windows takes USERPROFILE for an unset and for an empty HOME, each in W-PATH-1's
        form; unix keeps an empty HOME and takes the account's home for an unset one"""
        win = NTC.home_env_cases(True, r"c:\h", r"C:\Prof\u", None)
        self.assertEqual([(c["HOME"], w) for c, w in win],
                         [(r"c:\h", "C:/h"), (None, "C:/Prof/u"), ("", "C:/Prof/u")])
        self.assertTrue(all(c["USERPROFILE"] == r"C:\Prof\u" for c, _ in win))
        unix = NTC.home_env_cases(False, "/t/h", "/t/p", "/acct/me")
        self.assertEqual([(c["HOME"], w) for c, w in unix], [("/t/h", "/t/h"), (None, "/acct/me"), ("", "")])

    def test_batch_percent_script(self):
        """run-batch-percent's scripts print their word, then the path of the file that runs; the
        folder is literally named after the variable the child sets to the decoy's folder name;
        file names compare as the OS compares them. Both folders lie in one named `R&D`, so the batch
        file echoes its path in double quotes (the second review: an unquoted `echo %~f0` under a
        temp root such as C:\\R&D\\tmp ends at the `&` and starts the rest as a command), and
        batch_percent_out takes them off"""
        self.assertEqual(NTC.batch_percent_script(True, "literal"), ["echo literal", 'echo "%~f0"'])
        self.assertEqual(NTC.batch_percent_script(False, "decoy"), ["echo decoy", 'echo "$0"'])
        self.assertEqual((NTC.PCT_VAR, NTC.PCT_DECOY, NTC.PCT_PARENT), ("AFK_PCT_PROBE", "decoy", "R&D"))
        self.assertEqual(NTC.batch_percent_out('literal\r\n"C:\\T\\R&D\\%AFK_PCT_PROBE%\\pct.cmd"\r\n\r\n'),
                         ["literal", "C:\\T\\R&D\\%AFK_PCT_PROBE%\\pct.cmd"])
        self.assertEqual(NTC.batch_percent_out("decoy\n/t/R&D/decoy/pct\n"), ["decoy", "/t/R&D/decoy/pct"])
        self.assertEqual(NTC.batch_percent_out('literal\n"\n'), ["literal", '"'])
        self.assertTrue(NTC.same_file_name(r"C:\A\%X%\p.cmd", "c:/a/%x%/P.CMD", windows=True))
        self.assertFalse(NTC.same_file_name(r"C:\A\decoy\p.cmd", r"C:\A\%X%\p.cmd", windows=True))
        self.assertFalse(NTC.same_file_name("/a/P", "/a/p", windows=False))

    def test_batch_percent_path_in_a_code_page(self):
        """The second review: cmd.exe's echo writes the path in the console's code page, so a
        temp root such as C:\\Users\\José (CP850: é is byte 0x82, no UTF-8) comes back from the helper
        as {"$b64": ...}, which batch_percent_out read as the text of that object and the line failed
        with a correct helper. The bytes are read now, and the path that ran is compared by its ASCII
        parts from the file up (PCT_PARENT, the %name% folder and the file at least); the whole path
        when it is ASCII. The check's own folder holds such a name (PCT_HOME), so the kit's Windows
        run meets it."""
        import base64
        lit = "C:\\Users\\Jos\u00e9\\T\\" + NTC.PCT_HOME + "\\R&D\\%AFK_PCT_PROBE%\\pct.cmd"
        raw = ('literal\r\n"' + lit + '"\r\n').encode("cp850")
        self.assertRaises(UnicodeDecodeError, raw.decode, "utf-8")
        out = {"$b64": base64.b64encode(raw).decode("ascii")}
        got = NTC.batch_percent_out(out)
        self.assertEqual(len(got), 2, got)
        self.assertEqual(got[0], "literal")
        self.assertTrue(NTC.batch_percent_ran(got[1], lit, windows=True), got)
        # a letter the code page lacks comes back as `?`: UTF-8 text, but not the name on disk
        got = NTC.batch_percent_out(('literal\r\n"' + lit.replace("\u00e9", "?") + '"\r\n'))
        self.assertTrue(NTC.batch_percent_ran(got[1], lit, windows=True), got)
        # the decoy beside it, or another folder above the three parts, is not the file that ran
        for other in (lit.replace("%AFK_PCT_PROBE%", "decoy"), lit.replace("\\R&D\\", "\\R-D\\"),
                      lit.replace("pct.cmd", "pct2.cmd"), "R&D\\%AFK_PCT_PROBE%\\pct.cmd"):
            with self.subTest(other):
                self.assertFalse(NTC.batch_percent_ran(other, lit, windows=True))
        # an ASCII path is compared whole, either slash, any letter case
        self.assertTrue(NTC.batch_percent_ran(r"c:\t\r&d\%afk_pct_probe%\PCT.CMD", "C:/T/R&D/%AFK_PCT_PROBE%/pct.cmd",
                                              windows=True))
        self.assertFalse(NTC.batch_percent_ran(r"D:\t\R&D\%AFK_PCT_PROBE%\pct.cmd", r"C:\t\R&D\%AFK_PCT_PROBE%\pct.cmd",
                                               windows=True))
        # unix: the path as it is (no code page: the sh script's echo gives the bytes back)
        self.assertTrue(NTC.batch_percent_ran("/t/Jos\u00e9/R&D/%A%/pct", "/t/Jos\u00e9/R&D/%A%/pct", windows=False))
        self.assertFalse(NTC.batch_percent_ran("/t/Jose/R&D/%A%/pct", "/t/Jos\u00e9/R&D/%A%/pct", windows=False))
        self.assertFalse(NTC.PCT_HOME.isascii())

    def test_batch_percent_path_with_a_line_break_byte(self):
        """A review of the code-page reading: the $b64 bytes read one byte one character make CP850's
        à (byte 0x85) U+0085, a line break to str.splitlines(), so a temp root such as
        C:\\Users\\Voilà split the path line in two and the line failed with a correct helper. The
        output is split at its newlines only (beside é, byte 0x82, which never split it)."""
        import base64
        for name in ("Jos\u00e9", "Voil\u00e0", "\u00e0\u00e9\u00e0"):
            with self.subTest(name):
                lit = "C:\\Users\\" + name + "\\T\\" + NTC.PCT_HOME + "\\R&D\\%AFK_PCT_PROBE%\\pct.cmd"
                raw = ('literal\r\n"' + lit + '"\r\n').encode("cp850")
                if "\u00e0" in name:
                    self.assertIn(b"\x85", raw)
                out = {"$b64": base64.b64encode(raw).decode("ascii")}
                got = NTC.batch_percent_out(out)
                self.assertEqual(len(got), 2, got)
                self.assertEqual(got[0], "literal")
                self.assertTrue(NTC.batch_percent_ran(got[1], lit, windows=True), got)
        # a line of text is split at "\n" (and its "\r" taken off), never at another line break
        self.assertEqual(NTC.batch_percent_out("literal\r\n\"/a\x85b\u2028c\"\r\n"), ["literal", "/a\x85b\u2028c"])

    @unittest.skipIf(os.name == "nt", "pwd, the password database, is unix-only")
    def test_home_env_without_a_passwd_entry(self):
        """A review: the unix home probe asked pwd.getpwuid() for the account's home, which raises
        KeyError for a uid with no passwd entry (a container's), so home-env died where the helper
        answers empty (std's home_dir finds none; native/src/plat/fs.rs home). The account's home is
        empty then, and home-env expects the helper's empty answer for an unset HOME. Where there is
        an entry, its home (a lookup that answers, mocked too: this test runs under a uid with no
        entry as well)."""
        d = tempfile.mkdtemp(prefix="ntc-home-")
        self.addCleanup(shutil.rmtree, d, True)
        ctx = NTC.Ctx(d, "")
        answers = {}

        def v(fn, args, changes=None):
            home = changes.get("HOME")
            return home if home is not None else answers.get("unset", "")
        h = mock.Mock(v=v)
        with mock.patch.object(NTC, "WINDOWS", False), \
                mock.patch("pwd.getpwuid", side_effect=KeyError("getpwuid(): uid not found: 4242")):
            self.assertEqual(NTC.account_home(), "")
            self.assertRegex(NTC.l_home_env(h, ctx), r"^set, unset and empty HOME give ")
            # a helper that answers anything but empty there fails the line
            answers["unset"] = "/nowhere"
            with self.assertRaisesRegex(NTC.Fail, r"HOME None: '/nowhere', want ''"):
                NTC.l_home_env(h, ctx)
        acct = os.path.join(d, "acct")
        with mock.patch("pwd.getpwuid", return_value=mock.Mock(pw_dir=acct)) as found:
            self.assertEqual(NTC.account_home(), acct)
        found.assert_called_once_with(os.getuid())

    def test_kit_step(self):
        with open(os.path.join(REPO, "tests", "windows", "kit", "steps.json"), encoding="utf-8") as f:
            steps = {s["id"]: s for s in json.load(f)["steps"]}
        s = steps["native-test"]
        self.assertEqual(s["argv"][4:], ["tools/native-test-check", "--helper",
                                         "{kit}/kit/bin/store-windows-{arch}.exe", "--variant", "{variant}",
                                         "--perl", "{perl}"])
        self.assertEqual(s["mac"], "skip")
        self.assertIn("file:kit/bin/store-windows-{arch}.exe", s["needs"])
        usage = " ".join(NTC.__doc__.split("Usage:")[1].split("\n")[:2])
        for flag in ("--helper", "--variant", "--perl", "--no-vectors", "--only", "--keep"):
            self.assertIn(flag, usage)


class ProbeCounts(unittest.TestCase):
    """X-tools' count wants come from the unplanted copy's own run (AfterClean): the planted
    regex-spans and contract-gates runs must print the clean count plus one (the plan's count the
    clean one), contract-platform the clean item count; a clean run with no PASS line fixes none."""

    CLEAN = {"regex-spans": "REGEX-SPANS: PASS (73 patterns: secret 18)\n",
             "contract-gates": "x\nCONTRACT-GATES: PASS (41 gates, 15 read Perl source: names)\n",
             "contract-platform": "CONTRACT-PLATFORM: PASS (35 items, 11 probes)\n"}
    RIGHT = {"regex-spans": ["COUNT patterns: 74, want 73", "REGEX-SPANS: FAIL (74 patterns: secret 18)"],
             "contract-gates": ["CONTRACT-GATES: FAIL (42 gates, 15 read Perl source)"],
             "contract-platform": ["CONTRACT-PLATFORM: FAIL (35 items, 11 probes)"]}
    WRONG = {"regex-spans": ["COUNT patterns: 74, want 74", "COUNT patterns: 73, want 73",
                             "COUNT patterns: 75, want 73", "REGEX-SPANS: FAIL (73 patterns"],
             "contract-gates": ["CONTRACT-GATES: FAIL (41 gates", "CONTRACT-GATES: FAIL (43 gates"],
             "contract-platform": ["CONTRACT-PLATFORM: FAIL (36 items"]}

    def test_fixed_by_the_clean_run(self):
        with contextlib.redirect_stdout(io.StringIO()):
            plist = {p[0]: p[4] for p in CHK.probes(CHK.brand()["name"])}
        for pid, clean in self.CLEAN.items():
            with self.subTest(pid):
                fixed = [w for w in plist[pid] if isinstance(w, CHK.AfterClean)]
                self.assertTrue(fixed)
                self.assertEqual([w.on("no summary\n") for w in fixed], [None] * len(fixed))
                rxs = [w.on(clean) for w in fixed]
                for line in self.RIGHT[pid]:
                    self.assertTrue(any(re.search(rx, line) for rx in rxs), line)
                for line in self.WRONG[pid]:
                    self.assertFalse(any(re.search(rx, line) for rx in rxs), line)
                # no fixed-text want for the count lines beside them
                self.assertFalse([w for w in plist[pid] if isinstance(w, str) and ("COUNT " in w or ": FAIL \\(" in w)])


class InstalledClaude(unittest.TestCase):
    """X-tools' launcher-flags probe runs in a planted copy under iso_env(), whose fake home has no
    Claude Code: it names the account's newest installed one by path (installed_claudes, oldest
    first), else it is skipped with a NOTE. The respawn-keepset probe runs on a fixture binary, the
    same whatever is installed."""

    def setUp(self):
        p = mock.patch.dict(os.environ)   # these read the folder: CHECK_CLAUDE_VERSIONS unset
        p.start()
        self.addCleanup(p.stop)
        os.environ.pop("CHECK_CLAUDE_VERSIONS", None)

    def probes_with(self, home):
        with mock.patch.object(CHK.isolate, "account_home", return_value=home), \
                contextlib.redirect_stdout(io.StringIO()) as out:
            plist = {p[0]: p[2] for p in CHK.probes(CHK.brand()["name"])}
        return plist, out.getvalue()

    def test_named_by_path(self):
        with tempfile.TemporaryDirectory(prefix="cc-home-") as home:
            vd = os.path.join(home, ".local", "share", "claude", "versions")
            os.makedirs(os.path.join(vd, "2.1.99"))   # a folder is no binary
            for v in ("2.1.10", "2.1.9", "notes.txt"):
                open(os.path.join(vd, v), "w").close()
            got = [os.path.join(vd, v) for v in ("2.1.9", "2.1.10")]
            with mock.patch.object(CHK.isolate, "account_home", return_value=home):
                self.assertEqual(CHK.installed_claudes(), got)
            plist, _ = self.probes_with(home)
            self.assertEqual(plist["launcher-flags"], ["tools/launcher-flags", "--claude", got[1]])
            self.assertTrue(callable(plist["respawn-keepset"]))

    def test_skipped_with_a_note(self):
        with tempfile.TemporaryDirectory(prefix="cc-home-") as home:
            plist, out = self.probes_with(home)
            self.assertNotIn("launcher-flags", plist)
            self.assertTrue(callable(plist["respawn-keepset"]))
            self.assertIn("X-tools: NOTE the launcher-flags probe is skipped", out)

    def test_keepset_probe_needs_no_claude(self):
        """The probe passes on the clean table and reports both planted faults, with no Claude Code
        in the account's home and with CHECK_CLAUDE_VERSIONS naming one that is not there."""
        with tempfile.TemporaryDirectory(prefix="cc-home-") as home, tempfile.TemporaryDirectory(prefix="cc-tree-") as d:
            with mock.patch.object(CHK.isolate, "account_home", return_value=home), \
                    contextlib.redirect_stdout(io.StringIO()):
                probe = {p[0]: p for p in CHK.probes(CHK.brand()["name"])}["respawn-keepset"]
            for rel in ("tools/respawn-keepset", "plugin/helper/lib/restart.pm"):
                os.makedirs(os.path.dirname(os.path.join(d, rel)), exist_ok=True)
                shutil.copy(os.path.join(REPO, rel), os.path.join(d, rel))
            _, _, argv, plant, want, prep = probe
            self.assertIsNone(prep)
            os.environ["CHECK_CLAUDE_VERSIONS"] = "2.1.9"
            code, out = CHK.probe_run(argv, d)
            self.assertEqual(code, 0, out)
            self.assertRegex(out, r"(?m)^respawn-keepset: PASS \(1 checked: ")
            plant(d)
            code, out = CHK.probe_run(argv, d)
            self.assertEqual(code, 1, out)
            self.assertEqual(len(want), 2)
            for w in want:
                self.assertRegex(out, "(?m)" + w)


class ClaudeVersionsOverride(unittest.TestCase):
    """CHECK_CLAUDE_VERSIONS limits installed_claudes() (so X-launcher's launcher-flags and
    respawn-keepset and the X-tools probe of the first) to the versions it names, each installed;
    unset, every installed version counts as before. A bad value stops main before any step."""

    ENV = "CHECK_CLAUDE_VERSIONS"

    def setUp(self):
        st = contextlib.ExitStack()
        self.addCleanup(st.close)
        st.enter_context(mock.patch.dict(os.environ))
        os.environ.pop(self.ENV, None)
        self.home = st.enter_context(tempfile.TemporaryDirectory(prefix="cc-home-"))
        self.vd = os.path.join(self.home, ".local", "share", "claude", "versions")
        os.makedirs(os.path.join(self.vd, "2.1.99"))   # a folder is no binary
        for v in ("2.1.10", "2.1.9", "2.1.11"):
            open(os.path.join(self.vd, v), "w").close()
        st.enter_context(mock.patch.object(CHK.isolate, "account_home", return_value=self.home))

    def p(self, *vs):
        return [os.path.join(self.vd, v) for v in vs]

    def test_set_limits_every_caller(self):
        os.environ[self.ENV] = "2.1.11, 2.1.9"
        self.assertEqual(CHK.claude_versions_override(), ["2.1.9", "2.1.11"])
        self.assertEqual(CHK.installed_claudes(), self.p("2.1.9", "2.1.11"))
        with contextlib.redirect_stdout(io.StringIO()):
            plist = {p[0]: p[2] for p in CHK.probes(CHK.brand()["name"])}
        self.assertEqual(plist["launcher-flags"], ["tools/launcher-flags", "--claude", self.p("2.1.11")[0]])
        self.assertTrue(callable(plist["respawn-keepset"]))   # a fixture binary: no version counts there
        argvs = []
        with mock.patch.object(CHK, "run", lambda argv, label, **kw: argvs.append(list(argv))):
            CHK.x_launcher("phase0", root="/r")
        self.assertEqual(argvs[:2], [["/r/tools/launcher-flags", "--claude", self.p("2.1.11")[0]],
                                     ["/r/tools/respawn-keepset", "--claude", self.p("2.1.9")[0],
                                      "--claude", self.p("2.1.11")[0]]])
        # the planted copies' isolated environment keeps it as it is
        self.assertEqual(CHK.iso_env().get(self.ENV), "2.1.11, 2.1.9")

    def test_unset_counts_every_installed_one(self):
        self.assertIsNone(CHK.claude_versions_override())
        self.assertEqual(CHK.installed_claudes(), self.p("2.1.9", "2.1.10", "2.1.11"))
        self.assertEqual(CHK.installed_claudes({self.ENV: "2.1.9"}), self.p("2.1.9"))
        argvs = []
        with mock.patch.object(CHK, "run", lambda argv, label, **kw: argvs.append(list(argv))):
            CHK.x_launcher("phase0", root="/r")
        self.assertEqual(argvs[:2], [["/r/tools/launcher-flags"], ["/r/tools/respawn-keepset"]])
        self.assertNotIn(self.ENV, CHK.iso_env())

    def test_a_missing_version_is_an_error(self):
        for raw, rx in (("2.1.9,2.1.12", r"Claude Code 2\.1\.12 not installed at "),
                        ("2.1.99", r"Claude Code 2\.1\.99 not installed")):   # a folder, not a binary
            with self.subTest(raw=raw):
                os.environ[self.ENV] = raw
                with self.assertRaisesRegex(CHK.Fail, rx):
                    CHK.installed_claudes()

    def test_an_unknown_form_is_an_error(self):
        for raw, rx in (("", "an empty value or item"), (" ", "an empty value or item"),
                        ("2.1.9,", "an empty value or item"), ("2.1.9,,2.1.10", "an empty value or item"),
                        ("2.1", "'2.1' not a version in x.y.z form"), ("v2.1.9", "'v2.1.9' not a version"),
                        ("２.1.9", "not a version in x.y.z form"), ("2.1.9;2.1.10", "not a version"),
                        ("2.1.9,2.1.9", "2.1.9 named twice")):
            with self.subTest(raw=raw):
                os.environ[self.ENV] = raw
                with self.assertRaisesRegex(CHK.Fail, rx):
                    CHK.installed_claudes()

    def test_main_says_the_versions_or_stops(self):
        os.environ[self.ENV] = "2.1.10"
        with mock.patch.object(CHK, "x_tools", lambda: None), contextlib.redirect_stdout(io.StringIO()) as out:
            self.assertEqual(CHK.main(["selftest"]), 0)
        self.assertIn("tools/check: CHECK_CLAUDE_VERSIONS counts Claude Code 2.1.10; installed but not "
                      "counted: 2.1.9, 2.1.11\n", out.getvalue())
        os.environ[self.ENV] = "2.1.10,2.1.400"
        ran = []
        with mock.patch.object(CHK, "x_tools", lambda: ran.append(1)), \
                contextlib.redirect_stdout(io.StringIO()) as out:
            self.assertEqual(CHK.main(["selftest"]), 2)
        self.assertEqual(ran, [])
        self.assertRegex(out.getvalue(), r"^tools/check: CHECK_CLAUDE_VERSIONS: Claude Code 2\.1\.400 not installed")


if __name__ == "__main__":
    unittest.main()
