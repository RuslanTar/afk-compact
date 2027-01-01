"""Tests of tools/release: the files it writes and what fails it, with stand-in binaries (the real
builds are CI job native-release's). The end-to-end runs read the plugin and tools/gates of the
commit HEAD, as the tool does."""
import contextlib, hashlib, importlib.machinery, importlib.util, io, json, os, shutil, stat, subprocess, tarfile, tempfile, unittest

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))


def load(name):
    loader = importlib.machinery.SourceFileLoader(name + "_tool", os.path.join(REPO, "tools", name))
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader(loader.name, loader))
    loader.exec_module(mod)
    return mod


R = load("release")
# main reads the commit's own; the parts tested alone take the checkout's
R.NB = load("native-build")
ALL = [p for p, _, _ in R.NB.TARGETS]
PAGE = """<h2 id="in-tree-files">In-tree files</h2>
<p>
    <b>File/Directory:</b> <code>.</code>
</p>
<p><b>License:</b> Apache-2.0 OR MIT</p>
<p><b>Copyright:</b> The Project (see https://example.invalid)</p>
<h2 id="out-of-tree-dependencies">Out-of-tree dependencies</h2>
{}"""
CRATE = """<h3>\U0001f4e6 {}</h3>
<p><b>License:</b> MIT</p>
<details><summary><code>LICENSE-MIT</code></summary>
<pre>
{} &#34;as is&#34;
</pre></details>
"""


class Case(unittest.TestCase):
    def setUp(self):
        self.d = os.path.realpath(tempfile.mkdtemp(prefix="test-release-"))
        self.addCleanup(shutil.rmtree, self.d, True)

    def put(self, name, value):
        old = getattr(R, name)
        self.addCleanup(setattr, R, name, old)
        setattr(R, name, value)

    def main(self, *argv):
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
            try:
                code = R.main(list(argv))
            except SystemExit as e:
                code = e.code
        return code, out.getvalue()


