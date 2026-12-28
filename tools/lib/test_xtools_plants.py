"""Every X-tools plant still finds the text it plants on.

A plant (the fifth part of a tools/check probes() entry, after its prep) edits a copy of the tree
at fixed text: a line of tools/check, a row of a table, a key of a baseline. When that text is
rewritten the plant raises Fail, and since x_tools does not catch it, `tools/check selftest`,
phase0 and integration stop at X-tools. This test runs each probe's prep and plant (never its
check) on a copy of the work tree, so a rewrite that loses an anchor fails here, in a unit run,
not only in a selftest.

A fresh copy per probe would cost about two minutes (over a hundred probes), so the probes share
one copy, which is put back after each: every file, link and folder a prep or plant added, changed
(type, mode, size, modification time or link target) or removed is restored from a clean copy.
A plant that fails there is run again on a fresh copy of its own, and only a failure there counts,
so a restore that missed something cannot fail a plant that is fine.

The probe list is the one this machine's selftest runs (the launcher-flags, respawn-keepset and
strict canary probes are in it only where their Claude Code is installed). Preps that need git
history run git in X-tools' own fake home (iso_env), as in a selftest.
"""
import importlib.machinery, importlib.util, os, shutil, stat, tempfile, unittest

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))


def load(name, path):
    loader = importlib.machinery.SourceFileLoader(name, path)
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader(name, loader))
    loader.exec_module(mod)
    return mod


CHK = load("tools_check_xtools_plants", os.path.join(REPO, "tools", "check"))


def entries(root):
    """{relative path: (kind, mode, size, mtime_ns, link target)} for every file, link and folder
    under root (links not followed)."""
    out = {}
    for d, dirs, files in os.walk(root):
        for x in dirs + files:
            p = os.path.join(d, x)
            st = os.lstat(p)
            if stat.S_ISLNK(st.st_mode):
                out[os.path.relpath(p, root)] = ("link", 0, 0, 0, os.readlink(p))
            elif stat.S_ISDIR(st.st_mode):
                out[os.path.relpath(p, root)] = ("dir", stat.S_IMODE(st.st_mode), 0, 0, None)
            else:
                out[os.path.relpath(p, root)] = ("file", stat.S_IMODE(st.st_mode), st.st_size, st.st_mtime_ns, None)
        dirs[:] = [x for x in dirs if not os.path.islink(os.path.join(d, x))]
    return out


def remove(p):
    if os.path.isdir(p) and not os.path.islink(p):
        for d, dirs, _files in os.walk(p):
            for x in dirs:
                os.chmod(os.path.join(d, x), 0o755)
        shutil.rmtree(p)
    elif os.path.lexists(p):
        os.unlink(p)


def restore(work, clean, snap):
    """Put work back to clean, whose entries() are snap."""
    now = entries(work)
    for rel in sorted(now, key=len):   # parents first, so the walk below never sees a removed child
        p = os.path.join(work, rel)
        if not os.path.lexists(p):
            continue
        if rel not in snap:
            remove(p)
        elif now[rel][0] != snap[rel][0]:
            remove(p)
        elif snap[rel][0] == "dir" and now[rel][1] != snap[rel][1]:
            os.chmod(p, snap[rel][1])
    now = entries(work)
    for rel in sorted(snap, key=len):
        src, dst = os.path.join(clean, rel), os.path.join(work, rel)
        if now.get(rel) == snap[rel]:
            continue
        if snap[rel][0] == "dir":
            if not os.path.isdir(dst):
                os.makedirs(dst)
            os.chmod(dst, snap[rel][1])
            continue
        if os.path.lexists(dst):
            os.unlink(dst)
        shutil.copy2(src, dst, follow_symlinks=False)


def run_plant(d, plant, prep):
    """None, or the Fail the prep or the plant raised on d."""
    try:
        if prep:
            prep(d)
        plant(d)
    except CHK.Fail as e:
        return str(e)
    return None


