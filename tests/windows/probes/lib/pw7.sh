#!/bin/sh
# tests/windows/probes/lib/pw7.sh: P-W7's MSYS facts (helper port probe kit; PROBES.md), run by
# run-probes.ps1 with Git for Windows' bash in the git-bash variant. Prints name=value lines:
#   is MSYS $$ the Windows pid (bash's and perl's, read against /proc/<pid>/winpid; run-probes.ps1
#   also compares bash's line with the pid Start-Process gave it), and does MSYS ps -o lstart work
#   (two spellings, each with its exit code and output). The programs it runs are in allow.json;
#   perl runs only the given script (structure_test.py: no perl -e, no redirection to a file).
# Usage: pw7.sh <perl script (pw7-flock.pl)>
kv() { printf '%s=%s\n' "$1" "$2"; }
kv bash_msys_pid "$$"
kv bash_win_pid "$(cat /proc/$$/winpid 2>/dev/null || echo none)"
kv uname "$(uname -a 2>/dev/null)"
perl "$1" version 2>&1
perl "$1" pid 2>&1
out=$(ps -o lstart= -p $$ 2>&1)
kv ps_o_lstart_exit "$?"
kv ps_o_lstart_out "$(printf '%s' "$out" | tr '\n' ' ' | cut -c1-300)"
out=$(ps -p $$ -o lstart 2>&1)
kv ps_p_o_lstart_exit "$?"
kv ps_p_o_lstart_out "$(printf '%s' "$out" | tr '\n' ' ' | cut -c1-300)"
out=$(ps -W -p $$ 2>&1)
kv ps_W_exit "$?"
kv ps_W_out "$(printf '%s' "$out" | tr '\n' ' ' | cut -c1-300)"
exit 0
