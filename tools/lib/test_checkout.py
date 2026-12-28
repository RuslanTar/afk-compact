"""Tests of tools/lib/checkout.py: the one "checkout of its own" test that
tools/build, tools/port-debt, tools/windows-kit, tools/helper-replay and tools/windows-ci ask, and
a checkout made for a run and removed again (only what was made)."""
import contextlib, io, json, os, shutil, stat, subprocess, sys, tempfile, unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import checkout as C  # noqa: E402

BIG = 4096   # the tests' temp roots are long; the 70-byte rule has a test of its own


@unittest.skipUnless(shutil.which("git"), "needs git")
class Base(unittest.TestCase):
    def setUp(self):
        self.d = os.path.realpath(tempfile.mkdtemp(prefix="test-checkout-"))
        self.home = os.path.join(self.d, "home")
        os.makedirs(self.home)
        env = {"HOME": self.home, "GIT_CONFIG_NOSYSTEM": "1", "GIT_AUTHOR_NAME": "t",
               "GIT_AUTHOR_EMAIL": "t@example.invalid", "GIT_COMMITTER_NAME": "t",
               "GIT_COMMITTER_EMAIL": "t@example.invalid"}
        p = mock.patch.dict(os.environ, env)
        p.start()
        self.addCleanup(p.stop)
        # the source checkout: a main repo named proj with .types/ and a node_modules folder
        self.src = os.path.join(self.d, "proj")
        os.makedirs(os.path.join(self.src, "tools"))
        self.write(self.src, ".gitignore", "node_modules/\n.types/\ntmp/\n")
        self.write(self.src, "tools/x.txt", "one\n")
        self.git(self.src, "init", "-q", "-b", "main")
        self.git(self.src, "add", "-A")
        self.git(self.src, "commit", "-q", "--no-gpg-sign", "-m", "one")
        self.first = self.git(self.src, "rev-parse", "HEAD")
        self.write(self.src, "tools/x.txt", "two\n")
        self.git(self.src, "commit", "-q", "--no-gpg-sign", "-am", "two")
        self.head = self.git(self.src, "rev-parse", "HEAD")
        self.write(self.src, ".types/claude-code.d.ts", "declare const x: 1;\n")
        self.write(self.src, "node_modules/typescript/package.json", "{}\n")
        self.base = os.path.join(self.d, "aw")
        self.tmp_under = os.path.join(self.d, "t")
        os.makedirs(self.tmp_under)

    def tearDown(self):
        subprocess.run(["git", "-C", self.src, "worktree", "prune"], capture_output=True)
        C._make_writable(self.d)    # a read-only folder a test made (or a failed one left)
        shutil.rmtree(self.d, ignore_errors=True)

    @staticmethod
    def write(root, rel, text):
        p = os.path.join(root, *rel.split("/"))
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w", encoding="utf-8") as f:
            f.write(text)

    @staticmethod
    def git(cwd, *a):
        return subprocess.run(["git", "-C", cwd] + list(a), capture_output=True, text=True, check=True).stdout.strip()

    def make(self, **kw):
        kw.setdefault("src", self.src)
        kw.setdefault("base", self.base)
        kw.setdefault("tmp_under", self.tmp_under)
        kw.setdefault("max_tmp_len", BIG)
        return C.make(**kw)

    def worktrees(self):
        out = self.git(self.src, "worktree", "list", "--porcelain")
        return [ln[len("worktree "):] for ln in out.splitlines() if ln.startswith("worktree ")]


