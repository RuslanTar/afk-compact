# cmd/continue-claim.pl: the one claim of an automatic submit (hooks/lib/gate.ts), made before it is sent.
#   continue-claim take --sid S --key K --owner L --max M --since-ms T --now-ms N [--resume]
#     -> `CLAIMED` | `TAKEN` (another load holds this key) | `CAP <ms>` (the hour holds M already;
#        the time it has room) | `BUDGET` (--resume: $RESUMES resumes of a pause in the last day)
#   continue-claim void --sid S --key K --owner L
#     -> `ok`: a claim that sent nothing counts no more
# A claim is one file, <watch>/<sid>/continue-claims/<n>, written whole beside it and linked to the
# next number, which fails when that number exists. So whoever makes number n has read every claim
# before it, and two processes can neither send the same continue nor pass the hour's cap or the
# day's resumes together. Claims made at or before T (the person's last message in a pause) do not
# count toward the hour; they still count toward the day.
use strict;
use warnings;
use utf8;

package cmd_continue_claim;

our $RESUMES = 3;
my $HOUR = 3_600_000;
my $DAY = 24 * $HOUR;

sub run {
    my ($verb, @rest) = @_;
    die "usage: continue-claim take|void --sid S --key K --owner L ...\n" unless defined $verb && $verb =~ /\A(?:take|void)\z/;
    my ($opt) = args::parse(\@rest, bools => [qw(resume)], known => [qw(sid key owner max since-ms now-ms root log-dir)]);
    my $sid = args::init_sid($opt);
    args::need($opt, qw(key owner), ($verb eq 'take' ? qw(max since-ms now-ms) : ()));
    for my $k (qw(key owner)) { die "usage: --$k is 1 to 64 of a-z, 0-9 and -\n" unless $opt->{$k} =~ /\A[a-z0-9-]{1,64}\z/ }
    my $d = rc::sid_dir();
    if (!defined $d) { args::out('REFUSED: ' . (rc::root_reason('log_dir') // 'no-watch')); return 3 }
    $d .= '/continue-claims';
    if ($verb eq 'void') {
        for my $c (claims($d)) { void($d, $c) if $c->{key} eq $opt->{key} && $c->{owner} eq $opt->{owner} }
        args::out('ok');
        return 0;
    }
    for my $k (qw(max since-ms now-ms)) { die "usage: --$k is a number\n" unless $opt->{$k} =~ /\A[0-9]{1,15}\z/ }
    args::out(take($d, $opt));
    return 0;
}

sub take {
    my ($d, $o) = @_;
    my $now = $o->{'now-ms'};
    util::mkdir_p($d);
    for (1 .. 100) {
        my @all = claims($d);
        for my $c (@all) {
            next unless $c->{key} eq $o->{key} && !$c->{void};
            return 'TAKEN' if $c->{owner} ne $o->{owner};
            # asked again by the load that holds it (it did not hear the answer, or could not send yet)
            void($d, $c);
        }
        my @hour = sort { $a <=> $b } map { $_->{at} } grep { !$_->{void} && $now - $_->{at} < $HOUR && $_->{at} > $o->{'since-ms'} } @all;
        return 'BUDGET' if $o->{resume} && $RESUMES <= grep { !$_->{void} && $_->{resume} && $now - $_->{at} < $DAY } @all;
        return 'CAP ' . (@hour && $o->{max} > 0 ? $hour[@hour - $o->{max}] + $HOUR : $now + $HOUR) if @hour >= $o->{max};
        my $n = (@all ? $all[-1]{n} : 0) + 1;
        if (link_new(sprintf('%s/%06d', $d, $n), join(' ', $o->{key}, $o->{owner}, $now, $o->{resume} ? 1 : 0) . "\n")) {
            prune($d, $now, @all);
            return 'CLAIMED';
        }
    }
    die "no free number in $d\n";
}

# The claims by number. One that cannot be read counts as a resume made when its file was: never fewer.
sub claims {
    my ($d) = @_;
    opendir(my $h, $d) or return ();
    my %f = map { $_ => 1 } readdir $h;
    closedir $h;
    my @out;
    for my $f (sort grep { /\A[0-9]{6}\z/ } keys %f) {
        my ($key, $owner, $at, $resume) = (util::read_file("$d/$f") // '') =~ /\A(\S+) (\S+) ([0-9]+) ([01])\n/;
        push @out, { n => 0 + $f, f => $f, key => $key // '', owner => $owner // '', at => $at // 1000 * ((stat "$d/$f")[9] // time), resume => $resume // 1, void => $f{"$f.void"} ? 1 : 0 };
    }
    return @out;
}

sub void {
    my ($d, $c) = @_;
    util::write_excl("$d/$c->{f}.void", '', 0600);
    $c->{void} = 1;
}

sub link_new {
    my ($path, $data) = @_;
    my $tmp = sprintf('%s.%d-%06d.tmp', $path, $$, int(rand(1_000_000)));
    util::write_excl($tmp, $data, 0600) or return 0;
    my $ok = link($tmp, $path);
    my ($exists, $why) = ($!{EEXIST}, "$!");
    unlink $tmp;
    die "link $path: $why\n" unless $ok || $exists;
    return $ok ? 1 : 0;
}

# Claims older than a day go; the newest number always stays (the next one is made from it).
sub prune {
    my ($d, $now, @all) = @_;
    for my $c (@all) { unlink("$d/$c->{f}", "$d/$c->{f}.void") if $now - $c->{at} > $DAY + $HOUR }
}

exit(args::main(\&run, @ARGV));
