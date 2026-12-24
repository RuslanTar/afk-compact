# lock::with: which file is the lock, and whose record is ours.
#   gone: the lock's name is removed after the call opened it (a prune): the call opens the lock
#     again, so the caller's code runs with our record under the name others look at.
#   always-gone: it is removed each time: the call gives up at the end of its wait.
#   no-stat: the name cannot be looked up (its folder became a file): not the lock, so give up.
#   A native Windows perl has no file identities: there only a missing name counts (lock::_named).
#   other-host: a record of another host with this process's own pid is not ours: kept.
#   other-start: this host and pid with another start time: a former process, taken over as stale.
#   ours: this host, pid and start time: ours, run.
# begin's state of a lock (lock::state) agrees: held for the other host's record and for a live pid.
use File::Temp ();
my %got;
my $dir = File::Temp->newdir;
my $slurp = sub { open(my $r, '<:raw', $_[0]) or return "unreadable: $!"; local $/; return <$r> // '' };
my $put = sub { open(my $w, '>:raw', $_[0]) or die "$_[0]: $!"; print {$w} $_[1]; close $w };
+{
    steps => [
        { call => 'code', code => sub {
              require $_ for qw(util.pm jsonc.pm identity.pm rc.pm lock.pm);
              no warnings 'redefine';
              my ($h, $st) = (identity::host(), identity::start_time_own($$) // 'x');
              my $try = sub {
                  my ($name, $first, $hook) = @_;
                  mkdir "$dir/$name" or die "mkdir: $!";
                  my $p = "$dir/$name/a.lock";
                  $put->($p, $first);
                  my $start = \&identity::start_time_own;
                  my ($ran, $held, @rows) = (0, '');
                  local *rc::emit = sub { my (undef, $f) = @_; push @rows, {@$f}->{reason} };
                  # called once, after the lock was opened and before its record is judged
                  local *identity::start_time_own = sub { my $s = $start->(@_); $hook->($p) if $hook; return $s };
                  eval { lock::with($p, { sid => $T::SID, actor => 'main' }, sub { $ran = 1; $held = $slurp->($p) }, wait_ms => 200) };
                  $got{$name} = { err => $@, ran => $ran, held => index($held, qq("pid":$$)) >= 0 ? 1 : 0, rows => "@rows",
                                  kept => $slurp->($p) eq $first ? 1 : 0 };
              };
              my $gone = sub { unlink $_[0] };
              $try->('gone', '', $gone);
              {
                  # each new open is followed by a removal
                  my $take = \&lock::_take;
                  local *lock::_take = sub { my @r = $take->(@_); unlink $_[0]; return @r };
                  $try->('always-gone', '', $gone);
              }
              $try->('no-stat', '', sub { my $d = util::dirname($_[0]); rename($d, "$d.was") or die "rename: $!"; $put->($d, 'a file') });
              my $rec = sub { my ($host, $s) = @_; qq({"actor":"main","host":"$host","pid":$$,"pid_lstart":"$s","sid":"o","ts":"t"}\n) };
              my $old = 'Thu Jan  1 03:00:00 1970';
              $try->('other-host', $rec->("$h-b", $st));
              $try->('other-start', $rec->($h, $old));
              $try->('ours', $rec->($h, $st));
              my $p = "$dir/state.lock";
              my $state = sub { $put->($p, $_[0]); return defined &lock::state ? lock::state($p) : 'none' };
              $got{state} = join ',', $state->($rec->("$h-b", $st)), $state->($rec->($h, $old)), $state->(''), $state->('{not json');
              {
                  local *identity::start_time = sub { undef };
                  $got{unknown} = $state->(qq({"host":"$h","pid":) . getppid() . qq(,"pid_lstart":"x"}\n));
              }
              $put->("$p.2", '');
              open(my $fh, '<', $p) or die "open: $!";
              my $named = defined &lock::_named ? \&lock::_named : sub { 'none' };
              my @n = ($named->($fh, $p), $named->($fh, "$p.2"), $named->($fh, "$p.3"));
              local $^O = 'MSWin32';
              $got{named} = join ',', @n, $named->($fh, "$p.2"), $named->($fh, "$p.3");
          } },
    ],
    expect => sub {
        my ($E) = @_;
        my $g = sub { join(',', @{ $got{ $_[0] } }{qw(err ran held rows)}) };
        $E->is($g->('gone'), ',1,1,', 'a lock file removed after the open: opened again, our record under its name');
        $E->is($g->('always-gone'), "lock-timeout\n,0,0,", 'removed after each open: gives up');
        $E->is($g->('no-stat'), "lock-timeout\n,0,0,", 'a name that cannot be looked up: gives up');
        $E->is($g->('other-host') . $got{'other-host'}{kept}, "lock-timeout\n,0,0,1", "another host's record with our pid: kept");
        $E->is($g->('other-start'), ',1,1,start-time', 'our host and pid, another start time: stale');
        $E->is($g->('ours'), ',1,1,', 'our host, pid and start time: ours');
        $E->is($got{state}, 'held,stale,free,free', "begin's state: another host, another start time, no record, no JSON");
        $E->is($got{unknown}, 'held', "begin's state: a live pid whose start time cannot be read is held");
        $E->is($got{named}, '1,0,0,1,0', 'the name leads to the open file, to another, to none; the last two on a native Windows perl');
    },
};
