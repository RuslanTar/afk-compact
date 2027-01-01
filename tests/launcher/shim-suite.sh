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
# `# passed N, failed N, skipped N`; exits 1 on any failure, 2 when --only selects no case.
#   targets-*   every row of targets.tsv, forced native and routed; the STORE_TEST_UNAME
#               seam is ignored without STORE_TEST_MODE=1; a `sub+--flag` entry routes only
#               with the flag as one whole argument
#   manifest-*  both helper kinds run; no-binary, not-executable, no-runtime (missing,
#               too old); reading the manifest forks nothing (counting stubs on PATH)
#   crash-*     a native hook exits 0 with empty stderr and the stub's stdout, whatever
#               the stub does; non-hook codes pass through; TERM to the launcher leaves no
#               process in its group; a hook whose start fails, or that ends with 127, is not run again in Perl
#   fallback-*  a native file that is there but cannot run (killed at its start, no loader, not a
#               program, hanging) sends hooks and commands to Perl from the first session start on;
#               one that works is asked at each main session start and leaves no marker; anything but an
#               empty file, no older than the native one, counts for nothing; a bad moment ends at the
#               next session start; a call that began natively is never run in Perl after it; an ordinary
#               call starts no command more for it; no write that fails ends a hook; nothing is made,
#               changed or removed in a git work tree, through a link or over a file with content; each
#               plugin copy has its own marker; a probe and its hook stay under the event's timeout; no
#               process of someone else is signalled, none left behind
#   forks-*     with an empty routing table the Perl path runs no external command
#               the release's own launcher (v1-launcher.tmpl: 0.1.11's src/launcher.tmpl, the
#               Perl-only launcher the port's v2 replaces) does not run (it may run fewer), and
#               never uname (a link read with readlink stands for v1's `ls -ld` of that link, and the
#               helper-missing path's `tr \000 \001` for v1's `cat`)
#   switch-*    STORE_HELPER=native and STORE_RECORD_NOTE count only in test
#               mode; the switch values, subcommands and flags are compared exactly under
#               bash's nocasematch too (-O, and BASHOPTS where a bash on the PATH imports it)
#   stage-*     0.1.17: STORE_TEST_MODE=1 in a tree without the test-stage marker (.store-test-stage)
#               is no test mode on any route: STORE_HELPER=native and STORE_NATIVE_SUBS are ignored
#               (Perl runs), on the helper-missing path too, under an xtrace bash takes from
#               SHELLOPTS with a PS4 that sets the shim's flag (`$((store_test=1))`), and with the
#               marker a hard link to a file another user owns (the owner half of the gate, skipped
#               where none links); a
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
#   link-*      the launcher reached through links whose names hold a blank and " -> ", a
#               relative target among them, under every QUOTING_STYLE: with readlink, without it
#               (this system's ls with forced colours asked for, and GNU ls where one is found),
#               and with a readlink that fails; a relative target with `..` under a linked folder
#               gives the physical root, not a decoy where a lexical `cd` lands (link-dotdot*)
#   parent-*    a hook's helper, native or Perl, is told its own parent (the launcher's shell) and that
#               shell's parent; a Perl one a native hook handed its call to is told the same start,
#               and a STORE_LAUNCHER_PARENT from outside counts for nothing
#   parent-limit-*  a native hook is told its watchdog's seconds (STORE_HOOK_LIMIT); no other helper is
#               told any, and a value from outside reaches none
#   drive-*     a folder Claude Code names with a drive (C:\x, C:/x) is an absolute one under Git Bash and
#               nowhere else: the helper-missing row's folder, the user's settings, the marker's folder
#   missing-*   the helper-missing row of a hook whose payload holds a NUL byte in its id: unknown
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

# The cases below hold with an empty routing table (Perl for every call that nothing else routes), so
# they run a copy of the launcher whose table is emptied; the cases that route fill it themselves.
mkdir "$WORK/launcher"
for f in "$LAUNCHER" ${TLAUNCHER:+"$TLAUNCHER"}; do
  case $f in "$LAUNCHER") d=$WORK/launcher ;; *) d=$WORK/launcher/test ;; esac
  mkdir -p "$d"
  sed "s/^store_native='[^']*'\$/store_native=''/" "$f" >"$d/${f##*/}"
  chmod 755 "$d/${f##*/}"
