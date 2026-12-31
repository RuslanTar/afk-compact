# cmd/hook.pl: `hook <Event>`, the classic command-hook entry (core, plus watch.on_hook /
# watch.on_stop).
# Always exits 0. Prints nothing, or exactly the event's documented output: PreCompact
# the fallback text (nothing for a compaction that keeps Claude Code's own form), SessionStart(compact) one hookSpecificOutput JSON line. The rulings pages
# (lib/rulingspages.pm) have their own commands: `hook SessionStart --page N` prints page N as one
# hookSpecificOutput JSON line, `hook UserPromptSubmit` a page owed to the next prompt; nothing
# else runs in them. An internal error writes one `watch_error {stage, error_class}` row and
# prints nothing.
use strict;
use warnings;
use utf8;

package cmd_hook;

# how core calls the watcher, shared with the `reconcile` CLI (lib/watchcall.pm)
require watchcall;

our %EVENTS = map { $_ => 1 } qw(PreCompact PostCompact SessionStart SessionEnd Stop SubagentStop StopFailure PermissionDenied UserPromptSubmit);
our %KEYSET_EVENTS = map { $_ => 1 } qw(PreCompact PostCompact SessionStart);
# One writer per row kind: core writes stop_failure and
# permission_denied with their computed classes; the watcher reads those rows from the
# stream and is not called for these events, so it cannot write a second row.
our %CORE_ROWS_ONLY = map { $_ => 1 } qw(StopFailure PermissionDenied);
# the classic stream tail _turn_kind read (copy rows for the pending-record check)
our $LAST_CLASSIC;

sub _error_class { return watchcall::error_class(@_) }

sub _watch_ctx { return watchcall::ctx(@_) }

# Run a watcher seam with stdout closed off (nothing it does may reach stdout).
sub _watch_call { return watchcall::call(@_) }

# Stop (8 s hook timeout): one budget for the whole process, counted from the helper's start
# (main.pl, before its libraries compile), on the real clock (STORE_TEST_NOW fixes the clock,
# never a budget). 0.1.3 hook speed: well under half the timeout, so a host slowed by load still
# ends the hook itself: the turn's records first, then reconcile (keeping room for the watcher),
# the cross-session finish pass, the GSD scan cache, and the watcher with what is left (its
# sweep keeps no offset it did not finish: the next Stop reads on). The reserve is for writing
# the rows and exiting.
our $STOP_BUDGET_MS = 3500;
our $STOP_RESERVE_MS = 300;
our $RECONCILE_MS = 2000;
our $WATCH_MIN_MS = 1000;
our $WATCH_HARD_S = 3;
our $GSD_WARM_LAG = 1 << 20;
our $GSD_WARM_MS = 300;
our $GSD_WARM_MIN_MS = 50;
our $T_START;
# What this Stop's phases took and what the budget cut, for its `stop_timing` row.
our %STOP;

# SessionStart (5 s hook timeout): the compact block is measured within this budget from
# hook start, so it is printed and claimed before the hook is killed.
our $SESSION_COMPACT_MS = 3500;
# The rulings pages (lib/rulingspages.pm): the delivery check's share of the Stop budget (it runs
# only with at least RULINGS_STOP_MIN_MS of it left after the watcher's minimum), and
# PostCompact's index and quote check (15 s hook timeout; the copy is saved first).
our $RULINGS_STOP_MS = 600;
our $RULINGS_STOP_MIN_MS = 300;
# D-298: PostCompact's check gets RULINGS_INDEX_MS plus RULINGS_PER_RULING_MS for each ruling in force
# at the last index (about 23 ms each on a slow machine: the fold, the quote check and the health
# check all grow with them), at most RULINGS_INDEX_CAP_MS, and never past POSTCOMPACT_HOOK_MS (the
# hook's timeout in hooks.json) less RULINGS_INDEX_RESERVE_MS from the helper's start (_index_ms).
our $RULINGS_INDEX_MS = 3000;
our $RULINGS_PER_RULING_MS = 23;
our $RULINGS_INDEX_CAP_MS = 10000;
our $POSTCOMPACT_HOOK_MS = 15000;
our $RULINGS_INDEX_RESERVE_MS = 1000;
# PreCompact's window check (VERDICT-17 rule 3; the hook's timeout is 5 s, its other work a fallback text and a record)
our $RULINGS_MARK_MS = 1500;
# A fork's start: the window check's share of a page command's 2 s rulings deadline (VERDICT-18 rule 1), the render
# keeping the rest
our $RULINGS_START_CHECK_MS = 1000;
# VERDICT-19 rule 2: what a linked session's check at a start page or an owed prompt leaves of the deadline for the render
our $LINKED_RESERVE_MS = 300;
# The rulings health at a main Stop (lib/rulingshealth.pm): its share of the Stop budget, under the
# same minimum (design §6.4 G1: at most 150 ms per Stop on the P95 chain; the cap only bounds a
# loaded host).
our $RULINGS_HEALTH_MS = 400;
# SessionEnd (5 s hook timeout): after its final reconcile and the finish pass, the watcher's end
# pass (lib/watch/rules.pm a01_end) takes at most END_WATCH_MS and ends by END_BY_MS from the
# helper's start (at least 100 ms).
our $END_WATCH_MS = 1000;
our $END_BY_MS = 4200;
our $T0;

# U-06 (lib/userre.pm): [seconds one of the user's own patterns may run, seconds this hook may
# spend in all their children, the most that budget grows to for large texts], the budget at
# most a fifth of the event's hook timeout (hooks.json: PreCompact 5, PostCompact 15,
# SessionStart 5, SessionEnd 5, Stop 8, SubagentStop 3, StopFailure 2, PermissionDenied 2). The
# two that scan evidence files (PostCompact's sweep, Stop's reconcile) get room for a large one.
our %REGEX_S = (PreCompact => [0.5, 1], PostCompact => [1, 2, 6], SessionStart => [0.5, 1], SessionEnd => [0.5, 1],
                Stop => [1, 1.5, 3], SubagentStop => [0.3, 0.6], StopFailure => [0.25, 0.4], PermissionDenied => [0.25, 0.4],
                UserPromptSubmit => [0.25, 0.4]);

