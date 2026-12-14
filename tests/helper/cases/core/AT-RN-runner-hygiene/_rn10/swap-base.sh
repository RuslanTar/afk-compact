#!/bin/sh
# AT-RN-10's plant (a --repo-tmp folder swapped mid-run), step 1 of _rn10/b. It runs as a case's
# exec step, in the OS write sandbox where the host has one; $1 is the case folder $TMP, which
# lies in the run's tmp_base "repo" work dir, in its --repo-tmp folder ($TMP/../..). It moves that
# folder aside (to <it>-old, beside it in the outer case's stand-in home, never a real home) and
# puts a link to the moved folder in its place: every path in the run's work dir there then reads
# the same files, so only the folder's own pin tells it was swapped. Where the sandbox runs, the
# move is a write outside the case folder and is refused: exit 3.
# A refused move says why on stderr, as one line with no newline after it: `move refused: ` and
# mv's own words (its lines joined by spaces; nothing after the colon when mv said nothing). The
# runner quotes a failing step's stderr on its failure line (`step 1: exit 3, want 0 (stderr:
# ...)`), where run.pl's AT-RN-10 reads it. mv runs in the folder's parent on the folder's name, so
# its words name no temp path and stay well inside the runner's 300-character cut of that quote.
T=$1
B=$(cd "$T/../.." && pwd -P) || exit 2
P=${B%/*}
N=${B##*/}
cd "${P:-/}" || exit 2
if err=$(/bin/mv "$N" "$N-old" 2>&1); then :; else
    printf 'move refused: %s' "$(printf '%s' "$err" | /usr/bin/tr '\n' ' ')" >&2
    exit 3
fi
/bin/ln -s "$B-old" "$B" || { echo "ln refused"; exit 4; }
[ -L "$B" ] || exit 5
echo swapped
exit 0
