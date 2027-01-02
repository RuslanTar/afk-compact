"""Tests of tools/bundle: the folder to install from and the zip, with stand-in native files (shell scripts
that answer `ident` as the helper does). The plugin, tools/build and tools/gates are the commit HEAD's, as
for the tool; no test depends on what HEAD's launcher routes. Routed: a commit of its own in a clone, with
every part of the Windows switch turned on, through tools/build, tools/release and tools/bundle."""
import contextlib, importlib.machinery, importlib.util, io, json, os, re, shutil, stat, subprocess, sys, tempfile, unittest, zipfile

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))


def load(name):
    loader = importlib.machinery.SourceFileLoader(name + "_for_test_bundle", os.path.join(REPO, "tools", name))
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader(loader.name, loader))
    loader.exec_module(mod)
    return mod


T = load("bundle")
R = T.R
FOUR = ["darwin-arm64", "darwin-amd64", "linux-arm64", "linux-amd64"]
STAND_IN = """#!/bin/sh
# {}
[ $# -gt 0 ] || exit 64    # the launcher's probe (tests/launcher/SPEC.md SEL-7)
if [ "$1" = ident ]; then
  echo '{{"pid":1,"pid_lstart":"x","execpath_version":null,"watch":null,"restart":"off","restart_reports":[]}}'
fi
"""


@unittest.skipUnless(R.own_tree(), "needs a checkout: a copy has no commit")
class Case(unittest.TestCase):
    def setUp(self):
        self.d = os.path.realpath(tempfile.mkdtemp(prefix="test-bundle-"))
        self.addCleanup(shutil.rmtree, self.d, True)
        self.out = os.path.join(self.d, "out")
        self.put(R, "NB", R.NB)    # main sets it

    def put(self, where, name, value):
        self.addCleanup(setattr, where, name, getattr(where, name))
        setattr(where, name, value)

    def main(self, *argv):
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
            try:
                code = T.main(list(argv))
            except SystemExit as e:
                code = e.code
        return code, out.getvalue()

    def nothing_left(self):
        self.assertEqual([f for f in os.listdir(self.d) if "out" in f], [])


