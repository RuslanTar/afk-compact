"""Tests of tools/native-trial. The native helper here is a script that says it is native and runs the
staged Perl helper, or does one thing otherwise, so each kind of finding is seen to be found; the store
and the Claude folder are made here, with a canary in every private place."""
import contextlib, importlib.machinery, importlib.util, io, json, os, re, shutil, subprocess, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import isolate  # noqa: E402

REPO = os.path.dirname(os.path.dirname(HERE))
TOOL = os.path.join(REPO, "tools", "native-trial")


def load():
    loader = importlib.machinery.SourceFileLoader("native_trial", TOOL)
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader("native_trial", loader))
    loader.exec_module(mod)
    return mod


nt = load()
CANARY = "CanaryWord"
SID = "0b5e7a10-1111-4222-8333-444455556666"

FAKE = r"""#!/bin/sh
[ -n "$STORE_TEST_ANSWER_OUT" ] && printf '{said}' > "$STORE_TEST_ANSWER_OUT"
unset STORE_TEST_ANSWER_OUT STORE_PLUGIN_ROOT
root=$(cd "$(dirname "$0")/../.." && pwd -P)
{before}
/usr/bin/perl "$root/helper/main.pl" "$@"
rc=$?
{after}
exit $rc
"""


class Pure(unittest.TestCase):
    def setUp(self):
        self.safe = nt.Safe(os.path.join(REPO, "plugin"))

    def test_a_pointer_holds_no_word_of_the_content(self):
        a = {"ev": "session", CANARY: 1, "sid": "x " + CANARY}
        for b in (dict(a, sid="y " + CANARY), dict(a, **{CANARY: 2}), {k: v for k, v in a.items() if k != CANARY},
                  dict(a, ev=CANARY), dict(a, **{CANARY + "2": 1}), [a]):
            for x, y in ((a, b), (b, a)):
                at = nt.where(json.dumps(x).encode(), json.dumps(y).encode(), self.safe)
                self.assertNotIn(CANARY, at)
                self.assertTrue(at)
        self.assertNotIn(CANARY, nt.where(b"one " + CANARY.encode(), b"two " + CANARY.encode(), self.safe))

    def test_a_path_keeps_only_words_of_the_plugin(self):
        got = self.safe.path("home/.local/state/x/handoffs/{0}/{0}-1/2026-10-01_10-00-00_11111111_{0}.md".format(CANARY))
        self.assertNotIn(CANARY, got)
        self.assertTrue(got.endswith("<handoff>.md"), got)
        self.assertEqual(self.safe.path(".watch/" + SID + "/reconcile.json"), ".watch/<sid>/reconcile.json")

    def test_drawn_ids_get_names_and_given_ones_stay(self):
        n = nt.Names({b"aaaaaaaa"})
        n.learn(b'{"nonce":"aaaaaaaa"} n=bbbbbbbb s=main {"nonce": "cccccccc"}')
        self.assertEqual(n.put(b"aaaaaaaa bbbbbbbb cccccccc bbbbbbbb"), b"aaaaaaaa <drawn1> <drawn2> <drawn1>")

    def test_only_what_the_machine_decides_is_masked(self):
        n = nt.Names(set())
        n.inodes = {123456789}
        self.assertEqual(n.put(b'{"pid":77,"ms":12,"cap_ms":5,"n":3}'), b'{"pid":0,"ms":0,"cap_ms":5,"n":3}')
        self.assertEqual(n.put(b'{"pid":' + nt.CLAUDE_PID.encode() + b"}"), b'{"pid":' + nt.CLAUDE_PID.encode() + b"}")
        self.assertEqual(n.put(b"at 123456789 and 123456788"), b"at 0 and 123456788")

    def test_offsets_follow_the_masked_rows_and_other_numbers_stay(self):
        one, two = nt.Names(set()), nt.Names(set())
        rows = b'{"ev":"session","pid":%d,"pad":"' + b"x" * 90 + b'"}\n'
        for n, pid in ((one, 7), (two, 77777)):
            n.offsets(rows % pid)
        a, b = (b'{"off":%d,"sid":"1-%d-2"}' % (len(rows % pid), len(rows % 7)) for pid in (7, 77777))
        self.assertEqual(one.put(a, True), two.put(b, True))
        self.assertIn(b'"1-%d-2"' % len(rows % 7), one.put(a, True))
        self.assertNotEqual(one.put(a), two.put(b))

    def test_what_perl_sorts_by_a_drawn_id_is_sorted_by_its_name(self):
        a, b = b'{"f":"<drawn1>.json"}\n', b'{"f":"<drawn2>.json"}\n'
        self.assertEqual(nt.rows_by_name(b"x\n" + b + a + b"y\n" + b), b"x\n" + a + b + b"y\n" + b)
        self.assertEqual(nt.by_name(b'{"d":{"<drawn2>":1,"<drawn1>":2},"z":1,"a":2}'), b'{"d": {"<drawn1>": 2, "<drawn2>": 1}, "z": 1, "a": 2}\n')
        self.assertEqual(nt.by_name(b"no json <drawn1> <drawn2>"), b"no json <drawn1> <drawn2>")

    def test_perls_own_warning_goes_and_another_line_stays(self):
        w = b"Use of uninitialized value $x in concatenation (.) or string at /a/helper/lib/x.pm line 7, <STDIN> line 1.\n"
        self.assertEqual(nt.WARNS.sub(b"", w + b"REFUSED: x\n"), b"REFUSED: x\n")

    def test_restart_verbs_that_start_claude_are_never_in_a_chain(self):
        class S:
            t0, now, vars = 1.0, "x", {}
        for c in nt.session_chains(S()):
            for s in c.steps:
                self.assertNotIn(tuple(s["argv"][:2]), nt.NEVER)


