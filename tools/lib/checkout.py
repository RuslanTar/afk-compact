"""tools/lib/checkout.py: a git checkout of its own, tested and made in one place (helper
port). Python 3.9+, standard library only, plus git.

A folder is a git checkout of its own when it is the top of a git work tree. A copy of the tree
inside another repo's work tree (tools/check's BT-02 drill copies to tmp/rename, with no .git) is
not: `git -C` there reaches the outer repo, whose HEAD, refs, status and tracked files are not the
copy's. tools/build, tools/port-debt, tools/windows-kit, tools/helper-replay and tools/windows-ci
ask is_own() before they trust git's answer about their own folder.

make() gives a run a checkout of its own: a detached worktree of this repo (or, with clone=True,
a local clone whose push URL is disabled) at a short path under ~/.cache/<project>-checkouts/,
with .types/ copied and node_modules linked from the source checkout, and an empty temp folder of
its own. remove() takes it all away again, and only what make() made: make() writes a mark into
the checkout's git folder, and remove() refuses any folder without a mark that names it.

git runs here without the variables that point it at a repository (GIT_DIR, GIT_WORK_TREE, ...:
GIT_REPO_ENV), so a git hook's or a shell's GIT_DIR cannot make another repo's answer pass for the
folder's own.

Usage (exit 0, 1 for `own` on a folder that is not one, 2 on an error):
  python3 tools/lib/checkout.py own [DIR]
        prints `own`, `not own` or `no git` for DIR (default: the current folder)
  python3 tools/lib/checkout.py make [--from REPO] [--rev REV] [--name NAME | --length N]
                                     [--clone] [--base DIR] [--tmp-under DIR]
                                     [--no-types] [--no-node-modules]
        REPO: the checkout to take the commit, .types/ and node_modules from (default: this
        file's repo); REV: default HEAD; NAME: the checkout folder's name (default: 10 random
        lower-case letters and digits); --length N: the checkout path is exactly N bytes long
        (the golden records' repo length, e.g. 54); --base: the folder to make it in (default
        ~/.cache/<project>-checkouts, project = the main checkout's folder name); --tmp-under:
        where its temp folder goes (default: the system temp folder). The checkout path plus
        "/tmp" is at most 70 bytes. REPO must hold .types/ and node_modules (the suites need
        both) unless --no-types or --no-node-modules leaves that one out; a clone shares no
        object file with REPO (--no-hardlinks). Nothing is made when a check fails. Prints one
        JSON object: path, bytes, tmpdir, rev, kind, from, types, node_modules.
  python3 tools/lib/checkout.py remove DIR
        removes a checkout make() made: its node_modules link, the worktree (git worktree
        remove --force, run from REPO) or the clone, then its temp folder; read-only folders in
        them are made writable first. A worktree whose source checkout is gone (a linked
        worktree removed since) is removed through the repo's common git folder. Refuses
        anything else, and says so when a worktree's source repo was moved (its git folder is
        gone).
"""
import json, os, random, shutil, stat, string, subprocess, sys, tempfile, time

MARK = "own-checkout.json"
MARK_FORMAT = 1
MAX_TMP_LEN = 70        # the checkout path plus "/tmp", in bytes (the suites' short-path rule)
NAME_LEN = 10           # a made checkout's folder name, in characters (--length sets the whole path's instead)
NAME_CHARS = string.ascii_lowercase + string.digits
TMP_PREFIX = "ck-"
PUSH_OFF = "push-disabled-by-tools-lib-checkout"
HERE_REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
# the variables that tell git where its repository is (`git rev-parse --local-env-vars` has most of
# them) and where its search for one stops (tests/windows/kit/runkit.py's GIT_REPO_ENV): set by a
# git hook or the caller's shell they would make git answer for another repo than the folder's own,
# so every git call here runs without them
GIT_REPO_ENV = ("GIT_DIR", "GIT_WORK_TREE", "GIT_COMMON_DIR", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY",
                "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_CEILING_DIRECTORIES", "GIT_DISCOVERY_ACROSS_FILESYSTEM",
                "GIT_NAMESPACE", "GIT_PREFIX", "GIT_IMPLICIT_WORK_TREE")


class CheckoutError(Exception):
    pass


# ---------------------------------------------------------------- a checkout of its own

