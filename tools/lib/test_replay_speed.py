"""Unit tests of the replay speed (on Windows the PC's replay-perl step took 5,036 s, the Mac's 550 s,
4,098 s of it with no call running). The replay tool's own work per record was the cost: on the
Mac an HT-RE-01 record with its 11 MiB big.bin spent about 3.3 s in ph.encode, 1.4 s in the
definitions and 1.3 s numbering, against a 50 to 450 ms call; AT-E-02#13/3/1 (181 MiB of filler)
105.8 s in ph.encode. Those passes now skip, exactly, the texts they cannot change:

- callrec.Placeholders.encode: a text with no `$` and no value or alias is its own encoding;
- normalize's define pass (define_text) skips an inert text (64 KiB or more, none of the shapes
  any rule reads: the shape holds every define text), and pinned_inputs skips a non-JSON input
  that is inert and holds no PID_LSTART pid; the shape search runs one pattern at a time, once
  per text;
- a replayed post file that the call changed is still compared and still fails.

Nothing here runs Perl, git or a shell.
Run: python3 -B -m unittest discover -s tools/lib -p 'test_*.py'
"""
import contextlib, io, json, os, random, re, shutil, sys, tempfile, unittest
from unittest import mock

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import callrec  # noqa: E402
import normalize  # noqa: E402
from test_normalize_rules import fentry, rec  # noqa: E402
from test_replay_reference import Disk  # noqa: E402
from test_replay_tz import load_replay  # noqa: E402
from test_replay_windows import GOLDEN_ENV, dentry  # noqa: E402

RULES = normalize.load(os.path.join(HERE, "..", "..", "tests", "golden", "NORMALIZE.json"))
BIG = b"b" * (11 * 1024 * 1024)


def regex_encode(ph, b):
    """Placeholders.encode without its substring test: the regex alone (the reference)."""
    def sub(m):
        if m.group("lit") is not None:
            return m.group("lit") * 2
        return b"$" + ph.pairs[int(m.lastgroup[1:])][1].encode()
    return ph.enc_rx.sub(sub, b)


class Encode(unittest.TestCase):
    VALUES = {"TMP": b"/var/folders/x/T/replay-ab12cd34", "HOME": b"/var/folders/x/T/replay-ab12cd34/home",
              "SID": b"s-1234", "HOST": b"mac-1"}

    def ph(self):
        return callrec.Placeholders(self.VALUES, {"TMP": [b"C:/T/replay-ab12cd34", b"/c/T/replay-ab12cd34"]},
                                    callrec.TOKEN_NAMES)

    def test_a_text_without_any_needle_is_its_own_encoding(self):
        ph = self.ph()
        self.assertIs(ph.encode(BIG), BIG)
        self.assertEqual(ph.encode(b"cap filler 1\n" * 9000), b"cap filler 1\n" * 9000)

    def test_one_needle_anywhere_encodes_as_the_regex_does(self):
        ph = self.ph()
        for tail in (self.VALUES["TMP"] + b"/x", b"C:/T/replay-ab12cd34/y", b"/c/T/replay-ab12cd34", b" s-1234 ",
                     b"$TMP", b"$$HOME", b"cost $5", b"mac-1"):
            text = b"b" * 70000 + tail + b"b" * 10
            self.assertEqual(ph.encode(text), regex_encode(ph, text), tail)
        self.assertEqual(ph.encode(b"b" * 70000 + self.VALUES["HOME"] + b"\n"), b"b" * 70000 + b"$HOME\n")

    def test_random_texts_match_the_regex(self):
        ph = self.ph()
        pieces = list(self.VALUES.values()) + [b"C:/T/replay-ab12cd34", b"$", b"$$", b"TMP", b"HOME", b"/", b"-", b".",
                                               b"x", b"9", b" ", b"\n", b"\xff"]
        rnd = random.Random(15)
        for _ in range(3000):
            text = b"".join(rnd.choice(pieces) for _ in range(rnd.randint(0, 12)))
            self.assertEqual(ph.encode(text), regex_encode(ph, text), text)


