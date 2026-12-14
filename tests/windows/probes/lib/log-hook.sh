#!/bin/sh
# tests/windows/probes/lib/log-hook.sh: the probe kit's logger for sh (Git Bash's sh on Windows;
# helper port probe kit; tests/windows/probes/PROBES.md says which probe reads which line).
#
# Who starts it: the probe plugins' shell-form hooks, the probe mod's [bash.exe, this file] and
# [Git Bash's full path, this file] calls and the bash-tool session's Bash-tool command, all
# inside a Claude Code session that run-probes.ps1 started. The programs it runs are in
# allow.json ("lib/log-hook.sh"); it writes only its own two files ("$f" and
# "$dir/$name.stdin") and to /dev/null (structure_test.py holds every redirection).
#
# Usage: log-hook.sh <label> <event> [hold seconds | t<seconds>] [word ...]
#   Writes $PROBE_OUT/hooks/<label>-<event>-<pid>.txt (no PROBE_OUT: under TEMP, else TMPDIR or
#   /tmp, in winprobe-hooks, which run-probes.ps1 copies into PROBE_OUT), of name=value lines: its
#   argv, cwd (and its Windows form), chosen environment variables (HOME, USERPROFILE, TEMP, TMP,
#   TMPDIR and the plugin-root and project-dir variables with their mask-proof shape_<name>, each
#   letter A or a, each digit 9, each non-ASCII byte u, and same_<name> against USERPROFILE: yes,
#   case-only, slashes or no), its MSYS and Windows pids (P-W7: is $$ the Windows pid?) and its
#   parent's and grandparent's Windows pids, a start time (t_body; P-W4 also gets the process's
#   own /proc stat line and the boot time), stdin_bytes and its MSYS parent chain with each one's
#   Windows pid (P-W6; the shell form's Windows chain comes from the forms session's shps
#   entries); and beside it <label>-<event>-<pid>.stdin, the first 4 KiB of stdin as read (P-W3;
#   raw, so the kit's masker reads it as any file). With a hold over 0 (P-W9) it reads stdin
#   first, then starts a child sleep (holding none of the hook's pipes), writes the child's pids,
#   a tick line each second of the hold and hold_end at its end: the last tick says when a logger
#   was ended, and a file with no hold_end line is a logger ended before its hold was up. With
#   t<seconds> (1 to 99) in place of a hold (the SessionEnd timing probes) it writes a short head
#   (label, event, form, t_body, its pids), then a tick line every 0.5 s for that long and
#   timed_end at its end, reading no stdin and walking no chain, so the ticks start at once. It
#   exits 0 and writes nothing to stdout or stderr.
t0=$(date +%Y-%m-%dT%H:%M:%S.%N%z 2>/dev/null)
label=${1:-unlabelled}
evt=${2:-none}
hold=${3:-0}
timed=0
case $hold in t[1-9]*) timed=${hold#t} ;; esac
case $timed in *[!0-9]*|???*) timed=0 ;; esac
case $hold in ''|*[!0-9]*) hold=0 ;; esac
if [ -n "${PROBE_OUT-}" ]; then
  base=$(cygpath -u "$PROBE_OUT" 2>/dev/null) || base=$PROBE_OUT
  dir=$base/hooks
else
  t=${TEMP:-${TMPDIR:-/tmp}}
  base=$(cygpath -u "$t" 2>/dev/null) || base=$t
  dir=$base/winprobe-hooks
fi
mkdir -p "$dir" 2>/dev/null
name=$(printf '%s-%s-%s' "$label" "$evt" "$$" | tr -c 'A-Za-z0-9_.-' '_')
f=$dir/$name.txt
shaped=' HOME USERPROFILE TEMP TMP TMPDIR CLAUDE_PLUGIN_ROOT CLAUDE_PROJECT_DIR '

winpid() { cat "/proc/$1/winpid" 2>/dev/null || echo none; }
# printf, not echo: a value may hold backslashes (C:\Users), which an XSI echo would read
kv() { printf '%s=%s\n' "$1" "$2"; }
shape() { printf '%s' "$1" | LC_ALL=C tr 'A-Za-z0-9\200-\377' '[A*26][a*26][9*10][u*128]'; }
same() { if [ "$1" = "$2" ]; then echo yes; elif [ "$(printf '%s' "$1" | tr 'A-Z' 'a-z')" = "$(printf '%s' "$2" | tr 'A-Z' 'a-z')" ]; then echo case-only; elif [ "$(printf '%s' "$1" | tr 'A-Z\\' 'a-z/')" = "$(printf '%s' "$2" | tr 'A-Z\\' 'a-z/')" ]; then echo slashes; else echo no; fi; }