@unittest.skipUnless(R.own_tree(), "needs a checkout: a copy has no commit")
class EndToEnd(Case):
    def builds(self, *bodies, entry=("the entry", "the entry")):
        """R.build stands in: the n-th build writes each target's bodies[n](plan), and entry[n] as the
        Windows entry beside windows-amd64's."""
        calls = []

        def build(src, out, target_dir, plans):
            self.assertTrue(os.path.isfile(os.path.join(src, "native", "Cargo.lock")), src)
            body = bodies[len(calls)]
            if "windows-amd64" in plans:
                os.makedirs(out)
                with open(os.path.join(out, "entry-windows-amd64.exe"), "wb") as f:
                    f.write(b"\x7fBIN\0\0" + entry[len(calls)].encode())
            calls.append((src, target_dir))
            os.makedirs(out, exist_ok=True)
            lines = ["target\trust_target\tfile\tbytes\tsha256\tlinker"]
            for p in plans:
                path = os.path.join(out, R.file_name(p))
                with open(path, "wb") as f:
                    f.write(b"\x7fBIN\0\0" + body(p))
                lines.append("\t".join([p, R.rust_target(p), R.file_name(p), str(os.path.getsize(path)), R.sha256(path), "ld"]))
            R.write(os.path.join(out, "BUILD.tsv"), "\n".join(lines) + "\n")
            return R.build_rows(os.path.join(out, "BUILD.tsv"), plans)
        self.put("NB", R.NB)    # main sets it: back to the checkout's at the end
        self.put("build", build)
        self.put("make_notices", lambda src, plans: "notices\n")
        real = R.platform.system
        self.addCleanup(setattr, R.platform, "system", real)
        R.platform.system = lambda: "Darwin"
        return calls

    def record(self, out):
        with open(os.path.join(out, "RELEASE.json"), encoding="utf-8") as f:
            return json.load(f)

    def test_macos_and_linux_are_a_release(self):
        """The set without Windows: PASS with no PARTIAL, four rows, and no file for Windows."""
        good = lambda p: ("text of " + p).encode()
        self.builds(good, good)
        out = os.path.join(self.d, "out")
        code, text = self.main("--out", out, "--set", "macos-linux")
        self.assertEqual(code, 0, text)
        self.assertRegex(text, r"(?m)^RELEASE: PASS \(set macos-linux, 4 of 6 targets\) -> ")
        four = ["darwin-arm64", "darwin-amd64", "linux-arm64", "linux-amd64"]
        self.assertEqual(set(os.listdir(os.path.join(out, "native"))),
                         {"store-" + p for p in four} | {"MANIFEST", "SHA256SUMS", "THIRD_PARTY_NOTICES"})
        with open(os.path.join(out, "native", "MANIFEST"), encoding="utf-8") as f:
            self.assertNotIn("windows", f.read())
        got = self.record(out)
        self.assertEqual((got["set"], got["targets"], got["result"]), ("macos-linux", four, "PASS"))

    def test_no_release_without_windows_once_windows_is_routed(self):
        calls = self.builds()
        self.put("windows_routed", lambda commit: True)
        out = os.path.join(self.d, "out")
        code, text = self.main("--out", out, "--set", "macos-linux")
        self.assertEqual(code, 2, text)
        self.assertIn("--set macos-linux leaves targets out, and the commit's src/native/routing.json routes Windows", text)
        self.assertEqual((calls, os.path.exists(out)), ([], False))

    def test_the_windows_entry_ships_once_windows_is_routed(self):
        good = lambda p: ("text of " + p).encode()
        name = json.loads(R.committed(R.head_commit(), "brand.json").decode())["name"] + "-store.exe"
        for what, entry, code in (("same", ("e", "e"), 0), ("differs", ("e", "f"), 1)):
            with self.subTest(what):
                self.builds(good, good, entry=entry)
                self.put("windows_routed", lambda commit: True)
                # (the commit itself does not route, and its gates would say so: test_bundle's Routed runs them)
                self.put("gates_code", lambda *a: 0)
                out = os.path.join(self.d, what)
                got, text = self.main("--out", out)
                self.assertEqual(got, code, text)
                path = os.path.join(out, "entry", name)
                self.assertEqual(stat.S_IMODE(os.stat(path).st_mode), 0o755)
                self.assertEqual(self.record(out)["entry"], R.sha256(path))
                self.assertRegex(text, r"(?m)^{} *rebuild gives the same Windows entry".format("OK" if code == 0 else "FAIL"))
                self.assertFalse(os.path.exists(os.path.join(out, "logs", "build", "entry-windows-amd64.exe")))

    def test_a_release(self):
        good = lambda p: ("text of " + p).encode()
        calls = self.builds(good, good)
        out = os.path.join(self.d, "out")
        code, text = self.main("--out", out)
        self.assertEqual(code, 0, text)
        self.assertRegex(text, r"(?m)^RELEASE: PASS \(6 of 6 targets\) -> ")
        self.assertRegex(text, r"(?m)^GATES: PASS ")
        self.assertIn("WARN names gate not run", text)
        native = os.path.join(out, "native")
        files = {R.file_name(p) for p in ALL}
        self.assertEqual(set(os.listdir(native)), files | {"MANIFEST", "SHA256SUMS", "THIRD_PARTY_NOTICES"})
        self.assertEqual(set(os.listdir(out)), {"native", "logs", "BUILD.tsv", "REBUILD.tsv", "RELEASE.json"})
        self.assertEqual(self.record(out), {"commit": R.head_commit(), "set": "all", "targets": ALL, "result": "PASS", "entry": None,
                                            "sums_sha256": R.sha256(os.path.join(native, "SHA256SUMS"))})
        for f in files:
            self.assertEqual(stat.S_IMODE(os.stat(os.path.join(native, f)).st_mode), 0o755)
        with open(os.path.join(native, "MANIFEST"), encoding="utf-8") as f:
            rows = [ln.split() for ln in f if not ln.startswith("#")]
        self.assertEqual(rows, [[p, "exe", R.file_name(p)] for p in ALL])
        with open(os.path.join(native, "SHA256SUMS"), encoding="utf-8") as f:
            sums = dict(reversed(ln.split()) for ln in f)
        self.assertEqual(set(sums), files | {"MANIFEST", "THIRD_PARTY_NOTICES"})
        with open(os.path.join(native, "store-linux-amd64"), "rb") as f:
            self.assertEqual(sums["store-linux-amd64"], hashlib.sha256(f.read()).hexdigest())
        # two builds, from two source copies and two target folders, all gone at the end
        (one, t1), (two, t2) = calls
        self.assertEqual(len({one, two, t1, t2}), 4)
        self.assertFalse(any(os.path.exists(x) for x in (one, two, t1, t2)))

    def test_the_targets_and_the_gate_are_the_commits(self):
        """The commit defines five targets, other Rust names and a smaller gate than the checkout's file:
        the run builds, counts and gates what the commit says."""
        clone = os.path.join(self.d, "clone")
        git = lambda *a, **kw: subprocess.run(["git", "-C", clone, *a], check=True, stdout=subprocess.PIPE, text=True, **kw).stdout.strip()
        subprocess.run(["git", "clone", "-q", "--no-checkout", R.REPO, clone], check=True, stderr=subprocess.DEVNULL)
        with open(os.path.join(REPO, "tools", "native-build"), encoding="utf-8") as f:
            theirs = f.read()
        ours = theirs
        for old, new in (('    ("windows-arm64", "aarch64-pc-windows-gnullvm", "zigbuild"),\n', ""),
                         ('"x86_64-unknown-linux-musl"', '"x86_64-other-linux-musl"'), ("MAX_ONE = 10_000_000", "MAX_ONE = 3000")):
            self.assertEqual(ours.count(old), 1, old)
            ours = ours.replace(old, new)
        git("read-tree", "HEAD")
        blob = git("hash-object", "-w", "--stdin", input=ours)
        git("update-index", "--cacheinfo", "100755,{},tools/native-build".format(blob))
        git("-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", "commit", "-q", "--no-verify", "-m", "five")
        os.makedirs(os.path.join(clone, "tools"))
        with open(os.path.join(clone, "tools", "native-build"), "w", encoding="utf-8") as f:
            f.write(theirs)
        self.put("REPO", os.path.realpath(clone))
        big = lambda p: b"x" * (4000 if p == "linux-arm64" else 10)
        self.builds(big, big)
        out = os.path.join(self.d, "out")
        code, text = self.main("--out", out)
        self.assertEqual(code, 1, text)
        self.assertRegex(text, r"(?m)^FAIL size gate: store-linux-arm64: 4006 bytes, over 3000$")
        self.assertRegex(text, r"(?m)^RELEASE: FAIL \(5 of 5 targets\) -> ")
        with open(os.path.join(out, "BUILD.tsv"), encoding="utf-8") as f:
            rows = dict(ln.split("\t")[:2] for ln in f)
        self.assertEqual(rows["linux-amd64"], "x86_64-other-linux-musl")
        self.assertNotIn("windows-arm64", rows)
        code, text = self.main("--out", os.path.join(self.d, "other"), "--target", "windows-arm64")
        self.assertEqual(code, 2, text)
        self.assertIn("unknown target windows-arm64", text)

    def test_a_driver_that_is_not_the_commits(self):
        """Its own runtime table with a row less: nothing is built, whatever else holds."""
        with open(R.SELF, encoding="utf-8") as f:
            text = f.read()
        self.assertEqual(text.count("[MUSL, UNWIND]"), 1)
        other = os.path.join(self.d, "release")
        with open(other, "w", encoding="utf-8") as f:
            f.write(text.replace("[MUSL, UNWIND]", "[MUSL]"))
        calls = self.builds()
        self.put("SELF", other)
        out = os.path.join(self.d, "out")
        code, said = self.main("--out", out)
        self.assertEqual(code, 2, said)
        self.assertIn("release: tools/release is not the commit's own ({})".format(R.head_commit()), said)
        self.assertEqual((calls, os.path.exists(out)), ([], False))

    def test_head_moves_during_the_build(self):
        """The commit the run began with is what the plugin checks read, whatever HEAD is by then."""
        clone = os.path.join(self.d, "clone")
        git = lambda *a: subprocess.run(["git", *a], check=True, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True).stdout.strip()
        git("clone", "-q", "--no-checkout", R.REPO, clone)
        self.put("REPO", os.path.realpath(clone))
        first = R.head_commit()
        good = lambda p: b"text"
        self.builds(good, good)
        build = R.build

        def moving(*a):
            # the index of this clone is empty: the new commit holds no file, no plugin/ either
            git("-C", clone, "-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false",
                "commit", "-q", "--allow-empty", "--no-verify", "-m", "later")
            return build(*a)
        self.put("build", moving)
        code, text = self.main("--out", os.path.join(self.d, "out"))
        self.assertNotEqual(R.head_commit(), first)
        self.assertEqual(git("-C", clone, "ls-tree", "HEAD"), "")
        self.assertIn("release: commit {}, ".format(first), text)
        self.assertEqual(code, 0, text)
        self.assertRegex(text, r"(?m)^RELEASE: PASS \(6 of 6 targets\) -> ")

    def test_faults_fail_the_run(self):
        """One rebuild that differs, one binary with a home path in it, one over the size gate."""
        home = ("/Us" + "ers/someone/src").encode()
        self.builds(lambda p: home if p == "linux-arm64" else b"x" * 4000 if p == "windows-arm64" else b"plain text",
                    lambda p: home if p == "linux-arm64" else b"x" * 4000 if p == "windows-arm64" else
                    b"other text" if p == "linux-amd64" else b"plain text")
        real = R.native_build_of

        def small(commit):
            mod = real(commit)
            mod.MAX_ONE = 3000
            return mod
        self.put("native_build_of", small)
        code, text = self.main("--out", os.path.join(self.d, "out"), "--target", "linux-arm64", "--target", "linux-amd64",
                               "--target", "windows-arm64")
        self.assertEqual(code, 1, text)
        for line in (r"^FAIL rebuild gives the same bytes: linux-amd64: [0-9a-f]{64} then [0-9a-f]{64}$",
                     r"^FAIL size gate: store-windows-arm64\.exe: 4006 bytes, over 3000$",
                     r"^GATE user-path plugin/scripts/native/store-linux-arm64:byte 0x6: /Users/$",
                     r"^FAIL tools/gates over the plugin with these files: see the GATE lines$",
                     r"^OK   the launcher picks each target's file$",
                     r"^RELEASE: FAIL PARTIAL \(3 of 6 targets\) -> "):
            self.assertRegex(text, "(?m)" + line)
        self.assertEqual(text.count("\nFAIL rebuild"), 1, text)
        got = self.record(os.path.join(self.d, "out"))
        self.assertEqual((got["set"], got["result"]), (None, "FAIL"))

    def test_a_failed_build_fails(self):
        def build(*a):
            raise R.Stop("tools/native-build failed (its logs: x)")
        self.builds()
        self.put("build", build)
        code, text = self.main("--out", os.path.join(self.d, "out"))
        self.assertEqual(code, 1, text)
        self.assertRegex(text, r"(?m)^FAIL tools/native-build failed ")


