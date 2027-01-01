"""No Perl file defines one sub twice in a package. Perl keeps the later one without a word at run
time, and a merge of two branches can bring such a pair with no conflict (hook.pl, 0.1.26: a
compaction in Claude Code's own form lost its precompact_fallback row that way)."""
import importlib.machinery
import importlib.util
import os
import re
import subprocess
import unittest

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
_LOADER = importlib.machinery.SourceFileLoader("gates_for_subs", os.path.join(REPO, "tools", "gates"))
_SPEC = importlib.util.spec_from_loader("gates_for_subs", _LOADER)
GATES = importlib.util.module_from_spec(_SPEC)
_LOADER.exec_module(GATES)
twice = GATES.perl_twice   # the one-sub gate reads plugin/helper with it; here every Perl file of the repo


def perl_files():
    for top in ("plugin", "src", "tests", "tools"):
        for folder, dirs, names in os.walk(os.path.join(REPO, top)):
            dirs[:] = [d for d in dirs if d not in ("node_modules", "tmp", "__pycache__")]
            for name in names:
                path = os.path.join(folder, name)
                if not os.path.isfile(path):
                    continue
                with open(path, "rb") as f:
                    head = f.read(64)
                if name.endswith((".pm", ".pl")) or re.match(rb"#!\S*perl|#!/usr/bin/env perl", head):
                    yield path


class OneSubOnePackage(unittest.TestCase):
    def test_a_pair_is_found(self):
        self.assertEqual(twice("package a;\nsub x {\n}\npackage b;\nsub x {\n}\nsub x {\n}\n__END__\nsub x {\n"),
                         [("b", "x", 5, 7)])

    def test_any_column_and_a_brace_below(self):
        self.assertEqual(twice("package a;\nsub x;\nsub x { 1 }\n  sub y\n  {\n}\nsub y { 2 }\nsub z # text\n{\n}\nsub z {\n}\n"),
                         [("a", "y", 4, 7), ("a", "z", 8, 11)])

    def test_no_file_has_one(self):
        paths = sorted(perl_files())
        self.assertGreater(len(paths), 100)
        found = []
        for path in paths:
            with open(path, encoding="utf-8", errors="replace") as f:
                found += [(os.path.relpath(path, REPO),) + hit for hit in twice(f.read())]
        self.assertEqual(found, [])


if __name__ == "__main__":
    unittest.main()
