# dl9.pl <helper lib> <tmp dir> <MB> <ms...>: the unfiled count with no deadline, then under rulingspages::deadline(ms)
# for each ms (the wrapper PostCompact and publish use). Invented transcript: three owner rulings, the second with a
# large pasted build log. Prints the count, read flag and pending times, or the miss. (Verdict 8's dl8.pl sweep, round 9.)
use strict; use warnings;
my ($lib, $tmp, $mb, @ms) = @ARGV;
unshift @INC, $lib;
for my $m (qw(util jsonc sha ctx spec settings paths roots log rc identity lock nonce git gsd queue bucket frontmatter detect assemble secrets evidence
              dispatch transcript scope sessions sidecar idrange ledger copies rulings rulingspages rulingshealth handoffread measure checkpoint sweep reconcile orphans keyset resumeblock args)) { require "$m.pm" }
(my $hd = $lib) =~ s{/lib\z}{};
ctx::init($hd);
my $sid = '7a7a7a7a-1111-4222-8333-444455556666';
rc::init(sid => $sid, writer => 'helper');
my $dir = "$tmp/dl9-$$";
mkdir $dir;
my $t = "$dir/t.jsonl";
open my $fh, '>', $t or die;
my $n = 0;
my $row = sub {
    my ($role, $hm, $text) = @_;
    $n++;
    my %r = (type => $role, sessionId => $sid, timestamp => "2026-10-21T$hm+03:00", uuid => "u-$n",
             message => { role => $role, content => ($role eq 'user' ? $text : [ { type => 'text', text => $text } ]) });
    $r{origin} = { kind => 'human' } if $role eq 'user';
    print $fh jsonc::encode(\%r), "\n";
};
my $log = join('', map { sprintf("sorrel build step %06d ok in 12 ms on worker plover-%02d\n", $_, $_ % 17) } 1 .. int($mb * 1024 * 1024 / 52));
$row->('user', '09:00:00', 'keep the sorrel drive at 30 GB');
$row->('assistant', '09:00:10', 'Noted.');
$row->('user', '09:01:00', "never wipe the tansy cache\nhere is the build log:\n$log");
$row->('assistant', '09:01:10', 'Noted.');
$row->('user', '09:02:00', 'always tag the hornbeam reports with the week');
$row->('assistant', '09:02:10', 'Noted.');
close $fh;
my $show = sub { my ($u) = @_; sprintf('count=%d read=%d pending=%s', $u->{count}, $u->{read} ? 1 : 0, join(',', map { substr($_->{at}, 11, 5) } @{ $u->{pending} })) };
my $t0 = util::clock_ms();
my $u = rulingshealth::unfiled($sid, $t, undef);
printf "NODEADLINE %s (%d ms, %.1f MB)\n", $show->($u), util::clock_ms() - $t0, (-s $t) / 1048576;
for my $ms (@ms) {
    my $t1 = util::clock_ms();
    my ($r, $err) = rulingspages::deadline($ms, sub { return rulingshealth::unfiled($sid, $t, undef) });
    my $el = util::clock_ms() - $t1;
    if (defined $err) { printf "ms=%-4d ABANDONED err=%s (%d ms)\n", $ms, $err, $el }
    else { printf "ms=%-4d FINISHED %s (%d ms)%s\n", $ms, $show->($r), $el, $el > $ms ? ' LATE' : '' }
}
unlink $t; rmdir $dir;
