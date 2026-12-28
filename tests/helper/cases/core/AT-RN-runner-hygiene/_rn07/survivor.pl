#!/usr/bin/perl
# AT-RN-07's survivor: survivor.pl DIR TO SETSID. Ignores INT, TERM and HUP (with SETSID 1 it
# first leaves its session: fork, then setsid in the child), waits until a folder DIR/d<N> has
# lost an entry (the removal of the work dirs has begun there), then renames DIR to DIR.x and
# puts a link DIR -> TO in its place. Gives up after 60 s.
use strict;
use warnings;
use POSIX ();
my ($dir, $to, $setsid) = @ARGV;
$SIG{$_} = 'IGNORE' for qw(INT TERM HUP);
if ($setsid) {
    my $p = fork();
    exit 0 if !defined $p || $p;
    POSIX::setsid();
}
my $t0 = time;
while (time - $t0 < 60) {
    for my $i (1 .. 20) {
        opendir(my $dh, "$dir/d$i") or next;
        my $n = () = readdir $dh;
        closedir $dh;
        next if $n >= 202;
        rename($dir, "$dir.x") or exit 4;
        symlink($to, $dir) or exit 5;
        exit 0;
    }
    select(undef, undef, undef, 0.002);
}
exit 0;
