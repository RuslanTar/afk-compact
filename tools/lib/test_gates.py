"""Tests of tools/gates' attribution gate (BT-08): each alternative counts only when no letter or
digit joins it on either side, so `regenerated with tools/vectors-gen --write` in a merge message is
no hit, while real attribution still is, in a file and in a commit message: also inside Markdown
`_..._` or `__...__`, after `x_`, a bare `-` or a hyphenated compound (`AI-`, `re-`, `x-`), and right
after a string escape (`\\n`, `\\t`, `\\r`, `\\x0a`, `\\u000a`) or a percent escape (`%0A`), where
the escape's letter or digits do not join. The end-to-end part runs the tool copied into a small git
repo of its own (its REPO is that repo, so `git log` reads that repo's history).

The attribution texts are split here so this file does not say them itself.
"""
import importlib.machinery, importlib.util, os, shutil, subprocess, sys, tempfile, unittest

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
TOOL = os.path.join(REPO, "tools", "gates")

GEN = "Gener" + "ated with"
COAUTH = "Co-" + "authored-by:"
EMAIL = "noreply" + "@anthropic.com"
URL = "claude" + ".ai/code"
BS = "\\"
REFUSED = [GEN + " a tool", COAUTH + " Someone <x@example.invalid>", "<" + EMAIL + ">",
           "https://" + URL, GEN.upper(), "-" + COAUTH, "(" + URL + "/x)",
           "_" + GEN + " Claude Code_", "__" + GEN + " X__", "x_" + COAUTH + " y",
           COAUTH[:-1] + "_x", "*" + GEN + " X*", "x_-" + GEN + " y", "--" + GEN + " y",
           "x - " + GEN + " y", "(-" + URL + ")",
           # hyphenated compounds
           "re-" + GEN.lower() + " tools/vectors-gen --write", "auto-" + GEN.lower() + " tools/build",
           "pre-" + GEN.lower() + " x", "machine-" + GEN.lower() + " x", "x-" + COAUTH + " y",
           "2-" + GEN.lower() + " x", "no-" + EMAIL, "This file was AI-" + GEN.lower() + " a tool",
           "LLM-" + GEN.lower() + " a tool",
           # escapes inside string literals and JSON, and percent escapes
           '"msg' + BS + "n" + BS + "n" + COAUTH + ' Bot <b@example.invalid>"',
           '"msg' + BS + "n" + GEN + ' a tool"', "x" + BS + "t" + GEN + " y",
           "x" + BS + "r" + BS + "n" + GEN + " y", '{"body": "x' + BS + "n" + COAUTH + ' Bot"}',
           "x" + BS + "x0a" + COAUTH + " y", "x" + BS + "u000A" + GEN + " y",
           "body=fix%0A%0A" + COAUTH[:-1] + "%3A%20Bot", "a%20" + URL]
PASSED = ["regenerated with tools/vectors-gen --write", "degenerated with time",
          "Re" + GEN.lower() + " care", "xnoreply" + "@anthropic.community", "my" + URL + "s",
          GEN + "in reach", "foo" + COAUTH + " x", "1" + GEN + " x",
          # an escape-like text that is no escape still joins
          BS + "nre" + GEN.lower() + " x", "%0Are" + GEN.lower() + " x", BS + "xyz" + GEN.lower() + " x",
          BS + "u00zz" + GEN.lower() + " x"]


def load_gates():
    loader = importlib.machinery.SourceFileLoader("gates_tool", TOOL)
    spec = importlib.util.spec_from_loader("gates_tool", loader)
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


def git(cwd, *args):
    env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull, HOME=cwd,
               GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@example.invalid",
               GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@example.invalid")
    r = subprocess.run(["git", "-C", cwd] + list(args), capture_output=True, text=True, env=env)
    if r.returncode:
        raise AssertionError("git {}: {}".format(" ".join(args), r.stderr))
    return r.stdout.strip()


class Pattern(unittest.TestCase):
    def setUp(self):
        self.rx = load_gates().ATTRIBUTION

    def test_refused(self):
        for line in REFUSED:
            with self.subTest(line=line):
                self.assertIsNotNone(self.rx.search(line))

    def test_passed(self):
        for line in PASSED:
            with self.subTest(line=line):
                self.assertIsNone(self.rx.search(line))


