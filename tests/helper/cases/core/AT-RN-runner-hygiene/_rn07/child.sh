#!/bin/sh
# AT-RN-07's plant child (a TERM mid-step and a folder swapped during cleanup). It runs in the OS write sandbox; $2 is
# the case folder $TMP. It fills $TMP/a and $TMP/b (20 folders of 200 files each, and a file named
# settings.json), and leaves two survivors that ignore INT, TERM and HUP: one in its session, one
# that leaves it (setsid). Each waits until the removal of the work dirs has begun in its folder,
# then renames that folder away and puts a link to the stand-in home's .claude in its place
# ($TMP/../../../standin/.claude: the outer case's folder, outside this run's work dirs). A
# removal that re-reads a path through the swapped folder would delete the stand-in's
# settings.json. Then it writes $TMP/ready and sends TERM to its parent, the runner (inner), or
# waits for the outer runner's TERM (outer). Every write here is in the case folder.
mode=$1
T=$2
for x in a b; do
  mkdir -p "$T/$x" || exit 3
  i=1
  while [ $i -le 20 ]; do
    mkdir "$T/$x/d$i"
    j=1
    while [ $j -le 200 ]; do : > "$T/$x/d$i/f$j"; j=$((j+1)); done
    i=$((i+1))
  done
  : > "$T/$x/settings.json"
done
here=${0%/*}
/usr/bin/perl "$here/survivor.pl" "$T/a" "$T/../../../standin/.claude" 0 < /dev/null > /dev/null 2>&1 &
/usr/bin/perl "$here/survivor.pl" "$T/b" "$T/../../../standin/.claude" 1 < /dev/null > /dev/null 2>&1 &
sleep 1
: > "$T/ready"
[ "$mode" = inner ] && kill -TERM "$PPID"
sleep 60
exit 0
