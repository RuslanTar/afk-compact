#!/bin/sh
# tests/launcher/shim-suite.sh: tests of the launcher (scripts/<name>-store) itself, for the port's R0a
# stage. POSIX sh, so the same file runs under every shell it tests, including busybox
# ash where there is no perl or python (Docker alpine).
#
# Usage: sh tests/launcher/shim-suite.sh [--shell CMD] [--launcher FILE] [--test-launcher FILE] [--native FILE] [--only RE] [--keep]
#   --shell     the shell that runs the launcher (default /bin/sh), e.g. /bin/dash,
#               /bin/bash, "busybox ash"
#   --launcher  the generated launcher (default: this repo's plugin/scripts/*-store)
#   --test-launcher  a test build's launcher, which carries the call recorder (default: one
#               made with `python3 tools/build --test-build`, or python or `py -3` where there is
#               no python3; without a Python 3 the record-* tests of the test build are skipped)
#   --native FILE  the native helper binary (`store`, native/) runs the crash-* cases in place of
#               the sh stubs: its test seam STORE_TEST_NATIVE_DO (native/src/seams.rs) makes it
#               do what each stub does, and the native-only crash-native-* cases run too (a
#               panic and an abort in hook mode, a panic and a not-ported call in command mode,
#               `__test ping` through the launcher). The exec-failed cases keep their stubs (no
#               binary starts there); the other sections are unchanged (they test the launcher).
#               With `--only crash-` it runs the crash cases alone.
#   --only RE   run only the tests whose id matches RE (grep -E)
#
# Prints `ok - <id>` or `not ok - <id>: <why>` per test, `# skip <id>: <why>`, then
# `# passed N, failed N, skipped N`; exits 1 on any failure.
#   targets-*   every row of targets.tsv, forced native and routed; the STORE_TEST_UNAME
#               seam is ignored without STORE_TEST_MODE=1
#   manifest-*  both helper kinds run; no-binary, not-executable, no-runtime (missing,
#               too old); reading the manifest forks nothing (counting stubs on PATH)
#   crash-*     a native hook exits 0 with empty stderr and the stub's stdout, whatever
#               the stub does; non-hook codes pass through; TERM to the launcher leaves no
#               process in its group; a failed start reruns the hook in Perl (exec-failed)
#   forks-*     with an empty routing table the Perl path runs no external command
#               the release's own launcher (v1-launcher.tmpl: 0.1.11's src/launcher.tmpl, the
#               Perl-only launcher the port's v2 replaces) does not run (it may run fewer), and
#               never uname
#   switch-*    STORE_HELPER=native and STORE_RECORD_NOTE count only in test
#               mode
#   stage-*     0.1.17: STORE_TEST_MODE=1 in a tree without the test-stage marker (.store-test-stage)
#               is no test mode on any route: STORE_HELPER=native and STORE_NATIVE_SUBS are ignored
#               (Perl runs), on the helper-missing path too, and with the marker a hard link to a
#               file another user owns (the owner half of the gate, skipped where none links); a
#               routed native helper (a copy whose table routes the call, on this machine's real
#               target) gets no STORE_TEST_MODE, so with --native the real binary runs no STORE_TEST_NATIVE_DO seam and refuses
#               `__test`; `cache --bar` stays silent and exits 0 on each route
#   record-*    the shipped launcher records nothing (no recorder in it, a
#               switch file and STORE_RECORD_DIR do nothing); a test build's recorded hook writes
#               one raw capture, exits 0, stderr empty (needs perl); STORE_RECORD_DIR counts only
#               in test mode, as an absolute path, outside every git work tree, for a folder that
#               already carries .store-record-dir (run.pl --record writes it); outside test
#               mode a test build writes STORE_RECORD_NOTE only as a new <folder>/raw/.note-<pid>-<hex>;
#               without the test-stage marker it starts no recorder (the call gets no STORE_RECORD_INNER)
# Fake helpers: a fake `perl` (answers a version check, then prints what it was given, the
# launcher's own path and pid pair left out) stands in for the Perl helper, sh stubs stand in for a native helper, and a fake
# `node` stands in for an interpreter.

SUT=/bin/sh
LAUNCHER=
TLAUNCHER=
NATIVE=
ONLY=
KEEP=
while [ $# -gt 0 ]; do
  case $1 in
    --shell) SUT=$2; shift 2 ;;
    --launcher) LAUNCHER=$2; shift 2 ;;
    --test-launcher) TLAUNCHER=$2; shift 2 ;;
    --native) NATIVE=$2; shift 2 ;;
    --only) ONLY=$2; shift 2 ;;
    --keep) KEEP=1; shift ;;
    *) echo "usage: sh tests/launcher/shim-suite.sh [--shell CMD] [--launcher FILE] [--test-launcher FILE] [--native FILE] [--only RE] [--keep]" >&2; exit 64 ;;
  esac
done
HERE=$(cd "$(dirname "$0")" && pwd -P)
REPO=$(cd "$HERE/../.." && pwd -P)
if [ -z "$LAUNCHER" ]; then
  for f in "$REPO"/plugin/scripts/*-store; do LAUNCHER=$f; done
fi
[ -f "$LAUNCHER" ] || { echo "no launcher at $LAUNCHER (run tools/build)" >&2; exit 2; }
if [ -n "$NATIVE" ]; then
  { [ -f "$NATIVE" ] && [ -x "$NATIVE" ]; } || { echo "no executable native helper at $NATIVE" >&2; exit 2; }
  NATIVE=$(cd "$(dirname "$NATIVE")" && pwd -P)/${NATIVE##*/}
fi
NAME=${LAUNCHER##*/}
NAME=${NAME%-store}
WORK=$(mktemp -d 2>/dev/null) || { echo "mktemp failed" >&2; exit 2; }
WORK=$(cd "$WORK" && pwd -P)
BASEPATH=/usr/bin:/bin:/usr/sbin:/sbin
REALPERL=$(PATH=$BASEPATH command -v perl 2>/dev/null)
TAB=$(printf '\t')
PASS=0
FAILS=0
SKIPS=0
# shellcheck disable=SC2086
echo "# launcher $LAUNCHER; shell $SUT ($(uname -srm)); perl ${REALPERL:-none}"
[ -z "$NATIVE" ] || echo "# native helper $NATIVE (crash-* cases)"

cleanup() {
  if [ -n "$KEEP" ]; then echo "# kept $WORK"; else rm -rf "$WORK"; fi
}
trap cleanup EXIT
trap 'exit 130' INT TERM HUP

want() {   # want <id>: 0 when the test is selected
  [ -z "$ONLY" ] || printf '%s\n' "$1" | grep -E -q "$ONLY"
}
ok() { echo "ok - $1"; PASS=$((PASS + 1)); }
nok() { echo "not ok - $1: $2"; FAILS=$((FAILS + 1)); }
skip() { echo "# skip $1: $2"; SKIPS=$((SKIPS + 1)); }

# ---------------------------------------------------------------- fixtures
mkdir -p "$WORK/bin" "$WORK/nodebin" "$WORK/home" "$WORK/count"
cat >"$WORK/bin/perl" <<'EOF'
#!/bin/sh
# fake perl: passes a version check (the v1 launcher's), then prints what it was given. A hook
# runs perl as a child with -e and main.pl, the launcher's path and "<pid>:<parent>" before the
# helper's words (0.1.11's $main::STORE_LAUNCHER and $main::STORE_LAUNCHER_PARENT): those two go,
# so the line reads as main.pl and the words, as before
if [ "$1" = -e ]; then
  case $2 in *'$] < 5.028'*) exit 0 ;; esac
  case $2 in
    *STORE_LAUNCHER_PARENT*) m=$3; shift 5; set -- "$m" "$@" ;;
    *) shift 2 ;;
  esac
fi
printf 'perl %s fallback=%s\n' "$*" "${STORE_NATIVE_FALLBACK-}"
if [ "${2-}" = hook ]; then printf 'stdin=%s\n' "$(cat)"; fi
exit 0
EOF
cat >"$WORK/nodebin/node" <<'EOF'
#!/bin/sh
# fake node: a version on --version, else runs the script with sh
if [ "$1" = --version ]; then echo "${FAKE_NODE_VERSION:-v20.11.1}"; exit 0; fi
s=$1
shift
exec /bin/sh "$s" "$@"
EOF
chmod 755 "$WORK/bin/perl" "$WORK/nodebin/node"

# mkplugin <dir> [launcher]: a plugin tree with this launcher (or the one given), a placeholder
# helper/main.pl (the fake perl runs it), scripts/native/ for stubs and the test-stage marker
# (.store-test-stage: STORE_TEST_MODE=1 counts only in a tree that holds it, as for the helper).
mkplugin() {
  mkdir -p "$1/scripts/native" "$1/helper" "$1/.claude-plugin"
  cp "${2:-$LAUNCHER}" "$1/scripts/$NAME-store"
  chmod 755 "$1/scripts/$NAME-store"
  echo '# placeholder' >"$1/helper/main.pl"
  echo 'shim-suite test stage' >"$1/.store-test-stage"
  printf '{"name":"%s","version":"9.9.9"}\n' "$NAME" >"$1/.claude-plugin/plugin.json"
}

# unmark <plugin>: take the test-stage marker out of a tree (STORE_TEST_MODE=1 then counts for nothing)
unmark() {
  mv "$1/.store-test-stage" "$WORK/unmarked-$$-${1##*/}"
}

# stub <plugin> <file> <body>: an executable sh stub helper in scripts/native/
stub() {
  printf '#!/bin/sh\n%s\n' "$3" >"$1/scripts/native/$2"
  chmod 755 "$1/scripts/native/$2"
}

