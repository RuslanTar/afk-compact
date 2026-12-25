# The helper's short waits end by the clock, not by a count of sleeps: a busy system stretches each
# sleep, and 15 sleeps of 20 ms once made the 300 ms between TERM and KILL 1.5 s. A child perl
# runs the waits on a clock of its own, which only the sleeps move (each by what it asks for, or by
# more), so the times below are exact on any machine.
#   term-<ms>: util::run stops a command that ignores TERM; KILL comes 300 ms after TERM, or at the
#     end of the one sleep that passes them, never sooner.
#   group, group-early: the command itself ends in the last sleep, or in the first; a process it
#     started ignores TERM: the group still gets KILL at the end, and that process ends.
#     (Each of the two holds the flock of a file of its own, so its end shows with no `ps`.)
#   clean: the whole group ends on TERM: no KILL.
#   closed, closed-3: the command closes its stdout and runs on: the time limit holds for its end
#     too; one that ends within it gives its exit code.
#   stdin, stdin-cat: a command that never reads a stdin larger than a pipe is stopped at the time
#     limit; one that answers while it reads gets all of it.
#   cut, back: poll with sleeps that a signal cuts to 5 ms each, and with a clock set back in each
#     sleep; signal: sleep_ms says whether a signal cut it.
#   coarse-<phase>-<ms>: without Time::HiRes, the time of day counting whole seconds and starting at
#     that part of one: KILL never sooner than 300 ms, and at most at the sleep that passes 310.
#   coarse-end: the same clock, 50 ms before a full second: a command with 500 ms that closes its
#     stdout after 90 ms and ends right after gives its exit code.
#   claim-<ms>: resumeblock::claim on a nonce whose winner wrote no channel yet: 500 ms, the same
#     way; claim-late: a channel written in the last sleep is still read.
use File::Temp ();
my %got;
my $dir = File::Temp->newdir;
my $code = <<'PERL';
use strict;
use warnings;
our ($T, $JUMP, @SENT) = (0, 100_000);    # the clock (ms), its step at each output; [signal, target, when]
BEGIN {
    *CORE::GLOBAL::kill = sub { my ($s, @p) = @_; push @SENT, [$s, $p[0], $T] if $s; return CORE::kill($s, @p) };
    # the command's time limit passes once its output says that its trap is set
    *CORE::GLOBAL::sysread = sub (*\$$;$) { my $n = CORE::sysread($_[0], ${ $_[1] }, $_[2], $_[3] // 0); $T += $JUMP if $n; return $n };
}
my ($lib, $dir) = @ARGV;
unshift @INC, $lib;
require $_ for qw(util.pm jsonc.pm rc.pm resumeblock.pm);
{
    local $SIG{ALRM} = sub { };
    alarm 1;
    my $cut = util::sleep_ms(60_000);
    print "signal=$cut,", util::sleep_ms(1), "\n";
}
no warnings 'redefine';
my ($step, $hook, $coarse) = (0);
{
    no warnings 'once';
    *util::_hires = sub { return $coarse ? 0 : 1 };
    *util::clock_ms = sub { return $coarse ? 1000 * int($T / 1000) : $T };
    *POSIX::times = sub { return int($T / 10) };
    *POSIX::sysconf = sub { return 100 };
    *util::sleep_ms = sub { $hook->() if $hook; $T += $_[0] < $step ? $step : $_[0]; return 1 };
    *rc::sid_dir = sub { return $dir };
}
my $stop = sub {
    my ($name, $child) = @_;
    @SENT = ();
    my $r = util::run([$^X, '-e', $child], timeout_ms => 60_000);
    my ($t) = grep { $_->[0] eq 'TERM' } @SENT;
    my ($k) = grep { $_->[0] eq 'KILL' && $_->[1] < 0 } @SENT;
    print "$name=$r->{timed_out},$r->{out},", ($k ? $k->[2] - $t->[2] : 'no KILL'), "\n";
};
# (each child ends by itself after a while, should no signal end it)
my $deaf = '$SIG{TERM} = "IGNORE"; syswrite(STDOUT, "up"); sleep 1 for 1 .. 60';
for my $s (0, 100, 700) { $step = $s; $stop->("term-$s", $deaf) }
# held(file) -> 1 while the process that took the file's flock runs
my $held = sub { open(my $f, '+<', $_[0]) or die "$_[0]: $!"; return flock($f, 2 | 4) ? 0 : 1 };
my $nap = sub { select(undef, undef, undef, $_[0]) };
for my $c (['group', 300, '', 'exit 0 if -e $go;'], ['group-early', 0, '$SIG{TERM} = "DEFAULT";', '']) {
    my ($name, $ready, $end);    # ready: before it says that it is up
    ($name, $step, $ready, $end) = @$c;
    my ($go, $lead, $desc) = map { "$dir/$name.$_" } qw(go lead desc);
    # in the first sleep the command ends (it stays a zombie until the helper reaps it)
    $hook = sub {
        open(my $w, '>', $go) or die "go: $!";
        close $w;
        for (1 .. 1200) { last unless $held->($lead); $nap->(0.05) }
        $nap->(0.1);
        undef $hook;
    };
    $stop->($name, "my (\$go, \$lead, \$desc) = ('$go', '$lead', '$desc');" . <<'KID' . "$ready syswrite(STDOUT, 'up'); for (1 .. 1200) { $end select(undef, undef, undef, 0.05) }");
$SIG{TERM} = "IGNORE";
sub mine { open(my $f, '>', $_[0]) or die; flock($f, 2) or die; return $f }
my $p = fork();
if (!$p) { my $f = mine($desc); open(my $u, '>', "$desc.up"); close $u; sleep 1 for 1 .. 60; exit 0 }
my $f = mine($lead);
select(undef, undef, undef, 0.02) until -e "$desc.up";
KID
    my $left = 1;
    for (1 .. 400) { $left = $held->($desc); last unless $left; $nap->(0.05) }
    print "$name-descendant=", ($left ? 'runs' : 'ended'), "\n";
}
$step = 0;
$hook = sub { $nap->(0.05) };
$stop->('clean', 'syswrite(STDOUT, "up"); sleep 1 for 1 .. 60');
undef $hook;
{
    # each command writes its file when it comes to its own end
    my $limit = sub {
        my ($name, $code, %o) = @_;
        my $r = util::run([$^X, '-e', "$code; open(my \$w, '>', '$dir/$name.end')"], timeout_ms => 60_000, %o);
        print "$name=$r->{timed_out},$r->{exit},", length $r->{out}, ',', (-e "$dir/$name.end" ? 'own end' : 'stopped'), "\n";
    };
    $limit->('closed', 'close STDOUT; sleep 1 for 1 .. 20');
    $hook = sub { $nap->(0.005) };
    $limit->('closed-3', 'close STDOUT; select(undef, undef, undef, 0.1); exit 3');
    undef $hook;
    $limit->('stdin', 'syswrite(STDOUT, "up"); sleep 1 for 1 .. 20', stdin => 'x' x 1048576);
    $JUMP = 0;
    $limit->('stdin-cat', 'alarm 20; while (sysread(STDIN, my $b, 65536)) { syswrite(STDOUT, $b) }', stdin => 'x' x 1048576);
    $JUMP = 100_000;
}
for my $c (['cut', 5, 0], ['back', -1000, 1]) {
    my ($name, $by, $whole) = @$c;
    my ($n, $t0) = (0, $T);
    local *util::sleep_ms = sub { $n++; $T += $by; return $whole };
    util::poll(300, 20, sub { $n > 1000 });
    print "$name=$n,", $T - $t0, "\n";
}
$coarse = 1;
for my $c ([0, 0], [950, 0], [0, 1000], [950, 1000], [950, 100]) {
    $step = $c->[1];
    $T = 1000 * int($T / 1000) + $c->[0];
    $stop->("coarse-$c->[0]-$c->[1]", $deaf);
}
{
    ($step, $JUMP) = (0, 90);
    $T = 1000 * int($T / 1000) + 950;
    my ($go, $lead) = ("$dir/end.go", "$dir/end.lead");
    $hook = sub {
        open(my $w, '>', $go) or die "go: $!";
        close $w;
        for (1 .. 1200) { last unless $held->($lead); $nap->(0.05) }
        $nap->(0.1);
        undef $hook;
    };
    my $r = util::run([$^X, '-e', "open(my \$f, '>', '$lead') or die; flock(\$f, 2) or die; syswrite(STDOUT, 'up'); close STDOUT;"
                                  . " for (1 .. 1200) { exit 3 if -e '$go'; select(undef, undef, undef, 0.05) }"], timeout_ms => 500);
    print "coarse-end=$r->{timed_out},$r->{exit},$r->{out}\n";
    undef $hook;
    $JUMP = 100_000;
}
$coarse = 0;
mkdir "$dir/resume-claimed" or die "mkdir: $!";
my $claim = sub {
    my ($name, $nonce) = @_;
    open(my $w, '>', "$dir/resume-claimed/$nonce") or die "claim file: $!";
    close $w;
    my $t0 = $T;
    print "$name=", join(',', resumeblock::claim('s', $nonce, 'prompt.submit'), $T - $t0), "\n";
};
for my $s (0, 100, 700) { $step = $s; $claim->("claim-$s", sprintf('%08x', $s)) }
$hook = sub { open(my $w, '>', "$dir/resume-claimed/0a0b0c0d") or die; print {$w} "sessionstart\n"; close $w };
$claim->('claim-late', '0a0b0c0d');
PERL
+{
    steps => [
        { call => 'code', code => sub {
              open(my $w, '>', "$dir/child.pl") or die "child.pl: $!";
              print {$w} $code;
              close $w;
              open(my $p, '-|', $^X, "$dir/child.pl", "$T::REPO/plugin/helper/lib", "$dir") or die "perl: $!";
              while (<$p>) { $got{$1} = $2 if /\A([^=]+)=(.*)$/ }
              close $p;
          } },
    ],
    expect => sub {
        my ($E) = @_;
        my %want = ('term-0' => '1,up,300', 'term-100' => '1,up,300', 'term-700' => '1,up,700', group => '1,up,300', 'group-descendant' => 'ended',
                    'group-early' => '1,up,300', 'group-early-descendant' => 'ended', clean => '1,up,no KILL',
                    closed => '1,-1,0,stopped', 'closed-3' => '0,3,0,stopped', stdin => '1,-1,2,stopped', 'stdin-cat' => '0,0,1048576,own end',
                    cut => '60,300', back => '15,-15000', signal => '0,1',
                    'coarse-0-0' => '1,up,300', 'coarse-950-0' => '1,up,300', 'coarse-0-1000' => '1,up,1000', 'coarse-950-1000' => '1,up,1000',
                    'coarse-950-100' => '1,up,400', 'coarse-end' => '0,3,up',
                    'claim-0' => 'TAKEN,unknown,500', 'claim-100' => 'TAKEN,unknown,500', 'claim-700' => 'TAKEN,unknown,700', 'claim-late' => 'TAKEN,sessionstart,700');
        $E->is($got{$_}, $want{$_}, $_) for sort keys %want;
    },
};
