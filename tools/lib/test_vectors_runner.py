"""Tests of tools/vectors-check (the `__test` vectors runner, R0b): the comparison
rules of tests/vectors/README.md on a fake helper that answers from the vector files, each fault
form (a wrong text, a wrong type, an error, a crash, answers out of order, a stale input), the
ruling and pending lines. The real binary is X-native's to run (tools/check, the --all-ported
vectors-check runs), and tools/lib/test_native_check.py holds its PORTED list to INDEX.tsv."""
import contextlib, importlib.machinery, importlib.util, io, json, os, shutil, sys, tempfile, unittest

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
TOOL = os.path.join(REPO, "tools", "vectors-check")


def load_tool():
    loader = importlib.machinery.SourceFileLoader("vectors_check_runner", TOOL)
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader("vectors_check_runner", loader))
    loader.exec_module(mod)
    return mod


VC = load_tool()

# The fake helper: answers `__test ping`, and `__test <builtin> --root R` from
# <vectors>/<builtin>.jsonl (its first argv word: the folder is a path, and a path in a real home
# would not reach it through the environment, which vectors-check gives the helper by
# tools/lib/isolate.py), turning each expected out into an answer (brand filled, $file
# read, $b64 kept; the brand only in the fill files); a `$sha256` text cannot be inverted, so those lines get `not yet ported`.
# FAKE_MODE: ok, wrong (the first answer's first text changed), type (a number as a string),
# error, crash (exit 70 after one line), order (the first two answers swapped).
FAKE = r'''
import base64, json, os, sys
vdir, args = sys.argv[1], sys.argv[2:]
if args == ["__test", "ping"]:
    print("ok"); sys.exit(0)
name, root = args[1], args[3]
mode = os.environ.get("FAKE_MODE", "ok")
brand = os.environ["FAKE_BRAND"] if name in ("detect_tsv", "assemble_goldens") else "{{plugin}}"
want = {}
with open(os.path.join(vdir, name + ".jsonl")) as f:
    for line in f:
        if line.strip():
            v = json.loads(line); want[v["id"]] = v["out"]
class Inv(Exception): pass
def answer(x):
    if isinstance(x, str): return x.replace("{{plugin}}", brand)
    if isinstance(x, dict):
        if set(x) == {"$sha256", "$length"}: raise Inv()
        if set(x) == {"$file"}:
            b = open(os.path.join(root, x["$file"]), "rb").read().replace(b"{{plugin}}", brand.encode())
            try: return b.decode("utf-8")
            except UnicodeDecodeError: return {"$b64": base64.b64encode(b).decode()}
        if set(x) == {"$b64"}: return x
        return {k: answer(v) for k, v in x.items()}
    if isinstance(x, list): return [answer(v) for v in x]
    return x
def mutate(x, how):
    if isinstance(x, dict):
        for k in sorted(x):
            r = mutate(x[k], how)
            if r is not None: y = dict(x); y[k] = r; return y
        return None
    if how == "wrong" and isinstance(x, str): return x + "!"
    if how == "type" and isinstance(x, (int, float)) and not isinstance(x, bool): return str(x)
    return None
out = []
for line in sys.stdin:
    if not line.strip(): continue
    q = json.loads(line)
    try:
        a = {"id": q["id"], "out": answer(want[q["id"]])}
    except Inv:
        a = {"id": q["id"], "error": "not yet ported: " + name}
    out.append(a)
if mode in ("wrong", "type"):
    for a in out:
        if "out" in a:
            m = mutate(a["out"], mode)
            if m is not None: a["out"] = m; break
if mode == "error": out[0] = {"id": out[0]["id"], "error": "boom"}
if mode == "order": out[0], out[1] = out[1], out[0]
for i, a in enumerate(out):
    print(json.dumps(a, ensure_ascii=False))
    if mode == "crash" and i == 0: sys.stdout.flush(); sys.exit(70)
sys.exit(1 if any("error" in a for a in out) else 0)
'''