done
LAUNCHER=$WORK/launcher/${LAUNCHER##*/}
[ -z "$TLAUNCHER" ] || TLAUNCHER=$WORK/launcher/test/${TLAUNCHER##*/}

want() {   # want <id>: 0 when the test is selected
  [ -z "$ONLY" ] || printf '%s\n' "$1" | grep -E -q "$ONLY"
}
ok() { echo "ok - $1"; PASS=$((PASS + 1)); }
nok() { echo "not ok - $1: $2"; FAILS=$((FAILS + 1)); }
skip() { echo "# skip $1: $2"; SKIPS=$((SKIPS + 1)); }

# ---------------------------------------------------------------- fixtures
mkdir -p "$WORK/bin" "$WORK/nodebin" "$WORK/home/.local/state/$NAME" "$WORK/count"
# no marker about a native file is ever made in the home most cases share (a file is in its folder's
# place): one is made behind a hook that ended badly, and the next case's stub has the same path
echo none >"$WORK/home/.local/state/$NAME/native"
cat >"$WORK/bin/perl" <<'EOF'
#!/bin/sh
# fake perl: passes a version check (the v1 launcher's), then prints what it was given. A hook
# runs perl as a child with -e and main.pl, the launcher's path and "<pid>:<parent>" before the
# helper's words (0.1.11's $main::STORE_LAUNCHER and $main::STORE_LAUNCHER_PARENT): those two go,
# so the line reads as main.pl and the words, as before
case $1 in */native-probe.pl) exec REALPERL "$@" ;; esac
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
sed "s,REALPERL,${REALPERL:-/usr/bin/perl}," "$WORK/bin/perl" >"$WORK/perl.new" && mv "$WORK/perl.new" "$WORK/bin/perl"
chmod 755 "$WORK/bin/perl" "$WORK/nodebin/node"

# mkplugin <dir> [launcher]: a plugin tree with this launcher (or the one given), a placeholder
# helper/main.pl (the fake perl runs it), scripts/native/ for stubs and the test-stage marker
# (.store-test-stage: STORE_TEST_MODE=1 counts only in a tree that holds it, as for the helper).
mkplugin() {
  mkdir -p "$1/scripts/native" "$1/helper" "$1/.claude-plugin"
  cp "${2:-$LAUNCHER}" "$1/scripts/$NAME-store"
  chmod 755 "$1/scripts/$NAME-store"
  cp "$REPO/plugin/scripts/native-probe.pl" "$1/scripts/native-probe.pl"
  echo '# placeholder' >"$1/helper/main.pl"
  echo 'shim-suite test stage' >"$1/.store-test-stage"
  printf '{"name":"%s","version":"9.9.9"}\n' "$NAME" >"$1/.claude-plugin/plugin.json"
}

# unmark <plugin>: take the test-stage marker out of a tree (STORE_TEST_MODE=1 then counts for nothing)
unmark() {
  mv "$1/.store-test-stage" "$WORK/unmarked-$$-${1##*/}"
}

# stub <plugin> <file> <body>: an executable sh stub helper in scripts/native/; it answers the
# launcher's probe (no arguments) as the native helper does
stub() {
  printf '#!/bin/sh\n[ $# -gt 0 ] || exit 64\n%s\n' "$3" >"$1/scripts/native/$2"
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
    sed "s/^store_native='[^']*'\$/store_native='ident'/" "$LAUNCHER" >"$R/scripts/$NAME-store"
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
  # The flag is one whole argument (SEL-3): an argument that holds it between blanks is not the flag
  # (the arguments are never joined into one string and searched).
  if want targets-flag-whole; then
    # shellcheck disable=SC2046
    runl "$P" '' STORE_TEST_MODE=1 STORE_TEST_UNAME='Darwin 23.6.0 arm64' STORE_NATIVE_SUBS='measure+--compact' $(sut) "$P/scripts/$NAME-store" measure 'note --compact later'
    o1=$OUT
    # shellcheck disable=SC2046
    runl "$P" '' STORE_TEST_MODE=1 STORE_TEST_UNAME='Darwin 23.6.0 arm64' STORE_NATIVE_SUBS='measure+--compact' $(sut) "$P/scripts/$NAME-store" measure ' --compact' 'x' '--compact '
    if [ "$o1" = "perl $P/helper/main.pl measure note --compact later fallback=" ] \
      && [ "$OUT" = "perl $P/helper/main.pl measure  --compact x --compact  fallback=" ]; then ok targets-flag-whole
    else nok targets-flag-whole "one argument [$o1]; blank-edged arguments [$OUT]"; fi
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
  for c in uname ls sed cat head tail tr wc date mkdir touch mv rm grep awk cut env sleep ps id readlink dirname basename expr node; do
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
  # A closed stdin reads as an empty one, native and with the rulings pages off; and the pages off need
  # no cat on the PATH: exit 0, empty stderr.
  if want crash-hook-stdin-closed; then
    helper 'printf "got %s\n" "$(cat)"' 'stdin=got '
    bad=
    for w in 'Stop|got ' 'UserPromptSubmit|'; do
      ( cd "$WORK" && env -i PATH="$WORK/bin:$BASEPATH" HOME="$WORK/home" CLAUDE_PLUGIN_OPTION_RULINGS_PAGES=0 STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_TEST_NATIVE_DO="$NDO" STORE_NATIVE_SUBS=hook $SUT "$C/scripts/$NAME-store" hook "${w%%|*}" ) <&- >"$WORK/out" 2>"$WORK/err"
      rc=$?
      if [ "$rc" != 0 ] || [ -s "$WORK/err" ] || [ "$(cat "$WORK/out")" != "${w#*|}" ]; then bad="$bad ${w%%|*}: rc $rc out [$(cat "$WORK/out")] err [$(cat "$WORK/err")];"; fi
    done
    if [ -z "$bad" ]; then ok crash-hook-stdin-closed; else nok crash-hook-stdin-closed "$bad"; fi
  fi
  if want crash-hook-off-no-cat; then
    mkdir -p "$WORK/nocat"
    # shellcheck disable=SC2046
    case $SUT in
      # the call goes on to the helper, which reads the payload to its end
      /*) printf '#!/bin/sh\nn=0\nwhile read -r l; do n=$((n + 1)); done\necho "perl read $n"\n' >"$WORK/nocat/perl"
          chmod 755 "$WORK/nocat/perl"
          bad=
          for v in 0 ''; do
            runl "$C" 'one
two
' PATH="$WORK/nocat" CLAUDE_PLUGIN_OPTION_RULINGS_PAGES="$v" $(sut) "$C/scripts/$NAME-store" hook UserPromptSubmit
            if [ "$RC" != 0 ] || [ "$OUT" != 'perl read 2' ] || [ -s "$WORK/err" ]; then bad="$bad pages [$v]: rc $RC out [$OUT] err [$ERR];"; fi
          done
          if [ -z "$bad" ]; then ok crash-hook-off-no-cat; else nok crash-hook-off-no-cat "$bad"; fi ;;
      *) skip crash-hook-off-no-cat "$SUT needs a PATH" ;;
    esac
  fi
  if want crash-hook-broken-pipe; then
    helper 'i=0; while [ $i -lt 20000 ]; do echo "line $i of the hook output"; i=$((i + 1)); done; exit 0' 'flood=20000'
    ( ( cd "$WORK" && env -i PATH="$WORK/bin:$BASEPATH" HOME="$WORK/home" STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_TEST_NATIVE_DO="$NDO" STORE_NATIVE_SUBS=hook $SUT "$C/scripts/$NAME-store" hook Stop ) <"$WORK/in" 2>"$WORK/err"; echo $? >"$WORK/rc" ) | head -n 1 >/dev/null
    rc=$(cat "$WORK/rc")
    if [ "$rc" = 0 ] && [ ! -s "$WORK/err" ]; then ok crash-hook-broken-pipe
    else nok crash-hook-broken-pipe "rc $rc err [$(cat "$WORK/err")]"; fi
  fi
  # A start that fails (126: the interpreter is a folder; 127: no such interpreter) loses the hook:
  # nothing is printed, and it is not run again in Perl.
  for code in 126 127; do
    id=crash-hook-exec-$code
    want "$id" || continue
    manifest "$C" '* exe stub.sh'
    if [ "$code" = 126 ]; then printf '#!%s\nexit 0\n' "$WORK" >"$C/scripts/native/stub.sh"
    else printf '#!/no/such/interpreter\nexit 0\n' >"$C/scripts/native/stub.sh"; fi
    chmod 755 "$C/scripts/native/stub.sh"
    # shellcheck disable=SC2046
    runl "$C" '{"session_id":"s1"}' STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_NATIVE_SUBS=hook $(sut) "$C/scripts/$NAME-store" hook Stop
    if [ "$RC" = 0 ] && [ ! -s "$WORK/err" ] && [ -z "$OUT" ]; then ok "$id"
    else nok "$id" "rc $RC out [$OUT] err [$ERR], want rc 0 and nothing printed"; fi
  done
  # A hook that read its stdin, did its work and ended with 127 or 126 looks the same to a shell as a
  # start that failed.
  hookcase crash-hook-127-once Stop 'cat >/dev/null; echo worked; exit 127' worked 'print=worked,exit=127'
  hookcase crash-hook-126-once Stop 'cat >/dev/null; echo worked; exit 126' worked 'print=worked,exit=126'
  # TERM to the launcher between the wait that reaped the native hook and the next command: the hook
  # ran, so it is not run again in Perl (bash 3.2's second wait gives 127). The copy sends the signal
  # to itself right there.
  if want crash-hook-term-after-wait; then
    T=$WORK/taw
    mkplugin "$T"
    awk '{ print } !done && $0 == "  store_st=$?" { print "  kill -TERM $$"; done = 1 }' "$LAUNCHER" >"$T/scripts/$NAME-store"
    stub "$T" stub.sh 'echo "stub $*"'
    manifest "$T" '* exe stub.sh'
    # shellcheck disable=SC2046
    runl "$T" '{}' STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_NATIVE_SUBS=hook $(sut) "$T/scripts/$NAME-store" hook Stop
    if ! grep -q '^  kill -TERM \$\$$' "$T/scripts/$NAME-store"; then nok crash-hook-term-after-wait "no place for the signal in the launcher"
    elif [ "$RC" = 0 ] && [ "$OUT" = 'stub hook Stop' ] && [ ! -s "$WORK/err" ]; then ok crash-hook-term-after-wait
    else nok crash-hook-term-after-wait "rc $RC out [$OUT] err [$ERR], want the native hook's output alone"; fi
  fi
  # A second signal while the hook still works after the first: the launcher waits on, so the hook does
  # not go on without it.
  if want crash-hook-second-signal; then
    helper 'trap "" TERM HUP
echo working
sleep 1.2
echo done >&2
echo done' ''
    : >"$WORK/out"
    if [ -n "$NATIVE" ]; then skip crash-hook-second-signal "needs the sh stub"
    else
      # shellcheck disable=SC2046
      ( cd "$WORK" && exec env -i PATH="$WORK/bin:$BASEPATH" HOME="$WORK/home" STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_NATIVE_SUBS=hook $(sut) "$C/scripts/$NAME-store" hook Stop ) </dev/null >"$WORK/out" 2>"$WORK/err" &
      pid=$!
      n=0
      while [ ! -s "$WORK/out" ] && [ "$n" -lt 50 ]; do sleep 0.1; n=$((n + 1)); done
      for sig in TERM HUP TERM; do kill -"$sig" "$pid" 2>/dev/null; sleep 0.2; done
      wait "$pid"
      rc=$?
      if [ "$rc" = 0 ] && [ "$(tr '\n' ' ' <"$WORK/out")" = 'working done ' ] && [ ! -s "$WORK/err" ]; then ok crash-hook-second-signal
      else nok crash-hook-second-signal "rc $rc out [$(cat "$WORK/out")] err [$(cat "$WORK/err")] when the launcher ended, want working, done"; fi
    fi
  fi
  # A hook that ends at once ends its launcher at once, at every start: dash can lose the TERM to a
  # watchdog just started, and the launcher then waits out the limit (1.7 s here). A chance of one in a
  # hundred or so, hence many starts.
  if want crash-hook-timer-lost; then
    if [ -z "$(now_ms)" ]; then skip crash-hook-timer-lost "no clock here"
    elif [ -e /proc/cygdrive ]; then skip crash-hook-timer-lost "Git Bash still loses some (3 of 400 once); nothing is routed there yet"
    else
      helper 'exit 0' 'exit=0'
      n=0 late=0 max=0
      while [ "$n" -lt "${TIMER_STARTS:-400}" ]; do
        n=$((n + 1))
        w0=$(now_ms)
        # shellcheck disable=SC2046
        runl "$C" '{}' STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_TEST_NATIVE_DO="$NDO" STORE_NATIVE_SUBS=hook $(sut) "$C/scripts/$NAME-store" hook StopFailure
        w1=$(now_ms)
        [ $((w1 - w0)) -le "$max" ] || max=$((w1 - w0))
        [ $((w1 - w0)) -lt 1600 ] || late=$((late + 1))
      done
      if [ "$late" = 0 ]; then ok "crash-hook-timer-lost ($n starts, the longest $max ms)"
      else nok crash-hook-timer-lost "$late of $n hooks waited out their limit (the longest $max ms)"; fi
    fi
  fi
  # A Perl hook whose perl is killed leaves stderr empty too (bash reports a killed child).
  if want crash-hook-perl-killed; then
    mkdir -p "$WORK/killbin"
    printf '#!/bin/sh\nkill -KILL $$\n' >"$WORK/killbin/perl"
    chmod 755 "$WORK/killbin/perl"
    # shellcheck disable=SC2046
    runl "$C" '{"session_id":"11111111-2222-4333-8444-555555555555"}' PATH="$WORK/killbin:$BASEPATH" $(sut) "$C/scripts/$NAME-store" hook Stop
    if [ "$RC" = 0 ] && [ -z "$OUT" ] && [ ! -s "$WORK/err" ]; then ok crash-hook-perl-killed
    else nok crash-hook-perl-killed "rc $RC out [$OUT] err [$ERR]"; fi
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
    runl "$C" '' STORE_TEST_MODE=1 STORE_TEST_UNAME="$U" STORE_NATIVE_SUBS=rulings $(sut) "$C/scripts/$NAME-store" rulings --sid s
    if [ "$RC" = 70 ] && [ -z "$OUT" ] && [ "$ERR" = 'rulings: not yet ported' ]; then ok crash-native-cmd-not-ported
    else nok crash-native-cmd-not-ported "rc $RC out [$OUT] err [$ERR], want 70 and \`rulings: not yet ported\`"; fi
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
      # (pids: ps -p N, and the "<pid>:<parent>" pair a hook's perl is given). Two commands of v2
      # stand where v1 ran another, one for one, and are logged as v1's: `readlink <link>` reads a
      # link where v1 ran `ls -ld <link>` (and sed), and on the helper-missing path (a host with no
      # perl) `tr \000 \001` is the first stage of the payload's pipe where v1 ran `cat`; a v2 that
      # ran both of a pair would log v1's command twice and fail
      sed -e "s#$WORK/v$v#ROOT#g" -e 's/-p [0-9][0-9]*/-p N/g' -e 's/ [0-9][0-9]*:[0-9][0-9]* / N:N /g' \
        -e 's/^readlink /ls -ld /' -e 's/^tr \\000 \\001$/cat /' "$WORK/count.log" | sort >"$WORK/forks-$v.log"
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
    # the switch file where a test build's recorder looks: the default watch folder (0.1.11)
    mkdir -p "$WORK/sh-home/.local/state/$NAME/handoffs/.watch"
    : >"$WORK/sh-home/.local/state/$NAME/handoffs/.watch/record-calls"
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
  # The switch values, the routing table's subcommands and its flags are compared exactly (SEL-1..SEL-3),
  # never by a `case` pattern, which follows bash's nocasematch: given with -O, or imported from
  # BASHOPTS in the environment by bash 4.1 and later (also when it runs as sh). Each run checks
  # that the shell really has the option on, so a shell that ignores it cannot pass the test.
  if want switch-nocasematch || want switch-nocasematch-bashopts; then
    NCO=
    NCB=
    # shellcheck disable=SC2046
    if env -i PATH="$BASEPATH" $(sut) -O nocasematch -c 'shopt -q nocasematch' >/dev/null 2>&1; then NCO=$(sut)
    else
      nb=$(PATH=$BASEPATH command -v bash 2>/dev/null)
      if [ -n "$nb" ] && env -i PATH="$BASEPATH" "$nb" -O nocasematch -c 'shopt -q nocasematch' >/dev/null 2>&1; then NCO=$nb; fi
    fi
    for nb in $NCO bash; do
      nb=$(PATH=$BASEPATH command -v "$nb" 2>/dev/null) || continue
      if env -i PATH="$BASEPATH" BASHOPTS=nocasematch "$nb" -c 'shopt -q nocasematch' >/dev/null 2>&1; then NCB=$nb; break; fi
    done
    N=$WORK/nc
    mkplugin "$N"
    stub "$N" ok.sh 'printf "stub %s\n" "$*"'
    manifest "$N" '* exe ok.sh'
    NU=$WORK/ncu
    mkplugin "$NU"
    unmark "$NU"
    stub "$NU" ok.sh 'printf "stub %s\n" "$*"'
    manifest "$NU" '* exe ok.sh'
    # nc_runs <id> <shell words> [VAR=value]: every check under that shell; sets nc_bad
    nc_runs() {
      nc_id=$1 nc_sh=$2 nc_env=${3-}
      nc_bad=
      # shellcheck disable=SC2086
      runl "$N" '' $nc_env $nc_sh -c 'shopt -q nocasematch && echo on'
      [ "$OUT" = on ] || nc_bad="$nc_bad; the shell has no nocasematch on [$OUT]"
      # outside the test stage, NATIVE is no switch at all: Perl, for a command and a hook
      # shellcheck disable=SC2086
      runl "$NU" '' $nc_env STORE_TEST_MODE=1 STORE_HELPER=NATIVE STORE_TEST_UNAME='Darwin 23.6.0 arm64' $nc_sh "$NU/scripts/$NAME-store" ident --sid x
      [ "$RC" = 0 ] && [ "$OUT" = "perl $NU/helper/main.pl ident --sid x fallback=" ] || nc_bad="$nc_bad; unstaged NATIVE ident rc $RC [$OUT]"
      # shellcheck disable=SC2086
      runl "$NU" '{"session_id":"s"}' $nc_env STORE_TEST_MODE=1 STORE_HELPER=NATIVE $nc_sh "$NU/scripts/$NAME-store" hook Stop
      [ "$OUT" = "perl $NU/helper/main.pl hook Stop fallback=
stdin={\"session_id\":\"s\"}" ] || nc_bad="$nc_bad; unstaged NATIVE hook rc $RC [$OUT]"
      # in test mode only the lower-case native forces: NATIVE with an empty table runs Perl
      # shellcheck disable=SC2086
      runl "$N" '' $nc_env STORE_TEST_MODE=1 STORE_HELPER=NATIVE STORE_NATIVE_SUBS= STORE_TEST_UNAME='Darwin 23.6.0 arm64' $nc_sh "$N/scripts/$NAME-store" ident
      [ "$OUT" = "perl $N/helper/main.pl ident fallback=" ] || nc_bad="$nc_bad; staged NATIVE rc $RC [$OUT]"
      # only the lower-case perl is the rollback switch: PERL leaves a routed call to the table
      # shellcheck disable=SC2086
      runl "$N" '' $nc_env STORE_TEST_MODE=1 STORE_HELPER=PERL STORE_NATIVE_SUBS=ident STORE_TEST_UNAME='Darwin 23.6.0 arm64' $nc_sh "$N/scripts/$NAME-store" ident
      [ "$OUT" = "stub ident" ] || nc_bad="$nc_bad; PERL rc $RC [$OUT]"
      # the table's subcommand and flag are exact: IDENT, MEASURE --compact and measure --COMPACT go to Perl
      for nc_args in 'IDENT' 'MEASURE --compact' 'measure --COMPACT'; do
        # shellcheck disable=SC2086
        runl "$N" '' $nc_env STORE_TEST_MODE=1 STORE_NATIVE_SUBS='ident measure+--compact' STORE_TEST_UNAME='Darwin 23.6.0 arm64' $nc_sh "$N/scripts/$NAME-store" $nc_args
        [ "$OUT" = "perl $N/helper/main.pl $nc_args fallback=" ] || nc_bad="$nc_bad; routed $nc_args rc $RC [$OUT]"
      done
      # and the lower-case forms still route
      # shellcheck disable=SC2086
      runl "$N" '' $nc_env STORE_TEST_MODE=1 STORE_NATIVE_SUBS='ident measure+--compact' STORE_TEST_UNAME='Darwin 23.6.0 arm64' $nc_sh "$N/scripts/$NAME-store" measure --compact
      [ "$OUT" = "stub measure --compact" ] || nc_bad="$nc_bad; routed measure --compact rc $RC [$OUT]"
      if [ -z "$nc_bad" ]; then ok "$nc_id ($nc_sh${nc_env:+ with $nc_env})"
      else nok "$nc_id" "under $nc_sh${nc_env:+ with $nc_env}:${nc_bad#;}"; fi
    }
    if want switch-nocasematch; then
      if [ -n "$NCO" ]; then nc_runs switch-nocasematch "$NCO -O nocasematch"
      else skip switch-nocasematch "neither $(sut) nor a bash on $BASEPATH takes -O nocasematch"; fi
    fi
    if want switch-nocasematch-bashopts; then
      if [ -n "$NCB" ]; then nc_runs switch-nocasematch-bashopts "$NCB" BASHOPTS=nocasematch
      else skip switch-nocasematch-bashopts "no bash on $BASEPATH imports BASHOPTS (bash 4.1 and later do; macOS has 3.2)"; fi
    fi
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
  # an xtrace from the environment (bash imports SHELLOPTS; dash and ash do not) expands PS4 before
  # each traced command, and this PS4 sets the shim's flag: the shim turns tracing off as its first
  # command, so its `store_test=` comes after the one expansion and Perl runs, with no note. (Its
  # stderr is not read: under dash the fake perl, a #!/bin/sh that is bash here, traces itself.)
  if want stage-xtrace-ignored; then
    stub "$G" ok.sh 'printf "stub %s\n" "$*"'
    manifest "$G" '* exe ok.sh'
    rm -f "$WORK/note-x"
    # shellcheck disable=SC2046,SC2016
    runl "$G" '' STORE_TEST_MODE=1 STORE_HELPER=native STORE_RECORD_NOTE="$WORK/note-x" SHELLOPTS=xtrace \
      'PS4=$((store_test=1))' $(sut) "$G/scripts/$NAME-store" ident --sid x
    if [ "$RC" = 0 ] && [ "$OUT" = "perl $G/helper/main.pl ident --sid x fallback=" ] && [ ! -e "$WORK/note-x" ]; then
      ok stage-xtrace-ignored
    else nok stage-xtrace-ignored "rc $RC [$OUT] err [$ERR]; note written: $([ -e "$WORK/note-x" ] && echo yes || echo no)"; fi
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
  sed "s/^store_native='[^']*'\$/store_native='ident hook cache+--bar __test'/" "$LAUNCHER" >"$G/scripts/$NAME-store"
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

# ---------------------------------------------------------------- where a hook's walk starts
# What a hook's helper is told: "<the supervising shell's pid>:<its parent>", here this suite's shell.
parents() {
  W=$WORK/parent
  mkplugin "$W"
  manifest "$W" '* exe tell.sh'
  # the helper as the launcher's child: what it was told, beside its own parent; with HAND set it hands
  # the call over as native/src/corelib/handover.rs does
  stub "$W" tell.sh 'printf "told=%s parent=%s\n" "${STORE_LAUNCHER_PARENT-}" "$PPID" >>"$TOLD"
[ -z "${HAND-}" ] || STORE_HELPER=perl exec /bin/sh "$STORE_PLUGIN_ROOT"/scripts/*-store "$@"'
  mkdir -p "$W/bin"
  cat >"$W/bin/perl" <<'EOF'
#!/bin/sh
# fake perl: the pair a hook's main.pl gets as an argument, and whether the variable is left
[ "$1" != -e ] || printf 'told=%s parent=%s left=%s\n' "$5" "$PPID" "${STORE_LAUNCHER_PARENT-none}" >>"$TOLD"
cat >/dev/null
exit 0
EOF
  chmod 755 "$W/bin/perl"
  # tell <env>...: a hook under $SUT as this shell's own child (runl has a subshell between)
  tell() {
    rm -f "$W/told"
    # shellcheck disable=SC2046
    env -i PATH="$W/bin:$BASEPATH" HOME="$WORK/home" TOLD="$W/told" STORE_TEST_MODE=1 \
      STORE_TEST_UNAME='Darwin 23.6.0 arm64' "$@" $(sut) "$W/scripts/$NAME-store" hook Stop </dev/null >/dev/null 2>&1
    TOLD=$(cat "$W/told" 2>/dev/null)
  }
  # pair <line> [rest]: the line tells its own parent's pid and this shell's
  pair() {
    pr=${1#*parent=}
    pr=${pr%% *}
    [ -n "$pr" ] && [ "$1" = "told=$pr:$$ parent=$pr${2-}" ]
  }
  for given in none 4242:4343 "$$:4343"; do
    set --
    [ "$given" = none ] || set -- STORE_LAUNCHER_PARENT="$given"
    [ "$given" = "$$:4343" ] || {
      tell STORE_HELPER=perl "$@"
      if pair "$TOLD" ' left=none'; then ok "parent-perl ($given)"; else nok "parent-perl ($given)" "[$TOLD], this shell $$"; fi
    }
    tell STORE_HELPER=native "$@"
    if pair "$TOLD"; then ok "parent-native ($given)"; else nok "parent-native ($given)" "[$TOLD], this shell $$"; fi
    tell STORE_HELPER=native HAND=1 "$@"
    if pair "$(printf '%s\n' "$TOLD" | sed -n 1p)" && pair "$(printf '%s\n' "$TOLD" | sed -n 2p)" ' left=none'; then
      ok "parent-handed-over ($given)"
    else nok "parent-handed-over ($given)" "[$TOLD], this shell $$"; fi
  done
  # the seconds a helper is told; after a probe: fallback-status
  stub "$W" tell.sh 'printf "%s:%s " "$1" "${STORE_HOOK_LIMIT-none}" >>"$TOLD"
[ -z "${HAND-}" ] || STORE_HELPER=perl exec /bin/sh "$STORE_PLUGIN_ROOT"/scripts/*-store "$@"'
  printf '#!/bin/sh\nprintf "perl:%%s " "${STORE_HOOK_LIMIT-none}" >>"$TOLD"\n' >"$W/bin/perl"
  # limit <id> <what is told> <helper> <HAND> <args>...
  limit() {
    for given in '' STORE_HOOK_LIMIT=9.9; do
      rm -f "$W/told"
      li=$1 lw=$2 lh=$3 ld=$4
      # shellcheck disable=SC2046
      ( shift 4; exec env -i PATH="$W/bin:$BASEPATH" HOME="$WORK/home" TOLD="$W/told" STORE_TEST_MODE=1 HAND="$ld" \
        STORE_TEST_UNAME='Darwin 23.6.0 arm64' STORE_HELPER="$lh" ${given:+"$given"} $(sut) "$W/scripts/$NAME-store" "$@" ) </dev/null >/dev/null 2>&1
      TOLD=$(cat "$W/told" 2>/dev/null)
      if [ "$TOLD" = "$lw" ]; then ok "$li (${given:-none given})"; else nok "$li (${given:-none given})" "[$TOLD], want [$lw]"; fi
    done
  }
  limit parent-limit-start 'hook:4.7 ' native '' hook SessionStart
  limit parent-limit-stop 'hook:7.7 ' native '' hook Stop
  limit parent-limit-other 'hook:1.7 ' native '' hook NoSuchEvent
  limit parent-limit-handed-over 'hook:7.7 perl:none ' native 1 hook Stop
  limit parent-limit-command 'publish:none ' native '' publish
  limit parent-limit-perl 'perl:none ' perl '' hook Stop
}

# ---------------------------------------------------------------- the link read (ENT-2)
# links: the shim reached through a link whose folder name holds a blank, whose relative target
# goes through a folder named `k a -> b` to a second link with an absolute target. Each target
# comes from readlink, else (a system without it, or a readlink that fails) from `ls -ld` after
# `<link> -> `, with GNU ls's quoting turned off (QUOTING_STYLE: shell, shell-always, escape and
# c quote the names) and BSD ls's forced colours too (CLICOLOR_FORCE). The forced native call
# with the STORE_TEST_UNAME seam runs no other external command, so each run's PATH holds only
# `ls` (GNU ls where one is found: `ls --version` names GNU, or gls; else this system's) and,
# for the runs that use it, `readlink` (the system's, or a stand-in that fails).
links() {
  K=$WORK/k
  mkplugin "$K"
  KREAL=$(cd "$K" && pwd -P)
  stub "$K" ok.sh 'printf "stub %s\n" "$*"
printf "root=%s\n" "${STORE_PLUGIN_ROOT-}"'
  manifest "$K" '* exe ok.sh'
  mkdir -p "$WORK/k dir" "$WORK/k a -> b"
  ln -s "$K/scripts/$NAME-store" "$WORK/k a -> b/$NAME-store" 2>/dev/null
  ln -s "../k a -> b/$NAME-store" "$WORK/k dir/L" 2>/dev/null
  # link-dotdot: `k deep/L -> ../k/scripts/<entry>`, called as `k up/alias/L` where `k up/alias` is
  # a link to `k deep`; `k up` holds a decoy plugin `k`, the root a lexical `cd <here>/..` takes
  # (`k up/alias/../k/scripts/..` read as text is `k up/k`), while the file system reads the `..`
  # after the link physically (`k deep/..`, $WORK)
  mkdir -p "$WORK/k deep" "$WORK/k up"
  ln -s "../k/scripts/$NAME-store" "$WORK/k deep/L" 2>/dev/null
  ln -s "$WORK/k deep" "$WORK/k up/alias" 2>/dev/null
  mkplugin "$WORK/k up/k"
  stub "$WORK/k up/k" ok.sh 'printf "decoy %s\n" "$*"
printf "root=%s\n" "${STORE_PLUGIN_ROOT-}"'
  manifest "$WORK/k up/k" '* exe ok.sh'
  k_call="$WORK/k dir/L"
  if [ ! -h "$WORK/k dir/L" ] || [ ! -h "$WORK/k a -> b/$NAME-store" ] || [ ! -h "$WORK/k deep/L" ] ||
    [ ! -h "$WORK/k up/alias" ]; then
    for id in link-readlink link-no-readlink link-gnu-ls link-readlink-fails link-dotdot link-dotdot-ls; do
      want "$id" && skip "$id" "ln -s made no symbolic link here (Git Bash's ln copies without winsymlinks)"
    done
    return 0
  fi
  sysls=$(PATH=$BASEPATH command -v ls 2>/dev/null)
  sysrl=$(PATH=$BASEPATH command -v readlink 2>/dev/null)
  gnuls=
  for c in ls gls; do
    p=$(PATH=$BASEPATH:/opt/homebrew/bin:/usr/local/bin command -v "$c" 2>/dev/null) || continue
    case $p in /*) ;; *) continue ;; esac
    case $("$p" --version 2>/dev/null) in *GNU*) gnuls=$p; break ;; esac
  done
  # the shell as an absolute path: each run's PATH holds no shell
  set -f
  # shellcheck disable=SC2046
  set -- $(sut)
  set +f
  k_sh=$(command -v "$1" 2>/dev/null)
  shift
  k_sh="$k_sh $*"
  # kbin <name> <ls> [readlink]: a PATH folder with these two tools only
  kbin() {
    mkdir -p "$WORK/kb-$1"
    ln -s "$2" "$WORK/kb-$1/ls"
    [ -z "${3-}" ] || ln -s "$3" "$WORK/kb-$1/readlink"
  }
  # krun <id> <PATH folder> <VAR=value>...: the forced native call through the chain ($k_call),
  # once per QUOTING_STYLE; sets k_bad
  krun() {
    k_id=$1 k_bin=$2
    shift 2
    k_bad=
    for q in literal shell shell-always escape c; do
      # shellcheck disable=SC2086
      runl "$K" '' PATH="$WORK/kb-$k_bin" QUOTING_STYLE=$q STORE_TEST_MODE=1 STORE_HELPER=native STORE_TEST_UNAME='Darwin 23.6.0 arm64' "$@" $k_sh "$k_call" ident
      [ "$RC" = 0 ] && [ "$OUT" = "stub ident
root=$KREAL" ] || k_bad="$k_bad; QUOTING_STYLE=$q rc $RC [$OUT] err [$ERR]"
    done
    if [ -z "$k_bad" ]; then ok "$k_id"; else nok "$k_id" "${k_bad#; }"; fi
  }
  # readlink present: the shim reads each target with it, whatever ls would print
  if want link-readlink; then
    if [ -z "$sysrl" ] || [ -z "$sysls" ]; then skip link-readlink "no readlink or ls on $BASEPATH"
    else kbin rl "${gnuls:-$sysls}" "$sysrl"; krun link-readlink rl CLICOLOR=1 CLICOLOR_FORCE=1 TERM=xterm; fi
  fi
  # no readlink: this system's ls, with its forced colours asked for (BSD ls prints colour codes
  # around the names into a pipe with CLICOLOR_FORCE and a colour TERM)
  if want link-no-readlink; then
    if [ -z "$sysls" ]; then skip link-no-readlink "no ls on $BASEPATH"
    else kbin nrl "$sysls"; krun link-no-readlink nrl CLICOLOR=1 CLICOLOR_FORCE=1 TERM=xterm; fi
  fi
  # no readlink and GNU ls: every QUOTING_STYLE, which only GNU ls reads
  if want link-gnu-ls; then
    if [ -z "$gnuls" ]; then skip link-gnu-ls "no GNU ls here (ls --version, or gls)"
    else kbin gnu "$gnuls"; krun link-gnu-ls gnu; fi
  fi
  # a readlink that fails (prints nothing, exits 1): the ls read stands in
  if want link-readlink-fails; then
    if [ -z "$sysls" ]; then skip link-readlink-fails "no ls on $BASEPATH"
    else
      printf '#!/bin/sh\nexit 1\n' >"$WORK/rl-fails"
      chmod 755 "$WORK/rl-fails"
      kbin rlf "${gnuls:-$sysls}" "$WORK/rl-fails"
      krun link-readlink-fails rlf
    fi
  fi
  # a relative target with `..` read under a linked folder (ENT-2's physical path): the root is
  # the plugin the links lead to, not the decoy a lexical `cd` of <here>/.. lands in; with
  # readlink, then from ls alone. A system whose path lookup reads `..` lexically too (one that
  # normalises a path before it looks it up; whether MSYS does is not yet seen on the PC) finds no
  # `k deep` beside `k up/alias/..`: there no shell can tell the two roots apart, so the tests skip
  k_call="$WORK/k up/alias/L"
  for id in link-dotdot link-dotdot-ls; do
    want "$id" || continue
    if [ ! -d "$WORK/k up/alias/../k deep" ]; then skip "$id" "this system reads .. after a link lexically"; continue; fi
    if [ "$id" = link-dotdot ]; then
      if [ -z "$sysrl" ] || [ -z "$sysls" ]; then skip "$id" "no readlink or ls on $BASEPATH"
      else kbin ddr "${gnuls:-$sysls}" "$sysrl"; krun "$id" ddr; fi
    elif [ -z "$sysls" ]; then skip "$id" "no ls on $BASEPATH"
    else kbin ddl "${gnuls:-$sysls}"; krun "$id" ddl; fi
  done
}

# ---------------------------------------------------------------- the helper-missing row
# missing: a NUL byte in the hook's payload is a byte like any other (MISS-1): `abcd<NUL>efgh`
# is no session id (unknown), not the id abcdefgh that a command substitution, which drops NUL
# bytes, would make of it; stderr stays empty (bash 4.4 and later warn when they drop one)
missings() {
  if want missing-sid-nul; then
    MN=$WORK/mn
    mkplugin "$MN"
    mv "$MN/helper/main.pl" "$MN/helper/main.pl.gone"
    printf '{"session_id":"abcd\000efgh"}\n' >"$WORK/nul-in"
    if [ "$(wc -c <"$WORK/nul-in" | tr -d ' ')" != 27 ]; then skip missing-sid-nul "printf here wrote no NUL byte"
    else
      # shellcheck disable=SC2046
      ( cd "$WORK" && env -i PATH="$WORK/bin:$BASEPATH" HOME="$WORK/home" CLAUDE_PLUGIN_OPTION_LOG_DIR="$WORK/nul-logs" \
        $(sut) "$MN/scripts/$NAME-store" hook Stop ) <"$WORK/nul-in" >"$WORK/out" 2>"$WORK/err"
      RC=$?
      rows=$(cd "$WORK/nul-logs" 2>/dev/null && ls)
      if [ "$RC" = 0 ] && [ ! -s "$WORK/out" ] && [ ! -s "$WORK/err" ] && [ "$rows" = unknown.classic.jsonl ]; then ok missing-sid-nul
      else nok missing-sid-nul "rc $RC out [$(cat "$WORK/out")] err [$(cat "$WORK/err")] rows [$rows]"; fi
    fi
  fi
}

# ---------------------------------------------------------------- the fallback of a file that cannot run
# Every case has a home of its own ($FH). $WORK/starts gets a line per start of the native file: `probe`
# (no arguments), else its first word. The marker ($MK) is made behind a hook that ended badly, so those
# cases wait for it (fmarked).
fallbacks() {
  if [ -z "$REALPERL" ]; then skip fallback "no perl to fall back to"; return 0; fi
  B=$WORK/9.9.9 FBPATH= FENV=
  mkplugin "$B"
  BR=$(cd "$B" && pwd -P)
  manifest "$B" '* exe stub.sh'
  BF=$B/scripts/native/stub.sh
  FU='Darwin 23.6.0 arm64'
  fcase() {   # fcase <id>: 0 when selected; a new home, no starts yet
    want "$1" || return 1
    FID=$1 FBAD='' FH=$WORK/fh-$1
    MK=$FH/.local/state/$NAME/native$BR/scripts/native/stub.sh
    mkdir -p "$FH"
    : >"$WORK/starts"
  }
  # fstub <body>: a native file that logs its start, then runs the body
  fstub() {
    printf '#!/bin/sh\necho "${1-probe}" >>"%s"\n%s\n' "$WORK/starts" "$1" >"$BF"
    chmod 755 "$BF"
  }
  # fcall <want rc> <want stdout> <args...>: one call; a hook's stderr must be empty
  fcall() {
    frc=$1 fout=$2
    shift 2
    # shellcheck disable=SC2046
    runl "$B" '{}' PATH="${FBPATH:-$WORK/bin:$BASEPATH}" CLAUDE_PLUGIN_OPTION_RULINGS_PAGES=true ${FENV:+"$FENV"} COUNT_LOG="$WORK/count.log" HOME="$FH" STORE_TEST_MODE=1 STORE_TEST_UNAME="$FU" STORE_NATIVE_SUBS='hook publish cache' $(sut) "$B/scripts/$NAME-store" "$@"
    if [ "$RC" != "$frc" ] || [ "$OUT" != "$fout" ]; then FBAD="$FBAD; $*: rc $RC out [$OUT], want rc $frc [$fout]"; fi
    if { [ "$1" = hook ] || [ "${2-}" = --bar ]; } && [ -s "$WORK/err" ]; then FBAD="$FBAD; $*: stderr [$ERR]"; fi
  }
  # fbeside <args...>: one call while a session start runs beside it; its pid in $pid, its output in $WORK/beside
  fbeside() {
    # shellcheck disable=SC2046
    ( cd "$WORK" && env -i PATH="$WORK/bin:$BASEPATH" HOME="$FH" STORE_TEST_MODE=1 STORE_TEST_UNAME="$FU" STORE_NATIVE_SUBS='hook publish' $(sut) "$B/scripts/$NAME-store" "$@" ) </dev/null >"$WORK/beside" 2>&1 &
    pid=$!
    n=0
    while [ ! -s "$WORK/starts" ] && [ "$n" -lt 50 ]; do sleep 0.1; n=$((n + 1)); done
  }
  # what the fake perl prints for a call that fell back
  fperl() { printf 'perl %s fallback=exec-failed' "$B/helper/main.pl $*"; [ "$1" != hook ] || printf '\nstdin={}'; }
  fwant() { [ "$2" = "$3" ] || FBAD="$FBAD; $1 [$2], want [$3]"; }   # fwant <what> <have> <want>
  fstarts() { fwant starts "$(tr '\n' ' ' <"$WORK/starts")" "$1"; }
  # fmarked [no]: the marker is there, an empty file (waits up to 5 s for it), or is not
  fmarked() {
    if [ "${1-}" = no ]; then [ ! -e "$MK" ] || FBAD="$FBAD; a marker is there"; return 0; fi
    n=0
    while [ ! -f "$MK" ] && [ "$n" -lt 50 ]; do sleep 0.1; n=$((n + 1)); done
    { [ -f "$MK" ] && [ ! -h "$MK" ] && [ ! -s "$MK" ]; } || FBAD="$FBAD; no marker, or not an empty file"
  }
  # ffiles <folder>: every name below it, with its kind, size and time
  ffiles() {
    "$REALPERL" -MFile::Find -MTime::HiRes -e 'find({ no_chdir => 1, wanted => sub { my @s = Time::HiRes::lstat($_); push @a, join " ", $_, $s[2], -d _ ? () : @s[7, 9] } }, @ARGV); print map { "$_\n" } sort @a' "$1"
  }
  fend() { if [ -z "$FBAD" ]; then ok "$FID"; else nok "$FID" "${FBAD#; }"; fi; }
  # ftries: run the body ($1) up to three times, until it finds nothing wrong: a loaded machine can add seconds
  ftries() {
    for try in 1 2 3; do
      FBAD=
      "$1"
      [ -n "$FBAD" ] || break
    done
  }
  # ftook <want less than ms> <args of fcall>
  ftook() {
    fms=$1
    shift
    w0=$(now_ms)
    fcall "$@"
    w1=$(now_ms)
    [ -z "$w0" ] || [ $((w1 - w0)) -lt "$fms" ] || FBAD="$FBAD; ended after $((w1 - w0)) ms, want less than $fms"
  }
  fquick() {   # one session start whose hook prints `whole` after its work
    fcall 0 'stub hook SessionStart
whole' hook SessionStart
  }
  # after a session start that found the file bad, a hook, a command and the meter run in Perl
  fallperl() {
    fcall 0 "$(fperl hook SessionStart)" hook SessionStart
    fcall 0 "$(fperl hook Stop)" hook Stop
    fcall 0 "$(fperl publish --sid x)" publish --sid x
    fcall 0 "$(fperl cache --bar)" cache --bar
    fmarked
  }
  # a file that runs; one whose probe fails but whose calls work, which shows the helper a marker picks;
  # one that is killed while $WORK/block is there, its probe too
  FOK='[ $# -gt 0 ] || exit 64
echo "stub $*"'
  FODD='[ $# -gt 0 ] || exit 1
echo "stub $*"'
  FKILL="[ ! -e '$WORK/block' ] || kill -KILL \$\$
$FOK"
  # what Git Bash cannot do: take a right away with chmod, make a link (ln -s copies), limit a file's size
  mkdir "$WORK/may"
  : >"$WORK/may/f"
  chmod 500 "$WORK/may"
  chmod 111 "$WORK/may/f"
  ln -s may "$WORK/may-link"
  FPERM=1 FLINK=1
  { [ ! -w "$WORK/may" ] && [ ! -r "$WORK/may/f" ]; } || FPERM=
  [ -h "$WORK/may-link" ] || FLINK=
  chmod 700 "$WORK/may"
  block() { : >"$WORK/block"; }
  unblock() { mv "$WORK/block" "$WORK/block-gone"; }

  if fcase fallback-killed; then
    fstub 'kill -KILL $$'
    fallperl
    fstarts 'probe '
    fend
  fi
  if fcase fallback-no-loader; then
    printf '#!/no/such/interpreter\n' >"$BF"
    chmod 755 "$BF"
    fallperl
    fend
  fi
  if fcase fallback-bad-format; then
    # not a program (bash refuses it, dash reads it as a script), then an empty file (the shell's 0)
    printf '\177ELF\002\001\001\000\000\377\376 not a program\n' >"$BF"
    chmod 755 "$BF"
    if [ ! -x "$BF" ]; then skip "$FID" "this system calls such a file not executable"
    else
      fallperl
      : >"$BF"
      fallperl
      fend
    fi
  fi
  if fcase fallback-hangs; then
    fstub 'exec sleep 30'
    fallperl
    fstarts 'probe '
    fend
  fi
  if fcase fallback-works; then
    # a file that runs leaves nothing in the home; each main session start asks, nothing else does
    fstub "$FOK"
    fcall 0 'stub hook SessionStart' hook SessionStart
    fcall 0 'stub hook Stop' hook Stop
    fcall 0 'stub publish --sid x' publish --sid x
    fcall 0 'stub hook SessionStart --page 1' hook SessionStart --page 1
    fcall 0 'stub hook SessionStart' hook SessionStart
    fstarts 'probe hook hook publish hook probe hook '
    fwant 'left in the home' "$(ls -A "$FH")" ''
    fend
  fi
  if fcase fallback-stale; then
    # a newer file in its place: the marker is not about it, and the next session start takes it away
    fstub 'exit 1'
    fcall 0 "$(fperl hook SessionStart)" hook SessionStart
    fcall 0 "$(fperl publish)" publish
    sleep 1.1
    fstub "$FODD"
    fcall 0 'stub publish' publish
    fcall 0 'stub hook Stop' hook Stop
    # a bad one again: the marker is made anew
    fcall 0 "$(fperl hook SessionStart)" hook SessionStart
    fcall 0 "$(fperl publish)" publish
    sleep 1.1
    fstub "$FOK"
    fcall 0 'stub hook SessionStart' hook SessionStart
    fmarked no
    fcall 0 'stub publish' publish
    # a bad file dated in the future gets no marker: it would never count
    fstub "$FODD"
    touch -t 203001020304 "$BF"
    fcall 0 "$(fperl hook SessionStart)" hook SessionStart
    fmarked no
    fend
  fi
  if fcase fallback-same-stat; then
    # a damaged file of the same size and time is found at the next session start
    fstub "$FOK"
    touch -t 202601020304 "$BF"
    fcall 0 'stub hook SessionStart' hook SessionStart
    cp -p "$BF" "$WORK/same"
    sed 's/exit 64/exit 65/' "$WORK/same" >"$BF"
    touch -r "$WORK/same" "$BF"
    fcall 0 "$(fperl hook SessionStart)" hook SessionStart
    fcall 0 "$(fperl publish)" publish
    fend
  fi
  if fcase fallback-forms; then
    # only an empty regular file of its own counts, in folders that are no links
    fstub "$FODD"
    fcall 0 "$(fperl hook SessionStart)" hook SessionStart
    fcall 0 "$(fperl publish)" publish
    fmarked
    d=${MK%/*} s=$FH/.local/state
    for dmg in text link folder none linked-native linked-plugin; do
      case $dmg in
        text) echo bad >"$MK" ;;
        link) rm -f "$MK"; : >"$WORK/empty"; ln -s "$WORK/empty" "$MK" ;;
        folder) rm -f "$MK"; mkdir "$MK" ;;
        none) rmdir "$MK" ;;
        linked-native) : >"$MK"; mv "$s/$NAME/native" "$WORK/moved-native"; ln -s "$WORK/moved-native" "$s/$NAME/native" ;;
        linked-plugin) rm -f "$s/$NAME/native"; mv "$WORK/moved-native" "$s/$NAME/native"; mv "$s/$NAME" "$WORK/moved-plugin"; ln -s "$WORK/moved-plugin" "$s/$NAME" ;;
      esac
      case $dmg in link* ) [ -h "$MK" ] || [ -h "$s/$NAME" ] || [ -h "$s/$NAME/native" ] || continue ;; esac
      fcall 0 "stub publish $dmg" publish "$dmg"
      fcall 0 "stub hook Stop $dmg" hook Stop "$dmg"
    done
    [ ! -h "$s/$NAME" ] || { rm -f "$s/$NAME"; mv "$WORK/moved-plugin" "$s/$NAME"; }
    fcall 0 "$(fperl publish again)" publish again
    # with no Perl helper to use, or no probe, it says nothing
    mv "$B/helper/main.pl" "$B/helper/main.gone"
    fcall 0 'stub publish no-perl' publish no-perl
    mv "$B/helper/main.gone" "$B/helper/main.pl"
    mv "$B/scripts/native-probe.pl" "$B/scripts/probe.gone"
    fcall 0 'stub publish no-probe' publish no-probe
    fcall 0 'stub hook SessionStart' hook SessionStart
    mv "$B/scripts/probe.gone" "$B/scripts/native-probe.pl"
    fend
  fi
  if fcase fallback-recovers; then
    # one bad moment lasts until the next session start, which still runs in Perl and takes the marker
    # away; its page hooks take the marker as it is
    fstub "$FKILL"
    block
    fcall 0 "$(fperl hook SessionStart)" hook SessionStart
    unblock
    fcall 0 "$(fperl publish)" publish
    fcall 0 "$(fperl hook SessionStart --page 1)" hook SessionStart --page 1
    fcall 0 "$(fperl hook SessionStart)" hook SessionStart
    fmarked no
    fcall 0 'stub publish' publish
    fcall 0 'stub hook SessionStart' hook SessionStart
    fstarts 'probe probe publish probe hook '
    fend
  fi
  if fcase fallback-never-twice; then
    # the file worked at the session start and is blocked later. A call that began natively is not run
    # in Perl after it, a hook or a command; the hook's end has the marker made, with no probe
    fstub "$FOK
[ \"\$2\" != Stop ] && [ \"\$1\" != publish ] || kill -KILL \$\$"
    fcall 0 'stub hook SessionStart' hook SessionStart
    fcall 137 'stub publish --sid x' publish --sid x
    fcall 0 'stub hook Stop' hook Stop
    fmarked
    fcall 0 "$(fperl hook Stop)" hook Stop
    fcall 0 "$(fperl publish)" publish
    fstarts 'probe hook publish hook '
    # the next session start asks again
    fcall 0 "$(fperl hook SessionStart)" hook SessionStart
    fmarked no
    fcall 0 'stub hook SessionStart' hook SessionStart
    fend
  fi
  if fcase fallback-dies-in-work; then
    # a file that answers the probe and dies in its work: the session start after a lost one is not lost
    fstub '[ $# -gt 0 ] || exit 64
kill -KILL $$'
    fcall 0 '' hook SessionStart
    fmarked
    fcall 0 "$(fperl hook SessionStart)" hook SessionStart
    fmarked no
    fcall 0 '' hook Stop
    fmarked
    fcall 0 "$(fperl hook SessionStart)" hook SessionStart
    fend
  fi
  if fcase fallback-signal; then
    # a hook that was told to stop says nothing about the file: no marker
    fstub "$FOK
echo up >'$WORK/up'
exec sleep 20"
    : >"$WORK/up"
    ( cd "$WORK" && newpg env -i PATH="$WORK/bin:$BASEPATH" HOME="$FH" STORE_TEST_MODE=1 STORE_TEST_UNAME="$FU" STORE_NATIVE_SUBS=hook $SUT "$B/scripts/$NAME-store" hook Stop ) </dev/null >"$WORK/out" 2>"$WORK/err" &
    pid=$!
    n=0
    while [ ! -s "$WORK/up" ] && [ "$n" -lt 50 ]; do sleep 0.1; n=$((n + 1)); done
    kill -TERM "$pid" 2>/dev/null
    wait "$pid"
    fwant 'exit code' "$?" 0
    sleep 1
    fmarked no
    group_left "$FID" "$pid"
    fwant 'processes left' "$left" 0
    pkill_group "$pid"
    fend
  fi
  if fcase fallback-hangs-later; then
    # a file that hangs after its session start costs one hook its limit (StopFailure: 1.7 s), no more
    fstub "$FOK
[ \"\$2\" != StopFailure ] || exec sleep 30"
    fcall 0 'stub hook SessionStart' hook SessionStart
    fcall 0 'stub hook StopFailure' hook StopFailure
    fmarked
    fcall 0 "$(fperl hook StopFailure)" hook StopFailure
    fcall 0 "$(fperl publish)" publish
    fstarts 'probe hook hook '
    fend
  fi
  if fcase fallback-stubborn; then
    # the marker is made behind the hook: one that ignores TERM too ends at 1.9 s, however long perl takes
    mkdir -p "$WORK/slowmark"
    printf '#!/bin/sh\ncase "$1 $2" in *"native-probe.pl probe"|-*|*main.pl*) ;; *) sleep 1.5 ;; esac\nexec "%s" "$@"\n' "$WORK/bin/perl" >"$WORK/slowmark/perl"
    chmod 755 "$WORK/slowmark/perl"
    fstub "$FOK
[ \"\$2\" != StopFailure ] || { trap '' TERM; while :; do sleep 0.1; done; }"
    FBPATH=$WORK/slowmark:$WORK/bin:$BASEPATH
    fcall 0 'stub hook SessionStart' hook SessionStart
    b1=$FBAD
    # its timeout is 2 s: TERM at 1.7 s, KILL at 1.9 s
    fstubborn() { FH=$FH.x; mkdir "$FH"; ftook 2350 0 'stub hook StopFailure' hook StopFailure; }
    ftries fstubborn
    FBAD=$b1$FBAD
    FBPATH=
    MK=$FH/.local/state/$NAME/native$BR/scripts/native/stub.sh
    fmarked
    fcall 0 "$(fperl publish)" publish
    fend
  fi
  for wcase in folder-0500 folder-in-place link-in-place no-folder no-bytes; do
    fcase "fallback-write-$wcase" || continue
    # no write that fails ends the launcher: a hook exits 0 with empty stderr; what is in the
    # marker's place stays; once it is gone a session start goes native again
    case $wcase in folder-in-place) may=1 ;; link-in-place) may=$FLINK ;; *) may=$FPERM ;; esac
    if [ -z "$may" ]; then skip "$FID" "no such rights, links or limits here"; continue; fi
    d=${MK%/*} s=$FH/.local/state/$NAME
    fstub "$FKILL"
    block
    case $wcase in
      folder-0500) mkdir -p "$d"; chmod 500 "$d" ;;
      folder-in-place) mkdir -p "$MK" ;;
      link-in-place) mkdir -p "$d"; : >"$WORK/linked"; ln -s "$WORK/linked" "$MK" ;;
      no-folder) mkdir -p "$s"; chmod 500 "$s" ;;
    esac
    w0=$(ffiles "$FH/.local")
    if [ "$wcase" = no-bytes ]; then
      # no byte can be written to any file, as on a full disk that still has room for a name: stdout is a pipe here, and the stub's log is left out
      printf '#!/bin/sh\n[ $# -gt 0 ] || exit 64\nkill -KILL $$\n' >"$BF"
      # shellcheck disable=SC2046
      fout=$( (ulimit -f 0 && cd "$WORK" && env -i PATH="$WORK/bin:$BASEPATH" HOME="$FH" STORE_TEST_MODE=1 STORE_TEST_UNAME="$FU" STORE_NATIVE_SUBS=hook $(sut) "$B/scripts/$NAME-store" hook Stop </dev/null; echo "rc $?") 2>&1)
      fwant 'no byte to write' "$fout" 'rc 0'
      fmarked
      sleep 1.1
      fstub "$FKILL"
    else
      fcall 0 "$(fperl hook SessionStart)" hook SessionStart
      fcall 0 '' hook Stop
      fcall 0 '' hook UserPromptSubmit
      sleep 0.3
      fwant 'the state folder' "$(ffiles "$FH/.local")" "$w0"
      chmod 700 "$s" "$d" 2>/dev/null
    fi
    unblock
    fcall 0 'stub hook SessionStart' hook SessionStart
    [ "$wcase" != no-bytes ] || fmarked no
    fcall 0 'stub publish' publish
    fend
  done
  if fcase fallback-good-unsaved; then
    # a marker that cannot be removed: every call runs in Perl, with right answers, until it can
    if [ -z "$FPERM" ]; then skip "$FID" "chmod takes no right away here"
    else
      fstub "$FKILL"
      block
      fcall 0 "$(fperl hook SessionStart)" hook SessionStart
      unblock
      find "$FH/.local" -type d >"$WORK/dirs"
      while read -r d; do chmod 500 "$d"; done <"$WORK/dirs"
      fcall 0 "$(fperl hook SessionStart)" hook SessionStart
      fcall 0 "$(fperl publish)" publish
      while read -r d; do chmod 700 "$d"; done <"$WORK/dirs"
      fcall 0 "$(fperl hook SessionStart)" hook SessionStart
      fcall 0 'stub publish' publish
      fcall 0 'stub hook SessionStart' hook SessionStart
      fend
    fi
  fi
  if fcase fallback-work-tree; then
    # a home inside a git work tree: the session start still finds out for itself, nothing is
    # written, and the calls after it do what they did before
    mkdir "$FH/.git"
    fstub "$FODD"
    fcall 0 "$(fperl hook SessionStart)" hook SessionStart
    fcall 0 'stub publish' publish
    fwant 'left in the home' "$(ls -A "$FH")" .git
    fend
  fi
  if fcase fallback-work-tree-later; then
    # a home that becomes a git work tree: nothing there is made, changed or removed any more
    fstub "$FKILL"
    block
    fcall 0 "$(fperl hook SessionStart)" hook SessionStart
    for g in .git .local/.planning .local/state/.git; do
      mkdir "$FH/$g"
      w0=$(ffiles "$FH")
      unblock
      fcall 0 "$(fperl hook SessionStart)" hook SessionStart
      block
      fcall 0 "$(fperl hook SessionStart)" hook SessionStart
      sleep 0.2
      fwant "the home with $g" "$(ffiles "$FH")" "$w0"
      rmdir "$FH/$g"
    done
    unblock
    fend
  fi
  if fcase fallback-state-path; then
    # a state home that is no plain path to a folder that exists: an answer in time, nothing made
    mkdir -p "$FH/repo/.git" "$FH/there"
    fstub "$FODD"
    w0=$(ffiles "$FH")
    for x in gone//state gone/state// gone/../repo there/../there; do
      FENV="XDG_STATE_HOME=$FH/$x"
      # shellcheck disable=SC2046
      ( cd "$WORK" && newpg env -i PATH="$WORK/bin:$BASEPATH" HOME="$FH" "$FENV" STORE_TEST_MODE=1 STORE_TEST_UNAME="$FU" STORE_NATIVE_SUBS=hook $SUT "$B/scripts/$NAME-store" hook SessionStart ) </dev/null >"$WORK/out" 2>"$WORK/err" &
      pid=$!
      t=$(wait_gone "$pid" 60)
      if [ "$t" -ge 60 ]; then
        FBAD="$FBAD; $x: still running after 6 s"
        "$REALPERL" -e 'kill "KILL", -$ARGV[0]' "$pid"
      fi
      wait "$pid" 2>/dev/null
      fwant "$x" "$(cat "$WORK/out" "$WORK/err")" "perl $B/helper/main.pl hook SessionStart fallback=exec-failed
stdin="
    done
    FENV=
    fwant 'the home' "$(ffiles "$FH")" "$w0"
    # empty and `.` parts change nothing: a marker is made, found and taken away whichever spelling says it
    for x in there/ there/. ./there there//; do
      fstub "$FODD"
      FENV="XDG_STATE_HOME=$FH/there"
      fcall 0 "$(fperl hook SessionStart)" hook SessionStart
      fcall 0 "$(fperl publish)" publish
      printf '#!/bin/sh\n%s\n' "$FOK" >"$BF"
      touch -t 202601020304 "$BF"
      FENV="XDG_STATE_HOME=$FH/$x"
      fcall 0 "$(fperl hook SessionStart)" hook SessionStart
      fcall 0 'stub publish' publish
      fcall 0 'stub hook SessionStart' hook SessionStart
      fstub "$FODD"
      fcall 0 "$(fperl hook SessionStart)" hook SessionStart
      fcall 0 "$(fperl publish)" publish
    done
    FENV=
    fend
  fi
  for wcase in plugin native state; do
    fcase "fallback-state-links-$wcase" || continue
    # a folder below the state home that is a link gets nothing, no folder either
    s=$FH/.local/state
    mkdir -p "$s" "$WORK/else-$wcase"
    case $wcase in
      plugin) ln -s "$WORK/else-$wcase" "$s/$NAME" ;;
      native) mkdir "$s/$NAME"; ln -s "$WORK/else-$wcase" "$s/$NAME/native" ;;
      state) rmdir "$s"; ln -s "$WORK/else-$wcase" "$s" ;;
    esac
    fstub "$FODD"
    fcall 0 "$(fperl hook SessionStart)" hook SessionStart
    fwant 'behind the link' "$(ls -A "$WORK/else-$wcase")" ''
    fend
  done
  if fcase fallback-foreign; then
    # a file that is not empty is not ours, whatever it says: it stays, a good answer or a bad one
    for text in 'store-native/1 keep' keep; do
      mkdir -p "${MK%/*}"
      echo "$text" >"$MK"
      w0=$(ffiles "$FH")
      fstub "$FODD"
      fcall 0 "$(fperl hook SessionStart)" hook SessionStart
      fstub "$FOK"
      fcall 0 'stub hook SessionStart' hook SessionStart
      fwant 'the home' "$(ffiles "$FH")" "$w0"
      fwant 'the file' "$(cat "$MK")" "$text"
    done
    fend
  fi
  if fcase fallback-collide; then
    # copies whose paths differ in little each have a marker of their own, whichever was asked last
    B0=$B
    long=$(printf '%0120d/%0120d' 1 2)
    for pair in 'a/b a_b' 'n/ü n/é' "l1/$long l2/$long" 'copy1/9.9.9 copy2/9.9.9'; do
      one=$WORK/col/${pair% *} two=$WORK/col/${pair#* }
      for B in "$one" "$two"; do
        mkplugin "$B"
        manifest "$B" '* exe stub.sh'
        BF=$B/scripts/native/stub.sh
        fstub "$FODD"
      done
      for B in "$one" "$two"; do fcall 0 "$(fperl hook SessionStart)" hook SessionStart; done
      for B in "$one" "$two"; do fcall 0 "$(fperl publish)" publish; done
      # the second one works again: the first stays as it is
      BF=$two/scripts/native/stub.sh
      sleep 1.1
      fstub "$FOK"
      fcall 0 'stub hook SessionStart' hook SessionStart
      fcall 0 'stub publish' publish
      B=$one
      fcall 0 "$(fperl publish)" publish
    done
    B=$B0 BF=$B0/scripts/native/stub.sh
    fend
  fi
  if fcase fallback-replaced; then
    # the file is replaced while a probe of the old one hangs: the late answer is about neither
    fstub 'exec sleep 30'
    printf '#!/bin/sh\n%s\n' "$FODD" >"$WORK/new-stub"
    chmod 755 "$WORK/new-stub"
    touch -t 202601020304 "$WORK/new-stub"
    fbeside hook SessionStart
    mv -f "$WORK/new-stub" "$BF"
    wait "$pid"
    fmarked no
    fcall 0 'stub publish' publish
    fend
  fi
  if [ -n "$FLINK" ] && fcase fallback-descendant; then
    # a file that hangs waiting for a child of its own: the whole group goes; no sleep on the PATH is
    # needed for the limit
    mkdir -p "$WORK/nosleep"
    for c in perl uname cat sed head tr date mkdir busybox; do
      if [ "$c" = perl ]; then r=$WORK/bin/perl; else r=$(PATH=$BASEPATH command -v "$c") || continue; fi
      ln -s "$r" "$WORK/nosleep/$c"
    done
    realsleep=$(PATH=$BASEPATH command -v sleep)
    fstub "$realsleep 30 & echo \$! >'$WORK/desc'
wait"
    FBPATH=$WORK/nosleep
    ftook 4500 0 "$(fperl hook SessionStart)" hook SessionStart
    FBPATH=
    sleep 0.2
    if alive "$(cat "$WORK/desc")"; then FBAD="$FBAD; the file's own child is left"; kill "$(cat "$WORK/desc")"; fi
    fend
  fi
  if fcase fallback-leader-leaves; then
    # a file that ends at once and leaves a child behind: the child goes too, after a good answer and a bad one
    for c in 64 1; do
      fstub "[ \$# -eq 0 ] || exit 0
sleep 30 & echo \$! >'$WORK/desc'
exit $c"
      case $c in 1) fcall 0 "$(fperl hook SessionStart)" hook SessionStart ;; *) fcall 0 '' hook SessionStart ;; esac
      sleep 0.2
      if alive "$(cat "$WORK/desc")"; then FBAD="$FBAD; exit $c: the file's own child is left"; kill "$(cat "$WORK/desc")"; fi
    done
    fend
  fi
  if fcase fallback-descriptors; then
    # no descriptor of the caller's reaches the file that is asked
    echo data >"$WORK/fd4"
    : >"$WORK/fd4-read"
    fstub "[ \$# -gt 0 ] || { { cat <&4; } >'$WORK/fd4-read' 2>/dev/null; exit 64; }
echo \"stub \$*\""
    exec 4<"$WORK/fd4"
    fcall 0 'stub hook SessionStart' hook SessionStart
    exec 4<&-
    fwant 'read from descriptor 4' "$(cat "$WORK/fd4-read")" ''
    fend
  fi
  if fcase fallback-unreadable; then
    # a file that may be started but not read (a script: its shell cannot open it): no word on stderr
    fstub "$FOK"
    if [ -z "$FPERM" ]; then skip "$FID" "chmod takes no right away here"
    else
      chmod 111 "$BF"
      fcall 0 "$(fperl hook SessionStart)" hook SessionStart
      chmod 755 "$BF"
      fend
    fi
  fi
  if fcase fallback-shellopts; then
    # options a bash takes from SHELLOPTS neither end the launcher before Perl nor stop its writes
    fstub "$FODD"
    FENV=SHELLOPTS=errexit:nounset:noclobber:noglob
    fallperl
    FENV=
    fend
  fi
  if fcase fallback-budget; then
    # SessionStart's timeout is 5 s. After a probe of 0.3 s a hook that hangs ends within it
    if [ -z "$(now_ms)" ]; then skip "$FID" "no clock here"
    else
      fstub '[ $# -gt 0 ] || { sleep 0.3; exit 64; }
exec sleep 30'
      fbudget() { FH=$FH.x; mkdir "$FH"; ftook 5000 0 '' hook SessionStart; }   # no marker of the try before
      ftries fbudget
      fend
    fi
  fi
  if fcase fallback-quick-probe; then
    # a quick probe takes its own time alone off the hook's: 4 s of work go through, at a first start and
    # in a home where nothing can be kept
    fstub "$FOK
sleep 4
echo whole"
    ftries fquick
    b1=$FBAD
    mkdir "$FH/.git"
    ftries fquick
    FBAD=$b1$FBAD
    fend
  fi
  if fcase fallback-compaction; then
    # a good probe that takes nearly the whole time the file may have, then a session start that works
    # for its own 3.5 s and needs a quarter of a second more to start and print: its text arrives whole.
    # The file's time is read from the probe's script, so the case follows that number
    run_s=$(sed -n 's/^my \$RUN_S = \([0-9.]*\);.*/\1/p' "$B/scripts/native-probe.pl")
    near=$("$REALPERL" -e 'printf "%.2f", $ARGV[0] - 0.1' "$run_s")
    fstub "[ \$# -gt 0 ] || { sleep $near; exit 64; }
echo \"stub \$*\"
sleep 3.75
echo whole"
    fcompact() { FH=$FH.x; mkdir "$FH"; fquick; }   # no marker of the try before
    ftries fcompact
    fend
  fi
  if fcase fallback-status; then
    # every status a probe may seem to give: 40 to 47 are the tenths the hook has left, 200 is bad; any
    # other says nothing, and the probe counts as having taken its whole time: 4.0 s are left. With a
    # marker there each of them runs in Perl. Without a probe (a page hook) the hook has its 4.7 s.
    # The watchdog's limit is read from its first sleep, and the hook is told the same.
    mkdir -p "$WORK/stperl" "$WORK/stmark"
    realsleep=$(PATH=$BASEPATH command -v sleep)
    printf '#!/bin/sh\ncase $1 in */native-probe.pl) exit "$(cat "%s")" ;; esac\nexec "%s" "$@"\n' "$WORK/status" "$WORK/bin/perl" >"$WORK/stperl/perl"
    printf '#!/bin/sh\necho "$1" >>"%s"\nexec "%s" "$@"\n' "$WORK/limits" "$realsleep" >"$WORK/stperl/sleep"
    chmod 755 "$WORK/stperl/perl" "$WORK/stperl/sleep"
    fstub "$FOK
echo \"\${STORE_HOOK_LIMIT-none}\" >'$WORK/told'
exec $realsleep 0.4"
    FBPATH=$WORK/stperl:$WORK/bin:$BASEPATH
    for st in 0 1 20 30 35 37 38 39 40 41 42 43 44 45 46 47 48 49 126 127 137 200 255; do
      echo "$st" >"$WORK/status"
      : >"$WORK/limits"
      : >"$WORK/told"
      case $st in 4[0-7]) lim=4.${st#4} ;; 200) lim= ;; *) lim=4.0 ;; esac
      if [ "$st" = 200 ]; then fcall 0 "$(fperl hook SessionStart)" hook SessionStart
      else fcall 0 'stub hook SessionStart' hook SessionStart; fi
      # (busybox ash runs its own sleep, not the PATH's)
      case $SUT in *busybox*) ;; *) fwant "the limit after status $st" "$(head -n 1 "$WORK/limits")" "$lim" ;; esac
      fwant "the limit told after status $st" "$(cat "$WORK/told")" "$lim"
    done
    : >"$WORK/limits"
    fcall 0 'stub hook SessionStart --page 1' hook SessionStart --page 1
    case $SUT in *busybox*) ;; *) fwant 'the limit without a probe' "$(head -n 1 "$WORK/limits")" 4.7 ;; esac
    fwant 'the limit told without a probe' "$(cat "$WORK/told")" 4.7
    mkdir -p "${MK%/*}"
    : >"$MK"
    for st in 0 40 47 127; do
      echo "$st" >"$WORK/status"
      fcall 0 "$(fperl hook SessionStart)" hook SessionStart
    done
    FBPATH=
    fend
  fi
  if fcase fallback-tenths; then
    # the tenths the probe says are left follow the time the file took: about 0.1 s and about 0.4 s
    PB=$B/scripts/native-probe.pl
    ftenths() {
      fstub 'sleep 0.1; exit 64'
      "$REALPERL" "$PB" probe "$FH" ".local/state/$NAME" "$BR/scripts/native/stub.sh" '' 47
      st1=$?
      fstub 'sleep 0.4; exit 64'
      "$REALPERL" "$PB" probe "$FH" ".local/state/$NAME" "$BR/scripts/native/stub.sh" '' 47
      st2=$?
      if [ "$st1" -lt 43 ] || [ "$st1" -gt 46 ]; then FBAD="$FBAD; after 0.1 s: $st1, want 43 to 46"; fi
      if [ "$st2" -lt 40 ] || [ "$st2" -gt 43 ]; then FBAD="$FBAD; after 0.4 s: $st2, want 40 to 43"; fi
      [ $((st1 - st2)) -ge 2 ] || FBAD="$FBAD; $st1 and $st2 do not follow the time"
    }
    ftries ftenths
    fend
  fi
  if fcase fallback-compaction-child; then
    # the slowest good probe, then a compaction's start whose own 3.5 s end with a child that ignores
    # TERM: the helpers wait 0.3 s for it before KILL. The text arrives whole
    mkdir -p "$WORK/leastperl"
    least=$((47 - $(sed -n 's/^our \$LIMIT_DS = \([0-9]*\);.*/\1/p' "$B/scripts/native-probe.pl")))
    printf '#!/bin/sh\ncase $1 in */native-probe.pl) exit %s ;; esac\nexec "%s" "$@"\n' "$least" "$WORK/bin/perl" >"$WORK/leastperl/perl"
    chmod 755 "$WORK/leastperl/perl"
    fstub "$FOK