class Own(Base):
    def test_the_top_of_a_work_tree(self):
        self.assertEqual(C.own_state(self.src), "own")
        self.assertTrue(C.is_own(self.src))

    def test_a_copy_inside_another_work_tree(self):
        # tools/check's BT-02 drill: the tree copied under the repo's git-ignored tmp/, no .git
        copy = os.path.join(self.src, "tmp", "rename")
        shutil.copytree(self.src, copy, ignore=shutil.ignore_patterns(".git", "tmp"))
        r = subprocess.run(["git", "-C", copy, "rev-parse", "--show-prefix"], capture_output=True, text=True)
        self.assertEqual((r.returncode, r.stdout.strip()), (0, "tmp/rename/"), "git answers for the outer repo")
        self.assertEqual(C.own_state(copy), "not own")
        self.assertFalse(C.is_own(os.path.join(self.src, "tools")))

    def test_no_work_tree_and_no_folder(self):
        plain = os.path.join(self.d, "plain")
        os.makedirs(plain)
        self.assertEqual(C.own_state(plain), "not own")
        self.assertEqual(C.own_state(os.path.join(self.d, "nowhere")), "not own")
        f = os.path.join(self.src, "tools", "x.txt")
        self.assertEqual(C.own_state(f), "not own")

    def test_through_a_link_and_a_linked_worktree(self):
        link = os.path.join(self.d, "via")
        os.symlink(self.src, link)
        self.assertTrue(C.is_own(link))
        wt = os.path.join(self.d, "wt")
        self.git(self.src, "worktree", "add", "-q", "--detach", wt, "HEAD")
        self.assertTrue(C.is_own(wt))

    def test_no_git(self):
        with mock.patch.dict(os.environ, {"PATH": os.path.join(self.d, "empty")}):
            self.assertEqual(C.own_state(self.src), "no git")
            self.assertFalse(C.is_own(self.src))

    def test_git_repo_variables_do_not_count(self):
        # inside a git hook (or a shell that set them) GIT_DIR and GIT_WORK_TREE point git at a
        # repo whatever folder it runs in: the answer must be the folder's own
        copy = os.path.join(self.src, "tmp", "rename")
        shutil.copytree(self.src, copy, ignore=shutil.ignore_patterns(".git", "tmp"))
        plain = os.path.join(self.d, "plain")
        os.makedirs(plain)
        dotgit = os.path.join(self.src, ".git")
        for env in ({"GIT_DIR": dotgit}, {"GIT_DIR": dotgit, "GIT_WORK_TREE": self.src},
                    {"GIT_CEILING_DIRECTORIES": self.d}):
            with mock.patch.dict(os.environ, env):
                self.assertEqual(C.own_state(copy), "not own", env)
                self.assertEqual(C.own_state(plain), "not own", env)
                self.assertEqual(C.own_state(self.src), "own", env)
        self.assertNotIn("GIT_DIR", C.git_env({"GIT_DIR": "x", "PATH": "/bin"}))
        self.assertEqual(C.git_env({"GIT_DIR": "x", "PATH": "/bin"}), {"PATH": "/bin"})

    def test_project_name(self):
        self.assertEqual(C.project_name(self.src), "proj")
        wt = os.path.join(self.d, "elsewhere-wt")
        self.git(self.src, "worktree", "add", "-q", "--detach", wt, "HEAD")
        self.assertEqual(C.project_name(wt), "proj", "a linked worktree names its main checkout")
        self.assertEqual(C.default_base(wt), os.path.join(self.home, ".cache", "proj-checkouts"))


