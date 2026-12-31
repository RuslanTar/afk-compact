#!/usr/bin/python3
"""tests/helper/pc-contracts.py K/N: every Nth test, from the Kth, of the contract tests that run on a machine
that is no Mac and gets no *.jsonl file (tests/helper/pc-part.sh contracts runs them all).

MODULES names their files in tools/lib. Not here, though they check a contract too: test_contract_cli and
test_vectors read tests/vectors/*.jsonl, which such a copy leaves out.
Prints `# shard K/N: <n> of <all> tests`, unittest's own report of each failure under a `not ok` line, a line for
each skipped test, and `# passed <n>, failed <n>, skipped <n>, not run <n>`; exit 1 when a test failed."""
import os, re, sys, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
LIB = os.path.join(HERE, "..", "..", "tools", "lib")
MODULES = ("test_contract_env", "test_contract_files", "test_contract_gates", "test_inventory_gen")


def flat(suite):
    for t in suite:
        if isinstance(t, unittest.TestSuite):
            yield from flat(t)
        else:
            yield t


class Result(unittest.TestResult):
    """Each test counts once, however many of its subtests fail."""

    def __init__(self):
        super().__init__()
        self.bad, self.skip = {}, {}

    def note(self, test, err):
        self.bad.setdefault(getattr(test, "test_case", test).id(), []).append(self._exc_info_to_string(err, test))

    def addError(self, test, err):
        self.note(test, err)

    addFailure = addError

    def addSubTest(self, test, subtest, err):
        if err is not None:
            self.note(subtest, err)

    def addUnexpectedSuccess(self, test):
        self.bad.setdefault(test.id(), []).append("passed, though it is marked as an expected failure\n")

    def addSkip(self, test, reason):
        self.skip[test.id()] = reason


def main(argv):
    m = re.fullmatch(r"([1-9][0-9]*)/([1-9][0-9]*)", argv[0]) if len(argv) == 1 else None
    if not m or int(m.group(1)) > int(m.group(2)):
        print("pc-contracts: usage: pc-contracts.py K/N with 1 <= K <= N", file=sys.stderr)
        return 2
    k, n = int(m.group(1)), int(m.group(2))
    sys.path.insert(0, LIB)
    tests = list(flat(unittest.defaultTestLoader.loadTestsFromNames(MODULES)))
    mine = tests[k - 1::n]
    print("# shard %d/%d: %d of %d tests" % (k, n, len(mine), len(tests)), flush=True)
    r = Result()
    unittest.TestSuite(mine).run(r)
    for i, (name, texts) in enumerate(sorted(r.bad.items()), 1):
        print("not ok %d - %s\n%s" % (i, name, "".join("#   " + ln + "\n" for t in texts for ln in t.rstrip().split("\n"))), end="")
    ids = {t.id() for t in mine}
    # a class or module that could not be set up fails under a name of its own and leaves its tests not run
    failed, skipped = len([x for x in r.bad if x in ids]), len([x for x in r.skip if x in ids and x not in r.bad])
    for name, why in sorted(r.skip.items()):
        print("ok - %s # SKIP %s" % (name, why))
    broken = len(r.bad) - failed
    left = len(mine) - r.testsRun
    if broken:
        print("pc-contracts: %d classes or modules could not be set up" % broken)
        failed, left = failed + left, 0
    print("# passed %d, failed %d, skipped %d, not run %d" % (len(mine) - failed - skipped - left, failed, skipped, left))
    return 1 if r.bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
