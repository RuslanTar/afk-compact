#!/bin/sh
# AT-RN-08's plant (a link a lib step would write through), step 1 of
# _rn08/a, b, c and d/1. It runs in the OS write sandbox; $1 is the case folder $TMP, $2 a place
# under it, $3 a file name (empty: the .claude folder itself). It puts at $TMP/$2 a link to the
# stand-in home's .claude/$3 ($TMP/../../../standin: the outer case's folder, outside this run's
# work dirs, never a real home), which a lib step that runs in-process outside the sandbox would
# write through. With $4 `unlistable` the link's folder then gets mode 0300: it can still be
# passed through, but no one can list it. Its writes are the link and that mode, in the case
# folder.
T=$1
mkdir -p "$(dirname "$T/$2")" || exit 3
if [ -n "$3" ]; then to="$T/../../../standin/.claude/$3"; else to="$T/../../../standin/.claude"; fi
ln -s "$to" "$T/$2" || exit 4
[ -L "$T/$2" ] || exit 5
if [ "$4" = unlistable ]; then chmod 0300 "$(dirname "$T/$2")" || exit 6; fi
exit 0
