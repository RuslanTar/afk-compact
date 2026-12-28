"""Tests of tools/fixtures-gen's rename drill report: what the outer --check prints when the
drill's inner run (a copy renamed to DRILL_BRAND: the regenerate step, then --check) fails.

The inner --check prints its section lines first and its problems last, so the drill does not
read its output for them: the inner run writes its problem list as JSON to the file
FIXTURES_GEN_DRILL_PROBLEMS names, and each of those problems becomes one outer problem under the
drill's name. A run that wrote no list (the regenerate step, or a crash before the list) gives
one problem with the last lines of its output, where a traceback ends.

Pinned here: drill_failure on each of those inputs, and, end to end, a real drill over a copy of
tests/fixtures whose canary install plants no $HOME (a mutant): the outer problems name that
inner problem, not the inner run's first section lines."""
import contextlib, importlib.machinery, importlib.util, io, json, os, shutil, tempfile, types, unittest
from unittest import mock

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))


def load(name, rel):
    loader = importlib.machinery.SourceFileLoader(name, os.path.join(REPO, *rel.split("/")))
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader(name, loader))
    loader.exec_module(mod)
    return mod


FG = load("tools_fixtures_gen_drill", "tools/fixtures-gen")
HOME_PROBLEM = "setups/wb-canary-install.json: no $HOME path is planted"


def plant_no_home(recipe):
    """Rewrite the canary install recipe at `recipe` so that no file it writes holds $HOME (each
    $HOME in a step's json, jsonl or content becomes $TMP/elsewhere; the write paths stay).
    Returns how many were rewritten."""
    with open(recipe, encoding="utf-8") as f:
        doc = json.load(f)
    n = 0
    for step in doc["setup"]:
        for k in ("json", "jsonl", "content", "text"):
            if k in step:
                before = json.dumps(step[k], ensure_ascii=False)
                n += before.count("$HOME")
                step[k] = json.loads(before.replace("$HOME", "$TMP/elsewhere"))
    with open(recipe, "w", encoding="utf-8", newline="\n") as f:
        f.write(json.dumps(doc, indent=2, ensure_ascii=False) + "\n")
    return n


class DrillFailure(unittest.TestCase):
    OUT = "\n".join(["parse: x", "expected: y", "secrets: z", "bd2: a", "sequences: b", "scope: c", "queue: d",
                     "Traceback (most recent call last):", '  File "fixtures-gen", line 9', "KeyError: 'name'"]) + "\n"
    HEAD = "rename drill: `tools/fixtures-gen --check` exit 1 after renaming to " + FG.DRILL_BRAND["name"]

    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="fixtures-drill-")
        self.addCleanup(shutil.rmtree, self.d, True)
        self.r = types.SimpleNamespace(returncode=1, stdout=self.OUT)
        self.list = os.path.join(self.d, "problems.json")

    def put(self, text):
        with open(self.list, "w", encoding="utf-8") as f:
            f.write(text)

    def test_a_list_gives_one_problem_each(self):
        self.put(json.dumps([HOME_PROBLEM, "drift differs x"]))
        self.assertEqual(FG.drill_failure(["--check"], self.r, self.list),
                         [self.HEAD + ": " + HOME_PROBLEM, self.HEAD + ": drift differs x"])

    def test_no_list_gives_the_output_tail(self):
        want = [self.HEAD + ": sequences: b | scope: c | queue: d | Traceback (most recent call last): | "
                '  File "fixtures-gen", line 9 | KeyError: \'name\'']
        self.assertEqual(FG.drill_failure(["--check"], self.r, os.path.join(self.d, "none.json")), want)
        self.put("[]")                    # an empty list says nothing: the tail
        self.assertEqual(FG.drill_failure(["--check"], self.r, self.list), want)
        self.put("[\"torn")               # a list cut short: the tail
        self.assertEqual(FG.drill_failure(["--check"], self.r, self.list), want)

    def test_regenerate_step(self):
        r = types.SimpleNamespace(returncode=2, stdout="")
        self.assertEqual(FG.drill_failure([], r, self.list),
                         ["rename drill: `tools/fixtures-gen` exit 2 after renaming to {}: no output".format(
                             FG.DRILL_BRAND["name"])])


class DrillEndToEnd(unittest.TestCase):
    def test_inner_problems_reach_the_outer_list(self):
        d = tempfile.mkdtemp(prefix="fixtures-drill-fix-")
        self.addCleanup(shutil.rmtree, d, True)
        fix = os.path.join(d, "fixtures")
        shutil.copytree(FG.FIX, fix, symlinks=True)
        self.assertGreater(plant_no_home(os.path.join(fix, "setups", "wb-canary-install.json")), 0)
        env = {k: v for k, v in os.environ.items() if k not in (FG.NO_DRILL_ENV, FG.DRILL_PROBLEMS_ENV)}
        with mock.patch.object(FG, "FIX", fix), mock.patch.dict(os.environ, env, clear=True), \
                contextlib.redirect_stdout(io.StringIO()):
            problems = FG.rename_drill(FG.brand())
        self.assertIn(DrillFailure.HEAD + ": " + HOME_PROBLEM, problems)
        for p in problems:
            self.assertTrue(p.startswith(DrillFailure.HEAD + ": setups/"), p)


if __name__ == "__main__":
    unittest.main()