class PlantAnchors(unittest.TestCase):
    def test_every_plant_finds_its_text(self):
        plist = CHK.probes(CHK.brand()["name"])
        self.assertTrue(plist)
        top = tempfile.mkdtemp(prefix="xtools-plants-")
        try:
            clean, work = os.path.join(top, "clean"), os.path.join(top, "work")
            CHK.copy_tree(clean)
            snap = entries(clean)
            shutil.copytree(clean, work, symlinks=True)
            failures = []
            for pid, _finding, _argv, plant, _want, prep in plist:
                why = run_plant(work, plant, prep)
                restore(work, clean, snap)
                self.assertEqual(entries(work), snap, "{}: the shared copy was not put back".format(pid))
                if why:
                    fresh = os.path.join(top, "fresh")
                    shutil.copytree(clean, fresh, symlinks=True)
                    why = run_plant(fresh, plant, prep)
                    remove(fresh)
                if why:
                    failures.append("{}: {}".format(pid, why))
            self.assertEqual(failures, [], "plants that no longer find their text")
        finally:
            shutil.rmtree(top, True)

    def test_restore_puts_back_every_change(self):
        top = tempfile.mkdtemp(prefix="xtools-restore-")
        try:
            clean, work = os.path.join(top, "clean"), os.path.join(top, "work")
            os.makedirs(os.path.join(clean, "a", "b"))
            for rel, text in (("a/f.txt", "f\n"), ("a/b/g.txt", "g\n"), ("h.txt", "h\n")):
                with open(os.path.join(clean, rel), "w") as f:
                    f.write(text)
            os.symlink("h.txt", os.path.join(clean, "link"))
            snap = entries(clean)
            shutil.copytree(clean, work, symlinks=True)
            with open(os.path.join(work, "a", "f.txt"), "w") as f:   # same size, new text
                f.write("F\n")
            os.unlink(os.path.join(work, "h.txt"))
            os.makedirs(os.path.join(work, ".git", "objects"))
            with open(os.path.join(work, "a", "b", "new.txt"), "w") as f:
                f.write("new\n")
            os.unlink(os.path.join(work, "link"))
            os.symlink("a/f.txt", os.path.join(work, "link"))
            os.chmod(os.path.join(work, "a", "b", "g.txt"), 0o755)
            shutil.rmtree(os.path.join(work, "a", "b"))
            with open(os.path.join(work, "a", "b"), "w") as f:   # a folder become a file
                f.write("b\n")
            restore(work, clean, snap)
            self.assertEqual(entries(work), snap)
            with open(os.path.join(work, "a", "f.txt")) as f:
                self.assertEqual(f.read(), "f\n")
        finally:
            shutil.rmtree(top, True)

    def test_noc8_pass_line_plant_hits_the_pass_line(self):
        """The canary-noc8-pass-line plant drops the C8 note from xgen's PASS line, and only there."""
        plant = {p[0]: p[3] for p in CHK.probes(CHK.brand()["name"])}["canary-noc8-pass-line"]
        top = tempfile.mkdtemp(prefix="xtools-noc8-")
        try:
            os.makedirs(os.path.join(top, "tools"))
            src = os.path.join(REPO, "tools", "check")
            shutil.copy2(src, os.path.join(top, "tools", "check"))
            plant(top)
            with open(src, encoding="utf-8", newline="") as f:
                before = f.read().splitlines(True)
            with open(os.path.join(top, "tools", "check"), encoding="utf-8", newline="") as f:
                after = f.read().splitlines(True)
            changed = [(a, b) for a, b in zip(before, after) if a != b]
            self.assertEqual(len(before), len(after))
            self.assertEqual(len(changed), 1)
            self.assertIn("if skipped else [])", changed[0][0])
            self.assertIn("if False else [])", changed[0][1])
            self.assertIn("X_GEN_WINDOWS_GAPS", changed[0][1])
        finally:
            shutil.rmtree(top, True)


if __name__ == "__main__":
    unittest.main()
