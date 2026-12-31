package watch::export_schema;
# lib/watch/export_schema.pm: the allowlist export schema of `report` and `watch report
# --export`.
#
# One class per field, per `ev`. Anything not listed is dropped and counted: a field missing
# here is dropped (manifest `dropped{"ev.field"}`), and an `ev` missing here drops the whole
# row (`dropped{"ev"}`). No value passes as free text. Classes:
#   num, int, bool      numbers and booleans as they are (anything else: dropped)
#   nonce, id6, hex8, hex12, stamp, ts, version   checked against their pattern (else dropped)
#   model               a model id as Claude Code names it (a public product id), else dropped
#   hash                HMAC-SHA256 under the local salt, first 12 hex (sid, agent, task, ht, ...)
#   actor               main/unknown/sub/sub-unknown/unattributed kept, any other value hashed
#   slot                a path becomes main, subagents or unattributed (else other)
#   [enum => @values]   the value if listed, else `other`
#   [pre => [@values], [@prefixes]]   a listed value, or `<prefix>:<class word>` (word kept when
#                       it is a short lowercase class word, else `<prefix>:other`), else `other`
#   word                a short lowercase class word made by code ([a-z][a-z0-9_-]{0,31}), else other
#   tool                a tool name: a Claude Code built-in name (@BUILTIN_TOOLS) as it is, any
#                       `mcp__<server>__<tool>` name (and the sweep's own `mcp`) as `mcp`, else
#                       `other`; an MCP server name is the user's own word and never exported
#   rule                an alert rule id (A-NN), else dropped
#   window              a usage window as `kind:percent` (`seven_day:94`, `arm:95`), else dropped
#   wsrc                a usage window's source as `kind:source` (`five_hour:peer`), else dropped
#   [list => CLASS]     an array; each item through CLASS (items that fail are dropped)
#   [counts => CLASS]   an object {key: number}; keys through CLASS (word by default), values num
#   [obj => {...}]      a nested object with its own field classes
#   heading             a spec section heading (its literal, or the slug a section_chars row
#                       holds) becomes its fixed section id from the spec's `section_ids`
#                       (`main:<role>`/`sub:<role>`, spec_version 2), else
#                       `other`; `preamble` and `other` stay as they are
#   [or => CLASS, @words]  one of the listed words as it is, else the value through CLASS
#                       (idle: a bool or `unknown`; min_window: a number or `never`)
#   drop                never exported (listed so the gate knows it was looked at)
use strict;
use warnings;
use utf8;

our $VERSION = 1;

my @VERDICT = qw(ok ok-trailer ok-unclosed native unshaped truncated stale scope-leak none);
my @TRIGGER = qw(auto manual plugin precompute unknown);
my @CHANNEL = qw(mod-hook mod-self classic none sessionstart prompt.context prompt.submit);
my @SEAT = qw(mod-hook mod-self classic-only none);
my @WRITER = qw(mod classic helper watch);
my @BAND = qw(near spent imminent);
my @HT_REASON = qw(halt cap precompact idle last-cycle nonok thrash manual);
my @HT_END = qw(published none race aborted);
my @SKIP_WHY = qw(user-turn headroom compacted asks-user cap no-asset open-failed submit-failed again
                  triggers-off small-window session-changed busy aborted small ttl-5m near-limit episode published
                  cooldown disabled halted precompute in-flight native-on native-unknown
                  native-fired agents-running
                  lapsed present newer-turn due-missing prefix-changed adopted-cold input-ended compact-off
                  compaction-off error keep-warm fork-miss idle-continue other-place);
my @IDLE_SRC = qw(mod notice return both none);
# 0.1.7 (hooks/lib/limits.ts): the usage-limit rule a near-limit row or a band compaction went by;
# 0.1.8: why a reading at the limit did not stop an action (split, no-fresh)
my @LIMIT_RULE = qw(band 90 spend-90 other-90 cap no-job stale no-delta delta arm-90 option-skip option-skip-spend split no-fresh);
# 0.1.8: a decision's readings: each window's source and age, the fresh readings per kind, the anomalies
my %USAGE = (usage_src => [list => 'wsrc'], usage_age_s => [counts => 'word'], usage_n => [counts => 'word'], usage_anomaly => [list => 'wsrc']);
# core writes idle as a JSON bool once reconcile settled it (compaction_boundary, rollup), and
# `unknown` before
my $IDLE = [or => 'bool', 'unknown'];
my @ACUITY = qw(stable watch unstable -);
# 0.1.11: the cache miss reasons Claude Code writes on a response (`message.diagnostics.cache_miss_reason.type`),
# `none` (diagnostics null: no reason given) and `not-reported` (no diagnostics on the line)
our @MISS_REASON = qw(none not-reported model_changed system_changed tools_changed messages_changed
                      previous_message_not_found unavailable);
# Claude Code's own tool names (fixed by Claude Code, the same for every install): the only tool
# names the `tool` class keeps. A name not listed here becomes `other`.
our @BUILTIN_TOOLS = qw(Agent AskUserQuestion Bash BashOutput CronCreate CronDelete CronList Edit EnterPlanMode
                        ExitPlanMode Glob Grep KillBash KillShell LS ListMcpResourcesTool LSP Monitor MultiEdit
                        NotebookEdit NotebookRead Read ReadMcpResourceTool SendMessage Skill SlashCommand Task
                        TaskCreate TaskGet TaskList TaskOutput TaskStop TaskUpdate TodoRead TodoWrite ToolSearch
                        WebFetch WebSearch Workflow Write);