( trap '' TERM; exec sleep 6 ) >/dev/null 2>&1 &
c=\$!
echo \$c >'$WORK/stubborn-child'
sleep 3.5
kill -TERM \$c
sleep 0.3
kill -KILL \$c
: >'$WORK/stubborn-child'
echo whole"
    # a try that was cut short left the child's number there: the child goes before the next step
    fchild() {
      : >"$WORK/stubborn-child"
      fquick
      c=$(cat "$WORK/stubborn-child")
      [ -z "$c" ] || kill -KILL "$c" 2>/dev/null
    }
    FBPATH=$WORK/leastperl:$WORK/bin:$BASEPATH
    ftries fchild
    FBPATH=
    fend
  fi
  if fcase fallback-unknown; then
    # a probe that did not finish says nothing (status 0) and leaves the marker as it is: no fork, its own
    # time over before the file's (the modules load slowly), no such file
    mkdir -p "${MK%/*}" "$WORK/slowinc"
    echo 'package Cwd; select undef, undef, undef, 0.5; sub realpath { $_[0] } 1;' >"$WORK/slowinc/Cwd.pm"
    fstub 'exec sleep 30'
    sleep 1.1
    : >"$MK"
    : >"$MK.gone"
    PB=$B/scripts/native-probe.pl
    "$REALPERL" -e 'BEGIN { *CORE::GLOBAL::fork = sub () { undef } } my $f = shift; do $f; exit 99' "$PB" probe "$FH" ".local/state/$NAME" "$BR/scripts/native/stub.sh" '' 47
    fwant 'status without a fork' "$?" 0
    "$REALPERL" "-I$WORK/slowinc" "$PB" probe "$FH" ".local/state/$NAME" "$BR/scripts/native/stub.sh" '' 47
    fwant 'status when its time ends first' "$?" 0
    "$REALPERL" "$PB" probe "$FH" ".local/state/$NAME" "$BR/scripts/native/stub.sh.gone" '' 47
    fwant 'status of a file that is gone' "$?" 0
    { [ -f "$MK" ] && [ -f "$MK.gone" ]; } || FBAD="$FBAD; a marker is gone"
    "$REALPERL" "$PB" probe "$FH" ".local/state/$NAME" "$BR/scripts/native/stub.sh" '' 47
    fwant 'status of the file that hangs' "$?" 200
    fend
  fi
  if fcase fallback-old-perl; then
    # a perl that cannot run the probe (older than 5.28: it ends with 0 at once) leaves the hook its own time
    mkdir -p "$WORK/oldperl"
    printf '#!/bin/sh\ncase $1 in */native-probe.pl) exit 0 ;; esac\nexec "%s" "$@"\n' "$WORK/bin/perl" >"$WORK/oldperl/perl"
    chmod 755 "$WORK/oldperl/perl"
    fstub "$FOK
