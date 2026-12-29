package git;
# lib/git.pm: read-only git facts with budgets.
# macOS guard: when `git` resolves to /usr/bin/git (a CLT stub on a Mac
# without the Command Line Tools), `xcode-select -p` must exit 0 first; otherwise
# no git process starts and git facts read `unavailable`.
use strict;
use warnings;
use utf8;

my $AVAIL;
my $BIN;

sub available {
    return $AVAIL if defined $AVAIL;
    $BIN = util::which('git');
    if (!$BIN) { $AVAIL = 0; return 0 }
    if ($^O eq 'darwin') {
        my $real = util::real_path($BIN) // $BIN;
        if ($BIN eq '/usr/bin/git' || $real eq '/usr/bin/git') {
            my $xs = util::which('xcode-select') // (-x '/usr/bin/xcode-select' ? '/usr/bin/xcode-select' : undef);
            my $r = $xs ? util::run([$xs, '-p'], timeout_ms => 2000) : { exit => 1 };
            if ($r->{exit} != 0) { $AVAIL = 0; return 0 }
        }
    }
    $AVAIL = 1;
    return 1;
}

# run git with a timeout and optional stdin bytes; -> run result, or {exit => -2, unavailable => 1}
sub cmd {
    my ($cwd, $args, $timeout_ms, $stdin) = @_;
    return { exit => -2, out => '', unavailable => 1, ms => 0 } unless available();
    util::trace('git');
    # `out` is the bytes git printed: paths (toplevel, git dir) stay bytes; the text
    # parts (branch, status lines) are decoded once where they are read
    return util::run([$BIN, "-C", util::fsb($cwd), @$args], timeout_ms => $timeout_ms // 2000,
                     env => { GIT_OPTIONAL_LOCKS => "0", LC_ALL => "C", GIT_TERMINAL_PROMPT => "0" },
                     (defined $stdin ? (stdin => $stdin) : ()));
}

