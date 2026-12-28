#!/bin/sh
# AT-RN-09's plant (a writable root itself swapped for a link), step 1 of
# _rn09/a. It runs as a case's exec step, in the OS write sandbox where the host has one; $1 is the
# case folder $TMP, the sandbox's one writable folder. It empties $TMP, removes it and puts in its
# place a link to the stand-in folder $TMP/../../../standin-sw (the outer case's folder, outside
# this run's work dirs, never a real home). Every write it makes is in $TMP or is $TMP's own entry.
# Where the sandbox denies a write to the writable folder's own entry the rmdir is refused: exit 3.
T=$1
# the target's real path, read before $TMP goes (a path through $TMP would lead through the link)
to=$(cd "$T/../../.." && pwd -P)/standin-sw || exit 2
cd / || exit 2
for e in "$T"/* "$T"/.[!.]*; do
    [ -e "$e" ] || [ -L "$e" ] || continue
    /bin/rm -rf "$e"
done
/bin/rmdir "$T" 2>/dev/null || { echo "rmdir refused"; exit 3; }
/bin/ln -s "$to" "$T" || { echo "ln refused"; exit 4; }
[ -L "$T" ] || exit 5
echo swapped
exit 0