def git_env(base=None):
    """base (default os.environ) without GIT_REPO_ENV: git then finds the repo from the folder."""
    return {k: v for k, v in (os.environ if base is None else base).items() if k not in GIT_REPO_ENV}


def _run_git(argv):
    return subprocess.run(["git"] + argv, capture_output=True, env=git_env())


def toplevel(root):
    """The top of the git work tree root lies in, or None when it lies in none (or is not a
    folder). Raises OSError when git cannot start."""
    if not os.path.isdir(root):
        return None
    r = _run_git(["-C", root, "rev-parse", "--show-toplevel"])
    top = os.fsdecode(r.stdout).strip() if r.returncode == 0 else ""
    return top or None


def same_dir(a, b):
    """a and b name one folder: equal real paths, or the same device and inode (which also sees
    through letter case on a case-insensitive file system)."""
    if os.path.realpath(a) == os.path.realpath(b):
        return True
    try:
        return os.path.samefile(a, b)
    except OSError:
        return False


def own_state(root):
    """"own" when root is the top of a git work tree, "not own" when it is not (no work tree, or
    a folder inside another repo's work tree), "no git" when git cannot start."""
    try:
        top = toplevel(root)
    except OSError:
        return "no git"
    return "own" if top is not None and same_dir(top, root) else "not own"


def is_own(root):
    """True when root is a git checkout of its own (the top of a git work tree)."""
    return own_state(root) == "own"


# ---------------------------------------------------------------- one made for a run

def _git(cwd, *args):
    r = _run_git(["-C", cwd] + list(args))
    if r.returncode != 0:
        raise CheckoutError("git {} in {}: {}".format(" ".join(args), cwd,
                                                      os.fsdecode(r.stderr).strip()[-300:] or "exit {}".format(r.returncode)))
    return os.fsdecode(r.stdout).strip()


def project_name(repo):
    """The main checkout's folder name (a linked worktree's too): the folder that holds the
    repo's common git folder, or that folder's own name less .git for a bare repo."""
    common = _git(repo, "rev-parse", "--git-common-dir")
    if not os.path.isabs(common):
        common = os.path.join(repo, common)
    common = os.path.realpath(common)
    if os.path.basename(common) == ".git":
        return os.path.basename(os.path.dirname(common))
    name = os.path.basename(common)
    return name[:-4] if name.endswith(".git") and len(name) > 4 else name


def default_base(repo):
    return os.path.join(os.path.expanduser("~"), ".cache", project_name(repo) + "-checkouts")


def _nbytes(path):
    return len(os.fsencode(path))


def _name_ok(name):
    return bool(name) and name[0] in string.ascii_letters + string.digits and \
        all(c in string.ascii_letters + string.digits + "._-" for c in name)


class Checkout:
    """A checkout make() made: path, tmpdir, rev, kind ("worktree" or "clone"), src, types (bool),
    node_modules (the link's target or None)."""

    def __init__(self, mark):
        self.path = mark["path"]
        self.tmpdir = mark.get("tmpdir")
        self.rev = mark["rev"]
        self.kind = mark["kind"]
        self.src = mark["from"]
        self.types = bool(mark.get("types"))
        self.node_modules = mark.get("node_modules")

    def env(self, base=None):
        """base (default os.environ) with TMPDIR, and on Windows TEMP and TMP, set to this
        checkout's temp folder."""
        e = dict(os.environ if base is None else base)
        e["TMPDIR"] = self.tmpdir
        if os.name == "nt":
            e["TEMP"] = e["TMP"] = self.tmpdir
        return e

    def as_json(self):
        return {"path": self.path, "bytes": _nbytes(self.path), "tmpdir": self.tmpdir, "rev": self.rev,
                "kind": self.kind, "from": self.src, "types": self.types, "node_modules": self.node_modules}


def _git_dir(path):
    return _git(path, "rev-parse", "--absolute-git-dir")


def _common_dir(path):
    """The absolute common git folder of the repo path is a checkout of (a linked worktree's
    main .git folder)."""
    common = _git(path, "rev-parse", "--git-common-dir")
    return os.path.normpath(common if os.path.isabs(common) else os.path.join(path, common))


