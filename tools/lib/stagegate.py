#!/usr/bin/python3
"""tools/lib/stagegate.py: the shipped side of the native helper's test-stage gate, checked over a
built binary (native/src/seams.rs; lib/testgate.pm's rule for the Perl helper).

A release build counts its STORE_TEST_* switches only with STORE_TEST_MODE=1 on a test stage: the
plugin root three folders above the binary's own real path (<root>/scripts/native/<bin>) holds the
marker `.store-test-stage`, a regular file (not a link) owned by the user running it. A dev build
(debug assertions on) stands in for the marker, so cargo test and every X-native step over the dev
build pass whatever the release side does. This check runs copies of a release binary in stages
of its own and holds each answer:
  marked             STORE_TEST_MODE=1 `__test ping` in a marked root: exit 0, `ok`
  marked-no-mode     the same without STORE_TEST_MODE: exit 64 (the switch is needed too)
  unmarked           STORE_TEST_MODE=1 `__test ping` in a root with no marker: exit 64
  root-from-env      the unmarked copy with STORE_PLUGIN_ROOT at the marked root: exit 64
  folder-marker      the marker is a folder: exit 64
  link-marker        the marker is a link to the marked root's marker: exit 64 (unix)
  link-to-unmarked   a link in the marked root's scripts/native to the unmarked copy: exit 64,
                     the binary's real path decides (unix)
  foreign-owner      the marker is a regular file another user owns: exit 64 (unix; a hard link
                     to a file such as /etc/hosts on the stage's volume, made without root; SKIP
                     where none links: another volume, Linux's protected_hardlinks, or a run as
                     root, who owns those files)
  seam-unmarked      STORE_TEST_NATIVE_DO=print=... `status` unmarked: the seam does not run, and
                     stderr names the ignored switches once (`test switches ignored (not a test
                     stage)`, main.pl's testgate::note_ignored)
  seam-marked        the same in the marked root: the seam runs
A dev build fails the unmarked lines (its stand-in answers 0): give this check a release build.
A line is PASS, FAIL or SKIP (it could not be set up here, and says why); only FAIL fails the check.

Usage: python3 tools/lib/stagegate.py BIN [--keep]
Exit 0 when every line holds, 1 otherwise; `STAGE-GATE: PASS|FAIL (...)` last. tools/native-build
runs it after each build of a target this host runs, and tools/check's X-native through that.
Python 3, standard library only.
"""
import os, shutil, stat, subprocess, sys, tempfile

MARK = ".store-test-stage"
SEAM_OUT = "stagegate-seam-ran"
NOTE = "test switches ignored (not a test stage)"


def _stage(work, name, binary, marker):
    """<work>/<name>/scripts/native/<bin> as a copy of binary; marker: None, "file", "folder" or
    a path the marker links to. Returns the copy's path."""
    root = os.path.join(work, name)
    nd = os.path.join(root, "scripts", "native")
    os.makedirs(nd)
    exe = os.path.join(nd, os.path.basename(binary))
    shutil.copy2(binary, exe)
    m = os.path.join(root, MARK)
    if marker == "file":
        with open(m, "w", encoding="utf-8") as f:
            f.write("stagegate test stage\n")
    elif marker == "folder":
        os.makedirs(m)
    elif marker:
        os.symlink(marker, m)
    return exe


# Regular files another user (root) owns, one of which may share the stage's volume: the
# foreign-owner line hard-links one in as the marker. Read only; the link is removed with the stage.
FOREIGN = ("/private/etc/hosts", "/etc/hosts", "/etc/passwd", "/etc/group", "/private/etc/passwd")


def foreign_marker(root):
    """Hard-link a regular file another user owns as root's marker. Returns None when done, else
    why it could not be (the line then skips)."""
    me = os.getuid()
    dev = os.stat(root).st_dev
    why = []
    for src in FOREIGN:
        try:
            st = os.lstat(src)
        except OSError:
            continue
        if not stat.S_ISREG(st.st_mode) or st.st_uid == me:
            why.append("{} {}".format(src, "is not a regular file" if not stat.S_ISREG(st.st_mode) else "is this user's"))
            continue
        if st.st_dev != dev:
            why.append("{} is on another volume".format(src))
            continue
        try:
            os.link(src, os.path.join(root, MARK))
            return None
        except OSError as e:
            why.append("{}: {}".format(src, e.strerror))
    return "no file another user owns links here ({})".format("; ".join(why) or "none of " + ", ".join(FOREIGN))


