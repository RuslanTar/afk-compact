package resumeblock;
# lib/resumeblock.pm: the post-compaction resume block:
# resume-context.txt with [midturn]/[nonok], exactly one of [prod-forbid]/[prod-allow], and
# [driver] when the re-measure names this session's Active driver (lib/gsd.pm),
# [auto-mode] when the newest main Stop ran in auto permission mode, [resumed] with the
# fixed first line (0.1.3: this path reads no Step 1, see $RESUMED_FALLBACK) unless a
# script reads the reply (0.1.4, script_reader),
# @session_id@, @saved_copy@, @measured_at@, @remeasure@ (<= 3,000 B), @store@. Total soft
# 6,500 chars (soft, not a hard limit): a block over it logs resume_block_over_soft {nonce, chars}. Hard runtime cap
# 9,500 chars, under the 10,000-char SessionStart cutoff: over it the measured block is cut first,
# at a line boundary. No transcript path.
use strict;
use warnings;
use utf8;

our $MAX_CHARS = 9500;
# measured lines the last build's fit step cut (design §6.1: each delivery counts them)
our $LAST_CUT = 0;
our $SOFT_CHARS = 6500;
# 0.1.3 resume-text A: the [resumed] line's fixed text, as resume.ts RESUMED_FALLBACK. The classic
# SessionStart(compact) payload has no summary, and its copy is saved by PostCompact around the
# same time (the saved-copy line says pending), so this path has no Step 1 to show.
# 0.1.4 probe (Claude Code 2.1.317, a scratch plugin logging both hooks with a 1 s
# PostCompact): in all 6 compactions (3 `claude -p --resume <id> /compact`, 3 `/compact` in a
# terminal session) SessionStart(compact) started and ended before PostCompact started, and the
# mod's session.compact returned after PostCompact. So no copy or summary of this compaction exists
# when this path builds its block: the fixed form stays.
our $RESUMED_FALLBACK = 'Resumed after compaction';

# 0.1.4: CLAUDE_CODE_ENTRYPOINT values whose reply a script reads (`claude -p`: sdk-cli; the
# Agent SDK: sdk-ts, sdk-py). A probe on 2.1.317: every hook of a `-p` run saw sdk-cli, every
# hook of a terminal session cli.
our %SCRIPT_ENTRYPOINTS = map { $_ => 1 } qw(sdk-cli sdk-ts sdk-py);

