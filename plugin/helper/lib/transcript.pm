package transcript;
# lib/transcript.pm: read-only transcript facts, parsed by key.
# Only ids, counts, flags and timestamps leave this module; text is read in memory.
use strict;
use warnings;
use utf8;

# boundary(line) -> {uuid, ts, epoch, trigger, pre, post, duration_ms, precomputed, version} or undef
sub boundary {
    my ($line) = @_;
    return undef unless index($line, 'compact_boundary') >= 0;
    my $j = eval { jsonc::decode($line) };
    return undef unless ref $j eq 'HASH' && ($j->{subtype} // '') eq 'compact_boundary';
    my $m = ref $j->{compactMetadata} eq 'HASH' ? $j->{compactMetadata} : {};
    return { uuid => $j->{uuid}, ts => $j->{timestamp}, epoch => util::parse_iso($j->{timestamp} // '') // 0,
             trigger => $m->{trigger}, pre => $m->{preTokens}, post => $m->{postTokens},
             duration_ms => $m->{durationMs}, precomputed => ($m->{precomputed} ? 1 : 0),
             version => ((defined $j->{version} && !ref $j->{version}) ? $j->{version} : undef) };
}

# The native idle-compaction notices: a system row whose content starts with one of
# these prefixes, after a main boundary row, marks that compaction as idle. The prefixes come
# from canary-baseline.json c8.idle_prefixes (tools/canary-baseline, C8 counts them in the
# binary); the literals are the fallback for a baseline without them. Only the prefix is
# matched; no text leaves this module.
our %IDLE_FALLBACK = (notice => 'Compacted while idle', return => 'Compacted using a summary written while you were away');
our $IDLE_PREFIXES;
sub idle_prefixes {
    return $IDLE_PREFIXES if $IDLE_PREFIXES;
    my %p = %IDLE_FALLBACK;
    my $raw = util::read_file(ctx::asset_path('canary-baseline.json'));
    my $b = defined $raw ? eval { jsonc::decode($raw) } : undef;
    my $ip = ref $b eq 'HASH' && ref $b->{c8} eq 'HASH' ? $b->{c8}{idle_prefixes} : undef;
    if (ref $ip eq 'HASH') {
        for my $k (keys %IDLE_FALLBACK) { $p{$k} = $ip->{$k} if defined $ip->{$k} && !ref $ip->{$k} && $ip->{$k} ne '' }
    }
    return $IDLE_PREFIXES = \%p;
}

# idle_notice(line) -> 'notice' | 'return' for a system row whose content starts with a native
# idle prefix, else undef
sub idle_notice {
    my ($line) = @_;
    return undef unless index($line, '"system"') >= 0;
    my $p = idle_prefixes();
    my @hit = grep { index($line, $p->{$_}) >= 0 } sort keys %$p;
    return undef unless @hit;
    my $j = eval { jsonc::decode($line) };
    return undef unless ref $j eq 'HASH' && ($j->{type} // '') eq 'system' && defined $j->{content} && !ref $j->{content};
    for my $k (@hit) { return $k if index($j->{content}, $p->{$k}) == 0 }
    return undef;
}

# The engine's closing sentences of a transcript summary row (not in a PostCompact
# compact_summary, so not in a copy): cut from the row's end before its body sha is taken
# (fix-escalations 1, option (b): this reader's own cut; the shared copy_trailers lists stay).
our @ENGINE_TRAILERS = (
    qr/^If you need specific details from before compaction \(/,
    qr/^Continue the conversation from where it left off without asking/,
    qr/^The messages after this summary are the most recent messages from before compaction/,
);

# summary_facts(line) -> {n => marker nonce | undef, h => normalized-body sha256} for an
# isCompactSummary user row, else undef. In memory only: no text leaves (fill step 1).
sub summary_facts {
    my ($line) = @_;
    return undef unless index($line, 'isCompactSummary') >= 0;
    my $j = eval { jsonc::decode($line) };
    return undef unless ref $j eq 'HASH' && ($j->{type} // '') eq 'user' && $j->{isCompactSummary};
    my $c = ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
    my $text = !ref $c ? $c : ref $c eq 'ARRAY' ? join("\n", map { $_->{text} // '' } grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'text' } @$c) : undef;
    return undef unless defined $text;
    my @l = split /\n/, $text, -1;
    while (@l && ($l[-1] =~ /^\s*$/ || grep { $l[-1] =~ $_ } @ENGINE_TRAILERS)) { pop @l }
    my $s = detect::scan(join("\n", @l));
    return { n => $s->{nonce}, h => sha::hex256($s->{normalized}) };
}

# version(path) -> the Claude Code version of the newest row that has one in the last 64 KB
# (the third version source), or undef
sub version {
    my ($path) = @_;
    return undef unless defined $path && -f $path;
    my $tail = util::read_tail($path, 64 * 1024) // return undef;
    for my $line (reverse split /\n/, $tail) {
        next unless index($line, '"version"') >= 0;
        my $j = eval { jsonc::decode($line) };
        next unless ref $j eq 'HASH' && defined $j->{version} && !ref $j->{version};
        return $j->{version} if $j->{version} =~ /^[0-9]+\.[0-9]+\.[0-9]+([.+-][0-9A-Za-z.+-]*)?\z/;
    }
    return undef;
}

# boundaries(path [, tail => bytes]) -> [{uuid, ts, epoch, trigger, pre, post, duration_ms, precomputed}]
# (tail: only the last bytes of the file, for a hook that wants the newest rows)
sub boundaries {
    my ($path, %o) = @_;
    my @out;
    return \@out unless defined $path && -f $path;
    if ($o{tail}) {
        my $data = util::read_tail($path, $o{tail}) // return \@out;
        for my $line (split /\n/, $data) { my $b = boundary($line); push @out, $b if $b }
        return \@out;
    }
    open(my $fh, '<:raw', $path) or return \@out;
    while (my $line = <$fh>) { my $b = boundary($line); push @out, $b if $b }
    close $fh;
    return \@out;
}

sub count { return scalar @{ boundaries($_[0]) } }

# last_prompt_epoch(path) -> epoch of the last user-typed row (not a tool result,
# not a compact summary, not meta) in the last 2 MB, or undef
sub last_prompt_epoch {
    my ($path) = @_;
    return undef unless defined $path && -f $path;
    my $tail = util::read_tail($path, 2 * 1024 * 1024) // return undef;
    my $best;
    for my $line (split /\n/, $tail) {
        next unless index($line, '"user"') >= 0;
        my $j = eval { jsonc::decode($line) };
        next unless ref $j eq 'HASH' && ($j->{type} // '') eq 'user';
        next if $j->{isCompactSummary} || $j->{isMeta} || $j->{isSidechain};
        my $c = ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
        next if ref $c eq 'ARRAY' && grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'tool_result' } @$c;
        my $e = util::parse_iso($j->{timestamp} // '');
        $best = $e if defined $e && (!defined $best || $e > $best);
    }
    return $best;
}

# Spec §15 approval-quote. quotes_found(path, [{quote, targets =>
# [identity…], action}…], sid, since => epoch [, origins => \@kinds]) -> [1|0…] in the order
# given, or undef when the transcript cannot be read (no file, unreadable) or the session's id
# or start is unknown (see "Own rows only" below). One pass, in memory; no text is stored,
# logged or returned. With `origins`, $kinds[i] is set for each quote found to the class word of
# the row that held it (person_input's: the row's origin kind of @PERSON_ORIGINS, `none` for a
# row without an origin, `dialog` for a dialog answer); the approvals_carry
# row counts them, never any text. A quote counts when it occurs, white space folded, in a row
# of the owner's own typing (person_input, "Person input" below: a typed user row, or a prompt
# the owner queued while a turn ran). A quote of $SHORT_WORDS words or more counts as whole words in the message
# ("push to main" is not in "push to maintenance"). A shorter quote must
# be the whole message (case, end dots and exclamation marks aside: "yes", "Yes!"; never a "yes"
# inside "yes, but not now" or an "ok" inside "token"), and the assistant text since the
# previous human row must name one of its targets (the identity before ` @ `, or that
# identity's last word): it directly answers that message.
#
# Matching item: a short quote may
# also be one whole numbered line of a message (people often answer in numbered lists: "1. publish
# yourself." as line 1 of a 3-line reply), with the same "assistant text names a target" rule.
# The whole-message rule above applies only when neither the message nor the quote starts with
# an item number; a numbered reply, one line or several, goes through these rules. An unnumbered
# line of a longer message never counts. The veto and the permit are kept apart. The line's item
# number (`1.`, `1)`, `1:`, after an optional list bullet or bold mark) n decides first:
# (a) when any numbered item of the assistant text (any list, one followed by prose, a later
#     row or a code block included) names one of the targets, only this rule may permit: the line
#     counts only when the closing list (the numbered list that ends the text) has exactly one
#     item naming a target and n is that item's number;
# (b) only when no numbered item of the assistant text names a target (or it has no list), the
#     line counts when it holds an outward verb of the action (@ITEM_VERBS: push, merge, publish,
#     deploy …; never an object noun or a descriptive word such as "comments" or "retry") or a
#     target id.
# So no line counts when two or more items of the closing list name a target, nor when the list
# that names it is followed by any further line (asked again). A line holding a refusal word
# ($ITEM_NO: "no", "not", "don't", "wait", "later", "tomorrow" …) or ending in a question mark
# never counts, and a refusal on an unnumbered line of the reply makes no line count. "1. yes /
# 2. no" to "1. Run the tests? 2. Push feat/x?" never confirms the push with "1. yes", nor does
# "1. yes, push" to "1. Push feat/x? 2. Push feat/y?" confirm feat/y, with or without a line after
# the list. A quote written with its item number ("1. publish yourself.") must match that number.
# An unindented line that is no item, or a fence line, ends a list; a number not above the one
# before it starts a new list; a numbered line indented more than the list's first item is part
# of the current item (a sub-list). A list inside a code block is never the closing list.
#
# Words found (0.1.27): summaries name a target in their own way, so a short answer often stands
# after a text that names none of the recorded targets. With `words => \@w`, $w[i] is set to the
# class word of the row for a short quote not found by the rules above that is, by all the same row
# rules, the owner's whole typed message, a whole dialog answer, or one whole numbered line whose
# number the assistant text it answers has as an item (_items), when
#   - it is an assent ($ASSENT, a closed list), a picked dialog option, or holds a verb of the
#     action (the ask's `verbs`, stems), and is no refusal and no question back; and
#   - the text it answers fits the approval: the ask's `fits` (skills::approvals::_fits: the
#     action's verbs stand there and no other branch, merge request, repository or remote) says so of
#     that item, of the assistant text since the last human row, or of the dialog's question with
#     the picked option. An ask without `fits` never gets there.
# An answer to a question about a branch the user listed never counts for a line that leaves it out (`listed`).
# With `grants` in the ask (a push or merge that goes to a shipped protected name) that test
# (skills::approvals::_grants, a closed rule over the words and the text answered) stands for both,
# for a quote of any length and also when the text names the target ("Run the linter on main?" asks
# for no push). With `both` alone (the action goes elsewhere and only names such a branch) a text that
# names the target must pass the two tests above too, and a longer quote must itself hold a verb of
# the action and name nothing else, or say something beside a refusal in answer to a text that
# passes the second test (_long_fits).
# Whether the words were meant for the recorded target is still not known, so the caller lets them
# carry less. Never for a numbered reply with a refusal in it, a quote that anywhere answers a text
# that does name a target and fails the rules above there, a typed answer with no assistant text of
# this session before it (a yes to a question in copied history), or words that stand, with the
# target named, in a row that does not count (a copy, before a claim, pasted).
#
# Quote sources (all four kept as built):
# Q-1 code checks each quote against the user's own rows at all (O-3);
# Q-2 a message that holds an approval line (`U-n: approval`) or a moved approval's re-ask item
# was pasted, so none of its words count ($PASTED); Q-3 rows stamped with another session's id do not count ("Own rows only"
# below); Q-4 quotes match whole words only. Only person_input's rows hold the user's words:
# since 0.1.19 an SDK-origin row (`claude -p`, Agent SDK hosts: a script may be the sender) never
# does, nor does another session's relayed message.
# Only the last $QUOTE_SCAN_MAX bytes are read; a quote not found in a longer file is undef for
# that quote (not checked, never a miss).
#
# Dialog answers: the user's answer in
# an AskUserQuestion dialog counts as their words. The result row must answer a tool_use named
# exactly $ASK_TOOL in a main (not isSidechain) assistant row, by its tool_use_id, and pass the
# same row rules as a typed message (not isSidechain / isMeta / isCompactSummary, no other
# session's id); it must hold that one tool result, not an error, with the structured record
# Claude Code writes beside it (toolUseResult: answers, annotations, response). Only the answer
# counts: a chosen option label (each label of a multiSelect answer too), the typed Other text,
# a note the user wrote on a question, and a free-text response; each must also appear in the
# result text the model saw (`"<question>"="<answer>"`, ` notes: <note>`). The question text,
# headers, option descriptions and previews are never a quote source. A short quote must be a
# whole answer, and that answer's question text (all of the dialog's questions for a response)
# must name a target, as for a typed short quote. Not counted: a dismissed or empty dialog
# ("The user did not answer the questions"), a selection left when the dialog timed out
# (afkTimeoutMs), a round where the user asked for more questions (followUp), a result row
# without the structured record, a result row whose permissionDecision names a source other than
# the user (user_temporary, user_permanent: a hook, a rule or a classifier answered), a dialog
# whose tool_use input already held answers (answers, annotations, response, followUp,
# afkTimeoutMs: the model's pre-fill), a result whose sourceToolAssistantUUID is not the asking
# row's uuid, a dialog whose tool_use_id another tool's call reuses before the result, and any
# other tool's output or any tool_use input.
#
# Own rows only (forks re-ask): every row a quote, a short quote's assistant context, a dialog's
# ask or its result is
# read from must have been written by this session after it started: no other session's id, no
# forkedFrom, and a timestamp at or after `since` (sessions::own_since: the session's first
# per-process record). Claude Code 2.1.309 writes the history it copies into a new session with
# the new session's id and the parent's uuids and times: `/branch` adds forkedFrom, while a
# `--fork-session` resume and a background copy (sessionKind bg) add no marker, so their copied
# rows are told apart by time only. A row without a readable timestamp never counts. With no
# `since` or no sid nothing can be shown to be own, so the result is undef (not checked, never a
# miss). Target ids are matched as whole tokens: `MR !1` is not in `MR !12`.
#
# Coarse start (sessions::own_start, `coarse => 1`): a record without
# milliseconds names only the second the session started in. Rows at or after `until` are own
# by time. A row stamped in [since, until) is own only when it is a typed user row (the launch
# prompt; never a dialog answer or an assistant row) that comes, in file order, after a main
# SessionStart hook row (an `attachment` row with hookEvent SessionStart) stamped in or after
# `since`, with no row stamped before `since` between the two. Copied history is written before
# the new session's hook rows and keeps the parent's older times, so a copy never passes; a
# session whose hook rows are missing, or a file read only in part, misses the launch prompt
# (not checked), never counts a copy.
#
# Person input (0.1.19): person_input is the one test of whether a transcript row is the owner's
# own typing. Every reader that acts on "the user said this" asks it: the approval quote check
# here (typed rows, queued prompts and the `why` reasons; a dialog answer's row asks
# person_origin), the GSD loop's prompts and prose pauses (gsd::_human) and the watcher's
# consent after a boundary or a manual resume (watch::rows, the `person` field). An allowlist:
#   - The row is a prompt row: a main user row (type user; not isMeta, isCompactSummary,
#     isSidechain or isVisibleInTranscriptOnly; no tool result), or a prompt queued while a turn
#     ran, which Claude Code delivers inside that turn (a main `attachment` row, not isSidechain or
#     isMeta, whose attachment is a queued_command, not isMeta, its commandMode not
#     task-notification). A queued prompt is judged by its row and its attachment together: a
#     marker or an origin on either counts.
#   - SDK (rule 1): no authority when the row or the attachment shows an SDK marker: origin kind
#     sdk, promptSource sdk or turnOrigin sdk, or no origin on either together with an `sdk-*`
#     entrypoint (sdk-cli for `claude -p`, sdk-py, sdk-ts) and no person's promptSource
#     (@PERSON_SOURCES: typed, queued). Claude Code 2.1.3xx writes an SDK host's prompt with no
#     origin and promptSource sdk, so the origin alone cannot tell it: a script may be the sender.
#   - Never, whatever the origin (rule 2): a row any text part of which (the text, or a text block
#     of the content, or of a queued prompt) opens, after white space and invisible format
#     characters, with a relay or notice form ($NEVER: "Another Claude session sent a message",
#     "[Cross-session ", a teammate, cross-session or agent message tag, a side agent's note,
#     which Claude Code stamps origin human, or the "[Request interrupted" mark) or with a
#     notification, command-output or reminder tag ($NOT_TYPED).
#   - With an origin (an `origin` key on the row, or on a queued prompt's row or attachment):
#     the row counts only when each origin is an object whose kind is one of @PERSON_ORIGINS
#     (human: typed in Claude Code; composer and bridge: a person's prompt from the app's composer
#     or a remote bridge). Any other origin has no authority, whatever its text says: sdk, peer
#     (another session, a teammate, an agent), task-notification, plugin, a kind not listed, an
#     origin with no kind and one that is no object (an unknown origin fails closed).
#   - Without an origin key, and only then, the fallback (rule 3): Claude Code versions before
#     origins, and the rows current versions still write without one (another session's relayed
#     message, a `!` shell input, a local command's rows). A sender field on such a row must name a
#     person (promptSource one of @PERSON_SOURCES, turnOrigin human), else it has no authority
#     (an allowlist as for the origin: system, task_notification, scheduled or an unknown word
#     fail closed). Such a row counts unless its text opens
#     with a tag (`<` and a letter, `/`, `!` or `?`) that is not one of Claude Code's own
#     owner-input tags ($OWNER_TAG): `<bash-input>` (a shell command the owner typed with `!`),
#     `<command-name>`, `<command-message>`, `<command-args>` (a slash command and its arguments),
#     `<pasted_content` (text the owner pasted) and `<ide_opened_file>`, `<ide_selection>` (the
#     IDE's context before the owner's prompt). So pasted XML or HTML in a row without an origin
#     holds no approval, and a `<3` (no tag) does.
# Not this test (a stated limit, timing only): the hook runtime's presence test over the mod
# API's event origins (plugin/hooks/lib/deps.ts HUMAN_ORIGINS, TypeScript, which cannot call
# this module) still counts an SDK prompt as a person's. It times an idle episode, the resume
# block, a restart and an open question's wait; it never decides an approval or a consent.
our @PERSON_ORIGINS = qw(human composer bridge);
my %PERSON_ORIGIN = map { $_ => 1 } @PERSON_ORIGINS;
our @PERSON_SOURCES = qw(typed queued);
my %PERSON_SOURCE = map { $_ => 1 } @PERSON_SOURCES;
# Leading space and format characters: Unicode's Cf set (to Unicode 15), spelled out, since perl-base
# trims the Unicode property tables (AT-P-11); AT-PI-06 holds rows of each kind.
my $LEAD = qr/\A[\s\x{AD}\x{600}-\x{605}\x{61C}\x{6DD}\x{70F}\x{890}-\x{891}\x{8E2}\x{180E}\x{200B}-\x{200F}\x{202A}-\x{202E}\x{2060}-\x{2064}\x{2066}-\x{206F}\x{FEFF}\x{FFF9}-\x{FFFB}\x{110BD}\x{110CD}\x{13430}-\x{1343F}\x{1BCA0}-\x{1BCA3}\x{1D173}-\x{1D17A}\x{E0001}\x{E0020}-\x{E007F}]*/;
my $NEVER = qr/$LEAD(?:Another Claude session sent a message|\[Cross-session |<(?:teammate-message|cross-session-message|agent-message)\b|Here is a note offered by a side agent:|\[Request interrupted)/;
my $TAG = qr/$LEAD<[A-Za-z\/!?]/;
my $OWNER_TAG = qr/$LEAD<(?:bash-input|command-name|command-message|command-args|ide_opened_file|ide_selection)>|$LEAD<pasted_content[\s>]/;
our $SHORT_WORDS = 4;
our $QUOTE_SCAN_MAX = 256 * 1024 * 1024;
our $ASSISTANT_KEEP = 64 * 1024;
our $ASK_TOOL = 'AskUserQuestion';
our $ASK_KEEP = 256;                  # dialogs awaiting their answer, at most
my $NOTES_ONLY = '(notes only)';      # the answer value of a question with a note and no option
my $NOT_TYPED = qr/$LEAD<(?:task-notification|scheduled-task|local-command-stdout|local-command-stderr|bash-stdout|bash-stderr|system-reminder|local-command-caveat)\b/;
# Q-2 also covers the re-ask item publish writes for a moved approval (0.1.3,
# skills::approvals::move_lines: `words recorded as the user's:` before the words, `as written:`
# for a line that did not parse, `(was U-<k>; not carried:` after them): those words failed the
# quote check, so a message pasting them must not make them count.
my $PASTED = qr/\b[UA]-[0-9]+:[ \t]*approval\b|\bwords recorded as the user['\x{2019}]s:|\bre-ask before acting:[ \t]*as written:|\(was U-[0-9]+; not carried:/;
# Matching item: an item line of a numbered list (an optional `-`/`*`/`+` bullet and a bold
# mark around the number), its number and its text.
my $ITEM_RE = qr/\A[ \t]*(?:[-*+][ \t]+)?(?:\*\*|__)?([0-9]{1,3})[.):](?:\*\*|__)?(?:[ \t]+(.*))?\z/s;
# Verdict 10 rule 4 (P4), and the round-12 root ruling for the assistant-turn readers: a code fence pairs as Markdown
# pairs it. A fence line is a run of three or more backticks with no backtick after it, or of three or more tildes; it
# closes the open fence only when it is the opener's character, at least as long, with nothing but spaces after it.
# Any other line inside, a shorter or other fence line too, is content. (rulings::$FENCE_LINE is the same shape.)
our $FENCE_LINE = qr/\A[ \t]*(?:`{3,}[^`]*|~{3,}.*)\z/;
# fences([lines]) -> ({index => 'fence' for an opener or its closer, 'in' for a line inside}, 1 when a fence is left
# open or holds a fence-shaped line: an owner message so fenced reads as pasted whole). An opener left open runs to the
# end of the text, as in Markdown.
sub fences {
    my ($ls) = @_;
    my (%f, $open, $bad);
    for my $i (0 .. $#$ls) {
        my $l = $ls->[$i] // '';
        my ($run) = $l =~ $FENCE_LINE ? $l =~ /\A[ \t]*(`{3,}|~{3,})/ : ();
        if (defined $open) {
            if (defined $run && substr($run, 0, 1) eq substr($open, 0, 1) && length($run) >= length($open) && $l =~ /\A[ \t]*\Q$run\E\s*\z/) {
                $f{$i} = 'fence';
                undef $open;
                next;
            }
            $bad = 1 if defined $run;
            $f{$i} = 'in';
            next;
        }
        if (defined $run) { $f{$i} = 'fence'; $open = $run }
    }
    return (\%f, defined $open || $bad ? 1 : 0);
}
# The outward verbs a reply line may name under rule (b): [verb, its forms]. Only these make a
# line "hold the action"; an object noun or a descriptive word of the model-written action
# ("comments", "retry", "commit", "update") never does.
our @ITEM_VERBS = (
    [ 'force-push', qr/force[- ]?push(?:es|ed|ing)?/ ],
    [ 'push',       qr/push(?:es|ed|ing)?/ ],
    [ 'merge',      qr/merg(?:e|es|ed|ing)/ ],
    [ 'publish',    qr/publish(?:es|ed|ing)?/ ],
    [ 'deploy',     qr/deploy(?:s|ed|ing)?/ ],
    [ 'rebase',     qr/rebas(?:e|es|ed|ing)/ ],
    [ 'squash',     qr/squash(?:es|ed|ing)?/ ],
    [ 'amend',      qr/amend(?:s|ed|ing)?/ ],
    [ 'delete',     qr/delet(?:e|es|ed|ing)/ ],
    [ 'wipe',       qr/wip(?:e|es|ed|ing)/ ],
);
# A refusal or a delay in a reply line: such a line is never an approval, and such an unnumbered
# line in a numbered reply makes no line of it count.
my $ITEM_NO = qr/(?<![A-Za-z'\x{2019}])(?:no|not|nope|nah|never|don['\x{2019}]?t|wait|later|stop|cancel|hold|skip|tomorrow|pause|abort|postpone)(?![A-Za-z'\x{2019}])|n['\x{2019}]t(?![A-Za-z])/i;

# A short quote and a message compared whole: folded, lower case, end dots and `!` dropped.
sub _whole { my ($s) = @_; my $x = lc _fold($s); $x =~ s/[.!\s]+\z//; return $x }

# The outward verbs (@ITEM_VERBS) a text names: {verb => 1}.
sub _verbs {
    my ($s) = @_;
    my $t = lc _chars($s // '');
    my %v;
    for my $x (@ITEM_VERBS) {
        my $re = $x->[1];
        $v{ $x->[0] } = 1 if $t =~ /(?<![a-z0-9_])$re(?![a-z0-9_-])/;
    }
    # "force-push" is a push too, and "push" inside "force-push" is that verb alone.
    $v{push} = 1 if $v{'force-push'};
    return \%v;
}

# The numbered lists of an assistant text: {lists => [{items => {number => item text}}...],
# closing => the list that ends the text or undef}. An unindented line that is no item, or a
# fence line, ends a list; a number not above the one before it starts a new list; a numbered
# line indented more than the list's first item, and an indented line, belong to the current
# item. Lists inside a code block are lists too (for the veto), but never the closing list, and a
# code block left open at the end leaves no closing list.
sub _lists {
    my ($text) = @_;
    my (@lists, $L, $cur, $prev, $ind);
    my @ls = split /\n/, $text // '';
    # (round 12: the fences pair as Markdown pairs them, so a shorter fence line inside a fence is content)
    my ($fm) = fences(\@ls);
    for my $i (0 .. $#ls) {
        my $l = $ls[$i];
        if (($fm->{$i} // '') eq 'fence') { ($L, $cur, $prev, $ind) = (); next }
        my $fence = $fm->{$i} ? 1 : 0;
        next if $l !~ /\S/;
        my ($li) = $l =~ /\A([ \t]*)/;
        my $w = length($li =~ s/\t/    /gr);
        if ($l =~ $ITEM_RE && !(defined $cur && $w > $ind)) {
            my $n = 0 + $1;
            if (!$L || $n <= $prev) { $L = { items => {}, fenced => ($fence ? 1 : 0) }; push @lists, $L; $ind = $w }
            ($cur, $prev) = ($n, $n);
            $L->{items}{$n} = $l;
        } elsif (defined $cur && $w > 0) {
            $L->{items}{$cur} .= "\n$l";
        } else {
            ($L, $cur, $prev, $ind) = ();
        }
    }
    my $closing = $L && !$L->{fenced} ? $L : undef;
    return { lists => \@lists, closing => $closing };
}

# _matching_item(message, quote record, assistant text) -> 1 when one whole numbered line of the
# message is the short quote and either (a) a numbered item of the assistant text names a target,
# the closing list has exactly one such item and the line's number is that item's, or (b) no
# numbered item of the assistant text names a target and the line holds an outward verb of the
# action or a target id (see "Matching item" above). The caller has checked
# that the assistant text names a target.
sub _matching_item {
    my ($msg, $q, $asst) = @_;
    my @lines = split /\n/, $msg;
    # A refusal on an unnumbered line of a numbered reply ("wait, don't push yet") retracts it.
    return 0 if grep { $_ !~ $ITEM_RE && _fold($_) =~ $ITEM_NO } @lines;
    my $ctx;
    for my $l (@lines) {
        next unless $l =~ $ITEM_RE;
        my ($n, $body) = (0 + $1, $2 // '');
        next unless _whole($body) eq $q->{wbody};
        next if defined $q->{qnum} && $n != $q->{qnum};
        my $fl = _fold($body);
        next if $fl =~ $ITEM_NO;
        # A question back ("1. push it?"), or a pasted copy of the assistant's own questions.
        next if $fl =~ /[?\x{ff1f}]\s*\z/;
        $ctx //= do {
            my $ls = _lists($asst);
            my $names = sub { my ($it) = @_; scalar grep { $it =~ $_ } @{ $q->{ids} } };
            my $any = grep { $names->($_) } map { values %{ $_->{items} } } @{ $ls->{lists} };
            my @named = $ls->{closing}
                ? grep { $names->($ls->{closing}{items}{$_}) } sort { $a <=> $b } keys %{ $ls->{closing}{items} }
                : ();
            { veto => $any ? 1 : 0, named => \@named };
        };
        if ($ctx->{veto}) {
            # Only (a) may permit: the one item of the closing list that names the target.
            return 1 if @{ $ctx->{named} } == 1 && $ctx->{named}[0] == $n;
            next;
        }
        return 1 if grep { $fl =~ $_ } @{ $q->{ids} };
        my $lv = _verbs($fl);
        return 1 if grep { $lv->{$_} } keys %{ $q->{averbs} };
    }
    return 0;
}

sub _chars {
    my ($s) = @_;
    return '' unless defined $s;
    return $s if utf8::is_utf8($s) || $s !~ /[^\x00-\x7f]/;
    my $c = $s;
    return utf8::decode($c) ? $c : $s;
}

sub _fold { my ($s) = @_; $s = _chars($s); $s =~ s/\s+/ /g; $s =~ s/\A | \z//g; return $s }

# The text blocks of a row's message content (a string, or text items of an array).
sub _row_text {
    my ($j) = @_;
    my $c = ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
    return $c if defined $c && !ref $c;
    return '' unless ref $c eq 'ARRAY';
    return join("\n", map { $_->{text} // '' } grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'text' } @$c);
}

# The text parts of a message's content or a queued prompt: the string, or each text item of an
# array (joined with a line break, they are the text _row_text reads).
sub _text_parts {
    my ($c) = @_;
    return ($c) if defined $c && !ref $c;
    return () unless ref $c eq 'ARRAY';
    return map { $_->{text} // '' } grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'text' } @$c;
}

# A plain word of a marker field (promptSource, turnOrigin), or the kind of an object one; else ''.
sub _marker {
    my ($v) = @_;
    return $v if defined $v && !ref $v;
    return (ref $v eq 'HASH' && defined $v->{kind} && !ref $v->{kind}) ? $v->{kind} : '';
}

# _sdk(row [, attachment]) -> 1 when the row, or a queued prompt's attachment, shows an SDK marker
# (rule 1 of "Person input" above), else 0.
sub _sdk {
    my @h = grep { ref $_ eq 'HASH' } @_;
    for my $h (@h) {
        return 1 if _marker($h->{origin}) eq 'sdk' || _marker($h->{promptSource}) eq 'sdk' || _marker($h->{turnOrigin}) eq 'sdk';
    }
    return 0 if grep { exists $_->{origin} } @h;
    return 0 unless grep { defined $_->{entrypoint} && !ref $_->{entrypoint} && $_->{entrypoint} =~ /\Asdk-/ } @h;
    return (grep { $PERSON_SOURCE{ _marker($_->{promptSource}) } } @h) ? 0 : 1;
}

# person_origin(row [, attachment]) -> the origin class of a row (a typed row, a dialog answer's
# row) or of a queued prompt (its row and its attachment): undef (no authority) when either shows
# an SDK marker or holds an origin that is no person's; else the person's origin kind
# (@PERSON_ORIGINS; the attachment's when both hold one), or `none` when neither has an origin
# key (the fallback applies). See "Person input" above.
sub person_origin {
    my ($j, $a) = @_;
    return undef unless ref $j eq 'HASH';
    return undef if _sdk($j, $a);
    my @h = grep { ref $_ eq 'HASH' } $j, $a;
    my $k = 'none';
    for my $h (grep { exists $_->{origin} } @h) {
        my $o = $h->{origin};
        return undef unless ref $o eq 'HASH' && defined $o->{kind} && !ref $o->{kind} && $PERSON_ORIGIN{ $o->{kind} };
        $k = $o->{kind};
    }
    # No origin: a sender field that names no person has no authority either.
    if ($k eq 'none') {
        for my $h (@h) {
            return undef if defined $h->{promptSource} && !$PERSON_SOURCE{ _marker($h->{promptSource}) };
            return undef if defined $h->{turnOrigin} && _marker($h->{turnOrigin}) ne 'human';
        }
    }
    return $k;
}

# person_input(row) -> the class word of a row of the owner's own typing (its origin kind, or
# `none` under the fallback) in scalar context, (class word, text) in list context; undef, or the
# empty list, for any other row. The one rule: "Person input" above.
sub person_input {
    my ($j) = @_;
    return unless ref $j eq 'HASH';
    my $type = $j->{type} // '';
    my ($a, @p);
    if ($type eq 'user') {
        return if $j->{isMeta} || $j->{isCompactSummary} || $j->{isSidechain} || $j->{isVisibleInTranscriptOnly};
        my $c = ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
        return if ref $c eq 'ARRAY' && grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'tool_result' } @$c;
        @p = _text_parts($c);
    } elsif ($type eq 'attachment') {
        $a = $j->{attachment};
        return unless ref $a eq 'HASH' && ($a->{type} // '') eq 'queued_command' && !$j->{isSidechain} && !$j->{isMeta} && !$a->{isMeta};
        return if ($a->{commandMode} // '') eq 'task-notification';
        @p = _text_parts($a->{prompt});
    } else {
        return;
    }
    my $k = person_origin($j, $a);
    return unless defined $k;
    @p = map { _chars($_) } @p;
    return if grep { $_ =~ $NEVER || $_ =~ $NOT_TYPED } @p;
    my $t = join("\n", @p);
    return if $k eq 'none' && $t =~ $TAG && $t !~ $OWNER_TAG;
    return wantarray ? ($k, $t) : $k;
}

# owner_input(row) -> (class word, text, other parts) for a row the rulings readers read as the owner's
# input, or the empty list (verdict 7 rules 1 and 5, P4, P5). The rows are person_input's, with two
# differences that only these readers take (an approval's consent keeps person_input's whole-row rule):
#   - a reminder, notification, caveat or interrupt part (one $NOT_TYPED or `[Request interrupted`
#     opens) is dropped by itself, up to its closing tag or bracket (the part's words after it stay
#     the owner's), and the row's other text parts stay the owner's; a row with no part left is none.
#     A message from another session or agent still makes the row none.
#   - `other` counts the parts that are not the owner's own text: a dropped part, and any part that is
#     not text (an image, a document, any other kind). A whole-form reading reads them: an input with
#     one is no listed whole form.
# Verdict 8 rule 2 (P1, P4, P5): every such row is read whole; a tag or a form only adds a mark. `mark`
# (the fourth value) is 1 when the text may not be the owner's own: a row with no origin whose text
# opens with a tag that is no listed owner tag (person_input drops it, so a consent never reads it),
# and a part whose reminder, notification, caveat, output or interrupt block is never closed in that
# part (the part is kept whole, the block's words too). The pins read a marked row as pasted (the
# owner-row protection with the paste mark); the count reads it as any other input.
my $INTERRUPT = qr/$LEAD\[Request interrupted/;
sub owner_input {
    my ($j) = @_;
    return unless ref $j eq 'HASH';
    my $type = $j->{type} // '';
    my ($a, $c);
    if ($type eq 'user') {
        return if $j->{isMeta} || $j->{isCompactSummary} || $j->{isSidechain} || $j->{isVisibleInTranscriptOnly};
        $c = ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
        return if ref $c eq 'ARRAY' && grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'tool_result' } @$c;
    } elsif ($type eq 'attachment') {
        $a = $j->{attachment};
        return unless ref $a eq 'HASH' && ($a->{type} // '') eq 'queued_command' && !$j->{isSidechain} && !$j->{isMeta} && !$a->{isMeta};
        return if ($a->{commandMode} // '') eq 'task-notification';
        $c = $a->{prompt};
    } else {
        return;
    }
    my $k = person_origin($j, $a);
    return unless defined $k;
    my ($other, $mark, @p) = (0, 0);
    for my $x (ref $c eq 'ARRAY' ? @$c : defined $c && !ref $c ? ({ type => 'text', text => $c }) : ()) {
        if (!(ref $x eq 'HASH' && ($x->{type} // '') eq 'text')) { $other++; next }
        my $s = _chars($x->{text} // '');
        return if $s =~ $NEVER && $s !~ $INTERRUPT;
        # (round 8 self-attack set 3: only the added block is dropped; words after its closing tag or
        # bracket in the same part stay the owner's; verdict 8 rule 2: a block left open drops nothing,
        # the part stays whole and marked)
        my $added = 0;
        while ($s =~ $NOT_TYPED || $s =~ $INTERRUPT) {
            $added = 1;
            my $rest;
            if ($s =~ /\A$LEAD<([A-Za-z][\w-]*)\b/) {
                # verdict 9 rule 4 (P1, P5): the block runs from its opener to its own closer, matched as nested pairs
                # in this part: text between two openers, or after an unmatched one, is never dropped
                my ($tag, $d) = ($1, 0);
                while ($s =~ m{<(/?)\Q$tag\E(?![\w-])[^>\n]*>}g) {
                    if (!$1) { $d++; next }
                    next unless --$d == 0;
                    $rest = substr($s, pos($s));
                    last;
                }
            } elsif ($s =~ /\A$LEAD\[Request interrupted[^\]\n]*\](.*)\z/s) {
                $rest = $1;
            }
            if (!defined $rest) { $mark = 1; last }
            $s = $rest;
            return if $s =~ $NEVER && $s !~ $INTERRUPT;
        }
        $other++ if $added;
        next if $added && $s !~ /\S/;
        push @p, $s;
    }
    # a row of dropped parts only is no input of the owner's; an image-only row is one, with no text
    return unless @p || _has_nontext($c);
    my $t = join("\n", @p);
    $mark = 1 if $k eq 'none' && $t =~ $TAG && $t !~ $OWNER_TAG;
    return ($k, $t, $other, $mark);
}
sub _has_nontext { my ($c) = @_; return ref $c eq 'ARRAY' && grep { !(ref $_ eq 'HASH' && ($_->{type} // '') eq 'text') } @$c }

# typed_form(row) -> 1 when the row has the form of a typed or queued input, whatever its origin: a user row of the main
# thread that is no meta, summary or transcript-only row and holds no tool result, or a queued command's attachment that
# is no meta row; a task notification (its mode, or a text that opens with its tag) is none, since Claude Code writes it.
# The rulings window reads such a row of this session as an input even when person_origin gives it no authority
# (round 18 lane A set 3; VERDICT-17 rule 1: decided by form and session, never by the approvals' origin test).
sub typed_form {
    my ($j) = @_;
    return 0 unless ref $j eq 'HASH';
    my $type = $j->{type} // '';
    my $c;
    if ($type eq 'user') {
        return 0 if $j->{isMeta} || $j->{isCompactSummary} || $j->{isSidechain} || $j->{isVisibleInTranscriptOnly};
        $c = ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
        return 0 if ref $c eq 'ARRAY' && grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'tool_result' } @$c;
    } elsif ($type eq 'attachment') {
        my $a = $j->{attachment};
        return 0 unless ref $a eq 'HASH' && ($a->{type} // '') eq 'queued_command' && !$j->{isSidechain} && !$j->{isMeta} && !$a->{isMeta};
        return 0 if ($a->{commandMode} // '') eq 'task-notification';
        $c = $a->{prompt};
    } else {
        return 0;
    }
    return 0 if grep { _chars($_) =~ /\A$LEAD<task-notification\b/ } _text_parts($c);
    return 1;
}

# interrupt_row(row) -> 1 when the row is a user row with a text part, or a tool result whose text, opens (after white
# space and format characters) with Claude Code's interrupt mark, `[Request interrupted` (VERDICT-17 rule 1, P1, P2: the
# owner's interrupt of a reply or of a tool call records his action). Decided by the row's form alone, never by an
# origin: the person-origin test above is the approvals' (its $NEVER form rightly gives such a row no authority). The
# row's session is the caller's test; the interrupt pins nothing and opens no window.
sub interrupt_row {
    my ($j) = @_;
    return 0 unless ref $j eq 'HASH' && ($j->{type} // '') eq 'user' && ref $j->{message} eq 'HASH';
    my $c = $j->{message}{content};
    my @x = ref $c eq 'ARRAY' ? @$c : defined $c && !ref $c ? ({ type => 'text', text => $c }) : ();
    for my $x (@x) {
        next unless ref $x eq 'HASH';
        my $k = $x->{type} // '';
        my @t = $k eq 'text' ? ($x->{text}) : $k eq 'tool_result' ? (_text_parts($x->{content})) : ();
        for my $s (map { _chars($_) } grep { defined $_ && !ref $_ } @t) {
            # (as owner_input reads a part: a reminder, notification, caveat or output block Claude Code added before
            # the mark is set aside up to its own closer, matched as nested pairs, so the mark after it still counts)
            while ($s =~ $NOT_TYPED && $s !~ $INTERRUPT) {
                last unless $s =~ /\A$LEAD<([A-Za-z][\w-]*)\b/;
                my ($tag, $d, $rest) = ($1, 0);
                while ($s =~ m{<(/?)\Q$tag\E(?![\w-])[^>\n]*>}g) {
                    if (!$1) { $d++; next }
                    next unless --$d == 0;
                    $rest = substr($s, pos($s));
                    last;
                }
                last unless defined $rest;
                $s = $rest;
            }
            return 1 if $s =~ $INTERRUPT;
        }
    }
    return 0;
}

# A row this session wrote after it started (see "Own rows only" above): no forkedFrom, no other
# session's id, a timestamp at or after $since. Fail closed: no sid, no since or no readable
# timestamp is 0.
sub _own_row {
    my ($j, $sid, $since) = @_;
    return 0 unless ref $j eq 'HASH' && defined $sid && defined $since;
    return 0 if exists $j->{forkedFrom};
    return 0 if exists $j->{sessionId} && (ref $j->{sessionId} || ($j->{sessionId} // '') ne $sid);
    my $ts = $j->{timestamp};
    return 0 unless defined $ts && !ref $ts;
    my $e = util::parse_iso($ts);
    return defined $e && $e >= $since ? 1 : 0;
}

# A row's own timestamp as an epoch, or undef.
sub _row_epoch {
    my ($j) = @_;
    return undef unless ref $j eq 'HASH';
    my $ts = $j->{timestamp};
    return undef unless defined $ts && !ref $ts;
    return util::parse_iso($ts);
}

# A main SessionStart hook row (the coarse-start anchor).
sub _session_start_row {
    my ($j) = @_;
    return 0 unless ref $j eq 'HASH' && ($j->{type} // '') eq 'attachment' && !$j->{isSidechain};
    my $a = $j->{attachment};
    return (ref $a eq 'HASH' && ($a->{hookEvent} // '') eq 'SessionStart') ? 1 : 0;
}

# A user row that may hold this session's own input: type user, not isMeta / isCompactSummary /
# isSidechain / isVisibleInTranscriptOnly, and one of this session's own rows (_own_row).
sub _own_user_row {
    my ($j, $sid, $since) = @_;
    return 0 unless ref $j eq 'HASH' && ($j->{type} // '') eq 'user';
    return 0 if $j->{isMeta} || $j->{isCompactSummary} || $j->{isSidechain} || $j->{isVisibleInTranscriptOnly};
    return _own_row($j, $sid, $since);
}

# A row that may hold this session's own prompt: a user row (_own_user_row), or the main attachment
# row of a prompt queued while a turn ran (queued_command), one of this session's own rows.
sub _own_prompt_row {
    my ($j, $sid, $since) = @_;
    return 0 unless ref $j eq 'HASH';
    return _own_user_row($j, $sid, $since) if ($j->{type} // '') eq 'user';
    return 0 unless ($j->{type} // '') eq 'attachment' && !$j->{isSidechain};
    my $a = $j->{attachment};
    return 0 unless ref $a eq 'HASH' && ($a->{type} // '') eq 'queued_command';
    return _own_row($j, $sid, $since);
}

# Keys of an AskUserQuestion input that only Claude Code's permission component may fill: a
# tool_use that already holds one was pre-filled by the model, so its dialog never counts.
my @ASK_FILLED = qw(answers annotations response followUp afkTimeoutMs);

# Record the AskUserQuestion dialogs of a main assistant row: {tool_use_id => {uuid, qs =>
# [{key, text, multi, labels}]}} (uuid: the asking row's; key: the question as the answers
# record names it; text: in characters).
sub _dialogs_asked {
    my ($j, $asked, $order) = @_;
    my $c = ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
    return unless ref $c eq 'ARRAY';
    for my $it (@$c) {
        next unless ref $it eq 'HASH' && ($it->{type} // '') eq 'tool_use' && ($it->{name} // '') eq $ASK_TOOL;
        my $id = $it->{id};
        next unless defined $id && !ref $id && $id ne '';
        if (ref $it->{input} eq 'HASH' && grep { exists $it->{input}{$_} } @ASK_FILLED) { delete $asked->{$id}; next }
        my $in = ref $it->{input} eq 'HASH' ? $it->{input}{questions} : undef;
        next unless ref $in eq 'ARRAY';
        my @qs;
        for my $q (@$in) {
            next unless ref $q eq 'HASH' && defined $q->{question} && !ref $q->{question} && $q->{question} ne '';
            my @op = grep { ref $_ eq 'HASH' && defined $_->{label} && !ref $_->{label} } @{ ref $q->{options} eq 'ARRAY' ? $q->{options} : [] };
            my %labels = map { (_chars($_->{label}) => 1) } @op;
            # (round 8 self-attack set 3: the header and each option's description belong to the question an
            # answer agrees to; they are read for the approval test only, never as a quote source)
            my %desc = map { (_chars($_->{label}) => _chars($_->{description})) } grep { defined $_->{description} && !ref $_->{description} } @op;
            push @qs, { key => $q->{question}, text => _chars($q->{question}), multi => ($q->{multiSelect} ? 1 : 0), labels => \%labels,
                        header => (defined $q->{header} && !ref $q->{header} ? _chars($q->{header}) : ''), desc => \%desc,
                        # (verdict 9 rule 2: every option with its description, in the dialog's order, for the whole order)
                        opts => [ map { [ _chars($_->{label}), (defined $_->{description} && !ref $_->{description} ? _chars($_->{description}) : '') ] } @op ] };
        }
        next unless @qs;
        push @$order, $id unless $asked->{$id};
        $asked->{$id} = { uuid => (defined $j->{uuid} && !ref $j->{uuid} ? $j->{uuid} : undef), qs => \@qs };
    }
    while (@$order > $ASK_KEEP) { delete $asked->{ shift @$order } }
}

# Forget a pending dialog whose tool_use_id another tool's call reuses (any assistant row): its
# result could no longer be told apart.
sub _drop_reused {
    my ($j, $asked) = @_;
    my $c = ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
    return unless ref $c eq 'ARRAY';
    for my $it (@$c) {
        next unless ref $it eq 'HASH' && ($it->{type} // '') eq 'tool_use' && ($it->{name} // '') ne $ASK_TOOL;
        my $id = $it->{id};
        delete $asked->{$id} if defined $id && !ref $id;
    }
}

# The labels of a multiSelect answer as Claude Code joins them (", " between labels; a label
# holding ", " or a double quote is written as a JSON string), or () unless every part is one of
# the question's option labels.
sub _picked_labels {
    my ($s, $labels) = @_;
    my (@out, $rest);
    $rest = $s;
    while (1) {
        my $item;
        if ($rest =~ s/\A("(?:[^"\\]|\\.)*")//s) {
            $item = eval { jsonc::decode($1) };
            return () unless defined $item && !ref $item;
            $item = _chars($item);
        } else {
            $rest =~ s/\A(.*?)(?=, |\z)//s;
            $item = $1;
        }
        push @out, $item;
        last if $rest eq '';
        return () unless $rest =~ s/\A, //;
    }
    return () if grep { !$labels->{$_} } @out;
    return @out;
}

# dialog_order(question record) -> verdict 9 rule 2: the dialog's part of the whole order an answer to it answers: the
# header, the question and every option with its description, in the dialog's order (rulings::answer_order)
sub dialog_order {
    my ($q) = @_;
    return join "\n", grep { defined && /\S/ } $q->{header}, $q->{text}, map { join(' ', grep { length } @$_) } @{ ref $q->{opts} eq 'ARRAY' ? $q->{opts} : [] };
}

# The user's own answers in a dialog result row: [{text, ctx}] (ctx: the question text a short
# answer must name a target in), or () when the row answers no recorded dialog or does not count.
# The dialog is forgotten once its result is seen.
sub _dialog_answers {
    my ($j, $asked, $pasted) = @_;
    my $c = ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
    return () unless ref $c eq 'ARRAY';
    my @tr = grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'tool_result' } @$c;
    my @mine = grep { defined $_->{tool_use_id} && !ref $_->{tool_use_id} && $asked->{ $_->{tool_use_id} } } @tr;
    return () unless @mine;
    my @ds = map { delete $asked->{ $_->{tool_use_id} } } @mine;
    my @qs = map { @{ $_->{qs} } } @ds;
    # The structured record belongs to the row, so it names one result only.
    return () unless @tr == 1;
    my $r = $tr[0];
    return () if $r->{is_error};
    # The result names the row that asked (sourceToolAssistantUUID), when both carry a uuid.
    my $src = $j->{sourceToolAssistantUUID};
    return () if defined $src && (ref $src || (defined $ds[0]{uuid} && $src ne $ds[0]{uuid}));
    # Who answered: when Claude Code records it, only the user (not a hook, rule or classifier).
    if (exists $j->{permissionDecision}) {
        my $pd = $j->{permissionDecision};
        return () unless ref $pd eq 'HASH' && defined $pd->{source} && !ref $pd->{source}
            && ($pd->{source} eq 'user_temporary' || $pd->{source} eq 'user_permanent');
        return () if defined $pd->{decision} && $pd->{decision} ne 'accept';
    }
    my $u = $j->{toolUseResult};
    return () unless ref $u eq 'HASH' && ref $u->{answers} eq 'HASH';
    return () if $u->{afkTimeoutMs} || $u->{followUp};
    my $rc = $r->{content};
    my $shown = !ref $rc ? ($rc // '')
        : ref $rc eq 'ARRAY' ? join("\n", map { $_->{text} // '' } grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'text' } @$rc) : '';
    $shown = _chars($shown);
    my $ann = ref $u->{annotations} eq 'HASH' ? $u->{annotations} : {};
    my @out;
    # each answer says how it was given (verdict 5 rule 2): `label` (an option label), `free` (typed
    # text), `notes`, `response`, `multi` (two or more picks joined); `picks` counts the question's
    # picks, `noted` marks a question answered with notes
    for my $q (@qs) {
        my $v = $u->{answers}{ $q->{key} };
        my $head = qq{"$q->{text}"=};
        my %isl = ref $q->{labels} eq 'HASH' ? %{ $q->{labels} } : ();
        my $an = $ann->{ $q->{key} };
        my $n = ref $an eq 'HASH' && defined $an->{notes} && !ref $an->{notes} ? _chars($an->{notes}) : '';
        my $noted = $n =~ /\S/ && index($shown, " notes: $n") >= 0 ? 1 : 0;
        my @mine;
        if (ref $v eq 'ARRAY') {
            my @vals = map { _chars($_) } grep { defined $_ && !ref $_ && $_ ne '' } @$v;
            if (@vals && @vals == @$v && index($shown, $head . '"') >= 0 && !grep { index($shown, $_) < 0 } @vals) {
                push @mine, map { { text => $_, ctx => $q->{text}, kind => ($isl{$_} ? 'label' : 'free'), picks => scalar @vals } } @vals;
                push @mine, { text => join(', ', @vals), ctx => $q->{text}, kind => 'multi', picks => scalar @vals } if @vals > 1;
            }
        } elsif (defined $v && !ref $v && $v ne '' && $v ne $NOTES_ONLY) {
            my $s = _chars($v);
            if (index($shown, $head . qq{"$s"}) >= 0) {
                my @l = $q->{multi} ? _picked_labels($s, $q->{labels}) : ();
                my $picks = @l > 1 ? scalar @l : 1;
                push @mine, { text => $s, ctx => $q->{text}, kind => ($isl{$s} ? 'label' : @l > 1 ? 'multi' : 'free'), picks => $picks };
                push @mine, map { { text => $_, ctx => $q->{text}, kind => 'label', picks => $picks } } @l if @l > 1;
            }
        }
        push @mine, { text => $n, ctx => $q->{text}, kind => 'notes', picks => 1 } if $noted;
        ($_->{noted}, $_->{note}) = ($noted, $noted ? $n : undef) for @mine;
        # the question an answer agrees to, whole: the header, the question and the picked options'
        # descriptions (a typed answer or notes picked none)
        my %d = ref $q->{desc} eq 'HASH' ? %{ $q->{desc} } : ();
        for my $m (@mine) {
            my @pk = $m->{kind} eq 'label' ? ($m->{text}) : $m->{kind} eq 'multi' ? (grep { $isl{$_} } split /, /, $m->{text}) : ();
            $m->{descs} = [ map { $d{$_} // () } @pk ];
            $m->{whole} = join "\n", grep { defined && /\S/ } $q->{header}, $q->{text}, map { $d{$_} } @pk;
            $m->{ord} = dialog_order($q);
        }
        push @out, @mine;
    }
    my $resp = defined $u->{response} && !ref $u->{response} ? _chars($u->{response}) : '';
    push @out, { text => $resp, ctx => join("\n", map { $_->{text} } @qs), kind => 'response', picks => 1, noted => 0,
                 ord => join("\n\n", map { dialog_order($_) } sort { $a->{key} cmp $b->{key} } @qs) } if $resp =~ /\S/ && index($shown, $resp) >= 0;
    # A dialog answer that holds an approval line was pasted: none of its answers count (the
    # caller's @$pasted gets them: the reason a quote was not found, see `why`).
    if (grep { $_->{text} =~ $PASTED } @out) { push @$pasted, @out if $pasted; return () }
    return @out;
}

# A short answer that agrees, in English, Ukrainian, Russian and German, one or several in a row
# ("yes, do it"). A closed list: any other word is no assent.
our $YES = join '|', map { quotemeta } sort { length $b <=> length $a } (
    'yes', 'y', 'yep', 'yeah', 'yup', 'ok', 'okay', 'sure', 'approve', 'approved', 'confirm', 'confirmed', 'agree', 'agreed', 'go',
    'go ahead', 'go on', 'go for it', 'do it', 'do that', 'do so', 'proceed', 'please do', 'sounds good', 'lgtm', 'of course',
    'так', 'ага', 'ок', 'окей', 'добре', 'гаразд', 'згоден', 'згодна', 'погоджуюсь', 'погоджуюся', 'підтверджую', 'схвалюю',
    'схвалено', 'роби', 'давай', 'звісно', 'продовжуй', 'да', 'хорошо', 'ладно', 'согласен', 'согласна', 'подтверждаю', 'одобряю',
    'одобрено', 'делай', 'конечно', 'продолжай', 'вперед', 'вперёд', 'ja', 'klar', 'einverstanden', 'bestätigt', 'genehmigt',
    'mach das', 'mach es', 'mach weiter', 'in ordnung', 'passt', 'nur zu');
my $ASSENT = qr/\A(?:$YES)(?:[ ,\/]+(?:$YES|please|bitte|будь ласка|пожалуйста))*\z/;

# stem(word) -> a word without its English ending, lower-cased: push, pushes, pushing; copy, copies.
sub stem {
    my $w = lc($_[0] // '');
    $w =~ s/(?<=\w\w)(?:ing|ed|es|s|e)\z//;
    $w =~ s/([bdgmnprt])\1\z/$1/;
    $w =~ s/(?<=\w)i\z/y/;
    return $w;
}

# _agrees(words, quote record) -> 1 when a short answer is an assent or holds a verb of the action,
# and is neither a refusal nor a question back.
sub _agrees {
    my ($t, $q) = @_;
    return 0 if _fold($t) =~ /$ITEM_NO|[?\x{ff1f}]\s*\z/;
    my %v = map { $_ => 1 } @{ $q->{verbs} };
    return 1 if _whole($t) =~ $ASSENT;
    return scalar(grep { $v{ stem($_) } } $t =~ /([A-Za-z]+)/g) ? 1 : 0;
}

# _items(text, number) -> the items of that number in an assistant text, each with the lines under
# it: `109.`, `**109**:`, `| 109 |`, `Q-109 ·` at the start of a line, up to the next item or an
# unindented line after a blank one.
sub _items {
    my ($text, $n) = @_;
    my (@out, $in, $blank);
    for my $l (split /\n/, $text) {
        if ($l =~ /\A[ \t|>*_#+-]*(?:Q-)?([0-9]{1,3})(?:\*\*|__)?[ \t]*[.):|\x{b7}\x{2013}\x{2014}]/) {
            $in = $1 == $n ? 1 : 0;
            push @out, '' if $in;
        }
        elsif ($blank && $l =~ /\A\S/) { $in = 0 }
        $blank = $l !~ /\S/;
        $out[-1] .= "$l\n" if $in;
    }
    return @out;
}

# _words_item(message, quote record, assistant text) -> 1 when one whole numbered line of the
# message is the short quote and agrees, no line of the message refuses (a numbered one only when
# the quote names its own number), and an item of that number in the assistant text fits.
sub _words_item {
    my ($msg, $q, $asst) = @_;
    my @lines = split /\n/, $msg;
    return 0 if grep { _fold($_) =~ $ITEM_NO && !(defined $q->{qnum} && $_ =~ $ITEM_RE) } @lines;
    for my $l (@lines) {
        next unless $l =~ $ITEM_RE;
        my ($n, $body) = (0 + $1, $2 // '');
        next unless _whole($body) eq $q->{wbody} && !(defined $q->{qnum} && $n != $q->{qnum});
        return 1 if grep { _approves($q, $body, $_, 'item', $msg, $n) } _items($asst, $n);
    }
    return 0;
}

# _answers(quote record, dialog answer) -> what the ask's `grants` says of an answer in a dialog: the words with
# the note the user wrote beside them, the question, and the picked options' descriptions.
sub _answers {
    my ($q, $d) = @_;
    my $how = ($d->{kind} // '') =~ /\A(?:label|multi)\z/ ? 'label' : 'dialog';
    my $msg = join "\n", grep { defined && /\S/ } $d->{text}, $how eq 'label' ? $d->{note} : ();
    return $q->{grants}->($d->{text}, $d->{ctx}, $how, $msg, undef, $d->{descs});
}

# _approves(quote record, words, text answered, how [, message, item number]) -> 1 when a short answer agrees and the text it
# answers asks for the action; the ask's `grants` decides both when it has one.
sub _approves {
    my ($q, $words, $text, $how, $msg, $n) = @_;
    return $q->{grants}->($words, $text, $how, $msg // $words, $n) if $q->{grants};
    return ($how eq 'label' ? _fold($words) !~ $ITEM_NO : _agrees($words, $q)) && $q->{fits}->($how =~ /\A(?:label|dialog)\z/ ? "$text\n$words" : $text) ? 1 : 0;
}

# _long_fits(quote record, text answered [, how, message]) -> 1 when a quote of $SHORT_WORDS words or
# more counts for its action: always, but for a push or merge to a shipped protected name only when
# the ask's `grants` says so; when the line names such a name beside another branch it goes to
# (`both` alone), when the ask's `says` found the act in the quote (`act`), or the quote has a
# clause that refuses nothing (`open`) and the text it answers fits.
sub _long_fits {
    my ($q, $text, $how, $msg) = @_;
    return $q->{grants}->($q->{quote}, $text, $how, $msg) if $q->{grants};
    return 1 if !$q->{both} || $q->{says} eq 'act';
    return $q->{says} eq 'open' && $q->{fits}->($text) ? 1 : 0;
}

# `log` => \@answers: each message the user typed in this session and each answer in a dialog, in order,
# {n, ts, text, ctx (the text before it, or the dialog's question), how, note, descs (of the picked options)}; the last $LOG_MAX of them.
our $AT = 0;
our $LOG_MAX = 400;
my $LOG_CTX = 16 * 1024;
sub _log {
    my ($log, $j, $text, $ctx, $how, $note, $descs) = @_;
    $AT++;
    return unless $log;
    push @$log, { n => $AT, ts => _row_epoch($j), text => $text, ctx => length($ctx) > $LOG_CTX ? substr($ctx, -$LOG_CTX) : $ctx, how => $how, note => $note, descs => $descs || [] };
    shift @$log if @$log > $LOG_MAX;
}

sub quotes_found {
    my ($path, $asks, $sid, %o) = @_;
    $AT = 0;
    my $since = $o{since};
    return undef unless defined $path && -f $path && -r _;
    # Fail closed: without this session's id and start no row can be shown to be its own.
    return undef unless defined $sid && !ref $sid && $sid ne '' && defined $since && !ref $since && $since =~ /\A[0-9]+(?:\.[0-9]+)?\z/;
    # Coarse start: rows at or after `until` are own by time, rows in [since, until) by order only.
    my $coarse = $o{coarse} ? 1 : 0;
    my $until = $since;
    if ($coarse) {
        $until = $o{until};
        return undef unless defined $until && !ref $until && $until =~ /\A[0-9]+(?:\.[0-9]+)?\z/ && $until > $since;
    }
    my @q = map { { quote => _fold($_->{quote}), short => 0, ids => [] } } @$asks;
    for my $i (0 .. $#q) {
        my @w = split / /, $q[$i]{quote};
        $q[$i]{short} = @w < $SHORT_WORDS ? 1 : 0;
        my @ids;
        for my $t (@{ $asks->[$i]{targets} || [] }) {
            my $id = _chars($t);
            $id =~ s/\s+@\s.*\z//s;
            $id =~ s/\A\s+|\s+\z//g;
            next if $id eq '';
            push @ids, $id;
            my ($last) = $id =~ /(\S+)\z/;
            push @ids, $last if defined $last && $last ne $id && length($last) >= 2;
        }
        # Whole tokens: `MR !1` must not match inside `MR !12`, nor `feat/x` inside `feat/xy`,
        # `feat/x-old`, `feat/x.old`, `feat/x/old` or `old-feat/x`.
        $q[$i]{ids} = [ map { my $p = /\A\w/ ? '(?<![\w-])' : ''; my $s = /\w\z/ ? '(?![\w-]|[.\/][\w-])' : ''; qr/$p\Q$_\E$s/ } @ids ];
        my $qq = $q[$i]{quote};
        my $pre = $qq =~ /\A\w/ ? '(?<!\w)' : '';
        my $post = $qq =~ /\w\z/ ? '(?!\w)' : '';
        $q[$i]{re} = qr/$pre\Q$qq\E$post/;
        $q[$i]{whole} = _whole($qq);
        # Matching item: the quote without its own item number, and that number.
        my ($qn, $qb) = $qq =~ $ITEM_RE ? (0 + $1, $2 // '') : (undef, $qq);
        $q[$i]{qnum} = $qn;
        $q[$i]{wbody} = _whole($qb);
        $q[$i]{fits} = $asks->[$i]{fits} || sub { 0 };
        $q[$i]{verbs} = $asks->[$i]{verbs} || [];
        $q[$i]{both} = $asks->[$i]{both} ? 1 : 0;
        $q[$i]{grants} = $asks->[$i]{grants};
        # `all`: every answer is asked, not the first that fits (skills::approvals::_heard_act).
        $q[$i]{all} = $asks->[$i]{all};
        # `hit`: told the number of each answer that counts for the ask ($AT, its place in `log`).
        $q[$i]{hit} = $asks->[$i]{hit} || sub { };
        $q[$i]{listed} = $asks->[$i]{listed} || sub { 0 };
        $q[$i]{says} = $q[$i]{both} && $asks->[$i]{says} ? $asks->[$i]{says}->($asks->[$i]{quote}) : '';
        $q[$i]{averbs} = _verbs($asks->[$i]{action});
    }
    my $origins = ref $o{origins} eq 'ARRAY' ? $o{origins} : undef;
    # `why` (0.1.3, the reason publish writes for a moved line): for each quote not
    # found, `copy`, `claim` or `pasted` when its words are only in a row that does not count for
    # that reason, by the same rules otherwise (_why_near; the first one seen stays), else undef
    # (the plain rule: not typed by the user, or a short quote that is no whole message answering a
    # message naming a target): a typed row or a dialog (its ask and its answer) of a copy or from
    # before a claim (_why_of), an own answer to a dialog a copy asked (`copy`, 0.1.4), or an
    # own message or dialog answer that was pasted ($PASTED).
    # `start`: the session's own start when `since` is a successor's claim
    # (skills::core::quotes_found); rows before it are copies, rows after it and before `since`
    # come before the claim.
    my $why = ref $o{why} eq 'ARRAY' ? $o{why} : ref $o{words} eq 'ARRAY' ? [] : undef;
    # `words`: see "Words found" above.
    my (@words, @veto);
    my $start = defined $o{start} && !ref $o{start} && $o{start} =~ /\A[0-9]+(?:\.[0-9]+)?\z/ && $o{start} < $since ? $o{start} : $since;
    my @near;
    my $any_asst = '';
    my (%xasked, @xorder);
    my @found = map { $_->{quote} eq '' ? 0 : undef } @q;
    my $need_asst = grep { $_->{short} || $_->{both} } @q;
    my $size = -s $path;
    open(my $fh, '<:raw', $path) or return undef;
    my $partial = defined $size && $size > $QUOTE_SCAN_MAX;
    if ($partial) { seek($fh, $size - $QUOTE_SCAN_MAX, 0); my $skip = <$fh> }
    my $asst = '';
    my (%asked, @asked_order);
    # The coarse-start window: open until the first row stamped at or after `until` (copied rows
    # are all older); $anchored while a SessionStart hook row stamped in or after `since` was seen
    # and no older row came after it. Never opened on a file read only in part.
    my ($window, $anchored) = ($coarse && !$partial ? 1 : 0, 0);
    while (my $line = <$fh>) {
        my $j;
        my $early = 0;
        if ($window) {
            $j = eval { jsonc::decode($line) };
            my $e = _row_epoch($j);
            if (defined $e) {
                if ($e >= $until) { $window = 0 }
                elsif ($e < $since) { $anchored = 0 }
                elsif (_session_start_row($j)) { $anchored = 1 }
                else { $early = $anchored }
            }
        }
        if (index($line, '"assistant"') >= 0
            && ($need_asst || index($line, $ASK_TOOL) >= 0
                || (%asked && index($line, '"tool_use"') >= 0 && grep { index($line, $_) >= 0 } keys %asked)
                || (%xasked && index($line, '"tool_use"') >= 0 && grep { index($line, $_) >= 0 } keys %xasked))) {
            $j = eval { jsonc::decode($line) };
            if (ref $j eq 'HASH' && ($j->{type} // '') eq 'assistant') {
                _drop_reused($j, \%asked) if %asked;
                _drop_reused($j, \%xasked) if %xasked;
                # `why`: any main assistant text since the last typed row, the context of a short
                # quote in a copied row.
                if ($why && $need_asst && !$j->{isSidechain}) {
                    $any_asst .= "\n" . _chars(_row_text($j));
                    $any_asst = substr($any_asst, -$ASSISTANT_KEEP) if length($any_asst) > $ASSISTANT_KEEP;
                }
                # Only this session's own assistant rows name a short quote's target or ask a
                # dialog: a copied question is the parent's.
                if (!$j->{isSidechain} && _own_row($j, $sid, $until)) {
                    if ($need_asst) {
                        $asst .= "\n" . _chars(_row_text($j));
                        $asst = substr($asst, -$ASSISTANT_KEEP) if length($asst) > $ASSISTANT_KEEP;
                    }
                    _dialogs_asked($j, \%asked, \@asked_order);
                } elsif ($why && !$j->{isSidechain} && defined(my $xc = _why_of($j, $sid, $start, $since))) {
                    _dialogs_asked($j, \%xasked, \@xorder);
                    # Which part asked it (0.1.4: an own answer to a copied question).
                    for my $it (ref $j->{message} eq 'HASH' && ref $j->{message}{content} eq 'ARRAY' ? @{ $j->{message}{content} } : ()) {
                        my $d = ref $it eq 'HASH' && defined $it->{id} && !ref $it->{id} ? $xasked{ $it->{id} } : undef;
                        $d->{why} = $xc if $d;
                    }
                }
                next;
            }
        }
        # (a prompt queued while a turn ran is an attachment row: person_input reads it too)
        next unless index($line, '"user"') >= 0 || index($line, '"queued_command"') >= 0;
        if (index($line, '"tool_use_id"') >= 0) {
            # A tool result: only the user's answer in an AskUserQuestion dialog counts.
            next unless %asked || %xasked;
            $j //= eval { jsonc::decode($line) };
            if (!_own_user_row($j, $sid, $until)) {
                # `why`: the answer in a dialog of a copy or from before a claim.
                my $cat = %xasked ? _why_of($j, $sid, $start, $since) : undef;
                if (defined $cat && ($j->{type} // '') eq 'user' && !($j->{isMeta} || $j->{isCompactSummary} || $j->{isSidechain})
                    && defined person_origin($j)) {
                    _why_near(\@q, \@found, \@near, $cat, $_->{text}, $_->{ctx}, 0) for _dialog_answers($j, \%xasked);
                }
                next;
            }
            next unless %asked || ($why && %xasked);
            # A dialog answer's row has no origin (Claude Code writes none on a tool result); one
            # that has an origin must be a person's (person_origin), as for a typed row.
            next unless defined person_origin($j);
            my @pa;
            # `why` (0.1.4): an own answer to a dialog asked in a copied part never counts (only
            # an own question's dialog does); a quote found only there is labelled `copy`, by the
            # same test as a copy's own rows (a pasted one `pasted`).
            if ($why && %xasked) {
                my $xd;
                for my $r (ref $j->{message} eq 'HASH' && ref $j->{message}{content} eq 'ARRAY' ? @{ $j->{message}{content} } : ()) {
                    $xd //= $xasked{ $r->{tool_use_id} } if ref $r eq 'HASH' && defined $r->{tool_use_id} && !ref $r->{tool_use_id};
                }
                my $xcat = $xd ? $xd->{why} : undef;
                my @xans = _dialog_answers($j, \%xasked, \@pa);
                if (defined $xcat && $xcat eq 'copy') { _why_near(\@q, \@found, \@near, 'copy', $_->{text}, $_->{ctx}, 0) for @xans }
                _why_near(\@q, \@found, \@near, 'pasted', $_->{text}, '', 1) for splice @pa;
            }
            next unless %asked;
            my @ans = _dialog_answers($j, \%asked, ($why ? \@pa : undef));
            _why_near(\@q, \@found, \@near, 'pasted', $_->{text}, '', 1) for @pa;
            for my $d (@ans) {
                _log($o{log}, $j, $d->{text}, $d->{ctx} // '', ($d->{kind} // '') =~ /\A(?:label|multi)\z/ ? 'label' : 'dialog', $d->{note}, $d->{descs});
                my $ft = _fold($d->{text});
                my $fw = _whole($d->{text});
                for my $i (0 .. $#q) {
                    next if $found[$i] && !$q[$i]{all} || $q[$i]{quote} eq '';
                    next unless $q[$i]{short} ? $fw eq $q[$i]{whole} : $ft =~ $q[$i]{re};
                    next if $q[$i]{listed}->($d->{text}, $d->{ctx});
                    if ($q[$i]{short}) {
                        my $named = grep { $d->{ctx} =~ $_ } @{ $q[$i]{ids} };
                        my $ok = !$named || $q[$i]{both}
                            ? $q[$i]{grants} ? _answers($q[$i], $d) : _approves($q[$i], $d->{text}, $d->{whole} // $d->{ctx}, ($d->{kind} // '') =~ /\A(?:label|multi)\z/ ? 'label' : 'dialog') : 1;
                        if (!$named || !$ok) {
                            if ($ok) { $words[$i] //= 'dialog'; $q[$i]{hit}->($AT) }
                            next;
                        }
                    } else {
                        next unless $ft =~ $q[$i]{re} && ($q[$i]{grants} ? _answers($q[$i], $d) : _long_fits($q[$i], join "\n", grep { defined } $d->{whole} // $d->{ctx}, $d->{text}));
                    }
                    $found[$i] = 1;
                    $q[$i]{hit}->($AT);
                    $origins->[$i] = 'dialog' if $origins;
                }
            }
            next;
        }
        $j //= eval { jsonc::decode($line) };
        # A typed row in the coarse window counts only by order (see "Coarse start" above).
        my $own = _own_prompt_row($j, $sid, $until) || ($early && _own_user_row($j, $sid, $since));
        if (!$own) {
            # `why`: a typed row of a copy or from before a claim, with the quote's words.
            my $cat = $why ? _why_of($j, $sid, $start, $since) : undef;
            if (defined $cat) {
                my (undef, $wt) = person_input($j);
                if (defined $wt) { _why_near(\@q, \@found, \@near, $cat, $wt, $any_asst, 0); $any_asst = '' }
            }
            next;
        }
        # Only the owner's own typing (person_input) holds the user's words.
        my ($o, $t) = person_input($j);
        next unless defined $o;
        $any_asst = '';
        if ($t =~ $PASTED) { _why_near(\@q, \@found, \@near, 'pasted', $t, '', 1) if $why; $asst = ''; next }
        _log($o{log}, $j, $t, $asst, '', undef);
        my $ft = _fold($t);
        my $fw = _whole($t);
        for my $i (0 .. $#q) {
            next if $found[$i] && !$q[$i]{all} || $q[$i]{quote} eq '';
            if ($q[$i]{short}) {
                my $plain = $ft !~ $ITEM_RE && !defined $q[$i]{qnum};
                my $named = grep { $asst =~ $_ } @{ $q[$i]{ids} };
                my $ok = !$named || $q[$i]{both}
                    ? $asst =~ /\S/ && ($plain ? $fw eq $q[$i]{whole} && _approves($q[$i], $t, $asst, '')
                        : $q[$i]{wbody} ne '' && _words_item($t, $q[$i], $asst)) : 1;
                $ok = 0 if $ok && $q[$i]{listed}->($t, $asst);
                if (!$named || !$ok) {
                    if ($ok) { $words[$i] //= $o; $q[$i]{hit}->($AT) }
                    next;
                }
                # The whole message when neither it nor the quote is numbered, else one whole
                # numbered line of it that answers the matching item.
                if ($plain) { next unless $fw eq $q[$i]{whole} }
                elsif ($q[$i]{wbody} eq '' || !_matching_item($t, $q[$i], $asst)) {
                    $veto[$i] = 1 if _whole_or_item($t, $q[$i]);
                    next;
                }
            } else {
                next unless $ft =~ $q[$i]{re} && _long_fits($q[$i], $asst, '', $t) && !$q[$i]{listed}->($t, $asst);
            }
            $found[$i] = 1;
            $q[$i]{hit}->($AT);
            $origins->[$i] = $o if $origins;
        }
        $asst = '';
    }
    close $fh;
    @{ $o{words} } = map { $found[$_] || $veto[$_] || defined $near[$_] ? undef : $words[$_] } 0 .. $#q if ref $o{words} eq 'ARRAY';
    @$why = map { $found[$_] || $partial ? undef : $near[$_] } 0 .. $#q if $why;
    return [ map { $found[$_] ? 1 : $partial ? undef : 0 } 0 .. $#q ];
}

# _why_of(row, sid, start, since) -> `copy` (forkedFrom, another session's id, or a time before
# the session's start: a fork's, --fork-session resume's or background copy's history), `claim` (a
# time at or after the start but before `since`, the floor a successor's claim set) or undef.
sub _why_of {
    my ($j, $sid, $start, $since) = @_;
    return undef unless ref $j eq 'HASH';
    return 'copy' if exists $j->{forkedFrom};
    return 'copy' if exists $j->{sessionId} && (ref $j->{sessionId} || ($j->{sessionId} // '') ne $sid);
    my $e = _row_epoch($j);
    return undef unless defined $e;
    return 'copy' if $e < $start;
    return 'claim' if $e < $since;
    return undef;
}

# 1 when a short quote is the whole text, or one whole numbered line of it.
sub _whole_or_item {
    my ($t, $q) = @_;
    return 1 if _whole($t) eq $q->{whole};
    return 0 if $q->{wbody} eq '';
    for my $l (split /\n/, $t) { return 1 if $l =~ $ITEM_RE && _whole($2 // '') eq $q->{wbody} }
    return 0;
}

# `why`: each quote not found yet whose words this text holds gets reason `cat` (the first one
# seen stays): a long quote as whole words; a short one as the whole text or one numbered line
# after an assistant text naming a target, or, in a pasted text, in double quotes as a line or
# item holds it.
sub _why_near {
    my ($q, $found, $near, $cat, $t, $ctx, $pasted) = @_;
    my $ft = _fold($t);
    for my $i (0 .. $#$q) {
        next if $found->[$i] || defined $near->[$i] || $q->[$i]{quote} eq '';
        if (!$q->[$i]{short}) { next unless $ft =~ $q->[$i]{re} }
        elsif ($pasted) { next unless index($ft, qq{"$q->[$i]{quote}"}) >= 0 }
        else { next unless (grep { $ctx =~ $_ } @{ $q->[$i]{ids} }) && _whole_or_item($t, $q->[$i]) }
        $near->[$i] = $cat;
    }
}

# user_quote_found(path, quote, [target…], sid, since) -> 1 | 0 | undef (unreadable, no sid or
# start, or not found in the scanned tail of a longer file): the one-quote form of quotes_found.
sub user_quote_found {
    my ($path, $quote, $targets, $sid, $since) = @_;
    my $r = quotes_found($path, [{ quote => $quote, targets => $targets }], $sid, since => $since) or return undef;
    return $r->[0];
}

# Denied calls (0.1.2, after a classifier incident): a tool call of this
# session, its subagents and workflow agents included, whose result Claude Code wrote as a
# permission denial. `classifier`: the auto-mode classifier refused it; `rule`: a deny rule, a
# denied directory, a built-in safety check or the permission mode did; `user`: the user rejected
# it at the prompt. A refusal by a hook is none of these and does not count.
# The structured decision Claude Code writes on the tool result's row (`permissionDecision`:
# {decision accept|reject, source, reasonType}) is read when present; the text patterns below are
# the fallback for versions without it. A rule's text quotes the command, which may span lines (a
# heredoc commit message chained with a push).
our @DENIED = (
    [ classifier => qr/\A\s*Permission for this action (?:was|has been) denied by (?:the )?(?:Claude Code )?auto[- ]mode classifier/ ],
    [ rule       => qr/\A\s*Permission to use \S+ (?:[\s\S]*? )?has been denied/ ],
    [ rule       => qr/\A\s*(?:<tool_use_error>\s*)?File is in a directory that is denied by your permission settings/ ],
    [ rule       => qr/\A\s*Permission for this command was denied by a built-in Claude Code safety check/ ],
    [ rule       => qr/\A\s*Claude requested permissions to write to [\s\S]+?, but you haven't granted it yet/ ],
    # Refusal texts of Claude Code versions without permissionDecision.
    [ rule       => qr/\A\s*Claude requested permissions to edit [\s\S]+? which is a sensitive file/ ],
    [ rule       => qr/\A\s*This command requires approval/ ],
    [ rule       => qr/\A\s*This (?:Bash )?command contains multiple operations\. The following parts? requires? approval/ ],
    [ rule       => qr/\A\s*A [A-Za-z ]{1,40} in this command can't be checked before it runs/ ],
    [ rule       => qr/\A\s*\S+ (?:from|to) '[^\n]*?' was blocked by a deny rule/ ],
    [ user       => qr/\A\s*The user doesn't want to proceed with this tool use/ ],
    [ user       => qr/\A\s*Permission for this tool use[ ]was denied\. The tool use[ ]was rejected/ ],
);
# Words one of the texts above holds: a result row with none of them is not decoded.
our @DENIED_HINTS = ('denied', 'want to proceed', "haven't granted", '"reject"', 'sensitive file',
    'requires approval', "require\x20approval", "can't be checked", 'deny rule');
# Tools whose input holds file text: only their path is kept.
my %DENIED_PATH_ONLY = map { $_ => 1 } qw(Write Edit MultiEdit NotebookEdit);
our $DENIED_VALUE_MAX = 200;      # longer input values (a body, a description) are skipped
our $DENIED_TEXT_MAX = 2000;
our $DENIED_AGENT_FILES_MAX = 2000;

# _denied_class(row, tool_result text, results on the row) -> class | undef. The row's
# structured decision wins when present (one result on the row): `reject` by the user at the
# prompt is `user`, by the classifier `classifier`, by a hook nothing, else `rule`; `accept` is
# no denial whatever the text says. Without it, the text patterns decide.
sub _denied_class {
    my ($j, $t, $n) = @_;
    my $pd = $j->{permissionDecision};
    if ($n == 1 && ref $pd eq 'HASH' && defined $pd->{decision} && !ref $pd->{decision}) {
        return undef unless $pd->{decision} eq 'reject';
        my ($src, $why) = map { defined $_ && !ref $_ ? $_ : '' } $pd->{source}, $pd->{reasonType};
        return undef if $src eq 'hook' || $why eq 'hook';
        return 'user' if $src =~ /\Auser/;
        return 'classifier' if $why eq 'classifier';
        return 'rule';
    }
    return undef unless defined $t && !ref $t;
    for my $d (@DENIED) { return $d->[0] if $t =~ $d->[1] }
    return undef;
}

# denied_calls(path, sid) -> [{tool, class, epoch, text}] | undef (main transcript unreadable):
# the denied calls of the main transcript (sidechain rows included) and of the session's subagent
# and workflow agent transcripts (`<transcript or sid>/subagents/agent-*.jsonl`,
# `…/subagents/workflows/<run>/agent-*.jsonl`), oldest first, any session's rows of a file
# included (a copied denial counts: fail closed). `text` is the call's input words in memory only,
# for the approvals lint to tell which approval a denial covers; it is never logged or printed:
# the Bash command, the path of a Write, Edit, MultiEdit or NotebookEdit, else the input's scalar
# values up to $DENIED_VALUE_MAX characters each.
sub denied_calls {
    my ($path, $sid) = @_;
    return undef unless defined $path && -f $path && -r _;
    my $main = _denied_in_file($path);
    return undef unless $main;
    my @out = @$main;
    push @out, @{ _denied_in_file($_) || [] } for _denied_agent_files($path, $sid);
    my $i = 0;
    return [ map { $_->[1] } sort { ($a->[1]{epoch} // 0) <=> ($b->[1]{epoch} // 0) || $a->[0] <=> $b->[0] } map { [ $i++, $_ ] } @out ];
}

# The session's subagent and workflow agent transcripts (at most $DENIED_AGENT_FILES_MAX).
sub _denied_agent_files {
    my ($path, $sid) = @_;
    my $dir = util::dirname($path);
    (my $stem = util::basename($path)) =~ s/\.jsonl\z//;
    my @out;
    for my $base (grep { defined && $_ ne '' } $stem, $sid) {
        my $d = "$dir/$base/subagents";
        next unless -d $d;
        push @out, map { "$d/$_" } grep { /\Aagent-[A-Za-z0-9_-]+\.jsonl\z/ } util::list_dir($d);
        my $w = "$d/workflows";
        for my $run (grep { /\A[A-Za-z0-9_.-]+\z/ && !/\A\.\.?\z/ && -d "$w/$_" } util::list_dir($w)) {
            push @out, map { "$w/$run/$_" } grep { /\Aagent-[A-Za-z0-9_-]+\.jsonl\z/ } util::list_dir("$w/$run");
        }
        last if @out;
    }
    splice(@out, $DENIED_AGENT_FILES_MAX) if @out > $DENIED_AGENT_FILES_MAX;
    return @out;
}

# One transcript's denied calls. Two passes: the results are found by plain index first, so a
# transcript with no denial is read once without decoding.
sub _denied_in_file {
    my ($path) = @_;
    open(my $fh, '<:raw', $path) or return undef;
    my %res;
    while (my $line = <$fh>) {
        next unless index($line, '"tool_use_id"') >= 0 && grep { index($line, $_) >= 0 } @DENIED_HINTS;
        my $j = eval { jsonc::decode($line) };
        next unless ref $j eq 'HASH' && ($j->{type} // '') eq 'user';
        my $c = ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
        next unless ref $c eq 'ARRAY';
        my @tr = grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'tool_result' } @$c;
        for my $it (@tr) {
            my $id = $it->{tool_use_id};
            next unless defined $id && !ref $id && $id ne '';
            my $t = $it->{content};
            $t = join("\n", map { $_->{text} // '' } grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'text' } @$t) if ref $t eq 'ARRAY';
            my $class = _denied_class($j, $t, scalar @tr);
            $res{$id} = { class => $class, epoch => _row_epoch($j) } if defined $class;
        }
    }
    unless (%res) { close $fh; return [] }
    seek($fh, 0, 0);
    my @out;
    while (my $line = <$fh>) {
        next unless index($line, '"tool_use"') >= 0 && grep { index($line, $_) >= 0 } keys %res;
        my $j = eval { jsonc::decode($line) };
        next unless ref $j eq 'HASH' && ($j->{type} // '') eq 'assistant';
        my $c = ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
        next unless ref $c eq 'ARRAY';
        for my $it (@$c) {
            next unless ref $it eq 'HASH' && ($it->{type} // '') eq 'tool_use';
            my $id = $it->{id};
            next unless defined $id && !ref $id && $res{$id};
            my $tool = $it->{name};
            next unless defined $tool && !ref $tool && $tool ne '';
            my $r = delete $res{$id};
            push @out, { tool => $tool, class => $r->{class}, epoch => $r->{epoch} // _row_epoch($j),
                         text => _denied_text($tool, $it->{input}) };
        }
    }
    close $fh;
    return \@out;
}

sub _denied_text {
    my ($tool, $in) = @_;
    my $t;
    if (ref $in ne 'HASH') { $t = defined $in && !ref $in ? $in : '' }
    elsif ($tool eq 'Bash') { $t = defined $in->{command} && !ref $in->{command} ? $in->{command} : '' }
    elsif ($DENIED_PATH_ONLY{$tool}) {
        $t = join(' ', grep { defined && !ref } $in->{file_path}, $in->{notebook_path});
    } else {
        my @v;
        my $walk;
        $walk = sub {
            my ($x, $depth) = @_;
            return if $depth > 3;
            if (ref $x eq 'HASH') { $walk->($x->{$_}, $depth + 1) for sort keys %$x }
            elsif (ref $x eq 'ARRAY') { $walk->($_, $depth + 1) for @$x }
            elsif (defined $x && !ref $x && length($x) <= $DENIED_VALUE_MAX) { push @v, $x }
        };
        $walk->($in, 0);
        undef $walk;
        $t = join(' ', @v);
    }
    $t = substr($t, 0, $DENIED_TEXT_MAX) if length($t) > $DENIED_TEXT_MAX;
    return $t;
}

# subagent_files(main transcript path, sid) -> [{path, agent_id}]
sub subagent_files {
    my ($path, $sid) = @_;
    return [] unless defined $path && $path ne '';
    my $dir = util::dirname($path);
    my $stem = util::basename($path);
    $stem =~ s/\.jsonl$//;
    my @out;
    for my $base (grep { defined } ($stem, $sid)) {
        my $d = "$dir/$base/subagents";
        next unless -d $d;
        for my $f (util::list_dir($d)) {
            next unless $f =~ /^agent-([A-Za-z0-9_-]+)\.jsonl$/;
            push @out, { path => "$d/$f", agent_id => $1 };
        }
        last if @out;
    }
    return \@out;
}

# Temp paths cited in the last 5 MB of a transcript (sweep scope).
# 0.1.3 hook speed: no match spans a delimiter, so the tail is read one delimiter-free word at a
# time (a streaming match: no list of every word, so memory stays at the tail's size) and only
# the words that hold an anchor are matched, the tasks/*.output form from the word's start (\A)
# or right after the previous match (\G). One pattern over the whole tail tried that form from
# every position of a long word (an image's base64, a minified blob) to its end: quadratic,
# about 86 s on a 41 MB transcript's 5 MB tail with no paths.jsonl, past every hook's timeout.
# Same paths, same order.
sub temp_paths {
    my ($path, $tmpdir) = @_;
    return [] unless defined $path && -f $path;
    my $tail = util::read_tail($path, 5 * 1024 * 1024) // return [];
    my %seen;
    my @out;
    while ($tail =~ /([^\s"'<>\\|;&\x60]+)/g) {
        my $w = $1;
        next unless index($w, '/tmp/') >= 0 || index($w, '/var/folders/') >= 0 || index($w, '/tasks/') >= 0;
        while ($w =~ m{((?:/private)?/(?:tmp|var/folders)/[^\s"'<>\\|;&\x60]+|(?:\A|\G)[^\s"'<>\\|;&\x60]*/tasks/[A-Za-z0-9_.-]+\.output)}g) {
            my $p = $1;
            $p =~ s/[),.:]+$//;
            next if $seen{$p}++;
            push @out, $p;
        }
    }
    if (defined $tmpdir && $tmpdir =~ m{^/.+}) {
        my $t = $tmpdir;
        $t =~ s{/+$}{};
        while ($tail =~ m{(\Q$t\E/[^\s"'<>\\|;&\x60]+)}g) {
            my $p = $1;
            $p =~ s/[),.:]+$//;
            next if $seen{$p}++;
            push @out, $p;
        }
    }
    return \@out;
}

1;