my %BUILTIN_TOOL = map { $_ => 1 } @BUILTIN_TOOLS;
sub builtin_tool { my ($v) = @_; return defined $v && !ref $v && $BUILTIN_TOOL{$v} ? 1 : 0 }
my @SEVERITY = qw(critical warn info);
# restart on update: a gate's or a failure's reason, a class word or `launcher-invalid:<word>`
my @RESTART_WHY = qw(off headless no-launcher job-unknown note-pattern bypass-not-available launch-file launcher-cap
                     bypass-left attached unsupported-os no-drift version-unknown on-hold busy aborted asks-user halted
                     agents background-work crons draft present remote session-rules session-dirs worktree mode-unknown
                     block-not-saved transcript tried cap cooldown fg-not-shipped no-watch helper-failed
                     arm-failed exit-not-run exit-refused respawn-refused respawn-failed not-respawned
                     same-version not-confirmed launcher-refused bg-not-shipped restriction-lost
                     keepset-unverified);
my $RESTART_WHY = [pre => [@RESTART_WHY], [qw(launcher-invalid)]];
# What the launcher check found about the launcher on a shadow row of the terminal route (`ok` or its why)
my $RESTART_LAUNCHER = [pre => [qw(ok no-launcher)], [qw(launcher-invalid)]];

my %ENVELOPE = (
    v => 'int', ts => 'ts', ev => 'word', sid => 'hash', actor => 'actor', writer => [enum => @WRITER],
    pid => 'drop', plugin_version => 'version', cc_version => 'version', turn_seq => 'int',
    finished_by => 'hash', cc_version_src => [enum => qw(mod exec transcript mirror)],
);
sub envelope { return \%ENVELOPE }