@unittest.skipUnless(isolate.helper_in_sandbox(), "needs macOS's sandbox-exec")
class Runs(unittest.TestCase):
    def setUp(self):
        self.d = os.path.realpath(tempfile.mkdtemp(prefix="test-native-trial-"))
        self.addCleanup(shutil.rmtree, self.d, True)
        store, claude = os.path.join(self.d, "store"), os.path.join(self.d, "claude")
        for p, text in (
                (store + "/.watch/" + SID + ".classic.jsonl", json.dumps({
                    "v": 1, "ts": "2026-10-21T14:00:00+03:00", "ev": "session", "sid": SID, "actor": "main", "writer": "helper", "pid": 9}) + "\n"),
                (store + "/.sessions/" + SID + ".json", json.dumps({
                    "session_id": SID, "bucket": "general", "bucket_path": store + "/{0}/general".format(CANARY), "worktree": "/x/" + CANARY})),
                (store + "/{0}/general/2026-10-21_10-00-00_0b5e7a10_{0}.md".format(CANARY),
                 "---\nkind: handoff\nwriter: handoff\nnonce: 1a1a1a1a\ndate: 2026-10-21T10:00:00+03:00\nsession_id: " + SID +
                 "\nactor: main\n---\n# {} notes\n## Resume here\nStep 1: `make`\n".format(CANARY)),
                (claude + "/projects/-x-{0}/{1}.jsonl".format(CANARY, SID), "".join(json.dumps(r) + "\n" for r in (
                    {"type": "user", "uuid": "u1", "sessionId": SID, "cwd": "/x/" + CANARY, "timestamp": "2026-10-21T11:00:00.000Z",
                     "origin": {"kind": "human"}, "message": {"role": "user", "content": "please " + CANARY}},
                    {"type": "assistant", "uuid": "a1", "sessionId": SID, "timestamp": "2026-10-21T11:00:05.000Z",
                     "message": {"role": "assistant", "id": "m1", "content": [{"type": "text", "text": "done " + CANARY}]}}))),
                (claude + "/settings.json", json.dumps({"env": {"X": CANARY}, "pluginConfigs": {}}))):
            os.makedirs(os.path.dirname(p), exist_ok=True)
            with open(p, "w", encoding="utf-8") as f:
                f.write(text)
        self.store, self.claude, self.work = store, claude, os.path.join(self.d, "work")
        os.mkdir(self.work)

    def tree(self, top):
        out = {}
        for d, _, names in os.walk(top):
            for n in names:
                with open(os.path.join(d, n), "rb") as f:
                    out[os.path.join(d, n)] = (os.stat(os.path.join(d, n)).st_mtime_ns, f.read())
        return out

    def trial(self, *words, said="native\\n", before="", after=":"):
        fake = os.path.join(self.d, "fake")
        with open(fake, "w", encoding="utf-8") as f:
            f.write(FAKE.replace("{said}", said).replace("{before}", before).replace("{after}", after))
        os.chmod(fake, 0o755)
        was = self.tree(self.store), self.tree(self.claude)
        r = subprocess.run([sys.executable, TOOL, "--jobs", "1", "--native-bin", fake, "--store", self.store, "--claude-dir", self.claude,
                            "--work", self.work] + list(words), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=600)
        out = r.stdout.decode("utf-8", "replace")
        self.assertEqual(was, (self.tree(self.store), self.tree(self.claude)), "the store or the Claude folder changed")
        self.assertEqual(os.listdir(self.work), [], "the work folder is left")
        self.assertNotIn(CANARY, out)
        return r.returncode, out

    def test_the_same_helper_is_equal(self):
        code, out = self.trial("--sessions", "1", "--match", "^(?:ident|status|handoff|handoff-read|mod-compact)$")
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"TRIAL: EQUAL \(1 scenes, 5 chains")
        self.assertIn("publish", out)    # named as run, or as not ported yet

    def test_another_word_on_stdout_is_a_difference(self):
        code, out = self.trial("--sessions", "1", "--match", "^ident$", after="echo " + CANARY)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^difference +native +ident +stdout ")

    def test_a_file_more_a_mode_and_a_crash_are_found(self):
        code, out = self.trial("--sessions", "1", "--match", "^ident$", after='echo x > "$HOME/{}"; chmod 0750 "$HOME/.claude"; rc=70'.format(CANARY))
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^difference +native +ident +file .*changed by native alone")
        self.assertRegex(out, r"(?m)^difference +native +ident +file .*home/\.claude: changed by native alone")
        self.assertRegex(out, r"(?m)^difference +native +ident +crash ")

    def test_a_rare_fault_is_once(self):
        # the work folder outside the scene is writable to the calls: it stands for the machine's state
        code, out = self.trial("--sessions", "1", "--match", "^ident$", after='m="$HOME/../../seen"; [ -e "$m" ] || { : > "$m"; echo x; }')
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^once +native +ident +stdout ")
        self.assertNotRegex(out, r"(?m)^difference")

    def test_a_call_handed_to_perl_is_counted(self):
        code, out = self.trial("--sessions", "1", "--match", "^ident$", said="native\\nto perl: rulings_pages\\n")
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^ident( +1){5} +0$")
        self.assertIn("handed to Perl: ident (rulings_pages) 1", out)

    def test_a_signal_ends_it_with_a_report_and_no_folder(self):
        fake = os.path.join(self.d, "slow")
        with open(fake, "w", encoding="utf-8") as f:
            f.write("#!/bin/sh\nsleep 50\n")
        os.chmod(fake, 0o755)
        p = subprocess.Popen([sys.executable, TOOL, "--jobs", "1", "--native-bin", fake, "--store", self.store, "--claude-dir", self.claude,
                              "--work", self.work, "--sessions", "1", "--match", "^ident$"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        for line in p.stdout:    # the scene is picked: a call runs soon
            if line.startswith(b"sessions:"):
                break
        p.terminate()
        out = p.communicate(timeout=60)[0].decode("utf-8", "replace")
        self.assertEqual(p.returncode, 2, out)
        self.assertIn("STOPPED by a signal", out)
        self.assertEqual(os.listdir(self.work), [])

    def test_show_is_refused_over_real_sessions(self):
        r = subprocess.run([sys.executable, TOOL, "--sessions", "1", "--show"], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.assertEqual(r.returncode, 2)
        self.assertIn(b"--cases alone", r.stderr)

    def test_a_helper_that_says_nothing_is_no_native_answer(self):
        code, out = self.trial("--sessions", "1", "--match", "^ident$", said="")
        self.assertEqual(code, 1, out)
        self.assertIn("native did not start", out)

    def test_a_write_outside_the_scene_is_refused_by_the_sandbox(self):
        out_file = os.path.join(self.d, "outside")
        code, out = self.trial("--sessions", "1", "--match", "^ident$", before="(echo x > '{}') 2>/dev/null".format(out_file))
        self.assertFalse(os.path.exists(out_file))
        self.assertEqual(code, 0, out)

    def test_a_case_of_the_suite_runs(self):
        code, out = self.trial("--cases", "3", "--only", "ident,claim,log")
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"TRIAL: EQUAL")

    def test_without_a_sandbox_it_refuses(self):
        real, argv = nt.isolate.helper_in_sandbox, sys.argv
        nt.isolate.helper_in_sandbox, sys.argv = (lambda: False), [TOOL, "--sessions", "1"]
        try:
            err = io.StringIO()
            with contextlib.redirect_stderr(err), self.assertRaises(SystemExit) as e:
                nt.main()
        finally:
            nt.isolate.helper_in_sandbox, sys.argv = real, argv
        self.assertEqual(e.exception.code, 2)
        self.assertRegex(err.getvalue(), re.compile("sandbox"))


if __name__ == "__main__":
    unittest.main()