# manifest <plugin> <line>...
manifest() {
  p=$1
  shift
  printf '%s\n' "# test manifest" "$@" >"$p/scripts/native/MANIFEST"
}

# runl <plugin> <stdin text> <env assignments...> -- <args...>: run the launcher under $SUT in
# $WORK with a clean environment; sets RC, OUT, ERR (files $WORK/out, $WORK/err)
runl() {
  rp=$1
  rin=$2
  shift 2
  set -- env -i PATH="$WORK/bin:$BASEPATH" HOME="$WORK/home" "$@"
  printf '%s' "$rin" >"$WORK/in"
  ( cd "$WORK" && "$@" ) <"$WORK/in" >"$WORK/out" 2>"$WORK/err"
  RC=$?
  OUT=$(cat "$WORK/out")
  ERR=$(cat "$WORK/err")
}
# shellcheck disable=SC2086
sut() { echo $SUT; }

P=$WORK/p
mkplugin "$P"
PREAL=$(cd "$P" && pwd -P)
stub "$P" ok.sh 'printf "stub %s\n" "$*"
printf "root=%s\n" "${STORE_PLUGIN_ROOT-}"'

# ---------------------------------------------------------------- targets
targets() {
  manifest "$P" '* exe ok.sh'
  n=0
  while IFS="$TAB" read -r u w6432 arch expect source; do
    case $u in '#'*|uname) continue ;; esac
    n=$((n + 1))
    [ "$u" = - ] && u=
    set --
    [ "$w6432" = - ] || set -- "$@" PROCESSOR_ARCHITEW6432="$w6432"
    [ "$arch" = - ] || set -- "$@" PROCESSOR_ARCHITECTURE="$arch"
    id=targets-$n
    if want "$id-forced"; then
      rm -f "$WORK/note"
      # shellcheck disable=SC2046
      runl "$P" '' STORE_TEST_MODE=1 STORE_TEST_UNAME="$u" STORE_HELPER=native STORE_RECORD_NOTE="$WORK/note" "$@" $(sut) "$P/scripts/$NAME-store" ident
      case $expect in
        *-*64)
          note=$(cat "$WORK/note" 2>/dev/null)
          if [ "$RC" = 0 ] && [ "$OUT" = "stub ident
root=$PREAL" ] && [ "$note" = "helper=native target=$expect" ]; then ok "$id-forced ($u -> $expect)"
          else nok "$id-forced ($u)" "rc $RC out [$OUT] note [$note], want $expect"; fi ;;
        *)
          if [ "$RC" = 3 ] && [ "$OUT" = "REFUSED: helper-native $expect" ]; then ok "$id-forced ($u -> $expect)"
          else nok "$id-forced ($u)" "rc $RC out [$OUT], want REFUSED: helper-native $expect"; fi ;;
      esac
    fi
    if want "$id-routed"; then
      routed=$expect
      case $expect in windows-*) routed=windows-not-routed ;; esac
      # shellcheck disable=SC2046
      runl "$P" '' STORE_TEST_MODE=1 STORE_TEST_UNAME="$u" STORE_NATIVE_SUBS='hook ident' "$@" $(sut) "$P/scripts/$NAME-store" ident --sid x
      case $routed in
        *-*64) want_out="stub ident --sid x
