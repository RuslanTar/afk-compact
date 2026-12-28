"""Unit tests for tools/lib/normalize.py. Run: python3 -m unittest discover -s tools/lib -p 'test_*.py'

The rename rule numbers each distinct volatile value of one call. The numbering must not depend
on the order a manifest lists paths in: a record lists them as recorded, a replay as its tree
walk found them, so two nonce-named files listed in opposite orders must still compare equal.
"""
import json, os, sys, unittest

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import callrec  # noqa: E402
import normalize  # noqa: E402

RULES = normalize.load(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "tests", "golden", "NORMALIZE.json"))


class Mem:
    def __init__(self):
        self.d = {}

    def put(self, b):
        sha = callrec.sha256(b)
        self.d[sha] = b
        return sha

    def has(self, sha):
        return sha in self.d

    def get(self, sha):
        return self.d[sha]


def record(store, files, stdout=b"", order=None, pre=()):
    """A record whose post-state holds files {name: bytes}, listed in `order`."""
    changed = []
    for name in order or sorted(files):
        data = files[name]
        changed.append({"path": "$WATCH/$SID/dispatch/" + name, "kind": "file", "mode": "0600",
                        "sha": store.put(data), "size": len(data)})
    return {"exit": 0, "call": ["post"], "cwd": "$TMP", "hook": False, "env": {}, "clock": {"now": None},
            "stdout": {"sha": store.put(stdout)}, "stderr": {"sha": store.put(b"")},
            "pre": list(pre), "post": {"changed": changed, "removed": []}}


def job(nonce, tags):
    return json.dumps({"nonce": nonce, "tags": tags}).encode()


class RenameOrder(unittest.TestCase):
    def diff(self, a_files, a_order, b_files, b_order, stdout_a=b"", stdout_b=b"", pre=True):
        sa, sb = Mem(), Mem()
        ra = record(sa, a_files, stdout_a, a_order)
        rb = record(sb, b_files, stdout_b, b_order)
        return normalize.diff_records(ra, sa, rb, sb, RULES, {}, pre=pre)

    def test_same_files_opposite_order(self):
        files = {"aaaaaaaa.json": job("aaaaaaaa", ["x"]), "bbbbbbbb.json": job("bbbbbbbb", ["x", "y"])}
        self.assertEqual(self.diff(files, ["aaaaaaaa.json", "bbbbbbbb.json"], files, ["bbbbbbbb.json", "aaaaaaaa.json"]), [])
        self.assertEqual(self.diff(files, ["aaaaaaaa.json", "bbbbbbbb.json"], files, ["bbbbbbbb.json", "aaaaaaaa.json"], pre=False), [])

    def test_other_nonces_opposite_order(self):
        # a second run draws other nonces, and its smaller one belongs to the other file
        a = {"aaaaaaaa.json": job("aaaaaaaa", ["x"]), "bbbbbbbb.json": job("bbbbbbbb", ["x", "y"])}
        b = {"cccccccc.json": job("cccccccc", ["x", "y"]), "11111111.json": job("11111111", ["x"])}
        self.assertEqual(self.diff(a, ["aaaaaaaa.json", "bbbbbbbb.json"], b, ["cccccccc.json", "11111111.json"]), [])
        self.assertEqual(self.diff(a, ["bbbbbbbb.json", "aaaaaaaa.json"], b, ["11111111.json", "cccccccc.json"]), [])

    def test_stdout_numbers_first(self):
        # stdout names the second file only: its nonce is <nonce#1> on both sides whatever the order
        a = {"aaaaaaaa.json": job("aaaaaaaa", ["x"]), "bbbbbbbb.json": job("bbbbbbbb", ["x"])}
        b = {"dddddddd.json": job("dddddddd", ["x"]), "eeeeeeee.json": job("eeeeeeee", ["x"])}
        self.assertEqual(self.diff(a, None, b, None, b"n=bbbbbbbb\n", b"n=dddddddd\n"), [])

    def test_real_difference_still_caught(self):
        a = {"aaaaaaaa.json": job("aaaaaaaa", ["x"]), "bbbbbbbb.json": job("bbbbbbbb", ["x", "y"])}
        b = {"cccccccc.json": job("cccccccc", ["x"]), "dddddddd.json": job("dddddddd", ["x"])}
        self.assertNotEqual(self.diff(a, None, b, None), [])
        # one nonce used in two places must stay one nonce
        self.assertNotEqual(self.diff({"aaaaaaaa.json": job("aaaaaaaa", ["x"])}, None,
                                      {"cccccccc.json": job("dddddddd", ["x"])}, None), [])

    def test_a_plain_named_file_fixes_tied_numbers(self):
        # review of e4a68d1: two dispatch files alike but for their nonce, and a rows.jsonl (a
        # name with no volatile part) listing the nonces in the order they were made. Both runs
        # made the first-listed file first; the second run drew the larger nonce first.
        def rec(store, created, order):
            r = record(store, {n + ".json": job(n, ["x"]) for n in created}, order=[n + ".json" for n in order])
            rows = b"".join(json.dumps({"r": {"nonce": n}}).encode() + b"\n" for n in created)
            r["post"]["changed"].append({"path": "$WATCH/$SID/watch-cache/rows.jsonl", "kind": "file", "mode": "0600",
                                         "sha": store.put(rows), "size": len(rows)})
            return r
        sa, sb = Mem(), Mem()
        ra = rec(sa, ["aaaaaaaa", "bbbbbbbb"], ["aaaaaaaa", "bbbbbbbb"])
        rb = rec(sb, ["dddddddd", "cccccccc"], ["cccccccc", "dddddddd"])
        self.assertEqual(normalize.diff_records(ra, sa, rb, sb, RULES, {}, pre=True), [])

    def test_a_plain_named_file_catches_a_real_order_difference(self):
        # review of 36944c1: dispatch files that differ (tags), and a rows.jsonl listing their
        # nonces in the order they were made. Run b made the other job first: a difference. The
        # same creation order on both sides is none.
        def rec(store, jobs, made):
            r = record(store, {n + ".json": job(n, t) for n, t in jobs.items()}, order=sorted(n + ".json" for n in jobs))
            rows = b"".join(json.dumps({"r": {"nonce": n}}).encode() + b"\n" for n in made)
            r["post"]["changed"].append({"path": "$WATCH/$SID/watch-cache/rows.jsonl", "kind": "file", "mode": "0600",
                                         "sha": store.put(rows), "size": len(rows)})
            return r
        sa, sb = Mem(), Mem()
        ra = rec(sa, {"aaaaaaaa": ["x"], "bbbbbbbb": ["x", "y"]}, ["aaaaaaaa", "bbbbbbbb"])    # ["x"] made first
        rb = rec(sb, {"cccccccc": ["x"], "dddddddd": ["x", "y"]}, ["dddddddd", "cccccccc"])    # ["x", "y"] first
        self.assertNotEqual(normalize.diff_records(ra, sa, rb, sb, RULES, {}, pre=True), [])
        rb = rec(sb, {"cccccccc": ["x"], "dddddddd": ["x", "y"]}, ["cccccccc", "dddddddd"])
        self.assertEqual(normalize.diff_records(ra, sa, rb, sb, RULES, {}, pre=True), [])


if __name__ == "__main__":
    unittest.main()