class Make(Base):
    def test_worktree(self):
        co = self.make(rev=self.first)
        self.assertEqual(os.path.dirname(co.path), self.base)
        self.assertEqual(len(os.path.basename(co.path)), C.NAME_LEN)
        self.assertTrue(C.is_own(co.path))
        self.assertEqual(self.git(co.path, "rev-parse", "HEAD"), self.first)
        self.assertEqual(self.git(co.path, "rev-parse", "--abbrev-ref", "HEAD"), "HEAD", "detached")
        self.assertIn(co.path, self.worktrees())
        with open(os.path.join(co.path, "tools", "x.txt"), encoding="utf-8") as f:
            self.assertEqual(f.read(), "one\n")
        with open(os.path.join(co.path, ".types", "claude-code.d.ts"), encoding="utf-8") as f:
            self.assertEqual(f.read(), "declare const x: 1;\n")
        self.assertFalse(os.path.islink(os.path.join(co.path, ".types")), ".types is a copy")
        nm = os.path.join(co.path, "node_modules")
        self.assertTrue(os.path.islink(nm))
        self.assertEqual(os.readlink(nm), os.path.join(self.src, "node_modules"))
        self.assertEqual(os.path.dirname(co.tmpdir), self.tmp_under)
        self.assertEqual(os.listdir(co.tmpdir), [])
        # .types/ is git-ignored; the repo's `node_modules/` rule matches a folder, not a link to one
        self.assertEqual(self.git(co.path, "status", "--porcelain"), "?? node_modules")
        self.assertEqual((co.kind, co.rev, co.src, co.types, co.node_modules),
                         ("worktree", self.first, self.src, True, os.path.join(self.src, "node_modules")))
        self.assertEqual(co.env({"PATH": "/bin"})["TMPDIR"], co.tmpdir)
        self.assertEqual(C.read_mark(co.path)["path"], co.path)

    def test_default_rev_and_base(self):
        co = self.make(base=None)
        self.assertEqual(os.path.dirname(co.path), os.path.join(self.home, ".cache", "proj-checkouts"))
        self.assertEqual(co.rev, self.head)

    def test_clone(self):
        co = self.make(clone=True, rev=self.first)
        self.assertTrue(C.is_own(co.path))
        self.assertNotIn(co.path, self.worktrees())
        self.assertEqual(self.git(co.path, "rev-parse", "HEAD"), self.first)
        self.assertEqual(self.git(co.path, "rev-parse", "--abbrev-ref", "HEAD"), "HEAD")
        self.assertEqual(self.git(co.path, "config", "remote.origin.pushurl"), C.PUSH_OFF)
        r = subprocess.run(["git", "-C", co.path, "push", "-q", "origin", "HEAD:refs/heads/x"], capture_output=True)
        self.assertNotEqual(r.returncode, 0, "push is disabled")
        self.assertEqual(self.git(self.src, "branch", "--list", "x"), "")
        self.assertEqual(co.kind, "clone")

    def test_exact_length(self):
        n = len(os.fsencode(os.path.join(self.base, ""))) + 7
        co = self.make(length=n)
        self.assertEqual(len(os.fsencode(co.path)), n)
        with self.assertRaises(C.CheckoutError):
            self.make(length=len(os.fsencode(self.base)))

    def test_short_path_rule(self):
        name = "n" * 10
        want = len(os.fsencode(os.path.join(self.base, name))) + 4
        with self.assertRaises(C.CheckoutError) as cm:
            self.make(name=name, max_tmp_len=want - 1)
        self.assertIn("over {}".format(want - 1), str(cm.exception))
        self.assertFalse(os.path.lexists(self.base), "a refusal makes no base folder")
        deep = os.path.join(self.base, "never", "made")
        with self.assertRaises(C.CheckoutError):
            self.make(base=deep, max_tmp_len=len(os.fsencode(deep)))
        self.assertFalse(os.path.lexists(self.base))
        self.assertEqual(self.worktrees(), [self.src])
        self.assertEqual(os.listdir(self.tmp_under), [])
        co = self.make(name=name, max_tmp_len=want)
        self.assertEqual(os.path.basename(co.path), name)
        self.assertEqual(C.MAX_TMP_LEN, 70)

    def test_an_existing_name_is_left_alone(self):
        theirs = os.path.join(self.base, "theirs")
        self.write(theirs, "keep.txt", "x\n")
        with self.assertRaises(C.CheckoutError):
            self.make(name="theirs")
        self.assertEqual(os.listdir(theirs), ["keep.txt"])
        for bad in ("", "../x", "a/b", "-x"):
            with self.assertRaises(C.CheckoutError, msg=bad):
                self.make(name=bad)

    def test_bad_source_or_rev(self):
        copy = os.path.join(self.src, "tmp", "copy")
        shutil.copytree(self.src, copy, ignore=shutil.ignore_patterns(".git", "tmp"))
        with self.assertRaises(C.CheckoutError):
            self.make(src=copy)
        with self.assertRaises(C.CheckoutError) as cm:
            self.make(rev="no-such-rev")
        self.assertIn("names no commit", str(cm.exception))
        self.assertFalse(os.path.exists(self.base) and os.listdir(self.base))

    def test_without_types_or_node_modules(self):
        co = self.make(types=False, node_modules=False)
        self.assertFalse(os.path.lexists(os.path.join(co.path, ".types")))
        self.assertFalse(os.path.lexists(os.path.join(co.path, "node_modules")))
        self.assertEqual((co.types, co.node_modules), (False, None))
        C.remove(co.path)
        shutil.rmtree(self.base)
        # a source without them: the suites' rule would break, so make() says so and makes nothing
        for rel, kw in ((".types", {"node_modules": False}), ("node_modules", {"types": False})):
            shutil.move(os.path.join(self.src, rel), os.path.join(self.d, "away"))
            with self.assertRaises(C.CheckoutError) as cm:
                self.make()
            self.assertIn("has no {} folder".format(rel), str(cm.exception))
            self.assertIn("--no-", str(cm.exception))
            self.assertFalse(os.path.lexists(self.base), rel)
            self.assertEqual(self.worktrees(), [self.src], rel)
            self.assertEqual(os.listdir(self.tmp_under), [], rel)
            off = {".types": "types", "node_modules": "node_modules"}[rel]
            co = self.make(**{off: False})
            self.assertFalse(os.path.lexists(os.path.join(co.path, rel)), rel)
            C.remove(co.path)
            shutil.rmtree(self.base)
            shutil.move(os.path.join(self.d, "away"), os.path.join(self.src, rel))

    def test_a_clone_shares_no_object_file(self):
        co = self.make(clone=True)
        objs = os.path.join(co.path, ".git", "objects")
        files = [os.path.join(dp, f) for dp, _d, fs in os.walk(objs) for f in fs]
        self.assertTrue(files)
        self.assertEqual([f for f in files if os.lstat(f).st_nlink != 1], [], "--no-hardlinks")

    def test_a_git_failure_takes_back_the_base_folders(self):
        deep = os.path.join(self.base, "x", "y")
        real = C._run_git

        def run(argv):
            if "worktree" in argv and "add" in argv:
                return subprocess.CompletedProcess(argv, 128, b"", b"fatal: planted")
            return real(argv)
        with mock.patch.object(C, "_run_git", side_effect=run):
            with self.assertRaises(C.CheckoutError) as cm:
                self.make(base=deep)
        self.assertIn("planted", str(cm.exception))
        self.assertFalse(os.path.lexists(self.base))
        os.makedirs(self.base)
        self.write(self.base, "keep.txt", "x\n")
        with mock.patch.object(C, "_run_git", side_effect=run):
            with self.assertRaises(C.CheckoutError):
                self.make(base=deep)
        self.assertEqual(os.listdir(self.base), ["keep.txt"], "only the folders this call made")

    def test_a_failure_takes_back_what_was_made(self):
        for kw in ({}, {"clone": True}):
            with mock.patch.object(C.os, "symlink", side_effect=OSError("no links here")):
                with self.assertRaises(OSError):
                    self.make(name="failed", **kw)
            self.assertFalse(os.path.lexists(os.path.join(self.base, "failed")), kw)
            self.assertEqual(self.worktrees(), [self.src], kw)
            self.assertEqual(os.listdir(self.tmp_under), [], kw)
            self.assertTrue(os.path.isfile(os.path.join(self.src, "node_modules", "typescript", "package.json")))

    def test_a_last_step_failure_takes_back_its_temp_folder(self):
        # the temp folder is made, then the mark that names it fails to be written: remove() does
        # not know the folder from the mark, so make() takes it back itself
        real = C._write_mark

        def write(path, mark):
            if mark.get("tmpdir"):
                raise OSError("planted: the mark cannot be written")
            return real(path, mark)
        for kw in ({}, {"clone": True}):
            with mock.patch.object(C, "_write_mark", side_effect=write):
                with self.assertRaises(OSError) as cm:
                    self.make(name="late", **kw)
            self.assertIn("planted", str(cm.exception))
            self.assertEqual(os.listdir(self.tmp_under), [], kw)
            self.assertFalse(os.path.lexists(os.path.join(self.base, "late")), kw)
            self.assertEqual(self.worktrees(), [self.src], kw)


