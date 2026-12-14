# nested1.pl: rulingspages::deadline run inside another, every rep in ONE process, as a hook runs its deadlines in
# sequence (RP-181a, VERDICT-24 must-fix 4). An inner deadline that returns with none of the outer's time left must
# never leave a timer that rings after the outer deadline returned: the process must not die by SIGALRM, and no
# `rulings-deadline` may escape an outer deadline. Each form prints its outer outcomes; exit 0 means every rep ended in
# its own deadline. Invented values only (outer, inner, work in ms).
use strict;
use warnings;
use util;
use rulingspages;
$| = 1;
sub spin { my $ms = shift; my $t = util::clock_ms(); 1 while util::clock_ms() - $t < $ms }
for my $f ([5, 50, 25], [2, 50, 25], [20, 20, 25], [50, 50, 60], [50, 400, 1]) {
    my ($outer, $inner, $work) = @$f;
    my %out;
    for my $i (1 .. 60) {
        my (undef, $err) = rulingspages::deadline($outer, sub {
            rulingspages::deadline($inner, sub { spin($work); return 1 });
            return 1;
        });
        $out{ $err // 'ok' }++;
        spin(1);
    }
    printf "%d/%d/%d: %s\n", $outer, $inner, $work, join(' ', map { "$_ $out{$_}" } sort keys %out);
}
