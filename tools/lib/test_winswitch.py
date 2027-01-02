"""Tests of tools/lib/winswitch.py: each part of the Windows switch alone is refused, in the source tree by
tools/build and in a plugin folder by tools/gates' rule; all of them together pass, off as they are today and
on after --flip. The whole way through tools/release and tools/bundle: test_bundle's Routed."""
import contextlib, importlib.machinery, importlib.util, io, json, os, shutil, tempfile, unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
import winswitch as W  # noqa: E402


def load(name):
    loader = importlib.machinery.SourceFileLoader(name + "_for_test_winswitch", os.path.join(REPO, "tools", name))
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader(loader.name, loader))
    loader.exec_module(mod)
    return mod


BUILD = load("build")
with open(os.path.join(REPO, "brand.json"), encoding="utf-8") as _f:
    BRAND = json.load(_f)
NAME = BRAND["name"]
ROWS = "windows-amd64 exe a.exe\nwindows-arm64 exe b.exe\n"


def text(*path):
    with open(os.path.join(*path), encoding="utf-8") as f:
        return f.read()


class Case(unittest.TestCase):
    """A copy of the source parts, and what tools/build renders from it."""

    def setUp(self):
        self.d = os.path.realpath(tempfile.mkdtemp(prefix="test-winswitch-"))
        self.addCleanup(shutil.rmtree, self.d, True)
        for rel in ("src", "plugin", "brand.json", "LICENSE", "tests/fixtures/settings", "tools/lib/settings-table.pl",
                    "tools/lib/export-schema.pl"):
            src, dst = os.path.join(REPO, *rel.split("/")), os.path.join(self.d, *rel.split("/"))
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            if os.path.isdir(src):
                shutil.copytree(src, dst)
            elif os.path.exists(src):
                shutil.copy2(src, dst)

    def edit(self, rel, old, new):
        path = os.path.join(self.d, *rel.split("/"))
        t = text(path)
        self.assertEqual(t.count(old), 1, (rel, old))
        with open(path, "w", encoding="utf-8") as f:
            f.write(t.replace(old, new))

    def plan(self):
        """(None, what tools/build renders) or (its exit code, what it said)."""
        err = io.StringIO()
        with mock.patch.object(BUILD, "REPO", self.d), contextlib.redirect_stderr(err):
            try:
                return None, BUILD.plan(BRAND)[0]
            except SystemExit as e:
                return e.code, err.getvalue()


class Source(Case):
    def test_all_off_and_all_on(self):
        code, gen = self.plan()
        self.assertIsNone(code, gen)
        name = "plugin/scripts/{}-store".format(NAME)
        self.assertEqual(gen[name][0], text(REPO, *name.split("/")))
        self.assertNotIn("@routed", gen[name][0])
        W.flip(self.d)
        code, gen = self.plan()
        self.assertIsNone(code, gen)
        self.assertIn("\nstore_windows_routed=1\n", gen[name][0])
        self.assertNotIn("@routed", gen[name][0])
        self.assertIn("\nstore_operand() {\n", gen[name][0])
        self.assertIn("pub const WINDOWS_ROUTED: bool = true;\n", gen[BUILD.ENTRY_RS][0])
        self.assertIn('"{}"'.format(W.mark(gen[name][0])), gen[BUILD.ENTRY_RS][0])
        hooks = W.hook_commands(json.loads(gen["plugin/hooks/hooks.json"][0]))
        self.assertEqual(len(hooks), 12)
        for ev, h in hooks:
            self.assertEqual(h["command"], "${CLAUDE_PLUGIN_ROOT}/scripts/" + NAME + "-store")
            self.assertEqual(h["args"][:2], ["hook", ev])
        # the watchdog's times do not follow the form
        self.assertEqual({(ev, h["timeout"]) for ev, h in hooks},
                         {(ev, h["timeout"]) for ev, h in W.hook_commands(json.loads(text(REPO, "src", "hooks.json")))})
        with self.assertRaisesRegex(ValueError, "nothing to turn on"):
            W.flip(self.d)

    def test_one_part_alone(self):
        flag = ("src/native/routing.json", '"windows_routed": false', '"windows_routed": true')
        mod = ("plugin/" + W.MOD, "WINDOWS_ROUTING: boolean = false", "WINDOWS_ROUTING: boolean = true")
        for what, parts, want in (("the flag", [flag], "WINDOWS_ROUTING in plugin/hooks/lib/platform.ts is off, and windows_routed is on"),
                                  ("the mod", [mod], "WINDOWS_ROUTING in plugin/hooks/lib/platform.ts is on, and windows_routed is off"),
                                  ("both without the hooks", [flag, mod], "the form of src/hooks.json without a shell is off")):
            with self.subTest(what):
                keep = {rel: text(self.d, *rel.split("/")) for rel, _, _ in parts}
                for p in parts:
                    self.edit(*p)
                code, said = self.plan()
                self.assertEqual(code, 2, said)
                self.assertIn(want, said)
                for rel, t in keep.items():
                    with open(os.path.join(self.d, *rel.split("/")), "w", encoding="utf-8") as f:
                        f.write(t)
        path = os.path.join(self.d, "src", "hooks.json")
        whole = text(path)
        with open(path, "w", encoding="utf-8") as f:
            f.write(W.without_shell(whole))
        code, said = self.plan()
        self.assertEqual(code, 2, said)
        self.assertIn("the form of src/hooks.json without a shell is on, and windows_routed is off", said)
        # one hook of them all
        i = whole.index("\n", whole.index('"command":'))
        with open(path, "w", encoding="utf-8") as f:
            f.write(W.without_shell(whole[:i]) + whole[i:])
        code, said = self.plan()
        self.assertEqual(code, 2, said)
        self.assertIn("without a shell is neither on nor off", said)

    def test_a_manifest_of_the_source_is_read_but_not_wanted(self):
        W.flip(self.d)
        path = os.path.join(self.d, "src", "native", "MANIFEST")
        for rows, want in ((ROWS, None), (ROWS.split("\n")[0] + "\n", "no line for windows-arm64")):
            with open(path, "w", encoding="utf-8") as f:
                f.write(rows)
            code, said = self.plan()
            self.assertEqual(code, 2 if want else None, said)
            if want:
                self.assertIn(want, said)