def _write_mark(path, mark):
    p = os.path.join(_git_dir(path), MARK)
    with open(p + ".new", "w", encoding="utf-8") as f:
        json.dump(mark, f, indent=1, sort_keys=True)
        f.write("\n")
    os.replace(p + ".new", p)


def read_mark(path):
    """The mark make() left in path's git folder, or None when path is not a checkout of its own
    or holds no mark that names it."""
    if not is_own(path):
        return None
    try:
        with open(os.path.join(_git_dir(path), MARK), encoding="utf-8") as f:
            mark = json.load(f)
    except (OSError, ValueError, CheckoutError):
        return None
    if not isinstance(mark, dict) or mark.get("format") != MARK_FORMAT or not isinstance(mark.get("path"), str):
        return None
    return mark if same_dir(mark["path"], path) else None


def _pick_path(base, name, length, max_tmp_len):
    head = _nbytes(os.path.join(base, ""))
    if name is not None:
        if not _name_ok(name):
            raise CheckoutError("name {!r}: letters, digits, '.', '_' and '-' only, starting with a letter or "
                                "digit".format(name))
        path = os.path.join(base, name)
        if length is not None and _nbytes(path) != length:
            raise CheckoutError("{} is {} bytes, not the {} asked".format(path, _nbytes(path), length))
        if os.path.lexists(path):
            raise CheckoutError("{} exists: give another name".format(path))
        cands = [path]
    else:
        n = NAME_LEN if length is None else length - head
        if n < 1:
            raise CheckoutError("{} is {} bytes already: no checkout path there is {} bytes long".format(
                base, head - 1, length))
        rnd = random.SystemRandom()
        cands = [os.path.join(base, "".join(rnd.choice(NAME_CHARS) for _ in range(n))) for _ in range(20)]
        cands = [c for c in cands if not os.path.lexists(c)]
        if not cands:
            raise CheckoutError("no free {}-character name under {}".format(n, base))
    path = cands[0]
    if _nbytes(path) + len("/tmp") > max_tmp_len:
        raise CheckoutError("{} plus /tmp is {} bytes, over {}: give a shorter --base or --name".format(
            path, _nbytes(path) + 4, max_tmp_len))
    return path


def _makedirs(path):
    """os.makedirs(path) that returns the folders it made, outermost first (none when path is
    there already)."""
    todo, p = [], path
    while not os.path.lexists(p):
        todo.append(p)
        parent = os.path.dirname(p)
        if parent == p:
            break
        p = parent
    os.makedirs(path, exist_ok=True)
    return todo[::-1]


def _rmdirs(made_dirs):
    """Take back the folders _makedirs made, innermost first, each only while it is empty."""
    for d in reversed(made_dirs):
        try:
            os.rmdir(d)
        except OSError:
            return