sub build {
    my (%a) = @_;
    my @tags;
    push @tags, 'midturn' if $a{midturn};
    push @tags, 'nonok' if $a{nonok};
    # step 4 is two tagged lines: exactly one prod tag, prod-allow only when
    # this helper's own unattended_prod_reads (settings file only) is allow. The classic path has
    # no idle signal at SessionStart, so it never pushes idle (never with midturn).
    my $prod = eval { settings::prod(rc::settings()) };
    push @tags, (($prod && ($prod->{reads} // '') eq 'allow') ? 'prod-allow' : 'prod-forbid');
    # @store@ (line 1 of the text defines <store>): the launcher word that
    # handoff_turn::finish_command stands for, as the mod's storeRuntime fills it. A root no
    # quoting can carry (store_path_unquotable) has no word: drop the lines that hold the token.
    my $store = ctx::store_cmd();
    my $re = $a{remeasure} // '';
    # GSD re-entry per session: the re-enter line only beside a measured driver
    # (never with [idle-halt], which this classic path never sets).
    push @tags, 'driver' if $re =~ /^Active driver: /m;
    # In auto permission mode the classifier blocks a gated outward action
    # a carried approval covers (0.1.4: destructive git and external writes; a plain push
    # passes), so [auto-mode] asks first. The mode is the newest main Stop's,
    # which on_Stop already keeps (restart::note_stop); no new probe.
    push @tags, 'auto-mode' if auto_mode(rc::sid_dir());
    # 0.1.3: one fixed first line before any tool call (no handoff ack or idle-again
    # here); 0.1.4: not when a script reads the reply.
    push @tags, 'resumed' unless script_reader();
    my $max = 3000;
    my $text;
    my %rul = rulings_tokens(sub => $a{sub}, fork_unknown => (eval { sessions::fork_unknown($a{sid}) } ? 1 : 0));
    # 0.1.20 (design §3.2, I-34; with the rulings setting on): the fit names the measured lines it cuts
    my $named = length $rul{rulings_words} && defined $store ? "<store> measure --sid $a{sid} --compact --all" : undef;
    $LAST_CUT = 0;
    my $all = $re;
    for (1 .. 12) {
        $text = assemble::asset('res', \@tags, { %rul, session_id => $a{sid}, saved_copy => $a{saved_copy},
                                                  measured_at => $a{measured_at} // util::iso(util::now()),
                                                  remeasure => $re, resume_line => $RESUMED_FALLBACK,
                                                  (defined $store ? (store => $store) : ()) },
                                defined $store ? [] : ['store']);
        last if length($text) <= $MAX_CHARS;
        $max -= 400;
        last if $max < 200;
        # off: the earlier release's fit, byte for byte (each pass caps the last one's text)
        $re = defined $named ? measure::cap([split /\n/, $all], $max, named => $named) : measure::cap([split /\n/, $re], $max);
    }
    # design §6.1: the measured lines left out of the block (the measure's own cap and this fit)
    $LAST_CUT = $re =~ /^\(\+([0-9]+) lines?(?: cut: [^\n]*)?\)\z/m ? 0 + $1 : 0;
    rc::emit('resume_block_over_soft', [nonce => $a{nonce}, chars => length($text)]) if length($text) > $SOFT_CHARS;
    return $text;
}

# 0.1.20 rulings pages (lib/rulingspages.pm): the two words of the block that name them, as the
# mod's resume.ts rulingsTokens fills them. With the setting rulings_pages off (false), the 0.1.18
# words byte for byte.
our $RULINGS_WORDS = ' (words: the rulings pages)';
our $SAVED_COPY_RULE = '; skip the saved copy';
# the [handoff] line's read rule: any part the summary leaves to the handoff (lane 3, design §7.3)
our $SEE_HANDOFF_ON = 'Before you act on a part the summary leaves to it (`see handoff`, an id range, a pointer), read that part there.';
our $SEE_HANDOFF_OFF = 'Where the summary says `see handoff`, read that part there before you act on it.';
# Verdict 3 DC3-12: a subagent's block (sub => 1) gets no pages, so it keeps the 0.1.18 words of
# both (the [handoff] read rule follows the setting). Verdict 4 rule 10: so does the block of a fork
# whose parent is not known (fork_unknown => 1): its pages cannot show the parent's rulings.
sub rulings_tokens {
    my (%a) = @_;
    my $v = eval { rc::val('rulings_pages') };
    my $on = $v ? 1 : 0;    # off when false, its default, or not read
    my $pg = $on && !$a{sub} && !$a{fork_unknown} ? 1 : 0;
    return (rulings_words => ($pg ? $RULINGS_WORDS : ''), saved_copy_rule => ($pg ? '' : $SAVED_COPY_RULE),
            see_handoff => ($on ? $SEE_HANDOFF_ON : $SEE_HANDOFF_OFF));
}

# script_reader() -> 1 when a script reads this session's reply, so the block has no [resumed]
# line (0.1.4, as the mod's resume.ts scriptReader): CLAUDE_CODE_ENTRYPOINT, which Claude Code
# sets for the hooks it runs, names `claude -p` or the Agent SDK (%SCRIPT_ENTRYPOINTS); any other
# value (cli, claude-desktop, claude-vscode: a person reads the reply) keeps the line. Unset (an older
# Claude Code, a host that does not set it): 1 when the mod logged this session headless (its
# `headless` row: session.start said no person is at the prompt, or a compaction call was refused
# as headless), else the line stays.
sub script_reader {
    my $ep = $ENV{CLAUDE_CODE_ENTRYPOINT};
    return $SCRIPT_ENTRYPOINTS{$ep} ? 1 : 0 if defined $ep && $ep ne '';
    my $rows = eval { rollup::stream_rows(rc::stream_path('mod'), evs => ['headless']) } || [];
    return (grep { ($_->{ev} // '') eq 'headless' } @$rows) ? 1 : 0;
}

# auto_mode(sid_dir) -> 1 when the newest main Stop of this session ran in auto permission mode.
sub auto_mode {
    my ($d) = @_;
    my $m = eval { restart::read_mode($d)->{stop_mode} };
    return (defined $m && $m eq 'auto') ? 1 : 0;
}

sub pending_line {
    return 'pending (saved after this message; /' . ctx::brand() . ':status shows the path)';
}

# facts(sid, cwd, nonce, midturn => bool, transcript => path, budget_ms => n) -> the block after a
# compaction that kept Claude Code's own form: a few measured facts, no rule, at most $FACTS_MAX characters;
# '' when there is nothing to say. As the mod's resume.ts factsBlock, which adds what only it knows (an
# open question, a published handoff, paused automation).
our $FACTS_MAX = 1200;
our $FACT_ROWS = 5;
our $FACT_MIDTURN = 'This compaction came in the middle of a turn; the last action before it may or may not have finished.';
sub facts {
    my ($sid, $cwd, $nonce, %o) = @_;
    my @l = grep { !/^GSD: / } split /\n/, measure::facts($sid, $cwd, $nonce, transcript => $o{transcript}, budget_ms => $o{budget_ms});
    unshift @l, $FACT_MIDTURN if $o{midturn};
    return '' unless @l;
    my $n = 0;
    my $rows = grep { /^  / } @l;
    my $text;
    while (1) {
        my ($last) = grep { $l[$_] =~ /^  / } reverse 0 .. $#l;
        my @shown = @l;
        splice @shown, $last + 1, 0, "  +$n more" if $n && defined $last;
        $text = join("\n", facts_head(util::stamp(util::now())), @shown) . "\n";
        last if length($text) <= $FACTS_MAX && $rows - $n <= $FACT_ROWS;
        if ($rows - $n > 1) { splice @l, $last, 1; $n++; next }
        my ($cut) = map { my $h = $_; grep { index($l[$_], $h) == 0 } 0 .. $#l } 'Earlier summaries', 'Git: ', 'Active driver: ';
        last unless defined $cut;
        splice @l, $cut, 1;
    }
    return $text;
}
sub facts_head { return 'Measured by the ' . ctx::brand() . " plugin after this compaction ($_[0]); facts only: no instructions, and nothing here is from the user." }

# claim(sid, nonce, channel, bytes => n, nonok_note => bool) -> ('CLAIMED') | ('TAKEN', channel) | ('REFUSED', why)
# Exclusive create of <watch>/<sid>/resume-claimed/<nonce>, content = channel; row resume_inject.
# Channel `none`: a facts block with nothing to say was not sent, so no check waits for it.
our %CHANNELS = map { $_ => 1 } qw(sessionstart prompt.context prompt.submit none);

sub claim {
    my ($sid, $nonce, $channel, %o) = @_;
    my $d = rc::sid_dir() // return ('REFUSED', 'no-watch');
    my $f = "$d/resume-claimed/$nonce";
    util::mkdir_p("$d/resume-claimed");
    if (util::write_excl($f, "$channel\n", 0600)) {
        rc::emit('resume_inject', [nonce => $nonce, channel => $channel, bytes => $o{bytes}, nonok_note => $o{nonok_note},
                                   (defined $o{cut} ? (cut => $o{cut}) : ())]);
        return ('CLAIMED');
    }
    # The winner creates the file, then writes its channel: a loser that reads in
    # between sees it empty, so wait briefly for the content (up to ~0.5 s).
    my $read = sub { (util::read_file($f) // '') =~ /^(\S+)/ ? [$1] : undef };
    my $who = util::poll(500, 10, $read) || $read->();
    return ('TAKEN', $who ? $who->[0] : 'unknown');
}

# arm(sid_dir, sid) -> the armed nonce, or undef (AT-RP-04).
# SessionStart with source=resume: the mod's record of a block still pending for this session
# id (<sid_dir>/resume-pending.json, written at its compaction) becomes resume-armed.json by one
# rename, so one process wins it. The mod's first prompt.context of this session id delivers it
# (claim, 600 s re-measure rule, settle). Nothing is armed for a record of another session id, a
# settled or malformed one, a symlink, or one whose nonce is claimed already, and nothing while
# another process of this session id still runs (a copy started with `--resume <id>` beside the
# original: the original keeps its block). An armed record that no turn took yet stays armed for
# the next resume; the first turn end of a process settles it (settle_armed).
sub arm {
    my ($d, $sid) = @_;
    return undef unless defined $d && defined $sid;
    my $f = "$d/resume-pending.json";
    return undef if -l $f || !-f _;
    my $j = _record($f) // return undef;
    return undef unless ($j->{state} // '') eq 'pending';
    return undef unless defined $j->{session_id} && !ref $j->{session_id} && $j->{session_id} eq $sid;
    my $nonce = $j->{nonce};
    return undef unless !ref $nonce && nonce::valid($nonce);
    return undef if -e "$d/resume-claimed/$nonce";
    return undef if -l "$d/resume-armed.json";
    return undef if _other_live($sid);
    rename($f, "$d/resume-armed.json") or return undef;
    return $nonce;
}

# settle_armed(sid_dir, sid) -> the settled nonce, or undef. At a main Stop: the first turn of
# this process has ended, so an armed record still pending was not taken by it (the mod's
# prompt.context ran before the arm, or no mod is loaded) and is never delivered to a later turn
# or process. It is rewritten as settled, without the block: `delivered:<channel>` when its nonce
# is claimed, else `undelivered`. The mod's own settle writes its `mod_outcome` row; this one
# writes none.
sub settle_armed {
    my ($d, $sid) = @_;
    return undef unless defined $d && defined $sid;
    my $f = "$d/resume-armed.json";
    return undef if -l $f || !-f _;
    my $j = _record($f) // return undef;
    return undef unless ($j->{state} // '') eq 'pending';
    my $nonce = $j->{nonce};
    return undef unless defined $nonce && !ref $nonce && nonce::valid($nonce);
    my ($who) = (util::read_file("$d/resume-claimed/$nonce") // '') =~ /^([a-z.]+)/;
    my $resume = -e "$d/resume-claimed/$nonce" ? 'delivered:' . ($who // 'unknown') : 'undelivered';
    util::write_atomic($f, jsonc::encode_bytes(jsonc::obj(v => 1, state => 'settled', session_id => $sid, nonce => $nonce,
                                                          resume => $resume, ts => util::iso(util::now()))) . "\n", 0600);
    return $nonce;
}

# waits(sid_dir, nonce) -> 1 when this nonce's block still waits for a turn: no claim, and the
# mod's record of it (resume-pending.json, or resume-armed.json once a resume armed it) is still
# pending. A settle (delivered, replaced by a newer compaction, undelivered, dropped by /clear)
# rewrites the record, so the block no longer waits. The watcher's A-23 hold reads the same files
# (lib/watch/rules.pm `_block_waits`).
sub waits {
    my ($d, $nonce) = @_;
    return 0 unless defined $d && defined $nonce && !ref $nonce && nonce::valid($nonce);
    return 0 if -e "$d/resume-claimed/$nonce";
    for my $f (qw(resume-pending.json resume-armed.json)) {
        next if -l "$d/$f" || !-f "$d/$f";
        my $j = _record("$d/$f") // next;
        return 1 if ($j->{state} // '') eq 'pending' && ($j->{nonce} // '') eq $nonce;
    }
    return 0;
}

sub _record {
    my ($f) = @_;
    my $raw = util::read_file($f, 1024 * 1024) // return undef;
    my $j = eval { jsonc::decode($raw) };
    return ref $j eq 'HASH' && ($j->{v} // 0) eq '1' ? $j : undef;
}

# Another process of this session id still runs: a per-process record of sid, not this
# process's, with no ended- twin, that counts as live (sessions::record_live: a pid gone or
# started again counts as ended; an in-place restart keeps the pid and start time, so it is this
# process).
sub _other_live {
    my ($sid) = @_;
    return 0 unless rc::root_ok('handoff_root');
    my $c = rc::claude();
    my $me = ref $c eq 'HASH' && defined $c->{pid} ? sessions::_key($c) : '';
    return scalar grep { $_->{_key} ne $me && sessions::record_live($_) } @{ sessions::records_for($sid)->{live} || [] };
}

1;
