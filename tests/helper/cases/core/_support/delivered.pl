# delivered.pl <rulings dir> <session id> <transcript>: the delivery state a main Stop leaves once it found every page of
# a one-page render made at the transcript's current size, with no start-owed mark (as a start page 1 leaves it).
# VERDICT-21 rule 1 (P5, default deny on delivery): the pages' words need this session's last render since its newest
# compaction delivered, so a case whose subject is another reading (the count, a fork's parent, a subagent's payload)
# writes this before a PreCompact that pins the pages' words. Invented values; no ruling text.
# VERDICT-23 rule 1: a found page keeps its row's place (`fo`, `fu`), as the Stop that found it leaves them. The page's
# row stands in for the transcript's newest main row of this session (its uuid and its line's offset), so a later row
# that a rewind puts off that chain makes it owed again, and rows with no parentUuid keep file order. VERDICT-24 rule 3:
# the live-branch walk (`bw`) is no longer a mark this writes; the next read walks from the tip back to that row.
use strict;
use warnings;
use JSON::PP ();
my ($d, $sid, $tp) = @ARGV;
die "usage: delivered.pl <rulings dir> <sid> <transcript>\n" unless defined $tp;
my $off = -f $tp ? -s _ : 0;
my ($t, $to, $at) = ('', $off, 0);
if ($off && open(my $in, '<:raw', $tp)) {
    while (defined(my $l = <$in>)) {
        my $o = eval { JSON::PP->new->decode($l) };
        my $here = $at;
        $at += length $l;
        next unless ref $o eq 'HASH' && defined $o->{uuid} && !ref $o->{uuid} && $o->{uuid} ne '';
        next if ref $o->{isSidechain} && $o->{isSidechain};
        next if exists $o->{sessionId} && !(defined $o->{sessionId} && $o->{sessionId} eq $sid);
        ($t, $to) = ($o->{uuid}, $here);
    }
    close $in;
}
$to = $off if $t eq '';
for my $p ($d =~ m{\A(.*)/[^/]+\z} ? ($1) : (), $d) { mkdir $p unless -d $p }
my $j = '{"v":1,"sid":"' . $sid . '","gen":"0d0d0d0d","source":"compact","at":"2026-10-21T10:00:00+03:00","offset":' . $off
      . ',"scanned":' . $off . ',"n":1,"ss":1,"logged":true,"done":true,"over":0,"rows":[],"pages":[{"i":1,"chars":100,'
      . '"how":"sessionstart","gens":["0d0d0d0d"],"found":true,"missed":false,"carried":null,"tries":0,"undelivered":false,'
      . '"fu":' . JSON::PP->new->allow_nonref->encode($t) . ',"fo":' . $to . '}]}';
open(my $fh, '>', "$d/pages.json.tmp") or die "pages.json: $!\n";
print $fh "$j\n";
close $fh or die "pages.json: $!\n";
chmod 0600, "$d/pages.json.tmp";
rename "$d/pages.json.tmp", "$d/pages.json" or die "pages.json: $!\n";
unlink "$d/start-owed";
print "delivered offset=$off\n";
