# nested.pl: rulingspages::deadline run inside another (RP-175a). Each form prints its outcome and whether the outer
# deadline cut its code at its time ("cut") or the code ran to its end ("ran"); a cut comes well before the 2,000 ms
# sleep ends, so the bound below holds under load. Invented values only.
use strict;
use warnings;
use util;
use rulingspages;
my $BOUND = 1500;
sub form {
    my ($name, $outer_ms, $inner_ms, $inner_sleep, $after_sleep) = @_;
    my $t0 = util::clock_ms();
    my $inner = '-';
    my (undef, $err) = rulingspages::deadline($outer_ms, sub {
        my (undef, $ie) = rulingspages::deadline($inner_ms, sub { util::sleep_ms($inner_sleep) if $inner_sleep; return 1 });
        $inner = $ie // 'ok';
        util::sleep_ms($after_sleep) if $after_sleep;
        return 1;
    });
    my $took = util::clock_ms() - $t0;
    # (the inner deadline that ends at the outer's time and the outer one fire together: which of the two the process
    # meets first is the scheduler's pick, so the inner outcome reads by form: `ok` when its code ran to its end, else
    # `cut`, whether its own deadline or the outer one stopped it)
    $inner = 'cut' if $inner ne 'ok';
    printf "%s: outer %s, inner %s, %s\n", $name, $err // 'ok', $inner, $took < $BOUND ? 'cut' : 'ran';
}
# the inner deadline returns at once, then the outer code runs past the outer's time
form('after', 300, 5000, 0, 2000);
# the inner deadline is longer than the outer's time left: it ends at the outer's time
form('longer', 300, 5000, 2000, 0);
# control: no inner deadline's code runs long, the outer code ends in time
form('quick', 3000, 1000, 0, 0);