def _env(work, extra):
    """A small environment: no STORE_* or CLAUDE_* from the caller, a home of the check's own."""
    home = os.path.join(work, "home")
    os.makedirs(home, exist_ok=True)
    e = {"PATH": os.environ.get("PATH", "/usr/bin:/bin"), "HOME": home, "USERPROFILE": home,
         "XDG_CONFIG_HOME": os.path.join(home, ".config"), "LANG": "C"}
    for k in ("SystemRoot", "SYSTEMROOT", "TMPDIR", "TEMP", "TMP"):
        if k in os.environ:
            e[k] = os.environ[k]
    e.update(extra)
    return e


def _run(argv, env):
    try:
        r = subprocess.run(argv, env=env, stdin=subprocess.DEVNULL, capture_output=True, timeout=60)
    except (OSError, subprocess.TimeoutExpired) as e:
        return None, "", str(e)
    return r.returncode, r.stdout.decode("utf-8", "replace"), r.stderr.decode("utf-8", "replace")


def check(binary, work):
    """Run every line over copies of binary in stages under work (an empty folder). Returns
    [(id, ok, detail)], ok True, False, or None for a line that could not be set up here."""
    unix = os.name != "nt"
    marked = _stage(work, "marked", binary, "file")
    plain = _stage(work, "unmarked", binary, None)
    folder = _stage(work, "folder-marker", binary, "folder")
    out = []
    mode = {"STORE_TEST_MODE": "1"}

    def ping(lid, exe, want, extra=None):
        e = dict(mode)
        e.update(extra or {})
        rc, so, se = _run([exe, "__test", "ping"], _env(work, e))
        ok = rc == want and (want != 0 or so.strip() == "ok")
        out.append((lid, ok, "exit {} (want {}); stdout {!r}; stderr {!r}".format(rc, want, so.strip()[:80], se.strip()[:160])))

    ping("marked", marked, 0)
    rc, so, se = _run([marked, "__test", "ping"], _env(work, {}))
    out.append(("marked-no-mode", rc == 64, "exit {} (want 64); stderr {!r}".format(rc, se.strip()[:160])))
    ping("unmarked", plain, 64)
    ping("root-from-env", plain, 64, {"STORE_PLUGIN_ROOT": os.path.dirname(os.path.dirname(os.path.dirname(marked)))})
    ping("folder-marker", folder, 64)
    if unix:
        linked = _stage(work, "link-marker", binary, os.path.join(work, "marked", MARK))
        ping("link-marker", linked, 64)
        ln = os.path.join(os.path.dirname(marked), "unmarked-link")
        os.symlink(plain, ln)
        ping("link-to-unmarked", ln, 64)
        foreign = _stage(work, "foreign-owner", binary, None)
        why = foreign_marker(os.path.dirname(os.path.dirname(os.path.dirname(foreign))))
        if why:
            out.append(("foreign-owner", None, why))
        else:
            ping("foreign-owner", foreign, 64)
    seam = dict(mode, STORE_TEST_NATIVE_DO="print=" + SEAM_OUT)
    rc, so, se = _run([plain, "status"], _env(work, seam))
    ok = SEAM_OUT not in so + se and se.count(NOTE) == 1 and "STORE_TEST_NATIVE_DO" in se
    out.append(("seam-unmarked", ok, "exit {}; seam {}; stderr {!r}".format(
        rc, "ran" if SEAM_OUT in so + se else "not run", se.strip()[:200])))
    rc, so, se = _run([marked, "status"], _env(work, seam))
    out.append(("seam-marked", SEAM_OUT in so and NOTE not in se,
                "exit {}; seam {}; stderr {!r}".format(rc, "ran" if SEAM_OUT in so else "not run", se.strip()[:200])))
    return out


def word(ok):
    """A row's state: True PASS, False FAIL, None SKIP."""
    return "SKIP" if ok is None else "PASS" if ok else "FAIL"


def main(argv):
    if not argv or argv[0] in ("-h", "--help"):
        print(__doc__.strip())
        return 0 if argv else 64
    binary, keep = argv[0], "--keep" in argv[1:]
    if not os.path.isfile(binary):
        sys.stderr.write("stagegate: no binary at {}\n".format(binary))
        return 64
    work = tempfile.mkdtemp(prefix="stagegate-")
    try:
        rows = check(os.path.abspath(binary), work)
    finally:
        if keep:
            print("stagegate: stages kept in {}".format(work))
        else:
            shutil.rmtree(work, ignore_errors=True)
    for lid, ok, detail in rows:
        print("{} {}: {}".format(word(ok), lid, detail))
    bad = sum(1 for _, ok, _ in rows if ok is False)
    skipped = sum(1 for _, ok, _ in rows if ok is None)
    print("STAGE-GATE: {} ({} lines, {} failed{})".format("FAIL" if bad else "PASS", len(rows), bad,
                                                         ", {} skipped".format(skipped) if skipped else ""))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