class Runner(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.mkdtemp(prefix="vectors-runner-test-")
        cls.fake = os.path.join(cls.tmp, "fake.py")
        with open(cls.fake, "w") as f:
            f.write(FAKE)
        cls.brand = VC.brand_of(REPO)

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.tmp)

    def run_tool(self, files, mode="ok", vectors=None, extra=(), fake_vectors=None):
        env = {"FAKE_MODE": mode, "FAKE_BRAND": self.brand}
        old = {k: os.environ.get(k) for k in env}
        os.environ.update(env)
        try:
            out = io.StringIO()
            argv = ["--helper", "cmd={} -I {} {}".format(sys.executable, self.fake, fake_vectors or vectors or VC.VECTORS)]
            for f in files:
                argv += ["--file", f]
            if vectors:
                argv += ["--vectors", vectors]
            rc = VC.main(argv + list(extra), out=out)
        finally:
            for k, v in old.items():
                if v is None:
                    os.environ.pop(k, None)
                else:
                    os.environ[k] = v
        return rc, out.getvalue()

    def test_answers_from_the_files_pass(self):
        # A $file out (assemble_goldens), the brand (detect_tsv), plain values (sha_vectors,
        # w_fs_5, stamp_spec), a spec file with a pending line (w_path_1).
        files = ["sha_vectors", "assemble_goldens", "detect_tsv", "w_fs_5", "stamp_spec", "w_path_1"]
        rc, out = self.run_tool(files)
        self.assertEqual(rc, 0, out)
        self.assertRegex(out, r"PASS sha_vectors.jsonl: 22 same, 0 differ, 0 not run\n")
        # every line of a file the fake answers from its own out (counted from the files, which
        # tools/vectors-gen --write rewrites when the Perl reference changes)
        for name in ("assemble_goldens", "detect_tsv"):
            self.assertRegex(out, r"PASS {}.jsonl: {} same, 0 differ".format(name, line_count(VC.VECTORS, name)))
        self.assertRegex(out, r"vectors-check: PASS \(6 files, ")

    def test_digest_lines_count_as_not_run_and_rulings_apart(self):
        rc, out = self.run_tool(["json_roundtrip"])
        self.assertEqual(rc, 0, out)
        m = [l for l in out.splitlines() if l.startswith("PASS json_roundtrip")]
        self.assertTrue(m, out)
        # no line carries a ruling mark now (README "Open rulings" is empty)
        self.assertRegex(m[0], r"^PASS json_roundtrip.jsonl: \d+ same, 0 differ, \d+ not run$")
        rc, out = self.run_tool(["json_roundtrip"], extra=["--all-ported"])
        self.assertEqual(rc, 1, out)
        # A marked line (an open question) is reported apart, same or not, and fails nothing.
        vdir = os.path.join(self.tmp, "vectors-ruling")
        os.makedirs(vdir, exist_ok=True)
        shutil.copy(os.path.join(VC.VECTORS, "INDEX.tsv"), vdir)
        with open(os.path.join(VC.VECTORS, "json_roundtrip.jsonl"), encoding="utf-8") as f:
            lines = [json.loads(x) for x in f if x.strip()]
        for v in lines:
            if v["id"] in ("edge:inf", "edge:neg_inf"):
                v["ruling"] = "T99-Q1"
            if v["id"] == "edge:neg_inf":
                v["out"]["encoded"] = "[0]"
        with open(os.path.join(vdir, "json_roundtrip.jsonl"), "w", encoding="utf-8") as f:
            f.write("".join(json.dumps(v, ensure_ascii=False) + "\n" for v in lines))
        rc, out = self.run_tool(["json_roundtrip"], vectors=vdir, fake_vectors=VC.VECTORS)
        self.assertEqual(rc, 0, out)
        m = [l for l in out.splitlines() if l.startswith("PASS json_roundtrip")]
        self.assertRegex(m[0], r"^PASS json_roundtrip.jsonl: \d+ same, 0 differ, \d+ not run, 2 ruling$")
        self.assertIn("RULING T99-Q1 json_roundtrip edge:inf: same", out)
        self.assertIn("RULING T99-Q1 json_roundtrip edge:neg_inf: differs", out)

    def test_each_fault_fails(self):
        for mode, want in [("wrong", r"DIFF sha_vectors known:abc: out.hex: expected"),
                           ("type", r"DIFF w_proc_1 \S+: out.epoch: expected \d+, got \""),
                           ("error", r"DIFF sha_vectors known:abc: error: \"boom\""),
                           ("crash", r"HELPER sha_vectors.jsonl: exit 70 after 1 of 22 answers"),
                           ("order", r"out of order")]:
            with self.subTest(mode):
                f = "w_proc_1" if mode == "type" else "sha_vectors"
                rc, out = self.run_tool([f], mode=mode)
                self.assertEqual(rc, 1, out)
                self.assertRegex(out, want)
                self.assertRegex(out, r"vectors-check: FAIL")

    def test_stale_input_and_pending(self):
        vdir = os.path.join(self.tmp, "vectors")
        os.makedirs(vdir, exist_ok=True)
        with open(os.path.join(VC.VECTORS, "INDEX.tsv")) as f:
            index = f.read()
        with open(os.path.join(vdir, "INDEX.tsv"), "w") as f:
            f.write(index)
        # assemble_goldens with its runtime file's sha256 changed: every line is stale, and a
        # `pending` or `ruling` mark does not cover a stale input (the line still fails).
        with open(os.path.join(VC.VECTORS, "assemble_goldens.jsonl")) as f:
            first = json.loads(f.readline())
        first["in"]["runtime"]["sha256"] = "0" * 64
        for mark in (None, ("pending", "P-W99 and a decision"), ("ruling", "T99-Q1")):
            with self.subTest(mark):
                v = dict(first)
                if mark:
                    v[mark[0]] = mark[1]
                with open(os.path.join(vdir, "assemble_goldens.jsonl"), "w") as f:
                    f.write(json.dumps(v) + "\n")
                rc, out = self.run_tool(["assemble_goldens"], vectors=vdir)
                self.assertEqual(rc, 1, out)
                self.assertRegex(out, r"DIFF assemble_goldens \S+: in\.runtime: \S+ has sha256 \w+, the vector 000000000000 \(stale vector\)")
                self.assertNotIn("PENDING", out)
                self.assertNotIn("RULING", out)
                self.assertRegex(out, r"FAIL assemble_goldens.jsonl: 0 same, 1 differ")
        # A pending spec line: the mark covers only an answer that differs. One that differs is
        # reported with its whole mark, counted as pending and fails nothing; one that matches
        # counts as same and one answered `not yet ported` as not run (so --all-ported still
        # fails it), neither with a PENDING line. The lines and their mark are the test's own
        # (w_path_1's first three lines), so the rule holds whatever marks the spec data
        # carries; the mark has more than one word, as the spec's marks may
        # (tests/vectors/README.md).
        with open(os.path.join(VC.VECTORS, "w_path_1.jsonl")) as f:
            real = [json.loads(x) for x in f if x.strip()][:3]
        mark = "P-W99 and a decision"
        differs, same, unported = (dict(v, pending=mark) for v in real)
        differs["out"] = {"not": "the answer"}
        with open(os.path.join(vdir, "w_path_1.jsonl"), "w") as f:
            f.write("".join(json.dumps(v) + "\n" for v in (differs, same, unported)))
        # The fake answers from its own copy: the real outs, but a digest for the third line,
        # which it cannot invert, so it answers that one `not yet ported`.
        fdir = os.path.join(self.tmp, "fake-vectors")
        os.makedirs(fdir, exist_ok=True)
        fake = [dict(v) for v in real]
        fake[2]["out"] = {"$sha256": "0" * 64, "$length": 1}
        with open(os.path.join(fdir, "w_path_1.jsonl"), "w") as f:
            f.write("".join(json.dumps(v) + "\n" for v in fake))
        rc, out = self.run_tool(["w_path_1"], vectors=vdir, fake_vectors=fdir)
        self.assertEqual(rc, 0, out)
        self.assertIn("PENDING {} w_path_1 {}: differs (".format(mark, differs["id"]), out)
        self.assertEqual(len([l for l in out.splitlines() if l.startswith("PENDING")]), 1, out)
        self.assertRegex(out, r"(?m)^PASS w_path_1.jsonl: 1 same, 0 differ, 1 not run, 1 pending$")
        self.assertNotIn("DIFF", out)
        rc, out = self.run_tool(["w_path_1"], vectors=vdir, fake_vectors=fdir, extra=["--all-ported"])
        self.assertEqual(rc, 1, out)
        self.assertRegex(out, r"(?m)^FAIL w_path_1.jsonl: 1 same, 0 differ, 1 not run, 1 pending$")

    def test_comparison_rules(self):
        c = VC.Cmp(REPO, "brand", fill=True)
        self.assertIsNone(c.diff({"a": 1, "b": [True, None]}, {"b": [True, None], "a": 1.0}))
        self.assertIsNotNone(c.diff(1, "1"))
        self.assertIsNotNone(c.diff(0, False))
        self.assertIsNotNone(c.diff(False, 0))
        self.assertIsNotNone(c.diff(None, False))
        self.assertIsNotNone(c.diff({"a": None}, {}))
        self.assertIsNone(c.diff("x {{plugin}}", "x brand"))
        self.assertIsNone(c.diff({"$b64": "/w=="}, {"$b64": "/w=="}))
        self.assertIsNone(c.diff("é", {"$b64": "w6k="}))
        self.assertIsNone(c.diff({"$sha256": "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", "$length": 3}, "abc"))
        self.assertIsNotNone(c.diff({"$sha256": "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", "$length": 4}, "abc"))
        self.assertIsNotNone(c.diff("x", 1))
        self.assertIsNotNone(c.diff([1], [1, 2]))
        nofill = VC.Cmp(REPO, "brand", fill=False)
        self.assertIsNotNone(nofill.diff("x {{plugin}}", "x brand"))


