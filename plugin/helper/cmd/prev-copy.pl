# cmd/prev-copy.pl: `prev-copy --sid S --actor main [--text] [--cwd DIR]` -> the ~-abbreviated
# absolute path of this session's newest main copy by frontmatter `date`, or `none`; with --text also
# `none` when that one is a pointer (no summary text in it).
use strict;
use warnings;
use utf8;

package cmd_prev_copy;

sub run {
    my ($opt) = args::parse(\@_, known => [qw(sid actor cwd root log-dir)], bools => [qw(text)]);
    my $sid = args::init_sid($opt);
    my $actor = $opt->{actor} // 'main';
    die "usage: --actor main\n" unless $actor eq 'main';
    my $bk = bucket::resolve($sid, $opt->{cwd} // do { require Cwd; Cwd::getcwd() });
    my $p = copies::prev_copy($sid, $bk->{path}, $opt->{text});
    args::out(defined $p ? util::abbrev($p) : 'none');
    return 0;
}

exit(args::main(\&run, @ARGV));
