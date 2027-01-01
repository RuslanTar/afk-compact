package stop_twin;
# Beside a run of the watcher's cases (tests/helper/cases/watch/_driver/run-watch.pl, loaded with -M): each
# watch::on_stop goes to the native helper first, over a copy of the case's files at the same paths; then Perl's
# runs over the files themselves, and the answer and every file left, with its mode, must be the same.
# STOP_TWIN_BIN: the helper; STOP_TWIN_OUT: the file that gets a line for each call (`same stop`, `skip <why>`,
# or `DIFF stop`, the case and what differs); both are read as this file loads, before the driver drops them.
use strict;
use warnings;
use File::Path ();
use JSON::PP ();

my ($BIN, $OUT) = @ENV{qw(STOP_TWIN_BIN STOP_TWIN_OUT)};

# The files that name another by its inode: the kept read state's, and a transcript's offsets.
my $STATE = qr{(?:/watch-cache/state\.json|/offsets/[^/]*\.off)\z};

sub note { open(my $h, '>>', $OUT) or die "$OUT: $!"; print $h "$_[0]\n"; close $h }

sub names { my ($d) = @_; opendir(my $h, $d) or return (); return sort grep { !/\A\.\.?\z/ } readdir $h }

sub slurp { my ($p) = @_; open(my $h, '<:raw', $p) or return "unreadable\n"; local $/; my $d = <$h>; return $d // '' }

# Every path under a folder with its mode and bytes (a link's target), and its inode.
sub tree {
    my ($top, $rel, $out, $ino) = @_;
    for my $e (names($rel eq '' ? $top : "$top/$rel")) {
        my $r = $rel eq '' ? $e : "$rel/$e";
        my @s = lstat "$top/$r";
        $ino->{ $s[1] } = $r;
        if (-l _) { $out->{$r} = 'link ' . readlink("$top/$r") }
        elsif (-d _) { $out->{$r} = sprintf('dir %o', $s[2] & 07777); tree($top, $r, $out, $ino) }
        else { $out->{$r} = sprintf("file %o\n", $s[2] & 07777) . slurp("$top/$r") }
    }
}

sub view {
    my ($top) = @_;
    my (%f, %ino);
    tree($top, '', \%f, \%ino);
    for my $p (grep { $_ =~ $STATE } keys %f) {
        $f{$p} =~ s/"(ino|inode)":([0-9]+)/"\"$1\":" . (defined $ino{$2} ? $ino{$2} : 'gone')/ge;
    }
    return \%f;
}

sub copy {
    my ($from, $to) = @_;
    my @s = lstat $from or die "lstat $from: $!\n";
    if (-l _) { symlink(readlink($from), $to) or die "link $to: $!\n"; return }
    if (-d _) {
        mkdir $to or die "mkdir $to: $!\n";
        opendir(my $h, $from) or die "list $from: $!\n";
        copy("$from/$_", "$to/$_") for grep { !/\A\.\.?\z/ } readdir $h;
    } else {
        open(my $i, '<:raw', $from) or die "read $from: $!\n";
        local $/;
        my $d = <$i>;
        open(my $o, '>:raw', $to) or die "write $to: $!\n";
        print $o defined $d ? $d : '';
        close $o;
    }
    chmod $s[2] & 07777, $to;
    utime $s[8], $s[9], $to;
}

# The copies have inodes of their own.
sub renumber {
    my ($side, $tmp) = @_;
    my (%f, %ino);
    tree($side, '', \%f, \%ino);
    for my $p (grep { $_ =~ $STATE } keys %f) {
        my $t = slurp("$side/$p");
        $t =~ s/"(ino|inode)":([0-9]+)/"\"$1\":" . (defined $ino{$2} ? (lstat("$tmp\/" . $ino{$2}))[1] : $2)/ge;
        open(my $o, '>:raw', "$tmp/$p") or die "write $p: $!\n";
        print $o $t;
        close $o;
    }
}

sub ask {
    my ($in) = @_;
    require MIME::Base64;
    my $j = MIME::Base64::encode_base64(watch::json::encode({ %$in, fn => 'stop' }), '');
    open(my $h, '>', "$OUT.in") or die "$OUT.in: $!";
    print $h "{\"id\":1,\"in\":{\"\$b64\":\"$j\"}}\n";
    close $h;
    my $a = qx('$BIN' __test watch_call --root / < '$OUT.in' 2>&1);
    return "no answer: exit $?: $a" if $?;
    return "no answer: $a" unless $a =~ /"out":\{"\$b64":"([^"]*)"\}/;
    return MIME::Base64::decode_base64($1);
}

# The case the driver runs (its run_case's folder).
sub case_name {
    package DB;
    my $i = 0;
    while (my @f = caller($i++)) { return $DB::args[0] =~ s{.*/}{}r if $f[3] eq 'main::run_case' }
    return '?';
}

sub around {
    my ($n, $p) = map { defined $_ ? $_ : '(no file)' } @_[0, 1];
    my $i = 0;
    $i++ while $i < length $n && $i < length $p && substr($n, $i, 1) eq substr($p, $i, 1);
    my $from = $i > 260 ? $i - 260 : 0;
    return "\n    native " . substr($n, $from, 700) . "\n    perl   " . substr($p, $from, 700);
}