sleep 3.75
echo whole"
    FBPATH=$WORK/oldperl:$WORK/bin:$BASEPATH
    ftries fquick
    FBPATH=
    fend
  fi
  if fcase fallback-slow-then-perl; then
    # a probe that hangs, then a Perl that takes 3.3 s: its output is out before the 5 s are over
    mkdir -p "$WORK/slowperl"
    printf '#!/bin/sh\ncase $1 in */native-probe.pl) ;; *) sleep 3.3 ;; esac\nexec "%s" "$@"\n' "$WORK/bin/perl" >"$WORK/slowperl/perl"
    chmod 755 "$WORK/slowperl/perl"
    if [ -z "$(now_ms)" ]; then skip "$FID" "no clock here"
    else
      fstub 'exec sleep 30'
      fslow() { ftook 5000 0 "$(fperl hook SessionStart)" hook SessionStart; }
      FBPATH=$WORK/slowperl:$WORK/bin:$BASEPATH
      ftries fslow
      FBPATH=
      fend
    fi
  fi
  if fcase fallback-stray; then
    # a store_s in the environment names a process of someone else, and is never signalled; no sleep
    # of a probe or a watchdog outlives its hook. The windows are short, so many starts
    mkdir -p "$WORK/slbin"
    realsleep=$(PATH=$BASEPATH command -v sleep)
    printf '#!/bin/sh\necho $$ >>"%s"\nexec %s "$@"\n' "$WORK/sleeps" "$realsleep" >"$WORK/slbin/sleep"
    chmod 755 "$WORK/slbin/sleep"
    fstub "$FOK"
    "$realsleep" 300 &
    victim=$!
    n=0 stray=0
    while [ "$n" -lt 50 ]; do
      n=$((n + 1))
      : >"$WORK/sleeps"
      # shellcheck disable=SC2046
      runl "$B" '{}' PATH="$WORK/slbin:$WORK/bin:$BASEPATH" HOME="$FH" store_s="$victim" store_p0="$victim" store_pp="$victim" store_pt="$victim" STORE_TEST_MODE=1 STORE_TEST_UNAME="$FU" STORE_NATIVE_SUBS=hook $(sut) "$B/scripts/$NAME-store" hook SessionStart
      if [ -s "$WORK/err" ]; then ERR="stderr $ERR"; fi
      fwant 'the hook' "$RC$OUT$ERR" '0stub hook SessionStart'
      while read -r q; do if alive "$q"; then stray=$((stray + 1)); fi; done <"$WORK/sleeps"
      alive "$victim" || break
    done
    alive "$victim" || FBAD="$FBAD; the process store_s names was ended at start $n"
    kill "$victim" 2>/dev/null
    wait "$victim" 2>/dev/null
    fwant 'sleeps left behind' "$stray" 0
    fend
  fi
  if fcase fallback-cost; then
    # external commands (counted on the PATH): a call that is no main session start runs none for this,
    # with a marker or without; a main session start runs one perl
    mkcount
    fstub "$FODD"
    fcost() {   # fcost <want log> <args...>
      fc=$1
      shift
      : >"$WORK/count.log"
      FBPATH=$WORK/count:$WORK/bin:$BASEPATH
      fcall 0 "$FCOUT" "$@"
      FBPATH=
      fwant "commands of $*" "$(sed 's/^perl .*/perl/' "$WORK/count.log" | grep -v '^sleep ' | tr '\n' ' ')" "$fc"
    }
    FCOUT='stub publish' fcost '' publish
    FCOUT='stub hook Stop' fcost '' hook Stop
    FCOUT='stub hook SessionStart --page 1' fcost '' hook SessionStart --page 1
    fcall 0 "$(fperl hook SessionStart)" hook SessionStart
    FCOUT='' fcost 'perl ' publish
    sleep 1.1
    fstub "$FOK"
    FCOUT='stub hook SessionStart' fcost 'perl ' hook SessionStart
    fend
  fi
  if fcase fallback-switch; then
    # STORE_HELPER=perl probes nothing and gives no reason, a forced native call reads no marker
    fstub "$FODD"
    fcall 0 "$(fperl hook SessionStart)" hook SessionStart
    FENV=STORE_HELPER=perl
    fcall 0 "perl $B/helper/main.pl hook SessionStart fallback=
