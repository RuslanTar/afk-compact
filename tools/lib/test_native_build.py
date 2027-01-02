"""tools/native-build over a stand-in for cargo: the Windows entry, which a windows-amd64 build leaves beside the helper,
counts in the size gates and in --repro. Nothing is compiled."""
import contextlib
import importlib.machinery
import importlib.util
import io
import os
import shutil
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))


def load():
    loader = importlib.machinery.SourceFileLoader("native_build", os.path.join(os.path.dirname(HERE), "native-build"))
    m = importlib.util.module_from_spec(importlib.util.spec_from_loader("native_build", loader))
    loader.exec_module(m)
    return m


class Entry(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="native-build-")
        self.addCleanup(shutil.rmtree, self.d, ignore_errors=True)
        self.m = load()
        self.m.toolchain_env = lambda: {"CARGO_HOME": self.d}
        self.m.foreign_cargo_configs = lambda home: []
        self.m.scrubbed_env = lambda: ({}, [])
        self.m.host_plan = lambda: None

    def run_build(self, entry, again=None):
        """main()'s exit code and output for windows-amd64: `entry`, `again`: the entry's bytes, or its size."""
        builds = []

        def build(plan, rust, how, target_dir, homes, log):
            rel = os.path.join(self.d, "b%d" % len(builds))
            os.makedirs(rel, exist_ok=True)
            for name, what in (("store.exe", b"helper"), ("entry.exe", again if builds and again else entry)):
                with open(os.path.join(rel, name), "wb") as f:
                    f.truncate(what) if isinstance(what, int) else f.write(what)
            builds.append(target_dir)
            return 0, os.path.join(rel, "store.exe"), 0.0
        self.m.build = build
        argv = ["--target", "windows-amd64", "--out", os.path.join(self.d, "out"), "--target-dir", os.path.join(self.d, "t")]
        said = io.StringIO()
        with contextlib.redirect_stdout(said):
            rc = self.m.main(argv + (["--repro", os.path.join(self.d, "r")] if again else []))
        return rc, said.getvalue()

    def test_it_is_left_beside_the_helper(self):
        rc, said = self.run_build(b"entry")
        self.assertEqual(rc, 0, said)
        with open(os.path.join(self.d, "out", self.m.ENTRY_FILE), "rb") as f:
            self.assertEqual(f.read(), b"entry")

    def test_one_that_is_too_large_fails(self):
        self.assertEqual(self.run_build(self.m.MAX_ONE)[0], 0)
        rc, said = self.run_build(self.m.MAX_ONE + 1)
        self.assertEqual(rc, 1, said)
        self.assertIn("FAIL {}".format(self.m.ENTRY_FILE), said)

    def test_it_is_built_the_same_twice(self):
        self.assertEqual(self.run_build(b"entry", b"entry")[0], 0)
        rc, said = self.run_build(b"entry", b"other")
        self.assertEqual(rc, 1, said)
        self.assertIn("FAIL repro {}".format(self.m.ENTRY_FILE), said)


if __name__ == "__main__":
    unittest.main()