our %SCHEMA = (
    # --- the rollup row and its boundary join ---
    compaction => {
        session_id => 'hash', compaction_seq => 'int', nonce => 'nonce', id6 => 'id6', join => 'word',
        trigger => [enum => @TRIGGER], midturn => 'bool', idle => $IDLE,
        idle_source => [enum => @IDLE_SRC], idle_gap_s => 'num', channel => [enum => @CHANNEL],
        seat_state => [enum => @SEAT], verdict => [enum => @VERDICT], verdict_source => [enum => qw(postcompact after-step)],
        marker_line => 'int', sentinel_from_end => 'int', sentinel_place => [enum => qw(inside after-close)],
        fabricated_check_tokens => 'int', instructions_bytes => 'int', summary_chars => 'int', shape_class => 'word',
        pre_tokens => 'num', post_tokens => 'num', duration_ms => 'num', precomputed => 'bool',
        copy => [pre => [qw(saved exists late unattributed)], [qw(failed)]], copy_path => 'slot',
        resume => [pre => [qw(undelivered none-subagent none-empty pending)], [qw(delivered dropped)]],
        checkpoint_ms => [counts => 'word'], evidence => [counts => 'word'], nudged => 'bool', continued => 'bool',
        halt => 'word', handoff_turn => [pre => [qw(none published race aborted)], [qw(failed skipped)]],
        handoff_ht => 'hash', handoff_tokens => 'num', handoff_calls => 'int', handoff_result_chars => 'int',
        handoff_ms => 'num', handoff_headroom => 'num', acuity => [enum => @ACUITY], acuity_floor => [enum => @ACUITY],
        proof => [enum => qw(P1 P3 none)], proof_lag_ms => 'num', settle_waited_ms => 'num',
    },
    compaction_boundary => {
        nonce => 'nonce', id6 => 'id6', boundary_uuid => 'hash', pre_tokens => 'num', post_tokens => 'num',
        duration_ms => 'num', precomputed => 'bool', idle => $IDLE, idle_source => [enum => @IDLE_SRC], idle_gap_s => 'num',
    },
    # --- denied calls and their caused_by ---
    dispatch => {
        nonce => 'nonce', trigger => [enum => @TRIGGER], agent_id => 'hash', compaction_seq => 'int',
        channel => [enum => @CHANNEL], instructions_bytes => 'int', block_bytes => 'int', measured => 'bool',
        instr_version => 'word', tokens_before => 'num', checkpoint_ms => [counts => 'word'], full_checkpoint => 'bool',
        timeouts => [list => 'word'], evidence => [counts => 'word'], approvals_checked => [list => 'word'],
        fallback => 'bool', error_class => 'word', idle => 'bool', idle_gap_s => 'num', midturn => 'bool',
        model => 'model',
    },
    precompact => {
        trigger => [enum => qw(auto manual)], ci_bytes => 'int', ci_has_nonce => 'bool', ci_nonce => 'nonce',
        ci_foreign_header => 'bool', keyset_hash => 'hex8', rec_nonce => 'nonce',
    },
    # 0.1.7: a plugin compaction's plan-window shares before and after it, by window kind
    compacted => {
        nonce => 'nonce', skip => 'word', tokens_before => 'num', tokens_after => 'num', usage_present => 'bool',
        ms => 'num', t0 => 'num', ht => 'hash', handoff_ht => 'hash',
        pct_before => [counts => 'word'], pct_after => [counts => 'word'],
        # 0.1.8: the source of those readings and their ages in seconds, by kind
        usage_src => [list => 'wsrc'], usage_age_s_before => [counts => 'word'], usage_age_s_after => [counts => 'word'],
    },
    postcompact => {
        trigger => [enum => qw(auto manual)], nonce_found => 'nonce', rec_nonce => 'nonce', scope_found => [enum => qw(main sub manual)],
        verdict => [enum => @VERDICT], marker_line => 'int', sentinel_from_end => 'int', summary_chars => 'int',
        size_band => 'word', form => [enum => qw(main sub)], main_headings => 'int',
        section_chars => [counts => 'heading'], elements => [counts => 'word'], fabricated_check_tokens => 'int', untimed_check_marks => 'int',
        measured => 'bool', measured_stamp => 'stamp',
        ledger => [obj => { lost_U => 'int', lost_D => 'int', lost_X => 'int', folded => 'int', ledger_chars => 'int',
                            overlap_pct => 'num', ledger_src => [enum => qw(copy transcript none)],
                            renumbered => q(int), carried => q(int) }],
        clutter => [counts => 'word'], tmp_paths => 'int', arm_fp => 'hash', arm_new => 'bool',
        secret_hits => [list => 'word'], keyset_hash => 'hex8', mod_alive_this_turn => 'bool',
    },
    copy => { nonce => 'nonce', id6 => 'id6', result => [pre => [qw(saved exists late unattributed mismatch)], [qw(failed)]],
              slot => [enum => qw(main subagents unattributed)], rel_path => 'slot',
              # 0.1.5: counts of the ledger lines carried from the previous copy, changed or reused
              ledger => [obj => { carried => 'int', changed => 'int', reused => 'int' }],
              # 0.1.13: a mismatch that is only Claude Code's trailer after the sentinel
              trailer => 'bool',
              # the saved file is a pointer: it holds no summary text
              pointer => 'bool' },
    copy_attributed => { id6 => 'id6', nonce => 'nonce', from_rel => 'slot', rel_path => 'slot', actor => 'actor',
                         proof => [enum => qw(a b c slot)], seq => 'int', pre_tokens => 'num', post_tokens => 'num' },
    copy_attribution_ambiguous => { id6 => 'id6', candidates => 'int' },
    copy_attribution_failed => { id6 => 'id6', why => 'word' },
    stash_dropped => { id6 => 'id6', nonce => 'nonce', why => [enum => qw(redundant pointer)], copy_rel => 'slot' },
    stash_kept => { id6 => 'id6', nonce => 'nonce', why => [enum => qw(mismatch after-close)], redacted_n => 'int' },
    orphan_finished => { saved => 'int', kept => 'int', left => 'int' },
    # 0.1.20 (design §6.1): the measured lines the fit step cut
    resume_inject => { nonce => 'nonce', channel => [enum => @CHANNEL], bytes => 'int', nonok_note => 'bool', cut => 'int' },
    nudge => { tokens => 'num', turn_seq => 'int', askq_open => 'bool', halt => 'bool', active => 'bool', last_cycle => 'bool' },
    continue => { result => [pre => [qw(submitted)], [qw(skipped halt)]], continues_last_hour => 'int', halt => 'word',
                  skipped => 'word', after => [enum => qw(restart planned pause handoff native)], op => 'word' },
    # headless loads: the rejection's class; Claude Code's own error text stays local
    compact_rejected => { nonce => 'nonce', attempt => 'int', error_class => [enum => qw(headless turn-running other)], error => 'drop' },
    # a headless load (`claude -p`, the Agent SDK, an app or editor built on it): no nudge in it;
    # one row per session id (`same-load`: a new id in it, as after a /clear), and one more when
    # its `/compact` path goes off (`command-failed`); `compact`: how the plugin compacts there
    headless => { via => [enum => qw(session-start compact-rejected same-load command-failed)], compact => [enum => qw(command none)] },
    # a headless load's plugin compaction run as `/compact`: how it went and, for a failure, its
    # class; Claude Code's own text stays local
    compact_command => { nonce => 'nonce', result => [enum => qw(compacted skipped unclaimed failed rejected)],
                         error_class => [enum => qw(no-command input-ended in-hook not-enough other)], error => 'drop' },
    session => { phase => [enum => qw(start end)], source => [enum => qw(startup resume clear compact)], reason => 'word',
                 mod_loaded => 'bool', previous_session_id => 'hash', lineage_reason => 'word', pid_lstart => 'drop',
                 scratchpad => [enum => qw(present absent)], under_temp_root => 'bool' },
    sweep => {
        file => 'hash', from_off => 'int', to_off => 'int', partial => 'bool', bad_lines => 'int', oversize_lines => 'int',
        restarted => 'bool',
        boundaries => [list => [obj => { line => 'int', uuid => 'hash', ts => 'ts', trigger => [enum => @TRIGGER],
            pre => 'num', post => 'num', duration_ms => 'num', precomputed => 'bool', dropped => 'num',
            preserved_segment => 'bool', summary_line => 'int', summary_flags => [counts => 'word'], version => 'version',
            sid_canary => 'bool', attributed => 'actor', band_position => 'word', bypass_suspected => 'bool',
            mod_off => 'bool', nonce => 'nonce', join => 'word', verdict => [enum => @VERDICT], seq => 'int',
            boundary_trigger => [enum => @TRIGGER], trigger_src => [enum => qw(dispatch boundary postcompact)],
            trigger_detail => 'word', nonce_match => 'bool', channel => [enum => @CHANNEL], copy => 'word',
            postcompact => 'bool', warm_gap_s => 'num', turns_since_prev => 'int', refill_per_turn => 'num',
            rapid_refill_run => 'int', nudge_driven => 'bool', idle => $IDLE,
            idle_source => [enum => @IDLE_SRC],
            # 0.1.4: the native idle notice after the boundary (lib/watch/sweep.pm idle_notice)
            idle_notice => [enum => qw(notice return)] }]],
        part => 'int',
        turns =>[obj => { tool_batches => 'int', tool_calls => 'int', classes => [counts => 'tool'],
            errors => [counts => 'word'], askq => [counts => 'word'], prompts => 'int', continues => 'int',
            plugin_origin_rows => 'int', handoff_turns => 'int' }],
        handoff_turn => [list => [obj => { ht => 'hash', line => 'int' }]],
    },
    stop_failure => { error_class => 'word' },
    permission_denied => { tool_name => 'tool', reason_class => 'word', guard_class => 'word',
                           turn_kind => [enum => qw(post-compaction resume nudge other)], caused_by => [enum => qw(plugin session)] },
    handoff_publish => { result => [pre => [qw(wrote)], [qw(REFUSED)]], bytes => 'int', lint_rules => [list => 'word'], size_band => 'word',
                         # 0.1.5: counts of the ledger lines carried, changed and reused (stable ledger)
                         ledger => [obj => { carried => 'int', changed => 'int', reused => 'int', in_copy => 'int', withheld => 'int' }], ledger_full => 'bool',
                         kind => 'word', writer => 'word', ht => 'hash',
                         attempt => 'int', template_rev => 'hex8', acuity => [enum => @ACUITY], acuity_floor => [enum => @ACUITY],
                         # counts and outward class ids of the checked approvals, never a quote
                         approvals => [obj => { lines => 'int', checked => 'int', unchecked => 'int', hashed => 'int', context => 'int' }], approval_classes => [list => 'word'],
                         # 0.1.3: how many approval lines publish moved to Open questions (a count)
                         approvals_moved => 'int',
                         # 0.1.5: how many mechanical lints publish fixed itself (a count)
                         lint_fixed => 'int' },
    config_note => { key => 'word', note => 'word' },
    handoff_turn_open => { ht => 'hash', reason => [enum => @HT_REASON], max_calls => 'int', max_tokens => 'num' },
    # The idle timer's kind, and how late a late fire was;
    # 0.1.6: a near-limit skip's usage windows (none on older rows); 0.1.7: its rule and the
    # plan words Claude Code's environment had; 0.1.8: each window's source and age
    handoff_skipped => { why => [enum => @SKIP_WHY], reason => [enum => qw(idle precompact)], ht => 'hash',
                         kind => [enum => qw(turn check compact)], late_s => 'num', windows => [list => 'window'],
                         rule => [enum => @LIMIT_RULE], plan => 'word', tier => 'word',
                         %USAGE },
    # The pair at each change in a load:
    # `check` (native on or unreadable: the 55.5-min outcome check) and the served mode Claude Code
    # cached (2b, a hint only, never used to decide)
    # Native vetoed / compaction-off (`off` in older rows), the
    # plugin's own idle compaction (`check`: at the 55.5-min check; `agents`:
    # while agents run), Claude Code's idle minimum and the test seam's cache length
    idle_mode => { native => [enum => qw(on off unknown vetoed compaction-off)], plugin_turn => [enum => qw(on check off)], served_hint => 'word',
                   plugin_compact => [enum => qw(on agents check failed queued off)], compact_min => 'num', cache_s => 'num' },
    # A break of 55.5 min or more at 200K and more with no compaction since the
    # turn end, while the setting allowed native idle compaction (native stayed silent)
    idle_silent => { gap_s => 'num', tokens => 'num', agents => 'int', served_hint => 'word' },
    # At that check, with agents running, the plugin
    # compacts the session itself (its dispatch, compacted or compact_rejected rows follow)
    idle_compact => { gap_s => 'num', tokens => 'num', agents => 'int', at => [enum => qw(check timer)], late_s => 'num', adopted => 'bool',
                      rule => [enum => @LIMIT_RULE], plan => 'word', tier => 'word',
                      windows => [list => 'window'], %USAGE },
    # The plugin's idle compaction failed twice in a row and is off
    # for the load (`queued`: waiting for the next idle gap).
    idle_compact_off => { why => [enum => qw(failed queued)], fails => 'int' },
    # keep-warm: an idle gap with this session's own background jobs open warms
    # its one-hour cache with fork pings (counts and classes only: the cache tokens each ping read
    # and wrote, its result, an HTTP status), then stops for one reason, handing the idle timer's
    # record back to the idle path or not; or a gap refuses before warming (one stop row with no start
    # row before it, pings 0; 0.1.11: for every reason, with `refused` true, and `handover` true only
    # in the limit band with a job open, when the idle record that fires next goes back). 0.1.11: a
    # ping going out (keep_warm_send, before its result row); a warm fork that took over about
    # 2 minutes or came back past the 58-minute bound is the result `late` (a fork-miss or a failure
    # keeps its own class)
    # 0.1.14: the first ping's due after the gap began (first_due_s) and why (`native-window`: Claude
    # Code's own idle compaction may take the gap at 54 min, so 55:15; `default`: 50 min), also on a refused stop row
    keep_warm_start => { jobs => 'int', gap_s => 'num', hours => 'num', windows => 'int', ping_s => 'int',
                         first_due_s => 'int', first_why => [enum => qw(default native-window)] },
    keep_warm_send => { n => 'int', gap_s => 'num', since_s => 'num' },
    keep_warm_ping => { n => 'int', result => [enum => qw(warm fork-miss nothing-to-fork api-error aborted error late)], cache_read => 'num',
                        cache_creation => 'num', since_s => 'num', gap_s => 'num', ms => 'num', status => 'int',
                        # 0.1.8: a reading at the limit that did not stop the ping
                        rule => [enum => @LIMIT_RULE], plan => 'word', tier => 'word', windows => [list => 'window'], %USAGE },
    # 0.1.8: the next ping waits for a usage window's reset: when it is due (next_s from the row)
    keep_warm_wait => { n => 'int', gap_s => 'num', next_s => 'num', windows => [list => 'window'], rule => [enum => @LIMIT_RULE],
                        plan => 'word', tier => 'word', %USAGE },
    keep_warm_stop => { why => [enum => qw(turn session-end session-changed compacted missed fork-miss no-jobs ttl-5m prefix-changed
                                             near-limit cutoff off other-place error held-elsewhere reload nothing-to-fork deadline
                                             no-idle-path)],
                        pings => 'int', gap_s => 'num', handover => 'bool', refused => 'bool', windows => [list => 'window'],
                        rule => [enum => @LIMIT_RULE], plan => 'word', tier => 'word',
                        first_due_s => 'int', first_why => [enum => qw(default native-window)],
                        %USAGE },
    # 0.1.11: the first main response after a pause of 5 minutes or more (the sweep, from the
    # transcript's usage and Claude Code's `message.diagnostics`): the pause, the response's time,
    # its cache tokens, `hit`/`miss`/`none` by the read share of the cached prefix, and Claude
    # Code's cache miss reason (`none`: none reported; `not-reported`: no diagnostics on the line)
    cache_after_gap => { resp_ts => 'ts', gap_s => 'num', result => [enum => qw(hit miss none)], cache_read => 'num',
                         cache_creation => 'num', input => 'num', miss_reason => [enum => @MISS_REASON], missed_tokens => 'num' },
    # away digest phase 1: the work lane code read
    # after an idle compaction (the summary's Status word, the state, how, the units running: agents
    # and the measure's running background tasks, at which step), and the digest turn submitted
    # right after one with nothing running, or why not
    lane_outcome => { nonce => 'nonce', status => [enum => qw(working finished hard-blocked soft-blocked active blocked waiting-owner waiting-job done none other)],
                      lane => [enum => qw(working finished hard-blocked soft-blocked)], source => [enum => qw(status recheck)],
                      agents => 'int', at => [enum => qw(build delivery recheck submit)] },
    digest_submit => { nonce => 'nonce', lane => [enum => qw(finished hard-blocked soft-blocked unknown)],
                       result => [enum => qw(submitted skipped:return skipped:off skipped:running skipped:taken skipped:session-changed skipped:busy
                                            skipped:halt skipped:headless skipped:disabled skipped:cap skipped:claimed skipped:submit-failed)] },
    handoff_turn_start => { ht => 'hash', reason => [enum => @HT_REASON], turn_id => 'hash', t0 => 'num', gap_s => 'num',
                            max_calls => 'int', max_tokens => 'num', model => 'model',
                            # 0.1.8: an idle turn a reading at the limit did not stop
                            rule => [enum => @LIMIT_RULE], plan => 'word', tier => 'word', windows => [list => 'window'], %USAGE },
    handoff_turn_end => {
        handoff_turn => [pre => [@HT_END], [qw(failed)]], handoff_ht => 'hash', handoff_tokens => 'num',
        handoff_calls => 'int', handoff_result_chars => 'int', handoff_ms => 'num', handoff_headroom => 'num',
        reason => [enum => @HT_REASON], turn_id => 'hash', interjected => 'bool', compaction => 'bool',
        cache_read_share => 'num', result => 'word', calls => 'int', tokens => 'num', ms => 'num',
    },
    handoff_limit => { ht => 'hash', band => [enum => @BAND], calls => 'int', tokens => 'num' },
    handoff_race => { trigger => [enum => qw(auto)], draft => 'bool', published => 'bool', ht => 'hash' },
    handoff_user_interjected => { ht => 'hash' },
    # The turn of a handoff-turn prompt a user turn
    # cancelled, aborted at its start (or the abort failed and it ran with no nudge; why
    # `rejected`, or `other-text` when the turn may carry another prompt too)
    handoff_orphan_aborted => { turn_id => 'hash', ht => 'hash' },
    handoff_orphan_abort_failed => { turn_id => 'hash', ht => 'hash', why => [enum => qw(rejected other-text)] },
    handoff_mode => { mode => [enum => qw(private repo)], reason => 'word', declared => 'bool', accepted => 'bool' },
    idle_mismatch => { nonce => 'nonce' },
    # The summarizer request's cache read, and a cold one (A-28).
    # The prefix read (cache reads over reads and writes) and the input
    # outside the cache (uncovered) replace the read share of all input; older rows keep read_share.
    compaction_cache => { nonce => 'nonce', prefix_read => 'num', uncovered => 'num', read_share => 'num' },
    compaction_cold => { nonce => 'nonce', prefix_read => 'num', read_share => 'num' },
    # a native idle compaction no plugin dispatch shaped (A-29)
    idle_unshaped => { boundary_uuid => 'hash' },
    resume_remeasured => { nonce => 'nonce', age_s => 'num', ms => 'num' },
    # The idle block (in place of an [idle-return] line) went again to a
    # person's return after a background result's turn took it; re-measured or not
    idle_return => { nonce => 'nonce', age_s => 'num', remeasured => 'bool' },
    # a resume block over its soft 6,500 chars
    resume_block_over_soft => { nonce => 'nonce', chars => 'int' },
    resume_remeasure_failed => { nonce => 'nonce', age_s => 'num' },
    submit_dropped => { why => [enum => qw(session-changed)], site => [enum => qw(continue handoff-turn)] },
    queue_contract => { why => [enum => qw(untagged schema not-json exit timeout)] },
    handoff_export => { result => 'word', reason => 'word', bytes => 'int', rules => [list => 'word'] },
    relaunch_unmatched => { task_id => 'hash', origin_sid => 'hash', sha8 => 'drop' },
    jobs_caller_refused => { reason => 'word' },
    # one `risk` call; the class ids only, never the command
    risk => { source => [enum => qw(own foreign)], result => [enum => qw(none ask)], classes => [list => 'word'] },
    queue_add => { result => 'word', exit => 'int', ms => 'num' },
    resume_receipt => { relation => 'word', tier => 'word', calls => 'int', drift => [list => 'word'],
                        bg => [counts => 'word'], questions => 'int', adopt => 'word', cmds_asked => 'int',
                        # handoff commands run unasked; scoped approvals carried / used / asked
                        cmds_run => 'int', approvals_carried => 'int', approvals_used => 'int', approvals_asked => 'int' },
    heal => { origin_sid => 'hash', item => 'hash', result => [pre => [qw(ok)], [qw(ok REFUSED)]], bumped => 'bool', count => 'int',
              verdict => 'word', confidence => 'word', effects => 'word', signals => [counts => 'word'],
              mode => 'word', new_task_id => 'hash', prod_class => 'word',
              # a recorded job, or an own handoff's recipe
              run_source => [enum => qw(recorded handoff)] },
    alert => { alert_id => 'word', rule => 'rule', severity => [enum => @SEVERITY],
               key => [obj => { session_id => 'hash', actor => 'actor', compaction_seq => 'int', nonce => 'nonce' }],
               evidence => [obj => {
                   line => 'int', count => 'int', calls => 'int', class => 'word', call_no => 'int', after => 'word',
                   args_present => 'bool', failed => 'word', verdict => [enum => @VERDICT], channel => [enum => @CHANNEL],
                   join => 'word', copy => 'word', scope_found => [enum => qw(main sub manual)], file => 'hash',
                   fabricated_check_tokens => 'int', measured => 'bool', band_position => 'word', tokens_before => 'num',
                   target => 'num', soft_max => 'num', native_trigger => 'num', source => 'word', warm_gap_s => 'num',
                   rapid_refill_run => 'int', turns_since_prev => 'int', bypass_suspected => 'bool', main => 'bool',
                   mod_off => 'bool', trigger_unknown => 'bool', arm_fp => 'hash', continue_after_halt_cond => 'bool',
                   cap => 'int', continues_last_hour => 'int', continue_without_nudge => 'bool', op_sent_twice => 'bool', result => 'word',
                   relation => 'word', native_thrash => 'bool', mod_thrash => 'bool', batches => 'int',
                   lost_U => 'int', lost_D => 'int', lost_X => 'int', rules => [list => 'word'], hard => 'bool',
                   chars => 'int', growth => 'num', mb => 'num', kind => 'word', read_share => 'num', prefix_read => 'num',
                   # 0.1.4: A-09 (renumbered and carried ledger ids), A-24 (the watch folder past the walk's entry cap)
                   renumbered => q(int), carried => q(int), watch_dir => q(bool), mb_at_least => q(num), entries_over => q(int),
                   # 0.1.20: A-31 (where the retired value was stated)
                   carrier => q(word) }],
    },
    # 0.1.3: an alert closed by a later row; the reason is a fixed text (lib/watch/supersede.pm, and
    # an A-01 whose copy was saved late, lib/watch/rules.pm; 0.1.4: an A-24 watch-size alert whose
    # folder is back under quota)
    alert_closed => { alert_id => q(word), rule => q(rule), reason => [enum => q(superseded: rule changed in 0.1.3), q(superseded: rule changed in 0.1.4),
                                                                      q(resolved: copy saved), q(resolved: below quota)] },
    watch_error => { stage => 'word', error_class => 'word' },
    # 0.1.20 rulings pages (cmd/hook.pl, lib/rulingspages.pm): counts, sizes and the content hash, never text
    rulings_pages => { source => [enum => qw(startup resume clear compact fork)], gen => 'hex8', pages => 'int', ss => 'int', chars => 'int',
                       full => 'int', quoted => 'int', counted => 'int', retired => 'int', pairs => 'int', asks => 'int',
                       others => 'int', index => [enum => qw(cached built)], ms => 'int' },
    pages_delivered => { gen => 'hex8', source => [enum => qw(startup resume clear compact fork)], pages => 'int', ss => 'int', found => 'int',
                         missed => 'int', carried => 'int', undelivered => 'int', over => 'int', delivered => 'bool' },
    rulings_page_carried => { gen => 'hex8', page => 'int', pages => 'int', tries => 'int', same => 'bool' },
    # verdict 2 rule 9: SessionStart rendered before PostCompact and this summary changed the rows: the
    # next prompt carries a fresh render
    rulings_pages_refresh => { gen => 'hex8', pages => 'int', was => 'int' },
    # verdict 3 DC3-08: a subagent's compaction told apart by its transcript (no agent_id): nothing printed or written
    rulings_subagent => { hook => [enum => qw(PreCompact PostCompact SessionStart)], how => [enum => qw(path sidechain)] },
    # verdict 2 rule 10: a page carried twice and still not found, logged once, never carried again
    rulings_page_undelivered => { gen => 'hex8', page => 'int', pages => 'int', tries => 'int' },
    # 0.1.20 rulings health (lib/rulingshealth.pm, cmd/hook.pl, skills/publish.pm): ids hashed, counts and places, never text
    health_compaction => { gen => 'hex8', in_force => 'int', owner => 'int', full => 'int', reworded => 'int', other_item => 'int', range => 'int',
                           pointer => 'int', id_only => 'int', absent => 'int', at_risk => 'int', at_risk_full => 'int', retired => 'int',
                           stale => 'int', stale_places => [counts => 'word'], ranges => 'int', reused => [counts => 'word'], scratch => 'int',
                           step1 => [enum => qw(none no-next same differs)], opening => 'int', opening_over => 'bool', chars => 'int',
                           over_ask => 'bool', page_text => 'int', ledger_rows => 'int', dead_rows => 'int', unfiled => 'int',
                           checked => 'int', owner_quotes => 'int', dialog => 'int', fragment => 'int', relayed => 'int',
                           not_found => 'int', ms => 'int' },
    summary_check_shown => { gen => 'hex8', chars => 'int', in_force => 'int', full => 'int', reworded => 'int', ranged => 'int',
                             at_risk => 'int', stale => 'int' },
    retired_value_stated => { id => 'hash', carrier => [enum => qw(text tool)], tool => 'tool' },
    ruling_id_only => { id => 'hash', gen => 'hex8' },
    health_stop => { assistant => 'int', calls => 'int', outward => 'int', rulings_reads => 'int', handoff_reads => 'int',
                     said_text => 'int', said_tool => 'int', over => 'int', reads_cut => 'int', calls_before => 'int', ids_no_words => 'int',
                     a30 => 'int', away => 'bool', bytes => 'int', ms => 'int' },
    notice_again => { shown => 'int' },
    health_publish => { bytes => 'int', read_cut => 'bool', rows => 'int', undated => 'int', short_no_q => 'int', superseded_no_old => 'int',
                        checked => 'int', owner => 'int',
                        unchecked => 'int', relayed => 'int', not_found => 'int', fragment => 'int', unfiled => 'int', ms => 'int' },
    # --- other rows (kebab-case in the design, snake_case on disk) and of the built code ---
    bypass_suspected => { nonce => 'nonce', causes => [list => 'word'] },
    mod_off => { nonce => 'nonce' },
    compaction_unresolved => { nonce => 'nonce', trigger => [enum => @TRIGGER], channel => [enum => @CHANNEL] },
    copy_deferred => { nonce => 'nonce', id6 => 'id6', why => 'word' },
    copy_late => { nonce => 'nonce', id6 => 'id6', rel_path => 'slot' },
    copy_exists => { nonce => 'nonce', trailer => 'bool' },
    copy_failed => { nonce => 'nonce', reason => 'word' },
    copy_mismatch => { nonce => 'nonce' },
    checkpoint => { nonce => 'nonce', ms => 'num', bytes => 'int', measured => 'bool', consent => 'word' },
    # 0.1.4 T-11: window_from (where the window came from) and the breakdown's autocompactSource
    config_effective => { window => 'num', window_from => [enum => qw(option breakdown setting context)],
                          autocompact_source => [enum => qw(env settings clientdata experiment model-default unknown-model auto)],
                          native_offset => 'num', native_trigger => 'num', reserve => 'num',
                          soft_max => 'num', target => 'num', disabled => 'word', clamped => [list => 'word'],
                          min_window => [or => 'num', 'never'], small_window => 'bool', soft_max_raw => 'num', target_raw => 'num' },
    config_clamped => { key => 'word', configured => 'num', effective => 'num' },
    config_invalid => { key => 'word', index => 'int' },
    # U-06 (lib/userre.pm): one of the user's own patterns stopped at its time bound, by key and position
    regex_timeout => { key => 'word', index => 'int', why => [enum => qw(timeout load budget error)] },
    config_ambiguous => { candidates => 'int' },
    continue_capped => { continues_last_hour => 'int' },
    decl_unknown_keys => { keys => 'drop' },
    halt => { reason => 'word', active => 'bool', was => 'bool' },
    helper_missing => {},
    # why the launcher ran this session's native calls in Perl (cmd/hook.pl _launcher_fallback)
    helper_native_fallback => { reason => [enum => qw(platform darwin-old windows-not-routed no-binary not-executable no-runtime quarantine exec-failed)] },
    # the launcher's own row: no perl or no readable helper for a hook
    helper_runtime_missing => { event => [enum => qw(PreCompact PostCompact SessionStart SessionEnd Stop SubagentStop StopFailure PermissionDenied UserPromptSubmit)] },
    keyset_change => { surface => 'word', keyset_sha8 => 'hex8', keys => 'drop' },
    lane_unknown => { why => 'word' },
    layers_missing => { id6 => 'id6', trigger => [enum => @TRIGGER] },
    lock_stale => { lock => 'word', reason => 'word' },
    measure => { bytes => 'int', ms => 'num', brief => 'bool', facts => 'bool' },
    # approvals a measure found checked (handoff or summary); counts and class ids only;
    # origins: the carried ones by the origin kind of the row
    # their quote was found in
    # 0.1.16: unread, approval lines of a summary that did not parse; denied, checked approvals
    # whose action a call of the session was refused for; denied_unread, sessions on the line
    # whose transcript could not be read (a count only)
    approvals_carry => { source => [enum => qw(handoff summary)], checked => 'int', gate => 'int', unchecked => 'int', unverified => 'int', context => 'int', unread => 'int', denied => 'int', denied_unread => 'int', push_to => 'drop', words => 'int', classes => [list => 'word'],
                         origins => [counts => [enum => qw(human composer bridge sdk none dialog unknown)]] },
    mod_outcome => { nonce => 'nonce', nudged => 'bool', continued => 'bool', halt => 'word', resume => 'word' },
    order_anomaly => { id6 => 'id6', nonce => 'nonce', uuid => 'hash', kind => 'word' },
    policy => { mods_managed_only => 'bool', hooks_managed_only => 'bool' },
    precompact_fallback => { nonce => 'nonce', trigger => [enum => qw(auto manual)] },
    precompact_marker_orphan => { nonce => 'nonce', trigger => [enum => qw(auto manual)] },
    precompact_shaped => { nonce => 'nonce', trigger => [enum => qw(auto manual)], bytes => 'int' },
    precompute_dispatched => { nonce => 'nonce' },
    precompute_not_reused => { nonce => 'nonce' },
    precompute_or_failed => { nonce => 'nonce', trigger => [enum => @TRIGGER] },
    repo_gitignore_drift => { root => 'drop' },
    repo_root_ignored => { root => 'drop' },
    resume_undelivered => { nonce => 'nonce', resume_pref => [enum => @CHANNEL] },
    root_in_git => { root => 'drop' },
    scope_leak => { nonce => 'nonce', scope => [enum => qw(main sub manual)], marker_scope => [enum => qw(main sub manual)] },
    self_call_hook_ran => { nonce => 'nonce' },
    sessionstart_ambiguous => { candidates => 'int', nonce => 'nonce' },
    skip => { why => 'word', ht => 'hash', after => [enum => qw(planned pause handoff restart native)] },
    smoke_fail => { check => 'word', version => 'version' },
    smoke_pass => { version => 'version' },
    stop_timing => { ms => 'int', start_ms => 'int', reconcile_ms => 'int', reconcile_budget_ms => 'int', gsd => 'word',
                     gsd_ms => 'int', watch_ms => 'int', watch_window_ms => 'int', cut => [list => 'word'] },
    sweep_evidence => { copied => 'int', dup => 'int', ref_only => 'int', redacted => 'int', withheld => 'int', ms => 'num' },
    sweep_partial => { file => 'hash', reason => 'word' },
    test_mode => {},
    thrash => { compactions => 'int' },
    trigger_disabled_small_window => { target => 'num', window => 'num' },
    trigger_unknown => { trigger => 'word' },
    triggers_off => {},
    verdict => { nonce => 'nonce', verdict => [enum => @VERDICT] },
    verdict_mismatch => { nonce => 'nonce', postcompact => [enum => @VERDICT], after_step => [enum => @VERDICT], trailer => 'bool' },
    version_change => { from => 'version', to => 'version' },
    # restart on update, content-free (no argv, model, path or env value)
    version_drift => { running => 'version', installed => 'version' },
    refresh_skipped => { why => $RESTART_WHY, route => [enum => qw(fg bg)], to => 'version', types => [list => 'word'] },
    refresh_would => { route => [enum => qw(fg bg)], from => 'version', to => 'version', continue => 'bool',
                       items => [list => 'word'], launcher => $RESTART_LAUNCHER },
    refresh_start => { route => [enum => qw(fg bg)], from => 'version', to => 'version', continue => 'bool' },
    refresh_done => { route => [enum => qw(fg bg supervisor)], from => 'version', to => 'version', gap_s => 'num' },
    refresh_failed => { route => [enum => qw(fg bg)], why => $RESTART_WHY, to => 'version', code => 'word' },
    version_hint => { from => 'version', to => 'version' },
    warn_quota => { bucket => 'hash', mb => 'num', quota_mb => 'num' },
    watch_prune => { days => 'int', files => 'int', bytes => 'int', sessions => 'int', kept => 'int' },
    project_copy => { result => 'word', mode => 'word' },
    project_init => { result => 'word' },
    notice => { id => 'word', result => [enum => qw(show seen)] },
    report_withheld => { reason => [enum => qw(identity secret)], file_kind => 'word' },
);