# The helper's start: main.pl's mark when it is not in the future, else now. Test seam
# (STORE_TEST_MODE only): STORE_TEST_HOOK_START_AGO_MS moves main.pl's mark back, as a host
# slowed by load would have spent that long starting (without the mark it moves nothing).
sub _start_ms {
    my $now = util::clock_ms();
    return $now unless defined $main::T_START_MS && $main::T_START_MS =~ /\A\d+\z/ && $main::T_START_MS <= $now;
    my $s = $main::T_START_MS;
    my $ago = util::test_mode() ? ($ENV{STORE_TEST_HOOK_START_AGO_MS} // '') : '';
    $s -= $ago if $ago =~ /\A[0-9]{1,6}\z/;
    return $s;
}

# The Stop budget in ms. Test seam (STORE_TEST_MODE only): STORE_TEST_STOP_BUDGET_MS widens it,
# never narrows it, for a case whose subject is a phase's own work, not the budget (HS-03: the
# GSD catch-up, which a loaded host would otherwise leave no time).
sub _stop_budget {
    my $w = util::test_mode() ? ($ENV{STORE_TEST_STOP_BUDGET_MS} // '') : '';
    return ($w =~ /\A[0-9]{1,6}\z/ && $w > $STOP_BUDGET_MS) ? 0 + $w : $STOP_BUDGET_MS;
}

# _stop_left(cap, keep) -> ms of the Stop budget still free after the reserve and `keep` ms
# held for what follows, at most `cap`, never below 0.
sub _stop_left {
    my ($cap, $keep) = @_;
    my $l = _stop_budget() - $STOP_RESERVE_MS - ($keep // 0) - (util::clock_ms() - ($T_START // util::clock_ms()));
    $l = $cap if defined $cap && $l > $cap;
    return $l < 0 ? 0 : int $l;
}

# The cross-session finish of an ended session (lib/orphans.pm, called in that session's context
# after its final reconcile, with what is left of the pass): the watcher's end pass for it, as its
# own SessionEnd would have run it (its held A-01s; lib/watch/rules.pm a01_end). The `reconcile`
# CLI's finish pass runs the same one (lib/watchcall.pm finished).
sub _finished_watch { local $watchcall::END_WATCH_MS = $END_WATCH_MS; return watchcall::finished(@_) }

sub run {
    my ($event, @flags) = @_;
    $T_START = _start_ms();
    %STOP = ();
    my $t0 = $T0 = util::clock_ms();
    my $raw = do { local $/; <STDIN> };
    return 0 unless defined $event && $EVENTS{$event};
    userre::limits(@{ $REGEX_S{$event} });
    my $p = defined $raw && $raw =~ /\S/ ? eval { jsonc::decode($raw) } : undef;
    my $sid = ref $p eq 'HASH' ? $p->{session_id} : undef;
    if (ref $p ne 'HASH' || !args::valid_sid($sid)) {
        eval {
            rc::init(sid => 'unknown', writer => 'classic');
            rc::emit('watch_error', [stage => "hook.$event", error_class => 'payload']);
        };
        return 0;
    }
    # root checks (git check-ignore) share one short budget: PreCompact's fallback makes no
    # git call of its own and must print well inside its 5 s timeout
    local $roots::DEADLINE = $t0 + ($event eq 'PreCompact' ? 500 : 1500);
    rc::init(sid => $sid, writer => 'classic');
    rc::note_transcript($p->{transcript_path});
    # The rulings pages' own commands: nothing else runs in them (lib/rulingspages.pm).
    my $page = _page_flag(@flags);
    if (($event eq 'SessionStart' && defined $page) || $event eq 'UserPromptSubmit') {
        my $r = eval { $event eq 'UserPromptSubmit' ? prompt_page($p) : session_page($p, $page) };
        eval { rc::emit('watch_error', [stage => 'rulings-' . lc($event), error_class => _error_class($@)]) } unless defined $r;
        if (defined $r && length $r) {
            # verdict 3 must-fix 12 (V3-01): these texts are characters whatever Perl's UTF-8 flag
            # says (a text whose only non-ASCII character is `·` has no flag), so stdout is UTF-8
            utf8::upgrade($r);
            utf8::encode($r);
            print STDOUT $r;
        }
        return 0;
    }
    my $out = '';
    my $extra = {};
    eval { _launcher_fallback() } if $event eq 'SessionStart';
    my $ok = eval {
        rc::preamble();
        keyset::check($event, $p) if $KEYSET_EVENTS{$event};
        my $h = __PACKAGE__->can('on_' . $event);
        ($out, $extra) = $h->($p);
        1;
    };
    if (!$ok) {
        my $e = $@;
        $out = '';
        eval { rc::emit('watch_error', [stage => "hook.$event", error_class => _error_class($e)]) };
    }
    if ($event eq 'Stop') {
        # Relative seconds (watch.on_stop reads a small value as "from now" on its own clock):
        # at most the watcher's 3 s hard stop, less when the start or reconcile used the budget.
        my $left = _stop_left($WATCH_HARD_S * 1000, 0) / 1000;
        $left = 0.2 if $left < 0.2;
        util::trace(sprintf('stop-watch-window %d', $left * 1000));
        my $w0 = util::clock_ms();
        # the stashes reconcile left for the next Stop (their A-01 waits with them, lib/watch/rules.pm)
        my $waits = ref $extra eq 'HASH' && ref $extra->{reconcile} eq 'HASH' ? $extra->{reconcile}{waits} : undef;
        # 0.1.4: reconcile could not take the session lock (another reconciler held it): no waits
        my $busy = ref $extra eq 'HASH' && ref $extra->{reconcile} eq 'HASH' && $extra->{reconcile}{busy} ? 1 : 0;
        # 0.1.20 (design I-20): the watcher's delivery of the allowlisted critical notices (A-30,
        # A-31; lib/watch/alerts.pm) is printed, once each; a script reading the reply (`claude -p`,
        # the Agent SDK) gets none (no Stop-time change for scripted sessions).
        my $script = eval { resumeblock::script_reader() } ? 1 : 0;
        my $note = _watch_call('watch.on_stop', sub { watch::on_stop(_watch_ctx($event, { payload => $p, copy_waits => $waits || {}, reconcile_busy => $busy,
                                                                                       away => ($STOP{away} ? 1 : 0), script => $script }), $left) });
        $out = $note if defined $note && !ref $note && $note =~ /\A\{/ && !$script && !(defined $out && length $out);
        eval { _stop_row($t0, $w0, $left) };
    } elsif ($event eq 'SessionEnd') {
        my $l = $END_BY_MS - (util::clock_ms() - $T_START);
        $l = $END_WATCH_MS if $l > $END_WATCH_MS;
        $l = 100 if $l < 100;
        _watch_call('watch.on_hook', sub { watch::on_hook($event, $p, _watch_ctx($event, $extra), $l / 1000) });
    } elsif (!$CORE_ROWS_ONLY{$event}) {
        _watch_call('watch.on_hook', sub { watch::on_hook($event, $p, _watch_ctx($event, $extra)) });
    }
    if (defined $out && length $out) {
        utf8::encode($out) if utf8::is_utf8($out);
        print STDOUT $out;
    }
    return 0;
}

# ------------------------------------------------------------------ PreCompact
sub on_PreCompact {
    my ($p) = @_;
    my $sid = rc::sid();
    # this compaction's words read the last finished check before the mark below makes it stale
    # (verdict 9 rule 5: only a count newer than the transcript's newest compaction)
    my ($unfiled, $ctp) = eval { sessions::rulings_unfiled($sid, util::fsb($p->{transcript_path})) };
    # VERDICT-21 rule 1 (P5; R21DC-02): and only while this session's last render of the pages since the newest
    # compaction reached the model (rulingspages::delivered), read before the mark below owes this compaction's pages
    my $dlv = defined $unfiled && $unfiled == 0 ? _rulings_delivered($p, $ctp) : 0;
    eval { _rulings_mark($p) };
    my $ci = $p->{custom_instructions};
    my $trigger = (defined $p->{trigger} && $p->{trigger} =~ /^(manual|auto)$/) ? $p->{trigger} : 'unknown';
    my $d = detect::instructions((defined $ci && !ref $ci) ? $ci : undef, $sid);
    if ($d->{found} && $d->{has_record}) {
        rc::emit('precompact_shaped', [nonce => $d->{nonce}, trigger => $trigger]);
        return ('', { instructions => $d });
    }
    rc::emit('precompact_marker_orphan', [nonce => $d->{nonce}, trigger => $trigger]) if $d->{found};
    # A compaction that keeps Claude Code's own form (summary_form native) gets no text here either,
    # and with native-plus the one added instruction (_plus_text), for the main session alone:
    # the mod's record, on disk before this hook runs, decides; with none this helper's setting does, or
    # the form this process's mod last kept, and a classic record says so to the hooks after it.
    my $nrec = _native_record($p);
    if ($nrec) {
        my $text = dispatch::is_plus($nrec) && _surely_main($p) ? _plus_text($p) : '';
        rc::emit('precompact_shaped', [nonce => $nrec->{nonce}, trigger => $trigger, (length $text ? (bytes => length $text) : ())]);
        return ($text, { instructions => $d, rec_nonce => $nrec->{nonce} });
    }
    return _native_fallback($p, $d, $trigger) if settings::native_form(rc::settings()) || _native_mod();
    # Fallback: nonce, dispatch record, assembly and print only (no checkpoint, sweep,
    # git, GSD or queue call).
    my $nonce = nonce::draw($sid);
    my $prev = rc::root_ok('handoff_root') ? copies::prev_copy($sid, undef, 1) : undef;    # the request calls it the full text
    my $prev_abbrev = defined $prev ? util::abbrev($prev) : undef;
    my $qc = rc::val('queue_cmd');
    my $queue = (defined $qc && !ref $qc && $qc ne '') ? 1 : 0;
    # 0.1.20 (design §7.2, Stage 1: no ruling lines in subagent PreCompact; with the rulings setting
    # on): a payload that names its subagent gets the subagent form alone, as the mod path gives it,
    # so a subagent's summary is never asked for U- rows; else the main form and the subagent form.
    my $rv = rc::val('rulings_pages');
    my $sub = _sub_payload($p) && $rv ? 1 : 0;    # off (the default) or not read: the 0.1.18 forms
    my $text = $sub ? assemble::asset('sub', [], { nonce => $nonce })
             : assemble::classic_fallback(nonce => $nonce, auto => ($trigger eq 'auto'), previous_copy => $prev_abbrev, queue => $queue,
                                          fork_unknown => (eval { sessions::fork_unknown($sid) } ? 1 : 0),
                                          unfiled => $unfiled, delivered => $dlv);
    my @tags = (($trigger eq 'auto' ? ('auto') : ()), (defined $prev ? ('chain') : ()), ($queue ? ('queue') : ()), ($sub ? ('sub') : ()));
    my $bytes = _classic_record($sid, $nonce, $trigger, 'unknown', $text, @tags);
    rc::emit('precompact_fallback', [nonce => $nonce, trigger => $trigger, bytes => $bytes, chain => jsonc::bool(defined $prev),
                                     orphan => jsonc::bool($d->{found})]);
    return ($text, { instructions => $d, fallback_nonce => $nonce });
}

# How old the mod's record of the compaction under way can be at its PreCompact.
our $NATIVE_RECORD_S = 120;

# _who(payload) -> the actor a hook payload names, as dispatch::of_actor reads it: undef for none (the
# main session, or a subagent whose payload is written like the main session's), else the subagent's
# id, or '' when only its transcript shows it is one.
sub _who {
    my ($p) = @_;
    return "$p->{agent_id}" if _sub_payload($p);
    return undef unless defined _subagent_how($p);
    return $p->{transcript_path} =~ m{(?:\A|/)agent-([^/]+)\.jsonl\z} ? $1 : '';
}

# The mod records a PreCompact running now can belong to, oldest first: written by the mod of this very
# process (one with no pid known, on either side, may be), under $NATIVE_RECORD_S old, of any form, and with no
# row of the mod's yet that says the compaction ended, in its stream or in a file of its own under events/, where
# the mod writes a row the helper did not take (log.ts fallback). Read only when there is a record to end.
sub _open_mod {
    my $w = rc::watch() // return ();
    my $c = rc::claude();
    my $same = sub { my ($x, $y) = @_; return !defined $x || !defined $y || $x eq $y };
    my @r = grep { dispatch::is_mod($_) && $_->{_epoch} >= util::now() - $NATIVE_RECORD_S
                   && $same->($_->{pid}, $c->{pid})
                   && (!defined $_->{pid_lstart} || !defined $c->{lstart} || identity::same_start($c->{lstart}, $_->{pid_lstart})) } dispatch::all($w, rc::sid());
    return () unless @r;
    require rollup;
    # (a file of its own is named by its time in ms: one from before the oldest record ends none of them)
    my $dir = "$w/" . rc::sid() . '/events';
    my $from = ($r[0]{_epoch} - 1) * 1000;
    my @own = map { "$dir/$_" } grep { /\A([0-9]+)-[0-9a-f]+\.json\z/ && $1 >= $from } util::list_dir($dir);
    my %end = map { (($_->{nonce} // '') => 1) }
              map { @{ rollup::stream_rows($_, evs => [qw(compacted compact_rejected compact_command precompute_dispatched)]) } } rc::stream_path('mod'), @own;
    return grep { !$end{ $_->{nonce} } } @r;
}

# The mod's record of the compaction this PreCompact belongs to, when it keeps Claude Code's own form,
# else undef: of the open ones (_open_mod) the payload's actor's or, when the payload names none, the main
# session's before a subagent's.
sub _native_record {
    my ($p) = @_;
    my $who = _who($p);
    my @mod = grep { dispatch::of_actor($_, $who) } _open_mod();
    my ($r) = ((defined $who ? () : grep { !defined $_->{agent_id} } reverse @mod), reverse @mod);
    return dispatch::is_native($r) ? $r : undef;
}

# 1 when this PreCompact is the main session's: its payload names no subagent, and no subagent's
# compaction whose payload could be written like this one is still open (_open_mod). In doubt 0: a main
# compaction without the added instruction is a plain native one. Without the mod there are no records, so
# a subagent whose payload is written like the main session's cannot be told from it.
sub _surely_main {
    my ($p) = @_;
    return 0 if defined _who($p) || !defined rc::watch();
    return (grep { defined $_->{agent_id} } _open_mod()) ? 0 : 1;
}

# The text native-plus adds to Claude Code's own request: assets/summary-instruction.txt as it is. '' for a
# compaction that has instructions already, whatever its trigger: a note of the user's or another plugin's text, which
# the instruction would work against, or the instruction itself, which the mod adds to a /compact without a note (compact.ts plusText). The payload is asked,
# not the mod's record: a text that did not get through is added here. A file that cannot be read gives '' too:
# a plain native compaction, never the plugin's own form.
sub _plus_text {
    my ($p) = @_;
    my $ci = $p->{custom_instructions};
    return '' if defined $ci && !ref $ci && $ci =~ /\S/;
    return eval { assemble::text('summary-instruction') } // '';
}

# The newest record the mod of this very process wrote, or undef; `main`: the main session's newest.
sub _mod_last {
    my ($main) = @_;
    my $c = rc::claude();
    my $w = rc::watch() // return undef;
    return undef unless ref $c eq 'HASH' && defined $c->{pid};
    my ($last) = grep { dispatch::is_mod($_) && ($_->{pid} // -1) == $c->{pid} && identity::same_start($c->{lstart} // '', $_->{pid_lstart} // '')
                        && !($main && defined $_->{agent_id}) } reverse dispatch::all($w, rc::sid());
    return $last;
}

# 1 when the newest record the mod of this very process wrote, for any actor and of any age, keeps
# Claude Code's own form: the mod reads its setting once, so a compaction whose own record is missing (its
# write failed) or old gets no text either, whatever this helper reads.
sub _native_mod {
    return dispatch::is_native(_mod_last());
}

# A native compaction with no record of the mod's: a classic record tagged native, and nothing printed
# but native-plus's instruction for the main session, when the mod's last main record had it or, with
# none, this helper's setting says so.
sub _native_fallback {
    my ($p, $d, $trigger) = @_;
    my $sid = rc::sid();
    my $nonce = nonce::draw($sid);
    my $who = _who($p);
    my $last = _mod_last(1);
    my $plus = ($last ? dispatch::is_plus($last) : settings::plus_form(rc::settings())) && _surely_main($p);
    my $text = $plus ? _plus_text($p) : '';
    my $bytes = _classic_record($sid, $nonce, $trigger, (defined $who && $who =~ /\A[A-Za-z0-9._-]{1,64}\z/ ? $who : 'unknown'), $text,
                                'native', ($plus ? ('native-plus') : ()));
    rc::emit('precompact_fallback', [nonce => $nonce, trigger => $trigger, bytes => $bytes, chain => jsonc::false(), orphan => jsonc::bool($d->{found})]);
    return ($text, { instructions => $d, fallback_nonce => $nonce, rec_nonce => $nonce });
}

# _classic_record(sid, nonce, trigger, actor, text, tags...) -> the text's size in bytes, once the
# classic dispatch record of this compaction is written.
sub _classic_record {
    my ($sid, $nonce, $trigger, $actor, $text, @tags) = @_;
    my $bytes = do { my $c = $text; utf8::encode($c); length $c };
    if (defined(my $w = rc::watch())) {
        # A record that cannot be written (an unwritable root or watch dir) must not cost
        # the shaping: the fallback text is still printed.
        my $ok = eval {
            my $c = rc::claude();
            my $rec = dispatch::record(nonce => $nonce, session_id => $sid, actor => $actor, trigger => $trigger,
                                       channel => 'classic', resume_pref => 'sessionstart', midturn => 0, tags => \@tags,
                                       instructions_sha8 => substr(sha::hex256($text), 0, 8), instructions_bytes => $bytes,
                                       cc_version => rc::cc_version(), cc_version_src => rc::cc_version_src(), load_id => undef, pid => $c->{pid}, pid_lstart => $c->{lstart});
            dispatch::write($w, $sid, $rec);
            my %h = @$rec;
            rc::emit('dispatch', [nonce => $nonce, trigger => $trigger, agent_id => $h{agent_id}, compaction_seq => undef, channel => 'classic',
                                  resume_pref => 'sessionstart', midturn => jsonc::false(), tags => \@tags, instructions_bytes => $bytes]);
            1;
        };
        rc::emit('watch_error', [stage => 'hook.PreCompact.dispatch', error_class => _error_class($@)]) unless $ok;
    }
    return $bytes;
}

# ------------------------------------------------------------------ PostCompact
sub on_PostCompact {
    my ($p) = @_;
    # Restart on update: the fresh permission mode of this compaction, with its time
    eval { restart::note_post(rc::sid_dir(), $p) };
    my $r = postcompact::run($p, sub { _who($p) });
    # the rulings index and its quote check (lib/rulings.pm), once per compaction, under its own
    # deadline; the next SessionStart renders the pages from this cache
    eval { _rulings_index($p, $r) } unless _sub_payload($p);
    eval { _owed_done($p) };
    return ('', { detect => $r });
}

# VERDICT-19 rule 3 (P5; R19DC-02): this compaction finished, so the start-owed mark its PreCompact left with the setting on
# owes its start pages to a prompt from now on, unless a start page 1 runs with the setting on (it removes the mark,
# before or after this hook: a compaction's, or another start's that is not behind, VERDICT-20 DC20-01). Whatever the
# setting reads here: a mark exists only when PreCompact read it on, so a session with the setting off writes nothing. A
# PreCompact no compaction follows leaves the mark owing nothing.
sub _owed_done {
    my ($p) = @_;
    return if _sub_payload($p) || defined _subagent_how($p);
    my $d = rc::sid_dir() // return;
    # (appended to the open file only: a page 1 that removed it meanwhile is not undone)
    open(my $fh, '+<', "$d/rulings/start-owed") or return;
    seek($fh, 0, 2);
    print {$fh} "done\n";
    close $fh;
}

# ------------------------------------------------------------------ SessionStart
# The launcher sent this session's native calls to Perl: one content-free `helper_native_fallback
# {reason}` row per session and reason. The launcher checks the platform and the native helper at
# every `hook SessionStart` while anything routes natively, so this row stands for all of the
# session's calls. The value comes from the environment: only the launcher's own reasons count, any
# other value writes nothing. It runs in an eval of its own (run), before the event's work, which a
# failed marker or row does not touch.
our %NATIVE_FALLBACK = map { $_ => 1 } qw(platform darwin-old windows-not-routed no-binary not-executable no-runtime quarantine exec-failed);
sub _launcher_fallback {
    my $why = $ENV{STORE_NATIVE_FALLBACK};
    return unless defined $why && $NATIVE_FALLBACK{$why};
    rc::emit('helper_native_fallback', [reason => $why]) if rc::once("helper_native_fallback.$why");
}

sub on_SessionStart {
    my ($p) = @_;
    my $sid = rc::sid();
    my $src = (defined $p->{source} && $p->{source} =~ /^(startup|resume|clear|compact|fork)$/) ? $p->{source} : 'other';
    # The scratchpad path goes to the private sidecar only, never into a row
    my $sp = (defined $p->{scratchpad_dir} && !ref $p->{scratchpad_dir} && $p->{scratchpad_dir} =~ m{^/}) ? $p->{scratchpad_dir} : undef;
    my $spd = rc::sid_dir();
    eval { sidecar::note_scratchpad($spd, $sp, $src) } if defined $spd && defined $sp;
    # 0.1.3 version skew (lib/plugver.pm): this process's first start under this plugin copy
    eval { plugver::note_load($sid, $src, $p->{cwd}) };
    # 0.1.7: the cache state's transcript, the session live again after a resume, and the
    # stable launcher shim for status lines (lib/cachestate.pm)
    if (!defined $p->{agent_id}) {
        eval { cachestate::on_start($sid, $p->{transcript_path}) };
        eval { util::trace('cache-shim ' . cachestate::keep_shim()) } if $src ne 'compact';
    }
    return session_compact($p) if $src eq 'compact';
    my $c = rc::claude();
    my ($lin, $where);
    if (rc::root_ok('handoff_root')) {
        $where = git::where($p->{cwd});
        eval { sessions::write_live($sid, $p->{cwd}, $where->{toplevel}, $src, $where->{head}) };
        # This session's records of earlier processes that ended with no SessionEnd (a
        # background session moved to a new version, a resume after a crash) get their
        # ended- twin here.
        eval { sessions::close_gone($sid) };
        $lin = eval { sessions::write_lineage($sid, $src) } if $src eq 'clear' || $src eq 'fork';
    }
    $lin = sessions::lineage($sid) if !$lin || $lin->{exists};
    my $d = rc::sid_dir();
    if (defined $d && $src =~ /^(startup|resume|clear)$/) {
        util::write_atomic("$d/classic-alive.json",
            jsonc::encode_bytes(jsonc::obj(pid => $c->{pid}, pid_lstart => $c->{lstart}, source => $src, ts => util::iso(util::now()))) . "\n", 0600);
    }
    # AT-RP-04: a block still pending when this session id last ended goes to its first turn
    # (the mod delivers it). Only a resume of the same session id: /clear and a fork start
    # under another id, and a compaction's own block is the session_compact path above.
    eval { resumeblock::arm($d, $sid) } if $src eq 'resume';
    if ($src =~ /^(startup|resume)$/) {
        my $ev = rc::exec_version();
        my $pd = own_data_dir();
        if (defined $ev && defined $pd && $pd ne '') {
            my $last = util::read_file("$pd/last-version");
            $last =~ s/\s+//g if defined $last;
            rc::emit('version_hint', [from => $last, to => $ev]) if defined $last && $last ne '' && $last ne $ev;
            eval { util::write_atomic("$pd/last-version", "$ev\n", 0600) } if !defined $last || $last ne $ev;
        }
    }
    rc::emit('session', [phase => 'start', source => $src, reason => undef,
                         mod_loaded => jsonc::bool(defined $d && -e "$d/mod-alive.json"),
                         previous_session_id => ($lin ? $lin->{previous_session_id} : undef),
                         lineage_reason => ($lin ? $lin->{lineage_reason} : undef),
                         pid => $c->{pid}, pid_lstart => $c->{lstart},
                         scratchpad => (defined $sp ? 'present' : 'absent'),
                         under_temp_root => (defined $sp ? jsonc::bool(sweep::_temp_root(util::clean_path($sp))) : undef)]);
    # the cross-session finish pass, after this session's own records (≤ 1 s)
    eval { orphans::pass(budget_ms => $orphans::PASS_MS, after => \&_finished_watch) } if $src =~ /^(startup|resume|clear)$/;
    return ('', {});
}

# own_data_name() -> this plugin's data folder name as Claude Code derives it (0.1.3): the plugin
# id `<name>@<marketplace>` with each character outside A-Z, a-z, 0-9, _ and - read as `-`
# (demo@demo-market -> demo-demo-market). The marketplace comes from where Claude
# Code loaded the plugin, CLAUDE_PLUGIN_ROOT (else the helper's own root): an installed plugin's
# .../plugins/cache/<marketplace>/<name>/<version>, a synced one's .../plugins/synced/<x>/<name>
# (`synced`; Claude Code may add `~g<n>` to that folder's name, e.g. example~g2), a copy read in
# place from a marketplace's folder (0.1.9, a directory marketplace: that marketplace), anything
# else a --plugin-dir run (`inline`), as settings::load_source reads it.
sub own_data_name {
    my $b = ctx::brand();
    my $m = settings::load_source()->{mkt};
    (my $id = "$b\@$m") =~ s/[^A-Za-z0-9_-]/-/g;
    return $id;
}

# own_data_dir() -> the folder that keeps last-version (0.1.3), or undef for none: when
# CLAUDE_PLUGIN_DATA is an absolute .../plugins/data/<folder> path with no `.` or `..` part, this
# plugin's own data folder there: that path when <folder> is exactly own_data_name, else the
# folder of that name beside it. The codex plugin exports its own CLAUDE_PLUGIN_DATA into session
# shells, so a helper started there saw codex's folder and wrote into it; any other plugin's
# folder is never read or written, and one record serves both cases (no version change logged
# twice). Unset or any other shape: no record (as before 0.1.3).
sub own_data_dir {
    my $pd = $ENV{CLAUDE_PLUGIN_DATA};
    return undef unless defined $pd && $pd =~ m{\A/};
    (my $p = $pd) =~ s{(?<=.)/+\z}{};
    my @seg = split m{/+}, $p;
    return undef unless @seg >= 4 && !grep({ $_ eq '.' || $_ eq '..' } @seg) && $seg[-3] eq 'plugins' && $seg[-2] eq 'data';
    my $own = own_data_name();
    return $p if $seg[-1] eq $own;
    $p =~ s{/[^/]+\z}{};
    return "$p/$own";
}

sub session_compact {
    my ($p) = @_;
    my $sid = rc::sid();
    my $d = rc::sid_dir() // return ('', {});
    my $w = rc::watch();
    my $now = util::now();
    my @all = dispatch::all($w, $sid);
    if (settings::native_form(rc::settings()) || grep { dispatch::is_native($_) } @all) {
        my $r = _native_start($p, $d, \@all);
        return ('', $r) if ref $r eq 'HASH';
        return (_start_json($r->[0]), $r->[1]) if $r;
    }
    my @recent = grep { ($_->{trigger} // '') ne 'precompute' && $_->{_epoch} >= $now - 600 } @all;
    my @cand = reverse grep { !-e "$d/ss-seen/$_->{nonce}" } @recent;
    my ($pick, $nonce, $nonok, $midturn);
    if (@cand) {
        rc::emit('sessionstart_ambiguous', [candidates => scalar @cand, nonce => $cand[0]{nonce}]) if @cand > 1;
        for my $c (@cand) {
            next unless util::write_excl("$d/ss-seen/$c->{nonce}", '', 0600);
            $pick = $c;
            last;
        }
        return ('', {}) unless $pick;
        rc::note_dispatch($pick);
        return ('', { dispatch => $pick->{nonce} }) unless ($pick->{resume_pref} // '') eq 'sessionstart';
        $nonce = $pick->{nonce};
        $midturn = $pick->{midturn} || (($pick->{channel} // '') eq 'classic' && ($pick->{trigger} // '') eq 'auto');
    } elsif (!@recent) {
        # No dispatch at all in the last 600 s: neither layer shaped this compaction.
        $nonce = nonce::draw($sid);
        $nonok = 1;
        $midturn = ($p->{trigger} // '') eq 'auto';
    } else {
        return ('', {});
    }
    # verdict 3 DC3-12: a subagent gets no rulings pages, so its block does not name them
    my $sub = _sub_payload($p) || ($pick && defined $pick->{agent_id}) || defined _subagent_how($p) ? 1 : 0;
    my $block = resumeblock::build(sid => $sid, nonce => $nonce, midturn => $midturn, nonok => $nonok, saved_copy => resumeblock::pending_line(), sub => $sub,
                                   measured_at => util::iso($now),
                                   remeasure => measure::compact($sid, $p->{cwd}, $nonce, transcript => $p->{transcript_path}, named => 1,
                                                                 budget_ms => $SESSION_COMPACT_MS - (util::clock_ms() - ($T0 // util::clock_ms()))));
    my ($r) = resumeblock::claim($sid, $nonce, 'sessionstart', bytes => length($block), nonok_note => jsonc::bool($nonok),
                                 cut => $resumeblock::LAST_CUT);
    return ('', { dispatch => $nonce }) unless $r eq 'CLAIMED';
    measure::shown($block);
    return (_start_json($block), { dispatch => $nonce, resume_bytes => length($block) });
}

sub _start_json { return jsonc::encode(jsonc::obj(hookSpecificOutput => jsonc::obj(hookEventName => 'SessionStart', additionalContext => $_[0]))) . "\n" }

# SessionStart(compact) after a compaction that kept Claude Code's own form (or, with no record of this
# compaction, under this helper's summary_form native): the facts block, claimed here, when the
# classic path delivers it, or when no after-step comes (a summary precomputed for).
# -> undef: not such a compaction; {extra}: nothing to print; [text, extra].
sub _native_start {
    my ($p, $d, $all) = @_;
    my $sid = rc::sid();
    # (a subagent's record older than a start waits for is not this start's either)
    my %seen = map { ($_->{nonce} => 1) } grep { -e "$d/ss-seen/$_->{nonce}" || (defined $_->{agent_id} && $_->{_epoch} < util::now() - 600) } @$all;
    my $who = _who($p);
    my $o = dispatch::open_native($all, $who, done => \%seen);
    my $rec = $o->{rec};
    return undef unless $rec || (settings::native_form(rc::settings()) && !grep { $_->{_epoch} >= util::now() - 600 } @$all);
    my $nonce = $rec ? $rec->{nonce} : nonce::draw($sid);
    return {} if $rec && !util::write_excl("$d/ss-seen/$nonce", '', 0600);
    rc::note_dispatch($rec) if $rec;
    my $pre = $rec && ($rec->{trigger} // '') eq 'precompute' ? 1 : 0;
    # (a subagent gets no block; nor does a start that may be one's, from a record that needs no after-step)
    return { dispatch => $nonce } if defined $who || ($rec && defined $rec->{agent_id}) || ($pre && !$o->{sure}) || ($rec && !$pre && ($rec->{resume_pref} // '') ne 'sessionstart');
    my $classic = !$rec || ($rec->{channel} // '') eq 'classic' ? 1 : 0;
    require "$_.pm" for qw(frontmatter copies);    # not among SessionStart's libraries (main.pl)
    my $mid = $rec && $rec->{midturn} || ($classic && ($rec ? $rec->{trigger} // '' : $p->{trigger} // '') eq 'auto') ? 1 : 0;
    my $block = resumeblock::facts($sid, $p->{cwd}, $nonce, midturn => $mid, transcript => $p->{transcript_path},
                                   budget_ms => $SESSION_COMPACT_MS - (util::clock_ms() - ($T0 // util::clock_ms())));
    if ($block eq '') {
        # the mod's after-step may still have something to say (an open question, a handoff)
        resumeblock::claim($sid, $nonce, 'none') if $classic || $pre;
        return { dispatch => $nonce };
    }
    my ($r) = resumeblock::claim($sid, $nonce, 'sessionstart', bytes => length($block));
    return { dispatch => $nonce } unless $r eq 'CLAIMED';
    measure::shown($block);
    return [ $block, { dispatch => $nonce, resume_bytes => length($block) } ];
}

# ------------------------------------------------------------------ the rulings pages
# (lib/rulingspages.pm; owner-rulings design §4.2, OD-1 (a), Stage 1)

# `--page N` (1 to 9) among a hook's flags, else undef.
sub _page_flag {
    my (@f) = @_;
    for my $i (0 .. $#f - 1) { return 0 + $f[ $i + 1 ] if $f[$i] eq '--page' && $f[ $i + 1 ] =~ /\A[1-9]\z/ }
    return undef;
}

# Verdict 2 rule 9: a main compaction under way, marked at its PreCompact (the marks need util and jsonc
# only; the window check after them loads the rulings libraries, VERDICT-17 rule 3). SessionStart(compact)
# may run before PostCompact (seen on 2.1.317): a render then knows it is behind this compaction's summary
# (lib/rulings.pm compacting).
# _rulings_delivered(payload, the count's transcript) -> 1 when rulingspages::delivered finds this session's last render
# delivered (the payload's transcript, else the one the count's check read), else 0; the setting off reads 0 (the words
# are the 0.1.18 words then anyway)
sub _rulings_delivered {
    my ($p, $ctp) = @_;
    my $v = rc::val('rulings_pages');
    return 0 if defined $v && !$v;
    my $tp = defined $p->{transcript_path} && !ref $p->{transcript_path} ? util::fsb($p->{transcript_path}) : undef;
    $tp = $ctp unless defined $tp && $tp ne '' && -f $tp;
    my ($ok) = eval { _rulings_libs(); rulingspages::delivered($tp) };
    return $ok ? 1 : 0;
}

sub _rulings_mark {
    my ($p) = @_;
    return if _sub_payload($p);
    my $v = rc::val('rulings_pages');
    return unless $v;    # off (the default) or not read
    return if _subagent_skip($p, 'PreCompact');
    # no handoff root to read documents from: no index, nothing to mark (D-12)
    return unless rc::root_ok('handoff_root');
    my $d = rc::sid_dir() // return;
    my $at = util::iso_ms(util::now());
    util::write_atomic("$d/rulings/compacting.json", jsonc::encode_bytes(jsonc::obj(v => 1, at => $at)) . "\n", 0600);
    # VERDICT-19 rule 3 (P5; R19DC-02): this compaction's words name the pages, so they count as given only once its start
    # pages are: the mark stays until a start page 1 runs with the setting on (session_page), and a prompt
    # that runs with it on before then is owed page 1 (prompt_page)
    util::write_atomic("$d/rulings/start-owed", "$at\n", 0600);
    # verdict 6 rule 7 (RV6D-03, P5): no check finished for this compaction means no count. The last
    # check's file is replaced by a stale mark (read false: both readers, sessions::rulings_unfiled and
    # the mod's resume.ts rulingsFiled, then give the 0.1.18 words, and status says not checked); only
    # a check that finishes (this compaction's PostCompact, a handoff publish) writes a count again
    util::write_atomic("$d/rulings/unfiled.json", jsonc::encode_bytes(jsonc::obj(v => 1, sid => rc::sid(), stale => jsonc::true(), read => jsonc::false(),
                                                                                  at => $at)) . "\n", 0600);
    # round 4 cost rule: a new compaction window (lib/rulingspages.pm window): nothing delivered
    # before it counts as still in the model's window
    my $w = util::read_file("$d/rulings/window", 64) // '';
    util::write_atomic("$d/rulings/window", (($w =~ /\A([0-9]{1,9})\s*\z/ ? $1 : 0) + 1) . "\n", 0600);
    # VERDICT-17 rule 3 (P2; RDC17-02): the quote check reads the window up to this compaction's boundary here, as the
    # count does, so a start page SessionStart renders before PostCompact states no row out of force on a window outcome
    # an input since the last check can change. The mark says the check finished (`wr`); a page rendered on a mark
    # without it says, by form, that such a row may be back in force (lib/rulingspages.pm _header)
    my $tp = defined $p->{transcript_path} && !ref $p->{transcript_path} ? util::fsb($p->{transcript_path}) : undef;
    return unless defined $tp && -f $tp;
    _rulings_libs();
    my $sid = rc::sid();
    my $size = -s $tp;
    my ($ok) = rulingspages::deadline(_mark_ms(), sub { rulings::check($sid, undef, $tp, write => 1); return 1 });
    return unless $ok;
    eval { rulings::mark_compacting($sid, wr => 1) };
    eval { rulings::note_checked($sid, $tp, $size) };
}

# _unread(sid, transcript, source) -> 1 when a page rendered now, with no window check of its own, may name a row as not
# in force that an owner input since the last finished check keeps (the start page then says so, lib/rulingspages.pm
# _header), else 0. VERDICT-17 rule 3: while a compaction is under way, its PreCompact check decides. VERDICT-18 rule 2
# (P2; R18DC-01, R18DC-04): otherwise the last finished check does, while the transcript after it holds no row that can be
# an input (rulings::unread_since), so PostCompact removing the mark after its check missed, or a PreCompact that marked
# nothing because the setting was off there, leaves the page unread. A start other than a compaction's with no check
# finished in this session reads as 0 (it shows no window outcome of its own: a startup or /clear). Round 19 (P2; lane B's
# fresh set 4): a mark whose PreCompact check finished decides only as that check does: a row that can be an input written
# after it (during the compaction, before PostCompact's check) leaves a page SessionStart renders first unread too.
sub _unread {
    my ($sid, $tp, $src) = @_;
    my $mk = eval { rulings::compacting($sid) };
    return 1 if $mk && !(ref $mk->{wr} && "$mk->{wr}" eq 'true');
    return 0 if !$mk && ($src // 'compact') ne 'compact' && !eval { rulings::checked($sid) };
    my $ftp = defined $tp && !ref $tp && $tp ne '' ? util::fsb($tp) : undef;
    return 1 unless defined $ftp && -f $ftp;
    return eval { rulings::unread_since($sid, $ftp) } // 1;
}

# PreCompact's share for the window check (RULINGS_MARK_MS). Test seam (STORE_TEST_MODE only): STORE_TEST_RULINGS_MARK_MS.
sub _mark_ms {
    my $t = util::test_mode() ? ($ENV{STORE_TEST_RULINGS_MARK_MS} // '') : '';
    return $t =~ /\A[0-9]{1,5}\z/ ? 0 + $t : $RULINGS_MARK_MS;
}

# Verdict 8 rule 6 (RVD8-04, P5): the one subagent-payload test of every rulings path in every hook (the
# mark, the check, the pages, the prompt and Stop deliveries, the PreCompact form): a payload is a
# subagent's when its agent_id is a string with a character other than white space (a JSON number reads
# the same way, as its digits). An empty or blank agent_id, or an object or a list, reads as the main
# session's on every path: the stale mark is written and the check runs (fail safe), as the PreCompact
# form already read it. The transcript test
# below (_subagent_how) still applies where it did. (The watcher's actor and cause and the cache state
# keep their reading, so the setting's off path is unchanged.)
sub _sub_payload {
    my ($p) = @_;
    my $a = ref $p eq 'HASH' ? $p->{agent_id} : undef;
    return defined $a && !ref $a && $a =~ /\S/ ? 1 : 0;
}

# Verdict 3 DC3-08: a subagent's compaction whose payload carries the main session id and no
# agent_id, told apart by its transcript: one under a `subagents/` folder (or named agent-*.jsonl),
# or one whose first row is a sidechain row. 'path' | 'sidechain', else undef (util and jsonc only, so
# PreCompact reads it before it loads any rulings library). A payload with neither mark reads as the main
# session's.
sub _subagent_how {
    my ($p) = @_;
    my $tp = $p->{transcript_path};
    return undef unless defined $tp && !ref $tp && $tp ne '';
    return 'path' if $tp =~ m{(?:\A|/)subagents/[^/]+\z} || $tp =~ m{(?:\A|/)agent-[^/]*\.jsonl\z};
    my $head = util::read_file(util::fsb($tp), 65536) // return undef;
    my ($first) = $head =~ /\A([^\n]*)/;
    return defined $first && $first =~ /"isSidechain"\s*:\s*true\b/ ? 'sidechain' : undef;
}

# 1 when the payload is a subagent's by its transcript (counted once per hook, `rulings_subagent`):
# the rulings commands then print nothing and write none of the main session's rulings state.
sub _subagent_skip {
    my ($p, $hook, $count) = @_;
    my $how = _subagent_how($p) // return 0;
    eval { rc::emit('rulings_subagent', [hook => $hook, how => $how]) } if $count // 1;
    return 1;
}

# A plain hook loads none of these (HOOK-LAZY-01); the rulings paths load them here.
sub _rulings_libs { for my $l (qw(lock nonce bucket frontmatter sessions idrange ledger copies rulings rulingspages rulingshealth)) { require "$l.pm" } return 1 }

# The rulings other sessions filed in this session's bucket (design OD-4 (b): a count line), or undef.
sub _others_apply { my ($p) = @_; return rc::root_ok('handoff_root') && defined $p->{cwd} && !ref $p->{cwd} ? 1 : 0 }
sub _others {
    my ($p, $sid) = @_;
    return undef unless _others_apply($p);
    my $bk = eval { bucket::resolve($sid, $p->{cwd}) } or return undef;
    return eval { rulingspages::others($sid, $bk->{path}) };
}

# The count of the rulings of the session before a /clear the lineage links (verdict 3 must-fix 10), or undef.
sub _linked { my ($sid, $w) = @_; return eval { rulingspages::linked($sid, write => $w) } }

# VERDICT-19 rule 2 (P2, P5; R19DC-01): the same count for a start page or a page owed to a prompt, each linked session's
# count resting on a window check that read every row of its own transcript that can be an input. When its last finished
# check did not, that check runs again on its transcript, as _start_check runs at a resume, in the start check's share of
# what is left of the deadline (every link up to four back shares it); a count it could not back says so by form
# (rulingspages::linked, linked_line).
sub _linked_checked {
    my ($sid, $tp, $w) = @_;
    my $ms = _scheck_ms();
    my $left = _rulings_left() - $LINKED_RESERVE_MS;
    $ms = $left if $left < $ms;
    return eval { rulingspages::linked($sid, write => $w, tp => $tp, until => util::clock_ms() + ($ms > 0 ? $ms : 0)) };
}

# A fork's parent (sid8), for the header, or undef.
sub _parent8 { my ($sid) = @_; my $ps = eval { scalar rulings::fork_parent($sid) }; return defined $ps ? substr($ps, 0, 8) : undef }

# ms left of the rulings deadline (2 s from the hook's start), less room to print
sub _rulings_left { return rulingspages::deadline_ms() - (util::clock_ms() - _start_ms()) - 100 }

# VERDICT-18 rule 1 (P2; R18L-03): _start_check(sid, source, transcript) -> undef when the start is a compaction's or its
# session imports no parent's rows (nothing to read again), else 1 when a window check (rulings::check, which reads each
# imported pin's window again in this session's own transcript) finished within its share of the deadline, 0 when it did
# not. A fork's start pages, and a page a fork's start owes to a prompt, rest on that check; when it did not finish they
# say by form that a row they name as not in force may be back in force (rulingspages _header, unread `start`), so no
# such page states the parent's window outcome, decided before an input the fork's transcript holds, as its own.
#
# VERDICT-18 rule 2 (P2; R18L-04, R18DC-02, R18V-01): the same check runs at a resume's start (whatever its parent: the
# session's own pins too) and, with `prompt`, at every prompt a page is owed to (whatever start or compaction owes it), in
# the same share of the deadline. A finished check is noted (rulings::note_checked); one that did not finish returns 0 and
# the page falls back to the caveat header.
sub _start_check {
    my ($sid, $src, $tp, $why) = @_;
    $src //= '';
    my $prompt = ($why // '') eq 'prompt' ? 1 : 0;
    return undef if $src eq 'compact' && !$prompt;
    return undef unless defined $tp && !ref $tp && $tp ne '';
    my $ftp = util::fsb($tp);
    return undef unless -f $ftp;
    my $ms = _scheck_ms();
    my $left = _rulings_left();
    $ms = $left if $left < $ms;
    my $size = -s $ftp;
    my ($fork, $ran);
    my ($ok) = rulingspages::deadline($ms, sub {
        $fork = rulings::fork_parent($sid, fork => ($src eq 'fork' ? 1 : 0), transcript => $tp, write => 1) if $src ne 'compact';
        return 1 unless defined $fork || $prompt || $src eq 'resume';
        rulings::check($sid, undef, $ftp, write => 1);
        $ran = 1;
        return 1;
    });
    return 0 unless $ok;
    return undef unless $ran;
    eval { rulings::note_checked($sid, $ftp, $size) };
    return 1;
}

# VERDICT-18 rule 2 (P2; R18V-01): 1 when the transcript ends with a row that can be the owner's prompt this hook carries a
# page to (its last row of type `user` that is not a compaction's summary, or a queued command, comes after its last
# assistant row), so the check just run read it; else 0 (Claude Code had not written it yet, a tail that does not decode, a
# row past the read): the page then falls back to the caveat header. By the rows' form and position, never their words.
# Round 19 (P2; lane B's fresh set 4): that row is this session's own (its sessionId is this session's), not a subagent's
# (isSidechain), and no tool result (a tool_result part, a toolUseResult); a row Claude Code writes beside a prompt
# (isMeta) is passed over. So a transcript that ends with a tool result, a rejection, a subagent's row or another
# session's row, and not yet with the prompt, gives the caveat header.
our $PROMPT_TAIL = 1 << 20;
sub _prompt_row {
    my ($j, $sid) = @_;
    my $s = $j->{sessionId};
    return 0 unless defined $s && !ref $s && defined $sid && $s eq $sid;
    return 0 if ref $j->{isSidechain} && "$j->{isSidechain}" eq 'true';
    return 0 if exists $j->{toolUseResult};
    my $m = $j->{message};
    my $c = ref $m eq 'HASH' ? $m->{content} : undef;
    return 0 if ref $c eq 'ARRAY' && grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'tool_result' } @$c;
    return 1;
}
sub _prompt_seen {
    my ($tp, $sid) = @_;
    return 0 unless defined $tp && !ref $tp && $tp ne '';
    my $ftp = util::fsb($tp);
    my $size = -s $ftp or return 0;
    open(my $fh, '<:raw', $ftp) or return 0;
    my $from = $size > $PROMPT_TAIL ? $size - $PROMPT_TAIL : 0;
    seek($fh, $from, 0) or return 0;
    my @l = <$fh>;
    close $fh;
    shift @l if $from > 0;
    for my $line (reverse @l) {
        next unless $line =~ /\S/;
        my $j = eval { jsonc::decode($line) };
        return 0 unless ref $j eq 'HASH';
        my $type = $j->{type} // '';
        return 0 if $type eq 'assistant';
        if ($type eq 'user') {
            next if ref $j->{isCompactSummary} && "$j->{isCompactSummary}" eq 'true';
            next if ref $j->{isMeta} && "$j->{isMeta}" eq 'true';
            return _prompt_row($j, $sid);
        }
        return _prompt_row($j, $sid) if $type eq 'attachment' && ref $j->{attachment} eq 'HASH' && ($j->{attachment}{type} // '') eq 'queued_command';
    }
    return 0;
}

# The fork start check's share (RULINGS_START_CHECK_MS). Test seam (STORE_TEST_MODE only): STORE_TEST_RULINGS_START_MS.
sub _scheck_ms {
    my $t = util::test_mode() ? ($ENV{STORE_TEST_RULINGS_START_MS} // '') : '';
    return $t =~ /\A[0-9]{1,5}\z/ ? 0 + $t : $RULINGS_START_CHECK_MS;
}

# `hook SessionStart --page N`: page N of the rulings pages (N at most rulingspages ss_pages), as
# one hookSpecificOutput JSON line; '' when there is nothing to show, for a subagent, with the
# setting off, and for a startup or /clear the lineage does not link to a session (design §4.2:
# only proven lineage). Past the deadline the pages are owed to the next prompt (pending, no text) and page 1 prints
# one fixed line in their place (VERDICT-21 rule 1 (b): rulingspages::late_line); every page command writes the same
# delivery state.
sub session_page {
    my ($p, $n) = @_;
    return '' if _sub_payload($p);
    my $src = (defined $p->{source} && $p->{source} =~ /\A(?:startup|resume|clear|compact|fork)\z/) ? $p->{source} : return '';
    my $sid = rc::sid();
    my $tp = $p->{transcript_path};
    # a startup or /clear first proves its lineage (most startups end here, before any rulings library loads)
    if ($src eq 'startup' || $src eq 'clear') {
        my $lin;
        $lin = eval { sessions::write_lineage($sid, $src) } if $src eq 'clear' && rc::root_ok('handoff_root');
        $lin = sessions::lineage($sid) if !$lin || $lin->{exists};
        # verdict 5 rule 7 (R5DC-03): a start whose transcript already holds rows (copied history,
        # whatever the source) is read like a fork's (lib/rulings.pm fork_parent)
        my $ft = defined $tp && !ref $tp ? util::fsb($tp) : undef;
        return '' unless (ref $lin eq 'HASH' && ($lin->{lineage_reason} // '') =~ /\A(?:clear|handoff-resume)\z/
                          && args::valid_sid($lin->{previous_session_id} // '')) || (defined $ft && -f $ft && !-l $ft && -s _);
    }
    _rulings_libs();
    return '' unless rulingspages::enabled() && $n <= rulingspages::ss_pages();
    return '' if _subagent_skip($p, 'SessionStart', $n == 1);
    my $t0 = util::clock_ms();
    my $sc = _start_check($sid, $src, $tp);
    my $lk = _linked_checked($sid, $tp, 1);
    my ($unread, %fx);
    # (VERDICT-22 rule 3: what the fixed line can state, each part as read before the deadline; `oread` 0 until the other
    # sessions' count is read, undef when there is none to read)
    $fx{oread} = _others_apply($p) ? 0 : undef;
    my ($r, $err) = rulingspages::deadline(_rulings_left(), sub {
        my ($ix, $how, $parent, $unk) = rulingspages::index_of($sid, $src, $tp, write => 1);
        @fx{qw(ix parent unk)} = ($ix, $parent, $unk // 0);
        $fx{nf} = scalar @{ rulingshealth::rulings_in_force($ix) };
        $unread = defined $sc && !$sc ? 'start' : _unread($sid, $tp, $src);
        my $oth = _others($p, $sid);
        @fx{qw(others oread)} = ($oth, 1) if defined $fx{oread};
        my $x = rulingspages::render($ix, sid => $sid, store => ctx::store_chars(), parent => $parent, parent_unknown => $unk, others => $oth, linked => $lk,
                                     unread => $unread);
        $x->{how} = $how;
        return $x;
    });
    # (VERDICT-19 rule 3: a page 1 that ran with the setting on spends the compaction's start-owed mark once its outcome is
    # written: its render, else the pages owed to the next prompt. VERDICT-20 DC20-01: a page 1 of any start source does,
    # as it spends the pages owed to the next prompt (pending_clear below): a compaction's always, another start's when
    # its render is not behind a compaction's summary, so a resume before the first prompt does not leave page 1 owed twice)
    my $sd = rc::sid_dir();
    my $owed = $n == 1 && defined $sd ? "$sd/rulings/start-owed" : undef;
    if (!$r) {
        if ($n == 1) {
            # (R22DC-05: the line this page prints is the owed render's one line)
            rulingspages::pending($src, $err, $tp, lined => 1);
            rc::emit('watch_error', [stage => 'rulings-pages', error_class => $err]);
            unlink $owed if defined $owed;
        } else {
            # VERDICT-22 rule 2 (P5; R22DC-01): a start page 2 or 3 that missed is owed to the next prompt too, as page 1 is
            rulingspages::late_mark($n, $src, $tp);
        }
        # VERDICT-21 rule 1 (b) (P5; R21DC-02): the page prints the fixed line in its place (rulingspages::late_line: no
        # render), naming its page (VERDICT-22 rule 2) and what was read in time, per source (rule 3)
        return jsonc::encode(jsonc::obj(hookSpecificOutput => jsonc::obj(hookEventName => 'SessionStart',
            additionalContext => rulingspages::late_line(%fx, store => ctx::store_chars(), sid => $sid, page => $n, linked => $lk)))) . "\n";
    }
    $owed = undef unless $src eq 'compact' || !$r->{behind};
    # rendered before this compaction's PostCompact: the mark keeps what was shown, so PostCompact can
    # owe the next prompt a fresh render when the summary changed the rows (verdict 2 rule 9)
    eval { rulings::mark_compacting($sid, at => util::iso_ms(util::now()), rows_gen => $r->{rows_gen} // '', n => $r->{n} // 0) }
        if $n == 1 && $src eq 'compact';
    unless ($r->{n}) { unlink $owed if defined $owed; return '' }
    my $s = rulingspages::note_render($r, $src, $tp);
    unlink $owed if defined $owed;
    # verdict 3 DC3-10: a page 1 that is not behind supersedes a render still owed to the next
    # prompt (a refresh or a missed SessionStart before a resume), so page 1 is not carried twice
    eval { rulingspages::pending_clear() } if $n == 1 && !$r->{behind};
    # VERDICT-18 rule 2 (P2): a page 1 under the caveat header owes the next prompt a fresh render on that prompt's own
    # window check (_prompt_page_text), so the caveat stands until that prompt carries it (a later compaction's start page
    # at the latest); PostCompact spends it when its finished check shows the same rows (RV7D-05)
    eval { rulingspages::pending($src, 'refresh', $tp, was => $r->{gen}) } if $n == 1 && $unread;
    if ($n == 1) {
        my $c = 0;
        $c += $_ for @{ $r->{chars} };
        rc::emit('rulings_pages', [source => $src, gen => $r->{gen}, pages => $r->{n}, ss => $s->{ss}, chars => $c,
                                   full => scalar @{ $r->{full} }, quoted => scalar @{ $r->{quoted} }, counted => scalar @{ $r->{counted} },
                                   retired => $r->{retired}, pairs => $r->{pairs}, asks => $r->{asks}, others => $r->{others} // 0, index => $r->{how},
                                   ms => util::clock_ms() - $t0]);
    }
    my $text = $r->{pages}[ $n - 1 ] // return '';
    return jsonc::encode(jsonc::obj(hookSpecificOutput => jsonc::obj(hookEventName => 'SessionStart', additionalContext => $text))) . "\n";
}

# `hook UserPromptSubmit`: a rulings page owed to this prompt (one per prompt), as one
# hookSpecificOutput JSON line: page 1 first when the SessionStart rendered nothing in time or a
# Stop found it missing, or a compaction's SessionStart ran with the setting off (VERDICT-19 rule 3), then a page past
# the SessionStart pages. '' when nothing is owed (the common case: five file tests), for a subagent and with the
# setting off.
#
# The same prompt also carries, once per compaction, the summary check (lib/rulingshealth.pm,
# ≤ 2,500 chars; it waits for a prompt with room beside a page, so the context stays under 9,500),
# and, once more as a message to the user, the A-30/A-31 notices a Stop delivered while the user was
# away (design §6.2). Each has its own flag file, so a prompt owed nothing still makes five file
# tests and exits.
# (the page a prompt carried, [page number, gen], for its printed text's digest: prompt_page)
our $PROMPT_CARRIED;
# (the owed pages a missed render's line names, [page numbers], or 'pending' for a whole render owed: prompt_page notes
# the line with the digest of this prompt's whole added context)
our $PROMPT_LINED;
sub prompt_page {
    my ($p) = @_;
    return '' if _sub_payload($p);
    my $d = rc::sid_dir() // return '';
    my $has_s = -e "$d/rulings/pages.json";
    my $has_p = -e "$d/rulings/pending.json";
    my $has_c = -e "$d/rulings/check-owed";
    my $has_a = -e "$d/rulings/notice-again";
    # (VERDICT-19 rule 3: a start-owed mark whose compaction finished, _owed_done)
    my $has_o = -e "$d/rulings/start-owed" && (util::read_file("$d/rulings/start-owed", 256) // '') =~ /^done$/m;
    return '' unless $has_s || $has_p || $has_c || $has_a || $has_o;
    _rulings_libs();
    return '' unless rulingspages::enabled();
    # VERDICT-19 rule 3 (P5; R19DC-02): a compaction whose PreCompact ran with the setting on and whose SessionStart(compact)
    # page 1 did not (the setting off there) owes its start pages to this prompt, the first that runs with it on, once its
    # PostCompact marked it finished (_owed_done): the mark becomes the pages owed to the next prompt, as a start page that
    # rendered nothing in time leaves them
    if ($has_o) {
        eval { rulingspages::pending('compact', 'start', $p->{transcript_path}) } unless $has_p;
        $has_p = -e "$d/rulings/pending.json";
        unlink "$d/rulings/start-owed" if $has_p;
    }
    local $PROMPT_CARRIED;
    local $PROMPT_LINED;
    my $page = ($has_s || $has_p) ? _prompt_page_text($p, $has_s, $has_p) : '';
    my $check = $has_c ? _prompt_check(length $page) : '';
    my $ctx = join "\n\n", grep { length } $page, $check;
    # VERDICT-23 rule 1 (P5; R23DC-02): the page this prompt carries is proven only by a row holding this whole text
    eval { rulingspages::note_printed(@$PROMPT_CARRIED, $ctx) } if $PROMPT_CARRIED && length $page;
    # (VERDICT-25 rule 3: so is the line naming owed pages, while that row lies on the live branch)
    eval { rulingspages::note_lined($PROMPT_LINED, $ctx, $p->{transcript_path}) } if $PROMPT_LINED && length $page;
    my $again = $has_a ? (eval { _notice_again($d) } // '') : '';
    return '' unless length $ctx || length $again;
    return jsonc::encode(jsonc::obj((length $again ? (systemMessage => $again) : ()),
        (length $ctx ? (hookSpecificOutput => jsonc::obj(hookEventName => 'UserPromptSubmit', additionalContext => $ctx)) : ()))) . "\n";
}

# The summary check owed to this prompt, or '' (none, no room beside the page: it waits for the next
# prompt, or past the deadline).
sub _prompt_check {
    my ($used) = @_;
    my $sid = rc::sid();
    my $flag = rc::sid_dir() . '/rulings/check-owed';
    my ($t, $err) = rulingspages::deadline(_rulings_left(), sub {
        my $s = rulingshealth::check_read();
        if (!$s || $s->{shown}) { unlink $flag; return '' }
        my ($ix) = rulings::index_for($sid, undef, write => 0);
        my $t = rulingshealth::check_text($s, $ix, store => ctx::store_chars(), sid => $sid, brand => ctx::brand());
        return '' if length $t && $used + length($t) + 2 > rulingspages::page_max();
        unlink $flag;
        rc::emit('summary_check_shown', [gen => $s->{gen}, chars => length $t, in_force => $s->{in_force}, full => $s->{full},
                                         reworded => scalar @{ $s->{reworded} || [] }, ranged => scalar @{ $s->{ranged} || [] },
                                         at_risk => scalar @{ $s->{risk} || [] }, stale => scalar @{ $s->{stale} || [] }]) if length $t;
        return $t;
    });
    rc::emit('watch_error', [stage => 'rulings-check', error_class => $err]) if defined $err;
    return $t // '';
}

# The notices shown once more, as one message (lib/rulingshealth.pm again).
sub _notice_again {
    my ($d) = @_;
    my $texts = eval { spec::get('alert_texts') } || {};
    my $brand = ctx::brand();
    my $m = rulingshealth::again($d, $brand, sub { my $t = ref $texts eq 'HASH' ? $texts->{ $_[0] } : undef; return defined $t ? $t : $_[0] });
    rc::emit('notice_again', [shown => scalar(() = $m =~ /\(([a-z0-9]+-[0-9a-f]{8})\)$/mg)]) if length $m;
    return $m;
}

# The rulings page owed to this prompt (its text), or ''.
sub _prompt_page_text {
    my ($p, $has_s, $has_p) = @_;
    my $sid = rc::sid();
    my $tp = $p->{transcript_path};
    my $s = $has_s ? rulingspages::state_read() : undef;
    my $pend = $has_p ? rulingspages::pending_read() : undef;
    # VERDICT-22 rule 2 (P5; R22DC-01): a start page 2 or 3 that missed its deadline is owed to this prompt (its mark,
    # rulingspages::late_take); with the whole render owed (pending) the marks are spent unread
    rulingspages::state_write($s) if rulingspages::late_take($pend ? undef : $s);
    return '' unless $pend || ($s && !$s->{done} && rulingspages::owed($s));
    # verdict 9 rule 5 (P5; RDC9-03): the owed mark is cleared only after the render and the delivery state it owes
    # were written (note_render, state_write) and the deadline returned the work as finished; a deadline anywhere
    # before keeps the mark, so the next prompt owes the pages again
    my $clear;
    # (VERDICT-18 rule 1: a page a fork's start owes rests on a window check of this session's transcript, _start_check)
    # VERDICT-18 rule 2 (P2; R18DC-02, R18V-01): every page owed to a prompt rests on a window check run at this prompt
    # that read the prompt itself; a check that did not finish, or a transcript that does not hold the prompt yet, gives
    # the caveat header (`prompt`)
    my $osrc = $pend ? ($pend->{source} // 'compact') : ($s->{source} // 'compact');
    my $sc = _start_check($sid, $osrc, $tp, 'prompt');
    my $unread = $sc && _prompt_seen($tp, $sid) ? 0 : 'prompt';
    my $lk = _linked_checked($sid, $tp, 0);
    # (VERDICT-22 rule 3: what the fixed line can state, as session_page keeps it)
    my %fx = (oread => _others_apply($p) ? 0 : undef);
    my ($text, $err) = rulingspages::deadline(_rulings_left(), sub {
        my $src = $osrc;
        my ($ix, undef, $parent, $unk) = rulingspages::index_of($sid, $src, $tp, write => 0, note => 1);
        @fx{qw(ix parent unk)} = ($ix, $parent, $unk // 0);
        $fx{nf} = scalar @{ rulingshealth::rulings_in_force($ix) };
        $unread ||= _unread($sid, $tp, $src) ? 'prompt' : 0;
        my $oth = _others($p, $sid);
        @fx{qw(others oread)} = ($oth, 1) if defined $fx{oread};
        my $r = rulingspages::render($ix, sid => $sid, store => ctx::store_chars(), parent => $parent, parent_unknown => $unk, others => $oth, linked => $lk,
                                     unread => $unread);
        if ($pend) {
            $clear = 1;
            return '' unless $r->{n};
            if ($s && ($s->{gen} // '') eq $r->{gen} && !$s->{done}) {
                $_->{missed} = 1 for grep { !$_->{found} && $_->{how} eq 'sessionstart' } @{ $s->{pages} };
            } else {
                my $old = $s;
                $s = rulingspages::note_render($r, $src, $tp, ss => 0);
                $s->{offset} = $s->{scanned} = $pend->{offset} if defined $pend->{offset} && $pend->{offset} =~ /\A[0-9]+\z/;
                # round 4 cost rule: a refresh of this window's SessionStart render keeps which of its
                # pages were delivered, so a refresh page with the same rows goes as one line
                if ($old && ($pend->{reason} // '') eq 'refresh' && ($pend->{was} // '') ne '' && ($old->{gen} // '') eq $pend->{was}) {
                    $s->{prev} = rulingspages::prev_of($old, $tp);
                    $s->{win} = rulingspages::window();
                }
            }
        }
        my $o = rulingspages::owed($s) or return '';
        my $t = $r->{pages}[ $o->{i} - 1 ] // return '';
        # (VERDICT-18 rule 2: page 1 under the caveat header goes whole, so no one-line `unchanged` page drops the caveat)
        my $pv = $unread && $o->{i} == 1 ? undef : rulingspages::same_as($s, $r, $o->{i});
        $t = rulingspages::unchanged_line($o->{i}, $r->{n}, $r->{gen}, $pv) if $pv;
        # (the carry is written only after the deadline returned the text: below). Test seam (STORE_TEST_MODE only):
        # STORE_TEST_RULINGS_CARRY_DELAY_MS makes the work end that much later, after the page was chosen and built, as a
        # descheduled process on a loaded host would
        my $cd = util::test_mode() ? ($ENV{STORE_TEST_RULINGS_CARRY_DELAY_MS} // '') : '';
        select(undef, undef, undef, $cd / 1000) if $cd =~ /\A[0-9]{1,5}\z/;
        return [ $t, $s, $o, $r->{gen}, $pv ];
    });
    # Round 23 (rule 2, P5): a page counts as carried only when this prompt prints it. A render that finished past the
    # deadline returns no text, so its page stays owed, unlined and untried: the line below names it, the next prompt
    # carries it, and no carry this prompt never printed counts toward giving the page up.
    my $cm;
    if (ref $text eq 'ARRAY') { $cm = $text; $text = $cm->[0] }
    if (!defined $text) {
        rc::emit('watch_error', [stage => 'rulings-prompt', error_class => $err]);
        # VERDICT-21 rule 1 (b) (P5; R21DC-02): the owed pages stay owed, and this prompt carries the fixed line in their
        # place (rulingspages::late_line: no render).
        # VERDICT-22 R22DC-05 (the root's long-term option): once per owed render, not on every prompt: a whole render owed
        # (pending) is named once (a start page 1 that missed named it already), and pages a state owes are named once
        # each (`lined`, spent when a prompt carries the page); the line names only the pages owed
        # VERDICT-25 rule 3 (P5; R25DC-04): a prompt's line counts as given only while its own hook row lies on the live
        # branch, by a read this prompt finished (rulingspages::line_check, pending_named); the line printed here is noted
        # once the prompt's whole added context is known (prompt_page, rulingspages::note_lined)
        my ($named, @ow);
        if ($pend) {
            $named = rulingspages::pending_named($tp);
            $PROMPT_LINED = 'pending' unless $named;
        } else {
            my $cs = rulingspages::state_read();
            my @o = $cs ? rulingspages::owed_pages($cs) : ();
            if (@o && !(grep { !$_->{lined} } @o) && grep { defined $_->{ld} } @o) {
                rulingspages::line_check($cs, $tp);
                @o = rulingspages::owed_pages($cs);
            }
            @ow = map { $_->{i} } @o;
            $named = (@o && !(grep { !$_->{lined} || (defined $_->{ld} && !$_->{lon}) } @o)) ? 1 : 0;
            $PROMPT_LINED = [ @ow ] if @o && !$named;
        }
        return '' if $named;
        return rulingspages::late_line(%fx, store => ctx::store_chars(), sid => $sid, owed => (@ow ? \@ow : undef), linked => $lk);
    }
    if ($cm) {
        my (undef, $cs, $o, $gen, $pv) = @$cm;
        $o->{same} = $pv->{gen} if $pv;
        push @{ $o->{gens} }, $gen unless grep { $_ eq $gen } @{ $o->{gens} || [] };
        $o->{carried} = util::iso(util::now());
        # (round 25, VERDICT-24 rule 3: the transcript's size now; this carry's row comes after it, so the turn's end
        # looks for it from there, not from rows a large turn left unread before the rewind that owed it again)
        my $tsz = defined $tp && !ref $tp && $tp ne '' ? -s $tp : undef;
        if (defined $tsz) { $o->{co} = $tsz } else { delete $o->{co} }
        $o->{tries} = ($o->{tries} // 0) + 1;
        $o->{missed} = 0;
        # (R22DC-05: a page carried is no longer named by a missed render's line; owed again, a new line may name it)
        delete $o->{lined};
        rulingspages::state_write($cs);
        rc::emit('rulings_page_carried', [gen => $gen, page => $o->{i}, pages => $cs->{n}, tries => $o->{tries}, ($pv ? (same => jsonc::bool(1)) : ())]);
        $PROMPT_CARRIED = [ $o->{i}, $gen ];
    }
    eval { rulingspages::pending_clear() } if $clear;
    return $text;
}

# The main Stop's delivery check: the pages' markers in the transcript after the render's offset.
# A SessionStart page or a carried page not found is owed to the next prompt; the first check of a
# render logs `pages_delivered`, a later one only when it found more.
sub _rulings_stop {
    my ($p, $ms) = @_;
    _rulings_libs();
    return unless rulingspages::enabled();
    my $s = rulingspages::state_read() or return;
    # VERDICT-23 rule 1 (P5; R23DC-01): a page found before stays found only while its own row lies on the live branch,
    # so a render whose pages all arrived is read again at each turn's end (only the rows written since, unless they
    # leave the branch the last check read); a page a rewind left is owed again. VERDICT-24 rule 3 (P5; R24DC-01): the
    # read (a walk back along the chain from the tip) keeps its place in the state when the deadline cuts it, and the
    # next turn's end goes on from there, so it always finishes; what it proved before the cut applies at once (every
    # found page on rows it has read past and not on its chain is owed again: after a rewind, each page past the rewind's
    # target). The compaction words read it themselves (rulingspages::delivered) and keep the 0.1.18 words while it has
    # not decided every page.
    my $tp = $p->{transcript_path};
    if ($s->{done}) {
        my $was = rulingspages::_bw_sig($s);
        rulingspages::deadline($ms, sub { return rulingspages::branch($s, $tp) // [] });
        my $off = rulingspages::branch_off($s);
        if (!@$off) {
            rulingspages::state_write($s) if $was ne rulingspages::_bw_sig($s);
            return;
        }
        rulingspages::_unfind($s, $off);
    }
    my ($found) = rulingspages::deadline($ms, sub {
        my $f = rulingspages::scan($s, $tp);
        rulingspages::branch($s, $tp);
        return $f;
    });
    rulingspages::_unfind($s, rulingspages::branch_off($s));
    $found //= 0;
    for my $x (@{ $s->{pages} }) { $x->{missed} = 1 if !$x->{found} && !$x->{undelivered} && ($x->{how} eq 'sessionstart' || defined $x->{carried}) }
    # verdict 2 rule 10: a page carried $CARRY_MAX times and still not found is undelivered, logged once
    my $gone = rulingspages::give_up($s);
    rc::emit('rulings_page_undelivered', [gen => $s->{gen}, page => $_->{i}, pages => $s->{n}, tries => $_->{tries} // 0]) for @$gone;
    my @f = grep { $_->{found} } @{ $s->{pages} };
    my $und = grep { $_->{undelivered} && !$_->{found} } @{ $s->{pages} };
    my $all = @f == @{ $s->{pages} } ? 1 : 0;
    $s->{done} = @f + $und == @{ $s->{pages} } ? 1 : 0;
    if (!$s->{logged} || $found || @$gone) {
        rc::emit('pages_delivered', [gen => $s->{gen}, source => $s->{source}, pages => $s->{n}, ss => $s->{ss}, found => scalar @f,
                                     missed => scalar(grep { $_->{missed} } @{ $s->{pages} }),
                                     carried => scalar(grep { defined $_->{carried} } @{ $s->{pages} }),
                                     undelivered => $und, over => $s->{over} // 0,
                                     delivered => jsonc::bool($all)]);
        $s->{logged} = 1;
    }
    rulingspages::state_write($s);
}

# The main Stop's rulings health (lib/rulingshealth.pm; design §4.4 Stage 1, §6.1): the transcript
# on from the last Stop, at most rulingshealth $SCAN_MAX bytes: a retired value stated in the reply
# text or an outward call (`retired_value_stated`, the watcher's A-31), an at-risk limit ruling that
# reached the model only as an id (`ruling_id_only`, A-30), the window's counters (`health_stop`).
# Detection only: nothing is held. Whether the user is away (his last typed message older than
# rulingshealth $AWAY_S) goes to the watcher's delivery.
sub _rulings_health_stop {
    my ($p, $ms) = @_;
    _rulings_libs();
    return unless rulingspages::enabled();
    my $h = rulingshealth::health_read() or return;
    my $t0 = util::clock_ms();
    my ($r, $err) = rulingspages::deadline($ms, sub {
        my $ret;
        if ($h->{retired}) { my ($ix) = rulings::index_for(rc::sid(), undef, write => 0); $ret = rulingshealth::retired($ix) }
        my $x = rulingshealth::scan(rc::sid(), util::fsb($p->{transcript_path}), $h, $ret);
        $x->{a30} = rulingshealth::a30($h, rulingspages::state_read());
        rulingshealth::health_write($h);
        return $x;
    });
    if (!$r) { rc::emit('watch_error', [stage => 'rulings-health', error_class => $err]); return }
    $STOP{away} = rulingshealth::away($h, util::now());
    rc::emit('retired_value_stated', [id => $_->{id}, carrier => $_->{carrier}, tool => $_->{tool}]) for @{ $r->{said} };
    rc::emit('ruling_id_only', [id => $_, gen => $h->{gen}]) for @{ $r->{a30} };
    my $c = $r->{counts};
    # design §6.1: the window's calls while a page was still owed (the delivery check ran first), and
    # the ruling ids it cited whose words it never had (on no delivered page)
    my $ps = rulingspages::state_read();
    my $owed = $ps && grep { !$_->{found} && !$_->{undelivered} } @{ $ps->{pages} || [] };
    $c->{calls_before} = $owed ? $c->{calls} : 0;
    $c->{ids_no_words} = 0;
    if (%{ $r->{cited} || {} }) {
        my %had = $ps && grep({ $_->{found} } @{ $ps->{pages} || [] }) ? map { ($_ => 1) } @{ $ps->{rows} || [] } : ();
        my ($ix) = eval { rulings::index_for(rc::sid(), undef, write => 0) };
        my %force = map { ($_->{id} => 1) } @{ $ix ? rulingshealth::rulings_in_force($ix) : [] };
        $c->{ids_no_words} = grep { $force{$_} && !$had{$_} } keys %{ $r->{cited} };
    }
    rc::emit('health_stop', [(map { ($_ => $c->{$_}) } sort keys %$c), a30 => scalar @{ $r->{a30} }, away => jsonc::bool($STOP{away}), bytes => $r->{bytes},
                             ms => util::clock_ms() - $t0])
        if $c->{assistant} || @{ $r->{a30} };
}

# PostCompact: the quote check and the index cache (rulings::check), then the check of this summary
# and the owner's unfiled messages as pointers (lib/rulingshealth.pm: one `health_compaction` row,
# content-free), all under one deadline; a miss is logged once and the cache stays as it was.
# Verdict 2 rule 9 (SC2-01): first this compaction's summary stash is noted (rulings::note_stash), so
# the index takes the summary in before SessionStart renders, also on the classic path, whose copy
# waits for the next Stop.
sub _rulings_index {
    my ($p, $post) = @_;
    _rulings_libs();
    return unless rulingspages::enabled();
    return if _subagent_skip($p, 'PostCompact');
    my $sid = rc::sid();
    my $t0 = util::clock_ms();
    my $tp = util::fsb($p->{transcript_path});
    if (ref $post eq 'HASH' && ($post->{scope} // '') ne 'sub' && ref $post->{scan} eq 'HASH') {
        my $ok = eval { rulings::note_stash($sid, $post->{id6}, $post->{scan}{sha256}); 1 };
        rc::emit('watch_error', [stage => 'rulings-stash', error_class => _error_class($@)]) unless $ok;
    }
    my $mark = rulings::compacting($sid);
    # verdict 8 rule 6 (P5): the stale mark first (PreCompact's may be missing), and the count written only
    # after the deadline returned this check as finished
    eval { rulingshealth::unfiled_stale($sid) };
    my $u;
    my $size = -s $tp;
    my ($row, $err) = rulingspages::deadline(_index_ms(), sub {
        # check returns the index it built or read (and, with write, cached): no second fold of the same documents
        my ($ix, $n) = rulings::check($sid, undef, $tp, write => 1);
        # verdict 8 rule 1: the whole units of record, read back from the transcript (in memory only)
        eval { rulings::words_of_record($ix, $tp) };
        # SessionStart rendered this compaction's pages before this hook (rule 9): when this summary
        # changed the rows, the next prompt carries a fresh render (pending; page 1 first)
        if ($mark && ref $mark->{ss} eq 'HASH') {
            local $ix->{behind} = 0;
            my $p8 = _parent8($sid);
            my $f = rulingspages::render($ix, sid => $sid, store => ctx::store_chars(), parent => $p8,
                                         parent_unknown => (eval { rulingspages::unknown_of($sid, (defined $p8 ? $p8 : undef), undef) } // 0), others => _others($p, $sid), linked => _linked($sid, 1));
            if ($f->{n} && ($f->{rows_gen} // '') ne ($mark->{ss}{rows_gen} // '')) {
                rulingspages::pending('compact', 'refresh', $tp, was => (eval { rulingspages::state_read()->{gen} } // ''));
                rc::emit('rulings_pages_refresh', [gen => $f->{gen}, pages => $f->{n}, was => $mark->{ss}{n} // 0]);
            } else {
                # RV7D-05: this summary changed no row, so the pages SessionStart just showed hold the rows
                # in force now; a refresh an earlier compaction owed (no prompt came between) is spent
                rulingspages::pending_clear();
            }
        }
        return [ rulingshealth::compaction($sid, $ix, _summary_text($p), $tp, $n, \$u) ];
    });
    eval { rulingshealth::unfiled_write($sid, $u) } if !defined $err && ref $u eq 'HASH';
    # VERDICT-18 rule 2 (P2; R18DC-01): only a check that finished is noted; the mark goes (this compaction is no longer
    # under way), and a page rendered after a miss reads the last finished check (_unread), so it stays unread
    eval { rulings::note_checked($sid, $tp, $size) } if !defined $err && -f $tp;
    eval { rulings::clear_compacting($sid) };
    rc::emit('watch_error', [stage => 'rulings-index', error_class => $err]) if defined $err;
    rc::emit('health_compaction', [@$row, ms => util::clock_ms() - $t0]) if ref $row eq 'ARRAY';
}

# _index_ms() -> PostCompact's rulings check deadline in ms (D-298): RULINGS_INDEX_MS plus
# RULINGS_PER_RULING_MS for each ruling in force at the last index (rulings::in_force_hint), at most
# RULINGS_INDEX_CAP_MS, and at most what is left of POSTCOMPACT_HOOK_MS from the helper's start less
# RULINGS_INDEX_RESERVE_MS (0 when nothing is: the check then misses at once). Test seams
# (STORE_TEST_MODE only): STORE_TEST_RULINGS_CHECK_MS is the whole deadline (rulingspages::check_ms),
# STORE_TEST_RULINGS_INDEX_MS only the base; the trace line `rulings-index-budget <ms> ms for <n> rulings`.
sub _index_ms {
    my $whole = util::test_mode() ? ($ENV{STORE_TEST_RULINGS_CHECK_MS} // '') : '';
    return rulingspages::check_ms($RULINGS_INDEX_MS) if $whole =~ /\A[0-9]{1,5}\z/;
    my $base = util::test_mode() ? ($ENV{STORE_TEST_RULINGS_INDEX_MS} // '') : '';
    $base = $base =~ /\A[0-9]{1,5}\z/ ? 0 + $base : $RULINGS_INDEX_MS;
    my $n = eval { rulings::in_force_hint() } // 0;
    my $ms = $base + $RULINGS_PER_RULING_MS * $n;
    $ms = $RULINGS_INDEX_CAP_MS if $ms > $RULINGS_INDEX_CAP_MS;
    my $left = $POSTCOMPACT_HOOK_MS - $RULINGS_INDEX_RESERVE_MS - (util::clock_ms() - _start_ms());
    $ms = $left if $left < $ms;
    $ms = 0 if $ms < 0;
    util::trace("rulings-index-budget $ms ms for $n rulings");
    return $ms;
}

# The summary Claude Code installed: PostCompact's compact_summary, else this session's newest
# saved main copy (its body; '' when that is a pointer, which holds no summary text).
sub _summary_text {
    my ($p) = @_;
    return util::text($p->{compact_summary}) if defined $p->{compact_summary} && !ref $p->{compact_summary} && $p->{compact_summary} =~ /\S/;
    my $c = copies::session_copies(rc::sid(), 'main', undef);
    my $last = ref $c eq 'ARRAY' && @$c ? $c->[-1] : undef;
    my $raw = $last ? util::read_file($last->{path}) : undef;
    return '' unless defined $raw;
    my ($fm, $body) = frontmatter::read($raw);
    return '' if copies::is_pointer($fm);
    return util::text($body // '') // '';
}

# ------------------------------------------------------------------ SessionEnd
sub on_SessionEnd {
    my ($p) = @_;
    my $sid = rc::sid();
    my $reason = (defined $p->{reason} && $p->{reason} =~ /^(clear|resume|logout|prompt_input_exit|other)$/) ? $p->{reason} : 'other';
    eval { sessions::write_ended($sid, $reason) } if rc::root_ok('handoff_root');
    eval { cachestate::on_end($sid) };
    my $c = rc::claude();
    rc::emit('session', [phase => 'end', source => undef, reason => $reason, mod_loaded => undef,
                         previous_session_id => undef, lineage_reason => undef, pid => $c->{pid}, pid_lstart => $c->{lstart}]);
    # RR-S21-02: a PostCompact deferred for want of proof is decided by reconcile (P3).
    # A session that ends before its next Stop (/clear, exit) gets that reconcile
    # here, with the same 2 s budget: the boundary row has landed by now (S-21). Final mode:
    # what P3 leaves unproven is saved unattributed at once.
    # 0.1.4: at most what leaves the finish pass and the watcher's end pass their time by
    # END_BY_MS from the helper's start, so a start slowed by load still ends inside the 5 s
    # timeout (a save reconcile has no time to sweep waits for a later run, as at Stop).
    my $rb = $END_BY_MS - $END_WATCH_MS - $orphans::PASS_MS - (util::clock_ms() - ($T_START // util::clock_ms()));
    $rb = $RECONCILE_MS if $rb > $RECONCILE_MS;
    $rb = 0 if $rb < 0;
    my $n = eval { reconcile::run(transcript => $p->{transcript_path}, cwd => $p->{cwd}, budget_ms => int $rb,
                                  final => 1, cutoff => reconcile::cutoff()) };
    # then the cross-session finish pass (≤ 1 s)
    eval { orphans::pass(budget_ms => $orphans::PASS_MS, after => \&_finished_watch) };
    return ('', { reconcile => $n });
}

# ------------------------------------------------------------------ Stop / SubagentStop
sub on_Stop {
    my ($p) = @_;
    my $d = rc::sid_dir() // return ('', {});
    eval { sidecar::write($d, $p, 'Stop') };
    eval { util::write_atomic("$d/last-stop", util::iso_ms(util::now()) . "\n", 0600) };
    # Restart on update: the turn's permission mode and effort level, and the transcript
    eval { restart::note_stop($d, $p) };
    # AT-RP-04: a resume block armed for this process's first turn that the turn did not take
    eval { resumeblock::settle_armed($d, rc::sid()) };
    # reconcile: at most 2 s, and no more than leaves the watcher its minimum (a start slowed by
    # load shortens it; its sweeps get what is left of it)
    my $rb = _stop_left($RECONCILE_MS, $WATCH_MIN_MS);
    util::trace("stop-reconcile-budget $rb") if $rb < $RECONCILE_MS;
    my $r0 = util::clock_ms();
    my $n = reconcile::run(transcript => $p->{transcript_path}, cwd => $p->{cwd}, budget_ms => $rb, cutoff => reconcile::cutoff());
    my $rms = util::clock_ms() - $r0;
    %STOP = (%STOP, reconcile_ms => $rms, reconcile_budget_ms => $rb);
    # cut by the Stop budget: a budget under reconcile's own 2 s that ran out, or a main-proven
    # save left for the next Stop (no time for its sweep)
    push @{ $STOP{cut} }, 'reconcile' if ($rb < $RECONCILE_MS && $rms >= $rb) || (ref $n eq 'HASH' && $n->{waited});
    # the cross-session finish pass, only when reconcile left ≥ 500 ms of its budget
    my $rleft = $rb - (util::clock_ms() - $r0);
    eval { orphans::pass(budget_ms => ($rleft < $orphans::PASS_MS ? $rleft : $orphans::PASS_MS), after => \&_finished_watch) }
        if $rleft >= $orphans::STOP_MIN_LEFT_MS;
    # a relaunch bumped in this turn that no recorded job matched
    eval { jobrec::on_stop($d) };
    # the rulings pages: found delivered, or owed to the next prompt (pages_delivered). Test seam (STORE_TEST_MODE
    # only): STORE_TEST_RULINGS_STOP_MS widens the share, never narrows it (util::wide_ms)
    if (!_sub_payload($p) && -e "$d/rulings/pages.json" && _stop_left(undef, $WATCH_MIN_MS) >= $RULINGS_STOP_MIN_MS) {
        eval { _rulings_stop($p, _stop_left(util::wide_ms('STORE_TEST_RULINGS_STOP_MS', $RULINGS_STOP_MS), $WATCH_MIN_MS)) };
    }
    # the rulings health: retired values stated, at-risk rulings shown only as ids, the counters
    if (!_sub_payload($p) && -e "$d/rulings/health.json" && _stop_left(undef, $WATCH_MIN_MS) >= $RULINGS_STOP_MIN_MS) {
        eval { _rulings_health_stop($p, _stop_left($RULINGS_HEALTH_MS, $WATCH_MIN_MS)) };
    }
    my ($gb, $g0) = (_stop_left($GSD_WARM_MS, $WATCH_MIN_MS), util::clock_ms());
    my $gsd = eval { _warm_gsd($d, $p->{transcript_path}, $gb) };
    if (defined $gsd) {
        %STOP = (%STOP, gsd => $gsd, gsd_ms => util::clock_ms() - $g0);
        # cut by the Stop budget: a catch-up it gave less than its own 300 ms that did not finish
        push @{ $STOP{cut} }, 'gsd' if $gb < $GSD_WARM_MS && $gsd ne 'ok';
    }
    return ('', { reconcile => $n });
}

# 0.1.3 hook speed: the GSD scan cache (lib/gsd.pm, <watch>/<sid>/gsd-scan.json) is read on from
# its offset by the checkpoint before a compaction (1.5 s) and by SessionStart(compact); a cache
# that is missing, of another file or version, or GSD_WARM_LAG bytes or more behind the
# transcript's end is read on here, within GSD_WARM_MS, so neither starts from far back (a whole
# 50 MB transcript under load ran out of its 1.5 s: `GSD: not measured (timeout)`). A scan that
# runs out keeps its offset; the next Stop reads on.
# _warm_gsd(d, transcript, budget) -> undef (no catch-up due), gsd::scan's status ('ok', 'timeout':
# the scan ran out, 'unread') or 'no-time' (due, but the budget is under GSD_WARM_MIN_MS)
sub _warm_gsd {
    my ($d, $tp, $budget) = @_;
    return undef unless defined $tp && !ref $tp && $tp ne '';
    my @s = stat $tp;
    return undef unless @s && -f _;
    my $cache = "$d/$gsd::CACHE";
    # the cache's own fields, without decoding its state: v, dev, ino, offset
    my $raw = -f $cache ? util::read_file($cache, 256 * 1024) // '' : '';
    my %c = map { ($_ => ($raw =~ /"\Q$_\E":(\d+)/)[0]) } qw(dev ino offset);
    ($c{v}) = $raw =~ /"v":(\d+)\}\s*\z/;
    return undef if defined $c{offset} && ($c{v} // -1) == $gsd::CACHE_V && ($c{dev} // -1) == $s[0] && ($c{ino} // -1) == $s[1]
                    && $c{offset} <= $s[7] && $s[7] - $c{offset} < $GSD_WARM_LAG;
    return 'no-time' unless $budget >= $GSD_WARM_MIN_MS;
    util::trace('stop-gsd-warm');
    my (undef, $status) = gsd::scan($tp, cache => $cache, budget_ms => $budget);
    return $status // 'ok';
}

# 0.1.3 hook speed: one `stop_timing` row per Stop (not with `watcher: off`), written last: the
# hook's own duration from the helper's start (ms; the launcher's shell before main.pl is not
# in it), the start itself (start_ms: main.pl's mark to this file's run, the libraries' compile), what
# reconcile, the GSD catch-up and the watcher took and were given, and which phases the Stop
# budget cut (cut). Claude Code's durationMs is not in the plugin's logs; this row is.
sub _stop_row {
    my ($t0, $w0, $window_s) = @_;
    return if _watcher_off();
    my $now = util::clock_ms();
    rc::emit('stop_timing', [ms => $now - $T_START, start_ms => $t0 - $T_START, reconcile_ms => $STOP{reconcile_ms},
                             reconcile_budget_ms => $STOP{reconcile_budget_ms}, gsd => $STOP{gsd} // 'none',
                             gsd_ms => $STOP{gsd_ms}, watch_ms => $now - $w0, watch_window_ms => int($window_s * 1000),
                             cut => $STOP{cut} || []]);
}

sub on_SubagentStop {
    my ($p) = @_;
    my $d = rc::sid_dir() // return ('', {});
    sidecar::write($d, $p, 'SubagentStop');
    return ('', {});
}

# ------------------------------------------------------------------ StopFailure
# watcher = off also stops the stop_failure and permission_denied rows; the value is read as
# _watch_call reads it (trimmed, folded).
sub _watcher_off { my $w = settings::trim(lc(rc::val('watcher') // 'shadow')); return $w eq 'off' ? 1 : 0 }

sub on_StopFailure {
    my ($p) = @_;
    return ('', {}) if _watcher_off();
    my $e = $p->{error};
    my $cls = (defined $e && !ref $e && $e =~ /^[a-z_]{1,40}$/) ? $e : 'other';
    rc::emit('stop_failure', [error_class => $cls], actor => _payload_actor($p));
    return ('', {});
}

# A payload from inside a subagent carries agent_id: the row's actor is then unknown.
sub _payload_actor { my ($p) = @_; return defined $p->{agent_id} ? 'unknown' : 'main' }

# ------------------------------------------------------------------ PermissionDenied
# reason_class and guard_class are fixed classes computed in memory; neither the
# raw reason nor tool_input is ever stored.
our @REASON = (
    ['classifier-unavailable' => qr/classifier.{0,40}(unavailable|error|failed|timed? ?out)|(unavailable|error).{0,20}classifier/i],
    ['classifier-policy'      => qr/classifier|auto[- ]mode|policy/i],
    ['user'                   => qr/\buser\b.{0,20}(denied|rejected|declined)|(rejected|declined) by (the )?user/i],
    ['rule'                   => qr/\brule\b|deny list|denylist|permissions?\.deny|settings/i],
);
our @GUARD_DEFAULT = (
    ['sleep-poll'  => qr/\bsleep\b|\bpoll(ing)?\b|wait loop/i],
    ['secret'      => qr/secret|credential|token|password|\.env\b|api[_ -]?key/i],
    ['routing'     => qr/rout(e|ing)|delegat|model/i],
    ['write-guard' => qr/write|edit|protected|read-only|readonly/i],
    ['scope'       => qr/outside|scope|directory|working dir|path/i],
);

our $GUARD_MAX = 32;
sub _guard_rules {
    my $s = rc::val('deny_class_patterns') // '';
    return @GUARD_DEFAULT if $s eq '';
    my @r;
    my $n = 0;
    for my $pair (split /;/, $s) {
        next unless $pair =~ /\S/;    # positions count the entries, as settings::list does
        $n++;
        # U-06: the limits of the other pattern keys (32 entries, 200 characters, settings::pattern_ok)
        last if $n > $GUARD_MAX;
        # the class, then the rest trimmed: (.+?)\s*$ tried \s*$ at every space of an inner run
        # (150,000 spaces held this 2 s hook past 10 s; U-06)
        next unless $pair =~ /\A\s*(sleep-poll|routing|secret|write-guard|scope|other)\s*=/;
        my ($cls, $src) = ($1, settings::trim(substr($pair, $+[0])));
        next if $src eq '' || index($src, "\n") >= 0;
        next unless settings::pattern_ok($src, 200);
        my $re = eval { local $SIG{__WARN__} = sub { }; qr/$src/i } or next;
        push @r, [$cls => $re, $n];
    }
    return @r ? @r : @GUARD_DEFAULT;
}

# _guard_class(text) -> the first guard class whose pattern matches, else `other`. The user's
# deny_class_patterns (rules with a position) run with the time bound of lib/userre.pm (U-06):
# one that is stopped does not match.
sub _guard_class {
    my ($hay) = @_;
    my @r = _guard_rules();
    if (@r && defined $r[0][2]) {
        my $k = userre::first('deny_class_patterns', [map { { re => $_->[1], at => $_->[2] } } @r], [$hay], 'skip');
        return defined $k ? $r[$k][0] : 'other';
    }
    for my $r (@r) { return $r->[0] if $hay =~ $r->[1] }
    return 'other';
}

# _turn_kind() -> (kind, inject_epoch, heal_epoch): the turn kind from the
# newest rows after the last Stop, the time of the plugin-injected block behind it, and
# the time of a heal action after the last Stop (the watcher's caused_by).
sub _turn_kind {
    my ($tail) = @_;
    my $d = rc::sid_dir() // return ('other', undef, undef);
    my $ls = util::read_file("$d/last-stop");
    my $last = defined $ls ? util::parse_iso(($ls =~ /(\S+)/)[0] // '') : undef;
    $last //= 0;
    my $newest = sub {
        my ($rows, $re) = @_;
        for my $r (reverse @$rows) {
            next unless ($r->{ev} // '') =~ $re;
            my $e = util::parse_iso($r->{ts} // '') // next;
            return $e > $last ? $e : undef;
        }
        return undef;
    };
    # Only the newest row of each kind matters, and PermissionDenied has 2 s: read the
    # stream tails (256 KB) and decode only the rows asked for.
    my $classic = rollup::stream_rows(rc::stream_path('classic'), evs => ['resume_receipt', 'heal', 'copy'], tail => 256 * 1024);
    $LAST_CLASSIC = $classic;
    my $heal = $newest->($classic, qr/^heal$/);
    my $rolls = rollup::stream_rows("$d/compactions.jsonl", tail => 256 * 1024);
    my ($post) = sort { $b <=> $a } grep { $_ > $last }
                 map { util::parse_iso($_->{ts} // '') // 0 } grep { ($_->{actor} // '') eq 'main' } @$rolls;
    return ('post-compaction', $post, $heal) if defined $post;
    my $pend = _pending_post($d, $last, $tail);
    return ('post-compaction', $pend, $heal) if defined $pend;
    my $res = $newest->($classic, qr/^resume_receipt$/);
    return ('resume', $res, $heal) if defined $res;
    my $mod = rollup::stream_rows(rc::stream_path('mod'), evs => ['nudge'], tail => 256 * 1024);
    my $nudge = $newest->($mod, qr/^nudge$/);
    return ('nudge', $nudge, $heal) if defined $nudge;
    return ('other', undef, $heal);
}

# A pending PostCompact record counts as a post-compaction turn when
# no main rollup row exists after the last Stop: its ts is after the last Stop, no copy row names
# it yet, and a main compact_boundary row in the transcript tail lies within [ts - 2 s, ts + 600 s]
# (the reconcile constants). At most the 20 newest records; the inject time is the record's ts.
sub _pending_post {
    my ($d, $last, $tail) = @_;
    return undef unless defined $tail;
    my @rec;
    for my $f (util::list_dir("$d/pending")) {
        next unless $f =~ /\A(?:[0-9a-f]{6}|h[0-9a-f]{5}(?:-\d+)?)\.post\.json\z/;
        my $raw = util::read_file("$d/pending/$f") // next;
        my $j = eval { jsonc::decode($raw) };
        next unless ref $j eq 'HASH';
        my $e = util::parse_iso($j->{ts} // '') // next;
        push @rec, { %$j, e => $e } if $e > $last;
    }
    return undef unless @rec;
    @rec = (sort { $b->{e} <=> $a->{e} } @rec)[0 .. ($#rec > 19 ? 19 : $#rec)];
    my %copied;
    for my $r (@{ $LAST_CLASSIC || [] }) {
        next unless ($r->{ev} // '') eq 'copy' && ($r->{result} // '') !~ /^failed/;
        $copied{"i:$r->{id6}"} = 1 if defined $r->{id6};
        $copied{"n:$r->{nonce}"} = 1 if defined $r->{nonce};
    }
    my @bounds;
    for my $line (split /\n/, $tail) {
        next unless index($line, q{compact_boundary}) >= 0 && $line !~ m{"isSidechain"\s*:\s*true};
        my $bd = transcript::boundary($line) or next;
        push @bounds, $bd->{epoch};
    }
    for my $r (@rec) {
        next if $copied{"i:$r->{id6}"} || (defined $r->{nonce} && $copied{"n:$r->{nonce}"});
        return $r->{e} if grep { $_ >= $r->{e} - $reconcile::TOL_S && $_ <= $r->{e} + $reconcile::MAIN_WINDOW_S } @bounds;
    }
    return undef;
}

# The transcript's last 512 KB (one read for _turn_kind and _calls_since), or undef.
sub _tail512 {
    my ($path) = @_;
    return undef unless defined $path && !ref $path && $path ne '' && -f $path;
    return util::read_tail($path, 512 * 1024);
}

# Main-thread tool calls in the transcript's last 512 KB stamped after `since`, or undef
# when the transcript cannot be read.
sub _calls_since {
    my ($tail, $since) = @_;
    return undef unless defined $tail;
    my $n = 0;
    for my $line (split /\n/, $tail) {
        next unless index($line, '"tool_use"') >= 0;
        my $j = eval { jsonc::decode($line) };
        next unless ref $j eq 'HASH' && ($j->{type} // '') eq 'assistant' && !$j->{isSidechain};
        my $e = util::parse_iso($j->{timestamp} // '') // next;
        next unless $e > $since;
        my $c = ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
        $n += grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'tool_use' } @$c if ref $c eq 'ARRAY';
    }
    return $n;
}

# The watcher's caused_by: `plugin` when the denied call is within the first 10 calls after a
# plugin-injected block or a heal action, else `session`. Without a readable transcript
# the injection alone decides (the earlier rule).
our $CAUSED_BY_CALLS = 10;
sub _caused_by {
    my ($inject, $heal, $tail) = @_;
    my @at = grep { defined } ($inject, $heal);
    return 'session' unless @at;
    my ($since) = sort { $b <=> $a } @at;
    my $n = _calls_since($tail, $since);
    return 'plugin' unless defined $n;
    return $n <= $CAUSED_BY_CALLS ? 'plugin' : 'session';
}

sub on_PermissionDenied {
    my ($p) = @_;
    return ('', {}) if _watcher_off();
    my $tool = (defined $p->{tool_name} && !ref $p->{tool_name} && $p->{tool_name} =~ /^[A-Za-z0-9_.:-]{1,80}$/) ? $p->{tool_name} : 'other';
    my $reason = defined $p->{reason} && !ref $p->{reason} ? $p->{reason} : '';
    my $rc = 'other';
    for my $r (@REASON) { if ($reason =~ $r->[1]) { $rc = $r->[0]; last } }
    my $hay = $reason . "\n" . (ref $p->{tool_input} ? jsonc::encode($p->{tool_input}) : ($p->{tool_input} // ''));
    my $gc = _guard_class($hay);
    my $tail = _tail512($p->{transcript_path});
    my ($tk, $inject, $heal) = _turn_kind($tail);
    my $by = defined $p->{agent_id} ? 'session' : _caused_by($inject, $heal, $tail);
    rc::emit('permission_denied', [tool_name => $tool, reason_class => $rc, guard_class => $gc, turn_kind => $tk,
                                   caused_by => $by], actor => _payload_actor($p));
    return ('', {});
}

exit(cmd_hook::run(@ARGV));