@unittest.skipIf(os.name == "nt" or (hasattr(os, "geteuid") and os.geteuid() == 0),
                 "POSIX folder modes, as a user they bind")
class Rmtree(unittest.TestCase):
    """_rmtree's error handler, reached with _make_writable a no-op (as when a folder turns
    read-only after it ran): a folder rmtree cannot open gets u+rwx on itself and one more rmtree."""

    def setUp(self):
        self.d = os.path.realpath(tempfile.mkdtemp(prefix="test-checkout-rm-"))

    def tearDown(self):
        C._make_writable(self.d)
        shutil.rmtree(self.d, ignore_errors=True)

    def tree(self):
        root = os.path.join(self.d, "root")
        for rel in ("shut/inner/f.txt", "shut/g.txt", "ro/h.txt", "open/i.txt"):
            Base.write(root, rel, "x\n")
        os.chmod(os.path.join(root, "shut", "inner"), 0)
        os.chmod(os.path.join(root, "shut"), 0)
        os.chmod(os.path.join(root, "ro"), 0o500)
        return root

    def kinds(self):
        # 3.12+ calls onexc; onerror (3.9 to 3.11, still taken later) is run there too
        return (True, False) if sys.version_info >= (3, 12) else (False,)

    def test_a_shut_folder_is_opened_and_removed(self):
        for onexc in self.kinds():
            root = self.tree()
            seen = []
            real = C._add_rwx

            def spy(p):
                seen.append(p)
                return real(p)
            with mock.patch.object(C, "_make_writable", lambda _p: None), \
                    mock.patch.object(C, "_add_rwx", side_effect=spy), mock.patch.object(C, "_ONEXC", onexc), \
                    warnings_off():
                C._rmtree(root)
            self.assertFalse(os.path.lexists(root), onexc)
            self.assertIn(os.path.join(root, "shut"), seen, "the handler ran on the shut folder")
            self.assertIn(os.path.join(root, "shut", "inner"), seen, "and on the one inside it")

    def test_a_folder_it_cannot_open_goes_on_as_its_error(self):
        # no TypeError from a one-argument retry of os.open: the folder's own error goes on
        for onexc in self.kinds():
            root = self.tree()
            with mock.patch.object(C, "_make_writable", lambda _p: None), \
                    mock.patch.object(C, "_add_rwx", return_value=False), mock.patch.object(C, "_ONEXC", onexc), \
                    warnings_off():
                with self.assertRaises(PermissionError, msg=onexc):
                    C._rmtree(root)
            self.assertTrue(os.path.isdir(os.path.join(root, "shut")), onexc)
            C._make_writable(self.d)
            shutil.rmtree(root)

    def test_add_rwx_never_through_a_link(self):
        outside = os.path.join(self.d, "outside")
        os.makedirs(outside)
        os.chmod(outside, 0o500)
        link = os.path.join(self.d, "link")
        os.symlink(outside, link)
        self.assertFalse(C._add_rwx(link))
        self.assertEqual(stat.S_IMODE(os.stat(outside).st_mode), 0o500)
        self.assertFalse(C._add_rwx(os.path.join(self.d, "nowhere")))
        self.assertTrue(C._add_rwx(outside))
        self.assertEqual(stat.S_IMODE(os.stat(outside).st_mode), 0o700)
        if os.chmod in os.supports_follow_symlinks:
            # a link swapped in after the lstat: the chmod itself does not follow it
            os.chmod(outside, 0o500)
            C._chmod_here(link, 0o700)
            self.assertEqual(stat.S_IMODE(os.stat(outside).st_mode), 0o500)

    def run_rmtree(self, root, onexc, **patches):
        with contextlib.ExitStack() as st:
            st.enter_context(mock.patch.object(C, "_make_writable", lambda _p: None))
            st.enter_context(mock.patch.object(C, "_ONEXC", onexc))
            for name, value in patches.items():
                st.enter_context(mock.patch.object(C, name, value))
            st.enter_context(warnings_off())
            C._rmtree(root)

    def test_a_folder_it_cannot_search_is_opened_from_its_parent(self):
        # a 0600 folder lists but cannot lstat its entries: the handler opens that folder (the
        # entry's own lstat fails too) and rmtrees it once more; the outer walk then finds the
        # entries it listed gone, which is what it wants. The first layout holds only folders (a
        # file's failed unlink would open the folder by the unlink path first); the second has a
        # file beside them
        for rels in (("ns/a/f.txt", "ns/b/c/g.txt", "ns/d/h.txt"), ("ns/a/f.txt", "ns/b/c/g.txt", "ns/h.txt")):
            for onexc in self.kinds():
                root = os.path.join(self.d, "root")
                for rel in rels:
                    Base.write(root, rel, "x\n")
                os.chmod(os.path.join(root, "ns"), 0o600)
                self.run_rmtree(root, onexc)
                self.assertFalse(os.path.lexists(root), (rels, onexc))

    def test_a_missing_root_is_its_error_and_its_folder_is_kept(self):
        # the parent-directed retry never leaves the tree: a missing root's folder is not touched
        for onexc in self.kinds():
            base = os.path.join(self.d, "base")
            Base.write(base, "other/keep.txt", "x\n")
            os.chmod(base, 0o750)
            with self.assertRaises(FileNotFoundError, msg=onexc):
                self.run_rmtree(os.path.join(base, "nothere"), onexc)
            self.assertTrue(os.path.isfile(os.path.join(base, "other", "keep.txt")), onexc)
            self.assertEqual(stat.S_IMODE(os.stat(base).st_mode), 0o750, onexc)
            shutil.rmtree(base)

    def test_a_root_in_a_folder_it_cannot_search_is_left_alone(self):
        for onexc in self.kinds():
            parent = os.path.join(self.d, "parent")
            Base.write(parent, "root/f.txt", "x\n")
            Base.write(parent, "other/keep.txt", "x\n")
            os.chmod(parent, 0o600)
            with self.assertRaises(PermissionError, msg=onexc):
                self.run_rmtree(os.path.join(parent, "root"), onexc)
            self.assertEqual(stat.S_IMODE(os.stat(parent).st_mode), 0o600, onexc)
            os.chmod(parent, 0o700)
            self.assertTrue(os.path.isfile(os.path.join(parent, "root", "f.txt")), onexc)
            self.assertTrue(os.path.isfile(os.path.join(parent, "other", "keep.txt")), onexc)
            shutil.rmtree(parent)

    def test_a_chmod_that_does_not_help_is_retried_once(self):
        # _add_rwx says yes but nothing changes (an ACL that denies listing, say): one more rmtree
        # of that folder, then its own error, never a recursion
        for onexc in self.kinds():
            root = self.tree()
            seen = []

            def no_help(p):
                seen.append(p)
                return True
            with self.assertRaises(PermissionError, msg=onexc):
                self.run_rmtree(root, onexc, _add_rwx=no_help)
            self.assertEqual(seen.count(os.path.join(root, "shut")), 1, (onexc, seen))
            C._make_writable(self.d)
            shutil.rmtree(root)