def make(src=None, rev="HEAD", name=None, length=None, base=None, clone=False, types=True, node_modules=True,
         tmp_under=None, max_tmp_len=None):
    """A new checkout of its own of src's commit rev (see the usage text). Returns a Checkout.
    Raises CheckoutError when it cannot make one, before it makes anything when it can tell
    (no .types/ or node_modules to bring along unless types or node_modules is False, a path
    over the short-path rule); on a failure after that, what this call made so far (the
    checkout, its temp folder, the base folders it made) is removed again before the error
    goes on."""
    src = os.path.realpath(src or HERE_REPO)
    if not is_own(src):
        raise CheckoutError("{} is not a git checkout of its own".format(src))
    try:
        sha = _git(src, "rev-parse", "--verify", "--quiet", rev + "^{commit}")
    except CheckoutError:
        raise CheckoutError("{} names no commit in {}".format(rev, src)) from None
    # the suites' rule: .types/ copied, node_modules linked; a checkout without them is asked for
    for want, rel, flag in ((types, ".types", "--no-types (types=False)"),
                            (node_modules, "node_modules", "--no-node-modules (node_modules=False)")):
        if want and not os.path.isdir(os.path.join(src, rel)):
            raise CheckoutError("{} has no {} folder to bring along: make it there first, or give {} for a "
                                "checkout without one".format(src, rel, flag))
    # the real path of a base not made yet: its folders that exist resolved, the rest as given
    base = os.path.realpath(base or default_base(src))
    path = _pick_path(base, name, length, MAX_TMP_LEN if max_tmp_len is None else max_tmp_len)
    made_dirs = _makedirs(base)
    kind = "clone" if clone else "worktree"
    mark = {"format": MARK_FORMAT, "path": path, "kind": kind, "from": src, "rev": sha, "tmpdir": None,
            "types": False, "node_modules": None, "made": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())}
    try:
        if clone:
            # --no-hardlinks: no object file is shared with src, so remove() may make any of them writable
            r = _run_git(["clone", "-q", "--no-checkout", "--no-hardlinks", src, path])
        else:
            r = _run_git(["-C", src, "worktree", "add", "-q", "--detach", path, sha])
    except BaseException:
        _rmdirs(made_dirs)
        raise
    if r.returncode != 0:
        # git takes back what a failed add or clone made
        _rmdirs(made_dirs)
        raise CheckoutError("git {} {}: {}".format(kind, path, os.fsdecode(r.stderr).strip()[-300:]))
    try:
        _write_mark(path, mark)
    except BaseException:
        # path did not exist before the add or clone above, so it is this call's to take back
        if clone:
            _rmtree(path)
        else:
            _run_git(["-C", src, "worktree", "remove", "--force", path])
        _rmdirs(made_dirs)
        raise
    tmpdir = None
    try:
        if clone:
            _git(path, "config", "remote.origin.pushurl", PUSH_OFF)
            _git(path, "checkout", "-q", "--detach", sha)
        if types:
            shutil.copytree(os.path.join(src, ".types"), os.path.join(path, ".types"))
            mark["types"] = True
            _write_mark(path, mark)
        if node_modules:
            target = os.path.realpath(os.path.join(src, "node_modules"))
            os.symlink(target, os.path.join(path, "node_modules"), target_is_directory=True)
            mark["node_modules"] = target
            _write_mark(path, mark)
        under = tmp_under or tempfile.gettempdir()
        # not its real path: macOS's /var/folders/... is a temp root by that spelling, /private/var/... is not
        tmpdir = os.path.abspath(tempfile.mkdtemp(prefix=TMP_PREFIX + os.path.basename(path) + "-", dir=under))
        mark["tmpdir"] = tmpdir
        _write_mark(path, mark)
    except BaseException:
        try:
            remove(path)
        except (CheckoutError, OSError):
            pass
        # the temp folder this call made, also when the mark that names it was not written (so
        # remove() did not know it)
        if tmpdir is not None and os.path.isdir(tmpdir) and not os.path.islink(tmpdir):
            try:
                _rmtree(tmpdir)
            except OSError:
                pass
        _rmdirs(made_dirs)
        raise
    return Checkout(mark)


def _tmp_ours(mark):
    t = mark.get("tmpdir")
    return isinstance(t, str) and os.path.basename(t).startswith(TMP_PREFIX + os.path.basename(mark["path"]) + "-") \
        and os.path.isdir(t) and not os.path.islink(t)


def _chmod_here(p, mode):
    """chmod p itself: where os.chmod can (macOS, the BSDs, Windows from 3.13) it never follows a
    link, so a link swapped in after the caller's lstat is not followed; elsewhere (Linux) the
    caller's lstat is the guard."""
    if os.chmod in os.supports_follow_symlinks:
        os.chmod(p, mode, follow_symlinks=False)
    else:
        os.chmod(p, mode)


def _add_write(p):
    """chmod u+w on p (and u+rx on a folder) unless p is a link; never follows one."""
    try:
        st = os.lstat(p)
    except OSError:
        return
    if stat.S_ISLNK(st.st_mode):
        return
    want = stat.S_IWUSR | (stat.S_IRUSR | stat.S_IXUSR if stat.S_ISDIR(st.st_mode) else 0)
    if st.st_mode & want != want:
        try:
            _chmod_here(p, stat.S_IMODE(st.st_mode) | want)
        except OSError:
            pass


def _make_writable(root):
    """Make every folder under root (root too) writable and searchable, so a read-only folder a
    run left (run.pl's 0500 drill folder, say) does not stop the removal halfway. Links are
    neither changed nor followed. Files are left as they are: on POSIX a file goes with its
    folder's write bit; _rmtree's handler sees to a read-only file on Windows."""
    if os.path.islink(root) or not os.path.isdir(root):
        return
    _add_write(root)
    for dirpath, dirs, _files in os.walk(root):
        for n in dirs:
            _add_write(os.path.join(dirpath, n))