class Local(Case):
    def native(self, text=STAND_IN):
        path = os.path.join(self.d, "given")
        R.write(path, text.format("a build"))    # mode 644: a download has no executable bit
        return path

    def local(self, path, *more, **kw):
        return self.main("local", "--commit", "HEAD", "--native", path, "--sha256", kw.get("sha") or R.sha256(path),
                         "--out", self.out, *more)

    def test_a_folder_to_install_from(self):
        code, text = self.local(self.native(), "--allow-unrouted", "--built-from", "HEAD")
        self.assertEqual(code, 0, text)
        self.assertRegex(text, r"(?m)^BUNDLE: PASS.* -> " + self.out + "$")
        self.assertRegex(text, r"(?m)^OK   the launcher starts the native file, and Perl with STORE_HELPER=perl$")
        self.assertNotIn("WARN no --built-from", text)
        self.assertEqual(sorted(os.listdir(self.out)), [".claude-plugin", "plugin"])
        with open(os.path.join(self.out, ".claude-plugin", "marketplace.json"), encoding="utf-8") as f:
            self.assertEqual(json.load(f)["plugins"][0]["source"], "./plugin")
        plan = R.NB.host_plan()
        native = os.path.join(self.out, "plugin", "scripts", "native")
        self.assertEqual({f: stat.S_IMODE(os.stat(os.path.join(native, f)).st_mode) for f in os.listdir(native)},
                         {"store-" + plan: 0o755, "MANIFEST": 0o644, "SHA256SUMS": 0o644})
        tracked = subprocess.run(["git", "-C", REPO, "ls-tree", "-r", "--name-only", "HEAD", "plugin"], check=True,
                                 stdout=subprocess.PIPE, text=True).stdout.split("\n")[:-1]
        have = {"plugin/" + f for f in T.tree(os.path.join(self.out, "plugin")) if not f.startswith("scripts/native/")}
        self.assertEqual(have, set(tracked))

    def test_refused(self):
        """Another file than the one named, and a launcher that would run Perl: nothing is written."""
        code, text = self.local(self.native(), sha="0" * 64)
        self.assertEqual(code, 1, text)
        self.assertRegex(text, r"(?m)^FAIL .*given has sha256 [0-9a-f]{64}, not the one given$")
        self.put(T, "routes", lambda plugin, brand: ["status"])
        code, text = self.local(self.native())
        self.assertEqual(code, 1, text)
        self.assertIn("does not run `ident` and `hook` natively: an install would run Perl", text)
        self.assertIn("WARN no --built-from", text)
        self.assertRegex(text, r"(?m)^BUNDLE: FAIL -> nothing written$")
        self.nothing_left()

    def test_a_native_file_that_does_not_start(self):
        code, text = self.local(self.native("#!/bin/sh\n# {}\nexit 137\n"), "--allow-unrouted")
        self.assertEqual(code, 1, text)
        self.assertRegex(text, r"(?m)^FAIL the launcher starts .*: native: ident gave exit 137, 1 native starts \(want 1\)")
        self.nothing_left()

    def test_a_build_of_another_source(self):
        """--built-from a commit whose crate differs; one that differs in a README of it is fine."""
        clone = os.path.join(self.d, "clone")
        git = lambda *a, **kw: subprocess.run(["git", "-C", clone, *a], check=True, stdout=subprocess.PIPE, text=True, **kw).stdout.strip()
        subprocess.run(["git", "clone", "-q", "--no-checkout", REPO, clone], check=True, stderr=subprocess.DEVNULL)
        git("read-tree", "HEAD")
        blob = git("hash-object", "-w", "--stdin", input="other\n")
        for path in ("native/README.md", "native/Cargo.toml"):
            git("update-index", "--cacheinfo", "100644,{},{}".format(blob, path))
            git("-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", "commit", "-q", "--no-verify", "-m", path)
        self.put(T, "REPO", os.path.realpath(clone))
        self.put(R, "REPO", os.path.realpath(clone))
        self.put(T, "plugin_of", lambda *a: self.fail("the source was not compared"))
        code, text = self.local(self.native(), "--built-from", "HEAD~2")
        self.assertEqual(code, 1, text)
        self.assertRegex(text, r"(?m)^FAIL the native source of \w{9} is not that of \w{9}: native/Cargo\.toml$")

        def stop(*a):
            raise T.Stop("far enough")
        T.plugin_of = stop
        code, text = self.main("local", "--commit", "HEAD~1", "--built-from", "HEAD~2", "--native", self.native(),
                               "--sha256", R.sha256(self.native()), "--out", self.out)
        self.assertIn("OK   the native source is the same", text)