class Inert(unittest.TestCase):
    def test_define_skips_an_inert_text_and_reads_one_that_holds_a_define_text(self):
        rule = next(r for r in RULES if r["kind"] == "rename" and r.get("def_text"))
        word = None
        for rx in rule["def_text"]:
            # a text the rule's own define text takes (its pattern's first group)
            for cand in (b"--nonce 1a2b3c4d ", b"nonce=1a2b3c4d ", b'"nonce":"1a2b3c4d"', b"n=1a2b3c4d\xe2\x9f\xab"):
                if rx.search(cand):
                    word = cand
                    break
            if word:
                break
        self.assertIsNotNone(word, "no define text of {} found a sample".format(rule["id"]))
        n = normalize.Normaliser(RULES, True, {}, "replay")
        n.define_text(BIG)
        self.assertEqual(n.defined, {})
        n.define_text(b"b" * 70000 + b"\n" + word + b"\n")
        self.assertTrue(n.defined.get(rule["id"]), n.defined)

    def test_pinned_inputs_skips_inert_inputs_but_reads_a_two_digit_pid(self):
        disk = Disk(tempfile.mkdtemp(prefix="replay-speed-test-"))
        self.addCleanup(shutil.rmtree, os.path.dirname(disk.root), True)
        store = callrec.BlobStore(disk.root)
        # 2 digits and no 4-digit run, hex word or date: inert to the rules' shapes, but an
        # input that pins a pid (PID_LSTART)
        text = b"b" * 70000 + b"\nSTORE_TEST_CLAUDE_PID=45:Thu \n"
        self.assertIsNone(RULES.shape.search(text))
        r = rec(disk, pre=[fentry(disk, "$TMP/big.bin", BIG), fentry(disk, "$TMP/pid.txt", text)])
        got = normalize.pinned_inputs(RULES, r, store)
        self.assertIn(45, got["<pids>"])
        self.assertFalse(got["<hex8>"] or got["<times>"])
        r = rec(disk, pre=[fentry(disk, "$TMP/big.bin", BIG + b"\ndeadbeef 2026-11-12T03:04:05Z\n")])
        got = normalize.pinned_inputs(RULES, r, store)
        self.assertEqual(got["<hex8>"], {b"deadbeef"})
        self.assertEqual(got["<times>"], {b"2026-11-12T03:04:05Z"})