# whether an answer is JSON, and a text in it that Claude Code reads as JSON is JSON too
sub valid {
    my ($x) = @_;
    my $js = JSON::PP->new->allow_nonref;
    my $v;
    return 0 if $x =~ /\Ano answer: / || !eval { $v = $js->decode($x); 1 };
    return 1 if ref $v || !defined $v || $v !~ /\A\s*[\{\[]/;
    return eval { $js->decode($v); 1 } ? 1 : 0;
}

# a file that differs, as an exception names it: its name and what it is on both sides. `+` and the kind and mode:
# the native side's alone; `-`: Perl's alone; `~`: both have it, `~` and the modes where these differ; `!` behind it:
# a line the native side wrote to a JSON file does not read
sub named {
    my ($name, $n, $p) = @_;
    my ($km, $pm) = map { defined $_ && /\A(\w+) ([0-9]+)/ ? "$1$2" : '?' } $n, $p;
    my $is = !defined $n ? '-' : !defined $p ? "+$km" : $km eq $pm ? '~' : "~$km/$pm";
    if (defined $n && $name =~ /\.jsonl?\z/) {
        # (`view` puts a name for an inode)
        my (undef, @l) = split /\n/, $n =~ s/"(ino|inode)":[^,}]*/"$1":0/gr;
        $is .= '!' if grep { length && !eval { JSON::PP->new->allow_nonref->decode($_); 1 } } @l;
    }
    return "$name$is";
}

# what a Stop differs in: a line for a native side without a valid answer, else one for the answer and one for
# the files ([name, native text, Perl's])
sub finding {
    my ($case, $dead, $n, $p, $bad, $planted) = @_;
    my @l;
    if ($dead) { push @l, "DIFF stop $case: no valid answer$planted" . around($n, $p) }
    elsif ($n ne $p) { push @l, "DIFF stop $case: the answer$planted" . around($n, $p) }
    push @l, "DIFF stop $case: " . join(' ', map { named(@$_) } @$bad) . $planted . around(@{ $bad->[0] }[1, 2]) if @$bad;
    return @l ? join("\n", @l) : 'same stop';
}

sub rules { return join ' ', map { "$_=$watch::supersede::CHANGED{$_}" } sort keys %watch::supersede::CHANGED }
my ($RULES, $CAP);

# what the case has put in the place of Perl's own, now: the watcher's functions that come from a case file,
# the rules' versions and the limit of the folder's walk. The native side is another program and has none.
sub planted {
    my @l;
    no strict 'refs';
    for my $pkg ('watch', map { "watch::$_" } map { /\A(\w+)::\z/ ? $1 : () } sort keys %watch::) {
        for my $n (sort keys %{"${pkg}::"}) {
            my $code = ref \${"${pkg}::"}{$n} eq 'GLOB' ? *{"${pkg}::$n"}{CODE} : undef;
            push @l, "${pkg}::$n" if $code && (B::svref_2object($code)->FILE // '') =~ m{/case\.pl\z};
        }
    }
    push @l, '%CHANGED' if rules() ne $RULES;
    push @l, '$WATCH_MB_CAP' if $watch::rules::WATCH_MB_CAP != $CAP;
    return @l ? ' [' . join(',', @l) . ']' : '';
}

INIT {
    require B;
    require watch::rules;
    require watch::supersede;
    ($RULES, $CAP) = (rules(), $watch::rules::WATCH_MB_CAP);
    no warnings 'redefine';
    my $orig = \&watch::on_stop;
    *watch::on_stop = sub {
        my ($given, $deadline) = @_;
        my $case = case_name();
        my $why = (grep { ref $_ eq 'CODE' } values %$given) ? 'a function in the context' : '';
        my $ctx = watch::_prepare({ %$given });
        watch::ctx::init($ctx) unless $why;
        $why ||= !watch::_sid_ok($ctx->{sid}) ? 'sid' : !watch::ctx::watcher_on($ctx) ? 'off' : watch::ctx::refused({ %$ctx }) ? 'refused'
               : defined $ctx->{payload}{agent_id} ? 'agent' : '';
        if ($why) { note("skip $why"); return $orig->($given, $deadline) }
        (my $tmp = $ENV{HOME}) =~ s{/[^/]+\z}{};
        my $side = "$tmp.side";
        my @top = names($tmp);
        mkdir $side or die "$side: $!";
        for my $e (@top) { rename("$tmp/$e", "$side/$e") or die "rename $e: $!" }
        my ($n, $files);
        my $ok = eval {
            copy("$side/$_", "$tmp/$_") for @top;
            renumber($side, $tmp);
            require watch::sweep;
            local $ENV{CLAUDE_CODE_TMPDIR} = defined $ctx->{cc_tmpdir} ? $ctx->{cc_tmpdir} : '/nonexistent';
            my %left = !defined $deadline ? () : (left => $deadline < 1e9 ? $deadline : $deadline - watch::io::mono());
            $n = ask({ ctx => $ctx, bytes => $watch::sweep::RUN_BYTES, %left,
                       system_message => ($watch::alerts::DELIVERY eq 'system-message' ? 1 : 0) });
            $files = view($tmp);
            1;
        };
        my $err = $@;
        # the native run's copy; the case's own files come back in its place
        File::Path::remove_tree("$tmp/$_") for names($tmp);
        for my $e (@top) { rename("$side/$e", "$tmp/$e") or die "rename back $e: $!" }
        rmdir $side;
        my $ret = $orig->($given, $deadline);
        if (!$ok) { note("skip no copy: $err"); return $ret }
        my $p = watch::json::encode($ret);
        my $own = view($tmp);
        my %all = (%$files, %$own);
        # every file that differs
        my @bad = grep { !defined $files->{$_} || !defined $own->{$_} || $files->{$_} ne $own->{$_} } sort keys %all;
        my $planted = planted();
        # no answer is no other answer: no exception names it. The answer and the files are told apart, so that an
        # exception for the one hides nothing of the other
        my $dead = !valid($n) && valid($p);
        note(finding($case, $dead, $n, $p, [ map { [ $_, $files->{$_}, $own->{$_} ] } @bad ], $planted));
        return $ret;
    };
}

1;
