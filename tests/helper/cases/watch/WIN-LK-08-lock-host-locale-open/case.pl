# What lock::with and identity.pm do where the host's name, its language, its folders or its file
# system are not the usual ones. One child perl per mode, with the calls it must see replaced.
#   host: a host name with letters outside ASCII. A crashed holder's record from this host is taken
#     over (its name was compared as bytes with characters, so the lock stayed held for good); the
#     same record from another host is held.
#   start: one start time in two languages is the same time when day, clock and year are, also when
#     a name is of several words; two English ones are compared as they stand, and a text of another form is no start time.
#   open: the lock's folder goes away between its mkdir and the open: made and opened again; when it
#     always goes, the call dies after a few tries.
#   noflock: no flock on this file system. Alone, the code runs. When another caller's record
#     replaces ours, right after it was written or later in the wait, after a signal cut its first
#     sleep short, ours waits, and that record stays. A clock set back makes the wait no longer.
#   passing: an error of flock that goes away is no missing flock: the lock is taken.
#   language: the records of a running process whose start time another helper wrote in another
#     language are that process's: alive, not gone, the owner of its jobs, the binder of its launch
#     folder. Only the proof that lets a caller act on it (alive_verified) wants the same text.
#     Control: a record with another year is another process's in every one of these.
#   digit: a pid of digits outside ASCII is no pid: the record is stale, and kill is not asked.
use File::Temp ();
my %got;
my $dir = File::Temp->newdir;
my $code = <<'PERL';
use strict;
use warnings;
use Errno ();
our $STAY;
our ($GONE, $OPENS, $NOFLOCK, $OTHER, $PATH) = (0, 0, 0, undef, $ARGV[1]);
BEGIN {
    no strict 'refs';
    *CORE::GLOBAL::exit = sub { die "stay\n" if $main::STAY; CORE::exit($_[0] // 0) };
    *CORE::GLOBAL::sysopen = sub (*$$;$) {
        if ($main::GONE) {
            $main::OPENS++;
            (my $d = $_[1]) =~ s{/[^/]*\z}{};
            rmdir $d if $main::OPENS <= $main::GONE;
        }
        return CORE::sysopen($_[0], $_[1], $_[2], $_[3] // 0666);
    };
    *CORE::GLOBAL::flock = sub (*$) {
        if ($main::NOFLOCK > 0) { $main::NOFLOCK--; $! = Errno::ENOLCK(); return 0 }
        return CORE::flock($_[0], $_[1]);
    };
}
my ($lib, $path, $mode) = @ARGV;
# a pid that is also, as a Windows pid, a process whose start is told in another language: which of
# the two a record names is unknown, so its start is
sub _mapped_kept {
    my ($start) = @_;
    no warnings qw(redefine once);
    mkdir "$path.proc"; mkdir "$path.proc/$_" for 'self', 77;
    for ('self/stat', '77/stat') { open(my $o, '>', "$path.proc/$_") or die; print {$o} "1\n" }
    local *util::os = sub { return 'msys' };
    local *identity::_proc = sub { return "$path.proc" };
    local *identity::_proc_stat = sub { return (1, 'x', 100) };
    local *identity::_btime = sub { return 1_790_000_000 };
    local *identity::win_alt_start = sub { return $start };
    return !defined identity::start_epochs([77])->{77};
}
unshift @INC, $lib;
require $_ for qw(util.pm jsonc.pm identity.pm rc.pm lock.pm);
my $slurp = sub { open(my $r, '<:raw', $path) or return ''; local $/; return <$r> // '' };
my $put = sub { open(my $w, '>:raw', $path) or die "$path: $!"; print {$w} $_[0]; close $w };
my $ran = 0;
my $try = sub {
    $ran = 0;
    eval { lock::with($path, { sid => 's', actor => 'main' }, sub { $ran = 1 }, wait_ms => 100, log => 0) };
    (my $err = $@) =~ s/\s+\z//;
    $err =~ s/\Q$path\E.*/PATH/;
    return "err=$err ran=$ran";
};
if ($mode eq 'host') {
    no warnings qw(redefine once);
    *POSIX::uname = sub { return ('Linux', "M\xc3\xbcnchen", '1', '1', 'x') };
    $put->(qq({"pid":999999999,"pid_lstart":"x","host":"M\xc3\xbcnchen"}\n));
    print 'own: ', $try->();
    $put->(qq({"pid":999999999,"pid_lstart":"x","host":"M\xc3\xb6nchen"}\n));
    print ' other: ', $try->();
    my $line;
    unlink $path;
    lock::with($path, { sid => 's', actor => 'main' }, sub { $line = $slurp->() }, log => 0);
    print ' written=', ($line =~ /"host":"M\xc3\xbcnchen"/ ? 1 : 0), "\n";
}
elsif ($mode eq 'start') {
    my $now = 'Thu Oct 1 04:05:12 2026';
    my $both = sub { join '', map { identity::same_start($now, $_), identity::same_start($_, $now) } @_ };
    print 'same=', $both->($now, 'Do Okt 1 04:05:12 2026', 'Do. Okt. 1 04:05:12 2026', "jeu. ao\xc3\xbbt 1 04:05:12 2026", 'gio ott 1 04:05:12 2026',
        'Th 5 Thg 10 1 04:05:12 2026', 'N okt  1 04:05:12 2026', "C\xa0 okt 1 04:05:12 2026", 'Thu Oct  1 04:05:12 2026', "\xd8\xa7\xd9\x84 \xd8\xaa\xd8\xb4 \xd8\xa7\xd9\x84 1 04:05:12 2026");
    print ' other=', $both->('Fri Oct 1 04:05:12 2026', 'Thu Sep 1 04:05:12 2026', 'Do Okt 2 04:05:12 2026', 'Do Okt 1 04:05:13 2026',
        'Do Okt 1 04:05:12 2025', 'Th 5 Thg 1 2 04:05:12 2026', '1 04:05:12 2026', 'x 1 04:05:12 2026', 'x', '');
    # the record names' keys of one process, written in English, in Italian and without a start (0)
    my $e = identity::lstart_epoch($now);
    my @k = ($e, $e + 2, identity::lstart_epoch('gio ott 1 04:05:12 2026'), 0, $e + 86400);
    print ' keys=', join('', map { identity::key_live("77-$_", { 77 => $e }) } @k);
    print ' ', join('', map { identity::key_live("77-$_", { 77 => identity::_key_epoch($e) }) } @k), "\n";
}
elsif ($mode eq 'open') {
    my @r;
    for my $gone (1, 9, 10) {
        unlink $path;
        ($GONE, $OPENS) = ($gone, 0);
        push @r, $try->() . ' opens=' . ($OPENS - $gone);
    }
    print join(' | ', @r), "\n";
}
elsif ($mode eq 'noflock') {
    $NOFLOCK = 1e9;
    print 'alone: ', $try->(), ' left=', length $slurp->();
    # another caller that read the free lock before our write, and writes now or later
    my $theirs = '{"host":' . jsonc::encode_bytes(identity::host()) . ',"pid":' . getppid() . "}\n";
    my $orig = \&lock::_write_record;
    my $sleep = \&util::sleep_ms;
    my ($late, $cut);
    no warnings qw(redefine once);
    *lock::_write_record = sub { my $ok = $orig->(@_); if ($_[1] ne '') { $put->($theirs) unless $late; $cut = $late } return $ok };
    # late, on a clock of the test's own: the first sleep after the write ends early, as on a
    # signal, with nothing written; the record comes in the second
    my ($at, $clock) = (0, \&util::clock_ms);
    *util::clock_ms = sub { return $late ? $at : $clock->() };
    *util::sleep_ms = sub {
        return $sleep->(@_) unless $late;
        if ($cut) {
            if ($cut++ == 1) { $at += 4; return 0 }
            $put->($theirs);
            $cut = 0;
        }
        $at += $_[0];
        return 1;
    };
    for (0, 1) {
        $late = $_;
        unlink $path;
        print $late ? ' late: ' : ' replaced: ', $try->(), ' kept=', ($slurp->() eq $theirs ? 1 : 0);
    }
    # a clock set back in the wait does not make it longer
    my $slept = 0;
    *util::sleep_ms = sub { $slept += $_[0]; $at += $slept > 30 ? $_[0] : -3_600_000; return 1 };
    open(my $fh, '+<', $path) or die;
    lock::_settled($fh, '');
    print " slept=$slept\n";
}
elsif ($mode eq 'passing') {
    my @r;
    for my $n (2, 3) {
        $NOFLOCK = $n;
        my ($fh, $have) = lock::_take($path, util::clock_ms(), 0);
        push @r, $have;
        close $fh;
    }
    print "@r\n";
}
elsif ($mode eq 'language') {
    require $_ for qw(sessions.pm jobrec.pm restart.pm skills/core.pm skills/ctx.pm skills/jobs.pm dispatch.pm transcript.pm postcompact.pm rollup.pm);
    # (cmd/hook.pl reads its input to the end, then ends the process with its run's answer)
    open(STDIN, '<', '/dev/null') or die;
    { local ($STAY, @ARGV) = (1); eval { require "$lib/../cmd/hook.pl" }; die $@ if $@ !~ /\Astay/ }
    (my $root = $path) =~ s{/[^/]*\z}{};
    my $now = identity::start_time($$);
    my ($tail) = $now =~ /\A\S+ \S+ (.*)\z/;
    my $old = "Xy. Zz\xc3\xa4 1 $tail";
    (my $off = $old) =~ s/[0-9]{4}\z/1999/;
    my ($c, @out);
    no warnings qw(redefine once);
    *rc::root = sub { return $root };
    *rc::root_ok = sub { return 1 };
    *rc::claude = sub { return $c };
    *rc::watch = sub { return $root };
    *rc::sid = sub { return 'aaaaaaaa-1111-4111-8111-111111111111' };
    *rc::sid_dir = sub { return "$root/" . rc::sid() };
    *identity::claude_pid = sub { return $c };
    my $put_at = sub {
        my ($p, $h) = @_;
        util::mkdir_p(util::dirname($p));
        open(my $o, '>:raw', $p) or die "$p: $!";
        print {$o} jsonc::encode_bytes($h);
        close $o;
    };
    *sessions::read_dirs = sub { return ("$root/.sessions") };
    util::mkdir_p(sessions::by_pid());
    my $sid = 'aaaaaaaa-1111-4111-8111-111111111111';
    my $row = sub { push @out, "$_[0]=" . join '', map { $_ ? 1 : 0 } @_[1 .. $#_] };
    for my $r ($old, $off) {
        $row->(alive => identity::alive($$, $r), identity::alive_own($$, $r), !sessions::_gone($$, $r), skills::ctx::pid_state($$, $r) eq 'match',
               skills::jobs::_same_ls($now, $r), skills::jobs::_same_ls($r, $now));
        $row->(verified => identity::alive_verified($$, $r));
        {
            local *identity::alive = sub { return 1 };
            $row->(bound => restart::rebindable({ pid => $$, lstart => $r }, { pid => $$, lstart => $now }));
        }
        unlink glob(sessions::by_pid() . '/*');
        $c = { pid => $$, lstart => $r };
        sessions::write_live($sid, $root, $root, 'startup', undef);
        $c = { pid => $$, lstart => $now };
        $row->(owner => scalar jobrec::owner($sid));
        $row->(own => (skills::ctx::own_record({ root => $root }))[0]);
        # the mod's records of this very process: its last dispatch, its open one, its liveness file
        $put_at->("$root/$sid/dispatch/0a1b2c3d.json", { channel => 'mod-hook', nonce => '0a1b2c3d', pid => $$, pid_lstart => $r, ts => util::iso() });
        $put_at->("$root/$sid/mod-alive.json", { pid => $$, pid_lstart => $r, ts => util::iso() });
        $row->(mod => scalar cmd_hook::_mod_last(), scalar(my @o = cmd_hook::_open_mod()), (postcompact::seat_state({ channel => 'classic' }, undef))[1] eq 'bypass_suspected');
        # MSYS: the pid is another process's too, and the start this record names is the mapped one's
        local *identity::cyg = sub { return 1 };
        local *identity::liveness = sub { return 'run' };
        local *identity::start_time = sub { return 'Sat Jan 2 03:04:05 1999' };
        local *identity::win_alt_start = sub { return $now };
        $row->(mapped => _mapped_kept($r), identity::alive($$, $r), !sessions::_gone($$, $r), skills::ctx::pid_state($$, $r) eq 'match');
    }
    print join(' ', @out), "\n";
}
elsif ($mode eq 'digit') {
    require $_ for qw(sessions.pm skills/core.pm skills/ctx.pm);
    $put->(qq({"pid":"1\xd9\xa1","host":) . jsonc::encode_bytes(identity::host()) . "}\n");
    print $try->(), ' ', join('', eval { skills::ctx::liveness("1\x{661}") } // 'died', eval { skills::ctx::pid_state("1\x{661}", 'x') } // 'died'), "\n";
}
PERL
+{
    steps => [
        { call => 'code', code => sub {
              open(my $w, '>', "$dir/child.pl") or die "child.pl: $!";
              print {$w} $code;
              close $w;
              for my $mode (qw(host start open noflock passing language digit)) {
                  mkdir "$dir/$mode" or die "$dir/$mode: $!";
                  open(my $p, '-|', $^X, "$dir/child.pl", "$T::REPO/plugin/helper/lib", "$dir/$mode/x.lock", $mode) or die "perl: $!";
                  local $/;
                  $got{$mode} = <$p> // '';
                  close $p;
              }
          } },
    ],
    expect => sub {
        my ($E) = @_;
        $E->is($got{host}, "own: err= ran=1 other: err=lock-timeout ran=0 written=1\n", 'host: a name outside ASCII is this host');
        $E->is($got{start}, "same=11111111111111111111 other=00000000000000000000 keys=11110 11110\n", 'start: one time in two languages');
        $E->is($got{open}, "err= ran=1 opens=1 | err= ran=1 opens=1 | err=lock open PATH ran=0 opens=0\n", 'open: tried again when the folder went away, ten times');
        $E->is($got{noflock}, "alone: err= ran=1 left=0 replaced: err=lock-timeout ran=0 kept=1 late: err=lock-timeout ran=0 kept=1 slept=30\n", 'noflock: a replaced record waits');
        $E->is($got{passing}, "1 0\n", 'passing: flock is asked three times before records alone hold the lock');
        $E->is($got{language}, 'alive=111111 verified=0 bound=1 owner=1 own=1 mod=111 mapped=1111 alive=000000 verified=0 bound=0 owner=0 own=0 mod=000 mapped=1000' . "\n",
               'language: a start time in another language is its process\'s');
        $E->is($got{digit}, "err= ran=1 gonegone\n", 'digit: digits outside ASCII are no pid');
    },
};