class EndToEnd(unittest.TestCase):
    """tools/gates TARGET --names N --brand b --only attribution in a repo of its own."""

    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="gates-")
        self.addCleanup(shutil.rmtree, self.root)
        os.makedirs(os.path.join(self.root, "tools"))
        shutil.copy2(TOOL, os.path.join(self.root, "tools", "gates"))
        self.names = os.path.join(self.root, "names.txt")
        with open(self.names, "w", encoding="utf-8") as f:
            f.write("zzqqnotaname\n")
        git(self.root, "init", "-q")
        self.commit("base", {"names.txt": None, "tools/gates": None})

    def commit(self, message, files):
        for rel, text in files.items():
            if text is not None:
                with open(os.path.join(self.root, rel), "w", encoding="utf-8") as f:
                    f.write(text)
            git(self.root, "add", rel)
        git(self.root, "commit", "-q", "-m", message)
        return git(self.root, "rev-parse", "HEAD")[:10]

    def gates(self, target, *extra):
        r = subprocess.run([sys.executable, "-B", os.path.join(self.root, "tools", "gates"), target,
                            "--names", self.names, "--brand", "b", "--only", "attribution"] + list(extra),
                           cwd=self.root, capture_output=True, text=True)
        return r.returncode, r.stdout

    def test_passed_lines_pass(self):
        sha = self.commit("Merge x: tests " + PASSED[0] + "\n\n" + "\n".join(PASSED[1:]),
                          {"doc.txt": "\n".join(PASSED) + "\n"})
        code, out = self.gates("doc.txt")
        self.assertEqual(code, 0, out)
        self.assertNotIn("GATE attribution", out)
        self.assertNotIn(sha, out)
        self.assertRegex(out, r"(?m)^GATES: PASS ")

    def test_refused_file_lines(self):
        self.commit("plain", {"doc.txt": "ok\n" + "\n".join(REFUSED) + "\n"})
        code, out = self.gates("doc.txt", "--no-git-log")
        self.assertEqual(code, 1, out)
        for no in range(2, 2 + len(REFUSED)):
            self.assertRegex(out, r"(?m)^GATE attribution doc\.txt:{}: ".format(no))
        self.assertRegex(out, r"(?m)^GATES: FAIL ")

    def test_refused_commit_messages(self):
        shas = {}
        for line in (GEN + " a tool", COAUTH + " Someone <x@example.invalid>", EMAIL, URL,
                     "_" + GEN + " X_", "Merge y: auto-" + GEN.lower() + " tools/build",
                     "AI-" + GEN.lower() + " a tool", "x" + BS + "n" + COAUTH + " Bot",
                     "fix%0A" + GEN + " a tool"):
            shas[line] = self.commit("change\n\n" + line, {"doc.txt": line[:3] + "\n"})
        self.commit("regenerated with tools/vectors-gen --write", {"doc.txt": "clean\n"})
        self.commit("Merge y: degenerated with time", {"doc.txt": "clean 2\n"})
        code, out = self.gates("doc.txt")
        self.assertEqual(code, 1, out)
        for sha in shas.values():
            self.assertRegex(out, r"(?m)^GATE attribution commit {}: ".format(sha))
        self.assertEqual(out.count("GATE attribution commit "), len(shas), out)


class CrateLauncher(unittest.TestCase):
    """A crate folder (a Cargo.toml: native/) is a source tree, never a docs target, so
    `tools/gates <crate> --only launcher` runs the launcher gate's three text rules over it
    (gates.md R0b item 6): a planted bare call is reported, the clean crate passes."""

    setUp = EndToEnd.setUp
    commit = EndToEnd.commit

    def crate(self, line):
        os.makedirs(os.path.join(self.root, "crate", "src"))
        files = {"crate/Cargo.toml": '[package]\nname = "x"\nversion = "0.0.0"\n',
                 "crate/src/lib.rs": "// a module\n" + line + "\n"}
        self.commit("crate", files)

    def launcher(self):
        r = subprocess.run([sys.executable, "-B", os.path.join(self.root, "tools", "gates"), "crate",
                            "--names", self.names, "--brand", "b", "--no-git-log", "--only", "launcher"],
                           cwd=self.root, capture_output=True, text=True)
        return r.returncode, r.stdout

    def test_crate_is_no_docs_target(self):
        self.crate("// nothing")
        self.assertFalse(load_gates().is_docs_target(os.path.join(self.root, "crate")))

    def test_planted_bare_call_is_reported(self):
        self.crate("// run b-store status")
        code, out = self.launcher()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^GATE launcher crate/src/lib\.rs:2: AT-PK-01 bare-call: 'b-store s'")
        self.assertRegex(out, r"(?m)^GATES: FAIL ")

    def test_clean_crate_passes(self):
        self.crate("// run <store> status")
        code, out = self.launcher()
        self.assertEqual(code, 0, out)
        self.assertNotIn("GATE launcher", out)
        self.assertRegex(out, r"(?m)^GATES: PASS ")


if __name__ == "__main__":
    unittest.main()
