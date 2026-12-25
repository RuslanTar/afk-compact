# cmd/reconcile.pl: `reconcile --sid S [--transcript PATH] [--cwd DIR] [--final] [--orphans [--full]]`
# ->
# `reconciled late=<n> unresolved=<n> precompute_not_reused=<n> order_anomaly=<n> undelivered=<n>`,
# with `--orphans`: `; orphans finished=<n> kept=<n> left=<n>` on the same line.
#   --final    this session's run in final mode (no SETTLE_S wait)
#   --orphans  then the cross-session finish pass for ended sessions (≤ 3 sids, 1 s)
#   --full     the backstop: every <watch>/*/pending/, from the start, 10 s, no sid cap (the
#              user-run command the status skill offers)
# A lock record that cannot be written (a full disk) is an error, `error: lock write <file>: <why>`
# on stderr and exit 70: with no line when this session's run did not happen, after the line when
# it was an ended session's.
use strict;
use warnings;
use utf8;

package cmd_reconcile;

# 0.1.4: a session this pass finishes gets the watcher's end pass, as through the hooks (lib/watchcall.pm)
require watchcall;

our $FULL_MS = 10000;

sub run {
    my ($opt) = args::parse(\@_, known => [qw(sid transcript cwd root log-dir disposable-root)], bools => [qw(final orphans full)]);
    my $sid = args::init_sid($opt);
    die "usage: --full needs --orphans\n" if $opt->{full} && !$opt->{orphans};
    my $n = reconcile::run(transcript => $opt->{transcript}, cwd => $opt->{cwd} // do { require Cwd; Cwd::getcwd() },
                           budget_ms => 2000, final => ($opt->{final} ? 1 : 0), cutoff => reconcile::cutoff());
    die $n->{lock_error} if defined $n->{lock_error};
    my $line = reconcile::line($n);
    my $err;
    if ($opt->{orphans}) {
        my $o = $opt->{full} ? orphans::pass(budget_ms => $FULL_MS, max_sids => 1_000_000, full => 1, after => \&watchcall::finished)
                             : orphans::pass(budget_ms => $orphans::PASS_MS, after => \&watchcall::finished);
        $line .= sprintf('; orphans finished=%d kept=%d left=%d', $o->{finished}, $o->{kept}, $o->{left});
        $err = $o->{lock_error};
    }
    { local $| = 1; args::out($line) }    # out before the error, also when both go to one place
    die $err if defined $err;
    return 0;
}

exit(args::main(\&run, @ARGV));
