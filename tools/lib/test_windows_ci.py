"""Tests of tools/windows-ci: the branch's .github/workflows/windows.yml passes, and each
planted fault in a temp copy of it makes --check exit 1 with its rule's line. Needs ruby (the
YAML reader); without it every test but the no-ruby one is skipped."""
import base64, copy, importlib.machinery, importlib.util, io, json, os, re, shutil, subprocess, tarfile, tempfile, unittest
from unittest import mock

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
TOOL = os.path.join(REPO, "tools", "windows-ci")
WORKFLOW = os.path.join(REPO, ".github", "workflows", "windows.yml")


def load_tool():
    loader = importlib.machinery.SourceFileLoader("windows_ci", TOOL)
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader("windows_ci", loader))
    loader.exec_module(mod)
    return mod


CI = load_tool()
HAVE_RUBY = bool(shutil.which("ruby"))

with open(WORKFLOW, encoding="utf-8") as _f:
    TEXT = _f.read()


def run(argv, root=REPO):
    out = io.StringIO()
    code = CI.main(argv, root=root, out=out)
    return code, out.getvalue()


def edit(text, old, new, count=1):
    assert text.count(old) == count, (old, text.count(old))
    return text.replace(old, new)


@unittest.skipUnless(HAVE_RUBY, "no ruby: the workflow cannot be parsed here")
class Branch(unittest.TestCase):
    def test_check_passes(self):
        code, out = run(["--check"])
        self.assertEqual(code, 0, out)
        # rows named, not rows run: the partial ones are listed 
        self.assertRegex(out, r"(?m)^WINDOWS-CI: PASS \(5 jobs, \d+ steps, 10 inputs; Windows test rows 1, 2, 3, 4, 6, 7 "
                              r"named \(1, 2, 3, 4, 6, 7 partial\), 5 not covered; parsed by Ruby's YAML\.safe_load\)$")
        # the probe kit is in the tree: no WARN line for it (test_missing_and_pending_paths reads PENDING)
        self.assertEqual([ln for ln in out.splitlines() if not ln.startswith("WINDOWS-CI: ")], [])

    def test_pin_is_the_whole_workflow(self):
        # the pin file is the workflow, parsed, whole (name-only pins left
        # the order and the other steps free); only build-native's env values are free
        doc, _ = CI.parse_yaml(WORKFLOW)
        pin, why = CI.parse_yaml(os.path.join(REPO, *CI.PIN_FILE.split("/")))
        self.assertIsNone(why)
        self.assertEqual(pin, doc)
        self.assertEqual(CI.PIN_FREE, set())
        # every named step has the legs it must run in
        named = {p for line in TEXT.splitlines() if CI.ROW_RE.match(line) for p in CI.PAIR_RE.findall(line)}
        self.assertEqual(named - set(CI.STEP_LEGS), set())

    def test_ruby_reads_the_on_key_as_true(self):
        # YAML 1.1: the trigger is under the key true; the check reads either spelling
        doc, why = CI.parse_yaml(WORKFLOW)
        self.assertIsNone(why)
        self.assertIn("true", doc)
        self.assertEqual(sorted(doc["true"]), ["workflow_dispatch"])

    def test_jobs_and_matrix(self):
        doc, _ = CI.parse_yaml(WORKFLOW)
        self.assertEqual(list(doc["jobs"]), ["record", "build-native", "windows", "secret-gate", "probes"])
        for job in ("windows", "probes"):
            self.assertEqual(doc["jobs"][job]["strategy"]["matrix"]["git_bash"], ["present", "hidden"])
            self.assertEqual(doc["jobs"][job]["runs-on"], "windows-latest")

    def test_usage_errors(self):
        for argv, want in (([], r"^tools/windows-ci: check the Windows CI workflow"),
                           (["--check", "--bogus"], r"^windows-ci: unknown arguments --bogus$")):
            err = io.StringIO()
            self.assertEqual(CI.main(argv, root=REPO, out=io.StringIO(), err=err), 2)
            self.assertRegex(err.getvalue(), "(?m)" + want)

    def test_missing_file(self):
        code, out = run(["--check", "--file", os.path.join(REPO, "tmp", "no-such-workflow.yml")])
        self.assertEqual(code, 1)
        self.assertRegex(out, r"(?m)^MISSING .*no-such-workflow\.yml: no such file$")


