# What lock::with and identity.pm do where the host's name, its language, its folders or its file
# system are not the usual ones. One child perl per mode, with the calls it must see replaced.
#   host: a host name with letters outside ASCII. A crashed holder's record from this host is taken
#     over (its name was compared as bytes with characters, so the lock stayed held for good); the
#     same record from another host is held.
#   start: a start time is written with English names whatever LC_TIME says, and a record with
#     another language's names is the same time when day, clock and year are.
#   open: the lock's folder goes away between its mkdir and the open: made and opened again; when it
#     always goes, the call dies after a few tries.
#   noflock: no flock on this file system. Alone, the code runs. When another caller's record
#     replaces ours right after it was written, ours waits, and that record stays.
#   digit: a pid of digits outside ASCII is no pid: the record is stale, and kill is not asked.
use File::Temp ();
my %got;
my $dir = File::Temp->newdir;
my $code = <<'PERL';
use strict;
use warnings;
use Errno ();
our ($GONE, $OPENS, $NOFLOCK, $OTHER, $PATH) = (0, 0, 0, undef, $ARGV[1]);
BEGIN {
    no strict 'refs';
    *CORE::GLOBAL::sysopen = sub (*$$;$) {
        if ($main::GONE) {
            $main::OPENS++;
            (my $d = $_[1]) =~ s{/[^/]*\z}{};
            rmdir $d if $main::OPENS <= $main::GONE;
        }
        return CORE::sysopen($_[0], $_[1], $_[2], $_[3] // 0666);
    };
    *CORE::GLOBAL::flock = sub (*$) {
        if ($main::NOFLOCK) { $! = Errno::ENOLCK(); return 0 }
        return CORE::flock($_[0], $_[1]);
    };
}
my ($lib, $path, $mode) = @ARGV;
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
    my $set = '';
    for my $l (qw(de_DE.UTF-8 fr_FR.UTF-8 de_DE fr_FR)) {
        next unless POSIX::setlocale(POSIX::LC_TIME(), $l);
        $set = $l if POSIX::strftime('%b', 0, 0, 0, 1, 11, 125) ne 'Dec' || POSIX::strftime('%a', 0, 0, 0, 1, 11, 125) ne 'Mon';
        last if $set;
    }
    my $e = POSIX::mktime(12, 5, 4, 1, 9, 126);
    print 'text=', identity::_lstart_text($e), ' back=', (identity::lstart_epoch(identity::_lstart_text($e)) == $e ? 1 : 0);
    my $now = 'Thu Oct 1 04:05:12 2026';
    print ' same=', join '', map { identity::same_start($now, $_) } $now, 'Do Okt 1 04:05:12 2026', 'Do. Okt. 1 04:05:12 2026',
        "jeu. ao\xc3\xbbt 1 04:05:12 2026";
    print ' other=', join '', map { identity::same_start($now, $_) } 'Fri Oct 1 04:05:12 2026', 'Thu Sep 1 04:05:12 2026',
        'Do Okt 2 04:05:12 2026', 'Do Okt 1 04:05:13 2026', 'Do Okt 1 04:05:12 2025', '1 04:05:12 2026', 'x', '';
    print "\n";
    print STDERR "locale: $set\n" if $set;
}
elsif ($mode eq 'open') {
    my @r;
    for my $gone (1, $lock::OPEN_TRIES - 1, $lock::OPEN_TRIES) {
        unlink $path;
        ($GONE, $OPENS) = ($gone, 0);
        push @r, $try->() . ' opens=' . ($OPENS - $gone);
    }
    print join(' | ', @r), "\n";
}
elsif ($mode eq 'noflock') {
    $NOFLOCK = 1;
    print 'alone: ', $try->(), ' left=', length $slurp->();
    # another caller that read the free lock before our write, and writes now
    my $theirs = '{"host":' . jsonc::encode_bytes(identity::host()) . ',"pid":' . getppid() . "}\n";
    my $orig = \&lock::_write_record;
    no warnings qw(redefine once);
    *lock::_write_record = sub { my $ok = $orig->(@_); $put->($theirs) if $_[1] ne ''; return $ok };
    print ' replaced: ', $try->(), ' kept=', ($slurp->() eq $theirs ? 1 : 0), "\n";
}
elsif ($mode eq 'digit') {
    $put->(qq({"pid":"1\xd9\xa1","host":) . jsonc::encode_bytes(identity::host()) . "}\n");
    print $try->(), "\n";
}
PERL
+{
    steps => [
        { call => 'code', code => sub {
              open(my $w, '>', "$dir/child.pl") or die "child.pl: $!";
              print {$w} $code;
              close $w;
              for my $mode (qw(host start open noflock digit)) {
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
        $E->is($got{start}, "text=Thu Oct 1 04:05:12 2026 back=1 same=1111 other=00000000\n", 'start: English names, and an older localized record is the same time');
        $E->is($got{open}, "err= ran=1 opens=1 | err= ran=1 opens=1 | err=lock open PATH ran=0 opens=0\n", 'open: tried again when the folder went away, a few times');
        $E->is($got{noflock}, "alone: err= ran=1 left=0 replaced: err=lock-timeout ran=0 kept=1\n", 'noflock: a replaced record waits');
        $E->is($got{digit}, "err= ran=1\n", 'digit: digits outside ASCII are no pid');
    },
};