class Arguments(Case):
    def test_refused(self):
        full = os.path.join(self.d, "full")
        os.makedirs(os.path.join(full, "x"))
        out = os.path.join(self.d, "out")
        for argv, want in (([], "--out DIR is needed"), (["--out", full], "not an empty folder"),
                           (["--out", os.path.join(REPO, "plugin", "scripts", "native")], "lies in the checkout"),
                           (["--out", out, "--work", full], "not an empty folder"),
                           (["--out", out, "--publish"], "unknown or unfinished argument --publish"),
                           (["--out", out, "--set", "unix"], "unknown set unix (known: all, macos-linux)"),
                           (["--out", out, "--set", "all", "--target", "linux-amd64"], "give one of them"),
                           (["--out", out, "--names", out], "no such file")):
            with self.subTest(argv=argv):
                self.addCleanup(setattr, R.platform, "system", R.platform.system)
                R.platform.system = lambda: "Darwin"
                code, text = self.main(*argv)
                self.assertEqual(code, 2, text)
                self.assertIn(want, text)
                self.assertFalse(os.path.exists(out))

    @unittest.skipUnless(R.own_tree(), "needs a checkout: a copy has no commit")
    def test_an_unknown_target(self):
        self.put("NB", R.NB)
        out = os.path.join(self.d, "out")
        code, text = self.main("--out", out, "--target", "linux-riscv")
        self.assertEqual(code, 2, text)
        self.assertIn("unknown target linux-riscv", text)
        self.assertFalse(os.path.exists(out))

    @unittest.skipUnless(R.own_tree(), "needs a checkout: a copy has no commit")
    def test_all_six_need_a_mac(self):
        self.put("NB", R.NB)
        self.addCleanup(setattr, R.platform, "system", R.platform.system)
        R.platform.system = lambda: "Linux"
        code, text = self.main("--out", os.path.join(self.d, "out"))
        self.assertEqual(code, 2, text)
        self.assertIn("the darwin targets need a Mac", text)