@contextlib.contextmanager
def warnings_off():
    # shutil.rmtree's onerror is deprecated from 3.12; the test runs it there on purpose
    import warnings
    with warnings.catch_warnings():
        warnings.simplefilter("ignore", DeprecationWarning)
        yield


class Remove(Base):
    def test_removes_what_it_made_and_nothing_it_points_at(self):
        for kw in ({}, {"clone": True}):
            co = self.make(**kw)
            self.write(co.tmpdir, "a/b.txt", "x\n")
            self.write(co.path, "tmp/run.log", "x\n")
            gone = C.remove(co.path)
            self.assertEqual(gone, [os.path.join(co.path, "node_modules"), co.path, co.tmpdir], kw)
            for p in (co.path, co.tmpdir):
                self.assertFalse(os.path.lexists(p), (kw, p))
            self.assertEqual(self.worktrees(), [self.src], kw)
            self.assertTrue(os.path.isfile(os.path.join(self.src, "node_modules", "typescript", "package.json")))
            self.assertTrue(os.path.isfile(os.path.join(self.src, ".types", "claude-code.d.ts")))
            self.assertTrue(os.path.isdir(self.base))

    def test_refuses_what_it_did_not_make(self):
        wt = os.path.join(self.d, "hand-made")
        self.git(self.src, "worktree", "add", "-q", "--detach", wt, "HEAD")
        plain = os.path.join(self.d, "plain")
        self.write(plain, "keep.txt", "x\n")
        copy = os.path.join(self.src, "tmp", "rename")
        shutil.copytree(self.src, copy, ignore=shutil.ignore_patterns(".git", "tmp", "node_modules"))
        for p in (wt, plain, copy, self.src, os.path.join(self.d, "nowhere")):
            with self.assertRaises(C.CheckoutError, msg=p):
                C.remove(p)
        self.assertIn(wt, self.worktrees())
        self.assertTrue(os.path.isfile(os.path.join(plain, "keep.txt")))
        self.assertTrue(os.path.isfile(os.path.join(copy, "tools", "x.txt")))
        self.assertTrue(os.path.isfile(os.path.join(self.src, "tools", "x.txt")))

    def test_a_mark_that_names_another_folder(self):
        co = self.make()
        mark = os.path.join(self.git(co.path, "rev-parse", "--absolute-git-dir"), C.MARK)
        with open(mark, encoding="utf-8") as f:
            m = json.load(f)
        m["path"] = self.src
        with open(mark, "w", encoding="utf-8") as f:
            json.dump(m, f)
        with self.assertRaises(C.CheckoutError):
            C.remove(co.path)
        with self.assertRaises(C.CheckoutError):
            C.remove(self.src)
        self.assertTrue(os.path.isdir(co.path))
        self.assertTrue(os.path.isfile(os.path.join(self.src, "tools", "x.txt")))

    def test_a_temp_folder_it_did_not_name_is_kept(self):
        co = self.make()
        mark = os.path.join(self.git(co.path, "rev-parse", "--absolute-git-dir"), C.MARK)
        with open(mark, encoding="utf-8") as f:
            m = json.load(f)
        other = os.path.join(self.d, "other-tmp")
        self.write(other, "keep.txt", "x\n")
        m["tmpdir"] = other
        with open(mark, "w", encoding="utf-8") as f:
            json.dump(m, f)
        C.remove(co.path)
        self.assertTrue(os.path.isfile(os.path.join(other, "keep.txt")))
        self.assertFalse(os.path.lexists(co.path))

    def test_read_only_folders(self):
        # run.pl's drill leaves a 0500 folder when it stops early: in the checkout's tmp/, in the
        # temp folder, or one inside another; the removal must not stop halfway
        for kw in ({}, {"clone": True}):
            co = self.make(**kw)
            for root in (co.path, co.tmpdir):
                self.write(root, "tmp/ro/inner/f.txt", "x\n")
                os.chmod(os.path.join(root, "tmp", "ro", "inner"), 0o500)
                os.chmod(os.path.join(root, "tmp", "ro"), 0o500)
            os.makedirs(os.path.join(co.tmpdir, "shut"))
            os.chmod(os.path.join(co.tmpdir, "shut"), 0)
            gone = C.remove(co.path)
            self.assertEqual(gone, [os.path.join(co.path, "node_modules"), co.path, co.tmpdir], kw)
            for p in (co.path, co.tmpdir):
                self.assertFalse(os.path.lexists(p), (kw, p))
            self.assertEqual(self.worktrees(), [self.src], kw)
            self.assertTrue(os.path.isfile(os.path.join(self.src, "node_modules", "typescript", "package.json")))
            mode = stat.S_IMODE(os.stat(os.path.join(self.src, "node_modules")).st_mode)
            self.assertEqual(mode & 0o200, 0o200)

    def test_links_are_not_followed_or_changed(self):
        # a link in the checkout to a read-only folder outside it: that folder keeps its mode and files
        outside = os.path.join(self.d, "outside")
        self.write(outside, "keep.txt", "x\n")
        os.chmod(outside, 0o500)
        co = self.make()
        os.symlink(outside, os.path.join(co.path, "out-link"))
        os.symlink(outside, os.path.join(co.tmpdir, "out-link"))
        C.remove(co.path)
        self.assertEqual(stat.S_IMODE(os.stat(outside).st_mode), 0o500)
        self.assertTrue(os.path.isfile(os.path.join(outside, "keep.txt")))

    def test_a_locked_worktree_is_left_as_it_is(self):
        co = self.make()
        self.git(self.src, "worktree", "lock", co.path)
        with self.assertRaises(C.CheckoutError) as cm:
            C.remove(co.path)
        self.assertIn("worktree remove", str(cm.exception))
        self.assertTrue(os.path.isfile(os.path.join(co.path, "tools", "x.txt")))
        self.assertTrue(os.path.isdir(co.tmpdir))
        # the node_modules link is back as it was
        link = os.path.join(co.path, "node_modules")
        self.assertTrue(os.path.islink(link))
        self.assertEqual(os.readlink(link), co.node_modules)
        self.git(self.src, "worktree", "unlock", co.path)
        C.remove(co.path)
        self.assertFalse(os.path.lexists(co.path))
        self.assertFalse(os.path.lexists(co.tmpdir))

    def test_a_moved_source(self):
        co = self.make()
        moved = os.path.join(self.d, "proj-moved")
        os.rename(self.src, moved)
        with self.assertRaises(C.CheckoutError) as cm:
            C.remove(co.path)
        self.assertIn("is gone (its source repo was moved or removed)", str(cm.exception))
        self.assertIn("git worktree repair", str(cm.exception))
        self.assertTrue(os.path.isfile(os.path.join(co.path, "tools", "x.txt")))
        os.rename(moved, self.src)
        self.git(self.src, "worktree", "repair", co.path)
        C.remove(co.path)
        self.assertFalse(os.path.lexists(co.path))

    def test_a_gone_source_checkout(self):
        # made from a linked worktree that is removed since: git runs from the repo's common git
        # folder; once that is gone too, the checkout is left alone
        wt = os.path.join(self.d, "src-wt")
        self.git(self.src, "worktree", "add", "-q", "--detach", wt, "HEAD")
        self.write(wt, "node_modules/typescript/package.json", "{}\n")
        one = self.make(src=wt, types=False, node_modules=False)
        two = self.make(src=wt, types=False)
        self.git(self.src, "worktree", "remove", "--force", wt)
        self.assertFalse(os.path.lexists(wt))
        gone = C.remove(one.path)
        self.assertEqual(gone, [one.path, one.tmpdir])
        self.assertFalse(os.path.lexists(one.path))
        self.assertEqual(sorted(self.worktrees()), sorted([self.src, two.path]))
        # the common folder named but missing: refused, nothing removed
        with mock.patch.object(C, "_common_dir", return_value=os.path.join(self.d, "no-git")):
            with self.assertRaises(C.CheckoutError) as cm:
                C.remove(two.path)
        self.assertIn("are gone: left alone", str(cm.exception))
        self.assertTrue(os.path.isfile(os.path.join(two.path, "tools", "x.txt")))
        self.assertTrue(os.path.islink(os.path.join(two.path, "node_modules")), "the link is left too")
        # the main checkout, which holds the common folder, moved: no mark to read, left alone
        moved = os.path.join(self.d, "proj-moved")
        os.rename(self.src, moved)
        with self.assertRaises(C.CheckoutError) as cm:
            C.remove(two.path)
        self.assertIn("is gone (its source repo was moved or removed)", str(cm.exception))
        self.assertTrue(os.path.isfile(os.path.join(two.path, "tools", "x.txt")))
        os.rename(moved, self.src)
        C.remove(two.path)
        self.assertFalse(os.path.lexists(two.path))
        self.assertFalse(os.path.lexists(two.tmpdir))
        self.assertEqual(self.worktrees(), [self.src])

    def test_git_stops_halfway(self):
        # git drops this worktree's record, then cannot delete the folder (a Windows file lock,
        # say): the rest goes by hand, and another worktree's record (one moved, not yet
        # repaired) is not pruned with it
        other = os.path.join(self.d, "other")
        self.git(self.src, "worktree", "add", "-q", "--detach", other, "HEAD")
        other_admin = self.git(other, "rev-parse", "--absolute-git-dir")
        moved = os.path.join(self.d, "other-moved")
        os.rename(other, moved)
        co = self.make()
        admin = self.git(co.path, "rev-parse", "--absolute-git-dir")
        real = C._run_git

        def halfway(argv):
            if "remove" in argv:
                shutil.rmtree(admin)
                return subprocess.CompletedProcess(argv, 1, b"", b"error: failed to delete")
            return real(argv)
        with mock.patch.object(C, "_run_git", side_effect=halfway):
            gone = C.remove(co.path)
        self.assertEqual(gone, [os.path.join(co.path, "node_modules"), co.path, co.tmpdir])
        self.assertFalse(os.path.lexists(co.path))
        self.assertTrue(os.path.isdir(other_admin), "the moved worktree's record is kept")
        self.git(self.src, "worktree", "repair", moved)
        self.assertIn(moved, self.worktrees())

    def test_made_removes_at_the_end(self):
        with C.made(src=self.src, base=self.base, tmp_under=self.tmp_under, max_tmp_len=BIG) as co:
            self.assertTrue(C.is_own(co.path))
        self.assertFalse(os.path.lexists(co.path))
        self.assertFalse(os.path.lexists(co.tmpdir))
        with C.made(keep=True, src=self.src, base=self.base, tmp_under=self.tmp_under, max_tmp_len=BIG) as co:
            pass
        self.assertTrue(os.path.isdir(co.path))


