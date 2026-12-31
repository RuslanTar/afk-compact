# The Perl side of cmd_publish.rs `what_a_handoff_lends`: it stands in for a stage's helper/main.pl and answers
# as `store __test handoff_lines` does: skills::approvals::handoff_lines, its row logged.
use strict; use warnings;
use FindBin (); use lib "$FindBin::Bin/lib";
use JSON::PP ();
require $_ for qw(util.pm jsonc.pm sha.pm ctx.pm spec.pm git.pm roots.pm settings.pm paths.pm log.pm identity.pm lock.pm
                  userre.pm secrets.pm rc.pm bucket.pm args.pm transcript.pm dispatch.pm nonce.pm frontmatter.pm sidecar.pm
                  sessions.pm repomode.pm evidence.pm detect.pm ledger.pm gsd.pm queue.pm handoff_turn.pm jobrec.pm);
require $_ for qw(skills/util.pm skills/cli.pm skills/spec.pm skills/core.pm skills/ctx.pm skills/store.pm skills/gitfacts.pm
                  skills/approvals.pm);
ctx::init($FindBin::Bin);
umask 077;
my $js = JSON::PP->new->utf8->canonical;
my $in = $js->decode(join '', <STDIN>)->{in};
my $ctx = skills::ctx::new({});
my $id = skills::ctx::resolve_sid($ctx, $in->{sid});
my $d = skills::store::read_doc(skills::util::text($in->{handoff}));
my ($lines, $row) = skills::approvals::handoff_lines($d, $ctx, $id->{sid});
$ctx->log('approvals_carry', $row) if $row;
print $js->encode({ id => undef, out => join("\n", @$lines) }), "\n";
