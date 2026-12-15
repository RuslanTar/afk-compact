# pend10.pl <helper dir> <tmp dir>: the prompt's delivery of a page a SessionStart owed (cmd/hook.pl _prompt_page_text) when
# its deadline fires inside the delivery state's write (note_render). Verdict 9 rule 5 (RDC9-03): the owed mark stays,
# so the next prompt carries the page. The index and render are stubbed (a one-page render, no ruling text). Invented.
use strict; use warnings;
my ($hd, $tmp) = @ARGV;
my $lib = "$hd/lib";
unshift @INC, $lib;
for my $m (qw(util jsonc sha ctx spec settings paths roots log rc identity lock nonce git gsd queue bucket frontmatter detect assemble secrets evidence
              dispatch transcript scope sessions sidecar idrange ledger copies rulings rulingspages rulingshealth handoffread measure checkpoint sweep reconcile orphans keyset resumeblock args)) { require "$m.pm" }
ctx::init($hd);
my $sid = '7c7c7c7c-2222-4333-8444-555566667777';
rc::init(sid => $sid, writer => 'helper');
# cmd/hook.pl's subs, without its last line (the command's exit)
my $src = do { local $/; open(my $fh, '<:raw', "$hd/cmd/hook.pl") or die "hook.pl: $!\n"; <$fh> };
$src =~ s/^exit\(cmd_hook::run\(\@ARGV\)\);\s*\z//m or die "hook.pl: no exit line\n";
eval "$src; 1" or die "hook.pl: $@";
my $d = rc::sid_dir() // die "no session dir\n";
util::mkdir_p("$d/rulings");
rulingspages::pending('compact', 'ss', undef);
no warnings 'redefine';
*rulingspages::enabled = sub { 1 };
*rulingspages::index_of = sub { return ({ rows => [] }, 'cached', undef, 0) };
*rulingspages::render = sub { return { n => 1, pages => ['page'], gen => 'g1', chars => [4], full => [], quoted => [], rhs => [] } };
*cmd_hook::_others = sub { [] };
*cmd_hook::_linked = sub { undef };
my $real = \&rulingspages::note_render;
*rulingspages::note_render = sub { die "rulings-deadline\n" };
my $t1 = cmd_hook::_prompt_page_text({ transcript_path => undef }, (-e "$d/rulings/pages.json" ? 1 : 0), (-e "$d/rulings/pending.json" ? 1 : 0));
printf "FIRST text=%s pending=%d\n", (defined $t1 && length $t1 ? $t1 : 'none'), (-e "$d/rulings/pending.json" ? 1 : 0);
*rulingspages::note_render = $real;
my $t2 = cmd_hook::_prompt_page_text({ transcript_path => undef }, (-e "$d/rulings/pages.json" ? 1 : 0), (-e "$d/rulings/pending.json" ? 1 : 0));
printf "SECOND text=%s pending=%d\n", (defined $t2 && length $t2 ? $t2 : 'none'), (-e "$d/rulings/pending.json" ? 1 : 0);