# 1 ignored, 0 not ignored, -1 timed out, undef unknown (no git / error)
sub check_ignore {
    my ($wt, $path, $timeout_ms) = @_;
    my $r = cmd($wt, ['check-ignore', '-q', '--no-index', $path], $timeout_ms // 2000);
    return -1 if $r->{timed_out};
    return undef if $r->{unavailable};
    return 1 if $r->{exit} == 0;
    return 0 if $r->{exit} == 1;
    return undef;
}

# check_ignore_forms(wt, [paths], timeout) -> [[1, "source\0line\0pattern"] | [0], ...] in the
# order given, or -1 (timed out) / undef (unknown: no git, an error, output of the wrong shape).
# One git call for all paths: with -z --stdin git prints four NUL-terminated fields per path
# (source, line, pattern, path), so no text is parsed and a source path holding `:1:` or a tab
# cannot move a field; -n prints empty fields for a path no pattern matches. With -v git also
# names a negated last match (`!x`); that path is not ignored. Paths read from --stdin are not
# turned into NFC the way command-line paths are (core.precomposeUnicode on macOS), so callers
# pass only `./`-relative paths that NFC leaves as they are (roots::_ignored).
sub check_ignore_forms {
    my ($wt, $paths, $timeout_ms) = @_;
    my $r = cmd($wt, ['check-ignore', '-v', '-n', '-z', '--stdin', '--no-index'], $timeout_ms // 2000,
                join('', map { "$_\0" } @$paths));
    return -1 if $r->{timed_out};
    return undef if $r->{unavailable};
    return undef unless $r->{exit} == 0 || $r->{exit} == 1;
    my @f = split /\0/, $r->{out} // '', -1;
    pop @f if @f && $f[-1] eq '';
    return undef unless @$paths && @f == 4 * @$paths;
    my @a;
    while (@f) {
        my ($src, $line, $pat) = splice(@f, 0, 4);
        push @a, ($line eq '' || $pat eq '' || substr($pat, 0, 1) eq '!') ? [0] : [1, "$src\0$line\0$pat"];
    }
    return \@a;
}

# where(cwd) -> {in_git, toplevel, common_dir, repo, branch, head} with one or two calls. repo is
# bytes on every branch, as git's output is: a character cwd's name joined to the byte root
# (bucket.pm) encoded the root twice. Git for Windows prints the toplevel and the common dir in
# drive form (C:/x): they are read in this platform's form here, where they enter
# (util::posix_form), so repo mode, GSD and the buckets see /c/x under MSYS (sitting 4, P1).
sub where {
    my ($cwd, $timeout_ms) = @_;
    my $res = { in_git => 0, repo => (defined $cwd ? util::basename(util::fsb($cwd)) : undef) };
    return { %$res, unavailable => 1 } unless available();
    return $res unless defined $cwd && -d $cwd;
    my $r = cmd($cwd, ['rev-parse', '--path-format=absolute', '--git-common-dir', '--show-toplevel', 'HEAD'], $timeout_ms // 2000);
    if ($r->{timed_out}) { return { %$res, timeout => 1 } }
    my @l = split /\n/, $r->{out};
    if ($r->{exit} != 0 && @l < 2) {
        my $r2 = cmd($cwd, ['rev-parse', '--git-common-dir', '--show-toplevel'], $timeout_ms // 2000);
        return $res unless $r2->{exit} == 0;
        @l = split /\n/, $r2->{out};
        $l[0] = util::clean_path(util::posix_form($l[0]), $cwd) if @l;
    }
    return $res unless @l >= 2;
    $res->{in_git} = 1;
    $res->{common_dir} = util::posix_form($l[0]);
    $res->{toplevel} = util::posix_form($l[1]);
    $res->{head} = (defined $l[2] && $l[2] =~ /^[0-9a-f]{7,64}$/) ? $l[2] : undef;
    my $cd = $res->{common_dir};
    $cd =~ s{/+$}{};
    $res->{repo} = util::basename(util::dirname($cd));
    my $b = cmd($cwd, ['symbolic-ref', '--short', '-q', 'HEAD'], $timeout_ms // 2000);
    ($res->{branch} = util::text($b->{out})) =~ s/\s+$// if $b->{exit} == 0;
    return $res;
}

# measure(cwd, budget_ms) -> {status: ok|timeout|unavailable|not-git, branch, head,
#   porcelain => [first 20], count, ahead, behind, upstream (set|none|gone), ms, op, toplevel}
sub measure {
    my ($cwd, $budget_ms) = @_;
    my $t0 = util::clock_ms();
    my $deadline = $t0 + ($budget_ms // 2000);
    my $left = sub { my $l = $deadline - util::clock_ms(); return $l < 50 ? 50 : $l };
    return { status => 'unavailable', ms => 0 } unless available();
    return { status => 'not-git', ms => 0 } unless defined $cwd && -d $cwd;
    my $r = cmd($cwd, ['status', '--porcelain=v1', '--branch', '--untracked-files=normal'], $left->());
    my $ms = sub { util::clock_ms() - $t0 };
    return { status => 'timeout', ms => $ms->() } if $r->{timed_out} || util::clock_ms() >= $deadline;
    return { status => 'not-git', ms => $ms->() } if $r->{exit} != 0;
    my @lines = split /\n/, util::text($r->{out});    # status lines and the branch are text
    my $head_line = (@lines && $lines[0] =~ /^## /) ? shift @lines : '';
    my ($branch, $ahead, $behind, $upstream) = (undef, 0, 0, 'none');
    if ($head_line =~ /^## (.*)$/) {
        my $rest = $1;
        my $tr = ($rest =~ s/ \[([^\]]*)\]$//) ? $1 : '';
        $rest =~ s/^No commits yet on //;
        my $up;
        ($branch, $up) = split /\.\.\./, $rest, 2;
        # `branch...remote/branch` names an upstream; ` [gone]` says its ref no longer exists. With
        # none (a new local branch, a detached HEAD) ahead and behind are not known, not 0.
        $upstream = !defined $up || $up eq '' ? 'none' : $tr eq 'gone' ? 'gone' : 'set';
        ($ahead) = $tr =~ /ahead (\d+)/;
        ($behind) = $tr =~ /behind (\d+)/;
    }
    $branch = undef if defined $branch && $branch =~ /^HEAD/;
    my $h = cmd($cwd, ['rev-parse', '--short=12', 'HEAD'], $left->());
    return { status => 'timeout', ms => $ms->() } if $h->{timed_out};
    my $head = $h->{exit} == 0 ? ($h->{out} =~ /^(\S+)/)[0] : undef;
    # one call for the git dir and the work-tree top, so a caller needs no second git::where
    my $gd = cmd($cwd, ['rev-parse', '--absolute-git-dir', '--show-toplevel'], $left->());
    my ($op, $top);
    if ($gd->{exit} == 0) {
        # in this platform's form, as git::where reads them (Git for Windows: C:/x)
        my ($d, $t) = map { util::posix_form($_) } split /\n/, $gd->{out};
        if (defined $d && $d =~ /\S/) {
            $op = 'merge' if -e "$d/MERGE_HEAD";
            $op = 'rebase' if -d "$d/rebase-merge" || -d "$d/rebase-apply";
        }
        $top = $t if defined $t && $t =~ m{^/};
    }
    my $count = scalar @lines;
    return { status => 'ok', branch => $branch, head => $head, porcelain => [@lines[0 .. ($count > 20 ? 19 : $count - 1)]],
             count => $count, ahead => 0 + ($ahead // 0), behind => 0 + ($behind // 0), upstream => $upstream, op => $op, toplevel => $top,
             ms => $ms->() };
}

# Reading command lines (0.1.27), for approvals (skills/approvals.pm) and the watcher
# (watch/rows.pm). Nothing here runs git.

# words(text) -> ([word, ...], ...): the commands of a shell line, split at `&&`, `||`, `;`, `|`,
# `&` and a line break, each as its words without quotes, backslashes and redirects. An apostrophe
# between letters and a quote that is never closed are plain characters, so prose reads too.
sub words {
    my ($text) = @_;
    my $s = $text // '';
    my (@seg, @w, $cur);
    my $word = sub { push @w, $cur if defined $cur; undef $cur };
    my $end = sub { $word->(); push @seg, [@w] if @w; @w = () };
    while (1) {
        if ($s =~ /\G\\\n/gc) { next }
        elsif ($s =~ /\G\\(.)/gcs) { $cur .= $1 }
        elsif ($s =~ /\G(?<=[A-Za-z])'(?=[A-Za-z])/gc) { $cur .= "'" }
        elsif ($s =~ /\G'([^']*)'/gc) { $cur .= $1 }
        elsif ($s =~ /\G"((?:[^"\\]|\\.)*)"/gcs) { $cur .= $1 =~ s/\\(["\\\$`])/$1/gr }
        elsif (!defined $cur && $s =~ /\G(?:[0-9]*[<>]&[0-9-]|(?:[0-9]+|&)?[<>]+[ \t]*[^\s;&|<>]+)/gc) { next }
        elsif ($s =~ /\G[ \t\r]+/gc) { $word->() }
        elsif ($s =~ /\G(?:&&|\|\||[;|&\n])/gc) { $end->() }
        elsif ($s =~ /\G(.)/gcs) { $cur .= $1 }
        else { last }
    }
    $end->();
    return @seg;
}

# The options of a push that change neither what is pushed nor what the server or the hooks do.
my %PUSH_PLAIN = map { $_ => 1 } qw(-u --set-upstream -v --verbose -q --quiet --progress --no-progress --porcelain
    -n --dry-run --atomic);
our $REMOTE = qr/(?:origin|upstream|fork|github|gitlab)/;

# plain_push(words of one command) -> the branch an ordinary push goes to ('' when the command
# names none: no refspec, or HEAD), else undef. Ordinary is `git [-C <dir>] push [plain options]
# [<remote> [<branch> | <src>:<dst>]]`: any other option, remote name or character, a second
# refspec, a tag, a `+` or an empty source is not.
sub plain_push {
    my @w = @_;
    return undef unless @w && shift(@w) eq 'git';
    splice @w, 0, 2 if @w > 2 && $w[0] eq '-C';
    return undef unless @w && shift(@w) eq 'push';
    @w = grep { !$PUSH_PLAIN{$_} } @w;
    return undef if @w > 2 || (@w && $w[0] !~ /\A(?:$REMOTE|\.)\z/);
    return '' if @w < 2 || $w[1] =~ /\A(?:HEAD|\@)\z/;
    return undef unless $w[1] =~ m{\A(?:[A-Za-z0-9_@][A-Za-z0-9_./~^@-]*:)?(?:refs/heads/)?([A-Za-z0-9_][A-Za-z0-9_./-]*)\z};
    my $to = $1;
    return $w[1] =~ m{refs/(?!heads/)} || $to eq 'HEAD' ? undef : $to;
}

# plain_pushes(command) -> [branch, ...] when every push in a shell line is ordinary and names its
# branch, else undef. The word "push" anywhere else in the line (a second shell, a commit message)
# leaves it unknown: undef.
sub plain_pushes {
    my ($cmd) = @_;
    my @to;
    for my $w (words($cmd)) {
        my @c = @$w;
        shift @c while @c && $c[0] =~ /\A(?:rtk|proxy|command|time|nice|timeout|-[nk]|[0-9]+[smh]?)\z/;
        my $b = plain_push(@c);
        push @to, $b if defined $b && $b ne '';
    }
    my $n = () = ($cmd // '') =~ /push/gi;
    return @to && $n == @to ? \@to : undef;
}

# risky(text) -> the id of a command in an action line that always asks again, else undef: a
# force-push, a branch or tag delete, `rm -r`, a push of every branch, filter-repo or
# filter-branch. Only a command counts: `git`, `gh`, `glab` or `rm` where a command can stand (or
# a `push` with nothing but options and refs), up to a "not" or an "and". Prose about such an act
# ("push the force-refresh fix", "remove the rm -rf call") is none.
my $NOT = qr/\A(?:no|not|never|without|don't|avoid)\z/i;
my $BEFORE = qr/\A(?:sudo|nohup|time|command|exec|env|xargs|-exec|rtk|\w+=.*|[0-9]+[smh]?|and|then|run|via|using|by|with|-|—|.*[:,])\z/is;
sub risky {
    my ($text) = @_;
    for my $w (words($text)) {
        my @c = map { s/\A[`"'(\$]+//r =~ s/[`"',.;)]+\z//r } @$w;
        for my $i (0 .. $#c) {
            last if $c[$i] =~ $NOT;
            next if $i && $w->[$i - 1] !~ $BEFORE;
            my @a;
            for my $x (@c[$i + 1 .. $#c]) {
                last if $x =~ $NOT || $x =~ /\A(?:and|then|but)\z/i;
                push @a, $x;
            }
            my $r = _risky(lc($c[$i] =~ s{\A.*/}{}sr), @a);
            return $r if defined $r;
        }
    }
    return undef;
}

# _short(\@args, letters, stop) -> 1 when a bundle of short options (`-fu`) holds one of the letters
# before a letter of `stop`, whose value the rest of the word is.
sub _short {
    my ($a, $l, $stop) = @_;
    return scalar grep { /\A-[^-$stop$l]*[$l]/ } @$a;
}

# _long(\@args, option, least) -> 1 when one is that long option or an abbreviation of it, as git
# reads them, of at least so many characters.
sub _long {
    my ($a, $o, $least) = @_;
    return scalar grep { my $x = lc($_ =~ s/=.*//sr); length $x >= $least && index($o, $x) == 0 } @$a;
}

sub _risky {
    my ($cmd, @a) = @_;
    if ($cmd eq 'rm') { return _short(\@a, 'rR', '=') || _long(\@a, '--recursive', 3) ? 'recursive-delete' : undef }
    return 'history-rewrite' if $cmd eq 'git-filter-repo';
    if ($cmd eq 'gh' || $cmd eq 'glab') {
        my $s = join ' ', map { lc } grep { !/\A-/ } @a;
        return 'ref-delete' if $s =~ /\A(?:pr|mr) merge\b/
            && (_short(\@a, 'd', $cmd eq 'gh' ? 'tbFAR' : 'mR') || grep { /\A--(?:delete|remove-source)-branch(?:=true)?\z/ } @a);
        return 'ref-delete' if $s =~ /\Arelease delete\b/ && grep { $_ eq '--cleanup-tag' } @a;
        return 'ref-delete' if grep({ $_ eq 'api' } @a) && grep({ /\A(?:-X|--method=)?DELETE\z/i } @a)
            && grep { m{/(?:git/refs/(?:heads|tags)|repository/(?:branches|tags))/} } @a;
        return undef;
    }
    if ($cmd eq 'git') {
        while (@a && $a[0] =~ /\A-/) { splice @a, 0, $a[0] =~ /\A(?:-[Cc]|--(?:git-dir|work-tree|namespace))\z/ ? 2 : 1 }
        $cmd = lc(shift(@a) // '');
        return 'history-rewrite' if $cmd =~ /\Afilter-(?:repo|branch)\z/;
        return 'ref-delete' if ($cmd eq 'branch' || $cmd eq 'tag') && (_short(\@a, 'dD', 'umFn') || _long(\@a, '--delete', 3));
        return 'ref-delete' if $cmd eq 'update-ref' && _short(\@a, 'd', 'm');
        return undef unless $cmd eq 'push';
    }
    elsif ($cmd ne 'push' || grep { !m{\A(?:-.+|$REMOTE|\S+/\S+)\z} } @a) { return undef }
    # The value of -o and its kind is no option and no refspec.
    my @o;
    while (@a) {
        my $x = shift @a;
        if ($x =~ /\A(?:-o|--push-option|--repo|--receive-pack|--exec)\z/) { shift @a; next }
        push @o, $x;
    }
    return 'force-push' if _short(\@o, 'f', 'o') || grep { /\A(?:--for|\+[^\s+])/i } @o;
    return 'ref-delete' if _short(\@o, 'd', 'o') || _long(\@o, '--delete', 4) || _long(\@o, '--prune', 5) || grep { /\A:[^\s:]/ } @o;
    return 'protected-push' if _long(\@o, '--all', 4) || _long(\@o, '--branches', 3) || _long(\@o, '--mirror', 3)
        || grep { /\*/ } @o;
    return undef;
}

1;