class Plugin(Case):
    def built(self, routed):
        """A plugin folder as tools/release leaves it, off or on; the entry is a stand-in with its table's mark."""
        if routed:
            W.flip(self.d)
        code, gen = self.plan()
        self.assertIsNone(code, gen)
        for rel, (t, _) in gen.items():
            if rel.startswith("plugin/"):
                with open(os.path.join(self.d, *rel.split("/")), "w", encoding="utf-8") as f:
                    f.write(t)
        self.p = os.path.join(self.d, "plugin")
        self.exe = os.path.join(self.p, "scripts", NAME + "-store.exe")
        os.makedirs(os.path.join(self.p, "scripts", "native"))
        self.manifest(ROWS)
        if routed:
            self.entry(W.mark(text(self.p, "scripts", NAME + "-store")))

    def entry(self, held):
        with open(self.exe, "wb") as f:
            f.write(b"MZ\0\x90" + held.encode() + b"\0more")

    def manifest(self, rows):
        with open(os.path.join(self.p, "scripts", "native", "MANIFEST"), "w", encoding="utf-8") as f:
            f.write(rows)

    def says(self, want):
        got = W.plugin_problems(self.p, NAME)
        self.assertEqual(len(got), 1 if want else 0, got)
        if want:
            self.assertIn(want, got[0])

    def test_off(self):
        self.built(False)
        self.says(None)
        self.entry("")
        self.says("store.exe is there, and windows_routed is off")

    def test_on(self):
        self.built(True)
        self.says(None)
        right = W.mark(text(self.p, "scripts", NAME + "-store"))
        self.assertRegex(right, r"^store-entry-table routed=1 [0-9a-f]{16}$")
        for held in ("", right.replace("routed=1", "routed=0"), right[:-1] + ("0" if right[-1] != "0" else "1")):
            self.entry(held)
            self.says("store.exe was compiled with another table")
        os.unlink(self.exe)
        self.says("store.exe is missing, and windows_routed is on")
        self.manifest("darwin-arm64 exe a\n")    # an install folder for a Mac
        self.says(None)
        self.entry(right)
        self.says("store.exe is there, and windows_routed is on, with no manifest line for Windows")
        self.manifest("windows-amd64 exe a.exe\n")
        self.says("MANIFEST: no line for windows-arm64")

    def test_a_part_left_behind(self):
        self.built(True)
        self.edit("plugin/" + W.MOD, "WINDOWS_ROUTING: boolean = true", "WINDOWS_ROUTING: boolean = false")
        self.says("WINDOWS_ROUTING in hooks/lib/platform.ts is off, and windows_routed is on")
        self.edit("plugin/" + W.MOD, "WINDOWS_ROUTING: boolean = false", "WINDOWS_ROUTING: boolean = true")
        shutil.copyfile(os.path.join(REPO, "plugin", "hooks", "hooks.json"), os.path.join(self.p, "hooks", "hooks.json"))
        self.says("the form of hooks/hooks.json without a shell is off")

    def test_the_gates_take_each_form_with_its_flag(self):
        gates = load("gates")
        hits = lambda: [h[3] for h in gates.launcher_hits(self.p, NAME) if h[2] in ("AT-PK-01 hooks", "AT-PK-01 windows-switch")]
        self.built(True)
        self.assertEqual(hits(), [])
        path = os.path.join(self.p, "hooks", "hooks.json")
        on = text(path)
        with open(path, "w", encoding="utf-8") as f:
            f.write(on.replace('"hook", "Stop"]', '"hook", "SubagentStop"]'))
        self.assertRegex(hits()[0], "AT-PK-01 hooks: Stop command .*, as command and args without a shell")
        with open(path, "w", encoding="utf-8") as f:
            f.write(text(REPO, "plugin", "hooks", "hooks.json"))
        self.assertEqual(len(hits()), 13)
        with open(os.path.join(self.p, "scripts", NAME + "-store"), "w", encoding="utf-8") as f:
            f.write(text(REPO, "plugin", "scripts", NAME + "-store"))
        with open(path, "w", encoding="utf-8") as f:
            f.write(on)
        self.assertEqual(len([h for h in hits() if "AT-PK-01 hooks" in h]), 12)


if __name__ == "__main__":
    unittest.main()
