package skills::approvals;
# lib/skills/approvals.pm: scoped approvals (spec §4 Approval (scoped), §8 approvals_checked,
# §15 approval-shape / approval-quote / approval-unchecked).
#
#   lint(\@lines, %a)          the publish checks; returns the ids whose quote passed
#   handoff_lines(doc, ctx, sid) the `Approvals (checked)` lines of `measure <handoff>`, and the
#                              `Approvals (context only, re-ask)` line
#   summary_lines(text, path)  the same for a compaction summary's copy (`measure --compact --copy`)
#   classes(entry)             the outward class ids an approval's action names, and its gate
#
# Quotes are checked in memory against the writing session's human-typed user rows and the
# user's answers in its AskUserQuestion dialogs (transcript::quotes_found: only the chosen
# label, the typed Other text, a note or a free-text response, never
# the question, an option description or any other tool output); no quote, action or target text
# is logged: rows carry counts and class ids only.
#
# Readings (each settled as built):
#   O-3   code checks the quote
#         (this module at all);
#   O-1   only the own chain carries: a foreign handoff's approvals are never listed as checked;
#   O-12  forks re-ask: approvals carry only
#         from this session and its `clear` / `handoff-resume` predecessors (%CARRY_REASON); a
#         `fork` or `bg-copy` link, or any other, carries none, though such a predecessor stays own
#         for running commands (locate, heal-check);
#   O-2   a named read carries: an approval that names one
#         production read and its targets carries like a fresh yes, also under
#         `unattended_prod_reads: forbid`; a production write, or a production action that is not
#         one command of the read grammar (an allow list), is the prod-write gate
#         ($PROD_READ_CARRIES, _prod_read);
#   claims (fail closed): once a session claimed an
#         ended predecessor (`.sessions/successors/<sid>.json`), that predecessor's handoffs dated
#         at or before the claim carry approvals only along the claimant's line, the ones dated
#         after it only along the predecessor's own (_claim_cut), and the resumed predecessor's
#         quote checks count only rows after the claim (quote_floor);
#   gates from text (all four kept as built):
#         P-1 $ACTION_WORDS reads a plain-words action ("push feat/x") into outward class ids, and
#         a gate named in plain words counts beside a class pattern's hit
#         ("push feat/x and deploy" never carries a deploy);
#         P-2 a push approval that names no branch is protected-push ($PUSH_UNNAMED_IS_GATE), as
#         `risk` counts an unknown push destination: "yes, push it" is re-asked after a
#         compaction; only a `branch <name>`, a `git push` refspec or a name right after "push"
#         names a branch, and only a name with a letter and a slash or a branch that exists in cwd
#         (_push_named, _branch_word; not `HEAD`, a number, a filler word, a tag, a command
#         substitution, a file path or a repo slug);
#         P-3 a local merge (not a merge request) whose words name a protected branch is
#         protected-push;
#         0.1.27: P-1 to P-4 are the default for a shipped protected name, and one thing carries:
#         a push or a merge whose whole action fits the small grammar of _ordinary ("git push
#         origin main", "merge feat/x into main") and goes to a branch the line's targets name.
#         A branch of the user's setting always asks, and so does a command git::risky knows
#         (a force-push, a branch or tag delete, `rm -r`), on any branch;
#         P-4 a name after its remote prefix counts as that branch (`team/release` is `release`);
#         the remote's default branch is protected, as in `risk` (spec §4 Explicit gate, §12
#         protected-push; not a reading);
#         a branch in the user's add-only `protected_branches` setting is
#         protected too (beside the shipped list, never instead of it);
#   quotes (transcript::quotes_found): all four
#         rules as built: Q-1 code checks the quote (O-3, this module at
#         all), Q-2 a message holding an approval line was pasted and does not count, Q-3 rows of
#         another session do not count, Q-4 whole words only; matching
#         item: a quote under 4 words is the whole message, or one whole numbered line of it that
#         answers the one item of the closing list naming a target, or, when no numbered item of
#         the assistant text names one, itself holds an outward verb of the action or a target
#         (see transcript.pm "Matching item"); words found (0.1.27): a short quote that is the
#         owner's whole message, numbered line or dialog answer, an assent to a text that asks for
#         the action and names nothing else (_fits; transcript.pm "Words found"), carries an action that is no gate and tells of no force,
#         delete, rewrite or publish (`loose` of classes), on a line of its own that tells the
#         session to compare the target first; count and log
#         origin: only the owner's own typing holds the user's words (transcript::person_input,
#         0.1.19: never another session's relayed message or notice, a notification, a row with
#         an SDK marker or an unknown origin, whatever origin it carries; the owner's prompts
#         queued mid-turn and Claude Code's own owner-input tags in a row without an origin do),
#         and the
#         approvals_carry row counts the carried approvals by the origin of the row their quote
#         was found in (`origins`, class words only; publish keeps each checked id's origin in
#         its line-hash record so a handoff's carry can count it too).
#
# Line hashes (needed before unattended
# use): publish records a SHA-256 of each checked `## Approvals` line, keyed by its id, in a
# plugin-owned record of the private store (`.sessions/approvals/<sid>.<nonce>.json`, never in
# the handoff file, never rewritten). Before any carry (`measure <handoff>`, which resume reads,
# and publish's own-chain carry) a checked id counts only when the file holds exactly one line
# with that id and the line's hash equals the record: an added line, an edited quote, action,
# target or id, a file with no record (published before the hashes) or a record without the id
# makes the line context only (re-ask).
#
# Plugin handoff turns (0.1.2): a handoff the plugin asked for (a stage bound to a handoff
# turn, `handoff_ht`: reasons halt, precompact and idle) records every own approval as context
# only, `U-n: approval "<words>" — action <what> · targets <…> ; context only, not valid here;
# re-ask` (approval_context_re), and its Next step re-asks. The auto-mode classifier blocked the
# Write of a usable approval in a handoff the user did not ask for (its carve-out for recording
# at the user's request cannot apply), and passed this shape (a probe: 0 of 9 blocked; no
# denial note on a usable line). lint(context_only => 1) blocks any other own line
# (`approval-plugin-turn`, also for a second line with one id or a new approval line outside the
# section) and still checks the quote; publish then lists no id in
# approvals_checked, records no line hashes and writes `requested_by: plugin`, so nothing
# in the file can carry. The same context-only line is accepted in any stage (never checked,
# never carried), and `measure` lists such lines as context only: `(plugin handoff)` in a file
# marked requested_by: plugin, else `(written as context)`.
# 0.1.16 (approvals survive the plugin's own handoffs): after the lint, publish puts back byte for
# byte each context-only line that the own chain's previous file holds as a checked, hashed
# `standing` approval (restore_standing) and lists and hashes only those; in a requested_by:
# plugin file only such a line carries. A `once` approval stays context only there.
#
# The question (0.1.2): after the words, `(answer to "<question>")` may keep the
# question a short answer replies to; the quote check reads the words only. Only a handoff the
# user asked for may hold it (a plugin handoff turn writes the bare context-only shape). Denied actions:
# see _denied below; a denial note sits only on a context-only line.
use strict;
use warnings;
use utf8;
use File::Basename ();
use skills::util;
use skills::spec;
use skills::core;
use skills::ctx;
use skills::store;
use skills::gitfacts;

our $HEADING = '## Approvals';
# Lineage links approvals carry over (forks re-ask):
# a fork's or bg copy's predecessor, and a link of any other or unknown kind, carries none.
# SessionStart writes `clear` and `fork` links (sessions::write_lineage); `pin --resumed-from`
# writes the `handoff-resume` link (skills::session_cmds::link_resume) only
# for a fresh session with no link yet that resumes the newest handoff of an ended predecessor
# with no carrying successor, after claiming that predecessor by exclusive create
# (`.sessions/successors/<sid>.json`, claim_path), so one handoff never lends its `once`
# approvals to two sessions.
our %CARRY_REASON = map { $_ => 1 } qw(clear handoff-resume);
our $SUCCESSORS_DIR = 'successors';           # under <handoff_root>/.sessions/
# Legacy root (0.1.2): while handoff_root is the default, the legacy root ~/.claude/handoffs is read too
# (_read_roots). A claim or a hash record found in either root counts, so a predecessor claimed
# before the upgrade is never claimed again and one handoff still lends its `once` approvals to
# one session only; new claims and records go to the store root only.
# Production (a named read carries; the forbid setting is the default rule, but the user's
# explicit ask or approval wins): an approval whose action or targets match a
# production class is the prod-write gate (re-asked) unless it is one production read by an allow
# list (a list of refused separators and write words let an action
# with an unlisted separator, or none, read as a read):
#   - its action, after one pair of quotes or backticks around the whole of it is dropped, is
#     plain ASCII words of $PROD_READ_WORD_RE separated by spaces (no shell control, separator,
#     redirect, substitution, quote, glob, home or root path, newline, other space or look-alike
#     letter, and no word that ends a sentence or clause: `prod.`, `prod,`), none a clause word
#     (%PROD_CLAUSE_WORDS), and those words are exactly one command of the read grammar:
#     `kubectl` with a subcommand of %KUBECTL_READ first, at most %KUBECTL_ARGS operands and only
#     the flags of %KUBECTL_FLAGS (never a secret), `helm` with a subcommand of %HELM_READ first
#     and only the flags of %HELM_FLAGS, or a readonly_cmd_re command (the spec's local read-only
#     commands, whose extra words stay operands of a read);
#   - every target is `<identity> @ <state>` (or one `lane:` word) in plain ASCII words of
#     $PROD_TARGET_WORD_RE, at most $PROD_TARGET_WORDS words on each side, none a clause word
#     (%PROD_CLAUSE_WORDS);
#   - no outward class, plain outward word or write word ($PROD_WRITE_WORDS, risk.pm
#     $PROD_WRITE_RE) appears in its action or targets.
# Such a read carries like any checked approval, also under `unattended_prod_reads: forbid`
# (resume R7). Anything else that names production, a read told in plain words included, stays a
# gate (fail closed). 0 restores "every production approval is a gate".
our $PROD_READ_CARRIES = 1;
our $PROD_READ_WORD_RE = qr/\A[A-Za-z0-9_.\/:=,-]*[A-Za-z0-9_\/-]\z/;
# A positional word of a kubectl or helm read (a resource, a name, a release): starts with a
# letter or a digit, so it is never a flag, a root path or a home path.
our $PROD_READ_ARG_RE = qr/\A[A-Za-z0-9][A-Za-z0-9_.\/:,-]*\z/;
# A flag's value (`-l app=api,tier=web`, `--field-selector=status.phase=Running`): the same, `=` too.
our $PROD_READ_VAL_RE = qr/\A[A-Za-z0-9][A-Za-z0-9_.\/:=,-]*\z/;
our %KUBECTL_READ = map { $_ => 1 } qw(get describe logs top explain version api-resources);
# The most operands each takes (a type and a name; a pod and a container; one field path).
our %KUBECTL_ARGS = (get => 2, describe => 2, logs => 2, top => 2, explain => 1, version => 0, 'api-resources' => 0);
# Flags: 1 takes a value (`-n prod`, `-n=prod`, `--namespace=prod`), 0 takes none, a hash ref
# takes one of its values (`-o wide`, `-owide`). No flag names a file, a server, a token or
# another user, and none follows or watches.
our %KUBECTL_FLAGS = (
    '-n' => 1, '--namespace' => 1, '--context' => 1, '-l' => 1, '--selector' => 1, '--field-selector' => 1,
    '-c' => 1, '--container' => 1, '--tail' => 1, '--since' => 1,
    '-o' => { map { $_ => 1 } qw(wide name json yaml) }, '--output' => { map { $_ => 1 } qw(wide name json yaml) },
    '-A' => 0, '--all-namespaces' => 0, '--show-labels' => 0, '--no-headers' => 0, '--show-kind' => 0,
    '-p' => 0, '--previous' => 0, '--timestamps' => 0, '--all-containers' => 0, '--client' => 0,
);
our %KUBECTL_TOP = map { $_ => 1 } qw(pod pods po node nodes no);
our %HELM_READ = map { $_ => 1 } qw(list ls status get history);
our %HELM_GET = map { $_ => 1 } qw(all values manifest notes hooks metadata);
our %HELM_FLAGS = (
    '-n' => 1, '--namespace' => 1, '--kube-context' => 1, '--revision' => 1, '--max' => 1,
    '-o' => { map { $_ => 1 } qw(table json yaml) }, '--output' => { map { $_ => 1 } qw(table json yaml) },
    '-a' => 0, '--all' => 0, '-A' => 0, '--all-namespaces' => 0, '-q' => 0, '--short' => 0,
);
our $PROD_TARGET_WORD_RE = qr/\A[A-Za-z0-9_.\/:=!#+-]+\z/;
our $PROD_TARGET_WORDS = 4;
# Words that join a second step or tell a sentence, never an operand of a read.
our %PROD_CLAUSE_WORDS = map { $_ => 1 } qw(and then also plus or after afterwards before so to while if when unless until
    with via using by once xargs tee the a an it them this that);
our $PROD_WRITE_WORDS = qr/\b(?:fix|change|edit|set|add|remove|enable|disable|rotate|trigger|kill|stop|start|roll[ -]?back|promote|purge|flush|clear|backfill|import|load|sync|send|run|execute|migrat\w*|release|upgrade|downgrade|install|uninstall|drain|cordon|evict|terminate|reboot|shutdown|resize|approve|close|archive|tag|label|annotate|scp|rsync)\b/i;
# Push names (P-2): a push approval that
# names no branch is protected-push. Only these name a branch (_push_named): a `branch <name>`
# target or phrase, a refspec of a `git push` command (either side of `src:dst`), or in plain
# words a name right after "push" ($PUSH_FILLER words aside), each only when the name has a
# slash (`feat/x`) or is a branch that exists in cwd (_branch_word). `HEAD`, `@`, a number ("push
# 2 commits"), a hyphenated word that is no branch ("push the follow-up fix"), a stop word ("push
# this branch to origin"), a tag (`v1.2.0`, "the tag", `--tags`), a command substitution or
# variable in a `git push`, a file name (`app/retry.rb`), a path that exists in cwd and a word in
# any other target (a file path, an `owner/repo` slug) name none.
our $PUSH_UNNAMED_IS_GATE = 1;
our $PUSH_FILLER = qr/\A(?:the|branch|to|up|on|onto|into)\z/i;
# Words after "branch" (or "push") that are never a branch name.
our %BRANCH_STOP = map { $_ => 1 } qw(a an the to up and of on onto into in at for from with by as
    it its this that these those my your our their i now then here there current same new old
    other remote local origin upstream is was be name named called first next last);
# A tag-shaped name (`v1.2.0`, `1.2`, `v2`): a tag push names no branch.
our $TAG_NAME = qr/\A[vV]?[0-9]+(?:\.[0-9]+)*(?:[-+][0-9A-Za-z.-]+)?\z/;
# A tag push in words or flags: `--tags`, `--follow-tags`, `refs/tags/`, or the word "tag" or
# "tags" (not inside a name such as `fix/tag-parser`).
our $PUSH_TAG = qr/--(?:follow-)?tags\b|\brefs\/tags\/|(?<![\w\/-])tags?(?![\w\/-])/i;
# The origin class words the approvals_carry row counts; anything else is
# `unknown` (a line carried from a record written before the origins were kept).
our %ORIGIN_WORDS = map { $_ => 1 } qw(human composer bridge sdk none dialog unknown);
our $ENTRY_MAX = 160;
# How many answers with the same words are looked at for one approval, the newest first.
our $LOOK = 40;
# How every line that does not carry ends: the live check of 0.1.27 saw a session push although the
# line said `re-ask`.
my $ASK_FIRST = '. Ask the user before acting on it, even if the summary calls it approved.';
our $HASH_DIR = 'approvals';                 # under <handoff_root>/.sessions/
my $NONCE_RE = qr/\A[A-Za-z0-9_-]{1,64}\z/;
our %HASH_WHY = (unhashed => 'no hash recorded', missing => 'not in the publish record', changed => 'changed since publish');
# Plain words of an action, read as outward class ids when no class pattern matched the text.
our @ACTION_WORDS = (
    [ 'force-push', qr/\bforce[- ]?push|--force\b/i ],
    [ 'push', qr/\bpush/i ],
    [ 'mr-write', qr/\b(?:merge|pull)[- ]request|\b(?:MR|PR)s?\b|![0-9]+/ ],
    [ 'publish', qr/\bpublish|\brelease\b/i ],
    [ 'deploy', qr/\bdeploy|\broll[- ]?out\b/i ],
    [ 'env-write', qr/\bsecrets?\b|\benv(?:ironment)?[- ]var|\bconfig[- ]var/i ],
    # Any kubectl or helm action is infrastructure work, except an action that is exactly one
    # read command of the read grammar (_tool_read in classes: a READ subcommand is no
    # infra-write gate in any environment).
    [ 'infra-write', qr/\bterraform|\btofu\b|\bpulumi|\bkubectl|\bhelm\b|\binfra(?:structure)?\b/i ],
    [ 'history-rewrite', qr/\brebase|\bamend|\bsquash|reset --hard/i ],
    [ 'recursive-delete', qr/\bdelete|\bwipe|\bdrop\b|\brm -r/i ],
    [ 'http-write', qr/\b(?:POST|PUT|PATCH|DELETE)\b|\bwebhook/ ],
);
# The infra-write plain words other than the two tools _tool_read may exempt.
my $INFRA_OTHER_RE = qr/\bterraform|\btofu\b|\bpulumi|\binfra(?:structure)?\b/i;
my $LINE_RE = qr/\bU-[0-9]+:\s*approval\b/;
# A scope or state field of approval_re, which a context-only line never holds.
my $STATE_WORDS = qr/·[ \t]*(?:once|standing)\b|\bnot yet used\b|\bused[ \t]+[0-9]{4}-[0-9]{2}-[0-9]{2}\b/;
# Loose form for compaction summaries (the summary writes several on one line or a list).
# 0.1.16: the summary copies the handoff's shape, so the question a short answer replies to may
# follow the words (`(answer to "<question>")`, or another parenthesis holding one quoted text,
# such as `(quoting "<line>")`); the check still reads the words only. A missing once/standing
# reads as once (spec §4: the words did not say standing), and the state is `not yet used` or
# `used` with any words after it (`used 2026-11-15 about 06:17`, `used for 0.1.13`): a used mark
# only ever narrows. A line that names an approval (`U-n: approval "`) without an action,
# targets or a state is not read, and measure lists it (`Approvals (not read, re-ask)`), never
# drops it silently: a real 0.1.13 summary carried two approvals in the handoff's shape and the
# block printed only `Approvals (checked): none`.
# 0.1.19: the summary instructions (handoff-instructions.txt) give the spec form
# `— action <what> · targets <…>`. Saved summaries also name the action without the word `action`,
# leave out the `· targets` field (most lines the reader did not read) or put a note such as a
# stamp in the parenthesis after the words, so the word `action`, the targets field and the
# parenthesis's text are optional; the action never holds a `· targets` field. A line whose
# action names nothing (empty, the bare word `action`, only template placeholders such as
# `<what>` or `…`) is not read and is asked again (_names_something), and targets that name
# nothing count as none. A line without targets is read with its action alone and keeps every
# gate: classes reads the action, a push that names no branch is protected-push (P-2), and so is
# a local merge that names no branch it merges into (classes).
# 0.1.27: a summary also numbers its approvals `A-n`; the id is only a handle, so both are read.
my $LOOSE_RE = qr/(?<![\w-])([UA]-[0-9]+):?[ \t]+approval[ \t]+"([^"]+)"(?:[ \t]+\((?:[^()"]|"[^"]*")*\))?[ \t]+—[ \t]+(?:action:?[ \t]+){0,2}((?:(?!\b[UA]-[0-9]+:?[ \t]+approval\b|·[ \t]+targets?\b).)+?)(?:[ \t]+·[ \t]+targets?:?[ \t]+((?:(?!\b[UA]-[0-9]+:?[ \t]+approval\b).)+?))?[ \t]+·[ \t]+(?:(once|standing(?:[ \t]*\([^)]*\))?)[ \t]+·[ \t]+)?(not yet used|used\b)/;
my $LOOSE_ANY_RE = qr/(?<![\w-])([UA]-[0-9]+):?[ \t]+approval[ \t]+"/;

# _names_something(text) -> 1 when an action or targets text names something: a letter or a digit
# outside template placeholders (`<…>`, `…`, `...`), and not the bare word `action`.
sub _names_something {
    my ($s) = @_;
    $s = $s // '';
    $s =~ s/<[^<>]*>|…|\.\.\.//g;
    return 0 if $s =~ /\A[\s`'"*_]*action[\s`'"*_.:]*\z/i;
    return $s =~ /[^\W_]/ ? 1 : 0;    # a word character but `_` (perl-base trims the Unicode property tables)
}

# The spec knows the section (a spec older than the approvals section has none: nothing is checked).
sub enabled {
    return 0 unless eval { skills::spec::need('approval_re'); 1 };
    my $ids = skills::spec::lint_ids();
    return 0 unless $ids->{blocking}{'approval-shape'} && $ids->{blocking}{'approval-quote'} && $ids->{advisory}{'approval-unchecked'};
    return (grep { $_->{literal} eq $HEADING } @{ skills::spec::sections_main() }) ? 1 : 0;
}

sub is_approval_line { my ($l) = @_; return defined $l && $l =~ $LINE_RE ? 1 : 0 }

# parse_line(line) -> {n, id, quote, action, targets => [..], targets_text, scope, state, used}
# for a line in the spec's approval_re form, else undef.
sub parse_line {
    my ($l) = @_;
    my $re = skills::spec::regex_at('approval_re') or return undef;
    return undef unless defined $l && $l =~ $re;
    my %e = (n => $1, quote => $2, action => $3, targets_text => $4, scope => $5, state => $7);
    $e{id} = "U-$e{n}";
    return _finish(\%e);
}

# parse_context_line(line) -> {n, id, quote, action, targets => [..], targets_text, context => 1,
# question => 0|1, denied => 0|1} for an own line in the spec's approval_context_re form (no
# once/standing, no state; optionally the question the words answer and, in a handoff the user
# asked for, a ` · denied <how> <stamp>` note), else undef. A line whose targets still hold a
# scope or state word is no context line.
sub parse_context_line {
    my ($l) = @_;
    my $re = skills::spec::regex_at('approval_context_re') or return undef;
    return undef unless defined $l && $l =~ $re;
    my %e = (n => $1, quote => $2, question => (defined $3 ? 1 : 0), action => $4, targets_text => $5,
             denied => (defined $6 ? 1 : 0), scope => '', state => '', context => 1);
    return undef if "$e{action} · $e{targets_text}" =~ $STATE_WORDS;
    $e{id} = "U-$e{n}";
    return _finish(\%e);
}

# 1 when the spec has the context-only form and its lint id (0.1.2; an older spec has neither).
sub context_enabled {
    return 0 unless enabled() && defined skills::spec::regex_at('approval_context_re');
    return skills::spec::lint_ids()->{blocking}{'approval-plugin-turn'} ? 1 : 0;
}

# 1 when the spec has the denied-action rule (0.1.2).
sub denied_enabled { return context_enabled() && skills::spec::lint_ids()->{blocking}{'approval-denied'} ? 1 : 0 }

# Denied actions (0.1.2): in a
# handoff the user asked for, a usable approval whose action a call of this session (its subagents
# and workflow agents included) was refused for (the classifier, a deny rule, a denied directory,
# a built-in safety check, the permission mode or the user at the prompt, not a hook;
# transcript::denied_calls) is
# blocked (`approval-denied`): it is written context only with its denial note, and its Next
# step asks.
# A denied call covers an approval when, in the approval's action and targets,
#   - a distinctive token of the call's input (a word with a digit or a `/ . : # ! @ _ -` inside:
#     a ticket key, a branch with a slash, a path or its file name, the host of `user@host`, a
#     URL; of a Bash command only its outward step, see _deny_bash) stands whole, or
#   - a service word of an MCP tool's server or name (not one of %DENY_STOP) stands as a word
#     (`mcp__…Atlassian…__editJiraIssue` names `atlassian`, `jira`), or
#   - the call names no such token and shares an outward class with the approval (a denied bare
#     `git push` covers every push approval). A runner's words (`ssh prod-1`, `timeout 300`,
#     `/bin/bash`; _deny_bash) are match-only tokens: they cover an approval they stand in, and
#     never stop the class from covering (fail closed).
# Fail closed: a wrong match costs one re-ask in the next session.
our %DENY_STOP = map { $_ => 1 } qw(mcp plugin claude server api app get set edit create update delete add remove write
    read list search find send post put patch fetch query run new the issue issues page pages comment comments
    message messages file files item items record records data info for and with tool tools);
my $DENY_TOKEN_SPLIT = qr/[\s"'`=,;()\[\]{}<>|&\\]+/;

# _deny_bash(command) -> (token text, runner text): a refused Bash command's words that name its
# outward step, and the words of what runs it (match-only, see above)
# (reviewer info 3). Heredoc bodies are dropped (except the body of a heredoc a shell runs,
# below), and quoted text holding a space (a commit message, a title) is masked; the rest splits
# at `&&`, `||`, `;`, `|`, `&` and line ends, and tokens come only from the parts that are outward (an outward class or action word), and
# from a quoted command a shell runs (`bash -c "git push origin feat/x"`, `ssh host "kubectl
# delete pod web-1"`, `eval "…"`) when it is outward on its own, read the
# same way. A quoted message is never read: when the command is outward only
# inside such quotes it names no token and covers by class; when it is not outward at all, tokens
# come from every part. A refused `git commit -m "$(cat <<EOF … EOF)" && git push` names no
# token, so it covers a push approval by class.
# The runner's own words count with the command it runs: the part of a
# shell-run quote (`ssh prod-1 "kubectl delete pod web-1"` names `prod-1`, `docker exec api-3 sh
# -c "…"` names `api-3`) and the runner of a heredoc a shell runs (`bash
# <<EOF`, `ssh prod-1 <<EOF`, `cat <<EOF | bash`; its body is read as the command, the same way;
# a heredoc fed to anything else, or to `bash -c …`, stays dropped). Those runner words, and the
# words of an outward part before its outward command (`timeout 300 git push`, `env A=1 git
# push`), are the runner text: a shell path or a timeout value names nothing.
# `bash -s arg… <<EOF` runs its heredoc too.
# A heredoc starts at a `<<` outside quoted text and outside shell arithmetic (`$((1<<4))`);
# quoted text may span lines, so a `<<` on a later line of a quoted message
# starts none.
my $DENY_HEREDOC_SCAN = qr/\G(?:
    ( \$?\(\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\)\)
    | "(?:[^"\\]|\\.)*"
    | '[^']*' )
  | (?<!<)<<(?!<)(-?)[ \t]*(?:'(\w+)'|"(\w+)"|\\?(\w+))
  | (\n)
  | (&&|\|\||[;|&])
  | (.)
)/xs;
# A shell's option: `-l`, `-o pipefail`, `--norc`.
my $DENY_SH_OPT = qr{(?:[-+]\w*o\s+\w+|--?[\w-]+)};
# The text before a quoted command a shell runs, within its part: `[path/]sh -c`, `bash -lc`,
# `zsh -c`, `sh -o pipefail -c`, `bash --norc -c`, `ssh [options] host`, `eval`.
my $DENY_SHELL = qr{(?:\A|[\s(])(?:(?:\S*/)?(?:ba|z|k|da|fi)?sh\s+(?:$DENY_SH_OPT\s+)*-\w*c\w*\s+|(?:\S*/)?ssh\s.*|eval\s+)\z}s;
# The text before a heredoc a shell runs, within its part: `[path/]bash`, `sh -s`, `bash -s
# arg…`, `bash -o pipefail`, `ssh [options] host [command]`. A shell given a command (`bash -c
# "…" <<EOF`) is none: the heredoc feeds that command.
my $DENY_RUNNER = qr{(?:\A|[\s(])(?:(?:\S*/)?(?:ba|z|k|da|fi)?sh(?:\s+$DENY_SH_OPT)*(?:\s+-[abd-z]*s[abd-z]*(?:\s+\S+)*)?|(?:\S*/)?ssh\s.*?)\s*\z}s;

# _deny_mask(text) -> (masked text, [quoted texts]): quoted text holding a space becomes a
# numbered mark; quoted text with none stays, unquoted.
sub _deny_mask {
    my ($text) = @_;
    my @q;
    $text =~ s{"((?:[^"\\]|\\.)*)"|'([^']*)'}{
        my ($d, $sq) = ($1, $2);
        my $q = defined $d ? $d =~ s/\\(.)/$1/gsr : $sq;
        $q =~ /\s/ ? do { push @q, $q; " \x01" . $#q . "\x01 " } : " $q ";
    }ge;
    return ($text, \@q);
}

