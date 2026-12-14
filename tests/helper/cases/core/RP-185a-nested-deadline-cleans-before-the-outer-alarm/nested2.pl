# nested2.pl: rulingspages::deadline run inside another (RP-185a). An inner deadline that its own time cut cleans up
# first (it removes this process's temp files a cut write left); only then does the outer deadline get its alarm back,
# or, with none of its time left, stop in its own scope. The folder the cleanup reads is a seam here: the inner's
# cleanup reads one folder, slowly, and the outer's another, so a cleanup the outer's alarm cut shows as files left, and
# an alarm its eval swallowed shows as the outer's code running on after the inner returned. Invented values only.
use strict;
use warnings;
use util;
use rulingspages;
$| = 1;
sub spin { my $ms = shift; my $t = util::clock_ms(); 1 while util::clock_ms() - $t < $ms }
my $T = "$ENV{TMPDIR}/rp185a-$$";
mkdir $T or die "mkdir: $!";
my ($A, $B) = ("$T/a", "$T/b");
mkdir $_ or die "mkdir: $!" for $A, $B;
our ($K, $SLOW) = (0, 0);
{
    no warnings 'redefine';
    *rulingspages::_dir = sub { my $k = $K++; spin($SLOW) if $k == 0 && $SLOW; return $k == 0 ? $A : $B };
}
sub left { opendir(my $dh, $A) or die "opendir: $!"; my $n = grep { /\.tmp-/ } readdir $dh; closedir $dh; return $n }
sub form {
    my ($name, $outer, $slow, $after) = @_;
    my %out;
    my ($ranon, $files, $cut) = (0, 0, 0);
    for my $i (1 .. 10) {
        ($K, $SLOW) = (0, $slow);
        for my $n (0 .. 199) { open(my $fh, '>', sprintf('%s/w.tmp-%d-%04x', $A, $$, $n)) or die "open: $!"; close $fh }
        my $on = 0;
        my $t0 = util::clock_ms();
        my (undef, $err) = rulingspages::deadline($outer, sub {
            rulingspages::deadline(10, sub { spin(50); return 1 });
            $on = 1;
            spin($after);
            return 1;
        });
        $cut++ if util::clock_ms() - $t0 < 1500;
        $out{ $err // 'ok' }++;
        $ranon++ if $on;
        $files += left();
        unlink glob("$A/*"), glob("$B/*");
        spin(1);
    }
    printf "%s: %s, files left %d, ran on %d, cut %d\n", $name, join(' ', map { "$_ $out{$_}" } sort keys %out), $files, $ranon, $cut;
}
# the inner's cleanup outlasts the outer's time: it runs whole, then the outer stops
form('slow', 100, 300, 400);
# control: a quick cleanup; the outer gets its alarm back and cuts its own code at its time (well before the 2,000 ms of
# work end, so the bound holds under load)
form('quick', 300, 0, 2000);
rmdir $A; rmdir $B; rmdir $T;
