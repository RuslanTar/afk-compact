# lock::with: which file is the lock, and whose record is ours.
#   gone: the lock's name is removed after the call opened it (a prune): the call opens the lock
#     again, so the caller's code runs with our record under the name others look at.
#   gone-no-wait: the same with wait_ms 0: there is no second try.
#   gone-folder: its folder is removed too: made again.
#   gone-late: it is removed after the last look, right before our record is written: the same, so
#     that the next caller cannot run beside this one on a new file.
#   swapped: another process holds the open file's flock while a new file takes its name: the wait
#     goes on with the new file.
#   always-gone: it is removed each time: the call gives up at the end of its wait.
#   no-stat: the name cannot be looked up (its folder became a file): not the lock, so give up.
#     Not on Windows, which renames no folder that holds an open file.
#   A native Windows perl has no file identities: there only a missing name counts (lock::_named).
#   other-host: a record of another host with this process's own pid is not ours: kept.
#   other-start: this host and pid with another start time: a former process, taken over as stale.
#   ours: this host, pid and start time: ours, run.
# lock::blocker: a native record of another computer names it, and one cut short gives the pid when
# that is whole (in quotes, or with the comma after it).
# begin's state of a lock (lock::state) agrees: held for the other host's record and for a live pid.
use File::Temp ();
my %got;
my $win = $^O =~ /\A(?:msys|cygwin|MSWin32)\z/;
my $dir = File::Temp->newdir;
my $slurp = sub { open(my $r, '<:raw', $_[0]) or return "unreadable: $!"; local $/; return <$r> // '' };
my $put = sub { open(my $w, '>:raw', $_[0]) or die "$_[0]: $!"; print {$w} $_[1]; close $w };
+{
    steps => [
        { call => 'code', code => sub {
              require $_ for qw(util.pm jsonc.pm identity.pm rc.pm lock.pm);
              no warnings 'redefine';
              my $h = identity::host();
              # this process's start time, also where the machine gives none
              my $st = 'Wed Oct 21 08:00:00 2026';
              my $time = \&identity::start_time;
              local *identity::start_time = sub { return $_[0] == $$ ? $st : $time->(@_) };
              my $try = sub {
                  my ($name, $first, $hook, $wait) = @_;
                  mkdir "$dir/$name" or die "mkdir: $!";
                  my $p = "$dir/$name/a.lock";
                  $put->($p, $first);
                  my $start = \&identity::start_time_own;
                  my ($ran, $held, @rows) = (0, '');
                  local *rc::emit = sub { my (undef, $f) = @_; push @rows, {@$f}->{reason} };
                  # called once, after the lock was opened and before its record is judged
                  local *identity::start_time_own = sub { my $s = $start->(@_); $hook->($p) if $hook; return $s };
                  eval { lock::with($p, { sid => $T::SID, actor => 'main' }, sub { $ran = 1; $held = $slurp->($p) }, wait_ms => $wait // 200) };
                  $got{$name} = { err => $@, ran => $ran, held => index($held, qq("pid":$$)) >= 0 ? 1 : 0, rows => "@rows",
                                  kept => $slurp->($p) eq $first ? 1 : 0 };
              };
              my $gone = sub { unlink $_[0] };
              $try->('gone', '', $gone);
              $try->('gone-no-wait', '', $gone, 0);
              $try->('gone-folder', '', sub { unlink $_[0]; rmdir util::dirname($_[0]) or die "rmdir: $!" });
              {
                  my ($write, $n) = (\&lock::_write_record, 0);
                  local *lock::_write_record = sub { unlink "$dir/gone-late/a.lock" unless $n++; return $write->(@_) };
                  $try->('gone-late', '');
              }
              {
                  my ($n, $sleep, $other) = (0, \&util::sleep_ms);
                  local *util::sleep_ms = sub {
                      my $p = "$dir/swapped/a.lock";
                      if (!$n++) { $put->("$p.new", ''); rename("$p.new", $p) or die "rename: $!" }
                      return $sleep->(@_);
                  };
                  my $take = \&lock::_take;
                  local *lock::_take = sub {
                      if (!$other) { open($other, '+<', $_[0]) or die "open: $!"; flock($other, 2 | 4) or die "flock: $!" }
                      return $take->(@_);
                  };
                  $try->('swapped', '');
              }
              {
                  # each new open is followed by a removal
                  my $take = \&lock::_take;
                  local *lock::_take = sub { my @r = $take->(@_); unlink $_[0]; return @r };
                  $try->('always-gone', '', $gone);
              }
              $try->('no-stat', '', sub { my $d = util::dirname($_[0]); rename($d, "$d.was") or die "rename: $!"; $put->($d, 'a file') }) unless $win;
              my $rec = sub { my ($host, $s) = @_; qq({"actor":"main","host":"$host","pid":$$,"pid_lstart":"$s","sid":"o","ts":"t"}\n) };
              my $old = 'Thu Jan  1 03:00:00 1970';
              $try->('other-host', $rec->("$h-b", $st));
              $try->('other-start', $rec->($h, $old));
              $try->('ours', $rec->($h, $st));
              my $p = "$dir/state.lock";
              my $advice = sub { $put->($p, $_[0]); (my $s = lock::blocker($p) // 'none') =~ s/\Q$p\E/PATH/; return $s =~ s/\Q$h\E/HERE/r };
              $got{advice} = [ map { $advice->($_) } '{"host":"REMOTE","pid":4242,"impl":"native-win"}', '{"host":"REMOTE","pid":4242,"impl":"native-win","ts":"2',
                               '{"pid":4242,"impl":"native-win","actor":"ma', '{"pid":"4242","impl":"native-win","actor":"ma', '{"impl":"native-win","pid":4242',
                               '{"pid":4242,"impl":"native-win","extra":{"a":[1,"}"]},"host":"REMOTE",' ];
              my $state = sub { $put->($p, $_[0]); return defined &lock::state ? lock::state($p) : 'none' };
              $got{state} = join ',', $state->($rec->("$h-b", $st)), $state->($rec->($h, $old)), $state->(''), $state->('{not json');
              {
                  # a live process of our own: under Git Bash a perl that a Windows program started
                  # has getppid() 1, which is no process
                  my $pid = fork // die "fork: $!";
                  if (!$pid) { sleep 60; require POSIX; POSIX::_exit(0) }
                  # (MSYS and Cygwin read the start time with _read_start, the others with start_time)
                  local *identity::start_time = sub { undef };
                  local *identity::_read_start = sub { () };
                  $got{unknown} = eval { $state->(qq({"host":"$h","pid":$pid,"pid_lstart":"x"}\n)) } // "died: $@";
                  kill 'KILL', $pid;
                  waitpid $pid, 0;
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
        $E->is($g->('gone-no-wait'), "lock-timeout\n,0,0,", 'the same with no wait: gives up at once');
        $E->is($g->('gone-folder'), ',1,1,', 'its folder removed too: made again');
        $E->is($g->('gone-late'), ',1,1,', 'removed right before our record is written: our record under its name all the same');
        $E->is($g->('swapped'), ',1,1,', "a new file under the name while another holds the old one's flock: the new one is taken");
        my $far = 'the lock PATH was taken on a computer named REMOTE, by Windows pid 4242; this one is named HERE: if REMOTE is an old name of this'
                . ' computer and no helper runs under that pid, or no session on REMOTE uses this folder, delete that file';
        my $near = 'the lock PATH is held by a native Windows helper, Windows pid 4242: if Task Manager shows no helper of this plugin under that pid,'
                 . ' delete that file';
        my $no_pid = 'the lock PATH was left by a native Windows helper and names no pid: close every session that uses this plugin, then delete that file';
        my @want = ($far, $far, $near, $near, $no_pid, $far);
        $E->is($got{advice}[$_], $want[$_], "advice $_") for 0 .. $#want;
        $E->is($g->('always-gone'), "lock-timeout\n,0,0,", 'removed after each open: gives up');
        $E->is($g->('no-stat'), "lock-timeout\n,0,0,", 'a name that cannot be looked up: gives up') unless $win;
        $E->is($g->('other-host') . $got{'other-host'}{kept}, "lock-timeout\n,0,0,1", "another host's record with our pid: kept");
        $E->is($g->('other-start'), ',1,1,start-time', 'our host and pid, another start time: stale');
        $E->is($g->('ours'), ',1,1,', 'our host, pid and start time: ours');
        $E->is($got{state}, 'held,stale,free,free', "begin's state: another host, another start time, no record, no JSON");
        $E->is($got{unknown}, 'held', "begin's state: a live pid whose start time cannot be read is held");
        $E->is($got{named}, '1,0,0,1,0', 'the name leads to the open file, to another, to none; the last two on a native Windows perl');
    },
};