# The fake regex layer: answers `__test regex_spans` from <spans>/<file>.jsonl (its first argv
# word, as the fake helper's vectors folder; it finds the
# span file holding the line's input), keyed by pattern and input. FAKE_MODE: ok, wrong (the
# first non-empty spans of the first answer shifted by one), notported, short (one span list
# too few in the first answer), textonly (the `bytes` asks of `both` lines answered wrong).
FAKE_SPANS = r'''
import json, os, sys
sdir, args = sys.argv[1], sys.argv[2:]
if args == ["__test", "ping"]:
    print("ok"); sys.exit(0)
assert args[:2] == ["__test", "regex_spans"], args
mode = os.environ.get("FAKE_MODE", "ok")
want = {}
for name in ("secret", "marker", "class", "time", "ledger", "risk"):
    p = os.path.join(sdir, name + ".jsonl")
    if os.path.isfile(p):
        for line in open(p, encoding="utf-8"):
            if line.strip():
                v = json.loads(line)
                want[(v["pattern"], v["input"], v["mode"])] = v["spans"]
done = False
for line in sys.stdin:
    if not line.strip(): continue
    q = json.loads(line)
    inp, m = q["id"].rsplit(" ", 1)
    assert m == q["in"]["mode"]
    if mode == "notported":
        print(json.dumps({"id": q["id"], "error": "not yet ported: regex_spans"})); continue
    outs = []
    for pat in q["in"]["patterns"]:
        k = m if (pat["id"], inp, m) in want else "both"
        sp = want[(pat["id"], inp, k)]
        if mode == "textonly" and k == "both" and m == "bytes":
            sp = sp + [[[0, 0]]]
        outs.append(sp)
    if not done and mode == "wrong":
        for o in outs:
            if o:
                o[0][0] = [o[0][0][0] + 1, o[0][0][1]]; done = True; break
    if not done and mode == "short":
        outs = outs[:-1]; done = True
    print(json.dumps({"id": q["id"], "out": outs}))
'''