stdin={}" hook SessionStart
    FENV=STORE_HELPER=native
    fcall 0 'stub hook SessionStart' hook SessionStart
    FENV=
    fstarts 'probe hook '
    fend
  fi
  if fcase fallback-term; then
    # TERM while the probe waits: exit 0, nothing printed, nothing left
    fstub "echo \$\$ >'$WORK/probed'
exec sleep 30"
    ( cd "$WORK" && newpg env -i PATH="$WORK/bin:$BASEPATH" HOME="$FH" STORE_TEST_MODE=1 STORE_TEST_UNAME="$FU" STORE_NATIVE_SUBS=hook $SUT "$B/scripts/$NAME-store" hook SessionStart ) </dev/null >"$WORK/out" 2>"$WORK/err" &
    pid=$!
    n=0
    while [ ! -s "$WORK/probed" ] && [ "$n" -lt 50 ]; do sleep 0.1; n=$((n + 1)); done
    kill -TERM "$pid" 2>/dev/null
    wait "$pid"
    fwant 'exit code' "$?" 0
    sleep 0.3
    group_left fallback-term "$pid"
    fwant 'processes left' "$left" 0
    if alive "$(cat "$WORK/probed")"; then FBAD="$FBAD; the probed file still runs"; fi
    if [ -s "$WORK/out" ] || [ -s "$WORK/err" ]; then FBAD="$FBAD; output [$(cat "$WORK/out" "$WORK/err")]"; fi
    fstarts 'probe '
    fend
  fi
}

