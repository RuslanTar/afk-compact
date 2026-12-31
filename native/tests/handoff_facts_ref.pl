# The Perl side of cmd_skills.rs `facts_of_a_handoff`: it stands in for a stage's helper/main.pl and answers as
# `store __test handoff_facts` does. The approvals' readers are taken out of skills::measure_handoff::run.
use strict; use warnings;
use FindBin (); use lib "$FindBin::Bin/lib";
use JSON::PP ();
require $_ for qw(util.pm jsonc.pm sha.pm ctx.pm spec.pm git.pm roots.pm settings.pm paths.pm log.pm identity.pm lock.pm
                  userre.pm secrets.pm rc.pm bucket.pm args.pm transcript.pm dispatch.pm nonce.pm frontmatter.pm sidecar.pm
                  sessions.pm repomode.pm evidence.pm detect.pm ledger.pm gsd.pm queue.pm handoff_turn.pm jobrec.pm);
require $_ for qw(skills/util.pm skills/cli.pm skills/spec.pm skills/core.pm skills/ctx.pm skills/store.pm skills/gitfacts.pm
                  skills/measure_handoff.pm);
ctx::init($FindBin::Bin);
umask 077;
my $js = JSON::PP->new->utf8->canonical;
my $in = $js->decode(join '', <STDIN>)->{in};
{
    no warnings qw(redefine once);
    *skills::approvals::own_relation = sub { return ($in->{own}, '') };
    *skills::approvals::handoff_lines = sub { return ([], undef) };
    *skills::approvals::protected_line = sub { return () };
}
my $lines = skills::measure_handoff::run($in->{handoff}, undef, sid => $in->{sid}, cwd => $in->{cwd});
print $js->encode({ id => undef, out => join("\n", @$lines) }), "\n";