class Cli(Base):
    def call(self, *argv):
        out, err = io.StringIO(), io.StringIO()
        with mock.patch.object(C, "MAX_TMP_LEN", BIG), contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = C.main(list(argv), out=out, err=err)
        return code, out.getvalue(), err.getvalue()

    def test_own(self):
        self.assertEqual(self.call("own", self.src), (0, "own\n", ""))
        self.assertEqual(self.call("own", os.path.join(self.src, "tools"))[:2], (1, "not own\n"))
        self.assertEqual(self.call("own", "a", "b")[0], 2)

    def test_make_and_remove(self):
        code, out, err = self.call("make", "--from", self.src, "--rev", self.first, "--base", self.base,
                                   "--tmp-under", self.tmp_under, "--clone")
        self.assertEqual(code, 0, err)
        j = json.loads(out)
        self.assertEqual((j["rev"], j["kind"], j["types"], j["bytes"]),
                         (self.first, "clone", True, len(os.fsencode(j["path"]))))
        self.assertTrue(C.is_own(j["path"]))
        code, out, err = self.call("remove", j["path"])
        self.assertEqual(code, 0, err)
        self.assertIn("removed {}\n".format(j["path"]), out)
        self.assertFalse(os.path.lexists(j["path"]))
        code, out, err = self.call("remove", self.src)
        self.assertEqual(code, 2)
        self.assertIn("left alone", err)

    def test_an_os_error_is_exit_2(self):
        with mock.patch.object(C, "make", side_effect=PermissionError(13, "Permission denied", "x")):
            code, out, err = self.call("make")
        self.assertEqual((code, out), (2, ""))
        self.assertIn("Permission denied", err)

    def test_usage(self):
        for argv in ([], ["nope"], ["make", "--name", "a", "--length", "9"], ["make", "--length", "x"],
                     ["make", "--bogus"], ["make", "--rev"], ["remove"]):
            code, out, err = self.call(*argv)
            self.assertEqual(code, 2, argv)
            self.assertEqual(out, "", argv)

    def test_script(self):
        r = subprocess.run([sys.executable, "-B", os.path.join(HERE, "checkout.py"), "own", self.src],
                           capture_output=True, text=True)
        self.assertEqual((r.returncode, r.stdout), (0, "own\n"), r.stderr)


if __name__ == "__main__":
    unittest.main()
