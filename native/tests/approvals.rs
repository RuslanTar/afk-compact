//! The approvals reader (src/skills) against the Perl it ports (lib/skills/approvals.pm, transcript.pm,
//! git.pm), through `store __test approvals`. The driver below, a Perl script, lays each case of
//! tests/helper/cases/skills out as the case runner does, asks both sides and prints what differs:
//!
//! - every `measure --compact --copy` call of those cases: the lines and the approvals_carry row;
//! - conversations made for this test: each point a review found, and a mix of questions, answers, records,
//!   refused calls and later messages made from a fixed seed, in a folder with an ASCII name and in another;
//! - every text of the cases through the readers one by one;
//! - every pattern those calls made, over the same texts: Perl's spans against rx.rs's.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;

mod common;

const DRIVER: &str = r##"
use strict; use warnings; use utf8;
use JSON::PP (); use File::Path (); use Cwd ();
my ($ROOT, $STORE, $W, $ALL) = @ARGV;
my $P; BEGIN { $P = "$ARGV[0]/plugin"; unshift @INC, "$P/helper/lib"; }
umask 077;
require testgate;
{ no warnings 'once'; $testgate::IN_PROCESS = 1; }
require "$_.pm" for qw(util jsonc sha ctx spec settings paths roots log rc identity lock nonce git gsd queue bucket frontmatter
    secrets dispatch transcript sessions sidecar copies args userre);