@unittest.skipUnless(HAVE_RUBY, "no ruby: the workflow cannot be parsed here")
class Faults(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="windows-ci-test-")

    def tearDown(self):
        shutil.rmtree(self.dir, ignore_errors=True)

    def write(self, text):
        p = os.path.join(self.dir, "windows.yml")
        with open(p, "w", encoding="utf-8") as f:
            f.write(text)
        return p

    def passes_rules(self, text):
        """The rules accept this form (the pins are left out: PIN refuses any change to a pinned
        part, so a good variant passes only once its pin changes with it)."""
        out = io.StringIO()
        code = CI.check(REPO, self.write(text), out, pinned=False)
        self.assertEqual(code, 0, out.getvalue())
        code, pinned = run(["--check", "--file", self.write(text)])
        self.assertEqual(code, 1, pinned)
        self.assertRegex(pinned, r"(?m)^PIN ")
        return out.getvalue()

    def planted(self, text, *want):
        code, out = run(["--check", "--file", self.write(text)])
        self.assertEqual(code, 1, out)
        for w in want:
            self.assertRegex(out, "(?m)" + w)
        self.assertRegex(out, r"(?m)^WINDOWS-CI: FAIL \(")
        return out

    def test_unparsable_yaml(self):
        self.planted(TEXT + "\n  bad: [unclosed\n", r"^YAML .*windows\.yml: ", r"^WINDOWS-CI: FAIL \(the YAML does not parse\)$")

    def test_alias_refused(self):
        t = edit(TEXT, "permissions:\n  contents: read\n", "permissions: &p\n  contents: read\nx-copy: *p\n")
        self.planted(t, r"^YAML \S+windows\.yml: .*[Aa]lias")

    def test_push_trigger(self):
        t = edit(TEXT, "on:\n  workflow_dispatch:\n", "on:\n  push:\n    branches: [port-branch]\n  workflow_dispatch:\n")
        self.planted(t, r"^TRIGGER on: push, workflow_dispatch: want workflow_dispatch alone")

    def test_input_missing_and_undeclared(self):
        t = edit(TEXT, "      stub:\n", "      stubb:\n")
        self.planted(t, r"^INPUT stub: missing", r"^INPUT inputs\.stub at jobs/windows/steps/\d+/env/STUB: not declared$")

    def test_too_many_inputs(self):
        t = edit(TEXT, "      helper:\n", "      extra_one:\n        description: x\n        type: string\n      helper:\n")
        self.planted(t, r"^INPUT 11 inputs, GitHub takes at most 10$")

    def test_input_without_type(self):
        t = edit(TEXT, '        description: "Turn cap for every probe session"\n        type: string\n',
                 '        description: "Turn cap for every probe session"\n')
        self.planted(t, r"^INPUT probe_max_turns: needs a description and a type$")

    def test_write_permission(self):
        t = edit(TEXT, "permissions:\n  contents: read\n", "permissions:\n  contents: write\n")
        self.planted(t, r'^PERMISSIONS top-level permissions are \{"contents": "write"\}')

    def test_no_timeout(self):
        t = edit(TEXT, "    runs-on: ubuntu-latest\n    timeout-minutes: 5\n", "    runs-on: ubuntu-latest\n")
        self.planted(t, r"^TIMEOUT job secret-gate: no timeout-minutes$")

    def test_floating_action_ref(self):
        t = edit(TEXT, "uses: actions/setup-node@v4", "uses: actions/setup-node@main")
        self.planted(t, r"^USES actions/setup-node@main at jobs/probes/steps/1:")

    def test_record_on_windows(self):
        t = edit(TEXT, "    runs-on: ubuntu-22.04\n", "    runs-on: windows-latest\n")
        self.planted(t, r"^RECORD job record runs on windows-latest: want a unix runner$")

    def test_record_not_uploaded(self):
        t = edit(TEXT, "          path: tmp/golden-ci/\n", "          path: tmp/golden-other/\n")
        self.planted(t, r"^RECORD job record: no actions/upload-artifact step uploads tmp/golden-ci$")

    def test_windows_runner_and_download(self):
        t = edit(TEXT, "    timeout-minutes: 300\n", "    timeout-minutes: 300\n    container: x\n")
        t = edit(t, "    runs-on: windows-latest\n    timeout-minutes: 300\n", "    runs-on: windows-2019\n    timeout-minutes: 300\n")
        t = edit(t, "          pattern: golden-records-*\n          merge-multiple: true\n          path: tmp/golden-ci\n",
                 "          pattern: golden-recordz-*\n          merge-multiple: true\n          path: tmp/golden-ci\n")
        self.planted(t, r"^WINDOWS job windows runs on windows-2019: want windows-latest$",
                     r"^WINDOWS job windows: no actions/download-artifact step takes golden-records-\*$")

    def test_replay_steps_gone(self):
        t = edit(TEXT, "--records tmp/golden-ci --helper $env:HELPER", "--records tmp/golden-other --helper $env:HELPER")
        t = edit(t, "tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND", "tools/helper-replay --scenarios")
        t = edit(t, self.SHIM_CASES_PROG, "          Write-Output shim\n")
        t = edit(t, self.ENTRY_PROG, "          Write-Output entry\n")
        self.planted(t, r'^WINDOWS job windows step "Replay the golden records": \'python -B tools/helper-replay --records tmp/golden-other '
                        r'--helper \$env:HELPER --reference \$env:REFERENCE --known tests/windows/replay-known\.json --procs 4\': want exactly `python -B tools/helper-replay --records tmp/golden-ci --helper '
                        r'\$env:HELPER --reference \$env:REFERENCE --known tests/windows/replay-known\.json \[--procs N\]`',
                     r'^WINDOWS job windows step "Portable scenarios": \'python -B tools/helper-replay --scenarios\': want exactly ',
                     r"^WINDOWS job windows: no step runs the launcher cases")

    def test_scenarios_without_helper_kind(self):
        t = edit(TEXT, " --helper $env:HELPER --helper-kind $env:HELPER_KIND", " --helper $env:HELPER")
        self.planted(t, r'^WINDOWS job windows step "Portable scenarios": \'python -B tools/helper-replay --scenarios --helper '
                        r'\$env:HELPER\': want exactly `python -B tools/helper-replay --scenarios --helper \$env:HELPER '
                        r'--helper-kind \$env:HELPER_KIND`')

    def test_scenarios_fixed_helper_kind(self):
        t = edit(TEXT, "--helper-kind $env:HELPER_KIND", "--helper-kind native")
        self.planted(t, r'^WINDOWS job windows step "Portable scenarios": \'python -B tools/helper-replay --scenarios --helper '
                        r'\$env:HELPER --helper-kind native\': want exactly ')

    def test_kind_default_perl(self):
        # every cmd= input would be kind perl: the native-only scenarios print NOT RUN, green
        t = edit(TEXT, "          $kind = 'native'\n", "          $kind = 'perl'\n")
        self.planted(t, r'^WINDOWS job windows step "Pick the helper": want one `\$kind = \'native\'` before',
                     r'^WINDOWS job windows step "Pick the helper": want one `\$kind = \'perl\'`, the first line inside')

    def test_kind_perl_outside_the_if(self):
        t = edit(TEXT, "            $kind = 'perl'\n", "")
        t = edit(t, '          "HELPER=$h" |', "          $kind = 'perl'\n          \"HELPER=$h\" |")
        self.planted(t, r'^WINDOWS job windows step "Pick the helper": want one `\$kind = \'perl\'`, the first line inside if')

    def test_kind_not_written(self):
        t = edit(TEXT, '          "HELPER_KIND=$kind" | Out-File -FilePath $env:GITHUB_ENV -Append -Encoding utf8\n', "")
        self.planted(t, r'^WINDOWS job windows step "Pick the helper": no line that writes "HELPER_KIND=\$kind" to GITHUB_ENV',
                     r'^WINDOWS job windows step "Pick the helper": want one `"HELPER_KIND=\$kind" \| Out-File')

    def test_kind_other_value(self):
        t = edit(TEXT, "            $kind = 'perl'\n", "            $kind = 'perl'\n            $kind = $env:X\n")
        self.planted(t, r'^WINDOWS job windows step "Pick the helper": sets \$kind to something other than')

    def test_helper_not_an_input(self):
        t = edit(TEXT, "HELPER_INPUT: ${{ inputs.helper }}", "HELPER_INPUT: perl")
        self.planted(t, r"^WINDOWS job windows does not read inputs\.helper")

    def test_git_bash_variant_gone(self):
        t = edit(TEXT, "        git_bash: [present, hidden]\n", "        git_bash: [present]\n", count=2)
        out = self.planted(t, r'^GIT-BASH job windows: matrix git_bash is \["present"\], want \["present", "hidden"\]$',
                           r'^GIT-BASH job probes: matrix git_bash is \["present"\]')
        self.assertNotIn("REF ", out)

    def test_hide_step_does_not_hide(self):
        t = edit(TEXT, "          Rename-Item -Path $git -NewName 'Git.hidden'\n", "", count=2)
        self.planted(t, r'^GIT-BASH job windows: "Hide Git Bash" does not run Rename-Item -Path \$git -NewName \'Git\.hidden\'$',
                     r'^GIT-BASH job probes: "Hide Git Bash" does not run Rename-Item')

    def test_hide_step_only_names_the_words(self):
        # a comment holding Rename-Item, GITHUB_ENV and PATH hid nothing and passed
        old = "          Rename-Item -Path $git -NewName 'Git.hidden'\n      - name: Check that Git Bash is gone"
        self.assertEqual(TEXT.count(old), 2)
        t = TEXT.replace(old, "          # Rename-Item GITHUB_ENV PATH\n      - name: Check that Git Bash is gone", 1)   # job windows only
        out = self.planted(t, r'^GIT-BASH job windows: "Hide Git Bash" does not run Rename-Item -Path \$git ')
        self.assertNotIn("job probes: \"Hide", out)

    def test_hide_step_keeps_git_on_path(self):
        t = edit(TEXT, "Where-Object { $_ -and $_.TrimEnd('\\') -ne $git -and -not $_.StartsWith($git + '\\', [StringComparison]::OrdinalIgnoreCase) }",
                 "Where-Object { $_ }", count=2)
        self.planted(t, r'^GIT-BASH job windows: "Hide Git Bash" does not write PATH, with the entries under \$git filtered out, to GITHUB_ENV$',
                     r'^GIT-BASH job probes: "Hide Git Bash" does not write PATH')

    def test_hide_step_renames_another_folder(self):
        t = edit(TEXT, "          $git = Join-Path $env:ProgramFiles 'Git'\n          if ($env:CLAUDE_CODE_GIT_BASH_PATH)",
                 "          $git = Join-Path $env:ProgramFiles 'Gitx'\n          if ($env:CLAUDE_CODE_GIT_BASH_PATH)", count=2)
        self.planted(t, r'^GIT-BASH job windows: "Hide Git Bash" sets no \$G = Join-Path \$env:ProgramFiles \'Git\'$')

    def test_restore_does_not_restore(self):
        t = edit(TEXT, "if (Test-Path $hidden) { Rename-Item -Path $hidden -NewName 'Git' }",
                 "if (Test-Path $hidden) { Write-Output $hidden }", count=2)
        self.planted(t, r'^GIT-BASH job windows: "Put Git Bash back" does not rename Join-Path \$env:ProgramFiles \'Git\.hidden\' back to \'Git\'$')

    def test_hide_step_runs_for_both(self):
        t = edit(TEXT, "      - name: Hide Git Bash\n        if: matrix.git_bash == 'hidden'\n",
                 "      - name: Hide Git Bash\n", count=2)
        self.planted(t, r'^GIT-BASH job windows: "Hide Git Bash" does not run only for hidden$')

    def test_restore_not_last(self):
        t = edit(TEXT, "      - name: sh shim suite under Git Bash\n", "      - name: Put Git Bash back\n        if: ${{ always() && matrix.git_bash == 'hidden' }}\n        run: echo early\n      - name: sh shim suite under Git Bash\n")
        t = edit(t, "          if (Test-Path $hidden) { Rename-Item -Path $hidden -NewName 'Git' }\n\n  secret-gate:",
                 "          if (Test-Path $hidden) { Rename-Item -Path $hidden -NewName 'Git' }\n      - name: Last\n        run: echo last\n\n  secret-gate:")
        self.planted(t, r'^GIT-BASH job windows: the last step is not "Put Git Bash back"$')

    def test_probes_without_the_secret_gate(self):
        t = edit(TEXT, "    if: needs.secret-gate.outputs.has_key == 'true'\n", "    if: inputs.run_probes\n")
        t = edit(t, "    if: inputs.run_probes\n    runs-on: ubuntu-latest\n", "    runs-on: ubuntu-latest\n")
        self.planted(t, r"^PROBES job probes does not run only if needs\.secret-gate\.outputs\.has_key == 'true'$",
                     r"^PROBES job secret-gate does not run only if inputs\.run_probes$")

    def test_probe_limits_dropped(self):
        # the nested sessions lost their model, effort and turn cap, and it passed
        t = edit(TEXT, "          PROBE_MODEL: ${{ inputs.probe_model }}\n          PROBE_EFFORT: ${{ inputs.probe_effort }}\n"
                       "          PROBE_MAX_TURNS: ${{ inputs.probe_max_turns }}\n          PROBE_OUT", "          PROBE_OUT")
        self.planted(t, r'^PROBES job probes step "Run the probes": env PROBE_MODEL, PROBE_EFFORT, PROBE_MAX_TURNS not from '
                        r'inputs\.probe_model, inputs\.probe_effort, inputs\.probe_max_turns: ')

    def test_probe_turn_cap_fixed(self):
        t = edit(TEXT, "          PROBE_MAX_TURNS: ${{ inputs.probe_max_turns }}\n          PROBE_OUT",
                 "          PROBE_MAX_TURNS: 500\n          PROBE_OUT")
        self.planted(t, r'^PROBES job probes step "Run the probes": env PROBE_MAX_TURNS not from inputs\.probe_max_turns: ')

    def test_probe_limits_not_guarded(self):
        t = edit(TEXT, "          if (-not $env:PROBE_MODEL -or -not $env:PROBE_EFFORT) { throw \"give probe_model and probe_effort: every probe session names both\" }\n", "")
        self.planted(t, r'^PROBES job probes: no step before "Run the probes" with the same env throws when PROBE_MODEL or PROBE_EFFORT is empty$')

    def test_gate_without_the_secret(self):
        t = edit(TEXT, "          KEY: ${{ secrets.ANTHROPIC_API_KEY }}\n", "          KEY: x\n")
        self.planted(t, r"^PROBES job secret-gate: has_key does not come from a step that reads secrets\.ANTHROPIC_API_KEY$")

    def test_secret_elsewhere(self):
        t = edit(TEXT, "    env:\n      GIT_BASH: ${{ matrix.git_bash }}\n      PYTHONUTF8: \"1\"\n",
                 "    env:\n      GIT_BASH: ${{ matrix.git_bash }}\n      PYTHONUTF8: \"1\"\n      KEY: ${{ secrets.ANTHROPIC_API_KEY }}\n")
        self.planted(t, r"^SECRET at jobs/windows/env/KEY: secrets go only in step env of secret-gate and probes$")

    def test_input_in_a_script(self):
        t = edit(TEXT, "          npm install -g \"@anthropic-ai/claude-code@$env:CC_VERSION\"\n",
                 "          npm install -g \"@anthropic-ai/claude-code@${{ inputs.claude_code_version }}\"\n")
        t = edit(t, "          echo \"has_key=true\" >> \"$GITHUB_OUTPUT\"\n",
                 "          echo \"${{ secrets.ANTHROPIC_API_KEY }}\"\n          echo \"has_key=true\" >> \"$GITHUB_OUTPUT\"\n")
        self.planted(t, r'^INJECT job probes step "Install Claude Code": \$\{\{ inputs\.claude_code_version \}\} in the script',
                     r'^INJECT job secret-gate step "Look for the secret": ',
                     r"^SECRET at jobs/secret-gate/steps/0/run: ")

    def test_bad_refs(self):
        t = edit(TEXT, "    needs: [secret-gate]\n", "    needs: [record]\n")
        t = edit(t, "if: matrix.git_bash == 'present'\n", "if: matrix.gitbash == 'present'\n")
        t = edit(t, "${{ steps.key.outputs.has_key }}", "${{ steps.keys.outputs.has_key }}")
        self.planted(t, r"^REF needs\.secret-gate in job probes at if: the job does not need secret-gate$",
                     r"^REF matrix\.gitbash in job windows at steps/\d+/if: not in the job's matrix$",
                     r"^REF steps\.keys in job secret-gate at outputs/has_key: no step has that id$")

    def test_missing_and_pending_paths(self):
        t = edit(TEXT, "tests/launcher/shim-suite.sh", "tests/launcher/gone.sh")
        self.planted(t, r'^PATH tests/launcher/gone\.sh in job windows step "sh shim suite under Git Bash": no such file$')
        # a path in PENDING (a later task writes it) is a WARN, not a problem (the probe kit's, PENDING's
        # one entry, is in the tree, so a stand-in entry shows it)
        saved = CI.PENDING
        CI.PENDING = dict(saved, **{"tests/launcher/gone.sh": "a later task"})
        try:
            _code, out = run(["--check", "--file", self.write(t)])
        finally:
            CI.PENDING = saved
        self.assertRegex(out, r"(?m)^WARN PATH tests/launcher/gone\.sh: not in the tree yet \(a later task\)")
        self.assertNotRegex(out, r"(?m)^PATH tests/launcher/gone\.sh")

    def test_unknown_flags(self):
        t = edit(TEXT, "--helper $env:HELPER --reference $env:REFERENCE --known tests/windows/replay-known.json --procs 4", "--helper $env:HELPER --jobz 4")
        t = edit(t, "--windows-routed $flag --stub $env:STUB", "--windows-routed $flag --stubs $env:STUB")
        t = edit(t, "--tmpdir \"$t\"", "--temp \"$t\"")
        out = self.planted(t, r'^FLAG --jobz in job windows step "Replay the golden records": not in the usage text of tools/helper-replay$',
                           r'^FLAG --stubs in job windows step "Launcher cases against the Windows entry": ',
                           r'^FLAG --temp in job record step "Record the Perl suite\'s helper calls": not in the usage text of tools/golden-record$')
        # flags of other programs (python3 --version, cargo --locked) are not checked
        self.assertNotIn("--version", out)
        self.assertNotIn("--locked", out)

    def test_user_paths(self):
        # built from parts, so this file names no user path itself
        home, win = "/" + "Users/someone", "C:\\" + "Users\\someone"
        t = edit(TEXT, "          python3 --version\n", "          python3 --version\n          ls {}\n          dir {}\n".format(home, win))
        self.planted(t, r"^LOCAL line \d+: a user path \(/Users/\)$", r"^LOCAL line \d+: a user path \(C:\\Users\\\)$")

    def test_windows_job_never_runs(self):
        # `if: ${{ false }}` on the whole job kept every row "covered"
        t = edit(TEXT, "    if: ${{ !cancelled() && needs.record.result == 'success' && needs.build-native.result != 'failure' }}\n",
                 "    if: ${{ false }}\n")
        out = self.planted(t, r'^LIVE job windows: if "\$\{\{ false \}\}" never holds \(record passed and build-native was skipped '
                              r'\(a default dispatch\); record and build-native passed \(build_native set\)\), so its steps never run$')
        self.assertEqual(len(re.findall(r"(?m)^LIVE job windows", out)), 1)

    def test_covering_steps_never_run(self):
        t = edit(TEXT, "      - name: Replay the golden records\n        if: ${{ !cancelled() }}\n",
                 "      - name: Replay the golden records\n        if: ${{ false && !cancelled() }}\n")
        t = edit(t, "      - name: Portable scenarios\n        if: ${{ !cancelled() }}\n",
                 "      - name: Portable scenarios\n        if: false\n")
        t = edit(t, "        if: matrix.git_bash == 'hidden'\n        run: |\n          $git = Join-Path $env:ProgramFiles 'Git'\n"
                    "          if ($env:CLAUDE_CODE_GIT_BASH_PATH) { throw \"CLAUDE_CODE_GIT_BASH_PATH is set: $env:CLAUDE_CODE_GIT_BASH_PATH\" }\n"
                    "          $keep = $env:PATH -split ';' | Where-Object { $_ -and $_.TrimEnd('\\') -ne $git -and -not $_.StartsWith($git + '\\', [StringComparison]::OrdinalIgnoreCase) }\n"
                    "          \"PATH=$($keep -join ';')\" | Out-File -FilePath $env:GITHUB_ENV -Append -Encoding utf8\n"
                    "          Rename-Item -Path $git -NewName 'Git.hidden'\n      - name: Check that Git Bash is gone",
                 "        if: ${{ (matrix.git_bash == 'hidden') && (0) }}\n        run: |\n          $git = Join-Path $env:ProgramFiles 'Git'\n"
                    "          if ($env:CLAUDE_CODE_GIT_BASH_PATH) { throw \"CLAUDE_CODE_GIT_BASH_PATH is set: $env:CLAUDE_CODE_GIT_BASH_PATH\" }\n"
                    "          $keep = $env:PATH -split ';' | Where-Object { $_ -and $_.TrimEnd('\\') -ne $git -and -not $_.StartsWith($git + '\\', [StringComparison]::OrdinalIgnoreCase) }\n"
                    "          \"PATH=$($keep -join ';')\" | Out-File -FilePath $env:GITHUB_ENV -Append -Encoding utf8\n"
                    "          Rename-Item -Path $git -NewName 'Git.hidden'\n      - name: Check that Git Bash is gone", count=2)
        self.planted(t, r'^LIVE Windows test row 1: windows/"Replay the golden records": if "\$\{\{ false && !cancelled\(\) \}\}" never holds$',
                     r'^LIVE Windows test row 2: windows/"Portable scenarios": if false never holds$',
                     r'^LIVE Windows test row 6: probes/"Hide Git Bash": if ')

    JOB = {"strategy": {"matrix": {"git_bash": ["present", "hidden"]}}}

    def test_step_conditions(self):
        # a step's `if` read as GitHub reads it, in a job whose steps so far passed:
        # failure() and cancelled() never hold there; the regex reading let them through)
        for x in (False, 0, "false", "${{ false }}", " ${{  FALSE }} ", "''", "${{ null }}", "!true", "(false)",
                  "${{ !cancelled() && false }}", "${{ (matrix.git_bash == 'present') && (0) }}", "${{ failure() }}",
                  "cancelled()", "${{ !always() }}", "${{ failure() && matrix.git_bash == 'present' }}",
                  "${{ cancelled() || failure() }}", "!success()"):
            legs, why = CI.step_legs(x, self.JOB)
            self.assertEqual((legs, why), ([], None), x)
        for x, n in ((True, 2), ("${{ !cancelled() }}", 2), ("matrix.git_bash == 'hidden'", 1), ("${{ always() }}", 2),
                     ("${{ matrix.git_bash == 'x' || true }}", 2), ("${{ cancelled() || matrix.git_bash == 'present' }}", 1),
                     ("${{ 'a||b' != matrix.git_bash }}", 2), ("success() && contains(matrix.git_bash, 'HID')", 1)):
            legs, why = CI.step_legs(x, self.JOB)
            self.assertIsNone(why, x)
            self.assertEqual(len(legs), n, x)
        for x, what in (("inputs.build_native", "reads inputs.*"), ("${{ (a) && (b) }}", "reads a.*"),
                        ("falsey", "reads falsey.*"), ("env.HELPER == 'x'", "reads env.*"),
                        ("hashFiles('x') != ''", "reads hashfiles()"), ("${{ matrix.*[0] }}", "reads a filter (.*)")):
            self.assertEqual(CI.step_legs(x, self.JOB), (None, what), x)
        for x in ("", "${{ !cancelled() }} && false", "a ==", "{ x }"):
            legs, why = CI.step_legs(x, self.JOB)
            self.assertIsNone(legs, x)
            self.assertTrue(why and not why.startswith("reads "), (x, why))

    def test_cases_step_always_exits_0(self):
        # the launcher-cases step ended in `exit 0`, so a failing case was green
        t = edit(TEXT, self.ENTRY_PROG + "          exit $LASTEXITCODE\n", self.ENTRY_PROG + "          exit 0\n")
        self.planted(t, r'^END Windows test row 3: windows/"Launcher cases against the Windows entry": ends with \'exit 0\', not its '
                        r'program\'s line or exit \$LASTEXITCODE$')

    def test_silent_skip(self):
        t = edit(TEXT, '            "NOT RUN (Git Bash $env:GIT_BASH): the launcher cases against the Windows entry; no entry given" | '
                       'Out-File -FilePath $env:GITHUB_STEP_SUMMARY -Append -Encoding utf8\n', "")
        self.planted(t, r'^END Windows test row 3: windows/"Launcher cases against the Windows entry": exit 0 at line 5 with no NOT RUN '
                        r'line to GITHUB_STEP_SUMMARY just before it$')

    def test_partial_mark_counts(self):
        t = edit(TEXT, '; partial: needs tests/windows/probes/run-probes.ps1 (the probe kit, not written) and the secret', "")
        code, out = run(["--check", "--file", self.write(t)])
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^WINDOWS-CI: PASS \(.*rows 1, 2, 3, 4, 6, 7 named \(1, 2, 3, 6, 7 partial\), 5 not covered;")

    def test_cover_rows(self):
        t = re.sub(r"(?m)^#   row 2, portable scenarios: .*\n", "", TEXT, count=1)
        self.assertNotEqual(t, TEXT)
        t = edit(t, 'windows/"sh shim suite under Git Bash"', 'windows/"sh shim suite"')
        t = edit(t, "#   row 5, Smart App Control and the first-run Defender time: not covered",
                 "#   row 5, Smart App Control and the first-run Defender time: later")
        self.planted(t, r"^COVER Windows test row 2: 0 header lines, want 1$",
                     r'^COVER Windows test row 3: windows/"sh shim suite": no such step$',
                     r'^COVER Windows test row 5: names no job/"step" and does not say "not covered"$')

    # workflows whose named steps cannot fail the run, or never run, passed

    def test_continue_on_error(self):
        t = edit(TEXT, "      - name: Replay the golden records\n",
                 "      - name: Replay the golden records\n        continue-on-error: true\n")
        t = edit(t, "    runs-on: windows-latest\n    timeout-minutes: 30\n",
                 "    runs-on: windows-latest\n    timeout-minutes: 30\n    continue-on-error: ${{ inputs.run_probes }}\n")
        self.planted(t, r'^CONTINUE Windows test row 1: windows/"Replay the golden records": continue-on-error true: ',
                     r"^CONTINUE job probes: continue-on-error \"\$\{\{ inputs\.run_probes \}\}\": Windows test row 4's steps ")

    def test_continue_on_error_false_is_fine(self):
        t = edit(TEXT, "      - name: Replay the golden records\n",
                 "      - name: Replay the golden records\n        continue-on-error: false\n")
        self.passes_rules(t)

    def test_shell_override(self):
        t = edit(TEXT, "      - name: Launcher cases against the Windows entry\n        if: ${{ !cancelled() }}\n",
                 "      - name: Launcher cases against the Windows entry\n        if: ${{ !cancelled() }}\n        shell: bash {0} || true\n")
        t = edit(t, "    defaults:\n      run:\n        shell: pwsh\n    env:\n      GIT_BASH: ${{ matrix.git_bash }}\n    steps:",
                 "    defaults:\n      run:\n        shell: pwsh -command \". '{0}'; exit 0\"\n    env:\n      GIT_BASH: ${{ matrix.git_bash }}\n    steps:")
        self.planted(t, r'^SHELL Windows test row 3: windows/"Launcher cases against the Windows entry": its own shell "bash \{0\} \|\| true": ',
                     r'^SHELL job probes: defaults\.run\.shell "pwsh -command ')

    def test_workflow_default_shell(self):
        t = edit(TEXT, "permissions:\n  contents: read\n", "permissions:\n  contents: read\n\ndefaults:\n  run:\n    shell: bash {0}\n")
        self.planted(t, r'^SHELL the workflow: defaults\.run\.shell "bash \{0\}": want one of ',
                     r'^RECORD the workflow: defaults\.run\.shell "bash \{0\}": want one of ')

    def test_exit_0_after_the_program(self):
        t = edit(TEXT, "--helper $env:HELPER --reference $env:REFERENCE --known tests/windows/replay-known.json --procs 4", "--helper $env:HELPER --reference $env:REFERENCE --known tests/windows/replay-known.json --procs 4; exit 0")
        t = edit(t, "tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND\n", "tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND || true\n")
        self.planted(t, r'^END Windows test row 1: windows/"Replay the golden records": \'.*--procs 4; exit 0\': something follows the program',
                     r'^END Windows test row 2: windows/"Portable scenarios": \'.*\|\| true\': something follows')

    def test_exit_lastexitcode_not_after_the_program(self):
        t = edit(TEXT, self.ENTRY_PROG + "          exit $LASTEXITCODE\n", self.ENTRY_PROG + "          cmd /c exit 0\n          exit $LASTEXITCODE\n")
        self.planted(t, r'^END Windows test row 3: windows/"Launcher cases against the Windows entry": exit \$LASTEXITCODE at line \d+ does '
                        r'not come right after its program\'s line$',
                     r'^END Windows test row 3: windows/"Launcher cases against the Windows entry": \'python -B tools/helper-replay --cases '
                     r'--entry \$env:ENTRY --windows-routed \$flag --stub \$env:STUB\' at line \d+: its exit is dropped')

    def test_matrix_value_not_in_the_matrix(self):
        t = edit(TEXT, self.SUITE_IF, self.SUITE_IF.replace("'present'", "'presnet'"))
        self.planted(t, r'^LIVE Windows test row 3: windows/"sh shim suite under Git Bash": if "\$\{\{ !cancelled\(\) && matrix\.git_bash == \'presnet\' \}\}" never holds$')

    def test_matrix_value_case_insensitive(self):
        # GitHub compares strings case-insensitively: 'Present' holds for present
        t = edit(TEXT, self.SUITE_IF, self.SUITE_IF.replace("'present'", "'Present'"))
        self.passes_rules(t)

    def test_matrix_exclude_and_include(self):
        t = edit(TEXT, "        git_bash: [present, hidden]\n    defaults:\n      run:\n        shell: pwsh\n    env:\n      GIT_BASH: ${{ matrix.git_bash }}\n      PYTHONUTF8",
                 "        git_bash: [present, hidden]\n        exclude: [{git_bash: hidden}]\n    defaults:\n      run:\n        shell: pwsh\n    env:\n      GIT_BASH: ${{ matrix.git_bash }}\n      PYTHONUTF8")
        t = edit(t, "        git_bash: [present, hidden]\n    defaults:\n      run:\n        shell: pwsh\n    env:\n      GIT_BASH: ${{ matrix.git_bash }}\n    steps:",
                 "        git_bash: [present, hidden]\n        include: [{git_bash: wsl}]\n    defaults:\n      run:\n        shell: pwsh\n    env:\n      GIT_BASH: ${{ matrix.git_bash }}\n    steps:")
        out = self.planted(t, r"^GIT-BASH job windows: the matrix has exclude: ", r"^GIT-BASH job probes: the matrix has include: ")
        self.assertNotIn("REF ", out)

    def test_replay_filtered(self):
        t = edit(TEXT, "--helper $env:HELPER --reference $env:REFERENCE --known tests/windows/replay-known.json --procs 4", "--helper $env:HELPER --reference $env:REFERENCE --known tests/windows/replay-known.json --procs 4 --only '^AT-AC-02 '")
        t = edit(t, "tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND", "tools/helper-replay --scenarios tests/scenarios/lock-contention-8.json --rounds 1 --helper $env:HELPER")
        t = edit(t, "--windows-routed $flag --stub $env:STUB", "--windows-routed $flag --stub $env:STUB --only x")
        self.planted(t, r'^FULL Windows test row 1: windows/"Replay the golden records": --only runs part of the set$',
                     r'^FULL Windows test row 2: windows/"Portable scenarios": --rounds runs part of the set$',
                     r'^FULL Windows test row 2: windows/"Portable scenarios": file argument tests/scenarios/lock-contention-8\.json ',
                     r'^FULL Windows test row 3: windows/"Launcher cases against the Windows entry": --only runs part of the set$')

    def test_env_value_test(self):
        t = edit(TEXT, "      - name: Replay the golden records\n        if: ${{ !cancelled() }}\n",
                 "      - name: Replay the golden records\n        if: ${{ !cancelled() && env.HELPER == 'none' }}\n")
        self.planted(t, r'^LIVE Windows test row 1: windows/"Replay the golden records": if .* reads env\.\*, so the step can skip')

    def test_gone_check_missing(self):
        old = ("      - name: Check that Git Bash is gone\n        if: matrix.git_bash == 'hidden'\n        run: |\n"
               "          $git = Join-Path $env:ProgramFiles 'Git'\n          if (Test-Path $git) { throw \"$git is still there\" }\n")
        self.assertEqual(TEXT.count(old), 2)
        t = TEXT.replace(old, "      - name: Check that Git Bash is gone\n        if: matrix.git_bash == 'hidden'\n        run: |\n"
                              "          $git = Join-Path $env:ProgramFiles 'Git'\n          Write-Output (Test-Path $git)\n", 1)
        t = edit(t, "      - name: Check that Git Bash is gone\n        if: matrix.git_bash == 'hidden'\n        run: |\n"
                    "          $git = Join-Path $env:ProgramFiles 'Git'\n          if (Test-Path $git)",
                 "      - name: Look around\n        if: matrix.git_bash == 'hidden'\n        run: |\n"
                    "          $git = Join-Path $env:ProgramFiles 'Git'\n          if (Test-Path $git)")
        self.planted(t, r"^GIT-BASH job windows: \"Check that Git Bash is gone\" does not throw if Test-Path of Join-Path ",
                     r'^GIT-BASH job probes: the step after "Hide Git Bash" is not "Check that Git Bash is gone"$')

    def test_gone_check_does_not_throw_on_path(self):
        old = "          if ($left) { throw \"Git Bash is still on PATH: $(($left | ForEach-Object { $_.Source }) -join ', ')\" }\n"
        t = edit(TEXT, old, "          Write-Output $left\n", count=2)
        self.planted(t, r'^GIT-BASH job windows: "Check that Git Bash is gone" does not throw when Get-Command bash, sh, git -All still finds one ',
                     r'^GIT-BASH job probes: "Check that Git Bash is gone" does not throw when ')

    def test_case_flags_follow_the_kit(self):
        # FULL: a stub .exe only with --entry, --entry only with --windows-routed, no --test-entry yet
        t = edit(TEXT, "--cases --shell C:\\gitbash\\bin\\sh.exe\n", "--cases --shell C:\\gitbash\\bin\\sh.exe --stub $env:STUB\n")
        t = edit(t, " --windows-routed $flag --stub $env:STUB", " --stub $env:STUB --test-entry x")
        self.rules_fail(t, r'^FULL Windows test row 3: windows/"Launcher cases against the sh shim": --stub with no --entry: ',
                        r'^FULL Windows test row 3: windows/"Launcher cases against the Windows entry": --entry with no --windows-routed: ',
                        r'^FULL Windows test row 3: windows/"Launcher cases against the Windows entry": --test-entry is not a flag of the '
                        r'cases\' full run ',
                        r'^WINDOWS job windows step "Launcher cases against the sh shim": \'python -B tools/helper-replay --cases '
                        r'--shell C:\\\\gitbash\\\\bin\\\\sh\.exe --stub \$env:STUB\': want exactly ',
                        r'^WINDOWS job windows step "Launcher cases against the Windows entry": .*: want exactly ')
        # FLAG reads the case lines too
        t = edit(TEXT, "--windows-routed $flag", "--windows-routd $flag")
        self.planted(t, r'^FLAG --windows-routd in job windows step "Launcher cases against the Windows entry": not in the usage '
                        r'text of tools/helper-replay$')

    def test_entry_cases_routed_flag_and_inputs(self):
        # --windows-routed from src/native/routing.json (the kit's {windows_routed}), not a typed value
        read = "          $routed = (Get-Content src/native/routing.json -Raw | ConvertFrom-Json).windows_routed\n"
        for new in ("          $routed = $true\n", "          $routed = (Get-Content src/native/other.json -Raw | ConvertFrom-Json).windows_routed\n",
                    read + "          $routed = $env:ROUTED\n"):
            self.rules_fail(edit(TEXT, read, new), r'^WINDOWS job windows step "Launcher cases against the Windows entry": '
                                                   r'--windows-routed is not read from src/native/routing\.json: ')
        t = edit(TEXT, "          if ($routed -isnot [bool]) { throw \"src/native/routing.json: windows_routed is not true or false\" }\n", "")
        self.rules_fail(t, r'^WINDOWS job windows step "Launcher cases against the Windows entry": --windows-routed is not read ')
        t = edit(TEXT, "          $flag = [int]$routed\n", "          $flag = [int]$routed\n          $flag = 1\n")
        self.rules_fail(t, r'^WINDOWS job windows step "Launcher cases against the Windows entry": --windows-routed is not read ')
        # pwsh names ignore case and have other spellings: each plant sets the flag before its line
        for plant in ("$ROUTED = $true", "$Flag = 1", "${routed} = $true", "$script:routed = $true", "if ($true) { $routed = $true }",
                      "Set-Variable -Name routed -Value $true", "sv flag 1", "New-Variable -Name ('fl' + 'ag') -Value 1 -Force",
                      "Set-Item variable:x 1", "iex '$x = 1'"):
            t = edit(TEXT, "          $flag = [int]$routed\n", "          " + plant + "\n          $flag = [int]$routed\n")
            self.rules_fail(t, r'^WINDOWS job windows step "Launcher cases against the Windows entry": --windows-routed is not read ')
        t = edit(TEXT, "throw \"src/native/routing.json: windows_routed is not true or false\" }",
                 "throw \"x\"; $routed = $true }")
        self.rules_fail(t, r'^WINDOWS job windows step "Launcher cases against the Windows entry": --windows-routed is not read ')
        # forms that set $routed with neither word on their line passed; the
        # tail is now exact (consecutive code lines), and the listed forms fail anywhere in the step
        check = "          if ($routed -isnot [bool]) { throw \"src/native/routing.json: windows_routed is not true or false\" }\n"
        for plant in ("& ('Set-Var' + 'iable') ('rou' + 'ted') $true",
                      ". ([System.Management.Automation.ScriptBlock]::Create('$rou' + 'ted = $true'))",
                      ". $ExecutionContext.InvokeCommand.NewScriptBlock('$rou' + 'ted = $true')",
                      "$x = 1"):
            for at in (check, read):
                t = edit(TEXT, at, at + "          " + plant + "\n")
                self.rules_fail(t, r'^WINDOWS job windows step "Launcher cases against the Windows entry": --windows-routed is not read ')
        self.rules_fail(edit(TEXT, check, check + "          $x = 1\n"),
                        r'^WINDOWS job windows step "Launcher cases against the Windows entry": --windows-routed is not read .*: '
                        r'the read, the check, `\$flag = \[int\]\$routed` and the program are not consecutive code lines: ')
        # a comment line between them is not code
        self.passes_rules(edit(TEXT, check, check + "          # the flag, 0 or 1\n"))
        # the stub and the entry come from their inputs, and neither is given alone
        t = edit(TEXT, "          STUB: ${{ inputs.stub }}\n", "          STUB: tests/launcher/stub-helper\n")
        t = edit(t, "          if ($env:ENTRY -and -not $env:STUB) { throw 'an entry run needs the stub input: a stub .exe of "
                    "tests/launcher/SPEC.md §11' }\n", "")
        t = edit(t, "          if ($env:STUB -and -not $env:ENTRY) { throw 'the stub input is only for an entry run: give the entry "
                    "too, or no stub' }\n", "")
        self.rules_fail(t, r'^WINDOWS job windows step "Launcher cases against the Windows entry": env STUB is not \$\{\{ inputs\.stub \}\}$',
                        r'^WINDOWS job windows step "Launcher cases against the Windows entry": no line that throws when the entry is '
                        r'given with no stub$',
                        r'^WINDOWS job windows step "Launcher cases against the Windows entry": no line that throws when the stub is '
                        r'given with no entry$')
        # a case step gone
        t = edit(TEXT, "      - name: Launcher cases against the sh shim\n", "      - name: Shim cases\n")
        self.rules_fail(t, r'^WINDOWS job windows: no step "Launcher cases against the sh shim" runs `python -B tools/helper-replay '
                           r'--cases --shell C:\\gitbash\\bin\\sh\.exe`$')

    def test_step_conditions_matrix(self):
        for x in ("matrix.git_bash == 'presnet'", "${{ !cancelled() && matrix.git_bash == 'x' }}", "'x' == matrix.git_bash",
                  "matrix.other == 'x'"):
            self.assertEqual(CI.step_legs(x, self.JOB), ([], None), x)
        for x in ("matrix.git_bash == 'hidden'", "matrix.git_bash == 'HIDDEN'", "${{ matrix.git_bash == 'x' || true }}"):
            legs, why = CI.step_legs(x, self.JOB)
            self.assertTrue(legs, x)
        # with no matrix, matrix.K is null
        self.assertEqual(CI.step_legs("matrix.git_bash == 'x'", {}), ([], None))
        self.assertEqual(CI.step_legs("matrix.git_bash != 'x'", {})[0], [{}])

    def test_matrix_legs(self):
        job = {"strategy": {"matrix": {"git_bash": ["present", "hidden"], "os": ["a", "b"],
                                       "exclude": [{"git_bash": "hidden", "os": "b"}],
                                       "include": [{"os": "a", "extra": 1}, {"git_bash": "wsl"}]}}}
        self.assertEqual(CI.matrix_legs(job), [{"git_bash": "present", "os": "a", "extra": 1.0}, {"git_bash": "present", "os": "b"},
                                               {"git_bash": "hidden", "os": "a", "extra": 1.0}, {"git_bash": "wsl"}])

    # each of these one-change workflows passed

    ENTRY_SKIP = ('          if (-not $env:ENTRY) {\n'
                  '            Write-Output "::warning::the launcher cases against the Windows entry do not run: no entry given (the entry and its stub .exe come in round RW)"\n'
                  '            "NOT RUN (Git Bash $env:GIT_BASH): the launcher cases against the Windows entry; no entry given" | Out-File -FilePath $env:GITHUB_STEP_SUMMARY -Append -Encoding utf8\n'
                  '            exit 0\n'
                  '          }\n')
    ENTRY_PROG = "          python -B tools/helper-replay --cases --entry $env:ENTRY --windows-routed $flag --stub $env:STUB\n"
    SHIM_CASES_PROG = "          python -B tools/helper-replay --cases --shell C:\\gitbash\\bin\\sh.exe\n"
    SUITE_IF = "      - name: sh shim suite under Git Bash\n        if: ${{ !cancelled() && matrix.git_bash == 'present' }}\n"
    REPLAY = "          python -B tools/helper-replay --records tmp/golden-ci --helper $env:HELPER --reference $env:REFERENCE --known tests/windows/replay-known.json --procs 4\n          exit $LASTEXITCODE\n"
    SCEN = "          python -B tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND\n          exit $LASTEXITCODE\n"

    def test_silent_skip_inline(self):
        # B: exit 0 inside braces, no NOT RUN line
        t = edit(TEXT, self.ENTRY_SKIP, "          if (-not $env:ENTRY) { exit 0 }\n")
        self.planted(t, r'^END Windows test row 3: windows/"Launcher cases against the Windows entry": exit 0 at line 3 with no NOT RUN line ')

    def test_silent_skip_comment(self):
        # C: a trailing comment on the exit 0 line
        t = edit(TEXT, self.ENTRY_SKIP, "          if (-not $env:ENTRY) {\n            exit 0  # nothing to run\n          }\n")
        self.planted(t, r'^END Windows test row 3: windows/"Launcher cases against the Windows entry": exit 0 at line 4 with no NOT RUN line ')

    def test_silent_skip_return(self):
        # D: return ends the dot-sourced script with no NOT RUN line
        t = edit(TEXT, self.ENTRY_SKIP, "          if (-not $env:ENTRY) { return }\n")
        self.planted(t, r'^END Windows test row 3: windows/"Launcher cases against the Windows entry": return at line 3 with no NOT RUN line ')

    def test_skip_with_not_run_on_one_line(self):
        # the one-line form with the NOT RUN write before the exit is a skip that shows
        t = edit(TEXT, self.ENTRY_SKIP, '          if (-not $env:ENTRY) { "NOT RUN (Git Bash $env:GIT_BASH): the launcher cases; no entry" '
                                       '| Out-File -FilePath $env:GITHUB_STEP_SUMMARY -Append -Encoding utf8; exit 0 }\n')
        self.passes_rules(t)

    def test_second_program_drops_the_exit(self):
        # A: a second program after the replay: the step's exit is the second one's
        t = edit(TEXT, self.REPLAY, "          python -B tools/helper-replay --records tmp/golden-ci --helper $env:HELPER --reference $env:REFERENCE --known tests/windows/replay-known.json --procs 4\n"
                                    "          python -B tools/helper-replay --cases --check\n")
        self.planted(t, r'^END Windows test row 1: windows/"Replay the golden records": \'python -B tools/helper-replay --records '
                        r'tmp/golden-ci --helper \$env:HELPER --reference \$env:REFERENCE --known tests/windows/replay-known\.json --procs 4\' at line 9: its exit is dropped')

    def test_second_program_after_exit_check_is_fine(self):
        t = edit(TEXT, self.REPLAY, "          python -B tools/helper-replay --records tmp/golden-ci --helper $env:HELPER --reference $env:REFERENCE --known tests/windows/replay-known.json --procs 4\n"
                                    "          if ($LASTEXITCODE) { exit $LASTEXITCODE }\n"
                                    "          python -B tools/windows-ci --check\n")
        self.passes_rules(t)

    def test_start_process(self):
        # Q: the program runs apart from the step
        t = edit(TEXT, self.SCEN, "          Start-Process -NoNewWindow python -ArgumentList \"-B tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND\"\n")
        self.planted(t, r'^END Windows test row 2: windows/"Portable scenarios": .* Start-Process runs the program apart from the step')

    def test_exit_with_a_variable(self):
        t = edit(TEXT, self.SCEN, "          python -B tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND\n          exit $code\n")
        self.planted(t, r'^END Windows test row 2: windows/"Portable scenarios": exit \$code at line \d+: this check cannot tell')

    def test_helper_env_typo(self):
        # F: HELPER is never set, so both rows would skip in every leg
        t = edit(TEXT, '"HELPER=$h" | Out-File', '"HELPR=$h" | Out-File')
        self.planted(t, r'^WINDOWS job windows step "Pick the helper": no line that writes "HELPER=\$h" to GITHUB_ENV$')

    def test_pick_empties_the_git_bash_leg(self):
        # G: perl with Git Bash present gives no helper
        t = edit(TEXT, "              $h = $r\n", "              $h = ''\n")
        self.planted(t, r'^WINDOWS job windows step "Pick the helper": perl does not become ')

    def test_pick_reference(self):
        # --reference: stock Perl through the sh shim in the Git Bash leg, none hidden
        t = edit(TEXT, "            $r = 'cmd=C:/gitbash/bin/bash.exe $PLUGIN/scripts/' + $name + '-store'\n",
                 "            $r = 'perl'\n")
        self.planted(t, r'^WINDOWS job windows step "Pick the helper": no \$r = \'cmd=C:/gitbash/bin/bash\.exe ')
        t = edit(TEXT, '"REFERENCE=$r" | Out-File', '"REFERENCES=$r" | Out-File')
        self.planted(t, r'^WINDOWS job windows step "Pick the helper": no line that writes "REFERENCE=\$r" to GITHUB_ENV$')
        t = edit(TEXT, "          $r = 'none'\n", "")
        self.planted(t, r'^WINDOWS job windows step "Pick the helper": no \$r = .* with \$r = \'none\' before it')
        t = edit(TEXT, " --reference $env:REFERENCE --known tests/windows/replay-known.json --procs 4", " --jobs 4")
        self.planted(t, r'^WINDOWS job windows step "Replay the golden records": .*want exactly `python -B tools/helper-replay '
                        r'--records tmp/golden-ci --helper \$env:HELPER --reference \$env:REFERENCE --known tests/windows/replay-known\.json \[--procs N\]`')

    def test_empty_helper_input_not_refused(self):
        t = edit(TEXT, "          if (-not $h) { throw 'the helper input is empty: give perl or cmd=<argv prefix>' }\n", "")
        self.planted(t, r'^WINDOWS job windows step "Pick the helper": no line that throws when the helper input is empty$')

    def test_build_native_unused(self):
        t = edit(TEXT, "          BUILD_NATIVE: ${{ inputs.build_native }}\n", "")
        t = edit(t, "          if ($env:BUILD_NATIVE -eq 'true') {\n", "          if ($false) {\n")
        self.planted(t, r'^WINDOWS job windows step "Pick the helper": env BUILD_NATIVE is not \$\{\{ inputs\.build_native \}\}$',
                     r'^WINDOWS job windows step "Pick the helper": with build_native the helper is not the build\'s own path')

    # PR #2 review finding 11: with build_native the helper only had to name the build's path (a
    # wrapper whose argument names it passed), and a CR or LF in the input wrote another GITHUB_ENV line
    NATIVE_BLOCK = ("          $native = 'cmd=$PLUGIN/scripts/native/store-windows-amd64.exe'\n"
                    "          if ($env:BUILD_NATIVE -eq 'true') {\n"
                    "            if ($h -cne $native) { throw ('build_native is set, so the helper must be exactly ' + $native + ', not ' + $h) }\n"
                    "            $h = $native\n"
                    "          }\n")
    CRLF_LINE = ("          if ($h -match '[\\r\\n]') { throw 'the helper input holds a CR or LF: give one line, perl or "
                 "cmd=<argv prefix>' }\n")

    def test_build_native_by_substring(self):
        """The form before the fix: a helper that only names the build passes"""
        old = ("          if ($env:BUILD_NATIVE -eq 'true' -and $h -notlike '*scripts/native/store-windows-amd64.exe*') "
               "{ throw ('build_native is set, so the helper must run the build (cmd=$PLUGIN/scripts/native/"
               "store-windows-amd64.exe), not ' + $h) }\n")
        t = edit(TEXT, self.NATIVE_BLOCK, old)
        self.rules_fail(t, r'^WINDOWS job windows step "Pick the helper": with build_native the helper is not the build\'s own '
                           r'path: want, on consecutive code lines, \$native = ')

    def test_build_native_keeps_the_input(self):
        for old, new in (("            $h = $native\n", ""),
                         ("            $h = $native\n", "            $h = $env:HELPER_INPUT\n"),
                         ("if ($h -cne $native) {", "if ($h -notlike '*store-windows-amd64.exe*') {"),
                         ("$native = 'cmd=$PLUGIN/scripts/native/store-windows-amd64.exe'",
                          "$native = 'cmd=C:/wrap.exe $PLUGIN/scripts/native/store-windows-amd64.exe'")):
            with self.subTest(new):
                t = edit(TEXT, self.NATIVE_BLOCK, self.NATIVE_BLOCK.replace(old, new))
                self.rules_fail(t, r'^WINDOWS job windows step "Pick the helper": with build_native the helper is not ')
        t = edit(TEXT, "          $r = 'none'\n", "          $r = 'none'\n          $h = $h + ' --x'\n")
        self.rules_fail(t, r"^WINDOWS job windows step \"Pick the helper\": `\$h = \$h \+ ' --x'` sets the helper some other way$")

    def test_helper_input_with_a_line_break(self):
        t = edit(TEXT, self.CRLF_LINE, "")
        self.rules_fail(t, r"^WINDOWS job windows step \"Pick the helper\": no `if \(\$h -match '\[\\r\\n\]'\) \{ throw \.\.\. \}` "
                           r"right after the empty check ")
        t = edit(TEXT, self.CRLF_LINE, self.CRLF_LINE.replace("[\\r\\n]", "\\n"))
        self.rules_fail(t, r"^WINDOWS job windows step \"Pick the helper\": no `if \(\$h -match ")

    # PR #2 review finding 10: claude_code_version went into npm's package spec unchecked (an alias,
    # a URL or a tarball installs other code on the runner the API key reaches)
    CC_LINE = ("          if ($env:CC_VERSION -cnotmatch '\\A(?!.*\\.(?i:tgz|tar.gz|tar)\\z)(?:latest|stable|next|[0-9]+\\.[0-9]+"
               "\\.[0-9]+(?:-[0-9A-Za-z]+"
               "(?:\\.[0-9A-Za-z]+)*)?)\\z') { throw 'claude_code_version is a version (2.1.300, 2.1.300-beta.1) or the "
               "tag latest, stable or next' }\n")

    def test_claude_code_version_unchecked(self):
        t = edit(TEXT, self.CC_LINE, "")
        self.rules_fail(t, r'^PROBES job probes step "Install Claude Code": want, on consecutive code lines, '
                           r'`if \(\$env:CC_VERSION -cnotmatch ')
        for old, new in (("\\z')", "$')"),                     # $ takes a trailing newline
                         ("-cnotmatch '\\A", "-cnotmatch '"),   # unanchored: npm:x@1.2.3 holds a version
                         ("|next|", "|next|.+|"),
                         ("(?!.*\\.(?i:tgz|tar.gz|tar)\\z)", ""),   # 2.1.300-beta.tgz: npm installs a local archive
                         ("(?i:tgz|tar.gz|tar)", "(?:tgz|tar.gz|tar)")):  # case-blind as npm: 2.1.300-beta.TGZ
            with self.subTest(new):
                t = edit(TEXT, self.CC_LINE, self.CC_LINE.replace(old, new))
                self.rules_fail(t, r'^PROBES job probes step "Install Claude Code": want, on consecutive code lines, ')
        t = edit(TEXT, self.CC_LINE + "          npm install -g", "          npm install -g")
        t = edit(t, "          claude --version\n", "          claude --version\n" + self.CC_LINE)
        self.rules_fail(t, r'^PROBES job probes step "Install Claude Code": want, on consecutive code lines, ')

    def test_claude_code_installed_elsewhere(self):
        t = edit(TEXT, "          claude --version\n",
                 "          claude --version\n      - name: Again\n        env:\n          V: ${{ inputs.claude_code_version }}\n"
                 "        run: npm install -g \"@anthropic-ai/claude-code@$env:V\"\n")
        self.rules_fail(t, r'^PROBES job probes step "Again" names the Claude Code version or package: only job probes step '
                           r'"Install Claude Code" may')
        t = edit(TEXT, "          CC_VERSION: ${{ inputs.claude_code_version }}\n", "          CC_VERSION: latest\n")
        self.rules_fail(t, r'^PROBES job probes step "Install Claude Code": env CC_VERSION is not ')

    def test_replay_without_the_empty_helper_skip(self):
        old = ("          if (-not $env:HELPER) {\n"
               "            Write-Output \"::warning::the replay does not run: no helper for this leg (helper perl needs Git Bash; give cmd=<a native helper>)\"\n"
               "            \"NOT RUN (Git Bash $env:GIT_BASH): the golden-record replay; no helper for this leg (helper perl needs Git Bash)\" | Out-File -FilePath $env:GITHUB_STEP_SUMMARY -Append -Encoding utf8\n"
               "            exit 0\n          }\n")
        t = edit(TEXT, old, "")
        self.planted(t, r'^WINDOWS job windows step "Replay the golden records": no line `if \(-not \$env:HELPER\) \{`')

    def test_helper_fixed_in_the_step(self):
        # J: the replay ignores the helper input; T: a step env HELPER over the picked one; K: --helper-b
        t = edit(TEXT, "--records tmp/golden-ci --helper $env:HELPER --reference $env:REFERENCE --known tests/windows/replay-known.json --procs 4",
                 "--records tmp/golden-ci --helper perl --reference $env:REFERENCE --known tests/windows/replay-known.json --procs 4")
        t = edit(t, "      - name: Portable scenarios\n        if: ${{ !cancelled() }}\n",
                 "      - name: Portable scenarios\n        if: ${{ !cancelled() }}\n        env:\n          HELPER: perl\n")
        t = edit(t, "tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND\n", "tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND --helper-b perl\n")
        self.planted(t, r'^WINDOWS job windows step "Replay the golden records": \'python -B tools/helper-replay --records tmp/golden-ci '
                        r'--helper perl --reference \$env:REFERENCE --known tests/windows/replay-known\.json --procs 4\': want exactly ',
                     r'^WINDOWS job windows step "Portable scenarios": sets HELPER in its env',
                     r'^FULL Windows test row 2: windows/"Portable scenarios": --helper-b gives part of the calls to another helper$')

    def test_native_build_elsewhere(self):
        t = edit(TEXT, "          path: plugin/scripts/native\n", "          path: tmp/windows-bin\n")
        self.planted(t, r'^WINDOWS job windows: the native build goes to tmp/windows-bin, want plugin/scripts/native ')

    def test_windows_job_waits_on_the_native_build(self):
        t = edit(TEXT, "needs.build-native.result != 'failure'", "needs.build-native.result == 'success'")
        self.planted(t, r'^LIVE job windows: if ".*needs\.build-native\.result == \'success\'.*" does not hold when record passed and '
                        r'build-native was skipped \(a default dispatch\), so its steps do not run then, with no NOT RUN line$')

    def test_result_typo(self):
        # E: a job result that never is: the windows job would be skipped, the run green
        t = edit(TEXT, "needs.record.result == 'success'", "needs.record.result == 'succes'")
        self.planted(t, r"^LIVE jobs/windows: if compares needs\.record\.result with 'succes', which is no job result")

    def test_or_of_false(self):
        # R
        t = edit(TEXT, self.SUITE_IF, self.SUITE_IF.replace("!cancelled() && matrix.git_bash == 'present'", "false || false"))
        self.planted(t, r'^LIVE Windows test row 3: windows/"sh shim suite under Git Bash": if "\$\{\{ false \|\| false \}\}" never holds$')

    def test_input_gate_on_a_named_step(self):
        # M: a default dispatch would never replay, with no NOT RUN line
        t = edit(TEXT, "      - name: Replay the golden records\n        if: ${{ !cancelled() }}\n",
                 "      - name: Replay the golden records\n        if: ${{ !cancelled() && inputs.build_native }}\n")
        self.planted(t, r'^LIVE Windows test row 1: windows/"Replay the golden records": if .* reads inputs\.\*')

    def test_record_failure_swallowed(self):
        # H, I, a shell and set +e on the recording
        t = edit(TEXT, 'tools/golden-record --out tmp/golden-ci --tmpdir "$t" --allow-failing-cases --native-cases -- --filter "$FILTER" --shard "$SHARD" tests/helper/cases\n',
                 'tools/golden-record --out tmp/golden-ci --tmpdir "$t" --allow-failing-cases --native-cases -- --filter "$FILTER" --shard "$SHARD" tests/helper/cases || true\n')
        t = edit(t, "    timeout-minutes: 120\n", "    timeout-minutes: 120\n    continue-on-error: true\n")
        t = edit(t, "      - name: Record the Perl suite's helper calls\n",
                 "      - name: Record the Perl suite's helper calls\n        shell: bash {0}\n")
        t = edit(t, "          perl -e 'print \"perl $^V\\n\"'\n", "          set +e\n          perl -e 'print \"perl $^V\\n\"'\n")
        self.planted(t, r"^RECORD job record: continue-on-error true: ",
                     r'^RECORD job record step "Record the Perl suite\'s helper calls": its own shell "bash \{0\}"',
                     r'^RECORD job record step "Record the Perl suite\'s helper calls": \'set \+e\': ',
                     r'^RECORD job record step "Record the Perl suite\'s helper calls": \'tools/golden-record .*\|\| true\': something follows')

    def test_record_step_continue_on_error(self):
        t = edit(TEXT, "      - name: Record the Perl suite's helper calls\n",
                 "      - name: Record the Perl suite's helper calls\n        continue-on-error: true\n")
        self.planted(t, r'^RECORD job record step "Record the Perl suite\'s helper calls": continue-on-error true: ')

    def test_file_times_not_carried(self):
        # each checkout gives its files the time of that checkout
        t = edit(TEXT, "      - name: Note the checkout's file times\n        run: python3 -B tools/windows-ci --times-write tmp/golden-ci/files.mtime\n", "")
        t = edit(t, "          python -B tools/windows-ci --times-set tmp/golden-ci/files.mtime\n",
                 "          python -B tools/windows-ci --times-set tmp/golden-ci/other.mtime\n")
        self.planted(t, r"^TIMES job record: no step runs tools/windows-ci --times-write tmp/golden-ci/files\.mtime ",
                     r"^TIMES job windows: no step runs tools/windows-ci --times-set tmp/golden-ci/files\.mtime ")

    def test_file_times_step_skippable(self):
        t = edit(TEXT, "      - name: Set the recorded file times\n        run: |\n",
                 "      - name: Set the recorded file times\n        if: inputs.build_native\n        continue-on-error: true\n        run: |\n")
        out = self.planted(t, r'^TIMES job windows step "Set the recorded file times": has an `if` "inputs\.build_native"',
                           r'^TIMES job windows step "Set the recorded file times": continue-on-error or its own shell')
        self.assertNotIn("not after the records", out)

    def test_file_times_after_the_replay(self):
        step = ("      - name: Set the recorded file times\n        run: |\n"
                "          python -B tools/windows-ci --times-set tmp/golden-ci/files.mtime\n          exit $LASTEXITCODE\n")
        t = edit(TEXT, step, "")
        t = edit(t, "      - name: Portable scenarios\n", step + "      - name: Portable scenarios\n")
        self.planted(t, r'^TIMES job windows step "Set the recorded file times": not after the records\' download and before '
                        r'"Replay the golden records"$')

    def test_gone_filter_never_matches(self):
        # L
        t = edit(TEXT, "$_.Source -match '\\\\(git|msys[^\\\\]*|mingw[^\\\\]*)\\\\'", "$_.Source -match 'NEVER-MATCHES'", count=2)
        self.planted(t, r'^GIT-BASH job windows: "Check that Git Bash is gone" does not throw when Get-Command bash, sh, git -All still '
                        r'finds one under a Git, MSYS or MinGW folder',
                     r'^GIT-BASH job probes: "Check that Git Bash is gone" does not throw ')

    def test_env_indirection_into_a_script(self):
        # N
        t = edit(TEXT, "--windows-routed $flag --stub $env:STUB", "--windows-routed $flag --stub '${{ env.STUB }}'")
        self.planted(t, r'^INJECT job windows step "Launcher cases against the Windows entry": \$\{\{ env\.STUB \}\} in the script')

    def test_job_permissions(self):
        # O
        t = edit(TEXT, "    runs-on: windows-latest\n    timeout-minutes: 30\n",
                 "    runs-on: windows-latest\n    timeout-minutes: 30\n    permissions: write-all\n")
        self.planted(t, r'^PERMISSIONS job probes: permissions "write-all", want none or contents: read alone$')

    def test_job_permissions_read_is_fine(self):
        t = edit(TEXT, "    runs-on: windows-latest\n    timeout-minutes: 30\n",
                 "    runs-on: windows-latest\n    timeout-minutes: 30\n    permissions:\n      contents: read\n")
        self.passes_rules(t)

    def test_gate_never_says_true(self):
        # P
        t = edit(TEXT, 'echo "has_key=true" >> "$GITHUB_OUTPUT"', 'echo "has_key=yes" >> "$GITHUB_OUTPUT"')
        self.planted(t, r"^PROBES job secret-gate: the has_key step never writes has_key=true ")

    # a program inside a condition, loop or scriptblock, a top-level break or
    # continue, a skipped job record or windows job, a replay that runs another mode, and the
    # Pick step or the records' download with continue-on-error passed

    WIN_IF = "    if: ${{ !cancelled() && needs.record.result == 'success' && needs.build-native.result != 'failure' }}\n"
    SHIM = "          & 'C:\\gitbash\\bin\\sh.exe' tests/launcher/shim-suite.sh\n          exit $LASTEXITCODE\n"
    NOT_TOP = r"the program is not called at the top level \(inside 1 brace\)"

    def test_program_in_a_one_line_if(self):
        # when the condition is false no program runs, and exit $LASTEXITCODE exits with $null, 0
        t = edit(TEXT, self.REPLAY, "          if ($env:GIT_BASH -ne 'hidden') { python -B tools/helper-replay --records tmp/golden-ci "
                                    "--helper $env:HELPER --reference $env:REFERENCE --known tests/windows/replay-known.json --procs 4 }\n          exit $LASTEXITCODE\n")
        self.planted(t, r'^END Windows test row 1: windows/"Replay the golden records": .* at line 9: ' + self.NOT_TOP)

    def test_scenarios_in_a_leg_condition(self):
        t = edit(TEXT, self.SCEN, "          if ($env:GIT_BASH -eq 'present') { python -B tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND }\n"
                                  "          exit $LASTEXITCODE\n")
        self.planted(t, r'^END Windows test row 2: windows/"Portable scenarios": .* at line 6: ' + self.NOT_TOP)

    def test_scenarios_in_if_false_last(self):
        t = edit(TEXT, self.SCEN, "          if ($false) { python -B tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND }\n")
        self.planted(t, r'^END Windows test row 2: windows/"Portable scenarios": .* ' + self.NOT_TOP)

    def test_program_in_an_empty_loop(self):
        t = edit(TEXT, self.SCEN, "          foreach ($i in @()) { python -B tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND }\n"
                                  "          exit $LASTEXITCODE\n")
        self.planted(t, r'^END Windows test row 2: windows/"Portable scenarios": .* ' + self.NOT_TOP)

    def test_program_in_a_scriptblock(self):
        t = edit(TEXT, self.REPLAY, "          $run = { python -B tools/helper-replay --records tmp/golden-ci --helper $env:HELPER --reference $env:REFERENCE --known tests/windows/replay-known.json --procs 4 }\n"
                                    "          exit $LASTEXITCODE\n")
        self.planted(t, r'^END Windows test row 1: windows/"Replay the golden records": .* ' + self.NOT_TOP)

    def test_program_in_a_multi_line_if(self):
        t = edit(TEXT, self.SCEN, "          if ($env:GIT_BASH -eq 'present') {\n"
                                  "            python -B tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND\n"
                                  "          }\n          exit $LASTEXITCODE\n")
        self.planted(t, r'^END Windows test row 2: windows/"Portable scenarios": .* at line 7: ' + self.NOT_TOP)

    def test_program_after_an_assignment(self):
        t = edit(TEXT, self.SCEN, "          $out = python -B tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND\n          exit $LASTEXITCODE\n")
        self.planted(t, r'^END Windows test row 2: windows/"Portable scenarios": .* the program is not called at the top level '
                        r'\(after \'\$out = python -B\'\)')

    def test_program_continued_from_the_line_before(self):
        t = edit(TEXT, self.SCEN, "          $null = `\n          python -B tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND\n"
                                  "          exit $LASTEXITCODE\n")
        self.planted(t, r'^END Windows test row 2: windows/"Portable scenarios": .* at line 7: the line before ends in \'`\'')

    def test_shim_suite_in_a_condition(self):
        t = edit(TEXT, self.SHIM, "          if ($env:GIT_BASH -eq 'hidden') { & 'C:\\gitbash\\bin\\sh.exe' tests/launcher/shim-suite.sh }\n"
                                  "          exit $LASTEXITCODE\n")
        self.planted(t, r'^END Windows test row 3: windows/"sh shim suite under Git Bash": .* at line 1: ' + self.NOT_TOP)

    def test_top_level_break_and_continue(self):
        t = edit(TEXT, self.SCEN, "          break\n" + self.SCEN)
        t = edit(t, self.SHIM, "          continue\n" + self.SHIM)
        self.planted(t, r'^END Windows test row 2: windows/"Portable scenarios": break at line 6 with no NOT RUN line ',
                     r'^END Windows test row 2: windows/"Portable scenarios": break at line 6 is at the top level, before the program',
                     r'^END Windows test row 3: windows/"sh shim suite under Git Bash": continue at line 1 with no NOT RUN line ')

    def test_environment_exit(self):
        t = edit(TEXT, self.REPLAY, "          if ($env:GIT_BASH -eq 'x') { [Environment]::Exit(0) }\n" + self.REPLAY)
        self.planted(t, r'^END Windows test row 1: windows/"Replay the golden records": \[Environment\]::Exit\(0\) at line 9 with no NOT RUN line ')

    def test_skip_always_before_the_program(self):
        # a NOT RUN line, then exit 0 at the top level: the skip shows, but the program never runs
        t = edit(TEXT, self.SCEN, '          "NOT RUN: scenarios" | Out-File -FilePath $env:GITHUB_STEP_SUMMARY -Append -Encoding utf8; exit 0\n'
                                  + self.SCEN)
        self.planted(t, r'^END Windows test row 2: windows/"Portable scenarios": exit at line 6 is at the top level, before the program: '
                        r'the program never runs$')

    def test_windows_job_waits_on_a_skipped_build(self):
        # the implicit success() skips job windows when build-native is skipped: a default dispatch
        want = (r"^LIVE job windows: if {} does not hold when record passed and build-native was skipped \(a default "
                r"dispatch\), so its steps do not run then, with no NOT RUN line$")
        for new, shown in (("    if: ${{ needs.record.result == 'success' && needs.build-native.result != 'failure' }}\n",
                            r'"\$\{\{ needs\.record\.result == \'success\' && needs\.build-native\.result != \'failure\' \}\}"'),
                           ("    if: needs.record.result == 'success'\n", r'"needs\.record\.result == \'success\'"'),
                           ("    if: ${{ success() && needs.record.result == 'success' }}\n",
                            r'"\$\{\{ success\(\) && needs\.record\.result == \'success\' \}\}"'),
                           ("    if: ${{ !cancelled() && needs.record.result == 'success' && needs.build-native.result != 'skipped' }}\n",
                            r'".*!= \'skipped\' \}\}"')):
            self.planted(edit(TEXT, self.WIN_IF, new), want.format(shown))
        # no `if` at all is the implicit success(): it does not hold when build-native is skipped
        self.planted(edit(TEXT, self.WIN_IF, ""), want.format("missing"), r'^PIN job windows: if is missing, the pinned form has it ')
        self.assertNotIn("LIVE job windows", self.planted(edit(TEXT, self.WIN_IF, "    if: ${{ always() }}\n"), r"^PIN job windows: if "))

    def test_windows_job_always_is_fine(self):
        t = edit(TEXT, self.WIN_IF, "    if: ${{ always() && needs.record.result == 'success' }}\n")
        self.passes_rules(t)

    def test_record_job_skippable(self):
        for new, shown in (("false", "false"), ("inputs.run_probes", r'"inputs\.run_probes"'),
                           ("inputs.build_native", r'"inputs\.build_native"')):
            t = edit(TEXT, "    runs-on: ubuntu-22.04\n", "    if: {}\n    runs-on: ubuntu-22.04\n".format(new))
            self.planted(t, r"^RECORD job record: if {}: it must run on every dispatch ".format(shown))
        t = edit(TEXT, "    runs-on: ubuntu-22.04\n", "    needs: [build-native]\n    runs-on: ubuntu-22.04\n")
        self.planted(t, r"^RECORD job record: needs build-native: a skipped needed job would skip it")

    def test_record_job_status_if_is_fine(self):
        t = edit(TEXT, "    runs-on: ubuntu-22.04\n", "    if: ${{ !cancelled() }}\n    runs-on: ubuntu-22.04\n")
        self.passes_rules(t)

    def test_replay_runs_another_mode(self):
        # helper-replay's main() takes --selftest, then --scenarios, then --cases before the records
        want = r'^WINDOWS job windows step "{}": \'{}\': want exactly '
        line = "python -B tools/helper-replay --records tmp/golden-ci --helper $env:HELPER --reference $env:REFERENCE --known tests/windows/replay-known.json --procs 4"
        for extra in (" --selftest", " --cases", " --plugin tmp/other-plugin", " --records tmp/empty"):
            t = edit(TEXT, line + "\n", line + extra + "\n")
            self.planted(t, want.format("Replay the golden records", re.escape(line + extra)))
        t = edit(TEXT, "tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND\n", "tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND --selftest\n")
        self.planted(t, want.format("Portable scenarios", re.escape("python -B tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND --selftest")))

    def test_cases_run_another_mode(self):
        t = edit(TEXT, "--windows-routed $flag --stub $env:STUB", "--windows-routed $flag --stub $env:STUB --selftest --plugin x")
        self.planted(t, r'^FULL Windows test row 3: windows/"Launcher cases against the Windows entry": --selftest is not a flag of the '
                        r'cases\' full run ',
                     r'^FULL Windows test row 3: windows/"Launcher cases against the Windows entry": --plugin is not a flag of the cases\' '
                     r'full run ')

    def test_pick_and_download_cannot_fail(self):
        # HELPER never written: the replay and the scenarios write NOT RUN, and the job is green
        t = edit(TEXT, "      - name: Pick the helper\n", "      - name: Pick the helper\n        continue-on-error: true\n")
        t = edit(t, "      - name: Download the records\n", "      - name: Download the records\n        continue-on-error: true\n")
        self.planted(t, r'^WINDOWS job windows step "Pick the helper": continue-on-error true or its own shell null: ',
                     r'^WINDOWS job windows step "Download the records": continue-on-error true or its own shell null: ')
        t = edit(TEXT, "      - name: Pick the helper\n", "      - name: Pick the helper\n        shell: bash\n")
        self.planted(t, r'^WINDOWS job windows step "Pick the helper": continue-on-error null or its own shell "bash": ')

    def test_pick_with_an_if(self):
        t = edit(TEXT, "      - name: Pick the helper\n", "      - name: Pick the helper\n        if: matrix.git_bash == 'present'\n")
        self.planted(t, r'^WINDOWS job windows step "Pick the helper": has an `if` "matrix\.git_bash == \'present\'": it must run in every leg$')

    def test_windows_job_reads_an_input(self):
        t = edit(TEXT, self.WIN_IF, "    if: ${{ !cancelled() && needs.record.result == 'success' && inputs.helper != '' }}\n")
        self.planted(t, r'^LIVE job windows: if ".*inputs\.helper != \'\'.*" reads inputs\.\*, so a dispatch can skip its steps with no '
                        r'NOT RUN line \(this check gives it only needs\.build-native\.result, needs\.record\.result and the status '
                        r'functions\)$')

    def test_times_step_runs_more(self):
        old = "          python -B tools/windows-ci --times-set tmp/golden-ci/files.mtime\n          exit $LASTEXITCODE\n"
        t = edit(TEXT, old, old.replace("          exit $LASTEXITCODE\n", "          if ($LASTEXITCODE) { exit $LASTEXITCODE }\n"
                                                                     "          Write-Output done\n"))
        self.planted(t, r'^TIMES job windows step "Set the recorded file times": runs more than tools/windows-ci --times-set ')


    # four majors, plus the replay's --reference, the
    # recording's --allow-failing-cases and the pins (an allowlist)

    SH = "          & 'C:\\gitbash\\bin\\sh.exe' tests/launcher/shim-suite.sh\n"
    PROBE_RUN = "        run: ./tests/windows/probes/run-probes.ps1\n"

    def test_named_step_runs_no_program(self):
        # the sh shim suite and the probes were not checked to run their program at all
        t = edit(TEXT, self.SH, "          Write-Output 'sh shim suite'\n")
        t = edit(t, self.PROBE_RUN, "        run: Write-Output probes\n")
        self.planted(t, r'^END Windows test row 3: windows/"sh shim suite under Git Bash": runs no tools/ or tests/ program ',
                     r'^END Windows test row 4: probes/"Run the probes": runs no tools/ or tests/ program ',
                     r'^PIN windows/"sh shim suite under Git Bash": run line 1 is ',
                     r'^PIN probes/"Run the probes": run line 1 is ')
        # the row 6 steps change the machine and run no program: that is no END line
        code, out = run(["--check"])
        self.assertNotIn("runs no tools/", out)

    def test_quoted_program_path(self):
        # a quoted path hid the program from END, so a program inside a condition passed
        for new in ("          if ($env:GIT_BASH -eq 'x') { & 'C:\\gitbash\\bin\\sh.exe' 'tests/launcher/shim-suite.sh' }\n",
                    "          if ($false) { & \"tests/launcher/shim-suite.sh\" }\n"):
            self.planted(edit(TEXT, self.SH, new),
                         r'^END Windows test row 3: windows/"sh shim suite under Git Bash": .* the program is not called at the top '
                         r'level \(inside 1 brace\)')
        t = edit(TEXT, self.PROBE_RUN, "        run: if ($false) { & './tests/windows/probes/run-probes.ps1' }\n")
        self.planted(t, r'^END Windows test row 4: probes/"Run the probes": .* the program is not called at the top level \(inside 1 brace\)')
        t = edit(TEXT, self.ENTRY_PROG, "          if ($flag) { python -B 'tools/helper-replay' --cases --entry $env:ENTRY --windows-routed $flag --stub $env:STUB }\n")
        self.planted(t, r'^END Windows test row 3: windows/"Launcher cases against the Windows entry": .* the program is not called at the top '
                        r'level \(inside 1 brace\)')
        # a program run through a variable: the line that names it is no program line
        t = edit(TEXT, self.SH, "          $t = 'tests/launcher/shim-suite.sh'\n          if ($false) { & 'C:\\gitbash\\bin\\sh.exe' $t }\n")
        self.planted(t, r'^END Windows test row 3: windows/"sh shim suite under Git Bash": "\$t = \'tests/launcher/shim-suite\.sh\'" at line 1: '
                        r'the program is not called at the top level')
        t = edit(TEXT, self.SH, "          $t = \"x tests/launcher/shim-suite.sh\"; & 'C:\\gitbash\\bin\\sh.exe' tests/launcher/shim-suite.sh\n")
        self.planted(t, r'^END Windows test row 3: windows/"sh shim suite under Git Bash": .* at line 1: the program is not called at the top level')
        # a program in a longer string (Invoke-Expression, Start-Process -ArgumentList) is not seen run
        t = edit(TEXT, self.ENTRY_PROG, "          if ($false) { Invoke-Expression \"python -B tools/helper-replay --cases\" }\n" + self.ENTRY_PROG)
        self.planted(t, r'^END Windows test row 3: windows/"Launcher cases against the Windows entry": .*Invoke-Expression.* names '
                        r'tools/helper-replay but is no program line')
        # a document path in a NOT RUN line is no program
        self.assertFalse(CI.program_named('"NOT RUN: no stub .exe given (tests/launcher/SPEC.md §11)"'))
        self.assertEqual(CI.bare("& 'tests/launcher/shim-suite.sh' # c"), "& tests/launcher/shim-suite.sh")

    def test_windows_job_skippable_other_ways(self):
        # any `if` with !cancelled() as an && part passed, so another part could skip it
        for new, want in (("!cancelled() && needs.record.result == 'success' && github.event_name == 'push'", r"reads github\.\*"),
                          ("!cancelled() && needs.record.result == 'success' && vars.WINDOWS == 'on'", r"reads vars\.\*"),
                          ("!cancelled() && needs.record.result == 'success' && needs.build-native.result == 'skipped'",
                           r"does not hold when record and build-native passed"),
                          ("always() && needs.record.result == 'success' && needs.build-native.result != 'skipped'",
                           r"does not hold when record passed and build-native was skipped")):
            t = edit(TEXT, self.WIN_IF, "    if: ${{ " + new + " }}\n")
            self.planted(t, r'^LIVE job windows: if ".*" ' + want)
        t = edit(TEXT, self.WIN_IF, "    if: ${{ !cancelled() }} && false\n")
        self.planted(t, r'^LIVE job windows: if "\$\{\{ !cancelled\(\) \}\} && false": \$\{\{ \}\} inside other text: GitHub reads '
                        r'that as a string, which is always true$')
        self.passes_rules(edit(TEXT, self.WIN_IF, "    if: ${{ always() && needs.record.result == 'success' }}\n"))

    def test_named_step_if_never_in_a_green_job(self):
        # failure() and cancelled() passed as status functions; in a green job they are false
        for new in ("${{ failure() }}", "${{ cancelled() }}", "${{ failure() && matrix.git_bash == 'present' }}", "${{ !always() }}"):
            t = edit(TEXT, "      - name: Replay the golden records\n        if: ${{ !cancelled() }}\n",
                     "      - name: Replay the golden records\n        if: " + new + "\n")
            self.planted(t, r'^LIVE Windows test row 1: windows/"Replay the golden records": if "' + re.escape(new) + r'" never holds$',
                         r'^PIN windows/"Replay the golden records": if ')
        self.passes_rules(edit(TEXT, "      - name: Replay the golden records\n        if: ${{ !cancelled() }}\n",
                               "      - name: Replay the golden records\n        if: ${{ cancelled() || matrix.git_bash != 'none' }}\n"))

    def test_probes_and_gate_conditions(self):
        t = edit(TEXT, "    if: needs.secret-gate.outputs.has_key == 'true'\n", "    if: needs.secret-gate.outputs.has_key == 'yes'\n")
        self.planted(t, r'^LIVE job probes: if "needs\.secret-gate\.outputs\.has_key == \'yes\'" never holds \(secret-gate found the '
                        r'API-key secret\), so its steps never run$')
        t = edit(TEXT, "    if: inputs.run_probes\n", "    if: inputs.run_probes && false\n")
        self.planted(t, r'^PROBES job secret-gate: if "inputs\.run_probes && false" never holds \(run_probes is set\)')

    def test_record_allow_failing_cases(self):
        # the recording passes --allow-failing-cases and records the whole suite
        rec = 'tools/golden-record --out tmp/golden-ci --tmpdir "$t" --allow-failing-cases --native-cases -- --filter "$FILTER" --shard "$SHARD" tests/helper/cases\n'
        t = edit(TEXT, rec, rec.replace(" --allow-failing-cases", ""))
        self.planted(t, r'^RECORD job record step "Record the Perl suite\'s helper calls": tools/golden-record without '
                        r'--allow-failing-cases: ', r'^PIN record/"Record the Perl suite\'s helper calls": run line 9 is ')
        t = edit(TEXT, rec, rec.replace("\n", " -- --filter '^R-1'\n"))
        self.planted(t, r'^RECORD job record step "Record the Perl suite\'s helper calls": tools/golden-record passes arguments to '
                        r'run\.pl after -- that are not ')

    def test_env_written_by_another_step(self):
        # a later step emptying HELPER through GITHUB_ENV (a leftover of earlier plants)
        t = edit(TEXT, "      - name: Replay the golden records\n",
                 "      - name: Clear\n        run: '\"HELPER=\" | Out-File -FilePath $env:GITHUB_ENV -Append'\n"
                 "      - name: Replay the golden records\n")
        self.planted(t, r'^ENV job windows step "Clear": writes GITHUB_ENV or GITHUB_PATH: only "Pick the helper" and "Hide Git '
                        r'Bash" may')

    # the pins

    def test_pinned_step_changes(self):
        t = edit(TEXT, "      - name: Replay the golden records\n        if: ${{ !cancelled() }}\n",
                 "      - name: Replay the golden records\n        if: ${{ !cancelled() }}\n        working-directory: plugin\n"
                 "        timeout-minutes: 0\n")
        t = edit(t, "          python -B tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND\n",
                 "          python -B tools/helper-replay  --scenarios   --helper $env:HELPER\n")   # spaces too: compared exactly
        t = edit(t, '          PROBE_OUT: tmp/probes\n', '          PROBE_OUT: tmp/elsewhere\n')
        out = self.planted(t, r'^PIN windows/"Replay the golden records": working-directory is set \(plugin\), the pinned form has none$',
                           r'^PIN windows/"Replay the golden records": timeout-minutes is set \(0\), the pinned form has none$',
                           r'^PIN probes/"Run the probes": env\.PROBE_OUT is tmp/elsewhere, the pinned form is tmp/probes$',
                           r'^PIN windows/"Portable scenarios": run line 6 is ')
        # trailing whitespace and trailing blank lines are all a run may differ in
        t = edit(TEXT, "          python -B tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND\n",
                 "          python -B tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND   \n")
        code, out = run(["--check", "--file", self.write(t)])
        self.assertEqual(code, 0, out)

    def test_pinned_job_changes(self):
        t = edit(TEXT, "    timeout-minutes: 300\n", "    timeout-minutes: 0\n")
        t = edit(t, "      GIT_BASH: ${{ matrix.git_bash }}\n      PYTHONUTF8: \"1\"\n", "      GIT_BASH: hidden\n      PYTHONUTF8: \"1\"\n")
        t = edit(t, "  secret-gate:\n", "  extra:\n    runs-on: ubuntu-latest\n    timeout-minutes: 5\n    steps:\n"
                                         "      - run: echo hi\n\n  secret-gate:\n")
        self.planted(t, r'^PIN job windows: timeout-minutes is 0, the pinned form is 300$',
                     r'^PIN job windows: env\.GIT_BASH is hidden, the pinned form is \$\{\{ matrix\.git_bash \}\}$',
                     r'^PIN job extra: not in the pinned form \(tools/lib/windows-ci-pin\.yml\)')
        # the same condition written another way passes the rules, and is a pin change (compared exactly)
        t = edit(TEXT, self.WIN_IF, "    if: \"!cancelled() && (needs.record.result == 'success') && needs.build-native.result != 'failure'\"\n")
        self.passes_rules(t)
        self.assertRegex(run(["--check", "--file", self.write(t)])[1], r"(?m)^PIN job windows: if is ")

    def test_pinned_names(self):
        t = edit(TEXT, "      - name: Show the shells and Perls on PATH\n        run: |\n          Get-Command bash, sh, perl, git -All "
                       "-ErrorAction SilentlyContinue | Format-Table -AutoSize Name, Source\n          Write-Output",
                 "      - name: Replay the golden records\n        run: |\n          Get-Command bash, sh, perl, git -All "
                 "-ErrorAction SilentlyContinue | Format-Table -AutoSize Name, Source\n          Write-Output")
        self.planted(t, r'^PIN job windows: 2 steps are named "Replay the golden records": a pinned name must be one step$')
        # a renamed step: the pinned one is gone, the new one is added
        t = edit(TEXT, "      - name: Launcher cases, static check\n", "      - name: Static check\n")
        self.planted(t, r'^PIN windows/"Static check": not in the pinned form \(an added step\)$',
                     r'^PIN job windows: the pinned step 13 \(name Launcher cases, static check\) is not in the workflow ')

    # a pwsh block comment hid code from PIN and END, and the pins
    # matched steps by name only (order, other steps and top-level keys were free)

    REPLAY_PROG = ("          python -B tools/helper-replay --records tmp/golden-ci --helper $env:HELPER --reference $env:REFERENCE "
                   "--known tests/windows/replay-known.json --procs 4\n")

    def rules_fail(self, text, *want):
        """The rules alone (no pins) refuse this form, with these lines."""
        out = io.StringIO()
        code = CI.check(REPO, self.write(text), out, pinned=False)
        self.assertEqual(code, 1, out.getvalue())
        for w in want:
            self.assertRegex(out.getvalue(), "(?m)" + w)
        return out.getvalue()

    def test_inline_block_comment_then_exit(self):
        # plant (a): `<# skip #> exit 0` before the program; pwsh runs the exit 0
        for step, old in (("Replay the golden records", self.REPLAY_PROG),
                          ("Portable scenarios", "          python -B tools/helper-replay --scenarios --helper $env:HELPER --helper-kind $env:HELPER_KIND\n"),
                          ("sh shim suite under Git Bash", self.SH)):
            t = edit(TEXT, old, "          <# skip #> exit 0\n" + old)
            want = (r'^SCRIPT job windows step "{}": line \d+ has <#: a pwsh block comment '.format(re.escape(step)),
                    r'^END Windows test row \d: windows/"{}": exit at line \d+ is at the top level, before the program'.format(re.escape(step)))
            self.planted(t, *want, r'^PIN windows/"{}": run line \d+ is \'<# skip #> exit 0\''.format(re.escape(step)))
            self.rules_fail(t, *want)

    def test_inline_block_comment_in_pick(self):
        # plant (b): `<# x #> $h = ''` empties the helper; the replay then writes NOT RUN, green
        old = '          "HELPER=$h" | Out-File -FilePath $env:GITHUB_ENV -Append -Encoding utf8\n'
        t = edit(TEXT, old, "          <# x #> $h = ''\n" + old)
        # its line in the step's run (the run starts after `run: |`)
        step = TEXT[TEXT.index("      - name: Pick the helper\n"):].split("\n")
        n = step.index(old.rstrip("\n")) - step.index("        run: |")
        self.planted(t, r'^SCRIPT job windows step "Pick the helper": line %d has <#' % n,
                     r'^PIN windows/"Pick the helper": run line %d is ' % n)
        self.rules_fail(t, r'^SCRIPT job windows step "Pick the helper": line %d has <#' % n)

    def test_block_comment_over_the_program(self):
        # plant (c): `<# a #> <#` opens a block over the pinned program lines, `# #>` closes it
        old = self.REPLAY_PROG + "          exit $LASTEXITCODE\n"
        t = edit(TEXT, old, "          <# a #> <#\n" + old + "          # #>\n")
        self.planted(t, r'^SCRIPT job windows step "Replay the golden records": line 9 has <#',
                     r'^PIN windows/"Replay the golden records": run line 9 is \'<# a #> <#\'')
        self.rules_fail(t, r'^SCRIPT job windows step "Replay the golden records": line 9 has <#')
        # the block-comment close on its own line, code after it
        t = edit(TEXT, self.REPLAY_PROG, "          <#\n          note\n          #> exit 0\n" + self.REPLAY_PROG)
        self.rules_fail(t, r'^SCRIPT job windows step "Replay the golden records": line 9 has <#',
                        r'^END Windows test row 1: windows/"Replay the golden records": exit at line \d+ is at the top level')
        # a line that holds <# stays a code line (it is not dropped as a comment)
        self.assertEqual(CI.code_lines("<# a #> exit 0\n# c\n\nx\n#> y"), ["<# a #> exit 0", "x", "#> y"])
        self.assertEqual(CI.bare("<# a #> exit 0 # c"), "  exit 0")
        self.assertEqual(CI.bare("#> exit 0"), " exit 0")
        self.assertEqual(CI.bare("python x <# a"), "python x")

    def test_string_over_lines(self):
        # a string that runs on: its line that starts with # is no comment, and `; exit 0` runs
        t = edit(TEXT, self.REPLAY_PROG, "          $n = \"a\n          #\"; exit 0; $m = 'b\n          c'\n" + self.REPLAY_PROG)
        self.rules_fail(t, r'^SCRIPT job windows step "Replay the golden records": a string at line 9 runs on to the next line',
                        r'^SCRIPT job windows step "Replay the golden records": a string at line 10 runs on to the next line')
        t = edit(TEXT, self.REPLAY_PROG, "          $n = @'\n          # x\n          '@\n" + self.REPLAY_PROG)
        self.rules_fail(t, r'^SCRIPT job windows step "Replay the golden records": a string at line 9 runs on')
        t = edit(TEXT, self.REPLAY_PROG, "          Write-Output ‘x\n" + self.REPLAY_PROG)
        self.rules_fail(t, r'^SCRIPT job windows step "Replay the golden records": line 9 has U\+2018: pwsh reads it as a quote')
        t = edit(TEXT, "      - name: Launcher cases against the Windows entry\n", "      - name: Launcher cases against the Windows entry\n        shell: python\n")
        self.rules_fail(t, r'^SCRIPT job windows step "Launcher cases against the Windows entry": shell "python": this check reads only ')

    def test_open_strings(self):
        o = CI.open_strings
        self.assertEqual(o("a 'b' \"c`\"d\" 'it''s' # don't\nx", True), [])
        self.assertEqual(o("# it's\necho 'a'\n", False), [])
        self.assertEqual(o("a `\n'b'", True), [])                 # a line continuation, no string
        self.assertEqual(o("x = 'a\nb'\ny \"c\n\nd\"", True), [1, 3])
        self.assertEqual(o("echo \"a\\\"\nb\"", False), [1])
        self.assertEqual(o("echo 'a\\'\n", False), [])            # bash: no escape inside '...'
        self.assertEqual(o("echo \"x`\n y\"", True), [1])          # an escaped newline inside a string
        self.assertEqual(o("'open", True), [1])

    def test_steps_moved_or_added(self):
        # the hiding steps moved after the tests: the hidden leg tests with Git Bash present
        hide = TEXT[TEXT.index("      - name: Hide Git Bash\n"):TEXT.index("      - name: Show the shells and Perls on PATH\n")]
        put = "          exit $LASTEXITCODE\n      - name: Put Git Bash back\n"
        t = edit(edit(TEXT, "Write-Output \"helper: $h (kind $kind); reference: $r\"\n" + hide, "Write-Output \"helper: $h (kind $kind); reference: $r\"\n"),
                 put, "          exit $LASTEXITCODE\n" + hide + "      - name: Put Git Bash back\n")
        for name, n in (("Replay the golden records", 1), ("Portable scenarios", 2), ("Launcher cases against the sh shim", 3),
                        ("Launcher cases against the Windows entry", 3)):
            self.rules_fail(t, r'^GIT-BASH job windows: "{}" \(Windows test row {}\) comes before "Hide Git Bash" and "Check that Git '
                               r'Bash is gone", so it runs with Git Bash present in the hidden leg$'.format(name, n))
        self.planted(t, r'^PIN windows/"Hide Git Bash": step \d+ of job windows, the pinned form has it at step 8 \(a moved step\)$')
        # the same in job probes, after "Run the probes"
        p0 = TEXT.index("  probes:\n")
        tail = TEXT[p0:]
        ph = tail[tail.index("      - name: Hide Git Bash\n"):tail.index("      - name: Show the shells and Perls on PATH\n")]
        tail = tail.replace(ph, "", 1)
        tail = tail.replace("      - name: Put Git Bash back\n", ph + "      - name: Put Git Bash back\n", 1)
        t = TEXT[:p0] + tail
        self.rules_fail(t, r'^GIT-BASH job probes: "Run the probes" \(Windows test row 4\) comes before "Hide Git Bash"')
        self.planted(t, r'^PIN probes/"Hide Git Bash": step 8 of job probes, the pinned form has it at step 5 \(a moved step\)$')
        # an added step before the replay (it could empty or trim the records), and one in job record
        t = edit(TEXT, "      - name: Replay the golden records\n",
                 "      - name: Tidy\n        run: Write-Output tidy\n      - name: Replay the golden records\n")
        t = edit(t, "      - name: Note the checkout's file times\n",
                 "      - name: Trim\n        run: echo trim\n      - name: Note the checkout's file times\n")
        self.planted(t, r'^PIN windows/"Tidy": not in the pinned form \(an added step\)$',
                     r'^PIN record/"Trim": not in the pinned form \(an added step\)$')
        # an unnamed step changed, and a step that builds GITHUB_ENV's name at run time (ENV misses it)
        t = edit(TEXT, "    steps:\n      - uses: actions/checkout@v4\n      - uses: actions/setup-python@v5\n",
                 "    steps:\n      - uses: actions/checkout@v4\n        with:\n          ref: main\n      - uses: actions/setup-python@v5\n")
        old = "          Write-Output \"Program Files\\Git exists"
        t = edit(t, old, "          $f = (Get-ChildItem env: | Where-Object Name -like 'GITHUB_E*V').Value; 'HELPER=' | Out-File "
                         "-FilePath $f -Append\n" + old)
        out = self.planted(t, r'^PIN job windows step 1 \(uses actions/checkout@v4\): with is set \(\{"ref": "main"\}\), the pinned '
                              r'form has none$',
                           r'^PIN windows/"Show the shells and Perls on PATH": run line 2 is ')
        self.assertNotIn("ENV ", out)
        # an unpinned step's continue-on-error was free
        t = edit(TEXT, "      - name: Launcher cases, static check\n        if: ${{ !cancelled() }}\n",
                 "      - name: Launcher cases, static check\n        if: ${{ !cancelled() }}\n        continue-on-error: true\n")
        self.planted(t, r'^PIN windows/"Launcher cases, static check": continue-on-error is set \(true\), the pinned form has none$')

    def test_comment_and_blank_lines_are_pinned(self):
        # PIN reads every line of a run: a comment or a blank line added is a pin change
        t = edit(TEXT, self.REPLAY_PROG, "          # note\n" + self.REPLAY_PROG)
        self.planted(t, r'^PIN windows/"Replay the golden records": run line 9 is \'# note\', the pinned form is ')
        t = edit(TEXT, self.REPLAY_PROG, "\n" + self.REPLAY_PROG)
        self.planted(t, r'^PIN windows/"Replay the golden records": run line 9 is \'\', the pinned form is ')

    def test_git_hidden_only_in_hide_and_put_back(self):
        old = "          Write-Output \"Program Files\\Git exists"
        t = edit(TEXT, old, "          Rename-Item -Path (Join-Path $env:ProgramFiles 'Git.hidden') -NewName 'Git'\n" + old)
        self.rules_fail(t, r'^GIT-BASH job windows step "Show the shells and Perls on PATH": names Git\.hidden: only "Hide Git '
                           r'Bash" and "Put Git Bash back" may')

    def test_top_level_keys_pinned(self):
        for new, want in (("env:\n  PYTHONPATH: tmp\n", r'^PIN workflow: env is set \(\{"PYTHONPATH": "tmp"\}\), the pinned form has none$'),
                          ("defaults:\n  run:\n    working-directory: plugin\n", r'^PIN workflow: defaults is set '),
                          ("concurrency: x\n", r'^PIN workflow: concurrency is set \(x\), the pinned form has none$')):
            t = edit(TEXT, "permissions:\n  contents: read\n", "permissions:\n  contents: read\n\n" + new)
            self.planted(t, want)
        t = edit(TEXT, "        type: boolean\n        default: false\n      run_probes:\n",
                 "        type: boolean\n        default: true\n      run_probes:\n")
        self.planted(t, r'^PIN workflow: on\.workflow_dispatch\.inputs\.rulings\.default is true, the pinned form is '
                        r'false$')

    def test_build_native_is_pinned(self):
        t = edit(TEXT, "--target windows-amd64 --out tmp/windows-bin", "--target windows-arm64 --out tmp/windows-bin")
        self.planted(t, r'^PIN build-native/"Build store-windows-amd64\.exe": run')

    def test_named_step_legs(self):
        # the replay only in the hidden leg, where helper perl gives no HELPER: it would never run
        t = edit(TEXT, "      - name: Replay the golden records\n        if: ${{ !cancelled() }}\n",
                 "      - name: Replay the golden records\n        if: ${{ !cancelled() && matrix.git_bash == 'hidden' }}\n")
        self.rules_fail(t, r'^LIVE Windows test row 1: windows/"Replay the golden records": with if ".*" it runs in the git_bash legs '
                           r'hidden, want present, hidden \(STEP_LEGS\)$')
        # the sh shim suite in both legs (Git Bash hidden: no sh)
        t = edit(TEXT, self.SUITE_IF, "      - name: sh shim suite under Git Bash\n        if: ${{ !cancelled() }}\n")
        self.rules_fail(t, r'^LIVE Windows test row 3: windows/"sh shim suite under Git Bash": with if ".*" it runs in the git_bash legs '
                           r'present, hidden, want present \(STEP_LEGS\)$')
        # the shim's cases in both legs, the entry's only with Git Bash (the kit's cases-sh and cases-entry legs)
        t = edit(TEXT, "      - name: Launcher cases against the sh shim\n        if: ${{ !cancelled() && matrix.git_bash == 'present' }}\n",
                 "      - name: Launcher cases against the sh shim\n        if: ${{ !cancelled() }}\n")
        t = edit(t, "      - name: Launcher cases against the Windows entry\n        if: ${{ !cancelled() }}\n",
                 "      - name: Launcher cases against the Windows entry\n        if: ${{ !cancelled() && matrix.git_bash == 'present' }}\n")
        self.rules_fail(t, r'^LIVE Windows test row 3: windows/"Launcher cases against the sh shim": with if ".*" it runs in the git_bash '
                           r'legs present, hidden, want present \(STEP_LEGS\)$',
                        r'^LIVE Windows test row 3: windows/"Launcher cases against the Windows entry": with if ".*" it runs in the '
                        r'git_bash legs present, want present, hidden \(STEP_LEGS\)$')
        with mock.patch.dict(CI.STEP_LEGS):
            del CI.STEP_LEGS[("windows", "Portable scenarios")]
            self.rules_fail(TEXT, r'^LIVE Windows test row 2: windows/"Portable scenarios": tools/windows-ci STEP_LEGS gives no git_bash '
                                  r'legs it must run in')

    def test_pin_file_unreadable(self):
        with mock.patch.object(CI, "PIN_FILE", "tools/lib/no-such-pin.yml"):
            self.planted(TEXT, r'^PIN tools/lib/no-such-pin\.yml: .*: the reviewed form cannot be read, so nothing is pinned$')


KIT = os.path.join(REPO, "tests", "windows", "kit", "steps.json")
# the kit's tokens as the workflow spells them: Git for Windows' sh is the junction C:\gitbash,
# the entry and the stub .exe are the inputs, {windows_routed} is $flag (both read
# src/native/routing.json's windows_routed as 0 or 1; CI throws where the kit passes 0, on a value
# that is not true or false)
KIT_TOKENS = {"{sh}": "C:\\gitbash\\bin\\sh.exe", "kit/bin/{name}-store.exe": "$env:ENTRY",
              "kit/bin/stub-windows-{arch}.exe": "$env:STUB", "{windows_routed}": "$flag"}
KIT_LEGS = {"git-bash": "present", "no-git-bash": "hidden"}
# kit step -> (the job windows step that runs it, whether its legs must be the kit's variants
# exactly; else the workflow may run it in more legs)
KIT_PAIRS = {"cases-check": ("Launcher cases, static check", False), "shim-suite": ("sh shim suite under Git Bash", True),
             "cases-sh": (CI.SHIM_CASES, True), "cases-entry": (CI.ENTRY_CASES, True)}


def kit_argv(argv):
    """A kit argv as the workflow writes it: {py} -X utf8 -B is python -B (job windows has
    PYTHONUTF8=1, the same as -X utf8), the tokens as KIT_TOKENS gives."""
    if argv[:3] == ["{py}", "-X", "utf8"]:
        argv = ["python"] + argv[3:]
    return [KIT_TOKENS.get(a, a) for a in argv]


def ci_argv(line):
    """A workflow program line as an argv: the call operator dropped, pwsh's '...' unquoted."""
    words = [w[1:-1] if len(w) > 1 and w[0] == w[-1] == "'" else w for w in line.split()]
    return words[1:] if words[:1] == ["&"] else words


def kit_disagreements(doc, kit):
    """Where job windows and the kit's steps (tests/windows/kit/steps.json) disagree on the
    launcher cases and the sh shim suite: each paired step's program argv, its legs, and no
    unpaired --cases step on either side."""
    out = []
    job = doc["jobs"]["windows"]
    if (job.get("env") or {}).get("PYTHONUTF8") != "1":
        out.append("job windows: no PYTHONUTF8=1 (the kit runs Python with -X utf8)")
    steps = {s.get("name"): s for s in job["steps"]}
    ksteps = {s["id"]: s for s in kit["steps"]}
    for kid in [s["id"] for s in kit["steps"] if "--cases" in s["argv"]] + [s.get("name") for s in job["steps"]
                                                                               if "--cases" in str(s.get("run", ""))]:
        if kid not in KIT_PAIRS and kid not in [p[0] for p in KIT_PAIRS.values()]:
            out.append("{}: runs the launcher cases and has no pair".format(kid))
    for kid, (name, exact) in KIT_PAIRS.items():
        k, st = ksteps.get(kid), steps.get(name)
        if not k or not st:
            out.append("{} / {}: {}".format(kid, name, "no kit step" if not k else "no workflow step"))
            continue
        progs = [ln for ln in CI.code_lines(st["run"]) if CI.program_at(ln)]
        want = kit_argv(k["argv"])
        if [ci_argv(p) for p in progs] != [want]:
            out.append("{} / {}: the workflow runs {}, the kit {}".format(kid, name, progs, " ".join(want)))
        legs, why = CI.step_legs(st.get("if", True), job)
        got = {leg["git_bash"] for leg in legs or []}
        kit_legs = {KIT_LEGS[v] for v in k["variants"]}
        if why or (got != kit_legs if exact else not kit_legs <= got):
            out.append("{} / {}: the workflow's legs {}, the kit's {}".format(kid, name, sorted(got), sorted(kit_legs)))
    entry = steps.get(CI.ENTRY_CASES)
    if entry and CI.routed_problem(entry.get("run", "")):
        out.append("{}: --windows-routed is not src/native/routing.json's windows_routed, as the kit's is".format(CI.ENTRY_CASES))
    return out


@unittest.skipUnless(HAVE_RUBY, "no ruby: the workflow cannot be parsed here")
class KitAgreement(unittest.TestCase):
    """The workflow's launcher-case steps and the Windows PC kit's (tests/windows/kit/steps.json)
    run the same argv, with --windows-routed from the same file and key, and the paired steps run
    in the same legs. The differences allowed, on purpose: cases-check runs in both legs in CI
    and in no-git-bash only in the kit (KIT_PAIRS, exact False); a windows_routed that is not true
    or false throws in CI, where runkit.py passes 0 with a note; an entry with no stub fails the CI
    step, where the kit's needs mark cases-entry NOT RUN."""

    def setUp(self):
        self.doc, why = CI.parse_yaml(WORKFLOW)
        self.assertIsNone(why)
        with open(KIT, encoding="utf-8") as f:
            self.kit = json.load(f)

    def test_workflow_and_kit_agree(self):
        self.assertEqual(kit_disagreements(self.doc, self.kit), [])
        # the kit reads {windows_routed} from the same file the workflow does
        self.assertIn("src/native/routing.json", self.kit["about"])
        self.assertIn("--windows-routed", self.kit["steps"][[s["id"] for s in self.kit["steps"]].index("cases-entry")]["argv"])

    def test_a_drift_is_found(self):
        def kit_with(kid, **change):
            k = copy.deepcopy(self.kit)
            next(s for s in k["steps"] if s["id"] == kid).update(change)
            return k
        sh = next(s for s in self.kit["steps"] if s["id"] == "cases-sh")
        entry = next(s for s in self.kit["steps"] if s["id"] == "cases-entry")
        for kit, want in ((kit_with("cases-sh", argv=sh["argv"] + ["--stub", "kit/bin/stub-windows-{arch}.exe"]), r"^cases-sh / .*: the workflow runs "),
                          (kit_with("cases-entry", argv=[a for a in entry["argv"] if a not in ("--windows-routed", "{windows_routed}")]),
                           r"^cases-entry / .*: the workflow runs "),
                          (kit_with("cases-entry", variants=["no-git-bash"]), r"^cases-entry / .*: the workflow's legs \['hidden', 'present'\]"),
                          (kit_with("cases-check", variants=["git-bash", "no-git-bash"], argv=["{py}", "-X", "utf8", "-B", "tools/helper-replay", "--cases", "--list"]),
                           r"^cases-check / .*: the workflow runs "),
                          (kit_with("shim-suite", id="shim-suite-2"), r"^shim-suite / sh shim suite under Git Bash: no kit step$")):
            got = kit_disagreements(self.doc, kit)
            self.assertTrue(any(re.match(want, g) for g in got), (want, got))
        kit = copy.deepcopy(self.kit)
        kit["steps"].append(dict(sh, id="cases-sh-2"))
        self.assertIn("cases-sh-2: runs the launcher cases and has no pair", kit_disagreements(self.doc, kit))
        # a workflow drift: the shim's cases with a stub, the entry's routed flag typed in
        doc = copy.deepcopy(self.doc)
        st = {s.get("name"): s for s in doc["jobs"]["windows"]["steps"]}
        st[CI.SHIM_CASES]["run"] = st[CI.SHIM_CASES]["run"].replace("sh.exe\n", "sh.exe --stub $env:STUB\n")
        st[CI.ENTRY_CASES]["run"] = st[CI.ENTRY_CASES]["run"].replace(CI.ROUTED_READ, "$routed = $true")
        got = kit_disagreements(doc, self.kit)
        self.assertTrue(any(g.startswith("cases-sh / ") for g in got), got)
        routed = "{}: --windows-routed is not src/native/routing.json's windows_routed, as the kit's is".format(CI.ENTRY_CASES)
        self.assertIn(routed, got)
        # the routed flag typed in after the read: pwsh names ignore case, and a variable has other spellings
        for plant in ("$ROUTED = $true", "${routed} = $true", "$script:Flag = 1", "Set-Variable -Name routed -Value $true",
                      "Set-Variable -Name ('rou' + 'ted') -Value $true", "Invoke-Expression '$x = 1'",
                      # no word routed or flag on the line, so the tail is exact now
                      "& ('Set-Var' + 'iable') ('rou' + 'ted') $true",
                      ". ([System.Management.Automation.ScriptBlock]::Create('$rou' + 'ted = $true'))",
                      ". $ExecutionContext.InvokeCommand.NewScriptBlock('$rou' + 'ted = $true')", "$x = 1"):
            doc = copy.deepcopy(self.doc)
            st = {s.get("name"): s for s in doc["jobs"]["windows"]["steps"]}
            st[CI.ENTRY_CASES]["run"] = st[CI.ENTRY_CASES]["run"].replace(CI.ROUTED_FLAG + "\n", plant + "\n" + CI.ROUTED_FLAG + "\n")
            self.assertIn(plant, st[CI.ENTRY_CASES]["run"])
            self.assertIn(routed, kit_disagreements(doc, self.kit), plant)


class Pure(unittest.TestCase):
    """PIN's comparison on plain values (no ruby needed)."""

    def test_same_types(self):
        # YAML true is not 1, 90 is not "90" nor 90.0; key order does not matter
        self.assertFalse(CI.same(True, 1))
        self.assertFalse(CI.same(90, "90"))
        self.assertFalse(CI.same(90, 90.0))
        self.assertTrue(CI.same({"a": [1, {"b": None}], "c": "x"}, {"c": "x", "a": [1, {"b": None}]}))
        self.assertEqual(CI.pin_diffs({"t": True}, {"t": 1}, ""), [("value", "t", True, 1)])

    def test_run_lines(self):
        self.assertEqual(CI.run_lines("a  \n\n# c\nb\t\n\n\n"), ["a", "", "# c", "b"])
        self.assertEqual(CI.pin_diffs({"run": "a\nb\n"}, {"run": "a\nb"}, ""), [])
        self.assertEqual(CI.pin_diffs({"run": "a\n# b\n"}, {"run": "a\n"}, ""), [("run", "run", (2, "# b"), None)])
        self.assertEqual(CI.pin_diffs({"run": "a\n"}, {"run": "a\nb\n"}, ""), [("run", "run", (2, None), "b")])

    def test_pin_text(self):
        self.assertEqual(CI.pin_text("w", ("missing", "true.workflow_dispatch", None, {"x": 1})),
                         'w: on.workflow_dispatch is missing, the pinned form has it ({"x": 1})')
        self.assertEqual(CI.pin_text("w", ("run", "run", (3, None), "x")),
                         "w: run line 3 is missing (the script ends), the pinned form is 'x'")


# what npm takes in a version's place and claude_code_version must not be (PR #2 review finding 10)
NPM_OTHER = ("npm:left-pad@1.3.0", "1.2.3 || npm:x@1", "https://example.invalid/x.tgz", "file:../x.tgz",
             "github:o/r", "git+https://example.invalid/r.git", "../x", "x@1.2.3", "1.2.3\n", "1.2.3\r", " 1.2.3",
             "1.2.3 ", "Latest", "latest\n", "^1.2.3", "~1.2", "1.2", "*", "", "1.2.3-", "1.2.3-a..b", "1.2.3+b")
# a prerelease that ends as an archive's name does: npm-package-arg reads <name>@<spec> with a spec ending
# in .tgz, .tar.gz or .tar, any letter case, as a local archive (type file, not version; seen with
# npm-package-arg 13.0.2) (the second review of finding 10); the pattern's tar.gz takes any character
# for its dot, so it refuses 2.1.300-a.tar0gz too (npm: version), never less than npm reads as a file
NPM_FILE = ("2.1.300-beta.tgz", "2.1.300-beta.tar.gz", "2.1.300-beta.TGZ", "2.1.300-beta.Tar", "2.1.300-a.TaR.Gz",
            "2.1.300-a.tar0gz", "2.1.300-a.b.tar")
NPM_OK = ("latest", "stable", "next", "2.1.300", "0.0.0", "2.1.300-beta.1", "2.1.300-rc1", "10.20.30-a.b.c",
          "2.1.300-tgz", "2.1.300-tar", "2.1.300-tar.gz", "2.1.300-beta.tgz1", "2.1.300-x.tar.gz.1", "2.1.300-a.tgzx")


class VersionPattern(unittest.TestCase):
    """CC_VERSION_RE, the pattern the workflow's "Install Claude Code" holds, read the way .NET reads it
    (\\A and \\z: the string's start and its very end, a trailing newline included; Python spells
    \\z as \\Z before 3.14). No ruby needed."""

    def test_versions_and_tags_only(self):
        rx = re.compile(CI.CC_VERSION_RE.replace("\\z", "\\Z"))
        for v in NPM_OK:
            self.assertTrue(rx.match(v), v)
        for v in NPM_OTHER + NPM_FILE:
            self.assertFalse(rx.match(v), v)
        self.assertIn("'" + CI.CC_VERSION_RE + "'", TEXT)


def pwsh_argv():
    """pwsh on PATH (a Windows runner, the PC, a Linux host with PowerShell), or a PowerShell
    container image named by WINDOWS_CI_PWSH_IMAGE (a Mac without pwsh), run with no network and
    no mount; None when neither."""
    img = os.environ.get("WINDOWS_CI_PWSH_IMAGE")
    if img and shutil.which("docker"):
        return ["docker", "run", "--rm", "--network", "none", img, "pwsh"]
    if shutil.which("pwsh"):
        return [shutil.which("pwsh")]
    return None


PWSH = pwsh_argv()


def ps_str(v):
    """A pwsh expression for the text v: single-quoted parts, CR and LF as [char]13 and [char]10."""
    parts = re.split(r"([\r\n])", v)
    out = ["[string][char]{}".format(ord(x)) if x in "\r\n" else "'" + x.replace("'", "''") + "'" for x in parts if x != ""]
    return " + ".join(out) or "''"


@unittest.skipUnless(HAVE_RUBY and PWSH, "needs ruby and pwsh (or WINDOWS_CI_PWSH_IMAGE with docker)")
class StepScripts(unittest.TestCase):
    """The workflow's own "Pick the helper" and "Install Claude Code" scripts, run by pwsh with the
    inputs a dispatch gives (PR #2 review findings 10 and 11), in a fresh folder of pwsh's temp
    folder holding a brand.json; GITHUB_ENV is a file there, npm and claude are functions that
    print their arguments. The whole run is one -EncodedCommand: no file is shared with pwsh."""

    @classmethod
    def setUpClass(cls):
        doc, why = CI.parse_yaml(WORKFLOW)
        assert why is None, why
        cls.run_of = {(job, st.get("name")): st.get("run") for job in ("windows", "probes")
                      for st in doc["jobs"][job]["steps"]}

    def step(self, job, name, env):
        body = self.run_of[(job, name)]
        lines = ["$ErrorActionPreference = 'Stop'",
                 "$d = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())",
                 "New-Item -ItemType Directory -Path $d | Out-Null",
                 "Set-Location $d",
                 "Set-Content -Path brand.json -Value '{\"name\": \"brand\"}'",
                 "$env:GITHUB_ENV = Join-Path $d 'github.env'",
                 "function npm { 'NPM ' + ($args -join ' ') }",
                 "function claude { 'CLAUDE ' + ($args -join ' ') }"]
        lines += ["${{env:{}}} = {}".format(k, ps_str(v)) for k, v in env.items()]
        lines += ["$code = 0",
                  "try { & ([scriptblock]::Create('" + body.replace("'", "''") + "')) } "
                  "catch { 'THROW ' + $_.Exception.Message; $code = 9 }",
                  "'::GITHUB_ENV::'",
                  "if (Test-Path $env:GITHUB_ENV) { Get-Content -Raw $env:GITHUB_ENV }",
                  "Set-Location ([IO.Path]::GetTempPath())",
                  "Remove-Item -Recurse -Force $d",
                  "exit $code"]
        enc = base64.b64encode("\n".join(lines).encode("utf-16-le")).decode()
        r = subprocess.run(PWSH + ["-NoProfile", "-NonInteractive", "-EncodedCommand", enc], capture_output=True,
                           text=True, timeout=300)
        out, _, written = r.stdout.partition("::GITHUB_ENV::\n")
        self.assertIn("::GITHUB_ENV::", r.stdout, r.stdout + r.stderr)
        return r.returncode, out + r.stderr, written.replace("\r\n", "\n")

    def pick(self, helper, build_native, git_bash="present"):
        return self.step("windows", CI.PICK, {"HELPER_INPUT": helper, "BUILD_NATIVE": build_native, "GIT_BASH": git_bash})

    def test_pick_with_build_native(self):
        code, out, env = self.pick(CI.NATIVE_CMD, "true")
        self.assertEqual(code, 0, out)
        self.assertIn("HELPER=" + CI.NATIVE_CMD + "\n", env)
        self.assertIn("HELPER_KIND=native\n", env)
        # a wrapper whose argument names the build, and perl, are refused: the build must run
        for h in ("cmd=C:/wrap.exe $PLUGIN/scripts/native/store-windows-amd64.exe",
                  "cmd=$PLUGIN/scripts/native/store-windows-amd64.exe --x", "perl"):
            with self.subTest(h):
                code, out, env = self.pick(h, "true")
                self.assertEqual(code, 9, out)
                self.assertIn("THROW build_native is set, so the helper must be exactly ", out)
                self.assertEqual(env, "")
        code, out, env = self.pick("cmd=C:/other.exe", "false")
        self.assertEqual(code, 0, out)
        self.assertIn("HELPER=cmd=C:/other.exe\n", env)

    def test_pick_refuses_a_line_break(self):
        for h in ("perl\nPATH=C:/evil", "cmd=C:/x.exe\r\nEVIL=1", "perl\r"):
            with self.subTest(h):
                code, out, env = self.pick(h, "false")
                self.assertEqual(code, 9, out)
                self.assertIn("THROW the helper input holds a CR or LF", out)
                self.assertEqual(env, "")

    def install(self, version):
        return self.step("probes", "Install Claude Code", {"CC_VERSION": version})

    def test_install_takes_a_version_or_a_tag(self):
        for v in ("latest", "2.1.300", "2.1.300-beta.1"):
            with self.subTest(v):
                code, out, _ = self.install(v)
                self.assertEqual(code, 0, out)
                self.assertIn("NPM install -g @anthropic-ai/claude-code@" + v + "\n", out)
        for v in ("2.1.300-tgz", "2.1.300-beta.tgz1"):
            with self.subTest(v):
                code, out, _ = self.install(v)
                self.assertEqual(code, 0, out)
                self.assertIn("NPM install -g @anthropic-ai/claude-code@" + v + "\n", out)
        for v in ("npm:left-pad@1.3.0", "https://example.invalid/x.tgz", "file:../x.tgz", "2.1.300\n", "latest\n",
                  "Latest", "2.1.300 || npm:x@1", "2.1.300-beta.tgz", "2.1.300-beta.tar.gz", "2.1.300-beta.TGZ",
                  "2.1.300-a.TaR.Gz", "2.1.300-a.b.tar"):
            with self.subTest(v):
                code, out, _ = self.install(v)
                self.assertEqual(code, 9, out)
                self.assertIn("THROW claude_code_version is a version ", out)
                self.assertNotIn("NPM ", out)


class FileTimes(unittest.TestCase):
    """--times-write and --times-set on a small git work tree."""

    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="windows-ci-times-")
        self.repo = os.path.join(self.dir, "repo")
        os.makedirs(os.path.join(self.repo, "bin"))
        for rel in ("a.txt", "bin/stub"):
            with open(os.path.join(self.repo, *rel.split("/")), "w", encoding="utf-8") as f:
                f.write(rel + "\n")
        subprocess.run(["git", "init", "-q", self.repo], check=True)
        subprocess.run(["git", "-C", self.repo, "add", "-A"], check=True)
        os.utime(os.path.join(self.repo, "bin", "stub"), (1792718396, 1792718396))
        os.utime(os.path.join(self.repo, "a.txt"), (1700000000, 1700000000))
        self.list = os.path.join(self.dir, "out", "files.mtime")

    def tearDown(self):
        shutil.rmtree(self.dir, ignore_errors=True)

    def call(self, *argv):
        out = io.StringIO()
        return CI.main(list(argv), root=self.repo, out=out), out.getvalue()

    def test_write_then_set(self):
        code, out = self.call("--times-write", self.list)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^FILE-TIMES: WROTE \(2 files to ")
        with open(self.list, encoding="utf-8") as f:
            self.assertEqual(f.read(), "1700000000  a.txt\n1792718396  bin/stub\n")
        # a fresh checkout: every file gets the time of that checkout
        for rel in ("a.txt", "bin/stub"):
            os.utime(os.path.join(self.repo, *rel.split("/")))
        code, out = self.call("--times-set", self.list)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^FILE-TIMES: PASS \(2 files set and read back\)$")
        self.assertEqual(int(os.stat(os.path.join(self.repo, "bin", "stub")).st_mtime), 1792718396)

    def test_a_recording_goes_as_one_file_a_shard(self):
        folder = os.path.dirname(self.list)
        os.makedirs(folder, exist_ok=True)
        with open(os.path.join(folder, "recording.json"), "w") as f:
            f.write("{}")
        want = {}
        for k in (1, 2):      # two shards, merged into one folder as the download does
            for n in ("blobs/{}f".format(k), "blobs/shared", "records/00{}-a%3A b/001-1.json".format(k)):
                want[n] = n.encode() * 3
                p = os.path.join(folder, *n.split("/"))
                os.makedirs(os.path.dirname(p), exist_ok=True)
                with open(p, "wb") as f:
                    f.write(want[n])
            code, out = self.call("--times-write", self.list)
            self.assertEqual(code, 0, out)
            self.assertRegex(out, r"(?m)^RECORDS: PACKED \(3 files into records-[0-9a-f]{12}\.tar\)$")
            self.assertFalse(os.path.exists(os.path.join(folder, "blobs")) or os.path.exists(os.path.join(folder, "records")))
        self.assertEqual(len([f for f in os.listdir(folder) if f.endswith(".tar")]), 2)
        code, out = self.call("--times-set", self.list)
        self.assertEqual(code, 0, out)
        self.assertEqual(len(re.findall(r"(?m)^RECORDS: UNPACKED \(3 files of ", out)), 2)
        got = {}
        for d, _, fs in os.walk(folder):
            for f in fs:
                with open(os.path.join(d, f), "rb") as h:
                    got[os.path.relpath(os.path.join(d, f), folder).replace(os.sep, "/")] = h.read()
        del got["files.mtime"], got["recording.json"]
        self.assertEqual(got, want)

    def test_folders_of_no_recording_stay(self):
        folder = os.path.dirname(self.list)
        mine = os.path.join(folder, "records", "a")
        os.makedirs(mine)
        with open(os.path.join(mine, "x"), "w") as f:
            f.write("x")
        code, out = self.call("--times-write", self.list)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^RECORDS: FAIL \(.* has records/ and no recording\.json: ")
        self.assertTrue(os.path.isfile(os.path.join(mine, "x")))
        self.assertFalse([f for f in os.listdir(folder) if f.endswith(".tar")])

    @unittest.skipIf(os.name == "nt" or getattr(os, "geteuid", lambda: 1)() == 0, "a folder that cannot be read: by its mode")
    def test_a_folder_that_cannot_be_read_stays(self):
        folder = os.path.dirname(self.list)
        shut = os.path.join(folder, "records", "shut")
        for d in (shut, os.path.join(folder, "blobs")):
            os.makedirs(d)
            with open(os.path.join(d, "x"), "w") as f:
                f.write("x")
        with open(os.path.join(folder, "recording.json"), "w") as f:
            f.write("{}")
        os.chmod(shut, 0)
        try:
            code, out = self.call("--times-write", self.list)
        finally:
            os.chmod(shut, 0o700)
        self.assertEqual(code, 1, out)
        self.assertIn("RECORDS: FAIL (not read, so nothing is packed or removed: ", out)
        self.assertTrue(os.path.isfile(os.path.join(shut, "x")) and os.path.isfile(os.path.join(folder, "blobs", "x")))

    def test_an_archive_with_another_path_is_refused(self):
        folder = os.path.dirname(self.list)
        self.call("--times-write", self.list)
        for name in ("../x", "blobs/../../x", "recording.json", "blobs", "records/a:b", "/etc/x"):
            with tarfile.open(os.path.join(folder, "records-0123456789ab.tar"), "w") as t:
                i = tarfile.TarInfo(name)
                i.size = 1
                t.addfile(i, io.BytesIO(b"x"))
            code, out = self.call("--times-set", self.list)
            self.assertEqual(code, 1, name)
            self.assertIn("is no file of a recording", out)

    def test_set_refuses_a_list_of_another_tree(self):
        with open(self.list.replace("out" + os.sep, ""), "w", encoding="utf-8") as f:
            f.write("1700000000  a.txt\n1792718396  bin/gone\nnot a line\n")
        code, out = self.call("--times-set", self.list.replace("out" + os.sep, ""))
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^MISSING bin/gone: listed, not a file here$")
        self.assertRegex(out, r"(?m)^LINE 3: 'not a line' is not ")
        self.assertRegex(out, r"(?m)^UNLISTED bin/stub: tracked here, not in ")
        self.assertRegex(out, r"(?m)^FILE-TIMES: FAIL \(3 problems; 2 files listed\)$")

    def test_write_with_a_tracked_file_gone(self):
        os.unlink(os.path.join(self.repo, "a.txt"))
        code, out = self.call("--times-write", self.list)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^GONE a\.txt: tracked, not in the work tree$")

    def test_times_read_back(self):
        # the read-back after os.utime, with os.utime a no-op, shows each time still off
        self.call("--times-write", self.list)
        for rel in ("a.txt", "bin/stub"):
            os.utime(os.path.join(self.repo, *rel.split("/")))
        with mock.patch.object(CI.os, "utime", lambda *a, **k: None):
            code, out = self.call("--times-set", self.list)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^TIME a\.txt: \d+ here, 1700000000 recorded \(\+\d+ s\)$")
        self.assertRegex(out, r"(?m)^TIME bin/stub: \d+ here, 1792718396 recorded ")
        self.assertRegex(out, r"(?m)^FILE-TIMES: FAIL \(2 problems; 2 files listed\)$")

    def test_symlinks_left_out(self):
        os.symlink("a.txt", os.path.join(self.repo, "link"))
        subprocess.run(["git", "-C", self.repo, "add", "link"], check=True)
        code, out = self.call("--times-write", self.list)
        self.assertEqual(code, 0, out)
        with open(self.list, encoding="utf-8") as f:
            self.assertEqual(f.read(), "1700000000  a.txt\n1792718396  bin/stub\n")
        code, out = self.call("--times-set", self.list)
        self.assertEqual(code, 0, out)
        self.assertNotIn("link", out)

    def test_set_without_a_list(self):
        code, out = self.call("--times-set", os.path.join(self.dir, "none.mtime"))
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^FILE-TIMES: FAIL \(no times file\)$")

    def test_a_copy_inside_another_work_tree(self):
        # tools/check's BT-02 drill copy (no .git): `git ls-files` there lists the outer repo's
        # files under it (none, in a git-ignored folder), so its list would be empty; it is
        # refused instead (tools/lib/checkout.py)
        with open(os.path.join(self.repo, ".gitignore"), "w", encoding="utf-8") as f:
            f.write("/tmp/\n")
        copy = os.path.join(self.repo, "tmp", "copy")
        shutil.copytree(self.repo, copy, ignore=shutil.ignore_patterns(".git", "tmp"))
        out = io.StringIO()
        self.assertEqual(CI.main(["--times-write", self.list], root=copy, out=out), 1, out.getvalue())
        self.assertRegex(out.getvalue(), r"(?m)^FILE-TIMES: FAIL \(git ls-files does not run in .*, or it is not a git "
                                         r"checkout of its own\)$")
        self.assertFalse(os.path.exists(self.list))
        self.assertIsNone(CI.tracked_files(copy))
        self.assertEqual(CI.tracked_files(self.repo), ["a.txt", "bin/stub"])


class NoRuby(unittest.TestCase):
    def test_warns_and_passes(self):
        saved = CI.find_ruby
        CI.find_ruby = lambda: None
        try:
            code, out = run(["--check"])
        finally:
            CI.find_ruby = saved
        self.assertEqual(code, 0)
        self.assertRegex(out, r"(?m)^WARN ruby not found: the workflow was not parsed")
        self.assertRegex(out, r"(?m)^WINDOWS-CI: PASS \(not checked: no ruby\)$")


if __name__ == "__main__":
    unittest.main()