def _add_rwx(p):
    """chmod u+rwx on the folder p itself, never through a link. True when p is a real folder
    (changed or already so), False when it is a link, not a folder, or cannot be read."""
    try:
        st = os.lstat(p)
    except OSError:
        return False
    if not stat.S_ISDIR(st.st_mode):
        return False
    if st.st_mode & stat.S_IRWXU != stat.S_IRWXU:
        try:
            _chmod_here(p, stat.S_IMODE(st.st_mode) | stat.S_IRWXU)
        except OSError:
            return False
    return True


# the shutil.rmtree steps that fail on a folder that cannot be opened, listed or searched (Python
# 3.9's onerror and 3.12+'s onexc name these; os.listdir is the older walk's)
_OPEN_FUNCS = (os.open, os.scandir, os.lstat, os.listdir)
_ONE_ARG_FUNCS = (os.rmdir, os.unlink, os.remove)
_ONEXC = sys.version_info >= (3, 12)


def _within(p, root):
    return p == root or p.startswith(os.path.join(root, ""))


def _rmtree_in(root, retried):
    def retry(func, p, exc):
        # shutil.rmtree's error handler (onexc gives the exception, onerror an exc_info tuple)
        err = exc[1] if isinstance(exc, tuple) else exc
        if isinstance(err, FileNotFoundError) and (p != root or root in retried):
            return      # gone already (a retry below took it): what the removal wants
        if func in _OPEN_FUNCS:
            # a folder rmtree cannot open or list (or, for lstat, whose folder it cannot search):
            # u+rwx on that folder itself, then rmtree it once more; a second failure goes on
            target = p
            if func is os.lstat and not _add_rwx(p):
                target = os.path.dirname(p)
            if target in retried or not _within(target, root) or not _add_rwx(target):
                raise err
            retried.add(target)
            _rmtree_in(target, retried)
            return
        if func in _ONE_ARG_FUNCS:
            # make the folder (and on Windows the read-only file itself) writable once, then try
            # again; a second failure goes on
            _add_write(os.path.dirname(p))
            if os.name == "nt":
                _add_write(p)
            func(p)
            return
        raise err
    if _ONEXC:
        shutil.rmtree(root, onexc=retry)
    else:
        shutil.rmtree(root, onerror=retry)


def _rmtree(p):
    _make_writable(p)
    _rmtree_in(p, set())


def _why_no_mark(path):
    """Why remove() leaves path alone: the generic answer, or (a worktree whose source repo was
    moved or removed) that its git folder is gone."""
    dotgit = os.path.join(path, ".git")
    if os.path.isfile(dotgit) and not os.path.islink(dotgit):
        try:
            with open(dotgit, encoding="utf-8") as f:
                line = f.readline().strip()
        except (OSError, ValueError):
            line = ""
        if line.startswith("gitdir:"):
            gd = line[len("gitdir:"):].strip()
            gd = gd if os.path.isabs(gd) else os.path.join(path, gd)
            if not os.path.isdir(gd):
                return ("{}'s git folder {} is gone (its source repo was moved or removed), so its mark cannot be "
                        "read: left alone. From the moved repo, `git worktree repair {}` links it again; then "
                        "remove it".format(path, gd, path))
    return "{} is not a checkout tools/lib/checkout.py made (no mark in its git folder that names it): left " \
        "alone".format(path)


def _unlink_link(link, gone):
    """Unlink the checkout's node_modules link (never what it points at); its target, or None
    when there is no link."""
    if not os.path.islink(link):
        return None
    target = os.readlink(link)
    os.unlink(link)
    gone.append(link)
    return target


