#!/usr/bin/perl
# tests/windows/kit/msys-owner.pl: the kit's x-step x-msys-owner (tests/windows/kit/x-steps.json).
# Does Git for Windows' perl compare file owners on the PC? The native helper counts the kit's
# test-stage marker only when the user running the steps owns it (plat::fs::owned_by_me), so an
# elevated unpack, whose new files the Administrators group can own, turns its test switches off.
# MSYS Perl's testgate is expected to be looser on the kit's noacl mounts, where Cygwin's stat is
# said to report the caller as every file's owner; then the Perl steps would keep their switches
# after an elevated unpack and the native ones lose them. The runbook's hand check for that was
# `perl -e 'print +(lstat "C:/Windows/System32/kernel32.dll")[4], " $<\n"'` in Git Bash: two equal
# numbers mean MSYS compares no owners there. This prints the same numbers as a kit step, so the
# answer comes back in the zip.
#
# Prints, and always exits 0 once it has run (a fact, not a test):
#   perl: <version> <osname>; uid <$<> euid <$>>
#   owner: kernel32.dll: uid <N> | not found here
#   owner: this script: uid <N>            (a kit file, as the unpack made it)
#   verdict: equal | differ | none
# equal: Perl gives a file Windows' TrustedInstaller owns the caller's own uid, so MSYS compares no
# owners there; differ: it gives that file an owner of its own; none: no kernel32.dll (not Windows).
# ASCII source, core Perl only (no module beyond strict and warnings).
use strict;
use warnings;

my $sys = 'C:/Windows/System32/kernel32.dll';
printf "perl: %s %s; uid %s euid %s\n", $], $^O, $<, $>;
my @st = lstat $sys;
print "owner: kernel32.dll: ", (@st ? "uid $st[4]" : "not found here"), "\n";
my @me = lstat $0;
print "owner: this script: ", (@me ? "uid $me[4]" : "not found ($!)"), "\n";
print "verdict: ", (!@st ? "none" : $st[4] == $< ? "equal" : "differ"), "\n";
exit 0;