class Shapes(unittest.TestCase):
    # A text each rule's own pattern or define text takes, and nothing else (a rule with either
    # must have one here). Several of them hold none of the built-in SHAPES (body-hash-id's
    # `h1a2b3` is no whole hex word; the age, mask and redacted-temp texts hold short numbers or
    # none), so they are seen only because load() adds every rule pattern and define text to the
    # shapes: a big text holding one of them alone is not inert.
    SAMPLES = {"redacted-temp-tail": b"[redacted:high-entropy]xyz", "real-clock-age": b"age: 3h T1",
               "nonce": b"--nonce 1a2b3c4d", "anon-sid": b"anon-0123456789abcdef", "fixture-uuid": b"u-0123456789ab",
               "body-hash-id": b"pending/h1a2b3.md", "drawn-digest": b"ab" * 32, "temp-names": b".tmp-1-a",
               "snapshot-sum": b" sum 5", "load-drop-mover": b"/.sessions/loads-drop/1792580712-4242",
               "shell-kill-report": b"-store: line 87: 4242 Killed: 9"}
    BUILTIN = [re.compile(p) for p in normalize.SHAPES]

    def big(self, sample):
        text = b"b" * 70000 + b"\n" + sample + b"\n"
        normalize._INERT.pop(text, None)
        return text

    def test_a_big_text_holding_one_rule_text_alone_is_not_inert(self):
        want = sorted(r["id"] for r in RULES if "rx" in r or r.get("def_text"))
        self.assertEqual(sorted(self.SAMPLES), want, "each rule with a pattern or define text needs a sample here")
        uncovered = []
        for r in RULES:
            if r["id"] not in self.SAMPLES:
                continue
            sample = self.SAMPLES[r["id"]]
            for rx in ([r["rx"]] if "rx" in r else []) + r.get("def_text", []):
                self.assertTrue(rx.search(b"\n" + sample + b"\n"), (r["id"], rx.pattern))
            if not any(rx.search(sample) for rx in self.BUILTIN):
                uncovered.append(r["id"])
            self.assertFalse(normalize._inert(self.big(sample), RULES), r["id"])
        # the samples that rest on the rule patterns in the shapes alone
        self.assertEqual(sorted(uncovered), ["body-hash-id", "real-clock-age", "redacted-temp-tail", "snapshot-sum", "temp-names"])

    def test_a_big_text_holding_a_body_hash_name_alone_defines_it(self):
        # (the rule is a recording comparison's: "only": "compare")
        n = normalize.Normaliser(RULES, True, {}, "compare")
        n.define_text(self.big(self.SAMPLES["body-hash-id"]))
        self.assertEqual(n.defined.get("body-hash-id"), {b"h1a2b3"}, n.defined)

    def test_the_patterns_one_by_one_find_what_the_one_pattern_finds(self):
        rnd = random.Random(16)
        pieces = [b"b", b"1", b"12", b"1234", b"2026-11-12", b"deadbeef", b"g", b"-", b" ", b"/", b"a-", b"u-",
                  b"anon-", b"0123456789ab", b"\n", b":", b"T", b"Z", b"\xe2\x9f\xab", b"n=", b"--nonce "]
        for _ in range(4000):
            text = b"".join(rnd.choice(pieces) for _ in range(rnd.randint(0, 16)))
            self.assertEqual(RULES.shape.search(text) is None, not any(rx.search(text) for rx in RULES.shapes), text)

    def test_a_text_is_searched_once(self):
        text = b"b" * 70000 + b"\n"
        normalize._INERT.pop(text, None)
        self.assertTrue(normalize._inert(text, RULES))
        self.assertIs(normalize._INERT.get(text), True)
        self.assertTrue(normalize._inert(text, RULES, "input"))
        self.assertFalse(normalize._inert(text + b"12:Thu ", RULES, "input"))
        self.assertTrue(normalize._inert(text + b"12:Thu ", RULES))
        self.assertFalse(normalize._inert(b"b" * 100, RULES))


class Spy:
    """A compiled pattern that notes the length of each text it is run on."""

    def __init__(self, rx, seen):
        self.rx, self.seen = rx, seen

    def __getattr__(self, name):
        f = getattr(self.rx, name)
        if name not in ("search", "match", "fullmatch", "finditer", "findall", "sub", "subn", "split"):
            return f

        def run(*a, **k):
            self.seen.append(len(a[1] if name in ("sub", "subn") else a[0]))
            return f(*a, **k)
        return run


