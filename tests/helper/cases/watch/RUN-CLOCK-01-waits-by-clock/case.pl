# The helper's short waits end by the clock, not by a count of sleeps: a busy system stretches each
# sleep, and 15 sleeps of 20 ms once made the 300 ms between TERM and KILL 1.5 s. Every sleep
# takes 100 ms or more here, and the sleeps are counted, so the machine's load cannot fail the case.
#   term: util::run stops a child that ignores TERM; at most 4 sleeps before KILL (300 ms)
#   claim: resumeblock::claim on a nonce whose winner wrote no channel yet; at most 6 (500 ms)
# Control: without Time::HiRes, whose clock counts whole seconds, a child still gets its whole
# 300 ms between TERM and KILL.
use File::Temp ();
my %got;
my $dir = File::Temp->newdir;
+{
    steps => [
        { call => 'code', code => sub {
              require $_ for qw(util.pm jsonc.pm rc.pm resumeblock.pm);
              require Time::HiRes;
              no warnings 'redefine';
              my $sleep = \&util::sleep_ms;
              my ($n, $first) = (0);
              my $stop = sub {
                  my ($name, $trap) = @_;
                  ($n, $first) = (0);
                  # the child says that its trap is set before the time limit can pass
                  my $r = util::run([$^X, '-e', "$trap; syswrite(STDOUT, 'up'); sleep 1 while 1"], timeout_ms => 3000);
                  $got{$name} = { %$r, sleeps => $n, grace => Time::HiRes::time() - ($first // 9e9) };
              };
              {
                  local *util::sleep_ms = sub { $n++; $sleep->($_[0] < 100 ? 100 : $_[0]) };
                  $stop->('term', '$SIG{TERM} = "IGNORE"');
                  local *rc::sid_dir = sub { "$dir" };
                  mkdir "$dir/resume-claimed" or die "mkdir: $!";
                  open(my $w, '>', "$dir/resume-claimed/0a0b0c0d") or die "claim file: $!";
                  close $w;
                  $n = 0;
                  $got{claim} = [resumeblock::claim($T::SID, '0a0b0c0d', 'prompt.submit')];
                  $got{claim_sleeps} = $n;
              }
              {
                  local *util::_hires = sub { 0 };
                  local *util::sleep_ms = sub { $first //= Time::HiRes::time(); $sleep->(@_) };
                  $stop->('no-hires', '$SIG{TERM} = "IGNORE"');
              }
          } },
    ],
    expect => sub {
        my ($E) = @_;
        for my $k (qw(term no-hires)) { $E->is("$got{$k}{timed_out},$got{$k}{out}", '1,up', "$k: stopped at its limit, its trap set") }
        $E->ok($got{term}{sleeps} >= 1 && $got{term}{sleeps} <= 4, "term: $got{term}{sleeps} sleeps of 100 ms before KILL, want 1 to 4 (300 ms)");
        $E->is(join(',', @{ $got{claim} }), 'TAKEN,unknown', 'claim: the answer');
        $E->ok($got{claim_sleeps} >= 1 && $got{claim_sleeps} <= 6, "claim: $got{claim_sleeps} sleeps of 100 ms, want 1 to 6 (500 ms)");
        $E->ok($got{'no-hires'}{grace} >= 0.29, "no-hires: KILL $got{'no-hires'}{grace} s after TERM, want 0.3 s or more");
    },
};