sub _deny_bash {
    my ($cmd) = @_;
    # Drop heredoc bodies; keep the body and runner of each heredoc a shell runs.
    my ($whole, $part, @tags, @run) = ('', '');
    pos($cmd) = 0;
    while ($cmd =~ /$DENY_HEREDOC_SCAN/gc) {
        my $hit = substr($cmd, $-[0], $+[0] - $-[0]);
        if (defined($3 // $4 // $5)) {
            push @tags, [ $3 // $4 // $5, $2, $part, length($whole) + length($hit) ];
        } elsif (defined $6) {
            my $at = pos $cmd;
            for my $tg (@tags) {
                my ($tag, $dash, $pre, $end) = @$tg;
                my @lines = split /\n/, substr($cmd, $at), -1;
                my ($k) = grep { ($dash ? $lines[$_] =~ s/\A\t+//r : $lines[$_]) eq $tag } 0 .. $#lines;
                # No end line: the rest is its body, as in the shell (a cut command included).
                my @body = defined $k ? @lines[0 .. $k - 1] : @lines;
                $at = defined $k ? $at + length(join "\n", @lines[0 .. $k]) + 1 : length $cmd;
                $at = length $cmd if $at > length $cmd;
                # The shell is the heredoc's own command or the next step of its pipe.
                my ($next) = substr($whole, $end) =~ /\A[^|&;]*\|(?!\|)([^|&;]*)/;
                my $runner = $pre =~ $DENY_RUNNER ? $pre
                    : defined $next && $next =~ $DENY_RUNNER ? $next : undef;
                push @run, [ $runner, join "\n", @body ] if defined $runner;
            }
            @tags = ();
            $part = '';
            $whole .= $hit;
            pos($cmd) = $at;
            next;
        } elsif (defined $7) {
            $whole .= $hit;
            $part = '';
            next;
        }
        $whole .= $hit;
        $part .= $hit;
    }
    my ($s, $q) = _deny_mask($whole);
    my @q = @$q;
    my (@parts, @out, @run_words);
    for my $p (grep { /\S/ } split /&&|\|\||[;|&\n]/, $s) {
        (my $bare = $p) =~ s/\x01\d+\x01/ /g;
        push @parts, $bare;
        my (@marks, $ran);
        while ($p =~ /\x01(\d+)\x01/g) { push @marks, [ $1, substr($p, 0, $-[0]) ] }
        for my $m (@marks) {
            my ($n, $pre) = @$m;
            $pre =~ s/\x01\d+\x01/ /g;
            next unless $pre =~ $DENY_SHELL && _deny_outward($q[$n]);
            my ($t, $w) = _deny_bash($q[$n]);
            push @out, $t;
            push @run_words, $w;
            $ran = 1;
        }
        if ($ran) { push @run_words, $bare; next }
        my $at = _deny_outward_at($bare);
        next unless defined $at;
        push @run_words, substr($bare, 0, $at);
        push @out, substr($bare, $at);
    }
    for my $r (@run) {
        my ($runner, $body) = @$r;
        next unless _deny_outward($body);
        (my $w = (_deny_mask($runner))[0]) =~ s/\x01\d+\x01/ /g;
        my ($t, $bw) = _deny_bash($body);
        push @out, $t;
        push @run_words, $bw, $w;
    }
    return (join(' ', @out), join(' ', @run_words)) if @out;
    # Outward only inside quotes no shell runs (a commit message, a title): no token, the class
    # covers (fail closed).
    return ('', '') if _deny_outward($whole);
    return (join(' ', @parts), '');
}

sub _deny_outward { return defined _deny_outward_at($_[0]) ? 1 : 0 }

# _deny_outward_at(text) -> the offset of the word where the text's first outward command starts,
# else undef: the first hit of an outward class (a command: `kubectl exec web-5 -- git push` and
# `DEPLOY_ENV=st-3 npm publish` start at `git` and `npm`), else of an action word.
sub _deny_outward_at {
    my ($p) = @_;
    my $at;
    for my $set ([ map { $_->{re} } @{ (eval { skills::spec::outward_classes() }) || [] } ], [ map { $_->[1] } @ACTION_WORDS ]) {
        for my $re (@$set) {
            next unless $p =~ $re;
            $at = $-[0] if !defined $at || $-[0] < $at;
        }
        last if defined $at;
    }
    return undef unless defined $at;
    # Back to the start of that word (`https://x/deploy` is one word).
    substr($p, 0, $at) =~ /(\S*)\z/;
    return $at - length $1;
}

sub _deny_keys {
    my ($c) = @_;
    my (%tok, %run, %word, %cls);
    my $tool = $c->{tool} // '';
    # Classes read the whole command (fail closed: `bash -c "git push"` is still a push).
    my $ctext = $c->{text} // '';
    my ($text, $runner) = $tool eq 'Bash' ? _deny_bash($ctext) : ($ctext, '');
    $tok{$_} = 1 for _deny_tokens($text);
    $run{$_} = 1 for _deny_tokens($runner);
    if ($tool =~ /\Amcp__(.+?)__(.+)\z/) {
        for my $w (map { lc } map { split /(?<=[a-z0-9])(?=[A-Z])|[^A-Za-z0-9]+/ } $1, $2) {
            $word{$w} = 1 if length($w) >= 3 && $w =~ /[a-z]/ && !$DENY_STOP{$w};
        }
    }
    for my $k (@{ (eval { skills::spec::outward_classes() }) || [] }) {
        $cls{ $k->{class} } = 1 if $tool =~ $k->{re} || ($tool eq 'Bash' && $ctext =~ $k->{re});
    }
    if ($tool eq 'Bash') { for my $w (@ACTION_WORDS) { $cls{ $w->[0] } = 1 if $ctext =~ $w->[1] } }
    return { tok => [ sort keys %tok ], run => [ sort keys %run ], word => [ sort keys %word ], cls => \%cls };
}

# _deny_tokens(text) -> the distinctive tokens of a text (see Denied actions above).
sub _deny_tokens {
    my ($text) = @_;
    my @tok;
    for my $t (split $DENY_TOKEN_SPLIT, $text // '') {
        $t =~ s/[.:?]+\z//;
        next if length($t) < 3 || $t =~ /\A-/;
        # `\@` stays escaped: a bare `@_` in a class interpolates the sub's arguments
        # (`HASH(0x…)` made plain words distinctive, by memory address).
        next unless $t =~ /[A-Za-z0-9]{2}/ && $t =~ /[0-9\/.:#!\@_-]/;
        push @tok, $t;
        # The file name of a path: copied out of $1 first, since the next match resets it.
        if ($t =~ m{/([^/]{3,})\z}) {
            my $base = $1;
            push @tok, $base if $base =~ /[0-9.:#!\@_-]/ && $base =~ /[A-Za-z0-9]{2}/;
        }
        # The host of `user@host` (`ssh deploy@prod-1` names `prod-1`).
        if ($t =~ /\A[^\@\/]+\@([^\@\/]{3,})\z/) {
            my $host = $1;
            push @tok, $host if $host =~ /[0-9.:_-]/ && $host =~ /[A-Za-z0-9]{2}/;
        }
    }
    return @tok;
}

# _denied(entry, [deny keys…]) -> 1 when a denied call covers the approval (see above).
sub _denied {
    my ($e, $keys) = @_;
    my $text = "$e->{action} · $e->{targets_text}";
    my $lc = lc $text;
    my $ecls;
    for my $k (@{ $keys || [] }) {
        for my $t (@{ $k->{tok} }, @{ $k->{run} || [] }) { return 1 if $text =~ /(?<![\w.\/-])\Q$t\E(?![\w\/-]|\.\w)/ }
        for my $w (@{ $k->{word} }) { return 1 if $lc =~ /(?<![a-z0-9])\Q$w\E(?![a-z0-9])/ }
        next if @{ $k->{tok} } || !%{ $k->{cls} };
        $ecls //= do {
            my %h = map { $_ => 1 } @{ classes($e)->{outward} };
            for my $w (@ACTION_WORDS) { $h{ $w->[0] } = 1 if $e->{action} =~ $w->[1] }
            \%h;
        };
        return 1 if grep { $ecls->{$_} } keys %{ $k->{cls} };
    }
    return 0;
}

sub _finish {
    my ($e) = @_;
    $e->{targets} = [ grep { /\S/ } map { s/\A\s+|\s+\z//gr } split /,\s+/, $e->{targets_text} ];
    $e->{used} = $e->{state} =~ /\Aused\b/ ? 1 : 0;
    # 0.1.16 (review): the scope is the model's label, so an approval is standing only when the
    # line says so AND the user's own (quote-checked) words say so (standing_words); otherwise it
    # reads as once whatever the line says, and a used once never carries (fail closed).
    $e->{standing} = ($e->{scope} =~ /\Astanding\b/ && standing_words($e->{quote})) ? 1 : 0;
    return $e;
}

# standing_words(words) -> 1 when the user's words themselves make an approval standing: the spec's
# standing_words_re ("don't ask (me) again", "no need to ask", "feel free to", "from now on",
# "without asking (me)", the whole word "standing", "until further notice" / "until I say so" and
# the like, "whenever you want" / "any time you need" and the like), read on the lower-cased words
# with typographic apostrophes folded, and not after "not", "don't", "never" or "no" within the
# three words before it, nor in a clause (up to `.`, `;`, `!`, `?` or a line break) that also
# says it is one time ($ONCE_WORDS: "feel free to deploy, just this once"). No spec pattern:
# never (fail closed).
sub standing_words { return @{ _standing_spans($_[0]) } ? 1 : 0 }

# _fold_words(text) -> the lower-cased text with typographic apostrophes folded and white space
# runs made one space (the form standing_words_re and the clause rules read).
# In list context also the same text with each white space run that holds a line break made one
# line break instead (same length, so a position in one is the same in the other).
sub _fold_words {
    my ($q) = @_;
    (my $w = lc($q // '')) =~ s/\xe2\x80[\x98\x99]/'/g;
    $w =~ s/[\x{2018}\x{2019}`]/'/g;
    $w =~ s{(\s+)}{ index($1, "\n") >= 0 ? "\n" : ' ' }ge;
    (my $one = $w) =~ tr/\n/ /;
    return wantarray ? ($one, $w) : $one;
}

# Words that make the clause they stand in one time, whatever standing phrase it also holds
# (0.1.16 review: "feel free to deploy this once" read as standing).
my $ONCE_WORDS = qr/(?<![a-z'])(?:this once|just once|only once|one time|this time|today only|only today|for now)(?![a-z'])/;

# _standing_spans(words) -> [[start, end]…] of the non-negated standing phrases in the folded
# words (see standing_words).
sub _standing_spans {
    my ($q) = @_;
    return [] unless defined $q && !ref $q;
    my $re = skills::spec::regex_at('standing_words_re') or return [];
    my ($w, $wl) = _fold_words($q);
    my @out;
    # A negation within the three words before the phrase ("do not deploy without asking me")
    # makes that match no standing phrase (0.1.16 second review).
    while ($w =~ /$re/g) {
        my ($at, $end) = ($-[0], $+[0]);    # saved: every later match resets @- and @+
        my @before = split / /, substr($w, 0, $at + 1);
        @before = @before[-3 .. -1] if @before > 3;
        next if grep { /\A(?:not|don'?t|never|no)[.,;:!?)]*\z/ } @before;
        # "without asking" after a negation anywhere earlier in its sentence ("do not deploy build
        # 83 to staging without asking me") is a prohibition, not a standing approval.
        if (substr($w, $at) =~ /\A[^a-z'-]?without asking/) {
            my ($clause) = substr($w, 0, $at + 1) =~ /([^.;!?]*)\z/;
            next if defined $clause && $clause =~ /(?:^|[^a-z'])(?:not|don'?t|never|no)(?![a-z'])/;
        }
        # The clause holding the phrase also says one time ("just this once"): not standing.
        my ($head) = substr($wl, 0, $at) =~ /([^.;!?\n]*)\z/;
        my ($tail) = substr($wl, $at) =~ /\A([^.;!?\n]*)/;
        next if (($head // '') . ($tail // '')) =~ $ONCE_WORDS;
        push @out, [ $at, $end ];
    }
    return \@out;
}

# section_lines(\@lines) -> {index => 1} for the body lines of `## Approvals`.
sub section_lines {
    my ($lines) = @_;
    my (%in, $on);
    for my $i (0 .. $#$lines) {
        my $l = $lines->[$i];
        if ($l =~ /\A##\s/ && $l !~ /\A###/) { $on = ($l =~ /\A\Q$HEADING\E\s*\z/) ? 1 : 0; next }
        $in{$i} = 1 if $on;
    }
    return \%in;
}

# classes(entry [, cwd]) -> {outward => [class ids], gate => gate id | undef, to => ["remote/branch"...] | undef,
# loose => 0|1, plain => 1 for an ordinary action at a shipped protected name}
# The outward ids are the class patterns' hits on the action and targets, else the plain
# words' ($ACTION_WORDS). The gate is read from both ("git push origin
# feat/x and deploy" names a deploy although a class pattern matched the push). A push, or a
# local merge (not a merge request), whose words name a protected branch is protected-push:
# protected_branch_re, an entry of the user's protected_branches setting (
# add-only) or the remote default branch of origin or upstream in cwd, each side of a `src:dst`
# refspec and a name after its remote prefix (`fork/main`) counted. Settled as built
# (see the header): P-1 to P-4; what names a branch for P-2:
# _push_named. 0.1.27: an ordinary push or merge to a shipped name (_ordinary) is no gate; `to` is
# the shipped branches such a push goes to, for the watcher. `loose`: the action tells of a
# force, a delete, a rewrite, a publish or an HTTP write, though no gate reads them; words found
# alone never carry these. An action _ordinary takes is not. `ord`: _ordinary's reading when the
# action goes to a shipped protected name; the user's words are then read by _grants.
sub classes {
    my ($e, $cwd) = @_;
    my $text = "$e->{action} · $e->{targets_text}";
    my (@ids, %seen, %word);
    for my $c (@{ (eval { skills::spec::outward_classes() }) || [] }) {
        push @ids, $c->{class} if $text =~ $c->{re} && !$seen{ $c->{class} }++;
    }
    for my $w (@ACTION_WORDS) { $word{ $w->[0] } = 1 if $e->{action} =~ $w->[1] }
    # One kubectl or helm read command is no infrastructure work, in any environment
    # (a whole-command parse, not a look at the word after the tool).
    delete $word{'infra-write'} if $word{'infra-write'} && $e->{action} !~ $INFRA_OTHER_RE && _tool_read($e->{action});
    if (!@ids) {
        for my $w (@ACTION_WORDS) { push @ids, $w->[0] if $word{ $w->[0] } && !$seen{ $w->[0] }++ }
    }
    push @ids, 'push' if $seen{'force-push'} && !$seen{push}++;
    my %any = (%seen, %word);
    $any{push} = 1 if $any{'force-push'};
    my %gates = map { $_ => 1 } @{ (eval { skills::spec::get(q(explicit_gate_classes)) }) || [] };
    my ($gate) = grep { $gates{$_} } @ids, (grep { $word{$_} } map { $_->[0] } @ACTION_WORDS);
    require git;
    $gate //= git::risky($e->{action});
    # Production: one named read carries; a write or an unclear action is the
    # prod-write gate.
    my $prod;
    my $pp = skills::core::prod();
    if (defined &settings::prod_class) { $prod = 'write' if defined settings::prod_class($text, $pp) }    # U-06: time-bound
    else {
        for my $c (@{ ref $pp->{classes} eq 'ARRAY' ? $pp->{classes} : [] }) {
            next unless ref $c eq 'HASH' && defined $c->{re};
            if ($text =~ $c->{re}) { $prod = 'write'; last }
        }
    }
    if (defined $prod && !defined $gate) {
        if ($PROD_READ_CARRIES && _prod_read($e, $text, \%any)) { $prod = 'read' }
        else { $gate = 'prod-write' }
    }
    my $merge = $e->{action} =~ /\bmerge\b/i && !$any{'mr-write'};
    # A merge request's merge counts for the user's own list only (0.1.27).
    my $mr = $e->{action} =~ /\b(?:merg(?:e|es|ing)|land|integrate|ff|fast-forward)\b|\b(?:accept|squash)\b.*(?:\b(?:MR|PR|branch|merge request|pull request)\b|![0-9])/i;
    my ($to, $plain, $ord, @mine);
    if (!defined $gate && ($any{push} || $merge || $mr)) {
        my $pre = skills::spec::regex_at('protected_branch_re');
        my $pb = skills::core::protected();
        my %def = map { $_ => 1 } _default_branches($cwd);
        my ($protected, $shipped) = (0, 0);
        for my $t (@{ $e->{targets} }, $e->{action}) {
            my $id = $t =~ s/\s+@\s.*\z//sr;
            for my $w (split /[\s`'"]+/, $id) {
                # Sentence marks around a name ("to main!", "(main)", "main/"); a `:` inside
                # stays the refspec split below.
                $w =~ s/[.,;:!?)\]>\/]+\z//;
                $w =~ s/\A[(\[<]+//;
                next if $w eq '';
                for my $part (split /:/, $w) {
                    my $b = $part =~ s{\A\+}{}r;
                    $b =~ s{\Arefs/(?:heads|remotes)/}{};
                    for my $n ($b, ($b =~ m{\A[^/]+/(.+)\z} ? $1 : ())) {
                        $shipped = 1 if ($pre && lc($n) =~ $pre) || $def{$n};
                        if (defined skills::core::protected_user($n, $pb)) { $protected = 1; push @mine, $n unless grep { $_ eq $n } @mine }
                    }
                }
            }
        }
        # `--all`, `--branches` and `--mirror` push every branch, protected ones too, whatever the
        # target names (0.1.16 review; `--tags` is the unnamed-push rule's, as before).
        $protected = 1 if $any{push} && $e->{action} =~ /(?<![\w-])--(?:all|branches|mirror)(?![\w-])/;
        $gate = 'protected-push' if $protected;
        my $is = sub { ($pre && lc($_[0]) =~ $pre) || $def{ $_[0] } };
        if (!defined $gate && ($any{push} || $merge)) {
            my $o = $shipped ? _ordinary($e, $cwd, $is) : undef;
            $plain = 1 if $o;
            $ord = $o;
            $to = [ map { "$o->{remote}/$_" } grep { $is->($_) } @{ $o->{to} } ] if $o && $o->{push};
            $gate = 'protected-push' if $shipped ? !$o : $any{push} && $PUSH_UNNAMED_IS_GATE && !_push_named($e, $cwd);
        }
        # 0.1.19: a summary line without targets names its branches only in the action, so a local
        # merge there must name the branch it merges into (`into <branch>`), else it may land on a
        # protected branch unseen: fail closed.
        $gate = 'protected-push' if !defined $gate && !$shipped && $merge && !@{ $e->{targets} || [] } && !_merge_into_named($e->{action}, $cwd);
        # A merge request's merge is no gate, but its words are read by the closed rule too.
        # One outside the grammar says more than a merge ("then release", "without waiting for CI"), so it
        # asks; only the title behind its id is dropped ("merge MR !58 (retry fix) into main").
        if (!defined $gate && $shipped && $mr && !$ord) { $ord = _ordinary($e, $cwd, $is) // _ordinary(_untitled($e, $cwd), $cwd, $is) or $gate = 'protected-push' }
        undef $ord unless $ord && grep { $is->($_) } @{ $ord->{to} };
    }
    my $act = $e->{action} =~ s/\bsquash[- ]merge|--squash\b|\bsquash(?= (?:MR|PR|!))//gir;
    my $bad = qr/\A(?:force-push|history-rewrite|recursive-delete|publish|http-write)\z/;
    my $loose = !$plain && (grep({ $_->[0] =~ $bad && $act =~ $_->[1] } @ACTION_WORDS)
        || grep({ $_->{class} =~ $bad && $act =~ $_->{re} } @{ (eval { skills::spec::outward_classes() }) || [] })
        || $act =~ /\b(?:forc(?:e|ed|ing|ibly)|remov(?:e|es|ing)|prun(?:e|ing)|overwrit(?:e|es|ing)|clean|discard|eras(?:e|ing)|kill|purg(?:e|ing)|destroy|reset|revert|get(?:ting)? rid)\b/i);
    return { outward => \@ids, gate => $gate, prod => $prod, to => $to, plain => $plain, ord => $ord, mine => \@mine, loose => $loose ? 1 : 0 };
}

# The grammar of an ordinary push or merge (_ordinary), an allow list: a word outside it asks. A
# list of bad wordings never closes (0.1.27 review).
my ($HOLD, $CONN, $OTHER, $B, $E, $ACTS);
my $NAME = qr{[A-Za-z0-9_][A-Za-z0-9_./-]*};
# Words of a record that tell of more than the push or merge the user was asked about, or that take the
# approval back, a force or delete option or refspec: such a record always asks (_narrows).
my $WIDER = qr/\b(?:forc\w+|delet\w+|remov\w+|prun\w+|overwrit\w+|discard\w*|eras\w+|wip(?:e|es|ing)|purg\w+|destroy\w*|reset\w*|revert\w*|rewrit\w+|rebas\w+|squash\w*|amend\w*|drop\w*|kill\w*|clean(?:s|ing)? up|deploy\w*|roll(?:s|ing|ed)?[- ]?(?:out|back)|releas\w+|publish\w*|tag(?:s|ged|ging)?|ship(?:s|ping|ped)?|migrat\w+|terraform|kubectl|helm|secrets?|prod|production|bypass\w*|skip\w*|ignor\w+|overrid\w+|without|regardless|despite|even (?:if|when)|admin|unprotect\w*|cancel\w*|withdr\w+|revok\w+|refus\w+|declin\w+|denied|deny|reject\w*|supersed\w+|expired|no longer|invalid|unclear|unsure|not (?:approved|allowed|valid|given|granted|sure))\b|(?<![\w-])--?(?!u\b)[A-Za-z]|(?<!\w)\+[A-Za-z]|(?<!\S)[`'"]?:\w/i;
my $SHA = qr/[0-9a-f]{7,40}/;
my $RM = qr/(?i:origin|upstream|fork|github|gitlab)/;
my $TAG = qr/v?[0-9]+(?:\.[0-9A-Za-z-]+)+|vX\.Y\.Z/;
my $HEADS = qr{(?:the )?(?:local )?(?:branch )?(?:refs/heads/)?};
my $BRANCH = qr{$HEADS$NAME(?: branch)?};
my $BRANCHES = qr{$BRANCH(?:(?:, and | and |, )$BRANCH)*};
# What may follow the action: a condition, the order of a train, "fast-forward only", "no force".
my $CHECKS = qr{(?:(?:the|its|their|all|both|each) )*(?:(?:full|final|release) )?(?:CI|tests?|checks?|pipelines?|suites?|gates?|reviews?|builds?|everything)(?: (?:is|are|has|have))?(?: (?:green|pass(?:es|ed)?|done|succeed(?:s|ed)?|finish(?:es|ed)?))?}i;
my $WHEN = qr/(?:once|when|after|if) $CHECKS(?: and $CHECKS)*/i;
my $NOFORCE = qr/(?:no|never|not|without|do not|don't)(?: an?)?(?: use)? (?:force(?:[- ]push)?|--force)/i;
my $KEEP = qr/(?:and )?(?:keep the|(?:do not|don't) delete the|without deleting the)(?: source)? branch/i;
my $FF = qr/(?:as a )?(?:fast-forward|ff)(?:[ -]only)?/i;
my $AFTER = qr/(?:$WHEN|$NOFORCE|$KEEP|$FF|in (?:(?:the|that|this|train|merge|listed|given) )*order|in this repo(?:sitory)?|without asking(?: again)?|any time|[0-9]+ commits?|locally|now|directly|as is|as it is)/i;
# What is pushed, beside a commit or a branch name.
my $WORK = qr/(?:(?:the|these|this|my|our|both|all|an?|any) )*(?:(?:[0-9]+|one|two|three|four|five|last|latest|new|local|current|reviewed|approved|tested|finished|remaining|gated|ready|release|docs|changelog|readme|merge) )*(?:commits?|changes?|updates?|work|fix(?:es)?|merges?|results?|versions?|release|branch|it|them)(?: $TAG| $SHA(?:(?:,| and|, and) $SHA)*)?/i;
# How a merge begins, and the words of what is merged, beside merge request ids, commits and
# branch names.
my $MERGE = qr/(?:(?:squash|ff|fast-forward)[- ])?merge/i;
my $PART = qr/\A(?:MRs?|PRs?|merge|pull|requests?|the|this|these|both|approved|reviewed|green|tested|train|of|and|then|branch|commits?|it|them|HEAD)\z/i;
my $MR = qr/(?:(?:MR|PR|merge request|pull request) [!#]?|[!#])/;
my $OPEN_MR = qr/(?:,| and)(?: then)? (?:open|create) (?:an?|the)(?: draft)? (?:MR|PR|merge request|pull request)(?: (?:(?:in)?to|against|for) $NAME)?/;
my $STATE = qr/(?: \@ (?:(?:the|current|local|head|tip) )*(?:$SHA|[0-9a-f]{4,6}|[a-z]|new|head|tip|HEAD)(?: (?:->|→|to) $SHA)?| at (?:the|its|their) heads?(?: that pass(?:es)? review)?| \((?:tip |head )?$SHA\))(?: \(local\))?/;
my %REPO;

# _repo(cwd) -> {word => qr, slug => {owner/repo => remote}, remote => {remote => 1}, host => {github |
# gitlab => remote}}: what names this repository in a line, its folder's name or the last part of it
# (`loyal-web`, `web`), and the owner/repo and the host of each remote's URL, lower-cased.
sub _repo {
    my ($cwd) = @_;
    return $REPO{ $cwd // '' } //= do {
        my $r = defined $cwd ? eval { skills::gitfacts::where($cwd)->{repo} } : undef;
        my @w = grep { defined && length } $r, ($r // '') =~ /-([^-]+)\z/;
        my (%slug, %rem, %host);
        my $u = defined $cwd ? eval { skills::gitfacts::git($cwd, 'config', '--get-regexp', '^remote\..*\.url$') } : undef;
        for my $l (split /\n/, ref $u eq 'HASH' && $u->{rc} == 0 ? $u->{out} // '' : '') {
            $rem{ lc $1 } = 1 if $l =~ /\Aremote\.(\S+)\.url /;
            $host{ lc $2 } //= $1 if $l =~ /\Aremote\.($git::REMOTE)\.url \S*?(github|gitlab)\.com[:\/]/;
            $slug{ lc $2 } //= $1 if $l =~ m{\Aremote\.($git::REMOTE)\.url \S*?[:/]([^/:\s]+/[^/:\s]+?)(?:\.git)?/?\z};
        }
        { word => (@w ? qr/(?:(?:${\ join '|', map { quotemeta } @w }) )?/ : qr/(?:)/), slug => \%slug, remote => \%rem, host => \%host };
    };
}

# _ordinary(entry, cwd, is) -> {to => [branch...], remote, push => 0|1} when the whole action is one
# ordinary push or merge and each branch it goes to is one the targets name, else undef; `is` tells
# a shipped protected name. In words: "push [<commits | branch>] to [<remote>/]<branch>", "push
# <branch>[ and <branch>] [to <remote>]", "merge | squash-merge | fast-forward <ids, commits or
# branches> into <branch> [and push it]"; as a command: git::plain_push, more than one with `&&`. A
# push of a named branch may add "and open an MR into <branch>". A push may add a tag or a release
# ("push, tag, release", "push main and tag v1.2.0") when a target names the tag, or the pattern
# vX.Y.Z. The branch may follow the name of this repository ("into web main"), and its owner/repo
# stands for the remote. An action that names no branch ("push", "git push") goes to the one branch
# the targets name. A remote, a merge request's id or its target branch that the action and the
# targets both name must be the same.
sub _ordinary {
    my ($e, $cwd, $is) = @_;
    $cwd //= skills::util::cwd();
    my $repo = _repo($cwd);
    my $W = $repo->{word};
    my ($act, $tgt) = map {
        my $x = _plain_words($_);
        $x =~ s{(?<![^ ])(?:git(?:hub|lab)\.com/)?([\w.-]+/[\w.-]+)(?![^ ,])}{$repo->{slug}{ lc $1 } // $1}ge if $x !~ /\Agit /;
        $x;
    } $e->{action}, $e->{targets_text};
    # Targets written behind the action without their label.
    $tgt = $1 if $tgt eq '' && $act =~ s/ · (.+)\z//;
    # The targets: each a branch, a merge request, a tag or a remote, at its state, and nothing else.
    $tgt =~ s/ \($AFTER(?:, $AFTER)*\)| $FF(?=,|\z)//g;
    my (%t, @mr, %tag, $trem);
    for my $t (split /, /, $tgt) {
        if ($t =~ /\A$W$MR([0-9]+)(?: into ($NAME))?$STATE?\z/) { push @mr, [ $1, $2 ] }
        elsif ($t =~ /\A(?:MR|PR) (?:in)?to $NAME(?: \@ new)?\z/) { push @mr, [] }
        elsif ($t =~ /\Atags? ($TAG)$STATE?\z/) { $tag{$1} = 1 }
        elsif ($t =~ /\A(?:remote|repo) ($RM)\z/ || $t =~ /\A(origin|upstream)\z/i) { $trem = lc $1 }
        elsif ($t =~ m{\A(?:branch )?$W(?:($RM)[/ ])?($NAME)(?: \(($RM)\))?(?: from $NAME)?$STATE?(?: \(base $NAME$STATE?\))?\z}) { $t{$2} = lc($1 // $3 // '') }
        else { return undef }
    }
    my $p = _act($act, $cwd, $is, \%t, $W) or return undef;
    my ($push, @to) = ($p->{acts}{push}, @{ $p->{to} });
    return undef if $p->{acts}{merge} && !@to;
    # What is merged: ids the targets hold when they hold any, and names of branches or commits.
    # Targets that name another branch beside the one it goes to name the source.
    for my $n (@{ $p->{ids} }) { return undef if @mr && !grep { defined $_->[0] && $_->[0] == $n } @mr }
    return undef if !$p->{git} && keys %t > 1 && grep { !exists $t{$_} } @{ $p->{src} };
    if (!@to) { return undef unless keys %t == 1; @to = keys %t }
    # A train of merge requests names the branch it goes into in the action alone; so does a line
    # with no targets.
    return undef if grep { !exists $t{$_} } @to
        and %t || @to > 1 || (@mr && ($push || $p->{named})) || !($is->($to[0]) || _branch_word($to[0], $cwd));
    return undef if !$push && grep { defined $_->[1] && $_->[1] ne $to[0] } @mr;
    # A tag is pushed beside the branch only when a target names it.
    return undef if grep { !_tag_among($_, \%tag) } @{ $p->{tags} };
    my %r = map { lc $_ => 1 } @{ $p->{rem} };
    my %tr = map { $_ => 1 } grep { defined && $_ ne '' } $trem, map { $t{$_} } @to;
    return undef if keys %{ _remotes($e, $repo, $cwd) } > 1;
    return undef if keys %r > 1 || keys %tr > 1 || (%r && %tr && !$tr{ (keys %r)[0] });
    # For the user's words (_covers): every branch beside the ones it goes to, and every id; `bare`:
    # the ones of them the targets do not name.
    my %to = map { $_ => 1 } @to;
    my %src = map { $_ => 1 } grep { !$to{$_} } @{ $p->{src} }, keys %t;
    my %id = map { $_ => 1 } @{ $p->{ids} }, map { $_->[0] // () } @mr;
    return { to => \@to, remote => (keys %r)[0] // (keys %tr)[0] // 'origin', push => $push ? 1 : 0,
             acts => $p->{acts}, src => [ sort keys %src ], ids => [ sort keys %id ], tag => \%tag,
             bare => [ grep { !$to{$_} && !exists $t{$_} } @{ $p->{src} } ] };
}

# _remotes(entry, _repo's reading, cwd) -> {remote => 1}: every remote its action and its targets name, alone or
# before a branch ("upstream/main"). A record that names two is no ordinary push, in whatever order and form.
sub _remotes {
    my ($e, $repo, $cwd) = @_;
    my %n;
    for my $x ($e->{action}, $e->{targets_text}) {
        for my $w (map { s/\A[^\w]+|[^\w]+\z//gr } split /[\s`'"*,;()\[\]<>|]+/, $x // '') {
            my ($r) = $w =~ m{\A([^/:]+)(?:/.|\z)} or next;
            next unless $r =~ /\A$RM\z/ || $repo->{remote}{ lc $r };
            # A branch of that name is no remote.
            next if _ref_names($cwd)->{$w} || ($w eq $r && $r !~ /\A$RM\z/ && $x !~ /(?:\A|, |\bremote |\b(?:to|on|at) )\Q$r\E(?:,|\z)/);
            $n{ lc $r } = 1;
        }
    }
    return \%n;
}

# _untitled(entry, cwd) -> the entry without a title in parentheses or quotes right behind a merge request's
# id. A title that names another merge request, a branch or an act, refuses or sets a condition stays, so
# that the line still asks ("(and !74)"); "(fixes #12)" is no other merge request.
sub _untitled {
    my ($e, $cwd) = @_;
    my $act = $e->{action};
    return $e if length $act > 2000;
    my $keep = sub {
        my ($id, $all, $x) = @_;
        $x =~ s/\b(?:fix(?:es)?|closes?|refs?|see) #[0-9]+\b//gi;
        return $all if $x =~ /[!#][0-9]/ || $x =~ /$WIDER|$HOLD|$OTHER|$B(?:$CONN|$ACTS)/i;
        return %{ _names($x, $cwd) } ? $all : $id;
    };
    $act =~ s/(($MR[0-9]+) \(([^()]*)\))/$keep->($2, $1, $3)/ge;
    $act =~ s/(($MR[0-9]+) "([^"]*)")/$keep->($2, $1, $3)/ge;
    return { %$e, action => $act };
}

# _tag_among(name, {tag => 1}) -> 1 when the tags hold the name ('' is any), or the pattern vX.Y.Z.
sub _tag_among {
    my ($n, $tag) = @_;
    return %$tag ? 1 : 0 if $n eq '';
    my %t = map { s/\Av(?=[0-9])//r => 1 } keys %$tag;
    return $t{ $n =~ s/\Av(?=[0-9])//r } || ($tag->{'vX.Y.Z'} && $n =~ /\Av?[0-9]+\.[0-9]+\.[0-9]+/) ? 1 : 0;
}

# _act(text, cwd, is, {target branch => 1}, repository word) -> what one push or merge in the
# grammar above does, else undef: {acts => {push|merge|tag|release|mr => 1}, to => [branch...], src =>
# [branch it comes from...], ids => [merge request...], rem => [remote...], tags => [tag or ''...],
# named => 1 when a source is named, git => 1 for a command}. A merge may name no branch it goes into
# here; _ordinary refuses that in a recorded action. The user's own words are read by it too
# (_request).
sub _act {
    my ($act, $cwd, $is, $t, $W) = @_;
    1 while $act =~ s/[,;]? \(?$AFTER\)?\z//;
    my ($push, $from, @to, @rem, @tags, @src, %do);
    my $git = $act =~ /\Agit / ? 1 : 0;
    if ($git) {
        # A quote, an escape or a variable stays in a word here, so plain_push refuses it.
        my @c = split / && /, $act;
        for my $c (@c) {
            my $p = git::plain_push(split / /, $c) or return undef;
            return undef if @c > 1 && !@{ $p->{to} };
            push @rem, $p->{remote};
            push @{ $_ =~ /\A$TAG\z/ && !exists $t->{$_} ? \@tags : \@to }, $_ for @{ $p->{to} };
            push @src, @{ $p->{from} };
        }
        return undef if @tags && !@to;
        $do{tag} = 1 if @tags;
        $push = 1;
    }
    elsif ($act =~ s/\A(?:commit(?: $WORK)?(?:,| and)(?: then)? )?push\b//i) {
        $push = 1;
        if ($act =~ s/\A((?:(?:, and |, | and |\/)(?:tag|release))+)(?= |\z)//) {
            push @tags, '';
            $do{$_} = 1 for $1 =~ /tag|release/g;
            # "push, tag and release 0.1.13"
            push @tags, $1 if $act =~ s/\A ($TAG)(?= to |\z)//;
        }
        if ($act =~ s/(?:, and|,| and)(?: then)?(?: push)?(?: the)? tag(?: it| ($TAG))?((?:, and|,| and) release(?: it)?)?\z//) {
            push @tags, $1 // '';
            @do{ 'tag', $2 ? 'release' : () } = (1, 1);
        }
        my $mr = $act =~ s/$OPEN_MR\z//;
        $do{mr} = 1 if $mr;
        my $place = qr{$W(?:($RM) )?($BRANCHES)(?: (?:on|at) ($RM))?};
        my $list;
        if ($act =~ /\A(?: $WORK)?(?: to ($RM))?\z/) { push @rem, $1; return undef if $mr }
        elsif ($act =~ /\A(?: (?:$WORK|(?:commit )?$SHA))? to $place\z/) { $list = $2; push @rem, $1, $3 }
        elsif ($act =~ /\A (?:($RM) )?($BRANCHES)(?: to ($RM))?\z/) { $list = $2; push @rem, $1, $3 }
        elsif ($act =~ /\A $HEADS($NAME)(?: branch)? to $place\z/) {
            ($from, $list) = ($1, $3);
            push @rem, $2, $4;
            return undef if $from ne 'HEAD' && $from =~ $PART;
        }
        else { return undef }
        @to = split /, and | and |, /, $list if defined $list;
    }
    else {
        $do{merge} = 1;
        # The branch merged into is pushed too when the line says so.
        my $p;
        if ($act =~ s{(?:,| and)(?: then)? push(?: it)?(?: to)?(?: (?:($RM)(?:[ /]|\z))?($NAME)?)?(?: to ($RM))?\z}{}) { ($push, $p) = (1, $2); push @rem, $1, $3 }
        $act =~ s/ --(?:no-ff|ff-only|squash)\z//;
        my $to;
        if ($act =~ /\A(?:$MERGE(?: (.+?))? (?:in)?to|(?:ff|fast-forward) (.+?) into) $W(?:($RM) )?($BRANCH)\z/i) { ($from, $to) = ($1 // $2, $4); push @rem, $3 }
        elsif ($act =~ /\A(?:ff|fast-forward) ($BRANCH)(?: to ($NAME))?\z/i) { ($to, $from) = ($1, $2) }
        elsif ($act =~ /\A$MERGE(?: (.+))?\z/i) { $from = $1 }
        else { return undef }
        @to = $to // ();
        $to =~ s{\A$HEADS(?:$RM/)?}{} if defined $to;
        return undef if defined $p && $p ne ($to // '') =~ s/ branch\z//r;
    }
    for my $b (@to) {
        next if $git;
        $b =~ s/\A$HEADS|(?<=.) branch\z//g;
        if ($b =~ s{\A($RM)/}{}) { push @rem, $1 }
        # "heroku/main": an unknown remote, unless it is a branch here.
        elsif ($b =~ m{\A[^/]+/(.+)\z} && $is->($1) && !_ref_names($cwd)->{$b}) { return undef }
    }
    my ($named, @ids) = (0);
    for my $w (split /, | (?:->|→) | /, ($from // '') =~ s/[()]|:(?= )//gr) {
        next if $w =~ $PART;
        if ($w =~ /\A[!#]?([0-9]{1,6})\z/) { push @ids, 0 + $1; next }
        return undef unless $w =~ /\A$SHA\z/ || exists $t->{$w} || $is->($w) || _branch_word($w, $cwd);
        push @src, $w =~ s{\A$RM/}{}r unless $w =~ /\A$SHA\z/;
        $named = 1;
    }
    $do{push} = 1 if $push;
    return { acts => \%do, to => \@to, src => \@src, ids => \@ids, rem => [ grep { defined } @rem ], tags => \@tags, named => $named, git => $git };
}

# _plain_words(text) -> the text with single spaces, without the quotes around a single word that
# is no option and no refspec, and without a full stop at its end.
sub _plain_words {
    my $s = $_[0] // '';
    $s =~ s/\s+/ /g;
    $s =~ s/\A | \z//g;
    $s =~ s/(?<![^ (])([`'"])([A-Za-z0-9_!#][A-Za-z0-9_.\/!#-]*)\1(?![^ ,.)])/$2/g unless $s =~ /\Agit /;
    return $s =~ s/(?<=\w)[.!]\z//r;
}

# _merge_into_named(action, cwd) -> 1 when a merge action names the branch it merges into: a word
# after `into` that _branch_word takes (`merge feat/a into feat/b`). Fail closed: else 0.
sub _merge_into_named {
    my ($act, $cwd) = @_;
    while (($act // '') =~ /\binto[ \t]+(?:the[ \t]+)?(?:branch[ \t]+)?[`'"]?([^\s`'",;)]+)/gi) {
        (my $w = $1) =~ s/[.:!?]+\z//;
        return 1 if _branch_word($w, $cwd);
    }
    return 0;
}

# _push_named(entry, cwd) -> 1 when a push approval names the branch it pushes (P-2; see
# $PUSH_UNNAMED_IS_GATE): a `branch <name>` in a target or the action, a refspec of a `git push`
# command, or in plain words a name right after "push", each only when _branch_word takes it.
# Fail closed: anything else names no branch, so the push is protected-push. A tag push names no
# branch; a `git push` whose words hold a command substitution or a variable (`$(…)`, a
# backtick, `$x`) names none (it pushes whatever the shell fills in, the checked-out branch too).
sub _push_named {
    my ($e, $cwd) = @_;
    return 0 if grep { ($_ // '') =~ $PUSH_TAG } @{ $e->{targets} }, $e->{action};
    for my $t (@{ $e->{targets} }, $e->{action}) {
        my $id = ($t // '') =~ s/\s+@\s.*\z//sr;
        while ($id =~ /\bbranch[ \t]+[`'"]?([^\s`'",;)]+)/gi) { return 1 if _branch_word($1, $cwd) }
    }
    my $act = $e->{action} // '';
    my $git = 0;
    for my $seg (split /&&|\|\||[;|\n]/, $act) {
        next unless $seg =~ /\bgit\b.*?\bpush\b(.*)\z/s;
        my $rest = $1;
        return 0 if $rest =~ /[\$`]/;
        $git = 1;
        my @w = grep { $_ ne '' } map { s/\A[`'"]+|[`'".,)]+\z//gr } split /\s+/, $rest;
        my ($remote, $take);
        for my $x (@w) {
            if ($take) { $take = 0; next }
            if ($x =~ /\A-/) { $take = 1 if $x =~ /\A(?:-o|--push-option|--repo|--receive-pack|--exec)\z/; next }
            if (!defined $remote) { $remote = $x; next }
            for my $side (split /:/, $x =~ s/\A\+//r) { return 1 if _branch_word($side, $cwd) }
        }
    }
    return 0 if $git;
    my @w = map { s/\A[`'"(]+|[`'".,;:!?)]+\z//gr } split /\s+/, $act;
    for my $i (0 .. $#w) {
        next unless $w[$i] =~ /\A(?:force-?)?push(?:ed|es|ing)?\z/i;
        my $j = $i + 1;
        $j++ while $j <= $#w && $w[$j] =~ $PUSH_FILLER;
        return 1 if $j <= $#w && _branch_word($w[$j], $cwd);
    }
    return 0;
}

# _branch_word(word, cwd) -> 1 when the word names a branch: ref characters only with at least
# one letter, and either a slash (`feat/x`, `team/feat-y`) or the name of a branch that exists
# in cwd (refs/heads/<w>, or refs/remotes/<remote>/<w>; _ref_names). Never `HEAD` or `@` (or
# `HEAD~1`), a stop word (%BRANCH_STOP: "push this branch to origin"), a tag-shaped name
# (`v1.2.0`, `1.2.0`), a file name with a letter extension or a path in cwd. With no cwd (or
# outside git) only a slash name counts.
sub _branch_word {
    my ($w, $cwd) = @_;
    $w //= '';
    $w =~ s{\Arefs/(?:heads|remotes)/}{};
    return 0 unless $w =~ m{\A[A-Za-z0-9_][A-Za-z0-9._/-]*\z} && $w !~ m{//|[/.]\z} && $w =~ /[A-Za-z]/;
    return 0 if $w =~ /\A(?:HEAD|@)(?:[~^].*)?\z/ || $w =~ /\.[A-Za-z][A-Za-z0-9]{0,5}\z/;
    return 0 if $BRANCH_STOP{ lc $w } || $w =~ $TAG_NAME;
    $cwd //= skills::util::cwd();
    return 0 if defined $cwd && -e "$cwd/$w";
    return 1 if $w =~ m{/};
    return _ref_names($cwd)->{$w} ? 1 : 0;
}

# The short names of the branches in cwd: each refs/heads/<w>, and <w> of each
# refs/remotes/<remote>/<w> ({} outside git or with no cwd).
my %REF_NAMES;
sub _ref_names {
    my ($cwd) = @_;
    return {} unless defined $cwd;
    $REF_NAMES{$cwd} //= do {
        my %n;
        my $r = eval { skills::gitfacts::git($cwd, 'for-each-ref', '--format=%(refname)', 'refs/heads', 'refs/remotes') };
        if (ref $r eq 'HASH' && $r->{rc} == 0) {
            for my $l (split /\n/, $r->{out} // '') {
                if ($l =~ m{\Arefs/heads/(.+)\z}) { $n{$1} = 1 }
                elsif ($l =~ m{\Arefs/remotes/[^/]+/(.+)\z} && $1 ne 'HEAD') { $n{$1} = 1 }
            }
        }
        \%n;
    };
    return $REF_NAMES{$cwd};
}

# 1 when an approval that names production is one production read by the allow list above:
# one command of the read grammar in plain
# words, targets of the `<identity> @ <state>` form, and no outward class, plain outward word or
# write word anywhere in its action or targets. Anything else is 0 (the prod-write gate).
sub _prod_read {
    my ($e, $text, $any) = @_;
    return 0 if %$any;
    my $act = $e->{action} // '';
    $act =~ s/\A +| +\z//g;
    $act = $2 if $act =~ /\A([`"'])(.*)\1\z/s;
    $act =~ s/\A +| +\z//g;
    my @w = split / +/, $act;
    return 0 unless @w && !grep { $_ !~ $PROD_READ_WORD_RE || $PROD_CLAUSE_WORDS{ lc $_ } } @w;
    my $cmd = shift @w;
    if ($cmd eq 'kubectl') { return 0 unless _kubectl_read(@w) }
    elsif ($cmd eq 'helm') { return 0 unless _helm_read(@w) }
    else {
        my $ro = skills::spec::regex_at('readonly_cmd_re');
        return 0 unless $ro && $act =~ $ro;
    }
    return 0 unless _prod_targets(@{ $e->{targets} || [] }) && @{ $e->{targets} || [] };
    require skills::risk;
    no warnings 'once';
    my $risk_write = $skills::risk::PROD_WRITE_RE;
    return 0 if $text =~ $PROD_WRITE_WORDS || !defined $risk_write || $text =~ $risk_write;
    return 1;
}

# 1 when an action is exactly one `kubectl` or `helm` command of the read grammar (_kubectl_read,
# _helm_read), in plain ASCII words of $PROD_READ_WORD_RE with no clause word, after one pair of
# quotes or backticks around the whole of it is dropped; the production rules for targets do not
# apply here. A hyphenated subcommand (`get-foo`), an unlisted subcommand or flag, or a second
# step is 0.
sub _tool_read {
    my ($action) = @_;
    my $act = $action // '';
    $act =~ s/\A +| +\z//g;
    $act = $2 if $act =~ /\A([`"'])(.*)\1\z/s;
    $act =~ s/\A +| +\z//g;
    my @w = split / +/, $act;
    return 0 unless @w && !grep { $_ !~ $PROD_READ_WORD_RE || $PROD_CLAUSE_WORDS{ lc $_ } } @w;
    my $cmd = shift @w;
    return $cmd eq 'kubectl' ? _kubectl_read(@w) : $cmd eq 'helm' ? _helm_read(@w) : 0;
}

# _read_words(\@words, \%flags) -> [subcommand, positional words…] | undef: the first word is the
# subcommand (as the infra-write plain word reads it: a flag before it is no read), every later
# word that starts with `-` a flag of %flags (with its value of $PROD_READ_VAL_RE, attached or
# next), every other one a positional word of $PROD_READ_ARG_RE; undef on anything else.
sub _read_words {
    my ($w, $flags) = @_;
    return undef unless @$w && $w->[0] =~ /\A[a-z][a-z-]*\z/;
    my @pos = ($w->[0]);
    for (my $i = 1; $i < @$w; $i++) {
        my $t = $w->[$i];
        if ($t !~ /\A-/) {
            return undef unless $t =~ $PROD_READ_ARG_RE;
            push @pos, $t;
            next;
        }
        my ($name, $val) = $t =~ /\A(--?[A-Za-z][A-Za-z-]*)=(.*)\z/s ? ($1, $2) : ($t, undef);
        ($name, $val) = ($1, $2) if !exists $flags->{$name} && $t =~ /\A(-o)([a-z]+)\z/ && exists $flags->{$1};
        return undef unless exists $flags->{$name};
        my $kind = $flags->{$name};
        if (!$kind) { return undef if defined $val; next }
        if (!defined $val) { return undef unless $i + 1 < @$w; $val = $w->[++$i] }
        return undef unless ref $kind ? $kind->{$val} : $val =~ $PROD_READ_VAL_RE;
    }
    return \@pos;
}

# The words after `kubectl`: one read subcommand of %KUBECTL_READ first, at most %KUBECTL_ARGS
# operands, no secret named, `top` only for pods or nodes.
sub _kubectl_read {
    my @w = @_;
    my $pos = _read_words(\@w, \%KUBECTL_FLAGS) or return 0;
    my ($sub, @args) = @$pos;
    return 0 unless defined $sub && $KUBECTL_READ{$sub} && @args <= ($KUBECTL_ARGS{$sub} // 0);
    return 0 if grep { /(?:\A|[,\/.])secrets?(?:\z|[,\/.])/i } @args;
    return 0 if $sub eq 'top' && !(@args && $KUBECTL_TOP{ $args[0] });
    return 1;
}

# The words after `helm`: one read subcommand of %HELM_READ first (`get` with a part of
# %HELM_GET), `list` with no operand, the others with one release name.
sub _helm_read {
    my @w = @_;
    my $pos = _read_words(\@w, \%HELM_FLAGS) or return 0;
    my ($sub, @args) = @$pos;
    return 0 unless defined $sub && $HELM_READ{$sub};
    if ($sub eq 'get') { my $part = shift @args; return 0 unless defined $part && $HELM_GET{$part} }
    return (@args == 0 ? 1 : 0) if $sub eq 'list' || $sub eq 'ls';
    return (@args == 1 ? 1 : 0);
}

# 1 when every target is `<identity> @ <state>` or one `lane:` word, in plain ASCII words of
# $PROD_TARGET_WORD_RE, at most $PROD_TARGET_WORDS on each side, with no clause word.
sub _prod_targets {
    my @t = @_;
    for my $t (@t) {
        next if $t =~ /\Alane:[A-Za-z0-9_.\/-]+\z/;
        my @sides = $t =~ /\A(.+?) @ (.+)\z/s or return 0;
        for my $side (@sides) {
            my @w = split / /, $side, -1;
            return 0 unless @w && @w <= $PROD_TARGET_WORDS;
            return 0 if grep { $_ !~ $PROD_TARGET_WORD_RE || $PROD_CLAUSE_WORDS{ lc $_ } } @w;
        }
    }
    return 1;
}

# The default branches of the remotes origin and upstream in cwd (refs/remotes/<r>/HEAD), the
# spec's "the remote's default branch" of protected-push; () outside git.
my %DEFAULT_BRANCHES;
sub _default_branches {
    my ($cwd) = @_;
    $cwd //= skills::util::cwd();
    return () unless defined $cwd;
    $DEFAULT_BRANCHES{$cwd} //= do {
        my @b;
        for my $r (qw(origin upstream)) {
            my $x = eval { skills::gitfacts::line(skills::gitfacts::git($cwd, 'symbolic-ref', '--short', '-q', "refs/remotes/$r/HEAD")) };
            push @b, $1 if defined $x && $x =~ m{\A\Q$r\E/(.+)\z};
        }
        \@b;
    };
    return @{ $DEFAULT_BRANCHES{$cwd} };
}

# lint(\@lines, prev_lines => {line => 1}, tag_re => qr, note => text,
#      chain => [{text, checked => {U-n => 1}}], transcript => path | undef,
#      quote_floor => [quote_floor(ctx, sid)], spent => spent(…), context_only => 1 | undef)
#   -> {blocking => [[rule, where]…], advisory => [...], checked => [U-n…], lines => n,
#       unchecked => n, context => n, classes => [outward ids of checked approvals],
#       origins => {U-n => origin class word} for the checked ids,
#       words => {U-n => 1} for those of them whose words alone were found}
# context_only (a plugin handoff turn, 0.1.2): every own line must be the context-only form
# (approval-plugin-turn otherwise); its quote is still checked (approval-quote), and no id is
# returned as checked. Without it a context-only own line is accepted too, never checked, and a
# usable line whose action this session was refused for is `approval-denied` (the
# transcript's denied calls, transcript::denied_calls, read in memory only).
sub lint {
    my ($lines, %a) = @_;
    my %r = (blocking => [], advisory => [], checked => [], lines => 0, unchecked => 0, context => 0, classes => [], origins => {}, words => {}, why => {});
    return \%r unless enabled();
    my $in = section_lines($lines);
    my ($tag_re, $note) = ($a{tag_re}, $a{note} // '');
    my $cx_ok = context_enabled();
    my $cx_only = $a{context_only} && $cx_ok ? 1 : 0;
    # In a plugin handoff turn every shape fault is reported as approval-plugin-turn, whose fix
    # names the context-only form (approval-shape's fix asks for once or
    # standing and a state, the opposite).
    my $shape = $cx_only ? 'approval-plugin-turn' : 'approval-shape';
    my $dn_ok = !$cx_only && denied_enabled();
    my (@own, @dup);
    for my $i (0 .. $#$lines) {
        my $l = $lines->[$i];
        my $tagged = $tag_re && $l =~ $tag_re ? 1 : 0;
        my $where = 'line ' . ($i + 1);
        if (!$in->{$i}) {
            # An approval line outside the section: new ones are flagged; a line carried
            # byte-identical from the base or own file, or a tagged carried line, is context.
            push @{ $r{blocking} }, [ $shape, $where ] if is_approval_line($l) && !$tagged && !$a{prev_lines}{$l};
            next;
        }
        next unless $l =~ /\S/;
        $r{lines}++;
        if ($tagged) {
            # In a plugin handoff turn this is approval-plugin-turn too.
            push @{ $r{blocking} }, [ $shape, $where ] unless $l =~ $LINE_RE && $l =~ /"[^"]+"/ && index($l, $note) >= 0;
            next;
        }
        my $e;
        if ($cx_only) {
            # A plugin handoff turn: only the context-only form of the probe: a usable line,
            # one with a scope or state word, one without the note, and one with the question or
            # a denial note are blocked (neither was probed on a plugin handoff).
            $e = parse_context_line($l);
            if (!$e || $e->{question} || $e->{denied}) { push @{ $r{blocking} }, [ 'approval-plugin-turn', $where ]; next }
        } else {
            $e = parse_line($l) // ($cx_ok ? parse_context_line($l) : undef);
            # A denial note on a line that is no context line: the action was denied, so the
            # line must be context only (never a denial note on a usable approval).
            if (!$e) { push @{ $r{blocking} }, [ ($dn_ok && $l =~ /\bdenied\b/i ? 'approval-denied' : 'approval-shape'), $where ]; next }
            # A usable line that parses with a denial note in its action, targets or after
            # `given` (the user's words and the question are not read).
            if ($dn_ok && !$e->{context}) {
                my $at = index($l, " — action $e->{action} · targets ");
                if ($at >= 0 && substr($l, $at) =~ /·\s*denied\b/i) { push @{ $r{blocking} }, [ 'approval-denied', $where ]; next }
            }
        }
        # One line per id: approvals_checked lists ids, so a second line
        # with a checked line's id would ride on its check. In any handoff turn (0.1.3: a
        # plugin turn; 0.1.4: a handoff the user asked for too) such a line
        # in the plain context-only form (no question, no denial note) waits for the quote check:
        # when the earlier line fails its quote (publish moves it), this one is the id's only line
        # and stays or moves on its own check; while the earlier line stays it refuses as before.
        $e->{where} = $where;
        if (grep { $_->{id} eq $e->{id} } @own, @dup) {
            if ($e->{context} && !$e->{question} && !$e->{denied}) { push @dup, $e; next }
            push @{ $r{blocking} }, [ $shape, $where ];
            next;
        }
        push @own, $e;
    }
    # A usable line whose action this session was refused for (see _denied).
    if ($dn_ok && grep { !$_->{context} } @own) {
        my $calls = defined $a{transcript} && defined &transcript::denied_calls ? transcript::denied_calls($a{transcript}, $a{sid}) : undef;
        my @keys = map { _deny_keys($_) } @{ $calls || [] };
        if (@keys) {
            my @keep;
            for my $e (@own) {
                if (!$e->{context} && _denied($e, \@keys)) { push @{ $r{blocking} }, [ 'approval-denied', $e->{where} ]; next }
                push @keep, $e;
            }
            @own = @keep;
        }
    }
    # 0.1.29: an approval the own chain holds as used or denied, or that a Superseded mark ends, stays
    # so: a line that makes it usable again, or its words under a new id, fails like a quote that is
    # not the user's (publish moves it to a re-ask).
    if (my @usable = grep { !$_->{context} && !$_->{used} } @own) {
        my $ended = skills::core::ledger_ended(join "\n", @$lines);
        my $used = [ grep { $_->{used} || $_->{denied} } @own ];
        for my $e (@usable) {
            my $why = _spent_why($e, $a{spent}, $ended, $used);
            @{$e}{qw(failed quote_res why)} = (1, 0, $why) if defined $why;
        }
    }
    my @ask;
    for my $e (grep { !$_->{failed} } @own, @dup) {
        if ($e->{context}) { if (_carried_context($e, $a{chain})) { $e->{ok} = 1; next } }
        elsif (my $d = _carried($e, $a{chain})) { $e->{ok} = 1; $e->{words} = $d->{words}{ $e->{id} }; $e->{origin} = _origin_word($d->{origins}{ $e->{id} }); next }
        push @ask, $e;
    }
    if (@ask) {
        my ($fok, $floor) = ref $a{quote_floor} eq 'ARRAY' ? @{ $a{quote_floor} } : (1, undef);
        my (@org, @why, @words);
        my $res = defined $a{transcript} && $fok
            ? skills::core::quotes_found($a{transcript}, [ map { _ask($_) } @ask ], $a{sid}, after => $floor, origins => \@org, why => \@why, words => \@words)
            : undef;
        for my $k (0 .. $#ask) {
            my $v = $res ? $res->[$k] : undef;
            # Words found (0.1.27): enough for an action that is no gate; the record keeps that the
            # target was not named (`words`). A context-only line keeps the strict rule.
            if (!$v && !$ask[$k]{context} && defined $words[$k] && _words_carry($ask[$k])) {
                ($v, $org[$k]) = (1, $words[$k]);
                $ask[$k]{words} = 1;
            }
            $ask[$k]{quote_res} = $v;
            if ($v) { $ask[$k]{ok} = 1; $ask[$k]{origin} = _origin_word($org[$k]) }
            elsif (defined $v) { $ask[$k]{failed} = 1; $ask[$k]{why} = $why[$k] }
        }
    }
    # The verdict of a quote check: approval-unchecked, or approval-quote with the reason
    # (`why`: copy, claim or pasted, else none; move_why words it).
    my $verdict = sub {
        my ($e) = @_;
        return unless exists $e->{quote_res};
        if (!defined $e->{quote_res}) { push @{ $r{advisory} }, [ 'approval-unchecked', $e->{where} ]; $r{unchecked}++ }
        elsif ($e->{failed}) { push @{ $r{blocking} }, [ 'approval-quote', $e->{where} ]; $r{why}{ $e->{where} } = $e->{why} if defined $e->{why} }
    };
    $verdict->($_) for @own;
    # A waiting line (plugin turn): a duplicate while the id's earlier line stays, else on its own.
    my %hold = map { ($_->{id} => $_) } @own;
    for my $e (@dup) {
        my $h = $hold{ $e->{id} };
        if ($h && !$h->{failed}) { push @{ $r{blocking} }, [ $shape, $e->{where} ]; next }
        $hold{ $e->{id} } = $e;
        push @own, $e;
        $verdict->($e);
    }
    # 0.1.16 (second review): a line that says standing while the user's words hold no standing
    # phrase reads as once (standing_words); say so, so the model sees why it will be re-asked.
    if (skills::spec::lint_ids()->{advisory}{'approval-standing-words'}) {
        for my $e (grep { !$_->{context} && !$_->{failed} && ($_->{scope} // '') =~ /\Astanding\b/ && !standing_words($_->{quote}) } @own) {
            push @{ $r{advisory} }, [ 'approval-standing-words', $e->{where} ];
        }
    }
    my %cls;
    # A context-only line is never checked: it grants nothing, here or after a resume.
    $r{context} = scalar grep { $_->{context} } @own;
    for my $e (grep { $_->{ok} && !$_->{context} } @own) {
        push @{ $r{checked} }, $e->{id};
        $r{origins}{ $e->{id} } = $e->{origin} // 'unknown';
        $r{words}{ $e->{id} } = 1 if $e->{words};
        $cls{$_} = 1 for @{ classes($e)->{outward} };
    }
    $r{classes} = [ sort keys %cls ];
    return \%r;
}

# ---- moved approvals (0.1.3)
# On 0.1.2, 8 of 15 publish calls were refused, each by approval-quote or approval-plugin-turn;
# the model went round between the two rules or deleted the whole section. Publish now moves such
# a line out of `## Approvals` into `## Open questions` as a re-ask (the user's words kept as
# context, the action, its targets and the rule in plain words) and publishes; the line is gone
# from the section, so it is never listed in approvals_checked, never hashed and never measured
# as an approval (the made-up-quote guard holds: nothing outside `## Approvals` counts). Only an
# own (untagged) approval line inside the section moves; a tagged line, a line outside the section,
# a shape fault of a handoff the user asked for and approval-denied still refuse.
our %MOVE_RULES = map { $_ => 1 } qw(approval-quote approval-plugin-turn);
our $OPEN_HEADING = '## Open questions';
# code_sections(\@lines) -> {index => 1} for every line (its `## ` heading too) of a section, a
# `## ` heading to the next (or the text before the first), that holds a line with a run of 3 or
# more backticks or tildes anywhere in it, a blockquote or HTML line (`>`, or `<` and a letter,
# `/`, `!` or `?`, first after any indent and list markers: a list marker in an HTML
# block is raw text, so no item starts there) or a line indented 4 or more columns that is not a
# list continuation (a list item nested less than 4 columns past its parent's text, or a line with
# no blank line right above it indented less than 4 columns past the text of the list item it is
# in; tabs to the next column of 4). A line where any of its leading list markers is followed by
# more than 4 columns counts as code, whether or not that marker starts an item. No
# item starts on a thematic break (`* * *`), a lone marker (an empty item, or a setext underline:
# `-`) or an ordered marker other than `1.` or `1)` in an open paragraph (CommonMark lets none
# interrupt one; micromark not `01.` either), so a line under them is measured from the item
# around them (each made a 4-column code line pass as a list continuation). Where
# unsure, the section counts. move_lines and skills::lint::fix rewrite nothing there (0.1.6:
# reviews of 0.1.5 each found a CommonMark shape that fence_lines misread, and a wrong
# rewrite inside a code block is worse than a refusal, so no block is guessed at).
sub code_sections {
    my ($lines) = @_;
    # $adv->($w, $s): the column after $s when it starts at column $w; $cols: from the margin.
    my $adv = sub { my $w = $_[0]; $w += $_ eq "\t" ? 4 - $w % 4 : 1 for split //, $_[1]; $w };
    my $cols = sub { $adv->(0, $_[0]) };
    # $pc: the text column of the item holding the paragraph open on the line above (0: the margin;
    # undef: none open; a heading or a break closes it).
    my (%out, @sec, $bad, @item, $blank, $pc);
    my $end = sub { if ($bad) { $out{$_} = 1 for @sec } (@sec, $bad, @item, $blank, $pc) = () };
    for my $i (0 .. $#$lines) {
        my $l = $lines->[$i] // '';
        $end->() if $l =~ /\A##\s/;
        push @sec, $i;
        next if $bad;
        if ($l !~ /\S/) { ($blank, $pc) = (1, undef); next }
        if ($l =~ /`{3}|~{3}/ || $l =~ m{\A[ \t]*(?:(?:[-*+]|[0-9]+[.)])[ \t]+)*(?:>|<[A-Za-z/!?])}) { $bad = 1; next }
        # Any marker of the line's leading markers followed by more than 4 columns, whether or not
        # it starts an item (a nested `- 1.      x`, or `2.      x` after a break, a
        # heading or a lazy line, was read past). A running column keeps a long line linear (0.1.7:
        # re-measuring the prefix took 2.5 s for a 10,001-character `- - … x`).
        my $at = 0;
        pos($l) = 0;
        while ($l =~ /\G([ \t]*)([-*+]|[0-9]{1,9}[.)])([ \t]+)(?=\S)/gc) {
            my $c = $adv->($at, "$1$2");
            $at = $adv->($c, $3);
            if ($at - $c > 4) { $bad = 1; last }
        }
        next if $bad;
        my ($ws, $m, $sp, $rest) = $l =~ /\A([ \t]*)(?:([-*+]|[0-9]{1,9}[.)])([ \t]+|\z))?(.*)\z/s;
        my $w = $cols->($ws);
        my $brk = $l =~ /\A[ \t]*([-*_])(?:[ \t]*\1){2,}[ \t]*\z|\A {0,3}#{1,6}(?:[ \t]|\z)/;
        undef $m if defined $m && !$brk && ($rest eq '' || ($m =~ /\A[0-9]/ && $m !~ /\A1[.)]\z/ && defined $pc && $w >= $pc));
        # A list item's text starts after its marker and 1 to 4 spaces.
        pop @item while @item && $item[-1] > $w;
        my $rel = $w - (@item ? $item[-1] : 0);
        if ($rel >= 4 || (!defined $m && $w >= 4 && ($blank || !@item))) { $bad = 1; next }
        $blank = 0;
        if ($brk) { $pc = undef; next }
        unless (defined $m) { my $t = @item ? $item[-1] : 0; $pc = $t if !defined $pc || $t < $pc; next }
        my $c = $cols->($ws . $m . $sp);
        push @item, $c;
        $pc = $c;
    }
    $end->();
    return \%out;
}
# The rule each moved line broke, in plain words (the Open questions item and the ADVISORY line).
our %MOVE_WHY = (
    short => 'a quote under 4 words counts only as the user\'s whole message, or one line of a numbered reply, answering your message that names its target; the name may be missing for an ordinary action, never for a gate, a force, a delete or a rewrite',
    long => 'these words are not in a message the user typed in this session or in their answer to a question dialog, or do not ask for this push or merge to a protected branch',
    plugin => 'the plugin asked for this handoff, not the user, so an approval in it may only be written in the context-only form',
    dup => 'another line of Approvals already has this id, and each id may hold one line',
    copy => 'these words are only in messages copied from another session (a fork or a background copy), not typed in this session',
    claim => 'these words come before another session took this one over by resuming its handoff, and only messages after that count',
    'denied-here' => 'this handoff records that the action of an approval in the same words was denied',
    'used-here' => 'this handoff records an approval in the same words as used, and it was given once',
    used => 'an earlier handoff of this session line records this approval, or one in the same words, as used, and it was given once',
    denied => 'an earlier handoff of this session line records that the action of this approval, or of one in the same words, was denied',
    ended => 'a Superseded line of this session line ended this approval, or one in the same words',
    pasted => 'the message holding these words also holds an approval line or a re-ask item, so it was pasted and none of its words count',
);

# move_why(rule, line, reason) -> the plain-words reason a line failing `rule` cannot carry. In a
# plugin handoff turn a line already in the plain context-only form fails only as a second line
# with one id (lint, "One line per id"), so that is its reason. An approval-quote line whose words
# are only in a row that does not count for another reason (lint's `why`: copy, claim, pasted)
# gets that reason, else the plain rule (a short quote's, or a longer one's).
sub move_why {
    my ($rule, $l, $why) = @_;
    if ($rule eq 'approval-plugin-turn') {
        my $e = parse_context_line($l);
        return $e && !$e->{question} && !$e->{denied} ? $MOVE_WHY{dup} : $MOVE_WHY{plugin};
    }
    return $MOVE_WHY{$why} if defined $why && $why =~ /\A(?:copy|claim|pasted|(?:used|denied)(?:-here)?|ended)\z/;
    my ($q) = ($l // '') =~ /\bU-[0-9]+:\s*approval\s+"(.+?)"/;
    my @w = grep { length } split /\s+/, $q // '';
    my $sw = do { no warnings 'once'; $transcript::SHORT_WORDS } // 4;
    return @w && @w < $sw ? $MOVE_WHY{short} : $MOVE_WHY{long};
}

# move_lines(body, [[rule, where]…], {where => reason}, other texts…) -> (new body, [{line, id, q,
# rule, why, refs => [line…], see => [line…], see_both => [line…]}…], [[rule, where]…] kept,
# {new line => draft line}, {moved-text line number => draft line number})
# Each blocking item of %MOVE_RULES on an own approval line of `## Approvals` moves that line to
# `## Open questions` as `- Q-<n>: re-ask before acting: <action> · targets <…> · words recorded as
# the user's: "<…>"[ (answer to "<…>")][ · denied <how> <stamp>] (was U-<k>; not carried: <why>)
# · owner user · raised by agent · unasked` (a line that does not parse: `as written: <its text
# after U-<k>: approval>`). Never `U-<k>:`, so no ledger or approval reader takes it; a message
# that pastes it never counts as the user's words (transcript.pm, $PASTED). Q numbers: the next
# free one above every Q-<n> in the body and the other texts (the base, the own file and the
# stage's ledger.md: spec §4 keeps ids across a chain), in line order. A denied context line keeps
# its denial note (the next session sees the action was refused). A lone `none` there is
# replaced; the item goes before a `Queued:` line (queue.md: that line stays last) and after a
# table with a blank line between. A section left with no line is dropped. Any other item is
# kept (it still refuses); without an Open questions section nothing moves.
# References: elsewhere in the file (not in `## Approvals`, not on a tagged line
# or a re-ask item, not in a code_sections section) an exact `U-<k>` token of a moved id, outside
# double quotes and backticks, not an end of an id range, not a file name (`U-7.txt`) and not the
# second id of a word range (`U-6 to U-7`), now reads its `Q-<m>` (refs: the draft's line
# numbers), unless the id is moved twice or a kept line still holds it (`- U-<k>:`). A "see
# Approvals" pointer reads "see Open questions" on every line once `## Approvals` is dropped;
# while the section keeps lines, only on a line where a moved id was rewritten, and "see Approvals
# and Open questions" when that line also cites the id of a kept approval line (see and see_both,
# on the last moved line's entry; 0.1.4). The fourth value maps each line this rewrite
# changed to its draft text, so the re-lint keeps a carried line carried (lint `carried_as`); the
# fifth maps each line of the new body to its draft line, so the re-lint's line numbers can be
# printed as the draft's (publish, 0.1.4).
sub move_lines {
    my ($body, $items, $reasons, @other) = @_;
    my @lines = split /\n/, $body // '', -1;
    my $in = section_lines(\@lines);
    my $tag_re = skills::spec::regex_at('carry.tag_re');
    my (%mv, @keep);
    for my $it (@{ $items || [] }) {
        my ($n) = $MOVE_RULES{ $it->[0] } && ($it->[1] // '') =~ /\Aline ([0-9]+)\z/ ? ($1) : ();
        my $i = defined $n ? $n - 1 : -1;
        if ($i >= 0 && $in->{$i} && is_approval_line($lines[$i]) && !($tag_re && $lines[$i] =~ $tag_re)) {
            $mv{$i} //= $it->[0];
            next;
        }
        push @keep, $it;
    }
    my ($oq) = grep { $lines[$_] =~ /\A##\s/ && index($lines[$_], $OPEN_HEADING) == 0 } 0 .. $#lines;
    return ($body, [], $items || [], {}, {}) unless %mv && defined $oq;
    my $qn = 0;
    for (@lines, grep { defined } @other) { while (/\bQ-([0-9]+)\b/g) { $qn = $1 if $1 > $qn } }
    my (@moved, @add);
    for my $i (sort { $a <=> $b } keys %mv) {
        my $l = $lines[$i];
        my $why = move_why($mv{$i}, $l, ref $reasons eq 'HASH' ? $reasons->{ 'line ' . ($i + 1) } : undef);
        my $e = parse_line($l) // parse_context_line($l);
        my ($id) = $l =~ /\b(U-[0-9]+):\s*approval\b/;
        my $what;
        if ($e) {
            my ($ask) = $l =~ /"\Q$e->{quote}\E"( \(answer to ".+?"\))? — action /;
            $what = "$e->{action} · targets $e->{targets_text} · words recorded as the user's: \"$e->{quote}\"" . ($ask // '');
            if ($e->{denied}) {
                my ($dn) = $l =~ /( · denied [^·]+?)(?: · given .+)?\z/;
                $what .= $dn if defined $dn;
            }
        } else {
            (my $rest = $l) =~ s/\A.*?\bU-[0-9]+:\s*approval\s*//;
            $what = "as written: $rest";
        }
        # Never an approval line outside the section (approval-shape reads `U-<k>: approval`).
        $what =~ s/\b(U-[0-9]+):(\s*approval\b)/$1$2/g;
        my $q = 'Q-' . ++$qn;
        push @add, "- $q: re-ask before acting: $what (was $id; not carried: $why) · owner user · raised by agent · unasked";
        push @moved, { line => $i + 1, id => $id, q => $q, rule => $mv{$i}, why => $why };
    }
    # References to a moved id, and "see Approvals" pointers on the lines that cite one.
    my %n_id;
    $n_id{ $_->{id} }++ for grep { defined $_->{id} } @moved;
    my %to = map { ($_->{id} => $_) } grep { defined $_->{id} && $n_id{ $_->{id} } == 1 } @moved;
    for my $i (grep { !$mv{$_} } 0 .. $#lines) {
        delete $to{$1} if $lines[$i] =~ /\A\s*(?:[-*+]\s+)?(U-[0-9]+):/;
    }
    # The ids of the approval lines that stay in `## Approvals` (0.1.4: a pointer on a line
    # citing one of them and a moved id names both sections).
    my %kept_id;
    for my $i (grep { $in->{$_} && !$mv{$_} } 0 .. $#lines) { $kept_id{$1} = 1 if $lines[$i] =~ /\b(U-[0-9]+):\s*approval\b/ }
    my $drop = !grep { $lines[$_] =~ /\S/ && !$mv{$_} } keys %$in;
    my (@see, @see2, %was);
    my $codesec = code_sections(\@lines);
    for my $i (0 .. $#lines) {
        # 0.1.4: a fenced code block is left alone, its fence lines too (0.1.6: its whole
        # section, and one with a quote, an HTML line or an indented code line).
        next if $codesec->{$i};
        next if $in->{$i} || $mv{$i} || ($tag_re && $lines[$i] =~ $tag_re) || $lines[$i] =~ /\(was U-[0-9]+; not carried:/;
        my @seg = split /("[^"]*"|“[^”]*”|`[^`]*`)/, $lines[$i], -1;
        my @even = grep { $_ % 2 == 0 } 0 .. $#seg;
        my ($hit, $kept) = (0, 0);
        for my $k (@even) {
            my $orig = $seg[$k];
            # Not an end of an id range (`..`, en dash), nor a file name (`U-7.txt`), nor the
            # second id of a word range (`U-6 to U-7`, 0.1.4).
            $seg[$k] =~ s{(?<![\w-])(?<!\.\.)(?<!–)(U-[0-9]+)(?![\w-])(?!\.\.|–)(?!\.\w)}{
                my ($id, $at) = ($1, $-[0]);
                my $m = $to{$id};
                if ($m && substr($orig, 0, $at) !~ /\bU-[0-9]+ to \z/) {
                    push @{ $m->{refs} }, $i + 1 unless @{ $m->{refs} || [] } && $m->{refs}[-1] == $i + 1;
                    $hit++;
                    $m->{q};
                } else { $kept++ if $kept_id{$id}; $id }
            }ge;
        }
        # "see Approvals": once the section is dropped, every pointer reads "see Open questions";
        # while it keeps lines, only a pointer on a line citing a moved id changes (0.1.4), to
        # "see Approvals and Open questions" when the line cites a kept approval's id too.
        my $both = !$drop && $kept;
        my $pt = 0;
        if ($drop || $hit) {
            for my $k (@even) {
                $pt += $seg[$k] =~ s{\b([Ss]ee (?:the )?)(## )?Approvals\b}{ my $h = $2 // ''; $both ? "$1${h}Approvals and ${h}Open questions" : "$1${h}Open questions" }ge;
            }
        }
        push @{ $both ? \@see2 : \@see }, $i + 1 if $pt;
        my $new = join '', @seg;
        $was{$new} = $lines[$i] if $new ne $lines[$i];
        $lines[$i] = $new;
    }
    $moved[-1]{see} = \@see if @see;
    $moved[-1]{see_both} = \@see2 if @see2;
    # Each line's draft line number (0.1.4: the re-lint's line numbers are printed as the
    # draft's); an inserted item takes its moved approval's line, a blank line before it the first
    # item's.
    my @org = map { $_ + 1 } 0 .. $#lines;
    my @new = (0) x @lines;
    # Open questions: its body runs to the next main heading.
    my $end = $oq + 1;
    $end++ while $end <= $#lines && !($lines[$end] =~ /\A##\s/ && $lines[$end] !~ /\A###/);
    my @sec = @lines[ $oq + 1 .. $end - 1 ];
    my @sorg = @org[ $oq + 1 .. $end - 1 ];
    my @snew = (0) x @sec;
    my @add_org = map { $_->{line} } @moved;
    my @body_idx = grep { $sec[$_] =~ /\S/ } 0 .. $#sec;
    if (@body_idx == 1 && $sec[ $body_idx[0] ] =~ /\A\s*none\s*\z/) {
        splice @sec, $body_idx[0], 1, @add;
        splice @sorg, $body_idx[0], 1, @add_org;
        splice @snew, $body_idx[0], 1, (1) x @add;
    } else {
        my ($qd) = grep { $sec[$_] =~ /\A[\s>|*-]*Queued:/ } 0 .. $#sec;
        my $at = defined $qd ? $qd : (@body_idx ? $body_idx[-1] + 1 : 0);
        my @ins = @add;
        my @iorg = @add_org;
        if ($at > 0 && $sec[ $at - 1 ] =~ /\A\s*\|/) { unshift @ins, ''; unshift @iorg, $add_org[0] }
        splice @sec, $at, 0, @ins;
        splice @sorg, $at, 0, @iorg;
        splice @snew, $at, 0, (1) x @ins;
    }
    splice @lines, $oq + 1, $end - $oq - 1, @sec;
    splice @org, $oq + 1, $end - $oq - 1, @sorg;
    splice @new, $oq + 1, $end - $oq - 1, @snew;
    # The moved lines leave `## Approvals`.
    my (@out, @oorg);
    for my $i (0 .. $#lines) {
        next if !$new[$i] && $mv{ $org[$i] - 1 };
        push @out, $lines[$i];
        push @oorg, $org[$i];
    }
    # An `## Approvals` left with no line is dropped (the template omits an empty section).
    my $ai = section_lines(\@out);
    my ($ah) = grep { $out[$_] =~ /\A\Q$HEADING\E\s*\z/ } 0 .. $#out;
    if (defined $ah && !grep { $out[$_] =~ /\S/ } keys %$ai) {
        my %d = map { $_ => 1 } ($ah, keys %$ai);
        my @k = grep { !$d{$_} } 0 .. $#out;
        @out = @out[@k];
        @oorg = @oorg[@k];
    }
    my %map = map { ($_ + 1 => $oorg[$_]) } 0 .. $#oorg;
    return (join("\n", @out), \@moved, \@keep, \%was, \%map);
}

# One quote check's ask: the quote, the targets and the action (the matching-item rule reads the
# action's words), and for words found (transcript.pm) the action's verbs and the tests of a
# text answered and of the words themselves; `grants` for a push or merge to a shipped protected
# name, which stands for both tests, and `listed` (_listed).
sub _ask {
    my ($e, $cwd, $derive) = @_;
    my $verbs = _verbs_of($e);
    my $c = classes($e, $cwd);
    # In a summary (`derive`) every answer that holds the words is kept, the newest first: which one
    # counts is decided with the whole session known (_settle).
    my $keep = sub {
        my ($now) = @_;
        my (%args, @hit);
        $e->{hits} = \@hit;
        return (all => 1, hit => sub { my ($n) = @_; unshift @hit, [ $n, @{ $args{$n} } ] if $args{$n} && !(@hit && $hit[0][0] == $n); pop @hit if @hit > $LOOK },
                grants => sub {
                    # Of numbered lines the one that answers its own item.
                    return 0 if defined $_[4] && !$now->(@_);
                    $args{$transcript::AT} = [ @_ ];
                    delete $args{$_} for grep { $_ < $transcript::AT } keys %args;
                    return 1;
                });
    };
    # A summary's record that says more than an ordinary push or merge, or that no form reads (0.1.27
    # live check): the act is read from the user's words and the question they answer (_heard_act).
    if ($derive && !defined $c->{prod} && !@{ $c->{mine} } && ($e->{unread} || defined $c->{gate})) {
        $e->{heard} = 1;
        return { quote => $e->{quote}, targets => $e->{targets}, action => $e->{action}, both => 1, verbs => $verbs,
                 listed => sub { _listed($e, @_) }, fits => sub { 0 }, says => sub { '' },
                 $keep->(sub { _heard_act($e, $cwd, @_) ? 1 : 0 }) };
    }
    return { quote => $e->{quote}, targets => $e->{targets}, action => $e->{action}, both => $c->{plain} || $c->{ord}, verbs => $verbs,
             listed => sub { _listed($e, @_) },
             (!$c->{ord} ? () : $derive ? $keep->(sub { _grants($e, $c->{ord}, $cwd, @_) || _conditional($e, $cwd, @_) ? 1 : 0 }) : (grants => sub { _grants($e, $c->{ord}, $cwd, @_) })),
             fits => sub { _fits($e, $verbs, $cwd, $_[0]) },
             says => sub { _says($e, $verbs, $cwd, $_[0]) } };
}

# _listed(entry, words, text answered) -> 1 when the words, or the question they answer, name a branch of the
# user's `protected_branches` for a push or a merge whose record leaves it out ("Merge !41 into
# qa-env?" recorded as "merge !41"): a push or merge there always asks.
sub _listed {
    my ($e, $words, $text) = @_;
    my $pb = skills::core::protected();
    return 0 unless $e->{action} =~ /\b(?:push|merg|land|integrate|ff\b|fast-forward|squash)/i;
    my @s = map { $_->[1] } _sentences($text);
    my ($ask) = grep { /[?\x{ff1f}]/ } reverse @s;
    for my $w (map { split /[\s`'"*,;()\[\]<>|]+/ } transcript::_chars($words // ''), defined $ask ? $ask : @s) {
        $w =~ s/\A[^\w.~\/]+|[^\w]+\z//g;
        next if $w !~ /\w/;
        for my $n ($w, ($w =~ m{\A[^/]+/(.+)\z} ? $1 : ())) { return 1 if defined skills::core::protected_user($n, $pb) && index("$e->{action} $e->{targets_text}", $n) < 0 }
    }
    return 0;
}

# _verbs_of(entry) -> [stems] of the action's verbs, taken from its words, no list of verbs: the
# first word (of a git, gh or glab command its subcommand) and the first word after a comma, an
# "and", a "then" or a command separator, unless that is a small word, a target or no plain word. A
# noun taken for a verb only makes more to be found in the text (it asks).
my %SMALL = map { $_ => 1 } qw(a an the this that these those both all each every any it its them their my our no not never without
    only in into on onto to up from for with by at of as after before once when if until while local);
sub _verbs_of {
    my ($e) = @_;
    my $act = _plain_words($e->{action});
    $act =~ s/ · .*//;
    1 while $act =~ s/[,;]? \(?$AFTER\)?\z//;
    my %t = map { lc $_ => 1 } grep { !/\Atags?\z/i } ($e->{targets_text} // '') =~ m{([\w./-]+)}g;
    my @v;
    for my $c (split /\s*(?:&&|\|\||[;,|])\s*|\s+(?:and|then)\s+/, $act) {
        my @w = grep { !/\A-/ } split / /, $c;
        if (@w && $w[0] =~ /\A(?:git|gh|glab)\z/) { shift @w; shift @w while @w > 1 && $w[0] =~ /\A(?:pr|mr|release|and|then)\z/ }
        shift @w while @w && $w[0] =~ /\A(?:and|then)\z/;
        my $w = lc($w[0] // '');
        next if $w !~ /\A[^\W\d_]+(?:-[^\W\d_]+)*\z/ || $SMALL{$w} || (@v && $t{$w});
        push @v, join '-', map { transcript::stem($_) } split /-/, $w =~ s/\A(?:squash|ff)-//r;
    }
    # An act that only prepares or looks, beside another one, need not have been asked for.
    my @do = grep { !/\A(?:prepar|draft|check|verify|review|list|show|read)\z/ } @v;
    return @do ? \@do : \@v;
}

# _names(text, cwd) -> {branch|mr|repo|remote => {name => 1}}: what a text names that is
# recognisable: a merge request's id, this repository's own owner/repo, a remote, a word with a
# slash that is no file, a protected name and a branch that exists here. "release" and "stable" are
# branches only beside a word that says so.
sub _names {
    my ($s, $cwd) = @_;
    my (%n, $prev);
    my $repo = _repo($cwd);
    my $pre = skills::spec::regex_at('protected_branch_re');
    my %def = map { $_ => 1 } _default_branches($cwd);
    $s = $s // '';
    $n{mr}{ 0 + $1 } = 1 while $s =~ /(?:(?<![\w!])[!#]|\b(?:MRs?|PRs?|merge requests?|pull requests?) [!#]?|merge_requests\/|\/pull\/)([0-9]{1,6})\b/gi;
    my @w = map { s/\A[^\w.~\/]+|[^\w]+\z//gr } split /[\s`'"*,;()\[\]<>|]+/, $s;
    for my $i (0 .. $#w) {
        my $w = $w[$i];
        next if $w eq '' || $w =~ m{://} || $w !~ m{\A\w[\w./-]*\z};
        if ($repo->{slug}{ lc $w }) { $n{repo}{ lc $w } = 1; next }
        if ($w =~ /\A(?:origin|upstream|fork)\z/i) { $n{remote}{ lc $w } = 1; next }
        if ($w =~ s{\A($RM)/(?=.)}{}) { $n{remote}{ lc $1 } = 1 }
        my $by = lc(($i ? $w[$i - 1] : '') . ' ' . ($w[$i + 1] // ''));
        next if $w =~ /\A(?:releases?|stable)\z/i && $by !~ /\A(?:to|into|onto|branch)\b|\bbranch\z/;
        $n{branch}{$w} = 1 if ($pre && lc($w) =~ $pre) || $def{$w} || _branch_word($w, $cwd);
    }
    return \%n;
}

# _asked(text) -> [stems] of the words of a text that can ask for an act: none of a report
# ("pushed"), nor of a clause that refuses it or puts it off ("not", "later").
sub _asked {
    my $ask = join ' ', grep { !/\b(?:not|no|never|later|without|cannot)\b|n['\x{2019}]t\b/i } split /[.!?:;,\n]+/, $_[0] // '';
    return [ map { transcript::stem($_) } grep { !/ed\z/i } $ask =~ /([^\W\d_]+)/g ];
}

# _fits(entry, verbs, cwd, text) -> 1 when a text the user's words reply to asks for the action
# (0.1.27): each verb of the action stands in it by stem (_asked), and it names nothing else
# (_same_target).
sub _fits {
    my ($e, $verbs, $cwd, $text) = @_;
    return 0 unless @$verbs;
    my %w = map { $_ => 1 } @{ _asked($text) };
    for my $v (@$verbs) { return 0 if grep { !$w{$_} } split /-/, $v }
    return _same_target($e, $cwd, $text);
}

# _says(entry, verbs, cwd, quote) -> `act` when the user's own words hold a verb of the action and
# name nothing else, `open` when they hold neither but have a clause that refuses nothing, else ''.
# "ship", "publish" and "release" are one verb here: shipping a version is releasing it, so "ship
# what's ready" covers "push, tag, release", not a bare push.
sub _says {
    my ($e, $verbs, $cwd, $quote) = @_;
    my $one = sub { $_[0] =~ /\A(?:ship|publish)\z/ ? 'releas' : $_[0] };
    my %w = map { $one->($_) => 1 } @{ _asked($quote) };
    return '' unless %w && _same_target($e, $cwd, $quote);
    return scalar(grep { !grep { !$w{$_} } map { $one->($_) } split /-/, $_ } @$verbs) ? 'act' : 'open';
}

# _same_target(entry, cwd, text) -> 1 when a text that names anything recognisable (_names) names the
# target: one of the names is the target's, and of each kind the target has, one is; a protected
# branch among the targets must be named when any branch is. The target's names are those of the
# targets field, else of the action; a push or merge that names no remote goes to origin. A target
# of no recognisable kind (files, a channel) contradicts none.
sub _same_target {
    my ($e, $cwd, $text) = @_;
    $cwd //= skills::util::cwd();
    my $said = _names($text, $cwd);
    return 1 unless %$said;
    my $t = _names(($e->{targets_text} // '') ne '' ? $e->{targets_text} : $e->{action}, $cwd);
    # Merge requests as targets: the branch they go into stands in the action.
    if (!$t->{branch} && $e->{action} =~ /\b(?:in)?to (.+)/i) { my $b = _names($1, $cwd)->{branch}; $t->{branch} = $b if $b }
    return 1 unless grep { $_ ne 'remote' } keys %$t;
    $t->{remote} //= _names($e->{action}, $cwd)->{remote} // { origin => 1 };
    if ($said->{branch}) {
        my $pre = skills::spec::regex_at('protected_branch_re');
        my %def = map { $_ => 1 } _default_branches($cwd);
        return 0 if grep { (($pre && lc($_) =~ $pre) || $def{$_}) && !$said->{branch}{$_} } keys %{ $t->{branch} || {} };
    }
    my $hit = 0;
    for my $k (keys %$said) {
        my $m = grep { $t->{$k}{$_} } keys %{ $said->{$k} };
        return 0 if !$m && $t->{$k};
        $hit ||= $m || $k eq 'repo';
    }
    return $hit ? 1 : 0;
}

# The user's words for a push or merge to a shipped protected name (0.1.27): a closed rule, so what is
# not recognised asks. A list of refusals never closes: three rounds of one each left new holes.
#
# _grants(entry, _ordinary's reading, cwd, words, text answered, how, message, item number, descriptions) -> 1
# when the words approve the recorded action. `how`: `item` (the text answered is one numbered item),
# `label` or `dialog` (the words are a picked option or another answer in a dialog, the text is its
# question), else ''.
#   1. The words only locate the message they stand in; all of it is read, so the verdict does not
#      hang on where a quote stops (_around). Of numbered answers only the one with the words counts,
#      with every unnumbered line. Lines in a code fence and quoted with ">" are not the user's.
#   2. The message is read clause by clause (_read). A clause is a REQUEST when, after small openers
#      (please, yes, you can), all of it parses by _act; an ASSENT when it is a word of
#      transcript::$YES or a standing phrase; a CONDITION when it begins as one; or a REMARK of a
#      closed set (_remark: thanks, "CI is green", "I checked the diff", what to do after the act:
#      "tell me when it is done", "then continue with the docs", each closed to its last noun, so that
#      "then through a PR" and "next sprint" are none). A refusal, a time or a condition is read before
#      any remark. Any other clause makes it ask, and so does a sentence over $LONG characters.
#   3. An assent takes its request from the text answered: its last sentence that asks (_asking).
#      A condition Claude sets for itself beside it (_own_terms), or a picked option's description
#      that tells of anything but that act (_described), makes it ask.
#   4. The request must cover the recorded action (_covers), and hold no condition that the record
#      does not hold too (_held).
$B = qr/(?<![^\W_])/;      # word edges that hold for Cyrillic too
$E = qr/(?![^\W_])/;
# Words that refuse, put off, narrow or give a time. No clause that holds one is ignored.
$HOLD = qr/$B(?:no|not|nope|nah|never|cannot|\w+n't|dont|without|nobody|none|nothing|neither|wait|stop|cancel|hold|holding|skip|later|pause|abort|postpone|delay|avoid|undo|revert|refrain|forget|block|leave|except|only|myself|ourselves|first|before|until|till|unless|instead|rather|yet|let (?:me|us)(?! know)|today|tonight|tomorrow|soon|(?:mon|tues|wednes|thurs|fri|satur|sun)days?|weekend|weeks?|months?|hours?|minutes?|morning|noon|afternoon|evening|lunch|не|ні|нет|ни|нельзя|нікол\w*|ніхто|никогда|никто|нічого|ничего|ніяк\w*|никак\w*|жодн\w*|без|крім|кроме|окрім|тільки|лише|только|лишь|зачекай\w*|почекай\w*|чекай\w*|подожди\w*|погоди\w*|жди|стоп|зупини\w*|останови\w*|стій|стой|пізніше|позже|потім|потом|спочатку|спершу|сначала|перед|до|поки|пока|рано|сама?|самі|сами|завтра|сьогодні|сегодня|ввечері|вечером|вранці|утром|(?:по)?неділ\w+|(?:по)?недел\w+|тиж\w+|вівтор\w+|вторник\w*|серед[уаи]|сред[уаы]|четвер\w*|п'ятниц\w+|пятниц\w+|субот\w+|суббот\w+|годин\w*|час[уа]?|хвилин\w*|минут\w*|nein|nicht|nichts|kein\w*|nie|niemand|niemals|ohne|außer|nur|warte\w*|später|erst|erstmal|zuerst|vorher|vor|bevor|bis|noch|morgen|heute|abend\w*|stopp?|halt|lass\w*|selbst|selber|\w+tags?|woche\w*|stunden?|minuten?|hang on|(?:one|a) (?:sec|second|moment|min)|пауз\w*)$E/i;
# Phrases with such a word that refuse nothing.
my $CALM = qr/$B(?:(?:i )?(?:don't|do not) (?:care|mind)(?: about)?|no (?:problem|worries|rush|objections?)|не против|не проти|kein problem)$E/i;
my $CALMED = qr/(?:(?:with |about |to )?(?:it|that|this|the (?:rest|docs?|readme|wording|name|scope))|(?:from|on) my side|from me|at all|here)/i;
# An act the record does not hold may be ruled out: "do not deploy", "no PR needed".
my $NOACT = qr/(?:(?:and|but) )?(?:(?:please )?(?:no|do not|don't|without)(?: need for)?(?: an?| the| any)? (deploy(?:ing|ment)?|releas(?:e|ing)|publish(?:ing)?|tag(?:ging|s)?|(?:open(?:ing)? )?(?:an? )?(?:PR|MR|pull request|merge request)|force(?:[- ]push(?:ing)?)?|merg(?:e|ing)|rebas(?:e|ing)|squash(?:ing)?)(?: (?:is )?(?:needed|necessary|required))?(?: (?:yet|it|this|anything|please|for (?:this|it|that)))*)/i;
# Phrases that approve without asking again; each is an assent.
my $NOASK = qr/$B(?:(?:there is |there's )?no need to ask|(?:you )?(?:don't|do not) (?:need to |have to )?ask|without asking|не питай|можеш не питати|без питань|не спрашивай|можешь не спрашивать|без вопросов|frag nicht|ohne (?:zu fragen|nachfrage))(?: me)?(?: again)?$E/i;
$OTHER = qr/$B(?:or|або|чи|или|либо|oder)$E/i;
# The remarks (_remark), each a closed list to its last word: "yes, and through a PR" and "yes, next
# sprint" differ from "yes, and then the docs" by their nouns alone. A state that is good, and of what; what a
# count names; a finished check of the user's; a wish to be told; how the work goes on after the act.
my $GOOD = qr/(?:(?:all |now |really |very )*(?:green|good|nice|fine|ok|okay|ready|done|right|great|correct|clean|approved|finished|perfect))/i;
my $DET = qr/(?:the|all|both|my|your|our|its|these|those|full|unit|local|last|[0-9]+)/i;
my $TESTS = qr/(?:tests?|specs?|checks?|CI|pipelines?|suites?|gates?|builds?|linter)/i;
my $STATUS = qr/(?:(?:$DET )*(?:it|this|that|everything|all|both|$TESTS|diffs?|changes?|commits?|code|docs?|changelog|readme|pages?|tables?|charts?|text|fix|main|$MR[0-9]+)(?: (?:is|are|looks?|seems?|reads?)|'s) $GOOD|(?:$DET )*$TESTS(?: has| have| all)* (?:pass(?:ed|es)?|green)|$GOOD|(?:все|всё) (?:добре|хорошо|гаразд))/i;
my $COUNTED = qr/(?:[0-9]+|one|two|three|four|five|all) (?:[a-z-]+ )?[a-z]+/;
my $WHOLE = qr/(?:all|both|all of (?:it|them)|both of them|(?:all|both|all (?:[2-9]|two|three|four|five))(?: (?:commits|changes))?|all [2-9])/i;
my $CHECKED = qr/(?:i(?:'ve| have)?(?: also| just| already)* )?(?:checked|reviewed|tested|read|verified|looked (?:at|through)|fixed|seen|saw|updated|finished)(?: (?:it|them|that|this|everything|all of it|$MR[0-9]+|(?:the|your|all) (?:(?:last|new|whole|full) )?(?:diffs?|changes?|commits?|code|plan|reports?|pages?|docs?|readme|changelog|text|tables?|charts?|summary|list|MR|PR|fix|typos?|tests?)))?/i;
# What the work after the act may be about. None is a review, a test run, a branch or a merge request: "yes, then
# the tests" may put the act off or change it. $DOC: named alone behind "then" or "next:".
my $ADJ = qr/(?:the|your|our|my|this|these|its|all|both|another|an?|new|old|other|remaining|open|rest of the|current|design|status|usage|merged|stale|unused|temp|temporary)/i;
my $DOC = qr/(?:(?:$ADJ|readme|docs?|report) )*(?:docs?|documentation|readme|changelog|release notes|notes|pages?|pictures?|images?|charts?|tables?|texts?|wording|typos?|reports?|summary|backlog|todos?|tickets?|issues?|worktrees?|backups?|disk|disk usage|logs?|benchmark|bench|(?:task|phase|step|item|topic|ticket) #?[0-9]+)|die dokus?|die dokumentation|документаці\w+|документаци\w+|доки/i;
my $OBJ = qr/(?:$DOC|(?:$ADJ )*(?:plan|work|list|rest|tasks?|steps?|items?|phases?|topics?)|(?:the )?next(?: (?:one|version|release|task|step|item|phase|topic|page|ticket|issue|thing|MR|PR))?|(?:der|die|dem|den) (?:doku|dokumentation|nächsten? (?:aufgabe|schritt|punkt|phase|version))|наступн\w+ (?:задач|крок|фаз|верс|пункт)\w*|следующ\w+ (?:задач|шаг|фаз|верс|пункт)\w*|фаз\w+ [0-9]+)/i;
my $ONWARD = qr/(?: (?:in|of|on|for|with|to) $OBJ)?(?: (?:too|again|as well|now|please|afterwards|after that|then|будь ласка|пожалуйста|bitte))*(?: (?:if|when|while) (?:there (?:is|are) |there's )?(?:anything|something|work|any|more)(?: (?:is|are|left|open|more|still|remains?|remaining|else|to do))*)?/i;
# The ends of an act the user wants to hear of.
my $ENDS = qr/(?:the|it|that|this|all|everything|something|anything|you|you're|it's|is|are|has|have|been|push|merge|release|main|jobs?|run|$TESTS|goes|went|gets?|done|green|red|finish(?:ed|es)?|completed?|ready|through|out|in|live|pushed|merged|released|there|online|fails?|failed|breaks?|broke|wrong|pass(?:es|ed)?|and|буде|будет|все|всё|це|це|закінчиш|закончишь|готово|готовий|готов|зелений|зелёный|пройде|пройдёт|es|alles|fertig|ist|grün|durch)/i;
my $TELL = qr/(?:(?:let (?:me|us) know|tell (?:me|us|the team|everybody|everyone)|lmk|ping me|report(?: back)?|keep me posted|скажи|дай знати|дай знать|повідом|сообщи|напиши мені|напиши мне|sag (?:mir )?bescheid|sag mir|melde dich)(?: (?:мені|мне))?(?: (?:when|once|after|as soon as|if|коли|як|когда|как|wenn|sobald)(?: $ENDS)+| if (?:i|you) need (?:(?:to (?:run|do) )?(?:anything|something)|help|to run (?:any|a|some) commands?)| about it| here| how it (?:went|goes)| (?:the )?(?:results?|outcome|numbers|hash|link)(?: after(?:wards)?)?)?)/i;
my $GOES = qr/(?:(?:continue|proceed|move on|carry on|go on|keep going|mach weiter|weiter)(?: (?:with|to|on|mit|zu) (?:$OBJ|$MR[0-9]+))?|(?:продовжуй|переходь|продолжай|переходи)(?: (?:з|із|до|с|со|к|to) $OBJ)?)/i;
my $STARTS = qr/(?:(?:start|begin)(?: with| on)?|починай|почни|начинай|начни|fang)(?: (?:з|із|с|со|mit))? (?:$OBJ|$MR[0-9]+|(?:version )?$TAG)(?: an)?/i;
my $NEXT = qr/(?:update|fix|add|write|close|finish|prepare|clean up|rename|work on|watch|shorten|онови|обнови|виправ|исправь|aktualisiere) $OBJ|(?:delete|remove|close) the (?:(?:source|old|merged|feature) )?(?:branch|worktree)|watch (?:the )?$TESTS|(?:check|look at) (?:the )?(?:disk(?: usage)?|worktrees?|backups?|backlog)/i;
# A look at something may come before the act unless the user says "then" ("yes, and show me the page").
my $LOOKS = qr/(?:look at|look into|check|show me|explain|clean) $DOC|rebase $MR[0-9]+|pull(?: main)?/i;
# How a condition begins, and the ones that say no more than "when you can".
$CONN = qr/(?:(?:but|and) )?(?:after|once|when(?:ever)?|if|as soon as|as long as|assuming|provided|providing|given|in case|pending|subject to|depending on|за умови|при условии|vorausgesetzt|unter der bedingung|після|коли|якщо|як тільки|щойно|после|когда|если|как только|nach|nachdem|wenn|sobald|falls|sofern)$E/i;
my $FREE = qr/(?:when(?:ever)?|as soon as|once|if) (?:(?:you|you're|it|it's|that|that's|they|they're|all|everything|is|are|feel) )*(?:ready|possible|can|like|want)/i;
# What may open a request, and what may follow a request or an assent and says nothing of its own.
my $OPEN = qr/(?:jetzt|зараз|сейчас|please|kindly|and|so|but|also|just|now|alright|all right|great|perfect|cool|you (?:can|may)(?: now| also)?|(?:can|could) you|i(?:'d| would)? (?:want|like) you to|feel free to|go ahead(?: and| with)?|i (?:approve|confirm)|let'?s|always|you have my (?:ok|okay|yes|approval|go-ahead) to|(?:you are|you're) free to|ok(?:ay)? to|run(?= git push )|будь ласка|прошу|можеш|можете|можна|і|й|та|пожалуйста|можешь|можно|а|bitte|du kannst|du darfst|kannst du|gerne?)$E/i;
my $TAIL = qr/(?:please|now|right now|right away|straight away|immediately|asap|already|again|directly|then|too|here|for me|thanks|thank you|thx|yourself|by yourself|on your own|from now on|any ?time|always|(?:to|with|by|from) me|when ready|whenever|будь ласка|зараз|негайно|одразу|дякую|пожалуйста|сейчас|прямо|сразу|спасибо|мені|мне|bitte|jetzt|sofort|direkt|gleich|danke(?: dir)?|тут|здесь|hier|$FREE)/i;
my $THANKS = qr/(?:(?:many )?thanks|thank you|thx|дякую|спасибо|danke|great|good|nice|perfect|cool)(?: (?:work|job|dir|you|a lot|so much|(?:work|job) today))?/i;
my $THANKFOR = qr/(?:(?:many )?thanks|thank you|thx|дякую|спасибо|danke) (?:for|за|für) (?:the|your|this|that|all|den|die|das) (?!.*\b(?:PR|MR|merge request|pull request|branch)s?\b)[\w' -]+/i;
# Assents beside transcript::$YES that need more than a word.
my $SURE = qr/\+1|absolutely|definitely|(?:fine|ok|okay|good) (?:by|with|for) me|(?:yes )?you (?:can|may)|all (?:is )?(?:good|fine|green)|(?:you have |you've got )?my (?:ok|okay|yes|approval|go-ahead)|(?:(?:that|this|it|all|everything) )?(?:looks|sounds|is) (?:good|fine|ok|okay|great)|fine|sure thing|no objections?|k|ye|yess+|i(?: am|'m) (?:ok|okay|fine) with (?:it|this|that)|let'?s (?:go|do (?:it|this|that))|do (?:all of it|it all|them all|all|both)|(?:it|that|this|all|everything)(?:'s|s) (?:good|fine|ok|okay|great)|(?:все|всё) (?:виглядає|выглядит) (?:добре|хорошо|нормально)|(?:(?:das|alles) )?sieht gut aus|do|do this|mach|mach das|mach es|зроби це|роби це|сделай это|делай это/i;
# An assent that may only mean "I see": it counts when nothing else stands beside it.
my $WEAK = qr/\A(?:fine|ok|okay|ок|окей|добре|гаразд|хорошо|ладно|(?:(?:that|this|it|all|everything) )?(?:looks|sounds|is) \w+)\z/i;
# "go ahead and <something else>" agrees to that, not to what was asked.
my $GOON = qr/\A(?:$OPEN )*(?:go|go ahead|go on|proceed)\z/i;
# How a sentence of the text answered asks: what follows is the request.
my $YOUR = qr/$B(?:your|a) (?:yes|ok|okay|go|approval|go-ahead|confirmation) (?:to|for|on)$E/i;
my $LEAD = qr/(?:$YOUR|$B(?:(?:please )?(?:confirm|approve)|(?:shall|should|may|can|could) (?:i|we)|(?:do|would) you (?:want|like) (?:me|us) to|want me to|(?:is it |are you )?(?:ok|okay|fine|ready|good|clear)(?: for me| with you)? to|чи (?:мені|можна|можу)|мені|можна|можу я|підтверди|мне|можно(?: мне)?|могу я|подтверди|soll ich|sollen wir|darf ich|kann ich|bestätige)$E)/i;
my $IFYOU = qr/\Aif you (?:agree|approve|confirm|like|want|say (?:so|yes)|are ok(?:ay)?(?: with (?:it|that))?),? (?:then )?(?=i(?:'ll| will)$E)/i;
my $WILL = qr/\A(?:i will|i'll|i'd|i would(?: now)?|i am going to|i'm going to|next i will|я зроблю|я сделаю|ich mache)$E/i;
# A question that only asks for a yes to the sentence before it.
my $TAGQ = qr/\A(?:is (?:that|this) (?:ok|okay|fine|alright)|ok|okay|agreed|agree|alright|all right|right|yes|fine|добре|гаразд|згоден|згодна|ок|хорошо|согласен|согласна|einverstanden|in ordnung|passt das|oder|(?:shall|should|may|can) i(?: go ahead| proceed| do (?:it|that|so))?|go|yes\/no)\z/i;
# A step that may stand before "and push": work on the change itself. Any other clause before an
# "and" may be the subject of the verb ("Dmytro will commit and push to main").
my $WORKS = qr/\A(?!.*:)(?!.*\b(?:reviews?|QA|approvals?|sign-?off)\b)(?!.*\b(?:how|that|who|which|why|whether|about|to|for)\b)(?:$OPEN )*(?!\S+(?: \S+)*? (?:this|these|following|lines?|text|sentences?|words)$E)(?:commit|fix|add|update|bump|finish|apply|format|write|save|squash|approve|закоміть|закоммить|виправ|исправь)$E/i;
# Shipping a version is its push, its tag and its release; "release it" is the release alone.
my $VERSION = qr/(?:(?:the )?(?:next |new |gated |tested |ready )*(?:version|release|build)(?: $TAG)?|$TAG|it|this|that|them|everything|(?:what(?:ever)?(?:'s| is| you have)?|all that is|everything that is) ready|all)/i;
my $SHIPS = qr/\A(ship|publish|release|tag)(?: $VERSION)?((?:, and|,| and) release(?: it)?)?\z/i;
# A bare list of acts ("commit, push and merge"): beside "from now on" or "feel free to" it is a
# standing permission for each of them, whatever the source.
$ACTS = qr/(?:commit|push|merge|fast-forward|tag|release|ship|publish)/i;
my $LIST = qr/\A$ACTS(?:(?:, and |, | and )$ACTS)*\z/;

# _counted(text) -> 1 when a text in parentheses only counts, names or tells a state.
sub _counted {
    for my $c (split /, | and /, $_[0]) {
        return 0 if $c =~ /\A$HOLD\z/ || $c !~ /\A(?:$COUNTED|$STATUS|$NOFORCE|$FF|yes\/no|[0-9a-z][\w.\/-]*)\z/;
    }
    return 1;
}

# _english(text) -> the text with single spaces, without quote marks, and with the small words and
# the push and merge verbs of the Ukrainian, Russian and German forms put in English, so that _act
# can read "зроби push в main" and "auf main pushen". Anything else stays and is not recognised.
sub _english {
    my $s = transcript::_chars($_[0] // '');
    $s =~ s/[\x{2018}\x{2019}\x{2bc}]/'/g;
    $s =~ s/[`"*\x{201c}\x{201d}\x{201e}\x{ab}\x{bb}]//g;
    $s =~ s/\s+/ /g;
    $s =~ s/\A | \z//g;
    $s =~ s/$B(?:pls|plz|pleas)$E/please/gi;
    $s =~ s/$B(can|could) u$E/$1 you/gi;
    $s =~ s/${B}u (?=(?:can|may)$E)/you /gi;
    $s =~ s/$B(?:psuh|pushh|puhs)$E/push/gi;
    $s =~ s/$B(?:merg|mrege|megre)$E/merge/gi;
    $s =~ s/${B}go ahed$E/go ahead/gi;
    $s =~ s/${B}commit ?\+ ?push$E/commit and push/gi;
    $s =~ s/\A(?:a )?direct (?=push to )//i;
    $s =~ s/\Apush,? tag,? (?:and )?release\z/push, tag and release/i;
    $s =~ s/${B}cut (?:the|a) release$E/release it/gi;
    $s =~ s/$B(merge(?: (?:it|$MR[0-9]+))?) (?:with|as)(?: an?)? squash(?: commit)?$E/$1/gi;
    my $do = qr/(?:з?роби(?:ти|мо)?|зробіть|с?дела(?:й|йте|ть)|mach(?:e|en|st)?)(?: (?:bitte|einen|den|ein|das|мені|мне))*/i;
    $s =~ s/$B(?:пуш|пушик)$E/push/gi;
    $s =~ s/$B$do (?=(?:push|merge|commit)$E)//gi;
    $s =~ s/$B$do (?:реліз|релиз|release)$E/release it/gi;
    # "залей в main" puts the work there; without "to" it may be an upload.
    $s =~ s/$B(?:залий|залей)(?= (?:(?:все|всё|зміни|изменения|це|это) )?(?:в|у|на) )/push/gi;
    $s =~ s/\x{1f44d}[\x{1f3fb}-\x{1f3ff}]?/ yes /g;
    $s =~ s/\A +| +\z//g;
    $s =~ s/  +/ /g;
    $s =~ s/$B(?:за|з|с)?пуш(?:и|ь|ити|ить|іть|те|ни|ай)?$E|${B}пушимо?$E|$B(?:за)?push(?:e|en|ити|ить|и|ь)$E/push/gi;
    $s =~ s/$B(?:за|з|с)?мерд?ж(?:и|ь|ити|ить|іть|те)?$E|$B(?:влий|влити|злий|злити|влей|влить|слей|слить|mergen?)$E/merge/gi;
    $s =~ s/$B(?:в|у|на|до|во|auf|nach|zu|in den|in)(?= (?:(?:branch|гілку|ветку|den branch) )?[A-Za-z0-9_][A-Za-z0-9_.\/-]*(?:[ ,.!?]|\z))/to/gi if $s =~ /$B(?:push|merge)$E/i && $s !~ /$B(?:in this|in the|in order)$E/i;
    $s =~ s/$B(?:гілку|ветку|den branch)$E/branch/gi;
    $s =~ s/$B(?:це|його|її|это|его|её|es|das)$E/it/gi if $s =~ /$B(?:push|merge)$E/i;
    $s =~ s/$B(?:(?:die )?änderungen|зміни|изменения)$E/changes/gi;
    $s =~ s/$B(?:і|й|та|и|und)$E/and/gi;
    $s =~ s/$B(?:але|но|aber)$E/but/gi;
    $s =~ s/ & / and /g;
    $s =~ s/$B(?:squash|approve)(?: (?:it|![0-9]+|the [MP]R))? and merge$E/merge/gi;
    $s =~ s/(?<=[0-9]) and then (?=[!#]?[0-9])/ and /g;
    $s =~ s/$B(push|commit) (?:this|that|everything|all of it)(?= to | and |\z)/$1 it/gi;
    $s =~ s/ ?[:;]-?[)D]\z//;
    # What stands in parentheses goes when it only counts, names or tells a state ("3 commits, all
    # green"), not when it is a sentence ("Olena does it").
    $s =~ s/ \(([^()]*)\)(?=[ ,.!?]|\z)/_counted($1) ? '' : " ($1)"/ge;
    # The German verb stands last.
    $s =~ s/$B((?:it |changes )?to [\w.\/-]+(?: now| jetzt)?) (push|merge)$E/$2 $1/i;
    return $s;
}

# _sentences(text) -> ([number or undef, sentence], ...): split at line breaks and sentence ends, each
# without its bullet and item number.
sub _sentences {
    my ($text) = @_;
    my @out;
    for my $l (split /\n+/, transcript::_chars($text // '')) {
        $l =~ s/\A\s*(?:[-*+#|\x{2022}]+\s+)*(?:\*\*|__)?//;
        my $n = $l =~ s/\A(?:Q-)?([0-9]{1,3})(?:\*\*|__)?\s*[.):|\x{b7}](?:\*\*|__)?(?=\s|\z)\s*// || $l =~ s/\A([0-9]{1,3}) (?:[-\x{2013}\x{2014}] )?(?=(?:$transcript::YES)$E)//i ? 0 + $1 : undef;
        push @out, map { [ $n, $_ ] } grep { /[^\W_]|\x{1f44d}/ } split /(?<=[.!?\x{ff1f};])\s+/, $l;
    }
    return @out;
}

# _clauses(sentence) -> ([separator before it, clause], ...). A comma, an "and" or a "but" may stand
# inside a request too, so the caller joins them again.
sub _clauses {
    my ($s) = @_;
    $s =~ s/[\s.!?\x{ff1f};,:|]+\z//;
    my @p = split /(, (?:and |but )?| (?:and|but) |,(?=\S)|;| [-\x{2013}\x{2014}]+ | ?[()] ?)/, $s;
    my @out;
    my $sep = '';
    for my $i (0 .. $#p) {
        if ($i % 2) { $sep .= $p[$i]; next }
        next if $p[$i] !~ /\S/;
        push @out, [ $sep, $p[$i] ];
        $sep = '';
    }
    return @out;
}

# _request(clause, cwd, is, noun) -> what the clause asks for, in _act's shape, with
# `cond` => [its conditions] and `standing`; undef when it is no request in this grammar. `noun`: the
# clause follows "confirm" or "your yes to", so "the merges into main" is a request too.
sub _request {
    my ($s, $cwd, $is, $noun) = @_;
    my $yes = $transcript::YES;
    my ($standing, @cond) = (0);
    return undef if $s =~ /[?\x{ff1f}]/;
    while ($s =~ s/\A($OPEN|(?:$yes)$E) +//i) {
        my $o = lc $1;
        $standing = 1 if $o eq 'feel free to';
        $noun = 1 if $o =~ /\Ago ahead with\z|\A(?:i )?(?:approved?|confirm(?:ed)?)\z/;
    }
    while (1) {
        if ($s =~ s/[, ]+($TAIL)\z//i) { $standing = 1 if $1 =~ /\A(?:from now on|any ?time|always)\z/i; next }
        # "without asking" and the rest of _act's small words stay for _act.
        if ($s =~ s/[, ]+($CONN .+)\z//i) { push @cond, $1; next }
        last;
    }
    $s =~ s/\A(?:the |this |a )?(push|merge|release|tag)(?:e?s)?(?: of)?$E/$1/i if $noun;
    # Nothing else can begin a request: do not parse a long clause for it.
    return undef unless $s =~ /\A(?:(?:do )?$ACTS|ff|squash(?:-merge)?|git)$E/i;
    $s =~ s/ (?=without )$NOACT\z// if $s =~ / without /;
    # "all three", "both of them", "them all": the ones the text names.
    $s =~ s/\A(merge|push) (?:them |these )?(?:all|both)(?: (?:of )?(?:them|these|the)| two| three| four| five| [2-9])*(?= (?:in)?to |\z)/$1 them/i;
    $s =~ s/\A(push|merge) (?:directly|straight|now)(?= (?:in)?to )/$1/i;
    $s =~ s/ (?:your|our|my) (?=\w)/ the /gi;
    $s =~ s/\A(?:do )?(push|merge)(?: (?:please|bitte))?(?= |\z)/$1/i;
    $s =~ s/\A(push|merge) what(?:ever)?(?:'s| is) ready(?= (?:in)?to |\z)/$1 it/i;
    # "the retry fix": what is pushed is not compared, so a few words that name nothing may tell it.
    if ($s =~ /\A(?:push|merge) the ((?:[\w-]+ ){1,4})(?:fix(?:es)?|changes?|commits?|updates?|work)(?= (?:in)?to )/i) {
        my ($w, $at, $n) = ($1, $-[1], length $1);
        substr($s, $at, $n) = '' unless $w =~ /$HOLD|$CONN|$OTHER|$B(?:$ACTS|and|to|from|in|on|of)$E|[0-9]/ || %{ _names($w, $cwd) };
    }
    my $r;
    if ($s =~ $LIST) {
        my %a = map { my $x = lc $_; ($x eq 'fast-forward' ? 'merge' : $x eq 'publish' ? 'ship' : $x) => 1 } $s =~ /($ACTS)/g;
        delete $a{commit};
        $r = { acts => \%a, to => [], src => [], ids => [], rem => [], tags => [], all => $standing } if %a;
    }
    elsif ($s =~ $SHIPS) {
        my ($v, $and) = (lc $1, $2);
        my %a = (($v eq 'publish' ? 'ship' : $v) => 1);
        $a{release} = 1 if $and;
        $r = { acts => \%a, to => [], src => [], ids => [], rem => [], tags => [ $s =~ /(?<= )($TAG)$E/g ] };
    }
    else {
        my $repo = _repo($cwd);
        my $x = _plain_words($s);
        $x =~ s{(?<![^ ])(?:git(?:hub|lab)\.com/)?([\w.-]+/[\w.-]+)(?![^ ,])}{$repo->{slug}{ lc $1 } // $1}ge if $x !~ /\Agit /;
        $r = _act($x, $cwd, $is, {}, $repo->{word});
        $r->{text} = $x if $r;
        # "push to main and continue" goes to one branch: a word that is no branch here names none.
        return undef if $r && grep { !$is->($_) && !_branch_word($_, $cwd) } @{ $r->{to} };
    }
    return undef unless $r;
    $r->{cond} = \@cond;
    return $r;
}

# _assent(clause) -> (1 | 2 for a weak one, [conditions]) when the clause agrees, else ().
sub _assent {
    my ($s) = @_;
    my $yes = $transcript::YES;
    my @cond;
    return () if $s =~ /[?\x{ff1f}]/;
    return (1, []) if $s =~ /\A(?:$OPEN )*$NOASK\z/;
    $s =~ s/(?<=go ahead) with (?:it|this|that)$E//i;
    1 while $s !~ /\A(?:$yes)\z/i && $s =~ s/\A$OPEN +//i;
    while ($s !~ /\A(?:$yes)\z/i) {
        next if $s =~ s/ $TAIL\z//i;
        if ($s =~ s/ ($CONN .+)\z//i) { push @cond, $1; next }
        last;
    }
    return ($s =~ $WEAK ? 2 : 1, \@cond) if $s =~ /\A(?:$yes|$SURE)(?:[ \/]+(?:$yes|$SURE|$TAIL))*\z/i;
    return ();
}

# _held(condition, entry) -> 1 when the record holds the same condition: each word of it that names
# something ("CI", "Dmytro") stands in a condition of the action or in what it says of the work
# ("a gated version").
sub _held {
    my ($c, $e) = @_;
    return 1 if $c =~ /\A$FREE\z/;
    my $have = join ' ', "$e->{action} $e->{targets_text}" =~ /($WHEN|\b(?:gated|reviewed|approved|tested)\b)/gi;
    # CI, a pipeline, checks and tests are one thing here.
    my $one = sub { $_[0] =~ /\A(?:ci|pipelines?|checks?|tests?|suites?|builds?)\z/i ? 'ci' : transcript::stem($_[0]) };
    my %h = map { $one->($_) => 1 } $have =~ /([^\W\d_]+)/g;
    my @w = grep { !/\A(?:after|once|when|whenever|if|as|soon|the|its|it|this|that|a|an|all|both|each|and|is|are|has|have|been|green|pass|passes|passed|done|succeeds?|succeeded|finish|finishes|finished)\z/i } $c =~ /([^\W_]+)/g;
    return @w && !grep({ !$h{ $one->($_) } } @w) ? 1 : 0;
}

# _worded(condition, entry) -> 1 when each word of the condition that names something stands in the record.
sub _worded {
    my ($c, $e) = @_;
    my %h = map { transcript::stem($_) => 1 } "$e->{action} $e->{targets_text}" =~ /([^\W_]+)/g;
    return !grep { !$h{ transcript::stem($_) } } grep { !/\A(?:after|once|when|whenever|if|as|soon|the|its|it|this|that|a|an|all|both|each|and|is|are|has|have|been|green|pass|passes|passed|done|succeeds?|succeeded|finish|finishes|finished)\z/i } $c =~ /([^\W_]+)/g;
}

# How many joined clauses _read tries as a request: one request may span $SPAN clauses ("merge !1, !2
# and !3"), and a text with more than $TRIES is not read (it asks). Every try parses, so without a
# bound a long sentence would outlast the hooks.
my $SPAN = 40;
my $TRIES = 160;

# How long a sentence may be: a longer one is not read, for the same reason.
my $LONG = 2000;

# _remark(clause, separator before it, what stands before it, asked) -> 1 for a clause that says
# nothing about whether to act, by a closed set: thanks, a state that is good, a finished check of the
# user, a wish to be told, no care for the rest, an act the record lacks that is ruled out, and (`done`: a
# request or a clear assent stands before it) what comes after the act; 2 for work on the change, which
# counts only before a request. A word of $HOLD makes it none, but in a phrase that refuses nothing. `asked`:
# Claude's own sentence, which a yes agrees to as a whole: it may name what the act is about and other work.
sub _remark {
    my ($t, $sep, $st, $asked, $o) = @_;
    $t =~ s/\A(?:$transcript::YES) //i unless $t =~ /\A$GOES$ONWARD\z/;
    if (my ($a) = $t =~ /\A$NOACT\z/i) {
        my ($k) = lc($a) =~ /(deploy|releas|publish|tag|force|merg|rebas|squash|[pm]r\z|request)/;
        $k = { releas => 'release', merg => 'merge', pr => 'mr', request => 'mr', publish => 'release' }->{$k // ''} // $k // '';
        return $o->{acts}{$k} ? 0 : 1;
    }
    return 1 if $t =~ /\A$THANKS\z/;
    return 1 if $t =~ /\Asquash(?: it| them)?\z/i && $o->{acts}{merge};
    my $x = $t =~ s/$CALM|$NOASK/ /gr;
    # "Then start the docs": the word orders the work behind the act, and only what follows may do so.
    my $then = $st->{done} && $x =~ s/\A(?:(?:and|also) )*(?:then|afterwards|after that|потім|потом|далі|дальше|danach|dann|next(?: (?:task|step|topic|item|up))?:)(?= \S)//i;
    return 0 if $x =~ $HOLD;
    return 1 if $t =~ /\A(?:$THANKFOR|(?!but\z)$OPEN(?: $OPEN)*)\z/;
    return 0 if $sep =~ /but/ || $t =~ /\Abut /i;
    return 1 if ($then ? $x =~ s/\A +//r : $t) =~ /\A(?:$OPEN )*$TELL\z/;
    return 0 if grep { $o->{verbs}{ transcript::stem($_) } } ($x =~ s/\b(?:merge|pull) requests?\b//gir) =~ /([^\W\d_]+)/g;
    if ($t =~ /\A(?:$OPEN )*(?:$STATUS|$CHECKED|$WHOLE)\z/ || $t =~ /\A(?:$OPEN )*$VERSION\z/ && ($asked || $t !~ /$B(?:next|new)$E/i)) {
        return 1 if $asked;
        # Not of another merge request or version than the record's: "yes, !59 is fine", "yes, v2.2.0".
        return 0 if @{ $o->{ids} || [] } && grep { my $i = $_; !grep { $_ == $i } @{ $o->{ids} } } $t =~ /$MR([0-9]+)/g;
        return grep({ !_tag_among($_, $o->{tag} || {}) } $t =~ /(?<![\w.])($TAG)$E/g) ? 0 : 1;
    }
    return 1 if $t =~ /\A(?:$OPEN )*$CALM(?: $CALMED)*\z/;
    if ($asked) {
        return 1 if $t =~ $WORKS || $t =~ /\A(?:$COUNTED|(?:the |these |both |all )?(?:[\w-]+ ){0,3}(?:merge requests?|MRs?|PRs?|commits?|changes|files?|branch(?:es)?)(?: (?:of|from|in|on) [\w .\/-]+)?|[\w.\/-]+)\z/;
        return 0 unless $st->{done};
        # "and tell the team", "then we look at the docs": not a clause with a subject of its own, but for "then".
        return 1 if $then;
        return 1 if ($sep =~ /and/ && $t =~ / / || $t =~ /\A(?:and|also) \S/i) && $t !~ /\A(?:(?:and|also) )*(?:(?i:i|you|he|she|it|we|they|that|this|there|the|a|an|my|our|your|his|her|their|ich|du|er|sie|wir|я|ти|ты|він|он|вона|она|ми|мы|вони|они)$E|[A-Z\x{410}-\x{42f}])/;
    }
    elsif ($st->{done}) {
        (my $y = $x) =~ s/\A +//;
        1 while $y =~ s/\A(?:$OPEN|also) +//i;
        $y =~ s/\A(?:we|i)(?: (?:can|will))? (?=\S)//i if $then;
        return 1 if $y =~ /\A$GOES$ONWARD\z/;
        return 1 if ($then || $st->{req} || $sep =~ /and/ || $t =~ /\A(?:and|also) /i) && $y =~ /\A$NEXT$ONWARD\z/;
        # Releases behind a push the user asked for: more than the record, not another way to it.
        return 1 if $st->{req} && $sep =~ /and/ && $y =~ /\Acreate (?:the |a )?releases?\z/;
        return 1 if ($then || $st->{req} && $sep =~ /and/ || $y =~ / (?:then|after that|afterwards)\z/) && $y =~ /\A$STARTS$ONWARD\z/;
        return 1 if ($then || $st->{req}) && $y =~ /\A$LOOKS$ONWARD\z/;
        return 1 if $then && $y =~ /\A$DOC$ONWARD\z/;
    }
    return !$asked && $t =~ $WORKS ? 2 : 0;
}

# _read(sentences, reading, cwd, is, noun, asked) -> what a list of sentences says: {req => [...], yes => 1 | 2,
# cond => [...], other => n of the remarks beside it, first, last => 1 when its first, last clause is
# a request}, or undef when it holds a clause that is none of them (_grants).
sub _read {
    my ($ss, $o, $cwd, $is, $noun, $asked) = @_;
    my $v = { %$o, verbs => { map { transcript::stem($_) => 1 } keys %{ $o->{acts} }, ($o->{acts}{release} ? 'ship' : ()) } };
    my $out = { req => [], cond => [], other => 0 };
    my ($tries, $work) = (0, 0);
    for my $s0 (@$ss) {
        my $s = $s0;
        return undef if length $s > ($asked ? 8 * $LONG : $LONG);
        # A line that ends in a colon tells what the next one is ("Commit message:").
        return undef if !$asked && $s =~ /:\s*\z/;
        # "can you push to main?" asks for it; any other question makes the words no approval.
        $s =~ s/\A((?:(?:$OPEN|(?:$transcript::YES)),? )*)(?:can|could) you ([^?]+)\?\z/$1$2/i && $s =~ /$B$ACTS$E/ && ($s = "please $s") unless $asked;
        return undef if $s =~ /[?\x{ff1f}]/;
        $s =~ s/\A(approved|confirmed|agreed|yes|ok|okay): /$1, /i;
        my $polite = $s ne $s0 ? @{ $out->{req} } : -1;
        my @c = _clauses($s);
        my ($i, $known, $before) = (0, 1, '');
        CLAUSE: while ($i < @c) {
            my $t0 = $c[$i][1];
            # "ok, then push to main": the "then" follows a yes. After anything else it is a "not yet".
            $t0 =~ s/\Athen //i if $known == 2;
            my $head = "$t0 ";
            1 while $head =~ s/\A(?:$OPEN|(?:$transcript::YES)$E) +//i;
            if ($head eq '' || $head =~ /\A(?:(?:the|this|a|do) )?(?:$ACTS(?:e?s)?|ff|squash(?:-merge)?|git)$E/i) {
                my $end = $i + $SPAN < $#c ? $i + $SPAN : $#c;
                for my $j (reverse $i .. $end) {
                    return undef if ++$tries > $TRIES;
                    my $r = _request($t0 . join('', map { @{ $c[$_] } } $i + 1 .. $j), $cwd, $is, $noun && !$i) or next;
                    # "Dmytro will commit" + "and push to main": the verb may be somebody else's.
                    return undef unless $known;
                    push @{ $out->{req} }, $r;
                    $work = 0;
                    push @{ $out->{cond} }, @{ $r->{cond} };
                    $out->{first} = 1 if !$i;
                    ($i, $known, $out->{last}) = ($j + 1, 1, 1);
                    next CLAUSE;
                }
            }
            my ($sep, $t, $last) = (@{ $c[$i] }, $before);
            $before = $t;
            $i++;
            if (my ($y, $cond) = _assent($t)) {
                $out->{yes} = $y if !$out->{yes} || $y == 1;
                push @{ $out->{cond} }, @$cond;
                $known = 2;
                next;
            }
            if ($t =~ /\A$CONN /) { push @{ $out->{cond} }, $t; $known = 1; next }
            # "go ahead and open the MR" agrees to that.
            return undef if $last =~ $GOON && $sep =~ /and/;
            my $req = @{ $out->{req} } ? 1 : 0;
            my $is_remark = _remark($t, $sep, { req => $req, done => $req || ($out->{yes} // 0) == 1 }, $asked, $v) or return undef;
            $work = 1 if $is_remark == 2;
            next if $t =~ /\A(?:$THANKS|$OPEN(?: $OPEN)*)\z/;
            $out->{last} = 0;
            # Only work on the change itself may stand before an "and push" ("fix the typo and push").
            $known = $i < @c && $c[$i][0] !~ /[,()\x{2013}\x{2014}-]/ && $t !~ $WORKS ? 0 : 1;
            $out->{other}++;
            push @{ $out->{beside} }, $t;
        }
        return undef if $polite >= 0 && @{ $out->{req} } == $polite;
    }
    # Work on the change with no request behind it: "yes, fix the typo" is about that work.
    return undef if $work;
    return $out;
}

# _asking(text, how) -> (the request sentence, 1 when it follows a noun lead) of the text answered: its
# last sentence that asks, by a question mark or by "confirm" or "your yes to". A question that only
# asks "OK?" asks for the sentence before it. Of a numbered item that asks nothing, its first
# sentence. () when there is none, when it offers an "or", or when it refuses.
sub _asking {
    my ($text, $how) = @_;
    $text = _unquoted($text // '');
    my @s = grep { /[^\W\d_]/ } map { $_->[1] } _sentences($how eq 'item' ? $text =~ s/ ?\| ?/\n/gr : $text);
    my ($i) = grep { $s[$_] =~ /[?\x{ff1f}]/ || _english($s[$_]) =~ /\A(?:please )?(?:confirm|approve)$E|$YOUR|$IFYOU/i } reverse 0 .. $#s;
    $i //= 0 if $how eq 'item' && @s;
    return () unless defined $i;
    my $raw = $s[$i];
    my $x = _english($s[$i]) =~ s/[.!?\x{ff1f}\s]+\z//r;
    $x =~ s/(?<=\w),? (?=(?:without|no|not) )$NOACT\z//i;
    my $will = 0;
    if ($x =~ $TAGQ) {
        return () unless $i;
        $x = _english($s[ --$i ]) =~ s/[.!?\x{ff1f}\s]+\z//r;
        $raw = "$s[$i] $raw";
        $will = 1;
    }
    else { $x =~ s/, $TAGQ\z// && ($will = 1) }
    return () if $x =~ /\A(?:can|could|will|would) you (?!like|want)/i;
    $will = 1 if $x =~ s/$IFYOU//;
    return () if _own_terms(\@s, $i);
    $x =~ s/\A(?:чи|ob) +|\A(?:next(?: step)?|last step|now|ready|done): //i;
    return () if $x =~ $OTHER || ($x =~ s/$CALM|$NOASK/ /gr) =~ $HOLD;
    my $noun = 0;
    if ($will && $x =~ s/$WILL +//) { }
    elsif ($x =~ s/\A(.*?)$LEAD:? +//i) {
        my $pre = $1;
        $noun = 1;
        # What follows a colon only describes it.
        $x =~ s/: /, /g;
        return () if $pre =~ /\A$CONN /;
    }
    # "Shall I still push?"
    $x =~ s/\A(?:still|now|then) (?=\w)//i;
    return ($x, $noun, $raw);
}

# _own_terms([sentences], index of the one that asks) -> 1 when Claude ties its own act to a condition or a
# time beside the question: "I would do it after QA signs off". Read are the sentence before, all
# behind it, and any other that names a push, a merge or "do it". What waits for the user's yes is
# none ("I will not push before you say yes"), nor is what follows the act ("CI starts after the push").
my $SELF = qr/$B(?:i|we)(?:'ll|'d)?$E|$B(?:я|ми|мы|ich|wir)$E/i;
my $TERMS = qr/$B(?:first|only|until|till|before|unless|later|wait(?:ing)?|hold|tomorrow|tonight|afterwards|after|once|when(?:ever)?|if|as soon as|(?:mon|tues|wednes|thurs|fri|satur|sun)day|next week|at (?:noon|[0-9])|спочатку|спершу|сначала|після|после|коли|когда|завтра|лише|тільки|только|erst|zuerst|nach|sobald|wenn|morgen|nur)$E|[0-9]:[0-9]/i;
sub _own_terms {
    my ($s, $at) = @_;
    for my $i (0 .. $#$s) {
        next if $i == $at;
        return 1 if length $s->[$i] > $LONG;
        my $x = _english($s->[$i]);
        $x =~ s/$B(?:before|until|till|once|when|if|after|unless|as soon as) (?:you(?:r (?:yes|ok|okay|go|approval|go-ahead))?$E(?: (?:say|agree|approve|confirm|give|are|want|like|tell)\b[\w ']*)?)//gi;
        $x =~ s/$B(?:after|once) (?:the|that|this|it) ?(?:push|merge|is (?:in|pushed|merged))$E//gi;
        # "I would open a pull request for that": another way than the one asked about.
        return 1 if $i >= $at - 1 && $x =~ /$B(?:would|i'd|we'd|rather|recommend|suggest|propose|prefer)$E.*(?:$B(?:PR|MR|pull request|merge request)s?$E|$B(?:not|n't|against)$E)/i;
        next unless $x =~ $TERMS;
        my $act = $x =~ /$B(?:push|merge|do (?:it|that|this|so))(?:e?s)?$E/i;
        next unless $i >= $at - 1 || $act;
        # Told of the past, it is no condition ("After the last fix all tests pass").
        return 1 if $x =~ /$SELF (?:(?:will|would|can|shall|plan to|want to|only|then|first|also|now|just|have to|need to|must) )*(?!(?:have|had|did|was|were|\w+ed)$E)\w/i;
        return 1 if $x =~ /$B(?:it|that|this|push|merge)$E.*(?:\b(?:will|would|could|should)\b|happens?|goes|comes|starts?|follows)/i && $i >= $at - 1;
        return 1 if $x =~ /\A$CONN / && $act;
    }
    return 0;
}

# _described(description, reading, cwd, is) -> 1 when a picked option's description fits a yes: each
# sentence states the recorded act by the grammar of _request, or names no act and no other
# branch, and none holds a word of $HOLD, an "or" or a condition.
sub _described {
    my ($d, $o, $cwd, $is) = @_;
    my %mine = map { $_ => 1 } @{ $o->{to} }, @{ $o->{src} };
    for my $s (map { $_->[1] } _sentences($d)) {
        my $x = _english($s) =~ s/[\s.!;:,]+\z//r;
        $x =~ s/\A(?:i |it |this |that )?(?:will |'ll )?(push|merg|releas|tag|commit)(?:e?s)?(?= )/$1 eq 'merg' ? 'merge' : $1 eq 'releas' ? 'release' : $1/ie;
        $x =~ s/(?: with| as) a (?:merge|squash) commit$E//i if $x =~ /\Amerge /;
        if (my $r = _request($x, $cwd, $is)) {
            return 0 if @{ $r->{cond} };
            return 0 unless _covers($r, $o, $cwd) || !grep({ !$o->{acts}{$_} } keys %{ $r->{acts} }) && !grep({ !$mine{$_} } @{ $r->{to} }, @{ $r->{src} }) && !@{ $r->{rem} };
            next;
        }
        # What comes after the act is no condition of it ("CI runs after the push").
        $x =~ s/$B(?:after|once) (?:the|that|this) (?:push|merge)$E//gi;
        for my $c (split /, | and |; /, $x) {
            next if $c =~ /\A(?:$NOFORCE|$FF)\z/ || _remark($c, '', {}, 0, { acts => $o->{acts}, verbs => {} }) && $c =~ /\A$NOACT\z/i;
            return 0 if $c =~ $HOLD || $c =~ $OTHER || $c =~ /$B$CONN/ || $c =~ /[?\x{ff1f}]/;
            # Somebody else's part in it, a thing still owed, or a way the record does not tell.
            return 0 if $c =~ /$B(?:you|needs?|requires?|missing|still|pending|then|forc(?:e|ed|es|ing)|(?:re|over)writ\w+|reviews|approves|confirms|signs|looks|waits?|waiting)$E/i;
            return 0 if $c =~ /$B(?:beforehand|in between|just|local|(?:does|do|handles?|takes?) (?:it|that|this|over|care|a look))$E/i;
            return 0 if $c =~ /$B(?!commits?$E)(?:$ACTS|deploy|rebas|squash|publish|open|creat)\w*$E|$B(?:PR|MR|pull request|merge request)s?$E/i;
        }
        my $n = _names($x, $cwd);
        return 0 if grep { !$mine{$_} } keys %{ $n->{branch} || {} };
        return 0 if grep { $_ ne $o->{remote} } keys %{ $n->{remote} || {} };
    }
    return 1;
}

# _merged([requests]) -> one: every act and name of them all.
sub _merged {
    my ($rs) = @_;
    my $m = { acts => {}, all => 0, map { $_ => [] } qw(to src ids rem tags) };
    for my $r (@$rs) {
        $m->{acts}{$_} = 1 for keys %{ $r->{acts} };
        push @{ $m->{$_} }, @{ $r->{$_} } for qw(to src ids rem tags);
        $m->{all} ||= $r->{all};
    }
    return $m;
}

sub _grants {
    my ($e, $o, $cwd, $quote, $text, $how, $msg, $num, $desc) = @_;
    $cwd //= skills::util::cwd();
    my $pre = skills::spec::regex_at('protected_branch_re');
    my %def = map { $_ => 1 } _default_branches($cwd);
    my $is = sub { ($pre && lc($_[0]) =~ $pre) || $def{ $_[0] } };
    my @s = _around($quote, $msg, $num) or return 0;
    ($text, $how) = _item_of($text, $how, \@s);
    my @q = map { _english($_->[1] =~ s/ ?\(recommended\)\z//ir) } @s;
    my $w = _read(\@q, $o, $cwd, $is, 0, 0) or return 0;
    if ($how eq 'label') { for my $d (@{ $desc || [] }) { return 0 unless _described($d, $o, $cwd, $is) } }
    my ($r, @cond) = (undef, @{ $w->{cond} });
    my ($ask, $noun) = _asking($text, $how);
    if (@{ $w->{req} }) { $r = _merged($w->{req}) }
    else {
        return 0 unless $w->{yes} && !($w->{yes} == 2 && $w->{other}) && defined $ask;
        my $a = _read([$ask], $o, $cwd, $is, $noun, 1) or return 0;
        # "I am ready to push, shall I run the linter": the request must be what is asked. After a
        # lead or in an item it stands first, else last.
        return 0 unless @{ $a->{req} } && ($noun || $how eq 'item' ? $a->{first} : $a->{last});
        $r = _merged($a->{req});
        push @cond, @{ $a->{cond} };
    }
    # (`conds`: conditions the block prints beside the act, _heard_act)
    return 0 if grep { my $c = $_; !grep({ $_ eq $c } @{ $e->{conds} || [] }) && !_held($c, $e) } @cond;
    # The question's conditions that the record words otherwise ("CI" for its "tests and pipeline") are printed.
    $e->{open} = [ map { _as_written($_, $text) } grep { $_ !~ /\A$FREE\z/ && !_worded($_, $e) } @cond[ @{ $w->{cond} } .. $#cond ] ];
    return 0 if grep { $_ ne $o->{remote} } keys %{ _names(join("\n", @q), $cwd)->{remote} || {} };
    # "release it" is all three acts when the text answered lists them.
    if ($r->{acts}{release} && $o->{acts}{release}) {
        my @l = _sentences($text);
        return 0 if grep { length $_->[1] > $LONG } @l;
        my @all = grep { / push$E.* tag$E.* release$E/i && $_ !~ $HOLD } map { ' ' . _english($_->[1]) } @l;
        @{ $r->{acts} }{qw(push tag)} = (1, 1) if @all;
    }
    return 0 unless _covers($r, $o, $cwd);
    # A standing list of acts does not say that one protected branch goes into another.
    return !grep({ $is->($_) } @{ $o->{bare} }) ? 1 : 0 if $r->{all};
    # A request that names no branch is about what the words around it name.
    my %mine = map { $_ => 1 } @{ $o->{to} }, @{ $o->{src} };
    if (!@{ $r->{to} }) {
        my $n = _names(join("\n", @q), $cwd);
        return 0 if grep { !$mine{$_} } keys %{ $n->{branch} || {} };
        my $near = _names(defined $ask && $how !~ /\A(?:label|dialog)\z/ && %{ _names($ask, $cwd)->{branch} || {} } ? $ask : $text, $cwd);
        my @b = keys %{ $near->{branch} || {} };
        @b = grep { $is->($_) } @b if $o->{acts}{merge};
        return 0 if @b && grep { my $b = $_; !grep { $_ eq $b } @b } @{ $o->{to} };
        return 0 if defined $ask && grep { !$mine{$_} } keys %{ _names($ask, $cwd)->{branch} || {} };
        my $rem = _names($ask // $text, $cwd)->{remote} || {};
        return 0 if %$rem && !$rem->{ $o->{remote} };
    }
    elsif (!@{ $w->{req} }) {
        my $n = _names(join("\n", @q), $cwd);
        return 0 if grep { !$mine{$_} } keys %{ $n->{branch} || {} };
    }
    # A source or a merge request that the request leaves out must be the one the text names.
    my $n = _names($text, $cwd);
    if (!@{ $r->{ids} } && @{ $o->{ids} } && $n->{mr}) { return 0 if grep { !$n->{mr}{$_} } @{ $o->{ids} } }
    my %said = map { $_ => 1 } @{ $r->{src} }, @{ $r->{to} };
    if (my @src = grep { !$said{$_} } @{ $o->{src} }) {
        my %to = map { $_ => 1 } @{ $o->{to} };
        my @b = sort grep { !$to{$_} } keys %{ $n->{branch} || {} };
        my $here = skills::gitfacts::line(skills::gitfacts::git($cwd, 'rev-parse', '--abbrev-ref', 'HEAD')) // '';
        return 0 unless @b ? "@b" eq "@src" : @src == 1 && $src[0] eq $here;
    }
    return 1;
}

# _heard(cwd, words, text answered, how, message, item number) -> (the one request of the words or of the
# question, [the user's conditions], [the question's], the text it was read from, is, the sentence that asks), or ().
sub _heard {
    my ($cwd, $quote, $text, $how, $msg, $num) = @_;
    my $pre = skills::spec::regex_at('protected_branch_re');
    my %def = map { $_ => 1 } _default_branches($cwd);
    my $is = sub { ($pre && lc($_[0]) =~ $pre) || $def{ $_[0] } };
    my $any = { acts => {}, to => [], src => [], ids => [], tag => {} };
    my @s = _around($quote, $msg, $num) or return;
    my ($asked, $ahow) = _item_of($text, $how, \@s);
    return unless _risky($asked, join("\n", map { $_->[1] } @s), $cwd);
    my $w = _read([ map { _english($_->[1] =~ s/ ?\(recommended\)\z//ir) } @s ], $any, $cwd, $is, 0, 0) or return;
    my ($r, $own, $theirs, $from, $raw) = (undef, [ @{ $w->{cond} } ], [], $asked);
    if (@{ $w->{req} }) {
        return if @{ $w->{req} } > 1 || grep { $_ =~ $WORKS } @{ $w->{beside} || [] };
        ($r, $from) = ($w->{req}[0], join "\n", map { $_->[1] } @s);
        $raw = (_asking($asked, $ahow))[2];
    }
    else {
        return unless $w->{yes};
        (my $ask, my $noun, $raw) = _asking($asked, $ahow);
        return unless defined $ask;
        my $a = _read([$ask], $any, $cwd, $is, $noun, 1) or return;
        # Exactly one act: a yes to "fix the typo and push main" is no yes to the push alone.
        return if @{ $a->{req} } != 1 || grep { !/\A(?:$OPEN )*(?:$STATUS|$CHECKED|$COUNTED|$CALM)\z/ } @{ $a->{beside} || [] };
        ($r, $theirs) = ($a->{req}[0], [ @{ $a->{cond} } ]);
    }
    return ($r, $own, $theirs, $from, $is, $raw, $asked);
}

# _heard_act(record, cwd, words, text answered, how, message, item number, descriptions) -> the one ordinary push or
# merge that the user's words ask for, or that the question asks for which they answer, as an entry of its
# own; undef when there is none. The record is the model's own wording and grants nothing: its action
# must begin with that act (_line_of), what it adds may only narrow it, and is printed as its own note.
# The entry then passes the same tests as a record of that wording (_grants).
#   conds  the conditions beside the act: the question's as written, and the user's own, which the
#          record must hold too (_held), as for any record.
#   seen   the commit of the branch the record saw, to compare with the present one.
#   notes  what the record adds; adds  the conditions and orders among it.
my (%HEARD, %GRANTS, %LINE);
sub _heard_act {
    my ($e, $cwd, $quote, $text, $how, $msg, $num, $desc) = @_;
    $cwd //= skills::util::cwd();
    # Every record is held against every answer: what an answer says is read once.
    my $key = join "\0", map { $_ // '' } $cwd, $quote, $text, $how, $msg, $num, @{ $desc || [] };
    my $h = $HEARD{$key} //= [ _heard($cwd, $quote, $text, $how, $msg, $num) ];
    return undef unless @$h;
    my ($r, $own, $theirs, $src, $is, $raw, $ctx) = @$h;
    my @own = @$own;
    my @theirs = @$theirs;
    my ($do, @more) = keys %{ $r->{acts} };
    return undef if @more || $do !~ /\A(?:push|merge)\z/ || @{ $r->{to} } != 1 || $r->{all} || @{ $r->{tags} } || !defined $r->{text};
    my ($to, @ids) = ($r->{to}[0], @{ $r->{ids} });
    return undef if $do eq 'merge' && !@ids == !@{ $r->{src} };
    my $l = _line_of($e, $do, $r, $cwd, $is, [ @own, @theirs ], $raw, $ctx) or return undef;
    # Of several merge requests the record's own.
    if (@{ $l->{mr} }) { my %m = map { $_ => 1 } @{ $l->{mr} }; @ids = grep { $m{$_} } @ids }
    my %h = (map({ $_ => $e->{$_} } qw(n id quote scope state used standing)), record => $e, words => 1,
             action => @ids && $do eq 'merge' ? 'merge ' . join(' and ', map { "!$_" } @ids) . " into $to" : $r->{text},
             targets => [ "branch $to", (map { "branch $_" } grep { $_ ne $to } @{ $r->{src} }), map { "MR !$_" } @ids ]);
    $h{targets_text} = join ', ', @{ $h{targets} };
    my $c = classes(\%h, $cwd);
    return undef if defined $c->{gate} || $c->{loose} || _listed(\%h, $quote, $text);
    my $o = $c->{ord} // _ordinary(\%h, $cwd, $is) or return undef;
    return undef if grep { !_held($_, { action => $e->{rest} // '', targets_text => '' }) } @own;
    # Another act inside a condition would be read as approved.
    return undef if grep { length > 300 || $_ =~ /$WIDER|$B$ACTS(?:e?s|e?d|ing)?$E/i } @own, @theirs;
    local $h{conds} = [ @own, @theirs ];
    return undef unless $GRANTS{ join "\0", $key, $h{action}, $h{targets_text}, @own } //= _grants(\%h, $o, $cwd, $quote, $text, $how, $msg, $num, $desc) ? 1 : 0;
    return { %h, conds => [ map { _as_written($_, $src) } @own, @theirs ], _split_notes($l->{notes}), (defined $l->{seen} ? (seen => "$to \@ $l->{seen}") : ()) };
}

# _conditional(record, cwd, answer...) -> the entry of _heard_act for a plain record that leaves out the condition
# of the question it answers, else undef: as for a record that says more, the block prints the condition in full.
sub _conditional {
    my $h = _heard_act(@_);
    return $h && @{ $h->{conds} } ? $h : undef;
}

# _split_notes([[text, 1 for a condition]...]) -> (notes => [text...], adds => [conditions the summary adds]).
sub _split_notes { my ($l) = @_; return (notes => [ map { $_->[0] =~ s/\A"([^"]*)"\z/$1/r } grep { !$_->[1] } @$l ], adds => [ map { $_->[0] =~ s/\A"([^"]*)"\z/$1/r } grep { $_->[1] } @$l ]) }

# _as_written(condition, text) -> the condition as the text has it: _english drops quote marks and folds some
# words. When its words do not stand there in a row, the whole sentence that asks.
sub _as_written {
    my ($c, $text) = @_;
    my $t = transcript::_chars($text // '');
    my $p = join '[^\w\n]+', map { $_ eq 'to' ? '(?:to|in|on|at)' : quotemeta } $c =~ /(\w+)/g;
    if ($t =~ /(?<!\w)($p\)?)(?!\w)/i) {
        my $x = $1 =~ s/\s+/ /gr;
        $x =~ s/\)\z// if ($x =~ tr/(//) < ($x =~ tr/)//);
        return $x;
    }
    my ($q) = grep { /[?\x{ff1f}]/ } reverse map { $_->[1] } _sentences($t);
    return ($q // $c) =~ s/\s+/ /gr;
}

# The record's own line (0.1.27, second review). Its action must begin with the act the user was asked
# for; every other part is known and harmless (a state, "no force", "as step 3 of the plan"), or the
# question's own condition, or asks, or is printed word for word as the summary's note. Nothing is dropped.
my $SHAS = qr/[0-9a-f]{7,40}(?:\x{2026}|\.\.\.)?/;
# When the state was read; that it was not; how far ahead it is; a push that forces nothing.
my $SINCE = qr/(?:(?:at|from|since|in|as of|by) )?(?:the )?(?:session|conversation)(?:[- ]| )start(?:'s)?(?: (?:git )?(?:status|snapshot))?|when (?:you|i|we|the user) (?:asked|answered|approved|said yes)|(?:when|as) (?:asked|answered)|at (?:the )?(?:time of (?:the )?)?(?:question|answer|approval)(?: time)?/i;
my $UNSEEN = qr/(?:(?:its |the )?(?:local )?(?:tip|head|commit|state) )?(?:not (?:yet )?(?:seen|checked|looked (?:at|up)|read|verified|recorded|noted|known)|unverified|unchecked)(?: now| yet)?(?: (?:whether|if) (?:(?:it|this) is )?(?:ahead|behind|up to date|current)(?: of $RM)?)?/i;
my $AHEAD = qr/[0-9]+ (?:(?:new )?commits? )?ahead(?: of (?:$RM\/)?$NAME)?(?::? $SHAS(?:(?:,| and|, and) $SHAS)*)?/i;
# "does not cover force-push", "covers no force-push": a whole clause that only leaves a force-push out.
my $NOTFORCED = qr/(?:(?:and|but) )?(?:(?:it|this|that|(?:the|this) approval) )?(?:(?:(?:(?:does|do|did|is|are) not|(?:does|do|did|is|are)n['\x{2019}]?t) (?:(?:meant )?to )?(?:cover|include|allow|approve|permit)|not (?:cover|includ|allow|approv|permitt)ing|exclud(?:es|ing))(?: an?| any| the)?|(?:covers?|includes?|allows?|approves?|permits?|covering|including|allowing) no) force[- ]?push(?:es|ing)?/i;
my $GENTLE = qr/$NOFORCE|$NOTFORCED|(?:a )?(?:normal|plain|ordinary|regular|non-?force(?:d)?) push(?: only)?|non-?forced?|(?:an? )?force[- ]push(?:es|ing)? (?:(?:is|are) not|(?:is|are)n['\x{2019}]t|not) (?:covered|approved|allowed|included|permitted)|(?:an? )?force[- ]?push(?:es|ing)? (?:is |are )?excluded|(?:as )?(?:a )?fast-forward(?: only| push)?/i;
my $ITEM = qr/(?:(?:the |its |local |current |branch )*(?:tip|head) )?(?:(?:is |was )?(?:$SHAS|in) )?(?:$SINCE)|(?:(?:the |its |local |current )*(?:tip|head) )?$SHAS|$UNSEEN|$AHEAD|$GENTLE/i;
my $PAREN = qr/ ?\((?:$ITEM)(?:[,;] (?:$ITEM))*\)/;
my $AT_STATE = qr/ at $SHAS(?: $SINCE)?| (?:tip|head) (?:is |was )?$SHAS(?: $SINCE)?|(?: (?:is|was))? ?\@ ?(?:$UNSEEN|(?:(?:the |its |local |current )*(?:tip |head )?$SHAS|(?:the |its |local |current )*(?:tip|head))(?: $SINCE)?)/i;
# "as step 3 of the plan".
my $PLAN = qr/(?:(?:the|this|its|my|our) )?(?:plan|list|order|work|page work|sequence|U-[0-9]+)/i;
my $AS_STEP = qr/(?:(?:the |this )?(?:push|merge) (?:being|is|comes) )?(?:(?:asked|given|meant|planned|listed) (?=as ))?(?:as (?:in )?)?(?:the |a )?(?:(?:last|first|final|next) )?step(?: [0-9]+)?(?: (?:of|in|from|per) $PLAN)?|(?:as )?(?:per|by|in) (?:the )?(?:order (?:of|in) )?$PLAN(?: (?:order|list|plan))?/i;
# An order that points to a step by its number or the plan's id, without a word of $IFS: printed as a condition.
my $ORDER = qr/(?:to be (?:pushed|merged),? )?(?:(?:it )?(?:comes|follows|goes|runs) )?(?:(?:after|once|when|following|behind) )?(?:the )?(?:[\w.-]+ ){0,3}step(?: [0-9]+)?(?: (?:is|has) (?:done|finished))?(?: (?:of|in|per|from|under)(?: the order of)? $PLAN)*/i;
# Harmless too: a limit to the act itself, and this repository. Printed: another act that is ruled out ("no tag"),
# a place at the end and what the push is for.
my $NARROW = qr/(?:(?:and|but) )?(?:only(?: (?:this|that|it))?|nothing (?:else|more)|no (?:other|further|more) (?:branch(?:es)?|commits?|remotes?))|(?:(?:in|of|to|from) )?this (?:repo(?:sitory)?|worktree|checkout|clone)|(?:the )?remote/i;
my $BARRED = qr/(?:(?:and|but) )?(?:no|not|without)(?: an?| any| the)? (?:tags?|tagging|releas(?:es?|ing)|deploy(?:s|ing|ment)?|publish(?:ing)?)(?: (?:or|and)(?: no| an?| any)? (?:tags?|tagging|releas(?:es?|ing)|deploy(?:s|ing|ment)?|publish(?:ing)?))?/i;
my $LASTLY = qr/at the (?:very )?end|after (?:this|that) step|in one go|to (?:publish|share|show) $DOC/i;
# A condition or an order that the summary adds (any clause with one of these words): printed as a condition, since it can
# only narrow the approval. It asks when it ends or holds the approval ($STOPS), or says that a yes is still needed ($NEEDS).
my $IFS = qr/$B(?!given$E)(?:(?:only|but|and) )*(?:not (?:before|until|earlier than|sooner than)|no (?:earlier|sooner) than|conditional on|following|$CONN)(?=\s+\S)/i;
# A connector alone, cut off from its condition ("once: CI is green", "not before (CI is green)").
my $JOIN = qr/(?:(?:only|but|and) )*(?:not (?:before|until|earlier|sooner)(?: than)?|no (?:earlier|sooner) than|conditional on|following|(?!(?:given|pending)$E)$CONN)(?: only)?/i;
my $STOPS = qr/$B(?:forbid\w*|forbad\w*|prohibit\w*|banned|disallow\w*|overrul\w*|overrid\w*|(?<!not )until|till|unless|void\w*|withdr\w+|revok\w+|expir\w*|lapsed|invalid|not valid(?! (?:before|until))|no longer|cancel\w*|supersed\w*|hold(?:s|ing)?|held|froz\w+|paus\w*|stop\w*|postpon\w*|delay\w*|block\w*|wait(?:s|ed|ing)?|skip\w*|later|tomorrow|tonight|not (?:today|now|for|on|to be (?:pushed|merged|used))|must|should|t[ao]k(?:es?|en|ing) (?:it )?back|took (?:it )?back|(?<!be )used|spent|object\w*|(?:said|says) no|(?:no|without) (?:approval|permission)|never again|chang\w+ (?:his|her|their|its|the|my|our) minds?|(?:do(?:es)? not|never|don['\x{2019}]?t) (?:yet )?(?:push|merge|use|do)\w*)$E|~~/i;
my $NEEDS = qr/$B(?:approv\w*|confirm\w*|agree\w*|consent\w*|permission|permit\w*|allow\w*|ok|okay\w*|go-ahead|green light|sign(?:s|ed)?[- ]?off|(?:says?|said|gives?|gave) (?:so|yes|go|it|a|the|ok|his|her|their)|(?:a|an|another|new|second|fresh) (?:yes|question|answer)|(?:re-?)?ask(?:s|ed|ing)?|(?:user|you|owner) (?:(?:still|really|also|has|have) )?(?:wants?|likes?|decides?|has decided|replies|replied|answers?|answered|is (?:fine|happy|ok))|still wanted|with (?:the |my )?(?:user|owner|you)|погод\w*|підтвер\w*|дозвол\w*|соглас\w*|подтверд\w*|разреш\w*|genehmig\w*|zustimm\w*|bestätig\w*)$E/i;
# "must be asked", "not answered yet": the yes is still owed.
my $OWED = qr/$B(?:(?:re-?)?ask|needs? (?:re-?)?asking|(?:must|to|should|shall|will|can|may) be (?:re-?)?(?:asked|requested|given|answered|confirmed)|(?:not|never|nobody|no one) (?:(?:yet|been|has|was) )*(?:asked|requested|given|answered|confirmed)|no (?:answer|reply)|(?:asked|answered|given|said|says) no)$E/i;
# An id in the text: known are only references to the order, the question or the rule it stands for ("per U-1", "step 3 of U-1",
# "after U-2 is done"). In any other text the item says something of the approval ("U-4 forbids it", "ended by U-7"): it asks.
my $GIVEN = qr/(?:set|given|planned|ordered|listed|covered)/i;
my $REFERS = qr/$B(?:(?:(?:as|only) )?(?:per|under|of|in|from|(?<!except )for|to|see|with|following|after|once|when)|$GIVEN by) (?:(?:the|its) )?[UA]-[0-9]+(?:['\x{2019}]s)?(?=\s*\z|[\s,]+(?:question|order|list|plan|rule|sequence|steps?|line|(?:is|was|has) (?:done|finished|met|through|over|complete)|after|once|when|as|at|in|from|for|before|and|but|so)$E)/i;
# "once CI is green, else ask": what to do when the condition fails is a part of it.
my $ELSE = qr/(?:[,;.]\s+|\s+\x{2014}\s+|\s+\(|\s+)(?:(?:or )?else|otherwise|if not|if (?:it|that) is not|if (?:it|that)['\x{2019}]s not),? (?:please )?(?:re-?)?ask(?: (?:me|you|the user|the owner|first|again))*\)?/i;
# An id in brackets at the end of its clause: what goes on behind it ("(U-7) replaces it", "(U-7), smaller") speaks of the approval.
my $IDTAG = qr/\(\s*(?:[UA]-[0-9]+|\(\s*[UA]-[0-9]+\s*\))\s*\)/;
my $STOP = qr/\s*(?:[;)]|\.\s|\.?\s*\z)/;
# "asked at 14:05, answered "yes" at 14:06", "set by the user (U-4)": a report of the question and the answer, printed. All that
# stands behind the verb, up to the end of the sentence or the bracket, is of this list: by the user, in chat, a time, "yes", before
# the compaction, as a step of the plan. With any other rest ("given, now over", "given by Ivan") each part is read as other text is.
my $ATTIME = qr/(?:[0-9]{4}-[0-9]{2}-[0-9]{2}[ T]?)?(?:[0-9]{1,2}:[0-9]{2}(?::[0-9]{2})?)?(?:Z|[+-][0-9]{2}:?[0-9]{2})?(?<=[0-9Z])/;
my $BY = qr/ (?:by (?:you|(?:the )?(?:user|owner))|(?:not )?(?:in|by|through) (?:(?:the|a|an|this) )?(?:(?:question|same|current) )?(?:chat|dialog|text|session|conversation)|(?:(?:at|on) )?$ATTIME|["'\x{201c}\x{2018}]?yes["'\x{201d}\x{2019}]?|before (?:the|this) (?:compaction|summary)|as step [0-9]+(?: of $PLAN)?|$IDTAG)(?![\w-])/i;
my $SAYS = qr/(?:asked|requested|given|answered|confirmed|$GIVEN|(?=$NEEDS)\w+ed)(?![\w-])/i;
my $SAID = qr/(?!(?:\w+ )*(?:yes|approval) (?:\w+ )*(?:asked|requested)$E)(?:(?:the|this|that|yes|question|approval|it|i|we|user|you) )*(?:(?:was|were|is|had|has|been) )*$SAYS(?: and $SAYS)?$BY*/i;
# "only as in U-4": a limit, printed, when nothing goes on behind it.
my $LIMIT = qr/only (?:as (?:in|per|under|set by|stated in|listed in)|per|under|in|by) (?:the )?[UA]-[0-9]+/i;
my $REPORT = qr/(?:\A|(?<=[;,(.\x{2014}\x{e009}]))(\s*)($SAID(?:(?:,? and|,)(?: $SAID|$BY+))*|not (?:in|by|through) (?:an? |the )?(?:question )?(?:dialog|chat|text)|$LIMIT)(?=\s*(?:\)|\.\s|\.?\s*\z))/i;
# A pointer to another entry says nothing of the approval. It is one only as a whole clause: what goes on behind a comma, a dash or a
# colon ("see also U-3, which ended this") speaks of the approval, so the id stays and asks.
my $POINTER = qr/$IDTAG(?=$STOP)|(?:\A|(?<=[;,(.]))\s*(?:cf\.?|see also|same as|rule|(and)) [UA]-[0-9]+(?=$STOP)/i;
# Words that hold an act back or say that it ran, as a report tells them; $HOLD has the user's own.
my $HELD = qr/$B(?:paus\w+|stopp\w+|postpon\w+|delay\w*|block\w*|held|pending|wait\w*|cancel\w*|object\w*|needs?|requires?|again|afterwards|chang\w+ (?:his|her|their|its|the|my|our) minds?|t[ao]k(?:es?|en|ing)|took (?:it )?back|back out|used|pushed|merged|spent|consumed|executed|completed|finished|done|already|went out|not valid|dry[- ]runs?|simulat\w+|rehears\w+|pretend\w*|поче\w+|зачека\w+|подожд\w+|warte\w*)$E|~~/i;

# _line_of(record, act, request, cwd, is, [conditions], the sentence that asks) -> {mr => [ids it names],
# notes => [[text, 1 for a condition or order]...], seen => commit}, or undef when the record asks.
sub _line_of {
    my ($e, $do, $r, $cwd, $is, $conds, $raw, $ctx) = @_;
    return undef if !defined $e->{rest} || length $e->{rest} > 2000;
    my $to = $r->{to}[0];
    my $f = $LINE{ join "\0", $e->{pre} // '', $e->{rest}, $ctx // '' } //= _fields($e, $ctx);
    # The question the record quotes is the one found, whole or a part of it.
    return undef unless _asked_so($f->{asked}, $raw, $ctx);
    my $all = join(' · ', $f->{action}, $f->{targets}, @{ $f->{more} }) =~ s/\((?:fix(?:es)?|closes?|refs?|see) #[0-9]+\)//gir;
    my %rem = map { lc $_ => 1 } @{ $r->{rem} } ? @{ $r->{rem} } : 'origin';
    my %b = map { $_ => 1 } $to, @{ $r->{src} };
    my %i = map { $_ => 1 } @{ $r->{ids} };
    my $n = _names($all =~ s/:/ : /gr, $cwd);
    return undef if grep({ !$b{$_} } keys %{ $n->{branch} || {} }) || grep({ !$i{$_} } keys %{ $n->{mr} || {} });
    my $repo = _repo($cwd);
    return undef if grep { !$rem{$_} } keys %{ $n->{remote} || {} }, grep { $repo->{remote}{$_} } map { lc } $all =~ /([\w.-]+)/g;
    return undef if grep { !$b{$_} && !$rem{ lc $_ } && $_ ne 'HEAD' } $all =~ m{([\w./-]+):\Q$to\E\b}g;
    # A merge names what it merges.
    return undef if $do eq 'merge' && !%{ $n->{mr} || {} } && !grep { $n->{branch}{$_} } @{ $r->{src} };
    # The act: the shortest beginning of the action that parses to it.
    my $x = $f->{action};
    my $own = $x;
    $x =~ s/\A(push|merg)(?:ing|e? of)(?= )/lc $1 eq 'merg' ? 'merge' : 'push'/ie;
    $x =~ s/\A((?:git )?push|merge) only(?= )/$1/i;
    $x =~ s/\Apush (?:the|this) (?:current|checked-out) branch(?: \((?=\Q$to\E\))|, )(\Q$to\E)\)?/push $1/i;
    $x = _english($x) if $x =~ /[^\x00-\x7f]/ && $x =~ /[^\W_a-zA-Z0-9]/;
    my $rest = _act_at($x, $do, $to, $cwd, $is);
    my $names = join '|', map { quotemeta } sort { length $b <=> length $a } keys %b, (map { ("$_/$to", $_) } keys %rem), map { ("MR !$_", "PR !$_", "!$_", "#$_") } keys %i;
    my $thing = qr/(?:(?:the|local|remote|branch|repo) )*(?:$names)(?![\w\/-]|\.\w)(?: branch)?(?:$AT_STATE)?(?:$PAREN)*/i;
    if (!defined $rest) {
        # The bare verb: the targets begin with the branch, a merge's with its source or merge request.
        return undef unless $x =~ /\A(?:git )?\Q$do\E\z/i && $f->{targets} =~ /\A$thing/;
        my $first = join '|', map { quotemeta } $do eq 'push' ? ($to, map { "$_/$to" } keys %rem) : (@{ $r->{src} }, map { ("MR !$_", "PR !$_", "!$_") } keys %i);
        return undef unless $f->{targets} =~ /\A(?:(?:the|local|branch) )*(?:$first)(?![\w\/-])/;
        $rest = '';
    }
    elsif ($do eq 'push') { 1 while $rest =~ s/\A(?:$AT_STATE|$PAREN| branch\b| (?:to|on|at|\x{2192}|->) (?:the )?(?:remote |branch )*(?:$names)(?![\w\/-]|\.\w))//i }
    1 while $rest =~ s/\A(?:$AT_STATE|$PAREN| only(?! (?:as|per|under)$E| ?\()| (?:with|as|by) $GENTLE| to the remote| (?:of|in|from) (?:this|the) (?:(?:main|current|same) )?(?:repo(?:sitory)?|worktree|checkout|clone))(?= |[,;:.]|\z)//i;
    # What is tied to the act by a small word is another object, place or way.
    $rest =~ s/\A in (?:this|the) (?:[\w-]+ )?repo(?:sitory)?(?= |[,;:.]|\z)//i if $rest !~ /\A in the ([\w-]+) repo/i || (' ' . lc($1) . ' ') =~ /\A${\ $repo->{word}} \z/ || lc $1 eq lc($repo->{name} // '');
    if ($rest !~ /\A $LASTLY(?=[ ,;:.)]|\z)/) {
        return undef if $rest =~ /\A ?(?:to|of|from|into|onto|on|in|over|at|via|through|for|by|under|against|instead)\b/i;
        # So is another word right behind the branch ("push main notes"), but for one that tells of the act.
        return undef if $rest =~ /\A ([^\W_][\w-]*)/ && $1 !~ /\A(?:as|per|incl|including|containing|with|without|using|after|once|when|if|as|provided|assuming|following|now|please|right|immediately|directly|then|and|plus|only|no|not)\z/i;
        return undef if $rest =~ /\A [^,;:.(\x{2014}\x{e009}]* (?:to|onto|into) /i && $rest !~ /\A $IFS/;
    }
    if ($rest =~ /\A(?:,| and| &| \+| plus|, and)\s*([\w.\/-]+)(.*)\z/is) {
        my ($w, $after) = ($1, $2);
        return undef if $rest !~ /\A,\s/ && $w !~ /\A(?:then|report|tell|watch|pull|update|continue|check|let|go|start|show|write|note)\z/i;
        return undef if $rest =~ /\A,\s*[\w.\/-]+\s*\z/ && (_part($w, []) // 1);
    }
    my @notes;
    my @ids = @{ $f->{ids} };
    my $same = _only($do, $names);
    my $len = 0;
    my $one = sub {
        my ($c, $at, $st) = @_;
        return 0 if $c =~ $same || $c =~ /\A(?:(?:to|on) )?(?:(?:the )?remote )?(?:$names)\z/i;
        my $k = _part($c, $conds, $st ? $names : undef) // return undef;
        # A note that names the branch again, or a repository, tells of another place.
        return undef if $k == 1 && !$st && $c =~ /(?<![\w\/-])(?:$names)(?![\w\/-])|\brepo(?:sitory|s)?\b|\@/i;
        return undef if $k == 1 && $at && $c =~ ($st ? qr/\A(?:to|into|onto)\b/i : qr/\A(?:to|of|from|into|onto|on|in|over|at|via|through|for|by|and)\b/i) && $c !~ /\A$LASTLY\z/;
        return $k;
    };
    my $take = sub {
        my @p = _parts($_[0], 0, \my @sep);
        my @k = map { my $k = $one->($_) // return 0; { k => $k, n => $k ? [ $_ ] : [] } } @p;
        push @notes, @{ _whole(\@p, \@sep, \@k, $conds, undef, \@ids, \$len) // return 0 };
        return 1;
    };
    # Text of another script is put in English to be read, so its note is the action as it stands.
    if ($x ne $own && $rest =~ /\w/) { return undef if $own =~ /$HOLD|$HELD|$WIDER|$B$CONN/i || !$take->($rest); @notes = ([ $own, 0 ]) }
    else { $take->(_plain($rest, $conds, $names, 1)) or return undef }
    my $from = join '|', map { quotemeta } keys %rem;
    # The targets: known things at a state, joined by small words; a part that names or holds another asks.
    # "main tip 75e24df at conversation start, before the build.log line": when the commit was read, told by the
    # question's own condition, which is printed.
    my $tgt = $f->{targets} =~ s{(\([^()]*$SHAS (?:$SINCE)), before ([^(),;]+)\)}{ (_part("after $2", $conds) // 1) == 0 ? "$1)" : "$1, before $2)" }ger;
    # What stands behind the state of a branch, or in its brackets, tells where the commit comes from: it is read as text of
    # a state (_part), known, printed or asked about.
    my $bare = qr/(?:(?:the|local|remote|branch|repo) )*(?:$names)(?![\w\/-]|\.\w)(?: branch)?/i;
    my $st = 0;
    my @p = _parts(_plain($tgt, $conds, $names), 1, \my @sep);
    my @k;
    for (@p) {
        my $t = $_;
        my $was = $st;
        push @k, { k => 0, n => [] };
        $st ||= $t =~ /\@|$SHAS|\b(?:tip|head|commit)\b/i;
        # "main @ 6e3a688, to origin/main", "feat/x, into main".
        $t =~ s{\A(?:to|into)(?= $thing(?:\z| ))}{} && $t =~ s/\A //;
        next if $t =~ /\A$thing(?:(?: ?(?:\x{2192}|->|\/|&) ?| (?:to|into|and|on|at|in) | )$thing)*\z/;
        # "origin @ main", and "local main at repo HEAD a0700cb Add second note", whose commit subject is a note.
        next if $t =~ /\A(?:remote )?(?:$from) \@ (?:branch )?\Q$to\E\z/i;
        if ($t =~ s/\A$bare(?:(?: ?(?:\x{2192}|->|\/|&) ?| (?:to|into|and|on) | )$bare)*(?: ?\@ ?| (?=(?:at|as|from|is|was|still|now)\b|$SHAS))(?!repo HEAD)//i && $t !~ /\A(?:is |was )?at (?:the )?(?:repo(?:sitory)? )?(?:HEAD|tip)(?: $SHAS)? /) {
            return undef if $t =~ /\A(?:as|from) (?:an? |the (?:other|fork))/i;
            $st = 1;
            # "origin @ dev": a single word is a name.
            return undef if $t =~ /\A[\w.\/-]+\z/ && (_part($t, [], $names) // 1)
                || $t =~ /\A(?!(?:tip|head|commit|now|still|seen|currently|(?:$names))(?![\w\/-]))[\w.\/-]+ $SHAS/i && $t !~ /\A$SHAS/;
        }
        elsif ($t =~ s/\A(?:$thing )?(?:is |was )?at (?:the )?(?:repo(?:sitory)? )?(?:HEAD|tip)(?: $SHAS)?(?= |\z)//) { next if $t !~ /\w/ }
        elsif ($t =~ s/\A$thing(?= )//) { return undef if $t =~ /\A (?:to|of|from|into|onto|on|in|over|at|via|through|for|by|and)\b/i }
        elsif (!$was && ($t =~ /\@|\x{2192}|->|\A[\w.\/:-]+\z/ || $t =~ /\b(?:$names)\b/)) { return undef }
        for my $c (_parts($t)) {
            my $k = $one->($c, 1, $st) // return undef;
            $k[-1]{k} = $k if $k > $k[-1]{k};
            push @{ $k[-1]{n} }, $c if $k;
        }
    }
    push @notes, @{ _whole(\@p, \@sep, \@k, $conds, $names, \@ids, \$len) // return undef };
    $take->(_plain($_, $conds, $names)) or return undef for @{ $f->{more} };
    return undef if $len > 200;
    push @notes, map { [ $_, 0 ] } @ids if @notes;
    my ($seen) = "$f->{action} · $f->{targets}" =~ /(?<![\w\/.-])\Q$to\E(?: branch)?(?: (?:to|into|\x{2192}|->) (?:$names))?(?: \@ ?| \(| at (?:the )?(?:repo(?:sitory)? )?(?=HEAD |tip ))(?:(?:the|its|local|current|branch|commit|tip|head|is|was|\Q$to\E) )*([0-9a-f]{7,40})\b/i;
    return { mr => [ sort { $a <=> $b } keys %{ $n->{mr} || {} } ], notes => \@notes, seen => $seen };
}

# _fields(record) -> its line in parts: {asked => [questions it quotes], action, targets, more => [every
# other text: before the id, behind the state, any other field]}.
sub _fields {
    my ($e, $ctx) = @_;
    my $t = $e->{rest} =~ s/\s+/ /gr;
    my @asked;
    my $said = ' ' . _same_words($ctx);
    # The user's yes in a report is no question and no text answered.
    $t =~ s/\b(answered )["\x{201c}](yes)["\x{201d}]/$1$2/gi;
    my $intro = qr/(?:\b(?:in|the|my|your|U-[0-9]+['\x{2019}]s|as|an?|to|this|text|question|answer(?:ing|ed|s)?|repl(?:y|ied|ying)|response|asked|quoting|for)\b[ :]*)+/i;
    $t =~ s/ ?(?:\(|\x{2014} ?|, ?)? ?(?:$intro)?"([^\n]*?\?)"(?=[ )\x{b7}\x{2014},.;:]|\z)\)?/ my ($all, $q) = ($&, $1); $q !~ m{"} || index($said, ' ' . _same_words($q)) >= 0 ? (push(@asked, $q), ' ')[1] : $all /ge;
    # A question ends at its own closing quote mark: one with quote marks inside must stand in the text answered.
    $t =~ s/ ?(?:\(|\x{2014} ?|, ?)? ?(?:$intro)?"([^"\n]*\?)"(?=[ )\x{b7}\x{2014},.;:]|\z)\)?/push @asked, $1; ' '/ge;
    # Other quoted words are the text answered, or a part to be read.
    $t =~ s/ ?(?:\(|\x{2014} ?|, ?)? ?($intro)"([^"]*)"\)?/ my ($all, $i, $q) = ($&, $1, $2); $i =~ m{answer|question|asked}i || index($said, ' ' . _same_words($q)) >= 0 ? (push(@asked, $q), ' ')[1] : $all /ge;
    $t =~ s/[`*]//g;
    $t =~ s/ [-\x{2013}\x{2014}] / \x{2014} /g;
    my @more = ($e->{pre} // '') =~ /\w|~~/ ? $e->{pre} =~ s/[\s:]+\z//r : ();
    my ($act, $tgt) = ('', '');
    # An action behind its own word; what stands before the word is another text.
    if ($t =~ s/\A(.*?)\baction:? //i) { my $b = $1; push @more, $b if $b =~ /\w/ }
    $t =~ s/\A[\s\x{2014},:;.\x{b7}]+//;
    my @f = split / ?\x{b7} ?/, $t;
    $act = shift @f // '';
    for my $p (@f) {
        if ($p =~ s/\Atargets?:? //i) { if ($tgt eq '') { $tgt = $p } else { push @more, $p } }
        elsif ($p =~ /\A(?:once|standing)\z/) { }
        # The limit of a standing approval, and what stands behind the time it was given.
        elsif ($p =~ /\Astanding ?\((.*)\)\z/) { push @more, $1 }
        elsif ($p =~ /\Agiven [0-9a-f]{8}(?: [0-9]{4}-[0-9]{2}-[0-9]{2}(?:[ T][0-9:]+\S*)?)?(.*)\z/) { push @more, $1 }
        else { push @more, $p }
    }
    # The state may close any part.
    my @ids;
    for ($act, $tgt, @more) {
        s/(?:\A|[ ,\x{2014}]+)(?:once[ ,\x{2014}]+)?not yet used\b(?: ($IDTAG)(?=$STOP))?/push @ids, $1 if $1; " \x{2014} "/e;
        s/(?:\A|[ ,\x{2014}]+)used(?: [0-9]{4}-[0-9]{2}-[0-9]{2}.*)?\z// if $e->{used};
        s/(?<!~)[\s\x{2014},:;.]+\z//;
        s/\A[\s\x{2014},:;.]+//;
    }
    # "once - CI is green", "once CI is green - docs commit": one text.
    s/((?<![\w-])(?:$JOIN|$IFS[^;()\x{2014}]*)) \x{2014} (?=\w)/$1 \x{e009} / for $act, $tgt;
    if ($act =~ s/ \x{2014} (.*)\z//) { push @more, $1 }
    if ($tgt =~ s/ \x{2014} (.*)\z//) { push @more, $1 }
    return { asked => \@asked, action => $act, targets => $tgt, more => [ grep { /\w|~~/ } @more ], ids => \@ids };
}

# _same_words(text) -> its words in lower case, to compare two questions.
# "May you push" and "Shall I push" are one question.
sub _same_words {
    return join ' ', map { /\A(?:i|you|we)\z/ ? 'i' : /\A(?:may|shall|should|can|could)\z/ ? 'shall' : $_ } map { lc } (transcript::_chars($_[0] // '') =~ s/['\x{2019}]//gr) =~ /(\w+)/g;
}

# _asked_so([questions a record quotes], the sentence that asks, the text answered) -> 1 when each is that sentence, a
# part of it, or that sentence with what stands around it there.
sub _asked_so {
    my ($asked, $raw, $ctx) = @_;
    return 1 unless @$asked;
    my ($q, $all) = map { ' ' . _same_words($_) } $raw, $ctx;
    return 0 if $q eq ' ';
    for my $x (map { ' ' . _same_words($_) } @$asked) {
        next if $x eq ' ' || index($q, $x) >= 0;
        return 0 unless index($x, $q) >= 0 && index($all, $x) >= 0;
    }
    return 1;
}

# _act_at(text, act, branch, cwd, is) -> what follows the shortest beginning of the text that is that act to
# that branch, else undef.
sub _act_at {
    my ($x, $do, $to, $cwd, $is) = @_;
    return undef unless $x =~ /\A(?:git |squash[- ])?\Q$do\E\b/i;
    $x = _untitled({ action => $x }, $cwd)->{action};
    my $W = _repo($cwd)->{word};
    my $tries = 0;
    while ($x =~ /(?<=[\w!])(?=[ ,;:.)]|\z)/g) {
        last if ++$tries > 24;
        my $p = _act(_plain_words(substr $x, 0, pos $x), $cwd, $is, {}, $W) or next;
        next if grep({ $_ ne $do } keys %{ $p->{acts} }) || "@{ $p->{to} }" ne $to;
        return substr $x, pos $x;
    }
    return undef;
}

# _parts(text [, targets]) -> its parts, split at commas, semicolons, dashes, full stops and around parentheses. A
# parenthesis of a target's state stays with it.
sub _parts {
    my ($t, $tgt, $sep) = @_;
    my @p;
    my $hide = sub { push @p, $_[0]; "\x{1}" . $#p . "\x{2}" };
    $t =~ s/($ELSE)(?=\s*(?:[,;.)]|\z))/$hide->($1)/ge;
    $t =~ s/($PAREN)/$hide->($1)/ge if $tgt;
    my ($gap, @o, @s) = ('');
    my @x = split /(\s*[;()\x{e008}]\s*|,\s+|\s+[\x{2014}\x{e009}]\s+|\.\s+|:\s+)/, $t;
    while (my ($c, $by) = splice @x, 0, 2) {
        $c =~ s/\x{1}([0-9]+)\x{2}/$p[$1]/g;
        my ($l, $w, $r) = $c =~ /\A([\s.,:\x{2014}]*)(.*?)([\s.,:]*)\z/s;
        if ($w =~ /\w|~~/) { push @o, $w; push @s, $gap . $l; $gap = $r }
        else { $gap .= $c }
        $gap .= $by // '';
    }
    @$sep = (@s, $gap) if $sep;
    return @o;
}

# _plain(text of a whole field, conditions, names of the act, 1 for the text right behind the act) -> the text with its reports
# and pointers set apart, for _part. A pointer that says nothing is printed when other words are. An id in
# brackets is one behind the act, its target or a step; behind a condition it is a part of that and printed with it; behind any
# other word ("once (U-2)", "replaced (U-7)") or none it asks.
sub _plain {
    my ($t, $conds, $names, $act) = @_;
    $t =~ s{$REPORT}{ my ($sp, $x) = ($1, $2); $x =~ tr/,().:/\x{e001}-\x{e005}/; "$sp\x{e000}$x" }ge;
    $t =~ s{$POINTER}{
        my ($m, $and, $pre) = ($&, $1, substr($t, 0, $-[0]));
        my $c = $pre =~ s/.*(?:[;,()]|\.\s|:\s)//sr =~ s/\A\s+|\s+\z//gr;
        my $k = $m =~ /\A\(/ && $c =~ /\w/ ? _part($c, $conds, $names) // 3 : 3;
        if ($m !~ /\A\(/ ? !($and && $pre =~ m{$IFS|\b[UA]-[0-9]})
            : $c !~ /\w/ ? $act && $pre !~ /\S/
            : $c =~ /\A(?:(?:to|on|the|remote|branch) )*(?:$names)\z/i || !$k && $c =~ /$SHAS|\A$AS_STEP\z/ && $c !~ /$B(?:at|is|was|on|of|as|the|its)\z/i) {
            $m =~ s/\A(\s*)(.*)\z/"$1\x{e008}\x{e006}" . ($2 =~ tr!,().:!\x{e001}-\x{e005}!r) . "\x{e008}"/er;
        }
        elsif ($k == 2) { $m =~ tr/()/\x{e002}\x{e003}/r }
        else { $m }
    }ge;
    return $t;
}

# _shown(part of a text of _plain) -> its words as they stand in the record.
sub _shown { return $_[0] =~ tr/\x{e001}-\x{e005}\x{e009}/,().:\x{2014}/r =~ tr/\x{e000}\x{e006}\x{e008}//dr }

# _whole([parts], [what stands between them], [{k => _part's answer, n => [its notes]}...], conditions, names of the act behind a
# commit, [pointers], \length) -> [[text, 1 for a condition]...], undef when it asks. A condition is one text, from its connector
# ("once: CI is green", "once (CI is green)") to the end of the sentence, the bracket or the field, and what holds the approval is
# looked for in all of it.
sub _whole {
    my ($p, $sep, $res, $conds, $st, $ids, $len) = @_;
    my @out;
    for (my $i = 0; $i < @$p; $i++) {
        $$len += length _shown($_) for @{ $res->[$i]{n} };
    }
    for (my $i = 0; $i < @$p; $i++) {
        my ($c, $k) = ($p->[$i], $res->[$i]);
        # "once (this session)": how often, not when.
        my $cut = $c =~ /\A$JOIN\z/ && $i < $#$p && $res->[ $i + 1 ]{k} && $p->[ $i + 1 ] !~ /\A\x{e000}/ && $sep->[ $i + 1 ] !~ /\.\s|\)/
            && !($c =~ /once\z/i && $p->[ $i + 1 ] =~ /\A(?:(?:in|for) )?this [\w-]+\z/i);
        my ($j, $open, $t) = ($i, 0, $k->{k} == 2 && @{ $k->{n} } == 1 ? $k->{n}[0] : $c);
        if ($cut || $k->{k} == 2) {
            PART: while ($j < $#$p) {
                my ($s, $o) = ($sep->[ $j + 1 ], $open);
                last if $s =~ /\.\s/;
                for ($s =~ /[()]/g) { $o += $_ eq '(' ? 1 : -1; last PART if $o < 0 }
                $open = $o;
                $t .= $s . $p->[ ++$j ];
            }
            $t .= $1 if $open && $sep->[ $j + 1 ] =~ /\A((?:[^)]*\)){$open})/;
        }
        if ($cut) {
            my $q = _part("$c $p->[ $i + 1 ]", $conds, $st) // return undef;
            # The question's own condition is printed as the question has it.
            if (!$q && $j == $i + 1) { $i = $j; next }
        }
        if ($j == $i) {
            push @out, map { [ _shown($_), $k->{k} - 1 ] } @{ $k->{n} };
            if (!$k->{k} && $c =~ /\b[UA]-[0-9]/) { push @$ids, _shown($c); $$len += length $c }
            next;
        }
        my $all = join ' ', map { $p->[$_] } grep { $res->[$_]{k} && $p->[$_] !~ /\A\x{e000}/ } $i .. $j;
        return undef if $all =~ s/$ELSE//gr =~ /$STOPS|$NEEDS/;
        push @out, [ _shown($t), 1 ];
        $i = $j;
    }
    return \@out;
}

# _part(text, [conditions], names of the act when the text stands behind a commit) -> 0 when it is known and harmless or
# the question's own condition, 1 for a note, 2 for a condition or an order that the summary adds, undef when it asks.
sub _part {
    my ($t, $conds, $st) = @_;
    return 1 if $t =~ /\A\x{e000}/;
    return 0 if $t =~ /\A\x{e006}/;
    $t =~ s/\s*\x{e002}[^\x{e003}]*\x{e003}+\z//;
    return 1 if $t =~ /\A(?:(?:not |un)verified|$BARRED|$LASTLY)\z/i;
    return 0 if $t =~ /\A(?:$ITEM|$AS_STEP|$NARROW|once(?: only)?|only once|now|please|not (?:before|earlier|sooner))\z/i;
    if ($t =~ /\A(.+?)$ELSE\z/) {
        my $c = $1;
        my $k = _part($c, $conds, $st);
        return defined $k && ($k == 2 || !$k && $c =~ $IFS) ? 2 : undef;
    }
    return undef if $t =~ s/$REFERS//gr =~ /\b[UA]-[0-9]/ || $t =~ /\A(?:(?:(?:the|this) )?(?:approval|yes|it) (?:has |is |was )?)?ended$E/i;
    # Another repository.
    return undef if $t =~ /\b(?!(?:the|this|local|current|same|whole|in|at|of|main)\b)[\w-]+ repo(?:sitory|s)?\b/i;
    # "docs only": what the page or commit is about.
    return 1 if $t =~ /\A([\w-]+) only\z/i && $1 !~ /$WIDER|$HOLD|$HELD/;
    my $w = sub { my %w; $w{ transcript::stem($_) } = 1 for grep { !/\A(?:after|once|when|whenever|if|as|soon|the|a|an|its|it|is|are|has|have|been|and|only|in|on|of|to|that|this)\z/i } $_[0] =~ /([\w.]*\w)/g; \%w };
    # The question's own condition, told as one: "finished" alone reports a state.
    for my $c ($t =~ /\A(?:(?:only|and) )?$CONN/i ? @$conds : ()) {
        my ($h, $have) = ($w->($t), $w->($c));
        return 0 if %$h && !grep { !$have->{$_} } keys %$h;
    }
    return undef if $t =~ $OWED;
    # "as step 3 of the plan when CI is green": the rest speaks for itself.
    if ($t =~ s/\A$AS_STEP(?= )//i) { return _part($t =~ s/\A //r, $conds, $st) }
    # "tip when the session began" tells of a time that is over.
    if ($t =~ /\A(.*?)$IFS/ && !(defined $st && $t !~ $NEEDS && $t =~ /$B(?:when)$E.*$B(?:was|were|began|ran|\w+ed)$E/i && $t !~ /$B(?:is|are|has|have)$E/i)) {
        my $x = $1;
        return undef if $t =~ /$WIDER|$STOPS|$NEEDS|$B(?:then|and|also|plus|or)$E.*$B(?:push|merg|commit)\w*$E/i;
        return undef if $x =~ /$B(?:not|never|\w+n['\x{2019}]t)$E/i;
        $x =~ s/$B(?:use|valid|only|just|first|to be|be|is|pushed|merged)$E//gi;
        return $x =~ /$HOLD|$HELD|\b[UA]-[0-9]/ ? undef : 2;
    }
    return 2 if $t =~ /\A$ORDER\z/ && $t =~ /step [0-9]|U-[0-9]/i && $t !~ /$WIDER|$HOLD|$HELD|$STOPS|$NEEDS/i;
    if (defined $st) {
        my $x = $t =~ s/(?<![\w\/-])(?:$st)(?![\w\/-])|$SINCE|$SHAS|$B(?:local|remote|tip|head|commits?|state|current|branch|at|the|its|is|was|on|of|as)$E|=//gir;
        return undef if $t =~ /$STOPS|$B(?:re-?)?ask (?:again|first|before)$E/i || ($t =~ s/$B(?:without|no|not) (?:any |local |new |other |uncommitted |further )*(?:changes?|commits?|edits?)$E|$B(?:ignored by)$E//gir) =~ $WIDER;
        return 0 if $x !~ /\w/;
        # It ran already, another act goes with it, or the commit is that of another branch.
        return undef if $t =~ /(?<!not )(?<!not yet )(?<!be )$B(?:pushed|merged|executed)$E|$B(?:then|and|also|plus)$E.*$B(?:push|merg|ship|publish|tag)\w*$E/i;
        return undef if $t =~ /$B(?:local|remote|branch) (?!(?:tip|head|commits?|copy|state|branch|clone|checkout|ref|is|was|at|(?:$st))(?![\w\/-]))([\w.\/-]+) (?:tip |head |at |\@ ?)*$SHAS/i;
        return 1;
    }
    return undef if $t =~ /$WIDER|$HOLD|$HELD|$B$CONN|$B(?:push|merg|ship|publish|tag)\w*$E|$B(?:all|every|any) (?:the |other )?(?:branch|remote|repo)\w*$E|$B(?:void\w*|lapsed|froz\w+|forbid\w*|forbad\w*|prohibit\w*|banned|disallow\w*|overrul\w*|overrid\w*)$E/i;
    return 1;
}

# _only(act, names) -> what matches a whole clause that limits the approval to its own act ("Covers only pushing
# main"); `names`: the branches, remotes and merge requests of the act, as alternatives.
sub _only {
    my ($do, $names) = @_;
    my $doing = $do eq 'push' ? qr/pushing|(?:the |this |a |one )?(?:plain |normal |ordinary )?push(?: of)?/i : qr/merging|(?:the |this |a |one )?merge(?: of)?/i;
    my $thing = qr/(?:(?:the|local|remote|branch) )*(?:$names)(?![\w\/-]|\.\w)(?: branch)?/i;
    return qr/\A(?:(?:it|this|that|(?:the|this) approval) )?(?:(?:only |just )?(?:covers?|covering|allows?|includes?|is for|for)(?: only| just)?|only|just) $doing(?: $thing)?(?: (?:to|into) $thing)?(?: only| alone)?\z/i;
}

# _outside(record, conditions, reading of _ordinary, cwd) -> the notes of the text beside a plain record's own fields (before its id, behind
# its state), as _line_of has them; undef when that text asks.
sub _outside {
    my ($e, $conds, $o, $cwd, $raw, $ctx) = @_;
    $cwd //= skills::util::cwd();
    return undef if length($e->{rest} // '') > 2000;
    my @b = (@{ $o->{to} }, @{ $o->{src} });
    my $same = _only($o->{acts}{merge} ? 'merge' : 'push', join '|', map { quotemeta } sort { length $b <=> length $a } @b, $o->{remote}, (map { "$o->{remote}/$_" } @b), map { ("MR !$_", "PR !$_", "!$_", "#$_") } @{ $o->{ids} });
    my $f = _fields($e, $ctx);
    return undef unless _asked_so($f->{asked}, $raw, $ctx);
    my @m = grep { ($e->{action} // '') !~ /\Q$_\E/ && ($e->{targets_text} // '') !~ /\Q$_\E/ } @{ $f->{more} };
    # Beside its fields too the record names no other remote, branch or merge request.
    my $all = join(' \x{b7} ', @m) =~ s/\((?:fix(?:es)?|closes?|refs?|see) #[0-9]+\)//gir;
    my $n = _names($all, $cwd);
    my %b = map { $_ => 1 } @b;
    my %i = map { $_ => 1 } @{ $o->{ids} };
    return undef if grep({ !$b{$_} } keys %{ $n->{branch} || {} }) || grep({ !$i{$_} } keys %{ $n->{mr} || {} });
    return undef if grep { $_ ne $o->{remote} } keys %{ _remotes({ action => '', targets_text => $all }, _repo($cwd), $cwd) };
    my @notes;
    my @ids = @{ $f->{ids} };
    my $names = join '|', map { quotemeta } sort { length $b <=> length $a } @b, $o->{remote};
    my $len = 0;
    for my $m (@m) {
        my @p = _parts(_plain($m, $conds, $names), 0, \my @sep);
        my @k = map { my $k = $_ =~ $same ? 0 : _part($_, $conds) // return undef; { k => $k, n => $k ? [ $_ ] : [] } } @p;
        push @notes, @{ _whole(\@p, \@sep, \@k, $conds, undef, \@ids, \$len) // return undef };
    }
    push @notes, map { [ $_, 0 ] } @ids if @notes;
    return $len > 200 ? undef : \@notes;
}

# A deploy, production or a way around a rule, told in a question or an answer.
my $RISKY = qr/$B(?:deploy\w*|production|prod|bypass\w*|overrid\w+|roll(?:s|ing)?[- ]?out\w*|деплой\w*|прод(?:акшн\w*|у|і|е)?)$E|--no-verify|$B(?:drop|overwrit|rewrit|delet|remov)\w* .*\b(?:commits?|history|remote)\b/i;
# _risky(text answered, the user's words, cwd) -> undef when the push or merge itself does such a thing, so that it asks:
# told by the user, by the sentence that asks, or by one that names a push, a merge or a branch or has it, this or that
# as its subject. Else [sentences beside the question that tell of one]: the block prints them. A clause that
# refuses it ("nothing goes to production") tells of none.
sub _risky {
    my ($text, $words, $cwd) = @_;
    my $tells = sub {
        my $x = _english($_[0]) =~ s/$B$NOACT//gr;
        for my $c (split /[,;:()]| (?:and|but|so|then|und|і|та|и) | [\x{2013}\x{2014}-] /, $x) {
            next unless $c =~ $RISKY;
            return 1 unless substr($c, 0, $-[0]) =~ /$B(?:no|not|nothing|never|nobody|none|without|kein\w*|nicht|ohne|не|нічого|ничего|без)$E(?! (?:only|just)\b)|n't\b/i;
        }
        return 0;
    };
    return undef if $tells->($words // '');
    my @s = map { $_->[1] } _sentences(_unquoted($text // ''));
    my ($at) = grep { $s[$_] =~ /[?\x{ff1f}]/ } reverse 0 .. $#s;
    my @also;
    for my $i (0 .. $#s) {
        next if length $s[$i] > $LONG || !$tells->($s[$i]);
        my $x = _english($s[$i]);
        # "OK?" asks for the sentence before it.
        return undef if defined $at && ($i == $at || $i == $at - 1 && _english($s[$at]) =~ s/[.!?\x{ff1f}\s]+\z//r =~ $TAGQ);
        return undef if $x =~ /$B(?:push|merg)\w*$E|\A(?:(?:and|but|so|then|note|also)[,:]? )*(?:it|this|that)$E/i || grep { !/\Aprod/i } keys %{ _names($x, $cwd)->{branch} || {} };
        push @also, $s[$i] =~ s/\s+/ /gr if defined $at && $i >= $at - 3;
    }
    return length(join '', @also) > 200 ? undef : \@also;
}

# _unquoted(text) -> the text without what it only quotes: lines behind ">", a code fence, and a question told of
# somebody ("Marta asked: "Shall I push?"").
sub _unquoted {
    my ($text) = @_;
    my @l = split /\n/, transcript::_chars($text);
    my ($fence) = transcript::fences(\@l);
    my $t = join "\n", map { $l[$_] } grep { !$fence->{$_} && $l[$_] !~ /\A\s*>/ } 0 .. $#l;
    $t =~ s/(\b(?:ask(?:s|ed)?|says?|said|wr[io]tes?|told|reads?|prompt|question)\b[^\n"\x{201c}\x{ab}]{0,60})["\x{201c}\x{ab}][^"\x{201d}\x{bb}\n]*[?\x{ff1f}]["\x{201d}\x{bb}]/$1/gi;
    $t =~ s/(?<![\w'])((?!i\b|we\b)[\w-]+ (?:asks|asked|says|said|wrote|writes)[^\n.?!:"]{0,40}:)[^\n.?!]*[?\x{ff1f}]/$1/gi;
    return $t;
}

# _settle(entry, ask, log, [every record], cwd) -> the entry to print, or undef when the approval asks; the
# reason, when one of these rules is it, in `asks`. Read are at most $LOOK answers that hold the
# record's words, the newest first; the first that grants the act is the yes. It must be unused: no
# other record of that act is marked used since. And it must be the user's last word on the act (_stands).
sub _settle {
    my ($e, $log, $es, $cwd, $spent) = @_;
    my $c = $e->{heard} ? undef : classes($e, $cwd);
    my $try = sub {
        my @a = @_;
        my @s = _around(@a[0, 3, 4]) or return undef;
        my ($asked) = _item_of(@a[1, 2], \@s);
        my $also = _risky($asked, join("\n", map { $_->[1] } @s), $cwd) or return undef;
        my $h = $e->{heard} ? _heard_act($e, $cwd, @a) : _grants($e, $c->{ord}, $cwd, @a) ? { %$e, conds => $e->{open} } : _conditional($e, $cwd, @a);
        return $h ? { %$h, also => $also } : undef;
    };
    my ($h, $n, @a);
    for my $hit (@{ $e->{hits} || [] }) {
        ($n, @a) = @$hit;
        $h = $try->(@a) and last;
    }
    return undef unless $h;
    if (!$h->{record}) {
        my ($text, $how) = _item_of(@a[1, 2], [ _around(@a[0, 3, 4]) ]);
        my $m = _outside($e, $h->{conds}, $c->{ord}, $cwd, (_asking($text, $how))[2], $text) or return undef;
        $h = { %$h, _split_notes($m) };
    }
    my $o = $h->{record} ? _ordinary($h, $cwd // skills::util::cwd(), sub { 0 }) : $c->{ord};
    my ($do) = grep { $o->{acts}{$_} } qw(merge push);
    my %act = (do => $do, to => { map { $_ => 1 } @{ $o->{to} } }, ids => { map { $_ => 1 } @{ $o->{ids} } }, src => { map { $_ => 1 } @{ $o->{src} } });
    my ($yes) = grep { $_->{n} == $n } @$log;
    if (!$e->{standing} && !$e->{used}) {
        for my $u ((grep { $_->{used} && $_ != $e && $_->{id} ne $e->{id} } @$es), grep { $_->{id} ne $e->{id} } @{ $spent || [] }) {
            next unless !$u->{line} && _tells($u, \%act, $cwd) || _spends($u->{rest} // '', \%act, $cwd);
            my $at = _used_at($u);
            if (!defined $at || !$yes || !defined $yes->{ts} || $yes->{ts} < $at + 60) { $e->{asks} = "$u->{id} of the same act is used"; return undef }
        }
    }
    my $last = _stands(\%act, $n, $log, $try, $cwd);
    if (!$last) { $e->{asks} = 'the user wrote or answered something newer about it'; return undef }
    return { %{ $last->{entry} // $h }, notes => $h->{notes}, adds => $h->{adds}, later => $last->{later} };
}

# _used_at(record) -> the time of its used mark, or undef.
sub _used_at {
    my ($e) = @_;
    my ($y, $m, $d, $h, $i) = ($e->{rest} // '') =~ /\b(?:used|done|pushed|merged) ([0-9]{4})-([0-9]{2})-([0-9]{2})[ T]([0-9]{2}):([0-9]{2})/ or return undef;
    return util::parse_iso("$y-$m-${d}T$h:$i:00");
}

# _spends(text, act, cwd) -> 1 when a used record of another form names the act's verb, or a word for sending, and its
# branch or one of its merge requests.
sub _spends {
    my ($t, $act, $cwd) = @_;
    return 0 unless $t =~ ($act->{do} eq 'push' ? qr/$B(?:push|updat|send|sent|publish|upload|sync)\w*/i : qr/$B(?:merg|land)\w*/i);
    return 0 if $act->{do} eq 'push' && $t =~ /$B(?:merg|rebas)\w*/i && $t !~ /$B(?:push)\w*/i;
    my $n = _names($t, $cwd);
    return grep({ $act->{ids}{$_} } keys %{ $n->{mr} || {} }) || !%{ $act->{ids} } && grep({ $act->{to}{$_} } keys %{ $n->{branch} || {} }) ? 1 : 0;
}

# _tells(record, act, cwd) -> 1 when the record's action tells of that act: its verb, and its branch or one of its merge requests,
# or neither of any kind.
sub _tells {
    my ($e, $act, $cwd) = @_;
    my $f = _fields($e);
    my $a = _english($f->{action});
    return 0 unless $a =~ ($act->{do} eq 'push' ? qr/\bpush/i : qr/\bmerg/i);
    my $n = _names("$a · $f->{targets}", $cwd);
    return 1 if %{ $act->{ids} } && grep { $act->{ids}{$_} } keys %{ $n->{mr} || {} };
    return 0 if %{ $act->{ids} } && $n->{mr};
    return 1 if grep { $act->{to}{$_} } keys %{ $n->{branch} || {} };
    return $n->{branch} || $n->{mr} ? 0 : 1;
}

# _stands(act, number of the yes, log, try, cwd) -> undef when the approval no longer stands, else {entry => that of a
# later answer or request that approves the act again, with its conditions; later => [sentences the user wrote later
# about it]}. It ends with a "wait" as a whole; with a refusal as a whole in the first message behind the yes, unless
# that answers a question about something else; with any answer but a clean yes to a later question about the act, or to
# one with no object of its own ("Shall I go on?"); with a yes to one that leaves the act or the branch alone; and with a
# later sentence that names the act, the branch or the approval and holds a word of $HOLD or $HELD or a condition. Any
# other such sentence is printed, two at the most. So are the first and the
# newest sentence that holds back or tells another way without naming the act, also in an answer to another question ("keep it local", "push it as a draft
# PR"): it never makes the approval ask. A first message that begins with a plain "no," asks.
my $HALT = qr/\A(?:(?:please|ok|okay|no|oh|hey|hm+|uh|well|actually|sorry|just|wait|stop|hold on|стоп|зачекай|подожди)[,.! ]+)*(?:wait|stop|hold(?: on| off| it)?|not yet|cancel(?: it| that)?|abort|pause|стоп|зачекай\w*|почекай\w*|чекай\w*|подожди\w*|погоди\w*|стой|стій|warte\w*|halt|stopp)(?:[, ]+(?:please|a (?:minute|moment|second|bit)|there|now|it|that|all|everything|with (?:it|that|this|everything)|bitte|будь ласка|пожалуйста))*[.!\x{2026}\s]*\z/i;
# What a refusal may hold beside its own word, and what a question without an object of its own may.
my $FILL = qr/(?:do|it|that|this|them|please|now|a|sec|second|moment|minute|min|bit|for|so|just|everything|thanks|mind|your|horses|on|off|with|ok|okay|oh|sorry|hey|hm+|be|like|yet|още|ще|еще|ещё|треба|надо|нужно|потрібно|зараз|сейчас|это|це|es|das|bitte|jetzt|danke)/i;
my $GENERAL = qr/(?:do|go ahead|go on|proceed|continue|push|merge|send|put|run|start|publish|ship|release|upload|deliver)/i;
my $LEADS = qr/(?:is (?:it|that|this)(?= .*$B$GENERAL$E)|and|so|now|then|ok|okay|please|shall|should|may|can|could|do(?= (?:i|we|you)$E)|does|will|would|want|like|i|we|you|me|us|to|is|still|fine|just|also|really|alright|right|soll|ich|wir|мені|мне|чи)/i;
my $LEAVE = qr/$B(?:keep\w*|leav\w+|left|local(?:ly)?|stay\w*|alone|yourself|cancel\w*|instead|untouched)$E/i;
my $READ_MAX = 2 * 1024 * 1024;
sub _refusal {
    my $x = _english($_[0]) =~ s/$CALM|$NOASK/ x /gr;
    $x =~ s/[^\w\s']+/ /g;
    return 0 unless $x =~ s/$HOLD/ /g;
    $x =~ s/$B(?:$FILL)$E/ /g;
    return $x !~ /\w/ ? 1 : 0;
}

sub _stands {
    my ($act, $n, $log, $try, $cwd) = @_;
    # The log keeps the last answers only.
    return undef if @$log && $log->[0]{n} > $n + 1;
    my @rows = grep { $_->{n} > $n } @$log;
    my $size = 0;
    for (@rows) { $size += length($_->{text}) + length $_->{ctx}; return undef if $size > $READ_MAX }
    my $verb = $act->{do} eq 'push' ? qr/$B(?:push\w*|пуш\w*|запуш\w*)$E/i : qr/$B(?:merg\w*|мерд?ж\w*|змерд?ж\w*)$E/i;
    my $send = qr/$B(?:send|put|move|bring|upload|sync|land|ship|publish|update|get)$E/i;
    my $to = join '|', map { quotemeta } keys %{ $act->{to} };
    # "the main point" is no branch.
    my $branch = sub { $_[0] =~ s/\b(?:the|an?|our|your|my|this|these|those|its|one|two|three) main (?!(?:branch|is|was|now|and|or|to)\b)(?=[a-z])//gir =~ /(?<![\w\/-])(?:$to)(?![\w\/-]|\.\w)/ };
    my $ours = sub {
        my $m = _names($_[0], $cwd);
        return 0 if $m->{branch} && !grep { $act->{to}{$_} } keys %{ $m->{branch} };
        return 0 if $m->{mr} && %{ $act->{ids} } && !grep { $act->{ids}{$_} } keys %{ $m->{mr} };
        return 1;
    };
    my $clean = sub {
        my $w = _read([ map { _english($_->[1]) } _sentences($_[0]) ], { acts => {}, to => [], src => [], ids => [], tag => {} }, $cwd, sub { 0 }, 0, 0);
        return $w && $w->{yes} && !@{ $w->{cond} } && !@{ $w->{req} };
    };
    my ($entry, @later, @soft);
    my $first = 1;
    my $soft = sub { my $x = $_[0] =~ s/\s+/ /gr; $x = substr($x, 0, 99) . "\x{2026}" if length $x > 100; pop @soft if @soft > 1; push @soft, $x };
    for my $r (@rows) {
        return undef if $r->{text} =~ $HALT;
        my @s = map { $_->[1] } _sentences(_unquoted($r->{ctx}));
        # "OK?" asks for the sentence before it. A dialog's question may lack its mark.
        my %ask = map { my $i = $_; map { $_ => 1 } $i, ($i && _english($s[$i]) =~ s/[.!?\x{ff1f}\s]+\z//r =~ $TAGQ ? $i - 1 : ()) } grep { $s[$_] =~ /[?\x{ff1f}]/ || $r->{how} && $_ == $#s } 0 .. $#s;
        my @ask = map { _english($_) } grep { length() <= $LONG } map { $s[$_] } sort { $a <=> $b } keys %ask;
        my ($x) = $r->{ctx} =~ $verb ? _asking($r->{ctx}, $r->{how}) : ();
        push @ask, $x if defined $x && !@ask;
        my $about = grep { $_ =~ $verb && $ours->($_) } @ask, $x // ();
        my $sent = grep { $_ =~ $send && ($branch->($_) || $_ =~ /$B(?:origin|the (?:\w+ )?commits?)$E/i) && $ours->($_) } @ask;
        my $left = grep { ($branch->($_) || $_ =~ $verb) && $ours->($_) && $_ =~ $LEAVE || $_ =~ /$B(?:(?:hold|wait|stop|cancel)$E(?: (?:with|off|on))* (?:it|this|that)(?: (?:back|off|up))?|still want (?:it|this|that)|keep (?:it|this|that) (?:local\w*|back))(?: for now)?\W*\z/i } @ask;
        my $bare = @ask ? $ask[-1] : '';
        $bare =~ s/[.!?\x{ff1f},]+/ /g;
        1 while $bare =~ s/\A\s*(?:$LEADS)(?=\s|\z)//;
        $bare =~ s/\A\s+|\s+\z//g;
        my $open = @ask && $bare =~ /\A(?:(?:go ahead|go on|proceed|continue|carry on|weiter(?:machen)?|fortfahren|продовж\w*|продолж\w*|$GENERAL (?:with )?(?:it|this|that|them))(?: with (?:it|this|that))?)?(?: ?\b(?:anyway|now|still|then|too|here|please))*\z/i;
        my $dialog = $r->{how} && grep { $branch->($_) && $ours->($_) } @ask;
        my $picked = join "\n", $r->{text}, $r->{note} // (), @{ $r->{descs} };
        return undef if $dialog && !$about && _english($picked) =~ /$LEAVE|$HOLD/;
        if ($about || $sent || $left || $open) {
            my $h = $try->($r->{text}, $r->{ctx}, $r->{how}, $r->{text}, undef, $r->{descs});
            return undef if !$h && ($about || $left || !$clean->($r->{text}) || grep { $_ =~ /$HOLD|$B$CONN/ } @{ $r->{descs} });
            if ($h) { ($entry, $first, @later) = ($h, 1); @soft = () }
            next;
        }
        if ($first && !$r->{how}) {
            $first = 0;
            my ($head) = $r->{text} =~ /\A([^,.!;\n]+)[,.!;]/;
            return undef if !@ask && (_refusal($r->{text}) || ($head // '') =~ $HALT || $r->{text} =~ /\A\s*(?:no|nope|nah|нет|нєт|ні|nein)\s*(?:[,.!;:]|[-\x{2013}\x{2014}] )/i);
        }
        for my $s (map { $_->[1] } map { _sentences($_) } $r->{text}, $r->{note} // ()) {
            if (length $s > $LONG) { return undef if $s =~ $verb; next }
            my $t = _english($s) =~ s/$CALM|$NOASK|$B$NOACT/ /gr;
            # An order to push or merge something is no limit of this one, but may be another way ("push it as a draft PR").
            my $order = $t =~ /\A(?:(?:$OPEN|(?:$transcript::YES)$E),? )*(?:push|merge)$E/i;
            # In an answer a leading yes or no belongs to the question.
            my $own = _english($s) =~ s/$CALM|$NOASK/ /gr;
            $own =~ s/\A\s*(?:yes|no|nope|так|ні|да|нет|ja|nein)(?=[\s,.!;:]|\z)//i if @ask;
            if ($order && $t !~ /$HOLD|$HELD|$B$CONN/i || !$order && !($t =~ $verb || $branch->($t)) && $ours->($t)
                && $own =~ /$HOLD|$HELD|$LEAVE|$B$CONN|$B(?:PR|MR|(?:pull|merge) request)$E/i) {
                $soft->($s) unless $t =~ /$B(?:my|the) (?:yes|ok|okay|approvals?|go-ahead|permission)$E/i;
            }
            next unless ($t =~ $verb || $branch->($t) || $t =~ /$B(?:my|the) (?:yes|ok|okay|approvals?|go-ahead|permission)$E/i) && $ours->($t);
            # "after the push, tell me the hash": what comes behind the act.
            my $u = $t =~ s/$B(?:after|once|when|as soon as) (?:you(?:'re| are| have)? )?(?:(?:done|finished|ready) )?(?:with )?(?:the|that|this|your) (?:push|merge)(?: is (?:done|in|through|finished))?$E(?! (?:is|has|was|by)\b)//gir;
            if (my $h = $try->($r->{text}, $r->{ctx}, $r->{how}, $r->{text}, undef, $r->{descs})) { ($entry, $first, @later) = ($h, 1); @soft = (); last }
            return undef if $u =~ /$HOLD|$HELD|$B$CONN/i;
            next if $order;
            push @later, $s =~ s/\s+/ /gr;
        }
        return undef if @later > 2 || length(join '', @later) > 200;
    }
    return { entry => $entry, later => [ @later, @soft ] };
}

# _item_of(text answered, how, sentences of the message) -> (text, how): a long answer to a numbered item answers that item.
sub _item_of {
    my ($text, $how, $s) = @_;
    my ($no) = map { $_->[0] // () } @$s;
    if (!$how && defined $no) {
        my @it = transcript::_items($text, $no);
        return ($it[0], 'item') if @it == 1;
    }
    return ($text, $how);
}

# _around(quote, message, item number) -> the sentences ([item number, text]) of the message that count for
# the quote: all, but of its numbered lines only the one the quote stands in (`item number`, or where the
# quote is found). A line in a code fence or behind a ">" is not the user's own word; () when the
# quote stands in no other.
sub _around {
    my ($quote, $msg, $num) = @_;
    return _sentences($quote) unless defined $msg;
    my @l = split /\n/, transcript::_chars($msg);
    my ($fence) = transcript::fences(\@l);
    my @own = grep { !$fence->{$_} && $l[$_] !~ /\A\s*>/ } 0 .. $#l;
    my @m = _sentences(join "\n", @l[@own]);
    my %n = defined $num ? ($num => 1) : ();
    if (!%n) {
        my $at = join ' ', map { transcript::_fold($_->[1]) } _sentences($quote);
        my $all = '';
        my @end = map { $all .= ($all eq '' ? '' : ' ') . transcript::_fold($_->[1]); length $all } @m;
        my $p = rindex $all, $at;
        return @own == @l ? @m : () if $p < 0;
        my @in = grep { $end[$_] > $p && ($_ ? $end[ $_ - 1 ] + 1 : 0) < $p + length $at } 0 .. $#m;
        return @m if grep { !defined $m[$_][0] } @in;
        %n = map { $m[$_][0] => 1 } @in;
    }
    return grep { !defined $_->[0] || $n{ $_->[0] } } @m;
}

# _covers(request, _ordinary's reading, cwd) -> 1 when the request holds every act the record does and
# goes to the same branches, names no source or remote that the record lacks, names every merge request and tag
# of the record when it names any, and names a remote that is not the default. A request that names no branch covers one branch.
sub _covers {
    my ($r, $o, $cwd) = @_;
    for my $a (keys %{ $o->{acts} }) { return 0 unless $r->{acts}{$a} || ($r->{acts}{ship} && $o->{acts}{release}) }
    my %to = map { $_ => 1 } @{ $o->{to} };
    my %rt = map { $_ => 1 } @{ $r->{to} };
    return 0 if grep { !$to{$_} } keys %rt;
    return 0 if %rt ? grep { !$rt{$_} } keys %to : keys %to > 1 && !$r->{all};
    my %src = map { $_ => 1 } @{ $o->{src} };
    return 0 if grep { !$src{$_} && !$to{$_} } @{ $r->{src} };
    my %id = map { $_ => 1 } @{ $o->{ids} };
    my %ri = map { $_ => 1 } @{ $r->{ids} };
    # A yes to more merge requests or tags than the record holds covers the record, never one to fewer.
    return 0 if %ri && (!%id || grep { !$ri{$_} } keys %id);
    my %rg = map { $_ => 1 } grep { $_ ne '' } @{ $r->{tags} };
    return 0 if %rg && grep { $_ eq 'vX.Y.Z' ? !grep({ _tag_among($_, $o->{tag}) } keys %rg) : !_tag_among($_, \%rg) } keys %{ $o->{tag} };
    # "GitHub" is the remote there, when no remote has that name. The default is origin or the only
    # remote; `.` is this repository itself.
    my $repo = _repo($cwd);
    my ($to, @rem) = map { my $x = lc $_; !$repo->{remote}{$x} && $repo->{host}{$x} || $x } $o->{remote}, @{ $r->{rem} };
    return 0 if grep { $_ ne $to } @rem;
    return @rem || $to =~ /\A(?:origin|\.)\z/ || (keys %{ $repo->{remote} } == 1 && $repo->{remote}{$to}) ? 1 : 0;
}

# _words_carry(entry [, cwd]) -> 1 when words found alone let this action carry: no gate, and not
# `loose` (classes).
sub _words_carry { my $c = classes(@_); return !defined $c->{gate} && !$c->{loose} ? 1 : 0 }

# An origin class word of %ORIGIN_WORDS, else `unknown`.
sub _origin_word { my ($w) = @_; return defined $w && !ref $w && $ORIGIN_WORDS{$w} ? $w : 'unknown' }

# {origin word => n} over a list of entries (their `origin`).
sub _origin_counts {
    my ($es) = @_;
    my %n;
    $n{ _origin_word($_->{origin}) }++ for @$es;
    return \%n;
}

# A line carried from an own-chain file that listed its id in approvals_checked: the same id,
# words, action, targets and once/standing; its state may go from `not yet used` to `used`.
# Returns that chain document (its `origins` name where the quote was found), else undef.
sub _carried {
    my ($e, $chain) = @_;
    for my $d (@{ $chain || [] }) {
        next unless $d->{checked}{ $e->{id} };
        my $l = ($d->{lines} || {})->{ $e->{id} } or next;
        my $p = parse_line($l) or next;
        next unless $p->{id} eq $e->{id} && $p->{quote} eq $e->{quote} && $p->{action} eq $e->{action}
            && $p->{targets_text} eq $e->{targets_text} && $p->{scope} eq $e->{scope};
        return $d if $p->{state} eq 'not yet used' || $p->{state} eq $e->{state};
    }
    return undef;
}

# spent([chain paths], [other paths]) -> {ids => {U-n => why}, gone => [[id, words, why, limit]…], held =>
# {U-n => {line => epoch}}, said => {U-n => {words => 1}}}: the approvals that a handoff of the own chain
# holds as used (given once) or denied, or that a Superseded mark in one ends (why: used, denied, ended);
# and the usable lines, each with the time of the first handoff that has it. A line held before `limit` is
# an approval of its own: one saved before the handoff that shows the other as spent, or in that one when
# the spent id and its words both stand there for the first time (two answers in one handoff, both checked). An id counts in its own chain only; the words
# count from the session's handoffs elsewhere too. Each path is read with the own files before it (10 at
# most), since the next handoff may leave a used line out, and a stage begun earlier may not know the
# file that has it. These files only take a permission away, so neither their integrity nor their hashes
# matter.
sub spent {
    my ($chain, $other) = @_;
    my %r = (ids => {}, gone => [], held => {});
    my %seen;
    for my $g ([ 1, $chain ], [ 0, $other ]) {
        my ($own, $paths) = @$g;
        my (%said, %first, %ended, @gone);
        for my $p (@{ $paths || [] }) {
            for (1 .. 10) {
                last if !defined $p || ref $p || $seen{$p}++ || !-f $p;
                my $d = skills::store::read_doc($p) or last;
                my $at = $d->{epoch} // 0;
                for my $e (@{ _section_entries($d->{body}, 1) }) {
                    my $k = _words_key($e->{quote});
                    $said{ $e->{id} }{$k} = 1;
                    for my $x ($e->{id}, "words $k") { $first{$x} = $at if !defined $first{$x} || $at < $first{$x} }
                    my $why = $e->{context} ? ($e->{denied} ? 'denied' : undef) : _given_once_used($e) ? 'used' : undef;
                    if ($why) { push @gone, [ $e->{id}, $k, $why, $at ]; next }
                    next if !$own || $e->{context} || !$at;   # (without a date it is no older line)
                    my $h = \$r{held}{ $e->{id} }{ _own_key($e) };
                    $$h = $at if !defined $$h || $at < $$h;
                }
                for my $i (@{ skills::core::ledger_ended($d->{body}) }) { $ended{$i} = $at if !defined $ended{$i} || $at < $ended{$i} }
                my $fm = $d->{fm};
                $p = ($fm->{previous_kind} // '') eq 'foreign' ? $fm->{own_previous_handoff} : $fm->{previous_handoff};
            }
        }
        push @gone, map { my $i = $_; map { [ $i, $_, 'ended', $ended{$i} ] } keys %{ $said{$i} || {} } } keys %ended;
        $_->[3]++ for grep { $first{ $_->[0] } >= $_->[3] && $first{"words $_->[1]"} >= $_->[3] } @gone;
        push @{ $r{gone} }, @gone;
        next unless $own;
        $r{said} = \%said;
        $r{ids}{$_} = 'ended' for keys %ended;
        $r{ids}{ $_->[0] } = $_->[2] for grep { $_->[2] ne 'ended' } @gone;
    }
    return \%r;
}
sub _given_once_used { my ($e) = @_; return $e->{used} && !$e->{standing} ? 1 : 0 }
# The words of a quote, without case, spaces and punctuation (a non-word character below U+2100, so a
# thumbs-up is a word); one without words as it is.
sub _words_key {
    my $t = lc($_[0] // '') =~ s/\s+/ /gr =~ s/\A | \z//gr;
    my $w = $t =~ s/(?:[^\w\x{2100}-\x{10ffff}]|_)+/ /gr =~ s/\A | \z//gr;
    return length $w ? $w : $t;
}
# An approval's words, action and targets: what makes it the same one under its id.
sub _own_key { my ($e) = @_; return join "\n", $e->{quote}, $e->{action}, $e->{targets_text} }

# Why an approval is spent, or undef. Its id is, whatever its words; or the words of a spent one are its
# words, or hold them, or are a part of them, whatever the id, action and targets: the same words again
# cannot be told from the first ones. A part counts from four words on, as for short quotes: a used "yes"
# says nothing about a longer sentence with a yes in it. Only a line that an own handoff held as usable in
# time (spent: limit), under this id, with these words, action and targets, is an approval of its own.
# $ended: ids that the draft itself ends. $used: its used and denied lines; one counts when an own handoff
# already held that id or those words, so a first handoff with two separate short answers, one used,
# raises no question.
sub _spent_why {
    my ($e, $s, $ended, $used) = @_;
    return undef unless ref $s eq 'HASH';
    return $s->{ids}{ $e->{id} } if $s->{ids}{ $e->{id} };
    return 'ended' if grep { $_ eq $e->{id} } @{ $ended || [] };
    my $k = ' ' . _words_key($e->{quote}) . ' ';
    my $held = $s->{held}{ $e->{id} }{ _own_key($e) };
    my @now = map { my $i = $_; map { [ $i, $_, 'ended', 9e15 ] } keys %{ $s->{said}{$i} || {} } } @{ $ended || [] };
    my %words = map { %$_ } values %{ $s->{said} || {} };
    for my $u (grep { $_->{denied} || _given_once_used($_) } @{ $used || [] }) {
        my $w = _words_key($u->{quote});
        push @now, [ $u->{id}, $w, ($u->{denied} ? 'denied-here' : 'used-here'), 9e15 ] if $s->{said}{ $u->{id} } || $words{$w};
    }
    for my $g (@{ $s->{gone} }, @now) {
        next if defined $held && $held < $g->[3];
        my $w = " $g->[1] ";
        return $g->[2] if index($w, $k) >= 0 || (index($k, $w) >= 0 && ($w =~ tr/ //) > 4);
    }
    return undef;
}

# A context-only line carried from an own-chain file: an own line of that file's `## Approvals`
# (untagged: another session's words carried there are never this chain's), in either form, with
# the same id, words, action and targets. Its quote was checked when that file was published,
# and a context-only line grants nothing, so the file need not list the id as checked.
sub _carried_context {
    my ($e, $chain) = @_;
    for my $d (@{ $chain || [] }) {
        for my $p (@{ _section_entries($d->{text}, 1) }) {
            return 1 if $p->{id} eq $e->{id} && $p->{quote} eq $e->{quote} && $p->{action} eq $e->{action}
                && $p->{targets_text} eq $e->{targets_text};
        }
    }
    return 0;
}

# restore_standing(body, \@chain [, transcript, sid, spent(…)]) -> (body, [ids], {id => origin}, [entries], {id => 1 for words alone}): a plugin handoff
# turn (0.1.16). The model writes every own approval in the context-only shape (the auto-mode
# classifier blocked a usable approval in a Write the user did not ask for, 0.1.2); code then
# puts back, byte for byte, each line the own chain's previous file holds as a checked,
# hash-verified `standing` approval with the same id, words, action and targets. Nothing the
# model wrote can widen it: the line comes from the plugin's own verified file, its quote was
# checked when that file was published, and the publish record hashes it again. A `once`
# approval stays context only here (re-ask): code cannot tell whether it was used since that
# file was written, and a once approval must never run twice. Neither is one whose action a call
# of this session was refused for (_denied, as approval-denied reads it in a handoff the user
# asked for): it stays context only.
sub restore_standing {
    my ($body, $chain, $transcript, $sid, $spent) = @_;
    my @deny;
    eval { require transcript; 1 } unless defined &transcript::denied_calls;
    if (denied_enabled() && defined $transcript && defined &transcript::denied_calls) {
        @deny = map { _deny_keys($_) } @{ transcript::denied_calls($transcript, $sid) || [] };
    }
    my @lines = split /\n/, $body // '', -1;
    my $in = section_lines(\@lines);
    my $tag_re = skills::spec::regex_at('carry.tag_re');
    my (@ids, %org, @ents, %done, %words);
    my $ended = skills::core::ledger_ended($body);
    for my $i (sort { $a <=> $b } keys %$in) {
        next if $tag_re && $lines[$i] =~ $tag_re;
        my $e = context_enabled() ? parse_context_line($lines[$i]) : undef;
        next unless $e && !$e->{question} && !$e->{denied} && !$done{ $e->{id} };
        next if defined _spent_why($e, $spent, $ended);   # used, denied or ended in any own handoff, or ended here
        D: for my $d (@{ $chain || [] }) {
            next unless $d->{checked}{ $e->{id} };
            # Only the verified section line of that id (0.1.16 review: an appended twin was read).
            my $l = ($d->{lines} || {})->{ $e->{id} } or next;
            my $p = parse_line($l) or next;
            next unless $p->{standing} && $p->{id} eq $e->{id} && $p->{quote} eq $e->{quote}
                && $p->{action} eq $e->{action} && $p->{targets_text} eq $e->{targets_text};
            last D if @deny && _denied($p, \@deny);
            $lines[$i] = $l;
            $done{ $e->{id} } = 1;
            push @ids, $e->{id};
            push @ents, $p;
            $org{ $e->{id} } = _origin_word($d->{origins}{ $e->{id} });
            $words{ $e->{id} } = 1 if $d->{words}{ $e->{id} };
            last D;
        }
    }
    # An id restored here that has another line in the section stays context only (one line
    # per id): leave the body as written.
    my %n;
    for my $i (keys %$in) { my $p = parse_line($lines[$i]) // parse_context_line($lines[$i]); $n{ $p->{id} }++ if $p }
    return ($body, [], {}, [], {}) if grep { ($n{$_} // 0) != 1 } @ids;
    return (join("\n", @lines), \@ids, \%org, \@ents, \%words);
}

# The ids of a frontmatter approvals_checked value.
sub checked_ids {
    my ($v) = @_;
    return {} unless defined $v && !ref $v;
    return { map { $_ => 1 } grep { /\AU-[0-9]+\z/ } split /\s*,\s*/, $v };
}

# An own-chain document for the carry check: {text, checked, origins}; undef unless the file is own for
# this session by own_relation (a fork's or bg-copy's base, an export, an
# imported copy or a file outside the store lends no checked approvals to the new handoff).
# Only checked ids whose line matches the publish record carry (line hashes).
sub chain_doc {
    my ($path, $ctx, $sid) = @_;
    return undef unless defined $path && -f $path;
    my $d = skills::store::read_doc($path) or return undef;
    my ($own) = own_relation($d, $ctx, $sid);
    return undef unless $own;
    my ($good) = verify_checked($ctx, $d, checked_ids($d->{fm}{approvals_checked}));
    # 0.1.16 (review): the one `## Approvals` line of each verified id (its hash matched the
    # publish record); a carry or a restore reads only these, never a twin elsewhere in the file.
    my %vl;
    for my $x (@{ _section_entries($d->{body}) }) { $vl{ $x->{id} } = $x->{line} if $good->{ $x->{id} } }
    return { text => $d->{body} // '', checked => $good, lines => \%vl, origins => origins_of($ctx, $d), words => words_of($ctx, $d) };
}

# ---- line hashes

sub line_hash { my ($l) = @_; return skills::util::sha256_hex($l // '') }

# The record's path for a handoff's session_id and nonce, or undef (no store, a bad key).
sub hash_path {
    my ($ctx, $fm) = @_;
    return undef unless $ctx && defined $ctx->{root} && ref $fm eq 'HASH';
    my ($sid, $n) = ($fm->{session_id} // '', $fm->{nonce} // '');
    return undef unless skills::ctx::valid_sid($sid) && $n =~ $NONCE_RE;
    return "$ctx->{root}/.sessions/$HASH_DIR/$sid.$n.json";
}

# _read_roots(ctx) -> the store root, then the legacy root. A context without a `legacy`
# key (built from the run context's root, summary_lines) takes the run context's legacy root
# when its root is the run context's.
sub _read_roots {
    my ($ctx) = @_;
    return () unless $ctx && defined $ctx->{root};
    my $l = exists $ctx->{legacy} ? $ctx->{legacy}
          : (defined &rc::root && defined &rc::legacy && (eval { rc::root() } // '') eq $ctx->{root}) ? rc::legacy() : undef;
    return grep { defined && $_ ne '' } ($ctx->{root}, $l);
}

# _found(ctx, rel) -> the first read root's path of rel (under <root>/.sessions/) that exists,
# else the store root's (where a writer would put it).
sub _found {
    my ($ctx, $rel) = @_;
    for my $r (_read_roots($ctx)) {
        my $p = "$r/.sessions/$rel";
        return $p if -e $p || -l $p;
    }
    return "$ctx->{root}/.sessions/$rel";
}

# The parsed, untagged lines of a body's `## Approvals`, each with its exact text (with
# $context, the context-only own lines too).
sub _section_entries {
    my ($body, $context) = @_;
    my @lines = split /\n/, $body // '';
    my $in = section_lines(\@lines);
    my $tag_re = skills::spec::regex_at('carry.tag_re');
    my @out;
    for my $i (sort { $a <=> $b } keys %$in) {
        next if $tag_re && $lines[$i] =~ $tag_re;
        my $e = parse_line($lines[$i]) // ($context && context_enabled() ? parse_context_line($lines[$i]) : undef) or next;
        $e->{line} = $lines[$i];
        push @out, $e;
    }
    return \@out;
}

# record_hashes(ctx, doc, \@ids [, {U-n => origin word}]) -> (n hashed, undef) | (0, why):
# publish, after the handoff is placed and read back. Exclusive create: an existing record is
# never rewritten (the same record again, from a retry, is fine). The record also keeps each
# hashed id's origin class word (`origins`, no text), so a later carry of
# the handoff can count it in its approvals_carry row.
sub record_hashes {
    my ($ctx, $d, $ids, $origins, $words) = @_;
    my %want = map { $_ => 1 } @{ $ids || [] };
    return (0, undef) unless %want;
    my $p = hash_path($ctx, $d->{fm}) or return (0, 'no-key');
    my %h;
    for my $e (@{ _section_entries($d->{body}) }) {
        next unless $want{ $e->{id} };
        return (0, 'duplicate') if exists $h{ $e->{id} };
        $h{ $e->{id} } = line_hash($e->{line});
    }
    return (0, 'no-line') unless %h;
    my %rec = (v => 1, session_id => $d->{fm}{session_id}, nonce => $d->{fm}{nonce}, lines => \%h);
    $rec{origins} = { map { $_ => _origin_word($origins->{$_}) } keys %h } if ref $origins eq 'HASH';
    # The ids whose words alone were found (0.1.27): no target was named near them.
    my @wd = grep { ref $words eq 'HASH' && $words->{$_} } sort keys %h;
    $rec{words} = \@wd if @wd;
    my $json = skills::util::json_encode(\%rec) . "\n";
    my $ok = eval {
        skills::util::mkdir_p(File::Basename::dirname($p));
        skills::util::write_excl($p, $json, 0600);
    };
    return (0, 'write') unless defined $ok;
    return (scalar(keys %h), undef) if $ok;
    my $have = skills::util::read_file($p, 65536);
    return (defined $have && $have eq $json) ? (scalar(keys %h), undef) : (0, 'exists');
}

# The record of a handoff as stored, or undef when there is none or it does not fit the file.
sub _record_of {
    my ($ctx, $d) = @_;
    my $p = hash_path($ctx, $d->{fm}) or return undef;
    # the record of a handoff published before the upgrade is in the legacy root
    (my $rel = $p) =~ s{\A\Q$ctx->{root}\E/\.sessions/}{};
    $p = _found($ctx, $rel);
    return undef unless -f $p && !-l $p;
    my $r = eval { skills::util::json_decode(skills::util::read_file($p, 65536)) };
    return undef unless ref $r eq 'HASH' && ($r->{v} // 0) eq '1' && ref $r->{lines} eq 'HASH'
        && ($r->{session_id} // '') eq ($d->{fm}{session_id} // '') && ($r->{nonce} // '') eq ($d->{fm}{nonce} // '');
    return $r;
}

# The origins a handoff's record keeps: {U-n => origin word} ({} for a record without them, or
# no record).
sub origins_of {
    my ($ctx, $d) = @_;
    my $r = _record_of($ctx, $d) or return {};
    return {} unless ref $r->{origins} eq 'HASH';
    return { map { $_ => _origin_word($r->{origins}{$_}) } grep { /\AU-[0-9]+\z/ } keys %{ $r->{origins} } };
}

# The ids of a handoff's record whose words alone were found: {U-n => 1}.
sub words_of {
    my ($ctx, $d) = @_;
    my $r = _record_of($ctx, $d) or return {};
    return { map { $_ => 1 } grep { defined && !ref } @{ ref $r->{words} eq 'ARRAY' ? $r->{words} : [] } };
}

# The record of a handoff: {U-n => hex}, or undef when there is none or it does not fit the file.
sub hashes_of {
    my ($ctx, $d) = @_;
    my $r = _record_of($ctx, $d) or return undef;
    my %h;
    for my $id (keys %{ $r->{lines} }) {
        my $x = $r->{lines}{$id};
        $h{$id} = $x if $id =~ /\AU-[0-9]+\z/ && defined $x && !ref $x && $x =~ /\A[0-9a-f]{64}\z/;
    }
    return \%h;
}

# verify_checked(ctx, doc, {U-n => 1}) -> ({U-n => 1} verified, {U-n => unhashed|missing|changed})
# for the checked ids that have a line in `## Approvals`; an id on two lines is changed.
sub verify_checked {
    my ($ctx, $d, $ok) = @_;
    my (%good, %why, %lines);
    push @{ $lines{ $_->{id} } }, $_->{line} for @{ _section_entries($d->{body}) };
    my $rec = hashes_of($ctx, $d);
    for my $id (sort keys %{ $ok || {} }) {
        my $l = $lines{$id} or next;
        if (!$rec) { $why{$id} = 'unhashed' }
        elsif (!defined $rec->{$id}) { $why{$id} = 'missing' }
        elsif (@$l == 1 && line_hash($l->[0]) eq $rec->{$id}) { $good{$id} = 1 }
        else { $why{$id} = 'changed' }
    }
    return (\%good, \%why);
}

# transcript_path(ctx, sid, cwd…) -> this session's transcript, or undef: <config dir>/projects/
# <slug of a cwd>/<sid>.jsonl for the given folders, then the session's process records.
sub transcript_path {
    my ($ctx, $sid, @cwds) = @_;
    return undef unless skills::ctx::valid_sid($sid);
    my $cfg = skills::util::env('CLAUDE_CONFIG_DIR') // ((skills::util::env('HOME') // '') . '/.claude');
    my %seen;
    for my $c (grep { defined && $_ ne '' } map { ($_, skills::util::abs_path($_)) } grep { defined } @cwds) {
        next if $seen{$c}++;
        (my $slug = $c) =~ s/[^A-Za-z0-9]/-/g;
        my $p = "$cfg/projects/$slug/$sid.jsonl";
        return $p if -f $p;
    }
    if ($ctx) {
        require skills::jobs;
        return skills::jobs::transcript_of($ctx, $sid, undef);
    }
    return undef;
}

sub _entry {
    my ($e) = @_;
    # (a summary line without targets shows its action alone)
    my $t = "$e->{id} $e->{action}" . (@{ $e->{targets} } ? ' → ' . join(', ', @{ $e->{targets} }) : '');
    $t = substr($t, 0, $ENTRY_MAX - 1) . '…' if length($t) > $ENTRY_MAX;
    return $t;
}

# The own relation of a handoff to this session for approval carry (spec §4 Approval (scoped);
# O-1, forks re-ask): (1, '') when it is own, else (0, why). Own: a handoff in the
# private store (handoff_root), not an export or an imported copy,
# integrity ok (a marker under the former name counts for an own-chain file),
# written by this session or by a lineage predecessor reached through `clear` and
# `handoff-resume` links only (a link of any other kind cuts off every session before it too),
# and not cut by a successor's claim on a session of this line (_claim_cut: `claimed by a
# successor`, `written after the claim`).
sub own_relation {
    my ($d, $ctx, $sid) = @_;
    my $fm = $d->{fm} || {};
    return (0, 'export') if defined $fm->{export};
    return (0, 'imported') if defined $fm->{imported_from};
    return (0, 'not a handoff') unless ($fm->{kind} // '') eq 'handoff';
    return (0, 'outside the store') unless _in_store($d->{path}, $ctx);
    my $hs = $fm->{session_id} // '';
    my $chain = defined $sid ? skills::ctx::chain($ctx, $sid) : [];
    # Read-only alias: a file of this session or a lineage predecessor, in the
    # store, may carry its marker under the plugin's former name.
    my $own_chain = $hs ne '' && defined $sid && ($hs eq $sid || grep { $_->{sid} eq $hs } @$chain) ? 1 : 0;
    my $int = skills::store::integrity($d, alias => $own_chain)->{integrity} // '';
    return (0, $int eq '' ? 'integrity unknown' : $int) unless $int eq 'ok';
    return (0, 'foreign') unless defined $sid;
    my @line = ($sid);                         # this session, then each one up to the writer
    if ($hs eq '' || $hs ne $sid) {
        my ($cut, $found);
        for my $c (@$chain) {
            my $r = $c->{reason};
            my $word = defined $r && !ref $r && $r =~ /\A[a-z][a-z-]{0,23}\z/ ? $r : 'unknown link';
            $cut //= $word unless $CARRY_REASON{$word};
            push @line, $c->{sid};
            if ($c->{sid} eq $hs) { return (0, $cut) if defined $cut; $found = 1; last }
        }
        return (0, 'foreign') unless $found;
    }
    my $claimed = _claim_cut($ctx, $d, \@line);
    return (0, $claimed) if defined $claimed;
    return (1, '', \@line);
}

# claim_path(ctx, sid) -> `.sessions/successors/<sid>.json`, the claim that a session took sid's
# line over by resuming its newest handoff (skills::session_cmds::link_resume, exclusive create).
sub claim_path { my ($ctx, $s) = @_; return "$ctx->{root}/.sessions/$SUCCESSORS_DIR/$s.json" }

# claim_found(ctx, sid) -> the path of sid's claim in the first read root that holds one, or undef
# (the legacy root's claims count).
sub claim_found {
    my ($ctx, $s) = @_;
    return undef unless $ctx && defined $ctx->{root} && skills::ctx::valid_sid($s);
    my $p = _found($ctx, "$SUCCESSORS_DIR/$s.json");
    return (-e $p || -l $p) ? $p : undef;
}

# successor_claim(ctx, sid) -> undef (no claim) | {session_id, epoch} | {bad => 1} (a claim file
# that does not read as one session id and a time).
sub successor_claim {
    my ($ctx, $s) = @_;
    return undef unless $ctx && defined $ctx->{root} && skills::ctx::valid_sid($s);
    # a claim in either read root counts (the store root's first)
    my $p = _found($ctx, "$SUCCESSORS_DIR/$s.json");
    return undef unless -e $p || -l $p;
    my $c = eval { skills::util::json_decode(skills::util::read_file($p, 65536)) };
    my ($cs, $ts) = ref $c eq 'HASH' ? ($c->{session_id}, $c->{ts}) : ();
    my $e = defined $ts && !ref $ts ? skills::util::iso_to_epoch($ts) : undef;
    return { bad => 1 } unless defined $cs && !ref $cs && skills::ctx::valid_sid($cs) && defined $e;
    return { session_id => $cs, epoch => $e };
}

# Claims (fail closed): a claim by session S on the ended session P (claim_path) splits P's line at the
# claim's time, so a `once` approval is never used by both lines. Every session on the reader's
# line, from the reader up to the writer, is checked (\@line), so a handoff of P's own `/clear`
# predecessor is split the same way:
#   - on S's line (the reader reaches P through S) a handoff dated at or before the claim carries;
#     one dated after it belongs to P's continued line (`written after the claim`);
#   - on any other line through P (P resumed later, `claude --resume P`, or its `/clear`
#     successor) only a handoff dated after the claim carries (`claimed by a successor`).
# A file with no date counts as dated before the claim; an unreadable claim cuts. Returns the why,
# or undef.
sub _claim_cut {
    my ($ctx, $d, $line) = @_;
    for my $j (0 .. $#$line) {
        my $c = successor_claim($ctx, $line->[$j]) or next;
        return 'claimed by a successor' if $c->{bad};
        my $after = defined $d->{epoch} && $d->{epoch} > $c->{epoch} ? 1 : 0;
        if ($j > 0 && $line->[$j - 1] eq $c->{session_id}) { return 'written after the claim' if $after }
        elsif (!$after) { return 'claimed by a successor' }
    }
    return undef;
}

# quote_floor(ctx, sid) -> (1, undef) | (1, epoch) | (0): the time from which this session's
# typed rows and dialog answers count for a quote check. A session that another one claimed
# (claim_path) and that was resumed later counts only rows after the claim: its pre-claim
# approvals are context only (fail closed), as a fork's copied
# rows are. (0), the quote unchecked: no store, or a claim that does not read.
sub quote_floor {
    my ($ctx, $sid) = @_;
    return (0) unless $ctx && defined $ctx->{root};
    my $c = successor_claim($ctx, $sid) or return (1, undef);
    return (0) if $c->{bad};
    return (1, $c->{session_id} eq $sid ? undef : $c->{epoch});
}

# 1 when the file's real path lies under a read root (handoff_root, or the legacy root, which is
# the own store too), component by component.
sub _in_store {
    my ($path, $ctx) = @_;
    return 0 unless defined $path && $ctx && defined $ctx->{root};
    my $p = skills::util::abs_path($path);
    return 0 unless defined $p;
    for my $root (_read_roots($ctx)) {
        my $r = skills::util::abs_path($root);
        next unless defined $r;
        $r =~ s{/+\z}{};
        return 1 if index($p, "$r/") == 0;
    }
    return 0;
}

# handoff_lines(doc, ctx, sid) -> (lines, row): `measure <handoff>`.
sub handoff_lines {
    my ($d, $ctx, $sid) = @_;
    return ([], undef) unless enabled();
    my @lines = split /\n/, $d->{body} // '';
    my $in = section_lines(\@lines);
    my $tag_re = skills::spec::regex_at('carry.tag_re');
    my @own_idx = grep { !($tag_re && $lines[$_] =~ $tag_re) } sort { $a <=> $b } keys %$in;
    my @e = grep { defined } map { parse_line($lines[$_]) } @own_idx;
    # Context-only own lines (a plugin handoff turn, 0.1.2): never checked, listed as such.
    # A file publish wrote in a plugin handoff turn (frontmatter `requested_by: plugin`)
    # names that reason, and none of its lines carries, whatever its approvals_checked says.
    my %cx;
    if (context_enabled()) {
        my $plugin = ($d->{fm}{requested_by} // '') eq 'plugin';
        my $label = $plugin ? 'plugin handoff' : 'written as context';
        for my $c (grep { defined } map { parse_context_line($lines[$_]) } @own_idx) { $cx{ $c->{id} } //= $label }
        # 0.1.16: in such a file only a line publish put back from the own chain (a standing
        # approval, restore_standing: listed in approvals_checked and hashed) carries; any other
        # usable line there is the plugin handoff's, context only.
        if ($plugin) {
            my ($vok) = verify_checked($ctx, $d, checked_ids($d->{fm}{approvals_checked}));
            $cx{ $_->{id} } //= $label for grep { !($vok->{ $_->{id} } && $_->{standing}) } @e;
        }
    }
    my ($own, $why, $oline) = own_relation($d, $ctx, $sid);
    if (!$own) {
        return ([ 'Approvals (checked): none (' . $why . ': context only)' ], { source => 'handoff', checked => 0, gate => 0, classes => [] }) if @e || %cx;
        return ([ 'Approvals (checked): none' ], { source => 'handoff', checked => 0, gate => 0, classes => [] });
    }
    # a checked id carries only when its line matches the hash publish recorded.
    my ($ok, $unver) = verify_checked($ctx, $d, checked_ids($d->{fm}{approvals_checked}));
    # An id on two lines is no one's check (publish refuses it, an edited file may not).
    my %n;
    $n{ $_->{id} }++ for @e;
    my $org = origins_of($ctx, $d);
    my $wd = words_of($ctx, $d);
    for (@e) { $_->{origin} = $org->{ $_->{id} }; $_->{words} = $wd->{ $_->{id} } }
    # An id that also has a context-only line is no one's check either.
    # 0.1.16 (review): a carried approval whose action a call was refused for since, in the writing
    # session or in the reading one, is re-ask (approval-denied, read from their transcripts).
    my @cand = grep { $ok->{ $_->{id} } && $n{ $_->{id} } == 1 && !$cx{ $_->{id} } } @e;
    # Every session on the own line from the reader to the writer (0.1.16 second review: a
    # session between them that was refused and ended without a handoff counted for nothing).
    my @tx;
    if (@cand) {
        my %seen_sid;
        for my $s (grep { defined && !ref && $_ ne '' } ($d->{fm}{session_id}, @{ $oline || [ $sid ] })) {
            next if $seen_sid{$s}++;
            push @tx, [ transcript_path($ctx, $s, $d->{fm}{worktree}, eval { require Cwd; Cwd::getcwd() }), $s ];
        }
    }
    my $unread = _denied_unread(\@tx);
    my ($keep, $den) = _split_denied(\@cand, \@tx);
    my ($out, $row) = _report($keep, [], 'handoff', undef, $den);
    $row->{denied_unread} = $unread if $unread;
    my %ctx_only = (%cx, map { $_ => $HASH_WHY{ $unver->{$_} } } keys %$unver);
    my @bad = sort { (substr($a, 2) <=> substr($b, 2)) } keys %ctx_only;
    if (@bad) {
        push @$out, 'Approvals (context only, re-ask): ' . join(', ', map { "$_ ($ctx_only{$_})" } @bad) . $ASK_FIRST;
        $row->{unverified} = scalar keys %$unver if %$unver;
        $row->{context} = scalar keys %cx if %cx;
    }
    return ($out, $row);
}

# summary_lines(copy text, transcript path [, cwd, sid]) -> (lines, row): `measure --compact --copy`.
sub summary_lines {
    my ($text, $transcript, $cwd, $sid) = @_;
    return ([], undef) unless enabled();
    my $tag_re = skills::spec::regex_at('carry.tag_re');
    my (@e, %seen, @unread, $in, @loose, @spent);
    # A heading may hold the first record ("## Approvals: U-2 approval ...").
    my $head = qr/\A\Q$HEADING\E\s*(?::|\z)/;
    # A line that is indented, or in the section one that begins no item, belongs to the item before it.
    my $item = qr/(?:[*+-]|[0-9]+[.)]|\|)[ \t]|\s*\z|#|<|\W*\b[A-Z]{1,3}-[0-9]/;
    my (@lines, @named);
    my $sec = 0;
    for my $l (split /\n/, $text // '') {
        if ($l =~ /\A#{1,6} /) { $sec = $l =~ $head ? 1 : 0 }
        elsif (@lines && $lines[-1] =~ /\bapprov\w*\b/i && $lines[-1] !~ /\A#(?!.*\bapproval:?[ \t]+")/ && $l =~ /\S/ && $l !~ /\b[UA]-[0-9]+:?[ \t]+approval\b/ && ($l =~ /\A[ \t]+/ || ($sec && $l !~ /\A$item/))) {
            $lines[-1] .= $l =~ s/\A[ \t]*(?:[*+-][ \t]+)?/ \x{2014} /r;
            next;
        }
        push @lines, $l;
    }
    for my $l (@lines) {
        $in = $l =~ $head ? 1 : 0 if $l =~ /\A#{1,6} /;
        next if $tag_re && $l =~ $tag_re;
        # A context-only approval grants nothing and is no shape fault; only its own segment (up to
        # the next `U-n approval`) is skipped, so a real approval on the same line is still read.
        # `rest`: all that stands behind the words, notes too; `pre`: what stands before the id (_fields).
        my (%got, %cxid, %rest, %pre);
        my $was = @unread + @e;
        my $pre = '';
        my $end = 0;
        while ($l =~ /(?<![\w-])([UA]-[0-9]+):?[ \t]+approval:?[ \t]+"([^"]*)"((?:(?!\b[UA]-[0-9]+:?[ \t]+approval\b).)*)/g) {
            my ($id, $q, $seg) = ($1, $2, $3);
            $pre = substr($l, $end, $-[0] - $end) if !$end;
            $pre =~ s/\A(?:#+ *Approvals:?|[\s>*+|-]+)+//i;
            $end = $+[0];
            $pre{$id} //= $pre;
            push @named, $pre =~ /\b[UA]-[0-9]+\b/g;
            # "Expired:" before the next id is that one's.
            $pre = $seg =~ s/([^;.\x{b7}|]*:\s*(?:\*\*)?)\z// ? $1 : '';
            if ($seg =~ /;[ \t]*context only\b/) { $cxid{$id} = 1 }
            else { $rest{$id} //= [ $q, $seg ] }
        }
        while ($l =~ /$LOOSE_RE/g) {
            my %x = (id => $1, quote => $2, action => $3, targets_text => $4 // '', scope => $5 // 'once', state => $6);
            next if $cxid{ $x{id} };
            # the template's placeholder is no action: not read, asked again
            next unless _names_something($x{action});
            $x{targets_text} = '' unless _names_something($x{targets_text});
            $x{n} = substr $x{id}, 2;
            @x{qw(rest pre)} = ($rest{ $x{id} }[1], $pre{ $x{id} });
            $got{ $x{id} } = 1;
            next if $seen{ $x{id} }++;
            push @e, _finish(\%x);
        }
        while ($l =~ /$LOOSE_ANY_RE/g) {
            my $id = $1;
            next if $got{$id} || $cxid{$id} || $seen{$id}++;
            # A line of no known shape: its words may still answer a question that tells the act.
            my ($q, $seg) = @{ $rest{$id} || [] };
            if (defined $q && $q =~ /\S/ && length $seg <= 2000 && $seg =~ /\b(not yet used|used)\b/) {
                push @e, _finish({ n => substr($id, 2), id => $id, quote => $q, action => $seg, targets_text => '', rest => $seg, pre => $pre{$id}, unread => 1,
                                   state => $1, scope => $seg =~ /\x{b7}[ \t]*standing\b/ ? 'standing' : 'once' });
            }
            else { push @unread, $id }
        }
        # A line with another id, or with none, is no approval this check can hold to an id. In the section
        # every item that tells of one is listed when it was not read.
        push @unread, grep { !$seen{$_}++ } $l =~ /\b(?![UA]-)([A-Z]{1,3}-[0-9]+):?[ \t]+approval:?[ \t]+["\x{201c}]/g;
        push @spent, { line => 1, id => ($l =~ /\b([UA]-[0-9]+)\b/ ? $1 : ''), rest => $l } if !%got && !%cxid && $l !~ /\bnot yet used\b/ && ($in || $l =~ /\b[UA]-[0-9]+:?[ \t]+approval:?[ \t]+"/) && $l =~ /$B(?:used|done|spent|executed|completed|pushed|merged)$E/i;
        push @loose, $l if $in && $l =~ /\w/ && $l !~ /\A(?:#|\s*<[!]--)/ && !%got && !%cxid && @unread + @e == $was && $l !~ /\bcontext only\b/ && !_said_nothing($l);
        if ($in && $l !~ /\A(?:#|\s*<[!]--)/ && !%got && !%cxid && $l !~ /\|\s*:?-+:?\s*\||\bcontext only\b/) {
            my ($id) = $l =~ /\A[\s*+|>~-]*(?:approval +)?([A-Z]{1,3}-[0-9]+[a-z]?)(?![\w-])/i;
            next unless $l =~ /\bapprov(?:al|ed)\b/i && (defined $id || $l =~ /["\x{201c}\x{ab}]/) || (defined $id && $id =~ /\A[UA]-/i);
            next if defined $id && grep { $_->{id} eq $id } @e;
            pop @loose if @loose && $loose[-1] eq $l && defined $id;
            $id //= 'a line without an id';
            push @unread, $id unless $seen{$id}++;
        }
    }
    # "U-1 and U-2: approval": the first is no line of its own.
    push @unread, grep { !$seen{$_}++ } @named;
    return ([ 'Approvals (checked): none', _unread_line(@unread) ], { source => 'summary', checked => 0, gate => 0, classes => [], (@unread ? (unread => scalar @unread) : ()) }) unless @e;
    # A session another one claimed counts only rows after the claim (quote_floor). The store root
    # is the run context's (rc, set up by the measure command); no context: unchecked.
    my $root = defined &rc::root ? eval { rc::root() } : undef;
    my $ctx = defined $root && !ref $root && $root ne '' ? { root => $root } : undef;
    my ($fok, $floor) = quote_floor($ctx, $sid);
    my (@org, @words, @log);
    # A record whose act is read from the words themselves is asked for in its own wording too.
    my @asks = map { _ask($_, $cwd, 1) } @e;
    my %plain;
    for my $k (grep { $e[$_]{heard} && !$e[$_]{unread} } 0 .. $#e) { $plain{$k} = @asks; push @asks, _ask($e[$k], $cwd) }
    my $res = defined $transcript && $fok
        ? skills::core::quotes_found($transcript, \@asks, $sid, after => $floor, origins => \@org, words => \@words, log => \@log)
        : undef;
    my (@ok, @no);
    for my $k (0 .. $#e) {
        my $hit = sub { my ($n) = @_; return !$res ? undef : $res->[$n] ? $org[$n] // 'unknown' : $words[$n] };
        # A push or merge to a shipped protected name: the answer that counts, and whether it still does.
        if ($e[$k]{hits}) {
            my $h = defined $hit->($k) ? _settle($e[$k], \@log, \@e, $cwd, \@spent) : undef;
            if ($h) {
                $h->{origin} = $hit->($k);
                $h->{words} = 1 if !$res->[$k];
                push @ok, $h if $e[$k]{heard} || $res->[$k] || _words_carry($e[$k], $cwd);
                push @no, $e[$k] unless $e[$k]{heard} || $res->[$k] || _words_carry($e[$k], $cwd);
                next;
            }
            if (!$e[$k]{heard}) { push @no, $e[$k]; next }
        }
        if ($e[$k]{unread}) { push @unread, $e[$k]{id}; next }
        my $n = $plain{$k} // $k;
        if ($res && $res->[$n]) { $e[$k]{origin} = $org[$n]; push @ok, $e[$k] }
        elsif ($res && defined $words[$n] && _words_carry($e[$k], $cwd)) { @{ $e[$k] }{qw(origin words)} = ($words[$n], 1); push @ok, $e[$k] }
        else { push @no, $e[$k] }
    }
    # Text of the section that belongs to no record is about them all: one that holds them back makes each ask.
    my $sec_text = join '; ', map { s/\A[\s*+|>~-]+|[\s|*]+\z//gr =~ s/\s+/ /gr } @loose;
    # A line about another act alone ("Deploys are not approved.") holds none of them.
    my %mine = map { %{ _names("$_->{action} \x{b7} $_->{targets_text}", $cwd)->{branch} || {} }, $_->{id} => 1 } @e;
    my $mine = join '|', map { quotemeta } keys %mine;
    my $about = join '; ', grep {
        my $x = _english($_) =~ s/$B(?:force[- ]?push\w*)$E/FORCE/gir;
        $x !~ /FORCE|$B(?:deploy\w*|tag(?:s|ged|ging)?|releas\w+|delet\w+)$E/i || $x =~ /$B(?:push\w*|merg\w*|all|none|approvals|every\w*|any\w*|both|these|those|they|them)$E/i || $x =~ /(?<![\w\/-])(?:$mine)(?![\w\/-])/;
    } @loose;
    $sec_text = substr($sec_text, 0, 199) . "\x{2026}" if length $sec_text > 200 && length $about <= 200;
    if (@ok && $about ne '' && (length $about > 200 || _english($about) =~ /$HOLD|$HELD|$B(?:void\w*|all|none|withdr\w+|revok\w+|expir\w*|lapsed|invalid|no longer|subject to)$E/i)) {
        $_->{asks} = 'other text of the section may hold it' for @ok;
        push @no, splice @ok;
    }
    # 0.1.16 (review): an approval whose action a call of this session was refused for is re-ask
    # on this path too, as approval-denied reads it at publish.
    my $txs = [ [ $transcript, $sid ] ];
    my $unread = _denied_unread($txs);
    my ($keep, $den) = _split_denied(\@ok, $txs);
    my ($out, $row) = _report($keep, \@no, 'summary', $cwd, $den);
    $row->{denied_unread} = $unread if $unread;
    push @$out, "Approvals (other text of the section): \"$sec_text\" (if this limits, holds or ends an approval, ask first)" if $sec_text ne '' && $row->{checked};
    if (@unread) { push @$out, _unread_line(@unread); $row->{unread} = scalar @unread }
    return ($out, $row);
}

# _said_nothing(line) -> 1 for a line of the section that only says there is nothing (more), or a table's head.
sub _said_nothing {
    my $x = $_[0] =~ s/\A[\s*+|>~(-]+|[\s|*).]+\z//gr;
    return 1 if $x !~ /\w/ || $x =~ /\A(?:none|nothing|n\/a)(?: (?:yet|else|more|given|recorded|so far))?\z/i;
    return 1 if $x =~ /\A(?:there (?:are|is) )?no (?:other|more|further) (?:standing )?approvals?(?: (?:were |was |is |are )?(?:given|recorded|pending|needed|found))?\z/i;
    return $_[0] =~ /\A\s*\|/ && !grep { !/\A(?:ids?|words|quote|approval|action|targets?|scope|state|status|once|standing|answer|question|used|notes?|)\z/i } split /\s*[|\/]\s*/, $x;
}

# _split_denied(\@entries, [[transcript, sid]…]) -> (\@kept, \@denied): the entries whose action a
# refused call of one of those sessions covers (_denied over transcript::denied_calls) are denied.
sub _split_denied {
    my ($es, $txs) = @_;
    eval { require transcript; 1 } unless defined &transcript::denied_calls;
    return ($es, []) unless @{ $es || [] } && denied_enabled() && defined &transcript::denied_calls;
    my @keys;
    for my $t (@{ $txs || [] }) {
        my ($tp, $s) = @$t;
        next unless defined $tp && defined $s;
        push @keys, map { _deny_keys($_) } @{ transcript::denied_calls($tp, $s) || [] };
    }
    return ($es, []) unless @keys;
    my (@k, @d);
    for my $e (@$es) { if (_denied($e, \@keys) || ($e->{record} && _denied($e->{record}, \@keys))) { push @d, $e } else { push @k, $e } }
    return (\@k, \@d);
}

# _denied_unread([[transcript, sid]…]) -> the number of those sessions whose transcript cannot be
# read (no path, or no file): their refusals are unknown. A count on the row only; gates re-ask
# anyway, so it changes no line.
sub _denied_unread {
    my ($txs) = @_;
    return scalar grep { !defined $_->[0] || !-f $_->[0] } @{ $txs || [] };
}

sub _unread_line { return @_ ? 'Approvals (not read, re-ask): ' . join(', ', @_) . $ASK_FIRST : () }

# _heard_entry(entry of _heard_act) -> its item: the act as asked for, and each condition as written.
sub _heard_entry {
    my ($e) = @_;
    return _entry($e) . (defined $e->{seen} ? " (the summary saw $e->{seen})" : '') . _unmet($e);
}

# _unmet(entry) -> each condition of the question that the record leaves out, as written, and each that the summary adds.
sub _unmet { return join '', map { "; not before this is met: \"$_\"" } @{ $_[0]{conds} || [] }, @{ $_[0]{adds} || [] } }

# _noted(entry) -> what the summary's line adds, word for word, marked as its own.
sub _noted {
    my ($e) = @_;
    my $act = $e->{action} =~ /\bmerge\b/i ? 'merge' : 'push';
    my $by = sub { my ($by, $l, $if) = @_; return @{ $l || [] } ? "; $by: " . join(', ', map { "\"$_\"" } @$l) . " (if $if)" : '' };
    my $more = $by->('the question also said', $e->{also}, "the $act itself does this, ask first") . $by->('the user wrote later', $e->{later}, 'this limits, holds or ends the approval, ask first');
    my @n = @{ $e->{notes} || [] } or return $more;
    return '; the summary adds: ' . join(', ', map { "\"$_\"" } @n) . ' (if this limits, holds or ends the approval, ask first)' . $more;
}

# protected_line() -> the block's line that names the branches of the user's `protected_branches`; none
# without that setting. An entry the setting does not take (`!main`) protects nothing and is left out.
sub protected_line {
    my $r = eval { rc::settings() };
    my @b = settings::list(ref $r eq 'HASH' && ref $r->{values} eq 'HASH' ? $r->{values}{protected_branches} : undef);
    @b = map { $b[ $_->{at} - 1 ] } @{ skills::core::protected()->{globs} };
    return () unless @b;
    my ($t, $n) = ('', 0);
    for my $b (map { s/[^\x21-\x7e]+/?/gr } @b) { last if length($t) + length($b) > 200; $t .= ($n++ ? ', ' : '') . $b }
    $t .= ' and ' . (@b - $n) . ' more' if @b > $n;
    return ("Always ask before a push or merge to a branch in protected_branches, even when approved: $t");
}

sub _report {
    my ($ok, $no, $source, $cwd, $denied) = @_;
    $denied ||= [];
    my (@carry, @gate, %cls, %to);
    for my $e (@$ok) {
        my $c = classes($e, $cwd);
        if (defined $c->{gate} || ($e->{words} && $c->{loose})) { push @gate, $e; next }
        next if $e->{used} && !$e->{standing};
        push @carry, $e;
        $cls{$_} = 1 for @{ $c->{outward} };
        $to{$_} = 1 for @{ $c->{to} || [] };
    }
    require sha;
    my @full = grep { !$_->{words} } @carry;
    my @heard = grep { $_->{record} } @carry;
    my @words = grep { $_->{words} && !$_->{record} } @carry;
    my @out = ('Approvals (checked): ' . (@full ? join('; ', map { _entry($_) . _unmet($_) . _noted($_) } @full) : 'none'));
    push @out, "Approvals (checked words only; the target is the $source\'s: compare its present state before acting): "
        . join('; ', map { _entry($_) . _unmet($_) . _noted($_) } @words) if @words;
    push @out, "Approvals (checked words only; act read from the user's words or the question they answered, not from the $source, whose limits still hold: compare the target's present state before acting): "
        . join('; ', map { _heard_entry($_) . _noted($_) } @heard) if @heard;
    my $why = sub { my $m = classes($_[0], $cwd)->{mine}; @$m ? ' (' . join(', ', @$m) . (@$m > 1 ? ' are' : ' is') . ' in protected_branches)' : defined $_[0]{asks} ? " ($_[0]{asks})" : '' };
    push @out, 'Approvals (gate, re-ask): ' . join('; ', map { _entry($_) . $why->($_) } @gate) . $ASK_FIRST if @gate;
    push @out, 'Approvals (denied, re-ask): ' . join(', ', map { $_->{id} } @$denied) . $ASK_FIRST if @$denied;
    push @out, 'Approvals (unchecked, re-ask): ' . join(', ', map { $_->{id} . $why->($_) } @$no) . $ASK_FIRST if @$no;
    # The carried approvals by the origin of the row their
    # quote was found in (class words only, never text).
    return (\@out, { source => $source, checked => scalar(@carry), gate => scalar(@gate), unchecked => scalar(@$no),
                     (@$denied ? (denied => scalar @$denied) : ()),
                     (@words + @heard ? (words => @words + @heard) : ()),
                     # The shipped protected branches a carried push goes to, each with its remote
                     # (origin when the line names none), as hashes (0.1.27): the
                     # watcher takes a push to such a branch as approved only when it finds it here.
                     (%to ? (push_to => [ sort map { substr(sha::hex256($_), 0, 12) } keys %to ]) : ()),
                     classes => [ sort keys %cls ], (@carry ? (origins => _origin_counts(\@carry)) : ()) });
}

1;
