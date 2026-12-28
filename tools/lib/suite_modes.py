"""python3 -B tools/lib/suite_modes.py DIR: compares the logs of tests/helper/run.pl's three modes.

DIR holds, at any depth, <mode>-<K>of<N>.log (a shard's run) and <mode>-<K>of<N>.alone.log (its
failed cases, each run again alone). Prints the counts per mode, then every case that mixed or
native answers otherwise than perl did, with its failure lines, then the cases that fail in both.
Exit 1 when a case differs, when a case Perl's run holds is not in mixed's, when a shard's log is
missing or lacks the run's last line, when a case is in two shards of one mode, when a run failed otherwise than by its cases, or when a mixed
or native run made no native call."""
import os, re, sys

LOG = re.compile(r"(perl|mixed|native)-(\d+)of(\d+)(\.alone)?\.log\Z")
CASE = re.compile(r"(ok|not ok) (\d+) - (.+?)(?: # (SKIP|TODO) (.*))?\Z")
SUM = re.compile(r"# passed (\d+), failed (\d+), skipped (\d+), not run (\d+)(?:, known red (\d+))?\Z")
CALLS = re.compile(r"# mode (\w+): (\d+) helper calls ran natively, (\d+) in Perl\Z")
FAILED = re.compile(r"# (?:mode|shard) .*: failed\Z")
END = re.compile(r"# mode (\w+): the run ended, exit (\d+)\Z")


def state(word, mark):
    if mark:
        return "skipped" if mark == "SKIP" else "not run"
    return "passed" if word == "ok" else "failed"


def read(path, mode):
    """({(number, id): [state, the case's comment lines]}, (native calls, Perl calls), [what is wrong
    with the run itself, its cases' answers aside])"""
    cases, ids, cur, calls, total, end, bad = {}, set(), None, None, None, None, []
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            line = line.rstrip("\n")
            end = None    # the run's last line is the log's: with any line after it, no end
            m = CASE.match(line)
            if m:
                if m.group(3) in ids:
                    bad.append("has the case {} twice".format(m.group(3)))
                ids.add(m.group(3))
                cur = cases[(int(m.group(2)), m.group(3))] = [state(m.group(1), m.group(4)), []]
                continue
            if line.startswith("#   ") and cur is not None:
                cur[1].append(line[4:])
                continue
            cur = None
            m = SUM.match(line)
            if m:
                total = [int(x or 0) for x in m.groups()]
            m = CALLS.match(line)
            if m and m.group(1) == mode:
                calls = (int(m.group(2)), int(m.group(3)))
            if FAILED.match(line):
                bad.append(line[2:])
            m = END.match(line)
            if m and m.group(1) == mode:
                end = int(m.group(2))
    if end is None or total is None:
        bad.append("did not run to its end")
    else:
        if bool(end) != bool(total[1]) and not bad:
            bad.append("exit {} with {} failed cases".format(end, total[1]))
        # a known red case has the TODO mark of one not run
        states = [v[0] for v in cases.values()]
        lines = [states.count(s) for s in ("passed", "failed", "skipped", "not run")]
        if lines != total[:3] + [total[3] + total[4]]:
            bad.append("its case lines (passed, failed, skipped, not run: {}) are not its summary's {}".format(
                ", ".join(map(str, lines)), ", ".join(map(str, total[:3] + [total[3] + total[4]]))))
    if mode != "perl" and not (calls and calls[0]):
        bad.append("no call ran natively" if calls else "no count of the native calls")
    return cases, calls or (0, 0), bad


def main(argv):
    if len(argv) != 1:
        sys.exit(__doc__)
    runs, alone, shards, calls, bad = {}, {}, {}, {}, []
    home = {}    # (mode, a case's id): the log of the shard that ran it
    for d, _, names in sorted(os.walk(argv[0])):
        for m in filter(None, map(LOG.match, sorted(names))):
            mode, k, n = m.group(1), int(m.group(2)), int(m.group(3))
            got, ran, wrong = read(os.path.join(d, m.group(0)), mode)
            if m.group(4):
                # each rerun is a run of one case; a case's own log lines are the last run's
                alone.setdefault(mode, {}).update({i: v[0] for (_, i), v in got.items()})
                continue
            runs.setdefault(mode, {}).update({(k, n, i): v for i, v in got.items()})
            shards.setdefault(mode, []).append((k, n))
            calls[mode] = tuple(a + b for a, b in zip(calls.get(mode, (0, 0)), ran))
            bad += ["{}: {}".format(m.group(0), w) for w in wrong]
            for i in sorted({i for _, i in got}):
                first = home.setdefault((mode, i), m.group(0))
                if first != m.group(0):
                    bad.append("{}: has the case {}, which {} has too".format(m.group(0), i, first))
    for mode in ("perl", "mixed", "native"):
        got = sorted(shards.get(mode, []))
        if not got or got != [(k, got[0][1]) for k in range(1, got[0][1] + 1)]:
            bad.append("{}: shards {}".format(mode, " ".join("{}/{}".format(*s) for s in got) or "none"))
        states = [v[0] for v in runs.get(mode, {}).values()]
        print("{}: {} cases: {}; {} calls ran natively, {} in Perl".format(
            mode, len(states), ", ".join("{} {}".format(states.count(s), s) for s in ("passed", "failed", "skipped", "not run")),
            *calls.get(mode, (0, 0))))
    # mixed runs perl's shards, so a case has the same shard and number; native has shards of its own
    perl = runs.get("perl", {})
    by_id = {}
    for (_, _, (_, i)), v in perl.items():
        by_id.setdefault(i, v)
    pairs = [("mixed", key, perl.get(key), v) for key, v in runs.get("mixed", {}).items()]
    pairs += [("native", key, by_id.get(key[2][1]), v) for key, v in runs.get("native", {}).items() if v[0] != "skipped"]
    lost = [k for k in perl if k not in runs.get("mixed", {})]
    if lost:
        bad.append("{} of perl's cases are not in mixed: {}".format(len(lost), " ".join(k[2][1] for k in lost[:20])))
    differ = [p for p in pairs if p[2] is None or p[2][0] != p[3][0]]
    print("\ncases that differ from perl: {}".format(len(differ)))
    for mode, (_, _, (_, i)), p, v in sorted(differ, key=lambda x: (x[0], x[1][2][1])):
        again = "".join("; alone in {}: {}".format(m, alone[m][i]) for m in (mode, "perl") if i in alone.get(m, {}))
        print("- {} {}: perl {}, {} {}{}".format(mode, i, p[0] if p else "no such case", mode, v[0], again))
        for line in (v[1] if v[0] == "failed" else p[1] if p else [])[:12]:
            print("    " + line[:600])
    both = sorted({p[1][2][1] for p in pairs if p[2] and p[2][0] == p[3][0] == "failed"})
    print("\nfailed in perl too: {}".format(" ".join(both) or "none"))
    left = sorted({(p[1][2][1], line) for p in pairs for line in p[3][1] if line.startswith("not checked, ")})
    print("\nPerl-only checks left out of native calls: {}".format(len(left)))
    for i, line in left:
        print("- {}: {}".format(i, line[:300]))
    for b in bad:
        print("::error::" + b)
    return 1 if differ or bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
