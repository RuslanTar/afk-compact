# tests/windows/kit/msys-pid.sh WINPID: the MSYS pid of a Windows pid, from /proc/*/winpid; nothing when it has none.
for p in /proc/[0-9]*; do
  w=$(cat "$p/winpid" 2>/dev/null) || continue
  [ "$w" = "$1" ] && echo "${p#/proc/}"
done
exit 0
