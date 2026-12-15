# pub9.pl <helper lib> <tmp dir>: a handoff publish's rulings check (rulingshealth::publish) past its deadline (5 ms, a 2 MB
# owner paste) after an earlier finished check counted 0. Prints the count file before and after and what the
# compaction words' reader (sessions::rulings_unfiled) reads. Invented transcript. (Verdict 8 rule 6, RVD8-05, round 9.)
use strict; use warnings;
my ($lib, $tmp) = @ARGV;
unshift @INC, $lib;
for my $m (qw(util jsonc sha ctx spec settings paths roots log rc identity lock nonce git gsd queue bucket frontmatter detect assemble secrets evidence
              dispatch transcript scope sessions sidecar idrange ledger copies rulings rulingspages rulingshealth handoffread measure checkpoint sweep reconcile orphans keyset resumeblock args)) { require "$m.pm" }
(my $hd = $lib) =~ s{/lib\z}{};
ctx::init($hd);
my $sid = '7b7b7b7b-1111-4222-8333-444455556666';
rc::init(sid => $sid, writer => 'helper');
my $dir = "$tmp/pub9-$$";
mkdir $dir;
my $t = "$dir/t.jsonl";
open my $fh, '>', $t or die;
my $n = 0;
my $row = sub {
    my ($role, $hm, $text) = @_;
    $n++;
    my %r = (type => $role, sessionId => $sid, timestamp => "2026-10-21T$hm+03:00", uuid => "u-$n",
             message => { role => $role, content => ($role eq 'user' ? $text : [ { type => 'text', text => $text } ]) });
    $r{origin} = { kind => 'human' } if $role eq 'user';
    print $fh jsonc::encode(\%r), "\n";
};
my $log = join('', map { sprintf("sorrel build step %06d ok in 12 ms on worker plover-%02d\n", $_, $_ % 17) } 1 .. int(2 * 1024 * 1024 / 52));
$row->('user', '09:00:00', 'keep the sorrel drive at 30 GB');
$row->('assistant', '09:00:10', 'Noted.');
$row->('user', '09:01:00', "never wipe the tansy cache\nhere is the build log:\n$log");
$row->('assistant', '09:01:10', 'Noted.');
close $fh;
my $file = sub {
    my $j = rulingshealth::unfiled_read() // {};
    return sprintf('stale=%d read=%d count=%s', (ref $j->{stale} && "$j->{stale}" eq 'true') ? 1 : 0, (ref $j->{read} && "$j->{read}" eq 'true') ? 1 : 0,
                   defined $j->{count} ? $j->{count} : 'none');
};
rulingshealth::_write_json('unfiled.json', sid => $sid, since => undef, count => 0, read => jsonc::true(), pending => []);
my $b = rulingshealth::unfiled_read() // {};
printf "BEFORE count=%s read=%d\n", $b->{count} // 'none', (ref $b->{read} && "$b->{read}" eq 'true') ? 1 : 0;
$rulingshealth::PUBLISH_MS = 5;
my %h = rulingshealth::publish($sid, undef, $t);
my $err;
{
    my $w = rc::watch();
    my $logf = "$w/$sid.classic.jsonl";
    $err = (defined $w && -f $logf && (util::read_file($logf) // '') =~ /"stage":"rulings-publish","error_class":"(\w+)"/) ? $1 : 'none';
}
print "ERR $err\n";
print 'FILE ', $file->(), "\n";
my $r = sessions::rulings_unfiled($sid);
print 'READER ', defined $r ? $r : 'undef', "\n";
unlink $t; rmdir $dir;
