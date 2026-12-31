#!/bin/sh
# tests/helper/pc-part.sh: the part of the tests that needs no Mac, as one command with no path in it.
#
# Usage: sh tests/helper/pc-part.sh cases K/4     a quarter of the helper cases that tests/helper/run.pl
#                                                 --part pc runs, in four runs side by side (shards K,
#                                                 K+4, K+8 and K+12 of 16)
#        sh tests/helper/pc-part.sh contracts     the contract tests that need no left-out file
#                                                 (tests/helper/pc-contracts.py), in four runs
#
# It needs sh, perl, python3 (contracts), git and ps, and a tree with or without .git. It takes nothing
# from the environment but PATH and TMPDIR: its own HOME and TMPDIR lie in a new folder under /work
# where that exists, else under TMPDIR, and go when it ends. That folder must be one that programs can
# be started from, and no process may name it in a way the other machine refuses (run.pl --part pc).
#
# Output: each run's summary, every failed test with its lines, every skipped or not run one, then one
# last line:
#   pc-part cases K/4: <n> of <all> cases, passed <n>, failed <n>, skipped <n>, not run <n>
#   pc-part contracts: <n> of <all> tests, passed <n>, failed <n>, skipped <n>, not run <n>
# <all> is what this tree holds; the rest of the suite is run.pl --part mac on a Mac. Exit 0 only when
# nothing failed, every run came to its end and at least one test ran; 1 otherwise; 2 when it could not start.
set -u

say() { printf '%s\n' "$*"; }
stop() { say "pc-part: $*" >&2; exit 2; }

what=${1-} part=${2-}
case $what:$part:$# in
  cases:[1-4]/4:2) k=${part%/4} ;;
  contracts::1) k=0 ;;
  *) stop 'usage: pc-part.sh cases K/4 | contracts' ;;
esac
root=$(cd -P "$(dirname "$0")/../.." && pwd) || stop 'no checkout around this script'
[ -f "$root/tests/helper/run.pl" ] || stop "no tests/helper/run.pl under $root"

if [ -d /work ] && [ -w /work ]; then given=/work; else given=${TMPDIR:-}; fi
[ -n "$given" ] || stop 'no /work here and TMPDIR is not set'
base=$(cd -P "$given" 2>/dev/null && pwd) || stop "the temp folder $given is not there"
own=$(mktemp -d "$base/store-part.XXXXXX") || stop "no folder can be made in $base"
pids=
finish() {
  code=$?
  trap '' INT TERM HUP
  for p in $pids; do kill "$p" 2>/dev/null; done
  [ -z "$pids" ] || wait
  [ -z "${held-}" ] || { rm -f "$held"; rmdir "$root/tmp" 2>/dev/null; }
  chmod -R u+rwx "$own" 2>/dev/null
  rm -rf "${own:?}"
  exit "$code"
}
trap finish EXIT
trap 'exit 130' INT TERM HUP
# Each run's TMPDIR, $own/$pad/<0 to 3>, is at least as long as the one of CI's Linux jobs, which stands in
# for a Mac's own: the pages of a few cases (RP-148k) are sized for it, since a page holds the plugin's path.
pad=t
while [ "$(printf '%s' "$own/$pad/0" | wc -c)" -lt 54 ]; do pad=${pad}t; done
mkdir "$own/home" "$own/$pad" "$own/log" || stop "no folder can be made in $own"
printf '#!/bin/sh\nexit 0\n' > "$own/start" && chmod 755 "$own/start" && "$own/start" 2>/dev/null ||
  stop "programs cannot be started from $base (a noexec mount?): give another TMPDIR"

# clean TMPDIR CMD...: CMD in place of this (background) shell, with nothing of the caller's environment
# but PATH, after the system's own folders: there the cases' children find their perl, git and ps too
clean() { t=$1; shift; exec env -i PATH="/usr/bin:/bin:/usr/sbin:/sbin${PATH:+:$PATH}" HOME="$own/home" TMPDIR="$t" "$@"; }

cd "$root" || stop "$root cannot be entered"
if [ "$what" = cases ]; then
  # the runs share the checkout's tmp/, which each removes once it is empty: hold it until the last ends
  if mkdir -p "$root/tmp" 2>/dev/null && : > "$root/tmp/.pc-part-$$" 2>/dev/null; then held=$root/tmp/.pc-part-$$; fi
fi
n=0
while [ "$n" -lt 4 ]; do
  mkdir "$own/$pad/$n"
  if [ "$what" = cases ]; then
    clean "$own/$pad/$n" perl tests/helper/run.pl --part pc --shard "$((k + 4 * n))/16" tests/helper/cases > "$own/log/$n" 2>&1 &
  else
    clean "$own/$pad/$n" python3 -B tests/helper/pc-contracts.py "$((n + 1))/4" > "$own/log/$n" 2>&1 &
  fi
  pids="$pids $!"
  n=$((n + 1))
done
n=0
for p in $pids; do
  wait "$p"
  echo "$?" > "$own/log/$n.exit"
  n=$((n + 1))
done
pids=

# One reader for both kinds: a run counts only with its own summary, whose numbers add up to the tests it
# was given, and with the exit code that goes with them.
awk -v title="pc-part $what${part:+ $part}" -v unit="$([ "$what" = cases ] && echo cases || echo tests)" '
  FNR == 1 { if (file != "") close_run(); file = FILENAME; run++; given = -1; sum = -1; bad = 0; show = 0 }
  /^# part pc: [0-9]+ of [0-9]+ case files$/ { all = $6; next }
  /^# shard [0-9]+\/[0-9]+: [0-9]+ (case files|of [0-9]+ tests)$/ { given = $4; if ($5 == "of") all = $6; next }
  /^# passed [0-9]+, failed [0-9]+, skipped [0-9]+, not run [0-9]+/ {
    p = $3 + 0; f = $5 + 0; s = $7 + 0; t = $10 + 0; kn = /, known red/ ? $13 + 0 : 0
    sum = p + f + s + t + kn; bad = f; P += p; F += f; S += s; T += t + kn; line = $0; show = 0; next
  }
  /^not ok / { show = 1; print; next }
  /^ok .* # SKIP/ { show = 0; print; next }
  /^(ok |1\.\.)/ { show = 0; next }
  /^(run\.pl: |HOME-GUARD: |pc-contracts: )/ { print; next }
  show { print }
  END { close_run()
    printf "%s: %d of %d %s, passed %d, failed %d, skipped %d, not run %d\n", title, G, all, unit, P, F, S, T
    exit (broken || F || P == 0) ? 1 : 0 }
  function close_run(  code) {
    code = "none"; getline code < (file ".exit")
    if (given > 0) G += given
    if (sum < 0) { broken = 1; printf "run %d ended with no summary, exit %s; its last lines:\n", run, code; system("tail -n 15 \"" file "\"") }
    else if (sum != given) { broken = 1; printf "run %d was given %d and counts %d\n", run, given, sum }
    else if ((code != 0) != (bad != 0)) { broken = 1; printf "run %d: exit %s with %d failed\n", run, code, bad }
    if (sum >= 0) printf "run %d: %s\n", run, substr(line, 3)
  }' "$own/log/0" "$own/log/1" "$own/log/2" "$own/log/3"
