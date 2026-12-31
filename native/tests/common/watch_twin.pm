package watch_twin;
# Beside a run of the watcher's cases (tests/helper/cases/watch/_driver/run-watch.pl, loaded with -M): each
# call of a watcher function that is ported goes to the native helper first, over the same files, and
# its answer must be Perl's. WATCH_TWIN_BIN: the helper; WATCH_TWIN_OUT: the file that gets a line for
# each call (`same <fn>`, or `DIFF <fn>`, the case and both answers); both are read as this file loads, before
# the driver drops them.
use strict;
use warnings;

my ($BIN, $OUT) = @ENV{qw(WATCH_TWIN_BIN WATCH_TWIN_OUT)};

sub ask {
    my ($fn, $in) = @_;
    require MIME::Base64;
    my $j = MIME::Base64::encode_base64(watch::json::encode({ %$in, fn => $fn }), '');
    my $f = "$OUT.in";
    open(my $h, '>', $f) or die "$f: $!";
    print $h "{\"id\":1,\"in\":{\"\$b64\":\"$j\"}}\n";
    close $h;
    my $a = qx('$BIN' __test watch_call --root / < '$f' 2>&1);
    return "no answer: $a" unless $a =~ /"out":\{"\$b64":"([^"]*)"\}/;
    return MIME::Base64::decode_base64($1);
}

sub note {
    my ($fn, $native, $perl) = @_;
    open(my $h, '>>', $OUT) or die "$OUT: $!";
    print $h $native eq $perl ? "same $fn\n" : "DIFF $fn " . join(' ', grep { defined } @ARGV) . "\n  native $native\n  perl   $perl\n";
    close $h;
}

# The files of a folder, and those there now that were not taken away.
sub names { my $d = $_[0]; opendir(my $h, $d) or return (); return grep { !/\A\.\.?\z/ } readdir $h }

sub hook_row {
    my ($fn, $orig) = @_;
    return sub {
        my ($ctx) = @_;
        # a case that gives a row builder of its own: a seam of the library, not of the helper
        return $orig->($ctx) if ref $ctx->{row} eq q(CODE);
        # the native call marks a new summary shape as seen: so must Perl's after it
        my $d = "$ctx->{watch}/fingerprints";
        my %had = map { $_ => 1 } names($d);
        my $n = ask($fn, { ctx => $ctx });
        my @new = grep { !$had{$_} } names($d);
        unlink "$d/$_" for @new;
        my $row;
        my $log = \&watch::ctx::log_row;
        no warnings 'redefine';
        local *watch::ctx::log_row = sub { my ($c, $ev, $f, %o) = @_; $row = watch::json::encode(watch::ctx::row($c, $ev, $f, %o)); return $log->(@_) };
        my @r = $orig->($ctx);
        my $made = join ',', sort grep { !$had{$_} } names($d);
        note($fn, "$n " . join(',', sort @new), "$row $made");
        return @r;
    };
}

sub file_view {
    my ($f) = @_;
    return { (map { $_ => $f->{$_} } qw(file actor events boundaries after_gap)), unreadable => ($f->{unreadable} ? \1 : \0),
             bytes => $f->{bytes} || 0, rows => [ watch::sweep::rows_for($f) ] };
}

INIT {
    require watch::hooks;
    require watch::sweep;
    no warnings 'redefine';
    no strict 'refs';
    for my $fn (qw(pre_compact post_compact)) {
        my $orig = \&{"watch::hooks::$fn"};
        *{"watch::hooks::$fn"} = hook_row($fn, $orig);
    }
    my $run = \&watch::sweep::run;
    *watch::sweep::run = sub {
        my ($ctx, $soft) = @_;
        my $n = ask('sweep', { ctx => $ctx, bytes => $watch::sweep::RUN_BYTES });
        my $r = $run->($ctx, $soft);
        # a run cut by the clock is another run each time
        return $r if grep { $_->{time_cut} } @{ $r->{files} || [] };
        my $p = $r->{none} ? 'none' : $r->{busy} ? 'busy'
              : { files => [ map { file_view($_) } @{ $r->{files} } ], state => $r->{state} };
        note('sweep', $n, watch::json::encode($p));
        return $r;
    };
    my $after = \&watch::hturn::opened_after;
    *watch::hturn::opened_after = sub {
        my ($ctx, $rt) = @_;
        my $n = ask('hturn', { ctx => $ctx, at => $rt });
        my $r = $after->($ctx, $rt);
        note('hturn', $n, watch::json::encode($r && $r->{ht})) if defined $rt;
        return $r;
    };
}

1;