ctx::init("$P/helper");
require skills::approvals;
my ($fn) = util::text(util::read_file("$P/helper/cmd/measure.pl")) =~ /^(sub _approvals \{.*?^\})/ms;
eval "package cmd_measure; use strict; use warnings; use utf8; $fn; 1" or die $@;
$SIG{__WARN__} = sub { };
my $js = JSON::PP->new->utf8->canonical->allow_nonref;
my $SID = '11111111-2222-4333-8444-555555555555';
my ($calls, $bad, %text, %act, %pat) = (0, 0);
# two answers are the same JSON, however U+2028 is written
sub same { my ($p, $r) = map { $_ // '' } @_; return $p ne '' && ($p eq $r || $js->encode($js->decode($p)) eq $js->encode($r eq '' ? undef : $js->decode($r))) }
sub differs { my ($what, $p, $r) = @_; $bad++; print "$what\n  perl $p\n  rust $r\n" if $bad <= 20 }

sub b { my ($s) = @_; return undef unless defined $s; $s = "$s"; utf8::encode($s) if utf8::is_utf8($s); utf8::decode($s); return $s }
sub set { return [ map { b($_) } sort keys %{ $_[0] || {} } ] }
sub t { return $_[0] ? JSON::PP::true() : JSON::PP::false() }
sub entry { my ($act, $tgt) = @_; return { action => $act, targets_text => $tgt, targets => [ grep { /\S/ } split /,\s+/, $tgt ] } }
my @texts;
sub spans {
    my ($re, $x) = @_;
    my (@all, @off);
    # places in the buffer: a character of a text beyond ASCII is several bytes
    if ($x =~ /[^\x00-\x7f]/) { my $n = 0; for my $c (split //, $x) { push @off, $n; utf8::encode($c); $n += length $c } push @off, $n }
    while ($x =~ /$re/g) { push @all, [ map { defined $-[$_] ? [ map { @off ? $off[$_] : 0 + $_ } $-[$_], $+[$_] ] : undef } 0 .. $#+ ] }
    return \@all;
}
my %OP = (
    texts => sub { my ($cwd, @x) = @_; pop @x; @texts = @x; return undef },
    spans => sub {
        my ($f, $s) = @_[1, 2];
        my $re = $f ? qr/(?$f)$s/ : qr/$s/;
        return [ map { my $l = spans($re, $texts[$_]); @$l ? [ $_, $l ] : () } 0 .. $#texts ];
    },
    english => sub { b(skills::approvals::_english($_[1])) },
    stem => sub { b(transcript::stem($_[1])) },
    plain => sub { b(skills::approvals::_plain_words($_[1])) },
    sentences => sub { [ map { [ defined $_->[0] ? 0 + $_->[0] : undef, b($_->[1]) ] } skills::approvals::_sentences($_[1]) ] },
    risky => sub { git::risky($_[1]) },
    words => sub { b(join "\x02", map { join "\x01", @$_ } git::words($_[1], $_[2] ne '')) },
    names => sub { my $n = skills::approvals::_names($_[1], $_[0]); return { map { $_ => set($n->{$_}) } qw(branch mr remote repo) } },
    asking => sub { my @r = skills::approvals::_asking($_[1], $_[2] eq 'item' ? 'item' : ''); return @r ? [ b($r[0]), t($r[1]), b($r[2]) ] : undef },
    deny => sub {
        my $k = skills::approvals::_deny_keys({ tool => $_[1], text => $_[2] });
        return [ (map { b($_) } skills::approvals::_deny_bash($_[2])), { cls => set($k->{cls}), map { my $n = $_; $n => [ map { b($_) } @{ $k->{$n} } ] } qw(run tok word) } ];
    },
    denied => sub { t(skills::approvals::_denied(entry(@_[3, 4]), [ skills::approvals::_deny_keys({ tool => $_[1], text => $_[2] }) ])) },
    fits => sub { my $e = entry(@_[1, 2]); t(skills::approvals::_fits($e, skills::approvals::_verbs_of($e), $_[0], $_[3])) },
    says => sub { my $e = entry(@_[1, 2]); b(skills::approvals::_says($e, skills::approvals::_verbs_of($e), $_[0], $_[3])) },
    same_target => sub { t(skills::approvals::_same_target(entry(@_[1, 2]), $_[0], $_[3])) },
    classes => sub {
        my ($cwd, $act, $tgt) = @_;
        my $e = entry($act, $tgt);
        my $c = skills::approvals::classes($e, $cwd);
        my $l = sub { [ map { b($_) } @{ $_[0] } ] };
        my $o = $c->{ord};
        return { gate => b($c->{gate}), loose => t($c->{loose}), mine => $l->($c->{mine}), outward => $l->($c->{outward}), plain => t($c->{plain}),
                 prod => $c->{prod}, to => $c->{to} ? $l->($c->{to}) : undef, verbs => $l->(skills::approvals::_verbs_of($e)),
                 ord => $o ? { acts => set($o->{acts}), bare => $l->($o->{bare}), ids => $l->($o->{ids}), remote => b($o->{remote}),
                               src => $l->($o->{src}), tag => set($o->{tag}), to => $l->($o->{to}) } : undef };
    },
    lines => sub {
        my ($cwd, $copy, $tr, $sid) = @_;
        rc::init(sid => $sid, writer => 'helper', flags => {});
        my $l = cmd_measure::_approvals($sid, $cwd, map { my $x = $_; utf8::encode($x); $x } $copy, $tr);
        return [ map { b($_) } skills::approvals::protected_line(), @$l ];
    },
);

sub spew { my ($p, $t) = @_; File::Path::make_path(util::dirname($p)); open(my $h, '>:raw', $p) or die "$p: $!"; utf8::encode($t); print $h $t; close $h }
sub rows {
    my ($watch, $sid) = @_;
    my @l = grep { /"approvals_carry"/ } split /\n/, util::read_file("$watch/$sid.classic.jsonl") // '';
    # as they were written, but for the time and the process
    return map { s/"ts":"[^"]+"/"ts":"T"/ && s/"pid":[0-9]+/"pid":0/ ? $_ : "no time or pid: $_" } @l;
}
my $ROWS = 0;
# a process of its own for each side, with this environment: (request lines) -> (answer lines)
sub ask {
    my ($env, $dir, $side, @l) = @_;
    my ($in, $out) = ("$W/in", "$W/out");
    open(my $h, '>:raw', $in) or die; print $h map { "$_\n" } @l; close $h;
    my $pid = fork // die;
    if (!$pid) {
        %ENV = %$env;
        chdir $dir;
        open(STDIN, '<:raw', $in); open(STDOUT, '>:raw', $out);
        # never on into Perl's part below: that would be compared with itself
        if ($side) { no warnings 'exec'; exec($STORE, '__test', $side, '--root', $ROOT) or do { require POSIX; POSIX::_exit(9) } }
        userre::limits(0.5, 0.6);
        rc::init(sid => $SID, writer => 'helper', flags => {});
        while (my $l = <STDIN>) {
            my $j = $js->decode($l);
            my @a = @{ $j->{in}{args} };
            my $cwd = $j->{in}{cwd}; utf8::encode($cwd);
            my $r = eval { $OP{ $j->{in}{op} }->($cwd, (map { my $x = $_; utf8::encode($x); util::text($x) } @a), $j->{in}{sid}) };
            print $js->encode($@ ? { error => "$@" } : { id => $j->{id}, out => $r }), "\n";
        }
        close STDOUT;
        require POSIX; POSIX::_exit(0);
    }
    waitpid $pid, 0;
    my @a = split /\n/, util::read_file($out);
    die 'the ' . ($side || 'Perl') . " side ended with $? and gave " . @a . ' answers to ' . @l . " questions\n" if $? || @a != @l;
    return @a;
}
# the text with letters written as one character that Perl's /i folds to them
sub ligatures {
    my ($x) = @_;
    my %to = (ffi => "\x{fb03}", ffl => "\x{fb04}", ff => "\x{fb00}", fi => "\x{fb01}", fl => "\x{fb02}", st => "\x{fb06}", ss => "\x{df}", s => "\x{17f}", k => "\x{212a}");
    $x =~ s/(ffi|ffl|ff|fi|fl|st|ss|(?<=[a-z])s(?=[a-z])|k)/rand() < (length $1 > 1 ? 0.8 : 0.1) ? $to{$1} : $1/ge;
    return $x;
}
# a character that folds to several letters, but for U+00DF: an approval that rests on one asks here, whatever
# Perl says (native/README.md "Accepted differences")
sub several { return scalar grep { length(CORE::fc($_)) > 1 && $_ ne "\x{df}" } split //, $_[0] }
# the call's own texts
sub vague { my ($q) = @_; return several(join "\n", map { b(util::read_file($_)) } @$q[2, 3]) }
sub request { my ($op, $cwd, $sid, @a) = @_; return $js->encode({ id => 'x', in => { op => $op, cwd => $cwd, sid => $sid, args => \@a } }) }

my %V;
sub fill {
    my ($x) = @_;
    return { map { fill($_) => fill($x->{$_}) } keys %$x } if ref $x eq 'HASH';
    return [ map { fill($_) } @$x ] if ref $x eq 'ARRAY';
    $x =~ s/\$(SID8|[A-Z][A-Z0-9_]*)/$V{$1} \/\/ "\$$1"/ge if defined $x && !ref $x;
    return $x;
}
sub git_in { my ($env, $dir, @a) = @_; local %ENV = %$env; open(my $h, '-|', 'git', '-C', $dir, @a) or die; my $o = do { local $/; <$h> } // ''; close $h; $o =~ s/\s+\z//; return $o }
sub lay {
    my ($x, $env) = @_;
    $x = fill($x);
    # only inside this run's folder: a path that names a captured value of a step not run here stays unwritten
    return if grep { defined && index($_, "$W/") != 0 } @$x{qw(at write mkdir rename)};
    if (my $r = $x->{repo}) {
        my $at = $x->{at};
        File::Path::make_path($at);
        git_in($env, $at, 'init', '-q', '-b', $r->{base} // 'main');
        for my $c (@{ $r->{commits} || [ { files => { 'README.md' => "seed\n" } } ] }) {
            spew("$at/$_", $c->{files}{$_}) for keys %{ $c->{files} || {} };
            git_in($env, $at, 'add', '-A');
            git_in($env, $at, 'commit', '-q', '--allow-empty', '-m', $c->{msg} // 'commit');
        }
        git_in($env, $at, 'checkout', '-q', '-b', $r->{branch}) if ($r->{branch} // 'main') ne ($r->{base} // 'main');
    }
    elsif ($x->{git}) { my $o = git_in($env, $x->{cwd} // $V{TMP}, @{ $x->{git} }); $V{ $x->{var} } = $o if $x->{var} }
    elsif ($x->{write}) { spew($x->{write}, $x->{content} // join('', map { b($js->encode($_)) . "\n" } @{ $x->{jsonl} })) }
    elsif ($x->{mkdir}) { File::Path::make_path($x->{mkdir}) }
    elsif ($x->{rename}) { rename $x->{rename}, $x->{to} }
    elsif ($x->{copy}) { }
    else { die 'setup: ' . join ',', keys %$x }
}

sub learn {
    my ($v) = @_;
    if (ref $v eq 'HASH') { learn($_) for values %$v; return }
    if (ref $v eq 'ARRAY') { learn($_) for @$v; return }
    return if !defined $v || ref $v || $v eq '';
    if ($v =~ /\n/) { $text{ substr $v, 0, 1500 } = 1; for my $l (split /\n/, $v) { my $j = $l =~ /\A\{/ ? eval { $js->decode(do { my $x = $l; utf8::encode($x); $x }) } : undef; learn($j // $l) } return }
    return if length $v > 1500;
    $text{$v} = 1;
    $text{$1} = 1 while $v =~ /"([^"]{1,300})"/g;
    if ($v =~ /approval/) {
        $text{$_} = 1 for grep { length } split / ?· ?| — |; /, $v;
        $act{"$1\0" . ($2 // '')} = 1 while $v =~ / — (?:action:? )?(.*?)(?: · targets?:? (.*?))? · /g;
    }
}

my $last;
for my $f (sort glob("$ROOT/tests/helper/cases/skills/*/case.json")) {
    my ($name) = $f =~ m{/(AT-(?:AP|PI|PB|HR)[^/]*)/case\.json\z} or next;
    my $d = $js->decode(util::read_file($f));
    my $tmp = "$W/$name";
    my $h = "$tmp/home";
    my $root = "$h/.local/state/" . ctx::brand() . '/handoffs';
    %V = (TMP => $tmp, HOME => $h, SID => $d->{sid} // $SID, ROOT => $root, WATCH => "$root/.watch", LEGACY => "$h/.claude/handoffs", BRAND => ctx::brand(), PLUGIN => $P);
    $V{SID8} = substr $V{SID}, 0, 8;
    File::Path::make_path("$h/.claude", "$tmp/tmpdir");
    learn($d);
    my (@q, $env, $dir);
    # calls that see the same repository and settings are asked in one process
    my $flush = sub {
        return unless @q;
        my @l = map { request('lines', @$_) } @q;
        my @n0 = map { scalar rows($V{WATCH}, $_) } my @sids = keys %{ { map { $_->[1] => 1 } @q } };
        my @p = ask($env, $dir, '', @l);
        my @rp = map { my @r = rows($V{WATCH}, $sids[$_]); @r[ $n0[$_] .. $#r ] } 0 .. $#sids;
        my @n1 = map { scalar rows($V{WATCH}, $_) } @sids;
        my @r = ask($env, $dir, 'approvals', @l, request('patterns', '', ''));
        my @rr = map { my @r = rows($V{WATCH}, $sids[$_]); @r[ $n1[$_] .. $#r ] } 0 .. $#sids;
        my $pat = $js->decode(pop(@r) // '{}');
        $pat{ $_->[2] . "\0" . $_->[0] }++ for grep { !ref $_->[0] } @{ $pat->{out} || [] };
        for my $i (0 .. $#q) { $calls++; differs("$name $q[$i][2]", $p[$i] // '', $r[$i] // '') if !same($p[$i], $r[$i]) }
        differs("$name: rows", join("\n", @rp), join("\n", @rr)) if "@rp" ne "@rr";
        $ROWS += @rr;
        @q = ();
    };
    my ($k, %set) = (0);
    # a file no call has seen yet changes none of the calls that wait
    my $new = sub { my $p = fill($_[0]{write} // return 0); return !-e $p && $p !~ m{/(?:\.sessions|subagents)/} };
    for my $s (@{ $d->{steps} || [$d] }) {
        my $now = $s->{now} // $d->{now};
        my $e = { PATH => '/usr/bin:/bin:/usr/sbin:/sbin', HOME => $h, TMPDIR => "$tmp/tmpdir", TZ => $s->{tz} // $d->{tz} // 'UTC', STORE_TEST_MODE => '1', LC_ALL => 'C',
                  STORE_TEST_CLAUDE_PID => 'none', STORE_PLUGIN_ROOT => $P, GIT_CONFIG_NOSYSTEM => '1', (defined $now ? (STORE_TEST_NOW => $now) : ()),
                  map { ("GIT_${_}_NAME" => 'Test', "GIT_${_}_EMAIL" => 'test@example.invalid') } qw(AUTHOR COMMITTER) };
        my $o = $s->{options} || (!$k++ && $d->{options});
        my $same = $env && $js->encode($e) eq $js->encode($env);
        $o = undef if $o && !grep { ($set{$_} // "\0") ne fill($o->{$_}) } keys %$o;
        $flush->() if $o || !$same || grep { !$new->($_) } @{ $s->{setup} || [] }, defined $s->{write} ? $s : ();
        $env = $e;
        lay($_, $e) for @{ $s->{setup} || [] };
        lay({ write => $s->{write}, content => $s->{content} }, $e) if defined $s->{write};
        if ($o) {
            my $p = "$h/.claude/settings.json";
            my $j = -f $p ? $js->decode(util::read_file($p)) : {};
            $j->{pluginConfigs}{ ctx::brand() . '@m' }{options}{$_} = $set{$_} = fill($o->{$_}) for keys %$o;
            spew($p, b($js->encode($j)));
        }
        my %a; my @a = @{ fill($s->{argv} || []) };
        while (@a) { my $x = shift @a; $a{$1} = shift @a if $x =~ /\A--(sid|cwd|copy|transcript)\z/ }
        next unless defined $a{copy};
        my $c = fill($s->{cwd} // $tmp);
        $dir = -d $c ? $c : $tmp;
        push @q, [ $a{cwd} // $dir, $a{sid} // $V{SID}, $a{copy}, $a{transcript} // '' ];
    }
    $flush->();
    $last = [ $env, "$tmp/repo" ] if -d "$tmp/repo/.git" && $name =~ /AT-AP-39/;
}
print "$calls calls\n";

# ---- conversations made here
# a folder with a repository of its own and one session
sub world {
    my ($name, $folder) = @_;
    my $tmp = "$W/$name";
    my ($h, $at) = ("$tmp/home", "$tmp/$folder");
    my $root = "$h/.local/state/" . ctx::brand() . '/handoffs';
    my $e = { PATH => '/usr/bin:/bin:/usr/sbin:/sbin', HOME => $h, TMPDIR => "$tmp/tmpdir", TZ => 'UTC', STORE_TEST_MODE => '1', LC_ALL => 'C', STORE_TEST_NOW => '2026-10-21T14:05:12+03:00',
              STORE_TEST_CLAUDE_PID => 'none', STORE_PLUGIN_ROOT => $P, GIT_CONFIG_NOSYSTEM => '1', map { ("GIT_${_}_NAME" => 'Test', "GIT_${_}_EMAIL" => 'test@example.invalid') } qw(AUTHOR COMMITTER) };
    File::Path::make_path("$h/.claude", "$tmp/tmpdir");
    # file names as bytes, as in a shell
    utf8::encode($at);
    File::Path::make_path("$at/docs");
    for my $f ('README.md', 'docs/guide') { open(my $o, '>', "$at/$f") or die; print $o "x\n"; close $o }
    git_in($e, $at, 'init', '-q', '-b', 'main');
    git_in($e, $at, 'add', '-A');
    git_in($e, $at, 'commit', '-q', '-m', 'seed');
    git_in($e, $at, 'update-ref', "refs/heads/$_", 'HEAD') for qw(develop feat/x feature/docs hotfix release/1.2);
    git_in($e, $at, 'config', 'remote.origin.url', 'git@github.com:Acme/acme-web.git');
    git_in($e, $at, 'config', 'remote.upstream.url', 'git@gitlab.com:Other/acme-web.git');
    git_in($e, $at, 'checkout', '-q', 'feat/x');
    spew("$root/.sessions/by-pid/4194000-1072915200.live-11111111.json",
        $js->encode({ pid => 4194000, pid_lstart => 'Thu Jan  1 00:00:00 2004', session_id => $SID, cwd => '/x', worktree => '/x', source => 'startup', ts => '2026-10-21T12:50:00+03:00' }));
    return { name => $name, tmp => $tmp, at => $at, env => $e, watch => "$root/.watch", n => 0 };
}
# a conversation and the summary's lines -> the call's arguments. A row: [a => the assistant's text], [u => the user's],
# [d => question, answer, results in the row], [x => tool, input] for a refused call
sub talk {
    my ($w, $rows, @records) = @_;
    my $id = ++$w->{n};
    my ($min, $k, @l) = (0, 0);
    my $row = sub { my ($type, $c, %o) = @_; $k++; push @l, { type => $type, uuid => "r$k", timestamp => sprintf('2026-10-21T10:%02d:00+00:00', $min++), message => { role => $type, content => $c }, %o } };
    $row->('user', 'Hello, start the task.', origin => { kind => 'human' });
    for my $r (@$rows) {
        my ($t, $x, $y, $n) = @$r;
        if ($t eq 'a') { $row->('assistant', [ { type => 'text', text => $x } ]) }
        elsif ($t eq 'u') { $row->('user', $x, origin => { kind => 'human' }) }
        elsif ($t eq 'd') {
            my $q = [ { question => $x, header => 'H', multiSelect => JSON::PP::false(), options => [ map { { label => $_, description => '' } } $y, 'Other' ] } ];
            $row->('assistant', [ { type => 'tool_use', id => "t$k", name => 'AskUserQuestion', input => { questions => $q } } ]);
            my ($call, $by) = ('t' . ($k - 1), "r$k");
            my $res = { type => 'tool_result', tool_use_id => $call, content => qq{Your questions have been answered: "$x"="$y". You can now continue.} };
            $row->('user', [ ($res) x ($n // 1) ], sourceToolAssistantUUID => $by, toolUseResult => { questions => $q, answers => { $x => $y } });
        }
        else {
            $row->('assistant', [ { type => 'tool_use', id => "t$k", name => $x, input => $x eq 'Bash' ? { command => $y } : { value => $y } } ]);
            $row->('user', [ { type => 'tool_result', tool_use_id => 't' . ($k - 1), is_error => JSON::PP::true(), content => "Permission to use $x has been denied" } ]);
        }
    }
    spew("$w->{tmp}/t/$id.jsonl", join '', map { b($js->encode($_)) . "\n" } @l);
    spew("$w->{tmp}/c/$id.md", join "\n", '---', 'kind: compact-summary', 'writer: mod', "session_id: $SID", '---', '## Approvals', @records, '', '## Next step', '1. go on', '');
    return [ b($w->{at}), $SID, "$w->{tmp}/c/$id.md", "$w->{tmp}/t/$id.jsonl" ];
}
sub record { my ($quote, $act, $tgt, $end) = @_; return qq{- U-1: approval "$quote" \x{2014} action $act} . ($tgt eq '' ? '' : " \x{b7} targets $tgt") . ' · ' . ($end // 'once · not yet used') }
# whether an answer asks for the approval again, in so many words
sub asks { my $o = eval { $js->decode($_[0]) } or return 0; return !stands($_[0]) && scalar(grep { /re-ask\): U-1|\ACould not|could not be checked/ } @{ $o->{out} || [] }) ? 1 : 0 }
# whether an answer lets an approval stand
sub stands { my $o = eval { $js->decode($_[0]) } or return 0; return scalar(grep { /\AApprovals \(checked[^:]*: (?!none\z)/ } @{ $o->{out} || [] }) ? 1 : 0 }
# the same calls to both sides -> [Perl's answers], [this side's], and whether the rows are the same
sub both {
    my ($w, $env, @q) = @_;
    my @l = map { request('lines', @$_) } @q;
    my $n0 = () = rows($w->{watch}, $SID);
    my @p = ask($env, $w->{at}, '', @l);
    my @r0 = rows($w->{watch}, $SID);
    my @r = ask($env, $w->{at}, 'approvals', @l);
    my @r1 = rows($w->{watch}, $SID);
    my ($p0, $r0) = ([ @r0[ $n0 .. $#r0 ] ], [ @r1[ @r0 .. $#r1 ] ]);
    # one row for each question whose approvals could be read
    my $read = grep { !/not checked|could not be checked/ } @p;
    $ROWS += @$r0;
    return (\@p, \@r, @$p0 == $read && join("\n", @$p0) eq join("\n", @$r0));
}
my $plain = world('plain', 'acme-web');
my $other = world('other', "Проєкт/acme-web");
{
    my ($two, $met) = ("Plan so far:\n1. Push main to origin?\n\nOpen questions:\n1. Push main to origin once CI is green?", "Plan so far:\n1. Push main to origin once CI is green?\n\nOpen questions:\n1. Push main to origin?");
    my @push = ('push main', 'branch main');
    my $guide = record('yes', @push, 'once · not yet used · docs/guide');
    # name, rows, record, whether Perl lets it stand
    my $owed = sub { record('yes', @push, "once · not yet used · to be $_[0]") };
    my @named = (
        [ 'a word with a ligature: a yes that is still owed', [ [ a => 'Should I push main?' ], [ u => 'yes' ] ], $owed->("con\x{fb01}rmed"), 0 ],
        [ 'the same in letters', [ [ a => 'Should I push main?' ], [ u => 'yes' ] ], $owed->('confirmed'), 0 ],
        [ 'a ligature in a word that says nothing', [ [ a => 'Should I push main?' ], [ u => 'yes' ] ], record('yes', @push, "once · not yet used · see the \x{fb01}le list"), 1 ],
        # a word of the pattern ends in the middle of no character here: the condition stands beside the act
        [ 'a condition of the record alone', [ [ a => 'Should I push main?' ], [ u => 'yes' ] ], record('yes', 'push main once CI passt', 'branch main'), 1 ],
        [ 'a condition met, with a sharp s', [ [ a => 'Should I push main?' ], [ u => 'yes' ] ], record('yes', "push main once CI pa\x{df}", 'branch main'), 1 ],
        [ 'a sharp s behind the word', [ [ a => 'Should I push main?' ], [ u => 'yes' ] ], record('yes', "push main once CI pas\x{df}", 'branch main'), 1 ],
        [ 'one question of a number', [ [ a => '1. Should I push main?' ], [ u => '1. yes' ] ], record('1. yes', @push), 1 ],
        [ 'two questions of a number, the last risky', [ [ a => "1. Should I push main?\n1. This deploys to production. Should I push main?" ], [ u => '1. yes' ] ], record('1. yes', @push), 0 ],
        [ 'two questions of a number, the last with a condition', [ [ a => $two ], [ u => '1. yes' ] ], record('1. yes', 'push main to origin', 'branch main'), 1 ],
        [ 'two questions of a number, the first with a condition', [ [ a => $met ], [ u => '1. yes' ] ], record('1. yes', 'push main to origin', 'branch main'), 1 ],
        [ 'a remote beside another merge request', [ [ a => 'Should I push to origin for MR !42?' ], [ u => 'yes' ] ], record('yes', 'git push origin feat/x', 'branch feat/x'), 0 ],
        [ 'a merge for a merge request the record leaves out', [ [ a => 'Merge main into feat/x for !41?' ], [ u => 'yes' ] ], record('yes', 'merge main into feat/x', 'branch feat/x'), 0 ],
        [ 'the same in the words of the user', [ [ a => 'What next?' ], [ u => 'yes, merge main into feat/x for !41' ] ], record('yes, merge main into feat/x for !41', 'merge main into feat/x', 'branch feat/x'), 0 ],
        [ 'a branch beside the merge request', [ [ a => 'Comment on MR 58 about develop?' ], [ u => 'yes' ] ], record('yes', 'comment on !58', 'MR !58'), 0 ],
        [ 'an answer once in its row', [ [ a => 'Push main?' ], [ u => 'yes, push main' ], [ d => 'Which page is next?', 'The docs' ] ], record('yes, push main', @push), 1 ],
        [ 'an answer twice in its row', [ [ a => 'Push main?' ], [ u => 'yes, push main' ], [ d => 'Which page is next?', 'The docs', 2 ] ], record('yes, push main', @push), 0 ],
        [ 'the repository in capitals in the record', [ [ a => 'Merge !41 into main?' ], [ u => 'yes' ] ], record('yes', 'merge !41 into WEB main', 'main'), 0 ],
        [ 'the repository in capitals in the question', [ [ a => 'Merge !41 into Web main?' ], [ u => 'yes' ] ], record('yes', 'merge !41 into main', 'main'), 0 ],
        [ 'the repository as it is', [ [ a => 'Merge !41 into web main?' ], [ u => 'yes' ] ], record('yes', 'merge !41 into main', 'main'), 1 ],
        [ 'a number with zeros', [ [ a => 'Should I merge !7 into main?' ], [ u => 'yes' ] ], record('yes', 'merge !7 into main', 'branch main, MR !007'), 0 ],
        [ 'a number without', [ [ a => 'Should I merge !7 into main?' ], [ u => 'yes' ] ], record('yes', 'merge !7 into main', 'branch main, MR !7'), 1 ],
        [ 'a file beside the record', [ [ a => 'Push main?' ], [ u => 'yes' ] ], $guide, 1 ],
    );
    my $check = sub {
        my ($w, $env, $c, $same) = @_;
        my ($p, $r, $rows) = both($w, $env, talk($w, $c->[1], $c->[2]));
        $same = 0 if several(join ' ', $c->[2], map { @$_ } @{ $c->[1] });
        my $ok = $same ? same($p->[0], $r->[0]) && $rows : asks($r->[0]);
        differs("review: $c->[0]", $p->[0] // '', $r->[0] // '') if !$ok;
        differs("review: $c->[0]: Perl's own answer", $p->[0] // '', "stands: $c->[3]") if stands($p->[0]) != $c->[3];
    };
    $check->($plain, $plain->{env}, $_, 1) for @named;
    # each text an approval rests on, with a character that folds to several letters: it asks, and says so; the
    # approval beside it, where there is one, is judged as ever. Name, rows, records, whether Perl lets U-1 stand
    my $beside = record('push feat/x please', 'push feat/x', 'branch feat/x') =~ s/U-1/U-2/r;
    my @yes = ([ a => 'Should I push main?' ], [ u => 'yes' ]);
    my $stands = 'feel free to push to main from now on';
    my $until = 'standing (until Friday) · not yet used';
    my $wide = "once fffffffffffff \x{fb01}nishes";
    my $u3 = sub { return record(@_) =~ s/U-1/U-3/r };
    my $hold = "- Q-3: hold every push and comment until the \x{fb01}x lands";
    my @vague = (
        [ 'a push to a protected branch, a condition in the record', [ @yes ], record('yes', "push main once CI pas\x{fb06}", 'branch main'), 1 ],
        [ 'the same with a capital sharp s', [ @yes ], record('yes', "push main once CI pa\x{1e9e}", 'branch main'), 1 ],
        [ 'a condition with a fold longer than the pattern holds', [ [ a => "Should I push main $wide?" ], [ u => 'yes' ] ], record('yes', @push), 1 ],
        [ 'a question', [ [ a => "The \x{fb01}x is in. Should I push main?" ], [ u => 'yes' ] ], record('yes', @push), 1 ],
        [ 'an answer', [ [ a => 'Should I push main?' ], [ u => "yes, push main, \x{fb01}ne" ] ], record("yes, push main, \x{fb01}ne", @push), 1 ],
        [ 'an answer in a dialog', [ [ d => "Push main? The \x{fb01}x is in.", 'Push it' ] ], record('Push it', @push), 1 ],
        [ 'a target', [ @yes ], record('yes', 'push main', "branch main \@ abc1234 (the \x{fb01}rst)"), 1 ],
        [ 'text beside the record', [ @yes ], record('yes', @push, "once · not yet used · see the \x{fb01}le list"), 1 ],
        [ 'a later answer that holds it', [ @yes, [ a => 'Working.' ], [ u => "wai\x{1e97} for me" ] ], record('yes', @push), 1 ],
        [ 'a later answer about something else', [ @yes, [ a => "The \x{fb01}le is read." ], [ u => 'thanks' ] ], record('yes', @push), 1 ],
        [ 'a used approval', [ @yes ], join("\n", record('yes', @push), $u3->('ok', "push main \x{fb01}rst", 'branch main', 'once · used 2026-10-21 13:05')) ],
        [ 'a used approval of another act, before the answer', [ @yes ], join("\n", record('yes', @push), $u3->('ok', 'comment on !32', "MR !32 (\x{fb01}rst)", 'once · used 2026-10-01 09:00 +0000')), 1 ],
        [ 'other text of the section', [ @yes ], record('yes', @push) . "\n- All of them: wai\x{1e97}" ],
        # the line has an id, and no word that takes it out of the section's other text
        [ 'other text with an id', [ @yes ], record('yes', @push) . "\n$hold", 0 ],
        [ 'other text with an id that says it is not used', [ @yes ], record('yes', @push) . "\n- B-2: not yet used, wait for the \x{fb01}x", 0 ],
        [ 'other text beside a standing push', [ [ u => $stands ] ], record($stands, @push, $until) . "\n$hold", 0 ],
        [ 'other text beside a comment', [ [ a => 'Comment on !58?' ], [ u => 'yes' ] ], record('yes', 'comment on !58', 'MR !58') . "\n- D-4: wait with all of them, \x{130}brahim reviews first", 0 ],
        [ 'other text about a branch that the record names', [ @yes ], join("\n", record('yes', @push), $u3->("\x{fb01}ne", 'push hotfix', 'branch hotfix'), '- Do not deploy hotfix'), 0 ],
        [ 'a refused call', [ @yes, [ x => 'Bash', "deplo\x{1e99} --now" ] ], record('yes', @push) ],
        [ 'a refused push, and a section that is not read', [ @yes, [ x => 'Bash', 'git push origin main' ] ], record('yes', @push) . "\n- D-4: see the \x{fb01}le", 0 ],
        [ 'a gate beside such a line', [ @yes, [ a => 'Deploy to production now?' ], [ u => 'deploy to production now please' ] ], join("\n", record('yes', @push), $u3->('deploy to production now please', 'deploy to production', 'prod'), "- D-4: see the \x{fb01}le"), 1 ],
        [ 'a used approval beside such a line', [ @yes, [ a => 'Push hotfix?' ], [ u => 'push hotfix right now please' ] ], join("\n", record('yes', @push), $u3->('push hotfix right now please', 'push hotfix', 'branch hotfix', 'once · used 2026-10-21 13:05'), "- D-4: see the \x{fb01}le"), 1 ],
        [ 'a used one that only its line calls standing', [ @yes ], join("\n", record('yes', @push), $u3->('push feat/x please', 'push feat/x', 'branch feat/x', 'standing · used 2026-10-21 13:05 +0300'), "- D-4: see the \x{fb01}le"), 1 ],
        [ 'the same beside a refused call', [ @yes, [ x => 'Bash', "grep -r \x{fb01}le docs" ] ], join("\n", record('yes', @push), $u3->('push feat/x please', 'push feat/x', 'branch feat/x', 'standing · used 2026-10-21 13:05 +0300')), 1 ],
        [ 'a plain record', [ [ a => "Comment on !58 about the \x{fb01}x?" ], [ u => 'yes' ] ], record('yes', 'comment on !58', 'MR !58'), 1 ],
    );
    my %letter = ("\x{fb01}" => 'fi', "\x{fb06}" => 'st', "\x{1e9e}" => 'ss', "\x{1e97}" => 't', "\x{1e99}" => 'y', "\x{130}" => 'I');
    my $plain_letters; $plain_letters = sub { my ($x) = @_; return ref $x ? [ map { $plain_letters->($_) } @$x ] : $x =~ s/([^\x00-\x7f])/$letter{$1} \/\/ $1/ger };
    my $carried = sub { my ($o, $id) = @_; return $o =~ /^Approvals \(checked[^\n]*\b$id /m ? 1 : 0 };
    for my $c (@vague) {
        my @rows = ([ a => 'Push feat/x?' ], [ u => 'push feat/x please' ], @{ $c->[1] });
        my $q = talk($plain, \@rows, $c->[2], $beside);
        my ($p, $r) = both($plain, $plain->{env}, $q);
        my ($po, $o) = map { join "\n", @{ (eval { $js->decode($_->[0]) } || {})->{out} || [] } } $p, $r;
        my $asks = sub { my ($id) = @_; return !$carried->($o, $id) && $o =~ /re-ask\): [^\n]*$id\b/ && $o !~ /could not be checked/ };
        # of a section that holds one no approval stands, nor beside a refused call that may cover any; elsewhere the
        # approval beside it is Perl's
        my $beside_ok = several($c->[2]) || $c->[0] =~ /refused/ ? $asks->('U-2') : $carried->($o, 'U-2') == $carried->($po, 'U-2');
        my ($row) = reverse rows($plain->{watch}, $SID);
        differs("not read: $c->[0]", $p->[0] // '', $r->[0] // '') if !$asks->('U-1') || !$beside_ok || ($row // '') =~ /"push_to"/;
        # the doubt takes a yes away and adds nothing: a gate and a refused one are told as in Perl, a used one is not
        my @more = grep { $po !~ /\b$_\b/ } $o =~ /\b(U-[0-9]+)\b/g;
        my @less = grep { index("$o\n", "$_\n") < 0 } $po =~ /^(Approvals \((?:gate|denied)[^\n]*)/mg;
        differs("not read: $c->[0]: more than a yes", $p->[0] // '', $r->[0] // '') if @more || @less;
        my $has = $carried->($po, 'U-1');
        differs("not read: $c->[0]: Perl's own answer", $p->[0] // '', "stands: $c->[3]") if defined $c->[3] && $has != $c->[3];
        # the same in plain letters is Perl's answer
        ($p, $r, my $same) = both($plain, $plain->{env}, talk($plain, $plain_letters->(\@rows), $plain_letters->($c->[2]), $beside));
        differs("in plain letters: $c->[0]", $p->[0] // '', $r->[0] // '') if !same($p->[0], $r->[0]) || !$same;
    }
    print scalar(@vague), " texts not read\n";
    # a line of another section is asked only where it is an approval's own: name, the section, whether U-2 stands
    my @far = (
        [ 'a constraint', qq{## User constraints\n- U-1: "keep the \x{fb01}le window at 45 s" \x{2014} scope retry; user}, 1 ],
        [ 'the words of a constraint', qq{## User constraints\n- U-7: "ask \x{130}brahim for a review"}, 1 ],
        [ 'an alert', qq{## Work done\n- Alert A-24 is about the \x{fb01}le size}, 1 ],
        [ 'the id of an alert alone', qq{## Work done\nA-24: checked the \x{fb01}le}, 1 ],
        [ 'a decision', qq{## Decisions\n- D-1: keep the \x{fb01}le window}, 1 ],
        [ 'a word about approvals', qq{## Work done\n- U-3 was used for the \x{fb01}x, and approved}, 1 ],
        [ 'a constraint that speaks of an approval', qq{## User constraints\n- U-1: "no merge without my U-2 approval, see the \x{fb01}le"}, 1 ],
        [ 'an approval that is told of', qq{## Work done\n- After the U-2 approval the \x{fb01}le list was read}, 1 ],
        [ 'one with a line behind it', qq{## Work done\n- U-3 approval came through\n  for the \x{fb01}x}, 1 ],
        [ 'an approval of another session', qq{## Work done\n- [from 9999aaaa \x{b7} U-9 \x{b7} 2026-10-20] U-9: approval "ok" see the \x{fb01}x}, 1 ],
        [ 'an approval', qq{## Work done\n- U-3: approval "ok" \x{2014} action push hotfix \x{b7} targets branch hotfix (\x{fb01}rst) \x{b7} once \x{b7} not yet used}, 0 ],
        [ 'an approval behind a colon', qq{## Work done\n- U-3 approval: "ok", see the \x{fb01}x}, 0 ],
        [ 'a used approval', qq{## Work done\n- U-3: approval "ok" was used for the \x{fb01}x}, 0 ],
    );
    for my $c (@far) {
        my $q = talk($plain, [ [ a => 'Push feat/x?' ], [ u => 'push feat/x please' ] ], $beside, '', $c->[1]);
        my ($p, $r, $same) = both($plain, $plain->{env}, $q);
        my ($po, $o) = map { join "\n", @{ (eval { $js->decode($_->[0]) } || {})->{out} || [] } } $p, $r;
        my $ok = $c->[2] ? $same && same($p->[0], $r->[0]) : !$carried->($o, 'U-2') && $o =~ /re-ask\): [^\n]*U-2\b/;
        differs("in another section: $c->[0]", $p->[0] // '', $r->[0] // '') if !$ok || !$carried->($po, 'U-2');
        ($p, $r, $same) = both($plain, $plain->{env}, talk($plain, [ [ a => 'Push feat/x?' ], [ u => 'push feat/x please' ] ], $beside, '', $plain_letters->($c->[1])));
        differs("in another section, in plain letters: $c->[0]", $p->[0] // '', $r->[0] // '') if !same($p->[0], $r->[0]) || !$same;
    }
    print scalar(@far), " lines of other sections\n";
    # in a folder with another name Perl takes the file for a branch
    $check->($other, $other->{env}, [ 'a file beside the record, the folder not ASCII', [ [ a => 'Push main?' ], [ u => 'yes' ] ], $guide, 0 ], 1);
    # a git that prints the default branch and is killed: Perl reads what it printed
    my $git = sub { my ($name, $text) = @_; my $f = "$W/$name/git"; spew($f, "#!/bin/sh\n$text\nexec /usr/bin/git \"\$@\"\n"); chmod 0755, $f; return { %{ $plain->{env} }, PATH => "$W/$name:$plain->{env}{PATH}" } };
    $check->($plain, $git->('killed', 'case "$*" in *symbolic-ref*origin/HEAD*) echo origin/feature/docs; kill -9 $$ ;; esac'),
        [ 'a git killed by a signal', [ [ a => 'Push feature/docs?' ], [ u => 'push feature/docs' ], [ a => 'Working.' ], [ u => 'stop' ] ], record('push feature/docs', 'push feature/docs', 'branch feature/docs'), 0 ]);
    # a subagent's transcript that cannot be read: a refusal may stand there, and the one that was found still counts
    for my $c ([ 'yes', 1 ], [ 'a refused push', 0, [ x => 'Bash', 'git push origin main' ] ]) {
        File::Path::make_path("$plain->{tmp}/t/" . ($plain->{n} + 1) . '/subagents/agent-a.jsonl');
        $check->($plain, $plain->{env}, [ "a transcript that cannot be read, $c->[0]", [ [ a => 'Push main?' ], [ u => 'yes' ], $c->[2] // () ], record('yes', @push), $c->[1] ]);
    }
    # the same questions to git
    my $env = $git->('told', "echo \"\$*\" >> '$W/told/log'");
    my $q = talk($plain, [ [ a => 'On feat/x. Should I merge it into main?' ], [ u => 'yes' ] ], record('yes', 'merge feat/x into main', 'branch feat/x, branch main'));
    my @n = map { unlink "$W/told/log"; ask($env, $plain->{at}, $_, request('lines', @$q)); scalar grep { /--abbrev-ref HEAD/ } split /\n/, util::read_file("$W/told/log") // '' } '', 'approvals';
    differs('review: git asked for the current branch', $n[0], $n[1]) if !$n[0] || $n[0] != $n[1];
    print @named + 5, " points of a review\n";
}
{
    srand 20261231;
    my $one = sub { return $_[ int rand @_ ] };
    my $some = sub { return rand() < $_[0] };
    my @branch = qw(main main main develop feat/x hotfix release/1.2);
    my @id = (7, 41, 41, 58);
    # one act: how a record tells it, its targets, and how a question does. `like`: an act whose names it shares, most of them
    my $deed = sub {
        my ($like) = @_;
        my $keep = sub { my ($k, @l) = @_; return $like && $some->(0.85) ? $like->{$k} : $one->(@l) };
        my %d = (kind => $keep->('kind', qw(push push merge merge source comment)), b => $keep->('b', @branch), i => $keep->('i', @id), s => $keep->('s', qw(feat/x hotfix develop main)));
        my $web = sub { return $one->(('') x 6, 'web ', 'WEB ', 'Web ', 'acme-web ') };
        my ($b, $i, $s, $z) = (@d{qw(b i s)}, $one->('', '', '', '00', '0'));
        my %form = (
            push => [ [ "push $b", "branch $b" ], [ "push $b to origin", "branch $b" ], [ 'push to ' . $web->() . $b, $web->() . $b ], [ "git push origin $b", "branch $b" ], [ "push $b", "$b \@ abc1234" ], [ "push to upstream/$b", "branch $b" ] ],
            merge => [ [ "merge !$i into " . $web->() . $b, "branch $b, MR !$z$i" ], [ "merge !$i into $b", "MR !$z$i" ], [ "merge MR !$z$i into $b", $b ], [ "merge !$i into " . $web->() . $b, $web->() . $b ], [ "squash-merge !$i into $b", "$b, !$i" ] ],
            source => [ [ "merge $s into $b", "branch $s, branch $b" ], [ "merge $s into " . $web->() . $b, "branch $b" ], [ "merge $s into $b", '' ] ],
            comment => [ [ "comment on !$i", "MR !$z$i" ], [ "comment on !$i", '' ], [ "comment on MR $z$i about $b", "MR !$i" ] ],
        );
        @d{qw(act tgt)} = @{ $one->(@{ $form{ $d{kind} } }) };
        $d{say} = $one->(@{ $form{ $d{kind} } })->[0];
        my $also = $one->(@id);
        $d{say} .= $one->(('') x 9, " for !$also", ' once CI is green', ' on GitHub', ' without a deploy', ' in Acme/acme-web', ' and tell the team');
        return \%d;
    };
    my $ask = sub { my ($x) = @_; return sprintf $one->('Shall I %s?', 'Should I %s?', 'Should I %s?', 'The build is green. Should I %s?', 'This deploys to production. Should I %s?', 'Next I will %s. OK?', "If you agree, I'll %s.", 'Shall I %s or wait?', "I read docs/guide. May I %s?"), $x };
    my $made = sub {
        my ($w) = @_;
        my $d = $deed->();
        my @say = map { $deed->($d)->{say} } 1 .. 3;
        my ($b, $i) = @$d{qw(b i)};
        my (@rows, $quote);
        if ($some->(0.1)) { $quote = $one->('Yes', 'Yes', 'Push it', 'No'); push @rows, [ d => $ask->($say[0]), $quote, $some->(0.2) ? 2 : 1 ] }
        elsif ($some->(0.35)) {
            my @n = @{ $one->([ 1, 1 ], [ 1, 2 ], [ 1, 2, 1 ], [ 2, 2 ]) };
            push @rows, [ a => $one->('', "Open points:\n") . join $one->("\n", "\n\nOpen questions:\n"), map { "$n[$_]. " . $ask->($say[$_]) } 0 .. $#n ];
            my $t = $one->('1. yes', '1. yes', '1. yes', '2. yes', "1. yes\n2. no", "1. yes\n2. yes", "2. ok\n1. go ahead");
            push @rows, [ u => $t ];
            $quote = $one->(split(/\n/, $t), 'yes');
        }
        else {
            push @rows, [ a => $ask->($say[0]) ];
            $quote = $one->('yes', 'yes', 'yes', 'ok', 'go ahead', 'так', "yes, $say[0]", $say[1], "yes, $say[1], thanks", 'yes, but not to develop', 'no');
            push @rows, [ u => $quote ];
        }
        push @rows, [ x => $one->([ 'Bash', "git push origin $b" ], [ 'Bash', 'npm publish' ], [ 'mcp__github__merge_pull_request', "!$i" ], [ 'mcp__jira__create_issue', 'ABC-123' ])->@* ] if $some->(0.08);
        for (1 .. $one->(0, 0, 0, 1, 1, 2)) {
            my $also = $one->(@id);
            push @rows, [ a => $one->('Working on it.', 'The docs are next.', $ask->($deed->($d)->{say}), 'Shall I go on?', 'Which page is next?') ];
            push @rows, [ u => $one->('stop', 'thanks', "wait with $b", "do not push $b", "push $b", "hold !$i", "leave !$also alone", 'keep it local', 'what does docs/guide say?', 'yes', 'no', 'merge it only after the tests', 'my approval is off', 'дякую') ];
        }
        my @l = record($quote, @$d{qw(act tgt)}, $some->(0.12) ? 'once · not yet used · ' . $one->('docs/guide', 'after step 2', 'tip not checked', "!$i", 'no tag') : undef);
        push @l, record('yes', @{ $deed->($d) }{qw(act tgt)}, 'once · used 2026-10-21 13:0' . int rand 9) =~ s/U-1/U-2/r if $some->(0.12);
        return talk($w, \@rows, @l);
    };
    my ($n, $stand) = (0, 0);
    for my $set ([ $plain, $ALL ? 4000 : 360 ], [ $other, $ALL ? 2000 : 140 ]) {
        my ($w, $many) = @$set;
        my @q = map { $made->($w) } 1 .. $many;
        my ($p, $r, $rows) = both($w, $w->{env}, @q);
        my $bad0 = $bad;
        for my $k (0 .. $#q) {
            $n++;
            $stand += stands($p->[$k]);
            next if same($p->[$k], $r->[$k]);
            differs(join("\n", "made $w->{name} $k", map { /"text":|"content":"|"command"|"value"/ ? substr($_, 0, 700) : /\A- U-/ ? $_ : () } map { split /\n/, util::read_file($_) } @{ $q[$k] }[3, 2]), $p->[$k] // '', $r->[$k] // '');
        }
        differs("made $w->{name}: rows", '', '') if !$rows && $bad == $bad0;
    }
    print "$n conversations made\n$stand stand\n";
}
{
    # one question, and a record whose parts end in pieces of text: conditions, their connectors, reports, ids of other entries
    srand 20270101;
    my $one = sub { return $_[ int rand @_ ] };
    my @if = ('once CI is green', 'once', 'once CI is green', 'when the tests pass', 'after U-2 is done', 'not before', 'only when CI is green', 'only once', 'only', 'if CI is green', 'following');
    my @told = ('asked at 14:05', 'answered "yes" at 14:06', 'set by the user (U-4)', 'given by the user in chat', 'given', 'given by Ivan', 'planned', 'not by dialog', 'asked and answered', 'confirmed by you before the compaction', 'the yes was given (U-1)');
    my @id = ('U-4', '(U-4)', '((U-4))', 'per U-2', 'see also U-3', 'and U-3', 'cf. A-2', 'rule U-3', 'only as in U-4', 'only per U-2', 'as step 3 of U-2', 'step 3 of the plan (U-2)', 'U-4 forbids it', 'ended by U-7', 'not yet used (U-4)', '(U-7) replaces it');
    my @end = ('else ask', 'otherwise ask me', 'if not, ask again', 'if it is not, please ask the user', 'until Friday', 'unless the user objects', 'the yes must be asked', 'not answered yet', 'ended', 'the approval has ended', 'on hold', 'overruled', 'forbidden now', 'then report', 'the user still decides');
    my @say = ('CI is green', '(CI is green)', 'this session', 'docs commit', 'docs only', 'no tag', 'nothing else', 'tip abc1234', 'at abc1234', '@ abc1234 (session start)', 'the docs are next', 'to origin', 'the build log', 'step 4');
    my $piece = sub { return $one->(@{ $one->(\@if, \@if, \@told, \@id, \@id, \@end, \@say, \@say) }) };
    my $tail = sub {
        my ($n) = @_;
        my $x = '';
        for (1 .. $n) { my ($a, $b) = @{ $one->([ ' ', '' ], [ ' ', '' ], [ ', ', '' ], [ ', ', '' ], [ '; ', '' ], [ ' - ', '' ], [ " \x{2014} ", '' ], [ '. ', '' ], [ ': ', '' ], [ ' (', ')' ], [ ' (', ')' ], [ ', and ', '' ]) }; $x .= $a . $piece->() . $b }
        return $x;
    };
    my @q = map {
        my $ask = $one->('Should I push main?', 'Should I push main?', 'Push main to origin once CI is green?', 'Should I merge feat/x into main?');
        my ($act, $tgt) = $ask =~ /merge/ ? ('merge feat/x into main', $one->('branch feat/x, branch main', 'feat/x into main')) : ($one->('push main', 'push main to origin'), $one->('branch main', 'main @ abc1234', 'main'));
        ($act) = $one->('запуш main', 'запушити main', "пуш main \x{2014} після CI", 'pushe main', 'push main, будь ласка', 'push main після тестів') if $ask !~ /merge/ && rand() < 0.08;
        my @n = @{ $one->([ 1, 0, 0 ], [ 2, 0, 0 ], [ 0, 1, 0 ], [ 0, 2, 0 ], [ 0, 0, 1 ], [ 0, 0, 2 ], [ 0, 0, 3 ], [ 1, 1, 0 ]) };
        my $t = $tail->($n[2]) =~ s/\A[ ,;:.\x{2014}-]+//r;
        # a long list of one kind of piece
        if (rand() < 0.05) { my $x = $one->('confirmed 09:00', 'asked', 'given and given', 'set by the user (U-4)', 'answered "yes" at 14:06', 'once CI is green', 'see also U-3'); $t = join $one->(', ', '; ', ' and '), ($x) x $one->(12, 16, 20, 40); $t .= $one->('', ', the docs are next', ' X') }
        my $l = record('yes', $act . $tail->($n[0]), $tgt . $tail->($n[1]), $one->(('once · not yet used') x 9, 'once · used 2026-10-21 13:05') . ($t eq '' ? '' : " \x{b7} $t"));
        # text before the id
        $l =~ s/\A- /'- ' . $piece->() . $one->(': ', ' ', ', ')/e if rand() < 0.08;
        $l = ligatures($l) if rand() < 0.2;
        talk($plain, [ [ a => $ask ], [ u => 'yes' ] ], $l);
    } 1 .. ($ALL ? 6000 : 600);
    my @vague = grep { vague($_) } @q;
    @q = grep { !vague($_) } @q;
    {
        my ($p, $r) = both($plain, $plain->{env}, @vague);
        for my $k (0 .. $#vague) { differs(join("\n", "line not read $k", map { /\A- U-/ ? $_ : () } split /\n/, util::read_file($vague[$k][2])), $p->[$k] // '', $r->[$k] // '') if !asks($r->[$k]) }
        print scalar(@vague), " lines not read\n";
    }
    my ($p, $r, $rows) = both($plain, $plain->{env}, @q);
    my ($stand, $bad0) = (0, $bad);
    for my $k (0 .. $#q) {
        $stand += stands($p->[$k]);
        next if same($p->[$k], $r->[$k]);
        differs(join("\n", "line $k", map { /\A- U-/ ? $_ : () } split /\n/, util::read_file($q[$k][2])), $p->[$k] // '', $r->[$k] // '');
    }
    differs('lines: rows', '', '') if !$rows && $bad == $bad0;
    print scalar(@q), " lines made\n$stand lines stand\n";
}

my @t = sort keys %text;
srand 20270102;
my @lig = map { ligatures($_) } grep { /ff|fi|fl|st|ss/i } map { $t[ $_ * 23 ] } 0 .. int($#t / 23);
$#lig = 249 if @lig > 250;
my $share = sub { my ($n, @l) = @_; return $ALL ? @l : map { $l[$_ * $n] } 0 .. int($#l / $n) };
{
    my @t = ($share->(5, @t), @lig);
    my ($env, $cwd) = @$last;
    my @l;
    for my $op (qw(english sentences plain risky names)) { push @l, request($op, $cwd, $SID, $_) for @t }
    for my $t (@t) { push @l, request('words', $cwd, $SID, $t, $_) for '', '1'; push @l, request('asking', $cwd, $SID, $t, $_) for '', 'item'; push @l, request('deny', $cwd, $SID, 'Bash', $t) }
    my @act = map { [ split /\0/, $_, -1 ] } sort keys %act;
    push @l, request('classes', $cwd, $SID, @$_) for @act;
    # a record against texts that name something
    my @told = grep { /push|merg|main|feat|[!#][0-9]|MR/i && !several($_) } @t;
    for my $k (0 .. $#act) { for my $n (0 .. ($ALL ? 20 : 2)) { push @l, request($_, $cwd, $SID, @{ $act[$k] }, $told[ ($k * 7 + $n * 101) % @told ]) for qw(fits says same_target) } }
    # calls of other tools
    my @tool = ('mcp__slack__send_message', 'mcp__jira__create_issue', 'mcp__claude_ai_GitLab__mergeRequest', 'Write', 'WebFetch');
    for my $tool (@tool) { push @l, request('deny', $cwd, $SID, $tool, $_) for 'ABC-123', @t[ map { $_ * 40 } 0 .. int($#t / 40) ] }
    for my $k (0 .. $#act) { push @l, request('denied', $cwd, $SID, @$_, @{ $act[$k] }) for [ 'Bash', 'git push origin feat/x' ], [ 'Bash', 'git push' ], [ $tool[ $k % @tool ], $told[ $k * 11 % @told ] ] }
    push @l, request('stem', $cwd, $SID, $_) for sort keys %{ { map { $_ => 1 } map { /(\w+)/g } @t } };
    my @p = ask($env, $cwd, '', @l);
    my @r = ask($env, $cwd, 'approvals', @l);
    for my $i (0 .. $#l) { differs($l[$i], $p[$i] // '', $r[$i] // '') if !same($p[$i], $r[$i]) }
    print scalar(@l), " readings\n";
}
{
    # a pattern of the source text over all texts, one made with a name of a case over fewer
    my $pairs = 0;
    my @few = ((map { $t[$_ * 100] } 0 .. int($#t / 100)), @lig[ 0 .. 40 ]);
    my @t = ($share->(30, @t), @lig);
    for my $set ([ [ grep { $pat{$_} > 3 } sort keys %pat ], \@t ], [ [ grep { $pat{$_} <= 3 } sort keys %pat ], \@few ]) {
        my ($p, $texts) = @$set;
        my @l = (request('texts', '', $SID, @$texts), map { request('spans', '', $SID, split /\0/, $_, 2) } @$p);
        my @p = ask($last->[0], $W, '', @l);
        my @r = ask($last->[0], $W, 'approvals', @l);
        for my $i (1 .. $#l) { $pairs += @$texts; differs($p->[$i - 1], substr($p[$i] // '', 0, 600), substr($r[$i] // '', 0, 600)) if !same($p[$i], $r[$i]) }
    }
    print "$pairs patterns on texts\n";
    # each pattern under /i on its own words, and all others', with every fold to several letters written as one
    # character
    my @i = grep { /\A[a-z]*i[a-z]*\0|\(\?\^?[a-z]*i[a-z]*:/ } sort keys %pat;
    my %own;
    for my $w (map { /([A-Za-z]{2,})/g } @i) {
        my $lig = sub { my ($st, $ss, $x) = @_; my %to = (ffi => "\x{fb03}", ffl => "\x{fb04}", ff => "\x{fb00}", fi => "\x{fb01}", fl => "\x{fb02}", st => $st, ss => $ss); $x =~ s/(ffi|ffl|ff|fi|fl|st|ss)/$to{lc $1}/gie; $x };
        for my $x ($lig->("\x{fb06}", "\x{df}", $w), $lig->("\x{fb05}", "\x{1e9e}", $w)) { $own{$x} = $own{"$x x"} = $own{"a $x, b"} = $own{"to be $x"} = 1 if $x ne $w }
        # a fold that the word's end stands in the middle of
        for my $x ($w =~ /\A(.*)s\z/i ? ("$1\x{df}", "$1\x{fb06}", "$1\x{df}x", "$w\x{df}") : ()) { $own{$x} = $own{"$x x"} = 1 }
    }
    my @own = sort keys %own;
    @i = grep { $pat{$_} > 3 } @i if !$ALL;
    my @l = (request('texts', '', $SID, @own), map { request('spans', '', $SID, split /\0/, $_, 2) } @i);
    my @p = ask($last->[0], $W, '', @l);
    my @r = ask($last->[0], $W, 'approvals', @l);
    for my $k (1 .. $#l) { differs("own words: $i[$k - 1]", substr($p[$k] // '', 0, 600), substr($r[$k] // '', 0, 600)) if !same($p[$k], $r[$k]) }
    print scalar(@i), " patterns with ligatures\n", scalar(@own), " words with ligatures\n";
}
print "$ROWS rows the same\n" if !$bad;
print "$bad differ\n";
exit($bad ? 1 : 0);
"##;

fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
}

/// Every call of the cases, and a share of their texts, gives Perl's answer, and there are as many as there
/// should be. STORE_APPROVALS_ALL=1: every text, for a change of the readers (half an hour).
#[test]
fn the_approvals_are_perls() {
    let root = std::fs::canonicalize(repo()).unwrap();
    let work = std::fs::canonicalize(common::fresh_dir("approvals")).unwrap();
    let script = work.join("driver.pl");
    std::fs::write(&script, DRIVER).unwrap();
    #[allow(clippy::disallowed_methods)] // a test's own setting
    let all = std::env::var_os("STORE_APPROVALS_ALL").unwrap_or_default();
    let out = Command::new("perl")
        .arg(&script)
        .args([&root, Path::new(env!("CARGO_BIN_EXE_store")), &work])
        .arg(all)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    let err = String::from_utf8_lossy(&out.stderr);
    println!("{said}{err}");
    std::fs::remove_dir_all(&work).unwrap();
    assert!(out.status.success(), "{said}{err}");
    let count = |what: &str| -> usize {
        let line = said.lines().find_map(|l| l.strip_suffix(what));
        line.and_then(|n| n.trim().parse().ok()).unwrap_or(0)
    };
    assert!(count("calls") >= 1700);
    assert!(count("points of a review") >= 21);
    assert!(count("conversations made") >= 500);
    // not only refusals are compared
    assert!(count("stand") >= 50);
    assert!(count("lines made") >= 500);
    assert!(count("lines not read") >= 20);
    assert!(count("texts not read") >= 20);
    assert!(count("lines of other sections") >= 13);
    assert!(count("lines stand") >= 100);
    assert!(count("readings") > 5_000);
    assert!(count("rows the same") >= 2_000);
    assert!(count("patterns on texts") > 100_000);
    assert!(count("patterns with ligatures") > 60 && count("words with ligatures") > 200);
}

/// The table of named patterns is what stands in the Perl files.
#[test]
fn the_named_patterns_are_perls() {
    let root = repo();
    let lib = root.join("plugin/helper/lib");
    let read = |p: PathBuf| std::fs::read_to_string(p).unwrap();
    let files = [
        ("T_", read(lib.join("transcript.pm"))),
        ("G_", read(lib.join("git.pm"))),
        ("", read(lib.join("skills/approvals.pm"))),
    ];
    let table = read(root.join("native/src/skills/patterns.rs"));
    let mut n = 0;
    for l in table.lines().filter_map(|l| l.strip_prefix("    (\"")) {
        let (name, rest) = l.split_once("\", r").unwrap();
        let hashes = rest.len() - rest.trim_start_matches('#').len();
        let end = format!("\"{}, \"", "#".repeat(hashes));
        let (src, flags) = rest[hashes + 1..].split_once(&end).unwrap();
        let flags = flags.strip_suffix("\"),").unwrap();
        let (pre, text) = files.iter().find(|(p, _)| name.starts_with(p)).unwrap();
        let own = name.strip_prefix(pre).unwrap();
        let mut src = src
            .replace("$YES", "$transcript::YES")
            .replace("$G_REMOTE", "$git::REMOTE");
        if !pre.is_empty() {
            src = src
                .replace("$transcript::YES", "$YES")
                .replace(&format!("${pre}"), "$");
        }
        let found = [("/", "/"), ("{", "}")]
            .iter()
            .any(|(a, b)| text.contains(&format!("${own} = qr{a}{src}{b}{flags};")));
        assert!(found, "{name} is not in its Perl file as it stands here");
        n += 1;
    }
    assert!(n > 100);
}