def line_count(folder, name):
    """The non-blank lines of <folder>/<name>.jsonl."""
    with open(os.path.join(folder, name + ".jsonl"), encoding="utf-8") as f:
        return sum(1 for x in f if x.strip())


class RegexSpans(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.mkdtemp(prefix="vectors-spans-test-")
        cls.fake = os.path.join(cls.tmp, "fake_spans.py")
        with open(cls.fake, "w") as f:
            f.write(FAKE_SPANS)

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.tmp)

    def run_tool(self, mode, extra=(), spans=None):
        old = {k: os.environ.get(k) for k in ("FAKE_MODE",)}
        os.environ.update({"FAKE_MODE": mode})
        try:
            out = io.StringIO()
            argv = ["--helper", "cmd={} -I {} {}".format(sys.executable, self.fake, spans or VC.SPANS), "--regex-spans"]
            if spans:
                argv += ["--spans", spans]
            rc = VC.main(argv + list(extra), out=out)
        finally:
            for k, v in old.items():
                if v is None:
                    os.environ.pop(k, None)
                else:
                    os.environ[k] = v
        return rc, out.getvalue()

    def test_answers_from_the_goldens_pass(self):
        rc, out = self.run_tool("ok")
        self.assertEqual(rc, 0, out)
        total = sum(line_count(VC.SPANS, f) for f in VC.SPAN_FILES)
        self.assertRegex(out, r"vectors-check --regex-spans: PASS \({} span files, {} same, 0 differ, 0 not run\)\n$".format(
            len(VC.SPAN_FILES), total))

    def test_faults_fail(self):
        for mode, want in (("wrong", r"DIFF marker \S+ \S+ \((?:both|bytes|text)\): (?:bytes|text) mode: spans\[0\]\[0\]\[0\]: expected"),
                           ("short", r"DIFF marker \S+ \S+ \(\w+\): out is not a list of \d+ span lists"),
                           ("textonly", r"DIFF marker \S+ \S+ \(both\): bytes mode: spans: expected \d+ items")):
            with self.subTest(mode):
                rc, out = self.run_tool(mode, ["--file", "marker"])
                self.assertEqual(rc, 1, out)
                self.assertRegex(out, want)
                self.assertRegex(out, r"FAIL marker.jsonl: \d+ same, [1-9]\d* differ, 0 not run\n")

    def test_not_ported_is_not_run_unless_all_ported(self):
        rc, out = self.run_tool("notported", ["--file", "time"])
        self.assertEqual(rc, 0, out)
        self.assertRegex(out, r"NOT RUN time.jsonl: 0 same, 0 differ, 516 not run\n")
        self.assertRegex(out, r"vectors-check --regex-spans: NOT RUN \(1 span files, 0 same, 0 differ, 516 not run\)")
        rc, out = self.run_tool("notported", ["--file", "time", "--all-ported"])
        self.assertEqual(rc, 1, out)

    def test_a_stale_input_is_a_setup_error(self):
        d = os.path.join(self.tmp, "stale")
        shutil.copytree(VC.SPANS, d)
        p = os.path.join(d, "inputs.jsonl")
        with open(p, encoding="utf-8") as f:
            rows = [json.loads(x) for x in f if x.strip()]
        rows[0]["length"] += 1
        with open(p, "w", encoding="utf-8") as f:
            f.write("".join(json.dumps(r) + "\n" for r in rows))
        with self.assertRaises(SystemExit) as e:
            self.run_tool("ok", ["--file", "time"], spans=d)
        self.assertEqual(e.exception.code, 2)

    def test_an_unknown_span_file_is_a_setup_error(self):
        """a span file outside SPAN_FILES (a class the generator added) is never skipped in silence"""
        d = os.path.join(self.tmp, "unknown")
        shutil.copytree(VC.SPANS, d)
        shutil.copy(os.path.join(d, "time.jsonl"), os.path.join(d, "newclass.jsonl"))
        err = io.StringIO()
        with self.assertRaises(SystemExit) as e, contextlib.redirect_stderr(err):
            self.run_tool("ok", spans=d)
        self.assertEqual(e.exception.code, 2)
        self.assertIn("span files this runner does not know: newclass", err.getvalue())

    def test_byte_values(self):
        self.assertEqual(VC.byte_value("é"), b"\xc3\xa9")
        self.assertEqual(VC.byte_value({"$cat": ["a", {"$hex": "ff00"}, {"$rep": "xy", "n": 3}]}), b"a\xff\x00xyxyxy")
        with self.assertRaises(ValueError):
            VC.byte_value({"$rep": "x"})


if __name__ == "__main__":
    unittest.main()