root=$PREAL" ;;
        *) want_out="perl $P/helper/main.pl ident --sid x fallback=$routed" ;;
      esac
      if [ "$RC" = 0 ] && [ "$OUT" = "$want_out" ]; then ok "$id-routed ($u -> $routed)"
      else nok "$id-routed ($u)" "rc $RC out [$OUT], want [$want_out]"; fi
    fi
  done <"$HERE/targets.tsv"
  [ "$n" -ge 20 ] || nok targets-count "only $n rows in targets.tsv, want 20 or more"
  # The seam needs STORE_TEST_MODE=1: without it the real uname decides (this machine's target).
  # Outside test mode only the generated routing table routes, so a copy of the launcher with
  # `ident` in its table stands in for a release that routes it.
  if want targets-seam-ignored; then
    R=$WORK/routed
    mkplugin "$R"
    sed "s/^store_native=''\$/store_native='ident'/" "$LAUNCHER" >"$R/scripts/$NAME-store"
    stub "$R" ok.sh 'printf "stub %s\n" "$*"'
    manifest "$R" '* exe ok.sh'
    case $(uname -srm) in
      Darwin\ 2[2-9]*\ arm64|Darwin\ 2[2-9]*\ x86_64|Darwin\ [3-9][0-9]*|Linux\ *\ x86_64|Linux\ *\ aarch64)
        # shellcheck disable=SC2046
        runl "$R" '' STORE_TEST_UNAME='FreeBSD 14.1-RELEASE amd64' $(sut) "$R/scripts/$NAME-store" ident
        if ! grep -q "^store_native='ident'\$" "$R/scripts/$NAME-store"; then nok targets-seam-ignored "no routing table line in the launcher"
        elif [ "$RC" = 0 ] && [ "$OUT" = 'stub ident' ]; then ok "targets-seam-ignored (the real platform routed natively)"
        else nok targets-seam-ignored "rc $RC out [$OUT]: the seam was honoured without test mode"; fi ;;
      *) skip targets-seam-ignored "this machine is not a native target" ;;
    esac
  fi
  # Routing to Perl happens before any platform check: no uname for a call the table does not route.
  if want targets-no-check-unrouted; then
    # shellcheck disable=SC2046
    runl "$P" '' STORE_TEST_MODE=1 STORE_TEST_UNAME='FreeBSD 14 amd64' STORE_NATIVE_SUBS=ident $(sut) "$P/scripts/$NAME-store" status
    if [ "$OUT" = "perl $P/helper/main.pl status fallback=" ]; then ok targets-no-check-unrouted
    else nok targets-no-check-unrouted "out [$OUT]"; fi
  fi
  # hook SessionStart checks whenever anything routes, and passes the reason to Perl.
  if want targets-sessionstart-check; then
    # shellcheck disable=SC2046
    runl "$P" '{"session_id":"s"}' STORE_TEST_MODE=1 STORE_TEST_UNAME='FreeBSD 14 amd64' STORE_NATIVE_SUBS=ident $(sut) "$P/scripts/$NAME-store" hook SessionStart
    if [ "$OUT" = "perl $P/helper/main.pl hook SessionStart fallback=platform
stdin={\"session_id\":\"s\"}" ]; then ok targets-sessionstart-check
    else nok targets-sessionstart-check "out [$OUT]"; fi
  fi
  # `sub+--flag` routes only with that flag (measure --compact until slice D).
  if want targets-flag-route; then
    # shellcheck disable=SC2046
    runl "$P" '' STORE_TEST_MODE=1 STORE_TEST_UNAME='Darwin 23.6.0 arm64' STORE_NATIVE_SUBS='measure+--compact' $(sut) "$P/scripts/$NAME-store" measure --sid x --compact
    o1=$OUT
    # shellcheck disable=SC2046
    runl "$P" '' STORE_TEST_MODE=1 STORE_TEST_UNAME='Darwin 23.6.0 arm64' STORE_NATIVE_SUBS='measure+--compact' $(sut) "$P/scripts/$NAME-store" measure h.md
    if [ "$o1" = "stub measure --sid x --compact
root=$PREAL" ] && [ "$OUT" = "perl $P/helper/main.pl measure h.md fallback=" ]; then ok targets-flag-route
    else nok targets-flag-route "with flag [$o1] without [$OUT]"; fi
  fi
}

# ---------------------------------------------------------------- manifest
manifests() {
  M=$WORK/m
  mkplugin "$M"
  MREAL=$(cd "$M" && pwd -P)
  stub "$M" ok.sh 'printf "stub %s\n" "$*"'
  printf 'printf "script %%s\\n" "$*"\n' >"$M/scripts/native/bundle.sh"
  U='Darwin 23.6.0 arm64'
  # name | manifest line | env | want out | want rc
  check() {
    id=$1 line=$2 extra=$3 wout=$4 wrc=$5
    want "$id" || return 0
    manifest "$M" "$line"
    # shellcheck disable=SC2046,SC2086
    runl "$M" '' STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_HELPER=native $extra $(sut) "$M/scripts/$NAME-store" ident
    if [ "$RC" = "$wrc" ] && [ "$OUT" = "$wout" ]; then ok "$id"
    else nok "$id" "rc $RC out [$OUT] err [$ERR], want rc $wrc out [$wout]"; fi
  }
  check manifest-exe 'darwin-arm64 exe ok.sh' '' 'stub ident' 0
  check manifest-exe-star '* exe ok.sh' '' 'stub ident' 0
  check manifest-first-line-wins "$(printf 'darwin-arm64 exe ok.sh\n* exe missing.sh')" '' 'stub ident' 0
  check manifest-other-target 'linux-amd64 exe ok.sh' '' 'REFUSED: helper-native no-binary' 3
  check manifest-interp '* interp node 20.0.0 bundle.sh' "PATH=$WORK/nodebin:$WORK/bin:$BASEPATH" 'script ident' 0
  check manifest-interp-equal '* interp node 20.11.1 bundle.sh' "PATH=$WORK/nodebin:$WORK/bin:$BASEPATH" 'script ident' 0
  check manifest-interp-suffix '* interp node 20.11 bundle.sh' "PATH=$WORK/nodebin:$WORK/bin:$BASEPATH FAKE_NODE_VERSION=v20.11.1-nightly2026" 'script ident' 0
  check manifest-no-runtime-missing '* interp node 20.0.0 bundle.sh' '' 'REFUSED: helper-native no-runtime' 3
  check manifest-no-runtime-old '* interp node 20.0.0 bundle.sh' "PATH=$WORK/nodebin:$WORK/bin:$BASEPATH FAKE_NODE_VERSION=v18.19.0" 'REFUSED: helper-native no-runtime' 3
  check manifest-no-runtime-minor '* interp node 20.12.0 bundle.sh' "PATH=$WORK/nodebin:$WORK/bin:$BASEPATH" 'REFUSED: helper-native no-runtime' 3
  check manifest-no-binary-file '* exe missing.sh' '' 'REFUSED: helper-native no-binary' 3
  check manifest-no-binary-script '* interp node 20.0.0 missing.js' "PATH=$WORK/nodebin:$WORK/bin:$BASEPATH" 'REFUSED: helper-native no-binary' 3
  check manifest-no-binary-escape '* exe ../scripts/native/ok.sh' '' 'REFUSED: helper-native no-binary' 3
  check manifest-no-binary-absolute "* exe $M/scripts/native/ok.sh" '' 'REFUSED: helper-native no-binary' 3
  check manifest-no-binary-kind '* jar ok.sh' '' 'REFUSED: helper-native no-binary' 3
  if want manifest-no-manifest; then
    rm -f "$M/scripts/native/MANIFEST"
    # shellcheck disable=SC2046
    runl "$M" '' STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_HELPER=native $(sut) "$M/scripts/$NAME-store" ident
    if [ "$RC" = 3 ] && [ "$OUT" = 'REFUSED: helper-native no-binary' ]; then ok manifest-no-manifest
    else nok manifest-no-manifest "rc $RC out [$OUT]"; fi
  fi
  if want manifest-not-executable; then
    # no `#!` line: under Git Bash's noacl mounts a file that starts with `#!` reads as executable
    # whatever chmod says, so the plain text keeps this test meaningful there too
    printf 'echo no\n' >"$M/scripts/native/plain.sh"
    chmod 644 "$M/scripts/native/plain.sh"
    manifest "$M" '* exe plain.sh'
    # shellcheck disable=SC2046
    runl "$M" '' STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_HELPER=native $(sut) "$M/scripts/$NAME-store" ident
    if [ "$RC" = 3 ] && [ "$OUT" = 'REFUSED: helper-native not-executable' ]; then ok manifest-not-executable
    else nok manifest-not-executable "rc $RC out [$OUT]"; fi
  fi
  # A routed call that cannot run natively goes to Perl with the reason.
  if want manifest-fallback-reason; then
    manifest "$M" '* interp node 20.0.0 bundle.sh'
    # shellcheck disable=SC2046
    runl "$M" '' STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_NATIVE_SUBS=ident $(sut) "$M/scripts/$NAME-store" ident
    if [ "$OUT" = "perl $M/helper/main.pl ident fallback=no-runtime" ]; then ok manifest-fallback-reason
    else nok manifest-fallback-reason "out [$OUT]"; fi
  fi
  # Reading the manifest forks nothing: counting stubs for every external command the
  # launcher could use log each call; only the interp version query may appear.
  if want manifest-no-fork; then
    mkcount
    manifest "$M" "$(printf '# comment\nlinux-amd64 exe nope\ndarwin-arm64 exe ok.sh')"
    : >"$WORK/count.log"
    # shellcheck disable=SC2046
    runl "$M" '' PATH="$WORK/count:$WORK/bin:$BASEPATH" COUNT_LOG="$WORK/count.log" STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_HELPER=native $(sut) "$M/scripts/$NAME-store" ident
    exe_log=$(cat "$WORK/count.log")
    manifest "$M" '* interp node 20.0.0 bundle.sh'
    : >"$WORK/count.log"
    # shellcheck disable=SC2046
    runl "$M" '' PATH="$WORK/count:$WORK/nodebin:$WORK/bin:$BASEPATH" COUNT_LOG="$WORK/count.log" STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_HELPER=native $(sut) "$M/scripts/$NAME-store" ident
    int_log=$(cat "$WORK/count.log")
    # The interp run logs the version query and then the exec of the interpreter itself.
    if [ "$OUT" = 'script ident' ] && [ -z "$exe_log" ] && [ "$int_log" = "node --version
node $MREAL/scripts/native/bundle.sh ident" ]; then ok manifest-no-fork
    else nok manifest-no-fork "exe run logged [$exe_log]; interp run logged [$int_log] (want the version query and the exec only); out [$OUT]"; fi
  fi
}

# mkcount: counting stubs in $WORK/count for the commands a launcher might fork; each logs
# its name and arguments to $COUNT_LOG and runs the real command.
mkcount() {
  [ -f "$WORK/count/.made" ] && return 0
  for c in uname ls sed cat head tail tr date mkdir grep awk cut env sleep ps id readlink dirname basename expr node; do
    real=$(PATH=$WORK/nodebin:$BASEPATH command -v "$c" 2>/dev/null) || continue
    case $real in /*) ;; *) continue ;; esac
    printf '#!/bin/sh\nprintf "%%s\\n" "%s $*" >>"$COUNT_LOG"\nexec "%s" "$@"\n' "$c" "$real" >"$WORK/count/$c"
    chmod 755 "$WORK/count/$c"
  done
  if [ -n "$REALPERL" ]; then
    printf '#!/bin/sh\nprintf "%%s\\n" "perl $*" >>"$COUNT_LOG"\nexec "%s" "$@"\n' "$REALPERL" >"$WORK/count/perl"
    chmod 755 "$WORK/count/perl"
  fi
  : >"$WORK/count/.made"
}

# ---------------------------------------------------------------- crash cases
# newpg <cmd...>: exec cmd as the leader of a new process group (its pid is the group id). An
# asynchronous list starts with SIGINT ignored, which a shell can neither trap nor reset, so
# perl (when there is one) resets INT to the default first; INT cases skip without perl.
newpg() {
  if [ -n "$REALPERL" ]; then exec "$REALPERL" -e '$SIG{INT} = "DEFAULT"; setpgrp(0, 0); exec @ARGV or exit 127' "$@"; fi
  exec setsid "$@"
}
# pg_list: `<pid> <pgid>` per process, from `ps -A -o pid= -o pgid=`, or under Cygwin/MSYS
# (Git Bash), whose ps has no -o, from the PID and PGID columns of `ps -a` (a line may start
# with a status letter); fails when neither works
pg_list() {
  if pgl=$(ps -A -o pid= -o pgid= 2>/dev/null); then printf '%s\n' "$pgl"; return 0; fi
  pgl=$(ps -a 2>/dev/null) || return 1
  printf '%s\n' "$pgl" | awk '
    NR == 1 { for (i = 1; i <= NF; i++) { if ($i == "PID") p = i; if ($i == "PGID") g = i }; if (!p || !g) exit 1; next }
    { o = ($1 ~ /^[0-9]+$/) ? 0 : 1; print $(p + o), $(g + o) }'
}
# pg_count <pgid>: processes left in that group, or `?` when this machine's ps lists no groups
pg_count() {
  pgl=$(pg_list) || { echo '?'; return 0; }
  printf '%s\n' "$pgl" | awk -v g="$1" '$2 == g { n++ } END { print n + 0 }'
}
# group_left <id> <pgid>: sets left to pg_count, but an uncountable group (`?`) is reported as a
# skip of that part of the test and counts as 0, so the rest of the test still decides (no
# silent pass of the group check)
group_left() {
  left=$(pg_count "$2")
  if [ "$left" = '?' ]; then skip "$1 (group check)" "no ps here lists process groups"; left=0; fi
}
# alive <pid>: the process runs (a zombie, which busybox ash keeps until `wait`, does not count)
alive() {
  kill -0 "$1" 2>/dev/null || return 1
  if [ -r "/proc/$1/stat" ]; then
    case $(cat "/proc/$1/stat" 2>/dev/null) in *") Z "*) return 1 ;; esac
  fi
  return 0
}
# now_ms: the real clock in milliseconds, from $EPOCHREALTIME (bash 5, Git Bash's sh) or perl's
# Time::HiRes; empty when the shell has neither (dash or busybox without perl)
now_ms() {
  if [ -n "${EPOCHREALTIME-}" ]; then
    nm=$EPOCHREALTIME
    nf=${nm#*[.,]}000
    nf=${nf%"${nf#???}"}
    while [ "${nf#0}" != "$nf" ] && [ ${#nf} -gt 1 ]; do nf=${nf#0}; done
    echo $(( ${nm%%[.,]*} * 1000 + nf ))
  elif [ -n "$REALPERL" ]; then
    "$REALPERL" -MTime::HiRes=time -e 'printf "%d\n", time() * 1000'
  fi
}
# wait_gone <pid> <tenths>: wait until pid is gone (at most <tenths> rounds of 0.1 s); prints the
# tenths of a second it took, by the real clock when there is one: each round also forks, which
# under MSYS makes a round about 0.18 s, so the round count alone reads a 2 s wait as 1.1 s
wait_gone() {
  w0=$(now_ms)
  t=0
  while alive "$1" && [ "$t" -lt "$2" ]; do sleep 0.1; t=$((t + 1)); done
  w1=
  [ -z "$w0" ] || w1=$(now_ms)
  if [ -n "$w1" ]; then echo $(( (w1 - w0) / 100 )); else echo "$t"; fi
}

crash() {
  C=$WORK/c
  mkplugin "$C"
  CR=$(cd "$C" && pwd -P)
  U='Darwin 23.6.0 arm64'
  manifest "$C" '* exe stub.sh'
  E="STORE_TEST_MODE=1 STORE_TEST_UNAME=$U"
  # helper <stub body> <native actions>: what the next case runs: the sh stub with that body,
  # or (--native) the real binary, which STORE_TEST_NATIVE_DO="$NDO" tells to do the same
  NDO=
  if [ -n "$NATIVE" ]; then
    cp "$NATIVE" "$C/scripts/native/store"
    chmod 755 "$C/scripts/native/store"
  fi
  helper() {
    if [ -n "$NATIVE" ]; then
      manifest "$C" '* exe store'
      NDO=$2
    else
      manifest "$C" '* exe stub.sh'
      stub "$C" stub.sh "$1"
    fi
  }
  # hookcase <id> <event> <stub body> <want stdout> <native actions>: hook mode via the routing table
  hookcase() {
    want "$1" || return 0
    helper "$3" "$5"
    # shellcheck disable=SC2046
    runl "$C" '{"session_id":"11111111-2222-4333-8444-555555555555"}' STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_TEST_NATIVE_DO="$NDO" STORE_NATIVE_SUBS=hook $(sut) "$C/scripts/$NAME-store" hook "$2"
    if [ "$RC" = 0 ] && [ -z "$ERR" ] && [ "$OUT" = "$4" ]; then ok "$1"
    else nok "$1" "rc $RC stdout [$OUT] stderr [$ERR], want rc 0, stdout [$4], no stderr"; fi
  }
  hookcase crash-hook-exit2 Stop 'printf "out-before\n"; echo boom >&2; exit 2' 'out-before' 'print=out-before,stderr=boom,exit=2'
  hookcase crash-hook-exit1 Stop 'printf "{\"x\":1}\n"; exit 1' '{"x":1}' 'print={"x":1},exit=1'
  hookcase crash-hook-sigpipe Stop 'printf "x\n"; kill -PIPE $$; sleep 1' 'x' 'print=x,signal=PIPE,sleep=1'
  hookcase crash-hook-term-self Stop 'printf "x\n"; kill -TERM $$; sleep 1' 'x' 'print=x,signal=TERM,sleep=1'
  hookcase crash-hook-kill-self Stop 'printf "x\n"; kill -KILL $$' 'x' 'print=x,signal=KILL'
  hookcase crash-hook-stdin SessionStart 'printf "got %s\n" "$(cat)"' 'got {"session_id":"11111111-2222-4333-8444-555555555555"}' 'stdin=got '
  hookcase crash-hook-stderr-only PreCompact 'echo "only stderr" >&2' '' 'stderr=only stderr'
  # The watchdog: StopFailure's timeout is 2 s, so TERM at 1.7 s; the launcher is done by 2.5 s.
  if want crash-hook-watchdog; then
    helper 'printf "started\n"; exec sleep 30' 'print=started,sleep=30'
    printf '{}' >"$WORK/in"
    ( cd "$WORK" && newpg env -i PATH="$WORK/bin:$BASEPATH" HOME="$WORK/home" STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_TEST_NATIVE_DO="$NDO" STORE_NATIVE_SUBS=hook $SUT "$C/scripts/$NAME-store" hook StopFailure ) <"$WORK/in" >"$WORK/out" 2>"$WORK/err" &
    pid=$!
    t=$(wait_gone "$pid" 60)
    wait "$pid"
    rc=$?
    sleep 0.3
    group_left crash-hook-watchdog "$pid"
    if [ "$rc" = 0 ] && [ "$t" -ge 14 ] && [ "$t" -le 26 ] && [ "$left" = 0 ] && [ "$(cat "$WORK/out")" = started ] && [ ! -s "$WORK/err" ]; then
      ok "crash-hook-watchdog (exit after ${t}/10 s)"
    else nok crash-hook-watchdog "rc $rc after ${t}/10 s (want 1.4-2.6 s), $left processes left, out [$(cat "$WORK/out")] err [$(cat "$WORK/err")]"; fi
  fi
  # TERM to the launcher: the child gets TERM, the launcher exits 0, nothing is left in its group.
  for sig in TERM INT HUP; do
    id=crash-hook-$(echo "$sig" | tr 'A-Z' 'a-z')-to-launcher
    want "$id" || continue
    if [ "$sig" = INT ] && [ -z "$REALPERL" ]; then skip "$id" "no perl to start it with SIGINT not ignored"; continue; fi
    helper 'printf "started\n"; exec sleep 30' 'print=started,sleep=30'
    ( cd "$WORK" && newpg env -i PATH="$WORK/bin:$BASEPATH" HOME="$WORK/home" STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_TEST_NATIVE_DO="$NDO" STORE_NATIVE_SUBS=hook $SUT "$C/scripts/$NAME-store" hook Stop ) <"$WORK/in" >"$WORK/out" 2>"$WORK/err" &
    pid=$!
    sleep 0.6
    kill -"$sig" "$pid" 2>/dev/null
    t=$(wait_gone "$pid" 40)
    wait "$pid"
    rc=$?
    sleep 0.3
    group_left "$id" "$pid"
    if [ "$rc" = 0 ] && [ "$t" -le 15 ] && [ "$left" = 0 ] && [ ! -s "$WORK/err" ]; then ok "$id"
    else nok "$id" "rc $rc after ${t}/10 s, $left processes left in its group, err [$(cat "$WORK/err")]"; fi
  done
  # KILL to the launcher: its watchdog still ends the child at the deadline (StopFailure: 1.7 s).
  if want crash-hook-kill-launcher; then
    helper 'exec sleep 30' 'sleep=30'
    ( cd "$WORK" && newpg env -i PATH="$WORK/bin:$BASEPATH" HOME="$WORK/home" STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_TEST_NATIVE_DO="$NDO" STORE_NATIVE_SUBS=hook $SUT "$C/scripts/$NAME-store" hook StopFailure ) <"$WORK/in" >"$WORK/out" 2>"$WORK/err" &
    pid=$!
    sleep 0.5
    kill -KILL "$pid" 2>/dev/null
    wait "$pid" 2>/dev/null
    sleep 2.2
    left=$(pg_count "$pid")
    if [ "$left" = '?' ]; then skip crash-hook-kill-launcher "no ps here lists process groups (the group is its only check)"
    elif [ "$left" = 0 ]; then ok crash-hook-kill-launcher
    else nok crash-hook-kill-launcher "$left processes left in its group 2.7 s after KILL (want the watchdog to end them)"; fi
  fi
  # Writing to a closed stdout, and to a pipe whose reader has gone.
  if want crash-hook-closed-stdout; then
    helper 'printf "x\n"; echo "after write $?" >&2; exit 0' 'print=x,stderr=after write,exit=0'
    ( cd "$WORK" && env -i PATH="$WORK/bin:$BASEPATH" HOME="$WORK/home" STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_TEST_NATIVE_DO="$NDO" STORE_NATIVE_SUBS=hook $SUT "$C/scripts/$NAME-store" hook Stop ) <"$WORK/in" >&- 2>"$WORK/err"
    rc=$?
    if [ "$rc" = 0 ] && [ ! -s "$WORK/err" ]; then ok crash-hook-closed-stdout
    else nok crash-hook-closed-stdout "rc $rc err [$(cat "$WORK/err")]"; fi
  fi
  if want crash-hook-broken-pipe; then
    helper 'i=0; while [ $i -lt 20000 ]; do echo "line $i of the hook output"; i=$((i + 1)); done; exit 0' 'flood=20000'
    ( ( cd "$WORK" && env -i PATH="$WORK/bin:$BASEPATH" HOME="$WORK/home" STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_TEST_NATIVE_DO="$NDO" STORE_NATIVE_SUBS=hook $SUT "$C/scripts/$NAME-store" hook Stop ) <"$WORK/in" 2>"$WORK/err"; echo $? >"$WORK/rc" ) | head -n 1 >/dev/null
    rc=$(cat "$WORK/rc")
    if [ "$rc" = 0 ] && [ ! -s "$WORK/err" ]; then ok crash-hook-broken-pipe
    else nok crash-hook-broken-pipe "rc $rc err [$(cat "$WORK/err")]"; fi
  fi
  # A start that fails (126: the interpreter is a folder; 127: no such interpreter) reruns the
  # hook in Perl with exec-failed, on the same stdin.
  for code in 126 127; do
    id=crash-hook-exec-$code
    want "$id" || continue
    manifest "$C" '* exe stub.sh'
    if [ "$code" = 126 ]; then printf '#!%s\nexit 0\n' "$WORK" >"$C/scripts/native/stub.sh"
    else printf '#!/no/such/interpreter\nexit 0\n' >"$C/scripts/native/stub.sh"; fi
    chmod 755 "$C/scripts/native/stub.sh"
    # shellcheck disable=SC2046
    runl "$C" '{"session_id":"s1"}' STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_NATIVE_SUBS=hook $(sut) "$C/scripts/$NAME-store" hook Stop
    wo="perl $C/helper/main.pl hook Stop fallback=exec-failed
stdin={\"session_id\":\"s1\"}"
    if [ "$RC" = 0 ] && [ -z "$ERR" ] && [ "$OUT" = "$wo" ]; then ok "$id"
    else nok "$id" "rc $RC out [$OUT] err [$ERR], want [$wo]"; fi
  done
  # No perl at all after a failed start: the helper-missing row, exit 0 (only where there is no
  # /usr/bin/perl to find).
  if want crash-hook-exec-no-perl; then
    if [ -x /usr/bin/perl ]; then skip crash-hook-exec-no-perl "/usr/bin/perl exists here"
    else
      manifest "$C" '* exe stub.sh'
      printf '#!/no/such/interpreter\n' >"$C/scripts/native/stub.sh"
      chmod 755 "$C/scripts/native/stub.sh"
      rm -rf "$WORK/home/.claude"
      # shellcheck disable=SC2046
      runl "$C" '{"session_id":"11111111-2222-4333-8444-555555555555"}' PATH="$BASEPATH" STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_NATIVE_SUBS=hook $(sut) "$C/scripts/$NAME-store" hook Stop
      row=$(cat "$WORK/home/.claude/handoffs/.watch/11111111-2222-4333-8444-555555555555.classic.jsonl" 2>/dev/null)
      case $RC/$ERR/$OUT/$row in
        0///*'"ev":"helper_runtime_missing"'*'"event":"Stop"'*) ok crash-hook-exec-no-perl ;;
        *) nok crash-hook-exec-no-perl "rc $RC err [$ERR] out [$OUT] row [$row]" ;;
      esac
    fi
  fi
  # Non-hook calls: the exit code, stdout and stderr pass through unchanged.
  for code in 0 1 3 10 11 12 13 64 70 73; do
    id=crash-cmd-exit-$code
    want "$id" || continue
    helper "printf 'out %s\n' \"\$*\"; echo 'err line' >&2; exit $code" "print=out status --sid s,stderr=err line,exit=$code"
    # shellcheck disable=SC2046
    runl "$C" '' STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_TEST_NATIVE_DO="$NDO" STORE_NATIVE_SUBS=status $(sut) "$C/scripts/$NAME-store" status --sid s
    if [ "$RC" = "$code" ] && [ "$OUT" = 'out status --sid s' ] && [ "$ERR" = 'err line' ]; then ok "$id"
    else nok "$id" "rc $RC out [$OUT] err [$ERR]"; fi
  done
  # A signal to a non-hook call while its helper waits on a slow child (util::run): the stub
  # stands in for the helper's rule (TERM, HUP or INT: stop the child's group, exit 143); the
  # launcher has exec'd it, so the signal reaches it directly. Nothing is left in the group.
  # --native: util::run's child runs in a group of its own (the binary's proc::run), so it is
  # found by the id it writes (the seam's `pid=`), the signal waits for that id (so the helper
  # is waiting on the child, not still starting it), and the child must be gone too.
  for sig in TERM HUP INT; do
    id=crash-cmd-$(echo "$sig" | tr 'A-Z' 'a-z')-in-slow-child
    want "$id" || continue
    if [ "$sig" = INT ] && [ -z "$REALPERL" ]; then skip "$id" "no perl to start it with SIGINT not ignored"; continue; fi
    cpidf=$WORK/child-$sig.pid
    helper 'sleep 30 & c=$!
trap "kill -TERM $c 2>/dev/null; wait $c; exit 143" TERM HUP INT
echo ready
wait $c' "print=ready,child=30;pid=$cpidf"
    ( cd "$WORK" && newpg env -i PATH="$WORK/bin:$BASEPATH" HOME="$WORK/home" STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_TEST_NATIVE_DO="$NDO" STORE_NATIVE_SUBS=checkpoint $SUT "$C/scripts/$NAME-store" checkpoint --sid s ) </dev/null >"$WORK/out" 2>"$WORK/err" &
    pid=$!
    if [ -n "$NATIVE" ]; then
      n=0
      while [ ! -s "$cpidf" ] && [ "$n" -lt 30 ]; do sleep 0.1; n=$((n + 1)); done
    else
      sleep 0.6
    fi
    kill -"$sig" "$pid" 2>/dev/null
    t=$(wait_gone "$pid" 40)
    wait "$pid"
    rc=$?
    sleep 0.2
    group_left "$id" "$pid"
    cnote=
    if [ -n "$NATIVE" ]; then
      cpid=$(cat "$cpidf" 2>/dev/null)
      if [ -z "$cpid" ]; then cnote=", util::run's child wrote no id"
      elif [ "$(wait_gone "$cpid" 20)" -ge 20 ]; then
        left=$((left + 1)) cnote=", util::run's child $cpid still runs (ended now)"
        kill -KILL "$cpid" 2>/dev/null
      fi
    fi
    if [ "$rc" = 143 ] && [ "$left" = 0 ] && [ -z "$cnote" ] && [ "$(cat "$WORK/out")" = ready ]; then ok "$id"
    else nok "$id" "rc $rc after ${t}/10 s, $left left$cnote, out [$(cat "$WORK/out")]"; fi
  done
  # `wait`: 130 on INT, 143 on TERM (skills/wait.pm), passed through.
  for pair in INT:130 TERM:143; do
    sig=${pair%:*} code=${pair#*:}
    id=crash-cmd-wait-$(echo "$sig" | tr 'A-Z' 'a-z')
    want "$id" || continue
    if [ "$sig" = INT ] && [ -z "$REALPERL" ]; then skip "$id" "no perl to start it with SIGINT not ignored"; continue; fi
    helper 'trap "exit 130" INT
trap "exit 143" TERM
echo waiting
sleep 30 & wait $!' 'print=waiting,sleep=30'
    ( cd "$WORK" && newpg env -i PATH="$WORK/bin:$BASEPATH" HOME="$WORK/home" STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_TEST_NATIVE_DO="$NDO" STORE_NATIVE_SUBS=wait $SUT "$C/scripts/$NAME-store" wait --max 30 ) </dev/null >"$WORK/out" 2>"$WORK/err" &
    pid=$!
    sleep 0.6
    kill -"$sig" "$pid" 2>/dev/null
    wait "$pid"
    rc=$?
    # the stub's own sleep is left to the caller here, as with the helper's: stop it
    sleep 0.2
    pkill_group "$pid"
    if [ "$rc" = "$code" ]; then ok "$id"
    else nok "$id" "rc $rc, want $code"; fi
  done
  # --native only: the binary's own failure paths (a panic, a fatal error's abort)
  # and its `__test` surface, through the launcher.
  [ -n "$NATIVE" ] || return 0
  hookcase crash-native-hook-panic Stop '' 'x' 'print=x,stderr=e,panic'
  hookcase crash-native-hook-abort Stop '' 'x' 'print=x,abort'
  hookcase crash-native-hook-not-ported SessionStart '' '' ''
  if want crash-native-cmd-panic; then
    helper '' 'print=out,panic'
    # shellcheck disable=SC2046
    runl "$C" '' STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_TEST_NATIVE_DO="$NDO" STORE_NATIVE_SUBS=status $(sut) "$C/scripts/$NAME-store" status --sid s
    case $RC/$OUT/$ERR in
      "70/out/status: internal error: planted panic (STORE_TEST_NATIVE_DO) at "*) ok crash-native-cmd-panic ;;
      *) nok crash-native-cmd-panic "rc $RC out [$OUT] err [$ERR], want 70, out, one internal error line" ;;
    esac
  fi
  if want crash-native-cmd-not-ported; then
    helper '' ''
    # shellcheck disable=SC2046
    runl "$C" '' STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_NATIVE_SUBS=status $(sut) "$C/scripts/$NAME-store" status --sid s
    if [ "$RC" = 70 ] && [ -z "$OUT" ] && [ "$ERR" = 'status: not yet ported' ]; then ok crash-native-cmd-not-ported
    else nok crash-native-cmd-not-ported "rc $RC out [$OUT] err [$ERR], want 70 and \`status: not yet ported\`"; fi
  fi
  if want crash-native-ping; then
    helper '' ''
    # shellcheck disable=SC2046
    runl "$C" '' STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_HELPER=native $(sut) "$C/scripts/$NAME-store" __test ping
    if [ "$RC" = 0 ] && [ "$OUT" = ok ] && [ -z "$ERR" ]; then ok crash-native-ping
    else nok crash-native-ping "rc $RC out [$OUT] err [$ERR], want 0 and ok"; fi
  fi
}
# pkill_group <pgid>: TERM whatever is left in that group
pkill_group() {
  for p in $(pg_list | awk -v g="$1" '$2 == g { print $1 }'); do kill -TERM "$p" 2>/dev/null; done
}

# ---------------------------------------------------------------- forks
forks() {
  mkcount
  V1=$WORK/v1
  V2=$WORK/v2
  for d in "$V1" "$V2"; do
    mkdir -p "$d/scripts" "$d/.claude-plugin"
    ln -s "$REPO/plugin/helper" "$d/helper"
    echo 'shim-suite test stage' >"$d/.store-test-stage"
    cp "$REPO/plugin/.claude-plugin/plugin.json" "$d/.claude-plugin/plugin.json"
  done
  sed "s/{{plugin}}/$NAME/g" "$HERE/v1-launcher.tmpl" >"$V1/scripts/$NAME-store"
  cp "$LAUNCHER" "$V2/scripts/$NAME-store"
  chmod 755 "$V1/scripts/$NAME-store" "$V2/scripts/$NAME-store"
  ln -s "$V1/scripts/$NAME-store" "$WORK/v1-link"
  ln -s "$V2/scripts/$NAME-store" "$WORK/v2-link"
  # link-usage reads the shim through a link only when ln -s made one: Git Bash's ln -s copies the
  # file unless MSYS has winsymlinks set (measured on Windows: 0 external commands on both sides, where the
  # Mac counts 3 and 4), and a copy passes without the link read
  links=yes
  [ -h "$WORK/v1-link" ] && [ -h "$WORK/v2-link" ] || links=no
  # case | stdin | args
  for spec in 'usage||nosuch' 'hook|{}|hook Stop' 'link-usage||nosuch'; do
    cid=${spec%%|*}
    rest=${spec#*|}
    sin=${rest%%|*}
    args=${rest#*|}
    id=forks-$cid
    want "$id" || continue
    if [ "$cid" = link-usage ] && [ "$links" = no ]; then
      skip "$id" "ln -s made no symbolic link here (a copy, as Git Bash's ln does without winsymlinks), so the shim's link read would not run"
      continue
    fi
    for v in 1 2; do
      if [ "$cid" = link-usage ]; then L=$WORK/v$v-link; else L=$WORK/v$v/scripts/$NAME-store; fi
      : >"$WORK/count.log"
      # shellcheck disable=SC2046,SC2086
      runl "$WORK/v$v" "$sin" PATH="$WORK/count:$BASEPATH" COUNT_LOG="$WORK/count.log" HOME="$WORK/home" $(sut) "$L" $args
      # sorted: the two sides of a pipeline log in either order
      # (pids: ps -p N, and the "<pid>:<parent>" pair a hook's perl is given)
      sed -e "s#$WORK/v$v#ROOT#g" -e 's/-p [0-9][0-9]*/-p N/g' -e 's/ [0-9][0-9]*:[0-9][0-9]* / N:N /g' "$WORK/count.log" | sort >"$WORK/forks-$v.log"
      eval "rc$v=\$RC; out$v=\$OUT"
    done
    # last check of the forks tests: no fork v1 does not make (v2 may make fewer: its link read needs no sed);
    # comm -13 prints the lines (each command, counted) only v2's sorted log holds
    extra=$(comm -13 "$WORK/forks-1.log" "$WORK/forks-2.log")
    if [ -z "$extra" ] && [ "$rc1" = "$rc2" ] && [ "$out1" = "$out2" ] && ! grep -q '^uname' "$WORK/forks-2.log"; then
      ok "$id ($(wc -l <"$WORK/forks-2.log" | tr -d ' ') external commands, none that v1 does not run; v1 $(wc -l <"$WORK/forks-1.log" | tr -d ' '))"
    else
      nok "$id" "v1 rc $rc1 [$(tr '\n' ';' <"$WORK/forks-1.log")] v2 rc $rc2 [$(tr '\n' ';' <"$WORK/forks-2.log")]"
    fi
  done
}

# ---------------------------------------------------------------- record mode
# recdir DIR: a record folder as tests/helper/run.pl --record makes it (the recorder takes only a
# folder that already carries .store-record-dir)
recdir() {
  mkdir -p "$1" && : >"$1/.store-record-dir"
}
TB_IDS='record-hook-perl record-hook-native record-same-output record-unwritable-dir record-env-no-test-mode record-env-no-test-stage record-env-relative record-env-work-tree record-note-confined'
records() {
  # The shipped launcher carries no recorder: STORE_RECORD_DIR and the switch file do nothing.
  id=record-shipped-none
  if want "$id"; then
    words=$(grep -c -e STORE_RECORD_DIR -e record-calls -e 'perl -x' -e STORE_RECORDER "$LAUNCHER")
    R=$WORK/rec-shipped
    mkdir -p "$WORK/sh-home/.claude/handoffs/.watch"
    : >"$WORK/sh-home/.claude/handoffs/.watch/record-calls"
    runl "$WORK" '{"session_id":"11111111-2222-4333-8444-555555555555"}' PATH="$WORK/bin:$BASEPATH" HOME="$WORK/sh-home" STORE_TEST_MODE=1 STORE_RECORD_DIR="$R" $SUT "$LAUNCHER" hook Stop
    if [ "$words" = 0 ] && [ ! -e "$R" ] && [ ! -e "$WORK/sh-home/.cache" ] && [ "$RC" = 0 ]; then ok "$id"
    else nok "$id" "recorder lines in the launcher: $words; STORE_RECORD_DIR made: $([ -e "$R" ] && echo yes || echo no); .cache made: $([ -e "$WORK/sh-home/.cache" ] && echo yes || echo no); rc $RC"; fi
  fi
  # A test build (only its launcher carries the recorder).
  # A Python 3: python3, else python (Windows installs often have only that), else the Windows
  # launcher `py -3`; tools/build needs 3.9 or later, which it checks itself.
  PY=
  for py in python3 python 'py -3'; do
    # shellcheck disable=SC2086
    if command -v ${py%% *} >/dev/null 2>&1 && $py -c 'import sys; sys.exit(sys.version_info[0] != 3)' >/dev/null 2>&1; then PY=$py; break; fi
  done
  if [ -z "$TLAUNCHER" ] && [ -n "$PY" ] && [ -f "$REPO/tools/build" ]; then
    # shellcheck disable=SC2086
    if $PY -B "$REPO/tools/build" --test-build --out "$WORK/tb" >"$WORK/tb.log" 2>&1; then
      TLAUNCHER=$WORK/tb/plugin/scripts/$NAME-store
      # the test build is a test stage too: without the marker the launcher, the recorder and the
      # helper ignore STORE_TEST_MODE=1 (a --test-launcher FILE's tree is its stager's to mark)
      echo 'shim-suite test stage' >"$WORK/tb/plugin/.store-test-stage"
    fi
  fi
  why=
  if [ -z "$TLAUNCHER" ] || [ ! -f "$TLAUNCHER" ]; then why="no test build (${PY:-python3} tools/build --test-build, or --test-launcher FILE)"
  elif [ -z "$REALPERL" ]; then why="no perl here (the recorder is Perl)"; fi
  if [ -n "$why" ]; then
    for id in $TB_IDS; do want "$id" && skip "$id" "$why"; done
    return 0
  fi
  id=record-hook-perl
  if want "$id"; then
    R=$WORK/rec
    mkdir -p "$WORK/base/home"
    recdir "$R"
    runl "$WORK" '{"session_id":"11111111-2222-4333-8444-555555555555","hook_event_name":"Stop"}' PATH="$BASEPATH" HOME="$WORK/base/home" STORE_TEST_MODE=1 STORE_RECORD_DIR="$R" STORE_RECORD_BASE="$WORK/base" $SUT "$TLAUNCHER" hook Stop
    n=$(ls "$R/raw" 2>/dev/null | grep -c '\.json$')
    if [ "$RC" = 0 ] && [ -z "$ERR" ] && [ "$n" = 1 ]; then ok "$id"
    else nok "$id" "rc $RC stderr [$ERR] raw captures $n (want 1)"; fi
  fi
  id=record-hook-native
  if want "$id"; then
    R=$WORK/rec2
    recdir "$R"
    TP=$WORK/tp
    mkplugin "$TP" "$TLAUNCHER"
    TPREAL=$(cd "$TP" && pwd -P)
    stub "$TP" ok.sh 'printf "stub %s\n" "$*"
printf "root=%s\n" "${STORE_PLUGIN_ROOT-}"'
    manifest "$TP" '* exe ok.sh'
    runl "$TP" '{"session_id":"s"}' PATH="$BASEPATH" STORE_TEST_MODE=1 STORE_TEST_UNAME='Darwin 23.6.0 arm64' STORE_NATIVE_SUBS=hook STORE_RECORD_DIR="$R" $SUT "$TP/scripts/$NAME-store" hook Stop
    n=$(ls "$R/raw" 2>/dev/null | grep -c '\.json$')
    raw=$(cat "$R"/raw/*.json 2>/dev/null)
    case $raw in *'"helper":"helper=native target=darwin-arm64'*) h=1 ;; *) h= ;; esac
    if [ "$RC" = 0 ] && [ -z "$ERR" ] && [ "$n" = 1 ] && [ -n "$h" ] && [ "$OUT" = "stub hook Stop
root=$TPREAL" ]; then ok "$id"
    else nok "$id" "rc $RC stderr [$ERR] out [$OUT] raw captures $n, helper noted: ${h:-no}"; fi
  fi
  id=record-same-output
  if want "$id"; then
    runl "$WORK" '' PATH="$BASEPATH" HOME="$WORK/base/home" STORE_TEST_MODE=1 $SUT "$TLAUNCHER" status --sid 11111111-2222-4333-8444-555555555555 --bogus
    o1=$OUT e1=$ERR r1=$RC
    recdir "$WORK/rec3"
    runl "$WORK" '' PATH="$BASEPATH" HOME="$WORK/base/home" STORE_TEST_MODE=1 STORE_RECORD_DIR="$WORK/rec3" $SUT "$TLAUNCHER" status --sid 11111111-2222-4333-8444-555555555555 --bogus
    n=$(ls "$WORK/rec3/raw" 2>/dev/null | grep -c '\.json$')
    if [ "$RC" = "$r1" ] && [ "$OUT" = "$o1" ] && [ "$ERR" = "$e1" ] && [ "$n" = 1 ]; then ok "$id (exit $RC)"
    else nok "$id" "plain rc $r1 [$o1|$e1], recorded rc $RC [$OUT|$ERR], raw captures $n"; fi
  fi
  id=record-unwritable-dir
  if want "$id"; then
    : >"$WORK/notadir"
    runl "$WORK" '{}' PATH="$BASEPATH" HOME="$WORK/base/home" STORE_TEST_MODE=1 STORE_RECORD_DIR="$WORK/notadir/rec" $SUT "$TLAUNCHER" hook Stop
    if [ "$RC" = 0 ] && [ -z "$ERR" ]; then ok "$id (the call ran unrecorded)"
    else nok "$id" "rc $RC err [$ERR]"; fi
  fi
  # STORE_RECORD_DIR without test mode, relative, or inside a git work tree records nothing.
  # The folder is made and marked first (as run.pl --record does), so each case fails when its
  # gate is gone: the recorder makes no folder of its own any more (review of 3867ef7).
  id=record-env-no-test-mode
  if want "$id"; then
    recdir "$WORK/rec-nt"
    before=$(ls -A "$WORK/rec-nt")
    runl "$WORK" '{"session_id":"s"}' PATH="$BASEPATH" HOME="$WORK/base/home" STORE_RECORD_DIR="$WORK/rec-nt" $SUT "$TLAUNCHER" hook Stop
    n=$(ls "$WORK/rec-nt/raw" 2>/dev/null | grep -c '\.json$')
    if [ "$RC" = 0 ] && [ "$n" = 0 ] && [ "$(ls -A "$WORK/rec-nt")" = "$before" ]; then ok "$id"
    else nok "$id" "rc $RC; raw captures $n; the folder now holds [$(ls -A "$WORK/rec-nt" | tr '\n' ' ')]"; fi
  fi
  # 0.1.17: STORE_TEST_MODE=1 in a tree without the test-stage marker is no test mode either: a
  # copy of the test build's tree without .store-test-stage records nothing in a marked folder.
  id=record-env-no-test-stage
  if want "$id"; then
    TN=$WORK/tn
    mkplugin "$TN" "$TLAUNCHER"
    unmark "$TN"
    recdir "$WORK/rec-ns"
    before=$(ls -A "$WORK/rec-ns")
    runl "$WORK" '{"session_id":"s"}' PATH="$BASEPATH" HOME="$WORK/base/home" STORE_TEST_MODE=1 STORE_RECORD_DIR="$WORK/rec-ns" $SUT "$TN/scripts/$NAME-store" hook Stop
    n=$(ls "$WORK/rec-ns/raw" 2>/dev/null | grep -c '\.json$')
    r1=$RC e1=$ERR
    # the launcher's own STORE_RECORD_DIR line: one that took the folder would start the PATH's perl
    # as the recorder, whose own gate refuses the folder and runs the call as its own run of it
    # (STORE_RECORD_INNER=1), so only a main.pl that prints that variable shows it
    echo 'print "inner=", (defined $ENV{STORE_RECORD_INNER} ? $ENV{STORE_RECORD_INNER} : "unset"), "\n";' >"$TN/helper/main.pl"
    runl "$WORK" '' PATH="$BASEPATH" HOME="$WORK/base/home" STORE_TEST_MODE=1 STORE_RECORD_DIR="$WORK/rec-ns" $SUT "$TN/scripts/$NAME-store" ident --sid x
    if [ "$r1" = 0 ] && [ -z "$e1" ] && [ "$n" = 0 ] && [ "$(ls -A "$WORK/rec-ns")" = "$before" ] \
      && [ "$RC" = 0 ] && [ "$OUT" = inner=unset ]; then ok "$id"
    else nok "$id" "hook rc $r1 err [$e1]; raw captures $n; the folder now holds [$(ls -A "$WORK/rec-ns" | tr '\n' ' ')]; ident rc $RC [$OUT], want [inner=unset]"; fi
  fi
  id=record-env-relative
  if want "$id"; then
    recdir "$WORK/.rec-rel"
    before=$(ls -A "$WORK/.rec-rel")
    runl "$WORK" '{"session_id":"s"}' PATH="$BASEPATH" HOME="$WORK/base/home" STORE_TEST_MODE=1 STORE_RECORD_DIR=.rec-rel $SUT "$TLAUNCHER" hook Stop
    n=$(ls "$WORK/.rec-rel/raw" 2>/dev/null | grep -c '\.json$')
    if [ "$RC" = 0 ] && [ "$n" = 0 ] && [ "$(ls -A "$WORK/.rec-rel")" = "$before" ]; then ok "$id"
    else nok "$id" "rc $RC; raw captures $n in a relative record folder; it now holds [$(ls -A "$WORK/.rec-rel" | tr '\n' ' ')]"; fi
  fi
  id=record-env-work-tree
  if want "$id"; then
    mkdir -p "$WORK/gitwt/.git"
    recdir "$WORK/gitwt/rec"
    before=$(ls -A "$WORK/gitwt/rec")
    runl "$WORK" '{"session_id":"s"}' PATH="$BASEPATH" HOME="$WORK/base/home" STORE_TEST_MODE=1 STORE_RECORD_DIR="$WORK/gitwt/rec" $SUT "$TLAUNCHER" hook Stop
    n=$(ls "$WORK/gitwt/rec/raw" 2>/dev/null | grep -c '\.json$')
    if [ "$RC" = 0 ] && [ -z "$ERR" ] && [ "$n" = 0 ] && [ "$(ls -A "$WORK/gitwt/rec")" = "$before" ]; then ok "$id"
    else nok "$id" "rc $RC err [$ERR]; raw captures $n in a record folder inside a work tree; it now holds [$(ls -A "$WORK/gitwt/rec" | tr '\n' ' ')]"; fi
  fi
  # Review of b159c42: in a test build without test mode, STORE_RECORD_INNER=1 and a
  # STORE_RECORD_NOTE naming any file must not truncate it; only a new raw/.note-<pid>-<hex> is written.
  id=record-note-confined
  if want "$id"; then
    mkdir -p "$WORK/note/raw"
    printf 'precious\n' >"$WORK/note/victim.txt"
    printf 'precious\n' >"$WORK/note/raw/.note-1"
    bad=
    for target in "$WORK/note/victim.txt" "$WORK/note/raw/.note-1" "$WORK/note/raw/../victim.txt" "$WORK/note/raw/.note-x"; do
      runl "$WORK" '{"session_id":"s"}' PATH="$BASEPATH" HOME="$WORK/base/home" STORE_RECORD_INNER=1 STORE_RECORD_NOTE="$target" $SUT "$TLAUNCHER" hook Stop
      [ "$RC" = 0 ] || bad="$bad rc $RC for $target;"
    done
    [ "$(cat "$WORK/note/victim.txt")" = precious ] || bad="$bad victim.txt now [$(cat "$WORK/note/victim.txt")];"
    [ "$(cat "$WORK/note/raw/.note-1")" = precious ] || bad="$bad an existing note was overwritten;"
    [ ! -e "$WORK/note/raw/.note-x" ] || bad="$bad .note-x was written;"
    runl "$WORK" '{"session_id":"s"}' PATH="$BASEPATH" HOME="$WORK/base/home" STORE_RECORD_INNER=1 STORE_RECORD_NOTE="$WORK/note/raw/.note-2-0a1b2c3d4e5f6789" $SUT "$TLAUNCHER" hook Stop
    case $(cat "$WORK/note/raw/.note-2-0a1b2c3d4e5f6789" 2>/dev/null) in helper=perl*) ;; *) bad="$bad a new raw/.note-2-0a1b2c3d4e5f6789 was not written;" ;; esac
    if [ -z "$bad" ]; then ok "$id"
    else nok "$id" "$bad"; fi
  fi
}

# ---------------------------------------------------------------- test-mode switches
switches() {
  S=$WORK/s
  mkplugin "$S"
  stub "$S" ok.sh 'printf "stub %s\n" "$*"'
  manifest "$S" '* exe ok.sh'
  # STORE_HELPER=native without test mode is ignored: Perl runs (no refusal, no silent hook).
  if want switch-native-needs-test-mode; then
    # shellcheck disable=SC2046
    runl "$S" '' STORE_HELPER=native $(sut) "$S/scripts/$NAME-store" ident --sid x
    o1=$OUT r1=$RC
    # shellcheck disable=SC2046
    runl "$S" '{"session_id":"s"}' STORE_HELPER=native $(sut) "$S/scripts/$NAME-store" hook Stop
    if [ "$r1" = 0 ] && [ "$o1" = "perl $S/helper/main.pl ident --sid x fallback=" ] && [ "$OUT" = "perl $S/helper/main.pl hook Stop fallback=
stdin={\"session_id\":\"s\"}" ]; then ok switch-native-needs-test-mode
    else nok switch-native-needs-test-mode "ident rc $r1 [$o1]; hook [$OUT]"; fi
  fi
  # STORE_RECORD_NOTE without test mode writes nothing.
  if want switch-note-needs-test-mode; then
    # shellcheck disable=SC2046
    runl "$S" '' STORE_RECORD_NOTE="$WORK/note-s" $(sut) "$S/scripts/$NAME-store" ident
    if [ ! -e "$WORK/note-s" ]; then ok switch-note-needs-test-mode
    else nok switch-note-needs-test-mode "the note was written: [$(cat "$WORK/note-s")]"; fi
  fi
}

# ---------------------------------------------------------------- 0.1.17 test-stage marker
stages() {
  G=$WORK/g
  mkplugin "$G"
  unmark "$G"
  # the forced native helper and STORE_NATIVE_SUBS stay off: Perl runs, also for the meter
  if want stage-forced-ignored; then
    stub "$G" ok.sh 'printf "stub %s\n" "$*"'
    manifest "$G" '* exe ok.sh'
    # shellcheck disable=SC2046
    runl "$G" '' STORE_TEST_MODE=1 STORE_HELPER=native STORE_TEST_UNAME='Darwin 23.6.0 arm64' $(sut) "$G/scripts/$NAME-store" ident --sid x
    o1=$OUT r1=$RC
    # shellcheck disable=SC2046
    runl "$G" '{"session_id":"s"}' STORE_TEST_MODE=1 STORE_HELPER=native $(sut) "$G/scripts/$NAME-store" hook Stop
    o2=$OUT r2=$RC e2=$ERR
    # shellcheck disable=SC2046
    runl "$G" '' STORE_TEST_MODE=1 STORE_NATIVE_SUBS='cache+--bar' STUB_DO='stderr exit:3' $(sut) "$G/scripts/$NAME-store" cache --bar
    if [ "$r1" = 0 ] && [ "$o1" = "perl $G/helper/main.pl ident --sid x fallback=" ] && [ "$r2" = 0 ] && [ -z "$e2" ] \
      && [ "$o2" = "perl $G/helper/main.pl hook Stop fallback=
stdin={\"session_id\":\"s\"}" ] && [ "$RC" = 0 ] && [ -z "$ERR" ] && [ "$OUT" = "perl $G/helper/main.pl cache --bar fallback=" ]; then
      ok stage-forced-ignored
    else nok stage-forced-ignored "ident rc $r1 [$o1]; hook rc $r2 [$o2] err [$e2]; bar rc $RC [$OUT] err [$ERR]"; fi
  fi
  # the helper-missing path: no main.pl, and STORE_HELPER=native ignored, so a command refuses with
  # helper-runtime (not helper-native), the meter prints nothing, a hook exits 0 with nothing
  if want stage-missing-ignored; then
    M=$WORK/gm
    mkplugin "$M"
    unmark "$M"
    mv "$M/helper/main.pl" "$M/helper/main.pl.gone"
    stub "$M" ok.sh 'printf "stub %s\n" "$*"'
    manifest "$M" '* exe ok.sh'
    # shellcheck disable=SC2046
    runl "$M" '' STORE_TEST_MODE=1 STORE_HELPER=native $(sut) "$M/scripts/$NAME-store" ident
    o1=$OUT r1=$RC
    # shellcheck disable=SC2046
    runl "$M" '' STORE_TEST_MODE=1 STORE_HELPER=native $(sut) "$M/scripts/$NAME-store" cache --bar
    o2=$OUT r2=$RC e2=$ERR
    # shellcheck disable=SC2046
    runl "$M" '{"session_id":"s"}' STORE_TEST_MODE=1 STORE_HELPER=native $(sut) "$M/scripts/$NAME-store" hook Stop
    if [ "$r1" = 3 ] && [ "$o1" = 'REFUSED: helper-runtime' ] && [ "$r2" = 0 ] && [ -z "$o2" ] && [ -z "$e2" ] \
      && [ "$RC" = 0 ] && [ -z "$OUT" ] && [ -z "$ERR" ]; then ok stage-missing-ignored
    else nok stage-missing-ignored "ident rc $r1 [$o1]; bar rc $r2 [$o2] err [$e2]; hook rc $RC [$OUT] err [$ERR]"; fi
  fi
  # the owner half of the gate (`-O`): the marker a hard link to a regular file another user owns
  # (tools/lib/stagegate.py's FOREIGN list, linked without root), so STORE_HELPER=native stays off;
  # a skip where none links here (another volume, Linux's fs.protected_hardlinks, a run as root)
  if want stage-foreign-ignored; then
    F=$WORK/gf
    mkplugin "$F"
    unmark "$F"
    for src in /private/etc/hosts /etc/hosts /etc/passwd /etc/group /private/etc/passwd; do
      { [ -f "$src" ] && [ ! -h "$src" ] && [ ! -O "$src" ]; } || continue
      ln "$src" "$F/.store-test-stage" 2>/dev/null && break
    done
    if [ ! -f "$F/.store-test-stage" ] || [ -O "$F/.store-test-stage" ]; then
      skip stage-foreign-ignored "no file another user owns hard-links into $F"
    else
      stub "$F" ok.sh 'printf "stub %s\n" "$*"'
      manifest "$F" '* exe ok.sh'
      # shellcheck disable=SC2046
      runl "$F" '' STORE_TEST_MODE=1 STORE_HELPER=native $(sut) "$F/scripts/$NAME-store" ident --sid x
      o1=$OUT r1=$RC
      # shellcheck disable=SC2046
      runl "$F" '' STORE_TEST_MODE=1 STORE_HELPER=native $(sut) "$F/scripts/$NAME-store" cache --bar
      if [ "$r1" = 0 ] && [ "$o1" = "perl $F/helper/main.pl ident --sid x fallback=" ] && [ "$RC" = 0 ] && [ -z "$ERR" ] \
        && [ "$OUT" = "perl $F/helper/main.pl cache --bar fallback=" ]; then ok stage-foreign-ignored
      else nok stage-foreign-ignored "ident rc $r1 [$o1]; bar rc $RC [$OUT] err [$ERR]"; fi
    fi
  fi
  # the routed native helper (a copy whose table routes the calls, as a release would; outside
  # test mode the real platform decides, so this machine must be a native target)
  case $(uname -srm) in
    Darwin\ 2[2-9]*\ arm64|Darwin\ 2[2-9]*\ x86_64|Darwin\ [3-9][0-9]*|Linux\ *\ x86_64|Linux\ *\ aarch64) ;;
    *) for id in stage-routed-cmd stage-routed-hook stage-routed-bar; do want "$id" && skip "$id" "this machine is not a native target"; done
       return 0 ;;
  esac
  sed "s/^store_native=''\$/store_native='ident hook cache+--bar __test'/" "$LAUNCHER" >"$G/scripts/$NAME-store"
  if ! grep -q "^store_native='ident hook cache+--bar __test'\$" "$G/scripts/$NAME-store"; then
    for id in stage-routed-cmd stage-routed-hook stage-routed-bar; do want "$id" && nok "$id" "no routing table line in the launcher"; done
    return 0
  fi
  # the seam a test mode would honour: the stub prints the STORE_TEST_MODE it got; the real binary
  # would print SEAM (and its stderr line)
  SEAM='print=SEAM,stderr=seam-err'
  if [ -n "$NATIVE" ]; then
    cp "$NATIVE" "$G/scripts/native/store"
    chmod 755 "$G/scripts/native/store"
    manifest "$G" '* exe store'
  else
    stub "$G" st.sh 'printf "stub %s mode=%s\n" "$*" "${STORE_TEST_MODE-unset}"
[ "$1" != cache ] || { echo bar-err >&2; exit 70; }'
    manifest "$G" '* exe st.sh'
  fi
  if want stage-routed-cmd; then
    if [ -n "$NATIVE" ]; then
      # `__test` is refused outside test mode (usage, exit 64), and no seam runs before it
      # shellcheck disable=SC2046
      runl "$G" '' STORE_TEST_MODE=1 STORE_TEST_UNAME='FreeBSD 14.1-RELEASE amd64' STORE_TEST_NATIVE_DO="$SEAM" STORE_NATIVE_SUBS= $(sut) "$G/scripts/$NAME-store" __test ping
      if [ "$RC" = 64 ] && [ -z "$OUT" ] && [ "$ERR" = 'usage: <subcommand> [args]' ]; then ok "stage-routed-cmd (native: __test refused)"
      else nok stage-routed-cmd "rc $RC out [$OUT] err [$ERR], want 64, no output, the usage line"; fi
    else
      # shellcheck disable=SC2046
      runl "$G" '' STORE_TEST_MODE=1 STORE_TEST_UNAME='FreeBSD 14.1-RELEASE amd64' STORE_NATIVE_SUBS= STORE_RECORD_NOTE="$WORK/note-g" $(sut) "$G/scripts/$NAME-store" ident --sid x
      if [ "$RC" = 0 ] && [ "$OUT" = 'stub ident --sid x mode=unset' ] && [ ! -e "$WORK/note-g" ]; then ok stage-routed-cmd
      else nok stage-routed-cmd "rc $RC out [$OUT], want [stub ident --sid x mode=unset]; note written: $([ -e "$WORK/note-g" ] && echo yes || echo no)"; fi
    fi
  fi
  if want stage-routed-hook; then
    # (native: SessionStart is not ported, so the real binary prints nothing of its own)
    # shellcheck disable=SC2046
    runl "$G" '{"session_id":"s"}' STORE_TEST_MODE=1 STORE_TEST_UNAME='FreeBSD 14.1-RELEASE amd64' STORE_TEST_NATIVE_DO="$SEAM" STORE_NATIVE_SUBS= $(sut) "$G/scripts/$NAME-store" hook SessionStart
    if [ -n "$NATIVE" ]; then want_out=''; else want_out='stub hook SessionStart mode=unset'; fi
    if [ "$RC" = 0 ] && [ -z "$ERR" ] && [ "$OUT" = "$want_out" ]; then ok stage-routed-hook
    else nok stage-routed-hook "rc $RC out [$OUT] err [$ERR], want rc 0, [$want_out], no stderr"; fi
  fi
  if want stage-routed-bar; then
    # shellcheck disable=SC2046
    runl "$G" '' STORE_TEST_MODE=1 STORE_TEST_UNAME='FreeBSD 14.1-RELEASE amd64' STORE_TEST_NATIVE_DO="$SEAM" STORE_NATIVE_SUBS= $(sut) "$G/scripts/$NAME-store" cache --bar
    bad=
    [ "$RC" = 0 ] || bad="rc $RC;"
    [ -z "$ERR" ] || bad="$bad stderr [$ERR];"
    if [ -n "$NATIVE" ]; then
      case $OUT in *SEAM*) bad="$bad the seam ran: [$OUT];" ;; esac
    else
      [ "$OUT" = 'stub cache --bar mode=unset' ] || bad="$bad out [$OUT], want [stub cache --bar mode=unset];"
    fi
    if [ -z "$bad" ]; then ok stage-routed-bar
    else nok stage-routed-bar "$bad"; fi
  fi
}

# section <prefix>: run a section when --only is unset, matches its prefix, or starts with it
section() {
  [ -z "$ONLY" ] || printf '%s\n' "$1" | grep -E -q "$ONLY" || case $ONLY in "$1"*|"^$1"*) true ;; *) false ;; esac
}
section targets && targets
section manifest && manifests
section crash && crash
section forks && forks
section switch && switches
section record && records
section stage && stages
echo "# passed $PASS, failed $FAILS, skipped $SKIPS"
[ "$FAILS" = 0 ]