sub schema { return \%SCHEMA }

# Summaries (opt-in per report, asked each time) and handoffs
# (a second, separate yes): the file kinds that hold session
# text. A `summaries/<12 hex>.md` entry is allowed only in a bundle whose manifest says
# `with_summaries: true`, a `handoffs/<12 hex>.md` entry only with `with_handoffs: true` (the user
# said yes to that kind, `report --with-summaries` / `--with-handoffs`, in that run); `report
# verify` fails any other bundle that has one.
our @CONTENT_KINDS = qw(summaries handoffs);
our %CONTENT = (
    summaries => { re => qr{\Asummaries/[0-9a-f]{12}\.md\z}, flag => 'with_summaries' },
    handoffs  => { re => qr{\Ahandoffs/[0-9a-f]{12}\.md\z}, flag => 'with_handoffs' },
);
# content_kind(zip name) -> `summaries`, `handoffs` or undef.
sub content_kind {
    my ($name) = @_;
    return undef unless defined $name && !ref $name;
    for my $k (@CONTENT_KINDS) { return $k if $name =~ $CONTENT{$k}{re} }
    return undef;
}
# content_allowed(manifest, kind): the manifest flag of that kind is true, in a manifest as built
# (\1) or as decoded (watch::json: 1).
sub content_allowed {
    my ($m, $kind) = @_;
    my $f = $CONTENT{ $kind // '' } or return 0;
    my $v = ref $m eq 'HASH' ? $m->{ $f->{flag} } : undef;
    return 0 unless defined $v;
    return ref $v eq 'SCALAR' ? ($$v ? 1 : 0) : (!ref $v && $v eq '1') ? 1 : 0;
}

# Stable section ids: from spec_version 2 a handoff section is
# exported by its fixed id (`main:next-steps`), from the spec's `section_ids`, never by its
# position (`main:3`, spec_version 1), so a section added, moved or renamed never shifts another
# one's id. The manifest says `spec_version`; `report verify` refuses a bundle whose rows hold
# the other form (the two never mix).
our $SECTION_ID_RE = qr/\A(?:main|sub):[a-z][a-z-]{0,31}\z/;
our @SECTION_KEEP = qw(preamble other);
# The fields of the `heading` class: {ev => [[field, how]]}, how `key` (a counts object's keys)
# or `value` (the value, or each item of a list).
sub heading_fields {
    my %o;
    for my $ev (sort keys %SCHEMA) {
        for my $f (sort keys %{ $SCHEMA{$ev} }) {
            my $c = $SCHEMA{$ev}{$f};
            if (!ref $c) { push @{ $o{$ev} }, [ $f, 'value' ] if $c eq 'heading'; next }
            next unless ref $c eq 'ARRAY' && defined $c->[1] && !ref $c->[1] && $c->[1] eq 'heading';
            push @{ $o{$ev} }, [ $f, 'key' ] if $c->[0] eq 'counts';
            push @{ $o{$ev} }, [ $f, 'value' ] if $c->[0] eq 'list';
        }
    }
    return \%o;
}

1;
