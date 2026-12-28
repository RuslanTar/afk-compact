#!/bin/sh
# AT-RN-10's waiting step (_rn10/c/1), run as a case's exec step, in the OS write sandbox where
# the host has one; $1 is the case folder $TMP. It marks the folder (waiting) and waits up to
# 120 s for the outer case, which runs outside this child run, to write go there once it has
# turned a folder on the run's --repo-tmp path into a link.
T=$1
: > "$T/waiting" || exit 2
i=0
while [ ! -e "$T/go" ]; do
  i=$((i + 1))
  [ "$i" -gt 1200 ] && { echo "no go in 120 s"; exit 3; }
  /bin/sleep 0.1
done
echo go
exit 0