class BigPostFile(unittest.TestCase):
    """A real Replayer (a cmd= helper on this OS) with run_call replaced, on a record whose pre-state
    holds an inert big file the call leaves as it was: what the call does to that file decides."""

    def setUp(self):
        self.hr = load_replay()
        self.work = tempfile.mkdtemp(prefix="replay-speed-test-")
        self.addCleanup(shutil.rmtree, self.work, True)
        self.disk = Disk(self.work)
        self.blobs = callrec.BlobStore(self.disk.root)
        self.addCleanup(setattr, self.hr, "WINDOWS", False)
        self.edit = None
        hr = self.hr

        def call(argv, stdin, env, cwd):
            if self.edit:
                self.edit(os.path.join(cwd, "s", "big.bin"))
            hr._CALL_INFO.info = {"pid": 55555, "spawn_ms": 1, "call_ms": 2}
            return 0, b"", b""
        real = hr.run_call
        hr.run_call = call
        self.addCleanup(setattr, hr, "run_call", real)
        # the length of every text ph.encode's regex and a define text's pattern were run on
        self.enc_seen, self.def_seen = [], []
        enc_seen, def_seen = self.enc_seen, self.def_seen
        real_init, real_load = callrec.Placeholders.__init__, normalize.load

        def init(ph, *a, **k):
            real_init(ph, *a, **k)
            ph.enc_rx = Spy(ph.enc_rx, enc_seen)

        def load(path):
            rules = real_load(path)
            for r in rules:
                if "def_text" in r:
                    r["def_text"] = [Spy(rx, def_seen) for rx in r["def_text"]]
            return rules
        for patch in (mock.patch.object(callrec.Placeholders, "__init__", init), mock.patch.object(normalize, "load", load)):
            patch.start()
            self.addCleanup(patch.stop)

    def record(self, rid):
        pre = [dentry("$TMP"), dentry("$HOME"), dentry("$TMP/tmpdir"), dentry("$TMP/s"),
               fentry(self.disk, "$TMP/s/big.bin", BIG, mode="0644")]
        r = rec(self.disk, call=("status", "--sid"), pre=pre, env=dict(GOLDEN_ENV), tmp_len=0,
                runner={"pid": 40123, "start": 1793520000})
        r["post"]["changed"] = []
        r.update({"id": rid, "launcher": "$PLUGIN/scripts/x-store", "vars": {"HOME": "$TMP/home"}, "flags": {},
                  "format": "store-call-record/1"})
        return r

    def run_set(self, *recs):
        d = os.path.join(self.work, "set")
        shutil.rmtree(d, True)
        os.makedirs(os.path.join(d, "records", "001-c"))
        shutil.copytree(self.disk.root, os.path.join(d, "blobs"))
        for i, r in enumerate(recs, 1):
            with open(os.path.join(d, "records", "001-c", "{:03d}-1.json".format(i)), "w") as f:
                json.dump(r, f)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            rc = self.hr.run_records(self.hr.parse(["--records", d, "--no-match-length", "--helper", "cmd=/nonexistent/store"]))
        return rc, out.getvalue()

    def test_left_as_it_was_it_passes_skips_and_its_phases_are_timed(self):
        rc, text = self.run_set(self.record("T-B#1/1/1"))
        self.assertEqual(rc, 0, text)
        m = re.search(r"(?m)^TIME T-B#1/1/1: .*; call 2 ms; spawn 1 ms; restore (\d+) ms; walk (\d+) ms; encode (\d+) ms; "
                      r"define (\d+) ms; prime (\d+) ms; compare (\d+) ms; clean (\d+) ms; record (\d+) ms; pass$", text)
        self.assertIsNotNone(m, text)
        # The skip, by what ran rather than by the clock (a time bound fails under load): neither
        # ph.encode's regex nor any define text's pattern ran on the 11 MiB file (about 3.3 s and
        # 1.4 s on the Mac without the skips), whether or not its shape search was cached; both
        # ran on the record's other texts.
        self.assertTrue(self.enc_seen and self.def_seen, (self.enc_seen, self.def_seen))
        self.assertLess(max(self.enc_seen), len(BIG), self.enc_seen)
        self.assertLess(max(self.def_seen), len(BIG), self.def_seen)

    def test_a_changed_byte_still_fails(self):
        def flip(p):
            with open(p, "r+b") as f:
                f.seek(5 * 1024 * 1024)
                f.write(b"c")
        self.edit = flip
        rc, text = self.run_set(self.record("T-B#1/2/1"))
        self.assertEqual(rc, 1, text)
        self.assertRegex(text, r'(?m)^FAIL T-B#1/2/1: post "\$TMP/s/big\.bin": content: ')

    def test_a_value_written_into_it_is_encoded_and_fails(self):
        # the call writes its own $TMP path into the big file: the encoder must still see it,
        # so the actual side holds `$TMP/...` and the content differs from the record's
        def put_path(p):
            with open(p, "ab") as f:
                f.write(os.fsencode(os.path.dirname(os.path.dirname(p))) + b"/x\n")
        self.edit = put_path
        rc, text = self.run_set(self.record("T-B#1/3/1"))
        self.assertEqual(rc, 1, text)
        self.assertRegex(text, r'(?m)^FAIL T-B#1/3/1: post "\$TMP/s/big\.bin": content: ')
        self.assertIn("$TMP/x", text)
        # the spy sees the big file when it has a needle (the skip test above is no blind spot)
        self.assertGreater(max(self.enc_seen), len(BIG), self.enc_seen)


if __name__ == "__main__":
    unittest.main()