class Zip(Case):
    def release(self, **change):
        """A folder as tools/release --set macos-linux leaves it, from HEAD."""
        folder = os.path.join(self.d, "release")
        native = os.path.join(folder, "native")
        os.makedirs(native)
        for p in FOUR:
            R.write(os.path.join(native, "store-" + p), STAND_IN.format(p))
            os.chmod(os.path.join(native, "store-" + p), 0o755)
        R.write(os.path.join(native, "MANIFEST"), R.manifest_text(FOUR))
        R.write(os.path.join(native, "THIRD_PARTY_NOTICES"), "notices\n")
        R.write_sums(native)
        R.record(folder, R.head_commit(), "macos-linux", FOUR, 0)
        path = os.path.join(folder, "RELEASE.json")
        with open(path, encoding="utf-8") as f:
            doc = dict(json.load(f), **change)
        R.write(path, json.dumps(doc))
        return folder

    def test_the_zip(self):
        folder = self.release()
        code, text = self.main("zip", "--release", folder, "--out", self.out)
        self.assertEqual(code, 0, text)
        for what in ("a second build gives the same bytes", "unpacked: files, modes and sums", "gates over the unpacked plugin",
                     "the launcher picks each target's file"):
            self.assertIn("\nOK   {}\n".format(what), text)
        with open(os.path.join(REPO, "brand.json"), encoding="utf-8") as f:
            brand = json.load(f)
        name = "{}-{}.zip".format(brand["name"], brand["version"])
        self.assertEqual(sorted(os.listdir(self.out)), sorted([name, "release.json"]))
        path = os.path.join(self.out, name)
        self.assertRegex(text, r"(?m)^  {}  \d+ bytes  {} ".format(R.sha256(path), name))
        with zipfile.ZipFile(path) as z:
            infos = z.infolist()
        self.assertEqual([i.filename for i in infos], sorted(i.filename for i in infos))
        self.assertEqual({i.date_time for i in infos}, {(1980, 1, 1, 0, 0, 0)})
        execs = {i.filename for i in infos if i.external_attr >> 16 == 0o100755}
        self.assertEqual({i.external_attr >> 16 for i in infos}, {0o100755, 0o100644})
        self.assertLessEqual({"scripts/native/store-" + p for p in FOUR} | {"scripts/{}-store".format(brand["name"])}, execs)
        self.assertIn(".claude-plugin/plugin.json", {i.filename for i in infos})
        self.assertIn("helper/main.pl", {i.filename for i in infos})    # the fallback
        self.assertFalse([i.filename for i in infos if i.filename.endswith(".exe")])
        # another program's unzip keeps the bits too
        if shutil.which("unzip"):
            other = os.path.join(self.d, "unzipped")
            subprocess.run(["unzip", "-q", path, "-d", other], check=True)
            self.assertTrue(os.access(os.path.join(other, "scripts", "native", "store-linux-amd64"), os.X_OK))
            self.assertFalse(os.access(os.path.join(other, "helper", "main.pl"), os.X_OK))
        # its release.json is one tools/build takes, and names these bytes
        with open(os.path.join(self.out, "release.json"), encoding="utf-8") as f:
            entry = json.load(f)
        self.assertEqual((entry["sha256"], entry["version"]), (R.sha256(path), brand["version"]))
        build = load("build")
        real = build.read
        build.read = lambda rel: json.dumps(entry) if rel == build.RELEASE_SRC else real(rel)
        source = json.loads(build.marketplace_text(brand, build.release_entry()))["plugins"][0]["source"]
        self.assertEqual(source["url"], "https://github.com/{}/releases/download/v{}/{}".format(brand["repo"], brand["version"], name))

    def test_the_windows_entry(self):
        """In the zip exactly when the commit routes Windows, with the sum tools/release wrote."""
        with open(os.path.join(REPO, "brand.json"), encoding="utf-8") as f:
            name = json.load(f)["name"]
        folder = self.release()
        path = os.path.join(folder, "entry", name + "-store.exe")
        os.makedirs(os.path.dirname(path))
        R.write(path, "the entry")
        commit = R.head_commit()
        self.put(R, "windows_routed", lambda c, v=True: v)
        self.assertEqual(T.entry_of(folder, commit, R.sha256(path)), path)
        for routed, want in ((True, "0" * 64), (False, R.sha256(path)), (False, None)):
            self.put(R, "windows_routed", lambda c, v=routed: v)
            with self.assertRaisesRegex(R.Stop, "^the Windows entry "):
                T.entry_of(folder, commit, want)
        os.unlink(path)
        self.assertIsNone(T.entry_of(folder, commit, None))
        self.put(R, "windows_routed", lambda c, v=True: v)
        with self.assertRaisesRegex(R.Stop, "routes Windows$"):
            T.entry_of(folder, commit, None)

    def test_what_is_no_release(self):
        for change, want in (({"set": None}, "not a release: result PASS, set None"), ({"result": "FAIL"}, "result FAIL"),
                             ({"sums_sha256": "0" * 64}, "SHA256SUMS is not the one tools/release wrote")):
            with self.subTest(change=change):
                folder = self.release(**change)
                code, text = self.main("zip", "--release", folder, "--out", self.out)
                self.assertEqual(code, 2, text)
                self.assertIn(want, text)
                shutil.rmtree(folder)
        self.nothing_left()

    def test_a_changed_native_file(self):
        folder = self.release()
        with open(os.path.join(folder, "native", "store-linux-arm64"), "a", encoding="utf-8") as f:
            f.write("# more\n")
        code, text = self.main("zip", "--release", folder, "--out", self.out)
        self.assertEqual(code, 1, text)
        self.assertIn("FAIL the release's files: store-linux-arm64: another sha256", text)
        self.nothing_left()

    def test_a_driver_that_is_not_the_commits(self):
        other = os.path.join(self.d, "bundle")
        shutil.copyfile(T.SELF, other)
        with open(other, "a", encoding="utf-8") as f:
            f.write("# more\n")
        self.put(T, "SELF", other)
        code, text = self.main("zip", "--release", self.release(), "--out", self.out)
        self.assertEqual(code, 2, text)
        self.assertIn("tools/bundle is not the one of the commit", text)