# missing-row-*: the row goes to a new file or this user's own regular one, never through a link; one
# that cannot be written leaves stderr empty
missing_rows() {
  MR=$WORK/mr
  mkplugin "$MR"
  mv "$MR/helper/main.pl" "$MR/helper/main.pl.gone"
  mkdir "$WORK/row-logs"
  RF=$WORK/row-logs/11111111-2222-4333-8444-555555555555.classic.jsonl
  row() {
    # shellcheck disable=SC2046
    runl "$MR" '{"session_id":"11111111-2222-4333-8444-555555555555"}' CLAUDE_PLUGIN_OPTION_LOG_DIR="$WORK/row-logs" $(sut) "$MR/scripts/$NAME-store" hook Stop
  }
  if want missing-row-link; then
    echo keep >"$WORK/row-target"
    ln -s "$WORK/row-target" "$RF"
    row
    r1="$RC$OUT$(cat "$WORK/row-target")"
    [ ! -s "$WORK/err" ] || r1="$r1 stderr $ERR"
    mv "$RF" "$WORK/row-link"
    row
    row
    n=$(grep -c helper_runtime_missing "$RF")
    if [ ! -h "$WORK/row-link" ]; then skip missing-row-link "ln -s makes no link here"
    elif [ "$r1" = 0keep ] && [ "$n" = 2 ]; then ok missing-row-link
    else nok missing-row-link "with a link in the row's place: rc, output and its target [$r1], want [0keep]; then $n rows in a new file, want 2"; fi
    rm -f "$RF"
  fi
  if want missing-row-unwritable; then
    echo keep >"$RF"
    chmod 400 "$RF"
    if [ "$(id -u)" = 0 ]; then skip missing-row-unwritable "root writes everywhere"
    else
      row
      if [ "$RC" = 0 ] && [ -z "$OUT" ] && [ ! -s "$WORK/err" ] && [ "$(cat "$RF")" = keep ]; then ok missing-row-unwritable
      else nok missing-row-unwritable "rc $RC out [$OUT] err [$ERR] file [$(cat "$RF")]"; fi
    fi
    rm -f "$RF"
  fi
}