def remove(path):
    """Remove a checkout make() made (its node_modules link, the checkout, then its temp folder)
    and return the paths removed. Raises CheckoutError, removing nothing, for any folder make()
    did not make. Once the mark proves the checkout is make()'s, read-only folders in it or in its
    temp folder are made writable so the removal does not stop halfway."""
    mark = read_mark(path)
    if mark is None:
        raise CheckoutError(_why_no_mark(path))
    path = mark["path"]
    gone = []
    link = os.path.join(path, "node_modules")
    if mark["kind"] == "clone":
        _unlink_link(link, gone)
        _rmtree(path)
    else:
        src = mark["from"]
        admin = _git_dir(path)
        # git runs from the source checkout (Windows cannot delete a git's current folder); when
        # that checkout is gone (a linked worktree removed since), from the repo's common git
        # folder, which holds this worktree's record too
        runner = src
        if not os.path.isdir(src):
            runner = _common_dir(path)
            if not os.path.isdir(runner):
                raise CheckoutError("{}'s source checkout {} and its repo's git folder {} are gone: left "
                                    "alone".format(path, src, runner))
        _make_writable(path)
        # the link goes first, so git never walks into the folder it points at
        target = _unlink_link(link, gone)
        r = _run_git(["-C", runner, "worktree", "remove", "--force", path])
        if r.returncode != 0 and os.path.lexists(path):
            if os.path.isdir(admin):
                # git refused (a locked worktree, say) before it touched anything of git's own:
                # the link goes back, and the checkout stays as it was
                why = os.fsdecode(r.stderr).strip()[-300:] or "exit {}".format(r.returncode)
                if target is not None:
                    try:
                        os.symlink(target, link, target_is_directory=True)
                    except OSError as e:
                        why += "; its node_modules link (to {}) could not be put back: {}".format(target, e)
                raise CheckoutError("git worktree remove {}: {}".format(path, why))
            # git stopped halfway, after its record (and the mark) went: the mark proved the
            # folder make()'s, so the rest goes by hand. No prune: this worktree's record is gone
            # already, and a prune would drop other worktrees' records too (one moved and not yet
            # repaired, say)
            _rmtree(path)
    if os.path.lexists(path):
        raise CheckoutError("{} is still there after its removal".format(path))
    gone.append(path)
    if _tmp_ours(mark):
        _rmtree(mark["tmpdir"])
        gone.append(mark["tmpdir"])
    return gone


class made:
    """with made(...) as co: a make() whose checkout is removed at the end (unless keep)."""

    def __init__(self, keep=False, **kw):
        self.kw, self.keep, self.co = kw, keep, None

    def __enter__(self):
        self.co = make(**self.kw)
        return self.co

    def __exit__(self, *exc):
        if self.co is not None and not self.keep:
            remove(self.co.path)
        return False


# ---------------------------------------------------------------- command line

def main(argv, out=None, err=None):
    out, err = out or sys.stdout, err or sys.stderr
    if not argv or argv[0] not in ("own", "make", "remove"):
        err.write(__doc__)
        return 2
    cmd, rest = argv[0], argv[1:]
    try:
        if cmd == "own":
            if len(rest) > 1:
                err.write(__doc__)
                return 2
            state = own_state(rest[0] if rest else os.getcwd())
            out.write(state + "\n")
            return 0 if state == "own" else 1
        if cmd == "remove":
            if len(rest) != 1:
                err.write(__doc__)
                return 2
            for p in remove(rest[0]):
                out.write("removed {}\n".format(p))
            return 0
        kw, i = {}, 0
        flags = {"--from": "src", "--rev": "rev", "--name": "name", "--length": "length", "--base": "base",
                 "--tmp-under": "tmp_under"}
        while i < len(rest):
            a = rest[i]
            if a in flags and i + 1 < len(rest):
                kw[flags[a]] = rest[i + 1]
                i += 2
            elif a in ("--clone", "--no-types", "--no-node-modules"):
                kw[{"--clone": "clone", "--no-types": "types", "--no-node-modules": "node_modules"}[a]] = a == "--clone"
                i += 1
            else:
                err.write("checkout: unknown or incomplete argument {!r}\n".format(a))
                return 2
        if "name" in kw and "length" in kw:
            err.write("checkout: --name and --length together: give one\n")
            return 2
        if "length" in kw:
            try:
                kw["length"] = int(kw["length"])
            except ValueError:
                err.write("checkout: --length {!r} is not a number\n".format(kw["length"]))
                return 2
        co = make(**kw)
        out.write(json.dumps(co.as_json(), sort_keys=True) + "\n")
        return 0
    except CheckoutError as e:
        err.write("checkout: {}\n".format(e))
        return 2
    except OSError as e:
        err.write("checkout: {}\n".format(e))
        return 2


if __name__ == "__main__":
    sys.dont_write_bytecode = True
    sys.exit(main(sys.argv[1:]))