class Routed(Case):
    def setUp(self):
        super().setUp()
        self.clone = os.path.realpath(os.path.join(self.d, "clone"))
        subprocess.run(["git", "clone", "-q", "--no-checkout", REPO, self.clone], check=True, stderr=subprocess.DEVNULL)
        self.git("read-tree", "HEAD")
        self.git("checkout", "-q", "--", ".", ":(exclude)tests")    # most of the files, and nothing here reads them
        self.git("checkout", "-q", "--", "tests/fixtures")
        tool = lambda *a: subprocess.run([sys.executable, "-B", os.path.join(self.clone, "tools", *a[0].split("/"))] + list(a[1:]),
                                         check=True, stdout=subprocess.PIPE)
        tool("lib/winswitch.py", "--flip", self.clone)
        tool("build")
        self.git("add", "-u", "--", ".", ":(exclude)tests")
        self.git("-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", "commit", "-q", "--no-verify", "-m", "on")
        for m in (T, R):
            self.put(m, "REPO", self.clone)
        self.put(R, "make_notices", lambda src, plans: "notices\n")
        with open(os.path.join(self.clone, "brand.json"), encoding="utf-8") as f:
            self.brand = json.load(f)["name"]
        with open(os.path.join(self.clone, "native", "src", "entry", "table.rs"), encoding="utf-8") as f:
            self.mark = re.search(r'"(store-entry-table [^"]*)"', f.read()).group(1)

    def git(self, *a):
        return subprocess.run(["git", "-C", self.clone, *a], check=True, stdout=subprocess.PIPE, text=True).stdout.strip()

    def release(self, held):
        """tools/release over the clone, its builds stand-ins; the entry holds the table's mark `held`."""
        def build(src, out, target_dir, plans):
            os.makedirs(out)
            R.write(os.path.join(out, "entry-windows-amd64.exe"), "the entry " + held + "\n")
            lines = ["target\trust_target\tfile\tbytes\tsha256\tlinker"]
            for p in plans:
                path = os.path.join(out, R.file_name(p))
                R.write(path, STAND_IN.format(p))
                lines.append("\t".join([p, R.rust_target(p), R.file_name(p), str(os.path.getsize(path)), R.sha256(path), "ld"]))
            R.write(os.path.join(out, "BUILD.tsv"), "\n".join(lines) + "\n")
            return R.build_rows(os.path.join(out, "BUILD.tsv"), plans)
        self.put(R, "build", build)
        folder = os.path.join(self.d, "release")
        shutil.rmtree(folder, ignore_errors=True)
        out = io.StringIO()
        real = R.platform.system
        R.platform.system = lambda: "Darwin"    # a release is built on a Mac; what comes after it runs on any system
        try:
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
                code = R.main(["--out", folder])
        finally:
            R.platform.system = real
        return folder, code, out.getvalue()

    def test_from_the_commit_to_the_zip(self):
        folder, code, text = self.release(self.mark)
        self.assertEqual(code, 0, text)
        self.assertRegex(text, r"(?m)^RELEASE: PASS \(6 of 6 targets\) -> ")
        code, text = self.main("zip", "--release", folder, "--out", self.out)
        self.assertEqual(code, 0, text)
        self.assertIn("\nOK   gates over the unpacked plugin\n", text)
        path = [os.path.join(self.out, f) for f in os.listdir(self.out) if f.endswith(".zip")][0]
        name = "scripts/{}-store.exe".format(self.brand)
        with zipfile.ZipFile(path) as z:
            self.assertIn(name, z.namelist())
            self.assertEqual(z.read(name).decode(), "the entry " + self.mark + "\n")
            self.assertEqual(z.getinfo(name).external_attr >> 16, 0o100755)
            hooks = json.loads(z.read("hooks/hooks.json"))["hooks"]["Stop"][0]["hooks"][0]
            self.assertEqual((hooks["command"], hooks["args"]), ("${CLAUDE_PLUGIN_ROOT}/scripts/" + self.brand + "-store", ["hook", "Stop"]))
            self.assertIn("windows-arm64 exe store-windows-arm64.exe\n", z.read("scripts/native/MANIFEST").decode())
        # the same release without its entry in the plugin: the check over the unpacked zip says so
        real = T.shutil.copyfile
        self.addCleanup(setattr, T.shutil, "copyfile", real)
        T.shutil.copyfile = lambda a, b, **k: real(os.path.join(REPO, "brand.json") if b.endswith("-store.exe") else a, b, **k)
        code, text = self.main("zip", "--release", folder, "--out", self.out + "2")
        self.assertEqual(code, 1, text)
        self.assertIn("store.exe was compiled with another table (none)", text)

    def test_an_entry_compiled_with_another_table(self):
        _, code, text = self.release(self.mark.replace("routed=1", "routed=0"))
        self.assertEqual(code, 1, text)
        self.assertIn("AT-PK-01 windows-switch: scripts/{}-store.exe was compiled with another table".format(self.brand), text)