# the SessionEnd timing probes: a short head, then a tick every 0.5 s, before anything slow
if [ "$timed" -gt 0 ]; then
  {
    kv label "$label"
    kv event "$evt"
    kv form "sh"
    kv t_body "$t0"
    kv msys_pid "$$"
    kv win_pid "$(winpid $$)"
    kv timed_s "$timed"
  } >"$f" 2>/dev/null
  k=1
  while [ "$k" -le $((timed * 2)) ]; do
    sleep 0.5
    kv tick "$((k / 2)).$((k % 2 * 5)) $(date +%Y-%m-%dT%H:%M:%S.%N%z 2>/dev/null)" >>"$f" 2>/dev/null
    k=$((k + 1))
  done
  kv timed_end "$(date +%Y-%m-%dT%H:%M:%S.%N%z 2>/dev/null)" >>"$f" 2>/dev/null
  exit 0
fi

{
  kv label "$label"
  kv event "$evt"
  kv form "sh"
  kv t_body "$t0"
  kv msys_pid "$$"
  kv win_pid "$(winpid $$)"
  kv msys_ppid "$PPID"
  kv parent_win_pid "$(winpid "$PPID")"
  pp=$(cat "/proc/$PPID/ppid" 2>/dev/null)
  kv grandparent_msys_pid "${pp:-none}"
  kv grandparent_win_pid "$(winpid "${pp:-none}")"
  kv proc_stat "$(cat "/proc/$$/stat" 2>/dev/null)"
  if [ -r /proc/stat ]; then
    while read -r key val; do
      [ "$key" = btime ] && kv proc_btime "$val"
    done </proc/stat
  fi
  kv uname "$(uname -a 2>/dev/null)"
  i=0
  for a in "$@"; do
    kv argv$i "$a"
    i=$((i + 1))
  done
  kv cwd "$(pwd)"
  kv cwd_windows "$(pwd -W 2>/dev/null)"
  up=$(printenv USERPROFILE 2>/dev/null)
  for v in HOME USERPROFILE TEMP TMP TMPDIR OS PATH PATHEXT SystemRoot MSYSTEM SHELL PROBE_OUT PROBE_VARIANT \
           CLAUDE_PLUGIN_ROOT CLAUDE_PROJECT_DIR CLAUDE_CODE_GIT_BASH_PATH CLAUDE_CODE_ENTRYPOINT; do
    if val=$(printenv "$v" 2>/dev/null); then
      kv "env_$v" "$val"
      case $shaped in *" $v "*) kv "shape_$v" "$(shape "$val")"; kv "same_$v" "$(same "$val" "$up")" ;; esac
    else
      kv "env_$v" "<unset>"
    fi
  done
} >"$f" 2>/dev/null

if [ -t 0 ]; then
  kv stdin_bytes "a terminal" >>"$f" 2>/dev/null
else
  head -c 4096 >"$dir/$name.stdin" 2>/dev/null
  n=$(wc -c <"$dir/$name.stdin" 2>/dev/null | tr -d ' ')
  kv stdin_bytes "${n:-0}" >>"$f" 2>/dev/null
fi

if [ "$hold" -gt 0 ]; then
  # the child holds none of the hook's pipes, so the hook's end is its own
  sleep $((hold + 1)) </dev/null >/dev/null 2>&1 &
  c=$!
  { kv child_msys_pid "$c"; kv child_win_pid "$(winpid $c)"; kv hold_s "$hold"; } >>"$f" 2>/dev/null
  k=1
  while [ "$k" -le "$hold" ]; do
    sleep 1
    kv tick "$k $(date +%Y-%m-%dT%H:%M:%S.%N%z 2>/dev/null)" >>"$f" 2>/dev/null
    k=$((k + 1))
  done
  kv hold_end "$(date +%Y-%m-%dT%H:%M:%S.%N%z 2>/dev/null)" >>"$f" 2>/dev/null
  exit 0
fi

p=$$
k=0
while [ "$k" -lt 12 ] && [ -r "/proc/$p/ppid" ]; do
  q=$(cat "/proc/$p/ppid" 2>/dev/null)
  cmd=$(tr '\0' ' ' <"/proc/$p/cmdline" 2>/dev/null | cut -c1-400)
  kv "parent$k" "$p win=$(winpid "$p") $cmd" >>"$f" 2>/dev/null
  [ -n "$q" ] && [ "$q" != "$p" ] && [ "$q" != 0 ] || break
  p=$q
  k=$((k + 1))
done
kv t_done "$(date +%Y-%m-%dT%H:%M:%S.%N%z 2>/dev/null)" >>"$f" 2>/dev/null
exit 0