# drive-*: a folder with a drive. Under Git Bash DW is $WORK/drive as C:\... and the launcher must use that
# folder; anywhere else the same words name no absolute folder, and nothing may land under the folder the
# call runs in.
drives() {
  D=$WORK/drive DH=$WORK/drive-home
  DS=11111111-2222-4333-8444-555555555555
  mkplugin "$D/p"
  mkdir -p "$DH" "$D/cwd"
  manifest "$D/p" '* exe stub.sh'
  stub "$D/p" stub.sh 'echo "stub $*"'
  if DW=$(cygpath -w "$D" 2>/dev/null) && [ -n "$DW" ]; then DWIN=1; else DWIN= DW='C:\drive'; fi
  DM=$(printf '%s' "$DW" | tr '\\' /)
  # dcall <env assignment> <args...>: one call in $D/cwd
  dcall() {
    de=$1
    shift
    # shellcheck disable=SC2046
    ( cd "$D/cwd" && printf '{"session_id":"%s"}' "$DS" | env -i PATH="$WORK/bin:$BASEPATH" HOME="$DH" "$de" STORE_TEST_MODE=1 \
      STORE_TEST_UNAME='Darwin 23.6.0 arm64' STORE_NATIVE_SUBS="${DSUBS-}" $(sut) "$D/p/scripts/$NAME-store" "$@" ) >"$WORK/out" 2>"$WORK/err"
    RC=$?
    OUT=$(cat "$WORK/out")
    if [ "$RC" != 0 ] || [ -s "$WORK/err" ]; then bad="$bad $de: rc $RC err [$(cat "$WORK/err")];"; fi
  }
  dend() {
    [ -z "$(ls -A "$D/cwd")" ] || bad="$bad made in the call's folder: $(ls -A "$D/cwd");"
    if [ -z "$bad" ]; then ok "$1"; else nok "$1" "$bad"; fi
  }
  if want drive-row; then
    bad='' n=0
    mv "$D/p/helper/main.pl" "$D/main.gone"
    for v in LOG_DIR HANDOFF_ROOT XDG_STATE_HOME; do
      for w in "$DW" "$DM"; do
        n=$((n + 1))
        case $v in
          LOG_DIR) e="CLAUDE_PLUGIN_OPTION_$v=$w/é row $n" f="$D/é row $n" else= ;;
          HANDOFF_ROOT) e="CLAUDE_PLUGIN_OPTION_$v=$w/row $n" f="$D/row $n/.watch" else=$DH/.local/state/$NAME/handoffs/.watch ;;
          # (the Perl helper takes an XDG_STATE_HOME that starts with / alone, so the launcher does too)
          *) e="$v=$w/row $n" f=$DH/.local/state/$NAME/handoffs/.watch else=$f ;;
        esac
        [ -n "$DWIN" ] || f=$else
        rm -rf "$DH/.local"
        dcall "$e" hook Stop
        [ -z "$OUT" ] || bad="$bad $e: out [$OUT];"
        if [ -n "$f" ]; then [ -f "$f/$DS.classic.jsonl" ] || bad="$bad $e: no row in $f;"; fi
      done
    done
    mv "$D/main.gone" "$D/p/helper/main.pl"
    dend drive-row
  fi
  # the launcher's own function alone: it reads a path and writes nothing
  { sed -n '/^store_posix() {/,/^}/p' "$LAUNCHER"; echo 'store_posix "$1"; printf "%s" "$store_p"'; } >"$WORK/posix.sh"
  if want drive-absent; then
    # a drive that is not there: the path stays as it is, and no word about it. The letter is one that
    # this machine has no drive for
    bad='' dl=
    for l in Q R S T U V W X Y Z P O N M L K J I H G; do
      if [ ! -e "$l:/" ] && ! (cd "$l:/") 2>/dev/null; then dl=$l; break; fi
    done
    if [ -z "$dl" ]; then skip drive-absent "a drive stands behind every letter here"
    else
      for w in "$dl:\\logs" "$dl:/logs" "$dl:\\"; do
        # shellcheck disable=SC2046
        have=$($(sut) "$WORK/posix.sh" "$w" 2>&1)
        [ "$have" = "$w" ] || bad="$bad $w: [$have];"
      done
      dend drive-absent
    fi
  fi
  if want drive-root; then
    # the root of a drive
    bad=
    for w in 'C:\' 'C:/'; do
      # shellcheck disable=SC2046
      have=$($(sut) "$WORK/posix.sh" "$w" 2>&1)
      if [ -n "$DWIN" ]; then have=${have%/} want=$(cd C:/ && pwd -P); else want=$w; fi
      [ "$have" = "$want" ] || bad="$bad $w: [$have], want [$want];"
    done
    dend drive-root
  fi
  if want drive-pages; then
    # the rulings pages at their default, no settings file: the hook ends in the launcher (HOOK-9), but
    # not for a config folder it cannot read as an absolute one
    bad=''
    for w in "$DW" "$DM"; do
      dcall "CLAUDE_CONFIG_DIR=$w/no-settings" hook UserPromptSubmit
      case $DWIN:$OUT in 1:|:perl*) ;; *) bad="$bad CLAUDE_CONFIG_DIR=$w/no-settings: out [$OUT];" ;; esac
      mkdir -p "$D/set"
      echo '{"rulings_pages":true}' >"$D/set/settings.json"
      dcall "CLAUDE_CONFIG_DIR=$w/set" hook UserPromptSubmit
      case $OUT in perl*) ;; *) bad="$bad CLAUDE_CONFIG_DIR=$w/set: out [$OUT];" ;; esac
    done
    dend drive-pages
  fi
  if want drive-marker; then
    if [ -z "$REALPERL" ]; then skip drive-marker "no perl to ask the file"
    else
      bad='' n=0
      DSUBS='hook publish'
      printf '#!/bin/sh\n[ $# -gt 0 ] || exit 1\necho "stub $*"\n' >"$D/p/scripts/native/stub.sh"
      for w in "$DW" "$DM"; do
        n=$((n + 1))
        mkdir -p "$D/state$n"    # the state home must exist for the marker
        rm -rf "$DH/.local"
        dcall "XDG_STATE_HOME=$w/state$n" hook SessionStart
        case $OUT in perl*) ;; *) bad="$bad $w: session start [$OUT];" ;; esac
        dcall "XDG_STATE_HOME=$w/state$n" publish
        case $OUT in perl*) ;; *) bad="$bad $w: publish [$OUT];" ;; esac
        [ -d "$DH/.local/state/$NAME/native" ] || bad="$bad $w: no marker in the home;"
      done
      DSUBS=
      dend drive-marker
    fi
  fi
}

