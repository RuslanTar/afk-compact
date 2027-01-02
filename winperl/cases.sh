#!/bin/bash
# cases.sh RE LOG: helper cases in Git Bash's Perl
export PATH="/usr/bin:/mingw64/bin:$PATH" TMPDIR=/c/t
unset TMP TEMP
/usr/bin/perl tests/helper/run.pl --mode perl --repo-tmp /c/rt --filter "$1" tests/helper/cases > "$2" 2>&1
rc=$?
grep -E '^(ok|not ok|#)' "$2" | cut -c1-600
exit $rc