class Folder(Case):
    def test_sums_problems(self):
        for f in ("a", "b", "c"):
            R.write(os.path.join(self.d, f), f)
        R.write_sums(self.d)
        self.assertEqual(R.sums_problems(self.d), [])
        R.write(os.path.join(self.d, "a"), "changed")
        os.unlink(os.path.join(self.d, "b"))
        R.write(os.path.join(self.d, "d"), "d")
        self.assertEqual(R.sums_problems(self.d), ["a: another sha256", "b: missing", "d: not in SHA256SUMS"])

    @unittest.skipUnless(R.own_tree(), "needs a checkout: a copy has no commit")
    def test_the_launcher_reads_the_manifest(self):
        """A row that names another target's file, and one the launcher does not find, are problems."""
        check = R.source_copy(os.path.join(self.d, "check"), R.CHECK_PATHS, R.head_commit())
        native = os.path.join(self.d, "native")
        os.makedirs(native)
        text = R.manifest_text(ALL).replace("linux-arm64 exe store-linux-arm64", "linux-arm64 exe store-linux-amd64")
        R.write(os.path.join(native, "MANIFEST"), text.replace("windows-arm64 exe", "windows-arm exe"))
        with open(os.path.join(check, "brand.json"), encoding="utf-8") as f:
            brand = json.load(f)["name"]
        got = R.launcher_problems(os.path.join(check, "plugin"), brand, native, ALL, self.d)
        self.assertEqual([g.split(":")[0] for g in got], ["linux-arm64", "windows-arm64"])
        self.assertIn("REFUSED: helper-native no-binary", got[1])

    def test_together_over_the_gate(self):
        self.assertEqual(R.size_problems({"a": 9_000_000, "b": 10_000_000}), [])
        self.assertEqual(R.size_problems({str(i): 9_999_999 for i in range(7)}), ["together 69999993 bytes, over 60000000"])