class Trees(unittest.TestCase):
    def setUp(self):
        self.d = os.path.realpath(tempfile.mkdtemp(prefix="test-bundle-"))
        self.addCleanup(shutil.rmtree, self.d, True)

    def make(self, name, mode=0o644, text="x"):
        root = os.path.join(self.d, name)
        os.makedirs(os.path.join(root, "sub"))
        for f, m in (("sub/a", mode), ("b", 0o755)):
            R.write(os.path.join(root, f), text)
            os.chmod(os.path.join(root, f), m)
        return root

    def test_differences(self):
        one = T.tree(self.make("one"))
        self.assertEqual(T.differences(one, T.tree(self.make("two"))), [])
        self.assertEqual(T.differences(one, T.tree(self.make("three", mode=0o755))), ["sub/a: mode 755, want 644"])
        four = T.tree(self.make("four", text="y"))
        del four["b"]
        four["c"] = one["b"]
        self.assertEqual(T.differences(one, four), ["b: missing", "c: not expected", "sub/a: other bytes"])

    def test_a_link_stops_it(self):
        root = self.make("one")
        os.symlink("b", os.path.join(root, "link"))
        with self.assertRaisesRegex(T.Stop, "link: not a plain file"):
            T.tree(root)

    def test_pack_and_unpack(self):
        """The date and the owner's other bits of a file do not reach the zip; a name that climbs is refused."""
        root = self.make("one", mode=0o600)
        first, second = (os.path.join(self.d, n) for n in ("1.zip", "2.zip"))
        T.pack(root, first)
        os.utime(os.path.join(root, "b"), (1, 1))
        os.chmod(os.path.join(root, "sub", "a"), 0o644)
        T.pack(root, second)
        self.assertEqual(R.sha256(first), R.sha256(second))
        back = os.path.join(self.d, "back")
        T.unpack(first, back)
        self.assertEqual(T.differences(T.tree(root), T.tree(back)), [])
        with zipfile.ZipFile(second, "a") as z:
            z.writestr("../out", "x")
        with self.assertRaisesRegex(T.Stop, r"holds an entry '\.\./out'"):
            T.unpack(second, os.path.join(self.d, "again"))


class Arguments(unittest.TestCase):
    def test_refused(self):
        for argv, want in ((["publish"], "unknown command publish"), (["zip"], "--release is needed"),
                           (["local", "--commit", "HEAD"], "--native is needed"), (["zip", "--commit", "x"], "unknown or unfinished"),
                           (["zip", "--allow-unrouted"], "unknown or unfinished argument --allow-unrouted"),
                           (["zip", "--release", "/nowhere", "--out", os.path.join(REPO, "plugin", "x")], "lies in the checkout"),
                           (["zip", "--release", "/nowhere", "--out", "/nowhere/out"], "no folder of tools/release")):
            with self.subTest(argv=argv):
                err = io.StringIO()
                with contextlib.redirect_stderr(err), self.assertRaises(SystemExit) as e:
                    T.main(argv)
                self.assertEqual(e.exception.code, 2)
                self.assertIn(want, err.getvalue())


if __name__ == "__main__":
    unittest.main()