# drive-state: a Windows target's native helper gets XDG_STATE_HOME as the launcher has it. Git Bash turns a
# variable's /c/x into C:/x for a Windows program, so it is told to leave this one; a caller's own list stays,
# and on other targets nothing is added. What a Windows program then reads: tools/native-pc-check state-home.
drive_state() {
  want drive-state || return 0
  bad=''
  printf '#!/bin/sh\necho "$XDG_STATE_HOME|${MSYS2_ENV_CONV_EXCL-none}"\n' >"$D/p/scripts/native/stub.sh"
  # dstate <uname> <the caller's list or -> <want>
  dstate() {
    dx=
    [ "$2" = - ] || dx=MSYS2_ENV_CONV_EXCL=$2
    for c in status 'hook Stop'; do
      # shellcheck disable=SC2046,SC2086
      have=$(env -i PATH="$WORK/bin:$BASEPATH" HOME="$DH" XDG_STATE_HOME=/c/state PROCESSOR_ARCHITECTURE=AMD64 ${dx:+"$dx"} \
        STORE_TEST_MODE=1 STORE_TEST_UNAME="$1" STORE_HELPER=native $(sut) "$D/p/scripts/$NAME-store" $c </dev/null 2>&1)
      [ "$have" = "$3" ] || bad="$bad $1 $2 $c: [$have], want [$3];"
    done
  }
  dstate 'MINGW64_NT-10.0-22631 3.5.4 x86_64' - '/c/state|XDG_STATE_HOME'
  dstate 'MINGW64_NT-10.0-22631 3.5.4 x86_64' 'FOO;BAR_' '/c/state|XDG_STATE_HOME;FOO;BAR_'
  dstate 'Linux 6.8.0 x86_64' - '/c/state|none'
  dstate 'Darwin 23.6.0 arm64' FOO '/c/state|FOO'
  if [ -z "$bad" ]; then ok drive-state; else nok drive-state "$bad"; fi
}

# section <prefix>: run a section when --only is unset, matches its prefix, or starts with it
section() {
  [ -z "$ONLY" ] || printf '%s\n' "$1" | grep -E -q "$ONLY" || case $ONLY in "$1"*|"^$1"*) true ;; *) false ;; esac
}
section targets && targets
section manifest && manifests
section crash && crash
section fallback && fallbacks
section forks && forks
section switch && switches
section record && records
section stage && stages
section link && links
section missing && { missings; missing_rows; }
section drive && { drives; drive_state; }
section parent && parents
echo "# passed $PASS, failed $FAILS, skipped $SKIPS"
if [ "$((PASS + FAILS + SKIPS))" = 0 ]; then echo "shim-suite.sh: --only '$ONLY' selects no case" >&2; exit 2; fi
[ "$FAILS" = 0 ]
