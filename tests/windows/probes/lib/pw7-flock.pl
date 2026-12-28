#!/usr/bin/perl
# tests/windows/probes/lib/pw7-flock.pl: P-W7's MSYS Perl side (helper port probe kit; PROBES.md).
# run-probes.ps1 runs it with Git for Windows' perl (the one the shipped helper runs under) against
# a lock file in its own output folder. It starts no program.
#   try  FILE                  flock(LOCK_EX | LOCK_NB) once: prints "got" or "blocked: <errno text>"
#   hold FILE SECONDS READY    flock(LOCK_EX), writes "held <pid>" to READY, sleeps, prints "released"
#   pid                        prints perl_msys_pid=$$ and perl_win_pid=(/proc/$$/winpid)
#   version                    prints perl_version=$^V
# It opens only FILE (append, for the lock), READY (written) and /proc/$$/winpid (read), and
# deletes, renames and loads nothing (structure_test.py holds it to that).
use strict;
use warnings;
use Fcntl qw(:flock);

my ($mode, $file, $secs, $ready) = @ARGV;
$mode = '' unless defined $mode;
if ($mode eq 'pid') {
    my $w = 'none';
    if (open(my $p, '<', "/proc/$$/winpid")) { $w = <$p>; chomp $w; close $p }
    print "perl_msys_pid=$$\nperl_win_pid=$w\n";
    exit 0;
}
if ($mode eq 'version') {
    print "perl_version=$^V\n";
    exit 0;
}
die "usage: pw7-flock.pl try FILE | hold FILE SECONDS READY | pid | version\n" unless defined $file;
open(my $fh, '+>>', $file) or die "open $file: $!\n";
if ($mode eq 'try') {
    print flock($fh, LOCK_EX | LOCK_NB) ? "got\n" : "blocked: $!\n";
    exit 0;
}
if ($mode eq 'hold') {
    flock($fh, LOCK_EX) or die "flock $file: $!\n";
    open(my $r, '>', $ready) or die "open $ready: $!\n";
    print $r "held $$\n";
    close $r;
    sleep($secs || 8);
    print "released\n";
    exit 0;
}
die "pw7-flock.pl: unknown mode '$mode'\n";