class Notices(Case):
    def crate(self, name, version, files):
        """A .crate archive; its sha256."""
        path = os.path.join(self.d, "cache", "index-1", "{}-{}.crate".format(name, version))
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with tarfile.open(path, "w:gz") as t:
            for f, text in files.items():
                m = tarfile.TarInfo("{}-{}/{}".format(name, version, f))
                m.size = len(text)
                t.addfile(m, io.BytesIO(text.encode()))
        return R.sha256(path)

    def test_crate_texts(self):
        cache = os.path.join(self.d, "cache")
        digest = self.crate("a", "1.0.0", {"license-mit": "MIT text", "COPYING": "both", "src/LICENSE": "deeper", "README.md": "x"})
        self.assertEqual(R.crate_texts(cache, "a", "1.0.0", digest), [("COPYING", "both"), ("license-mit", "MIT text")])
        with self.assertRaisesRegex(R.Stop, "has not the checksum"):
            R.crate_texts(cache, "a", "1.0.0", "0" * 64)
        with self.assertRaisesRegex(R.Stop, "no a-2.0.0.crate"):
            R.crate_texts(cache, "a", "2.0.0", digest)
        digest = self.crate("b", "1.0.0", {"README.md": "MIT, honest"})
        with self.assertRaisesRegex(R.Stop, "holds no licence file"):
            R.crate_texts(cache, "b", "1.0.0", digest)

    def test_the_lock_and_the_tree(self):
        with open(os.path.join(REPO, "native", "Cargo.lock"), encoding="utf-8") as f:
            lock = R.locked_crates(f.read())
        self.assertRegex(lock[("regex", "1.13.1")], r"^[0-9a-f]{64}$")
        self.assertNotIn("store", {n for n, _ in lock})
        text = "store v0.1.0 (/x/native)|Apache-2.0|\na v1.0.0|MIT|https://a\nb-c v2.0.0|MIT OR Apache-2.0|https://b\na v1.0.0|MIT|https://a (*)\n"
        self.assertEqual(R.tree_crates(text), [("a", "1.0.0", "MIT", "https://a"), ("b-c", "2.0.0", "MIT OR Apache-2.0", "https://b")])

    def test_std_notices(self):
        lic = os.path.join(self.d, "licenses")
        os.makedirs(lic)
        for i in ("Apache-2.0", "MIT"):
            R.write(os.path.join(lic, i + ".txt"), i + " text\n")
        page = PAGE.format(CRATE.format("gimli-0.34.0", "gimli") + CRATE.format("clap-4.6.0", "clap"))
        whole = PAGE.format(CRATE.format("adler2-2.0.1", "adler") + CRATE.format("gimli-0.1.0", "old gimli"))
        intree, crates, texts = R.std_notices(page, whole, lic, {"std", "gimli", "adler2", "rustc_std_workspace_core"})
        self.assertEqual(intree, ["rust-lang/rust .: Apache-2.0 OR MIT; copyright The Project (see https://example.invalid)"])
        self.assertEqual(crates, [("adler2-2.0.1", "MIT", [("LICENSE-MIT", 'adler "as is"\n')]),
                                  ("gimli-0.34.0", "MIT", [("LICENSE-MIT", 'gimli "as is"\n')])])
        self.assertEqual([i for i, _ in texts], ["Apache-2.0", "MIT"])
        with self.assertRaisesRegex(R.Stop, "do not name miniz_oxide"):
            R.std_notices(page, whole, lic, {"std", "miniz_oxide"})
        os.unlink(os.path.join(lic, "MIT.txt"))
        with self.assertRaisesRegex(R.Stop, "no licence text .*MIT.txt"):
            R.std_notices(page, whole, lic, {"std", "gimli"})

    def test_a_shared_text_is_given_once(self):
        crates = [("a", "1.0.0", "MIT", "https://a", "all", [("LICENSE", "same\r\ntext  \n")]),
                  ("b", "1.0.0", "MIT", "https://b", "linux-amd64", [("LICENSE", "same\ntext"), ("NOTICE", "own")])]
        text = R.notices_text(crates, (["rust-lang/rust .: MIT"], [], [("MIT", "std text")]), [("musl libc", "MIT", "linux-amd64", "musl text")])
        self.assertEqual(text.count("same\ntext\n"), 1)
        for line in ("- a 1.0.0 (MIT) https://a [all]: texts 1", "- b 1.0.0 (MIT) https://b [linux-amd64]: texts 1, 2",
                     "- musl libc (MIT) [linux-amd64]: texts 4", "1. a 1.0.0: LICENSE"):
            self.assertIn("\n" + line + "\n", text)


if __name__ == "__main__":
    unittest.main()
