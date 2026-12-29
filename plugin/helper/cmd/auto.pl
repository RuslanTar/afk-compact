# cmd/auto.pl: `auto <verb> --sid S [--dir <watch>] --json '{...}'`: one step on the session's record of
# automatic work (lib/autorec.pm), for the mod (hooks/lib/record.ts).
#   -> one JSON line {"r": <answer>, ..., "rec": <the record as it is now>}
# main.pl loads only the libraries it needs (%SUB_LIBS): a person's prompt waits for `interrupt`.
# --dir is the watch folder `ident` gave the mod; without it the settings say where it is.
use strict;
use warnings;
use utf8;

package cmd_auto;

my %VERB = map { $_ => 1 } qw(interrupt lift open there turn done seen compacted settle pend reserve authorise sent unsent pause cycle evidence);
my %NEED = (interrupt => [qw(how at)], lift => ['at'], open => ['at'], done => [qw(answer gen)], seen => ['id'], compacted => ['id'], settle => ['id'],
            pend => [qw(id kind gen due)], reserve => [qw(id kind gen)], authorise => [qw(id kind gen)], sent => [qw(id at)], unsent => ['id'], pause => ['reason']);
my %WORD = (how => qr/message|esc|clear|exit/, kind => qr/continue|resume|digest|handoff/, reason => qr/2-nonok|thrash|cap/);
my %TURN = (kind => qr/continue|handoff|person|other/);

sub run {
    my ($verb, @rest) = @_;
    die "usage: auto <verb> --sid S --json '{...}'\n" unless defined $verb && $VERB{$verb};
    my ($opt) = args::parse(\@rest, known => [qw(sid dir json root log-dir)]);
    args::need($opt, qw(json));
    my $o = eval { jsonc::decode($opt->{json}) };
    die "usage: --json is one object\n" unless ref $o eq 'HASH';
    # (gen -1: of no generation, since a person acted before the step was asked for.)
    for my $k (qw(now max), qw(born), grep { exists $o->{$_} } qw(gen due at verdict target noted compacted drop refused unsure early asks answer answered calls note finished free user)) {
        die "usage: $k is a number\n" unless defined $o->{$k} && !ref $o->{$k} && $o->{$k} =~ ($k eq 'gen' ? qr/\A(?:-1|[0-9]{1,15})\z/ : qr/\A[0-9]{1,15}\z/);
        $o->{$k} = 0 + $o->{$k};
    }
    for my $k (qw(load rnd), grep { exists $o->{$_} } qw(id token)) {
        die "usage: $k is 1 to 64 of a-z, 0-9 and -\n" unless defined $o->{$k} && !ref $o->{$k} && $o->{$k} =~ /\A[a-z0-9-]{1,64}\z/;
    }
    for my $k (@{ $NEED{$verb} || [] }) { die "usage: $verb needs $k\n" unless defined $o->{$k} }
    die "usage: turn needs kind, calls or note\n" if $verb eq 'turn' && !grep { defined $o->{$_} } qw(kind calls note);
    die "usage: there needs there or answered\n" if $verb eq 'there' && !grep { defined $o->{$_} } qw(there answered);
    my %word = $verb eq 'turn' ? %TURN : %WORD;
    for my $k (grep { defined $o->{$_} } keys %word) { die "usage: no such $k\n" unless $o->{$k} =~ /\A(?:$word{$k})\z/ }
    die "usage: there is {turn, dialogs, draft}\n" if defined $o->{there} && !(ref $o->{there} eq 'HASH' && ref $o->{there}{dialogs} eq 'ARRAY');
    for my $k (qw(pid start token)) { $o->{$k} = defined $o->{$k} ? "$o->{$k}" : '' }
    my $dir = $opt->{dir};
    if (defined $dir) {
        die "usage: --dir is an absolute path\n" unless $dir =~ m{\A/};
        die "usage: --sid is not a session id\n" unless args::valid_sid($opt->{sid}) && !args::reserved_sid($opt->{sid});
    } else {
        args::init_sid($opt);
        $dir = rc::watch();
        if (!defined $dir) { args::out('REFUSED: ' . (rc::root_reason('log_dir') // 'no-watch')); return 3 }
    }
    print STDOUT jsonc::encode_bytes(autorec::run($dir, $opt->{sid}, $verb, $o)) . "\n";
    return 0;
}

exit(args::main(\&run, @ARGV));
