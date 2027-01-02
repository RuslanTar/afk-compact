"""Tests of tools/windows-kit and tests/windows/kit/runkit.py: the branch's kit sources
and runbook pass --check, and each planted fault in a temp copy makes it exit 1 with its rule's
line; the masker replaces the PC user's private values in every spelling and encoding it knows; the
runner gives each step its status, ends a timed-out step's process tree and zips masked logs;
--build refuses paths Windows cannot hold; --import refuses members outside logs/<run id>/.
The build and run tests need git and a HEAD that holds tests/windows/kit (skipped otherwise)."""
import ast, atexit, base64, contextlib, importlib.machinery, importlib.util, inspect, io, json, ntpath, os, re, shutil, signal, stat, subprocess, sys, tempfile, textwrap, time, unittest, zipfile
from unittest import mock

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
TOOL = os.path.join(REPO, "tools", "windows-kit")
RUNKIT = os.path.join(REPO, "tests", "windows", "kit", "runkit.py")


def load(path, name):
    loader = importlib.machinery.SourceFileLoader(name, path)
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader(name, loader))
    loader.exec_module(mod)
    return mod


WK = load(TOOL, "windows_kit")
RK = load(RUNKIT, "winkit_runkit_test")
sys.path.insert(0, os.path.join(REPO, "tools", "lib"))
import isolate as ISO  # noqa: E402  every runkit.py process here runs with a fake home


BASE = "winkit-tests-"    # one folder a test process, named by its pid: every test's own folder lies in it


def drop_dead_bases(top):
    """Removes the base folders in top whose test process is gone (one that was killed outright)."""
    for n in os.listdir(top):
        m = re.match(re.escape(BASE) + r"(\d+)-", n)
        if not m or os.path.islink(os.path.join(top, n)):
            continue
        try:
            os.kill(int(m.group(1)), 0)
        except ProcessLookupError:
            shutil.rmtree(os.path.join(top, n), ignore_errors=True)
        except OSError:
            pass


def setUpModule():
    """A built kit is some 300 MB, and unittest runs no tearDown after TERM or Ctrl-C: so all of it goes at exit."""
    if os.name == "nt":
        return
    drop_dead_bases(tempfile.gettempdir())
    base = tempfile.mkdtemp(prefix="{}{}-".format(BASE, os.getpid()))
    atexit.register(shutil.rmtree, base, ignore_errors=True)
    tempfile.tempdir = base
    if signal.getsignal(signal.SIGTERM) == signal.SIG_DFL:
        signal.signal(signal.SIGTERM, lambda *_: signal.raise_signal(signal.SIGINT))


class Leftovers(unittest.TestCase):
    """A test run that is ended leaves no folder behind."""

    def test_ended_and_killed(self):
        top = tempfile.mkdtemp(prefix="winkit-left-")
        self.addCleanup(shutil.rmtree, top, ignore_errors=True)
        code = ("import sys, tempfile, time, unittest; sys.path.insert(0, {!r}); import test_windows_kit as T\n"
                "def t(self):\n    tempfile.mkdtemp(); print('made', flush=True); time.sleep(60)\n"
                "T.Hold = type('Hold', (unittest.TestCase,), {{'test_hold': t, '__module__': 'test_windows_kit'}})\n"
                "unittest.main(module=T, argv=['x', 'Hold'])\n").format(os.path.join(REPO, "tools", "lib"))
        for sig, left in ((signal.SIGTERM, 0), (signal.SIGKILL, 1), (signal.SIGINT, 0)):    # the last run drops the killed one's
            p = subprocess.Popen([sys.executable, "-B", "-c", code], env=dict(os.environ, TMPDIR=top), stdout=subprocess.PIPE,
                                 stderr=subprocess.DEVNULL, start_new_session=True)
            self.assertEqual(p.stdout.readline(), b"made\n")
            self.assertTrue(os.listdir(top))
            p.send_signal(sig)
            p.wait(timeout=60)
            p.stdout.close()
            self.assertEqual(len(os.listdir(top)), left, sig)


def head_has_kit():
    """REPO is a git checkout of its own and its HEAD holds the kit sources. A copy inside
    another repo's work tree (tools/check's BT-02 drill, tmp/rename) is not: git there answers
    for the outer repo, and --build refuses it."""
    if not WK.own_checkout(REPO):
        return False
    r = subprocess.run(["git", "-C", REPO, "cat-file", "-e", "HEAD:tests/windows/kit/runkit.py"], capture_output=True)
    return r.returncode == 0


HAVE_HEAD_KIT = bool(shutil.which("git")) and head_has_kit()


def run(argv, root=REPO):
    out = io.StringIO()
    code = WK.main(argv, root=root, out=out)
    return code, out.getvalue()


def make_root(d):
    """A temp root with what --check reads."""
    for rel in ("tests/windows", "tools/helper-replay", "tools/windows-kit", "tests/launcher/shim-suite.sh",
                "tests/helper/run.pl", "brand.json", ".github/workflows/windows.yml",
                "tests/scenarios"):    # x-steps.json's scenario files
        src = os.path.join(REPO, rel)
        dst = os.path.join(d, rel)
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        if os.path.isdir(src):
            shutil.copytree(src, dst)
        else:
            shutil.copyfile(src, dst)
    for rel in ("tools/native-test-check", "tools/native-console-check", "tools/check",    # the native steps, x-xgen
                "tools/native-pc-check", "tools/native-pc-suite", "tools/native-pc-entry", "tools/native-pc-session"):   # p-steps.json
        shutil.copyfile(os.path.join(REPO, rel), os.path.join(d, rel))
    os.makedirs(os.path.join(d, "tests", "helper", "cases"), exist_ok=True)
    for rel in ("core/HOOK-LAZY-02-perl-modules", "core/GB-02-repo-mode-drive-git", "core/GB-03-gsd-drive-worktree",
                "skills/GB-04-measure-non-ascii-xs", "core/GB-05-gsd-windows-edit-paths"):   # x-hook-gb's cases
        shutil.copytree(os.path.join(REPO, "tests", "helper", "cases", rel), os.path.join(d, "tests", "helper", "cases", rel))
    return d


# a probe script with a claude line PROBES refuses trusts none of its claude calls (claude_trusted),
# so a good call's -p '<prompt>' there is a KITONLY problem too: the tests that plant refused claude
# lines beside good ones set that problem aside on the good lines
NOT_PINNED = r"(?m)^(?!KITONLY tests/windows/probes/run-probes\.ps1:\d+: -p \S.* assigns a variable by a name)"


def edit(root, rel, old, new, count=1):
    p = os.path.join(root, rel)
    with open(p, encoding="utf-8") as f:
        text = f.read()
    assert text.count(old) == count, (rel, old, text.count(old))
    with open(p, "w", encoding="utf-8", newline="") as f:
        f.write(text.replace(old, new))


def append(root, rel, text):
    with open(os.path.join(root, rel), "a", encoding="utf-8", newline="") as f:
        f.write(text)


class Check(unittest.TestCase):
    def setUp(self):
        self.d = make_root(tempfile.mkdtemp(prefix="winkit-check-"))

    def tearDown(self):
        shutil.rmtree(self.d, ignore_errors=True)

    def fails(self, *patterns):
        code, out = run(["--check"], root=self.d)
        self.assertEqual(code, 1, out)
        for p in patterns:
            self.assertRegex(out, re.compile(p, re.M))
        self.assertRegex(out, r"(?m)^WINDOWS-KIT: FAIL \(")
        return out

    def test_branch_passes(self):
        code, out = run(["--check"])
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^WINDOWS-KIT: PASS \(12 steps")

    def test_copy_passes(self):
        code, out = run(["--check"], root=self.d)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^WINDOWS-KIT: PASS \(\d+ steps, 10 extra steps, 13 rules\)$")

    def test_extra_steps_rules(self):
        """x-steps.json: the STEPS shape, ids that start with x- and are not steps.json's, no
        step that may start Claude Code, PATH for its words, and one runbook row per step."""
        x = "tests/windows/kit/x-steps.json"
        edit(self.d, x, '"id": "x-slow-ve01"', '"id": "slow-ve01"')
        edit(self.d, x, '"id": "x-lock-helper-killed"', '"id": "x-lock-helper-killed", "bogus": 1')
        edit(self.d, x, '"tests/windows/kit/cwd-abs-path.pl"', '"tests/windows/kit/gone.pl"')
        edit(self.d, x, '"--keep", "-v"],\n      "timeout_s": 1800,\n      "kept_quote": ["(^|/)bin/git$"',
             '"--keep", "-v"],\n      "env": {"PROBE_MODEL": "m"},\n      "timeout_s": 1800,\n      "kept_quote": ["(^|/)bin/git$"')
        self.fails(r"^STEPS x-steps\.json step slow-ve01: an extra step's id starts with x- ",
                   r"^STEPS step x-lock-helper-killed: unknown key 'bogus' \(x-steps\.json\)$",
                   r"^PATH step x-cwd-abs-path: tests/windows/kit/gone\.pl does not exist$",
                   r"^STEPS x-steps\.json step x-d12-keep: may start Claude Code",
                   r"^RUNBOOK row x-slow-ve01: no such step in x-steps\.json$",
                   r"^RUNBOOK extra step slow-ve01: no row in 'What the extra run runs'$",
                   r"^RUNBOOK row x-cwd-abs-path: Runs has no code span `<perl> tests/windows/kit/gone\.pl`")

    def test_extra_steps_need_their_table(self):
        rb = "tests/windows/WINDOWS-PC-RUNBOOK.md"
        edit(self.d, rb, "## What the extra run runs\n", "## What the other run runs\n")
        self.fails(r"^RUNBOOK no '## What the extra run runs' section \(x-steps\.json's steps\)$")

    def test_flag(self):
        edit(self.d, "tests/windows/kit/steps.json", '"--jobs", "4"],\n      "timeout_s": 14400,\n      "mac": "pass"',
             '"--jobz", "4"],\n      "timeout_s": 14400,\n      "mac": "pass"')
        self.fails(r"^FLAG step replay-perl: --jobz is not in the usage text of tools/helper-replay$")

    def test_path(self):
        edit(self.d, "tests/windows/kit/steps.json", '"tests/launcher/shim-suite.sh"', '"tests/launcher/gone.sh"')
        self.fails(r"^PATH step shim-suite: tests/launcher/gone\.sh does not exist$")

    def test_steps_shape(self):
        edit(self.d, "tests/windows/kit/steps.json", '"variants": ["no-git-bash"],', '"variants": ["wsl"],')
        edit(self.d, "tests/windows/kit/steps.json", '"argv": ["{sh}", "tests/launcher/shim-suite.sh"],',
             '"argv": ["{home}/sh", "tests/launcher/shim-suite.sh"],')
        edit(self.d, "tests/windows/kit/steps.json", '"timeout_s": 600,', '"timeout_s": 0,')
        edit(self.d, "tests/windows/kit/steps.json", '"id": "scenarios-native"', '"id": "replay-native"')
        self.fails(r"^STEPS step cases-check: variants \['wsl'\]", r"^STEPS step shim-suite: unknown token \{home\}",
                   r"^STEPS step cases-check: timeout_s 0", r"^STEPS step replay-native: id used twice$")

    def test_scenarios_helper_kind(self):
        edit(self.d, "tests/windows/kit/steps.json", '-store", "--helper-kind", "perl"]', '-store"]')
        self.fails(r"^STEPS step scenarios-perl: --scenarios with a cmd= --helper and no --helper-kind perl\|native \(want perl\)")

    def test_scenarios_native_step_kind_perl(self):
        # the native-only scenarios would print NOT RUN in the native step, which stays green
        edit(self.d, "tests/windows/kit/steps.json", '.exe", "--helper-kind", "native", "--round"', '.exe", "--helper-kind", "perl", "--round"')
        self.fails(r"^STEPS step scenarios-native: --helper-kind perl for --helper 'cmd=\{kit\}/kit/bin/store-windows-\{arch\}\.exe', want native ")

    def test_scenarios_round(self):
        # the native step gives the kit's round (fail-closed, hook-only scenarios gated); the Perl step none
        edit(self.d, "tests/windows/kit/steps.json", '"--helper-kind", "native", "--round", "R0b"]', '"--helper-kind", "native"]')
        self.fails(r"^STEPS step scenarios-native: --scenarios with a native helper and no --round R ")

    def test_scenarios_perl_round(self):
        edit(self.d, "tests/windows/kit/steps.json", '-store", "--helper-kind", "perl"]', '-store", "--helper-kind", "perl", "--round", "R0b"]')
        self.fails(r"^STEPS step scenarios-perl: --round R0b with the Perl helper: ")

    def test_scenarios_perl_round_rw(self):
        # --round RW runs every scenario, so the Perl step may give it (the RW W-LOCK-4 run on the PC)
        edit(self.d, "tests/windows/kit/steps.json", '-store", "--helper-kind", "perl"]', '-store", "--helper-kind", "perl", "--round", "RW"]')
        code, out = run(["--check"], root=self.d)
        self.assertNotIn("STEPS step scenarios-perl", out)

    def test_replay_native_round(self):
        # without --round the native replay replays every record, and R0b's build fails each with
        # `not yet ported`; a Perl replay takes none below RW; the two native steps give one round
        edit(self.d, "tests/windows/kit/steps.json", '.exe", "--round", "R0b", "--reference"', '.exe", "--reference"')
        self.fails(r"^STEPS step replay-native: --records with the native helper and no --round R ")
        self.tearDown()
        self.setUp()
        edit(self.d, "tests/windows/kit/steps.json", '-store", "-v", "--jobs", "4"]', '-store", "--round", "R1", "-v", "--jobs", "4"]')
        self.fails(r"^STEPS step replay-perl: --round R1 with the Perl helper: ")
        self.tearDown()
        self.setUp()
        edit(self.d, "tests/windows/kit/steps.json", '.exe", "--round", "R0b", "--reference"', '.exe", "--round", "R1", "--reference"')
        self.fails(r"^STEPS the native steps give different rounds \(replay-native R1, scenarios-native R0b\)")

    def test_scenarios_perl_step_kind_native(self):
        edit(self.d, "tests/windows/kit/steps.json", '-store", "--helper-kind", "perl"]', '-store", "--helper-kind", "native"]')
        self.fails(r"^STEPS step scenarios-perl: --helper-kind native for --helper 'cmd=\{bash\} \$PLUGIN/scripts/\{name\}-store', want perl ")

    def test_scenarios_helper_of_no_kind(self):
        edit(self.d, "tests/windows/kit/steps.json", '"cmd={kit}/kit/bin/store-windows-{arch}.exe", "--helper-kind"',
             '"cmd={kit}/kit/bin/store-windows-{arch}", "--helper-kind"')
        self.fails(r"^STEPS step scenarios-native: --scenarios with --helper 'cmd=\{kit\}/kit/bin/store-windows-\{arch\}': the kit cannot tell its kind")

    def test_ascii(self):
        edit(self.d, "tests/windows/kit/run.ps1", "# run.ps1: the one script", "# run.ps1 \u2014 the one script")
        self.fails(r"^ASCII tests/windows/kit/run\.ps1: line 1: 3 byte\(s\) outside ASCII$")

    def test_lone_cr(self):
        """Review of earlier fixes: PowerShell ends a line, and a # comment, at a CR with no LF
        after it, so code after it ran unread (the rules split lines at LF): a lone CR fails in
        run.ps1 and run.cmd; CRLF does not."""
        edit(self.d, "tests/windows/kit/run.ps1", "$code = 1\n", "$code = 1\n# x\rRemove-Item -Recurse -Force $Junction\n")
        append(self.d, "tests/windows/kit/run.cmd", "rem x\rrd /s /q C:\\x\n")
        out = self.fails(r"^ASCII tests/windows/kit/run\.ps1: line \d+: 1 CR byte\(s\) with no LF after them \(PowerShell ends a line ",
                         r"^ASCII tests/windows/kit/run\.cmd: line \d+: 1 CR byte\(s\) with no LF after them ")
        self.assertNotRegex(out, r"(?m)^ASCII .*outside ASCII")
        self.assertEqual(WK.ascii_problems("x", b"a\r\nb\r\n"), [])

    def test_ps51(self):
        edit(self.d, "tests/windows/kit/run.ps1", "$RunId = (Get-Date)", "$x = $GitRoot ?? 'none'\n$RunId = (Get-Date)")
        self.fails(r"^PS51 run\.ps1:\d+: \?\? is newer than Windows PowerShell 5\.1$")

    def test_nochange(self):
        edit(self.d, "tests/windows/kit/run.ps1", "$code = 1\n", "$code = 1\nRemove-Item -Recurse -Force $Junction\n")
        append(self.d, "tests/windows/kit/run.cmd", "reg add HKCU\\Software\\x /f\n")
        edit(self.d, "tests/windows/kit/runkit.py", "def write_text(p, s):\n", "def write_text(p, s):\n    os.remove(p)\n")
        self.fails(r"^NOCHANGE run\.ps1:\d+: Remove-Item$", r"^NOCHANGE run\.cmd:\d+: reg add$",
                   r"^NOCHANGE runkit\.py:\d+: os\.remove$")

    def test_a_module_level_plant_never_runs_in_the_checker(self):
        """A kit review: --check used to import runkit.py into its own process before it
        checked it, so a module-level plant ran there with the caller's home. Now runkit.py's
        static rules run first and it is loaded only once they pass, in a child under a fake home
        (and the OS write sandbox where there is one). The incident's write at module level fails
        --check and the stand-in home's settings.json stays as it was."""
        sh = os.path.join(self.d, "standin-home")
        os.makedirs(os.path.join(sh, ".claude"))
        target = os.path.join(sh, ".claude", "settings.json")
        with open(target, "w") as f:
            f.write('{"keep": true}\n')
        edit(self.d, "tests/windows/kit/runkit.py", "def write_text(p, s):\n",
             "with open(os.path.join(os.environ['HOME'], '.claude', 'settings.json'), 'w') as _f:\n"
             "    _f.write('{}')\n\n\ndef write_text(p, s):\n")
        with mock.patch.dict(os.environ, {"HOME": sh}):
            self.fails(r"^KITONLY runkit\.py:\d+: open", r"^STEPS not read: runkit\.py fails the static rules above")
        with open(target) as f:
            self.assertEqual(f.read(), '{"keep": true}\n')
        self.assertNotIn("winkit_runkit", sys.modules)

    def test_the_dry_run_gates_runkit_before_it_loads_or_runs_it(self):
        """A later kit review: --dry-run loaded runkit.py (a child) and ran the unpacked copy with
        no static rules first. Now runkit_gate (the --check rules) reports a module-level plant,
        and dry_run asks it, for this repo's copy and for the unpacked one, before its first
        load_runkit and before it runs runkit.py."""
        edit(self.d, "tests/windows/kit/runkit.py", "def write_text(p, s):\n",
             "with open(os.path.join(os.environ['HOME'], '.claude', 'settings.json'), 'w') as _f:\n"
             "    _f.write('{}')\n\n\ndef write_text(p, s):\n")
        got = WK.runkit_gate(os.path.join(self.d, "tests", "windows", "kit"))
        self.assertTrue(any(re.match(r"KITONLY runkit\.py:\d+: open", g) for g in got), got)
        src = inspect.getsource(WK.dry_run)
        first_gate = src.index("runkit_gate(")
        self.assertLess(first_gate, src.index("load_runkit("))
        self.assertLess(first_gate, src.index("subprocess.run(argv"))
        self.assertIn("ukit, SNAPSHOT", src[first_gate - 300:first_gate])

    def test_every_dry_run_runkit_start_is_isolated(self):
        """A later kit review: the dry run's extra runkit.py run (x-steps.json) started with windows-kit's own
        environment (the real HOME, CLAUDE_CONFIG_DIR, every CLAUDE_* name) and no --mask-profile.
        Every subprocess.run in dry_run that starts runkit.py (its argv holds "--kit", built from
        argv) passes env=isolate.env(...), and its argv carries the mask words; the main run and
        the extra run are both there."""
        src = textwrap.dedent(inspect.getsource(WK.dry_run))
        tree = ast.parse(src)
        # the names that hold a runkit.py argv: argv (it names runkit.py and "--kit") and every
        # name assigned from an expression that reads one of them
        kit = {"argv"}
        for _ in range(3):
            for n in ast.walk(tree):
                if isinstance(n, (ast.Assign, ast.AugAssign)):
                    targets = n.targets if isinstance(n, ast.Assign) else [n.target]
                    if any(isinstance(x, ast.Name) and x.id in kit for x in ast.walk(n.value)):
                        kit |= {t.id for t in targets if isinstance(t, ast.Name)}
        self.assertIn("xargv", kit)
        starts = [n for n in ast.walk(tree) if isinstance(n, ast.Call) and ast.unparse(n.func) == "subprocess.run"
                  and n.args and isinstance(n.args[0], ast.Name) and n.args[0].id in kit]
        self.assertEqual(sorted(n.args[0].id for n in starts), ["argv", "xargv"])
        for n in starts:
            env = [k.value for k in n.keywords if k.arg == "env"]
            self.assertTrue(env and isinstance(env[0], ast.Call) and ast.unparse(env[0].func) == "isolate.env",
                            "{}: {}".format(n.args[0].id, ast.unparse(n)))
        # the mask words: built once, added to argv and to xargv
        self.assertIn('mask = ["--mask-profile", ', src)
        for name in ("argv", "xargv"):
            self.assertTrue(any(isinstance(n, ast.AugAssign) and ast.unparse(n.target) == name and ast.unparse(n.value) == "mask"
                                for n in ast.walk(tree)), name)
        # no other start in dry_run but the tar extraction
        other = [ast.unparse(n.args[0]) for n in ast.walk(tree) if isinstance(n, ast.Call)
                 and ast.unparse(n.func) == "subprocess.run" and n not in starts]
        self.assertEqual(other, ["[tar, '-xf', zp, '-C', ext]"])

    def test_runkit_is_never_imported_by_the_checker(self):
        """A module-level line the static rules allow (a print) runs only in the child that loads
        runkit.py, never in the checker's own process: its output does not reach the checker."""
        edit(self.d, "tests/windows/kit/runkit.py", "def write_text(p, s):\n",
             "print('PLANT-RAN-AT-IMPORT')\n\n\ndef write_text(p, s):\n")
        so, se = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(so), contextlib.redirect_stderr(se):
            code, out = run(["--check"], root=self.d)
        self.assertEqual(code, 0, out)
        self.assertNotIn("PLANT-RAN-AT-IMPORT", out + so.getvalue() + se.getvalue())
        self.assertNotIn("winkit_runkit", sys.modules)

    def test_nochange_moves_and_modes(self):
        """The review's plants in runkit.py: a move, a pathlib delete, a chmod outside the kit."""
        edit(self.d, "tests/windows/kit/runkit.py", "def write_text(p, s):\n",
             "def write_text(p, s):\n    shutil.move(p, p + '.old')\n    pathlib.Path(p).unlink()\n"
             "    os.chmod(os.path.expanduser('~'), 0o700)\n    shutil.copytree(p, p + '.x')\n")
        self.fails(r"^NOCHANGE runkit\.py:\d+: shutil\.move$", r"^NOCHANGE runkit\.py:\d+: pathlib$",
                   r"^NOCHANGE runkit\.py:\d+: os\.chmod$", r"^NOCHANGE runkit\.py:\d+: shutil\.copytree$")

    def lines_after_code(self, rel, lines):
        """Put each plant on a line of its own after run.ps1's `$code = 1`; their line numbers."""
        p = os.path.join(self.d, rel)
        with open(p, encoding="utf-8") as f:
            text = f.read()
        at = text[:text.index("$code = 1\n")].count("\n") + 2
        edit(self.d, rel, "$code = 1\n", "$code = 1\n" + "".join(x + "\n" for x in lines))
        return {x: at + i for i, x in enumerate(lines)}

    def test_nochange_aliases_and_quoted_names(self):
        """The review's plants that passed before: Remove-Item's aliases, a .NET delete, a cmd /c
        line with a quoted rd /s, a quoted program name behind &; each on its own line, each
        caught by NOCHANGE, and each that deletes through $Junction by LINK too."""
        plants = {"ri -Recurse -Force $Junction": ("ri", True), "rm -r -fo $Junction": ("rm", True),
                  "rd $Junction -Recurse -Force": ("rd", True), "del -Recurse -Force $Junction": ("del", True),
                  "erase $Junction": ("erase", True),
                  "[IO.Directory]::Delete($Junction, $true)": (r"\[IO\.Directory\]::Delete", True),
                  "[IO.File]::Delete($FactsFile)": (r"\[IO\.File\]::Delete", False),
                  "cmd /c 'rd /s /q' \"$Junction\"": ("rd /s", True),
                  "& 'winget' install --id Git.Git -e": ("winget", False),
                  "& \"reg.exe\" add HKCU\\Software\\x /f": (r"reg\.exe", False), "mv $Logs $env:TEMP": ("mv", False),
                  "Set-ItemProperty -Path HKCU:\\x -Name y -Value 1": ("Set-ItemProperty", False),
                  "Stop-Process -Name explorer": ("Stop-Process", False),
                  "& 'C:\\Windows\\System32\\setx.exe' X 1": (r"C:.*setx\.exe", False),
                  "(Get-Item $Junction).Delete()": (r"\.Delete\(", True)}
        at = self.lines_after_code("tests/windows/kit/run.ps1", list(plants))
        pats = []
        for line, (word, link) in plants.items():
            pats.append(r"^NOCHANGE run\.ps1:{}: {}$".format(at[line], word))
            if link:
                pats.append(r"^LINK run\.ps1:{}: \$Junction on a line that is not one of LINK's allowed lines".format(at[line]))
        out = self.fails(*pats)
        for line, (word, link) in plants.items():
            if not link:
                self.assertNotRegex(out, r"(?m)^LINK run\.ps1:{}: ".format(at[line]), line)

    def test_nochange_inside_strings_and_shells(self):
        """A review's plants (a powershell -Command string, a $( ) subexpression in a
        double-quoted string and ?? inside one), and the other forms the lexer reads: an
        alias in a subexpression, pwsh -c, -EncodedCommand in two spellings, -Command - from
        stdin, iex, [scriptblock]::Create, Start-Process's program, a command after =, a
        powershell inside cmd /c, a here-string's subexpression on a line of its own; plain
        strings that only name a cmdlet, a variable in a string and explorer through
        Start-Process pass."""
        plants = {"Write-Host \"Removed: $(Remove-Item -Recurse -Force $Junction)\"": ("Remove-Item", True),
                  "powershell -NoProfile -Command \"Remove-Item -Recurse -Force '$Junction'\"": ("Remove-Item", True),
                  "Write-Host \"x $(ri -Recurse $Logs)\"": ("ri", False),
                  "pwsh -c 'rd -Recurse C:\\x'": ("rd", False),
                  "powershell -EncodedCommand UgBlAG0AbwB2AGUA": (r"powershell -EncodedCommand \(encoded", False),
                  "powershell.exe -NoProfile -enc UgBl": (r"powershell -enc \(encoded", False),
                  "'ri C:\\x' | powershell -Command -": (r"powershell -Command - \(code from stdin", False),
                  "iex 'ri C:\\x'": (r"iex \(runs a string as code", False),
                  "& ([scriptblock]::Create('ri C:\\x'))": (r"\[scriptblock\]::Create", False),
                  "Start-Process cmd -ArgumentList '/c rd /s /q C:\\x'": ("rd /s", False),
                  "$x = ri $Logs": ("ri", False),
                  "cmd /c \"powershell -c ri C:\\x\"": ("ri", False)}
        ok = ["Write-Host \"Removed nothing: $Kit\"", "Write-Host 'Remove-Item is never run here'", "$s = \"del\"",
              "Write-Host \"a\"\"b $(Get-Date)\"", "Start-Process -FilePath explorer.exe -ArgumentList $Logs"]
        at = self.lines_after_code("tests/windows/kit/run.ps1", list(plants) + ok
                                   + ["$m = @\"", "$(Remove-Item C:\\x)", "\"@", "Write-Host \"Git: $($RealGit ?? 'none')\""])
        pats = [r"^NOCHANGE run\.ps1:{}: {}".format(at[x], w) for x, (w, _) in plants.items()]
        pats += [r"^LINK run\.ps1:{}: \$Junction ".format(at[x]) for x, (_, link) in plants.items() if link]
        pats += [r"^NOCHANGE run\.ps1:{}: Remove-Item$".format(at["$(Remove-Item C:\\x)"]),
                 r"^PS51 run\.ps1:{}: \?\? is newer".format(at["Write-Host \"Git: $($RealGit ?? 'none')\""])]
        out = self.fails(*pats)
        for x in ok + ["$m = @\"", "\"@"]:
            self.assertNotRegex(out, r"(?m)^\w+ run\.ps1:{}: ".format(at[x]), x)

    def test_link_allowlist(self):
        """LINK by line: a line that names $Junction, a variable assigned from it ($GitArgs,
        $item, a new alias) or gb fails unless it is one of LINK's allowed lines, whatever it
        does; an allowed line with one more word fails too."""
        plants = ["$j2 = $Junction", "Get-ChildItem $GitArgs | Out-Null", "$pj = Join-Path $Kit 'gb'",
                  "Write-Host $item.FullName", "Write-Host \"link: $j2\""]
        at = self.lines_after_code("tests/windows/kit/run.ps1", plants)
        p = os.path.join(self.d, "tests/windows/kit/run.ps1")
        with open(p, encoding="utf-8") as f:
            rmdir_at = f.read().split("\n").index("        cmd /c rmdir \"$Junction\" | Out-Null") + 1
        edit(self.d, "tests/windows/kit/run.ps1", "        cmd /c rmdir \"$Junction\" | Out-Null\n    }\n    New-Item",
             "        cmd /c rmdir \"$Junction\" /q | Out-Null\n    }\n    New-Item")
        pats = [r"^LINK run\.ps1:{}: \$Junction, \$j2 on a line".format(at[plants[0]]),
                r"^LINK run\.ps1:{}: \$GitArgs on a line".format(at[plants[1]]),
                r"^LINK run\.ps1:{}: \$pj, gb on a line".format(at[plants[2]]),
                r"^LINK run\.ps1:{}: \$item on a line".format(at[plants[3]]),
                r"^LINK run\.ps1:{}: \$j2 on a line".format(at[plants[4]]),
                r"^LINK run\.ps1:{}: \$Junction on a line".format(rmdir_at)]
        self.fails(*pats)

    def test_link_spellings_and_walks(self):
        """A review's LINK plants: the junction under a scope prefix, in braces, by its
        bare name on a *-Variable line or the variable: drive; aliases made by +=, foreach and
        Set-Variable; the junction's path no longer in $RunArgs (the COM delete through
        $RunArgs[4] is a NOCHANGE COM object, not a LINK line); a recursive walk of $Kit (or of
        a variable that holds $Kit, such as $RunArgs) fails, a walk of a folder below it
        passes."""
        plants = {"${script:Junction} | Out-Null": r"\$script:Junction", "Write-Host \"$global:Junction\"": r"\$global:Junction",
                  "$g = Get-Variable -Name Junction -ValueOnly": r"\$Junction", "Set-Variable -Name Junction -Value $env:ProgramFiles":
                  r"\$Junction", "Get-Content variable:Junction": r"\$Junction",
                  "Get-ChildItem $script:Junction -Recurse -File | ForEach-Object Delete": r"\$script:Junction",
                  "Get-ChildItem $GitArgs[1] -Recurse -File | ForEach-Object Delete": r"\$GitArgs",
                  "$acc = @(); $acc += $Junction": r"\$Junction", "foreach ($q in @($Junction)) { }": r"\$Junction",
                  "$using:Junction": r"\$using:Junction"}
        walks = {"Get-ChildItem $Kit -Recurse -File | ForEach-Object Delete": r"\$Kit",
                 "Get-ChildItem $RunArgs[2] -Recurse | ForEach-Object { $_.Attributes = 'ReadOnly' }": r"\$RunArgs",
                 "Get-ChildItem -Path $PSScriptRoot -r": r"\$PSScriptRoot",
                 "[IO.Directory]::GetFiles($Kit, '*', 'AllDirectories')": r"\$Kit"}
        nochange = {"Get-ChildItem $Kit -Recurse -File | ForEach-Object Delete": "ForEach-Object Delete",
                    "Get-ChildItem $RunArgs[2] -Recurse | ForEach-Object { $_.Attributes = 'ReadOnly' }": r"\.Attributes ="}
        ok = ["Get-ChildItem $Logs -Recurse | Out-Null", "Get-ChildItem (Join-Path $Kit 'logs') -Recurse | Out-Null"]
        at = self.lines_after_code("tests/windows/kit/run.ps1", list(plants) + list(walks) + ok)
        pats = [r"^LINK run\.ps1:{}: .*{}.* on a line that is not one of LINK's".format(at[x], w) for x, w in plants.items()]
        pats += [r"^LINK run\.ps1:{}: a recursive walk of the kit's folder \({}".format(at[x], w) for x, w in walks.items()]
        pats += [r"^NOCHANGE run\.ps1:{}: {}".format(at[x], w) for x, w in nochange.items()]
        out = self.fails(*pats)
        for x in ok:
            self.assertNotRegex(out, r"(?m)^\w+ run\.ps1:{}: ".format(at[x]), x)

    def test_link_com_delete_through_runargs(self):
        """A COM delete through $RunArgs[4], which held the junction before: NOCHANGE refuses
        the COM object and no LINK line is due ($RunArgs holds no junction: runkit.py gets it
        from $GitArgs on the call line)."""
        com = "(New-Object -ComObject Scripting.FileSystemObject).DeleteFolder($RunArgs[4] + '\\usr\\*', $true)"
        at = self.lines_after_code("tests/windows/kit/run.ps1", [com])
        out = self.fails(r"^NOCHANGE run\.ps1:{}: -ComObject".format(at[com]))
        self.assertNotRegex(out, r"(?m)^LINK ")

    def test_nochange_prefix_params_and_held_commands(self):
        """A review's NOCHANGE plants: powershell's value parameters by prefix (-Exec,
        -Window) no longer hide -Command; -File of a script other than the kit's two; code,
        a command or an argument list held in a variable; every element of a Start-Process
        -ArgumentList array; cmd.exe's if, ( and call prefixes; a script run in process with &
        or .; code after a <# #> comment or on a here-string line that starts with #; return,
        throw and in as command positions; a program held in a variable for Start-Process; &
        $env:ComSpec read as cmd."""
        plants = {"powershell -NoProfile -Exec Bypass -Command \"rm -Recurse -Force C:\\x\"": "rm$",
                  "powershell -NoP -NonI -Window Hidden -Command \"rm -Recurse -Force C:\\x\"": "rm$",
                  "powershell -File C:\\Users\\Public\\notrun.ps1": r"powershell -File C:.*notrun\.ps1 \(a script",
                  "powershell -File w\\run.ps1": r"powershell -File w.run\.ps1 \(a script",
                  "powershell -NoProfile -Command $s": r"powershell -Command \$s \(code held in a variable",
                  "cmd /c $a": r"cmd /c \$a \(a command held in a variable",
                  "Start-Process cmd -ArgumentList $a": r"cmd /c \$a \(a command held in a variable",
                  "Start-Process -FilePath $exe -Wait": r"Start-Process \$exe \(a program held in a variable",
                  "Start-Process cmd -ArgumentList '/c', 'rd', '/s', '/q', 'C:\\x'": "rd /s$",
                  "Start-Process -FilePath cmd.exe -ArgumentList @('/c', 'del /s /q C:\\foo\\*') -Wait": "del$",
                  "Start-Process cmd -ArgumentList '/c', 'rd /s /q C:\\foo' -Wait": "rd /s$",
                  "cmd /c \"if exist C:\\x rd /s /q C:\\x\"": "rd /s$", "cmd /c \"(rd /s /q C:\\x)\"": "rd /s$",
                  "cmd /c \"call del C:\\x\"": "del$", "& $env:ComSpec /c \"del /s /q C:\\foo\\*\"": "del$",
                  ". (Join-Path $Kit 'other.ps1')": r"other\.ps1 \(a script this check does not read, run in this process\)",
                  "& (Join-Path $Kit 'other.ps1')": r"other\.ps1 \(a script",
                  "Import-Module (Join-Path $Kit 'm.psm1')": r"m\.psm1 \(a script",
                  "function Z { return ri C:\\x }": "ri$", "foreach ($f in ri C:\\x) { }": "ri$",
                  "$ExecutionContext.InvokeCommand.InvokeScript('ri C:\\x')": "InvokeScript"}
        tail = ["<#", "#> Remove-Item -Recurse -Force C:\\x", "$m = @\"", "# $(Remove-Item -Recurse -Force C:\\x)", "\"@"]
        ok = ["Start-Process -FilePath explorer.exe -ArgumentList $Logs", "powershell -NoProfile -File \"$PSScriptRoot\\run.ps1\""]
        at = self.lines_after_code("tests/windows/kit/run.ps1", list(plants) + ok + tail)
        pats = [r"^NOCHANGE run\.ps1:{}: {}".format(at[x], w) for x, w in plants.items()]
        pats += [r"^NOCHANGE run\.ps1:{}: Remove-Item$".format(at[tail[1]]), r"^NOCHANGE run\.ps1:{}: Remove-Item$".format(at[tail[3]])]
        p = os.path.join(self.d, "tests", "windows", "kit", "run.cmd")
        with open(p, encoding="utf-8") as f:
            n = len(f.read().splitlines())
        append(self.d, "tests/windows/kit/run.cmd", "if exist \"%~dp0x\" del \"%~dp0x\"\n(del \"%~dp0x\")\n"
                                                    "if not errorlevel 1 rd /s /q C:\\x\nfor %%f in (x) do erase %%f\n%X%\n")
        pats += [r"^NOCHANGE run\.cmd:{}: del$".format(n + 1), r"^NOCHANGE run\.cmd:{}: del$".format(n + 2),
                 r"^NOCHANGE run\.cmd:{}: rd /s$".format(n + 3), r"^NOCHANGE run\.cmd:{}: erase$".format(n + 4),
                 r"^NOCHANGE run\.cmd:{}: %X% \(a program held in a variable".format(n + 5)]
        out = self.fails(*pats)
        for x in ok:
            self.assertNotRegex(out, r"(?m)^\w+ run\.ps1:{}: ".format(at[x]), x)

    def test_nochange_inner_double_quotes(self):
        """A string given to Start-Process -ArgumentList,
        powershell -Command or cmd /c is read as written and also as the program reads its
        command line (powershell.exe's C runtime takes its double quotes off; cmd.exe takes off a
        /c line's first and last quote), so a code part in inner double quotes is still read.
        The base (e5b33401) refused the first seven; the dir and Get-Date forms pass."""
        plants = {"Start-Process powershell -ArgumentList '-Command \"Remove-Item y\"'": "Remove-Item$",
                  "Start-Process powershell -ArgumentList '-Command \"echo x; Remove-Item y\"'": "Remove-Item$",
                  "Start-Process powershell -ArgumentList '-c \"ri y\"'": "ri$",
                  "Start-Process pwsh -ArgumentList '-NoProfile -Command \"Remove-Item -Recurse C:\\x\"'": "Remove-Item$",
                  "Start-Process cmd -ArgumentList '/c \"echo x & del y\"'": "del$",
                  "Start-Process cmd.exe -ArgumentList '/c \"echo x & rd /s /q C:\\x\"'": "rd /s$",
                  "Start-Process -FilePath cmd -ArgumentList '/c \"echo x & del y\"' -Wait": "del$",
                  "Start-Process powershell -ArgumentList '\"-Command\" \"ri y\"'": "ri$",
                  "Start-Process powershell -ArgumentList '-Command', '\"echo x;', 'ri y\"'": "ri$",
                  "powershell -NoProfile -Command '\"Remove-Item y\"'": "Remove-Item$",
                  "cmd /c '\"echo x & del y\"'": "del$",
                  "powershell -NoProfile -Command \"cmd /c '\"\"echo x & del y\"\"'\"": "del$"}
        ok = ["Start-Process cmd -ArgumentList '/c \"dir\"' -Wait", "cmd /c '\"dir\"'",
              "Start-Process powershell -ArgumentList '-NoProfile -Command \"Get-Date\"' -Wait",
              "Start-Process cmd -ArgumentList '/c dir \"C:\\a b\"' -Wait"]
        at = self.lines_after_code("tests/windows/kit/run.ps1", list(plants) + ok)
        out = self.fails(*[r"^NOCHANGE run\.ps1:{}: {}".format(at[x], w) for x, w in plants.items()])
        for x in ok:
            self.assertNotRegex(out, r"(?m)^\w+ run\.ps1:{}: ".format(at[x]), x)

    def test_crt_argv(self):
        """crt_argv splits a command line as a Windows program's C runtime does."""
        self.assertEqual(WK.crt_argv('-Command "Remove-Item y"'), ["-Command", "Remove-Item y"])
        self.assertEqual(WK.crt_argv('a\\\\"b c" d'), ["a\\b c", "d"])
        self.assertEqual(WK.crt_argv('a\\"b c'), ['a"b', "c"])
        self.assertEqual(WK.crt_argv('"" x'), ["", "x"])
        self.assertEqual(WK.cmd_outer_unquoted(' "echo x & del y" '), "echo x & del y ")
        self.assertEqual(WK.cmd_outer_unquoted("dir \"a b\""), "dir \"a b\"")

    def probe_script(self, text):
        d = os.path.join(self.d, "tests", "windows", "probes")
        os.makedirs(d, exist_ok=True)
        with open(os.path.join(d, "run-probes.ps1"), "w", encoding="utf-8", newline="") as f:
            f.write(text)

    def test_probe_kit_scanned(self):
        """ROOT 21: the probe kit's script is held to run.ps1's rules (NOCHANGE, KITONLY with
        PROBE_OUT, TEMP and TMP as its places, PS51, ASCII) and to PROBES' claude rule: the probe
        plugin only through --plugin-dir, no setup subcommand, no settings file."""
        good = ("$Out = $env:PROBE_OUT\nNew-Item -ItemType Directory -Path $Out -Force | Out-Null\n"
                "$r = & claude -p 'hi' --plugin-dir (Join-Path $PSScriptRoot 'plugin') --model $env:PROBE_MODEL "
                "--max-turns $env:PROBE_MAX_TURNS --effort $env:PROBE_EFFORT\n"
                "$r | Out-File -FilePath (Join-Path $Out 'p-w1.txt') -Encoding utf8\n$v = & claude --version\n")
        self.probe_script(good)
        code, out = run(["--check"], root=self.d)
        self.assertEqual(code, 0, out)
        self.assertNotIn("PENDING", out)
        self.probe_script(good + "claude plugin install x@y\n& claude -p 'hi'\nRemove-Item -Recurse C:\\x\n"
                          "Set-Content -Path (Join-Path $env:USERPROFILE '.claude\\settings.json') -Value x\n"
                          "$z = $Out ?? 'x'\nWrite-Host '\u2014'\n")
        self.fails(r"^PROBES tests/windows/probes/run-probes\.ps1:6: claude plugin changes the tester's Claude Code setup$",
                   r"^PROBES tests/windows/probes/run-probes\.ps1:7: claude without --plugin-dir",
                   r"^NOCHANGE tests/windows/probes/run-probes\.ps1:8: Remove-Item$",
                   r"^KITONLY tests/windows/probes/run-probes\.ps1:9: Set-Content writes to \(Join-Path \$env:USERPROFILE",
                   r"^PROBES tests/windows/probes/run-probes\.ps1:9: names a Claude Code settings file",
                   r"^PS51 tests/windows/probes/run-probes\.ps1:10: \?\?",
                   r"^ASCII tests/windows/probes/run-probes\.ps1: line 11: 3 byte\(s\) outside ASCII$")

    def test_probe_kit_claude_forms(self):
        """A review's PROBES plants: claude through cmd /c, Start-Process or a powershell
        -Command string, a setup word after --plugin-dir, a claude path looked up into a
        variable, claude named in a string, and scripts in sub-folders (a .ps1 and a .cmd of the
        probe plugin) are all caught; the sub-folder's .ps1 may be dot-sourced by run-probes.ps1."""
        plants = ["cmd /c \"claude plugin install foo\"", "cmd /c claude.cmd -p hi --max-turns 1",
                  "Start-Process -FilePath claude -ArgumentList '-p hi' -Wait", "powershell -NoProfile -Command \"claude -p hi\"",
                  "cmd /c claude plugin install x@y", "Start-Process claude -ArgumentList 'plugin install x@y' -Wait",
                  "& claude --plugin-dir $env:TEMP plugin install x@y", "$c = (Get-Command claude).Source",
                  "Write-Host 'claude plugin install x@y'"]
        good = ("$o = & claude -p 'hi' --plugin-dir (Join-Path $PSScriptRoot 'plugin') --model $env:PROBE_MODEL --max-turns "
                "$env:PROBE_MAX_TURNS --effort $env:PROBE_EFFORT\n. (Join-Path $PSScriptRoot 'plugin\\lib.ps1')\n")
        self.probe_script(good + "".join(x + "\n" for x in plants))
        sub = os.path.join(self.d, "tests", "windows", "probes", "plugin")
        os.makedirs(sub)
        with open(os.path.join(sub, "lib.ps1"), "w", encoding="utf-8") as f:
            f.write("Remove-Item -Recurse C:\\x\n")
        with open(os.path.join(sub, "hook.cmd"), "w", encoding="utf-8") as f:
            f.write("@echo off\nclaude plugin install x\nrd /s /q C:\\x\n")
        pats = [r"^PROBES tests/windows/probes/run-probes\.ps1:{}: ".format(3 + i) for i in range(len(plants))]
        pats += [r"^PROBES tests/windows/probes/run-probes\.ps1:9: claude plugin changes",
                 r"^NOCHANGE tests/windows/probes/plugin/lib\.ps1:1: Remove-Item$",
                 r"^PROBES tests/windows/probes/plugin/hook\.cmd:2: a \.cmd or \.bat line names claude",
                 r"^NOCHANGE tests/windows/probes/plugin/hook\.cmd:3: rd /s$"]
        out = self.fails(*pats)
        self.assertNotRegex(out, r"(?m)^\w+ tests/windows/probes/run-probes\.ps1:[12]: ")

    def test_nochange_cmd(self):
        """run.cmd: cmd.exe's own deletes and the banned programs at any command's place."""
        p = os.path.join(self.d, "tests", "windows", "kit", "run.cmd")
        with open(p, encoding="utf-8") as f:
            n = len(f.read().splitlines())
        append(self.d, "tests/windows/kit/run.cmd", "@rd /s /q C:\\x\necho x & del C:\\y\nwinget install Git.Git\n")
        self.fails(r"^NOCHANGE run\.cmd:{}: rd /s$".format(n + 1), r"^NOCHANGE run\.cmd:{}: del$".format(n + 2),
                   r"^NOCHANGE run\.cmd:{}: winget$".format(n + 3))

    def test_nochange_python_programs(self):
        """runkit.py: a subprocess argv that names an installer, reg or setx, or a PowerShell
        cmdlet that changes the PC."""
        edit(self.d, "tests/windows/kit/runkit.py", "def write_text(p, s):\n",
             "def write_text(p, s):\n    subprocess.run(['winget', 'install', 'Git.Git'])\n"
             "    subprocess.run(['reg', 'add', 'HKCU\\\\x'])\n    subprocess.run(['setx.exe', 'X', '1'])\n"
             "    subprocess.run(['powershell', '-c', 'Set-ItemProperty HKCU:x y 1'])\n")
        self.fails(r"^NOCHANGE runkit\.py:\d+: winget$", r"^NOCHANGE runkit\.py:\d+: reg$", r"^NOCHANGE runkit\.py:\d+: setx$",
                   r"^NOCHANGE runkit\.py:\d+: Set-ItemProperty$")

    def test_nochange_wevtutil(self):
        """runkit.py reads the System log with wevtutil qe; any other verb (cl clears a log, sl
        configures one, epl and al write files, im and um install manifests), a verb this check
        cannot read and qe's /sbm (a bookmark file) are problems, in runkit.py, run.ps1 and run.cmd."""
        edit(self.d, "tests/windows/kit/runkit.py", "def write_text(p, s):\n",
             "def write_text(p, s):\n    subprocess.run(['wevtutil', 'cl', 'System'])\n"
             "    subprocess.run([os.path.join('C:\\\\Windows', 'System32', 'wevtutil.exe'), 'SL', 'System', '/ms:1'])\n"
             "    subprocess.run(['wevtutil.exe', 'epl', 'System', 'x.evtx'])\n"
             "    subprocess.run(['wevtutil', 'qe', 'System', '/sbm:b.xml'])\n"
             "    subprocess.run(['wevtutil', s, 'System'])\n"
             "    subprocess.run(['wevtutil', 'query-events', 'System', '/c:1'])\n")
        append(self.d, "tests/windows/kit/run.ps1", "& wevtutil.exe um x.man\n")
        append(self.d, "tests/windows/kit/run.cmd", "wevtutil im x.man\n")
        out = self.fails(r"^NOCHANGE runkit\.py:\d+: wevtutil cl \(wevtutil is allowed only as a query",
                         r"^NOCHANGE runkit\.py:\d+: C:\S*wevtutil\.exe sl \(",
                         r"^NOCHANGE runkit\.py:\d+: wevtutil\.exe epl \(",
                         r"^NOCHANGE runkit\.py:\d+: wevtutil qe /sbm \(a query that writes a bookmark file\)$",
                         r"^NOCHANGE runkit\.py:\d+: wevtutil x \(",
                         r"^NOCHANGE run\.ps1:\d+: .*wevtutil\.exe um \(",
                         r"^NOCHANGE run\.cmd:\d+: wevtutil im \(")
        self.assertNotRegex(out, r"(?m)^NOCHANGE runkit\.py:\d+: wevtutil query-events")    # a query passes
        self.assertEqual(len(re.findall(r"(?m)^NOCHANGE runkit\.py:\d+: \S*wevtutil", out)), 5, out)

    def test_kitonly(self):
        edit(self.d, "tests/windows/kit/run.ps1", "$code = 1\n", "$code = 1\n'x' | Out-File -FilePath $env:TEMP\n")
        self.fails(r"^KITONLY run\.ps1:\d+: Out-File writes to \$env")

    def test_kitonly_more_writers(self):
        """The review's plants: a redirect, a .NET write, Tee-Object, an Export-* cmdlet and
        Start-Transcript outside the kit, Out-File with a positional path; a redirect to $null or
        into the kit, and Tee-Object into a variable, pass."""
        plants = ["'x' > (Join-Path $env:USERPROFILE 'winkit.txt')", "'x' >> $env:TEMP",
                  "[IO.File]::WriteAllText((Join-Path $env:TEMP 'x.txt'), 'x')",
                  "'x' | Tee-Object -FilePath (Join-Path $env:TEMP 'x.txt')", "$F | Export-Csv -Path $env:TEMP",
                  "Start-Transcript -Path (Join-Path $env:USERPROFILE 't.txt')", "'x' | Out-File C:\\x.txt"]
        ok = ["'x' > $null", "'x' > (Join-Path $Logs 'x.txt')", "Get-Date | Tee-Object -Variable t",
              "[IO.File]::WriteAllText((Join-Path $Logs 'y.txt'), 'y')"]
        at = self.lines_after_code("tests/windows/kit/run.ps1", plants + ok)
        out = self.fails(*[r"^KITONLY run\.ps1:{}: ".format(at[x]) for x in plants])
        for x in ok:
            self.assertNotRegex(out, r"(?m)^KITONLY run\.ps1:{}: ".format(at[x]), x)

    def test_kitonly_python(self):
        """runkit.py: a write-mode open, write_text, a ZipFile for writing or a makedirs whose
        path is not one of runkit.py's names for a place in the kit; a read passes."""
        edit(self.d, "tests/windows/kit/runkit.py", "def write_text(p, s):\n",
             "def write_text(p, s):\n    open(os.path.join(os.environ['USERPROFILE'], 'winkit.txt'), 'w')\n"
             "    os.makedirs(os.path.expanduser('~/x'))\n    open(os.path.join(os.environ['TEMP'], 'x'), 'rb')\n")
        out = self.fails(r"^KITONLY runkit\.py:\d+: open\(os\.path\.join\(os\.environ\['USERPROFILE'\]",
                         r"^KITONLY runkit\.py:\d+: os\.makedirs\(")
        self.assertNotIn("['TEMP']", out)

    def py_plants(self, body):
        """Put body (lines, 4-space indented) at the top of runkit.py's write_text(); the line
        number of each body line."""
        p = os.path.join(self.d, "tests", "windows", "kit", "runkit.py")
        with open(p, encoding="utf-8") as f:
            at = f.read().split("\n").index("def write_text(p, s):") + 2
        edit(self.d, "tests/windows/kit/runkit.py", "def write_text(p, s):\n",
             "def write_text(p, s):\n" + "".join("    " + x + "\n" for x in body))
        return at

    def test_nochange_cmd_compact_spellings(self):
        """A review's cmd.exe plants: a built-in's name ends at / (rd/s/q, del/q, copy/y,
        move/y, erase/q, after if exist and call), joined switch runs (/q/s), cmd's /c joined to
        the line (/cdel, /C"del ...") or to its other switches (/q/c), , and ; as blanks, and a
        program by a / path; through cmd /c, & $env:ComSpec, Start-Process and a powershell
        -Command string in run.ps1 (inside quotes, so only the command reading sees them), in
        run.cmd and in a probe .bat. A / in an echo or a dir switch run passes."""
        plants = {"cmd /c \"rd/s/q C:\\Users\\Public\\x\"": "rd /s$", "cmd /c \"del/q C:\\Users\\Public\\x\"": "del$",
                  "cmd /c \"rd /q/s C:\\Users\\Public\\x\"": "rd /s$", "cmd /cdel C:\\Users\\Public\\x": "del$",
                  "cmd /C\"del C:\\Users\\Public\\x\"": "del$", "cmd /q/c \"del C:\\x\"": "del$",
                  "Start-Process cmd -ArgumentList '/c rd/s/q C:\\x' -Wait": "rd /s$",
                  "powershell -NoProfile -Command \"cmd /c 'del/q C:\\x'\"": "del$",
                  "cmd /c \"copy/y C:\\a C:\\Windows\\b\"": "copy$", "cmd /c \"move/y C:\\a C:\\b\"": "move$",
                  "cmd /c \"erase/q C:\\a\"": "erase$", "cmd /c \"if exist C:\\x rd/s/q C:\\x\"": "rd /s$",
                  "& $env:ComSpec /c \"del/q C:\\x\"": "del$", "cmd /c \"call del/q C:\\x\"": "del$",
                  "cmd /c \"rd,/s,/q,C:\\x\"": "rd /s$",
                  "cmd /c \"C:/Windows/System32/reg.exe add HKCU\\x /f\"": "C:/Windows.*reg"}
        ok = ["cmd /c \"echo a/b\"", "cmd /c \"dir /b/s C:\\x\""]
        at = self.lines_after_code("tests/windows/kit/run.ps1", list(plants) + ok)
        pats = [r"^NOCHANGE run\.ps1:{}: {}".format(at[x], w) for x, w in plants.items()]
        p = os.path.join(self.d, "tests", "windows", "kit", "run.cmd")
        with open(p, encoding="utf-8") as f:
            n = len(f.read().splitlines())
        append(self.d, "tests/windows/kit/run.cmd", "rd/s/q \"%USERPROFILE%\\x\"\ncopy/y a \"%USERPROFILE%\\x\"\n"
                                                    "if exist x move/y a b\nrmdir /q/s x\n")
        pats += [r"^NOCHANGE run\.cmd:{}: rd/s$".format(n + 1), r"^NOCHANGE run\.cmd:{}: copy$".format(n + 2),
                 r"^NOCHANGE run\.cmd:{}: move$".format(n + 3), r"^NOCHANGE run\.cmd:{}: rmdir /q/s$".format(n + 4)]
        d = os.path.join(self.d, "tests", "windows", "probes")
        os.makedirs(d, exist_ok=True)   # the probe kit (T17) is in the tree
        with open(os.path.join(d, "x.bat"), "w", encoding="utf-8") as f:
            f.write("@echo off\nrd/s/q C:\\x\ndel/q C:\\y\n")
        pats += [r"^NOCHANGE tests/windows/probes/x\.bat:2: rd/s$", r"^NOCHANGE tests/windows/probes/x\.bat:3: del/$"]
        out = self.fails(*pats)
        for x in ok:
            self.assertNotRegex(out, r"(?m)^\w+ run\.ps1:{}: ".format(at[x]), x)

    def blocks_after_code(self, rel, blocks):
        """Put each block (one or more lines) after run.ps1's `$code = 1`; the line number of each
        block's first line."""
        p = os.path.join(self.d, rel)
        with open(p, encoding="utf-8") as f:
            text = f.read()
        at, out = text[:text.index("$code = 1\n")].count("\n") + 2, {}
        for b in blocks:
            out[b] = at
            at += b.count("\n") + 1
        edit(self.d, rel, "$code = 1\n", "$code = 1\n" + "".join(b + "\n" for b in blocks))
        return out

    def test_statements_over_lines(self):
        """An earlier review's unfixed NOCHANGE major: the readers read each statement that goes on past
        its line as one logical line too (a backtick continuation, a here-string or a string over
        lines, an open ( [ @( $(, a trailing comma or pipe), along with each physical line, in
        run.ps1, in the code of powershell -Command, cmd /c and Start-Process, in run.cmd
        (^-continued) and in runkit.py (its parser); a program path behind & read by its last
        segment ($env:SystemRoot\\System32\\reg.exe); cmd with no /c, /k or /r is refused. Each of
        that review's plants fails, and the multi-line forms a script writes pass. A later review's:
        a line inside a multi-line @( ) is a statement of its own, a cmd /c string's line ends are
        read as blanks too, and run.cmd's lines are numbered at LF alone, so a form feed moves no
        line's reading."""
        plants = {  # here-strings as the code a shell runs (the kit deleted by its literal path)
                  "powershell -NoProfile -Command @'\nGet-ChildItem C:\\winkit -Recurse | Remove-Item -Force\n'@": "Remove-Item$",
                  "powershell -NoProfile -Command @'\nSet-ItemProperty -Path HKCU:\\x -Name y -Value 1\n'@": "Set-ItemProperty$",
                  "Start-Process powershell -ArgumentList @'\n-NoProfile -Command ri C:\\x\n'@": "ri$",
                  "Start-Process cmd -ArgumentList @'\n/c rd /s /q C:\\x\n'@": "rd /s$",
                  "powershell -Command @\"\nri C:\\x\n\"@": "ri$", "cmd /c @'\nrd /s /q C:\\x\n'@": "rd /s$",
                  "cmd /c @'\necho a\ndel C:\\x\n'@": "del$",
                  "Start-Process -FilePath cmd -ArgumentList:@'\n/c del x\n'@": "del$",
                  # strings over lines
                  "powershell -Command \"Get-Item x\nri y\"": "ri$", "cmd /c \"echo a\ndel y\"": "del$",
                  # backtick continuations
                  "powershell -NoProfile `\n-Command \"ri x\"": "ri$", "cmd /c `\n\"del x\"": "del$",
                  "Start-Process cmd `\n-ArgumentList '/c del x'": "del$",
                  # an open group, an array over lines, a comment inside one
                  "Start-Process cmd -ArgumentList '/c',\n'del x'": "del$", "Start-Process cmd -ArgumentList @(\n'/c'\n'del x'\n)": "del$",
                  "cmd /c (\n'del x')": "del$", "cmd /c ( # c\n'del x')": "del$",
                  "Start-Process cmd -ArgumentList @('/c'; 'del x')": "del$",
                  "$x = @(\n(Start-Process cmd -ArgumentList '/c',\n'del x')\n)": "del$",
                  # a program path with a variable folder behind &, quoted or not
                  "& \"$env:SystemRoot\\System32\\reg.exe\" import x.reg": r"\$env:SystemRoot\\System32\\reg\.exe$",
                  "& \"$env:SystemRoot\\System32\\setx.exe\" X 1": r"\$env:SystemRoot\\System32\\setx\.exe$",
                  "& \"$env:SystemRoot\\System32\\icacls.exe\" C:\\x /reset": r"\$env:SystemRoot\\System32\\icacls\.exe$",
                  "& \"$env:SystemRoot\\System32\\cmd.exe\" /c \"del x\"": "del$",
                  "& \"$env:SystemRoot\\System32\\WindowsPowerShell\\v1.0\\powershell.exe\" -Command \"ri x\"": "ri$",
                  "& $env:SystemRoot\\System32\\schtasks.exe /delete /tn x": r"\$env:SystemRoot\\System32\\schtasks\.exe$",
                  "& \"${env:SystemRoot}\\System32\\attrib.exe\" +r x": r"\$\{env:SystemRoot\}\\System32\\attrib\.exe$",
                  # cmd reading its commands from a pipe
                  "'rd /s /q C:\\x' | cmd": r"cmd with no /c, /k or /r \(it reads its commands from stdin",
                  "'del C:\\x' | & $env:ComSpec /q": r"cmd with no /c, /k or /r ",
                  # inside a multi-line @( ), a statement list: each line a statement (a review)
                  "$null = @(\n'rd /s /q C:\\x' | cmd\n)": r"cmd with no /c, /k or /r ",
                  "$null = @(\n'del C:\\x' | & $env:ComSpec\n)": r"cmd with no /c, /k or /r ",
                  "$null = @(\n'ri C:\\x' | powershell -NoProfile -Command -\n)": r"powershell -Command - \(code from stdin",
                  "$null = @(\n@'\nrd /s /q C:\\x\n'@ | cmd\n)": r"cmd with no /c, /k or /r ",
                  "$null = @(\nStart-Process cmd -NoNewWindow -Wait -RedirectStandardInput x.txt\n)": r"cmd with no /c, /k or /r ",
                  # a cmd /c string's line end read as a blank too
                  "cmd /c \"rd C:\\x\n/s /q\"": "rd /s$",
                  # KITONLY over lines
                  "Set-Content `\n-Path C:\\x.txt -Value 1": None}
        kitonly = {"Set-Content `\n-Path C:\\x.txt -Value 1": r"Set-Content writes to C:\\x\.txt "}
        ok = ["$s = @'\nRemove-Item is named in a here-string held in a variable\n'@",
              "Set-Content -Path $FactsFile `\n-Value $s", "$h = @{\n    Path = $FactsFile\n    Value = 1\n}",
              "Start-Process -FilePath explorer.exe `\n-ArgumentList $Logs", "$y = @(\n'a'\n'b'\n)",
              "Write-Host ('a' +\n'b')", "& \"$Kit\\python\\python.exe\" --version",
              "Start-Process cmd `\n-ArgumentList '/c dir' -Wait", "cmd `\n/c dir", "powershell -NoProfile `\n-Command 'Get-Date'",
              "Out-File -InputObject 1 -FilePath `\n$FactsFile", "Start-Process -FilePath cmd -ArgumentList @(\n'/c'\n'dir'\n) -Wait",
              "$null = @(\n  New-Item -ItemType Directory -Force -Path $Logs\n)", "$null = @(\n  Set-Content -Value 1 -Path $FactsFile\n)",
              "$null = @(\n  New-Item -ItemType Directory -Path $Logs -Force\n  Out-File -FilePath $FactsFile -InputObject 1\n)",
              "$r = @(\n  'a',\n  'b'\n)"]
        at = self.blocks_after_code("tests/windows/kit/run.ps1", list(plants) + ok)
        pats = [r"^NOCHANGE run\.ps1:{}: {}".format(at[x], w) for x, w in plants.items() if w]
        pats += [r"^KITONLY run\.ps1:{}: {}".format(at[x], w) for x, w in kitonly.items()]
        p = os.path.join(self.d, "tests", "windows", "kit", "run.cmd")
        with open(p, encoding="utf-8") as f:
            n = len(f.read().splitlines())
        append(self.d, "tests/windows/kit/run.cmd", "rd \"%~dp0gb\" ^\n /s /q\ndel ^\n\"%~dp0x\"\ncmd < x.txt\n"
                                                    "rem \x0c\ntype x.txt | cmd\necho a ^\necho b\n")
        pats += [r"^NOCHANGE run\.cmd:{}: rd \"%~dp0gb\"  /s$".format(n + 1), r"^NOCHANGE run\.cmd:{}: del$".format(n + 3),
                 r"^NOCHANGE run\.cmd:{}: cmd with no /c".format(n + 5), r"^NOCHANGE run\.cmd:{}: cmd with no /c".format(n + 7)]
        body = ["(os", "    .remove)(p)", "os . remove(p)", "f = shutil.\\", "    rmtree", "x = ('Remove-'", "     'Item')",
                "subprocess.run(['cmd', '/c', 'echo a\\nrd /s /q ' + p])", "subprocess.run(['cmd'])"]
        py = self.py_plants(body)
        pats += [r"^NOCHANGE runkit\.py:{}: os\.remove$".format(py), r"^NOCHANGE runkit\.py:{}: os\.remove$".format(py + 2),
                 r"^NOCHANGE runkit\.py:{}: shutil\.rmtree$".format(py + 3), r"^NOCHANGE runkit\.py:{}: Remove-Item$".format(py + 5),
                 r"^NOCHANGE runkit\.py:{}: rd /s$".format(py + 7), r"^NOCHANGE runkit\.py:{}: cmd with no /c".format(py + 8)]
        out = self.fails(*pats)
        for x in ok:
            for k in range(at[x], at[x] + x.count("\n") + 1):
                self.assertNotRegex(out, r"(?m)^\w+ run\.ps1:{}: ".format(k), x)

    def test_statements_reader(self):
        """ps_statements joins exactly where PowerShell reads on, and cmd_statements at a ^ outside
        quotes; a line end inside { } stays a statement's end."""
        st = WK.ps_statements("a `\nb\nc\nif ($x) {\n  d\n}\n$s = @'\nx\n'@\ne (\n f)\ng @(\n1\n2\n)\nh |\n i\nj # k,\nl\n")
        self.assertEqual([(a, b) for a, b, _t in st], [(1, 2), (7, 9), (10, 11), (12, 15), (16, 17)])
        self.assertEqual(st[0][2], "a  b")
        self.assertIn("\nx\n", st[1][2])
        self.assertEqual(st[3][2].replace(" ", ""), "g@(;1;2;)")
        self.assertEqual(WK.ps_statements("$a = @(\n'x',\n'y'\n)\n")[0][2].replace(" ", ""), "$a=@(;'x','y';)")
        self.assertEqual(WK.cmd_statements("rd x ^\n/s\necho \"a^\"\nb ^^\nc\n"), [(1, 2, "rd x /s")])
        self.assertEqual(WK.ps_statements("$h = @{\n  a = 1\n  b = { x }\n}\n")[0][2].replace(" ", ""), "$h=@{;a=1;b={x};}")

    def test_here_string_ends(self):
        """A probes review, recorded for this lexer: PsLex ends a here-string where
        PowerShell does and reads its header after any blank PowerShell takes there. In @"..."@ a
        ` right before a line end keeps the string open (PowerShell 7.4.6 read
        `@"`, `abc``, `"@`, `Get-Item b`, `"@` as one string to the second "@, which PsLex closed
        at the first, so a line PowerShell reads as string text was code here and the line after
        the real end was blanked); a form feed, a vertical tab, U+00A0 or U+2028 after @' or @"
        still opens a here-string (PsLex took the quote for a plain string's, which blanked every
        line up to the next one); a CR alone ends the header's line and the line before the
        closing quote; and a line end, quote and @ inside a $( ) string ends nothing. Each plant's
        hidden line is read and refused at its own line number, in run.ps1 and in the probe kit."""
        def view(text):
            lx = WK.PsLex(text)
            return [(a, b, k) for a, b, k in lx.spans if k.startswith("@")], lx.code.split("\n")
        # a ` before the closing line: the string goes on to the next closing line
        spans, code = view('$null = @"\nabc`\n"@\nGet-Item b\n"@\nGet-Date\n')
        self.assertEqual(spans, [(8, 32, '@"')])
        self.assertEqual([ln.strip() for ln in code], ["$null = @\"", "", "", "", "\"@", "Get-Date", ""])
        # ...but in @'...'@ a ` is plain text, and before a CR LF it escapes the CR alone
        self.assertEqual(view("$null = @'\nabc`\n'@\nGet-Item b\n")[0], [(8, 18, "@'")])
        self.assertEqual(view('$null = @"\r\nabc`\r\n"@\r\nGet-Item b\r\n')[0], [(8, 20, '@"')])
        self.assertEqual(view('$null = @"\nabc``\n"@\nGet-Item b\n')[0], [(8, 19, '@"')])
        # blanks PowerShell takes after the header, and none it refuses
        for ws in ("\f", "\v", "\u00a0", "\u0085", "\u2028", "\u2029", "\u3000", "\f \t"):
            for q in "'\"":
                spans, code = view("$null = @" + q + ws + "\nGet-Item a\n" + q + "@\nGet-Date\n")
                self.assertEqual(spans, [(8, 24 + len(ws), "@" + q)], repr(ws))
                self.assertEqual(code[1].strip(), "", repr(ws))
                self.assertEqual(code[3], "Get-Date", repr(ws))
        for ws in ("\u200b", "\x1c", "\x1f", "x"):
            self.assertEqual(view("$null = @'" + ws + "\nGet-Item a\n'@\n")[0], [], repr(ws))
        self.assertFalse(WK.ps_blank("\r") or WK.ps_blank("\n"))
        # a CR alone as the header's line end and before the closing quote
        self.assertEqual(view("$null = @'\rGet-Item a\n'@\nGet-Date\n")[0], [(8, 24, "@'")])
        self.assertEqual(view('$null = @"\nGet-Item a\r"@\nGet-Date\n')[0], [(8, 24, '@"')])
        # a $( ) string holding a line end, quote and @ ends nothing
        spans, code = view('$null = @"\n$(\'x\n"@\')\n"@\nGet-Item b\n')
        self.assertEqual(spans, [(8, 23, '@"')])
        self.assertEqual(code[4], "Get-Item b")
        # the plants: each hidden line is read and refused at its own line
        # (the review's forms: PowerShell runs the Remove-Item line; the old PsLex read a plain
        # string from the line after its early end, or from the header's quote, to the last line)
        plants = ['$null = @"\nabc`\n"@\n$null = \'p\n"@\nRemove-Item C:\\x\n#\'',
                  "$null = @'\f\n'\n\"\n'@\nRemove-Item C:\\y\n#\"",
                  "$null = @\"\v\n\"\n'\n\"@\nRemove-Item C:\\z\n#'"]
        at = self.blocks_after_code("tests/windows/kit/run.ps1", plants)
        self.fails(*[r"^NOCHANGE run\.ps1:{}: Remove-Item$".format(at[x] + k) for x, k in zip(plants, (5, 4, 4))])

    def test_lexer_splits_refused(self):
        """A later probes review, for the plain subset every PowerShell text here is held to
        (NOCHANGE's in run.ps1, PROBES' in the probe kit): where PsLex and PowerShell 7.4.6 parted,
        a planted Remove-Item or reg.exe line passed --check. Now PsLex reads $$, $? and $^ in an
        expandable string as variables ("$$(" and "$$$$(" open no subexpression, so the line after
        is read and refused at its own number), and the plain subset refuses, at the line, a
        here-string header joined to the text before it (x@', 1@', a=@', .@', x:@': a word and a
        plain string to PowerShell) and, read in the raw text, the stop-parsing token --% in any
        backtick spelling (-`-%, --`%), a # after code ($x# ', a=#b) and any <#; a here-string
        after a blank, a line start or ( is read as before."""
        code = lambda text: WK.PsLex(text).code.split("\n")
        self.assertEqual(code('$null = "$$("\nGet-Item b\n$null = ")"\n')[1], "Get-Item b")
        self.assertEqual(code('$null = "$$$$("\nGet-Item b\n$null = ")"\n')[1], "Get-Item b")
        self.assertEqual(code('$null = @"\n$$(\n"@\nGet-Item b\n$null = "\n"\n')[3], "Get-Item b")
        self.assertIn("Get-Item b", code('$null = "$$$(Get-Item b)"\n')[0])
        self.assertEqual(code('$null = "$?($^("\nGet-Item b\n$null = ")"\n')[1], "Get-Item b")
        self.assertEqual(sorted(WK.ps_split_lines("a --% b\nc -`-% d\ne --`% f\ng a<#x\n$x# y\n# ok <#\n  # ok\nh\n")),
                         [1, 2, 3, 4, 5, 6])
        # a raw scan, lexer-free: a string '@' at a line's end counts too (fail closed)
        self.assertEqual([k for _i, k in WK.ps_here_headers("$a = @'\nx\n'@\n$b = x@\"\t\ny\n\"@\n$c = '@'\n")], [1, 4, 7])
        rm, reg = "Remove-Item C:\\x", "& reg.exe add HKCU\\Software\\x /f"
        plants = {'$null = "$$("\n' + rm + '\n$null = ")"': (1, "Remove-Item$"),
                  '$null = @"\n$$(\n"@\n' + rm + '\n$null = "\n"': (3, "Remove-Item$"),
                  '$null = "$$$$("\n' + reg + '\n$null = ")"': (1, "reg.exe add$"),
                  "$null = Test-Path --% '\n" + rm + "\n#'": (0, "a --% stop-parsing token"),
                  "$null = Test-Path -`-% '\n" + reg + "\n#'": (0, "a --% stop-parsing token"),
                  "$null = Test-Path --`% '\n" + rm + "\n#'": (0, "a --% stop-parsing token"),
                  "$null = $code# '\n" + rm + "\n# '": (0, "a # after code on its line"),
                  "Get-Item a=#b; " + reg: (0, "a # after code on its line"),
                  "Get-Item a<#x\n" + rm + "\n#>": (0, "a <# block comment")}
        for lead in ("x", "1", "a=", ".", "x:"):
            for q in "'\"":
                for tail in ("@ + " + q, "@;$null = " + q):
                    plants["$null = Test-Path " + lead + "@" + q + "\n" + q + "\n" + rm + "\n" + q + tail + "\n#" + q] = (
                        0, "a here-string header joined to the text before it")
        ok = ["$s = (@'\nx\n'@)", "Write-Host @'\nx\n'@", "$t = @\"\n$($code)\n\"@"]
        at = self.blocks_after_code("tests/windows/kit/run.ps1", list(plants) + ok)
        out = self.fails(*[r"^NOCHANGE run\.ps1:{}: {}".format(at[x] + k, re.escape(w).replace(r"\$", "$"))
                           for x, (k, w) in plants.items()])
        for x in ok:
            for k in range(at[x], at[x] + x.count("\n") + 1):
                self.assertNotRegex(out, r"(?m)^\w+ run\.ps1:{}: ".format(k), x)

    def test_smart_quotes_dashes_and_store_call(self):
        """A later probes review. (1) PowerShell 7.4.6 reads U+2018-U+201B as a ' and
        U+201C-U+201E as a ", in strings and here-string headers and closers alike, where PsLex
        knows the ASCII quotes alone: a runkit.py powershell -Command string `$null = 'a<U+2019>`,
        a reg.exe line, `#'` passed --check, as did @U+2019 ... U+2019@ around a line with a '. The
        plain subset now refuses every character outside ASCII, read in the raw text, in both
        modes. (2) powershell's and pwsh's own command line take an en dash, an em dash or a
        horizontal bar for a switch's dash: -EncodedCommand, -e and -File spelled with each were
        read as code and passed; each is now the switch it is. (3) The probe kit's pinned
        <name>-store.exe call is taken in the probe kit's scripts alone: in run.ps1 and in a
        shell's code it is an expression like any other, refused."""
        reg = "& reg.exe add HKCU\\Software\\x /f"
        singles, doubles = "\u2018\u2019\u201a\u201b", "\u201c\u201d\u201e"
        for q in singles + doubles:
            plain = "'" if q in singles else '"'
            for text in ("$null = " + plain + "a" + q + "\n" + reg + "\n#" + plain,
                         "$null = @" + q + "\n" + plain + "\n" + q + "@\n" + reg + "\n#" + plain):
                for probe in (False, True):
                    self.assertIn(1, WK.probe_ps_plain_problems(text, probe=probe), (repr(text), probe))
                self.assertRegex(WK.ps_text_problem(text, 0) or "", r"^powershell code: a character outside ASCII", repr(text))
        enc = base64.b64encode(reg.encode("utf-16-le")).decode("ascii")
        for d in "\u2013\u2014\u2015":
            for sw in ("EncodedCommand", "e", "ec"):
                self.assertRegex(WK.ps_shell_problem("pwsh", ["-NoProfile", d + sw, enc], 0) or "", r"\(encoded code this check")
            self.assertRegex(WK.ps_shell_problem("powershell", [d + "File", "x.ps1"], 0) or "", r"-File x\.ps1 \(a script")
            self.assertIsNone(WK.shell_opaque_problem("powershell", d + "File x.ps1 $a"))
        self.assertRegex(WK.ps_shell_problem("powershell", ["-Command", "\u2013"], 0) or "", r"code from stdin")
        py = {}
        for q, plain in (("\u2019", "'"), ("\u201d", '"'), ("\u201c", '"'), ("\u2018", "'")):
            py["$null = " + plain + "a" + q + "\n" + reg + "\n#" + plain] = r"powershell code: a character outside ASCII"
            py["$null = @" + q + "\n" + plain + "\n" + q + "@\n" + reg + "\n#" + plain] = r"powershell code: a character outside ASCII"
        body = ["subprocess.run(['powershell', '-NoProfile', '-Command', {}])".format(ascii(c)) for c in py]
        pats = list(py.values())
        for d in "\u2013\u2014\u2015":
            for sw in ("EncodedCommand", "e"):
                body.append("subprocess.run(['powershell', '-NoProfile', {}, {}])".format(ascii(d + sw), ascii(enc)))
                pats.append(r"powershell " + d + sw + r" \(encoded code this check cannot read\)")
            body.append("subprocess.run(['powershell', '-NoProfile', {}, 'x.ps1'])".format(ascii(d + "File")))
            pats.append(r"powershell -File x\.ps1 \(a script this check does not read\)")
        body.append("subprocess.run(['powershell', '-NoProfile', '-Command', {}])".format(ascii("& " + WK.PROBE_STORE_CALL_TEXT)))
        pats.append(r"& \(Join-Path \$PSScriptRoot .* \(a program named by an expression")
        at = self.py_plants(body)
        store = "$Brand = 'x'\n$null = & " + WK.PROBE_STORE_CALL_TEXT + " 2>&1"
        ps_at = self.blocks_after_code("tests/windows/kit/run.ps1", [store])
        self.fails(*[r"^NOCHANGE runkit\.py:{}: {}".format(at + k, p) for k, p in enumerate(pats)] +
                   [r"^NOCHANGE run\.ps1:{}: & \(Join-Path \$PSScriptRoot .* \(a program named by an expression".format(
                       ps_at[store] + 1)])

    def test_raw_characters(self):
        """A later probes review: a CR with no LF after it, in the code runkit.py hands to
        powershell -Command or pwsh -c, passed --check. PowerShell ends a line, and a whole-line #
        comment, at a lone CR, where PsLex ends them at LF alone, so `# c<CR>& reg.exe ...` ran a
        reg.exe line PsLex read as the comment's, and `# x<CR>$null = @'` hid a here-string header,
        whose '@ then opened a string over a reg.exe line. Rounds 6c and 6d each closed one lexer
        split and the next review found another, so the class is closed by an allow list read in
        the raw text: every PowerShell text either checker reads (run.ps1, the probe kit's scripts,
        the code a shell is given as a string, at any depth, runkit.py's and run.cmd's too, as this
        check reads that string: a literal, or literal parts joined; runkit.py's other forms fail
        as test_runkit_argv_read_where_written plants them) holds
        only printable ASCII, tab, LF and a CR right before an LF (ps_raw_char_problems, the one
        definition, which the structure test calls too). Each C0 control character (a lone CR,
        NUL, form feed, vertical tab, ESC, 0x1C-0x1F...) and DEL is refused in both modes, in a
        string and after a comment alike; the review's four runkit.py forms, and each control
        character in a runkit.py, run.ps1, run.cmd and probe-kit text, fail --check."""
        reg = "& reg.exe add HKCU\\Software\\x /f"
        controls = [chr(i) for i in range(0x20) if chr(i) not in "\t\n"] + ["\x7f"]
        self.assertEqual(len(controls), 31)
        for c in controls:
            for text in ("$null = 'a" + c + "b'\n" + reg, "# c" + c + reg, "$null = @'\nx" + c + "y\n'@\n" + reg):
                k = text[:text.index(c)].count("\n") + 1
                self.assertEqual(sorted(WK.ps_raw_char_problems(text)), [k], (repr(c), repr(text)))
                for probe in (False, True):
                    self.assertIn(k, WK.probe_ps_plain_problems(text, probe=probe), (repr(text), probe))
                self.assertRegex(WK.ps_text_problem(text, 0) or "",
                                 r"^powershell code: a (CR with no LF after it|control character \(.*U\+{:04X}\)), read in the "
                                 r"raw text".format(ord(c)), repr(text))
                self.assertRegex(WK.ps_text_problem(text, 0, "pwsh") or "", r"^pwsh code: a ", repr(text))
        for c in "\u0085  ’":
            self.assertRegex(WK.ps_text_problem("$null = 'a" + c + "b'", 0) or "", r"^powershell code: a character outside ASCII")
        # what is taken: printable ASCII, tab, LF and CR LF (a CR right before an LF)
        ok = "".join(chr(i) for i in range(0x20, 0x7f)) + "\t\n# c\r\n$null = 1\r\n\r\n"
        self.assertEqual(WK.ps_raw_char_problems(ok), {})
        self.assertEqual(sorted(WK.ps_raw_char_problems("a\r\r\nb\n\x0c\nc\x00\x00\n")), [1, 3, 4])
        self.assertEqual(sorted(WK.ps_raw_char_problems("a\rb\n")), [1])
        self.assertEqual(sorted(WK.ps_raw_char_problems("a\nb\r")), [2])
        self.assertIsNone(WK.ps_text_problem("# c\r\nGet-Date\r\n", 0))
        # the review's four runkit.py forms, then each control character in a -Command string
        py = {"# c\r" + reg: ("powershell", "-Command", "a CR with no LF after it"),
              "# x\r$null = @'\nx\n'@\n" + reg + "\n": ("powershell", "-Command", "a CR with no LF after it"),
              "# c\r" + reg + " ": ("pwsh", "-c", "a CR with no LF after it"),
              "#x\r$null = @'\r\nx\r\n'@\r\n" + reg + "\r\n": ("powershell", "-Command", "a CR with no LF after it")}
        body, pats = [], []
        for text, (shell, sw, what) in py.items():
            body.append("subprocess.run([{}, '-NoProfile', {}, {}])".format(ascii(shell), ascii(sw), ascii(text)))
            pats.append(r"{} code: {}, read in the raw text".format(shell, what))
        for c in controls:
            if c != "\r":
                body.append("subprocess.run(['powershell', '-NoProfile', '-Command', {}])".format(ascii("# c" + c + reg)))
                pats.append(r"powershell code: a control character \(.*U\+{:04X}\), read in the raw text".format(ord(c)))
        # cmd.exe's word reader takes a vertical tab, a form feed and 0x1C-0x1F for blanks, and a
        # command line string is split at any blank, so the code handed on to powershell had lost
        # them: the line that names powershell or pwsh is read raw whole
        for form, c in (("subprocess.run(['cmd', '/c', {}])", "\x0b"), ("subprocess.run({}, shell=True)", "\x0c"),
                        ("subprocess.run({})", "\x1c"), ("subprocess.run(['cmd', '/c', {}])", " ")):
            body.append(form.format(ascii("pwsh -NoProfile -c \"$null = 'a" + c + "b'\"")))
            pats.append(r"pwsh code: a (control character|character outside ASCII) \(.*U\+{:04X}\)".format(ord(c)))
        at = self.py_plants(body)
        pats = [r"^NOCHANGE runkit\.py:{}: {}".format(at + k, p) for k, p in enumerate(pats)]
        # run.ps1 (a file NOCHANGE reads) and a powershell -Command string inside it and inside run.cmd
        ps = ["$null = 'a" + c + "b'" for c in ("\x01", "\x0b", "\x0c", "\x1b", "\x1f", "\x7f")]
        ps.append("powershell -NoProfile -Command \"$null = 'a\x0cb'\"")
        ps_at = self.blocks_after_code("tests/windows/kit/run.ps1", ps)
        pats += [r"^NOCHANGE run\.ps1:{}: a control character \(".format(ps_at[x]) for x in ps[:-1]]
        pats.append(r"^NOCHANGE run\.ps1:{}: (a control character \(|powershell code: a control character \()".format(ps_at[ps[-1]]))
        p = os.path.join(self.d, "tests", "windows", "kit", "run.cmd")
        with open(p, encoding="utf-8") as f:
            n = len(f.read().splitlines())
        append(self.d, "tests/windows/kit/run.cmd", "powershell -NoProfile -Command \"$null = 'a\x0bb'\"\n")
        pats.append(r"^NOCHANGE run\.cmd:{}: powershell code: a control character \(a vertical tab, U\+000B\)".format(n + 1))
        # a probe kit script (PROBES' mode of the same rule)
        p = os.path.join(self.d, "tests", "windows", "probes", "run-probes.ps1")
        with open(p, encoding="utf-8") as f:
            m = len(f.read().split("\n"))
        append(self.d, "tests/windows/probes/run-probes.ps1", "$null = 'a\x0cb'\n# c\x1b\n")
        pats += [r"^PROBES tests/windows/probes/run-probes\.ps1:{}: a control character \(a form feed, U\+000C\)".format(m),
                 r"^PROBES tests/windows/probes/run-probes\.ps1:{}: a control character \(ESC, U\+001B\)".format(m + 1)]
        self.fails(*pats)

    def test_requires_and_using_module(self):
        """A later probes review: a whole-line #requires comment passed --check, in
        run.ps1, in a probe script and in the code a shell is given as a string. PsLex blanks it as
        a comment, but PowerShell imports the modules, snap-ins and assemblies it names, running
        their code, before the script runs (pwsh 7.4.6 with -File ran a module's body for
        #Requires -Modules <path>, first or in the middle, as #REQUIRES, after blanks or a tab,
        with -Mod or -m, and for #requiresx), while the same import written as code, Import-Module
        of a .psm1, was refused. The plain subset now refuses, in both modes and in the raw text
        (a string's or here-string's line too), any line that starts with # and requires, with
        blanks or tabs before and between (ps_requires_lines, held in ps_split_lines, the rule the
        structure test applies too): # requires and #requiresx count as well, fail-closed. And
        using module and using assembly (pwsh 7.4.6 ran a module's body for using module <path>)
        are refused whatever they name, as using namespace is."""
        req = ["#Requires -Modules C:\\Users\\Public\\m.psm1", "  #REQUIRES -Mod m", "\t#requires -m m",
               "#requires\t-Modules m", "#requiresx -Modules m", "# requires -Modules m", "#\trequires -Modules m",
               "#Requires -Modules @{ ModuleName='m'; ModuleVersion='1.0' }", "#Requires -Assembly C:\\Users\\Public\\a.dll",
               "#Requires -PSSnapin m", "#Requires -Version 5.1", "#requires -Modules m\r"]
        for r in req:
            for text, k in ((r + "\n$null = 1\n", 1), ("$null = 1\n" + r + "\n", 2), ("$s = @'\n" + r + "\n'@\n", 2),
                            ("$s = '\n" + r + "\n'\n", 2)):
                self.assertEqual(sorted(WK.ps_requires_lines(text)), [k], repr(text))
                for probe in (False, True):
                    self.assertRegex(WK.probe_ps_plain_problems(text, probe=probe).get(k, ""),
                                     r"^a #requires line, read in the raw text", (repr(text), probe))
                self.assertRegex(WK.ps_text_problem(text, 0) or "", r"^powershell code: a #requires line", repr(text))
        for text in ("$null = 1\n", "# a comment that requires nothing\n", "#require -Modules m\n", "## requires\n",
                     "$null = '#requires'\n"):
            self.assertEqual(WK.ps_requires_lines(text), {}, repr(text))
        self.assertEqual(sorted(WK.ps_split_lines("#requires -Modules m\n$x = 1 # c\n# ok\n<# x #>\n")), [1, 2, 4])
        using = ["using module C:\\Users\\Public\\m.psm1", "using module m", "USING  Module m",
                 "using assembly C:\\Users\\Public\\a.dll", "using\tassembly System.Windows.Forms"]
        for u in using:
            self.assertRegex(WK.ps_line_problem(u, WK.ps_code(u)) or "",
                             r"(?i)^using\s+(module|assembly) \(loads a module or assembly", u)
        for ok in ("using namespace System.IO", "$using:x", "Get-Item $using:module", "$null = 'using module m'"):
            self.assertNotRegex(WK.ps_line_problem(ok, WK.ps_code(ok)) or "", r"loads a module", ok)
        # runkit.py: a -Command or -c string
        body = ["subprocess.run(['powershell', '-NoProfile', '-Command', {}])".format(ascii("#Requires -Modules m\n$null = 1")),
                "subprocess.run(['pwsh', '-c', {}])".format(ascii("$null = 1\n  #requires -Assembly a.dll")),
                "subprocess.run(['powershell', '-Command', {}])".format(ascii("using module m\n$null = 1"))]
        at = self.py_plants(body)
        pats = [r"^NOCHANGE runkit\.py:{}: powershell code: a #requires line".format(at),
                r"^NOCHANGE runkit\.py:{}: pwsh code: a #requires line".format(at + 1),
                r"^NOCHANGE runkit\.py:{}: using module \(loads a module or assembly".format(at + 2)]
        # run.ps1: as its first lines, after its code, and in a powershell -Command string
        edit(self.d, "tests/windows/kit/run.ps1", "# run.ps1: the one script",
             "#Requires -Modules C:\\Users\\Public\\m.psm1\nusing module C:\\Users\\Public\\u.psm1\n# run.ps1: the one script")
        pats += [r"^NOCHANGE run\.ps1:1: a #requires line, read in the raw text",
                 r"^NOCHANGE run\.ps1:2: using module \(loads a module or assembly"]
        ps = ["#Requires -PSSnapin m", "using assembly C:\\Users\\Public\\a.dll",
              "powershell -NoProfile -Command \"#requires -Modules m\""]
        ps_at = self.blocks_after_code("tests/windows/kit/run.ps1", ps)
        pats += [r"^NOCHANGE run\.ps1:{}: a #requires line".format(ps_at[ps[0]]),
                 r"^NOCHANGE run\.ps1:{}: using assembly \(loads".format(ps_at[ps[1]]),
                 r"^NOCHANGE run\.ps1:{}: powershell code: a #requires line".format(ps_at[ps[2]])]
        # run.cmd's powershell line
        p = os.path.join(self.d, "tests", "windows", "kit", "run.cmd")
        with open(p, encoding="utf-8") as f:
            n = len(f.read().splitlines())
        append(self.d, "tests/windows/kit/run.cmd", "powershell -NoProfile -Command \"#Requires -Modules m\"\n")
        pats.append(r"^NOCHANGE run\.cmd:{}: powershell code: a #requires line".format(n + 1))
        # each probe script (PROBES' mode of the same rule), and using module there
        for rel in ("run-probes.ps1", "lib/log-hook.ps1"):
            p = os.path.join(self.d, "tests", "windows", "probes", *rel.split("/"))
            with open(p, encoding="utf-8") as f:
                m = len(f.read().split("\n"))
            append(self.d, "tests/windows/probes/" + rel, "#Requires -Modules C:\\Users\\Public\\m.psm1\nusing module m\n")
            pats += [r"^PROBES tests/windows/probes/{}:{}: a #requires line, read in the raw text".format(re.escape(rel), m),
                     r"^NOCHANGE tests/windows/probes/{}:{}: using module \(loads".format(re.escape(rel), m + 1)]
        self.fails(*pats)

    def test_runkit_argv_read_where_written(self):
        """A later probes review: the raw character rule read a runkit.py command line
        string (no shell, no list) as its template, so `"powershell -Command \"# c" + chr(13) +
        "& reg.exe ...\""` passed --check, as did the same with % "\r", .format("\r"), an
        f-string, .replace("@", "\r") (not read at all) and `"... -Command %s" % code`; an argv
        held in a variable, a bytes argv and a program word built at run time
        (os.path.join(sys.prefix, "powershell.exe")) were not read either, nor an 8.3 short name
        (POWERS~1). Now a command line string with a part this check cannot know fails as a
        shell=True line does, a first argument or program word it cannot read fails (a variable is
        taken only at PY_ARGV_SITES' named step-runner sites, sys.executable as the program),
        bytes fail, os.path.join's last literal part names the program, a name bound by from
        subprocess import run is read as subprocess.run, and an 8.3 short name fails as a
        program word in runkit.py's argv, a cmd.exe line and PowerShell code."""
        reg = "& reg.exe add HKCU\\Software\\x /f"
        code = "# c\r" + reg
        plants = [
            # a command line string built at run time
            (['subprocess.run({} + chr(13) + {})'.format(ascii('powershell -NoProfile -Command "# c'), ascii(reg + '"'))],
             r"a command line string with a part this check cannot know"),
            (['subprocess.run({} % "\\r")'.format(ascii('powershell -NoProfile -Command "# c%s' + reg + '"'))],
             r"a command line string with a part this check cannot know"),
            (['subprocess.run({}.format("\\r"))'.format(ascii('powershell -NoProfile -Command "# c{}' + reg + '"'))],
             r"a command line string with a part this check cannot know"),
            (['CR = "\\r"', 'subprocess.run(f{})'.format(ascii('powershell -NoProfile -Command "# c{CR}' + reg + '"'))],
             r"a command line string with a part this check cannot know"),
            (['subprocess.run("powershell -NoProfile -Command %s" % {})'.format(ascii(reg))],
             r"a command line string with a part this check cannot know"),
            (['subprocess.run({}.replace("@", "\\r"))'.format(ascii('powershell -NoProfile -Command "# c@' + reg + '"'))],
             r"a first argument this check cannot read"),
            # an argv held in a variable outside the named sites, a * or ** argument
            (['a = ["powershell", "-NoProfile", "-Command", {}]'.format(ascii(code)), 'subprocess.run(a)'],
             r"a first argument this check cannot read \(a: .*taken unread only as argv in claude_version\(\)"),
            (['argv = ["powershell", "-NoProfile", "-Command", {}]'.format(ascii(reg)), 'subprocess.run(argv)'],
             r"a first argument this check cannot read \(argv:"),
            (['a = [["powershell", "-Command", {}]]'.format(ascii(reg)), 'subprocess.run(*a)'],
             r"a program started with its argv in a \* or \*\* argument"),
            (['k = {{"args": ["powershell", "-Command", {}]}}'.format(ascii(reg)), 'subprocess.Popen(**k)'],
             r"a program started with its argv in a \* or \*\* argument"),
            (['a = "powershell -Command x"', 'subprocess.run(a, shell=True)'], r"a shell line this check cannot read"),
            # a bytes argv
            (['subprocess.run([b"powershell", b"-NoProfile", b"-Command", {}])'.format(ascii(code.encode()))],
             r"a bytes argv or command line"),
            # a program word built at run time, or not readable at all
            (['subprocess.run([os.path.join(sys.prefix, "powershell.exe"), "-NoProfile", "-Command", {}])'.format(ascii(code))],
             r"powershell code: a CR with no LF after it, read in the raw text"),
            (['a = ["powershell"]', 'subprocess.run([a[0], "-NoProfile", "-Command", {}])'.format(ascii(reg))],
             r"a program word this check cannot read \(a\[0\]:"),
            (['p = "powershell"', 'subprocess.run([p, "-NoProfile", "-Command", {}])'.format(ascii(reg))],
             r"a program word this check cannot read \(p:"),
            # from subprocess import run: run is subprocess.run
            (['from subprocess import run', 'run(["powershell", "-NoProfile", "-Command", {}])'.format(ascii(code))],
             r"powershell code: a CR with no LF after it"),
            # an 8.3 short name
            (['subprocess.run(["POWERS~1", "-NoProfile", "-Command", {}])'.format(ascii(reg))], r"POWERS~1 \(an 8\.3 short name"),
            (['subprocess.run(["cmd", "/c", "POWERS~1 -NoProfile -Command x"])'], r"POWERS~1 \(an 8\.3 short name"),
        ]
        body, pats = [], []
        at = None
        for lines, pat in plants:
            body += lines
            pats.append((len(body) - 1, pat))
        at = self.py_plants(body)
        pats = [r"^NOCHANGE runkit\.py:{}: {}".format(at + k, p) for k, p in pats]
        # PowerShell code: a command named by an 8.3 short name
        ps_at = self.blocks_after_code("tests/windows/kit/run.ps1", ["& POWERS~1 -NoProfile -Command 'Get-Date'"])
        pats.append(r"^NOCHANGE run\.ps1:{}: POWERS~1 \(an 8\.3 short name".format(ps_at["& POWERS~1 -NoProfile -Command 'Get-Date'"]))
        self.fails(*pats)
        # the named sites still take their variables, and a literal argv, a sys.executable program
        # and an os.path.join program pass (the copy's own runkit.py passes: test_copy_passes)

    def test_subexpression_parens_counted_as_powershell_does(self):
        """A later probes review: inside a double-quoted string or a here-string,
        PowerShell 7.4.6 ends a $( ) by counting every ( and ) as a character, those in a nested
        '...', "...", here-string or # comment too, where PsLex counts the code's alone. So in
        `$a = "$( '(' ) "`, `$b = ')' ; $c = "`, a reg.exe line, `$d = " "` PowerShell's string
        runs to the second ' and closes at the " PsLex opens a string at, and the reg.exe line is
        code PowerShell runs and blank string interior to PsLex; run.ps1 passed --check with each
        form. The subexpression rule (ps_subexpr_problems) refuses, in both modes, any ( or )
        inside such a $( ) that PsLex does not read as code, and a $( ) whose ends differ. A
        cmd.exe line (run.cmd's, a cmd /c or shell=True string) and a runkit.py command line
        string were read with their double quotes off, so the code they hand powershell lost the
        string this rule reads (powershell -Command "$a = \\"$( '(' ) \\"" passed): each command
        that starts powershell or pwsh is read with its quotes kept too, as the shell's C runtime
        reads its command line (cmd_quoted_problem)."""
        reg = "reg.exe add HKCU\\Software\\x /f"
        hide = "\n$b = ')' ; $c = \"\n" + reg + "\n$d = \" \"\n#\""   # (the #" closes PsLex's string too)
        forms = {"$a = \"$( '(' ) \"" + hide: 1,
                 "$a = \"$( \"(\" ) \"" + hide: 1,
                 "$a = \"$( @'\n(\n'@ ) \"" + hide: 2,
                 "$a = \"$(\n# (\n1 ) \"" + hide: 2,
                 "$a = \"$( \"$$(\" ) \"" + hide: 1,
                 "$a = \"$( '(' ) \" ; $b = ')' ; $c = \" ; " + reg + " ; $d = \" \"\n#\"": 1,
                 "$a = @\"\n$( '(' )\n\"@\n$b = ')' ; $c = '\n\"@\n" + reg + "\n$d = ' '\n#'": 2,
                 "$a = \"$( \"$( ')' )\" ) \"\n" + reg: 1}
        for text, k in forms.items():
            self.assertEqual(sorted(WK.ps_subexpr_problems(text)), [k], repr(text))
            for probe in (False, True):
                self.assertIn(k, WK.probe_ps_plain_problems(text, probe=probe), (repr(text), probe))
            self.assertRegex(WK.ps_text_problem(text, 0) or "", r"^powershell code: ", repr(text))
        self.assertRegex(WK.probe_ps_plain_problems(next(iter(forms)), probe=False)[1],
                         r"^a \( inside a \$\( \) of a double-quoted string or here-string that is not code")
        # a backtick-escaped paren, which PsLex skips and the scanner counts: the ends differ
        bt = "$a = \"$( `( ) \" ; $b = ')' ; $c = \" ; " + reg + " ; $d = \" \"\n#\""
        self.assertRegex(WK.ps_subexpr_problems(bt)[1], r"^a \$\( \) of a double-quoted string or here-string that PowerShell")
        self.assertEqual(WK.ps_scanner_paren_end("\"$( '(' ) \" ; ')' ", 3), 15)
        ok = ["$n = \"$($c.Name)\"", "$n = \"$( (1 + (2)) ) x\"", "$n = @\"\n$( Get-Date )\n\"@", "$n = \"$( \"$( 1 )\" )\"",
              "$n = \"(x) $(1) )\"", "$n = '$( ( )'"]
        for text in ok:
            self.assertEqual(WK.ps_subexpr_problems(text), {}, repr(text))
            self.assertEqual(WK.probe_ps_plain_problems(text, probe=False), {}, repr(text))
        # planted: run.ps1, a powershell -Command string in run.ps1, runkit.py's argv
        one = list(forms)[5].split("\n")[0]
        blocks = list(forms)[:6] + ["powershell -NoProfile -Command '" + one.replace("'", "''") + "'"] + ok
        ps_at = self.blocks_after_code("tests/windows/kit/run.ps1", blocks)
        pats = [r"^NOCHANGE run\.ps1:{}: a [()] inside a \$\( \) of a double-quoted string".format(ps_at[b] + forms[b] - 1)
                for b in blocks[:6]]
        pats.append(r"^NOCHANGE run\.ps1:{}: (powershell code: )?a [()] inside a \$\( \)".format(ps_at[blocks[6]]))
        # the same code in a cmd.exe line or a command line string, read with its quotes kept
        q = 'powershell -NoProfile -Command "$a = \\"$( \'(\' ) \\" ; Get-Date"'
        lines = [q, q.replace('\\"', '"""').replace("powershell -NoProfile -Command", "pwsh -c"), "cmd /c \"" + q + "\"",
                 "if exist C:\\x " + q, "start \"\" " + q, "@" + q + " & echo x", "\"C:\\Program Files\\PowerShell\\7\\pwsh.exe\" " +
                 q[len("powershell"):]]
        for ln in lines:
            self.assertRegex(WK.cmd_line_problem(ln) or "", r"^(powershell|pwsh) code: a \( inside a \$\( \)", ln)
            self.assertRegex(WK.cmd_quoted_problem(ln) or "", r"^(powershell|pwsh) code: a \( inside a \$\( \)", ln)
        for ln in lines[:2]:   # the quotes-off reading alone passed
            self.assertIsNone(WK.command_problem(WK.cmd_split(ln)[0], cmd=True), ln)
        good = ['powershell -NoProfile -Command "Get-Date"', 'powershell -NoProfile -Command "$n = \\"$($c.Name)\\""',
                'cmd /c "powershell -NoProfile -Command "Get-Date""', 'echo powershell -Command "$a = \\"$( \'(\' ) \\""']
        for ln in good:
            self.assertIsNone(WK.cmd_quoted_problem(ln), ln)
        p = os.path.join(self.d, "tests", "windows", "kit", "run.cmd")
        with open(p, encoding="utf-8") as f:
            n = len(f.read().splitlines())
        append(self.d, "tests/windows/kit/run.cmd", "".join(x + "\n" for x in lines[:5]))
        pats += [r"^NOCHANGE run\.cmd:{}: (powershell|pwsh) code: a \( inside a \$\( \)".format(n + 1 + k) for k in range(5)]
        # runkit.py: an argv, a command line string, a shell=True line and a cmd /c argv
        py = [list(forms)[0], one]
        at = self.py_plants(["subprocess.run(['powershell', '-NoProfile', '-Command', {}])".format(ascii(py[0])),
                             "subprocess.run(['pwsh', '-c', {}])".format(ascii(py[1])),
                             "subprocess.run({})".format(ascii(lines[0])),
                             "subprocess.run({}, shell=True)".format(ascii(lines[0])),
                             "subprocess.run(['cmd', '/c', {}])".format(ascii(lines[0])),
                             "subprocess.run({})".format(ascii(lines[6]))])
        pats += [r"^NOCHANGE runkit\.py:{}: (powershell|pwsh) code: a [()] inside".format(at + k) for k in (0, 1, 2, 3, 5)]
        pats.append(r"^NOCHANGE runkit\.py:{}: (cmd /c: a \" inside a word|powershell code: a \( inside)".format(at + 4))
        out = self.fails(*pats)
        for x in ok:
            for k in range(ps_at[x], ps_at[x] + x.count("\n") + 1):
                self.assertNotRegex(out, r"(?m)^\w+ run\.ps1:{}: ".format(k), x)

    def test_call_operator_program_words(self):
        """A later probes review: behind & or ., a here-string (@'...'@, @"..."@) names
        the program PowerShell runs (pwsh 7.4.6 ran it, LF and CR LF alike), while the reader skips
        a word that starts with @ and the code view blanks the here-string's lines, so
        & @'<LF>reg.exe<LF>'@ add ... passed --check in run.ps1 and in a runkit.py -Command argv;
        the parenthesized form was refused already. Now & or . on any @ form (a here-string, a
        splat, a hashtable) is a program named by an expression, in both readers. A program word
        that starts with a digit or a - (0\\..\\schtasks.exe, which pwsh 7.4.6 parsed as a command's
        name, behind & or not) is read as a name too. And a quoted part may come right after a ]
        only where the ] closes a cast ([int]"5"), and no longer after =, +, ! < or > (pwsh 7.4.6
        parsed C:\\Windows]"\\..\\reg.exe", C:\\x="...", C:\\x+"..." and C:\\x!"..." in a command's
        place as one program word, which the reader read as a word and a string). A name fuzzer
        against pwsh 7.4.6 found the rest of the class, refused here too: a member call on a quoted
        name ('sch'.Insert(3, 'tasks')), a . joined to ( or $( (dot-sourcing), a name that starts
        with $ but is no variable alone and no path with a literal last segment (${a}x, $a.b,
        $a[0]), a lone $ as a word's character ($\\..\\cmd) and PowerShell 7's background & before a
        command (Get-Date & schtasks /create; Windows PowerShell 5.1 refuses that form)."""
        reg = "add HKCU\\Software\\x /f"
        here = {"& @'\nreg.exe\n'@ " + reg: r"& @' \(a program named by an expression",
                "& @\"\nRemove-Item\n\"@ C:\\Users\\Public\\x": r"& @\" \(a program named by an expression",
                ". @'\nRemove-Item\n'@ C:\\Users\\Public\\x": r"\. @' \(a program named by an expression",
                "& @'\r\nreg.exe\r\n'@ " + reg: r"& @' \(a program named by an expression",
                ". @\"\r\nRemove-Item\r\n\"@ C:\\x": r"\. @\" \(a program named by an expression",
                "& @a C:\\x": r"& @a \(a program named by an expression",
                "& @{a = 1} C:\\x": r"& @\{a = 1\} \(a program named by an expression",
                "& 0\\..\\Windows\\System32\\schtasks.exe /create": r"0\\\.\.\\Windows\\System32\\schtasks\.exe",
                "0\\..\\Windows\\System32\\schtasks.exe /create": r"0\\\.\.\\Windows\\System32\\schtasks\.exe",
                "-\\..\\Windows\\System32\\schtasks.exe /create": r"-\\\.\.\\Windows\\System32\\schtasks\.exe",
                # the rest of the class, found by a name fuzzer against pwsh 7.4.6: a member call on a
                # quoted name, a . joined to ( or $(, a name built from a variable, and PowerShell 7's
                # background & before a command
                "& 'sch'.Insert(3, 'tasks') /create": r"& 'sch'\.Insert\(3, 'tasks'\) \(a program named by an expression",
                ". \"sch\".Insert(3, 'tasks') /create": r"\. \"sch\"\.Insert\(3, 'tasks'\) \(a program named by an expression",
                ".$('schtasks') /create": r"\. \$\('schtasks'\) \(a program named by an expression",
                ".('schtasks') /create": r"\. \('schtasks'\) \(a program named by an expression",
                "& ${a}chtasks /create": r"& \$\{a\}chtasks \(a program named at run time",
                "& $a.b /create": r"& \$a\.b \(a program named at run time",
                "& $a[0] /create": r"& \$a\[0\] \(a program named at run time",
                "Get-Date & schtasks /create": r"schtasks$", "Get-Date &schtasks /create": r"schtasks$",
                "x | $\\..\\Windows\\System32\\schtasks.exe /create": r"\$\\\.\.\\Windows\\System32\\schtasks\.exe"}
        joined = ["C:\\Windows]\"\\..\\Windows\\System32\\schtasks.exe\" /create",
                  "C:\\Windows=\"\\..\\Windows\\System32\\schtasks.exe\" /create",
                  "C:\\Windows+\"\\..\\Windows\\System32\\schtasks.exe\" /create",
                  "C:\\Windows!'\\..\\Windows\\System32\\schtasks.exe' /create",
                  "C:\\a][string]\"\\..\\Windows\\System32\\schtasks.exe\" /create",
                  "$a[0]\"x\"", "$x = $a[$i]'b'"]
        for text, want in here.items():
            self.assertRegex(WK.ps_text_problem(text, 0) or "", want, repr(text))
        for text in joined:
            for probe in (False, True):
                self.assertRegex(" ".join(WK.probe_ps_plain_problems(text, probe=probe).values()),
                                 r"a quoted string joined to the text before it", (repr(text), probe))
        ok = ["if ([int]\"5\" -ge 3) { Write-Host x }", "$v = [int][string]\"5\"", "$F['a'] = 1", "$v = ([int]'5')",
              "$v = @([int]'5', [string[]]'x')", "& 'where.exe' git", "& \"where.exe\" git", "1..3 | ForEach-Object { $_ }",
              "$n = -not $true", "$h = @{a = [int]'1'}", "& $PyExe -V", "& 'where.exe' git; Get-Date",
              "cmd /c dir 2>&1 | Out-Null", "$v = .5", "& $env:SystemRoot\\System32\\where.exe git"]
        for text in ok:
            self.assertEqual(WK.probe_ps_plain_problems(text, probe=False), {}, repr(text))
            self.assertIsNone(WK.ps_text_problem(text, 0), repr(text))
        # planted: run.ps1, a powershell -Command string in run.ps1, runkit.py's argv and command
        # lines, run.cmd's powershell lines (a cmd.exe line holds no LF, so there the header is no
        # here-string's and the @ form is refused as written)
        ps = list(here) + joined[:5] + ok
        at = self.blocks_after_code("tests/windows/kit/run.ps1", ps)
        pats = [r"^NOCHANGE run\.ps1:{}: {}".format(at[x], w) for x, w in here.items()]
        pats += [r"^NOCHANGE run\.ps1:{}: a quoted string joined to the text before it".format(at[x]) for x in joined[:5]]
        py_at = self.py_plants([
            "subprocess.run(['powershell', '-NoProfile', '-Command', {}])".format(ascii("& @'\nreg.exe\n'@ " + reg)),
            "subprocess.run(['pwsh', '-NoProfile', '-c', {}])".format(ascii("& @\"\r\nreg.exe\r\n\"@ " + reg)),
            "subprocess.run(['powershell', '-Command', {}])".format(ascii(". @'\nRemove-Item\n'@ C:\\x")),
            "subprocess.run(['powershell', '-Command', {}])".format(ascii(joined[0])),
            "subprocess.run({})".format(ascii("powershell -NoProfile -Command \"& @'\nreg.exe\n'@ " + reg + "\"")),
            "subprocess.run(['powershell', '-Command', {}])".format(ascii("& 0\\..\\Windows\\System32\\schtasks.exe /create"))])
        pats += [r"^NOCHANGE runkit\.py:{}: ((powershell|pwsh) code: )?& @[\"'] \(a program named by an expression".format(py_at + k)
                 for k in (0, 1)]
        pats += [r"^NOCHANGE runkit\.py:{}: (powershell code: )?\. @' \(a program named by an expression".format(py_at + 2),
                 r"^NOCHANGE runkit\.py:{}: powershell code: a quoted string joined to the text before it".format(py_at + 3),
                 r"^NOCHANGE runkit\.py:{}: (powershell code: )?(& @' \(a program named by an expression|a quoted string joined)".format(py_at + 4),
                 r"^NOCHANGE runkit\.py:{}: 0\\\.\.\\Windows\\System32\\schtasks\.exe".format(py_at + 5)]
        p = os.path.join(self.d, "tests", "windows", "kit", "run.cmd")
        with open(p, encoding="utf-8") as f:
            n = len(f.read().splitlines())
        append(self.d, "tests/windows/kit/run.cmd", "powershell -NoProfile -Command \"& @' reg.exe '@ " + reg + "\"\n"
                                                    "powershell -NoProfile -Command \"& @\"\"reg.exe\"\"@ " + reg + "\"\n")
        pats += [r"^NOCHANGE run\.cmd:{}: (powershell code: )?(& @'? \(a program named by an expression|a quoted string joined)".format(
            n + 1 + k) for k in range(2)]
        out = self.fails(*pats)
        for x in ok:
            for k in range(at[x], at[x] + x.count("\n") + 1):
                self.assertNotRegex(out, r"(?m)^\w+ run\.ps1:{}: ".format(k), x)

    def test_fail_closed_escapes_splats_and_shells(self):
        """T24's fail-closed review (continued lines, here-strings, splatting, nested shells): every
        file NOCHANGE reads is held to a plain subset (run.ps1 and the code a shell gets as a string:
        no backtick but a line continuation, no quoted part joined to a word, no $( joined to one, no
        wildcard command name; run.cmd and a cmd /c string: no %VAR% but the few it names, no !VAR!,
        no " inside a word), a shell gets no argument this check cannot know (a variable, a splat,
        an expression, an array), Start-Process no splat and no -Verb, a .cmd or .bat this check
        does not read is not run, cmd.exe's redirections are no words, a param( ) block is followed
        by a command's place, & or . on an expression or a name built at run time is refused, the
        other ways to start a program or run code (Invoke-Item, WMI and CIM methods, Add-Type with
        code, a job or Invoke-Command with no { } on the call, .NET's Process, using namespace) are
        refused, and a hashtable over lines is read whole (a splat's Recurse or Depth key with the
        kit folder fails LINK). Each plant passed --check before this change."""
        unknown = r"\(an argument this check cannot know: "
        plants = {"r`i C:\\x": r"a backtick other than a line continuation ", "Re'move'-Item C:\\x": r"a quoted string joined ",
                  "c`md /c del x": r"a backtick ", "Start-Process c`md '/c del x'": r"a backtick ",
                  "powershell -NoProfile -Command 'r`i x'": r"a backtick ",
                  "& \"Re$()move-Item\" x": r"\$\( joined to the word before it, or empty ",
                  "& \"Remove-$()Item\" x": r"\$\( joined to the word before it", "Remove-Ite? x": r"the command name Remove-Ite\? has a wildcard ",
                  "& 'Remove-Ite?' x": r"the command name Remove-Ite\? has a wildcard ",
                  # splats and values a shell reads as code or options
                  "$a = '-Command', 'ri x'; powershell @a": "powershell @a " + unknown,
                  "$a = @(\n '-Command'\n 'ri x'\n)\npowershell -NoProfile @a": (4, "powershell @a " + unknown),
                  "& powershell @a": "powershell @a " + unknown, "powershell $s": "powershell \\$s " + unknown,
                  "powershell -NoProfile \"$s\"": unknown, "powershell -NoProfile ($s)": unknown,
                  "powershell -NoProfile -ExecutionPolicy $p -Command 'Get-Date'": "powershell \\$p " + unknown,
                  "powershell -NoProfile -Command 'Get-Date' $s": unknown,
                  "powershell -Command 'Get-Date;',\n'ri x'": unknown, "powershell -Command 'Get-Date;', 'ri x'": unknown,
                  "cmd /c rd /q $s C:\\x": "cmd \\$s " + unknown, "cmd /c rd @a C:\\x": unknown,
                  "cmd /c \"rd /q $s C:\\x\"": unknown, "cmd /c rd C:\\x $(if (1) { '/s' })": "(rd /s|cmd .*" + unknown + ")",
                  "cmd /c rd C:\\x @('/s', '/q')": unknown, "cmd /c rd C:\\x \"/$s\"": unknown, "cmd /c \"dir\" \"$s\"": unknown,
                  "Start-Process powershell -ArgumentList '-NoProfile', \"$s\"": unknown,
                  "$p = @{Verb = 'RunAs'}; Start-Process notepad.exe @p": r"Start-Process @p \(a splat, whose keys ",
                  "Start-Process notepad.exe -Verb:RunAs": r"Start-Process -Verb RunAs \(a verb, ",
                  "Start-Process notepad.exe -Verb 'RunAs'": r"Start-Process -Verb 'RunAs' \(a verb, ",
                  # cmd.exe's own expansions in a cmd /c string
                  "cmd /c \"d%OS:~0,0%el x\"": r"cmd /c: %OS:~0,0% \(cmd\.exe expands it ", "cmd /c 'd!x!el x'": r"cmd /c: !x! ",
                  # nested shells: a script this check does not read, stdin, another way to start a program
                  "& \"$Kit\\x.cmd\"": r"\$Kit\\x\.cmd \(a cmd\.exe script, which this check does not read ",
                  ".\\x.bat": r"\.\\x\.bat \(a cmd\.exe script", "Start-Process x.bat": r"x\.bat \(a cmd\.exe script",
                  "cmd /c call x.bat": r"x\.bat \(a cmd\.exe script", "cmd /c 'powershell < x.txt'": r"powershell with no -Command ",
                  "cmd /c 'powershell -c - < x.txt'": r"powershell -c - \(code from stdin",
                  "& { param($a) cmd $a } '/c del x'": r"cmd with no /c, /k or /r ",
                  "& ('cmd') /c del x": r"& \('cmd'\) \(a program named by an expression",
                  "Start-Process -FilePath (Join-Path $env:SystemRoot 'System32\\cmd.exe') -ArgumentList '/c del x'":
                      r"Start-Process \(Join-Path .* \(a program named by an expression",
                  "Invoke-Item x.cmd": r"Invoke-Item \(starts a program ", "Invoke-Command -FilePath x.ps1": r"Invoke-Command \(runs a script",
                  "Start-Job -FilePath x.ps1": r"Start-Job \(runs a script", "Start-Job x.ps1": r"Start-Job \(runs a script",
                  "Add-Type -TypeDefinition 'public class X {}'": r"Add-Type \(compiles code ",
                  "[Diagnostics.Process]::Start('cmd', '/c rd /s /q C:\\x')": r"Diagnostics\.Process \(starts a program ",
                  "[System.Diagnostics.Process]::Start(\n  'cmd',\n  '/c rd /s /q C:\\x')": r"Diagnostics\.Process ",
                  "using namespace System.Diagnostics": r"using namespace \(starts a program or names a type ",
                  "Invoke-WmiMethod -Class Win32_Process -Name Create -ArgumentList 'cmd /c del x'": r"Invoke-WmiMethod ",
                  "([wmiclass]'Win32_Process').Create('cmd /c del x')": r"\[wmiclass\] ",
                  "Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{CommandLine = 'x'}": r"Invoke-CimMethod "}
        link = {"$p = @{\n  Path = $Kit\n  Recurse = $true\n}\nGet-ChildItem @p | Out-Null": r"a recursive walk of the kit's folder ",
                "$p = @{\n  LiteralPath = $PSScriptRoot\n  Depth = 9\n}": r"a recursive walk of the kit's folder "}
        ok = ["$h = @{\n    A = { Get-Date }\n    B = 2\n}", "Write-Host \"a $($Kit.Length) b\"", "$x = ${env:ProgramFiles(x86)}",
              "if ([int]\"$Kit\" -ge 3) { Write-Host x }", "Add-Type -AssemblyName System.IO.Compression",
              "Start-Job { Get-Date } | Out-Null", "& (Join-Path $PSScriptRoot 'x.exe') --version",
              "Start-Process (Join-Path $PSScriptRoot 'x.exe') -Wait",
              "Write-Host 'a' `\n  'b'", "cmd /c dir 2>&1 | Out-Null"]
        at = self.blocks_after_code("tests/windows/kit/run.ps1", list(plants) + list(link) + ok)
        pats = [r"^NOCHANGE run\.ps1:{}: .*{}".format(at[x] + (w[0] if isinstance(w, tuple) else 0),
                                                       w[1] if isinstance(w, tuple) else w) for x, w in plants.items()]
        pats += [r"^LINK run\.ps1:{}: {}".format(at[x], w) for x, w in link.items()]
        p = os.path.join(self.d, "tests", "windows", "kit", "run.cmd")
        with open(p, encoding="utf-8") as f:
            n = len(f.read().split("\n")) - 1
        cmd = ["d%NOPE%el C:\\x", "rd C:\\x %S%", "set X=a ^& del y", "echo %X%", "!X! y", "d\"e\"l x", "powershell < x.txt",
               "type x.txt | powershell -NoProfile -", "call x.cmd", "x.bat", "\"%~dp0x.cmd\"", "start \"\" \"%~dp0x.cmd\"",
               "for /f \"delims=\" %%i in (x.txt) do %%i", "powershell -NoProfile %X%"]
        append(self.d, "tests/windows/kit/run.cmd", "".join(x + "\n" for x in cmd))
        want = {0: "%NOPE%", 1: "%S%", 3: "%X%", 4: "!X!", 5: r"a \" inside a word", 6: "powershell with no -Command",
                7: r"powershell - \(code from stdin", 8: r"x\.cmd \(a cmd\.exe script", 9: r"x\.bat \(a cmd\.exe script",
                10: r"%~dp0x\.cmd \(a cmd\.exe script", 11: r"%~dp0x\.cmd \(a cmd\.exe script", 12: "%%i", 13: "%X%"}
        pats += [r"^NOCHANGE run\.cmd:{}: {}".format(n + 1 + k, w) for k, w in want.items()]
        body = ["subprocess.run(['powershell', '-c', 'r`i x'])", "subprocess.run(['cmd', '/c', 'd%OS:~0,0%el x'])",
                "os.system('powershell < x.txt')", "subprocess.run(['cmd', '/c', 'x.cmd'])",
                "subprocess.run(['cmd', '/c', 'rd C:\\\\x ' + p])", "subprocess.run('dir ' + p, shell=True)",
                "os.system(f'echo {p}')", "subprocess.run(['powershell', '-NoProfile', p])"]
        py = self.py_plants(body)
        pats += [r"^NOCHANGE runkit\.py:{}: powershell code: a backtick ".format(py),
                 r"^NOCHANGE runkit\.py:{}: cmd /c: %OS:~0,0% ".format(py + 1),
                 r"^NOCHANGE runkit\.py:{}: powershell with no -Command ".format(py + 2),
                 r"^NOCHANGE runkit\.py:{}: x\.cmd \(a cmd\.exe script".format(py + 3),
                 r"^NOCHANGE runkit\.py:{}: cmd with an argument this check cannot know ".format(py + 4),
                 r"^NOCHANGE runkit\.py:{}: a shell line with a part this check cannot know ".format(py + 5),
                 r"^NOCHANGE runkit\.py:{}: a shell line with a part this check cannot know ".format(py + 6),
                 r"^NOCHANGE runkit\.py:{}: powershell with an argument this check cannot know ".format(py + 7)]
        out = self.fails(*pats)
        for x in ok:
            for k in range(at[x], at[x] + x.count("\n") + 1):
                self.assertNotRegex(out, r"(?m)^\w+ run\.ps1:{}: ".format(k), x)
        self.assertNotRegex(out, r"(?m)^\w+ run\.cmd:([1-9]|1[0-3]): ")   # run.cmd's own lines: %ERRORLEVEL%, %RC%, %*

    def test_root_resolved_in_place(self):
        """A KITONLY root stays one when it is resolved in place ($env:PROBE_OUT =
        (Resolve-Path -LiteralPath $env:PROBE_OUT).ProviderPath, as run-probes.ps1 does), and
        only then: a resolve of another variable, another member or another parameter drops it,
        as does an appended suffix to a folder variable."""
        roots, where = WK.PROBE_ROOTS, "w"
        keep = "$env:PROBE_OUT = (Resolve-Path -LiteralPath $env:PROBE_OUT).ProviderPath\n"
        write = "New-Item -ItemType Directory -Force -Path $env:PROBE_OUT | Out-Null\n"
        self.assertEqual([p for p in WK.ps_rules("t.ps1", keep + write, roots, where) if "KITONLY" in p], [])
        for bad in ("$env:PROBE_OUT = (Resolve-Path -LiteralPath $env:TEMP).ProviderPath\n",
                    "$env:PROBE_OUT = (Resolve-Path -LiteralPath $env:PROBE_OUT).Path\n",
                    "$env:PROBE_OUT = (Resolve-Path -Path $env:PROBE_OUT).ProviderPath\n",
                    "$env:PROBE_OUT = (Resolve-Path -LiteralPath $env:PROBE_OUT\\..).ProviderPath\n",
                    "$env:PROBE_OUT = 'C:\\x'\n"):
            self.assertRegex(" ".join(WK.ps_rules("t.ps1", bad + write, roots, where)), r"KITONLY t\.ps1:2: New-Item", bad)
        joined = "$w = Join-Path $env:PROBE_OUT 'w'\n$w = $w + '-x'\nNew-Item -Path $w | Out-Null\n"
        self.assertRegex(" ".join(WK.ps_rules("t.ps1", joined, roots, where)), r"KITONLY t\.ps1:3: New-Item")
        named = "$n = 'w' + '-x'\n$w = Join-Path $env:PROBE_OUT $n\nNew-Item -Path $w | Out-Null\n"
        self.assertEqual([p for p in WK.ps_rules("t.ps1", named, roots, where) if "KITONLY" in p], [])

    def test_partial_line_needs_its_commands(self):
        """A physical line's problem of something missing (READS_PART) is dropped only when its
        statement's reading names the same commands: a join that loses a command (simulated
        here) leaves the line's problem standing, in PowerShell and in cmd.exe text."""
        text = "cmd `\n/c dir\n"
        self.assertEqual(WK.ps_rules("t.ps1", text, {"Kit"}, "w"), [])
        real = WK.ps_statements
        try:
            WK.ps_statements = lambda t: [(1, 2, "/c dir")]
            self.assertRegex(" ".join(WK.ps_rules("t.ps1", text, {"Kit"}, "w")), r"NOCHANGE t\.ps1:1: cmd with no /c")
        finally:
            WK.ps_statements = real
        self.assertEqual(WK.cmd_text_problems("type x.txt | cmd ^\n/c dir\n"), [])
        real = WK.cmd_statements
        try:
            WK.cmd_statements = lambda t: [(1, 2, "echo a")]
            self.assertEqual([n for n, _b in WK.cmd_text_problems("type x.txt | cmd ^\n/c dir\n")], [1])
        finally:
            WK.cmd_statements = real
        self.assertTrue(WK.part_of(2, ["cmd"], [(1, 3, "", ["type", "cmd"])]))
        self.assertFalse(WK.part_of(2, ["cmd", "cmd"], [(1, 3, "", ["cmd"])]))
        self.assertFalse(WK.part_of(4, ["cmd"], [(1, 3, "", ["cmd"])]))

    def test_kitonly_every_writer(self):
        """KITONLY's writer plants: each writing command at a command's place is read with its
        own path parameter: a second writer after ;, the else branch of an if, a -Path inside an
        argument's ( ) that is not the writer's, an alias (ni, ac, tee), an array or -Name:value
        path, a writer named where no command starts; and the probe kit's .psm1. Reading from
        outside while writing into the kit passes."""
        else_branch = "if ($Quick) { Out-File -FilePath $FactsFile -InputObject 1 } else { Out-File -FilePath C:\\x.txt -InputObject 1 }"
        plants = {"Set-Content -Path $FactsFile -Value 1; Set-Content -Path \"$env:USERPROFILE\\x.txt\" -Value 2":
                  r"Set-Content writes to \"\$env:USERPROFILE", else_branch: r"Out-File writes to C:\\x\.txt",
                  "Set-Content -Value (Get-Content -Path $FactsFile) -Path C:\\x.txt": r"Set-Content writes to C:\\x\.txt",
                  "ni -ItemType Directory -Path C:\\x | Out-Null": r"ni writes to C:\\x ",
                  "'x' | ac -Path $env:TEMP": r"ac writes to \$env:TEMP",
                  "'x' | tee C:\\x.txt": "tee writes to a path it does not name",
                  "Set-Content -Path $FactsFile, C:\\x -Value 1": r"Set-Content writes to C:\\x ",
                  "Out-File -FilePath:C:\\x.txt -InputObject 1": r"Out-File writes to C:\\x\.txt",
                  "Get-Command Set-Content | Out-Null": "Set-Content is named where this check reads no command"}
        ok = ["if ($Quick) { Out-File -FilePath $FactsFile -InputObject 1 } else { Out-File -FilePath (Join-Path $Logs 'x') "
              "-InputObject 1 }", "Set-Content -Value (Get-Content -Path C:\\x) -Path $FactsFile",
              "Set-Content -LiteralPath:$FactsFile -Value 1"]
        at = self.lines_after_code("tests/windows/kit/run.ps1", list(plants) + ok)
        pats = [r"^KITONLY run\.ps1:{}: {}".format(at[x], w) for x, w in plants.items()]
        d = os.path.join(self.d, "tests", "windows", "probes")
        os.makedirs(d, exist_ok=True)   # the probe kit (T17) is in the tree
        with open(os.path.join(d, "x.psm1"), "w", encoding="utf-8") as f:
            f.write("Set-Content -Path $env:PROBE_OUT -Value 1; Set-Content -Path C:\\x -Value 2\n"
                    "Export-ModuleMember -Function *\n")
        pats.append(r"^KITONLY tests/windows/probes/x\.psm1:1: Set-Content writes to C:\\x ")
        out = self.fails(*pats)
        for x in ok:
            self.assertNotRegex(out, r"(?m)^\w+ run\.ps1:{}: ".format(at[x]), x)
        self.assertNotIn("x.psm1:2:", out)

    def test_kitonly_python_split_calls(self):
        """KITONLY's runkit.py plants: a write-mode open() and an os.makedirs() whose arguments
        start on the next line, open() by keywords, a ZipFile for writing over lines; a split
        write into the kit and a read pass."""
        body = ["with open(", "        os.path.join(os.environ['USERPROFILE'], 'x.txt'), 'w') as f:", "    f.write('x')",
                "os.makedirs(", "    os.path.join(home, 'x'), exist_ok=True)",
                "open(file=os.path.join(home, 'y'), mode='a')",
                "zipfile.ZipFile(", "    os.path.join(home, 'z.zip'), 'w')",
                "open(", "    os.path.join(logs, 'ok.txt'), 'w')", "open(os.path.join(home, 'r.txt'))"]
        at = self.py_plants(body)
        out = self.fails(r"^KITONLY runkit\.py:{}: open\(os\.path\.join\(os\.environ\['USERPROFILE'\], 'x\.txt'\)\)".format(at),
                         r"^KITONLY runkit\.py:{}: os\.makedirs\(os\.path\.join\(home, 'x'\)\)".format(at + 3),
                         r"^KITONLY runkit\.py:{}: open\(os\.path\.join\(home, 'y'\)\)".format(at + 5),
                         r"^KITONLY runkit\.py:{}: zipfile\.ZipFile\(os\.path\.join\(home, 'z\.zip'\)\)".format(at + 6))
        for k in (at + 8, at + 10):
            self.assertNotRegex(out, r"(?m)^\w+ runkit\.py:{}: ".format(k))

    def test_nochange_python_command_strings(self):
        """A review's runkit.py plants: a cmd /c string, a shell=True string, os.system and
        an f-string, a powershell -c string with an alias, reg through a cmd /c string: each read
        as cmd.exe or run.ps1's rules read it. git passes; a program held in a variable fails (it is
        taken unread only at PY_ARGV_SITES' named step-runner sites)."""
        body = ["subprocess.run(['cmd', '/c', 'rd /s /q ' + home])", "subprocess.run('rd /s /q ' + home, shell=True)",
                "os.system('del /q ' + home)", "os.system(f'rd/s/q {home}')",
                "subprocess.run(['powershell', '-c', 'ri -r ' + home])",
                "subprocess.run(['cmd', '/c', 'reg add HKCU\\\\x /f'])", "subprocess.run(", "    ['cmd', '/c', 'del ' + home])",
                "subprocess.run([home, '/c', 'x'])", "subprocess.run(['git', 'status'])"]
        at = self.py_plants(body)
        want = {0: "rd /s$", 1: "rd /s$", 2: "del$", 3: "rd /s$", 4: "ri$", 5: "reg$", 6: "del$",
                8: r"a program word this check cannot read \(home:"}
        out = self.fails(*[r"^NOCHANGE runkit\.py:{}: {}".format(at + k, w) for k, w in want.items()])
        for k in (9,):
            self.assertNotRegex(out, r"(?m)^\w+ runkit\.py:{}: ".format(at + k))

    def test_link_walk_alias_and_splat(self):
        """A review's LINK plants: Get-ChildItem's -s (Recurse's alias) on $Kit, and a
        hashtable with a Recurse key on a line that names $Kit (a splat)."""
        plants = ["Get-ChildItem $Kit -s | Out-Null", "$gp = @{ Path = $Kit; Recurse = $true }"]
        ok = ["$h = @{ Path = $Logs; Recurse = $true }"]
        at = self.lines_after_code("tests/windows/kit/run.ps1", plants + ok)
        out = self.fails(*[r"^LINK run\.ps1:{}: a recursive walk of the kit's folder \(\$Kit\)".format(at[x]) for x in plants])
        self.assertNotRegex(out, r"(?m)^\w+ run\.ps1:{}: ".format(at[ok[0]]))

    def test_kitcheck_fail_closed_plants(self):
        """Fail-closed plants: a KITONLY Join-Path with a .. part, a LINK
        walk of Split-Path or a relative folder, and runkit.py's modules under another name,
        getattr on them and __import__ of them fail; a Join-Path below the kit and a walk of a
        place below it pass."""
        ps = ["New-Item -Path (Join-Path $Kit '..\\x') -ItemType File",
              "$Up = Join-Path $Kit '..'",
              "New-Item -Path $Up -Name x -ItemType File",
              "Get-ChildItem (Split-Path $Repo) -Recurse | Out-Null",
              "Get-ChildItem . -Recurse | Out-Null",
              "Get-ChildItem .. -Depth 3 | Out-Null"]
        ok = ["New-Item -Path (Join-Path $Kit 'w\\x') -ItemType File", "Get-ChildItem $Repo -Recurse | Out-Null"]
        at = self.lines_after_code("tests/windows/kit/run.ps1", ps + ok)
        out = self.fails(r"^KITONLY run\.ps1:{}: New-Item writes to \(Join-Path \$Kit '\.\.".format(at[ps[0]]),
                         r"^KITONLY run\.ps1:{}: New-Item writes to \$Up".format(at[ps[2]]),
                         *[r"^LINK run\.ps1:{}: a recursive walk of a folder this check cannot tie".format(at[x]) for x in ps[3:]])
        for x in ok:
            self.assertNotRegex(out, r"(?m)^\w+ run\.ps1:{}: ".format(at[x]))
        body = ["import os as o", "o.remove('x')", "from subprocess import run as go", "getattr(os, 'remove')('x')",
                "getattr(shutil, name)", "__import__('os').remove('x')", "__import__(name)", "getattr(signal, 'SIGBREAK', None)",
                "__import__('locale')"]
        at = self.py_plants(body)
        out = self.fails(r"^NOCHANGE runkit\.py:{}: import os as o \(a module under another name".format(at),
                         r"^NOCHANGE runkit\.py:{}: from subprocess import run as go".format(at + 2),
                         r"^NOCHANGE runkit\.py:{}: getattr on os".format(at + 3),
                         r"^NOCHANGE runkit\.py:{}: getattr on shutil".format(at + 4),
                         r"^NOCHANGE runkit\.py:{}: __import__ of os".format(at + 5),
                         r"^NOCHANGE runkit\.py:{}: __import__ of a name built at run time".format(at + 6))
        for k in (at + 7, at + 8):
            self.assertNotRegex(out, r"(?m)^\w+ runkit\.py:{}: ".format(k))

    def test_kitcheck_climbing_walks_and_reached_modules(self):
        """The review of those fixes: with the snapshot in r, a walk of a place below the kit
        that climbs back (a .. part bare, quoted or after a separator; .NET's or an item's
        parent) or of a literal drive or UNC path fails LINK, on one line or over lines; in
        runkit.py a module or name reached by a value (importlib, runpy, sys.modules, globals(),
        vars(os), os.__dict__) fails NOCHANGE. A walk of a quoted child below r passes."""
        ps = ["Get-ChildItem (Join-Path $Repo '..') -Recurse | Out-Null",
              "Get-ChildItem $Repo\\.. -Recurse | Out-Null",
              "Get-ChildItem \"$Repo\\..\" -Recurse | Out-Null",
              "Get-ChildItem ([IO.Path]::GetDirectoryName($Repo)) -Recurse | Out-Null",
              "Get-ChildItem (Get-Item $Repo).Parent.FullName -Recurse | Out-Null",
              "Get-ChildItem C:\\winkit -Recurse | Out-Null",
              "Get-ChildItem \\\\server\\share -Recurse | Out-Null"]
        ok = ["Get-ChildItem (Join-Path $Repo 'tests') -Recurse | Out-Null", "$n = '..'"]
        at = self.lines_after_code("tests/windows/kit/run.ps1", ps + ok + ["Get-ChildItem `", "    -Path (Join-Path $Repo '..') -Recurse | Out-Null"])
        out = self.fails(*[r"^LINK run\.ps1:{}: a recursive walk of a folder this check cannot tie".format(at[x]) for x in ps])
        self.assertRegex(out, r"(?m)^LINK run\.ps1:{}: a recursive walk of a folder this check cannot tie .*'\.\.".format(
            at["    -Path (Join-Path $Repo '..') -Recurse | Out-Null"]))
        for x in ok:
            self.assertNotRegex(out, r"(?m)^\w+ run\.ps1:{}: ".format(at[x]))
        body = ["import importlib", "from importlib import import_module", "import runpy", "sys.modules['os'].remove('x')",
                "globals()['os'].remove('x')", "vars(os)['remove']('x')", "os.__dict__['remove']('x')"]
        at = self.py_plants(body)
        self.fails(r"^NOCHANGE runkit\.py:{}: import importlib \(it loads a module".format(at),
                   r"^NOCHANGE runkit\.py:{}: from importlib import import_module".format(at + 1),
                   r"^NOCHANGE runkit\.py:{}: import runpy".format(at + 2),
                   r"^NOCHANGE runkit\.py:{}: sys\.modules".format(at + 3),
                   r"^NOCHANGE runkit\.py:{}: globals\(\)".format(at + 4),
                   r"^NOCHANGE runkit\.py:{}: vars on os".format(at + 5),
                   r"^NOCHANGE runkit\.py:{}: os\.__dict__".format(at + 6))

    def test_kitcheck_walks_held_in_variables(self):
        """A review of earlier fixes. LINK: a climbing walk held in a variable first (on an
        earlier or a backtick-continued line) fails as a walk of the kit folder; so do a walk
        that names no folder (it walks the current one, the kit folder when run.cmd is
        double-clicked), a Get-ChildItem given a splat (its hashtable is not read) and a walk of
        an $env: value. KITONLY: a Join-Path from $Kit whose ..
        child sits on a backtick-continued line is no kit variable. [IO.Directory] is not an
        item's .Directory: .NET's walk of a place below the kit passes. runkit.py: os, shutil,
        subprocess, sys and builtins only as the base of an attribute, and no dunder name but
        __file__, __name__, __doc__ and __import__."""
        walks = {"$up1 = Join-Path $Repo '..'": "Get-ChildItem $up1 -Recurse | Out-Null",
                 "$up2 = Split-Path $Repo": "Get-ChildItem $up2 -Recurse | Out-Null",
                 "$up3 = (Get-Item $Repo).Parent.FullName": "Get-ChildItem $up3 -Recurse | Out-Null",
                 "$up4 = [IO.Path]::GetDirectoryName($Repo)": "Get-ChildItem $up4 -Recurse | Out-Null",
                 "$up5 = Split-Path -Parent $MyInvocation.MyCommand.Path": "[IO.Directory]::EnumerateFiles($up5, '*', 'AllDirectories') | Out-Null"}
        cont = ["$up6 = Join-Path $Repo `", "    '..'", "Get-ChildItem $up6 -Recurse | Out-Null"]
        nofolder = ["Get-ChildItem -Recurse | Out-Null", "gci -r -Filter *.log | Out-Null",
                    "Get-ChildItem -Recurse -ErrorAction SilentlyContinue | Out-Null"]
        env = ["Get-ChildItem $env:SystemDrive\\ -Recurse | Out-Null"]
        splat = ["$s9 = @{ Recurse = $true }", "Get-ChildItem @s9 | Out-Null"]
        kitonly = ["$o7 = Join-Path $Kit `", "    '..\\x7'", "New-Item -ItemType Directory -Path $o7 -Force | Out-Null"]
        ok = ["$w8 = Join-Path $Kit `", "    'w8'", "New-Item -ItemType Directory -Path $w8 -Force | Out-Null",
              "Get-ChildItem $w8 -Recurse | Out-Null",
              "[IO.Directory]::EnumerateFiles($Logs, '*', 'AllDirectories') | Out-Null",
              "Get-ChildItem -Path $Logs -Filter *.log -Recurse | Out-Null", "$Logs | Get-ChildItem -Recurse | Out-Null",
              "Get-ChildItem -Recurse -Verbose $Logs | Out-Null", "Get-ChildItem -LiteralPath $Logs -Recurse | Out-Null"]
        lines = [x for kv in walks.items() for x in kv] + cont + nofolder + env + splat + kitonly + ok
        at = self.lines_after_code("tests/windows/kit/run.ps1", lines)
        pats = [r"^LINK run\.ps1:{}: a recursive walk of the kit's folder \(\$up{}\)".format(at[w], i)
                for i, w in enumerate(walks.values(), 1)]
        pats.append(r"^LINK run\.ps1:{}: a recursive walk of the kit's folder \(\$up6\)".format(at[cont[2]]))
        pats += [r"^LINK run\.ps1:{}: a recursive walk with no folder named \((Get-ChildItem|gci) walks".format(at[x]) for x in nofolder]
        pats += [r"^LINK run\.ps1:{}: a recursive walk of a folder this check cannot tie .*\$env:SystemDrive".format(at[env[0]])]
        pats += [r"^KITONLY run\.ps1:{}: New-Item writes to \$o7 ".format(at[kitonly[2]])]
        pats += [r"^LINK run\.ps1:{}: a recursive walk this check cannot read \(Get-ChildItem with a splat".format(at[splat[1]])]
        out = self.fails(*pats)
        for x in ok:
            self.assertNotRegex(out, r"(?m)^\w+ run\.ps1:{}: ".format(at[x]))
        body = ["import builtins", "__builtins__['__import__']('os')", "getattr(sys, 'modules')", "vars(sys)",
                "from sys import modules", "sys.__dict__['modules']", "os.__getattribute__('remove')", "[os][0]",
                "(lambda: os)()", "o = shutil", "getattr(signal, 'SIGBREAK', None)", "__import__('locale')", "sys.argv"]
        at = self.py_plants(body)
        out = self.fails(r"^NOCHANGE runkit\.py:{}: import builtins ".format(at),
                         r"^NOCHANGE runkit\.py:{}: __builtins__ ".format(at + 1),
                         r"^NOCHANGE runkit\.py:{}: sys as a value".format(at + 2),
                         r"^NOCHANGE runkit\.py:{}: sys as a value".format(at + 3),
                         r"^NOCHANGE runkit\.py:{}: from sys import modules".format(at + 4),
                         r"^NOCHANGE runkit\.py:{}: __dict__ ".format(at + 5),
                         r"^NOCHANGE runkit\.py:{}: __getattribute__ ".format(at + 6),
                         r"^NOCHANGE runkit\.py:{}: os as a value".format(at + 7),
                         r"^NOCHANGE runkit\.py:{}: os as a value".format(at + 8),
                         r"^NOCHANGE runkit\.py:{}: shutil as a value".format(at + 9))
        for k in (10, 11, 12):
            self.assertNotRegex(out, r"(?m)^\w+ runkit\.py:{}: ".format(at + k))

    def test_kitcheck_reassigned_kit_variables(self):
        """A later review of those fixes. KITONLY: a kit variable stays one only while
        every assignment to it is itself a place in the kit (a later =, +=, foreach, Set-Variable,
        -replace, a function's parameter, -OutVariable, [ref], an = at a line's end), a Join-Path
        whose statement goes on into a pipeline or whose -Path is an array is none, and New-Item's
        -Name is a child (.., a root, a value it cannot read). LINK: a recursive walk of a folder
        written out (\\, /, *, *.log, ~, a relative name) fails. runkit.py: vars(), eval, exec,
        compile, setattr, getattr on an expression or of a module or private name, a module
        reached through an attribute (shutil.os, os.path.os, mod.os), a module's private name,
        operator and functools, and a module as a value fail. Controls pass."""
        new = "New-Item -ItemType Directory -Path {} | Out-Null"
        kit = {
            "k1": ["$k1 = Join-Path $Kit 'x'", "$k1 = 'C:\\Windows\\x'", new.format("$k1")],
            "k2": ["$k2 = Join-Path $Kit 'w' | Split-Path | Split-Path", new.format("(Join-Path $k2 'evil')")],
            "k3": ["$k3 = Join-Path $Kit, 'C:\\Windows' 'x'", new.format("$k3")],
            "k4": ["$k4 = Join-Path $Kit 'x'", "$k4 += '\\..\\..\\evil'", new.format("$k4")],
            "k5": ["$k5 = Join-Path $Kit 'x'", "Set-Variable -Name k5 -Value 'C:\\evil'", new.format("$k5")],
            "k7": ["$k7 = Join-Path $Kit 'w' |", "    Split-Path |", "    Split-Path", new.format("(Join-Path $k7 'evil')")],
            "k10": ["$k10 = Join-Path $Kit 'x'", "foreach ($k10 in @('C:\\evil')) { " + new.format("$k10") + " }"],
            "k13": ["$k13 = Join-Path $Kit 'x'", "$k13 = $k13 -replace 'winkit.*', 'evil'", new.format("$k13")],
            "k15": ["function W15([string]$k15) { " + new.format("$k15") + " }", "$k15 = Join-Path $Kit 'x'"],
            "k16": ["$k16 = Join-Path $Kit 'x'", "Get-Item C:\\ -OutVariable k16 | Out-Null", new.format("$k16")],
            "k17": ["$k17 = Join-Path $Kit 'x'", "$r17 = [ref]$k17", new.format("$k17")],
            "k18": ["$a18 = $k18 = 'C:\\evil'", "$k18 = Join-Path $Kit 'x'", new.format("$k18")],
            "k19": ["$k19 = Join-Path $Kit 'x'", "$k19, $a19 = 'C:\\evil', 1", new.format("$k19")],
            "k21": ["$k21 = Join-Path $Kit 'x'", "$k21 =", "    'C:\\evil'", new.format("$k21")],
            "k24": ["$k24 = Join-Path $Kit 'x'", "if ($Quick) { $k24 = 'C:\\evil' }", new.format("$k24")],
        }
        names = ["New-Item -ItemType Directory -Path $Kit -Name '..\\evil' | Out-Null",
                 "New-Item -ItemType File -Path (Join-Path $Kit 'x') -Name '..\\..\\e.txt' -Value 'x' | Out-Null",
                 "New-Item -ItemType Directory -Path $Kit -Name '\\evil' | Out-Null",
                 "New-Item -ItemType Directory -Path $Kit -N:$RunId | Out-Null"]
        walks = ["Get-ChildItem '\\' -Recurse | Out-Null", "Get-ChildItem / -Recurse | Out-Null",
                 "Get-ChildItem *.log -Recurse | Out-Null", "Get-ChildItem * -Recurse | Out-Null",
                 "Get-ChildItem ~ -Recurse | Out-Null", "Get-ChildItem -Path:'\\' -Recurse | Out-Null",
                 "Get-ChildItem -LiteralPath logs -Recurse | Out-Null"]
        ok = ["$c1 = Join-Path $Kit 'x'", "$c1 = $Logs", new.format("$c1"),
              "$c2 = Join-Path -Path $Kit -ChildPath 'x'", new.format("$c2"),
              "$c3 = Join-Path (Join-Path $Kit 'a') 'b'", new.format("$c3"),
              "New-Item -ItemType File -Path $Logs -Name 'x.txt' -Value 'x' | Out-Null",
              "Get-ChildItem *.log | Out-Null", "Get-ChildItem -Path $Logs -Filter *.log -Recurse | Out-Null"]
        lines = [x for v in kit.values() for x in v] + names + walks + ok
        at = self.lines_after_code("tests/windows/kit/run.ps1", lines)
        pats = [r"^KITONLY run\.ps1:{}: New-Item writes to .*\${}\b".format(at[v[-1]] if k != "k15" else at[v[0]], k)
                for k, v in kit.items()]
        pats += [r"^KITONLY run\.ps1:{}: New-Item writes to -Name ".format(at[x]) for x in names]
        pats += [r"^LINK run\.ps1:{}: a recursive walk of a folder written out \(Get-ChildItem of ".format(at[x]) for x in walks]
        out = self.fails(*pats)
        for x in ok:
            self.assertNotRegex(out, r"(?m)^\w+ run\.ps1:{}: ".format(at[x]))
        body = ["getattr(os.path, 'os').remove(p)", "x = shutil.os", "vars()['os'].remove(p)", "eval('o' + 's')",
                "shutil._rmtree_unsafe(p, None)", "os.path.os.unlink(p)", "import operator", "import functools",
                "functools.partial(getattr, os.path)('os')", "mod = os.path", "mod.os.remove(p)", "getattr(mod, 'os')",
                "getattr(signal, 'SIG' + 'INT')", "import tempfile", "tempfile._os.remove(p)", "t = tempfile",
                "__import__('tempfile')._os", "from tempfile import _os", "sys._getframe(0)", "exec('x = 1')",
                "compile('1', 'x', 'eval')", "zipfile.os", "__import__('operator')", "setattr(sys, 'x', 1)",
                "getattr(signal, 'SIGBREAK', None)", "__import__('locale').getpreferredencoding(False)",
                "q = norm_dir(p, mod=os.path)", "q = sys.flags.isolated", "q = os.path.join(p, 'x')"]
        at = self.py_plants(body)
        want = {0: "getattr on an expression", 1: r"shutil\.os \(a module reached", 2: r"vars\(\)", 3: r"eval\(\)",
                4: r"shutil\._rmtree_unsafe \(a private name", 5: r"os\.path\.os \(a module reached",
                6: "import operator", 7: "import functools", 8: "getattr as a value", 10: r"mod\.os \(an attribute",
                12: "getattr with a name built", 14: r"tempfile\._os \(a private", 15: "tempfile as a value",
                16: r"__import__\('tempfile'\)\._os", 17: "from tempfile import _os", 18: r"sys\._getframe",
                19: r"exec\(\)", 20: r"compile\(\)", 21: r"zipfile\.os \(a module reached", 22: "__import__ of operator",
                23: r"setattr\(\)"}
        want[11] = r"getattr\(mod, 'os'\)"
        out = self.fails(*[r"^NOCHANGE runkit\.py:{}: {}".format(at + k, w) for k, w in want.items()])
        for k in (24, 25, 26, 27, 28):
            self.assertNotRegex(out, r"(?m)^\w+ runkit\.py:{}: ".format(at + k))

    def test_kitcheck_one_path_rule(self):
        """A review of KITONLY: every path value is read by one rule (kit_place), whether it
        is assigned, a writer's path parameter, a .NET writer's first argument or a redirect's
        target. A Join-Path piped on, given an array or followed by a member call (.Replace,
        .Remove) is no place in the kit inline as in a variable; a bracket pair comes off only
        when its ( closes at the end; any unambiguous prefix of a -*Variable parameter (-OutV,
        -ErrorVar, -Pipe) assigns. runkit.py: os.path.join's later parts must be literal children
        (no .., root, drive or value). Controls pass."""
        new = "New-Item -ItemType File -Path {} -Force | Out-Null"
        fail = {
            "pipe": new.format("(Join-Path $Kit 'x' | Split-Path | Split-Path | Join-Path -ChildPath 'evil.txt')"),
            "array": new.format("(Join-Path $Kit , 'C:\\Users\\Public' 'x')"),
            "remove": new.format("(Join-Path $Kit 'evil.txt').Remove(3, 7)"),
            "replace": "Set-Content -Path (Join-Path $Kit 'w').Replace('winkit\\w', 'Users\\Public\\x') -Value 'x'",
            "redir-remove": "'x' > (Join-Path $Kit 'evil.txt').Remove(3, 7)",
            "redir-pipe": "'x' >> (Join-Path $Kit 'x' | Split-Path | Split-Path | Join-Path -ChildPath 'e')",
            "redir-dotdot": "'x' > (Join-Path $Kit '..\\evil.txt')",
            "redir-text": "'x' 2> $Logs\\..\\evil.txt",
            "net-remove": "[IO.File]::WriteAllText((Join-Path $Kit 'evil.txt').Remove(3, 7), 'x')",
            "net-dotdot": "[System.IO.File]::AppendAllText((Join-Path $Kit '..\\evil.txt'), 'x')",
        }
        assigned = {
            "zq": ["$zq = (Join-Path $Kit 'w').Replace('winkit\\w', 'Users\\Public')", new.format("$zq")],
            "zv": ["$zv = Join-Path $Kit 'w'", "'C:\\Users\\Public\\x' | ForEach-Object { $_ } -OutV zv | Out-Null",
                   new.format("$zv")],
            "zw": ["$zw = Join-Path $Kit 'w'", "Get-Item C:\\nothing -ErrorVar zw -ErrorAction SilentlyContinue",
                   new.format("$zw")],
            "zx": ["$zx = Join-Path $Kit 'w'", "Get-ChildItem $Logs -Pipe zx | Out-Null", new.format("$zx")],
        }
        ok = ["$zc = Join-Path $Kit 'w'", new.format("$zc"), new.format("(Join-Path $Kit 'w')"),
              new.format("((Join-Path $Kit 'w'))"), "'x' | Out-File -FilePath (Join-Path $Logs 'x.txt')",
              "'x' > (Join-Path $Logs 'r.txt')", "'x' 2> $null", "'x' >> $Logs",
              "[IO.File]::WriteAllText((Join-Path $Logs 'n.txt'), 'x')"]
        lines = list(fail.values()) + [x for v in assigned.values() for x in v] + ok
        at = self.lines_after_code("tests/windows/kit/run.ps1", lines)
        pats = [r"^KITONLY run\.ps1:{}: (New-Item|Set-Content|the redirect \d?>>?|\[IO\.\*\]::\w+) writes to ".format(
            at[x]) for x in fail.values()]
        pats += [r"^KITONLY run\.ps1:{}: New-Item writes to \${} ".format(at[v[-1]], k) for k, v in assigned.items()]
        out = self.fails(*pats)
        for x in ok:
            self.assertNotRegex(out, r"(?m)^\w+ run\.ps1:{}: ".format(at[x]))
        body = ["write_text(os.path.join(p, '..', 'evil.txt'), 'x')", "write_text(os.path.join(p, 'C:\\\\Windows\\\\e'), 'x')",
                "open(os.path.join(p, os.environ['SystemRoot'], 'x'), 'w')", "zipfile.ZipFile(os.path.join(p, '..', 'x.zip'), 'w')",
                "os.makedirs(os.path.join(p, 'a/../..', 'x'))", "os.makedirs(os.path.join(p, '/etc'))",
                "write_text(os.path.join(p, s), 'x')",
                "write_text(os.path.join(p, 'x.txt'), 'x')", "os.makedirs(os.path.join(p, 'a', 'b.c'), exist_ok=True)"]
        at = self.py_plants(body)
        out = self.fails(*[r"^KITONLY runkit\.py:{}: \S+\(os\.path\.join\(.*writes to a path not named by".format(at + k)
                           for k in range(7)])
        for k in (7, 8):
            self.assertNotRegex(out, r"(?m)^\w+ runkit\.py:{}: ".format(at + k))

    def test_outvar_prefixes(self):
        """PS_OUTVAR reads every spelling Windows PowerShell 5.1 binds to a -*Variable parameter:
        names, aliases and unambiguous prefixes; not the ambiguous ones (-Out: OutBuffer too; -B:
        Import-LocalizedData's BaseDirectory too). ps_var_binds reads its value as a plain name,
        bare or quoted, in each form (-Name value, -Name:value)."""
        for w in ("OutVariable", "OutV", "outvar", "ov", "PipelineVariable", "Pipe", "pv", "ErrorVar", "ev", "WarningV",
                  "wv", "InformationV", "iv", "Variable", "Va", "BindingVariable", "Bi"):
            for form in ("Get-Item x -{} zz", "Get-Item x -{}:zz", "Get-Item x -{} 'zz'", "Get-Item x -{}: \"+zz\""):
                s = form.format(w)
                lx = WK.PsLex(s)
                self.assertTrue(WK.PS_OUTVAR.search(lx.code), s)
                self.assertEqual(WK.ps_var_binds(s, lx.code, lx.bare), ({"zz"}, []), s)
        for w in ("Out", "o", "e", "Error", "w", "Warning", "i", "Information", "v", "Verbose", "OutBuffer", "Path", "B", "b"):
            self.assertIsNone(WK.PS_OUTVAR.search("Get-Item x -{} zz".format(w)), w)

    def test_kitcheck_values_and_written_args(self):
        """The fix review of KITONLY: a -*Variable parameter or a splat's key whose value is
        not a plain literal name, $PSDefaultParameterValues and .Add() of such a key are KITONLY
        problems, and a literal one (a splat's key, -BindingVariable) ends the variable it names;
        [IO.File]::Copy is read by its destination (the second argument), Move and Replace by
        each path they write; a listed .NET writer reached other than by a call (.Invoke(...) is
        read as a call) or the type as a value fails. Controls pass (claude's own -p on a pinned
        claude call: test_kitcheck_native_exemption)."""
        new = "New-Item -ItemType File -Path {} -Force | Out-Null"
        fail = {
            "copy1": "[IO.File]::Copy((Join-Path $Kit 'a.txt'), 'C:\\Windows\\evil.txt', $true)",
            "copy2": "[System.IO.File]::Copy($Logs, 'C:\\Users\\Public\\evil.txt')",
            "copy-none": "[IO.File]::Copy((Join-Path $Logs 'a.txt'))",
            "move": "[IO.File]::Move((Join-Path $Kit 'a.txt'), 'C:\\Users\\Public\\evil.txt')",
            "invoke": "[IO.File]::WriteAllText.Invoke('C:\\Users\\Public\\e.txt', 'x')",
            "method": "$wr = [IO.File]::WriteAllText",
            "type": "$ft = [IO.File]",
            "o1": "Get-Item C:\\ -OutVariable ('zz1') | Out-Null",
            "o7": "Get-Item C:\\ -OutVariable:('zz7') | Out-Null",
            "o2": "Get-Item C:\\ -OutVariable $nm2 | Out-Null",
            "o8": "Get-Item C:\\nothing -ErrorVar ('zz8') -ErrorAction SilentlyContinue",
            "o9": "$PSDefaultParameterValues['Get-Item:OutVariable'] = 'zz9'",
            "key-value": "$sp4 = @{ Path = 'C:\\'; ov = $nm2 }",
            "key-index": "$sp4['OutVariable'] = $nm2",
            "key-member": "$sp4.OutVariable = $nm2",
            "key-add": "$sp4.Add('OutVariable', 'zz4')",
        }
        assigned = {
            "zz3": ["$zz3 = Join-Path $Kit 'w'", "$sp3 = @{ OutVariable = 'zz3' }", "Get-Item C:\\ @sp3 | Out-Null",
                    new.format("$zz3")],
            "zz5": ["$zz5 = Join-Path $Kit 'w'", "$sp5 = @{", "    Path = 'C:\\'", "    'OutVariable' = 'zz5'", "}",
                    "Get-Item @sp5 | Out-Null", new.format("$zz5")],
            "zz10": ["$zz10 = Join-Path $Kit 'w'", "Import-LocalizedData -BindingVariable zz10 -BaseDirectory $Kit -FileName 'd.psd1'",
                     new.format("$zz10")],
        }
        ok = ["[IO.File]::Copy('C:\\Windows\\win.ini', (Join-Path $Logs 'b.txt'), $true)",
              "[IO.File]::Copy((Join-Path $Kit 'a.txt'), (Join-Path $Logs 'b.txt'))",
              "[IO.File]::WriteAllText.Invoke((Join-Path $Logs 'n.txt'), 'x')",
              "$zc = Join-Path $Kit 'w'", "Get-Item C:\\ -OutVariable 'zo' | Out-Null", "Get-Item C:\\ -ov:+zp | Out-Null",
              new.format("$zc"), "$h = @{ step = 'x'; variant = '-' }", "Get-ChildItem -Path $Logs -Pipe zq | Out-Null"]
        lines = list(fail.values()) + [x for v in assigned.values() for x in v] + ok
        at = self.lines_after_code("tests/windows/kit/run.ps1", lines)
        pats = [r"^KITONLY run\.ps1:{}: ".format(at[x]) for x in fail.values()]
        pats += [r"^KITONLY run\.ps1:{}: New-Item writes to \${} ".format(at[v[-1]], k) for k, v in assigned.items()]
        out = self.fails(*pats)
        self.assertRegex(out, r"(?m)^KITONLY run\.ps1:{}: \[IO\.\*\]::Copy writes to 'C:\\Windows\\evil\.txt' ".format(
            at[fail["copy1"]]))
        self.assertRegex(out, r"(?m)^KITONLY run\.ps1:{}: -OutVariable \('zz1'\) assigns a variable by a name".format(
            at[fail["o1"]]))
        for x in ok:
            self.assertNotRegex(out, r"(?m)^\w+ run\.ps1:{}: ".format(at[x]))

    def test_kitcheck_native_exemption(self):
        """Review of an earlier fix (major): no program name is trusted to take a -*Variable
        spelling as its own argument. where is Where-Object's alias, git and tar can be made an
        alias or a function, and a command right after an = in a $( ) is a command: each of these
        assigns a kit variable by a name the check cannot read, and fails. Only claude's -p on a
        claude call PROBES' allowlist pins, in a script with no other claude line, is claude's
        own argument; claude -p in run.ps1 (no --plugin-dir, not pinned) fails."""
        new = "New-Item -ItemType File -Path (Join-Path {} 'e.txt') -Force | Out-Null"
        fail = {
            "where-ov": ["$zq1 = Join-Path $Kit 'w'", "Get-Item C:\\Users\\Public | where -OutVariable ('zq1') { $true } | Out-Null",
                   new.format("$zq1")],
            "where-pv": ["$zq22 = Join-Path $Kit 'w'", "Get-Item C:\\Users\\Public | where -PipelineVariable ('zq22') { $true } | Out-Null",
                   new.format("$zq22")],
            "subexpr-ov": ["$zq13 = Join-Path $Kit 'w'", "& git --version $($null=Get-Item C:\\Users\\Public -OutVariable ('zq13'))",
                    new.format("$zq13")],
            "alias-tar": ["$zq15 = Join-Path $Kit 'w'", "Set-Alias tar Get-Item", "tar C:\\Users\\Public -OutVariable ('zq15')",
                    new.format("$zq15")],
            "function-git": ["$zq16 = Join-Path $Kit 'w'", "function git { [CmdletBinding()] param() 'C:\\Users\\Public' }",
                    "git -OutVariable ('zq16')", new.format("$zq16")],
            "claude": ["$o = & claude -p 'a prompt -ov $x' --output-format json"],
        }
        lines = [x for v in fail.values() for x in v]
        at = self.lines_after_code("tests/windows/kit/run.ps1", lines)
        binds = {"where-ov": 1, "where-pv": 1, "subexpr-ov": 1, "alias-tar": 2, "function-git": 2, "claude": 0}
        pats = [r"^KITONLY run\.ps1:{}: -\w+ \S.* assigns a variable by a name this check cannot read".format(at[v[binds[k]]])
                for k, v in fail.items()]
        self.fails(*pats)   # each fails at its binding line (the variable's name cannot be read there)
        bound = " --model $env:PROBE_MODEL --max-turns $env:PROBE_MAX_TURNS --effort $env:PROBE_EFFORT"
        call = "$o = & claude -p 'say hi' --plugin-dir (Join-Path $PSScriptRoot 'plugin')" + bound + "\n"
        self.probe_script(call)
        code, out = run(["--check"], root=self.d)
        self.assertNotRegex(out, r"(?m)^\w+ tests/windows/probes/run-probes\.ps1:1: ", out)
        self.probe_script("function claude { 'x' }\n" + call)
        out = self.fails(r"^PROBES tests/windows/probes/run-probes\.ps1:1: ",
                         r"^KITONLY tests/windows/probes/run-probes\.ps1:2: -p 'say hi' assigns a variable")
        lx = WK.PsLex(call.strip())
        self.assertEqual(WK.ps_var_binds(call.strip(), lx.code, lx.bare, True), (set(), []))
        self.assertEqual(len(WK.ps_var_binds(call.strip(), lx.code, lx.bare, False)[1]), 1)

    def test_kitcheck_literal_forms(self):
        """Review of an earlier fix (minor): KITONLY's literal forms that passed. $PSScriptRoot
        assigned anywhere ends $Kit as a root; a DATA section assigns its variable; a -*Variable
        key set by an op=, .Item( ) = or .set_Item( ), or written as an expression key, fails; a
        .NET writer's method named by a value fails; a New-Item of a HardLink (or any type but
        File or Directory written out) fails but run.ps1's junction line."""
        new = "New-Item -ItemType File -Path (Join-Path {} 'e.txt') -Force | Out-Null"
        fail = {
            "data-section": ["$zq7 = Join-Path $Kit 'w'", "data zq7 { 'C:\\Users\\Public' }", new.format("$zq7")],
            "key-plus-eq": ["$h8 = @{ Path = 'C:\\' }", "$h8['OutVariable'] += 'zq8'"],
            "member-plus-eq": ["$h9 = @{ Path = 'C:\\' }", "$h9.ov += 'zq9'"],
            "item-assign": ["$h10 = @{ Path = 'C:\\' }", "$h10.Item('OutVariable') = 'zq10'"],
            "set-item": ["$h11 = @{ Path = 'C:\\' }", "$h11.set_Item('ov', 'zq11')"],
            "expr-key": ["$h12 = @{ ('OutVariable') = 'zq14' }"],
            "var-key": ["$h13 = @{ Path = 'C:\\'; $k13 = 'zq14' }"],
            "method-var": ["$m12 = 'WriteAllText'", "[IO.File]::$m12('C:\\Users\\Public\\e.txt', 'x')"],
            "method-quoted": ["[System.IO.File]::'WriteAllText'('C:\\Users\\Public\\e.txt', 'x')"],
            "hardlink": ["New-Item -ItemType HardLink -Path (Join-Path $Kit 'hx') -Value 'C:\\Users\\Public\\target.txt' | Out-Null"],
            "symlink-type": ["New-Item -Type SymbolicLink -Path (Join-Path $Kit 'sx') -Value 'C:\\Users' | Out-Null"],
            "itemtype-number": ["New-Item -It:'3' -Path (Join-Path $Kit 'sy') -Value 'C:\\Users' | Out-Null"],
        }
        ok = ["New-Item -ItemType 'Directory' -Path (Join-Path $Kit 'okd') -Force | Out-Null",
              "New-Item -ItemType file -Path (Join-Path $Kit 'okf') -Force | Out-Null",
              "$h14 = @{ Path = (Join-Path $Kit 'w'); 'Force' = $true; Filter = { $_ } }"]
        lines = [x for v in fail.values() for x in v] + ok
        at = self.lines_after_code("tests/windows/kit/run.ps1", lines)
        pats = [r"^KITONLY run\.ps1:{}: New-Item writes to \(Join-Path \$zq7".format(at[fail["data-section"][-1]])]
        pats += [r"^KITONLY run\.ps1:{}: \S.* (sets a -\*Variable key with \+=|gives a -\*Variable parameter to a "
                 r"hashtable's \.(Item|set_Item)\( \))".format(at[fail[k][-1]]) for k in ("key-plus-eq", "member-plus-eq", "item-assign", "set-item")]
        pats += [r"^KITONLY run\.ps1:{}: \S+ is a hashtable key written as an expression".format(at[fail[k][-1]])
                 for k in ("expr-key", "var-key")]
        pats += [r"^KITONLY run\.ps1:{}: \[(System\.)?IO\.File\]::\s*\S names its method by a value".format(at[fail[k][-1]])
                 for k in ("method-var", "method-quoted")]
        pats += [r"^KITONLY run\.ps1:{}: New-Item -ItemType \S+ \(a link".format(at[fail[k][-1]]) for k in ("hardlink", "symlink-type", "itemtype-number")]
        out = self.fails(*pats)
        for x in ok:
            self.assertNotRegex(out, r"(?m)^\w+ run\.ps1:{}: ".format(at[x]))
        self.assertNotRegex(out, r"(?m)^KITONLY run\.ps1:\d+: New-Item -ItemType Junction")
        # $PSScriptRoot assigned: $Kit is no root, so every write under it fails
        edit(self.d, "tests/windows/kit/run.ps1", "$code = 1\n", "$code = 1\n$PSScriptRoot = 'C:\\Users\\Public'\n")
        out = self.fails(r"^KITONLY run\.ps1:\d+: New-Item writes to \$LockDir ")

    def test_link_depth_prefix_and_net_walks(self):
        """LINK reads -Dep and -Dept as -Depth, and a .NET enumeration of the kit folder whose
        option is not TopDirectoryOnly written out (a number, quoted or not: '1' converts to
        AllDirectories; a variable; another word) as a recursive walk, the static call's and an
        item's alike; TopDirectoryOnly, written out, and a call with no option pass."""
        fail = ["Get-ChildItem -Path $Kit -Dep 9 | Out-Null", "Get-ChildItem -Path $Kit -Dept 9 | Out-Null",
                "[IO.Directory]::GetFiles($Kit, '*', 1) | Out-Null", "[IO.Directory]::GetFiles($Kit, '*', '1') | Out-Null",
                "(Get-Item $Kit).GetFiles('*', '1') | Out-Null", "[IO.Directory]::GetFiles($Kit, '*', 'All') | Out-Null",
                "[IO.Directory]::GetFiles($Kit, $pat9) | Out-Null",
                "[IO.Directory]::EnumerateFileSystemEntries($Kit, '*', $so9) | Out-Null",
                "[System.IO.Directory]::GetDirectories($Kit, '*', 'AllDirectories') | Out-Null",
                "(Get-Item $Kit).EnumerateFiles('*', [IO.SearchOption]1) | Out-Null"]
        ok = ["[IO.Directory]::GetFiles($Kit, '*', 'TopDirectoryOnly') | Out-Null",
              "(Get-Item $Kit).GetFiles('*.log', 'topdirectoryonly') | Out-Null", "(Get-Item $Kit).GetFiles('*.log') | Out-Null",
              "[IO.Directory]::GetFiles($Kit, '*', [IO.SearchOption]::TopDirectoryOnly) | Out-Null",
              "[IO.Directory]::GetFiles($Kit) | Out-Null", "Get-ChildItem -Path $Kit -Filter *.log | Out-Null"]
        at = self.lines_after_code("tests/windows/kit/run.ps1", fail + ok)
        out = self.fails(*[r"^LINK run\.ps1:{}: a recursive walk".format(at[x]) for x in fail])
        for x in ok:
            self.assertNotRegex(out, r"(?m)^\w+ run\.ps1:{}: ".format(at[x]))

    def test_kit_place_brackets(self):
        """kit_place takes a bracket pair off only when the opening ( closes at the value's end."""
        kv = {"kit", "logs"}
        for v in ("$Kit", "(Join-Path $Kit 'w')", "((Join-Path $Logs 'x'))", "Join-Path -Path $Kit -ChildPath 'w'",
                  "(Join-Path (Join-Path $Kit 'a') 'b')", "(Join-Path $Kit 'a(b)')", "(Join-Path $Kit ')' )"):
            self.assertTrue(WK.kit_place(v, kv), v)
        for v in ("(Join-Path $Kit 'w').Replace('a', 'b')", "(Join-Path $Kit 'w') + '\\..'", "($Kit).Substring(0, 3)",
                  "(Join-Path $Kit 'w')[0]", "(Join-Path $Kit 'w' | Split-Path)", "(Join-Path $Kit '..')", "($Kit, 'C:\\x')", "$Other"):
            self.assertFalse(WK.kit_place(v, kv), v)

    def test_run_lock_guards_the_junction(self):
        """One run of a kit at a time from any session (FX-23): run.ps1 holds byte 1 of
        w\\run.lock and tries byte 0, runkit.py's lock, before it touches gb or writes its facts;
        runkit.py locks byte 0. The session mutex stays."""
        with open(os.path.join(REPO, "tests", "windows", "kit", "run.ps1"), encoding="utf-8") as f:
            ps = f.read()
        lock = ps.index("$RunLock.Lock(1, 1)")
        self.assertLess(ps.index("'Local\\winkit-run'"), lock)
        self.assertLess(lock, ps.index("$RunLock.Lock(0, 1)"))
        for later in ("$Junction = Join-Path $Kit 'gb'", "Out-File -FilePath $FactsFile", "New-Item -ItemType Directory -Path $Logs"):
            self.assertLess(ps.index("$RunLock.Unlock(0, 1)"), ps.index(later), later)
        self.assertIn("$LockFile = Join-Path $LockDir 'run.lock'", ps)
        self.assertIn("$LockDir = Join-Path $Kit 'w'", ps)
        with open(os.path.join(REPO, "tests", "windows", "kit", "runkit.py"), encoding="utf-8") as f:
            rk = f.read()
        take = rk[rk.index("def take_lock"):rk.index("LOCKS.append(f)")]
        self.assertIn('os.path.join(kit, "w", "run.lock")', take)
        self.assertIn("f.seek(0)", take)
        self.assertIn("msvcrt.locking(f.fileno(), msvcrt.LK_NBLCK, 1)", take)

    def test_probe_claude_bound(self):
        """A review's PROBES plants: every claude call but --version names --max-turns
        $env:PROBE_MAX_TURNS and --model $env:PROBE_MODEL (the O-9 bound), and none bypasses
        permission prompts."""
        good = ("& claude --plugin-dir x -p 'hi' --model $env:PROBE_MODEL --max-turns $env:PROBE_MAX_TURNS --effort $env:PROBE_EFFORT\n"
                "& claude --plugin-dir x -p 'hi' --model=$env:PROBE_MODEL --max-turns ${env:PROBE_MAX_TURNS} --effort $env:PROBE_EFFORT\n")
        bound = " --model $env:PROBE_MODEL --max-turns $env:PROBE_MAX_TURNS --effort $env:PROBE_EFFORT"
        plants = ["& claude --plugin-dir x -p 'hi'", "& claude --plugin-dir x -p 'hi' --model $env:PROBE_MODEL --max-turns 50",
                  "& claude --plugin-dir x -p 'hi' --max-turns $env:PROBE_MAX_TURNS --effort $env:PROBE_EFFORT --model opus",
                  "& claude --plugin-dir x -p 'hi' --dangerously-skip-permissions" + bound,
                  "& claude --plugin-dir x -p 'hi' --permission-mode bypassPermissions" + bound,
                  "& claude --plugin-dir x -p 'hi' --permission-mode=bypassPermissions" + bound,
                  # an earlier review's unfixed PROBES finding: effort is part of
                  # the bound, a call continued past its line is refused, and a bound flag given twice too
                  "& claude --plugin-dir x -p 'hi' --model $env:PROBE_MODEL --max-turns $env:PROBE_MAX_TURNS",
                  "& claude --plugin-dir x -p 'hi'" + bound + " `",
                  "& claude --plugin-dir x -p 'hi'" + bound + " --max-turns 200"]
        self.probe_script(good + "".join(x + "\n" for x in plants))
        out = self.fails(r"^PROBES tests/windows/probes/run-probes\.ps1:3: claude without --max-turns \$env:PROBE_MAX_TURNS",
                         r"^PROBES tests/windows/probes/run-probes\.ps1:4: claude without --max-turns \$env:PROBE_MAX_TURNS",
                         r"^PROBES tests/windows/probes/run-probes\.ps1:5: claude without --model \$env:PROBE_MODEL",
                         r"^PROBES tests/windows/probes/run-probes\.ps1:6: claude --dangerously-skip-permissions \(permission",
                         r"^PROBES tests/windows/probes/run-probes\.ps1:7: claude --permission-mode bypassPermissions",
                         r"^PROBES tests/windows/probes/run-probes\.ps1:8: claude --permission-mode bypassPermissions",
                         r"^PROBES tests/windows/probes/run-probes\.ps1:9: claude without --effort \$env:PROBE_EFFORT",
                         r"^PROBES tests/windows/probes/run-probes\.ps1:10: a claude call that goes on past its line",
                         r"^PROBES tests/windows/probes/run-probes\.ps1:11: claude gives --max-turns more than once")
        self.assertNotRegex(out, r"(?m)^\w+ tests/windows/probes/run-probes\.ps1:[12]: ")

    def test_probe_claude_fail_closed(self):
        """An integration review: PROBES fails closed. Each argument after claude is a
        literal word, a bound $env:PROBE_* value after its own flag or --plugin-dir's value;
        --settings, --setting-sources, --allowedTools, --allowed-tools and --add-dir are refused in
        any spelling, and so is a line that goes on into the next one."""
        bound = " --model $env:PROBE_MODEL --max-turns $env:PROBE_MAX_TURNS --effort $env:PROBE_EFFORT"
        call = "& claude --plugin-dir x -p 'hi'" + bound
        good = ("$o = & claude -p \"say hi\" --plugin-dir (Join-Path $PSScriptRoot 'plugin')" + bound + " 2>&1 | "
                "Out-File -FilePath (Join-Path $env:PROBE_OUT 'p.txt')\n"
                "& claude --plugin-dir=plugin -p 'it''s' --output-format json" + bound + "\n")
        flag = r"claude {} \(a probe session loads only the tester's own setup and the probe plugin\)$"
        shape = r"claude argument {} is not a literal word \(a bracketed, array, splatted or variable argument "
        goes_on = r"a claude call that goes on past its line \(it ends in '{}'\)"
        plants = [(call + " --settings s.json", flag.format("--settings")),
                  (call + " --settings=s.json", flag.format(r"--settings=s\.json")),
                  (call + " '--settings' s.json", flag.format("'--settings'")),
                  (call + " --setting-sources user", flag.format("--setting-sources")),
                  (call + " --allowedTools Bash", flag.format("--allowedTools")),
                  (call + " --allowed-tools Bash", flag.format("--allowed-tools")),
                  (call + " --add-dir C:\\x", flag.format("--add-dir")),
                  (call + " (Get-Flags)", shape.format(r"\(Get-Flags\)")),
                  (call + " $(Get-Flags)", shape.format(r"\$\(Get-Flags\)")),
                  (call + " [string]x", shape.format(r"\[string\]x")),
                  (call + " @('--add','x')", shape.format(r"@\('--add','x'\)")),
                  (call + " a,b", shape.format("a,b")),
                  (call + " @extra", shape.format("@extra")),
                  (call + " $more", shape.format(r"\$more")),
                  (call + " $env:PROBE_MODEL", shape.format(r"\$env:PROBE_MODEL")),
                  (call + " \"--x $v\"", shape.format(r'"--x \$v"')),
                  (call + " --%", shape.format("--%")),
                  (call + " {y}", r"a scriptblock on a claude call "),
                  ("& claude --plugin-dir $dir -p 'hi'" + bound, r"claude --plugin-dir \$dir \(its value is a literal or "),
                  ("& claude --plugin-dir x --plugin-dir y -p 'hi'" + bound, r"claude gives --plugin-dir 2 times "),
                  (call + " (", goes_on.format(r"\(")),
                  (call + " ,", goes_on.format(",")),
                  (call + " |", goes_on.format(r"\|")),
                  (call + " `", goes_on.format("`")),
                  ("& claude --version |", goes_on.format(r"\|")), ("& claude -v `", goes_on.format("`"))]
        self.probe_script(good + "".join(p + "\n" for p, _w in plants))
        out = self.fails(*[r"^PROBES tests/windows/probes/run-probes\.ps1:{}: {}".format(3 + i, w) for i, (_p, w) in enumerate(plants)])
        self.assertNotRegex(out, NOT_PINNED + r"\w+ tests/windows/probes/run-probes\.ps1:[12]: ")
        self.assertEqual(len(re.findall(r"(?m)^PROBES tests/windows/probes/run-probes\.ps1:", out)), len(plants))

    def test_probe_claude_anywhere_and_strings_whole(self):
        r"""Review of earlier fixes: PROBES finds claude whatever surrounds it (no blank needed),
        so a call written without blanks, npx or node with Claude Code's cli.js, and claude in a
        .cmd line all fail; a quoted argument that Windows would split again (empty, a " inside,
        a \ at its end, cmd.exe's & | < > ^ %) fails, and so does a --plugin-dir value that
        starts with -."""
        bound = " --model $env:PROBE_MODEL --max-turns $env:PROBE_MAX_TURNS --effort $env:PROBE_EFFORT"
        call = "& claude --plugin-dir x -p 'hi'" + bound
        good = ("& claude --plugin-dir (Join-Path $PSScriptRoot 'probe plugin') -p 'What is 2+2? Answer, in one word.'"
                + bound + "\n& claude.cmd --plugin-dir x -p \"say (hi)\"" + bound + "\n")
        split = r"claude argument {} is a string Windows may split again "
        flag = r"claude {} \(a probe session loads only the tester's own setup and the probe plugin\)$"
        anywhere = [
            "$o=claude --settings x -p 'hi'", "&{claude --settings x -p 'hi'}", "if ($true) {claude --settings x -p 'hi'}",
            "foreach ($p in 1) {claude -p 'hi' --settings x}", "1 | % {claude -p 'hi' --settings x}",
            "claude('--settings','x')", "& claude('--settings','x')", "$o=claude('--settings','x')",
            "claude>$null --settings x -p 'hi'", "& npx @anthropic-ai/claude-code -p 'hi' --settings x",
            "& node (Join-Path $env:APPDATA 'npm\\node_modules\\@anthropic-ai\\claude-code\\cli.js') -p 'hi' --settings x",
            "$claude = 'x'", "Write-Output 'ask claude-code'"]
        plants = [(x, "") for x in anywhere] + [
            (call + " 'a b\" --settings \"c'", split.format("'a b\" --settings \"c'")),
            ("& claude --plugin-dir 'a b\" --settings \"c' -p 'hi'" + bound, r"claude --plugin-dir 'a b"),
            ("& claude --plugin-dir (Join-Path $PSScriptRoot 'plugin') -p 'a b\" --settings \"c'" + bound,
             split.format("'a b\" --settings \"c'")),
            ("& claude.cmd --plugin-dir x -p 'hi'" + bound + " \"x&notepad\"", split.format("\"x&notepad\"")),
            ("& claude.cmd --plugin-dir x -p 'hi'" + bound + " 'x&cl^aude,--settings=e'", split.format("'x&cl\\^aude,--settings=e'")),
            ("& claude.cmd --plugin-dir x -p 'hi'" + bound + " 'a b\"&cl^aude --settings e&rem \"'",
             split.format("'a b\"&cl\\^aude --settings e&rem \"'")),
            ("$o=claude --plugin-dir x -p 'hi'" + bound + " --settings x", flag.format("--settings")),
            ("&{claude --plugin-dir x -p 'hi'" + bound + " --add-dir y}", flag.format("--add-dir")),
            (call + " 'a|b'", split.format(r"'a\|b'")), (call + " 'a<b'", split.format("'a<b'")),
            (call + " 'a>b'", split.format("'a>b'")), (call + " '%PATH%'", split.format("'%PATH%'")),
            (call + " 'a b\\'", split.format(r"'a b\\'")), (call + " ''", split.format("''")),
            (call + " \"\"", split.format('""')),
            ("& claude --plugin-dir (Join-Path $PSScriptRoot 'plugin\\') -p 'hi'" + bound, r"claude --plugin-dir \(Join-Path "),
            ("& claude --plugin-dir --settings x -p 'hi'" + bound, r"claude --plugin-dir --settings \(its value is a literal "),
            ("& claude --plugin-dir=--settings -p 'hi'" + bound, r"claude --plugin-dir --settings \(its value is a literal ")]
        self.probe_script(good + "".join(x + "\n" for x, _w in plants))
        sub = os.path.join(self.d, "tests", "windows", "probes", "plugin")
        os.makedirs(sub)
        with open(os.path.join(sub, "hook.cmd"), "w", encoding="utf-8") as f:
            f.write("@echo off\n@claude -p hi --settings x\nnpx @anthropic-ai/claude-code -p hi --settings x\n")
        pats = [r"^PROBES tests/windows/probes/run-probes\.ps1:{}: {}".format(3 + i, w) for i, (_x, w) in enumerate(plants)]
        pats += [r"^PROBES tests/windows/probes/plugin/hook\.cmd:{}: a \.cmd or \.bat line names claude".format(n) for n in (2, 3)]
        out = self.fails(*pats)
        self.assertNotRegex(out, NOT_PINNED + r"\w+ tests/windows/probes/run-probes\.ps1:[12]: ")
        self.assertEqual(len(re.findall(r"(?m)^PROBES tests/windows/probes/run-probes\.ps1:", out)), len(plants), out)

    def test_probe_lone_cr_bound_names_and_programs(self):
        """Review of earlier fixes: a lone CR (PowerShell ends the # comment there) in a probe
        script fails, so neither a claude call nor a recursive delete can hide behind one; the
        bound variables are named only as their flags' values on a bound claude call (an earlier
        assignment could carry --allowedTools into claude); claude.bat and claude.com are not the
        program; a pipe, comma or ( before a trailing comment still goes on into the next line."""
        bound = " --model $env:PROBE_MODEL --max-turns $env:PROBE_MAX_TURNS --effort $env:PROBE_EFFORT"
        call = "& claude --plugin-dir x -p 'hi'" + bound
        good = call + "\n$out = $env:PROBE_OUT\n"
        named = r"names {} other than as the bound value right after its own flag on a claude call "
        plants = [("$env:PROBE_EFFORT = 'x\\\" --allowedTools Bash'", named.format("PROBE_EFFORT")),
                  ("${env:probe_model} = 'x'", named.format("probe_model")),
                  ("[Environment]::SetEnvironmentVariable('PROBE_MAX_TURNS', '9 --add-dir C:\\')", named.format("PROBE_MAX_TURNS")),
                  ("$env:PROBE_EFFORT = 'x'; " + call, named.format("PROBE_EFFORT")),
                  (call + " -p 'PROBE_MODEL'", named.format("PROBE_MODEL")),
                  ("& claude --version; $m = $env:PROBE_MODEL", named.format("PROBE_MODEL")),
                  ("Write-Output \"model $env:PROBE_MODEL\"", named.format("PROBE_MODEL")),
                  ("& claude.bat --plugin-dir x -p 'hi'" + bound, r"claude as claude\.bat \(the program is claude, "),
                  ("& C:\\x\\claude.com --plugin-dir x -p 'hi'" + bound, r"claude as claude\.com "),
                  (call + " | # c", r"a claude call that goes on past its line \(it ends in '\|'\)"),
                  (call + " , # c", r"a claude call that goes on past its line \(it ends in ','\)")]
        self.probe_script(good + "".join(p + "\n" for p, _w in plants) + "Out-Null\n")
        out = self.fails(*[r"^PROBES tests/windows/probes/run-probes\.ps1:{}: {}".format(3 + i, w) for i, (_p, w) in enumerate(plants)])
        self.assertNotRegex(out, NOT_PINNED + r"\w+ tests/windows/probes/run-probes\.ps1:[12]: ")
        self.assertEqual(len(re.findall(r"(?m)^PROBES tests/windows/probes/run-probes\.ps1:", out)), len(plants), out)
        # a lone CR: the claude call and the delete after it are code to PowerShell
        for text in ("# x\r& claude --settings s.json -p 'hi'\n", "Write-Output a # x\rRemove-Item -Recurse -Force C:\\x\n"):
            self.probe_script(text)
            self.fails(r"^ASCII tests/windows/probes/run-probes\.ps1: line 1: 1 CR byte\(s\) with no LF after them ")
        sub = os.path.join(self.d, "tests", "windows", "probes", "plugin")
        os.makedirs(sub)
        with open(os.path.join(sub, "hook.cmd"), "wb") as f:
            f.write(b"@echo off\r\nrem x\rclaude -p hi\r\n")
        self.fails(r"^ASCII tests/windows/probes/plugin/hook\.cmd: line 2: 1 CR byte\(s\) with no LF after them ")

    def test_probe_plain_subset(self):
        """A review of the PROBES fixes: the static escapes that spell claude or a bound
        PROBE_* name otherwise (a backtick, quoted parts joined into one word, $(, a variable
        joined to a word, a braced name that is not plain, a wildcard, a program that is not a
        plain literal path behind &, ., Start-Process or .NET; cmd.exe's ^, %VAR%, !VAR! and a "
        inside a word) are refused in every probe script, and so are a nested shell in a probe
        .ps1 and a package runner anywhere; the plain forms a probe kit writes pass. A later review: a
        <# comment and any here-string are refused too (where PsLex and PowerShell can part:
        ps_split_lines, ps_here_headers)."""
        bound = " --model $env:PROBE_MODEL --max-turns $env:PROBE_MAX_TURNS --effort $env:PROBE_EFFORT"
        call = "& claude --plugin-dir x -p 'hi'" + bound
        tick = r"a backtick other than a line continuation \(a blank, then the backtick at the line's end, outside strings\) "
        glue = r"a quoted string joined to the text (before|after) it "
        sub = r"\$\( outside a single-quoted string "
        var = r"a variable joined to the word before it "
        brace = r"the braced variable \$\{.*\} holds other than letters, digits, _ and : "
        callp = r"(&|\.) calls .*, not a plain literal path "
        wild = r"the command name \S+ has a wildcard "
        sp = r"Start-Process starts .*, not a plain literal path"
        shell = r"starts (cmd|powershell) \(the probe kit's scripts start no shell"
        runner = r"names (npx|anthropic-ai) \(a package runner or Claude Code's package"
        good = [call,
                "& claude --plugin-dir (Join-Path $PSScriptRoot 'plugin') -p 'it''s'" + bound.replace(
                    "--model $env:PROBE_MODEL", "--model=${env:PROBE_MODEL}"),
                "$o = & claude -p \"say hi\" --plugin-dir (Join-Path $PSScriptRoot 'plugin')" + bound + " 2>&1 | "
                "Out-File -FilePath (Join-Path $env:PROBE_OUT 'p.txt')",
                "$v = & claude --version", "Write-Output a `\nb", "Write-Output c `\r\nd\r",
                "# c`laude, cl'au'de and cl$()aude in a comment",
                ". (Join-Path $PSScriptRoot 'lib.ps1')", "& (Join-Path $PSScriptRoot 'lib.ps1')", "& \"$PSScriptRoot\\lib.ps1\"",
                "& $PSScriptRoot\\lib.ps1", "& 'C:\\Program Files\\Git\\bin\\git.exe' --version", "& { Write-Output 'x' }",
                "Start-Process -FilePath git -ArgumentList '--version', '-C', 'x' -NoNewWindow -Wait",
                "$f = \"$env:PROBE_OUT\\p-$i.txt\"", "$h = @{ a = 'x'; b = 'y'; 'c' = 'z' }", "$n = 'a,b'.Split(',').Count",
                "$s = '{0}-{1}' -f 'a', 'b'", "$t = 'a' + 'b'", "$t = 'a'+ 'b'", "$t = ('a')", "$t = @('a', 'b')",
                "$x | ? { $_ -like 'a*' }", "foreach ($i in 1..$n) { Write-Output $i }", "$m = \"^a$\""]
        plants = [  # a later review: a <# comment and a here-string (they passed before)
                  ("<# a ` b #>", r"a <# block comment "),
                  ("$u = @'\nit's $x and \"y\"\n'@", r"a here-string header, @' or @\" with blanks to the line's end"),
                  # earlier reviews' bypasses
                  ("& c`laude --settings s.json --allowedTools Bash --dangerously-skip-permissions -p 'hi'", tick),
                  ("c`laude --settings s.json --dangerously-skip-permissions -p 'hi'", tick),
                  ("& \"c`laude\" --settings s.json --dangerously-skip-permissions -p 'hi'", tick),
                  ("& cl'au'de --settings s.json --dangerously-skip-permissions -p 'hi'", glue),
                  ("cl'au'de --settings s.json --dangerously-skip-permissions -p 'hi'", glue),
                  ("& \"cl$()aude\" --settings s.json -p 'hi'", sub),
                  ("& claud? --settings s.json --dangerously-skip-permissions -p 'hi'", callp),
                  ("$env:PROBE`_MODEL = 'x'", tick),
                  ("${env:PROBE`_EFFORT} = 'x\\\" --allowedTools Bash'", tick),
                  ("${env:PROBE_E`FFORT} = 'x'", tick),
                  ("& C:\\x\\c`laude.cmd --settings s -p 'hi'", tick),
                  ("& \"$env:APPDATA\\npm\\c`laude.cmd\" --settings s -p 'hi'", tick),
                  # the classes they belong to
                  ("Write-Output 'c`laude'", tick), ("Write-Output a ` b", tick), ("Write-Output cl`\naude", tick),
                  ("Write-Output x `\n" + call, (1, r"a line that names claude, joined to the line before it by a line "
                                                     r"continuation ")),
                  (call + " `", r"a claude call that goes on past its line \(it ends in '`'\)"),
                  ("Write-Output --sett'ings'", glue), ("Write-Output 'cl'aude", glue),
                  # a probes review: no quote right after =, +, !, < or > (C:\x="..." is
                  # one program word to PowerShell in a command's place), and no ] before a quote
                  ("$h = @{ b='y' }", glue), ("$t = 'a'+'b'", glue), ("$t = !'a'", glue), ("C:\\x]'\\..\\y' a", glue),
                  ("Start-Process \"cl$()aude\" -ArgumentList '-p hi'", sub), ("Write-Output cl$()aude", sub),
                  ("Start-Process \"cl${null}aude\" -ArgumentList '--dangerously-skip-permissions -p hi'", var),
                  ("cl${null}aude --dangerously-skip-permissions -p 'hi'", var),
                  ("Set-Item \"env:PROBE_${null}MODEL\" 'x'", var),
                  ("${c:\\x.txt} = 'x'", brace), ("${env:PROBE MODEL} = 'x'", brace),
                  ("$c = 'x'; & $c --settings s -p 'hi'", callp), ("& ('cl' + 'aude') --settings s -p 'hi'", callp),
                  (". $x", callp), ("& (Get-Command cl*de) -p 'hi'", callp),
                  ("claud[e] --settings s -p 'hi'", wild), ("claud? --settings s -p 'hi'", wild),
                  ("Start-Process ('cl' + 'aude') -ArgumentList '--dangerously-skip-permissions'", sp),
                  ("Start-Process -FilePath $exe -Wait", sp),
                  ("cmd /c \"cl^aude --dangerously-skip-permissions -p hi\"", shell),
                  ("powershell -NoProfile -Command \"cl'au'de -p hi\"", shell),
                  ("Start-Process cmd -ArgumentList '/c cl^aude -p hi'", shell),
                  ("[Diagnostics.Process]::Start('cl' + 'aude', '--dangerously-skip-permissions')", r"Diagnostics\.Process "
                   r"starts a program by \.NET"),
                  ("& npx -y some-pkg", runner), ("Write-Output '@anthropic-ai/cl'", runner)]
        rows, n = [], 1
        for text, want in [(g, None) for g in good] + plants:
            rows.append((n, text, want))
            n += text.count("\n") + 1
        self.probe_script("".join(t + "\n" for _n, t, _w in rows))
        d = os.path.join(self.d, "tests", "windows", "probes")
        with open(os.path.join(d, "lib.ps1"), "w", encoding="utf-8") as f:
            f.write("Write-Output 'lib'\n")
        cmd_plants = [("cl^aude -p hi --dangerously-skip-permissions", r"a \^ "), ("cl%x%aude -p hi", "%x% "),
                      ("cl\"au\"de -p hi", r"a \" inside a word "), ("\"cl\"aude -p hi", r"a \" inside a word "),
                      ("@npx @anthropic-ai/cl^aude-code %*", r"a \^ "), ("@npx some-pkg %*", "names npx "),
                      ("node %APPDATA%\\npm\\x\\cli.js", "%APPDATA% "), ("cl%1aude -p hi", "%1aude "),
                      ("for %%i in (a) do cl%%iude -p hi", "%%i "), ("echo !x!", "!x! "), ("x.cmd ^", r"a \^ "),
                      ("\"C:\\x\\node.exe\" \"C:\\x\\anthropic-ai\\cli.js\"", "names anthropic-ai ")]
        cmd_good = ["@echo off", "rem cl^aude %x% !y!", "call \"%~dp0x.cmd\" %1 %*", "if \"%~1\"==\"\" exit /b 1"]
        os.makedirs(os.path.join(d, "plugin"))
        with open(os.path.join(d, "plugin", "hook.cmd"), "w", encoding="utf-8", newline="") as f:
            f.write("".join(x + "\r\n" for x in cmd_good + [p for p, _w in cmd_plants]))
        with open(os.path.join(d, "plugin", "x.cmd"), "w", encoding="utf-8", newline="") as f:
            f.write("@echo off\r\n")   # the script hook.cmd calls: one this check reads
        pats = [r"^PROBES tests/windows/probes/run-probes\.ps1:{}: {}".format(k + (w[0] if isinstance(w, tuple) else 0),
                                                                             w[1] if isinstance(w, tuple) else w)
                for k, _t, w in rows if w]
        pats += [r"^PROBES tests/windows/probes/plugin/hook\.cmd:{}: {}".format(len(cmd_good) + 1 + i, w)
                 for i, (_p, w) in enumerate(cmd_plants)]
        out = self.fails(*pats)
        for k, t, w in rows:
            if w is None:
                for j in range(k, k + t.count("\n") + 1):
                    self.assertNotRegex(out, NOT_PINNED + r"\w+ tests/windows/probes/run-probes\.ps1:{}: ".format(j), t)
        for j in range(1, len(cmd_good) + 1):
            self.assertNotRegex(out, r"(?m)^\w+ tests/windows/probes/plugin/hook\.cmd:{}: ".format(j))
        self.assertNotRegex(out, r"(?m)^\w+ tests/windows/probes/lib\.ps1")

    def test_probe_statements_over_lines(self):
        """T24: the probe kit's scripts are read by statement too. A claude call cannot go
        on into the next line however it is written (a here-string, a string over lines or a block
        comment as its last argument; claude named inside a here-string), a bound name inside a
        string over lines fails, and NOCHANGE and KITONLY read a probe .ps1's continued statements
        and a probe .cmd's ^-joined lines."""
        bound = " --model $env:PROBE_MODEL --max-turns $env:PROBE_MAX_TURNS --effort $env:PROBE_EFFORT"
        call = "& claude --plugin-dir x" + bound
        shape = r"claude argument .* is not a literal word "
        plants = [(call + " -p @'\nhi\n'@", shape), (call + " -p 'hi\n--dangerously-skip-permissions'", shape),
                  (call + " -p 'hi' <#\n#> --settings s.json", shape),
                  ("$s = @\"\n& claude --settings s.json -p 'hi'\n\"@", (1, r"names claude other than as the program ")),
                  ("$m = \"a\n$env:PROBE_MODEL\"", (1, r"names PROBE_MODEL other than as the bound value ")),
                  ("Remove-Item `\n-Recurse C:\\x", "NOCHANGE"), ("cmd /c `\n\"del x\"", "NOCHANGE"),
                  ("Set-Content `\n-Path C:\\x -Value 1", "KITONLY")]
        rows, n = [], 2
        for text, want in plants:
            rows.append((n, text, want))
            n += text.count("\n") + 1
        self.probe_script(call + " -p 'hi'\n" + "".join(t + "\n" for _n, t, _w in rows))
        d = os.path.join(self.d, "tests", "windows", "probes")
        with open(os.path.join(d, "x.cmd"), "w", encoding="utf-8") as f:
            f.write("@echo off\nrd C:\\x ^\n /s /q\n")
        pats = []
        for k, _t, w in rows:
            if w in ("NOCHANGE", "KITONLY"):
                pats.append(r"^{} tests/windows/probes/run-probes\.ps1:{}: ".format(w, k))
            elif isinstance(w, tuple):
                pats.append(r"^PROBES tests/windows/probes/run-probes\.ps1:{}: {}".format(k + w[0], w[1]))
            else:
                pats.append(r"^PROBES tests/windows/probes/run-probes\.ps1:{}: {}".format(k, w))
        pats += [r"^NOCHANGE tests/windows/probes/x\.cmd:2: rd C:\\x  /s$", r"^PROBES tests/windows/probes/x\.cmd:2: a \^ "]
        out = self.fails(*pats)
        self.assertNotRegex(out, r"(?m)^\w+ tests/windows/probes/run-probes\.ps1:1: ")

    def test_run_ps1_probes_need_model_and_effort(self):
        """run.ps1 refuses -Probes without -Model, -Effort or -MaxTurns with exit 2 and the usage
        line, before it makes anything (Windows PowerShell 5.1 drops an empty argument, so
        runkit.py would read the next flag as the value). Read, not run: no PowerShell here."""
        with open(os.path.join(REPO, "tests", "windows", "kit", "run.ps1"), encoding="utf-8") as f:
            text = f.read()
        m = re.search(r"(?m)^if \(\$Probes -and \(-not \$Model -or -not \$Effort -or -not \$MaxTurns\)\) \{\n"
                      r"\s+Write-Host 'Usage: run\.cmd -Probes -Model <model> -Effort <effort>[^\n]*\n\s+exit 2\n\}", text)
        self.assertTrue(m, "no refusal of -Probes without -Model and -Effort")
        for later in ("$Kit = $PSScriptRoot", "New-Item", "$RunArgs = "):
            self.assertLess(m.start(), text.index(later), later)

    def test_ps51_more(self):
        """The review's PowerShell 6+ plants, and the others the rule knows; Where-Object's ?
        alias and ConvertTo-Json -Depth pass."""
        plants = {"$x = $Quick ? 1 : 2": "the ternary", "'x' | Out-File -FilePath $FactsFile -Encoding utf8NoBOM": "utf8NoBOM",
                  "$y = 'utf8BOM'": "utf8NoBOM", "if ($IsWindows) { }": r"\$IsWindows",
                  "Get-Content -Path $FactsFile -AsByteStream": "-AsByteStream", "$F | ConvertTo-Json -AsArray": "-AsArray",
                  "Test-Json -Json '{}'": "Test-Json", "@(1, 2) | Join-String": "Join-String",
                  "$o = '{}' | ConvertFrom-Json -Depth 4": "ConvertFrom-Json -Depth"}
        ok = ["$o = Get-ChildItem | ? { $_.Name -eq 'x' }", "$F | ConvertTo-Json -Depth 4 | Out-Null"]
        at = self.lines_after_code("tests/windows/kit/run.ps1", list(plants) + ok)
        out = self.fails(*[r"^PS51 run\.ps1:{}: {}".format(at[x], w) for x, w in plants.items()])
        for x in ok:
            self.assertNotRegex(out, r"(?m)^PS51 run\.ps1:{}: ".format(at[x]), x)

    def test_link(self):
        edit(self.d, "tests/windows/kit/run.ps1", "$Junction = Join-Path $Kit 'gb'", "$Junction = Join-Path $Kit 'gitlink'")
        edit(self.d, "tests/windows/kit/run.ps1",
             '    if ($MadeJunction -and (Test-Path $Junction)) { cmd /c rmdir "$Junction" | Out-Null }\n}',
             '    if ($MadeJunction -and (Test-Path $Junction)) { cmd /c rmdir /s /q "$Junction" | Out-Null }\n}')
        self.fails(r"^LINK run\.ps1: no \$Junction = Join-Path \$Kit 'gb'$", r"^NOCHANGE run\.ps1:\d+: rmdir",
                   r"^LINK run\.ps1:\d+: rmdir of something else")

    def test_runbook(self):
        rb = "tests/windows/WINDOWS-PC-RUNBOOK.md"
        p = os.path.join(self.d, rb)
        with open(p, encoding="utf-8") as f:
            text = f.read()
        text = re.sub(r"(?m)^\| `scenarios-perl` .*\n", "", text)
        text = text.replace("a network share) | 2 min |", "a network share) | soon |")
        text += "\nSee /Users/someone/notes.\n"
        with open(p, "w", encoding="utf-8") as f:
            f.write(text)
        self.fails(r"^RUNBOOK step scenarios-perl: no row in 'What run\.cmd runs'$",
                   r"^RUNBOOK owner step O-10: Time 'soon' is not N min", r"^LOCAL tests/windows/WINDOWS-PC-RUNBOOK\.md:\d+: a user path")

    def test_runbook_rows_match_steps(self):
        """The step table is held to steps.json in variants, command and -Quick, not only ids
        (each drift the review planted): steps.json's side changed, then the table's."""
        st, rb = "tests/windows/kit/steps.json", "tests/windows/WINDOWS-PC-RUNBOOK.md"
        edit(self.d, st, '"variants": ["git-bash", "no-git-bash"],\n      "needs": ["optin:probes"',
             '"variants": ["git-bash"],\n      "needs": ["optin:probes"')
        edit(self.d, st, '"argv": ["{perl}", "tests/helper/run.pl", "--repo-tmp", "{repo_tmp}", "tests/helper/cases"]',
             '"argv": ["{perl}", "tests/helper/run.pl", "--repo-tmp", "{repo_tmp}", "tests/helper/cases", "--filter", "AT-"]')
        edit(self.d, st, '"timeout_s": 21600,\n      "long": true,', '"timeout_s": 21600,')
        ref = "--reference \"cmd=<bash> $PLUGIN/scripts/<name>-store\" "
        edit(self.d, rb, "| `replay-perl` | git-bash | `tools/helper-replay --records tmp/golden --fixtures-tmp <fixtures_tmp> "
                         "--helper \"cmd=<bash> $PLUGIN/scripts/<name>-store\" " + ref + "-v --jobs 4`",
             "| `replay-perl` | git-bash | `tools/helper-replay --records tmp/golden --fixtures-tmp <fixtures_tmp> "
             "--helper \"cmd=<bash> $PLUGIN/scripts/<name>-store\" " + ref + "-v --jobs 1`")
        edit(self.d, rb, "| `cases-check` | no-git-bash |", "| `cases-check` | git-bash |")
        edit(self.d, rb, "| `kit-verify` | - |", "| `kit-verify` | git-bash |")
        self.fails(r"^RUNBOOK row probes: Variants 'git-bash, no-git-bash', steps\.json has git-bash$",
                   r"^RUNBOOK row perl-suite: Runs has no code span `<perl> tests/helper/run\.pl --repo-tmp <repo_tmp> tests/helper/cases "
                   r"--filter AT-`",
                   r"^RUNBOOK row perl-suite: says `-Quick` but the step is not long$",
                   r"^RUNBOOK row replay-perl: Runs has no code span `tools/helper-replay --records tmp/golden "
                   r"--fixtures-tmp <fixtures_tmp> --helper "
                   r"\"cmd=<bash> \$PLUGIN/scripts/<name>-store\" --reference \"cmd=<bash> \$PLUGIN/scripts/<name>-store\" "
                   r"-v --jobs 4`",
                   r"^RUNBOOK row cases-check: Variants 'git-bash', steps\.json has no-git-bash$",
                   r"^RUNBOOK row kit-verify: Variants 'git-bash', want -$")

    def test_runbook_rows_whole(self):
        """The review's plants that passed before: a row cut to its id and Variants cells, another
        interpreter for a {sh}/{perl} step, a native step turned into a pass step with no
        PROVISIONAL label (the row still says NOT RUN and provisional), a {py} step with another
        prefix."""
        st, rb = "tests/windows/kit/steps.json", "tests/windows/WINDOWS-PC-RUNBOOK.md"
        p = os.path.join(self.d, rb)
        with open(p, encoding="utf-8") as f:
            text = f.read()
        text = re.sub(r"(?m)^\| `replay-perl` .*$", "| `replay-perl` | git-bash |", text)
        with open(p, "w", encoding="utf-8") as f:
            f.write(text)
        edit(self.d, st, '"argv": ["{sh}", "tests/launcher/shim-suite.sh"]', '"argv": ["{bash}", "tests/launcher/shim-suite.sh"]')
        edit(self.d, st, '"argv": ["{perl}", "tests/helper/run.pl"', '"argv": ["{sh}", "tests/helper/run.pl"')
        edit(self.d, st, '"needs": ["file:kit/bin/store-windows-{arch}.exe"],\n      "argv": ["{py}", "-X", "utf8", "-B", '
                         '"tools/helper-replay", "--records"', '"argv": ["{py}", "-X", "utf8", "-B", "tools/helper-replay", "--records"')
        edit(self.d, st, '"timeout_s": 14400,\n      "mac": "skip",\n      "serves": "PROVISIONAL (Windows test rows 1 and 7)',
             '"timeout_s": 14400,\n      "mac": "pass",\n      "serves": "(Windows test rows 1 and 7)')
        edit(self.d, st, '"argv": ["{py}", "-X", "utf8", "-B", "tools/helper-replay", "--cases", "--check"]',
             '"argv": ["{py}", "-X", "utf8", "-I", "tools/helper-replay", "--cases", "--check"]')
        self.fails(r"^RUNBOOK row replay-perl: 2 cells, the table has 5 columns$",
                   r"^RUNBOOK row shim-suite: Runs has no code span `<bash> tests/launcher/shim-suite\.sh`",
                   r"^RUNBOOK row perl-suite: Runs has no code span `<sh> tests/helper/run\.pl --repo-tmp <repo_tmp> tests/helper/cases`",
                   r"^RUNBOOK row replay-native: Today starts NOT RUN but the step's mac is pass$",
                   r"^RUNBOOK row replay-native: Serves says provisional but the step's serves does not start PROVISIONAL$",
                   r"^RUNBOOK row cases-check: Runs has no code span `<py> -X utf8 -I tools/helper-replay --cases --check`")

    def test_pyutf8(self):
        edit(self.d, "tests/windows/kit/steps.json", '"argv": ["{py}", "-X", "utf8", "-B", "tools/helper-replay", "--cases", "--check"]',
             '"argv": ["{py}", "-B", "tools/helper-replay", "--cases", "--check"]')
        edit(self.d, "tests/windows/kit/run.ps1", "& $PyExe @PyPre -X utf8 -B @RunArgs", "& $PyExe @PyPre -B @RunArgs")
        self.fails(r"^PYUTF8 step cases-check: ", r"^PYUTF8 run\.ps1: ")

    def test_probes(self):
        edit(self.d, "tests/windows/kit/steps.json", '"PROBE_OUT": "{logs}/probes/{variant}", ', "")
        self.fails(r"^PROBES step probes: no PROBE_OUT in env \(\.github/workflows/windows\.yml",
                   r"^PROBES step probes: PROBE_OUT is not under \{logs\}/")

    def test_probes_one_folder_per_variant(self):
        """The probe step runs once per variant: PROBE_OUT without {variant} would mix the
        with-Git-Bash and without-Git-Bash answers in one folder."""
        edit(self.d, "tests/windows/kit/steps.json", '"PROBE_OUT": "{logs}/probes/{variant}"', '"PROBE_OUT": "{logs}/probes"')
        self.fails(r"^PROBES step probes: PROBE_OUT has no \{variant\} part, so its 2 variants write into one folder$")

    def test_probes_without_optin(self):
        """The review's plants: the opt-in removed (alone, and with PROBE_OUT outside the logs),
        windows.yml gone and PROBE_MODEL dropped; each passed before."""
        edit(self.d, "tests/windows/kit/steps.json", '"needs": ["optin:probes", ', '"needs": [')
        edit(self.d, "tests/windows/kit/steps.json", '"PROBE_OUT": "{logs}/probes/{variant}"', '"PROBE_OUT": "{kit}/../probes-out"')
        self.fails(r"^PROBES step probes: runs the probe kit or sets PROBE_\* without needs optin:probes",
                   r"^PROBES step probes: PROBE_OUT is not under \{logs\}/")
        d = make_root(tempfile.mkdtemp(prefix="winkit-check-"))
        try:
            os.unlink(os.path.join(d, ".github", "workflows", "windows.yml"))
            edit(d, "tests/windows/kit/steps.json", '"PROBE_MODEL": "{model}", ', "")
            code, out = run(["--check"], root=d)
            self.assertEqual(code, 1, out)
            self.assertRegex(out, r"(?m)^PROBES \.github/workflows/windows\.yml: no such file")
        finally:
            shutil.rmtree(d, ignore_errors=True)
        # a step that runs the probe kit under another id, with no PROBE_* env and no opt-in
        d = make_root(tempfile.mkdtemp(prefix="winkit-check-"))
        try:
            edit(d, "tests/windows/kit/steps.json", '"needs": ["optin:probes", "file:tests/windows/probes/run-probes.ps1"]',
                 '"needs": ["file:tests/windows/probes/run-probes.ps1"]')
            edit(d, "tests/windows/kit/steps.json",
                 '"env": {"PROBE_MODEL": "{model}", "PROBE_EFFORT": "{effort}", "PROBE_MAX_TURNS": "{max_turns}", '
                 '"PROBE_OUT": "{logs}/probes/{variant}", "PROBE_VARIANT": "{variant}"},\n', "")
            code, out = run(["--check"], root=d)
            self.assertEqual(code, 1, out)
            self.assertRegex(out, r"(?m)^PROBES step probes: runs the probe kit or sets PROBE_\* without needs optin:probes")
        finally:
            shutil.rmtree(d, ignore_errors=True)

    def test_probes_out_climbs(self):
        """PROBE_OUT that starts {logs}/ but climbs out with .. (or names . or an empty part) fails."""
        for bad in ("{logs}/../probes", "{logs}/probes/..\\..\\x", "{logs}//probes", "{logs}/"):
            d = make_root(tempfile.mkdtemp(prefix="winkit-check-"))
            try:
                edit(d, "tests/windows/kit/steps.json", '"PROBE_OUT": "{logs}/probes/{variant}"', json.dumps({"PROBE_OUT": bad})[1:-1])
                code, out = run(["--check"], root=d)
                self.assertEqual(code, 1, (bad, out))
                self.assertRegex(out, r"(?m)^PROBES step probes: PROBE_OUT is not under \{logs\}/ with no \. or \.\. part", bad)
            finally:
                shutil.rmtree(d, ignore_errors=True)

    def test_probes_claude_anywhere(self):
        """Plants that passed before: a step that runs claude through cmd /c with no opt-in;
        PROBE_VARIANT dropped from the probe step; the probe script named with backslashes, its
        opt-in and env dropped; and a step that names a claude.cmd path."""
        st = "tests/windows/kit/steps.json"
        edit(self.d, st, '"PROBE_OUT": "{logs}/probes/{variant}", "PROBE_VARIANT": "{variant}"},',
             '"PROBE_OUT": "{logs}/probes/{variant}"},')
        p = os.path.join(self.d, st)
        with open(p, encoding="utf-8") as f:
            doc = json.load(f)
        doc["steps"].append({"id": "sneak", "title": "x", "variants": ["git-bash"], "argv": ["cmd", "/c", "claude", "-p", "hello",
                             "--model", "opus"], "timeout_s": 60, "mac": "skip", "serves": "x"})
        doc["steps"].append({"id": "sneak-two", "title": "x", "variants": ["git-bash"], "timeout_s": 60, "mac": "skip",
                             "serves": "x", "argv": ["powershell", "-File", "tests\\windows\\probes\\run-probes.ps1"]})
        doc["steps"].append({"id": "sneak-three", "title": "x", "variants": ["git-bash"], "timeout_s": 60, "mac": "skip",
                             "serves": "x", "argv": ["{py}", "-X", "utf8", "-c", "pass", "C:/Users/Public/npm/claude.cmd"]})
        with open(p, "w", encoding="utf-8") as f:
            json.dump(doc, f, ensure_ascii=False, indent=2)
        self.fails(r"^PROBES step probes: no PROBE_VARIANT holding \{variant\} in env",
                   r"^PROBES step sneak: runs the probe kit or sets PROBE_\* without needs optin:probes",
                   r"^PROBES step sneak-two: runs the probe kit or sets PROBE_\* without needs optin:probes",
                   r"^PROBES step sneak-three: runs the probe kit or sets PROBE_\* without needs optin:probes")

    def test_pending_warn(self):
        # the probe kit (T17) is in the tree: no PENDING line; without its driver, one WARN, not a problem
        code, out = run(["--check"], root=self.d)
        self.assertEqual((code, out.count("WARN PENDING")), (0, 0), out)
        os.remove(os.path.join(self.d, "tests", "windows", "probes", "run-probes.ps1"))
        code, out = run(["--check"], root=self.d)
        self.assertEqual(out.count("WARN PENDING tests/windows/probes/run-probes.ps1"), 1, out)


class Steps(unittest.TestCase):
    def test_repo_steps_load(self):
        steps, problems = RK.load_steps(os.path.join(REPO, "tests", "windows", "kit", "steps.json"))
        self.assertEqual(problems, [])
        self.assertIn("replay-perl", [s["id"] for s in steps])

    def test_fill(self):
        self.assertEqual(RK.fill("cmd={bash} $PLUGIN/scripts/{name}-store", {"bash": "C:/winkit/gb/bin/bash.exe", "name": "n"}),
                         "cmd=C:/winkit/gb/bin/bash.exe $PLUGIN/scripts/n-store")

    def test_arch_override(self):
        """--arch (run.ps1's Win32_Processor answer) wins over the environment's, and a difference
        is a note in the facts (an x64 Python under emulation on an ARM64 PC reads amd64 there)."""
        d = tempfile.mkdtemp(prefix="winkit-arch-")
        try:
            env_arch = RK.machine_arch(dict(os.environ))
            other = "arm64" if env_arch != "arm64" else "amd64"
            h = RK.Host(d, env=dict(os.environ), args={"arch": other}, tmp=os.path.join(d, "t"))
            self.assertEqual(h.arch, other)
            self.assertTrue(any("Win32_Processor" in n and other in n for n in h.notes), h.notes)
            self.assertEqual(h.tokens["git-bash"]["arch"], other)
            h2 = RK.Host(d, env=dict(os.environ), args={"arch": env_arch}, tmp=os.path.join(d, "t"))
            self.assertFalse(any("Win32_Processor" in n for n in h2.notes), h2.notes)
            r = subprocess.run([sys.executable, "-B", RUNKIT, "--kit", d, "--arch", "x86"], capture_output=True, text=True,
                               env=ISO.env(os.path.join(d, "iso")))
            self.assertEqual(r.returncode, 2, r.stdout)
            self.assertIn("--arch is amd64 or arm64", r.stdout)
        finally:
            shutil.rmtree(d, ignore_errors=True)
        with open(os.path.join(REPO, "tests", "windows", "kit", "run.ps1")) as f:
            ps = f.read()
        for want in ("Get-CimInstance Win32_Processor", "if ($CpuArch -eq 12) { $Arch = 'arm64' }", "@('--arch', $Arch)",
                     "if ($AcceptTimes) { $RunArgs += '--accept-times' }"):
            self.assertIn(want, ps)

    def test_drop_dirs(self):
        self.assertEqual(RK.drop_dirs("/opt/git/bin:/usr/bin:/opt/git/usr/bin:/opt/gitx:/opt/git", ["/opt/git"], ":"),
                         "/usr/bin:/opt/gitx")

    def test_drop_dirs_windows(self):
        """The Windows form, with ntpath (Windows' path rules on any host): ; between entries, \\
        or /, any letter case, quotes, a trailing \\; a folder that only starts with the root's
        name stays."""
        path = (r'C:\Program Files\Git\usr\bin;C:\Windows;c:\program files\git\cmd;"C:\PROGRAM FILES\GIT\mingw64\bin";'
                r'C:/Program Files/Git/bin/;C:\Program Files\GitHub CLI;C:\Program Files\Git')
        self.assertEqual(RK.drop_dirs(path, [r"C:\Program Files\Git"], mod=ntpath),
                         r"C:\Windows;C:\Program Files\GitHub CLI")
        self.assertEqual(RK.drop_dirs(path, ["c:/program files/git/"], mod=ntpath), r"C:\Windows;C:\Program Files\GitHub CLI")

    def test_variant_token(self):
        """{variant} is each variant's own name, so the probes' PROBE_OUT differs per variant."""
        d = tempfile.mkdtemp(prefix="winkit-var-")
        try:
            h = RK.Host(d, env=dict(os.environ), tmp=os.path.join(d, "t"))
            for v in RK.VARIANTS:
                self.assertEqual(h.tokens[v]["variant"], v)
            steps, problems = RK.load_steps(os.path.join(REPO, "tests", "windows", "kit", "steps.json"))
            probe = [s for s in steps if s["id"] == "probes"][0]
            outs = {RK.fill(probe["env"]["PROBE_OUT"], dict(h.tokens[v], logs="L")) for v in probe["variants"]}
            self.assertEqual(outs, {"L/probes/git-bash", "L/probes/no-git-bash"})
        finally:
            shutil.rmtree(d, ignore_errors=True)

    def test_routed_and_reference_tokens(self):
        """{windows_routed} is the kit's src/native/routing.json flag as 0 or 1 (a note when it
        has none); {reference} is the stock Perl through this host's bash and the kit's
        launcher, the same text as replay-perl's --helper, in every variant; replay-native and
        cases-entry carry them."""
        d = tempfile.mkdtemp(prefix="winkit-tok-")
        try:
            os.makedirs(os.path.join(d, "r"))    # the snapshot, where the kit's brand.json and routing.json are
            with open(os.path.join(d, "r", "brand.json"), "w") as f:
                json.dump({"name": "nm"}, f)
            h = RK.Host(d, env=dict(os.environ), tmp=os.path.join(d, "t"))
            self.assertEqual(h.tokens["git-bash"]["windows_routed"], "0")
            self.assertTrue(any("routing.json" in n for n in h.notes), h.notes)
            os.makedirs(os.path.join(d, "r", "src", "native"))
            for flag, want in ((True, "1"), (False, "0")):
                with open(os.path.join(d, "r", "src", "native", "routing.json"), "w") as f:
                    json.dump({"native": [], "windows_routed": flag}, f)
                h = RK.Host(d, env=dict(os.environ), tmp=os.path.join(d, "t"))
                self.assertEqual({h.tokens[v]["windows_routed"] for v in RK.VARIANTS}, {want})
                self.assertFalse(any("routing.json" in n for n in h.notes), h.notes)
            steps, _ = RK.load_steps(os.path.join(REPO, "tests", "windows", "kit", "steps.json"))
            by = {s["id"]: s for s in steps}
            perl = [RK.fill(w, h.tokens["git-bash"]) for w in by["replay-perl"]["argv"]]
            self.assertEqual(perl[perl.index("--reference") + 1], perl[perl.index("--helper") + 1])
            for v in RK.VARIANTS:
                self.assertEqual(h.tokens[v]["reference"], "cmd={} $PLUGIN/scripts/nm-store".format(h.tokens[v]["bash"]))
            native = by["replay-native"]["argv"]
            self.assertEqual(native[native.index("--reference") + 1], "{reference}")
            entry = by["cases-entry"]["argv"]
            self.assertEqual(entry[entry.index("--windows-routed") + 1], "{windows_routed}")
            self.assertNotIn("--stub", by["cases-sh"]["argv"])
            with open(os.path.join(REPO, "src", "native", "routing.json")) as f:
                self.assertIsInstance(json.load(f)["windows_routed"], bool)
        finally:
            shutil.rmtree(d, ignore_errors=True)

    def test_reference_token_on_windows(self):
        """The Windows branch of {reference} (RK.WINDOWS forced, a fake Git for Windows root):
        with Git, both variants get Git's bash.exe with the kit's launcher; without it,
        git-bash is missing and no-git-bash gets none."""
        d = tempfile.mkdtemp(prefix="winkit-wref-")
        old = RK.WINDOWS
        try:
            kit, gb = os.path.join(d, "kit"), os.path.join(d, "git")
            for p in (("bin", "bash.exe"), ("bin", "sh.exe"), ("usr", "bin", "perl.exe")):
                os.makedirs(os.path.join(gb, *p[:-1]), exist_ok=True)
                open(os.path.join(gb, *p), "w").close()
            os.makedirs(os.path.join(kit, "r"))
            with open(os.path.join(kit, "r", "brand.json"), "w") as f:
                json.dump({"name": "nm"}, f)
            env = {"PATH": "/usr/bin", "ProgramFiles": os.path.join(d, "none")}
            RK.WINDOWS = True
            h = RK.Host(kit, git_root=gb, real_git_root=gb, env=env, tmp=os.path.join(d, "t"))
            want = "cmd={}/bin/bash.exe $PLUGIN/scripts/nm-store".format(gb.replace("\\", "/"))
            self.assertEqual({v: h.tokens[v]["reference"] for v in RK.VARIANTS}, {v: want for v in RK.VARIANTS})
            h = RK.Host(kit, env=env, tmp=os.path.join(d, "t"))
            self.assertIn("git-bash", h.missing)
            self.assertNotIn("git-bash", h.tokens)
            self.assertEqual(h.tokens["no-git-bash"]["reference"], "none")
        finally:
            RK.WINDOWS = old
            shutil.rmtree(d, ignore_errors=True)

    def test_triage_facts_on_windows(self):
        """FX-24's facts read with RK.WINDOWS forced and a fake Git for Windows root whose
        usr/bin mount.exe, cygpath.exe and stat.exe are scripts: the /tmp, root and cygdrive
        mount lines (noacl shows), the temp root as MSYS spells it with a warn when it is not
        /tmp/..., Python's and Git's device and inode numbers, and claude's usual places."""
        d = tempfile.mkdtemp(prefix="winkit-wfacts-")
        old = RK.WINDOWS
        try:
            gb = os.path.join(d, "git")
            ub = os.path.join(gb, "usr", "bin")
            os.makedirs(ub)

            def script(name, body):
                p = os.path.join(ub, name)
                with open(p, "w") as f:
                    f.write("#!/bin/sh\n" + body + "\n")
                os.chmod(p, 0o755)
            script("mount.exe", "echo 'C:/Program Files/Git on / type ntfs (binary,noacl,auto)'\n"
                                "echo 'C:/winkit/w/t on /tmp type ntfs (binary,noacl,posix=0,usertemp)'\n"
                                "echo 'C: on /c type ntfs (binary,noacl,posix=0,user,noumount,auto)'")
            script("cygpath.exe", "cat \"$0.out\"")
            script("stat.exe", "echo '1234 5678'")
            with open(os.path.join(ub, "cygpath.exe.out"), "w") as f:
                f.write("/tmp\n")
            kit = os.path.join(d, "kit")
            os.makedirs(os.path.join(kit, "r"))
            with open(os.path.join(kit, "r", "brand.json"), "w") as f:
                json.dump({"name": "nm"}, f)
            RK.WINDOWS = True
            h = RK.Host(kit, git_root=gb, real_git_root=gb, env={"PATH": "/usr/bin:/bin"}, tmp=os.path.join(kit, "w", "t"))
            m = RK.msys_view(h, {"PATH": "/usr/bin:/bin"})
            self.assertIn("usertemp", m["mount_tmp"])
            self.assertIn("noacl", m["mount_root"])
            self.assertTrue(m["mount_cygdrive"].startswith("C: on /c "))
            self.assertEqual(m["tmp_as_msys"], "/tmp")
            self.assertNotIn("warn", m)
            self.assertIn("msys_processes", m)    # tasklist: a count on Windows, an error text here
            with open(os.path.join(ub, "cygpath.exe.out"), "w") as f:
                f.write("/c/Users/x/AppData/Local/Temp\n")
            self.assertIn("another MSYS process", RK.msys_view(h, {"PATH": "/usr/bin:/bin"})["warn"])
            dev = RK.device_numbers(h, {"PATH": "/usr/bin:/bin"})
            st = os.stat(kit)
            self.assertEqual(dev["kit"], {"python": "{} {}".format(st.st_dev, st.st_ino), "git_stat": "1234 5678"})
            self.assertEqual(dev["temp_root"]["git_stat"], "1234 5678")
            prof = os.path.join(d, "prof")
            os.makedirs(os.path.join(prof, ".local", "bin"))
            open(os.path.join(prof, ".local", "bin", "claude.exe"), "w").close()
            places, found = RK.claude_places({"USERPROFILE": prof, "APPDATA": os.path.join(d, "none"),
                                              "PATH": os.path.join(d, "none")})
            # go.cmd's and go-probes.cmd's places, in their order: PATH first, WinGet's links last
            self.assertEqual(list(places.items()), [("PATH claude", False), ("USERPROFILE .local/bin/claude.exe", True),
                                                    ("APPDATA npm/claude.cmd", False),
                                                    ("LOCALAPPDATA Microsoft/WinGet/Links/claude.exe", False)])
            on_path = os.path.join(d, "onpath")
            os.makedirs(on_path)
            with open(os.path.join(on_path, "claude"), "w") as f:
                f.write("#!/bin/sh\nexit 1\n")
            os.chmod(os.path.join(on_path, "claude"), 0o755)
            self.assertTrue(RK.claude_places({"PATH": on_path})[0]["PATH claude"])
            self.assertEqual(found, [os.path.join(prof, ".local", "bin", "claude.exe")])
            self.assertNotIn(prof, json.dumps(places))
            shutil.rmtree(ub)
            self.assertEqual(RK.msys_view(h, {})["mount"], "no usr/bin/mount.exe under the Git root")
        finally:
            RK.WINDOWS = old
            shutil.rmtree(d, ignore_errors=True)

    def test_ran_nothing(self):
        """FX-29: PASS (0 run) only for a summary that ran nothing, not one with a known red."""
        d = tempfile.mkdtemp(prefix="winkit-zero-")
        try:
            p = os.path.join(d, "x.log")
            for line, want in (("SCENARIOS: PASS (0 pass, 0 fail, 40 not run; helper x (kind native))", True),
                               ("REPLAY: PASS (0 records replayed: a build of round R0b ports none of their calls)", True),
                               ("REPLAY: PASS (12 records: 0 pass, 0 fail, 12 skipped; helper x)", True),
                               ("SCENARIOS: PASS (0 pass, 0 fail, 3 not run, 2 known red; helper x)", False),
                               ("SCENARIOS: PASS (1 pass, 0 fail, 3 not run; helper x)", False),
                               ("CASES: FAIL (0 pass, 0 fail, 1 not run)", False)):
                with open(p, "w") as f:
                    f.write("SCENARIOS: PASS (0 pass, 0 fail, 1 not run)\n" + line + "\n")
                self.assertEqual(bool(RK.ran_nothing(p)), want, line)
            self.assertIsNone(RK.ran_nothing(os.path.join(d, "none.log")))
        finally:
            shutil.rmtree(d, ignore_errors=True)

    def test_claude_setup_counts(self):
        """facts' claude_setup: counts only (enabled plugins, hook entries per event) from the
        user settings under CLAUDE_CONFIG_DIR, else the profile's .claude; no names or paths."""
        d = tempfile.mkdtemp(prefix="winkit-cc-")
        try:
            os.makedirs(os.path.join(d, "prof", ".claude"))
            settings = {"enabledPlugins": {"secret-plugin@mkt": True, "off@mkt": False, "b@mkt": True},
                        "hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "/x/secret.sh"},
                                                                              {"type": "command", "command": "y"}]}],
                                  "Stop": [{"hooks": [{"type": "command", "command": "z"}]}], "weird key!": [{"hooks": [{}]}]}}
            with open(os.path.join(d, "prof", ".claude", "settings.json"), "w") as f:
                json.dump(settings, f)
            got = RK.claude_setup({"USERPROFILE": os.path.join(d, "prof")})
            self.assertEqual(got, {"claude_config_dir_set": False, "user_settings": "read", "enabled_plugins": 2,
                                   "user_hook_entries": {"PreToolUse": 2, "Stop": 1, "other": 1}})
            self.assertNotIn("secret", json.dumps(got))
            self.assertEqual(RK.claude_setup({"USERPROFILE": d, "CLAUDE_CONFIG_DIR": os.path.join(d, "none")}),
                             {"claude_config_dir_set": True, "user_settings": "absent"})
        finally:
            shutil.rmtree(d, ignore_errors=True)

    def test_keep_awake(self):
        """keep_awake asks once for ES_CONTINUOUS | ES_SYSTEM_REQUIRED and says whether Windows
        took it; off Windows with no kernel32 it does nothing."""
        class K:
            def __init__(self, ret):
                self.args, self.ret = [], ret

            def SetThreadExecutionState(self, x):   # noqa: N802
                self.args.append(x)
                return self.ret
        k = K(0x80000000)
        self.assertIn("asked Windows not to sleep", RK.keep_awake(k))
        self.assertEqual(k.args, [0x80000001])
        self.assertIn("refused", RK.keep_awake(K(0)))
        if not RK.WINDOWS:
            self.assertIsNone(RK.keep_awake())


class ZipEntries(unittest.TestCase):
    def test_folders_first(self):
        """windows-kit's zip order: each folder's entry right before the first entry under it,
        each once, the kit folder first; folders with no file after the files."""
        got = WK.zip_entries(["run.cmd", "r/a/x", "r/a/y", "r/b/c/z", "r/.git/HEAD"], [".", "r", "r/.git/refs/tags", "r/a"])
        self.assertEqual(got, ["", "run.cmd", "r/", "r/a/", "r/a/x", "r/a/y", "r/b/", "r/b/c/", "r/b/c/z", "r/.git/",
                               "r/.git/HEAD", "r/.git/refs/", "r/.git/refs/tags/"])


class VerifyKit(unittest.TestCase):
    """kit-verify fails on files the kit does not list outside tmp/ or in tmp/golden/ (an older
    kit unpacked into the same folder); a run's own work folders under tmp/ are only logged."""

    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="winkit-verify-")
        k = self.d
        rels = ["run.cmd", "r/tests/helper/cases/A.json", "r/tmp/golden/records/001-A/001-1.json"]
        for rel in rels:
            os.makedirs(os.path.dirname(os.path.join(k, rel)), exist_ok=True)
            with open(os.path.join(k, rel), "wb") as f:
                f.write(b"{}")
        os.makedirs(os.path.join(k, "r", "kit"))
        with open(os.path.join(k, "r", "kit", "files.sha256"), "w") as f:
            f.write("".join("{}  {}\n".format(RK.sha256_file(os.path.join(k, r)), r) for r in rels))
        with open(os.path.join(k, "r", "kit", "files.mtime"), "w") as f:
            f.write("".join("{}  {}\n".format(int(os.stat(os.path.join(k, r)).st_mtime), r) for r in rels))
        # the zip's file count and the snapshot's .git files (KIT.json): 3 listed and the 3
        # lists (test_unpack_count adds .git files)
        self.meta({"kit_format": 2, "zip_files": 6, "git_files": []})

    def meta(self, meta):
        with open(os.path.join(self.d, "r", "KIT.json"), "w") as f:
            json.dump(meta, f)

    def tearDown(self):
        shutil.rmtree(self.d, ignore_errors=True)

    def put(self, rel):
        os.makedirs(os.path.dirname(os.path.join(self.d, rel)), exist_ok=True)
        with open(os.path.join(self.d, rel), "w") as f:
            f.write("x")

    def test_unpack_count(self):
        """kit-verify counts the zip's files (KIT.json's zip_files): a .git file the unpack did
        not write (tar once stopped at an add-on zip's last entry, r/.git/refs/heads/<branch>,
        and its kit check passed), a missing KIT.json and lists that do not add up fail it; a
        kit built before zip_files (none listed) is not checked."""
        self.put("r/.git/HEAD")
        self.put("r/.git/refs/heads/main")
        self.meta({"kit_format": 2, "zip_files": 8, "git_files": ["r/.git/HEAD", "r/.git/refs/heads/main"]})
        log = io.StringIO()
        self.assertEqual(RK.verify_kit(self.d, log), (0, 0), log.getvalue())
        self.assertIn("UNPACK: PASS (all 8 files of the zip are here, 2 of them in r/.git)", log.getvalue())
        os.unlink(os.path.join(self.d, "r", ".git", "refs", "heads", "main"))
        log = io.StringIO()
        self.assertEqual(RK.verify_kit(self.d, log), (1, 0), log.getvalue())
        self.assertIn("MISSING r/.git/refs/heads/main", log.getvalue())
        self.assertRegex(log.getvalue(), r"(?m)^UNPACK: FAIL \(7 of the zip's 8 files are here: the unpack did not finish\. "
                                         r"Delete the kit folder \(runbook O-11\), unpack the zip again \(O-6\)")
        self.assertIn("KIT FILES: PASS", log.getvalue())   # the listed files are all there: only the count sees it
        self.put("r/.git/refs/heads/main")
        self.meta({"kit_format": 2, "zip_files": 9, "git_files": ["r/.git/HEAD", "r/.git/refs/heads/main"]})
        log = io.StringIO()
        self.assertEqual(RK.verify_kit(self.d, log), (1, 0), log.getvalue())
        self.assertIn("UNPACK: FAIL (8 of the zip's 9 files are here; the kit's lists name 8:", log.getvalue())
        self.meta({"kit_format": 2})
        log = io.StringIO()
        self.assertEqual(RK.verify_kit(self.d, log), (0, 0), log.getvalue())
        self.assertIn("UNPACK: NOT CHECKED (KIT.json has no zip_files: an older kit)", log.getvalue())
        os.unlink(os.path.join(self.d, "r", "KIT.json"))
        log = io.StringIO()
        self.assertEqual(RK.verify_kit(self.d, log), (1, 0), log.getvalue())
        self.assertIn("UNPACK: FAIL (no readable r/KIT.json", log.getvalue())

    def test_clean_and_work_folders_pass(self):
        self.put("r/tmp/c1/home/x")        # a case's work folder in the snapshot (run.pl tmp_base repo)
        self.put("logs/20261027T000000Z/run.json")
        self.put("w/t/replay-1/x")         # the steps' temp root and the run lock, beside the snapshot
        self.put("w/run.lock")
        self.put("r/.git/HEAD")            # the snapshot's repo
        log = io.StringIO()
        self.assertEqual(RK.verify_kit(self.d, log), (0, 0), log.getvalue())
        self.assertIn("KIT FILES: PASS", log.getvalue())

    def test_stale_files_fail(self):
        """The review's probe: an old case and an old record left by an earlier kit; and a file
        of an older kit's flat layout (the snapshot at the kit folder's top) left beside r."""
        self.put("r/tests/helper/cases/OLD-STALE.json")
        self.put("r/tmp/golden/records/999-OLD-01/001-1.json")
        self.put("tools/check")
        log = io.StringIO()
        bad, timed = RK.verify_kit(self.d, log)
        self.assertEqual((bad, timed), (3, 0), log.getvalue())
        self.assertIn("STALE 3 file(s)", log.getvalue())
        self.assertIn("O-11", log.getvalue())
        self.assertRegex(log.getvalue(), r"(?m)^KIT FILES: FAIL \(3 listed, 0 missing, .*3 extra, 3 of them stale\)$")

    def test_dry_run_checks_the_layout(self):
        """The dry run's check of the PC's layout (windows-kit temp_root_place): runkit's default
        temp root beside r passes; one inside the snapshot (an early kit's flat layout),
        one outside the kit folder, and one under a folder with a .git fail."""
        self.assertIsNone(WK.temp_root_place(RK, self.d))
        for where in (lambda k: os.path.join(k, "r", "w", "t"), lambda k: os.path.join(os.path.dirname(k), "w", "t")):
            fake = type("RK", (), {"default_tmp": staticmethod(where), "temp_root_problem": staticmethod(RK.temp_root_problem)})
            self.assertIn("is not beside the snapshot", WK.temp_root_place(fake, self.d) or "")
        os.makedirs(os.path.join(self.d, ".git"))
        why = WK.temp_root_place(RK, self.d) or ""
        self.assertIn("lies in a git work tree", why)   # beside the snapshot, but in a work tree: said so
        self.assertNotIn("not beside", why)

    def test_temp_root_outside_planning(self):
        """A temp root with a .planning folder in its real path (any letter case) fails TEMP
        ROOT: the helper refuses every root there (roots.pm root-in-planning); one through a link
        into such a folder too."""
        for name in (".planning", ".Planning"):
            kit = os.path.join(self.d, name, "k" + name[1])
            log = io.StringIO()
            why = RK.verify_temp_root(RK.default_tmp(kit), log)
            self.assertIn("lies in a .planning folder", why or "", log.getvalue())
            self.assertIn("TEMP ROOT: FAIL", log.getvalue())
            self.assertIn("any .planning folder", log.getvalue())
        os.makedirs(os.path.join(self.d, ".planning", "real"))
        os.symlink(os.path.join(self.d, ".planning", "real"), os.path.join(self.d, "lnk"))
        self.assertIn(".planning", RK.temp_root_problem(os.path.join(self.d, "lnk", "w", "t")) or "")
        self.assertIsNone(RK.temp_root_problem(os.path.join(self.d, "planning", "w", "t")))
        self.assertIn("lies in a .planning folder", WK.temp_root_place(RK, os.path.join(self.d, ".planning", "kit")) or "")

    def test_steps_get_no_git_location_env(self):
        """GIT_DIR, GIT_WORK_TREE, GIT_CEILING_DIRECTORIES and git's other repository-location
        variables from the tester's environment never reach a step (in any letter case); a note
        names the ones dropped; other GIT_ variables stay."""
        env = dict(os.environ, GIT_DIR="/somewhere/.git", GIT_WORK_TREE="/somewhere", GIT_CEILING_DIRECTORIES="/x",
                   git_index_file="/i", GIT_CONFIG_NOSYSTEM="1")
        h = RK.Host(self.d, env=env, tmp=os.path.join(self.d, "t"))
        for v, e in h.envs.items():
            for k in ("GIT_DIR", "GIT_WORK_TREE", "GIT_CEILING_DIRECTORIES", "git_index_file"):
                self.assertNotIn(k, e, v)
            self.assertEqual(e.get("GIT_CONFIG_NOSYSTEM"), "1")
        self.assertTrue(any("GIT_CEILING_DIRECTORIES, GIT_DIR, GIT_WORK_TREE, git_index_file" in n for n in h.notes), h.notes)
        self.assertEqual(h.env.get("GIT_DIR"), "/somewhere/.git")   # the facts still see what the PC had

    def test_dry_base_outside_work_trees(self):
        """The default dry run's folder: never under a git work tree (the kit's w/t would lie in
        it); a base that gives no kit path short enough is still taken when nothing shorter is
        (its in-repo records then EXCUSED), never this repo's tmp/."""
        home = os.path.join(self.d, "home")
        os.makedirs(home)
        with mock.patch.object(WK, "EPHEMERAL_ROOTS", ()):   # the test's own folder lies under the system temp
            self.assertEqual(WK.dry_base(REPO, 0, home=home, shared=""), os.path.abspath(home))
            self.assertIsNone(WK.dry_base(REPO, 5, home=home, shared=""))   # too long for 5 bytes
            os.makedirs(os.path.join(self.d, ".git"))
            self.assertIsNone(WK.dry_base(REPO, 0, home=home, shared=""))   # in a work tree
            self.assertIsNone(WK.dry_base(REPO, 0, home=os.path.join(REPO, "tmp"), shared=""))

    def test_temp_root_outside_any_work_tree(self):
        """An early kit's bug: the temp root <kit>/w/t inside the kit's own work tree. A temp
        root with a .git in it or in a folder above it fails, one beside the snapshot passes."""
        log = io.StringIO()
        self.assertIsNone(RK.verify_temp_root(RK.default_tmp(self.d), log), log.getvalue())
        self.assertIn("TEMP ROOT: PASS", log.getvalue())
        os.makedirs(os.path.join(self.d, "r", ".git"))
        inside = os.path.join(self.d, "r", "w", "t")
        for tmp, top in ((inside, os.path.join(self.d, "r")), (os.path.join(self.d, "r", ".git"), os.path.join(self.d, "r"))):
            log = io.StringIO()
            why = RK.verify_temp_root(tmp, log)
            self.assertIn("lies in a git work tree", why or "")
            self.assertIn(os.path.realpath(top), why)
            self.assertIn("TEMP ROOT: FAIL", log.getvalue())
        with open(os.path.join(self.d, ".git"), "w") as f:   # a linked work tree's .git file above the kit
            f.write("gitdir: x\n")
        self.assertEqual(RK.git_above(RK.default_tmp(self.d)), os.path.realpath(self.d))
        self.assertIsNone(RK.git_above("/"))


class Mask(unittest.TestCase):
    WIN = {"USERPROFILE": "C:\\Users\\Zebulon Q", "USERNAME": "Zebulon Q", "COMPUTERNAME": "DESKTOP-ABC123",
           "USERDOMAIN": "ACMECORP", "LOCALAPPDATA": "C:\\Users\\Zebulon Q\\AppData\\Local"}

    def test_windows_spellings(self):
        m = RK.Masker(self.WIN, encodings=["utf-16-le"])
        text = ("C:\\Users\\Zebulon Q\\AppData\\x | C:/Users/Zebulon Q/y | /c/Users/Zebulon Q/z | "
                "c:\\\\users\\\\zebulon q\\\\w | user ZEBULON Q on desktop-abc123 in AcmeCorp | "
                "S-1-5-21-1004336348-1177238915-682003330-1001")
        out = m.mask(text.encode("utf-8")).decode("utf-8")
        for v in ("Zebulon", "zebulon", "ZEBULON", "ABC123", "abc123", "AcmeCorp", "1004336348"):
            self.assertNotIn(v, out)
        self.assertEqual(out.count("<PROFILE>"), 4, out)
        self.assertIn("<HOST>", out)
        self.assertIn("<DOMAIN>", out)
        self.assertIn("<SID>", out)
        self.assertEqual(m.leaks(out.encode("utf-8")), [])
        u16 = "C:\\Users\\Zebulon Q\\x".encode("utf-16-le")
        self.assertNotIn("Zebulon".encode("utf-16-le"), m.mask(u16))

    def test_code_pages(self):
        env = {"USERPROFILE": "C:\\Users\\\u0418\u0432\u0430\u043d", "USERNAME": "\u0418\u0432\u0430\u043d"}
        m = RK.Masker(env, encodings=["utf-16-le", "cp1251", "cp866"])
        name = "\u0418\u0432\u0430\u043d"
        data = b"dir: " + ("C:\\Users\\" + name).encode("cp866") + b" | " + name.encode("utf-16-le") + b" | " + \
            name.encode("utf-8") + b" | " + name.upper().encode("cp1251")
        out = m.mask(data)
        for enc in ("cp866", "cp1251", "utf-16-le", "utf-8"):
            self.assertNotIn(name.encode(enc), out)
        self.assertEqual(m.leaks(out), [])

    def test_short_names(self):
        m = RK.Masker({"USERNAME": "Bob", "USERPROFILE": "C:\\Users\\Bob"}, encodings=[])
        out = m.mask(b"Bobby met bob in C:\\Users\\Bob\\x").decode()
        self.assertEqual(out, "Bobby met <USER> in <PROFILE>\\x")
        self.assertEqual(m.counts, {"<USER>": 1, "<PROFILE>": 1})
        m2 = RK.Masker({"USERNAME": "Al"}, encodings=[])
        self.assertEqual(m2.mask(b"Al is here, Alan too"), b"<USER> is here, Alan too")
        m1 = RK.Masker({"USERNAME": "a"}, encodings=[])
        self.assertEqual(m1.mask(b"a b"), b"a b")

    def test_common_word_names(self):
        """A user name that is a common word (User, Admin) is masked as a whole word only: the
        facts keys and words that hold it stay readable."""
        for name, text, want in (
                ("user", b'"USERPROFILE": 1, user-path, user_x, by user.', b'"USERPROFILE": 1, user-path, user_x, by <USER>.'),
                ("Admin", b"is_admin administrators Admin's", b"is_admin administrators <USER>'s")):
            m = RK.Masker({"USERNAME": name, "USERPROFILE": "C:\\Users\\" + name}, encodings=["utf-16-le", "cp1252"])
            self.assertEqual(m.mask(text), want, name)
            self.assertEqual(m.leaks(m.mask(text)), [])
            u16 = "USERPROFILE {} x".format(name).encode("utf-16-le")
            self.assertEqual(m.mask(u16), "USERPROFILE <USER> x".encode("utf-16-le"), name)

    def test_name_inside_a_token(self):
        m = RK.Masker({"USERNAME": "USER", "COMPUTERNAME": "HOST"}, encodings=["utf-16-le"])
        out = m.mask(b"user USER on host")
        self.assertEqual(m.leaks(out), [], out)

    def test_windows_upper_case_keys(self):
        """On Windows os.environ's keys are upper case (ONEDRIVE, PROGRAMFILES): a OneDrive folder
        outside the profile is still masked, and git_roots reads PROGRAMFILES."""
        env = {"USERPROFILE": "C:\\Users\\Zebulon Q", "USERNAME": "Zebulon Q", "ONEDRIVE": "D:\\Cloud\\ZQ-Sync",
               "PROGRAMFILES": "E:\\Apps", "PROGRAMFILES(X86)": "E:\\Apps86"}
        m = RK.Masker(env, encodings=[])
        self.assertEqual(m.mask(b"D:\\Cloud\\ZQ-Sync\\x"), b"<ONEDRIVE>\\x")
        self.assertEqual(RK.git_roots(env)[:2], [os.path.join("E:\\Apps", "Git"), os.path.join("E:\\Apps86", "Git")])
        self.assertEqual(RK.env_get({"ONEDRIVE": "x"}, "OneDrive"), "x")
        self.assertEqual(RK.env_get({"OneDrive": "y"}, "OneDrive"), "y")
        self.assertEqual(RK.env_get({}, "OneDrive", "z"), "z")

    def test_profile_folders_keep_their_path(self):
        """FX-29: LOCALAPPDATA and APPDATA under the profile are masked through it, so the rest
        of the path stays written out (<PROFILE>\\AppData\\Local\\Programs\\...), in every
        spelling; one outside the profile gets its own token, never <PROFILE>."""
        m = RK.Masker(self.WIN, encodings=["utf-16-le"])
        for raw, want in ((b"C:\\Users\\Zebulon Q\\AppData\\Local\\Programs\\Python\\python.exe",
                           b"<PROFILE>\\AppData\\Local\\Programs\\Python\\python.exe"),
                          (b"C:/Users/Zebulon Q/AppData/Local/Temp/x", b"<PROFILE>/AppData/Local/Temp/x"),
                          (b"/c/Users/Zebulon Q/AppData/Local/x", b"<PROFILE>/AppData/Local/x")):
            self.assertEqual(m.mask(raw), want)
            self.assertEqual(m.leaks(m.mask(raw)), [])
        env = dict(self.WIN, LOCALAPPDATA="E:\\Local Data", APPDATA="E:\\Roam")
        m = RK.Masker(env, encodings=["utf-16-le"])
        out = m.mask(b"E:\\Local Data\\Programs\\x | E:/Roam/npm | C:\\Users\\Zebulon Q\\y")
        self.assertEqual(out, b"<LOCALAPPDATA>\\Programs\\x | <APPDATA>/npm | <PROFILE>\\y")
        self.assertEqual(m.counts, {"<LOCALAPPDATA>": 1, "<APPDATA>": 1, "<PROFILE>": 1})
        self.assertEqual(m.leaks(out), [])
        self.assertIn("<LOCALAPPDATA>", m.leaks(b"E:\\Local Data\\z"))
        self.assertNotIn("Local Data".encode("utf-16-le"), m.mask("E:\\Local Data\\z".encode("utf-16-le")))
        with open(os.path.join(REPO, "tests", "windows", "kit", "run.ps1")) as f:
            ps = f.read()
        for tok in ("<LOCALAPPDATA>", "<APPDATA>", "<ONEDRIVE>"):
            self.assertIn(tok, ps)

    def test_onedrive_masked_whole(self):
        """A OneDrive folder is <ONEDRIVE> whole even under the profile: OneDrive for Business
        names it 'OneDrive - <the organization>', and that name must not stay in the logs. run.ps1's
        Hide masks it before the profile, with no 'under the profile' skip."""
        org = "C:\\Users\\Zebulon Q\\OneDrive - Acme Widgets Ltd"
        for keys in (("OneDrive", "OneDriveCommercial"), ("ONEDRIVE",), ("OneDriveConsumer",)):
            env = dict(self.WIN, **{k: org for k in keys})
            m = RK.Masker(env, encodings=["utf-16-le"])
            raw = (b"cwd C:\\Users\\Zebulon Q\\OneDrive - Acme Widgets Ltd\\Documents\\x.txt | "
                   b'{"p": "C:\\\\Users\\\\Zebulon Q\\\\OneDrive - Acme Widgets Ltd\\\\y"} | '
                   b"C:/Users/Zebulon Q/OneDrive - Acme Widgets Ltd/z | C:\\Users\\Zebulon Q\\w")
            out = m.mask(raw)
            self.assertEqual(out, b'cwd <ONEDRIVE>\\Documents\\x.txt | {"p": "<ONEDRIVE>\\\\y"} | <ONEDRIVE>/z | <PROFILE>\\w',
                             keys)
            self.assertNotIn(b"Acme", out)
            u16 = (org + "\\x").encode("utf-16-le")   # in UTF-16 the value's own spelling is masked
            self.assertEqual(m.mask(u16), "<ONEDRIVE>\\x".encode("utf-16-le"))
        with open(os.path.join(REPO, "tests", "windows", "kit", "run.ps1")) as f:
            ps = f.read()
        hide = ps[ps.index("function Hide"):ps.index("return $t", ps.index("function Hide"))]
        for k in ("$env:OneDrive,", "$env:OneDriveConsumer,", "$env:OneDriveCommercial,"):
            self.assertIn(k, hide)
        od = hide[hide.index("$env:OneDriveCommercial"):hide.index("$env:LOCALAPPDATA")]
        self.assertNotIn("USERPROFILE", od)   # no 'under the profile' skip for OneDrive
        self.assertLess(hide.index("$env:OneDrive,"), hide.index("'<PROFILE>'"))

    def test_onedrive_folder_name_alone(self):
        """The OneDrive for Business folder's own name, outside a full path (a bare folder name, a
        file:// link's %20 form), is <ONEDRIVE> too, as a whole word, and leaks() sees it when it
        stays; a consumer folder's plain name OneDrive is not masked so. run.ps1's Hide does the
        same."""
        env = dict(self.WIN, USERDOMAIN="ZQ-PC", ONEDRIVECOMMERCIAL="C:\\Users\\Zebulon Q\\OneDrive - Acme Widgets Ltd",
                   ONEDRIVECONSUMER="C:\\Users\\Zebulon Q\\OneDrive")
        m = RK.Masker(env, encodings=["utf-16-le"])
        raw = (b"folder 'OneDrive - Acme Widgets Ltd' alone | file:///C:/x/OneDrive%20-%20Acme%20Widgets%20Ltd/u | "
               b"/c/Users/Zebulon Q/OneDrive%20-%20Acme%20Widgets%20Ltd/v | OneDrive sync | OneDrive - Acme Widgets Ltd2")
        out = m.mask(raw)
        self.assertEqual(out, b"folder '<ONEDRIVE>' alone | file:///C:/x/<ONEDRIVE>/u | <PROFILE>/<ONEDRIVE>/v | "
                              b"OneDrive sync | OneDrive - Acme Widgets Ltd2")
        self.assertEqual(m.leaks(b"x OneDrive - Acme Widgets Ltd y"), ["<ONEDRIVE>"])
        self.assertEqual(m.mask("OneDrive - Acme Widgets Ltd".encode("utf-16-le")), "<ONEDRIVE>".encode("utf-16-le"))
        with open(os.path.join(REPO, "tests", "windows", "kit", "run.ps1")) as f:
            ps = f.read()
        hide = ps[ps.index("function Hide"):ps.index("return $t", ps.index("function Hide"))]
        self.assertIn("$leaf = Split-Path -Path $od -Leaf", hide)
        self.assertIn(".Replace(' ', '%20')", hide)
        self.assertLess(hide.index("$leaf"), hide.index("'<PROFILE>'"))

    def test_leaks_finds_unmasked(self):
        m = RK.Masker(self.WIN, encodings=[])
        self.assertIn("<USER>", m.leaks(b"hello Zebulon Q"))

    def test_posix_home(self):
        m = RK.Masker({"HOME": "/home/quentin", "USER": "quentin"}, extra_names=[("qbox.local", "<HOST>"), ("qbox", "<HOST>")],
                      encodings=[])
        out = m.mask(b"/home/quentin/x by quentin on qbox.local and qbox").decode()
        self.assertEqual(out, "<PROFILE>/x by <USER> on <HOST> and <HOST>")


class MaskBoundary(unittest.TestCase):
    """The masker's boundary rule (the comment above runkit.py's Masker): a name is masked as a
    whole word everywhere, and in a path-like token also next to a -, _ or other mark; a letter
    or digit next to it keeps it (an unrelated longer word); the profile's dash spelling, with
    and without its head, wherever no letter or digit touches it. A Mac dry run: a
    scratch folder -Users-<user>-... kept the user name, and only the dry run's substring check
    saw it; a later review: a head after a mark inside a token (project:-Users-...), the
    profile's dash spelling without its head (cwd=Users-...) and a name joined by _ in a path."""

    NAMES = ("mark", "test", "user")
    MASKED = ("/private/tmp/claude-501/-Users-{n}-proj/s", "C:\\x\\Temp\\claude\\C--Users-{n}-winkit\\a",
              "/x/{n}-2/y", "/tmp/claude-{n}/x", "-{n}-x", "-{n}", "logs\\07-native-{n}.log", "x/a-{n}-",
              "by {n}.", "{n}", "C:\\Users\\{n}\\x", "/x/{n}_2/y", "x/a-{n}_", "/tmp/claude_{n}/x",
              "C:\\x\\build_{n}\\y", "project:-Users-{n}-proj", "id:C--Users-{n}-x", "x:-tmp-{n}-p",
              "cwd=Users-{n}-proj", "Users-{n}-proj", "x.-{n}")
    KEPT = ("{n}-down prose", "native-{n}", "--{n}-mode", "{n}er", "/x/{n}er/y", "/x/{n}2/y", "/x/x{n}/y",
            "/x/{n}9-y/z", "{n}_x", "is_{n}", "USERPROFILE", "a-{n}-b", "x{n}-y/z", "pytest-of-{n}",
            "x_-{n}-y", "-Users-{n}2-proj", "Users-{n}2-proj", "aUsers-{n}-x", "project:-x-{n}er")

    def masker(self, name, encodings=()):
        return RK.Masker({"USERNAME": name, "USERPROFILE": "C:\\Users\\" + name, "COMPUTERNAME": "DESKTOP-ABC123"},
                         encodings=list(encodings))

    def test_both_sides_with_common_names(self):
        for name in self.NAMES:
            m = self.masker(name)
            for t in self.MASKED:
                raw = t.replace("{n}", name)
                out = m.mask(raw.encode()).decode()
                self.assertNotRegex(out, r"(?<![A-Za-z])" + name + r"(?![A-Za-z])", (name, raw, out))
                self.assertTrue(m.leaks(raw.encode()), (name, raw))     # the leak check reads it the same way
                self.assertEqual(m.leaks(out.encode()), [], (name, raw, out))
            for t in self.KEPT:
                raw = t.replace("{n}", name)
                self.assertEqual(m.mask(raw.encode()).decode(), raw, (name, raw))
                self.assertEqual(m.leaks(raw.encode()), [], (name, raw))

    def test_the_dry_runs_case(self):
        # the builder's stub claude in a scratch folder named after the checkout (macOS)
        m = RK.Masker({"HOME": "/Users/quentin", "USER": "quentin", "LOGNAME": "quentin"}, encodings=["utf-16-le"])
        raw = b'{"claude": "/private/tmp/claude-501/-Users-quentin-Projects-kit/9f1c/scratchpad/stub/claude"}'
        self.assertEqual(m.leaks(raw), ["<PROFILE>", "<USER>"])
        out = m.mask(raw)
        self.assertEqual(out, b'{"claude": "/private/tmp/claude-501/<PROFILE>-Projects-kit/9f1c/scratchpad/stub/claude"}')
        self.assertEqual(m.leaks(out), [])
        self.assertEqual(m.mask(b"/x/-Users-quentin2/y"), b"/x/-Users-quentin2/y")   # another account

    def test_dash_spelling_of_the_profile_and_names(self):
        env = {"USERNAME": "Zebulon Q", "USERPROFILE": "C:\\Users\\Zebulon Q", "COMPUTERNAME": "DESKTOP-ABC123"}
        m = RK.Masker(env, encodings=[])
        self.assertEqual(m.mask(b"C:\\Temp\\claude\\C--Users-Zebulon-Q-winkit\\x | C--Users-Zebulon-Q-proj"),
                         b"C:\\Temp\\claude\\<PROFILE>-winkit\\x | <PROFILE>-proj")
        self.assertEqual(m.mask(b"/x/a-Zebulon-Q-b/y and Zebulon Q"), b"/x/a-<USER>-b/y and <USER>")
        m = RK.Masker({"USERNAME": "mark.smith", "USERPROFILE": "C:\\Users\\mark.smith"}, encodings=[])
        self.assertEqual(m.mask(b"C--Users-mark-smith-x | /x/mark-smith-y/z"), b"<PROFILE>-x | /x/<USER>-y/z")
        # a name in non-ASCII letters has no ASCII dash spelling: C--Users----- names nobody
        self.assertIsNone(RK.dash_form("C:\\Users\\\u0418\u0432\u0430\u043d"))
        self.assertEqual(RK.dash_form("C:\\Users\\Zebulon Q"), "C--Users-Zebulon-Q")
        self.assertIsNone(RK.dash_form("mark"))

    def test_other_encodings(self):
        for name in self.NAMES:
            m = self.masker(name, ["utf-16-le", "cp1252"])
            raw = "/private/tmp/-Users-{0}-proj/s native-{0}".format(name).encode("utf-16-le")
            out = m.mask(raw)
            self.assertEqual(out.decode("utf-16-le"), "/private/tmp/-<PROFILE>-proj/s native-{}".format(name), name)
            self.assertTrue(m.leaks(raw))
            self.assertEqual(m.leaks(out), [])
            raw = "/x/claude_{0}/y x:-tmp-{0}-p cwd=Users-{0}-p {0}_x".format(name).encode("utf-16-le")
            self.assertEqual(m.mask(raw).decode("utf-16-le"), "/x/claude_<USER>/y x:-tmp-<USER>-p cwd=<PROFILE>-p {}_x".format(name))
        name = "\u0418\u0432\u0430\u043d"
        m = RK.Masker({"USERNAME": name}, encodings=["cp1251"])
        raw = ("C:\\x\\claude-" + name + "\\y " + name + "-x").encode("cp1251")
        self.assertEqual(m.mask(raw), b"C:\\x\\claude-<USER>\\y " + (name + "-x").encode("cp1251"))

    def test_path_like(self):
        for t in ("/x", "a\\b", "-Users-x", "C--Users-x", "-x", "\x01\x02\x03\x0f\x02\x01-x", "\x00-x",
                  "project:-Users-x", "x:C--Users-x", "a.-b", "x\x01\x02\x03\x0f\x02\x01-y"):
            self.assertTrue(RK.path_like(t), t)
        for t in ("--x-y", "x-y", "native-test", "C-x", "", "user-path", "x_-y", "ab--c", "pytest-of-x", "xC--Users-x"):
            self.assertFalse(RK.path_like(t), t)
        self.assertEqual(RK.headless("-Users-mark"), "Users-mark")
        self.assertEqual(RK.headless("C--Users-mark"), "Users-mark")
        self.assertIsNone(RK.headless("C--mark"))     # one folder name left: a name, not a path
        self.assertIsNone(RK.headless("mark-smith"))

    def test_zip_leaks(self):
        d = tempfile.mkdtemp(prefix="winkit-zipleaks-")
        self.addCleanup(shutil.rmtree, d, True)
        zp = os.path.join(d, "l.zip")
        with zipfile.ZipFile(zp, "w") as z:
            z.writestr("logs/x/01-facts.json", '{"stub": "/private/tmp/claude-501/-Users-quentin-p/claude"}')
            z.writestr("logs/x/02.log", "quentinmail and <PROFILE>/x")
            z.writestr("logs/x/03.log", "home /Users/quentin/x")
            z.writestr("logs/x/04.log", "id:-Users-quentin-proj")
            z.writestr("logs/x/05.log", "cwd=Users-quentin-proj and /tmp/claude_quentin2/x")
            z.writestr("logs/x/06.log", "/tmp/claude_quentin/x")
        self.assertEqual(RK.zip_leaks(zp, ["quentin"], ["/Users/quentin"]),
                         [["logs/x/01-facts.json", ["<PROFILE>", "<USER>"]], ["logs/x/03.log", ["<PROFILE>", "<USER>"]],
                          ["logs/x/04.log", ["<PROFILE>", "<USER>"]], ["logs/x/05.log", ["<PROFILE>"]],
                          ["logs/x/06.log", ["<USER>"]]])

    def test_the_source_lint_reads_the_dash_spelling(self):
        # tools/windows-kit's LOCAL: a profile in the dash spelling of a folder name is a user
        # path in the kit's sources too; a placeholder in <>, an option and Public are not
        for t in ("-Users-mark-proj", "C--Users-mark-x", "x:-Users-test-y", "-home-user-x", "/Users/x", "C:\\Users\\x"):
            self.assertIsNotNone(WK.LOCAL.search(t), t)
        for t in ("-Users-<user>-proj", "C--Users-<user>", "--users-x", "x-users-y", "--home-dir", "-Users-Public-x",
                  "C--Users-Public", "Users-mark-proj", "C:\\Users\\Public"):
            self.assertIsNone(WK.LOCAL.search(t), t)

    def test_run_ps1_hide_reads_it_the_same_way(self):
        """run.ps1's Hide (the no-Python facts) holds the same rule: the dash spelling of the
        profile, with and without its head, first and wherever no letter or digit touches it,
        each name's dash spelling too, and the path-like alternatives (checked against Masker
        under pwsh 7.4 in a throwaway container; no pwsh runs here)."""
        with open(os.path.join(REPO, "tests", "windows", "kit", "run.ps1")) as f:
            ps = f.read()
        hide = ps[ps.index("function Hide"):ps.index("return $t", ps.index("function Hide"))]
        self.assertIn("$pd = $env:USERPROFILE.TrimEnd('\\', '/') -replace '[^A-Za-z0-9]', '-'", hide)
        self.assertIn("$ph = $pd -replace '^(?:[A-Za-z]-)?-+', ''", hide)
        self.assertIn("$dv = $pair[0] -replace '[^A-Za-z0-9]', '-'", hide)
        self.assertIn("$Lb = '[^\\W_]'", hide)
        self.assertIn("$Hd = '(?<![\\w-])(?:[A-Za-z]-)?-(?!-)'", hide)
        self.assertEqual(RK.PATH_HEAD.pattern, r"(?<![\w-])(?:[A-Za-z]-)?-(?!-)")
        self.assertEqual(RK.Masker.LOOSE, r"[^\W_]")
        for piece in ("(?<=[\\\\/]' + $Tk + '*)", "(?=' + $e + $Tk + '*[\\\\/])", "(?<=' + $Hd + $Tk + '*)",
                      "(?=' + $Hd + ')", "(?=' + $e + $Tk + '*' + $Hd + ')", "'(?<!' + $Lb + ')' + [regex]::Escape($pair[0])"):
            self.assertIn(piece, hide)
        self.assertIn("$Tk = '[^\\s\"''\\x60<>|,;()\\[\\]{}=]'", hide)   # \x60: the backtick (NOCHANGE)
        self.assertEqual(RK.TOKEN_DELIMS, " \t\r\n\f\v\"'`<>|,;()[]{}=")
        self.assertLess(hide.index("foreach ($pair in $Wide)"), hide.index("$env:USERNAME, '<USER>'"))


TEST_STEPS = {"steps": [
    {"id": "probe-out", "title": "writes into PROBE_OUT, as the probes do", "variants": ["git-bash"], "timeout_s": 60,
     "mac": "pass", "serves": "test", "env": {"PROBE_OUT": "{logs}/probes"},
     "argv": ["{py}", "-X", "utf8", "-c", "import os; d = os.path.join(os.environ['PROBE_OUT'], 'P-W1b'); os.makedirs(d); "
                                          "open(os.path.join(d, 'session.log'), 'w').write(os.environ['USERNAME'] + ' ' + "
                                          "os.environ['WK_HOME'] + '/x' + chr(10)); "
                                          "open(os.path.join(d, 'bad name.txt'), 'w').write('x')"]},
    {"id": "ok", "title": "prints the private values", "variants": ["git-bash"], "timeout_s": 60, "mac": "pass",
     "serves": "test", "argv": ["{py}", "-c", "import os; print(os.environ['USERNAME'], os.environ['COMPUTERNAME'], "
                                             "os.environ['WK_TEST_PROFILE'] + '/x')"],
     "env": {"WK_TEST_PROFILE": "{kit}"}},
    {"id": "bad", "title": "exits 3", "variants": ["git-bash", "no-git-bash"], "timeout_s": 60, "mac": "run", "serves": "test",
     "argv": ["{py}", "-c", "import sys; sys.exit(3)"]},
    {"id": "slow", "title": "outlives its limit", "variants": ["git-bash"], "timeout_s": 2, "mac": "run", "serves": "test",
     "argv": ["/bin/sh", "-c", "sleep 40 & echo $! > \"$TMPDIR/grandchild.pid\"; sleep 40"]},
    {"id": "nofile", "title": "needs a missing file", "variants": ["git-bash"], "timeout_s": 60, "mac": "skip",
     "serves": "test", "needs": ["file:kit/bin/store-windows-{arch}.exe"], "argv": ["{py}", "-c", "pass"]},
    {"id": "optin", "title": "opt-in", "variants": ["git-bash"], "timeout_s": 60, "mac": "skip", "serves": "test",
     "needs": ["optin:probes"], "argv": ["{py}", "-c", "pass"]},
    {"id": "long", "title": "long", "variants": ["git-bash"], "timeout_s": 60, "long": True, "mac": "run", "serves": "test",
     "argv": ["{py}", "-c", "pass"]},
]}


def tiny_records(d):
    os.makedirs(os.path.join(d, "records", "001-AT-X-01"))
    os.makedirs(os.path.join(d, "blobs"))
    with open(os.path.join(d, "records", "001-AT-X-01", "001-1.json"), "w") as f:
        f.write("{}\n")
    return d


class no_build:
    """WK.build replaced by one that fails the test: a dry run that gets past its checks."""
    def __enter__(self):
        self.old = WK.build

        def stop(*a, **k):
            raise AssertionError("the dry run reached the build")
        WK.build = stop

    def __exit__(self, *a):
        WK.build = self.old


class not_ephemeral:
    def __enter__(self):
        self.old = WK.ephemeral
        WK.ephemeral = lambda p: False

    def __exit__(self, *a):
        WK.ephemeral = self.old


@unittest.skipUnless(HAVE_HEAD_KIT, "needs git, a checkout of its own and a HEAD that holds tests/windows/kit")
class BuildAndRun(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="winkit-build-")
        self.records = tiny_records(os.path.join(self.d, "rec"))

    def tearDown(self):
        shutil.rmtree(self.d, ignore_errors=True)

    def build(self, *extra):
        return run(["--build", "--records", self.records, "--out", os.path.join(self.d, "out"), "--no-types"] + list(extra))

    def test_needs_types(self):
        """Without the type declarations the build is refused (records that read $TYPES would
        fail in the kit) unless --no-types; with CC_TYPES_DIR's they go in and KIT.json says so."""
        old = os.environ.get("CC_TYPES_DIR")
        empty = os.path.join(self.d, "notypes")
        os.makedirs(empty)
        try:
            os.environ["CC_TYPES_DIR"] = empty
            with self.assertRaises(SystemExit) as cm:
                run(["--build", "--records", self.records, "--out", os.path.join(self.d, "out")])
            self.assertEqual(cm.exception.code, 2)
            self.assertFalse(os.path.exists(os.path.join(self.d, "out")))
            # the dry run: only the types check may stop it (its --out passes the temp-root check
            # here, and a build it reached would fail the test)
            with no_build(), not_ephemeral():
                with self.assertRaises(SystemExit) as cm:
                    WK.dry_run(REPO, self.records, out=os.path.join(self.d, "dry"), say=lambda s: None)
            self.assertEqual(cm.exception.code, 2)
            self.assertFalse(os.path.exists(os.path.join(self.d, "dry")))
            code, out = self.build()
            self.assertEqual(code, 0, out)
            self.assertIn("NOTE no Claude Code type declarations (--no-types)", out)
            with open(os.path.join(empty, "claude-code.d.ts"), "w") as f:
                f.write("declare const x: number;\n")
            code, out = run(["--build", "--records", self.records, "--out", os.path.join(self.d, "out")])
            self.assertEqual(code, 0, out)
            with open(os.path.join(self.d, "out", "winkit", "r", "KIT.json")) as f:
                self.assertTrue(json.load(f)["types"])
            self.assertTrue(os.path.isfile(os.path.join(self.d, "out", "winkit", "r", ".types", "claude-code.d.ts")))
        finally:
            if old is None:
                os.environ.pop("CC_TYPES_DIR", None)
            else:
                os.environ["CC_TYPES_DIR"] = old

    def test_build_carries_recording_json(self):
        # the recording's pinned trees reach the PC: without recording.json every kit replay
        # takes the old-recording path
        with open(os.path.join(self.records, "recording.json"), "w") as f:
            f.write('{"format": "store-recording/1"}\n')
        code, out = self.build()
        self.assertEqual(code, 0, out)
        kit = os.path.join(self.d, "out", "winkit")
        self.assertTrue(os.path.isfile(os.path.join(kit, "r", "tmp", "golden", "recording.json")))
        with open(os.path.join(kit, "r", "kit", "files.sha256")) as f:
            self.assertRegex(f.read(), r"(?m)^[0-9a-f]{64}  r/tmp/golden/recording\.json$")

    def test_zip_folders_first(self):
        """The kit zip names every folder in an entry of its own before any entry under it, the
        kit folder, the snapshot's .git and its empty folders too (Windows' tar.exe, bsdtar,
        then makes each folder from its entry; an add-on zip of files only stopped at its
        last entry), and KIT.json counts its files (zip_files, git_files), which kit-verify
        compares after the unpack."""
        code, out = self.build("--zip")
        self.assertEqual(code, 0, out)
        zp = [os.path.join(self.d, "out", z) for z in os.listdir(os.path.join(self.d, "out")) if z.endswith(".zip")][0]
        with zipfile.ZipFile(zp) as z:
            infos = z.infolist()
            meta = json.loads(z.read("winkit/r/KIT.json"))
        names = [i.filename for i in infos]
        self.assertEqual(len(names), len(set(names)))
        self.assertEqual(names[0], "winkit/")
        seen = set()
        for i in infos:
            parent = i.filename.rstrip("/").rsplit("/", 1)[0] + "/"
            if i.filename != "winkit/":
                self.assertIn(parent, seen, "{} comes before its folder's entry".format(i.filename))
            seen.add(i.filename)
            if i.is_dir():
                self.assertEqual((i.file_size, i.compress_type), (0, zipfile.ZIP_STORED), i.filename)
                self.assertTrue(i.external_attr & 0x10, i.filename)                   # the MS-DOS folder bit
                self.assertEqual((i.external_attr >> 16) & 0o170000, 0o040000, i.filename)
        folders = {n for n in names if n.endswith("/")}
        kit = os.path.join(self.d, "out", "winkit")
        on_disk = {("winkit/" + os.path.relpath(d, kit).replace(os.sep, "/") + "/").replace("winkit/./", "winkit/")
                   for d, _, _ in os.walk(kit)}
        self.assertEqual(folders, on_disk)
        self.assertIn("winkit/r/.git/refs/heads/", folders)
        files = [n for n in names if not n.endswith("/")]
        self.assertEqual(meta["zip_files"], len(files))
        self.assertEqual(sorted("winkit/" + g for g in meta["git_files"]), sorted(n for n in files if "/r/.git/" in n))
        self.assertIn("r/.git/refs/heads/" + meta["git_branch"], meta["git_files"])
        self.assertRegex(out, r"(?m)^ZIP: .* \(\d+\.\d MiB; {} files, {} folders, each folder's entry before its files\)$".format(
            len(files), len(folders)))
        # unpacked with tar (bsdtar on the Mac, as tar.exe on Windows): every file is there and
        # kit-verify passes; one .git file gone (an unpack that stopped early) fails it
        if shutil.which("tar"):
            ex = os.path.join(self.d, "x")
            os.makedirs(ex)
            subprocess.run(["tar", "-xf", zp, "-C", ex], check=True)
            ukit = os.path.join(ex, "winkit")
            n = sum(len(fs) for _, _, fs in os.walk(ukit))
            self.assertEqual(n, meta["zip_files"])
            log = io.StringIO()
            self.assertEqual(RK.verify_kit(ukit, log), (0, 0), log.getvalue())
            self.assertIn("UNPACK: PASS (all {} files of the zip are here".format(n), log.getvalue())
            os.unlink(os.path.join(ukit, "r", ".git", "refs", "heads", meta["git_branch"]))
            log = io.StringIO()
            self.assertEqual(RK.verify_kit(ukit, log), (1, 0), log.getvalue())
            self.assertIn("UNPACK: FAIL ({} of the zip's {} files are here".format(n - 1, n), log.getvalue())

    def test_build_and_run(self):
        code, out = self.build("--zip")
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^KIT: BUILT .* \(\d+ files, .*kit id [0-9a-f]{16}; commit [0-9a-f]{12}; 1 records, 0 blobs")
        kit = os.path.join(self.d, "out", "winkit")
        snap = os.path.join(kit, "r")
        with open(os.path.join(snap, "KIT.json")) as f:
            meta = json.load(f)
        self.assertNotRegex(json.dumps(meta), r"/Users/|/private/|/tmp/|/var/")
        self.assertEqual((meta["kit_format"], meta["snapshot"]), (2, "r"))
        # the kit folder holds the three top files and the snapshot only (a run adds the rest)
        self.assertEqual(sorted(os.listdir(kit)), ["README.txt", "r", "run.cmd", "run.ps1"])
        for f0 in ("run.cmd", "run.ps1", "README.txt"):
            self.assertFalse(os.path.exists(os.path.join(snap, f0)), f0)
        with open(os.path.join(kit, "run.cmd"), "rb") as f:
            self.assertIn(b"\r\n", f.read())
        # the snapshot is a git work tree of its own and clean: its own files are ignored in its
        # clone; the kit folder above it is no work tree
        r = subprocess.run(["git", "-C", snap, "rev-parse", "--show-toplevel", "--abbrev-ref", "HEAD"],
                           capture_output=True, text=True)
        self.assertEqual(r.stdout.split()[0], os.path.realpath(snap), r.stderr)
        self.assertEqual(r.stdout.split()[1], meta["git_branch"])
        r = subprocess.run(["git", "-C", snap, "status", "--porcelain"], capture_output=True, text=True)
        self.assertEqual(r.stdout, "")
        self.assertFalse(os.path.lexists(os.path.join(kit, ".git")))
        self.assertIsNone(RK.git_above(RK.default_tmp(kit)))
        # the kit's own config: file modes and line ends left alone on NTFS and under Git for
        # Windows' system config; the snapshot keeps its executable files
        for k in ("core.filemode", "core.autocrlf"):
            r = subprocess.run(["git", "-C", snap, "config", "--local", k], capture_output=True, text=True)
            self.assertEqual(r.stdout.strip(), "false", k)
        r = subprocess.run(["git", "-C", snap, "ls-files", "-s"], capture_output=True, text=True)
        r0 = subprocess.run(["git", "-C", REPO, "ls-tree", "-r", "HEAD"], capture_output=True, text=True)
        self.assertEqual(r.stdout.count("100755 "), r0.stdout.count("100755 "))
        with open(os.path.join(snap, "kit", "files.mtime")) as f:
            times = dict(reversed(ln.rstrip("\n").split("  ", 1)) for ln in f)
        self.assertEqual(int(times["r/brand.json"]), int(os.stat(os.path.join(snap, "brand.json")).st_mtime))
        self.assertIn("run.cmd", times)
        # a file that is the same in the work tree keeps its mtime, and the zip carries it to tar
        src = os.path.join(REPO, "tests", "fixtures", "bin", "queue-stub")
        dst = os.path.join(snap, "tests", "fixtures", "bin", "queue-stub")
        if os.path.isfile(src) and subprocess.run(["git", "-C", REPO, "diff", "--quiet", "HEAD", "--", src]).returncode == 0:
            self.assertEqual(int(os.stat(dst).st_mtime), int(os.stat(src).st_mtime))
            if shutil.which("tar"):
                ex = os.path.join(self.d, "x")
                os.makedirs(ex)
                zp0 = [os.path.join(self.d, "out", z) for z in os.listdir(os.path.join(self.d, "out")) if z.endswith(".zip")][0]
                subprocess.run(["tar", "-xf", zp0, "-C", ex, "winkit/r/tests/fixtures/bin/queue-stub"], check=True)
                self.assertEqual(int(os.stat(os.path.join(ex, "winkit", "r", "tests", "fixtures", "bin", "queue-stub")).st_mtime),
                                 int(os.stat(src).st_mtime))
        steps = os.path.join(self.d, "steps.json")
        with open(steps, "w") as f:
            json.dump(TEST_STEPS, f)
        # kit code runs with a fake home (tools/lib/isolate.py); WK_HOME is that home, which the
        # masking must find as <PROFILE>
        env = ISO.env(os.path.join(self.d, "iso"), USERNAME="Quentin-Tester", COMPUTERNAME="QBOX-77")
        env["WK_HOME"] = env["HOME"]
        t0 = time.time()
        r = subprocess.run([sys.executable, "-B", RUNKIT, "--kit", kit, "--steps", steps, "--quick"], env=env,
                           capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertLess(time.time() - t0, 40, "the timed-out step was not ended at its limit")
        pidf = os.path.join(kit, "w", "t", "grandchild.pid")
        with open(pidf) as f:
            pid = int(f.read().strip())
        time.sleep(0.5)
        with self.assertRaises(OSError, msg="the timed-out step's grandchild still runs"):
            os.kill(pid, 0)
        zips = os.listdir(os.path.join(kit, "logs-out"))
        self.assertEqual(len(zips), 1)
        zp = os.path.join(kit, "logs-out", zips[0])
        with zipfile.ZipFile(zp) as z:
            blob = b"".join(z.read(n) for n in z.namelist())
            names = z.namelist()
        self.assertNotIn(b"Quentin", blob)
        self.assertNotIn(b"QBOX", blob)
        self.assertIn(b"<USER> <HOST>", blob)
        self.assertTrue(any(n.endswith("/RESULT.txt") for n in names))
        # a step's sub-folder under {logs} (the probes' PROBE_OUT) is masked and zipped with its path;
        # a name the import refuses is held back and named
        probe = [n for n in names if n.endswith("/probes/P-W1b/session.log")]
        self.assertEqual(len(probe), 1, names)
        with zipfile.ZipFile(zp) as z:
            self.assertEqual(z.read(probe[0]), b"<USER> <PROFILE>/x\n")
            res = z.read([n for n in names if n.endswith("/RESULT.txt")][0]).decode()
        self.assertFalse(any(n.endswith("bad name.txt") for n in names))
        self.assertRegex(res, r"(?m)^HELD BACK probes/P-W1b/bad name\.txt: a link or a name")
        self.assertRegex(res, r"(?m)^MASKED probes/P-W1b/session\.log: <PROFILE> 1, <USER> 1$")
        code, out = run(["--import", zp, "--out", os.path.join(self.d, "imp")])
        self.assertEqual(code, 0, out)
        with open(os.path.join(self.d, "imp", "probes", "P-W1b", "session.log"), "rb") as f:
            self.assertEqual(f.read(), b"<USER> <PROFILE>/x\n")
        self.assertIn("in this repo, on ", out)
        with open(os.path.join(self.d, "imp", "run.json")) as f:
            got = {(s["step"], s["variant"]): s for s in json.load(f)["steps"]}
        self.assertEqual(got[("kit-verify", "-")]["status"], "PASS")
        self.assertEqual(got[("probe-out", "git-bash")]["status"], "PASS")
        self.assertEqual(got[("ok", "git-bash")]["status"], "PASS")
        self.assertEqual(got[("bad", "git-bash")]["exit"], 3)
        self.assertEqual(got[("bad", "no-git-bash")]["status"], "FAIL")
        self.assertEqual(got[("slow", "git-bash")]["status"], "TIMEOUT")
        self.assertEqual(got[("nofile", "git-bash")]["status"], "NOT RUN")
        self.assertIn("not in the kit: kit/bin/store-windows-", got[("nofile", "git-bash")]["reason"])
        self.assertIn("opt-in", got[("optin", "git-bash")]["reason"])
        self.assertIn("quick", got[("long", "git-bash")]["reason"])
        # Ctrl-C (SIGINT here) ends the running step's tree; the rest is NOT RUN; the zip is made
        by_id = {x["id"]: x for x in TEST_STEPS["steps"]}
        stop = {"steps": [dict(by_id["slow"], timeout_s=60), dict(by_id["ok"])]}
        with open(steps, "w") as f:
            json.dump(stop, f)
        shutil.rmtree(os.path.join(kit, "logs-out"))
        os.unlink(pidf)
        p = subprocess.Popen([sys.executable, "-B", RUNKIT, "--kit", kit, "--steps", steps], stdout=subprocess.PIPE,
                             stderr=subprocess.STDOUT, text=True, env=env)
        deadline = time.time() + 30
        while time.time() < deadline and not (os.path.exists(pidf) and os.path.getsize(pidf)):
            time.sleep(0.2)
        time.sleep(0.5)
        p.send_signal(signal.SIGINT)
        outp, _ = p.communicate(timeout=60)
        self.assertEqual(p.returncode, 0, outp)
        self.assertIn("Stopped: the rest is NOT RUN", outp)
        zips = os.listdir(os.path.join(kit, "logs-out"))
        self.assertEqual(len(zips), 1, outp)
        with zipfile.ZipFile(os.path.join(kit, "logs-out", zips[0])) as z:
            rj = json.loads(z.read([n for n in z.namelist() if n.endswith("/run.json")][0]))
        st = {s["step"]: s for s in rj["steps"]}
        self.assertEqual(st["slow"]["status"], "STOPPED")
        self.assertEqual(st["ok"]["status"], "NOT RUN")
        self.assertTrue(rj["stopped"])
        with open(pidf) as f:
            pid2 = int(f.read().strip())
        time.sleep(0.5)
        with self.assertRaises(OSError, msg="the stopped step's grandchild still runs"):
            os.kill(pid2, 0)
        # a kit file with another time (an unpack that did not restore it) fails kit-verify; no
        # step runs then, and the facts and the check's log are still zipped
        bj = os.path.join(snap, "brand.json")
        st0 = os.stat(bj)
        os.utime(bj, (st0.st_atime, st0.st_mtime - 7))
        shutil.rmtree(os.path.join(kit, "logs-out"))
        r = subprocess.run([sys.executable, "-B", RUNKIT, "--kit", kit, "--steps", steps, "--only", "ok"],
                           capture_output=True, text=True, env=env)
        self.assertEqual(r.returncode, 1, r.stdout)
        self.assertIn("Nothing else runs: delete the kit folder (runbook step O-11), copy the zip again", r.stdout)
        zips = os.listdir(os.path.join(kit, "logs-out"))
        with zipfile.ZipFile(os.path.join(kit, "logs-out", zips[0])) as z:
            nm = z.namelist()
            rj = json.loads(z.read([n for n in nm if n.endswith("/run.json")][0]))
            vlog = z.read([n for n in nm if n.endswith("/00-kit-verify.log")][0]).decode()
        self.assertTrue(any(n.endswith("/01-facts.json") for n in nm))
        self.assertIn("TIME r/brand.json: ", vlog)
        self.assertIn("(-7 s)", vlog)
        # the log ends in its verdict, below the RUN FOLDERS count
        self.assertEqual(vlog.splitlines()[-1], "KIT-VERIFY: FAIL")
        self.assertTrue(vlog.splitlines()[-2].startswith("RUN FOLDERS: "), vlog)
        st = {(s["step"], s["variant"]): s for s in rj["steps"]}
        self.assertEqual(st[("kit-verify", "-")]["status"], "FAIL")
        self.assertEqual(st[("ok", "git-bash")]["status"], "NOT RUN")
        self.assertIn("kit-verify failed", st[("ok", "git-bash")]["reason"])
        self.assertIn("-AcceptTimes", r.stdout)
        # with --accept-times (run.cmd -AcceptTimes) a time-only difference runs the steps:
        # kit-verify is WARN with the count, the run exits 0
        shutil.rmtree(os.path.join(kit, "logs-out"))
        time.sleep(1.1)   # a run id is the second it starts in
        r = subprocess.run([sys.executable, "-B", RUNKIT, "--kit", kit, "--steps", steps, "--only", "ok", "--accept-times"],
                           env=env, capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout)
        zips = os.listdir(os.path.join(kit, "logs-out"))
        with zipfile.ZipFile(os.path.join(kit, "logs-out", zips[0])) as z:
            rj = json.loads(z.read([n for n in z.namelist() if n.endswith("/run.json")][0]))
            wlog = z.read([n for n in z.namelist() if n.endswith("/00-kit-verify.log")][0]).decode()
        st = {(s["step"], s["variant"]): s for s in rj["steps"]}
        self.assertEqual(st[("kit-verify", "-")]["status"], "WARN")
        self.assertEqual(wlog.splitlines()[-1], "KIT-VERIFY: WARN")
        self.assertIn("1 file time(s) differ", st[("kit-verify", "-")]["reason"])
        self.assertEqual(st[("ok", "git-bash")]["status"], "PASS")
        self.assertTrue(rj["accept_times"])
        # a changed kit file fails it too, --accept-times or not (only times are accepted)
        os.utime(bj, (st0.st_atime, st0.st_mtime))
        with open(bj, "a") as f:
            f.write(" ")
        for extra in ([], ["--accept-times"]):
            time.sleep(1.1)
            r = subprocess.run([sys.executable, "-B", RUNKIT, "--kit", kit, "--steps", steps, "--only", "ok"] + extra,
                               capture_output=True, text=True, env=env)
            self.assertEqual(r.returncode, 1, (extra, r.stdout, r.stderr))
            self.assertIn("Nothing else runs", r.stdout)
            self.assertNotIn("-AcceptTimes to run the steps anyway", r.stdout)
        with open(bj, "rb") as f:
            data = f.read()
        with open(bj, "wb") as f:
            f.write(data[:-1])
        os.utime(bj, (st0.st_atime, st0.st_mtime))
        self.more_runs(kit, steps, env)

    def last_run(self, kit):
        zips = sorted(os.listdir(os.path.join(kit, "logs-out")))
        with zipfile.ZipFile(os.path.join(kit, "logs-out", zips[-1])) as z:
            nm = z.namelist()
            rj = json.loads(z.read([n for n in nm if n.endswith("/run.json")][0]))
            res = z.read([n for n in nm if n.endswith("/RESULT.txt")][0]).decode()
            facts = json.loads(z.read([n for n in nm if n.endswith("/01-facts.json")][0]))
            vlog = z.read([n for n in nm if n.endswith("/00-kit-verify.log")][0]).decode()
        return {(x["step"], x["variant"]): x for x in rj["steps"]}, res, facts, vlog

    def more_runs(self, kit, steps, env):
        """The same kit again (its files as built): FX-01's temp-root check and facts, FX-23's
        one run at a time, FX-29's PASS (0 run)."""
        # a temp root inside the snapshot's work tree (an early kit's layout): kit-verify
        # fails, no step runs, exit 1; the default one (w/t beside r) passes
        bad_tmp = os.path.join(kit, "r", "w", "t")
        time.sleep(1.1)
        r = subprocess.run([sys.executable, "-B", RUNKIT, "--kit", kit, "--steps", steps, "--only", "ok", "--tmp", bad_tmp],
                           env=env, capture_output=True, text=True)
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("lies in a git work tree", r.stdout)
        st, res, facts, vlog = self.last_run(kit)
        self.assertEqual(st[("kit-verify", "-")]["status"], "FAIL")
        self.assertIn("lies in a git work tree", st[("kit-verify", "-")]["reason"])
        self.assertEqual(st[("ok", "git-bash")]["status"], "NOT RUN")
        self.assertIn("kit-verify failed: the temp root", st[("ok", "git-bash")]["reason"])
        self.assertIn("TEMP ROOT: FAIL", vlog)
        self.assertIn("KIT FILES: PASS", vlog)
        self.assertEqual(vlog.splitlines()[-1], "KIT-VERIFY: FAIL")
        shutil.rmtree(os.path.join(kit, "r", "w"))
        # PASS (0 run): a step whose summary line passed with nothing run
        zero = {"steps": [
            {"id": "zero", "title": "runs nothing", "variants": ["git-bash"], "timeout_s": 60, "mac": "pass", "serves": "t",
             "argv": ["{py}", "-c", "print('SCENARIOS: PASS (0 pass, 0 fail, 40 not run; helper x (kind native))')"]},
            {"id": "some", "title": "runs some", "variants": ["git-bash"], "timeout_s": 60, "mac": "pass", "serves": "t",
             "argv": ["{py}", "-c", "print('REPLAY: PASS (3 records: 3 pass, 0 fail, 0 skipped; helper x)')"]}]}
        with open(steps, "w") as f:
            json.dump(zero, f)
        time.sleep(1.1)
        r = subprocess.run([sys.executable, "-B", RUNKIT, "--kit", kit, "--steps", steps], env=env, capture_output=True,
                           text=True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("PASS (0 run) (exit 0", r.stdout)
        st, res, facts, vlog = self.last_run(kit)
        self.assertEqual(st[("zero", "git-bash")]["status"], "PASS")
        self.assertTrue(st[("zero", "git-bash")]["reason"].startswith("0 run: SCENARIOS: PASS (0 pass, 0 fail"))
        self.assertEqual(st[("some", "git-bash")]["reason"], "")
        self.assertRegex(res, r"(?m)^PASS \(0 run\) zero@git-bash +exit 0 after [0-9.]+ s; 0 run: SCENARIOS: PASS")
        self.assertRegex(res, r"(?m)^PASS +some@git-bash +exit 0 after [0-9.]+ s$")
        self.assertIn("TEMP ROOT: PASS", vlog)
        self.assertEqual(vlog.splitlines()[-1], "KIT-VERIFY: PASS")
        # the facts the next triage needs (the Windows-only ones are not read here)
        self.assertEqual(facts["cpu_count"], os.cpu_count())
        self.assertEqual(facts["snapshot_path_length"], len(os.path.join(kit, "r").encode()))
        self.assertRegex(facts["devices"]["kit"]["python"], r"^\d+ \d+$")
        self.assertTrue(facts["temp_root"].endswith("/w/t"), facts["temp_root"])
        # one run at a time: a second run of this kit while one holds its lock is refused (exit 4)
        # before it writes anything
        self.assertTrue(RK.take_lock(kit))
        try:
            before = sorted(os.listdir(os.path.join(kit, "logs")))
            time.sleep(1.1)
            r = subprocess.run([sys.executable, "-B", RUNKIT, "--kit", kit, "--steps", steps], env=env, capture_output=True,
                               text=True)
            self.assertEqual(r.returncode, 4, r.stdout + r.stderr)
            self.assertIn("another run of this kit is running", r.stdout)
            self.assertEqual(sorted(os.listdir(os.path.join(kit, "logs"))), before)
        finally:
            while RK.LOCKS:
                RK.LOCKS.pop().close()
        with open(os.path.join(REPO, "tests", "windows", "kit", "run.ps1")) as f:
            ps = f.read()
        self.assertIn("[System.Threading.Mutex]::new($true, 'Local\\winkit-run', [ref]$RunMutexNew)", ps)
        self.assertLess(ps.index("RunMutex"), ps.index("New-Item -ItemType Junction"))
        self.assertLess(ps.index("RunMutex"), ps.index("New-Item -ItemType Directory"))
        self.isolated_steps(kit, steps, env)

    def isolated_steps(self, kit, steps, env):
        """A step that is not opt-in runs with a home of its own in the kit (runkit's
        isolated_env), even when runkit itself was given CLAUDE_CONFIG_DIR and CLAUDE_* or
        ANTHROPIC_* names: its $HOME write lands in <kit>/w/iso/home, none of those names
        reaches it, and its claude call hits the stub; --mask-profile masks a folder as <PROFILE>."""
        before = ISO.settings_state()
        mark = "winkit-iso-{}-{}".format(os.getpid(), os.urandom(3).hex())
        cfg = os.path.join(self.d, "config-dir-given-to-runkit")
        os.makedirs(cfg)
        script = ('printf x > "$HOME/{0}"; if [ -n "$CLAUDE_CONFIG_DIR" ]; then printf x > "$CLAUDE_CONFIG_DIR/{0}"; fi; '
                  'claude -p hi >/dev/null 2>&1; echo "claude=$?"; echo "names=$(env | grep -c -E \'^(CLAUDE|ANTHROPIC)\')"; '
                  'echo "home=$HOME"; echo "masked=$WK_MASKED/x"').format(mark)
        with open(steps, "w") as f:
            json.dump({"steps": [{"id": "iso", "title": "writes its home", "variants": ["git-bash"], "timeout_s": 60,
                                  "mac": "pass", "serves": "t", "argv": ["/bin/sh", "-c", script]}]}, f)
        masked = os.path.join(self.d, "masked-profile")
        leaky = dict(env, CLAUDE_CONFIG_DIR=cfg, ANTHROPIC_API_KEY="x", CLAUDE_CODE_ENTRYPOINT="cli", CLAUDECODE="1",
                     WK_MASKED=masked)
        time.sleep(1.1)
        r = subprocess.run([sys.executable, "-B", RUNKIT, "--kit", kit, "--steps", steps, "--mask-profile", masked], env=leaky,
                           capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        st, _res, facts, _vlog = self.last_run(kit)
        self.assertEqual(st[("iso", "git-bash")]["status"], "PASS")
        zips = sorted(os.listdir(os.path.join(kit, "logs-out")))
        with zipfile.ZipFile(os.path.join(kit, "logs-out", zips[-1])) as z:
            log = z.read([n for n in z.namelist() if n.endswith("-iso-git-bash.log")][0]).decode()
        self.assertIn("claude=1", log)
        self.assertIn("names=0", log)
        self.assertIn("masked=<PROFILE>/x", log)
        self.assertRegex(log, r"(?m)^home=.*/w/iso/home$")
        self.assertTrue(os.path.isfile(os.path.join(kit, "w", "iso", "home", mark)))
        self.assertFalse(os.path.exists(os.path.join(cfg, mark)), "the step reached the CLAUDE_CONFIG_DIR runkit was given")
        for h in ISO.REAL_HOMES:
            self.assertFalse(os.path.exists(os.path.join(h, mark)), "the step wrote into the real home " + h)
        with open(os.path.join(kit, "w", "iso", "stub-bin", "claude-called")) as f:
            self.assertEqual(f.read(), "claude -p hi\n")
        self.assertTrue(any("stub claude first on PATH" in n for n in facts["notes"]), facts["notes"])
        self.assertEqual(ISO.settings_state(), before, "a real home's .claude/settings.json changed")

    def test_record_lens_and_judge(self):
        """record_lens gives the recorded repo length and which records had their temp folder in
        the repo; judge_replay counts a replay log's FAIL lines of those apart from the others."""
        for n, (rl, inrepo) in enumerate(((54, True), (54, False), (60, False)), 2):
            os.makedirs(os.path.join(self.records, "records", "00{}-AT-Y".format(n)))
            with open(os.path.join(self.records, "records", "00{}-AT-Y".format(n), "001-1.json"), "w") as f:
                json.dump({"id": "AT-Y-{}#1/1/1".format(n), "lens": {"REPO": rl}, "flags": {"tmp_in_repo": inrepo}}, f)
        repo_len, flags = WK.record_lens(self.records)
        self.assertEqual(repo_len, 54)
        self.assertEqual(sorted(r for r, x in flags.items() if x), ["AT-Y-2#1/1/1"])
        log = os.path.join(self.d, "replay.log")
        with open(log, "w") as f:
            f.write("FAIL AT-Y-2#1/1/1: post x: 1 vs 2\nFAIL AT-Y-3#1/1/1: exit 0 vs 1\nREPLAY: FAIL (3 records)\n")
        self.assertEqual(WK.judge_replay(log, flags), (1, ["AT-Y-3#1/1/1"], "REPLAY: FAIL (3 records)"))
        code, out = self.build()
        self.assertEqual(code, 0, out)
        with open(os.path.join(self.d, "out", "winkit", "r", "KIT.json")) as f:
            self.assertEqual(json.load(f)["records_repo_length"], 54)

    def test_refuses_windows_paths(self):
        os.makedirs(os.path.join(self.records, "records", "002-AT-X:02"))
        with open(os.path.join(self.records, "records", "002-AT-X:02", "1-1.json"), "w") as f:
            f.write("{}\n")
        with self.assertRaises(SystemExit) as cm:
            self.build()
        self.assertEqual(cm.exception.code, 2)

    def test_refuses_case_twins(self):
        for n in ("003-ab", "003-AB"):
            os.makedirs(os.path.join(self.records, "records", "x", n), exist_ok=True)
        if len(os.listdir(os.path.join(self.records, "records", "x"))) < 2:
            self.skipTest("this file system is case-insensitive")
        with self.assertRaises(SystemExit):
            self.build()

    def test_refuses_out_in_repo_and_bad_bin(self):
        with self.assertRaises(SystemExit):
            WK.out_dir(os.path.join(REPO, "tests", "winkit-out"), REPO)
        b = os.path.join(self.d, "helper.exe")
        with open(b, "wb") as f:
            f.write(b"MZ")
        with self.assertRaises(SystemExit):
            self.build("--bin", b)


@unittest.skipIf(os.name == "nt", "Windows is faked with POSIX folders")
class StepHomeRule(unittest.TestCase):
    """The home rule on the PC, the kit's half: runkit's isolated_env on Windows (faked with
    RK.WINDOWS) passes the tester's profile on as ISOLATE_REAL_PROFILE, puts APPDATA and
    LOCALAPPDATA in the stand-in home, names it in HOMEDRIVE and HOMEPATH, and drops every other
    value's part that names the profile, but PATH's. A step's isolate.py and Isolate.pm then count
    the profile a real home and refuse a path in it (a child of each twin with that env). And
    facts names the claude a step finds (the stand-in) apart from the tester's (owner_claude)."""

    def setUp(self):
        self.d = os.path.realpath(tempfile.mkdtemp(prefix="winkit-homerule-"))
        self.kit = os.path.join(self.d, "kit")
        self.prof = os.path.join(self.d, "Users", "owner")
        os.makedirs(os.path.join(self.prof, ".claude"))
        os.makedirs(os.path.join(self.kit, "r"))
        with open(os.path.join(self.prof, ".claude", "settings.json"), "w") as f:
            f.write('{"keep": true}\n')
        self.old = RK.WINDOWS

    def tearDown(self):
        RK.WINDOWS = self.old
        with open(os.path.join(self.prof, ".claude", "settings.json")) as f:
            self.assertEqual(f.read(), '{"keep": true}\n')
        shutil.rmtree(self.d)

    def test_drop_profile_parts(self):
        prof = "C:\\Users\\owner"
        self.assertIsNone(RK.drop_profile_parts("C:\\Users\\owner\\OneDrive", prof))
        self.assertIsNone(RK.drop_profile_parts("c:/users/OWNER", prof))
        self.assertEqual(RK.drop_profile_parts("C:\\Windows;C:\\Users\\owner\\Documents\\M;D:\\m", prof), "C:\\Windows;D:\\m")
        self.assertIsNone(RK.drop_profile_parts("--x=C:\\Users\\owner\\y", prof))
        self.assertEqual(RK.drop_profile_parts("C:\\Users\\owner2\\x", prof), "C:\\Users\\owner2\\x")
        self.assertEqual(RK.drop_profile_parts("plain", prof), "plain")

    def test_isolated_env_on_windows(self):
        prof = self.prof
        env = {"USERPROFILE": prof, "HOME": prof, "APPDATA": os.path.join(prof, "AppData", "Roaming"),
               "LOCALAPPDATA": os.path.join(prof, "AppData", "Local"), "OneDrive": os.path.join(prof, "OneDrive"),
               "PSModulePath": "/opt/m;" + os.path.join(prof, "Documents", "M"), "HOMEDRIVE": "C:", "HOMEPATH": "\\Users\\owner",
               "KEEP_ME": "/opt/x", "PATH": os.path.join(prof, "py") + os.pathsep + "/usr/bin",
               "TEMP": os.path.join(self.kit, "w", "t"), "CLAUDE_CODE_GIT_BASH_PATH": os.path.join(prof, "git", "bash.exe")}
        RK.WINDOWS = True
        out = RK.isolated_env(env, self.kit)
        home = os.path.join(self.kit, "w", "iso", "home")
        self.assertEqual(out["ISOLATE_REAL_PROFILE"], prof)
        self.assertEqual((out["HOME"], out["USERPROFILE"]), (home, home))
        self.assertEqual(out["APPDATA"], os.path.join(home, "AppData", "Roaming"))
        self.assertEqual(out["LOCALAPPDATA"], os.path.join(home, "AppData", "Local"))
        self.assertTrue(os.path.isdir(out["APPDATA"]) and os.path.isdir(out["LOCALAPPDATA"]))
        self.assertEqual((out["HOMEDRIVE"], out["HOMEPATH"]), ntpath.splitdrive(home))
        self.assertNotIn("OneDrive", out)
        self.assertEqual(out["PSModulePath"], "/opt/m")
        self.assertEqual(out["KEEP_ME"], "/opt/x")
        self.assertEqual(out["TEMP"], env["TEMP"])
        self.assertEqual(out["CLAUDE_CODE_GIT_BASH_PATH"], env["CLAUDE_CODE_GIT_BASH_PATH"])    # STEP_KEEP: a program's place
        self.assertIn(os.path.join(prof, "py"), out["PATH"].split(os.pathsep))                  # PATH is read, never written
        RK.WINDOWS = False
        self.assertNotIn("ISOLATE_REAL_PROFILE", RK.isolated_env(env, self.kit))                # the Mac: the password database's home

    def test_step_env_note(self):
        """facts' note on a step's env says on Windows what isolated_env did for the profile:
        the moved names, the profile passed on, the names dropped and cut (names only, never the
        profile's path), and what stays; off Windows the kit-5 sentence alone."""
        prof = self.prof
        env = {"USERPROFILE": prof, "OneDrive": os.path.join(prof, "OneDrive"), "KEEP_ME": "/opt/x",
               "PSModulePath": "/opt/m;" + os.path.join(prof, "Documents", "M"), "PATH": "/usr/bin"}
        mac = RK.step_env_note(env, self.kit)
        self.assertEqual(mac, "the steps but the opt-in ones run with HOME, USERPROFILE and XDG_CONFIG_HOME in w/iso/home, "
                              "no CLAUDE_* or ANTHROPIC_* name but CLAUDE_CODE_GIT_BASH_PATH and a stub claude first on PATH")
        RK.WINDOWS = True
        note = RK.step_env_note(env, self.kit)
        self.assertTrue(note.startswith(mac + "; APPDATA and LOCALAPPDATA in w/iso/home/AppData"), note)
        self.assertIn("passed on as ISOLATE_REAL_PROFILE; values dropped for naming it: OneDrive; values cut to their "
                      "other parts: PSModulePath; left as they are (they may name it): PATH, CLAUDE_CODE_GIT_BASH_PATH and "
                      "the temp root (TEMP, TMP, TMPDIR)", note)
        self.assertNotIn(prof, note)
        note = RK.step_env_note({"PATH": "/usr/bin"}, self.kit)
        self.assertTrue(note.endswith("runkit's USERPROFILE names no profile: none passed on as ISOLATE_REAL_PROFILE, "
                                      "no value dropped"), note)

    def test_step_twins_refuse_the_profile(self):
        """Each twin, started with the env isolated_env gives a Windows step (faked; the profile
        a temp folder), counts the profile a real home beside the stand-in and refuses a value in
        it; off Windows ISOLATE_REAL_PROFILE is read the same way."""
        RK.WINDOWS = True
        e = RK.isolated_env(dict(os.environ, USERPROFILE=self.prof), self.kit)
        RK.WINDOWS = False
        bad = os.path.join(self.prof, "x")
        py = subprocess.run([sys.executable, "-I", "-B", "-c",
                             "import json, os, sys; sys.path.insert(0, sys.argv[1]); import isolate as I; "
                             "w = os.path.join(sys.argv[2], 'w', 't'); os.makedirs(os.path.join(w, 'h'), exist_ok=True); "
                             "print(json.dumps([I.REAL_HOMES, I.in_real_home(sys.argv[3]), "
                             "I.call_problems({'HOME': os.path.join(w, 'h'), 'USERPROFILE': os.path.join(w, 'h'), 'SOME': sys.argv[3]}, [w])]))",
                             os.path.join(REPO, "tools", "lib"), self.kit, bad], env=e, capture_output=True, text=True, timeout=60)
        self.assertEqual(py.returncode, 0, py.stderr)
        homes, inhome, why = json.loads(py.stdout)
        self.assertIn(self.prof, homes)
        self.assertIn(os.path.join(self.kit, "w", "iso", "home"), homes)
        self.assertEqual(inhome, self.prof)
        self.assertTrue(any("real home" in w for w in why), why)
        pl = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-MIsolate", "-e",
                             'my ($k, $bad) = @ARGV; my $w = "$k/w/t"; mkdir "$w/h"; print "$_\\n" for @Isolate::REAL_HOMES; '
                             'print "why: $_\\n" for @{ Isolate::problems({ HOME => "$w/h", USERPROFILE => "$w/h", SOME => $bad }, [$w]) };',
                             self.kit, bad], env=e, capture_output=True, text=True, timeout=60)
        self.assertEqual(pl.returncode, 0, pl.stderr)
        self.assertIn(self.prof, pl.stdout.splitlines())
        self.assertTrue(any(ln.startswith("why: ") and "real home" in ln for ln in pl.stdout.splitlines()), pl.stdout)

    def test_facts_names_the_stand_in_and_the_owners_claude(self):
        own = os.path.join(self.d, "owner-bin")
        os.makedirs(own)
        with open(os.path.join(own, "claude"), "w") as f:
            f.write("#!/bin/sh\nexit 3\n")
        os.chmod(os.path.join(own, "claude"), 0o755)
        with open(os.path.join(self.kit, "r", "brand.json"), "w") as f:
            json.dump({"name": "nm"}, f)
        h = RK.Host(self.kit, env={"PATH": own + os.pathsep + "/usr/bin:/bin"}, tmp=os.path.join(self.kit, "w", "t"))
        f = RK.facts(h, None)
        for v in RK.VARIANTS:
            self.assertEqual(f["variants"][v]["which"]["claude"], os.path.join(self.kit, "w", "iso", "stub-bin", "claude"))
            self.assertRegex(f["variants"][v]["which_view"], r"^the step's PATH \(isolated_env")
            self.assertEqual(f["variants"][v]["owner_claude"], os.path.join(own, "claude"))
        self.assertFalse(os.path.exists(os.path.join(self.kit, "w", "iso", "stub-bin", "claude-called")),
                         "facts ran the stand-in claude")


class Import(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="winkit-import-")

    def tearDown(self):
        shutil.rmtree(self.d, ignore_errors=True)

    def zip_of(self, members):
        zp = os.path.join(self.d, "l.zip")
        with zipfile.ZipFile(zp, "w") as z:
            for n, data in members.items():
                z.writestr(n, data)
        return zp

    def test_refuses_escape(self):
        zp = self.zip_of({"logs/20261026T000000Z/run.json": "{}", "logs/../../evil.txt": "x"})
        code, out = run(["--import", zp, "--out", os.path.join(self.d, "o")])
        self.assertEqual(code, 1, out)
        self.assertIn("REFUSED member 'logs/../../evil.txt'", out)
        self.assertFalse(os.path.exists(os.path.join(self.d, "o")))

    def test_refuses_two_runs(self):
        zp = self.zip_of({"logs/20261026T000000Z/run.json": "{}", "logs/20261026T000001Z/run.json": "{}"})
        code, out = run(["--import", zp, "--out", os.path.join(self.d, "o")])
        self.assertEqual(code, 1, out)

    def test_reads_a_run(self):
        rid = "20261026T000000Z"
        runj = {"kit_format": 1, "run_id": rid, "kit_id": "0" * 16, "commit": "", "host_os": "windows", "arch": "arm64",
                "steps": [{"step": "facts", "variant": "-", "status": "PASS", "exit": 0, "seconds": 1.0, "reason": ""}]}
        zp = self.zip_of({"logs/{}/run.json".format(rid): json.dumps(runj), "logs/{}/RESULT.txt".format(rid): "x"})
        code, out = run(["--import", zp, "--out", os.path.join(self.d, "o")])
        self.assertEqual(code, 0, out)
        self.assertIn("NOT in this repo", out)
        self.assertRegex(out, r"(?m)^IMPORT: OK \(.*1 PASS; 2 file\(s\)\)$")

    def test_no_python_form(self):
        """The zip run.ps1 writes on a PC with no Python: Compress-Archive of a logs folder (5.1 may
        write \\ in member names, and folder entries), run.json and 01-facts.json with a BOM."""
        rid = "20261026T000000Z"
        runj = {"kit_format": 1, "run_id": rid, "kit_id": "0" * 16, "commit": None, "host_os": "windows", "arch": "amd64",
                "no_python": True, "steps": [
                    {"step": "kit-verify", "variant": "-", "status": "NOT RUN", "exit": None, "seconds": 0, "reason": "no Python"},
                    {"step": "replay-perl", "variant": "git-bash", "status": "NOT RUN", "exit": None, "seconds": 0,
                     "reason": "no Python 3.9 or later"}]}
        bom = b"\xef\xbb\xbf"
        zp = self.zip_of({"logs/": b"", "logs\\{}\\".format(rid): b"",
                          "logs\\{}\\run.json".format(rid): bom + json.dumps(runj).encode(),
                          "logs\\{}\\01-facts.json".format(rid): bom + b'{"windows": {}}',
                          "logs\\{}\\RESULT.txt".format(rid): bom + b"NOT RUN: no Python"})
        code, out = run(["--import", zp, "--out", os.path.join(self.d, "o")])
        self.assertEqual(code, 0, out)
        self.assertIn("(no Python: facts only)", out)
        self.assertRegex(out, r"(?m)^  NOT RUN  replay-perl@git-bash +no Python 3\.9 or later$")
        self.assertTrue(os.path.isfile(os.path.join(self.d, "o", "01-facts.json")))
        with open(os.path.join(REPO, "tests", "windows", "kit", "run.ps1")) as f:
            ps = f.read()
        for want in ("'run.json'", "'01-facts.json'", "'RESULT.txt'", "Compress-Archive -Path $StageLogs",
                     "$StageLogs = Join-Path $Stage 'logs'", "$Dir = Join-Path $StageLogs $RunId"):
            self.assertIn(want, ps)

    def test_sub_folders_and_odd_members(self):
        rid = "20261026T000000Z"
        runj = {"kit_format": 1, "run_id": rid, "kit_id": "0" * 16, "commit": "", "host_os": "windows", "arch": "arm64",
                "steps": []}
        zp = self.zip_of({"logs/{}/run.json".format(rid): json.dumps(runj), "logs/{}/probes/P-W2/a.log".format(rid): "x"})
        code, out = run(["--import", zp, "--out", os.path.join(self.d, "o")])
        self.assertEqual(code, 0, out)
        self.assertTrue(os.path.isfile(os.path.join(self.d, "o", "probes", "P-W2", "a.log")))
        for bad in ("logs/{}/probes/../x".format(rid), "logs/{}/.hidden".format(rid), "logs/{}/a b.txt".format(rid)):
            zp = self.zip_of({"logs/{}/run.json".format(rid): json.dumps(runj), bad: "x"})
            code, out = run(["--import", zp, "--out", os.path.join(self.d, "o2")])
            self.assertEqual(code, 1, (bad, out))

    @unittest.skipUnless(shutil.which("git"), "needs git")
    def test_commit_reachability(self):
        """--import says whether a branch reaches the run's commit: a commit amended away is in the
        objects and on no branch."""
        g = os.path.join(self.d, "g")
        os.makedirs(g)
        env = dict(os.environ, GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@example.invalid", GIT_COMMITTER_NAME="t",
                   GIT_COMMITTER_EMAIL="t@example.invalid", GIT_CONFIG_NOSYSTEM="1", HOME=self.d)
        def git(*a):
            return subprocess.run(["git", "-C", g] + list(a), env=env, capture_output=True, text=True, check=True).stdout.strip()
        git("init", "-q", "-b", "main")
        git("commit", "-q", "--allow-empty", "-m", "one")
        first = git("rev-parse", "HEAD")
        git("commit", "-q", "--amend", "--allow-empty", "-m", "one, amended")
        head = git("rev-parse", "HEAD")
        self.assertEqual(WK.commit_state(g, head), "on main")
        self.assertEqual(WK.commit_state(g, first), "unreachable")
        self.assertEqual(WK.commit_state(g, "0" * 40), "missing")
        self.assertEqual(WK.commit_state(g, ""), "missing")


@unittest.skipUnless(shutil.which("git"), "needs git")
class NestedCopy(unittest.TestCase):
    """A copy of the tree inside another repo's work tree, with no .git of its own (tools/check's
    BT-02 drill: tmp/rename). `git -C copy` answers for the outer repo there: its `git archive`
    from that sub-folder held no files and the build failed on an empty tar, and its HEAD and refs
    are not the copy's. The checkout itself gives the full tree; the copy is refused."""

    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="winkit-nested-")
        self.g = os.path.join(self.d, "g")
        self.env = dict(os.environ, GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@example.invalid", GIT_COMMITTER_NAME="t",
                        GIT_COMMITTER_EMAIL="t@example.invalid", GIT_CONFIG_NOSYSTEM="1", HOME=self.d)
        os.makedirs(os.path.join(self.g, "tests", "windows", "kit"))
        os.makedirs(os.path.join(self.g, "tools"))
        self.files = {"brand.json": "{}\n", ".gitignore": "/tmp/\n", "tests/windows/kit/runkit.py": "print('kit')\n",
                      "tools/windows-kit": "#!/bin/sh\n"}
        for rel, text in self.files.items():
            with open(os.path.join(self.g, *rel.split("/")), "w", encoding="utf-8") as f:
                f.write(text)
        os.chmod(os.path.join(self.g, "tools", "windows-kit"), 0o755)
        self.git("init", "-q", "-b", "main")
        self.git("add", "-A")
        self.git("commit", "-q", "--no-verify", "--no-gpg-sign", "-m", "one")
        self.head = self.git("rev-parse", "HEAD")
        # the drill's copy: the work tree under the outer repo's git-ignored tmp/, no .git
        self.copy = os.path.join(self.g, "tmp", "rename")
        shutil.copytree(self.g, self.copy, ignore=shutil.ignore_patterns(".git", "tmp"))

    def tearDown(self):
        shutil.rmtree(self.d, ignore_errors=True)

    def git(self, *a):
        return subprocess.run(["git", "-C", self.g] + list(a), env=self.env, capture_output=True, text=True,
                              check=True).stdout.strip()

    def test_checkout_archives_the_full_tree(self):
        self.assertTrue(WK.own_checkout(self.g))
        dst = os.path.join(self.d, "kit")
        os.makedirs(dst)
        self.assertEqual(WK.archive(self.g, self.head, dst), len(self.files))
        for rel, text in self.files.items():
            with open(os.path.join(dst, *rel.split("/")), encoding="utf-8") as f:
                self.assertEqual(f.read(), text, rel)
        self.assertTrue(os.stat(os.path.join(dst, "tools", "windows-kit")).st_mode & 0o100)

    def test_copy_is_not_a_checkout(self):
        # git itself reaches the outer repo from the copy: the trap
        r = subprocess.run(["git", "-C", self.copy, "rev-parse", "--show-prefix"], capture_output=True, text=True)
        self.assertEqual((r.returncode, r.stdout.strip()), (0, "tmp/rename/"))
        self.assertFalse(WK.own_checkout(self.copy))
        self.assertFalse(WK.own_checkout(os.path.join(self.d, "nowhere")))
        dst = os.path.join(self.d, "kit")
        os.makedirs(dst)
        err = io.StringIO()
        with contextlib.redirect_stderr(err), self.assertRaises(SystemExit) as cm:
            WK.archive(self.copy, self.head, dst)
        self.assertEqual(cm.exception.code, 2)
        self.assertIn("is not a git checkout of its own", err.getvalue())
        self.assertEqual(os.listdir(dst), [])

    def test_copy_build_and_dry_run_refused_before_any_output(self):
        records = tiny_records(os.path.join(self.d, "rec"))
        out = os.path.join(self.d, "out")
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            with self.assertRaises(SystemExit) as cm:
                run(["--build", "--records", records, "--out", out, "--no-types"], root=self.copy)
            self.assertEqual(cm.exception.code, 2)
            with not_ephemeral(), self.assertRaises(SystemExit) as cm:
                WK.dry_run(self.copy, records, out=os.path.join(self.d, "dry"), say=lambda s: None, no_types=True)
            self.assertEqual(cm.exception.code, 2)
        self.assertIn("is not a git checkout of its own", err.getvalue())
        self.assertFalse(os.path.exists(out))
        self.assertFalse(os.path.exists(os.path.join(self.d, "dry")))

    def test_import_does_not_ask_the_outer_repo(self):
        self.assertEqual(WK.commit_state(self.copy, self.head), "unchecked")
        self.assertEqual(WK.commit_state(self.g, self.head), "on main")


class OwnWorkFolders(unittest.TestCase):
    """Root decision D-15: every step's temp root is the kit's own w/ (w/t, and w/rt for the
    Perl suite's tmp_base "repo" cases, its BH-6 children and the replay's fixture copy), not the
    snapshot r (only the replay's tmp_in_repo records still work in r/tmp, which must lie in a
    git work tree, and remove their folders); kit-verify counts what earlier runs left there and
    removes nothing; the dry run fails a run that left a file in r/tmp outside r/tmp/golden, or
    in which anything but tmp/golden and replay-* folders appeared there."""

    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="winkit-own-")
        os.makedirs(os.path.join(self.d, "r"))
        with open(os.path.join(self.d, "r", "brand.json"), "w") as f:
            json.dump({"name": "nm"}, f)

    def tearDown(self):
        shutil.rmtree(self.d, ignore_errors=True)

    def test_repo_tmp_token(self):
        h = RK.Host(self.d, env=dict(os.environ))
        self.assertEqual(h.repo_tmp, os.path.join(self.d, "w", "rt"))
        self.assertTrue(os.path.isdir(h.repo_tmp))
        self.assertTrue(os.path.isdir(os.path.join(self.d, "w", "t")))
        for v in RK.VARIANTS:
            self.assertEqual(h.tokens[v]["repo_tmp"], os.path.join(self.d, "w", "rt"))
            self.assertEqual(h.tokens[v]["fixtures_tmp"], os.path.join(self.d, "w", "rt"))
        self.assertFalse(h.repo_tmp.startswith(h.tmp + os.sep))    # beside w/t (MSYS's /tmp mount), not in it
        self.assertIsNone(RK.temp_root_problem(h.repo_tmp))

    def test_perl_suite_gets_repo_tmp(self):
        steps, problems = RK.load_steps(os.path.join(REPO, "tests", "windows", "kit", "steps.json"))
        self.assertEqual(problems, [])
        suite = [s for s in steps if s["id"] == "perl-suite"][0]
        i = suite["argv"].index("--repo-tmp")
        self.assertEqual(suite["argv"][i + 1], "{repo_tmp}")
        for s in steps:   # no step names the snapshot's tmp/ as a work folder
            self.assertFalse(any(re.search(r"(^|[/{}])tmp/(?!golden)", w) for w in s["argv"]), s["id"])

    def test_replay_steps_get_fixtures_tmp(self):
        """D-15: every record replay of steps.json and x-steps.json writes its copy of the
        recording's fixture tree to w/rt (--fixtures-tmp {fixtures_tmp}); the rule refuses a
        replay without it and each token in the other kind of step."""
        n = 0
        for name in ("steps.json", "x-steps.json"):
            steps, problems = RK.load_steps(os.path.join(REPO, "tests", "windows", "kit", name))
            self.assertEqual(problems, [])
            for s in steps:
                if "--records" in s["argv"]:
                    n += 1
                    i = s["argv"].index("--fixtures-tmp")
                    self.assertEqual(s["argv"][i + 1], "{fixtures_tmp}", s["id"])
        self.assertEqual(n, 6)    # replay-perl, replay-native, x-slow-re01, x-slow-ve01, x-d12-keep, x-st04-alone
        rp = ["{py}", "-X", "utf8", "-B", "tools/helper-replay", "--records", "{records}"]
        self.assertRegex(RK.work_folder_problems("step r", rp)[0], r"^STEPS step r: a record replay gives --fixtures-tmp")
        self.assertEqual(RK.work_folder_problems("step r", rp + ["--fixtures-tmp", "{fixtures_tmp}"]), [])
        self.assertRegex(RK.work_folder_problems("step r", rp + ["--fixtures-tmp", "{repo_tmp}"])[1],
                         r"^STEPS step r: \{repo_tmp\} is the MSYS spelling")
        self.assertRegex(RK.work_folder_problems("step p", ["{perl}", "run.pl", "--repo-tmp", "{fixtures_tmp}"])[0],
                         r"^STEPS step p: \{fixtures_tmp\} is the C:/ form")
        self.assertEqual(RK.work_folder_problems("step p", ["{perl}", "run.pl", "--repo-tmp", "{repo_tmp}"]), [])

    def test_repo_tmp_msys_spelling(self):
        """git-bash on Windows: {repo_tmp} is cygpath -u's spelling (an MSYS program takes the
        argument as given); a cygpath with no /... answer gives the C:/ form and a note."""
        gb = os.path.join(self.d, "git")
        ub = os.path.join(gb, "usr", "bin")
        os.makedirs(ub)
        os.makedirs(os.path.join(gb, "bin"))
        for rel in (("bin", "bash.exe"), ("bin", "sh.exe"), ("usr", "bin", "perl.exe")):
            open(os.path.join(gb, *rel), "w").close()
        p = os.path.join(ub, "cygpath.exe")
        with open(p, "w") as f:
            f.write("#!/bin/sh\ncat \"$0.out\"\n")
        os.chmod(p, 0o755)
        with open(p + ".out", "w") as f:
            f.write("/c/winkit/w/rt\n")
        old = RK.WINDOWS
        try:
            RK.WINDOWS = True
            h = RK.Host(self.d, git_root=gb, real_git_root=gb, env={"PATH": "/usr/bin:/bin"})
            self.assertEqual(h.tokens["git-bash"]["repo_tmp"], "/c/winkit/w/rt")
            self.assertEqual(h.tokens["no-git-bash"]["repo_tmp"], RK.fwd(h.repo_tmp))
            # {fixtures_tmp} names the same w/rt in the C:/ form in both variants (for the kit's
            # own Python: helper-replay --fixtures-tmp), never in MSYS spelling
            for v in RK.VARIANTS:
                self.assertEqual(h.tokens[v]["fixtures_tmp"], RK.fwd(h.repo_tmp))
            with open(p + ".out", "w") as f:
                f.write("cygpath: cannot\n")
            h = RK.Host(self.d, git_root=gb, real_git_root=gb, env={"PATH": "/usr/bin:/bin"})
            self.assertEqual(h.tokens["git-bash"]["repo_tmp"], RK.fwd(h.repo_tmp))
            self.assertTrue(any(n.startswith("cygpath -u gave 'cygpath: cannot'") for n in h.notes), h.notes)
        finally:
            RK.WINDOWS = old

    def test_run_leftovers_counts_and_keeps(self):
        for rel in ("w/t/store-h-1-a/c1/x", "w/t/store-h-1-b/x", "w/rt/store-h-2-c/c3/x", "r/tmp/golden/records/x",
                    "r/tmp/replay-x/y"):
            os.makedirs(os.path.dirname(os.path.join(self.d, rel)), exist_ok=True)
            open(os.path.join(self.d, rel), "w").close()
        log = io.StringIO()
        got = RK.run_leftovers(self.d, os.path.join(self.d, "w", "t"), os.path.join(self.d, "w", "rt"), log)
        self.assertEqual(got, {"w/t": 2, "w/rt": 1, "r/tmp": 1})
        self.assertRegex(log.getvalue(), r"^RUN FOLDERS: w/t 2, w/rt 1, r/tmp 1 \(.*not removed")
        self.assertTrue(os.path.isfile(os.path.join(self.d, "w", "t", "store-h-1-a", "c1", "x")))
        log = io.StringIO()
        self.assertEqual(RK.run_leftovers(self.d, os.path.join(self.d, "none"), os.path.join(self.d, "none2"), log),
                         {"w/t": 0, "w/rt": 0, "r/tmp": 1})

    def test_dry_run_snapshot_check(self):
        os.makedirs(os.path.join(self.d, "r", "tmp", "golden", "records", "1"))
        open(os.path.join(self.d, "r", "tmp", "golden", "records", "1", "a.json"), "w").close()
        said = []
        self.assertEqual(WK.leftover_problems(self.d, "the steps", said.append), [])
        self.assertIn("nothing left in the snapshot's tmp/", said[0])
        os.makedirs(os.path.join(self.d, "r", "tmp", "store-h-1-a", "c5"))
        os.makedirs(os.path.join(self.d, "r", "tmp", "empty"))
        open(os.path.join(self.d, "r", "tmp", "store-h-1-a", "c5", "x"), "w").close()
        self.assertEqual(WK.snapshot_leftovers(self.d), ["tmp/empty/", "tmp/store-h-1-a/c5/x"])
        probs = WK.leftover_problems(self.d, "the extra run", said.append)
        self.assertEqual(len(probs), 1)
        self.assertRegex(probs[0], r"^the extra run left 2 file\(s\) or folder\(s\) in the snapshot's tmp/ .*D-15")


    def test_snapshot_watch(self):
        """D-15's watch: while the steps run only tmp/golden and a tmp_in_repo record's
        replay-<8> (or replay-p<8>) folder may appear right under the snapshot's tmp/; a fixture
        copy (fixtures-..., f...) or a Perl suite work folder (store-h-...) seen there fails,
        with the time it was first seen, even when it is gone at the end."""
        top = os.path.join(self.d, "r", "tmp")
        os.makedirs(os.path.join(top, "golden"))
        w = WK.SnapshotWatch(self.d, every=0.05)
        os.makedirs(os.path.join(top, "replay-abc_1234"))
        os.makedirs(os.path.join(top, "replay-pzzzz9999"))
        w.sample()
        said = []
        self.assertEqual(w.problems("the steps", said.append), [])
        self.assertRegex(said[0], r"held only tmp/golden and 2 tmp_in_repo record folder\(s\) \(replay-\*\) in 1 samples")
        with WK.SnapshotWatch(self.d, every=0.05) as w2:
            os.makedirs(os.path.join(top, "fixturesppppppppx1y2z3a4"))
            time.sleep(0.3)
            shutil.rmtree(os.path.join(top, "fixturesppppppppx1y2z3a4"))
            os.makedirs(os.path.join(top, "store-h-00001-abcdef"))
        probs = w2.problems("the extra run", said.append)
        self.assertEqual(len(probs), 1, probs)
        self.assertRegex(probs[0], r"^the extra run made 2 folder\(s\) or file\(s\) in the snapshot's tmp/ .*D-15.*"
                                   r"fixturesppppppppx1y2z3a4 \(first seen \d\d:\d\d:\d\dZ\), store-h-00001-abcdef")
        self.assertGreater(w2.samples, 2)
        # names helper-replay's temp_root never makes are not taken for its folders
        for n in ("replay-stage-abcdefgh", "replay-short", "golden2"):
            self.assertIsNone(WK.WATCH_OK.match(n), n)


class Times(unittest.TestCase):
    """TIMES: one source of the PC times (tests/windows/kit/times.tsv); README.txt, the O-8 Time
    cell and the runbook's Times section hold its rendered line, and --times checks any file."""

    def setUp(self):
        self.d = make_root(tempfile.mkdtemp(prefix="winkit-times-"))

    def tearDown(self):
        shutil.rmtree(self.d, ignore_errors=True)

    def test_line_renders_and_texts_hold_it(self):
        line, probs = WK.times_line(REPO)
        self.assertEqual(probs, [])
        self.assertIn("main run 101.1 min, of it replay-perl 83.9 min and perl-suite 14.1 min (so run.cmd -Quick about "
                      "87.0 min)", line)
        self.assertIn("probes run 5.3 min", line)
        code, out = run(["--times", os.path.join(REPO, "tests", "windows", "kit", "README.txt")])
        self.assertEqual(code, 0, out)
        self.assertEqual(out.splitlines()[0], line)
        self.assertRegex(out, r"(?m)^TIMES: PASS \(1 file\(s\) checked\)$")

    def test_a_new_measurement_fails_every_text(self):
        t = "tests/windows/kit/times.tsv"
        edit(self.d, t, "time\tperl-suite\t845.7", "time\tperl-suite\t900.0")
        code, out = run(["--check"], root=self.d)
        self.assertEqual(code, 1, out)
        for where in (r"tests/windows/kit/README\.txt", r"tests/windows/WINDOWS-PC-RUNBOOK\.md O-8 Time",
                      r"tests/windows/WINDOWS-PC-RUNBOOK\.md 'Times'"):
            self.assertRegex(out, r"(?m)^TIMES " + where + r": does not hold the times line")
        doc = os.path.join(self.d, "OWNER-STEPS.md")
        with open(doc, "w") as f:
            f.write("Times: about 90-120 min [E].\n")
        code, out = run(["--times", doc], root=self.d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^TIMES: FAIL \(1 file\(s\) checked\)$")

    def test_bad_source(self):
        t = "tests/windows/kit/times.tsv"
        edit(self.d, t, "{main-perl-suite}", "{perl-suite-main}")
        code, out = run(["--check"], root=self.d)
        self.assertRegex(out, r"(?m)^TIMES tests/windows/kit/times\.tsv: line names \{perl-suite-main\}")
        edit(self.d, t, "time\tmain\t6068.0", "time\tmain\t-6068.0")
        code, out = run(["--check"], root=self.d)
        self.assertRegex(out, r"(?m)^TIMES tests/windows/kit/times\.tsv: a row that is not .*: time\tmain\t-6068\.0")

    def test_wrapped_copy_counts(self):
        line, _ = WK.times_line(REPO)
        words = line.split(" ")
        wrapped = "   " + "\n   ".join(" ".join(words[i:i + 7]) for i in range(0, len(words), 7)) + "\n"
        self.assertEqual(WK.times_problems(line, "x", wrapped), [])
        self.assertEqual(len(WK.times_problems(line, "x", wrapped.replace("101.1", "103.0"))), 1)

    def test_drift_after_the_line_alone_is_updated(self):
        # the drift probe: a new main time, and only the rendered line changed in every
        # text: the O-8 cell's whole minutes and the Times table's cell still give the old figure
        t, rb, rm = "tests/windows/kit/times.tsv", "tests/windows/WINDOWS-PC-RUNBOOK.md", "tests/windows/kit/README.txt"
        old, _ = WK.times_line(self.d)
        edit(self.d, t, "time\tmain\t6068.0", "time\tmain\t6600.0")
        new, _ = WK.times_line(self.d)
        self.assertIn("main run 110.0 min", new)
        with open(os.path.join(self.d, rm), encoding="utf-8") as f:
            readme = f.read()
        wrapped = re.compile(r"\s+".join(re.escape(w) for w in old.split(" ")))
        self.assertRegex(readme, wrapped)
        with open(os.path.join(self.d, rm), "w", encoding="utf-8") as f:
            f.write(wrapped.sub(new, readme))
        with open(os.path.join(self.d, rb), encoding="utf-8") as f:
            text = f.read()
        self.assertEqual(text.count(old), 2)
        with open(os.path.join(self.d, rb), "w", encoding="utf-8") as f:
            f.write(text.replace(old, new))
        code, out = run(["--check"], root=self.d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^TIMES tests/windows/WINDOWS-PC-RUNBOOK\.md O-8 Time: does not start with "
                              r"'about 110 min' \(main in ")
        self.assertRegex(out, r"(?m)^TIMES tests/windows/WINDOWS-PC-RUNBOOK\.md 'Times': the 'Windows PC, latest run "
                              r"\[D\]' cell of row the whole run does not start with '6,600\.0 s \(110\.0 min'")
        # with those two rendered as well, it passes
        edit(self.d, rb, "| about 101 min on the Windows PC:", "| about 110 min on the Windows PC:")
        edit(self.d, rb, "| 6,068.0 s (101.1 min, the full run;", "| 6,600.0 s (110.0 min, the full run;")
        code, out = run(["--check"], root=self.d)
        self.assertEqual(code, 0, out)

    def test_a_copied_figure_fails(self):
        rb = "tests/windows/WINDOWS-PC-RUNBOOK.md"
        edit(self.d, rb, "How to read them: replay-perl is most of the main run",
             "How to read them: replay-perl is most of the main run, 83.9 of 101.1 min")
        edit(self.d, "tests/windows/kit/run.ps1", "# Written for Windows PowerShell 5.1",
             "# The main run took 6,068.0 s on the PC.\n# Written for Windows PowerShell 5.1")
        code, out = run(["--check"], root=self.d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^TIMES tests/windows/WINDOWS-PC-RUNBOOK\.md: '.*' gives 83\.9 of ")
        self.assertRegex(out, r"(?m)^TIMES tests/windows/WINDOWS-PC-RUNBOOK\.md: '.*' gives 101\.1 of ")
        self.assertRegex(out, r"(?m)^TIMES tests/windows/kit/run\.ps1: '.*' gives 6,068\.0 of ")
        # a figure that only looks like one (seconds against a minute value) is no copy
        self.assertEqual(WK.times_copy_problems(WK.times_source(REPO)[0], "x", "x-slow-ve01 6.9 s, 412 files"), [])

    def test_owner_cells_start_with_their_whole_minutes(self):
        rb = "tests/windows/WINDOWS-PC-RUNBOOK.md"
        edit(self.d, rb, "| about 5 min on the Windows PC (a probes run", "| 15-45 min (a probes run")
        edit(self.d, rb, "adds a few minutes [E]); tokens", "adds 3 min); tokens")
        code, out = run(["--check"], root=self.d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^TIMES tests/windows/WINDOWS-PC-RUNBOOK\.md O-9 Time: does not start with 'about 5 "
                              r"min' \(probes in ")
        edit(self.d, rb, "| 15-45 min (a probes run", "| about 5 min (a probes run")
        code, out = run(["--check"], root=self.d)
        self.assertRegex(out, r"(?m)^TIMES tests/windows/WINDOWS-PC-RUNBOOK\.md O-9 Time: '3 min' is a time figure "
                              r"outside the times line with no \[E\] or \[D\]")
        edit(self.d, rb, "adds 3 min); tokens", "adds 3 min [E]); tokens")
        code, out = run(["--check"], root=self.d)
        self.assertEqual(code, 0, out)

    def test_times_on_a_kit_document(self):
        line, _ = WK.times_line(REPO)
        doc = os.path.join(self.d, "OWNER-STEPS.md")
        cases = [
            # an older How-long form: an estimate tagged, the next one not
            ("Main run: about 90-120 min [E]; -Quick about 75-100 min.", "'75-100 min' is a time figure"),
            ("| replay-perl | 83.9 min | 60-90 min [E] |", "gives 83.9 of"),
            ("A run took 63 min for the replay.", "'63 min' is a time figure"),
            ("The step limit is 4 hours.", "'4 hours' is a time figure"),
        ]
        for extra, want in cases:
            with open(doc, "w", encoding="utf-8") as f:
                f.write(line + "\n\n" + extra + "\n")
            code, out = run(["--times", doc], root=self.d)
            self.assertEqual(code, 1, out)
            self.assertIn(want, out)
        with open(doc, "w", encoding="utf-8") as f:
            f.write("> " + line + "\n\nAbout 15-25 minutes [E], then leave. A main run took 81 min [D]. "
                    "The step limit is `timeout_s` 14400; poll every 270 s.\n")
        code, out = run(["--times", doc], root=self.d)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^TIMES: PASS \(1 file\(s\) checked\)$")

    def test_shell_on_a_kit_document(self):
        """Rule SHELL: the tester runs PowerShell (cmd.exe %VAR% lines fail
        there), so a kit document gives no %NAME% outside a fence marked bat or cmd (go.cmd's
        text); $env:NAME, a date format's %Y%m%d and a bat fence pass."""
        line, _ = WK.times_line(REPO)
        doc = os.path.join(self.d, "WINDOWS-AGENT-HANDOFF.md")
        for extra, want in (
                ("In cmd.exe: `%SystemRoot%\\System32\\tar.exe -xf x.zip -C C:\\`", ":3: cmd.exe's %SystemRoot% outside"),
                ("```\nif exist %A%\\x goto y\nset PRC=%ERRORLEVEL%\n```", ":5: cmd.exe's %ERRORLEVEL% outside"),
                ("```powershell\n& \"$env:SystemRoot\\System32\\tar.exe\" -xf $z\n```\nthen `%USERPROFILE%\\x`",
                 ":6: cmd.exe's %USERPROFILE% outside a bat or cmd fence: the tester runs PowerShell")):
            with open(doc, "w", encoding="utf-8") as f:
                f.write(line + "\n\n" + extra + "\n")
            code, out = run(["--times", doc], root=self.d)
            self.assertEqual(code, 1, out)
            self.assertIn("SHELL " + doc + want, out)
            self.assertIn("write $env:", out)
        with open(doc, "w", encoding="utf-8") as f:
            f.write(line + "\n\n```bat\n@echo off\nif exist %A%\\x goto y\nset PRC=%ERRORLEVEL%\n```\n\n"
                    "````cmd\n%PY% -X utf8\n````\n\n```powershell\n& \"$env:SystemRoot\\System32\\tar.exe\" -xf $z -C C:\\\n"
                    "Start-Process C:\\winkit\\run.cmd\n```\nThe run id is `%Y%m%dT%H%M%SZ`; 50% to 60% of it.\n")
        code, out = run(["--times", doc], root=self.d)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^TIMES: PASS \(1 file\(s\) checked\)$")

    def test_owner_and_table_rows_are_read(self):
        src, probs = WK.times_source(REPO)
        self.assertEqual(probs, [])
        self.assertEqual(src["owner"], [("O-8", "main", True), ("O-9", "probes", False)])
        self.assertEqual(src["column"], "Windows PC, latest run [D]")
        self.assertEqual(WK.minutes(6068.0, True), "101")
        self.assertEqual(WK.minutes(315.6, True), "5")
        t = "tests/windows/kit/times.tsv"
        edit(self.d, t, "owner\tO-9\tprobes", "owner\tO-9\tnope")
        code, out = run(["--check"], root=self.d)
        self.assertRegex(out, r"(?m)^TIMES tests/windows/kit/times\.tsv: an owner or table row names nope")


class ExtraSteps(unittest.TestCase):
    """x-steps.json, the next Windows run's extra checks, loads with the steps.json rules and holds
    what the earlier triage asks of the next run."""

    def test_extra_steps(self):
        steps, problems = RK.load_steps(os.path.join(REPO, "tests", "windows", "kit", "x-steps.json"))
        self.assertEqual(problems, [])
        by = {s["id"]: s for s in steps}
        self.assertEqual(sorted(by), ["x-cwd-abs-path", "x-d12-keep", "x-hook-gb", "x-lock-helper-killed", "x-msys-owner",
                                      "x-slow-re01", "x-slow-ve01", "x-st04-alone", "x-wfs2-keep", "x-xgen"])
        for s in steps:
            self.assertEqual(s["variants"], ["git-bash"], s["id"])
            self.assertFalse(WK.is_probe_step(s), s["id"])
        for sid, rec in (("x-slow-re01", "^HT-RE-01#[0-9]+/1/1$"), ("x-slow-ve01", "^HT-VE-01#[0-9]+/1/1$"),
                         ("x-d12-keep", "^D-12-roots-budget#[0-9]+/1/1$"), ("x-st04-alone", "^AT-ST-04[^#]*#[0-9]+/2/1$")):
            a = by[sid]["argv"]
            self.assertEqual(a[a.index("--only") + 1], rec)
            self.assertEqual(a[a.index("--jobs") + 1], "1")    # alone
        self.assertIn("--keep", by["x-d12-keep"]["argv"])
        self.assertNotIn("--keep", by["x-slow-re01"]["argv"])
        # the release's Windows cases owed a PC run, alone under Git's perl, each case a path of its own
        a = by["x-hook-gb"]["argv"]
        self.assertEqual(a[:4], ["{perl}", "tests/helper/run.pl", "--repo-tmp", "{repo_tmp}"])
        self.assertEqual(sorted(os.path.basename(c) for c in a[4:]),
                         ["GB-02-repo-mode-drive-git", "GB-03-gsd-drive-worktree", "GB-04-measure-non-ascii-xs",
                          "GB-05-gsd-windows-edit-paths", "HOOK-LAZY-02-perl-modules"])
        for c in a[4:]:
            self.assertTrue(os.path.isfile(os.path.join(REPO, c, "case.json")), c)
        # X-gen without the C8 counts (the PC has no pinned Claude Code), and the owner check by its script
        self.assertEqual(by["x-xgen"]["argv"], ["{py}", "-X", "utf8", "-B", "tools/check", "xgen", "--no-c8"])
        self.assertEqual(by["x-msys-owner"]["argv"], ["{perl}", "tests/windows/kit/msys-owner.pl"])

    def test_owner_script_on_this_perl(self):
        """The owner script prints its four lines and exits 0; off Windows its verdict is none."""
        perl = shutil.which("perl")
        if not perl:
            self.skipTest("no perl")
        r = subprocess.run([perl, os.path.join(REPO, "tests", "windows", "kit", "msys-owner.pl")],
                           capture_output=True, timeout=60)
        out = r.stdout.decode("utf-8", "replace")
        self.assertEqual(r.returncode, 0, out + r.stderr.decode("utf-8", "replace"))
        self.assertRegex(out, r"(?m)^perl: \S+ \S+; uid \d+ euid \d+$")
        self.assertRegex(out, r"(?m)^owner: kernel32\.dll: (uid \d+|not found here)$")
        self.assertRegex(out, r"(?m)^owner: this script: uid \d+$")
        self.assertRegex(out, r"(?m)^verdict: (equal|differ|none)$")
        if os.name != "nt" and not os.path.exists("C:/Windows/System32/kernel32.dll"):
            self.assertRegex(out, r"(?m)^verdict: none$")

    def test_cwd_script_on_this_perl(self):
        """The Cwd script (cwd-abs-path.pl) prints its abs_path line and, called by hand, shows
        fast_abs_path's double encoding of a file's path given as characters (the triage's
        reading); exit 0."""
        perl = shutil.which("perl")
        if not perl:
            self.skipTest("no perl")
        d = tempfile.mkdtemp(prefix="winkit-cwd-")
        try:
            r = subprocess.run([perl, os.path.join(REPO, "tests", "windows", "kit", "cwd-abs-path.pl")],
                               env=dict(os.environ, TMPDIR=d), capture_output=True, timeout=60)
            out = r.stdout.decode("utf-8", "replace")
            self.assertEqual(r.returncode, 0, out + r.stderr.decode("utf-8", "replace"))
            self.assertRegex(out, r"(?m)^abs_path: (fast|xs)$")
            self.assertRegex(out, r"(?m)^fast_abs_path\(file, characters\): double-encoded ")
            self.assertRegex(out, r"(?m)^fast_abs_path\(file, bytes\): same ")
            self.assertRegex(out, r"(?m)^abs_path\(folder, bytes\): same ")
            self.assertEqual(os.listdir(d), [])    # its folder is gone (CLEANUP)
        finally:
            shutil.rmtree(d, ignore_errors=True)


class PcRound(unittest.TestCase):
    """The port's round: the script --round makes, --unwrap, the time budget and the two tools' parts."""

    SHA = "a" * 40
    URL = "https://example.invalid/o/r/" + "a" * 40 + "/kit.zip"

    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="wk-round-")

    def tearDown(self):
        shutil.rmtree(self.d, ignore_errors=True)

    def zip(self, drop=(), routed=1, **meta):
        m = dict({"zip_files": 4, "kit_id": "0123456789abcdef", "commit": "b" * 40, "types": False, "records": {"records": 0}}, **meta)
        p = os.path.join(self.d, "k{}.zip".format(len(os.listdir(self.d))))
        members = {"KIT.json": json.dumps(m), "kit/bin/store-windows-amd64.exe": "MZ", "tests/windows/kit/p-steps.json": "{}",
                   "kit/bin/afk-compact-store.exe": "MZ store-entry-table routed={} 0123456789abcdef".format(routed),
                   "kit/bin/stub-windows-amd64.exe": "MZ"}
        with zipfile.ZipFile(p, "w") as z:
            for n, t in members.items():
                if n not in drop:
                    z.writestr("winkit/r/" + n, t)
        return p

    def made(self, *a, **k):
        out = os.path.join(self.d, "round.ps1")
        said = []
        WK.round_script(REPO, *a, out, say=said.append, **k)
        with open(out, "rb") as f:
            return f.read(), said

    def refused(self, why, *a, **k):
        err = io.StringIO()
        with contextlib.redirect_stderr(err), contextlib.redirect_stdout(err), self.assertRaises(SystemExit) as e:
            self.made(*a, **k)
        self.assertIn(why, err.getvalue() + str(e.exception))

    def test_script_holds_the_zip(self):
        z = self.zip()
        data, said = self.made(z, self.URL)
        text = data.decode("ascii")
        self.assertNotRegex(text, r"@[A-Z_0-9]+@")
        self.assertIn("$ZipSha = '{}'".format(WK.sha256(z)), text)
        self.assertIn("$ZipBytes = {}\r\n".format(os.path.getsize(z)), text)
        self.assertIn("$Url = '{}'".format(self.URL), text)
        self.assertLess(len(data), WK.ROUND_MAX)
        self.assertIn("sha256 ", said[0])

    def test_refusals(self):
        self.refused("cannot change", self.zip(), "https://example.invalid/o/r/main/kit.zip")
        self.refused("cannot change", self.zip(), self.URL.replace("https", "http"))
        self.refused("its address is public", self.zip(types=True), self.URL)
        self.refused("its address is public", self.zip(records={"records": 3}), self.URL)
        self.refused("no native helper", self.zip(drop=("kit/bin/store-windows-amd64.exe",)), self.URL)
        self.refused("want 600 to 13500", self.zip(), self.URL, budget=14000)
        self.refused("no afk-compact-store.exe", self.zip(drop=("kit/bin/afk-compact-store.exe",)), self.URL)
        self.refused("no stub-windows-amd64.exe", self.zip(drop=("kit/bin/stub-windows-amd64.exe",)), self.URL)
        self.refused("windows_routed false", self.zip(routed=0), self.URL)

    def test_check_reads_the_script(self):
        self.assertEqual(WK.round_script_problems(REPO), [])
        root = os.path.join(self.d, "root")
        kit = os.path.join(root, "tests", "windows", "kit")
        os.makedirs(kit)
        with open(os.path.join(REPO, "tests", "windows", "kit", "pc-round.ps1"), encoding="ascii") as f:
            text = f.read()
        for old, new, want in (("@ZIP_SHA256@", "x", "its values are"), ("rd /s /q \\\\?\\$Top 2>nul", "rd /s /q C:\\x 2>nul", "rd of something else"),
                               ("# What it does", "# What \u00e9 does", "ASCII")):
            self.assertIn(old, text)
            with open(os.path.join(kit, "pc-round.ps1"), "w", encoding="utf-8") as f:
                f.write(text.replace(old, new))
            self.assertRegex("\n".join(WK.round_script_problems(root)), want)

    def output(self, data, sha=None, cut=False):
        import hashlib
        b = base64.b64encode(data).decode()
        lines = ["PC-ROUND BEGIN 1 kit x", "PC-ROUND ZIP a-logs.zip {} {}".format(len(data), sha or hashlib.sha256(data).hexdigest())]
        lines += [b[i:i + 100] for i in range(0, len(b), 100)]
        lines += [] if cut else ["PC-ROUND ZIP-END", "PC-ROUND END exit 0; folder removed; 3 min"]
        p = os.path.join(self.d, "out{}.txt".format(len(os.listdir(self.d))))
        with open(p, "w", newline="") as f:
            f.write("\r\n".join(lines) + "\r\n")
        return p

    def test_unwrap(self):
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w") as z:
            z.writestr("logs/20270101T000000Z/run.json", json.dumps({"kit_format": 1, "run_id": "20270101T000000Z", "steps": [
                {"step": "p-commands", "variant": "git-bash", "status": "PASS", "exit": 0, "seconds": 1}]}))
        data, said = buf.getvalue(), []
        code, run_, out = WK.unwrap(REPO, self.output(data), os.path.join(self.d, "in"), say=said.append)
        self.assertEqual(code, 0, said)
        self.assertEqual(run_["steps"][0]["step"], "p-commands")
        self.assertIn("PC-ROUND END exit 0; folder removed; 3 min", said)
        for p, why in ((self.output(data, sha="0" * 64), "size or sha256"), (self.output(data, cut=True), "cut short")):
            said = []
            self.assertEqual(WK.unwrap(REPO, p, os.path.join(self.d, "in2"), say=said.append)[0], 1)
            self.assertIn(why, "\n".join(said))

    def streamed(self, log=b"what the step said\n", tail=()):
        """A round's output that was cut: what runkit's stream_step wrote for two steps, then tail."""
        kit = tempfile.mkdtemp(dir=self.d)
        host = type("H", (), {"env": {"USERPROFILE": "C:\\Users\\Some One", "USERNAME": "Some One"}, "mask_profile": None})()
        lp = os.path.join(kit, "02-p-commands-git-bash.log")
        with open(lp, "wb") as f:
            f.write(log)
        RK.stream_step(kit, host, "p-commands@git-bash", "PASS", 0, 12.34, "", lp)
        RK.stream_step(kit, host, "p-entry@no-git-bash", "NOT RUN", None, 0.0, "not in the kit: C:\\Users\\Some One\\x", None)
        with open(os.path.join(kit, "logs-out", "stream.txt"), "rb") as f:
            data = b"PC-ROUND BEGIN 1 kit x\r\n" + f.read() + "\r\n".join(tail).encode()
        p = os.path.join(kit, "out.txt")
        with open(p, "wb") as f:
            f.write(data)
        return p, kit

    def test_a_round_cut_short(self):
        p, d = self.streamed(b"C:\\Users\\Some One\\a.txt\n", ["PC-ROUND STEP 03-p-entry-no-git-bash.log 99 " + "0" * 64, "AAAA"])
        said = []
        self.assertEqual(WK.unwrap(REPO, p, os.path.join(d, "in"), say=said.append)[0], 1)
        self.assertIn("2 rows, 1 logs", "\n".join(said))
        with open(os.path.join(d, "in", "cut", "02-p-commands-git-bash.log")) as f:
            self.assertEqual(f.read(), "<PROFILE>\\a.txt\n")
        with open(os.path.join(d, "in", "cut", "ROWS.tsv")) as f:
            self.assertEqual(f.read().split("\n")[:2], ["p-commands@git-bash\tPASS\t0\t12.3\t",
                                                       "p-entry@no-git-bash\tNOT RUN\t\t0.0\tnot in the kit: <PROFILE>\\x"])

    def test_a_damaged_step_is_left_out(self):
        p, d = self.streamed()
        with open(p) as f:
            lines = f.read().split("\n")
        i = next(n for n, x in enumerate(lines) if x.startswith("PC-ROUND STEP "))
        lines[i + 1] = "AAAA" + lines[i + 1][4:]
        with open(p, "w") as f:
            f.write("\n".join(lines))
        said = []
        WK.unwrap(REPO, p, os.path.join(d, "in"), say=said.append)
        self.assertIn("2 rows, 0 logs", "\n".join(said))

    def test_steps(self):
        steps, problems = RK.load_steps(os.path.join(REPO, "tests", "windows", "kit", "p-steps.json"))
        self.assertEqual(problems, [])
        self.assertEqual(steps[0]["id"], "p-commands")    # the gate for reconcile and the hook comes first
        self.assertFalse([s["id"] for s in steps if "{records}" in s["argv"] or "optin:probes" in s.get("needs", [])])
        self.assertEqual([s["id"] for s in steps if "optin:session" in s.get("needs", [])], ["p-session"])
        self.assertFalse(RK.opt_in(next(s for s in steps if s["id"] == "p-session")))    # it keeps the stand-in home

    def test_the_session_step_says_that_it_starts_claude(self):
        d = os.path.join(self.d, "root")
        make_root(d)
        p = os.path.join(d, "tests", "windows", "kit", "p-steps.json")
        with open(p, encoding="utf-8") as f:
            text = f.read()
        for old, new in (('"optin:session", ', ""), ('"tools/native-pc-session"', '"tools/native-pc-entry"')):
            self.assertIn(old, text)
            with open(p, "w", encoding="utf-8") as f:
                f.write(text.replace(old, new))
            out = io.StringIO()
            self.assertEqual(WK.check(d, out), 1)
            self.assertIn("STEPS step p-session: tools/native-pc-session and needs optin:session go together", out.getvalue())

    def test_the_routed_copy(self):
        """tools/lib/pc_plugin.py: a copy with every part on, the repo's plugin as it was; half a switch ends it."""
        sys.path.insert(0, os.path.join(REPO, "tools", "lib"))
        import pc_plugin as P
        exe = os.path.join(self.d, "x.exe")
        with open(exe, "wb") as f:
            f.write(b"MZ")
        dst = os.path.join(self.d, "a b", "plug")
        P.make(REPO, exe, exe, dst)

        def text(root, *p):
            with open(os.path.join(root, *p), encoding="utf-8") as f:
                return f.read()
        sh = text(dst, "scripts", "afk-compact-store")
        self.assertRegex(sh, r"(?m)^store_windows_routed=1$")
        self.assertNotIn("@routed-", sh)
        with open(os.path.join(REPO, "src", "launcher.tmpl"), encoding="utf-8") as f:
            for block in re.findall(r"(?ms)^ *# @routed-begin\n(.*?)^ *# @routed-end$", f.read()):
                for line in block.split("\n"):    # they are there only once Windows routes
                    self.assertIn(line.split("{{")[0], sh)
        self.assertRegex(text(dst, "hooks", "lib", "platform.ts"), r"(?m)^export const WINDOWS_ROUTING: boolean = true$")
        hooks = [h for g in json.loads(text(dst, "hooks", "hooks.json"))["hooks"].values() for x in g for h in x["hooks"]]
        self.assertEqual({h["command"] for h in hooks}, {"${CLAUDE_PLUGIN_ROOT}/scripts/afk-compact-store"})
        self.assertIn(["hook", "SessionStart", "--page", "1"], [h["args"] for h in hooks])
        self.assertTrue(os.path.isfile(os.path.join(dst, "scripts", "afk-compact-store.exe")))
        self.assertTrue(os.path.isfile(os.path.join(dst, ".claude-plugin", "plugin.json")))
        self.assertIn("windows-arm64 exe store-windows-amd64.exe\n", text(dst, "scripts", "native", "MANIFEST"))
        self.assertEqual(P.turn("a=1\n", "a=0", "a=1", "x"), "a=1\n")
        for t in ("", "a=0\na=0\n", "a=0\na=1\n"):
            with self.assertRaises(ValueError):
                P.turn(t, "a=0", "a=1", "x")

    def test_the_stand_in_model(self):
        """tools/native-pc-session's server: words, a subagent call once, an error, streamed or whole."""
        import http.server, threading, urllib.error, urllib.request
        s = self.tool("native-pc-session")
        srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), s.Model)
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        self.addCleanup(srv.server_close)
        self.addCleanup(srv.shutdown)

        def ask(content, **more):
            q = dict({"model": "m", "messages": [{"role": "user", "content": content}]}, **more)
            r = urllib.request.Request("http://127.0.0.1:{}/v1/messages?beta=true".format(srv.server_address[1]), json.dumps(q).encode(),
                                       {"content-type": "application/json"})
            with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(r, timeout=20) as a:
                return a.read().decode()
        self.assertEqual(json.loads(ask("hi"))["content"], [{"type": "text", "text": "ok"}])
        tools = [{"name": "Bash"}, {"name": "Agent"}]
        use = json.loads(ask([{"type": "text", "text": "stand-in: agent"}], tools=tools))
        self.assertEqual((use["content"][0]["name"], use["stop_reason"]), ("Agent", "tool_use"))
        back = [{"type": "tool_result", "tool_use_id": "x", "content": "ok"}, {"type": "text", "text": "stand-in: agent"}]
        self.assertEqual(json.loads(ask(back, tools=tools))["stop_reason"], "end_turn")
        lines = [x for x in ask("hi", stream=True).split("\n") if x.startswith("event: ")]
        self.assertEqual((lines[0], lines[-1], len(lines)), ("event: message_start", "event: message_stop", 6))
        with self.assertRaises(urllib.error.HTTPError) as e:
            ask("stand-in: fail")
        self.assertEqual(e.exception.code, 400)

    def tool(self, name):
        ld = importlib.machinery.SourceFileLoader(name.replace("-", "_"), os.path.join(REPO, "tools", name))
        m = importlib.util.module_from_spec(importlib.util.spec_from_loader(ld.name, ld))
        ld.exec_module(m)
        return m

    def test_suite_parts(self):
        s = self.tool("native-pc-suite")
        self.assertEqual(sorted(s.spread(list(range(11)))), list(range(11)))
        self.assertEqual(s.spread(list(range(8)))[:4], [0, 4, 2, 6])
        self.assertEqual(s.msys("C:/winkit/w/rt"), "/c/winkit/w/rt")
        got = s.results("ok 1 - A\nok 2 - B # SKIP needs x\nnot ok 3 - C\n#   why\nnot ok 4 - D # TODO not run: x\n1..4\n")
        self.assertEqual([(a, b) for a, b, _ in got], [("A", "pass"), ("B", "skip"), ("C", "fail"), ("D", "not-run")])
        self.assertEqual(got[2][2], ["not ok 3 - C", "#   why"])

    def test_suite_with_a_stand_in_runner(self):
        """Mixed fails two cases, Perl alone one of them: one NATIVE, one BOTH, exit 1."""
        sh = os.path.join(self.d, "perl")
        with open(sh, "w") as f:
            f.write("#!{}\n{}".format(sys.executable, textwrap.dedent("""\
                import json, os, re, sys
                mixed, n = "mixed" in sys.argv, 0
                plugin = sys.argv[sys.argv.index("--plugin") + 1]
                with open(os.path.join(plugin, "scripts", "afk-compact-store")) as f:
                    routed = "\\nstore_windows_routed=1\\n" in f.read()
                for d in sys.argv:
                    p = os.path.join(d, "case.json")
                    if not os.path.isfile(p):
                        continue
                    n += 1
                    with open(p) as f:
                        i = json.load(f)["id"]
                    bad = os.path.exists(sys.argv[0] + ".all") or i.startswith("GB-01") and mixed or i.startswith("GB-02") or not routed
                    print("{} {} - {}".format("not ok" if bad else "ok", n, i))
                """)))
        os.chmod(sh, 0o755)
        r = subprocess.run([sys.executable, "-B", os.path.join(REPO, "tools", "native-pc-suite"), "--native", sh, "--perl", sh,
                            "--repo-tmp", self.d, "--groups", "windows"], capture_output=True, text=True)
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertRegex(r.stdout, r"(?m)^NATIVE GB-01")
        self.assertRegex(r.stdout, r"(?m)^BOTH GB-02")
        self.assertRegex(r.stdout, r"(?m)^NATIVE-SUITE: FAIL \(\d+ pass, 1 fail with the native helper alone, 1 fail in Perl too")
        # every case fails in both modes (the runner itself refuses, say): no PASS, and it stops early
        with open(sh + ".all", "w"):
            pass
        r = subprocess.run([sys.executable, "-B", os.path.join(REPO, "tools", "native-pc-suite"), "--native", sh, "--perl", sh,
                            "--repo-tmp", self.d, "--groups", "windows", "--batch", "5"], capture_output=True, text=True)
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertRegex(r.stdout, r"(?m)^NATIVE-SUITE: FAIL \(0 pass, .*; 10 of \d+ cases reached")


class DryRunParts(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="winkit-dry-parts-")

    def tearDown(self):
        shutil.rmtree(self.d, ignore_errors=True)

    def test_dry_base(self):
        """A default dry run's folder: the first of $HOME and the shared folder that is outside the
        macOS temp roots and gives a kit path no longer than the recording repo's."""
        home = os.path.realpath(self.d)
        if WK.ephemeral(home):    # the temp folder here is a macOS temp root: it never qualifies
            self.assertIsNone(WK.dry_base(REPO, 500, home=home, shared=""))
        else:
            self.assertEqual(WK.dry_base(REPO, 500, home=home, shared=""), home)
            self.assertIsNone(WK.dry_base(REPO, len(home) + 5, home=home, shared=""))
        self.assertIsNone(WK.dry_base(REPO, 500, home="/private/tmp", shared=""))
        self.assertIsNone(WK.dry_base(REPO, 500, home=os.path.join(REPO, "tmp"), shared=""))
        self.assertTrue(WK.ephemeral("/tmp/x") and WK.ephemeral("/private/var/folders/ab/T") and not WK.ephemeral("/Users/Shared"))

    def test_known_red_and_tap(self):
        red = WK.known_red(REPO)
        self.assertIsInstance(red, dict)
        log = os.path.join(self.d, "suite.log")
        with open(log, "w") as f:
            f.write("ok 1 - A\nnot ok 2 - B\n#   step 1: the known reason here\nnot ok 3 - C\n#   step 2: other\n"
                    "1..3\n# passed 1, failed 2, skipped 0\n")
        self.assertEqual(WK.judge_tap(log, {"B": r"known reason"}), (True, ["B", "C"], ["C"]))
        self.assertEqual(WK.judge_tap(log, {"B": r"known reason", "C": r"^#   step 2: other$"}), (True, ["B", "C"], []))
        self.assertEqual(WK.judge_tap(log, {"B": r"not this", "C": "other"}), (True, ["B", "C"], ["B"]))
        # a case run.pl reports as known red (its Windows mark, D-14) is not a failure
        with open(log, "w") as f:
            f.write("ok 1 - A\nnot ok 2 - D # TODO known red on windows: a known limit\n#   step 1: why\n"
                    "not ok 3 - C\n#   step 2: other\n1..3\n# passed 1, failed 1, skipped 0, known red 1\n")
        self.assertEqual(WK.judge_tap(log, {}), (True, ["C"], ["C"]))
        with open(log, "w") as f:
            f.write("ok 1 - A\n")
        self.assertEqual(WK.judge_tap(log, {})[0], False)

    def test_partial_is_named(self):
        """A dry run that left steps out says PARTIAL with their ids (A-3 wants a PASS without it);
        a step the Mac skips anyway is not counted."""
        steps, _ = RK.load_steps(os.path.join(REPO, "tests", "windows", "kit", "steps.json"))
        self.assertEqual(WK.left_out_ids(steps, None, (), False), [])
        self.assertEqual(WK.left_out_ids(steps, None, {"replay-perl", "shim-suite", "probes"}, False), ["shim-suite", "replay-perl"])
        self.assertEqual(WK.left_out_ids(steps, None, (), True), ["perl-suite"])
        self.assertEqual(WK.left_out_ids(steps, {"cases-check", "scenarios-perl"}, (), False),
                         ["shim-suite", "replay-perl", "cases-sh", "perl-suite"])
        full = WK.dry_detail(False, 0, [], False)
        self.assertNotRegex(full, r"PARTIAL|EXCUSED|no type")
        self.assertIn("PARTIAL: 2 step(s) left out by --only, --skip or --quick (shim-suite, replay-perl)",
                      WK.dry_detail(False, 0, ["shim-suite", "replay-perl"], False))
        self.assertIn("no type declarations", WK.dry_detail(False, 0, [], True))

    def test_refuses_ephemeral_out(self):
        """Only the temp-root check stops it: --no-types, and a build it reached would fail the test."""
        with no_build():
            with self.assertRaises(SystemExit) as cm:
                WK.dry_run(REPO, self.d, out="/private/tmp/winkit-dry-never-made", say=lambda s: None, no_types=True)
        self.assertEqual(cm.exception.code, 2)
        self.assertFalse(os.path.exists("/private/tmp/winkit-dry-never-made"))


V_STEPS = [
    {"id": "check", "variants": ["no-git-bash"], "argv": ["{py}", "x"], "mac": "pass"},
    {"id": "replay", "variants": ["git-bash"], "argv": ["{py}", "tools/helper-replay", "--records", "{records}"], "mac": "pass"},
    {"id": "suite", "variants": ["git-bash"], "argv": ["{perl}", "run.pl"], "mac": "known-red", "long": True},
    {"id": "native", "variants": ["no-git-bash", "git-bash"], "argv": ["x"], "mac": "skip"},
    {"id": "loose", "variants": ["git-bash"], "argv": ["x"], "mac": "run"},
]
TAP_OK = "ok 1 - A\nnot ok 2 - B\n#   step 1: the known reason\n1..2\n# passed 1, failed 1, skipped 0\n"


class DryVerdict(unittest.TestCase):
    """dry_verdict, the dry run's judgement (runbook A-3): a clean synthetic run passes, and each
    fail path the review planted away fails it."""

    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="winkit-verdict-")
        self.folder = os.path.join(self.d, "run")
        os.makedirs(self.folder)
        self.rows = [{"step": "kit-verify", "variant": "-", "status": "PASS"}, {"step": "facts", "variant": "-", "status": "PASS"},
                     {"step": "check", "variant": "no-git-bash", "status": "PASS"},
                     {"step": "replay", "variant": "git-bash", "status": "PASS"},
                     {"step": "suite", "variant": "git-bash", "status": "FAIL"},
                     {"step": "native", "variant": "no-git-bash", "status": "NOT RUN"},
                     {"step": "native", "variant": "git-bash", "status": "NOT RUN"},
                     {"step": "loose", "variant": "git-bash", "status": "FAIL"}]
        self.logs = {"02-check-no-git-bash.log": "ok\n", "03-replay-git-bash.log": "REPLAY: PASS (2 records)\n",
                     "04-suite-git-bash.log": TAP_OK}
        self.result = "winkit run x\n"
        self.zipped = {"logs/x/run.json": "{}", "logs/x/RESULT.txt": "ok"}

    def tearDown(self):
        shutil.rmtree(self.d, ignore_errors=True)

    def verdict(self, **kw):
        for n, t in self.logs.items():
            with open(os.path.join(self.folder, n), "w") as f:
                f.write(t)
        with open(os.path.join(self.folder, "RESULT.txt"), "w") as f:
            f.write(self.result)
        lz = os.path.join(self.d, "logs.zip")
        with zipfile.ZipFile(lz, "w") as z:
            for n, t in self.zipped.items():
                z.writestr(n, t)
        args = dict(skip=["native"], only=None, quick=False, path_bound=False, inrepo={}, red={"B": "known reason"},
                    private={"quentin-mac"}, after=(0, 0, ""))
        args.update(kw)
        run = {"kit_id": kw.pop("run_kit_id", "k1"), "steps": self.rows}
        args.pop("run_kit_id", None)
        return WK.dry_verdict(V_STEPS, run, self.folder, lz, "k1", **args)

    def row(self, step, variant):
        return [r for r in self.rows if r["step"] == step and r["variant"] == variant][0]

    def assertFails(self, pattern, **kw):
        fails, _ = self.verdict(**kw)
        self.assertTrue(any(re.search(pattern, f) for f in fails), fails)
        return fails

    def test_clean_run_passes(self):
        self.assertEqual(self.verdict(), ([], 0))

    def test_pass_step_failed(self):
        self.row("check", "no-git-bash")["status"] = "FAIL"
        self.assertFails(r"^step check@no-git-bash: FAIL, want PASS \(mac: pass\)$")

    def test_run_step_timed_out(self):
        self.row("loose", "git-bash")["status"] = "TIMEOUT"
        self.assertFails(r"^step loose@git-bash: TIMEOUT, want PASS or FAIL")

    def test_skip_step_ran(self):
        self.row("native", "git-bash")["status"] = "PASS"
        self.assertFails(r"^step native@git-bash: PASS, want NOT RUN")

    def test_left_out_step_ran(self):
        self.assertFails(r"^step suite@git-bash: FAIL, want NOT RUN", quick=True)
        self.assertFails(r"^step replay@git-bash: PASS, want NOT RUN", only={"check"})

    def test_kit_verify_and_kit_id(self):
        self.row("kit-verify", "-")["status"] = "WARN"
        self.assertFails(r"^kit-verify did not pass$")
        self.assertFails(r"^run\.json kit id k2 is not the built kit's k1$", run_kit_id="k2")

    def test_kit_verify_after(self):
        self.assertFails(r"^kit-verify after the steps: 3 kit file\(s\) changed by the run \(1 by time alone\)",
                         after=(3, 1, "CHANGED a\nTIME b\n"))

    def test_missing_result_row(self):
        self.rows.remove(self.row("native", "git-bash"))
        self.assertFails(r"^step native: 1 result rows, want 2$")

    def test_known_red(self):
        self.logs["04-suite-git-bash.log"] = TAP_OK.replace("the known reason", "another reason")
        self.assertFails(r"^step suite@git-bash: 1 case\(s\) failed beyond tools/check's KNOWN_RED: B$")
        self.logs["04-suite-git-bash.log"] = "not ok 1 - B\n#   step 1: the known reason\n"
        self.assertFails(r"^step suite@git-bash: the runner did not finish")
        self.logs["04-suite-git-bash.log"] = TAP_OK
        self.assertFails(r"^step suite@git-bash: 1 case\(s\) failed beyond", red={})

    def test_held_back_and_leak(self):
        self.result += "HELD BACK probes/x.log: still holds <USER> after masking; not in the zip\n"
        self.zipped["logs/x/01-facts.json"] = "home /Users/Quentin-Mac/x"
        fails = self.assertFails(r"^a log was held back: HELD BACK probes/x\.log")
        self.assertTrue(any(re.match(r"^LEAK logs/x/01-facts\.json holds a private value", f) for f in fails), fails)

    def test_leak_by_the_maskers_rule(self):
        """The dry run's LEAK lines read the zip by the masker's own rule (runkit.py zip_leaks):
        an old kit's case, a user name in a dash-joined scratch folder, is a LEAK; a private value only
        inside a longer word, which that rule leaves, is a NOTE."""
        def rule(lz):
            return RK.zip_leaks(lz, ["quentin"], ["/Users/quentin"])
        priv = {"quentin", "/Users/quentin"}
        self.zipped["logs/x/01-facts.json"] = '{"stub": "/private/tmp/claude-501/-Users-quentin-kit/s/claude"}'
        fails, _ = self.verdict(private=priv, leak_rule=rule)
        self.assertEqual([f for f in fails if f.startswith("LEAK")],
                         ["LEAK logs/x/01-facts.json holds a private value of this machine (<PROFILE>, <USER>, by the "
                          "masker's rule: runkit.py Masker)"])
        self.zipped["logs/x/01-facts.json"] = "mail quentinmail"
        said = []
        self.assertEqual(self.verdict(private=priv, leak_rule=rule, say=said.append), ([], 0))
        self.assertIn("NOTE logs/x/01-facts.json holds 1 private value(s) only inside a longer word (7 characters), "
                      "which the masker's rule leaves (runkit.py Masker)", said)

        def broken(lz):
            raise RuntimeError("runkit.py zip_leaks failed (exit 1)")
        self.assertIn("the leak check could not run: runkit.py zip_leaks failed (exit 1)", self.verdict(leak_rule=broken)[0])

    def test_replay_excused_only_when_path_bound(self):
        self.row("replay", "git-bash")["status"] = "FAIL"
        self.logs["03-replay-git-bash.log"] = "FAIL AT-Y-2#1/1/1: post x\nREPLAY: FAIL (2 records: 1 pass, 1 fail, 0 skipped)\n"
        self.assertFails(r"^step replay@git-bash: FAIL, want PASS")
        self.assertEqual(self.verdict(path_bound=True, inrepo={"AT-Y-2#1/1/1": True}), ([], 1))
        self.assertFails(r"^step replay@git-bash: 1 failure\(s\) not explained by the kit path: AT-Y-2#1/1/1$",
                         path_bound=True, inrepo={})
        self.logs["03-replay-git-bash.log"] = "FAIL AT-Y-2#1/1/1: post x\n"
        self.assertFails(r"no REPLAY line", path_bound=True, inrepo={"AT-Y-2#1/1/1": True})

    def listed(self, step, names, skipped=0):
        steps = [dict(s) for s in V_STEPS]
        for s in steps:
            if s["id"] == step:
                s["mac_fails"] = names
                if "--records" in s["argv"]:
                    s["mac_skipped"] = skipped
        return steps

    def with_steps(self, steps, **kw):
        orig = V_STEPS[:]
        V_STEPS[:] = steps
        try:
            return self.verdict(**kw)
        finally:
            V_STEPS[:] = orig

    def test_mac_fails_exact(self):
        """A replay step's mac_fails (what it fails on the Mac under the kit's own w/t) is judged
        exactly, by record key (the case's #number dropped) and each record's FAIL line by its
        regex: the listed failures pass; a failure not listed, a listed record that failed with
        another FAIL line (a new regression, a timeout), a listed record that passed, a PASS with
        a list and no REPLAY line each fail."""
        steps = self.listed("replay", {"AT-Y-2 (a)/1/1": [r"^post x$"], "AT-Y-3/2/1": [r"^post y: \$\[5\] 2 vs 0$"]})
        self.row("replay", "git-bash")["status"] = "FAIL"
        both = "FAIL AT-Y-2 (a)#7/1/1: post x\nFAIL AT-Y-3#9/2/1: post y: $[5] 2 vs 0\n"
        self.logs["03-replay-git-bash.log"] = both + "REPLAY: FAIL (5 records: 3 pass, 2 fail, 0 skipped)\n"
        self.assertEqual(self.with_steps(steps), ([], 0))
        self.logs["03-replay-git-bash.log"] = both + "FAIL AT-Y-4#10/1/1: post z\nREPLAY: FAIL (5 records: 2 pass, 3 fail, 0 skipped)\n"
        fails, _ = self.with_steps(steps)
        self.assertTrue(any(re.match(r"^step replay@git-bash: 1 failure\(s\) not in its mac_fails: AT-Y-4#10/1/1$", f)
                            for f in fails), fails)
        self.logs["03-replay-git-bash.log"] = ("FAIL AT-Y-2 (a)#7/1/1: post x\nFAIL AT-Y-3#9/2/1: exit 0 vs 1\n"
                                               "REPLAY: FAIL (5 records: 3 pass, 2 fail, 0 skipped)\n")
        fails, _ = self.with_steps(steps)
        self.assertEqual(fails, ["step replay@git-bash: 1 record(s) of its mac_fails failed otherwise than its regexes: "
                                 "AT-Y-3#9/2/1 (line 1: exit 0 vs 1)"])
        self.logs["03-replay-git-bash.log"] = "FAIL AT-Y-2 (a)#7/1/1: post x\nREPLAY: FAIL (5 records: 4 pass, 1 fail, 0 skipped)\n"
        fails, _ = self.with_steps(steps)
        self.assertTrue(any(re.match(r"^step replay@git-bash: 1 record\(s\) of its mac_fails did not fail .*: AT-Y-3/2/1$", f)
                            for f in fails), fails)
        self.row("replay", "git-bash")["status"] = "PASS"
        self.logs["03-replay-git-bash.log"] = "REPLAY: PASS (5 records: 5 pass, 0 fail, 0 skipped)\n"
        fails, _ = self.with_steps(steps)
        self.assertTrue(any("2 record(s) of its mac_fails did not fail" in f for f in fails), fails)
        self.logs["03-replay-git-bash.log"] = ""
        fails, _ = self.with_steps(steps)
        self.assertTrue(any(f == "step replay@git-bash: no REPLAY line" for f in fails), fails)
        self.row("replay", "git-bash")["status"] = "TIMEOUT"
        fails, _ = self.with_steps(steps)
        self.assertTrue(any(re.match(r"^step replay@git-bash: TIMEOUT, want PASS or FAIL", f) for f in fails), fails)

    def test_replay_counts(self):
        """A replay's own counts: its REPLAY line's fail count must be its number of FAIL lines,
        and a WARN line of pid-1 records not run (a REPLAY: FAIL with no FAIL line of its own)
        fails the step, with a mac_fails list and when its in-repo failures would be excused."""
        steps = self.listed("replay", {"AT-Y-2 (a)/1/1": [r"^post x$"]})
        self.row("replay", "git-bash")["status"] = "FAIL"
        one = "FAIL AT-Y-2 (a)#7/1/1: post x\n"
        self.logs["03-replay-git-bash.log"] = one + "REPLAY: FAIL (5 records: 3 pass, 2 fail, 0 skipped)\n"
        fails, _ = self.with_steps(steps)
        self.assertEqual(fails, ["step replay@git-bash: its REPLAY line counts 2 failure(s), its log has 1 FAIL line(s)"])
        warn = "WARN: 3 records that read pid 1 did not run: no stand-in for pid 1 (x). That is a replay tool failure, so this run fails\n"
        self.logs["03-replay-git-bash.log"] = one + warn + "REPLAY: FAIL (5 records: 1 pass, 1 fail, 0 skipped)\n"
        fails, _ = self.with_steps(steps)
        self.assertEqual(len(fails), 1, fails)
        self.assertRegex(fails[0], r"^step replay@git-bash: WARN: 3 records that read pid 1 did not run")
        self.logs["03-replay-git-bash.log"] = one + warn + "REPLAY: FAIL (5 records: 1 pass, 1 fail, 0 skipped)\n"
        fails, excused = self.verdict(path_bound=True, inrepo={"AT-Y-2 (a)#7/1/1": True})
        self.assertTrue(any(re.match(r"^step replay@git-bash: WARN: 3 records that read pid 1", f) for f in fails), fails)
        self.assertEqual(excused, 0)

    def test_mac_fails_whole_block(self):
        """Review of an earlier fix: a listed record is pinned by every line its failure prints
        (helper-replay -v prints every difference), not by its first: one more difference under
        a listed record, a line fewer, or a continuation line that differs fails the dry run; -v's
        time line is set aside, and a TIMING or SKIP line's continuation belongs to no FAIL. The
        REPLAY line's N/A count must be 0 and its skipped count mac_skipped, so a record that moves
        from pass to N/A or skipped shows."""
        rx = [r"^post \$DISP: missing$", r"^post \$DISP/a: missing$"]
        steps = self.listed("replay", {"AT-Y-2 (a)/1/1": rx, "AT-Y-3/2/1": [r"^post y$"]}, skipped=4)
        self.row("replay", "git-bash")["status"] = "FAIL"
        a = "FAIL AT-Y-2 (a)#7/1/1: post $DISP: missing\n     post $DISP/a: missing\n     (replayed in 812 ms; recorded 95 ms)\n"
        b = "FAIL AT-Y-3#9/2/1: post y\n     (replayed in 3 ms; recorded None ms)\n"
        t = "TIMING AT-Y-5#11/1/1: post z\n     (the budget ran out)\nSKIP AT-Y-6#12/1/1: macOS only\n"
        tail = "REPLAY: FAIL (9 records: 3 pass, 2 fail, 4 skipped; helper x)\n"
        self.logs["03-replay-git-bash.log"] = a + b + t + tail
        self.assertEqual(self.with_steps(steps), ([], 0))
        self.logs["03-replay-git-bash.log"] = a + b + "     post \"$WATCH/x\": content: 4 items vs 6\n" + tail
        fails, _ = self.with_steps(steps)
        self.assertEqual(fails, ["step replay@git-bash: 1 record(s) of its mac_fails failed otherwise than its regexes: "
                                 "AT-Y-3#9/2/1 (2 line(s), want 1: post \"$WATCH/x\": content: 4 items vs 6)"])
        self.logs["03-replay-git-bash.log"] = a.replace("     post $DISP/a: missing\n", "") + b + tail
        fails, _ = self.with_steps(steps)
        self.assertEqual(fails, ["step replay@git-bash: 1 record(s) of its mac_fails failed otherwise than its regexes: "
                                 "AT-Y-2 (a)#7/1/1 (1 line(s), want 2)"])
        self.logs["03-replay-git-bash.log"] = a.replace("$DISP/a", "$DISP/b") + b + tail
        fails, _ = self.with_steps(steps)
        self.assertEqual(fails, ["step replay@git-bash: 1 record(s) of its mac_fails failed otherwise than its regexes: "
                                 "AT-Y-2 (a)#7/1/1 (line 2: post $DISP/b: missing)"])
        self.logs["03-replay-git-bash.log"] = a + b + "REPLAY: FAIL (9 records: 2 pass, 2 fail, 1 not applicable here (N/A lines), " \
                                                      "4 skipped; helper x)\n"
        fails, _ = self.with_steps(steps)
        self.assertEqual(fails, ["step replay@git-bash: 1 record(s) not applicable here (N/A), want none on the Mac"])
        self.logs["03-replay-git-bash.log"] = a + b + "REPLAY: FAIL (9 records: 2 pass, 2 fail, 5 skipped; helper x)\n"
        fails, _ = self.with_steps(steps)
        self.assertEqual(fails, ["step replay@git-bash: 5 record(s) skipped, want 4 (steps.json's mac_skipped)"])
        self.logs["03-replay-git-bash.log"] = a + b + "REPLAY: FAIL (9 records: 2 pass, 2 fail, 1 timing-dependent (TIMING " \
                                                      "lines), 4 skipped; helper x)\n"
        self.assertEqual(self.with_steps(steps), ([], 0))

    def test_mac_fails_known_red(self):
        """A known-red step's mac_fails names cases, each with a regex of a line of its first
        failing step (as KNOWN_RED): listed and matching, they pass the verdict; listed and
        failing for another reason, or listed and passing, they fail it."""
        steps = self.listed("suite", {"B": r"another reason"})
        self.logs["04-suite-git-bash.log"] = TAP_OK.replace("the known reason", "another reason")
        self.assertEqual(self.with_steps(steps), ([], 0))
        self.assertEqual(self.with_steps(steps, red={}), ([], 0))
        self.logs["04-suite-git-bash.log"] = TAP_OK.replace("the known reason", "a third reason")
        fails, _ = self.with_steps(steps)
        self.assertEqual(fails, ["step suite@git-bash: 1 case(s) failed beyond tools/check's KNOWN_RED and its mac_fails: B"])
        self.logs["04-suite-git-bash.log"] = "ok 1 - A\nok 2 - B\n1..2\n# passed 2, failed 0, skipped 0\n"
        self.row("suite", "git-bash")["status"] = "PASS"
        fails, _ = self.with_steps(steps)
        self.assertTrue(any(re.match(r"^step suite@git-bash: 1 case\(s\) of its mac_fails did not fail .*: B$", f)
                            for f in fails), fails)

    def test_mac_fails_names_one_record(self):
        """Each listed key of a replay step names exactly one record of the records."""
        steps = self.listed("replay", {"AT-Y-2 (a)/1/1": "x", "AT-Y-5/1/1": "x", "AT-Y-6/1/1": "x"})
        ids = {"AT-Y-2 (a)#7/1/1": False, "AT-Y-6#3/1/1": False, "AT-Y-6#4/1/1": False}
        probs = WK.mac_fails_problems(steps, ids)
        self.assertEqual(probs, ["step replay: mac_fails names 'AT-Y-5/1/1', which is 0 record(s) of these records, want 1",
                                 "step replay: mac_fails names 'AT-Y-6/1/1', which is 2 record(s) of these records, want 1"])
        self.assertEqual(WK.record_key("AT-Y-2 (a, b/c)#17/3/1"), "AT-Y-2 (a, b/c)/3/1")
        self.assertEqual(WK.record_key("AT-Y-2#17/3/1p"), "AT-Y-2/3/1p")

    def test_mac_fails_shape(self):
        """runkit's load_steps takes mac_fails only as an object of names on a replay step whose
        mac is pass (records as <case>/<call>/<n>, no #number; each a non-empty list of regexes
        that compile, with a whole mac_skipped beside them) or a known-red step (each a regex)."""
        base = {"id": "r", "title": "t", "variants": ["git-bash"], "argv": ["{py}", "tools/helper-replay", "--records", "{records}"],
                "timeout_s": 60, "mac": "pass", "serves": "s"}
        ms = {"mac_skipped": 0}
        cases = [({"mac_fails": {"A/1/1": ["^x$", "^y$"]}, **ms}, None), ({"mac_fails": "A/1/1", **ms}, "not an object"),
                 ({"mac_fails": ["A/1/1"], **ms}, "not an object"), ({"mac_fails": {"A/1/1": [""]}, **ms}, "not an object"),
                 ({"mac_fails": {"A/1/1": ["("]}, **ms}, "not an object"), ({"mac_fails": {"A/1/1": [3]}, **ms}, "not an object"),
                 ({"mac_fails": {"A/1/1": "^x$"}, **ms}, "not an object"), ({"mac_fails": {"A/1/1": []}, **ms}, "not an object"),
                 ({"mac_fails": {"A#3/1/1": ["x"]}, **ms}, "<case>/<call>/<n>"),
                 ({"mac_fails": {"A": ["x"]}, **ms}, "<case>/<call>/<n>"),
                 ({"mac_fails": {"A/1/1": ["x"]}, "mac": "run", **ms}, "is for a replay step"),
                 ({"mac_fails": {"A/1/1": ["x"]}}, "mac_skipped None"), ({"mac_fails": {"A/1/1": ["x"]}, "mac_skipped": -1}, "mac_skipped -1"),
                 ({"mac_fails": {"A/1/1": ["x"]}, "mac_skipped": True}, "mac_skipped True"), (ms, "mac_skipped is for"),
                 ({"mac_fails": {"B": "x"}, "mac": "known-red", "argv": ["{perl}", "run.pl"]}, None),
                 ({"mac_fails": {"B": ["x"]}, "mac": "known-red", "argv": ["{perl}", "run.pl"]}, "not an object")]
        for extra, want in cases:
            p = os.path.join(self.d, "steps.json")
            with open(p, "w") as f:
                json.dump({"steps": [dict(base, **extra)]}, f)
            _, probs = RK.load_steps(p)
            probs = [x for x in probs if "mac_fails" in x or "mac_skipped" in x]
            if want is None:
                self.assertEqual(probs, [], extra)
            else:
                self.assertTrue(probs and want in probs[0], (extra, probs))

    def test_line(self):
        """The last line: PARTIAL and EXCUSED are named in a PASS; a FAIL counts its problems."""
        self.assertEqual(WK.dry_line(["x", "y"], True, 3, ["a"], True), "DRY-RUN: FAIL (2 problem(s))")
        line = WK.dry_line([], True, 3, ["perl-suite"], False)
        self.assertRegex(line, r"^DRY-RUN: PASS \(.*3 replay failure\(s\) .* EXCUSED.*; PARTIAL: 1 step\(s\) .*\(perl-suite\)\)$")
        self.assertEqual(WK.dry_line([], False, 0, [], False),
                         "DRY-RUN: PASS (kit built, unpacked with tar, run, logs read back, nothing private in them)")
        self.assertRegex(WK.dry_line([], False, 0, [], False, 9),
                         r"^DRY-RUN: PASS \(.*; the steps ran under the kit's w/t and failed exactly the 9 expected failure\(s\) "
                         r"of steps\.json's mac_fails\)$")


class KeptAndEvents(unittest.TestCase):
    """A PC run's report once never came back, so the kit itself brings the kept folders'
    listings (kept/) and the System log's power, clock and boot events (events.txt) in the zip
    (runkit.py write_kept, system_events): names, sizes and times of folders in the kit folder
    alone, the files a step's kept_quote names quoted, and the event read read-only."""

    def setUp(self):
        self.d = os.path.realpath(tempfile.mkdtemp(prefix="winkit-kept-"))
        self.addCleanup(shutil.rmtree, self.d, True)
        self.kit = os.path.join(self.d, "winkit")
        self.tmp = os.path.join(self.kit, "w", "t")
        self.logs = os.path.join(self.kit, "logs", "20261112T000000Z")
        os.makedirs(self.logs)
        k = os.path.join(self.tmp, "replay-abcd1234")
        for rel, data in (("c131/bin/git", b"#!/bin/sh\necho stub\n"),
                          ("c131/home/.claude/handoffs/.watch/S1/last-stop", b"2026-10-21T14:05:12.000+03:00\n"),
                          ("c131/home/.claude/handoffs/.watch/S1.classic.jsonl", b"\x00\x01binary"),
                          ("c131/other.txt", b"not quoted\n")):
            p = os.path.join(k, *rel.split("/"))
            os.makedirs(os.path.dirname(p), exist_ok=True)
            with open(p, "wb") as f:
                f.write(data)
        os.symlink(self.d, os.path.join(k, "c131", "up"))    # a link out of the kit: listed, not followed
        self.kept = k
        self.outside = os.path.join(self.d, "elsewhere")
        os.makedirs(self.outside)
        with open(os.path.join(self.outside, "secret.txt"), "w") as f:
            f.write("never read\n")

    def log(self, text, name="05-x-d12-keep-git-bash.log"):
        lp = os.path.join(self.logs, name)
        with open(lp, "w", encoding="utf-8") as f:
            f.write(text)
        return lp

    def test_kept_paths_both_forms(self):
        lp = self.log("# step x\n# kept /a/b\nnoise # kept /x\n# kept: /tmp/s-1/c89 /c/winkit/w/rt/s/c170 /tmp/s-1/stage\n"
                      "# kept /a/b\n")
        self.assertEqual(RK.kept_paths(lp), [("/a/b", "runner"), ("/tmp/s-1/c89", "run.pl"),
                                             ("/c/winkit/w/rt/s/c170", "run.pl"), ("/tmp/s-1/stage", "run.pl")])

    def test_kept_paths_keep_run_and_notes(self):
        # run.pl --keep names its work dirs on `# work dirs kept:`; its `# kept work dirs: <n> test-stage
        # markers removed` note names no path, and neither does any other word that is not absolute
        lp = self.log("# work dirs kept: /tmp/store-h-1-a /c/winkit/w/rt/store-h-1-b\n"
                      "# kept work dirs: 2 test-stage markers removed\n"
                      "# kept: /tmp/s-1/c2 stray C:/w/rt/s/c3\n# kept C:\\winkit\\w\\t\\replay 1\n# kept later\n")
        self.assertEqual(RK.kept_paths(lp), [("/tmp/store-h-1-a", "run.pl"), ("/c/winkit/w/rt/store-h-1-b", "run.pl"),
                                             ("/tmp/s-1/c2", "run.pl"), ("C:/w/rt/s/c3", "run.pl"),
                                             ("C:\\winkit\\w\\t\\replay 1", "runner")])

    def test_kept_host_path_msys_on_windows(self):
        with mock.patch.object(RK, "WINDOWS", True):
            self.assertEqual(RK.kept_host_path("/tmp/store-h-1/c89", "C:/winkit/w/t"),
                             os.path.join("C:/winkit/w/t", "store-h-1", "c89"))
            self.assertEqual(RK.kept_host_path("/c/winkit/w/rt/x", "C:/winkit/w/t"), "C:/winkit/w/rt/x")
            self.assertIsNone(RK.kept_host_path("/usr/bin", "C:/winkit/w/t"))
            self.assertEqual(RK.kept_host_path("C:\\winkit\\w\\t\\replay-1", "C:/winkit/w/t"), "C:\\winkit\\w\\t\\replay-1")
        self.assertEqual(RK.kept_host_path("/tmp/x", "/k/w/t"), "/tmp/x")    # off Windows a path is the host's

    def test_listing_and_quotes(self):
        lp = self.log("# kept {}\n# kept {}\n# kept {}\n# kept {}\n".format(
            self.kept, os.path.join(self.kept, "c131"), self.outside, os.path.join(self.tmp, "gone")))
        quote = ["(^|/)bin/git$", "(^|/)\\.watch/"]
        rel = RK.write_kept(self.logs, lp, self.kit, self.tmp, quote)
        self.assertEqual(rel, "kept/05-x-d12-keep-git-bash.txt")
        with open(os.path.join(self.logs, *rel.split("/")), encoding="utf-8") as f:
            text = f.read()
        self.assertRegex(text, r"(?m)^== kept .*replay-abcd1234 \(runner\): 12 entries$")
        self.assertRegex(text, r"(?m)^f 20 \d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{6}Z c131/bin/git$")
        self.assertRegex(text, r"(?m)^d - \S+ c131/home/\.claude/handoffs/\.watch$")
        self.assertRegex(text, r"(?m)^l \d+ \S+ c131/up -> " + re.escape(self.d) + "$")
        self.assertRegex(text, r"(?m)^== quote c131/bin/git \(20 bytes\)\n#!/bin/sh\necho stub\n== end quote c131/bin/git$")
        self.assertRegex(text, r"(?m)^== quote c131/home/\.claude/handoffs/\.watch/S1/last-stop \(30 bytes\)\n"
                               r"2026-10-21T14:05:12\.000\+03:00\n== end quote ")
        self.assertRegex(text, r"(?m)^== quote c131/home/\.claude/handoffs/\.watch/S1\.classic\.jsonl: binary, 8 bytes, sha256 [0-9a-f]{64}$")
        self.assertNotIn("== quote c131/other.txt", text)
        self.assertRegex(text, r"(?m)^== kept .*/c131 \(runner\): inside a folder listed above$")
        self.assertRegex(text, r"(?m)^== kept .*/elsewhere \(runner\): not listed, outside the kit folder$")
        self.assertRegex(text, r"(?m)^== kept .*/gone \(runner\): not listed, no such folder now$")
        self.assertNotIn("secret", text)          # nothing outside the kit folder is listed or read
        self.assertNotIn("never read", text)

    def test_child_named_before_parent(self):
        # a perl-suite log named c89/rn09/... (line 125) before c89 (474): the
        # parent alone is listed, once, and the sub-folders named first point below to it
        c = os.path.join(self.kept, "c131")
        lp = self.log("# kept: {} {}\n# kept: {} {}\n".format(
            os.path.join(c, "home"), os.path.join(c, "bin"), self.kept, c))
        text = RK.kept_listing(lp, self.kit, self.tmp, [])
        self.assertEqual(len(re.findall(r"(?m)^f 20 \S+ c131/bin/git$", text)), 1)
        self.assertEqual(re.findall(r"(?m)^== kept (\S+) \(run\.pl\): (.+)$", text),
                         [(os.path.join(c, "home"), "inside a folder listed below"),
                          (os.path.join(c, "bin"), "inside a folder listed below"),
                          (self.kept, "12 entries"), (c, "inside a folder listed above")])
        RK.write_kept(self.logs, lp, self.kit, self.tmp, [])
        host = mock.Mock(env={}, mask_profile=None)
        run = {"run_id": "20261112T000000Z", "host_os": "darwin", "arch": "arm64", "dry_run": True,
               "steps": [{"step": "x-d12-keep", "variant": "git-bash", "status": "FAIL", "exit": 1, "seconds": 3.1, "reason": ""}]}
        with contextlib.redirect_stdout(io.StringIO()):
            RK.finish(self.kit, self.logs, run, {"kit_id": "k" * 16, "name": "kit"}, host, say=lambda s: None)
        with open(os.path.join(self.logs, "RESULT.txt"), encoding="utf-8") as f:
            self.assertIn("\nKEPT kept/05-x-d12-keep-git-bash.txt: 1 folder(s) listed\n", f.read())

    def test_cap_and_no_kept_line(self):
        self.assertIsNone(RK.write_kept(self.logs, self.log("# step x\nPASS\n", "02-a-git-bash.log"), self.kit, self.tmp, []))
        self.assertFalse(os.path.exists(os.path.join(self.logs, "kept")))
        with mock.patch.object(RK, "KEPT_MAX_ENTRIES", 3), mock.patch.object(RK, "KEPT_QUOTE_FILES", 1):
            text = RK.kept_listing(self.log("# kept {}\n".format(self.kept)), self.kit, self.tmp, ["."])
            capped = RK.kept_listing(self.log("# kept {}\n".format(self.kept)), self.kit, self.tmp, ["(^|/)bin/git$"])
        self.assertRegex(text, r"(?m)^== kept .*: 3 entries, 9 more not listed$")
        self.assertEqual(len(re.findall(r"(?m)^== quote ", text)), 1)
        self.assertRegex(text, r"(?m)^== 3 more files match kept_quote, not quoted$")
        # a file kept_quote names is quoted though the cap left it out of the listing
        self.assertNotRegex(capped, r"(?m)^f .* c131/bin/git$")
        self.assertEqual(re.findall(r"(?m)^== quote (\S+)", capped), ["c131/bin/git"])

    def test_git_folder_top_level_only(self):
        g = os.path.join(self.kept, "c131", "repo", ".git")
        for rel in ("HEAD", "objects/ab/cdef", "refs/heads/main"):
            p = os.path.join(g, *rel.split("/"))
            os.makedirs(os.path.dirname(p), exist_ok=True)
            with open(p, "w") as f:
                f.write("x\n")
        text = RK.kept_listing(self.log("# kept {}\n".format(self.kept)), self.kit, self.tmp, [])
        self.assertRegex(text, r"(?m)^f 2 \S+ c131/repo/\.git/HEAD$")
        self.assertRegex(text, r"(?m)^d - \S+ c131/repo/\.git/objects$")
        self.assertNotIn(".git/objects/ab", text)
        self.assertNotIn(".git/refs/heads", text)

    def test_junction_is_a_link(self):
        # Windows: os.path.islink is False for a directory junction and os.walk enters it; the
        # kept walk lists any reparse point as a link and never descends or quotes below it
        j = os.path.join(self.kept, "c131", "junc")
        os.makedirs(os.path.join(j, "deep"))
        with open(os.path.join(j, "deep", "secret.txt"), "w") as f:
            f.write("never read\n")
        # os.path.isjunction is 3.12+: the stand-in and KEPT_ISJUNCTION hold the listing half on
        # every Python, the shebang's 3.9 (tools/check's interpreter) too
        real_isj = getattr(os.path, "isjunction", None)

        def isj(p):
            return os.path.normcase(os.path.abspath(p)) == os.path.normcase(j) or bool(real_isj and real_isj(p))
        with mock.patch.object(RK.os.path, "isjunction", isj, create=True), mock.patch.object(RK, "KEPT_ISJUNCTION", True):
            text = RK.kept_listing(self.log("# kept {}\n".format(self.kept)), self.kit, self.tmp, ["secret"])
        self.assertRegex(text, r"(?m)^l \d+ \S+ c131/junc -> ")
        self.assertNotIn("c131/junc/", text)
        self.assertNotIn("never read", text)
        self.assertNotIn("== quote", text)

        class St:    # an lstat result carrying FILE_ATTRIBUTE_REPARSE_POINT, as Windows gives it
            st_mode = stat.S_IFDIR | 0o755
            st_file_attributes = RK.FILE_ATTRIBUTE_REPARSE_POINT
        with mock.patch.object(RK, "WINDOWS", True):
            self.assertTrue(RK.kept_is_link(j, St()))
            St.st_file_attributes = 0x10    # FILE_ATTRIBUTE_DIRECTORY alone
            self.assertFalse(RK.kept_is_link(self.kept, St()))

    def test_kept_quote_in_steps(self):
        bad = {"steps": [{"id": "x-a", "title": "t", "variants": ["git-bash"], "argv": ["{py}", "x"], "timeout_s": 60,
                          "mac": "pass", "serves": "s", "kept_quote": ["(unclosed"]}]}
        p = os.path.join(self.d, "steps.json")
        with open(p, "w") as f:
            json.dump(bad, f)
        _, problems = RK.load_steps(p)
        self.assertTrue(any("kept_quote is not a list of regexes" in x for x in problems), problems)
        steps, problems = RK.load_steps(os.path.join(REPO, "tests", "windows", "kit", "x-steps.json"))
        self.assertEqual(problems, [])
        by = {s["id"]: s for s in steps}
        self.assertIn("(^|/)\\.watch/", by["x-d12-keep"]["kept_quote"])
        self.assertIn("(^|/)bin/git$", by["x-d12-keep"]["kept_quote"])
        self.assertEqual(by["x-wfs2-keep"]["kept_quote"], ["(^|/)\\.watch/"])

    def test_events_off_windows(self):
        first = RK.system_events(self.logs, time.time() - 60)
        self.assertEqual(first, "EVENTS: NOT READ (not Windows: the kit builder's dry run)")
        with open(os.path.join(self.logs, "events.txt"), encoding="utf-8") as f:
            self.assertEqual(f.read(), first + "\n")

    def test_events_on_windows(self):
        calls = []
        out = "Event[0]:\r\n  Log Name: System\r\n  Source: Microsoft-Windows-Kernel-Power\r\nEvent[1]:\r\n  Source: x\r\n"

        def fake(argv, **kw):
            calls.append((argv, kw))
            return subprocess.CompletedProcess(argv, 0, out.encode("utf-16-le"), b"")
        with mock.patch.object(RK, "WINDOWS", True), mock.patch.object(RK.subprocess, "run", fake):
            first = RK.system_events(self.logs, 1794445200.0, 1794448800.0)
        self.assertEqual(first, "EVENTS: System log, Kernel-Power, Time-Service and Kernel-General ids 1, 12, 13, "
                                "2026-11-12T00:58:00Z to 2026-11-12T02:00:00Z (UTC): 2 event(s)")
        argv, kw = calls[0]
        self.assertEqual(argv[0][-len("wevtutil.exe"):], "wevtutil.exe")
        self.assertEqual(argv[1:3], ["qe", "System"])     # a query, never cl, sl or another verb
        self.assertEqual(argv[3], "/q:" + RK.events_query(1794445080.0, 1794448800.0))
        self.assertIn("Provider[@Name='Microsoft-Windows-Kernel-General'] and (EventID=1 or EventID=12 or EventID=13)", argv[3])
        self.assertIn("TimeCreated[@SystemTime>='2026-11-12T00:58:00.000Z' and @SystemTime<='2026-11-12T02:00:00.000Z']", argv[3])
        self.assertEqual(kw.get("timeout"), 60)
        with open(os.path.join(self.logs, "events.txt"), encoding="utf-8") as f:
            text = f.read()
        self.assertIn("Source: Microsoft-Windows-Kernel-Power\n", text)
        self.assertNotIn("\r", text)

        def refused(argv, **kw):
            return subprocess.CompletedProcess(argv, 5, b"", "Access is denied.\r\n".encode("utf-8"))
        with mock.patch.object(RK, "WINDOWS", True), mock.patch.object(RK.subprocess, "run", refused):
            first = RK.system_events(self.logs, 1794445200.0, 1794448800.0)
        self.assertTrue(first.endswith(": NOT READ (wevtutil exit 5: Access is denied.)"), first)

    # events.txt as wevtutil's text form gives it (made-up times): each Date is the PC's local time (here UTC-05:00)
    # although it ends in Z; /f:xml gives the same events' SystemTime in UTC
    EV_TEXT = ("Event[0]\r\n  Log Name: System\r\n  Source: Microsoft-Windows-Time-Service\r\n"
               "  Date: 2026-11-18T09:21:37.4120000Z\r\n  Event ID: 158\r\n  Level: Information \r\n\r\n"
               "Event[1]\r\n  Log Name: System\r\n  Source: Microsoft-Windows-Kernel-Power\r\n"
               "  Date: 2026-11-18T10:26:08.0030000Z\r\n  Event ID: 105\r\n\r\n")
    EV_XML = ("<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System>"
              "<Provider Name='Microsoft-Windows-Time-Service' Guid='{06EDCFEB-0FD0-4E53-ACCA-A6F8BBF81BCB}'/>"
              "<EventID>158</EventID><TimeCreated SystemTime='2026-11-18T14:21:37.4120000Z'/></System></Event>"
              "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System>"
              "<Provider Name='Microsoft-Windows-Kernel-Power' Guid='{331C3B3A-2005-44C2-AC5E-77220C37D6B4}'/>"
              "<EventID Qualifiers='0'>105</EventID><TimeCreated SystemTime='2026-11-18T15:26:08.0030000Z'/></System>"
              "</Event>")

    def events_with(self, xml, xml_code=0):
        calls = []

        def fake(argv, **kw):
            calls.append(argv)
            if argv[4] == "/f:xml":
                return subprocess.CompletedProcess(argv, xml_code, xml.encode("utf-8"), b"" if xml_code == 0 else b"no")
            return subprocess.CompletedProcess(argv, 0, self.EV_TEXT.encode("utf-16-le"), b"")
        with mock.patch.object(RK, "WINDOWS", True), mock.patch.object(RK.subprocess, "run", fake):
            first = RK.system_events(self.logs, 1795011500.0, 1795017200.0)
        with open(os.path.join(self.logs, "events.txt"), encoding="utf-8") as f:
            return first, f.read(), calls

    def test_events_utc(self):
        first, text, calls = self.events_with(self.EV_XML)
        self.assertTrue(first.endswith(": 2 event(s)"), first)
        self.assertEqual([c[1:3] + [c[4]] for c in calls], [["qe", "System", "/f:text"], ["qe", "System", "/f:xml"]])
        self.assertEqual(calls[0][3], calls[1][3])        # the same query both times
        self.assertIn("\ntimes: each Date is the PC's local time; its UTC time (SystemTime, from wevtutil /f:xml) is "
                      "the line below it\n", text)
        self.assertIn("  Date (local time, UTC-05:00): 2026-11-18T09:21:37.4120000\n"
                      "  SystemTime (UTC): 2026-11-18T14:21:37.4120000Z\n  Event ID: 158\n", text)
        self.assertIn("  Date (local time, UTC-05:00): 2026-11-18T10:26:08.0030000\n"
                      "  SystemTime (UTC): 2026-11-18T15:26:08.0030000Z\n", text)
        self.assertNotIn("  Date: ", text)
        self.assertNotIn("\r", text)

    def test_events_unpaired(self):
        # /f:xml with one event fewer (or in another order): no SystemTime is paired, each Date names this PC's offset
        one = self.EV_XML[:self.EV_XML.index("</Event>") + len("</Event>")]
        for xml, code in ((one, 0), (self.EV_XML.replace("Kernel-Power", "Kernel-General"), 0), ("", 15)):
            first, text, _calls = self.events_with(xml, code)
            self.assertTrue(first.endswith(": 2 event(s)"), first)
            self.assertNotIn("SystemTime (UTC)", text)
            self.assertEqual(len(re.findall(r"(?m)^  Date \(local time, this PC's offset UTC[+-]\d\d:\d\d\): "
                                            r"2026-11-18T\d\d:\d\d:\d\d\.\d+$", text)), 2, text)
            self.assertIn("no SystemTime paired", text)
            if code:
                self.assertIn("wevtutil /f:xml exit 15", text)

    def test_events_misordered_alike(self):
        # a PC run's review: events alike in source and id (all Time-Service 158 there) with /f:xml in reverse order
        # pass the source and id check; their times do not (another fraction of a second, offsets that differ)
        text = ("Event[0]\r\n  Source: Microsoft-Windows-Time-Service\r\n  Date: 2026-11-18T09:21:37.4120000Z\r\n"
                "  Event ID: 158\r\n\r\nEvent[1]\r\n  Source: Microsoft-Windows-Time-Service\r\n"
                "  Date: 2026-11-18T09:39:52.5380000Z\r\n  Event ID: 158\r\n\r\n")
        ev = ("<Event><System><Provider Name='Microsoft-Windows-Time-Service'/><EventID>158</EventID>"
              "<TimeCreated SystemTime='{}'/></System></Event>")
        right = [("Microsoft-Windows-Time-Service", "158", "2026-11-18T14:21:37.4120000Z"),
                 ("Microsoft-Windows-Time-Service", "158", "2026-11-18T14:39:52.5380000Z")]
        body, how = RK.utc_events(text.replace("\r\n", "\n"), right)
        self.assertIn("SystemTime (UTC): 2026-11-18T14:21:37.4120000Z", body)
        self.assertTrue(how.startswith("each Date is the PC's local time; its UTC time"), how)
        body, how = RK.utc_events(text.replace("\r\n", "\n"), list(reversed(right)))
        self.assertNotIn("SystemTime (UTC)", body)
        self.assertIn("no SystemTime paired", how)
        # the same fraction but no single quarter-hour offset (a misorder of events a whole minute apart)
        minute = [("Microsoft-Windows-Time-Service", "158", "2026-11-18T14:21:37.4120000Z"),
                  ("Microsoft-Windows-Time-Service", "158", "2026-11-18T14:40:52.5380000Z")]
        self.assertIn("no SystemTime paired", RK.utc_events(text.replace("\r\n", "\n"), minute)[1])
        # through system_events: the reversed /f:xml leaves every Date labelled with this PC's offset
        self.EV_TEXT, xml = text, "".join(ev.format(k[2]) for k in reversed(right))
        _first, out, _calls = self.events_with(xml)
        self.assertNotIn("SystemTime (UTC)", out)
        self.assertEqual(len(re.findall(r"(?m)^  Date \(local time, this PC's offset UTC[+-]\d\d:\d\d\): ", out)), 2, out)
        # in order, a whole-hour offset: paired
        _first, out, _calls = self.events_with("".join(ev.format(k[2]) for k in right))
        self.assertIn("  Date (local time, UTC-05:00): 2026-11-18T09:39:52.5380000\n"
                      "  SystemTime (UTC): 2026-11-18T14:39:52.5380000Z\n", out)

    def test_events_100ns_systemtime(self):
        # a PC run's review: the text Date has millisecond precision padded with zeros (all five of
        # that run's end in 0000), /f:xml's SystemTime the event's own 100-ns digits; they pair to within 1 ms (cut
        # or rounded, a 9-digit form too), and still never out of order
        text = ("Event[0]\n  Source: Microsoft-Windows-Time-Service\n  Date: 2026-11-18T09:21:37.4120000Z\n"
                "  Event ID: 158\n\nEvent[1]\n  Source: Microsoft-Windows-Time-Service\n"
                "  Date: 2026-11-18T09:39:52.5380000Z\n  Event ID: 158\n\nEvent[2]\n"
                "  Source: Microsoft-Windows-Time-Service\n  Date: 2026-11-18T09:57:20.0000000Z\n  Event ID: 158\n\n")
        k = lambda t: ("Microsoft-Windows-Time-Service", "158", t)
        for name, keys in (("100 ns, cut", [k("2026-11-18T14:21:37.4122345Z"), k("2026-11-18T14:39:52.5389999Z"),
                                            k("2026-11-18T14:57:20.0004000Z")]),
                           ("9 digits", [k("2026-11-18T14:21:37.412234567Z"), k("2026-11-18T14:39:52.538000001Z"),
                                         k("2026-11-18T14:57:20.000000000Z")]),
                           ("rounded up, across the second", [k("2026-11-18T14:21:37.4115001Z"),
                                                              k("2026-11-18T14:39:52.5375000Z"),
                                                              k("2026-11-18T14:57:19.9996000Z")])):
            body, how = RK.utc_events(text, keys)
            self.assertTrue(how.startswith("each Date is the PC's local time; its UTC time"), (name, how))
            self.assertIn("  Date (local time, UTC-05:00): 2026-11-18T09:21:37.4120000\n"
                          "  SystemTime (UTC): {}\n".format(keys[0][2]), body, name)
            self.assertIn("  Date (local time, UTC-05:00): 2026-11-18T09:57:20.0000000\n"
                          "  SystemTime (UTC): {}\n".format(keys[2][2]), body, name)
            self.assertEqual(RK.same_instant_offsets(re.findall(r"(?ms)^Event\[\d+\].*?(?=^Event\[|\Z)", text), keys),
                             [-18000, -18000, -18000], name)
            body, how = RK.utc_events(text, list(reversed(keys)))
            self.assertNotIn("SystemTime (UTC)", body, name)
            self.assertIn("no SystemTime paired", how, name)
        # more than 1 ms apart: not the same instant
        far = [k("2026-11-18T14:21:37.4131000Z"), k("2026-11-18T14:39:52.5380000Z"), k("2026-11-18T14:57:20.0000000Z")]
        self.assertIn("no SystemTime paired", RK.utc_events(text, far)[1])
        self.assertEqual(RK.stamp_ns("2026-11-18T14:21:37.4122345Z"), 412234500)
        self.assertEqual(RK.stamp_ns("2026-11-18T14:21:37Z"), 0)
        # through system_events, as the PC gives them: the text form in UTF-16, /f:xml with 100-ns digits
        ev = ("<Event><System><Provider Name='Microsoft-Windows-Time-Service'/><EventID>158</EventID>"
              "<TimeCreated SystemTime='{}'/></System></Event>")
        keys = [k("2026-11-18T14:21:37.4122345Z"), k("2026-11-18T14:39:52.5383456Z"), k("2026-11-18T14:57:19.9998765Z")]
        self.EV_TEXT = text.replace("\n", "\r\n")
        _first, out, _calls = self.events_with("".join(ev.format(x[2]) for x in keys))
        self.assertIn("  Date (local time, UTC-05:00): 2026-11-18T09:39:52.5380000\n"
                      "  SystemTime (UTC): 2026-11-18T14:39:52.5383456Z\n", out)
        self.assertIn("\ntimes: each Date is the PC's local time; its UTC time", out)

    def test_events_none_read_once(self):
        # no event: the text query alone (nothing to pair), as before
        calls = []

        def fake(argv, **kw):
            calls.append(argv)
            return subprocess.CompletedProcess(argv, 0, b"", b"")
        with mock.patch.object(RK, "WINDOWS", True), mock.patch.object(RK.subprocess, "run", fake):
            first = RK.system_events(self.logs, 1795011500.0, 1795017200.0)
        self.assertTrue(first.endswith(": 0 event(s)"), first)
        self.assertEqual(len(calls), 1)
        with open(os.path.join(self.logs, "events.txt"), encoding="utf-8") as f:
            self.assertTrue(f.read().endswith("none\n"))

    def test_finish_reports_them(self):
        lp = self.log("# kept {}\n".format(self.kept))
        RK.write_kept(self.logs, lp, self.kit, self.tmp, [])
        RK.system_events(self.logs, time.time())
        host = mock.Mock(env={}, mask_profile=None)
        run = {"run_id": "20261112T000000Z", "host_os": "darwin", "arch": "arm64", "dry_run": True,
               "steps": [{"step": "x-d12-keep", "variant": "git-bash", "status": "FAIL", "exit": 1, "seconds": 3.1, "reason": ""}]}
        with contextlib.redirect_stdout(io.StringIO()):
            zp = RK.finish(self.kit, self.logs, run, {"kit_id": "k" * 16, "name": "kit"}, host, say=lambda s: None)
        with open(os.path.join(self.logs, "RESULT.txt"), encoding="utf-8") as f:
            result = f.read()
        self.assertIn("\nEVENTS: NOT READ (not Windows: the kit builder's dry run)\n", result)
        self.assertIn("\nKEPT kept/05-x-d12-keep-git-bash.txt: 1 folder(s) listed\n", result)
        with zipfile.ZipFile(zp) as z:
            names = z.namelist()
        self.assertIn("logs/20261112T000000Z/kept/05-x-d12-keep-git-bash.txt", names)
        self.assertIn("logs/20261112T000000Z/events.txt", names)


if __name__ == "__main__":
    unittest.main()
