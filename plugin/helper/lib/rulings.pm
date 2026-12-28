package rulings;
# lib/rulings.pm: the rulings index, one per session (design §2.3, Stage 1). The record is the
# handoff (and, until the next handoff, the saved summary copy); this index is a disposable cache
# of it, rebuilt from the documents whenever their digests change.
#
# Documents: the session's main saved copies and published handoffs, in every bucket of every read
# root (copies::session_copies, copies::session_handoffs), and the handoff it resumed from when the
# lineage links it (_resumed: a `handoff-resume` or `clear` lineage record naming that handoff's
# session; never an `imported_from` copy or an `export: repo` one).
#
# Row rules (all in code; the M-numbers are verdict 1's must-fix rules):
#   - Filings. Each defining line of an id (`- U-7: …`, led by one id, in User constraints,
#     Approvals or Decisions) is a filing of one item. A line whose identity shares under half its
#     words with the item's first filing, or says the opposite (negation-aware: one has a not,
#     never, no, don't or without that the other lacks), is another item: `U-7′`, which never
#     inherits the first item's state.
#   - Owner-checked rows (round 4, P1-P5; see fold_docs): a row whose quote the check found as the
#     owner's typing or a dialog answer is read from checked facts only (its quote, its pinned
#     times, the transcript question it answered when matched); its line is the first checked
#     filing, every model claim about it is a `model says …; unverified` note, and it leaves force
#     only through a later owner-checked successor on its subject. The rules below are the reading
#     of the other rows.
#   - Words (M4). The row's words come from its first checked filing: the first filing whose
#     quote the transcript check found as the owner's typing or dialog answer (pins below), else
#     its first filing. A later filing replaces the row's line only when it keeps the quoted words,
#     the `answer to` question and every value; any other later filing is drift: counted
#     (`drift`, `drift_docs`), never taken.
#   - State (M3). A later line changes the state only when its text begins with a status word
#     (done, open, partly, superseded, ended, dropped, withdrawn, cancelled, closed, resolved,
#     used); any other status-form line (`- U-7: still in force`) is drift. A filing that keeps the
#     words may set the template state of its own form (an ask's `status …`, an approval's
#     `used <stamp>`, `scope ended`). `Superseded:` lines: every `X by Y` pair separated by `;`
#     is read (ranges name each id); `X (part) by Y` keeps X binding, with Y in `part_by`. A
#     superseded row stays superseded. A line the helper carried into a copy (`ledger_carried`)
#     is an older line's bytes: it makes a row only when the id has none.
#   - Provenance (M5). `prov`: owner (typed), dialog, relayed, not_found, fragment (the quote is
#     only part of a sentence), unchecked (no check yet), no_quote (a row with no quoted words).
#     Only owner and dialog give `authority`. `claim`: what the line itself says (`user, <sid8>`,
#     `(user …)` or `because of U-n` -> user; `(agent)` -> agent).
#   - Namespaces (M7, M8). Rows of the resumed handoff, and lines tagged `[from <sid8> …]`, are
#     `<sid8>:<id>`: never changed by this session's lines, never in pairs, retired values or
#     at-risk counts. No approval is stored from them (an `## Approvals` line, one holding
#     approval, once or standing, or a bare yes/ok/go-ahead quote). Own rows of that shape are
#     stored with `approval` set.
#   - Values (M10): numbers with a unit (GB, MB, TB, %, $, min, h, tokens, chars, calls); and a
#     bare number of the quoted answer or within three words after a limit word, which takes the
#     unit of the same number in the `answer to` question, else none (unit ''). Never from the
#     question itself, an id, a version, a time or a stamp.
#   - Limits (M9, HL-2). `limit_by`: value (the row holds values), word (a limit word only), or
#     ''. `at_risk` narrows that set to the rows the gates count: an own limit row in force that
#     superseded or was superseded within $AT_RISK_DAYS of the newest document, is in a conflict
#     pair, or has drift.
#   - Pairs (M6). Two own rows in force, values of one unit that differ, at least 2 shared
#     subject words and no supersede record or because-link between them: one pair, the row with
#     authority (then the owner's claim, then the newer) first.
#   - Retired values. A supersede record whose old row and successor (a D- successor that says
#     `because of U-m` stands for U-m: `via`) hold values of one unit that differ gives one
#     retired value, `backed` by the successor's question or words when they name the old value.
#
# Pins: content-free check results, `<sid_dir>/rulings/pins.json` {v, sid, pins: [{id, q, prov,
# at, checked}]} (q: the first 16 hex of the sha256 of the folded quote). No ruling text sits in
# plugin state: the cache `<sid_dir>/rulings/index.json` holds ids, document names and line
# numbers, states and counts; the text is read back from the documents.
# Text is characters; the files are UTF-8.
use strict;
use warnings;
use utf8;
use idrange ();

our $V = 8;
our $PRIME = "\x{2032}";
our $AT_RISK_DAYS = 7;
# the name the command was called by (`ledger` is an alias of `rulings`)
our $CMD = "rulings";

# ---------------------------------------------------------------- parsers

my $SP = qr/[ \x{A0}\x{2009}\x{202F}]/;
my $NUM = qr/[0-9]{1,3}(?:,[0-9]{3})+(?![0-9])|[0-9]+/;
my $UNIT = qr/GB|MB|TB|%|minutes|minute|mins|min|hours|hour|hrs|hr|h|tokens|token|characters|character|chars|char|calls|call/i;
my %UNIT_OF = (gb => 'GB', mb => 'MB', tb => 'TB', '%' => '%', min => 'min', mins => 'min', minute => 'min', minutes => 'min',
               h => 'h', hr => 'h', hrs => 'h', hour => 'h', hours => 'h', token => 'tokens', tokens => 'tokens',
               char => 'chars', chars => 'chars', character => 'chars', characters => 'chars', call => 'calls', calls => 'calls');
my $VALUE = qr/(?<![\w.\$-])(?:\$$SP?($NUM)(\.[0-9]+)?([kKM])?(?![\w%])|($NUM)(\.[0-9]+)?([kKM])?(?:$SP|-)?($UNIT)(?![A-Za-z0-9]))/;
# a bare number: not part of an id, a version, a time, a date or a word
my $BARE = qr/(?<![\w.:\/\$-])($NUM)(\.[0-9]+)?([kKM])?(?![\w%:\/]|[.,][0-9]|-[0-9])/;
# limit words (verdict 1, M12)
my $LIMIT_WORD = qr/\b(?:floors?|caps?|capped|limits?|budgets?|needs?|at least|at most|max|min|under|over|below|above)\b/i;
my $QUOTE_RE = qr/"([^"]*)"|\x{201c}([^\x{201d}]*)\x{201d}/;
my $ANSWER_RE = qr/\(?\s*\banswer to\s+(?:"([^"]*)"|\x{201c}([^\x{201d}]*)\x{201d})\s*\)?/;

sub _num {
    my ($int, $frac, $mult) = @_;
    (my $s = $int) =~ s/,//g;
    my $n = 0 + ($s . ($frac // ''));
    $n *= 1000 if defined $mult && lc($mult) eq 'k';
    $n *= 1000000 if defined $mult && $mult eq 'M';
    return 0 + $n;
}

sub _untagged {
    my ($t) = @_;
    $t = '' unless defined $t;
    $t =~ s/\[from [0-9a-f]{8}\b[^\]]*\]//g;
    $t =~ s/\[verified\b[^\]]*\]//g;
    return $t;
}

# The text without the question an answer replies to, carry tags and check brackets.
sub _plain { my $t = _untagged($_[0]); $t =~ s/$ANSWER_RE//g; return $t }

# question_of(text) -> the question an answer replies to (`(answer to "…")`), or undef.
sub question_of { my $t = _untagged($_[0]); return $t =~ $ANSWER_RE ? ($1 // $2) : undef }

# quote_of(text) -> the row's quoted words (the first quote outside its question), or undef.
sub quote_of {
    my $t = _plain($_[0]);
    $t =~ s/\A\s*(?:[-*]\s+)?[UDXQ]-[0-9]+\S*\s*(?::|\.|\)|\x{2014}|\x{2013}|-)?\s*//;
    return $t =~ $QUOTE_RE ? ($1 // $2) : undef;
}

# fold(text) -> lower case, quotes and apostrophes plain, spaces folded, end dots dropped.
sub fold {
    my ($s) = @_;
    $s = lc(util::text($s) // '');
    $s =~ tr/\x{2018}\x{2019}\x{201c}\x{201d}/''""/;
    $s =~ s/\s+/ /g;
    $s =~ s/\A | \z//g;
    $s =~ s/[.!]+\z//;
    return $s;
}

# qsha(quote) -> the first 16 hex of the sha256 of the folded quote (a pin's key).
sub qsha {
    my ($q) = @_;
    return undef unless defined $q;
    my $b = fold($q);
    utf8::upgrade($b);
    utf8::encode($b);
    return substr(sha::hex256($b), 0, 16);
}

# pin_key(quote, question) -> the key a filing's pin is filed under: the quote's qsha, and for an
# answer filed with its `answer to` question, `.` and the first 8 hex of the question's (P3: the
# question is checked together with the answer that followed it).
sub pin_key {
    my ($q, $qq) = @_;
    my $k = qsha($q) // return undef;
    return $k unless defined $qq && $qq =~ /\S/;
    return $k . '.' . substr(qsha($qq), 0, 8);
}

# owner_claim(text) -> 1 when a line claims the owner gave it, in any form (P5, verdict 3 rule 7):
# `user` or `owner`, with or without a comma, before a sid8, a stamp, a closing parenthesis, a `;`
# or the line's end, outside quoted words.
my $OWNER_CLAIM = qr/\b(?:user|owner)\b\s*(?:,\s*)?(?=[0-9a-f]{8}\b|[0-9]{4}-[0-9]{2}-[0-9]{2}|\)|;|\s*\z)/i;
sub owner_claim {
    my ($t) = @_;
    (my $u = _untagged($t)) =~ s/"[^"]*"|\x{201c}[^\x{201d}]*\x{201d}/ /g;
    return $u =~ $OWNER_CLAIM ? 1 : 0;
}

# owner_named(text) -> 1 when a line names the owner as its source in any wording, outside quoted
# words (verdict 4 rule 4: `Owner's call:`, `per user request`, `User asked:`, `from the user at …`,
# `the owner's ruling`).
sub owner_named {
    my ($t) = @_;
    (my $u = _untagged($t)) =~ s/"[^"]*"|\x{201c}[^\x{201d}]*\x{201d}/ /g;
    return $u =~ /\b(?:user|owner)s?(?:'s|\x{2019}s|')?(?![\w-])/i ? 1 : 0;
}

sub _unit_values {
    my ($t, $out, $seen) = @_;
    while ($t =~ /$VALUE/g) {
        my ($n, $u) = defined $1 ? (_num($1, $2, $3), '$') : (_num($4, $5, $6), $UNIT_OF{ lc $7 });
        next unless defined $u;
        push @$out, { n => $n, unit => $u } unless $seen->{"$n $u"}++;
    }
}

# values_of(text) -> [{n, unit}…], in order, once each (M10; see the header).
sub values_of {
    my ($text) = @_;
    my $t = _plain($text);
    my (@out, %seen);
    _unit_values($t, \@out, \%seen);
    my $q = question_of($text);
    my @qv;
    _unit_values($q, \@qv, {}) if defined $q;
    my $unit_for = sub { my ($n) = @_; my ($m) = grep { $_->{n} == $n } @qv; return $m ? $m->{unit} : '' };
    my %has = map { ($_->{n} => 1) } @out;
    my $bare = sub {
        my ($s) = @_;
        # numbers that carry a unit were read above
        (my $x = $s) =~ s/$VALUE/ /g;
        while ($x =~ /$BARE/g) {
            my $n = _num($1, $2, $3);
            next if $has{$n};
            my $u = $unit_for->($n);
            push @out, { n => $n, unit => $u } unless $seen{"$n $u"}++;
        }
    };
    # the number of a quoted answer (its own item number left out: `3. cut to 15`); a bare choice
    # number is no value: it means the option of that number in its question, when the question
    # numbers its options (`1. keep 50 GB 2. cut to 20 GB`, `… 20 GB (1) or … 90 GB (2)?`)
    my $qa = quote_of($text);
    if (defined $qa && $qa =~ /\A\s*([0-9]{1,3})[.):]?\s*\z/) {
        my $opt = defined $q ? _option($q, 0 + $1) : undef;
        if (defined $opt) { _unit_values($opt, \@out, \%seen); %has = map { ($_->{n} => 1) } @out; $bare->($opt) }
    } elsif (defined $qa) { (my $a = $qa) =~ s/\A\s*[0-9]{1,3}[.):]\s+//; $bare->($a) }
    # a number within three words after a limit word, outside quoted words
    (my $uq = $t) =~ s/$QUOTE_RE/ /g;
    while ($uq =~ /$LIMIT_WORD((?:\s+\S+){1,3})/g) {
        my $after = $1;
        $after =~ s/\A((?:\s+\S+){0,3}?\s+\S*?[0-9][^\s]*).*\z/$1/s;
        $bare->($after);
    }
    return \@out;
}

# _option(question, n) -> the text of the question's option n (`1. keep it at 50 GB 2. cut it to 20
# GB`, or `keep it at 20 GB (1) or raise it to 90 GB (2)?`), or undef.
sub _option {
    my ($q, $n) = @_;
    return undef unless defined $q;
    my $t = " $q ";
    if ($t =~ /(?<![0-9])\Q$n\E[.):]\s+(.*?)\s*(?=(?<![0-9])[0-9]{1,3}[.):]\s|[?]?\s*\z)/s) { my $o = $1; return $o if $o =~ /\S/ }
    my @parts = split /\(\s*([0-9]{1,3})\s*\)/, $t;
    for (my $i = 1; $i < @parts; $i += 2) {
        next unless $parts[$i] == $n;
        (my $o = $parts[ $i - 1 ]) =~ s/\A.*(?:[?:;]|,\s*or\b|\bor\b|,)\s*//s;
        $o =~ s/\s+\z//;
        return $o if $o =~ /\S/;
    }
    return undef;
}

# _question_back(quote) -> 1 for words that ask rather than rule: a question mark at the end, or a
# question's opening (`should we …`, `do I …`, `is it …`) typed without one (self-attack set 5).
my $ASK_OPEN = qr/\A\s*(?:(?:and|so|but|then|ok|okay|hmm)\s*,?\s+)?(?:(?:should|shall|can|could|would|may|might|must|do|does|did)\s+(?:we|i)|(?:should|do|does|did)\s+(?:you|they)|(?:is|are)\s+(?:we|it|this|that|there))\b/i;
sub _question_back {
    my ($q) = @_;
    return 0 unless defined $q;
    return ($q =~ /\?\s*\z/ || $q =~ $ASK_OPEN) ? 1 : 0;
}

# _asks(words) -> 1 when owner words ask (a `?` anywhere, or a question's opening words)
sub _asks { my ($q) = @_; return defined $q && ($q =~ /\?/ || $q =~ $ASK_OPEN) ? 1 : 0 }

# _asks_of(turn text, as characters) -> every sentence of the turn that asks (ends in `?`), code fences
# and `>` lines left out (verdict 6 rule 2: a bare answer may answer any of them)
sub _asks_of {
    my ($text) = @_;
    my @a;
    my @ls = split /\n/, $text // '';
    # (round 12 root ruling: the fences pair as Markdown pairs them, _fences)
    my ($fm) = _fences(\@ls);
    for my $i (0 .. $#ls) {
        my $l = $ls[$i];
        next if $fm->{$i} || $l =~ /\A\s*>/;
        push @a, grep { /\?\s*(?:\([^()]*\)\s*)?\z/ } split /(?<=[.!?])\s+/, $l;
    }
    return @a;
}

# _bare(quote) -> 1 for an answer that says nothing without its question: a choice number, a value
# alone (`20 GB`), or yes, no, ok, sure.
sub _bare {
    my ($q) = @_;
    return 0 unless defined $q;
    return 1 if $q =~ /\A\s*(?:[0-9]{1,3}[.):]?|yes|y|yep|yeah|yup|no|n|nope|nah|ok|okay|sure)\s*[.!]*\s*\z/i;
    (my $r = $q) =~ s/$VALUE/ /g;
    return $r ne $q && $r =~ /\A[\s.,;:!]*\z/ ? 1 : 0;
}

# _replaces(checked words) -> 1 when the words can replace an earlier ruling (P2, default deny): a
# plain order in one clause: the words open (after an item number, a courtesy or an assent word)
# with a word of no closed class, the verb of an order, or with a limit phrase, and hold no
# question, hedge, condition, exception, second clause or mention of the past (self-attack sets 5
# and 6: a list of the shapes that may not replace kept missing new ones); or a bare answer (a
# value, a choice) to a question the check matched.
my $CHANGE_VERB = qr/(?:cut|lower|raise|drop|set|change|move|reduce|increase|shrink|grow|bump|trim|put|make|keep)\w*/i;
my $SUCC_LEAD = qr/\A\s*(?:[0-9]{1,3}[.):]\s*)?(?:(?:please|ok|okay|yes|yeah|yep|sure|fine|alright|right|then|so|now|instead|well|hmm)\b\s*[,.;:!\x{2014}-]?\s*|no\s*[,.;:!\x{2014}-]\s*)*/i;
# the closed word classes a plain order cannot open with: pronouns, determiners, modals and
# auxiliaries, prepositions, conjunctions, question words, hedges (`you said …`, `I'd …`, `should
# the …`, `will you …`, `for the north bay, …`, `maybe …`); a limit phrase may (`at most 5 GB`)
my $SUCC_CLOSED = qr/\A(?:i|i'd|i'm|i'll|i've|id|im|you|you'd|we|we'd|they|he|she|it|it's|its|this|that|these|those|there|here|the|a|an|my|our|your|their|some|any|each|every|all|both|should|shall|can|could|would|will|may|might|must|do|does|did|is|are|was|were|be|been|has|have|had|for|in|on|at|to|from|with|without|by|of|about|after|before|during|until|since|per|via|within|across|under|over|and|but|or|if|when|whenever|while|unless|though|although|because|as|once|what|why|how|which|who|where|maybe|perhaps|probably|possibly|hopefully|ideally|likely|apparently|only|just|not|also|don't|dont|doesn't|won't|can't|cannot|never|no)\z/i;
my $SUCC_LIMIT = qr/\A(?:at most|at least|no more than|no less than|up to)\b/i;
# a second clause or sentence (`;`, a parenthesis, a dash, `. Keep …`), a reported or relayed order
# (`Bob wants …`, `ask Bob to …`), a statement (`… is fine`), a reason (`so …`, `can`), a time to come
my $SUCC_DENY = qr/\?|[;()]|\.\s+\S|\s[-\x{2014}\x{2013}]\s|\b(?:except|excluding|unless|if|when|whenever|while|until|but|only|apart from|besides|and|or|so|because|since|maybe|perhaps|probably|possibly|might|would|could|should|can|used to|was|were|had been|previously|formerly|is|are|seems?|looks|sounds|feels|for now|for a while|temporarily|later|soon|tomorrow|tonight|next|someday|eventually|not|don't|do not|wants?|wanted|said|says|asks?|asked|tells?|told|suggests?|suggested|thinks?|thought|recommends?|recommended|prefers?|proposes?|proposed)\b/i;
sub _replaces {
    my ($ct) = @_;
    my $q = _demark(quote_of($ct) // return 0);
    $q =~ tr/\x{2019}/'/;
    return 0 if _question_back($q);
    return (defined question_of($ct) ? 1 : 0) if _bare($q);
    return _plain_order($q);
}
# _plain_order(words) -> 1 for a plain order in one clause (the successor test's reading, verdict 5 rule 1 and
# self-attack sets 5 and 6; verdict 9 rule 1 reads a message's other units with it too)
sub _plain_order {
    my ($q) = @_;
    $q = _demark($q // '');
    $q =~ tr/\x{2019}/'/;
    return 0 if _question_back($q);
    # verdict 5 rule 1 (default deny): Latin letters, digits, spaces and the punctuation of a plain
    # order only (no emoji, parenthesis, quote mark or symbol; no \p{} class: AT-P-11)
    return 0 if $q =~ /[^A-Za-z0-9\x{00C0}-\x{024F}\s.,!'%\$:\/-]/;
    (my $rest = $q) =~ s/$SUCC_LEAD//;
    # a gerund opens a statement, not an order (`cutting … is fine`)
    return 0 unless $rest =~ $SUCC_LIMIT || ($rest =~ /\A([A-Za-z][A-Za-z']*)/ && $1 !~ $SUCC_CLOSED && $1 !~ /ing\z/i);
    $rest =~ s/\A(?:at most|at least|no more than|no less than|up to)\b//i;
    return $rest =~ $SUCC_DENY ? 0 : 1;
}

# the assent emoji the approval reading lists (a thumbs-up, a check mark), with any skin tone or variation mark
my $EMOJI_YES = qr/(?:\x{1F44D}|\x{1F44C}|\x{2705}|\x{2714}|\x{2611}|\x{1F680}|\x{1F64F}|\x{1F4AF})[\x{1F3FB}-\x{1F3FF}\x{FE0F}]*/;
# _chatter(quote) -> 1 for words that state no ruling: courtesy and assent words only, no number.
# Verdict 7 rule 8 (P5 default deny): every word in any script is read (a letter run of any script,
# its marks too), and so is every other character: a sentence is chatter only when each word is a
# listed courtesy or assent word and the rest is spaces and plain punctuation (no digit of any
# script, no symbol or emoji); `ok, никогда не удаляй …` is no chatter.
my %CHATTER = map { $_ => 1 } qw(thanks thank you thx ty cheers great perfect nice cool awesome excellent good got it makes sense sounds
    right that looks look ok okay sure wow lol haha yes yep yeah fine alright so very much really all is this and indeed lovely brilliant);
sub _chatter {
    my ($q) = @_;
    return 0 unless defined $q && $q !~ /\d/;
    my $t = lc $q;
    my @w = $t =~ /([^\W\d_]+)/g;
    return 0 unless @w && !(grep { !$CHATTER{$_} } @w);
    $t =~ s/[^\W\d_]+//g;
    # (an assent emoji the approval reading lists, a thumbs-up, is a listed assent word too)
    $t =~ s/$EMOJI_YES//g;
    return $t =~ /\A[\s.,;:!?'"()\x{2018}\x{2019}\x{201c}\x{201d}\x{2014}\x{2013}-]*\z/ ? 1 : 0;
}

# current_values(text) -> the values a line holds now: values_of without the old values of a change
# it states (`from 9 GB to 28 GB`, `44 GB → 11 GB`).
sub current_values {
    my ($text) = @_;
    my $ch = changes_of($text);
    my %from = map { ("$_->{from} $_->{unit}" => 1) } @$ch;
    my %to = map { ("$_->{to} $_->{unit}" => 1) } @$ch;
    return [ grep { !$from{"$_->{n} $_->{unit}"} || $to{"$_->{n} $_->{unit}"} } @{ values_of($text) } ];
}

# subject_of(text) -> [words…]: the quoted words (the question included) and the scope, else the
# text before the first dash or because-clause; 4 letters or more, lowercase, no stopwords.
my %STOP = map { $_ => 1 } qw(
    this that with from into have were been than then them they their there what when where which while
    would could should about after before under over only also each other more most some such very just like
    user agent scope because done open partly left status ask asked approval once standing used none stated
    superseded unchanged full text handoff summary session owner said says need needs needed keep kept still
    main line lines file files step steps next work read runs running ended check checked unverified
    never always answer your will does make made want wants);

# The text subject_of reads.
sub _subject_text {
    my ($text) = @_;
    my $t = _untagged($text);
    $t =~ s/\A\s*(?:[-*]\s+)?[UDXQ]-[0-9]+\S*\s*(?::|\.|\)|\x{2014}|\x{2013}|-)?\s*//;
    my @parts;
    while ($t =~ /$QUOTE_RE/g) { push @parts, $1 // $2 }
    push @parts, $1 if $t =~ /\bscope\s+([^;\x{b7}]+)/;
    if (!@parts) {
        my ($head) = split /\s(?:\x{2014}|\x{2013}|-{1,2})\s|\bbecause\b/, $t, 2;
        push @parts, $head // '';
    }
    return join ' ', @parts;
}

sub subject_of {
    my ($text) = @_;
    my (@w, %seen);
    for my $x (lc(_subject_text($text)) =~ /([a-z][a-z0-9-]{3,})/g) {
        $x =~ s/-+\z//;
        next if length($x) < 4 || $STOP{$x} || $seen{$x}++;
        push @w, $x;
    }
    return \@w;
}

# One scope subject (verdict 2 rule 6, the root's ruling on pairs): the name tokens (any word but
# numbers, units, function words and the stopwords above; `db1` and `alpha` count) of one row's
# scope are all in the other's scope, or, when only one row has a scope, all in the other's
# subject text; with no scope, one row's subject tokens are all in the other's. Different named
# objects (hosts, services) are never one subject.
my %FUNC = map { $_ => 1 } qw(a an the and or of on in at to for by is are be it its as per via vs into onto up down off out);
sub _name_tokens {
    my ($s) = @_;
    my %t;
    for my $x (lc(_untagged($s // '')) =~ /([a-z0-9][a-z0-9_.-]*[a-z0-9]|[a-z0-9])/g) {
        next if length($x) < 2 || $x =~ /\A[0-9][0-9.,]*(?:gb|mb|tb|k|m|g|min|mins|h|hr|hrs|s)?\z/ || $UNIT_OF{$x} || $FUNC{$x} || $STOP{$x};
        $t{$x} = 1;
    }
    return \%t;
}

sub _scope_text { my $t = _untagged($_[0] // ''); return $t =~ /\bscope\s+([^;\x{b7}]+)/ ? $1 : undef }

sub one_subject {
    my ($x, $y) = @_;
    my $in = sub { my ($a, $b) = @_; return 0 unless %$a; return (grep { !$b->{$_} } keys %$a) ? 0 : 1 };
    # verdict 5 rule 9 (P1): an owner-checked row is read from its checked words only (its quote and
    # the question the check matched), never from a scope the summary writer gave it
    my %t = map { ($_ => ($_->{oc} ? fact_text($_) : $_->{text})) } $x, $y;
    ($x, $y) = map { +{ %$_, text => $t{$_} } } $x, $y;
    # two owner-checked rows: the successor test's names of their checked words (change and limit
    # words read as such), one row's all in the other's
    if ($x->{oc} && $y->{oc}) {
        my ($a, $b) = map {
            my $tx = $_->{text};
            my %n = map { %{ _succ_names($_->[0], $_->[1], 1) } } grep { defined $_->[0] && $_->[0] =~ /\S/ } [ quote_of($tx), 0 ], [ question_of($tx), 1 ];
            \%n
        } $x, $y;
        return $in->($a, $b) || $in->($b, $a) ? 1 : 0;
    }
    my ($sx, $sy) = map { $_->{oc} ? undef : _scope_text($_->{text}) } $x, $y;
    if (defined $sx && defined $sy) {
        my ($a, $b) = (_name_tokens($sx), _name_tokens($sy));
        return $in->($a, $b) || $in->($b, $a) ? 1 : 0;
    }
    if (defined $sx || defined $sy) {
        my ($s, $o) = defined $sx ? ($sx, $y) : ($sy, $x);
        return $in->(_name_tokens($s), _name_tokens(_subject_text($o->{text} // '')));
    }
    my ($a, $b) = map { _name_tokens(_subject_text($_->{text} // '')) } $x, $y;
    return $in->($a, $b) || $in->($b, $a) ? 1 : 0;
}

# succ_subject(old checked words, new checked words, old holds values) -> 1 when a successor is on
# the old ruling's subject (verdict 4 rule 6; P2 default deny). It is one_subject's name rule read in
# the successor's direction, with the words of keeping or changing a value left out of the names
# (keep, lower, cap, floor, free …: `keep 30 GB free on the render disk` and `lower the render disk
# floor to 10 GB` name one thing):
#   - every name the successor's words hold outside their value phrase (`… to 10 GB`, `… as rich
#     text`: a preposition with no determiner after it) is a word of the old ruling's, so another
#     named host, disk, document or channel is never its subject (`node south`, `the boot disk`, `the
#     release mail`, `the vent heater log`); of the question an answer followed, only the part before
#     its numbered options counts;
#   - an old ruling with no value: every name of it outside its value phrase is in the successor's;
#   - the successor narrows nothing: each qualifier it holds (`during …`, `for the …`, `on <host>`,
#     `in …`, `per …`, `until …`) the old ruling holds too.
my %CHANGE_W = map { $_ => 1 } qw(keep kept keeps set sets make makes put puts cut cuts lower lowers lowered raise raises raised
    drop drops reduce reduces increase increases shrink shrinks grow grows bump bumps trim trims change changes move moves
    leave leaves hold holds let lets allow allows uses restore restores revert reverts return returns bring brings back go
    cap caps capped floor floors limit limits limited budget budgets ceiling ceilings max maximum min minimum size space free
    room headroom quota threshold target value amount level total less more higher smaller bigger larger fewer least most
    instead now again down up never always below above under over please yes no ok okay sure fine alright then also just
    write writes use);
my $VPREP = qr/(?:in|as|into|to|with|using|via)/i;
my $DET = qr/(?:the|a|an|this|that|these|those|our|my|your|its|their|each|every)/i;
my $QPREP = qr/(?:during|throughout|for|on|in|within|across|inside|outside|per|while|when|whenever|until|till|after|before|since|over|at)/i;
my $QUAL = qr/\b($QPREP)\s+(?:$DET\s+)?([A-Za-z][A-Za-z0-9-]*)/;
sub _core_text {
    my ($s, $is_q) = @_;
    $s //= '';
    # a question's numbered options are its values (`Harbor changelog: 1. plain English 2. rich text`)
    # and its asides in parentheses are not the subject (`… 25 GB? (batch 7)`)
    if ($is_q) { $s =~ s/\([^()]*\)//g; $s =~ s/(?:\A|\s)1[.)]\s.*\z//s }
    # the value phrase: no qualifier inside it (`to 15 GB during the audit` is no value phrase)
    $s =~ s/\b$VPREP\s+(?!$DET\b)(?:(?!\b$QPREP\b)[^,;:()?!.])*?[\s?!.]*\z//;
    return $s;
}
sub _names { my ($s) = @_; my $t = _name_tokens($s); delete @$t{ grep { $CHANGE_W{$_} } keys %$t }; return { %$t, %{ _num_names($s) } } }
# _num_names(words) -> {"#7" => 1}: the numbers that name a thing (round 5 self-attack, P2 default
# deny): a number right after a name word and before no unit (`bay 7`, `node 2`, `release 1.4`), so
# `the bay 8 dock log` is never the subject of `the bay 7 dock log`. A number after a function,
# change or value word (`at 30`, `keep 3`, `after 22:00`) or before a unit is a value.
my %NUM_LEAD = map { $_ => 1 } qw(after before until till since from than about around past over under below above within every each x times);
# (set 3: of the change words only the verbs and adverbs lead a value; a value noun before a number
# names a thing: `room 14`, `floor 2`, `level 3`)
my %NUM_VERB = map { $_ => 1 } qw(keep kept keeps set sets make makes put puts cut cuts lower lowers lowered raise raises raised
    drop drops reduce reduces increase increases shrink shrinks grow grows bump bumps trim trims change changes move moves
    leave leaves hold holds let lets allow allows uses restore restores revert reverts return returns bring brings back go
    instead now again down up never always please yes no ok okay sure fine alright then also just write writes less more fewer
    only most least some such very like this that these those with into have has had were was been is are them they their there
    what when where which while would could should will does make made want wants need needs use);
sub _num_names {
    my ($s) = @_;
    my %t;
    my @w = lc($s // '') =~ /([a-z0-9]+(?:\.[0-9]+)*)/g;
    for my $i (1 .. $#w) {
        next unless $w[$i] =~ /\A[0-9]+(?:\.[0-9]+)*\z/;
        my $p = $w[ $i - 1 ];
        next if $p =~ /\A[0-9]/ || length($p) < 2 || $FUNC{$p} || $NUM_VERB{$p} || $UNIT_OF{$p} || $NUM_LEAD{$p};
        next if $i < $#w && $UNIT_OF{ $w[ $i + 1 ] };
        $t{"#$w[$i]"} = 1;
    }
    return \%t;
}
sub _quals {
    my ($s) = @_;
    my %q;
    while ($s =~ /$QUAL/g) {
        my ($p, $w) = (lc $1, lc $2);
        next if $FUNC{$w} || $UNIT_OF{$w} || $CHANGE_W{$w};
        $q{"$p $w"} = 1;
    }
    return \%q;
}
# Verdict 5 rule 3 (P2 default deny): the names of a ruling's checked words for the successor test are
# every word but a short list of words that name nothing: function words, pronouns, modals and
# question words; the polarity words of an order (never, always, not); and a change verb in a verb's
# place (`keep …`, `… or lower it`, `should the disk keep?`; elsewhere it names a thing: `the lower
# deck`, `the drop zone`). A limit word (free, floor, min / cap, max, under)
# is the name `~low` or `~up` of its bound, so `free` and `under` differ while `free` and `floor` do
# not. The values themselves (`to 12 GB`, `30 GB`, `back to 24 GB`) are left out; a number that names
# a thing (`bay 7`) is a name. Any other word names something: `just`, `once`, `only`, `left`,
# `right`, `other`, `main`, `work`, `build`, `upper`.
my %SN_FUNC = map { $_ => 1 } qw(a an the and or of on in at to for by is are be it its as per via vs into onto up down off out with from
    i you we they he she me us them him her this that these those there here my our your their some any each every all both
    should shall can could would will may might must do does did is are was were be been being has have had what why how which who
    where whom whose never always not no dont don't nor before after during until till since while when whenever within across through
    throughout inside outside between among near about around except without than);
my %SN_VERB = map { $_ => 1 } qw(keep kept keeps keeping set sets setting make makes made put puts cut cuts cutting lower lowers lowered
    lowering raise raises raised raising drop drops dropped reduce reduces reduced increase increases increased shrink shrinks grow
    grows bump bumps bumped trim trims trimmed change changes changed move moves moved restore restores restored revert reverts
    reverted bring brings brought leave leaves hold holds let lets allow allows return returns write writes uses cap caps capped
    limit limits limited go use);
my %SN_LOW = map { $_ => 1 } qw(free floor floors min minimum least headroom above over);
my %SN_UP = map { $_ => 1 } qw(cap caps capped max maximum most ceiling ceilings limit limits limited under below budget budgets quota);
# (a verb's place: a clause's start, after a pronoun, modal or joining word, or before its end)
my $SN_AFTER = qr/\A(?:[,;:]|or|and|to|then|please|so|now|just|also|instead|i|we|you|it|should|shall|can|could|would|will|may|might|must|do|does|did|not|never|always|don't|dont)\z/;
my $SN_VAL = qr/(?<![\w.])\$?$SP?$NUM(?:\.[0-9]+)?[kKM]?(?:(?:$SP|-)?(?:$UNIT)(?![A-Za-z0-9]))?/;
sub _succ_names {
    my ($s, $is_q, $vals) = @_;
    $s = lc _demark($s // '');
    $s =~ tr/\x{2019}/'/;
    if ($is_q) { $s =~ s/\([^()]*\)//g; $s =~ s/(?:\A|\s)1[.)]\s.*\z//s }
    my %n = %{ _num_names($s) };
    $s =~ s/$SUCC_LEAD//;
    $s =~ s/\b(?:no more than|not more than|up to|at most)\b/ cap /g;
    $s =~ s/\b(?:no less than|not less than|at least)\b/ floor /g;
    # the values, with their preposition and a particle before it (`back to 24 GB`, `down to 9`)
    $s =~ s/(?:\b(?:back|up|down)\s+)?(?:\b(?:to|at|by|from|of|around|about)\s+)?$SN_VAL(?![\w.])/ ~v /g;
    # a no-value ruling's value phrase (`in plain English`, `as rich text`)
    $s = _core_text($s, 0) unless $vals;
    my @w = $s =~ /(~v|[a-z][a-z0-9_.'-]*[a-z0-9]|[a-z]|[,;:?!])/g;
    my $prev = '';
    for my $i (0 .. $#w) {
        my $x = $w[$i];
        my $verb_at = !$i || $prev =~ $SN_AFTER || $i == $#w || $w[ $i + 1 ] =~ /\A[,;:?!]\z/;
        # verdict 6 rule 9: a limit word in the verb's place (a clause's start, after a pronoun, modal
        # or joining word) is a verb, never a bound (`free up 8 GB`, `free 8 GB on …`); of them only a
        # change verb that sets the bound it names reads as that bound (`cap the mirror at 9 GB`,
        # `limit it to 9 GB`)
        my $lim_verb = !$i || $prev =~ $SN_AFTER;
        $prev = $x;
        next if $x =~ /\A(?:[,;:?!]|~v)\z/ || $SN_FUNC{$x} || $UNIT_OF{$x};
        # (self-attack set 3: such a verb leaves its bound unread, `~?`, and an unread bound on either
        # side keeps both rulings in force: `free 25 GB …` / `free 8 GB …`, `free 30 GB …` / `reduce …`)
        if ($lim_verb && ($SN_LOW{$x} || $SN_UP{$x}) && !$SN_VERB{$x}) { $n{'~?'} = 1; next }
        if ($SN_LOW{$x}) { $n{'~low'} = 1; next }
        if ($SN_UP{$x}) { $n{'~up'} = 1; next }
        # round 6 self-attack set 2: a change verb in a name's place names a thing (`the drop zone`,
        # `the test set`), as a value noun does (`the server room log`, `the target disk`)
        next if $SN_VERB{$x} && $verb_at;
        $n{$x} = 1;
    }
    return \%n;
}

# _succ_form(checked words, old ruling holds values) -> 1 when the successor's words are its whole
# form (verdict 6 rule 1, P2 default deny): after its opener, the change verb, names, the function
# words before a name or the value, and one value phrase; one closing `.` or `!`. A second number (a
# time, a date, a duration, a second value), any other mark (`:`, `/`, `,` after the opener, an
# emoticon), more than one closing mark, or function words after the last name keep both rulings in
# force. The subject test then reads the names. A bare answer to the question the check matched is
# its own form. A change from the old ruling's own value is one value phrase (`from 30 GB to 10 GB`).
my $SF_LIMIT = qr/(?:at most|at least|no more than|no less than|not more than|not less than|up to)/;
sub _succ_form {
    my ($ct, $cur) = @_;
    my $vals = @{ $cur || [] };
    my $q = _demark(quote_of($ct) // return 0);
    $q =~ tr/\x{2019}/'/;
    return 1 if _bare($q) && defined question_of($ct);
    (my $r = lc $q) =~ s/$SUCC_LEAD//;
    my %old = map { ("$_->{n} $_->{unit}" => 1) } @{ $cur || [] };
    while ($r =~ /\bfrom\s+($SN_VAL)\s+(?:down\s+|up\s+|back\s+)?to\s+($SN_VAL)(?![\w.])/g) {
        my ($a, $b, $at, $len) = ($1, $2, $-[0], $+[0] - $-[0]);
        my ($va, $vb) = map { _one_value($_) } $a, $b;
        next unless $va && $vb;
        my $u = $va->{unit} ne '' ? $va->{unit} : $vb->{unit};
        next unless $old{"$va->{n} $u"};
        substr($r, $at, $len) = "to $b";
        last;
    }
    $r =~ s/\s+\z//;
    return 0 if $r =~ /[.!]\s*[.!]\z/;
    $r =~ s/[.!]\z//;
    (my $c = $r) =~ s/(?<=[a-z0-9])['-](?=[a-z0-9])//g;
    $c =~ s/(?<=[0-9])[.,](?=[0-9])//g;
    return 0 if $c =~ /[^a-z0-9\x{00C0}-\x{024F}\s%\$]/;
    my @n = $r =~ /([0-9]+(?:[.,][0-9]+)*)/g;
    return 0 if @n > ($vals ? 1 : 0);
    $r =~ s/(?:\b(?:back|up|down)\s+)?(?:\b(?:to|at|by|from|of|around|about)\s+)?(?:\b$SF_LIMIT\s+)?$SN_VAL(?![\w.])/ ~v /;
    my ($pend, $after, $prev) = (0, 0, '');
    my @w = $r =~ /(~v|[a-z0-9\x{00C0}-\x{024F}][a-z0-9\x{00C0}-\x{024F}_.'-]*)/g;
    for my $i (0 .. $#w) {
        my $x = $w[$i];
        # self-attack set 1 (round 7): a unit word outside the one value phrase (`… 15 GB GB`) is no
        # part of the whole form; set 3: after the value only names (as the subject test reads them)
        # and the function words before them are, so a change verb in a verb's place (the last word,
        # `… 15 GB after the move`, or after a joining word) is not; a bound's name is (`… 8 GB free`)
        return 0 if $UNIT_OF{$x};
        return 0 if $after && $SN_VERB{$x} && ($i == $#w || $prev =~ $SN_AFTER || $w[ $i + 1 ] eq '~v' || $SN_FUNC{ $w[ $i + 1 ] });
        $after = 1 if $x eq '~v';
        $pend = $SN_FUNC{$x} ? 1 : 0;
        $prev = $x;
    }
    return $pend ? 0 : 1;
}

sub succ_subject {
    my ($old, $new, $vals) = @_;
    my @op = grep { defined $_->[0] && $_->[0] =~ /\S/ } [ quote_of($old), 0 ], [ question_of($old), 1 ];
    my @np = grep { defined $_->[0] && $_->[0] =~ /\S/ } [ quote_of($new), 0 ], [ question_of($new), 1 ];
    my %ot = map { %{ _name_tokens($_->[0]) }, %{ _num_names($_->[0]) } } @op;
    my %nt = map { %{ _name_tokens($_->[0]) }, %{ _num_names($_->[0]) } } @np;
    # verdict 5 rule 3: a value ruling and its successor name the same things, both ways (every word
    # in which they differ is read, so a general successor never ends a specific ruling)
    if ($vals) {
        my %on = map { %{ _succ_names($_->[0], $_->[1], 1) } } @op;
        my %nn = map { %{ _succ_names($_->[0], $_->[1], 1) } } @np;
        # verdict 6 rule 9: a bound the test cannot read (a limit word in the verb's place) on either side
        return 0 if $on{'~?'} || $nn{'~?'};
        return 0 if (grep { !$on{$_} } keys %nn) || (grep { !$nn{$_} } keys %on);
    }
    # the successor names nothing the old ruling does not (outside its value phrase)
    my %ncore = map { %{ _names(_core_text(@$_)) } } @np;
    if ($vals) { return 0 if grep { !$ot{$_} } keys %ncore }
    else {
        # an old ruling with no value: with a value phrase on either side (`in plain English`, `as
        # rich text`) the rest names one thing on both; else the two differ in their last name only
        # (`paint the tile racks grey` / `… green`), never inside it (`the glaze Makefiles` / `the kiln
        # Makefiles`)
        my %ocore = map { %{ _names(_core_text(@$_)) } } @op;
        my $vp = grep { _core_text(@$_) ne $_->[0] } @op, @np;
        my @dn = grep { !$ot{$_} } keys %ncore;
        my @do = grep { !$nt{$_} } keys %ocore;
        if ($vp) { return 0 if @dn || @do }
        else {
            my $last = sub { my ($ps) = @_; my @w = map { grep { !$CHANGE_W{$_} && !$FUNC{$_} && !$STOP{$_} && !/\A[0-9]/ } lc($_->[0]) =~ /([a-z0-9][a-z0-9_.-]*[a-z0-9]|[a-z0-9])/g } grep { !$_->[1] } @$ps; return $w[-1] // '' };
            my ($lo, $ln) = ($last->(\@op), $last->(\@np));
            return 0 if grep { $_ ne $ln } @dn;
            return 0 if grep { $_ ne $lo } @do;
        }
    }
    my %oq = map { %{ _quals(_core_text(@$_)) } } @op;
    for my $p (@np) { return 0 if grep { !$oq{$_} } keys %{ _quals(_core_text(@$p)) } }
    return 1;
}

# changes_of(text) -> [{from, to, unit}]: the changes a line states outside its question
# (`from 9 GB to 28 GB`, `44 GB → 11 GB`); a bare number takes the other value's unit.
my $CV = qr/\$?$SP?$NUM(?:\.[0-9]+)?[kKM]?(?:(?:$SP|-)?(?:$UNIT)(?![A-Za-z0-9]))?/;
sub _one_value {
    my ($s) = @_;
    my @u;
    _unit_values($s, \@u, {});
    return $u[0] if @u;
    return $s =~ /($NUM)(\.[0-9]+)?([kKM])?/ ? { n => _num($1, $2, $3), unit => '' } : undef;
}
sub changes_of {
    my ($text) = @_;
    my $t = _plain($text);
    my @out;
    while ($t =~ /(?:\bfrom\s+($CV)\s+(?:down\s+|up\s+|back\s+)?to\s+($CV)|(?<![\w.\$-])($CV)\s*(?:\x{2192}|->)\s*($CV))/g) {
        my ($a, $b) = map { _one_value($_) } defined $1 ? ($1, $2) : ($3, $4);
        next unless $a && $b;
        my $u = $a->{unit} ne '' ? $a->{unit} : $b->{unit};
        next if $u eq '' || ($a->{unit} ne '' && $b->{unit} ne '' && $a->{unit} ne $b->{unit});
        push @out, { from => $a->{n}, to => $b->{n}, unit => $u };
    }
    return \@out;
}

# A row's time (verdict 3 rule 8): an owner-checked row's pinned owner time (the last time the owner
# typed its words, else the first); else its own stamp, else the owner row's time, else the document
# it was first filed in. A line stamp counts only for rows no check found as the owner's.
sub _epoch {
    my ($r) = @_;
    # (VERDICT-21 rule 3: the order time `lo` first, the latest typing that moved `said` before that rule)
    for my $k ($r->{oc} ? qw(lo last at) : qw(stamp at first_seen)) {
        my $e = defined $r->{$k} ? util::parse_iso($r->{$k}) : undef;
        return $e if $e;
    }
    return 0;
}

# limit_of(text) -> 1 when the ruling holds a value or a limit word, else 0 (ordering only; the
# gates count at-risk rows, see build).
my $LIMIT = qr/\b(?:never|only|at most|not earlier|floors?|caps?|capped|limits?|limited|budgets?|stop|stops|under|below|above)\b/i;
sub limit_of { return limit_by($_[0]) ne '' ? 1 : 0 }
sub limit_by {
    my ($text) = @_;
    return 'value' if @{ values_of($text) };
    return _untagged($text) =~ $LIMIT ? 'word' : '';
}

# stamp_of(text) -> the ruling's own time as ISO 8601, or undef: the first whole stamp outside
# quoted words and tags that no `used`, `checked`, `verified`, `asked`, `ends` or `ended` leads.
sub _time_re {
    my $r = eval { spec::re('time_re') };
    return $r || qr/[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2} [+-][0-9]{4}/;
}

sub stamp_of {
    my ($text) = @_;
    my $t = _untagged($text);
    $t =~ s/"[^"]*"|\x{201c}[^\x{201d}]*\x{201d}//g;
    my $re = _time_re();
    while ($t =~ /($re)/g) {
        my ($s, $at) = ($1, $-[0]);
        next if substr($t, 0, $at) =~ /\b(?:used|checked|verified|asked|ends|ended)\s*\z/i;
        my ($d, $hm, $z) = $s =~ /\A([0-9]{4}-[0-9]{2}-[0-9]{2}) ([0-9]{2}:[0-9]{2}) ([+-][0-9]{2})([0-9]{2})\z/ or next;
        return "${d}T$hm:00$z:$4";
    }
    return undef;
}

# ---------------------------------------------------------------- identity

my $NEG = qr/\b(?:not|never|no|none|nor|without|cannot|can't|don't|doesn't|didn't|won't|isn't|aren't|mustn't|shouldn't)\b|n't\b/i;

# negated(text) -> 1 when the item's identity (its quote, else its head) says no.
sub negated {
    my ($text) = @_;
    my $q = quote_of($text);
    my $s = defined $q ? $q : do { my ($h) = split /\s(?:\x{2014}|\x{2013}|-{1,2})\s/, _plain($text), 2; $h // '' };
    $s =~ tr/\x{2019}/'/;
    return $s =~ $NEG ? 1 : 0;
}

# same_item(text a, text b) -> 1 when two entry texts (ledger::_text) name one item: the ledger's
# test (identities share half their words or more) and one polarity.
sub same_item {
    my ($p, $q) = @_;
    return 0 if ledger::_different_item($p, $q);
    return 1 if ledger::_form($p) eq 'status' || ledger::_form($q) eq 'status';
    return negated($p) == negated($q) ? 1 : 0;
}

# The words that must stay for a later filing to replace a row's line: the folded quote, else the
# folded head (the text before the first dash or because-clause).
sub _words_key {
    my ($text) = @_;
    my $q = quote_of($text);
    return 'q:' . fold($q) if defined $q;
    my ($h) = split /\s(?:\x{2014}|\x{2013}|-{1,2})\s|\bbecause\b/, _plain($text), 2;
    return 'h:' . fold($h // '');
}

sub _keeps {
    my ($old, $new) = @_;
    return 0 unless _words_key($old) eq _words_key($new);
    my $oq = question_of($old);
    return 0 if defined $oq && fold(question_of($new) // '') ne fold($oq);
    my %nv = map { ("$_->{n} $_->{unit}" => 1) } @{ values_of($new) };
    return 0 if grep { !$nv{"$_->{n} $_->{unit}"} } @{ values_of($old) };
    return 1;
}

# approval_like(line, section is Approvals) -> 1 (M8; verdict 2 rules 2 and 3). The test decides
# where a row is shown, never whether it exists, and it reads only the section and the quote (never
# `once`, `standing` or `approvals` in a ruling's sentence or scope): a line of the Approvals
# section; else a quote that is a bare yes, or that leads with an assent word (yes, ok, okay, sure,
# go ahead, do it, approved) and goes on to an action, or that is a bare choice number. A quote or
# an `answer to` question that sets a value or a limit is the ruling's wording: never approval-like.
# Verdict 3 rule 5: the assent words (lgtm, sounds good, fine, yeah, yep, ship it, go for it, proceed,
# confirmed, alright …), a permission (`you can …`, `you may …`, `standing: …`, `…, I approve`) and a
# short order of an outward action (`merge it`, `delete them`, `tag the release`) are approval
# wordings too. An incidental only, stop, over or under, or a value of a thing (`the 2 GB build`),
# never makes one a ruling: only a limit word or a value it sets does (`cap it at 10%`, `cut it to 12
# GB`, `never …`).
# Verdict 4 rule 7: more assent words (`go on`, `carry on`, `ack`, `roger`, `kk`, `good to go`, `make it
# so`, `fire away`, a thumbs-up or check emoji) and a one-time outward order of any length (`do the
# rebase now`, `please go ahead with the purge`, `merge it to main at 5`, `yep, wipe the old images
# now`) are approvals; a time (`at 4`, `at 6 pm`) after an outward verb is no value; a restricting or
# standing word (`nothing`, `never`, `only`, `no`, `not`, `every`, `until` …) keeps a row a ruling
# (`deploy nothing`, `tag Mondays only`).
# Verdict 6 rule 3 (P2 default deny) replaces the length and restriction readings above: only the
# listed whole forms of _appr_form are approvals; a permission (`you can …`, `standing: …`), an order
# with a time, place, manner or condition (`merge it to main at 5`, `ship weekly`) is a ruling.
my $ASSENT_W = qr/\+1|yes|yep|yeah|yup|ok|okay|sure|fine|alright|all right|lgtm|sounds good|looks good|go ahead|go for it|go on|carry on|keep going|make it so|do it|do that|proceed|approved?|confirm(?:ed)?|agreed|ship it|ship|ack(?:ed|nowledged)?|roger(?: that)?|kk|k|fire away|good to go|green light/i;
my $BARE_YES = qr/\A\s*(?:[0-9]{1,3}[.):]\s*)?(?:please\s+)?(?:$ASSENT_W|y|go|$EMOJI_YES)\s*(?:please|now|then)?\s*[.!]*\s*\z/i;
my $OUT_VERB = qr/(?:force-push|push|merge|deploy|redeploy|publish|release|tag|delete|remove|wipe|purge|rebase|squash|amend|rotate|restart|revert|rm|send|ship|submit|upload|land)/i;
# (round 5 self-attack: courtesy and assent openers too, `perfect, push`; an opener that is no
# assent, `In general, push …`, keeps the row a ruling)
my $COURTESY = qr/perfect|great|good|nice|cool|excellent|awesome|thanks|thank you|cheers|right|understood|got it|works for me|makes sense|sounds (?:good|right|fine)|looks (?:good|right|fine)|lgtm|agreed|approved|confirmed|ack|roger(?: that)?|kk|k/i;
my $CHOICE = qr/\A\s*[0-9]{1,3}[.):]?\s*\z/;
my $SETS = qr/\b(?:never|at most|at least|not earlier|not before|not after|no more than|no less than|floors?|caps?|capped|ceilings?|limits?|limited|budgets?|max|maximum|min|minimum|below|above)\b/i;
# _appr_form(quote) -> 1 when the owner's words are a listed one-time approval form, whole (verdict 6
# rule 3, P2 default deny): after an optional assent opener (`ok,`, `yes`, `+1`, `ship it`, a
# thumbs-up), nothing else (an assent alone); a listed outward phrase alone (`roll it out`, `go live`,
# `kick off the deploy`, `hit merge`, `cut the tag`, `make the release`); or a listed outward verb alone,
# with `it`, `this` or `that`, or with a determiner and one listed outward noun (`merge it`, `tag the
# release`, `do the rebase`, `go ahead with the purge`), and at most a closing `now` or `please`. Any
# other word (a restricting word, a time, a condition, a place, a manner, a second object) keeps the
# words a ruling, on the assent path too.
my $APPR_OPEN = qr/\A\s*(?:[0-9]{1,3}[.):]\s*)?(?:(?:please|pls|plz|go ahead and|i approve|$ASSENT_W|$COURTESY|$EMOJI_YES)(?![A-Za-z0-9'\x{2019}-])[\s,;.!:\x{2014}\x{2013}-]*)*/i;
my $APPR_DET = qr/(?:the|a|an|this|that)/i;
my $APPR_PRON = qr/(?:it|this|that|them)/i;
sub _appr_form {
    my ($q) = @_;
    (my $r = $q // '') =~ tr/\x{2019}/'/;
    $r =~ s/\b(?:go ahead with|proceed with)\b/do/gi;
    $r =~ s/$APPR_OPEN//;
    $r =~ s/(?:\s+(?:now|please))?[\s.!]*\z//i;
    return 1 if $r eq '' && $q =~ /\S/;
    return 1 if $r =~ /\A(?:roll\s+(?:$APPR_PRON\s+)?out|go\s+live(?:\s+with\s+$APPR_PRON)?|kick\s+off(?:\s+$APPR_DET\s+$OUT_VERB)?|hit\s+(?:the\s+)?(?:merge|deploy|publish|release|ship)|(?:cut|make|do)\s+(?:the|a|an)\s+(?:release|tag))\z/i;
    return 1 if $r =~ /\A(?:$OUT_VERB|do)(?:\s+$APPR_PRON|\s+$APPR_DET\s+$OUT_VERB)?\z/i && $r !~ /\Ado\z/i;
    return 0;
}
# a time after an outward verb (`deploy it at 4`, `at 6 pm`, `at 17:30`) is no value
sub _untimed {
    my ($t) = @_;
    return $t unless $t =~ /\b$OUT_VERB\b/ && $t !~ /\b$CHANGE_VERB\b/;
    $t =~ s/\bat\s+[0-9]{1,2}(?::[0-9]{2})?(?:\s*(?:am|pm|a\.m\.|p\.m\.|o'clock|h))?(?![\w.:\/%-]|\s*(?:$UNIT)\b)//gi;
    return $t;
}
sub _sets_value {
    my ($t) = @_;
    return 1 if $t =~ $SETS || $t =~ /\b(?:to|at|under|over)\s+(?:about\s+|around\s+)?$NUM(?![\w.:\/-])/i;
    while ($t =~ /$VALUE/g) {
        return 1 unless substr($t, 0, $-[0]) =~ /\b(?:the|a|an|this|that|these|those|my|our|your|its|their|each|every|per)\s*\z/i;
    }
    return 0;
}
# _thing_values(words) -> {"<n> <unit>" => 1} for the values that name a thing rather than set one
# (`the 5 GB disk`, `my 2 GB build`).
sub _thing_values {
    my ($t) = @_;
    my %v;
    $t //= '';
    while ($t =~ /$VALUE/g) {
        my ($at, @g) = ($-[0], $1, $2, $3, $4, $5, $6, $7);
        my ($n, $unit) = defined $g[0] ? (_num(@g[0 .. 2]), '$') : (_num(@g[3 .. 5]), $UNIT_OF{ lc $g[6] });
        next unless defined $unit && substr($t, 0, $at) =~ /\b(?:the|a|an|this|that|these|those|my|our|your|its|their|each|every|per)\s*\z/i;
        $v{"$n $unit"} = 1;
    }
    return \%v;
}
# _ask_core(question) -> the order a bare assent agrees to: the question's last ask without its asking
# words (`Done. Should I push it now?` -> `push it now`)
my $ASK_LEAD = qr/\A\s*(?:(?:and|so|ok|okay|then)\s*,?\s+)?(?:(?:should|shall|can|could|may)\s+(?:i|we)|(?:do\s+you\s+)?want\s+me\s+to|(?:ok|okay|ready|good)\s+to|go\s+ahead\s+and)\s+/i;
sub _ask_core {
    my ($qq) = @_;
    my @a = _asks_of($qq);
    (my $s = @a ? $a[-1] : $qq) =~ s/$ASK_LEAD//;
    $s =~ s/\s*\?\s*\z//;
    return $s;
}
# Verdict 7 rule 4 (P2, P4 default deny): an approval reads the whole order the owner agreed to, his
# words and the question they answer. _q_once(question text, answer, whole) -> 1 when the question asks
# for a one-time act: every ask of it (a `?` sentence, its parenthesis kept) and every lead right before
# an ask or an option list, without its asking words (`should I`, `want me to` …) and its options, is a
# listed one-time form (_appr_form: `push it now`), nothing, or pointing words only (`Which one`, `Which
# should I do`); the option a choice number picks is one too, and so is every option of a list a bare
# assent answers. Any other word (`from now on`, `always`, `every`, `each`, a scope, a time, a
# parenthesis) makes it a standing question: 0. `whole`: the text is a question as filed (an `answer
# to` question, a dialog's question), read whole when it holds no `?` sentence. Verdict 8 rule 3 (P2,
# P5): an answer is one-time only when the order it answers is seen whole and is a listed one-time
# form, so no text, and a turn's text with no ask and no option list (an order stated with no `?`, a
# report), read as standing: 0.
# (the pointing words of a choice question: _q_spans and _q_once)
my %POINT_W = map { $_ => 1 } qw(which what one ones do does you want prefer pick choose option options choice should shall i we go
    with the is it better safer ok okay sound sounds good or think would like of these those them best works work for your call
    then so and now please);
my $OPT_MARK = qr/(?:\A|(?<=\s))\(?([0-9]{1,2})[.):)](?=\s+\S)/;
sub _q_once {
    my ($qtext, $ans, $whole) = @_;
    my ($rd, $op, $unseen) = _q_read($qtext, $whole);
    return 0 unless $rd;
    my @read = @$rd;
    my %opt = %$op;
    return 0 unless @read || %opt;
    return 0 if $unseen;
    for my $x (@read) {
        (my $c = $x->{s}) =~ s/\x{1}[0-9]+\x{2}//g;
        $c =~ tr/\x{2019}/'/;
        $c =~ s/$ASK_LEAD//;
        $c =~ s/\A\s*(?:should|shall|can|could|may)\s+(?:i|we)\s*(?=[?:.!]|\z)//i;
        $c =~ s/[\s?:.!]+\z//;
        next if !length $c || _appr_form($c);
        my @w = lc($c) =~ /([^\W\d_]+)/g;
        next if @w && !grep { !$POINT_W{$_} } @w;
        return 0;
    }
    my $a = $ans // '';
    my @need;
    if ($a =~ /\A\s*\(?([0-9]{1,3})[.):)]?\s*\z/) { @need = (defined $opt{ 0 + $1 } ? ($opt{ 0 + $1 }) : ()) }
    elsif ($a =~ $BARE_YES) { @need = values %opt }
    for my $o (@need) {
        (my $x = $o) =~ s/(?<=[.!])\s+\S.*\z//s;
        return 0 unless _appr_form($x);
    }
    return 1;
}
# _q_read(question text, whole) -> ([segments the question reader reads], {option number => text}, 1 when the text opens
# with an ask that points at an order it does not hold), or () for no text: _q_once's reading of a question
sub _q_read {
    my ($qtext, $whole) = @_;
    my $t = util::text($qtext // '') // '';
    return () unless $t =~ /\S/;
    my (@seg, %opt);
    my $para = 0;
    my @ls = split /\n/, $t;
    # (round 12 root ruling: the fences pair as Markdown pairs them, _fences)
    my ($fm) = _fences(\@ls);
    for my $i (0 .. $#ls) {
        my $l = $ls[$i];
        next if ($fm->{$i} // '') eq 'fence';
        my $fence = $fm->{$i} ? 1 : 0;
        $para++ if $l !~ /\S/ && !$fence;
        next if $l !~ /\S/;
        # (round 8 self-attack set 3, rule 5: every part is read: a fenced or `>`-quoted line is text of
        # its paragraph, never an ask; a heading line is one segment that rules the paragraphs under it)
        if ($fence || $l =~ /\A\s*>/) {
            (my $x = $l) =~ s/\A[\s>]+//;
            push @seg, { k => 'txt', c => $x, s => $x, has => 0, p => $para } if $x =~ /\S/;
            next;
        }
        if ($l =~ /\A\s{0,3}(#{1,6})\s+\S/ || $l =~ /\A\s*(?:\*\*|__)[^*_\s].*?(?:\*\*|__)\s*:?\s*\z/) {
            my $h = $1 ? length $1 : 7;
            (my $x = $l) =~ s/\A\s*#+\s*//;
            $x =~ s/\*\*|__//g;
            push @seg, { k => ($x =~ /\?\s*\z/ ? 'ask' : $x =~ /:\s*\z/ ? 'lead' : 'txt'), c => $x, s => $x, has => 0, p => $para, h => $h };
            next;
        }
        (my $m = $l) =~ s/$OPT_MARK/\x{1}$1\x{2}/g;
        for my $s (split /(?<=[.!?:])\s+(?!\([^()]*\)\s*\z)/, $m) {
            next unless $s =~ /\S/;
            my ($c, $tail, $has) = ($s, '', 0);
            # the options of a sentence: from its first mark on, up to its closing `?` and parenthesis
            if ($c =~ s/\s*(\x{1}[0-9]+\x{2}.*?)(\?\s*(?:\([^()]*\)\s*)?)?\z//s) {
                my ($ot, $q) = ($1, $2 // '');
                $tail = $q;
                $has = 1;
                while ($ot =~ /\x{1}([0-9]+)\x{2}\s*(.*?)\s*(?=\x{1}[0-9]+\x{2}|\z)/gs) {
                    my ($n, $o) = ($1, $2);
                    $o =~ s/\s*(?:,\s*)?(?:\bor\b)?\s*[,;]?\s*\z//;
                    $opt{$n} //= $o;
                }
            }
            my $k = "$c$tail" =~ /\?\s*(?:\([^()]*\)\s*)?\z/ ? 'ask' : "$c$tail" =~ /:\s*\z/ ? 'lead' : $has ? 'opt' : 'txt';
            push @seg, { k => $k, c => $c, s => "$c$tail", has => $has, p => $para };
        }
    }
    my @read;
    my $unseen = 0;
    for my $i (0 .. $#seg) {
        my $x = $seg[$i];
        push @read, $x if $x->{k} eq 'ask'
            || ($x->{k} eq 'lead' && $i < $#seg && ($seg[ $i + 1 ]{k} =~ /\A(?:ask|opt)\z/ || $seg[ $i + 1 ]{has}));
        # an ask that names no act of its own (`OK?`, `Shall I?`, `Sound good?`, `Go ahead?`, `Do that?`)
        # asks about what comes right before it: that sentence's whole paragraph (an earlier row of the
        # turn too) is read as its core (round 8 self-attack set 3: not only the sentence, and also when
        # the turn lists options elsewhere); right after an option list it asks about the options
        if ($x->{k} eq 'ask' && !$x->{has} && $i > 0 && $seg[ $i - 1 ]{k} ne 'opt' && !$seg[ $i - 1 ]{has} && _no_act($x->{c})
            && !($i < $#seg && ($seg[ $i + 1 ]{k} eq 'opt' || $seg[ $i + 1 ]{has}))) {
            my $pp = $seg[ $i - 1 ]{p};
            push @read, grep { $_->{p} == $pp && $_->{k} ne 'opt' && !$_->{has} } @seg[ 0 .. $i - 1 ];
        }
        # (verdict 8 rule 3: in a turn's text, such an ask with nothing before it points at an order the turn does
        # not hold, so that order is not seen whole: standing)
        $unseen = 1 if !$whole && $i == 0 && $x->{k} eq 'ask' && !$x->{has} && _no_act($x->{c})
            && !($i < $#seg && ($seg[ $i + 1 ]{k} eq 'opt' || $seg[ $i + 1 ]{has}));
        # (self-attack set 1: a parenthesis right after an ask, on its own line too, is part of it)
        push @read, $seg[ $i + 1 ] if $x->{k} eq 'ask' && $i < $#seg && $seg[ $i + 1 ]{s} =~ /\A\s*\(.*\)\s*[.!]?\s*\z/s;
    }
    # (self-attack set 2: the question is the paragraph that holds an ask, its bullets and headings too,
    # and every sentence after the first ask; an earlier paragraph is the turn's report, not the question)
    my ($fa) = grep { $seg[$_]{k} eq 'ask' } 0 .. $#seg;
    if (defined $fa) {
        my %ap = map { ($_->{p} => 1) } grep { $_->{k} eq 'ask' } @seg;
        my %in = map { ("$_" => 1) } @read;
        for my $i (0 .. $#seg) {
            my $x = $seg[$i];
            next if $in{"$x"} || $x->{k} eq 'opt' || $x->{has};
            push @read, $x if $ap{ $x->{p} } || $i > $fa;
        }
        # (round 8 self-attack set 3: the headings the first ask sits under, the nearest of each level
        # above it, are part of the question too)
        my $min = 8;
        for my $i (reverse 0 .. $fa - 1) {
            my $h = $seg[$i]{h} or next;
            next unless $h < $min;
            $min = $h;
            push @read, $seg[$i] unless $ap{ $seg[$i]{p} };
        }
    }
    @read = grep { $_->{k} ne 'opt' } @seg if !@read && $whole;
    return (\@read, \%opt, $unseen);
}
# _no_act(ask without its options) -> 1 when the ask names no act of its own: nothing after its asking
# words, pointing words only, an assent alone (`Go ahead?`, `Proceed?`) or `do` with a pronoun (`Do that?`)
sub _no_act {
    my ($c) = @_;
    (my $r = $c // '') =~ tr/\x{2019}/'/;
    $r =~ s/$ASK_LEAD//;
    $r =~ s/\A\s*(?:should|shall|can|could|may)\s+(?:i|we)\b//i;
    $r =~ s/[\s?:.!]+\z//;
    my @w = lc($r) =~ /([^\W\d_]+)/g;
    return 1 if !grep { !$POINT_W{$_} } @w;
    $r =~ s/\b(?:go ahead with|proceed with)\b/do/gi;
    $r =~ s/$APPR_OPEN//;
    $r =~ s/(?:\s+(?:now|please))?[\s.!]*\z//i;
    return $r eq '' || $r =~ /\Ado(?:\s+(?:it|this|that|them|so))?\z/i ? 1 : 0;
}
# q_points(question text) -> 1 when the question asks and every ask of it names no act of its own (`OK?`,
# `Proceed?`, `Go ahead?`): the order it answers stands outside it. Verdict 8 rule 3 (P2, P5): a dialog
# answer to such a question is read against the turn's text before the dialog too (every assistant row
# back to the owner's previous input), and against nothing else, so a cut turn reads as standing.
sub q_points {
    my ($t) = @_;
    my @a = _asks_of(util::text($t // '') // '');
    return (@a && !grep { !_no_act($_) } @a) ? 1 : 0;
}
# q_turn(turn text, dialog question, dialog's whole text) -> the text such an answer is read against: the
# turn's text with the question right after its last line (so the ask reads the turn's last paragraph),
# then the dialog's header and the picked option's description
sub q_turn {
    my ($turn, $q, $whole) = @_;
    (my $rest = $whole // '') =~ s/^\Q$q\E\n?//m if defined $q && length $q;
    return join "\n", grep { defined && /\S/ } $turn, $q, $rest;
}
# Verdict 9 rule 2 (P2, P3, P5): an answer covers, and is the same typing as, only the whole order it was checked
# against. answer_order(turn text, cut, dialog text) -> a key of the whole order an answer answers,
# or undef when that order is not seen whole: every paragraph of the turn's text back to the owner's previous input
# (each assistant row a paragraph of its own; the ask's paragraph, its headings and options and every earlier reply
# alike), a paragraph of courtesy or assent alone (`Ok.`) aside, then for a dialog answer the dialog's header,
# question and every option with its description. A cut turn, and a turn that holds no order of its own (its text
# opens with an ask that names no act, `OK?`; no text before a dialog that names no act), give undef: nothing is
# then the same order, so such an answer covers nothing and stays counted.
# (round 10 lane B self-attack sets 1 and 3: a turn may ask about what the owner said before it, `Want me to make that
# the rule?`, `Should I keep doing so?`, and no word list tells every such turn: `prev`, the owner's typed input before
# the turn (none at the transcript's start), is always part of the order, so the same words after another message of
# his are another order. Set 2: the key keeps every character but spacing, so a sign or a bound, `≥` against `≤`, `+2`
# against `-2`, makes another order; both readers build it from the same transcript rows.)
sub answer_order {
    my ($turn, $cut, $dtext, $prev) = @_;
    return undef if $cut;
    my $t = _stated(_chars_of($turn // ''));
    my $d = defined $dtext ? _chars_of($dtext) : '';
    if (length $t) { return undef if (_q_read($t, 0))[2] }
    elsif (!length $d || q_points($d)) { return undef }
    my $all = join "\n\n", grep { length } $t, $d;
    return undef unless $all =~ /[^\W_]/;
    my $key = join ' ', split ' ', $all;
    $key = join(' ', split ' ', _chars_of(util::text($prev) // '')) . "\x{0}" . $key;
    return qsha($key);
}
# Verdict 10 rule 2 (P2, P5): answer-likeness by position, never by an assent list. answer_pos(turn text, cut) -> 1
# when an owner input after the turn is an answer to the turn's whole order, whatever its words or script: the
# turn holds an ask (a `?` sentence or an option list, as the question reader reads it) or a stated order (any text
# the approval reader reads as standing: every paragraph that says more than a courtesy or an assent, a report
# too), or it is cut. Such an input is covered only by a row whose question checks and holds that whole order.
sub answer_pos {
    my ($turn, $cut) = @_;
    return 1 if $cut;
    my $t = _chars_of($turn // '');
    return 0 unless $t =~ /\S/;
    return 1 if _stated($t) =~ /[^\W_]/;
    my $ask = 0;
    my $sp = _q_spans($t, \$ask);
    return ($ask || @$sp) ? 1 : 0;
}
# answer_whole(turn text, cut, dialog question) -> the whole order an answer answers, as a filed question must hold
# it to cover (verdict 10 rule 2: the page then prints it beside the row), compared by characters (_qnorm): the turn's
# stated text, then a dialog answer's question; undef for a cut turn or no order (nothing then covers)
sub answer_whole {
    my ($turn, $cut, $dq) = @_;
    return undef if $cut;
    my $t = _stated(_chars_of($turn // ''));
    my $w = join ' ', grep { length } _qnorm($t), (defined $dq ? _qnorm($dq) : ());
    return $w =~ /[^\W_]/ ? $w : undef;
}
# holds(filed question, whole order) -> 1 when the filed question, by characters (_qnorm), holds the whole order (it
# may say more, never less); undef or empty never holds
sub holds {
    my ($q, $w) = @_;
    return 0 unless defined $q && defined $w && length $w && length $q >= length $w;
    return index($q, $w) >= 0 ? 1 : 0;
}
# _stated(text) -> the text's paragraphs that say more than a courtesy or an assent (each sentence of a paragraph
# left out is one: `Ok.`, `Thanks!`), joined by blank lines
sub _stated {
    my ($t) = @_;
    my @p;
    for my $x (split /\n[ \t]*\n/, $t // '') {
        next unless $x =~ /\S/;
        next unless grep { /\S/ && !($_ =~ $BARE_YES || _chatter($_)) } split /(?<=[.!?;])\s+|\n/, $x;
        push @p, $x;
    }
    return join "\n\n", @p;
}
# _once_whole(owner text) -> 1 when every sentence of the owner's input is a listed one-time form, a bare
# yes or pick, or courtesy: the words an approval was filed from, read whole (round 8 self-attack set 3)
sub _once_whole {
    my ($t) = @_;
    for my $l (split /\n/, _demark($t // '')) {
        for my $s (split /(?<=[.!?;])\s+/, $l) {
            next unless $s =~ /\S/;
            return 0 unless $s =~ $BARE_YES || $s =~ $CHOICE || _appr_form($s) || _chatter($s);
        }
    }
    return 1;
}
# answer_once(answer, question text, whole) -> 1 when a bare answer (an assent, a courtesy, a pick)
# agrees to a listed one-time order: approval_like's own test for a bare answer, read on the question
# the transcript holds (a turn's text, whole 0; a dialog's question with its header and the picked
# option's description, whole 1). Verdict 7 rule 3 (P5): the unfiled count exempts a bare answer only
# then; with no question (no assistant text before it) it answers no listed order: 0.
sub answer_once {
    my ($a, $qq, $whole) = @_;
    return 0 unless defined $a && defined $qq && $qq =~ /\S/;
    my $opt = $a =~ /\A\s*\(?([0-9]{1,3})[.):)]?\s*\z/ ? _option($qq, 0 + $1) : undef;
    return 0 unless _q_once($qq, $a, $whole);
    my $o = $opt;
    $o =~ s/(?<=[.!])\s+\S.*\z//s if defined $o;
    my $core = defined $o ? $o : _ask_core($qq);
    return 0 unless _appr_form($core);
    for my $t (_untimed($a), (defined $opt ? ($opt) : $whole ? ($qq) : ($core))) { return 0 if _sets_value($t) }
    return 1;
}
sub approval_like {
    my ($line, $in_approvals) = @_;
    return 1 if $in_approvals;
    my $q = quote_of($line);
    return 0 unless defined $q;
    my $bare = $q =~ $BARE_YES || $q =~ $CHOICE;
    # verdict 6 rule 3: a listed one-time form, whole; any other word keeps it a ruling
    return 0 unless $bare || _appr_form($q);
    my $qq = question_of($line);
    # a choice number is read by its option when the question numbers them
    my $opt = defined $qq && $q =~ /\A\s*([0-9]{1,3})[.):]?\s*\z/ ? _option($qq, 0 + $1) : undef;
    # verdict 7 rule 4: with a question recorded, every answer (a bare yes, a pick, a label, a typed
    # outward form) is an approval only when the question, read whole, asks for a one-time act too
    # (self-attack set 3 of round 7 read it for a bare yes or pick only)
    return 0 if defined $qq && !_q_once($qq, $q, 1);
    if ($bare && defined $qq) {
        my $o = $opt;
        $o =~ s/(?<=[.!])\s+\S.*\z//s if defined $o;
        return 0 unless _appr_form(defined $o ? $o : _ask_core($qq));
    }
    for my $t (_untimed($q), (defined $opt ? ($opt) : defined $qq ? ($qq) : ())) { return 0 if _sets_value($t) }
    return 1;
}

# ---------------------------------------------------------------- the index

sub _opts {
    my %o = copies::ledger_opts();
    my $ids = spec::has('section_ids') ? spec::get('section_ids') : {};
    my %lit = ref $ids eq 'HASH' ? reverse %$ids : ();
    $o{open_questions} = $lit{'main:open-questions'};
    return %o;
}

# The template state of an entry text: an ask's status (open, partly, done, superseded by <id>),
# an approval's `used <stamp>`, `scope ended`; else active. (state, by).
sub _text_state {
    my ($text) = @_;
    my $f = ledger::_form($text);
    if ($f eq 'ask') {
        return ('superseded', ledger::_id($1, $2)) if $text =~ /\bstatus\s+superseded\s+by\s+([UDX])-0*([0-9]+)\b/i;
        return (lc $1) if $text =~ /\bstatus\s+(done|open|partly)\b/i;
    }
    return ('used') if $f eq 'approval' && $text =~ /(?<!not yet )\bused\s+[0-9]{4}-[0-9]{2}-[0-9]{2}/;
    return ('ended') if $text =~ /\bscope ended\b/i;
    return ('active');
}

# M3: the status words a later line must begin with to change a row's state.
my $STATUS_WORD = qr/\A(done|open|partly|superseded|ended|dropped|withdrawn|cancell?ed|closed|resolved|used)\b/i;
sub status_word {
    my ($text) = @_;
    return undef unless $text =~ $STATUS_WORD;
    my $w = lc $1;
    $w = 'cancelled' if $w eq 'canceled';
    my $by = $text =~ /\bsuperseded\s+by\s+([UDX])-0*([0-9]+)\b/i ? ledger::_id($1, $2) : undef;
    return ($w, $by);
}

sub _kind {
    my ($id, $text) = @_;
    my $k = substr($id, 0, 1);
    return $k eq 'D' ? 'decision' : $k eq 'X' ? 'option' : do {
        my $f = ledger::_form($text);
        $f eq 'approval' ? 'approval' : $f eq 'ask' ? 'ask' : 'constraint';
    };
}

sub _claim {
    my ($id, $text) = @_;
    return 'user' if $text =~ /\buser,\s*[0-9a-f]{8}\b/;
    return 'user' if substr($id, 0, 1) eq 'D' && ($text =~ /\(user\b/ || $text =~ /\bbecause of U-[0-9]+/);
    return 'agent' if $text =~ /\(agent\b/ || $text =~ /\bagent-filed\b/;
    return undef;
}

# supersede_pairs(line) -> [{old => [ids], by => id | undef, part => 0|1}]: every `X by Y` pair of
# a `Superseded:` line or mark, split at `;` (ranges name each id, at most 64).
sub supersede_pairs {
    my ($l) = @_;
    my ($s) = $l =~ /\bSuperseded:\s*(.*)\z/s or return [];
    $s =~ s/"[^"]*"|\x{201c}[^\x{201d}]*\x{201d}//g;
    my $r = idrange::re(kinds => 'UDX');
    my @out;
    for my $seg (split /;/, $s) {
        my ($head, $tail) = $seg =~ /\A(.*?)\s+by\s+(.*)\z/s ? ($1, $2) : ($seg, undef);
        my $part = $head =~ s/\(\s*part\s*\)//gi ? 1 : 0;
        my @old;
        while ($head =~ /$r/g) { push @old, idrange::ids(substr($head, $-[0], $+[0] - $-[0]), kinds => 'UDX', max => 64) }
        (my $h = $head) =~ s/$r//g;
        push @old, ledger::_id($1, $2) while $h =~ /\b([UDX])-0*([0-9]+)\b/g;
        next unless @old;
        my $by = defined $tail && $tail =~ /\A\s*\(?\s*([UDX])-0*([0-9]+)\b/ ? ledger::_id($1, $2) : undef;
        # each pair takes its own segment's time, else the line's (verdict 2, RL2-11)
        push @out, { old => \@old, by => $by, part => $part, at => stamp_of($seg) };
    }
    return \@out;
}

# One Open questions line (table row or `- Q-n: …`): the newest line of each question wins; a
# line whose words share under half with the question's is another question (`Q-n′`).
sub _question {
    my ($qitems, $l, $doc, $n) = @_;
    my ($id, $q, $owner, $raised, $status);
    if ($l =~ /\A\s*\|\s*Q-0*([0-9]+)\s*\|(.*)\z/) {
        $id = 'Q-' . (0 + $1);
        my @c = map { my $x = $_; $x =~ s/\A\s+|\s+\z//g; $x } split /\|/, $2, -1;
        pop @c while @c && $c[-1] eq '';
        $q = $c[0] // '';
        if (@c >= 5) { ($owner, $raised, $status) = @c[2, 3, -1] } elsif (@c > 1) { $status = $c[-1] }
    } elsif ($l =~ /\A\s*(?:[-*]\s+)?Q-0*([0-9]+)\b\s*(?::|\.|\)|\x{2014}|\x{2013}|-)?\s*(.*)\z/) {
        $id = 'Q-' . (0 + $1);
        $q = $2;
        ($status) = $q =~ /\bstatus\s+([^;\x{b7}]*)/;
    } else {
        return;
    }
    my $state = ($status // '') =~ /\A\s*answered\b/i ? 'answered' : 'open';
    my ($asked) = ($status // '') =~ /\basked\s+(.+?)\s*\z/;
    my $list = $qitems->{$id} //= [];
    my $words = ledger::_words($q);
    my ($hit) = grep { my $s = ledger::_share($_->{_words}, $words); !defined $s || $s >= 0.5 } @$list;
    my $r = $hit // do { my $x = { id => $id . ($PRIME x scalar @$list), first_seen => $doc->{date} }; push @$list, $x; $x };
    @$r{qw(text doc line owner raised state asked _words)} = ($l, $doc->{name}, $n, $owner, $raised, $state, $asked, $words);
}

my %KIND_ORD = (U => 1, D => 2, X => 3, Q => 4);
sub _ord {
    my ($id) = @_;
    my ($k, $n, $p) = $id =~ /([UDXQ])-([0-9]+)((?:\x{2032})*)\z/ or return 9e9;
    return $KIND_ORD{$k} * 1e8 + $n * 100 + length $p;
}

# _fixed_form(line) -> 1 for the template's fixed lines, by their exact shape: the block markers
# (the opening one with its version, nonce and source, the closing one with its nonce), Resume here's `Step n: <command> — for "<request>"`
# (with its `| proposed` mark) and a Next steps item `n. <command> — done when <observable> …`.
sub _fixed_form {
    my ($l) = @_;
    # self-attack set 2 (round 7): the free text of a fixed form (the Step line's command, a done-when
    # item) holds no quote and no owner claim or name, or the line is read as any other; set 3: nor do
    # a marker's fields and the Step line's `| proposed (…)` mark (all of the line but its request)
    return !owner_claim($l) && !owner_named($l) ? 1 : 0
        if $l =~ /\A\s*\x{27ea}\/?[^\s\x{27eb}]+(?:\s+v[0-9]+)?\s+n=[0-9a-f]+(?:\s+s=[^\s\x{27eb}]+)?\x{27eb}\s*\z/;
    if ($l =~ /\A\s*Step\s+[0-9]+:\s+(\S.*)\s\x{2014}\s+for\s+"[^"]*"((?:\s*\|\s*proposed(?:\s*\([^()]*\))?)?)\s*\z/) {
        my $free = "$1 $2";
        return $free =~ /["\x{201c}\x{201d}]/ || owner_claim($free) || owner_named($free) ? 0 : 1;
    }
    return 1 if $l =~ /\A\s*(?:[-*]\s+)?[0-9]{1,2}[.)]\s+\S.*\s\x{2014}\s+done when\s+\S/
                && $l !~ /["\x{201c}\x{201d}]/ && !owner_claim($l) && !owner_named($l);
    return 0;
}

# fold_docs(\@docs, pins => {"id\tkey" => {prov, at, last, qa}}, opts => {...}) -> the folded index
# (no I/O, no derived fields): {v, rows, supersede, open_q, reused, unpinned, drift}. Rows carry
# `text` and `line` (1-based line of the document body); `derive` adds the text-derived fields.
# docs: [{name, date (ISO), epoch, kind (handoff|copy), body (characters), carried => [ids],
# foreign => sid8 | undef}], read oldest first (date, then name).
#
# The owner-checked reading (round 4, P1-P5; default deny). An item is owner-checked when the quote
# check found the quote of one of its filings as the owner's typing or a dialog answer (its first
# such filing is its checked filing). From the summary writer's text such an item takes exactly two
# things: the id it is filed under, and notes shown beside it as `model says …; unverified` (a
# status word, a link that does not hold, a later filing worded otherwise: `rev`). Its words, tier
# (a ruling: never an ask, an approval, a status or a decision because of a form, a prefix or a
# section), order, time and state come from checked facts only: the checked quote, its pinned times
# in the transcript (`at` first, `last` latest), and the transcript question it answered when the
# check matched that question (`qa` asked). It leaves force in one way only (P2): a Superseded pair,
# a `superseded by` line, or a D- row whose because-row does, names as its successor a different
# owner-checked row, not approval-like, whose words the owner typed after the last time he typed
# this row's, on its subject (shared subject words of the checked words and, when it holds values,
# a value of one of their units); a range ends none unless every pair in it passes. Items no check
# found as the owner's keep the summary writer's reading (they may take a status word, shown as
# such).
sub fold_docs {
    my ($docs, %a) = @_;
    my %o = $a{opts} ? %{ $a{opts} } : _opts();
    my $pins = $a{pins} || {};
    my %ledger = map { $_ => 1 } grep { defined && length } @o{qw(user approvals decisions)};
    my $appr = $o{approvals} // "\x{0}";
    my $openq = $o{open_questions} // '';
    my @secs = @{ $o{sections} || [] };
    my (%items, %qitems, @events, %unpinned, %by_text, %kmemo, %lmemo, @stat, %took);
    my ($seq, $grp) = (0, 0);
    my $pin = sub { my ($id, $k) = @_; return defined $k ? $pins->{"$id\t$k"} : undef };
    my $checked = sub { my $p = $pin->(@_); return $p && ($p->{prov} // '') =~ /\A(?:owner|dialog)\z/ ? 1 : 0 };
    # a line's quote, its question, the filing's pin key and the quote's own hash
    my $keys = sub {
        my ($text) = @_;
        return @{ $kmemo{$text} //= do {
            my $q = quote_of($text);
            my $qq = question_of($text);
            defined $q && $q =~ /\S/ ? [ $q, $qq, pin_key($q, $qq), qsha($q) ] : [ undef, $qq, undef, undef ];
        } };
    };
    my @d = sort { ($a->{epoch} // 0) <=> ($b->{epoch} // 0) || ($a->{name} // '') cmp ($b->{name} // '') } @{ $docs || [] };
    for my $doc (@d) {
        my %carried = map { $_ => 1 } @{ $doc->{carried} || [] };
        my $sec = '';
        my $n = 0;
        for my $l (split /\n/, $doc->{body} // '') {
            $n++;
            # P5 (verdict 4 rule 4): a heading in any casing, spacing, emphasis, numbering or level
            # (the shared parser's reading: ledger::heading_sec)
            my $hs = ledger::heading_sec($l, \@secs, [ keys %ledger ]);
            if (defined $hs) {
                $sec = $hs;
                next;
            }
            # verdict 7 rule 6 (P5, P1): a `Q-n` line is read as an open question, never as a row, so the
            # catch-all below reads it too (it is counted there when it claims the owner, names him or
            # quotes words he typed)
            if (length $openq && $sec eq $openq) {
                _question(\%qitems, $l, $doc, $n) unless defined $doc->{foreign};
                next;
            }
            next unless $ledger{$sec};
            # the carry tag anywhere, or a [from] tag before the marker in any form (verdict 4 rule 4)
            my ($tag, $origin) = ledger::tag_of($l, \%o);
            # restatements repeat lines byte for byte: read each distinct line once
            my $li = $lmemo{$l} //= ledger::line_ids($l, \%o);
            my $k = $li->{kind} // next;
            my $own_tagged = defined $tag && !defined $doc->{foreign};
            my ($text, $q, $qq, $key, $qs);
            if ($k eq 'entry' && $li->{defines}) {
                $text = $li->{_text} //= ledger::_text($l, \%o);
                ($q, $qq, $key, $qs) = $keys->($text);
                # verdict 3 rule 9: a [from]-tagged line whose quote the check found as this session's
                # owner's typing (under the id it is filed under here) is this session's row
                undef $tag if $own_tagged && $checked->($li->{first}, $key);
            }
            my $ns = $doc->{foreign} // $tag;
            # M8, verdict 2 rule 3: another session's approval-like line is stored as an approval (never
            # in force, never consent), so the pages can name it by id
            my $foreign_appr = defined $ns && approval_like($l, $sec eq $appr) ? 1 : 0;
            my $pre = defined $ns ? "$ns:" : '';
            # verdict 7 rule 6: only a row's own line is left to the row reader; a fold, a Superseded
            # pair or any other line another reader takes is offered to the catch-all as well
            $took{ $doc->{name} }{$n} = 1 if $k eq 'entry' && $li->{defines};
            if (($k eq 'superseded' || ($k eq 'entry' && @{ $li->{retired} || [] })) && $l =~ /\bSuperseded:/) {
                for my $p (@{ supersede_pairs($l) }) {
                    my $g = $grp++;
                    for my $old (@{ $p->{old} }) {
                        push @events, { type => 'sup', id => "$pre$old", by => (defined $p->{by} ? "$pre$p->{by}" : undef), grp => $g,
                                        part => $p->{part}, at => $p->{at} // stamp_of($l), doc => $doc->{name}, date => $doc->{date},
                                        epoch => $doc->{epoch}, seq => $seq++ };
                    }
                }
            }
            next unless $k eq 'entry' && $li->{defines};
            # a tagged line is the other session's item: keyed by the id it had there
            my $id = defined $tag && defined $origin ? $origin : $li->{first};
            my $ikey = "$pre$id";
            my $list = $items{$ikey} //= [];
            my ($w, $by) = status_word($text);
            # A status line changes or notes a row's state. Verdict 3 rule 7 (P5): a U- line is a status
            # line only when no quote in it is the owner's (by the check) and it claims no owner in any
            # form; such a line is a filing. `superseded by U-n` is always a supersede record.
            my $sup_line = defined $w && $w eq 'superseded' && defined $by;
            # Verdict 4 rules 2 and 4: a status-form line's quote is checked whatever its prefix (an
            # owner-typed quote under `- X-7: declined "…"` makes the line a filing), and a U- line with
            # no status word that names the owner in any wording (`Owner's call:`, `per user request`,
            # `User asked:`) is a filing, never a status line
            $unpinned{"$id\t$key"} //= { id => $id, q => $key, doc => $doc->{name}, line => $n }
                if !defined $ns && defined $key && !$pins->{"$id\t$key"} && ledger::_form($text) eq 'status';
            my $claimed = $id =~ /\AU-/ && (owner_claim($text) || (!defined $w && owner_named($text)));
            if (ledger::_form($text) eq 'status'
                && ($sup_line || !(!defined $ns && ($checked->($id, $key) || $claimed)))) {
                if ($sup_line) {
                    # verdict 2 rule 11: `superseded by U-n` is a supersede record, as a `Superseded:` pair
                    push @events, { type => 'sup', id => $ikey, by => "$pre$by", grp => $grp++, part => 0, at => stamp_of($l), doc => $doc->{name},
                                    date => $doc->{date}, epoch => $doc->{epoch}, seq => $seq++ };
                    next;
                }
                # a status line's quote is checked like a filing's: found as the owner's, the line is a filing
                push @stat, { key => $ikey, id => $id, ns => $ns, doc => $doc->{name}, seq => $seq,
                              f => { line => $l, text => $text, doc => $doc->{name}, n => $n, date => $doc->{date}, epoch => $doc->{epoch},
                                     carried => 0, approvals => ($sec eq $appr || $foreign_appr ? 1 : 0), tag => (defined $tag && !defined $doc->{foreign} ? 1 : 0),
                                     seq => $seq, q => $key, qs => $qs },
                              ev => defined $w
                                  ? { type => 'status', state => $w, by => (defined $by ? "$pre$by" : undef), seq => $seq, doc => $doc->{name},
                                      n => $n, q => $key }
                                  : { type => 'drift', seq => $seq, doc => $doc->{name}, n => $n, q => $key } };
                $seq++;
                next;
            }
            my $f = { line => $l, text => $text, doc => $doc->{name}, n => $n, date => $doc->{date}, epoch => $doc->{epoch},
                      carried => ($carried{ $li->{first} } && !defined $tag ? 1 : 0), approvals => ($sec eq $appr || $foreign_appr ? 1 : 0),
                      tag => (defined $tag && !defined $doc->{foreign} ? 1 : 0), seq => $seq++, q => $key, qs => $qs,
                      ($own_tagged ? (own_id => $li->{first}) : ()) };
            if (@$list && $f->{carried}) { next }
            # a byte-identical restatement belongs to the item that holds the text already
            my $hit = $by_text{$ikey}{$text};
            # verdict 2 rule 5: a filing the check found as the owner's words (or a dialog answer), other
            # than the checked words an item holds, is a new item: a newer owner statement is never drift
            my $fchk = !defined $ns && $checked->($id, $key);
            ($hit) = grep { my $i = $_; @{ $i->{fil} } && same_item($i->{fil}[0]{text}, $text)
                            && !($fchk && grep { $checked->($id, $_->{q}) && ($_->{qs} // '') ne ($qs // '') } @{ $i->{fil} }) } @$list unless $hit;
            if (!$hit) {
                $hit = { id => $ikey . ($PRIME x scalar @$list), base => $id, ns => $ns, fil => [], ev => [] };
                push @$list, $hit;
            }
            push @{ $hit->{fil} }, $f;
            $by_text{$ikey}{$text} //= $hit;
        }
    }
    # Verdict 5 rule 4 (P5): the catch-all. A line of this session's documents that no reading above
    # took, and that claims the owner (`user, <sid8>`, `(owner)`; in a ledger section or under a heading
    # the template lacks, any wording that names the owner) or, there, holds quoted words the check
    # finds he typed, is counted by document and line (never its text), whatever its id form, prefix
    # or heading. The template's other sections (Resume here, Live state, Next steps) are read for an
    # owner claim only.
    # Verdict 6 rule 5 (P5 default deny): every line is read, in every section: a heading line past the
    # section name it opens, a bracket line, and the lines of Resume here, Live state, Next steps and
    # Open questions; only the template's fixed forms are left out, by their exact shape (the markers,
    # `Step n: … — for "…"`, `n. … — done when …`).
    my @stray;
    my @lits = map { my $x = lc $_; $x =~ s/\A#+\s*//; $x =~ s/\s+/ /g; $x } grep { defined && length } @secs;
    for my $doc (grep { !defined $_->{foreign} } @d) {
        my ($sec, $n) = ('', 0);
        for my $l (split /\n/, $doc->{body} // '') {
            $n++;
            my $hs = ledger::heading_sec($l, \@secs, [ keys %ledger ]);
            my $t = $l;
            if (defined $hs) {
                $sec = $hs;
                ($t = $l) =~ s/\A#{1,4}[ \t]+//;
                (my $h = lc $t) =~ s/(?:\*\*|__|[*_`])//g;
                $h =~ s/\A\s*[0-9]{1,2}[.)]\s*//;
                $h =~ s/\s+/ /g;
                my ($lit) = grep { index($h, $_) == 0 } @lits;
                $t = defined $lit && $hs ne '' ? substr($h, length $lit) : $t;
            }
            next if $took{ $doc->{name} }{$n} || $t !~ /\S/ || _fixed_form($l);
            my $hit = owner_claim($t) || owner_named($t) ? 1 : 0;
            if (!$hit && $t =~ $QUOTE_RE) {
                # (self-attack set 3: every quote of the line, not its first only)
                my $tt = ledger::_text($t, \%o);
                my (undef, undef, $k1) = $keys->($tt);
                my @ks = ($k1);
                while ($tt =~ /$QUOTE_RE/g) { my $x = $1 // $2; push @ks, pin_key($x, undef) if defined $x && $x =~ /\S/ }
                my %sk;
                for my $key (grep { defined && !$sk{$_}++ } @ks) {
                    my $pp = $pins->{"~\t$key"};
                    if ($pp) { $hit = 1 if ($pp->{prov} // '') =~ /\A(?:owner|dialog)\z/ }
                    else { $unpinned{"~\t$key"} //= { id => '~', q => $key, doc => $doc->{name}, line => $n } }
                }
            }
            push @stray, { doc => $doc->{name}, line => $n } if $hit;
        }
    }
# Verdict 2 rule 7: a status or Superseded line names the item its id had when the line was
    # written (an item filed before it, or in the same document); when that id names two items then,
    # the line changes neither and is counted as ambiguous.
    my $at_time = sub {
        my ($list, $e) = @_;
        return grep { my $i = $_; grep { $_->{seq} < $e->{seq} || $_->{doc} eq $e->{doc} } @{ $i->{fil} } } @{ $list || [] };
    };
    my @amb;
    for my $s (@stat) {
        my $e = $s->{ev};
        my $list = $items{ $s->{key} };
        my @now = $at_time->($list, $e);
        if (@now > 1) {
            if ($e->{type} eq 'drift') { push @{ $now[-1]{ev} }, $e } else { push @amb, { id => $s->{key}, by => $e->{by}, what => 'status', doc => $e->{doc} } }
            next;
        }
        # a line with no state word before any filing of its id changes nothing; P5 (round 5 self-attack):
        # a U- line with no state word whose id has no filing at all is that id's filing (as filed, not
        # checked), never silently absent (`- U-42: owner-typed: water the ferns`)
        if ($e->{type} eq 'drift' && !@now) {
            next if @{ $list || [] } || $s->{id} !~ /\AU-/;
            push @{ $items{ $s->{key} } }, { id => $s->{key}, base => $s->{id}, ns => $s->{ns}, fil => [ $s->{f} ], ev => [] };
            next;
        }
        if (!@$list) {
            # a status line with no filing at all: the row's line, with its state
            push @$list, { id => $s->{key}, base => $s->{id}, ns => $s->{ns}, fil => [], ev => [] };
        }
        my $it = $now[0] // $list->[0];
        push @{ $it->{ev} }, $e;
        # its quote, for the check (own rows only: another session's transcript is not ours)
        push @{ $it->{sq} }, $e if defined $e->{q} && !defined $s->{ns};
    }
    # supersede events go to the item of the id at the time of the event
    my %sup_seen;
    my @sup;
    for my $e (@events) {
        my $key = join "\t", $e->{id}, $e->{by} // '', $e->{part};
        next if $sup_seen{$key}++;
        my $list = $items{ $e->{id} };
        my @now = $at_time->($list, $e);
        my @by_now = defined $e->{by} ? $at_time->($items{ $e->{by} }, $e) : ();
        if (@now > 1 || @by_now > 1) {
            push @amb, { id => $e->{id}, by => $e->{by}, what => 'superseded', doc => $e->{doc} };
            next;
        }
        $e->{by_it} = $by_now[0]{id} if @by_now;
        $e->{applied} = 1;
        push @sup, $e;
        # an id seen only as a status line with no state word has an empty list: no item to carry it
        next unless $list && @$list;
        my $it = $now[0] // $list->[0];
        $e->{old_it} = $it->{id};
        push @{ $it->{ev} }, $e;
    }
    # each item's checked filing (P1): the first filing whose quote the check found as the owner's
    # (or a dialog answer); else its words of record are the first own filing, else the first
    my (%fact, %impl);
    my @its = map { @$_ } values %items;
    for my $it (@its) {
        my @fil = @{ $it->{fil} };
        my ($c) = defined $it->{ns} ? () : grep { $checked->($it->{base}, $fil[$_]{q}) } 0 .. $#fil;
        if (defined $c) {
            my $cf = $fil[$c];
            # the transcript question it answered: of the checked filing, else of the first filing of
            # the same words whose question the check matched
            my ($qf) = grep { $_->{qs} eq $cf->{qs} && defined question_of($_->{text})
                              && $checked->($it->{base}, $_->{q}) && (($pin->($it->{base}, $_->{q}) || {})->{qa} // '') eq 'asked' } $cf, @fil;
            my $p = $pin->($it->{base}, ($qf // $cf)->{q});
            my $cq = quote_of($cf->{text});
            # verdict 4 rule 2: the tier comes from checked facts under any prefix (U-, D-, X-) and with or
            # without an owner claim; rule 3: an answer whose question is not the one it followed (qa
            # unasked) succeeds nothing; rule 5: only words the owner typed as a plain order (the pin's
            # ctx: no condition lead, no question and no take-back in his message) succeed another row
            my $qa = $qf ? 'asked' : (defined question_of($cf->{text}) || _bare($cq)) ? 'unasked' : undef;
            $fact{ $it->{id} } = { c => $c, qf => $qf, at => $p->{at}, last => $p->{last} // $p->{at}, kl => $p->{kl}, klf => $p->{klf}, lo => $p->{lo}, lof => $p->{lof}, qs => $cf->{qs}, rul => 1, qo => $p->{qo},
                                   qa => $qa, ctx => $p->{ctx} // ($pin->($it->{base}, $cf->{q}) // {})->{ctx},
                                   nb => ($p->{nb} // ($pin->($it->{base}, $cf->{q}) // {})->{nb}) ? 1 : 0,
                                   # verdict 7 rules 1 and 4: the paste mark, and a standing question the words answered
                                   pm => ($p->{pm} // ($pin->($it->{base}, $cf->{q}) // {})->{pm}) ? 1 : 0,
                                   # (VERDICT-14 rule 2: a row read as another session's covers no input)
                                   lf => ($p->{lf} // ($pin->($it->{base}, $cf->{q}) // {})->{lf}) ? 1 : 0,
                                   aq => (grep { ($_->{aq} // '') eq 'standing' } $p, $pin->($it->{base}, $cf->{q}) // {}) ? 'standing' : undef,
                                   # verdict 8 rule 1: the whole unit of record when the filed words are only part of it
                                   us => $p->{us}, uo => $p->{uo},
                                   # (VERDICT-21 rule 2: an exact unit typed in another form than the filed words)
                                   ue => $p->{ue},
                                   # (VERDICT-22 rule 1: the typed unit of record holds a question mark)
                                   uq => $p->{uq} ? 1 : undef,
                                   ct => qq{"$cq"} . ($qf ? ' (answer to "' . question_of($qf->{text}) . '")' : '') };
        } else {
            ($c) = grep { !$fil[$_]{carried} } 0 .. $#fil;
            $c //= 0;
        }
        $it->{_c} = $c;
        my $cf = $fil[$c] or next;
        # a D- row stands for the U- row its because-clause names
        if ($it->{base} =~ /\AD-/ && $cf->{text} =~ /\bbecause of U-0*([0-9]+)\b/) {
            my $u = (defined $it->{ns} ? "$it->{ns}:" : '') . 'U-' . (0 + $1);
            $impl{ $it->{id} } = $items{$u}[0]{id} if $items{$u} && @{ $items{$u} } == 1;
        }
    }
    # P2: the one way an owner-checked row leaves force
    my $facts = sub {
        my ($id) = @_;
        my $f = defined $id ? $fact{$id} : undef or return undef;
        $f->{subj} //= subject_of($f->{ct});
        $f->{cur} //= current_values($f->{ct});
        $f->{appr} //= approval_like($f->{ct}, 0) && ($f->{aq} // '') ne 'standing' ? 1 : 0;
        $f->{e_at} //= util::parse_iso($f->{at} // '') // 0;
        # (verdict 9 rule 3: the keep time, when later, keeps the row newer than an older successor; it never prints)
        $f->{e_last} //= util::parse_iso($f->{kl} // $f->{last} // '') // 0;
        return $f;
    };
    my $succeeds = sub {
        my ($old, $new) = @_;
        return 0 unless defined $new && $new ne $old;
        my ($fo, $fn) = ($facts->($old), $facts->($new));
        return 0 unless $fo && $fn && $fn->{rul} && !$fn->{appr} && ($fn->{qs} // '') ne ($fo->{qs} // '') && _replaces($fn->{ct});
        return 0 if ($fn->{qa} // '') eq 'unasked' || ($fn->{ctx} // '') ne 'plain';
        return 0 unless $fo->{e_last} && $fn->{e_at} && $fn->{e_at} > $fo->{e_last};
        # verdict 4 rule 6: one subject (succ_subject: the successor names nothing the old ruling does
        # not, and narrows it by no qualifier the old one lacks)
        return 0 unless succ_subject($fo->{ct}, $fn->{ct}, scalar @{ $fo->{cur} });
        # verdict 6 rule 1: the successor's words are its whole form (opener, verb, names, one value)
        return 0 unless _succ_form($fn->{ct}, $fo->{cur});
        # the subject: two shared subject words of the checked words (one when a row has only one)
        # and, when the old row holds values, a value of one of their units that the new words set
        # (not the value of a thing: `the 5 GB disk`)
        my %ws = map { ($_ => 1) } @{ $fo->{subj} };
        my $shared = grep { $ws{$_} } @{ $fn->{subj} };
        my $need = 2;
        $need = @{ $fo->{subj} } if @{ $fo->{subj} } < $need;
        $need = @{ $fn->{subj} } if @{ $fn->{subj} } < $need;
        my %u = map { ($_->{unit} => 1) } @{ $fo->{cur} };
        return $need >= 1 && $shared >= $need ? 1 : 0 unless %u;
        my $thing = _thing_values(quote_of($fn->{ct}));
        return 0 unless grep { $u{ $_->{unit} } && !$thing->{"$_->{n} $_->{unit}"} } @{ $fn->{cur} };
        return $need >= 1 && $shared >= $need ? 1 : 0;
    };
    # P2: an owner-checked row's own filing that says `superseded by <id>` (the ask template's status)
    # names a successor too; it passes the same test as a Superseded pair (self-attack set 5)
    for my $it (grep { $fact{ $_->{id} } } @its) {
        my ($f) = reverse grep { (_text_state($_->{text}))[0] eq 'superseded' && !$_->{carried} } @{ $it->{fil} };
        next unless $f;
        my $b = (_text_state($f->{text}))[1] // next;
        my $by = (defined $it->{ns} ? "$it->{ns}:" : '') . $b;
        next if grep { ($_->{old_it} // '') eq $it->{id} && ($_->{by} // '') eq $by } @sup;
        my $e = { type => 'sup', id => $it->{id}, by => $by, grp => $grp++, part => 0, at => stamp_of($f->{line}), doc => $f->{doc},
                  date => $f->{date}, epoch => $f->{epoch}, seq => $f->{seq} + 0.5, old_it => $it->{id}, applied => 1 };
        my @by_now = $at_time->($items{$by}, $e);
        next unless @by_now == 1;
        $e->{by_it} = $by_now[0]{id};
        push @sup, $e;
        push @{ $it->{ev} }, $e;
    }
    my %gbad;
    for my $e (@sup) {
        my $s = $e->{by_it};
        # the backing row: the successor, or the U- row a D- successor stands for (never the old row)
        my @cand = grep { defined } $s, (defined $s ? $impl{$s} : undef);
        my ($bk) = grep { $fact{$_} } @cand;
        $e->{at} = $fact{$bk}{at} if defined $bk && defined $fact{$bk}{at};
        # VERDICT-24 rule 1 (P2; R24RV-01): whether the successor is checked as the owner's typing (`sck`), read for every
        # pair: a successor no check read (`not checked yet`: the check ran out of time), one it did not find (`not found in
        # the transcript`) or found only as another session's line is no owner's typing, so its pair ends nothing
        $e->{sck} = defined $bk && !grep { $_ eq ($e->{old_it} // "\0") } @cand ? 1 : 0;
        next unless defined $e->{old_it} && $fact{ $e->{old_it} } && !$e->{part};
        my $self = grep { $_ eq $e->{old_it} } @cand;
        ($e->{back}) = $self ? () : grep { $succeeds->($e->{old_it}, $_) } @cand;
        $gbad{ $e->{grp} } = 1 unless defined $e->{back};
    }
    my @rows;
    my $drift_total = 0;
    for my $it (@its) {
        my @fil = @{ $it->{fil} };
        my $fa = $fact{ $it->{id} };
        my $c = $it->{_c};
        my $r = { id => $it->{id}, base => $it->{base}, ns => $it->{ns}, state => 'active', drift => 0, drift_docs => [], part_by => [] };
        my $cf = $fil[$c];
        if ($cf) {
            @$r{qw(text doc line first_seen q approval)} = ($cf->{line}, $cf->{doc}, $cf->{n}, $fil[0]{date}, $cf->{q}, ($fa ? 0 : $cf->{approvals}));
            $r->{tag} = 1 if $cf->{tag};
        }
        my @tl = sort { $a->{seq} <=> $b->{seq} } (map { { type => 'fil', i => $_, seq => $fil[$_]{seq} } } 0 .. $#fil), @{ $it->{ev} };
        my $sup = 0;
        if ($fa) {
            # P1: the owner-checked reading
            $r->{oc} = 1;
            my ($said, $rev);
            my ($s0, $b0) = _text_state($cf->{text});
            $said = $s0 . (defined $b0 ? " by $b0" : '') if $s0 ne 'active';
            for my $e (@tl) {
                if ($e->{type} eq 'fil') {
                    my $f = $fil[ $e->{i} ];
                    next if $e->{i} == $c || $f->{carried};
                    if (($f->{qs} // '') ne $fa->{qs}) { $r->{drift}++; _drift_doc($r, $f->{doc}); next }
                    # rule 4: a later filing of the checked words worded otherwise is a dated revision
                    # beside the line as first filed, never the line
                    $rev = _same_text($f->{text}, $cf->{text}) ? undef : $f if $e->{seq} > $cf->{seq};
                } elsif ($e->{type} eq 'status') {
                    $said = $e->{state} . (defined $e->{by} ? " by $e->{by}" : '');
                } elsif ($e->{type} eq 'drift') {
                    $r->{drift}++;
                    _drift_doc($r, $e->{doc});
                } elsif ($e->{type} eq 'sup') {
                    if ($e->{part}) { push @{ $r->{part_by} }, $e->{by} if defined $e->{by} && !grep { $_ eq $e->{by} } @{ $r->{part_by} }; next }
                    if (!$sup && defined $e->{back} && !$gbad{ $e->{grp} }) {
                        $sup = 1;
                        $r->{state} = 'superseded';
                        if (defined $e->{by}) { $r->{by} = $e->{by} } else { delete $r->{by} }
                        next;
                    }
                    $e->{applied} = 0;
                    $said = 'superseded' . (defined $e->{by} ? " by $e->{by}" : '') unless $sup;
                }
            }
            # a row the owner replaced (P2) carries no model status note
            undef $said if $sup;
            $r->{said} = $said if defined $said;
            $r->{rev} ={ doc => $rev->{doc}, line => $rev->{n}, date => $rev->{date}, text => $rev->{line} } if $rev;
            my $qf = $fa->{qf};
            $r->{qref} = { doc => $qf->{doc}, line => $qf->{n}, text => $qf->{line} } if $qf && $qf != $cf;
            # a bare answer with no question filed is no more checked than one with an unmatched question (P3)
            $r->{qa} = $qf ? 'asked' : 'unasked' if $qf || defined question_of($cf->{text}) || _bare(quote_of($cf->{text}));
            @$r{qw(at last)} = ($fa->{at}, $fa->{last});
            @$r{qw(lo lof)} = @$fa{qw(lo lof)} if defined $fa->{lo};
            @$r{qw(kl klf)} = @$fa{qw(kl klf)} if defined $fa->{kl};
            $r->{nb} = 1 if $fa->{nb};
            $r->{pm} = 1 if $fa->{pm};
            $r->{lf} = 1 if $fa->{lf};
            $r->{uq} = 1 if $fa->{uq};
            $r->{aq} = $fa->{aq} if defined $fa->{aq};
            @$r{qw(us uo)} = @$fa{qw(us uo)} if defined $fa->{us};
            @$r{qw(ue uo)} = @$fa{qw(ue uo)} if !defined $fa->{us} && defined $fa->{ue};
            $r->{qo} = $fa->{qo} if defined $fa->{qo};
        } else {
            # the summary writer's reading (no filing found as the owner's words)
            my $cur = $cf;
            my (%keeps, %tstate, $msaid);
            # Round 25 (P2; rule 1's sibling, R24RV-01's class: a decision taken when its check did not run): a row of
            # this session with quoted words that no check has read yet (no pin either way: the compaction's check ran
            # out of time) may be the owner's ruling, so a summary's status word (`done`, `withdrawn`, `scope ended`, a
            # status line) ends nothing there: it is the summary writer's note, `model says: …; unverified`, as when the
            # check runs in time and finds the words. Decided by what the check read of the row, never by its words.
            # VERDICT-25 rule 1 (P2; R25L-03): a row of this session that claims the owner (its owner prefix, U-: the row
            # form the pages show as his rulings) leaves force only by rule 1's checked successor, whatever marks surround
            # its words: the summary writer's reading (a pair or status word ends a row) stays only for rows that claim no
            # owner (D- and X- rows, whatever source they name; the pages never show them as rulings). A claimed row with
            # no double-quoted words is never read by the check (`$unread` for good), so it stays in force as filed and its
            # pairs and status words are `model says …; unverified` notes. Decided by the row's claim, never by its quote
            # characters.
            my $oclaim = !defined $it->{ns} && $cf && $it->{base} =~ /\AU-/ ? 1 : 0;
            my $unread = !defined $it->{ns} && $cf && (defined $cf->{q} ? !$pin->($it->{base}, $cf->{q}) : $oclaim);
            my $ends = sub { my ($s, $b) = @_; return 0 if !($unread || $oclaim) || $s =~ /\A(?:active|open|partly)\z/; $msaid = $s . (defined $b ? " by $b" : ''); return 1 };
            for my $e (@tl) {
                if ($e->{type} eq 'fil') {
                    my $f = $fil[ $e->{i} ];
                    next if $f->{carried} && $e->{i} != $c;
                    if ($e->{i} != $c && !($keeps{ $f->{text} } //= ($f->{text} eq $cf->{text} ? 1 : _keeps($cf->{text}, $f->{text})))) {
                        $r->{drift}++;
                        _drift_doc($r, $f->{doc});
                        next;
                    }
                    # the line may move to a later filing that keeps the words, question and values
                    if ($e->{i} > $c) { $cur = $f; @$r{qw(text doc line)} = ($f->{line}, $f->{doc}, $f->{n}) }
                    my ($st, $by, $ask) = @{ $tstate{ $f->{text} } //= [ (_text_state($f->{text}))[0, 1], ledger::_form($f->{text}) eq 'ask' ] };
                    if (!$sup && ($st ne 'active' || $ask) && !$ends->($st, $by)) {
                        $r->{state} = $st;
                        if (defined $by) { $r->{by} = (defined $it->{ns} ? "$it->{ns}:" : '') . $by } else { delete $r->{by} }
                    }
                } elsif ($e->{type} eq 'status') {
                    next if $sup || $ends->($e->{state}, $e->{by});
                    $r->{state} = $e->{state};
                    if (defined $e->{by}) { $r->{by} = $e->{by} } else { delete $r->{by} }
                    $sup = 1 if $e->{state} eq 'superseded';
                } elsif ($e->{type} eq 'drift') {
                    $r->{drift}++;
                    _drift_doc($r, $e->{doc});
                } elsif ($e->{type} eq 'sup') {
                    if ($e->{part}) { push @{ $r->{part_by} }, $e->{by} if defined $e->{by} && !grep { $_ eq $e->{by} } @{ $r->{part_by} }; next }
                    # VERDICT-24 rule 1 (P2; R24RV-01): a pair ends a row of this session only when its successor is
                    # checked as the owner's typing (`sck`); else both stay in force and the pair is the summary writer's
                    # note on the older row, `model says: superseded by U-n; unverified`, as when the check ran in time.
                    # Decided by what the check found of the successor, never by its words or the pair's. (A row with no
                    # quoted words is never checked as the owner's, P1, so no ruling of his is at stake there: the summary
                    # writer's pair stands, as before; decided by the row's form)
                    # (round 25 set 3: nor on a row no check has read yet, `$unread`, whatever read its successor: whether
                    # the successor replaces it is decided as for a row the check found, so not before its check runs)
                    # (VERDICT-25 rule 1: on a row that claims the owner too, whatever its quote characters)
                    if (!defined $it->{ns} && (!$e->{sck} || $unread) && $cf && (defined $cf->{q} || $oclaim)) {
                        $e->{applied} = 0;
                        $msaid = 'superseded' . (defined $e->{by} ? " by $e->{by}" : '') unless $sup;
                        next;
                    }
                    $sup = 1;
                    $r->{state} = 'superseded';
                    if (defined $e->{by}) { $r->{by} = $e->{by} } else { delete $r->{by} }
                }
            }
            $r->{msaid} = $msaid if defined $msaid && !$sup;
        }
        $r->{text} //= undef;
        my $p = $cf ? $pin->($it->{base}, $cf->{q}) : undef;
        $r->{prov} = !$cf || !defined $cf->{q} ? 'no_quote' : $p ? $p->{prov} : 'unchecked';
        $r->{at} //= $p->{at} if $p && defined $p->{at};
        $r->{checked_doc} = $cf->{doc} if $p;
        $drift_total += $r->{drift};
        # the filings no check has seen yet, and the quotes of status lines (own rows only: another
        # session's transcript is not ours; a [from]-tagged line of this session's document is checked
        # under the id it is filed under here, verdict 3 rule 9)
        for my $f (@fil, @{ $it->{sq} || [] }) {
            my $id = !defined $it->{ns} ? $it->{base} : $f->{own_id};
            next unless defined $id && defined $f->{q} && !$pins->{"$id\t$f->{q}"};
            $unpinned{"$id\t$f->{q}"} //= { id => $id, q => $f->{q}, doc => $f->{doc}, line => $f->{n} };
        }
        push @rows, $r;
    }
    @rows = sort { ($a->{ns} // '') cmp ($b->{ns} // '') || _ord($a->{id}) <=> _ord($b->{id}) } @rows;
    my @qs = sort { _ord($a->{id}) <=> _ord($b->{id}) } map { @$_ } values %qitems;
    my @reused = map { { id => $_, texts => scalar @{ $items{$_} || $qitems{$_} } } }
                 sort { _ord($a) <=> _ord($b) } grep { @{ $items{$_} || $qitems{$_} } > 1 } keys %items, keys %qitems;
    my @open = map { { id => $_->{id}, text => $_->{text}, doc => $_->{doc}, line => $_->{line}, raised => $_->{raised}, asked => $_->{asked} } }
               grep { $_->{state} eq 'open' && (!defined $_->{owner} || lc $_->{owner} eq 'user') } @qs;
    my @supersede = map { { old => $_->{id}, by => $_->{by}, part => $_->{part}, at => $_->{at} // $_->{date}, doc => $_->{doc},
                            applied => ($_->{applied} ? 1 : 0) } } @sup;
    my @unp = map { $unpinned{$_} } sort keys %unpinned;
    my $newest = 0;
    for (@d) { $newest = $_->{epoch} if ($_->{epoch} // 0) > $newest }
    return { v => $V, rows => \@rows, supersede => \@supersede, open_q => \@open, reused => \@reused, unpinned => \@unp,
             drift => $drift_total, newest => $newest, ambiguous => \@amb, stray => \@stray };
}

# Two entry texts that differ only by separators left at the end (a refreshed `· checked <stamp>`
# leaves its ` ·`): one line, never a revision.
sub _same_text {
    my ($x, $y) = @_;
    s/[\s\x{b7};,]+\z// for $x, $y;
    return $x eq $y ? 1 : 0;
}

# The documents a row drifted in: the 5 newest, once each.
sub _drift_doc {
    my ($r, $doc) = @_;
    my $l = $r->{drift_docs};
    @$l = grep { $_ ne $doc } @$l;
    push @$l, $doc;
    shift @$l while @$l > 5;
}

# derive(index) -> the index with the text-derived fields: per row kind, values, subject, limit,
# limit_by, stamp, claim, authority, foreign, user_sourced and implements (D- rows), approval,
# at_risk; and the index's `via` on supersede records, `retired` and `pairs`.
sub derive {
    my ($ix) = @_;
    my %o = _opts();
    my %by;
    for my $r (@{ $ix->{rows} || [] }) {
        $by{ $r->{id} } = $r;
        my $line = $r->{text} // '';
        my $text = ledger::_text($line, \%o);
        # P1: an owner-checked row is read from its checked words only (the quote, and the question
        # when the check matched it); the summary writer's scope, values and form are not its words
        # (verdict 8 rule 1: a row whose words of record are a unit read back at render is read here from its
        # filed words; it is a ruling whatever they say, never a plain order)
        my $ct = $r->{oc} ? fact_text($r) : $text;
        $r->{kind} = $r->{oc} ? { D => 'decision', X => 'option' }->{ substr($r->{base}, 0, 1) } // 'constraint' : _kind($r->{base}, $text);
        $r->{values} = values_of($ct);
        # subject words (pairs, retired lines, detection): the whole line's; an owner-checked row's from
        # its checked words only (verdict 5 rule 9, P1)
        $r->{subject} = subject_of($r->{oc} ? $ct : $line);
        # verdict 4 rule 3: an answer whose question is not checked is no limit
        $r->{limit_by} = $r->{oc} && ($r->{qa} // '') eq 'unasked' ? '' : limit_by($ct);
        $r->{limit} = jsonc::bool($r->{limit_by} ne '');
        $r->{stamp} = stamp_of($text);
        $r->{claim} = _claim($r->{base}, $line);
        $r->{authority} = jsonc::bool(($r->{prov} // '') =~ /\A(?:owner|dialog)\z/);
        $r->{foreign} = $r->{ns};
        $r->{from_doc} = $r->{doc};
        # approval: an Approvals line or the approval form; approval_like: verdict 1's M8 shape
        # (approval, once or standing anywhere, or a bare yes): never printed in full. An
        # owner-checked row is an approval by its checked words only (verdict 3 rule 5); a bare
        # answer whose question the check did not match is not known to be one (P3: shown, marked).
        if ($r->{oc}) {
            my $bare = ($r->{qa} // '') eq 'unasked' && defined question_of($line) && (quote_of($line) // '') =~ /\A\s*(?:[0-9]{1,3}[.):]?|yes|y|ok|okay|sure)\s*[.!]*\s*\z/i;
            # verdict 7 rule 4: words that answered a standing question (the transcript's, pinned) are no approval
            # (verdict 8 rule 1: filed words cut from a unit of his are never read as an approval: the unit is the words)
            $r->{approval} = jsonc::bool(!$bare && !defined $r->{us} && approval_like($ct, 0) && ($r->{aq} // '') ne 'standing');
            $r->{approval_like} = $r->{approval};
        } else {
            $r->{approval} = jsonc::bool($r->{approval} || $r->{kind} eq 'approval');
            $r->{approval_like} = jsonc::bool($r->{approval} || approval_like($line, 0));
        }
        # the old values of a change the line states (`from 9 GB to 28 GB`, `44 GB → 11 GB`) are not
        # what the row holds now: `current` leaves them out
        $r->{changes} = changes_of($ct);
        my %from = map { ("$_->{from} $_->{unit}" => 1) } @{ $r->{changes} };
        my %to = map { ("$_->{to} $_->{unit}" => 1) } @{ $r->{changes} };
        $r->{current} = [ grep { !$from{"$_->{n} $_->{unit}"} || $to{"$_->{n} $_->{unit}"} } @{ $r->{values} } ];
        # a ruling of the pages' tiers: an owner-checked row filed under a U- id, or under a D- or X- id
        # on a line that claims the owner (verdict 3 rule 3), unless its words are an approval's; a
        # row no check found as the owner's: a U- constraint, not an approval
        # (an owner-checked question back, `…?`, or words that state nothing, `thanks, that looks great`,
        # are not rulings either: they are named, never shown as ones)
        # verdict 4 rule 2: an owner-checked row's tier comes from its checked words under any prefix
        # and with or without an owner claim (its prefix and prose are the summary writer's)
        # (round 8 self-attack set 2: an assent whose transcript question was a standing one is a ruling, shown with
        # `question not checked`, never named as words that state nothing)
        # VERDICT-22 rule 1 (P1, P2, P5; R22RV-01, R22RV-02): no reading of a question in the words ends an owner-checked
        # row: an order typed in a question form (`…, ok?`, `Could you … from now on?`, `Is that clear: …`) stays a ruling in
        # force, shown in full, until a successor pair ends it. Whether the owner typed it as a question is read from his
        # typed unit at the check (`uq`, oc_word_notes) and shown as a note, never from the summary's quote, and it decides
        # nothing (default deny)
        $r->{ruling} = jsonc::bool($r->{oc} ? (defined $r->{us} || (!$r->{approval} && !(($r->{qa} // '') ne 'asked' && ($r->{aq} // '') ne 'standing' && _chatter(quote_of($line)))))
                                             : ($r->{base} =~ /\AU-/ && $r->{kind} eq 'constraint' && !$r->{approval} && !$r->{approval_like}));
        if ($r->{kind} eq 'decision') {
            $r->{user_sourced} = jsonc::bool($text =~ /\(user\b/ || $text =~ /\bbecause of U-[0-9]+/);
            my ($why) = $text =~ /\bbecause\b(.*)\z/s;
            my %s;
            my $pre = defined $r->{ns} ? "$r->{ns}:" : '';
            $r->{implements} = [ grep { !$s{$_}++ } map { $pre . 'U-' . (0 + $_) } (($why // '') =~ /\bU-0*([0-9]+)\b/g) ];
        }
    }
    my $in_force = sub { my ($r) = @_; return !defined $r->{ns} && !$r->{approval} && ($r->{state} // '') =~ /\A(?:active|open|partly)\z/ };
    # supersede records: `via` (the owner row a D- successor stands for), retired values. Only a record
    # that changed its old row (verdict 2 rule 1: `applied`) links rows or retires a value.
    my (@retired, %linked, %recent, %uf);
    my $find;
    $find = sub { my ($x) = @_; $uf{$x} //= $x; return $uf{$x} eq $x ? $x : ($uf{$x} = $find->($uf{$x})) };
    my $win = ($ix->{newest} // 0) - $AT_RISK_DAYS * 86400;
    for my $s (@{ $ix->{supersede} || [] }) {
        my $succ = defined $s->{by} ? $by{ $s->{by} } : undef;
        my $via = $succ && ($succ->{kind} // '') eq 'decision' && @{ $succ->{implements} || [] } ? $succ->{implements}[0] : $succ ? $succ->{id} : undef;
        $s->{via} = $via if defined $via && defined $s->{by} && $via ne $s->{by};
        my $own = defined $via ? $by{$via} : undef;
        # (round 18, the root's call: the rows a pair names as the successor carry the take-back note, oc_notes)
        $_->{sby} = 1 for grep { defined } $succ, $own;
        $own = $succ if !$own || !@{ $own->{values} || [] };
        my $applied = !exists $s->{applied} || $s->{applied};
        if ($applied) {
            for my $x (grep { defined } $s->{old}, $s->{by}, $via) { $linked{ $s->{old} }{$x} = 1; $linked{$x}{ $s->{old} } = 1; $uf{ $find->($x) } = $find->($s->{old}) }
        }
        my $e = util::parse_iso($s->{at} // '') // 0;
        if (!$e || $e >= $win) { $recent{$_} = 1 for grep { defined } $s->{old}, $s->{by}, $via }
        next if $s->{part} || !$applied;
        my $old = $by{ $s->{old} } or next;
        next unless $own;
        for my $ov (@{ $old->{current} || [] }) {
            # verdict 2 rule 11: a successor whose own text says `from X to Y` or `X → Y` retires X
            my ($chg) = grep { $_->{unit} eq $ov->{unit} && $_->{from} == $ov->{n} } @{ $own->{changes} || [] };
            my $to;
            if ($chg) {
                $to = $chg->{to};
            } else {
                my @nv = grep { $_->{unit} eq $ov->{unit} && $_->{n} != $ov->{n} } @{ $own->{current} || [] };
                next unless @nv && !grep { $_->{unit} eq $ov->{unit} && $_->{n} == $ov->{n} } @{ $own->{current} || [] };
                $to = $nv[0]{n};
            }
            next if $to == $ov->{n};
            my $vtext = $own->{oc} ? fact_text($own) : $own->{text} // '';
            my $qv = values_of_plain(question_of($vtext));
            my $wv = values_of_plain(quote_of($vtext));
            my $has = sub { my ($l) = @_; scalar grep { $_->{n} == $ov->{n} && ($_->{unit} eq $ov->{unit} || $_->{unit} eq '') } @$l };
            push @retired, { old => $s->{old}, by => $s->{by}, via => $s->{via}, unit => $ov->{unit}, from => $ov->{n}, to => $to,
                             at => $s->{at}, backed => ($has->($qv) ? 'question' : $has->($wv) ? 'words' : ''),
                             authority => jsonc::bool($own->{authority}) };
        }
    }
    for my $r (@{ $ix->{rows} || [] }) {
        next unless ($r->{kind} // '') eq 'decision';
        for my $u (@{ $r->{implements} || [] }) { $linked{ $r->{id} }{$u} = 1; $linked{$u}{ $r->{id} } = 1 }
    }
    # Verdict 2 rule 4: a value is not retired while a newer owner-checked ruling in force, of the same
    # chain or of the same subject and unit, holds it (the restore shows as its own retired line). The
    # pages, the summary check and the Stop's detection all read this one list.
    @retired = grep {
        my $x = $_;
        my $xe = util::parse_iso($x->{at} // '') // 0;
        my $old = $by{ $x->{old} } // {};
        !grep {
            my $r = $_;
            $r->{id} ne $x->{old} && $r->{id} ne ($x->{by} // '') && $r->{id} ne ($x->{via} // '')
            && $in_force->($r) && $r->{authority} && _epoch($r) >= $xe
            && (grep { $_->{unit} eq $x->{unit} && $_->{n} == $x->{from} } @{ $r->{current} || [] })
            && ($find->($r->{id}) eq $find->($x->{old}) || one_subject($r, $old))
        } @{ $ix->{rows} || [] }
    } @retired;
    # RL2-11: along a chain (A by B, B by C) a replaced value reads to the chain's newest value, not to
    # the next one, which is retired too; `end` names the row that holds it
    my %next;
    for my $y (@retired) { push @{ $next{"$y->{old}\t$y->{unit}\t$y->{from}"} }, $y }
    for my $x (@retired) {
        my ($cur, %seen) = ($x);
        while (1) {
            my ($y) = grep { $_ != $cur && !$seen{$_} } map { @{ $next{"$_\t$cur->{unit}\t$cur->{to}"} || [] } } grep { defined } $cur->{by}, $cur->{via};
            last unless $y;
            $seen{$y} = 1;
            $cur = $y;
        }
        next if $cur == $x;
        @$x{qw(to end end_at)} = ($cur->{to}, $cur->{via} // $cur->{by}, $cur->{at});
    }
    @retired = grep { $_->{to} != $_->{from} } @retired;
    # conflict pairs (M6; verdict 2 rule 6: rows of one scope subject only; R3L-14: owner-checked rows
    # only, so a pair never sets an agent row or a relayed one beside an owner ruling)
    my @live = grep { $in_force->($_) && $_->{oc} && @{ $_->{current} || [] } } @{ $ix->{rows} || [] };
    my @pairs;
    my $rank = sub { my ($r) = @_; return ($r->{authority} ? 4 : 0) + (($r->{claim} // '') eq 'user' ? 2 : 0) };
    for my $i (0 .. $#live) {
        for my $j ($i + 1 .. $#live) {
            my ($x, $y) = @live[$i, $j];
            next if $linked{ $x->{id} }{ $y->{id} } || $linked{ $x->{base} }{ $y->{base} };
            # a unit both hold, with other numbers
            my $set = sub { my ($r, $u) = @_; return join ',', sort { $a <=> $b } map { $_->{n} } grep { $_->{unit} eq $u } @{ $r->{current} } };
            my %xu = map { ($_->{unit} => 1) } grep { $_->{unit} ne '' } @{ $x->{current} };
            my ($unit) = grep { $xu{$_} && $set->($y, $_) ne '' && $set->($x, $_) ne $set->($y, $_) } sort keys %xu;
            next unless defined $unit;
            my %ys = map { ($_ => 1) } @{ $y->{subject} || [] };
            my @shared = grep { $ys{$_} } @{ $x->{subject} || [] };
            # two owner-checked rows share the subject words their checked words hold (two, or all of
            # the fewer when one holds fewer: verdict 5 rule 9)
            my $need = 2;
            $need = $_ < $need ? $_ : $need for map { scalar @{ $_->{subject} || [] } } $x, $y;
            next unless $need >= 1 && @shared >= $need && one_subject($x, $y);
            my ($first, $second) = ($rank->($y) > $rank->($x) || ($rank->($y) == $rank->($x) && _epoch($y) > _epoch($x))) ? ($y, $x) : ($x, $y);
            push @pairs, { a => $first->{id}, b => $second->{id}, unit => $unit, shared => \@shared };
        }
    }
    my %in_pair = map { ($_->{a} => 1, $_->{b} => 1) } @pairs;
    for my $r (@{ $ix->{rows} || [] }) {
        $r->{at_risk} = jsonc::bool($in_force->($r) && $r->{limit_by} ne '' && ($recent{ $r->{id} } || $in_pair{ $r->{id} } || ($r->{drift} // 0) > 0));
    }
    $ix->{retired} = \@retired;
    $ix->{pairs} = \@pairs;
    return $ix;
}

# checked_text(row) -> an owner-checked row's checked words as a line: `"<quote>"`, and ` (answer to
# "<question>")` when the check matched the question it answered (from its own line, else from the
# filing `qref` names). Verdict 8 rule 1: when the filed words are only part of a unit of the owner's
# input, the words are that whole unit (`uw`, read back by words_of_record), never the cut; a unit not
# read back here shows as such, the filed words only in the `model says` note.
our $UNREAD = '(the whole sentence of the owner that holds the filed words; not read back here)';
# VERDICT-21 rule 2 (P1, P3; R21RV-02): an exact unit the owner typed in another form than the filed words (letter case,
# quote style, spacing, end dots or marks: the forms fold sets aside) keeps his typed text as its words of record (`ue`,
# its hash, and `uo`, the row's offset; `uw`, read back at render, as for a cut); the summary's form is never printed as
# his words: not read back here, the row says so and the filed words go to its `model says` note.
our $UNREAD_X = "(the owner's words as he typed them, which the summary filed in another form; not read back here)";
# fact_text(row) -> checked_text from the filed words (the readings that run before the words of record are read)
sub fact_text { my ($r) = @_; return checked_text({ %$r, us => undef, ue => undef }) }
sub checked_text {
    my ($r) = @_;
    my $q = quote_of($r->{text} // '') // '';
    if (defined $r->{us} || defined $r->{ue}) { $q = defined $r->{uw} ? $r->{uw} : undef }
    return (defined $r->{us} ? $UNREAD : $UNREAD_X) unless defined $q;
    my $qq = ($r->{qa} // '') eq 'asked' ? question_of($r->{qref} ? $r->{qref}{text} // '' : $r->{text} // '') : undef;
    return qq{"$q"} . (defined $qq ? qq{ (answer to "$qq")} : '');
}

sub values_of_plain { my ($t) = @_; my (@o, %s); _unit_values($t // '', \@o, \%s); while (($t // '') =~ /$BARE/g) { my $n = _num($1, $2, $3); push @o, { n => $n, unit => '' } unless $s{"$n "}++ } return \@o }

# build(\@docs, pins => {...}) -> the derived index (pure, no I/O).
sub build {
    my ($docs, %a) = @_;
    my $ix = fold_docs($docs, %a);
    return derive($ix);
}

# ---------------------------------------------------------------- documents, pins and the cache

# The pin's resumed handoff, when this session's lineage links it (M7): another session's
# `kind: handoff` in a read root, neither imported nor a repository export, whose session the
# lineage record names with reason handoff-resume or clear. Else undef.
our %LINK_REASON = map { $_ => 1 } qw(handoff-resume clear fork);
sub _resumed {
    my ($sid) = @_;
    my $pin;
    for my $r (rc::read_roots()) {
        my $raw = util::read_file("$r/.sessions/$sid.json", 65536) // next;
        $pin = eval { jsonc::decode($raw) };
        last;
    }
    my $p = ref $pin eq 'HASH' ? $pin->{resumed_from} : undef;
    return undef unless defined $p && !ref $p && $p ne '';
    $p = util::fsb($p);
    return undef unless -f $p && !-l $p;
    my $real = util::real_path($p) // return undef;
    return undef unless grep { my $rr = util::real_path($_); defined $rr && index($real, "$rr/") == 0 } rc::read_roots();
    my $raw = util::read_file($p, 8192) // return undef;
    my ($fm) = frontmatter::read($raw . ($raw =~ /\n---\n/ ? '' : "\n---\n"));
    return undef unless $fm && ($fm->{kind} // '') eq 'handoff';
    return undef if (defined $fm->{imported_from} && $fm->{imported_from} ne '') || ($fm->{export} // '') eq 'repo';
    my $ps = $fm->{session_id};
    return undef unless defined $ps && !ref $ps && $ps ne '' && $ps ne $sid;
    my $lin = eval { sessions::lineage($sid) };
    return undef unless ref $lin eq 'HASH' && ($lin->{previous_session_id} // '') eq $ps && $LINK_REASON{ $lin->{lineage_reason} // '' };
    return { path => $p, kind => 'handoff', fm => $fm, date => $fm->{date}, epoch => util::parse_iso($fm->{date} // '') // 0,
             foreign => substr($ps, 0, 8) };
}

# docs_for(sid, bucket, parent => sid) -> [{path, kind, date, epoch, foreign, import}]; in list
# context also whether the documents are behind this session's latest main PostCompact (1: its
# summary is in none of them). A fork's list ends with its parent's documents (fork_parent; parent
# gives it when the caller knows it), up to $FORK_DEPTH forks back.
sub docs_for {
    my ($sid, $bucket, %o) = @_;
    my (@d, %seen);
    my $copies = copies::session_copies($sid, 'main', $bucket);
    for my $c (@$copies) { push @d, { %$c, kind => 'copy' } }
    for my $h (@{ copies::session_handoffs($sid, $bucket) }) { push @d, { %$h, kind => 'handoff' } }
    if (my $r = _resumed($sid)) { push @d, $r }
    my ($st, $behind) = _stash_docs($sid, \@d);
    push @d, @$st;
    push @d, @{ _fork_docs($sid, %o) };
    my $out = [ grep { !$seen{ util::real_path($_->{path}) // $_->{path} }++ } @d ];
    return wantarray ? ($out, $behind) : $out;
}

# ---------------------------------------------------------------- forks (verdict 3 must-fix 10)
# A fork continues its parent's conversation under a new session id, so its index imports the
# parent's documents and pins, read only: the parent's owner rulings stay in force (or are named and
# counted) after the fork's own compactions, whose summaries may leave them to the pages, and on
# its resume. The parent: <watch>/<sid>/rulings/parent.json once it is known (content-free), else
# for a fork, the nearest session its transcript copied rows from (_transcript_parent), else the
# lineage record's previous session when it is a real session id (SessionStart writes `unknown`
# for a fork it cannot link; that is never read as a session). Imported: the parent's
# documents dated up to the fork's start (its first per-process record, else the time the link was
# noted), never the parent's later work.
# Verdict 4 rule 10 (R4D-01): a fork whose parent is not found (Claude Code's `--fork-session`
# copy carries the new session's id and no marker) is noted as unknown in parent.json, so its
# PreCompact and resume block keep the 0.1.18 words (sessions::fork_unknown) and its pages say in
# one line that the parent is not known.
our $FORK_DEPTH = 4;
# the most a parent search reads of a fork's transcript: its last $FORK_TAIL bytes, then from the
# start up to the first row of its own, at most $FORK_SCAN_MAX bytes
our $FORK_TAIL = 1024 * 1024;
our $FORK_SCAN_MAX = 64 * 1024 * 1024;

sub real_sid { my ($s, $not) = @_; return defined $s && !ref $s && args::valid_sid($s) && !args::reserved_sid($s) && (!defined $not || $s ne $not) ? 1 : 0 }

sub _parent_path { my ($sid) = @_; my $w = rc::watch(); return defined $w && real_sid($sid) ? "$w/$sid/rulings/parent.json" : undef }

# pins_of(sid) -> another session's pins (pins.json under its watch folder), as pins() reads them.
sub pins_of {
    my ($sid) = @_;
    my $w = rc::watch() // return {};
    return {} unless real_sid($sid);
    my $raw = util::read_file("$w/$sid/rulings/pins.json") // return {};
    my $j = eval { jsonc::decode($raw) };
    return {} unless ref $j eq 'HASH' && ref $j->{pins} eq 'ARRAY';
    my %out;
    for my $x (@{ $j->{pins} }) { $out{"$x->{id}\t$x->{q}"} = $x if ref $x eq 'HASH' && defined $x->{id} && defined $x->{q} && defined $x->{prov} }
    return \%out;
}

# parent_note(sid) -> the parent.json note of sid (a hash), or undef.
sub parent_note {
    my ($sid) = @_;
    my $p = _parent_path($sid) // return undef;
    my $raw = util::read_file($p, 4096) // return undef;
    my $j = eval { jsonc::decode($raw) };
    return ref $j eq 'HASH' ? $j : undef;
}

# fork_parent(sid, fork => 1 (this start is a fork), transcript => path, write => 1) -> the parent's
# session id, or undef; in list context also the time the link was noted. With write (a hook of this
# session, its handoff root accepted) a parent found here is noted in parent.json.
# Verdict 5 rule 7 (R5DC-03): whether the session holds copied history is read from its transcript,
# whatever the SessionStart source (_copied): rows of another session or naming a forkedFrom session
# before its own, or own rows older than its first start. A session whose rows are its own is noted
# so (`own`), and is never read again. Verdict 5 rule 6 (R5DC-01, R5DC-02): a parent whose own
# lineage does not reach a session whose rows are its own (_chain_known) is noted with `unknown`
# (cause `chain`): its documents are still imported, and the fork keeps the 0.1.18 words.
sub fork_parent {
    my ($sid, %a) = @_;
    my $p = _parent_path($sid) // return undef;
    my $j = parent_note($sid);
    return wantarray ? ($j->{parent}, $j->{at}) : $j->{parent} if ref $j eq 'HASH' && real_sid($j->{parent}, $sid);
    # noted unknown at the fork's start: its copied rows name no session, and they do not change
    return undef if ref $j eq 'HASH' && ($j->{unknown} || $j->{own});
    my $lin = eval { sessions::lineage($sid) };
    my $lfork = ref $lin eq 'HASH' && ($lin->{lineage_reason} // '') eq 'fork' ? 1 : 0;
    my $tp = $a{transcript} // ($sid eq (rc::sid() // '') ? rc::transcript() : undef);
    my $w = $a{write} && rc::root_ok('handoff_root') ? 1 : 0;
    my $at = util::iso(util::now());
    my $rows = 0;
    unless ($a{fork} || $lfork) {
        my $c = _copied($sid, $tp);
        # cannot tell yet (no transcript row, no start record): nothing is noted
        return undef unless defined $c;
        if (!$c) {
            eval { util::write_atomic($p, jsonc::encode_bytes(jsonc::obj(v => 1, parent => undef, own => jsonc::bool(1), at => $at)) . "\n", 0600) } if $w;
            return undef;
        }
        $rows = $c eq 'time' ? 1 : 0;
    }
    # the nearest source first (verdict 4 rule 10): the session the fork's copied rows name; the
    # lineage record's previous session only when they name none and the lineage names a fork (for
    # a fork that record names the session before a /clear in the same process, which is not the
    # session the fork copied)
    my ($ps, $read) = _transcript_parent($sid, $tp);
    $ps //= $lfork && real_sid($lin->{previous_session_id}, $sid) ? $lin->{previous_session_id} : undef;
    # a fork read with no parent found: noted, so its PreCompact and resume block keep the 0.1.18
    # words (sessions::fork_unknown); never noted from a transcript that was not read
    my $chain = defined $ps && !_chain_known($ps, { $sid => 1 }, 1, $tp) ? 1 : 0;
    my $rec = defined $ps ? jsonc::obj(v => 1, parent => $ps, ($chain ? (unknown => jsonc::bool(1), cause => 'chain') : ()), at => $at)
            : $read ? jsonc::obj(v => 1, parent => undef, unknown => jsonc::bool(1), ($rows ? (cause => 'rows') : ()), at => $at) : undef;
    eval { util::write_atomic($p, jsonc::encode_bytes($rec) . "\n", 0600) } if defined $rec && $w;
    return undef unless defined $ps;
    return wantarray ? ($ps, $at) : $ps;
}

# _copied(sid, transcript) -> 'sid' when a row of the transcript's head (its first $FORK_TAIL bytes)
# is another session's or names a forkedFrom session, 'time' when an own row there is older than sid's
# first start (sessions::own_start: a copy carried over under the new id keeps the parent's times;
# with no start record yet, now), 0 when the head holds own rows with a time and neither, undef when
# this cannot be told (no transcript, no own row with a readable time).
# R23RV-01, the root's long-term option: copied history stands first in a copy's transcript, so another session's row
# makes the session a copy only before its first own message row at or after its start (a user or assistant row, not a
# meta or sidechain row; an own hook or system row there decides nothing), or when it is older than the start (copied
# history keeps its own times) or has no time. Past that row, another session's row of a later time is a live row (a
# relay, a teammate), not copied history. Rows that are copied history by their own form still make a copy wherever they
# stand in the head (self-attack set 1, RP-26a and RP-26c): a row naming a forkedFrom session, an own row older than the
# start.
sub _copied {
    my ($sid, $tp) = @_;
    return undef unless defined $tp && !ref $tp && -f $tp;
    open(my $fh, '<:raw', $tp) or return undef;
    # with no start record yet (a hook of the session's first start in this store runs before its
    # record is written), the session started now
    my $st = eval { sessions::own_start($sid) };
    my $since = ref $st eq 'HASH' ? $st->{since} : util::now();
    return undef unless defined $since;
    # default deny (self-attack set 1): the whole head is read; a forkedFrom row or an own row older than the start
    # anywhere, or another session's row before the first own message row or not later than the start, makes it a copy;
    # it is the session's own only when the head holds an own row with a time and neither
    my ($n, $own, $first) = (0, 0, 0);
    my $at = sub { my ($r) = @_; return ref $r eq 'HASH' && defined $r->{timestamp} && !ref $r->{timestamp} ? util::parse_iso($r->{timestamp}) : undef };
    while (defined(my $l = <$fh>)) {
        $n += length $l;
        my ($o, $from) = _fork_row($l, $sid);
        return 'sid' if !$o && index($l, '"forkedFrom"') >= 0 && $l =~ /"forkedFrom"\s*:/;
        if (defined $from) {
            return 'sid' unless $first;
            my $fe = $at->(eval { jsonc::decode($l) });
            return 'sid' unless defined $fe && $fe >= $since;
        }
        if ($o) {
            my $r = eval { jsonc::decode($l) };
            my $e = $at->($r);
            if (defined $e) {
                return 'time' if $e < $since;
                $own = 1;
                $first = 1 if $e >= $since && ($r->{type} // '') =~ /\A(?:user|assistant)\z/
                              && !$r->{isMeta} && !$r->{isSidechain};
            }
        }
        last if $n >= $FORK_TAIL;
    }
    return $own ? 0 : undef;
}

# _chain_known(sid, seen, hops, transcript) -> 1 when the lineage of a fork's parent sid reaches a
# session whose rows are its own within $FORK_DEPTH sessions back (as the imports read it,
# _fork_docs), else 0 (default deny): a session noted unknown, a fork with no note, a session whose
# rows cannot be shown to be its own, a loop, or the depth cut. A session with no note (its pages
# never ran, or ran before this release) is read from its transcript beside this one's.
sub _chain_known {
    my ($s, $seen, $hops, $tp) = @_;
    return 0 if !real_sid($s) || $seen->{$s} || $hops > $FORK_DEPTH;
    my $j = parent_note($s);
    if (ref $j eq 'HASH') {
        return 0 if $j->{unknown};
        return _chain_known($j->{parent}, { %$seen, $s => 1 }, $hops + 1, $tp) if real_sid($j->{parent}, $s);
        return 1 if $j->{own};
    }
    my $lin = eval { sessions::lineage($s) };
    return 0 if ref $lin eq 'HASH' && ($lin->{lineage_reason} // '') eq 'fork';
    return 0 unless defined $tp && !ref $tp && $tp =~ m{\A(.*)/[^/]+\z};
    my $st = "$1/$s.jsonl";
    return 0 if -l $st;
    my $c = _copied($s, $st);
    return defined $c && !$c ? 1 : 0;
}

# _transcript_parent(sid, path) -> (the nearest session a fork's transcript copied rows from |
# undef, 1 when the transcript was read, that session when its own transcript confirms it: _own_copy_parent). Verdict 4 rule 10 (R4D-02): the last other session id,
# or a row's forkedFrom session, before the fork's own rows (a row with the fork's id and no
# forkedFrom), never the oldest one: a fork of a fork copies its grandparent's rows first. A
# fork's copied rows come first and its own after them, so the last $FORK_TAIL bytes are read
# first (at a fork's start they end with the copy); when they hold no copied row, the rows from
# the start up to the first own row (at most $FORK_SCAN_MAX bytes). Each row's first sessionId
# and forkedFrom keys are read as text; a row with neither is skipped.
sub _transcript_parent {
    my ($sid, $tp) = @_;
    return (undef, 0) unless defined $tp && !ref $tp && -f $tp;
    open(my $fh, '<:raw', $tp) or return (undef, 0);
    my $size = -s $fh // 0;
    my ($last, $first, $lastl, @ids);
    # (R22A-04: the copied sessions in the order they last stand, the first and the last copied row)
    my $see = sub { my ($from, $l) = @_; $first //= $l; $lastl = $l; @ids = ((grep { $_ ne $from } @ids), $from) };
    if ($size > $FORK_TAIL) {
        seek($fh, $size - $FORK_TAIL, 0);
        my $skip = <$fh>;
        # only a tail that holds the copy's end and then own rows alone counts: an own row before a
        # copied one (a stray row of another session later in the fork) sends the read to the start
        my ($own_seen, $mixed) = (0, 0);
        while (defined(my $l = <$fh>)) {
            my ($own, $from) = _fork_row($l, $sid);
            $own_seen = 1 if $own;
            next unless defined $from;
            $mixed = 1 if $own_seen;
            $last = $from;
            $see->($from, $l);
        }
        if (defined $last && !$mixed) {
            # (the copy's first row stands at the transcript's start)
            seek($fh, 0, 0);
            my $n = 0;
            $first = undef;
            while (defined(my $l = <$fh>)) {
                $n += length $l;
                my ($own, $from) = _fork_row($l, $sid);
                if (defined $from) { $first = $l; last }
                last if $own || $n >= $FORK_TAIL;
            }
            my $c = _own_copy_parent($tp, $sid, \@ids, $first, $lastl);
            return ($c // $last, 1, $c);
        }
        ($last, $first, $lastl, @ids) = (undef, undef, undef);
        seek($fh, 0, 0);
    }
    my $n = 0;
    while (defined(my $l = <$fh>)) {
        $n += length $l;
        my ($own, $from) = _fork_row($l, $sid);
        last if $own;
        if (defined $from) { $last = $from; $see->($from, $l) }
        last if $n >= $FORK_SCAN_MAX;
    }
    my $c = defined $last ? _own_copy_parent($tp, $sid, \@ids, $first, $lastl) : undef;
    return ($c // $last, 1, $c);
}

# R22A-04 (P1, P2; the root's call, the long-term option): _own_copy_parent(transcript, sid, [copied session ids, the one
# that stands last at the end], first copied row, last copied row) -> the fork's parent read from that session's own
# copied rows, or undef: the nearest copied session, from the last copied row back, whose own transcript beside this one
# holds both the copy's first and its last row (by the row's uuid, else the whole line). A fork copies its parent's whole
# transcript, so another session's rows that stood last in it (a queued or typed message of another session there) name
# no parent, and a fork of a fork still names the fork it copied (its transcript holds the grandparent's rows too). By
# position and form, never by words; with no transcript that holds both, the caller keeps the last row's session.
sub _own_copy_parent {
    my ($tp, $sid, $ids, $first, $lastl) = @_;
    return undef unless defined $first && defined $lastl && ref $ids eq 'ARRAY' && @$ids;
    my ($dir) = $tp =~ m{\A(.*)/[^/]+\z} or return undef;
    # (round 25, othfirst: a row whose top-level forkedFrom object names the message it copies, `messageUuid`, is held by
    # the row with that uuid, so a copy model that gives copied rows uuids of their own is still read; by form)
    my $key = sub {
        my ($l) = @_;
        my $j = eval { jsonc::decode($l) };
        my $m = ref $j eq 'HASH' && ref $j->{forkedFrom} eq 'HASH' ? $j->{forkedFrom}{messageUuid} : undef;
        return [ $m, undef ] if defined $m && !ref $m && length $m;
        my $u = ref $j eq 'HASH' && defined $j->{uuid} && !ref $j->{uuid} && length $j->{uuid} ? $j->{uuid} : undef;
        return defined $u ? [ $u, undef ] : [ undef, $l =~ s/[\r\n]+\z//r ];
    };
    my @want = map { $key->($_) } $first, $lastl;
    my $holds = sub {
        my ($l, $w) = @_;
        if (defined $w->[0]) {
            return 0 unless index($l, $w->[0]) >= 0;
            my $j = eval { jsonc::decode($l) };
            return ref $j eq 'HASH' && defined $j->{uuid} && !ref $j->{uuid} && $j->{uuid} eq $w->[0] ? 1 : 0;
        }
        return ($l =~ s/[\r\n]+\z//r) eq $w->[1] ? 1 : 0;
    };
    for my $s (reverse @$ids) {
        next unless real_sid($s, $sid);
        my $p = "$dir/$s.jsonl";
        next if -l $p || !-f $p;
        open(my $fh, '<:raw', $p) or next;
        my ($n, @got) = (0, 0, 0);
        while (defined(my $l = <$fh>)) {
            $n += length $l;
            for my $k (0, 1) { $got[$k] ||= $holds->($l, $want[$k]) }
            return $s if $got[0] && $got[1];
            last if $n >= $FORK_SCAN_MAX;
        }
    }
    return undef;
}

# _fork_row(line, sid) -> (1 when the row is the fork's own, the session it was copied from | undef)
sub _fork_row {
    my ($l, $sid) = @_;
    my $id = qr/"([0-9A-Za-z][0-9A-Za-z._-]{0,127})"/;
    if (index($l, '"forkedFrom"') >= 0 && $l =~ /"forkedFrom"\s*:\s*(?:\{[^{}]*?"sessionId"\s*:\s*)?$id/) {
        return (0, real_sid($1, $sid) ? $1 : undef);
    }
    return (0, undef) unless index($l, '"sessionId"') >= 0 && $l =~ /"sessionId"\s*:\s*$id/;
    return (1, undef) if $1 eq $sid;
    return (0, real_sid($1, $sid) ? $1 : undef);
}

# Verdict 13 rule 1 as written (P1-P4): copied history is the owner's typing only along its lineage. The rows before
# this session's first own row (the row `check_quotes` first reads this session's id on) are read as runs by sessionId,
# oldest first: a row of one session standing where another session's rows resume after it (that session's rows both
# before and after it) stood after that session's own rows, so it is that session's row of another session, and in
# every fork copied from it (nested forks too). Decided by sessionId and position only, never by words or times; rows
# with no top-level string sessionId are no session's rows. _lineage(path, sid) returns each copied session's span,
# [byte offset of its first row, of its last row, session id], ordered by the first, and the byte offset of this
# session's first own row (undef: none). A row of another session that no
# session's rows stand both before and after (first in the transcript, or after the last row of every session before
# it) reads as copied history: the fork-of-a-fork form (the docs' loss list names it). Fail safe the other way: a row
# of a lineage session between two rows of another session reads the same way (marked, replacing nothing, counted).
# VERDICT-14 rule 3 (P1-P4; R14L-02, R14L-04): a row's session is its decoded top-level sessionId (_row_sid), read the
# same way here and in every test of session_test; this session's own row is one whose decoded top-level id is this
# session's, never a raw match elsewhere on the line (a copied row holding this session's id in a nested object, or
# in a first key the decoder replaces, ends no prefix).
my %LIN;
sub _lineage {
    my ($path, $sid) = @_;
    my @st = stat($path);
    # (one read per transcript state: the quote check and the count read the same prefix in one run)
    my $ck = join "\0", $path, $sid, $st[7] // -1, $st[9] // -1, $st[1] // -1;
    return @{ $LIN{$ck} } if $LIN{$ck};
    open(my $fh, '<:raw', $path) or return ([], undef);
    my (%sp, @ord, $own);
    my $pos = 0;
    while (defined(my $line = <$fh>)) {
        die "rulings-deadline\n" if $rulingspages::LATE;
        my $off = $pos;
        $pos += length $line;
        my ($has, $s) = _row_sid($line);
        next unless defined $s;
        if ($s eq $sid) { $own = $off; last }
        if (my $x = $sp{$s}) { $x->[1] = $off } else { push @ord, ($sp{$s} = [$off, $off, $s]) }
    }
    close $fh;
    %LIN = () if keys %LIN > 8;
    $LIN{$ck} = [ \@ord, $own ];
    return (\@ord, $own);
}

# session_test(path, sid) -> code ref (raw line, byte offset) -> 1 when that row is another session's row, decided by
# its sessionId and position only, never by its words (asked in file order). Round 13 root ruling on R12L-04: a row
# whose session is not this session's and that stands at or after this session's first own row; verdict 13 rule 1:
# before that row, a copied row with another session's rows both before and after it (_lin_foreign). VERDICT-14 rule 3:
# the session is _row_sid's, the same reading as _lineage's: a row with a top-level sessionId that is no JSON string
# (a number, `null`, `true`, an object; decided by the row's raw text, never by the decoded value's characters) is no
# session's row, so never the owner's typing: 1. A row with no top-level sessionId key reads as this session's (0: the
# limit the docs' loss list names). VERDICT-14 rule 1: the same test decides every row type, the assistant's too.
# VERDICT-14 rule 2 (P2, P5; RDC14-01): a row this test reads as another session's covers no input, its own typing
# included (`lf`), wherever it stands (round 15 lane B set 2: in the own-id and forkedFrom copy models a fork's copied rows
# stand after its first own row, so the same copied row of another session is read there by the later-row test).
# R22A-04 (P1, P2; the root's call, the long-term option): _own_lineage(path, sid) -> {session id => 1} of the sessions
# a fork's copied rows were confirmed from by their own transcripts (_own_copy_parent): the fork's parent, then that
# parent's own parent read the same way from its transcript beside this one, up to $FORK_DEPTH; {} when no parent is
# confirmed (no transcript there holds the copy: the copied rows are then read by position alone, as before).
my %OWNL;
sub _own_lineage {
    my ($path, $sid) = @_;
    my @st = stat($path);
    my $ck = join "\0", $path, $sid, $st[7] // -1, $st[9] // -1, $st[1] // -1;
    return $OWNL{$ck} if $OWNL{$ck};
    my %l;
    my ($dir) = $path =~ m{\A(.*)/[^/]+\z};
    my ($s, $p) = ($sid, $path);
    for (1 .. $FORK_DEPTH) {
        last unless defined $dir;
        my (undef, undef, $c) = _transcript_parent($s, $p);
        last unless defined $c && !$l{$c} && $c ne $sid;
        $l{$c} = 1;
        ($s, $p) = ($c, "$dir/$c.jsonl");
        last if -l $p || !-f $p;
    }
    %OWNL = () if keys %OWNL > 8;
    return $OWNL{$ck} = \%l;
}

# _copy_held(dir, session, line) -> 1 when the lineage session's own transcript beside this one holds that copied row:
# a row there whose top-level uuid is the copy's own (or the message a top-level forkedFrom object names, `messageUuid`)
# and whose `message` is the copy's, compared as decoded values (P1, P3: othfirst holds per row, so a copied row of
# yours counts as your typing only when the session it was copied from holds that row, its words included; round 25
# lane B attack set A2: the lineage proof reads only the copy's first and last rows, and a row between them with
# other words read as yours). A row with no `"user"` text cannot be your typing and is not read. By form: decoded
# values, never words; not held (no transcript, no such row, other words, a read cut at $FORK_SCAN_MAX) reads 0.
#
# VERDICT-25 rule 2 (P1, P2; R25L-01, R25L-02): the session it names holds the row as that session's own typing. The row
# there passes that transcript's own session test (its session id is that session's, or a copy of its own lineage that
# the lineage holds in turn, up to $FORK_DEPTH), so another session's row in it (a relay, a teammate, its queued message)
# holds no copy the fork wrote under its own id. Its whole input is the copy's, compared as decoded values: the row type,
# the message, a queued command's attachment, the origin and the meta and sidechain marks. Every row form is read: there
# is no `"user"`-token shortcut, so a copied queued message is held only by that row with those words.
my %HELDX;
our $HELD_D = 0;
my @HELD_KEYS = qw(type message attachment origin isMeta isSidechain);
sub _copy_held {
    my ($dir, $s, $l, $seen) = @_;
    return 0 unless defined $dir;
    return 0 if $HELD_D >= $FORK_DEPTH;
    local $HELD_D = $HELD_D + 1;
    my $p = "$dir/$s.jsonl";
    # (the transcript is stat'ed and opened once per test, `$seen`, its index made once per process and version)
    my $h = ($seen //= {})->{$p} //= do {
        my @st = -l $p || !-f $p ? () : stat($p);
        my $fh;
        @st && open($fh, '<:raw', $p) ? { ck => join("\0", $p, $st[7] // -1, $st[9] // -1, $st[1] // -1), fh => $fh } : {};
    };
    return 0 unless $h->{fh};
    my $ck = $h->{ck};
    my $ix = $HELDX{$ck};
    unless ($ix) {
        %HELDX = () if keys %HELDX > 8;
        $ix = $HELDX{$ck} = {};
        my $fh = $h->{fh};
        seek($fh, 0, 0) or return 0;
        my $n = 0;
        while (defined(my $r = <$fh>)) {
            # (every row form: a queued message, a reply and a system row are copied too)
            push @{ $ix->{$1} }, $n while $r =~ /"uuid"\s*:\s*"([^"\\]{1,128})"/g;
            $n += length $r;
            last if $n >= $FORK_SCAN_MAX;
        }
    }
    my $fh = $h->{fh};
    my $at = sub {
        my ($o) = @_;
        seek($fh, $o, 0) or return undef;
        my $r = <$fh>;
        return $r;
    };
    # (fast, unread: a copy whose line equals a row's there but for the session, uuid and forkedFrom keys, that row
    # found by a uuid the copy's line names, is held: the psid copy is the same line, the ffobj copy the same line
    # with the fork's id and the object. Else both rows are decoded and their messages compared.)
    my $norm = sub {
        my $x = $_[0] =~ s/[\r\n]+\z//r;
        $x =~ s/"sessionId"\s*:\s*(?:"[^"\\]*"|null)//g;
        $x =~ s/"uuid"\s*:\s*(?:"[^"\\]*"|null)//g;
        $x =~ s/"parentUuid"\s*:\s*(?:"[^"\\]*"|null)//g;
        $x =~ s/"forkedFrom"\s*:\s*\{[^{}"]*(?:"[^"\\]*"[^{}"]*)*\}//g;
        $x =~ s/,(?:\s*,)+/,/g;
        $x =~ s/\{\s*,/{/g;
        $x =~ s/,\s*\}/}/g;
        return $x;
    };
    # (the row there must be that session's own typing in its own transcript: its own session test, made once per test
    # and transcript, `$seen`; asked out of file order it can only read a row as another session's, the fail-safe side)
    my $own = sub { my ($r, $o) = @_; my $t = $seen->{"\0st\0$p"} //= session_test($p, $s); return !$t->($r, $o) };
    my $lw;
    my %k;
    $k{$1} = 1 while $l =~ /"uuid"\s*:\s*"([^"\\]{1,128})"/g;
    $k{$1} = 1 while $l =~ /"messageUuid"\s*:\s*"([^"\\]{1,128})"/g;
    for my $k (keys %k) {
        for my $o (@{ $ix->{$k} || [] }) {
            my $r = $at->($o);
            next unless defined $r;
            return $own->($r, $o) ? 1 : 0 if $r eq $l || ($norm->($r) eq ($lw //= $norm->($l)));
        }
    }
    my $j = eval { jsonc::decode($l) };
    return 0 unless ref $j eq 'HASH';
    my $f = $j->{forkedFrom};
    my $k = ref $f eq 'HASH' && defined $f->{messageUuid} && !ref $f->{messageUuid} ? $f->{messageUuid} : $j->{uuid};
    return 0 unless defined $k && !ref $k && length $k;
    my $want = jsonc::encode([ map { $j->{$_} } @HELD_KEYS ]);
    for my $o (@{ $ix->{$k} || [] }) {
        my $r = $at->($o);
        my $pj = defined $r ? eval { jsonc::decode($r) } : undef;
        next unless ref $pj eq 'HASH' && defined $pj->{uuid} && !ref $pj->{uuid} && $pj->{uuid} eq $k;
        return $own->($r, $o) ? 1 : 0 if jsonc::encode([ map { $pj->{$_} } @HELD_KEYS ]) eq $want;
    }
    return 0;
}

sub session_test {
    my ($path, $sid) = @_;
    my ($lin, $own) = _lineage($path, $sid);
    my $lst = {};
    # (R22A-04: with a lineage its own transcripts confirm, a copied row of a session outside it is another session's row
    # in the lineage's transcript, wherever it stands, and a lineage row is read against the lineage's own spans only, so
    # another session's rows around it, or last before the fork, never make it foreign or a parent)
    my $ol = _own_lineage($path, $sid);
    my $olin = %$ol ? [ grep { $ol->{ $_->[2] } } @$lin ] : undef;
    my ($dir) = $path =~ m{\A(.*)/[^/]+\z};
    my (%held, $hseen);
    my $held = sub { my ($s, $l, $at) = @_; return $held{ $at // $l } //= _copy_held($dir, $s, $l, $hseen //= {}) };
    return sub {
        my ($l, $at) = @_;
        return 0 unless defined $l;
        # othfirst (round 25, the root's call on lane A's round-24 open call 1; P1, the fail-safe direction): a row copied
        # from another session counts as the owner's typing only when that session's own transcript beside this one holds
        # the copy (`$ol`, _own_lineage). A row whose top-level forkedFrom names a session outside that lineage is that
        # session's row, whatever its sessionId (the forkedFrom copy model writes the fork's own id on it). By form only
        # (the key in its literal form, as _copied and _fork_row read it; decoded only when the raw read cannot settle it:
        # one forkedFrom key, no escape, naming a lineage session reads as the row's sessionId reads, whether that key is
        # the top-level one or a nested one)
        my $fk = index($l, '"forkedFrom"');
        if ($fk >= 0) {
            my $raw = index($l, '"forkedFrom"', $fk + 1) < 0 && index($l, '\\u') < 0 ? (_fork_row($l, $sid))[1] : undef;
            my $ls = defined $raw && $ol->{$raw} ? $raw : undef;
            unless (defined $ls) {
                my $f = _row_from($l, $sid);
                return 1 if defined $f && !$ol->{$f};
                $ls = $f;
            }
            # (othfirst per row, _copy_held: a copy naming a lineage session is yours only when that session holds it)
            return 1 if defined $ls && !$held->($ls, $l, $at);
        }
        if (defined $own && $at >= $own) {
            # (no escape and one sessionId key on the line, this session's: the top-level key is that one or there is
            # none, and both read 0, as _row_sid would)
            my $k = index($l, '"sessionId"');
            return 0 if $k < 0 && index($l, '\\u') < 0;
            if ($k >= 0 && index($l, '"sessionId"', $k + 1) < 0 && index($l, '\\u') < 0 && index($l, $sid) >= 0) {
                pos($l) = $k;
                return 0 if $l =~ /\G"sessionId"\s*:\s*"\Q$sid\E"/gc;
            }
        }
        my ($has, $s) = _row_sid($l);
        return 0 unless $has;
        return 1 unless defined $s;
        return $s ne $sid ? 1 : 0 if defined $own && $at >= $own;
        if ($olin) {
            return 1 if !$ol->{$s} || _lin_foreign($olin, $lst, $at, $s);
            return $held->($s, $l, $at) ? 0 : 1;
        }
        # (othfirst: with no session's own transcript holding the copy, every copied row of another session is that
        # session's row: copied rows first in a transcript are no longer read as the owner's typing by position alone)
        return 1;
    };
}

# _row_from(line, sid) -> the session a row's top-level `forkedFrom` names (its `sessionId` when it is an object, the value
# when it is a string), when that is a real session id other than sid; else undef. Decoded, so a key inside a nested object
# or a string is never it.
sub _row_from {
    my ($l, $sid) = @_;
    my $j = eval { jsonc::decode($l) };
    return undef unless ref $j eq 'HASH' && exists $j->{forkedFrom};
    my $f = $j->{forkedFrom};
    $f = $f->{sessionId} if ref $f eq 'HASH';
    return defined $f && !ref $f && real_sid($f, $sid) ? $f : undef;
}

# _lin_foreign(spans, state, offset, session) -> 1 when another session's rows stand both before and after the row at
# that byte offset among the copied rows. Rows are asked in file order: `state` keeps the sweep (the spans begun before
# the offset, and the two that end last, of two sessions).
sub _lin_foreign {
    my ($sp, $st, $at, $s) = @_;
    return 0 unless defined $at && @$sp;
    while (($st->{i} //= 0) < @$sp && $sp->[ $st->{i} ][0] < $at) {
        my $x = $sp->[ $st->{i}++ ];
        if (!$st->{b1} || $x->[1] > $st->{b1}[1]) { $st->{b2} = $st->{b1}; $st->{b1} = $x }
        elsif (!$st->{b2} || $x->[1] > $st->{b2}[1]) { $st->{b2} = $x }
    }
    my $c = $st->{b1} && $st->{b1}[2] ne ($s // "\0") ? $st->{b1} : $st->{b2};
    return $c && $c->[1] > $at ? 1 : 0;
}

# _row_sid(line) -> (1 when the row has a top-level sessionId key, its value when that is a JSON string), as the
# decoder reads the row (strings skipped whole, so a key inside a nested object or a string is never it; a key or value
# with escapes is decoded; of keys given twice the last, as the decoder keeps), from the row's raw text: a value that is
# no string (a number the decoder may make `Inf`, `null`, `true`, an object) gives (1, undef). (0, undef): no such key.
# The read stops after the first such key when no later `"sessionId"` and no `\u` escape follows it on the line.
sub _row_sid {
    my ($l) = @_;
    return (0, undef) if !defined $l || index($l, '"sessionId"') < 0 && index($l, '\\u') < 0;
    my ($d, $v, $has) = (0, undef, 0);
    my $unq = sub { my $r = eval { jsonc::decode('"' . $_[0] . '"') }; return defined $r && !ref $r ? $r : undef };
    my $str = sub {
        my ($s) = @_;
        my $e = $s;
        while (1) {
            $e = index($l, '"', $e);
            return undef if $e < 0;
            my ($k, $bs) = ($e - 1, 0);
            while ($k >= $s && substr($l, $k, 1) eq '\\') { $bs++; $k-- }
            last unless $bs % 2;
            $e++;
        }
        return $e;
    };
    pos($l) = 0;
    while ($l =~ /([{}\[\]"])/g) {
        my $c = $1;
        if ($c eq '"') {
            my $s = pos($l);
            my $e = $str->($s) // return ($has, $v);
            my $w = substr($l, $s, $e - $s);
            pos($l) = $e + 1;
            next unless $d == 1 && $l =~ /\G\s*:\s*/gc;
            $w = $unq->($w) if index($w, '\\') >= 0;
            next unless defined $w && $w eq 'sessionId';
            ($has, $v) = (1, undef);
            if ($l =~ /\G"/gc) {
                my $vs = pos($l);
                my $ve = $str->($vs) // return (1, undef);
                $v = substr($l, $vs, $ve - $vs);
                $v = $unq->($v) if index($v, '\\') >= 0;
                pos($l) = $ve + 1;
            }
            return (1, $v) if index($l, '"sessionId"', pos($l)) < 0 && index($l, '\\u', pos($l)) < 0;
            next;
        }
        $d += ($c eq '{' || $c eq '[') ? 1 : -1;
    }
    return ($has, $v);
}

sub _fork_docs {
    my ($sid, %o) = @_;
    my $depth = $o{depth} // 0;
    return [] if $depth >= $FORK_DEPTH;
    my ($ps, $at) = defined $o{parent} ? ($o{parent}, undef) : fork_parent($sid);
    return [] unless real_sid($ps, $sid) && !$o{seen}{$ps};
    my $cut = util::parse_iso($at // '');
    my $since = eval { sessions::own_since($sid) };
    $cut = $since if defined $since && (!defined $cut || $since < $cut);
    my ($pd) = docs_for($ps, undef, depth => $depth + 1, seen => { %{ $o{seen} || {} }, $sid => 1 });
    return [ map { { %$_, import => $_->{import} // $ps } } grep { !defined $cut || ($_->{cepoch} // $_->{epoch} // 0) <= $cut } @$pd ];
}

# Round 23 (P5; by form and position, never by words): copied_uncovered(sid, transcript, write => 1) -> how many
# compaction summaries in the session's copied history no document its pages read holds. The copied history is every
# row older than the session's first start (sessions::own_start; with no start record yet, now), whatever its
# sessionId (a fork's copy keeps its parent's times in every copy model), read from the transcript's start up to the
# first row of its own at or after that start (at most $FORK_SCAN_MAX bytes); a summary there is a main user row with
# isCompactSummary (transcript::summary_facts: its marker nonce and normalized body sha256). A document holds it when
# its nonce or its body sha256 is that summary's, as reconcile proves a copy. So a fork whose parent's summary was
# never saved (the setting off at that PostCompact, a fork before the parent's next Stop), or whose copied rows name a
# session further back than the one that wrote the summary (an own-id copy of a fork made with another copy model), is
# named by a line instead of nothing. The summaries' facts (no text) and how many no document holds (`open`) are noted
# in rulings/copied.json; the transcript is read again until a scan reached a row the session wrote after its start
# (`end`: copied rows never change after that). While `open` is not 0 the fork's compaction words and resume block keep
# the 0.1.18 words (sessions::fork_unknown), as for a fork whose parent is not known: its pages cannot show those rulings.
sub _copied_note { my ($sid) = @_; my $wd = rc::watch(); return defined $wd && real_sid($sid) ? "$wd/$sid/rulings/copied.json" : undef }

sub _copied_facts {
    my ($sid, $tp) = @_;
    my $np = _copied_note($sid);
    my $j = defined $np && -f $np ? eval { jsonc::decode(util::read_file($np, 65536) // '') } : undef;
    $j = undef unless ref $j eq 'HASH' && ref $j->{sums} eq 'ARRAY';
    return ($j->{sums}, $j, 1) if $j && $j->{end};
    return (undef, $j, 0) unless defined $tp && !ref $tp && -f $tp;
    my $st = eval { sessions::own_start($sid) };
    my $since = ref $st eq 'HASH' && defined $st->{since} ? $st->{since} : util::now();
    open(my $fh, '<:raw', $tp) or return undef;
    my ($n, $end, @s) = (0, 0);
    while (defined(my $l = <$fh>)) {
        die "rulings-deadline\n" if $rulingspages::LATE;
        $n += length $l;
        my ($own) = _fork_row($l, $sid);
        if ($own && $l =~ /"timestamp"\s*:\s*"([^"]{10,40})"/) {
            my $e = util::parse_iso($1);
            if (defined $e && $e >= $since) { $end = 1; last }
        }
        if (index($l, 'isCompactSummary') >= 0) {
            my $j = eval { jsonc::decode($l) };
            if (ref $j eq 'HASH' && !$j->{isSidechain}) {
                my $e = defined $j->{timestamp} && !ref $j->{timestamp} ? util::parse_iso($j->{timestamp}) : undef;
                my $f = !defined $e || $e < $since ? transcript::summary_facts($l) : undef;
                push @s, { n => $f->{n}, h => $f->{h} } if $f;
            }
        }
        last if $n >= $FORK_SCAN_MAX || @s >= 64;
    }
    close $fh;
    return (\@s, $j, $end);
}

sub copied_uncovered {
    my ($sid, $tp, %a) = @_;
    my ($s, $j, $end) = _copied_facts($sid, $tp);
    my $k = ref $s eq 'ARRAY' && @$s ? _uncovered($sid, $s) : 0;
    my $np = _copied_note($sid);
    if ($a{write} && defined $np && ref $s eq 'ARRAY' && (!$j || !$j->{end} != !$end || ($j->{open} // -1) != $k || @{ $j->{sums} } != @$s)) {
        eval { util::write_atomic($np, jsonc::encode_bytes(jsonc::obj(v => 1, sums => [ map { jsonc::obj(n => $_->{n}, h => $_->{h}) } @$s ],
                                                                       end => jsonc::bool($end ? 1 : 0), open => $k, at => util::iso(util::now()))) . "\n", 0600) };
    }
    return $k;
}

sub _uncovered {
    my ($sid, $s) = @_;
    my ($docs) = docs_for($sid, undef);
    my (%n, %h);
    for my $d (@$docs) {
        next if ($d->{kind} // '') eq 'handoff' || !defined $d->{path};
        my ($sha, $fm) = eval { copies::copy_sha($d->{path}) };
        next if copies::is_pointer($fm);    # it holds no ruling, so it covers none
        if (ref $fm eq 'HASH' && %$fm) {
            $n{ $fm->{nonce} } = 1 if defined $fm->{nonce} && !ref $fm->{nonce} && length $fm->{nonce};
            $h{$sha} = 1 if defined $sha;
            next;
        }
        my $raw = util::read_file($d->{path}) // next;
        next if copies::stub_scan($raw);
        my $x = detect::scan($raw);
        $n{ $x->{nonce} } = 1 if defined $x->{nonce};
        $h{ sha::hex256($x->{normalized}) } = 1 if defined $x->{normalized};
    }
    return scalar grep { !((defined $_->{n} && $n{ $_->{n} }) || (defined $_->{h} && $h{ $_->{h} })) } @$s;
}

# The pins of the sessions a document list imports from (the nearest parent's first).
sub _import_pins {
    my ($docs) = @_;
    my (%out, %seen);
    for my $s (grep { defined && !$seen{$_}++ } map { $_->{import} } @$docs) {
        my $p = pins_of($s);
        $out{$_} //= $p->{$_} for keys %$p;
    }
    return \%out;
}

# ---------------------------------------------------------------- the summary of the latest compaction
# (verdict 2 rule 9, SC2-01). A classic PostCompact cannot prove its summary's scope, so the saved
# copy waits for the next Stop (lib/postcompact.pm: copy_deferred why=scope), and the pages after
# the compaction would show the record one compaction behind. The rulings PostCompact of a main
# session (cmd/hook.pl) notes the summary's stash (<sid>/pending/<id6>.post.md, the plugin's own
# transient raw stash) here by id6, the summary's sha256 and the time: content-free. A noted stash
# that is still there counts as a summary copy dated at its compaction while no saved main copy
# holds that summary (the copy's own summary sha256, lib/copies.pm copy_sha).
our $STASH_KEEP = 8;

sub _stash_path { my ($sid) = @_; my $w = rc::watch(); return defined $w ? "$w/$sid/rulings/stash.json" : undef }

# stash_notes(sid) -> [{id6, sha, at, epoch}], oldest first.
sub stash_notes {
    my ($sid) = @_;
    my $p = _stash_path($sid) // return [];
    my $raw = util::read_file($p, 65536) // return [];
    my $j = eval { jsonc::decode($raw) };
    return [] unless ref $j eq 'HASH' && ref $j->{list} eq 'ARRAY';
    my @l;
    for my $x (@{ $j->{list} }) {
        next unless ref $x eq 'HASH' && ($x->{id6} // '') =~ /\A(?:[0-9a-f]{6}|h[0-9a-f]{5}(?:-[0-9]+)?)\z/ && ($x->{sha} // '') =~ /\A[0-9a-f]{64}\z/;
        my $e = util::parse_iso($x->{at} // '') // next;
        push @l, { id6 => $x->{id6}, sha => $x->{sha}, at => $x->{at}, epoch => $e };
    }
    return [ sort { $a->{epoch} <=> $b->{epoch} } @l ];
}

# note_stash(sid, id6, summary sha256): this main PostCompact's summary, noted (the newest
# $STASH_KEEP kept).
sub note_stash {
    my ($sid, $id6, $sha) = @_;
    return unless defined $id6 && defined $sha && $sha =~ /\A[0-9a-f]{64}\z/;
    my $p = _stash_path($sid) // return;
    my @l = grep { $_->{id6} ne $id6 } @{ stash_notes($sid) };
    push @l, { id6 => $id6, sha => $sha, at => util::iso_ms(util::now()) };
    splice @l, 0, @l - $STASH_KEEP if @l > $STASH_KEEP;
    util::write_atomic($p, jsonc::encode_bytes(jsonc::obj(v => 1, list => [ map { jsonc::obj(id6 => $_->{id6}, sha => $_->{sha}, at => $_->{at}) } @l ])) . "\n", 0600);
}

# _stash_docs(sid, [docs so far]) -> ([stash documents], behind): each noted stash still in
# pending/ whose summary no saved main copy holds; behind is 1 when the newest note's summary is in
# no document (its stash gone, no copy holding it, nothing published since).
sub _stash_docs {
    my ($sid, $docs) = @_;
    my $notes = stash_notes($sid);
    # a main compaction under way (its PreCompact marked it, its PostCompact has not run yet: Claude
    # Code has run SessionStart(compact) before PostCompact): its summary is in no document yet
    my $mark = compacting($sid);
    return ([], $mark ? 1 : 0) unless @$notes;
    my $w = rc::watch() // return ([], 0);
    my (@out, %held);
    for my $n (@$notes) {
        for my $d (grep { ($_->{kind} // '') eq 'copy' && ($_->{epoch} // 0) >= $n->{epoch} - 2 } @$docs) {
            my ($sha) = copies::copy_sha($d->{path});
            next unless defined $sha && $sha eq $n->{sha};
            $held{ $n->{id6} } = 1;
            # (round 20, P5; lane B's S3-01: a copy saved after its compaction holds that compaction's summary, so it
            # belongs to the session's history from the compaction on: `cepoch`, the noted time, is what a fork's cut
            # and a linked session's cut read, so a fork made between the compaction and the copy's save keeps it)
            $d->{cepoch} = $n->{epoch} if $n->{epoch} < ($d->{cepoch} // $d->{epoch} // 0);
        }
        next if $held{ $n->{id6} };
        my $p = "$w/$sid/pending/$n->{id6}.post.md";
        if (-f $p && !-l $p) {
            push @out, { path => $p, kind => 'copy', stash => 1, date => $n->{at}, epoch => $n->{epoch} };
            $held{ $n->{id6} } = 1;
            next;
        }
        # verdict 3 DC3-06: the stash is gone because its copy was saved unattributed (a scope no
        # check could prove); this main PostCompact noted that summary, so the copy holding it (by
        # id6 and the summary's sha256) stands in for the stash
        if (my $c = _unattributed($sid, $n)) { push @out, $c; $held{ $n->{id6} } = 1 }
    }
    my $last = $notes->[-1];
    my $behind = $held{ $last->{id6} } || grep({ ($_->{epoch} // 0) >= $last->{epoch} } @$docs) ? 0 : 1;
    $behind = 1 if $mark;
    return (\@out, $behind);
}

# _unattributed(sid, note) -> the session's unattributed copy of a noted main summary
# (<bucket>/compact/unattributed/<stamp>_<sid8>_<id6>.md holding the note's sha256), or undef.
sub _unattributed {
    my ($sid, $n) = @_;
    my $sid8 = substr($sid, 0, 8);
    for my $root (rc::read_roots()) {
        for my $repo (grep { !/\A\./ } util::list_dir($root)) {
            for my $top (grep { !/\A\./ } util::list_dir("$root/$repo")) {
                my $dir = "$root/$repo/$top/compact/unattributed";
                next unless -d $dir;
                for my $f (util::list_dir($dir)) {
                    next unless $f =~ /\A[0-9]{4}-[0-9]{2}-[0-9]{2}_[0-9]{2}-[0-9]{2}-[0-9]{2}_\Q$sid8\E_\Q$n->{id6}\E\.md\z/;
                    my ($sha, $fm) = copies::copy_sha("$dir/$f");
                    next unless defined $sha && $sha eq $n->{sha} && ref $fm eq 'HASH' && ($fm->{session_id} // '') eq $sid;
                    return { path => "$dir/$f", kind => 'copy', date => $fm->{date} // $n->{at}, epoch => util::parse_iso($fm->{date} // '') // $n->{epoch} };
                }
            }
        }
    }
    return undef;
}

# The mark of a main compaction under way (content-free): its PreCompact writes it (cmd/hook.pl), the
# SessionStart(compact) page 1 that renders before its PostCompact adds what it rendered (`ss`: a
# hash of the rows, the page count), and its PostCompact removes it. A mark older than
# $COMPACTING_MAX_S (a compaction that never finished) is ignored.
our $COMPACTING_MAX_S = 1800;
sub _compacting_path { my ($sid) = @_; my $w = rc::watch(); return defined $w ? "$w/$sid/rulings/compacting.json" : undef }

# compacting(sid) -> the mark {at, epoch, ss}, or undef.
sub compacting {
    my ($sid) = @_;
    my $p = _compacting_path($sid) // return undef;
    my $raw = util::read_file($p, 4096) // return undef;
    my $j = eval { jsonc::decode($raw) };
    return undef unless ref $j eq 'HASH';
    my $e = util::parse_iso($j->{at} // '') // return undef;
    return undef if util::now() - $e > $COMPACTING_MAX_S;
    $j->{epoch} = $e;
    return $j;
}

# (VERDICT-17 rule 3: `wr => 1`, PreCompact's window check finished; it is kept when SessionStart adds `ss`, and `ss`
# when it is added)
sub mark_compacting {
    my ($sid, %ss) = @_;
    my $p = _compacting_path($sid) // return;
    my $wr = delete $ss{wr};
    my $old = (%ss || $wr) ? compacting($sid) : undef;
    return if (%ss || $wr) && !$old;
    my $tr = sub { my ($v) = @_; return ref $v && "$v" eq 'true' ? 1 : 0 };
    $wr = 1 if $old && $tr->($old->{wr});
    my $keep = !%ss && $old && ref $old->{ss} eq 'HASH' ? $old->{ss} : undef;
    util::write_atomic($p, jsonc::encode_bytes(jsonc::obj(v => 1, at => ($old ? $old->{at} : util::iso_ms(util::now())),
                                                           ($wr ? (wr => jsonc::true()) : ()),
                                                           (%ss ? (ss => jsonc::obj(map { ($_ => $ss{$_}) } sort keys %ss))
                                                                : $keep ? (ss => jsonc::obj(map { ($_ => $keep->{$_}) } sort keys %$keep)) : ()))) . "\n", 0600);
}

sub clear_compacting { my ($sid) = @_; my $p = _compacting_path($sid) // return; unlink $p }

# VERDICT-18 rule 2 (P2; R18L-04, R18DC-01, R18DC-04): the last window check that finished (rulings::check under a hook's
# deadline: PreCompact's, PostCompact's, a start's, an owed prompt's), as the transcript it read and that file's size when
# it began (content-free). A render that runs no check of its own rests on it only while the transcript after that size
# holds no row that can be an owner input (unread_since), so the unread state outlives the compaction mark that PostCompact
# removes, a check that did not finish writes nothing, and a setting turned on between hooks finds no finished check.
sub _checked_path { my ($sid) = @_; my $w = rc::watch(); return defined $w ? "$w/$sid/rulings/checked.json" : undef }

# note_checked(sid, transcript path (bytes), its size when the check began)
sub note_checked {
    my ($sid, $tp, $size) = @_;
    my $p = _checked_path($sid) // return;
    return unless defined $tp && defined $size && $size =~ /\A[0-9]+\z/;
    util::write_atomic($p, jsonc::encode_bytes(jsonc::obj(v => 1, at => util::iso_ms(util::now()), size => 0 + $size, tp => util::text($tp) // ''))
                           . "\n", 0600);
}

# checked(sid) -> {at, size, tp} of the last finished window check, or undef.
sub checked {
    my ($sid) = @_;
    my $p = _checked_path($sid) // return undef;
    my $raw = util::read_file($p, 8192) // return undef;
    my $j = eval { jsonc::decode($raw) };
    return ref $j eq 'HASH' && defined $j->{size} && $j->{size} =~ /\A[0-9]+\z/ && defined $j->{tp} && !ref $j->{tp} ? $j : undef;
}

# The most a render reads after the last check's size to prove no input came since; past it the render is unread.
our $SINCE_MAX = 4 << 20;

# unread_since(sid, transcript path (bytes)) -> 0 when the last finished window check read this transcript and no row after
# the size it began at can be an owner input, else 1 (no finished check, another transcript, a shorter or rewritten file, a
# tail past $SINCE_MAX, a line that does not decode). By the row's form alone, never its words: every row of type `user`
# but a compaction's summary row (an input, a command, a rejection, a dialog answer, an interrupt, an image, a tool result
# alike), a queued command, and a queue operation can be an input; an assistant, system or hook attachment row cannot.
sub unread_since {
    my ($sid, $tp) = @_;
    my $c = checked($sid) or return 1;
    return 1 unless defined $tp && $c->{tp} eq (util::text($tp) // '');
    return inputs_after($tp, $c->{size});
}

# inputs_after(transcript path (bytes), size) -> 0 when no row of that transcript after size can be an owner input, else 1
# (no such file, a shorter or rewritten file, a tail past $SINCE_MAX, a line that does not decode): unread_since's test
# for a check whose size is kept elsewhere (VERDICT-20 rule 2: the check that backed a /clear link, rulingspages::linked).
sub inputs_after {
    my ($tp, $from) = @_;
    return 1 unless defined $tp && defined $from && $from =~ /\A[0-9]+\z/;
    my $size = -s $tp;
    return 1 unless defined $size && $size >= $from;
    return 0 if $size == $from;
    return 1 if $size - $from > $SINCE_MAX;
    open(my $fh, '<:raw', $tp) or return 1;
    my $prev = '';
    if ($from > 0) { seek($fh, $from - 1, 0) or return 1; read($fh, $prev, 1) }
    return 1 if $from > 0 && $prev ne "\n";
    # (rows appended while it reads are read too, up to the same bound)
    my $read = 0;
    while (my $line = <$fh>) {
        $read += length $line;
        return 1 if $read > $SINCE_MAX;
        next unless $line =~ /\S/;
        my $j = eval { jsonc::decode($line) };
        return 1 unless ref $j eq 'HASH';
        my $type = $j->{type} // '';
        if ($type eq 'user') { return 1 unless ref $j->{isCompactSummary} && "$j->{isCompactSummary}" eq 'true'; next }
        return 1 if $type eq 'queue-operation';
        return 1 if $type eq 'attachment' && ref $j->{attachment} eq 'HASH' && ($j->{attachment}{type} // '') eq 'queued_command';
    }
    return 0;
}

sub _load {
    my ($d) = @_;
    if ($d->{stash}) {
        # a stash is the raw summary, no frontmatter: dated at its compaction (or a stub: no text)
        my $raw = util::read_file($d->{path}) // return undef;
        $raw = '' if copies::stub_scan($raw);
        return { name => util::text(util::basename($d->{path})), path => $d->{path}, date => $d->{date}, epoch => $d->{epoch} // 0,
                 kind => 'copy', body => util::text($raw), carried => [], foreign => undef };
    }
    my $raw = util::read_file($d->{path}) // return undef;
    my ($fm, $body) = frontmatter::read($raw);
    return undef unless $fm;
    $body = '' if copies::is_pointer($fm);    # its sentence is no summary: a document with no rows
    my @carried;
    my $note = $fm->{ledger_carried};
    if (defined $note && !ref $note) {
        (my $ids = $note) =~ s/sha256.*\z//s;
        while ($ids =~ /(?:\b([0-9a-f]{8}):)?\b([UDX])-0*([0-9]+)\b/g) { push @carried, "$2-" . ($3 + 0) unless defined $1 }
    }
    return { name => util::text(util::basename($d->{path})), path => $d->{path}, date => $fm->{date},
             epoch => util::parse_iso($fm->{date} // '') // 0, kind => $d->{kind}, body => util::text($body), carried => \@carried,
             foreign => $d->{foreign} };
}

sub cache_path { my $d = rc::sid_dir(); return defined $d ? "$d/rulings/index.json" : undef }
sub pins_path  { my $d = rc::sid_dir(); return defined $d ? "$d/rulings/pins.json" : undef }

# pins() -> {"id\tq" => {id, q, prov, at, checked}} from pins.json (none: {}).
sub pins {
    my $p = pins_path() // return {};
    my $raw = util::read_file($p) // return {};
    my $j = eval { jsonc::decode($raw) };
    return {} unless ref $j eq 'HASH' && ref $j->{pins} eq 'ARRAY';
    my %out;
    for my $x (@{ $j->{pins} }) {
        next unless ref $x eq 'HASH' && defined $x->{id} && defined $x->{q} && defined $x->{prov};
        $out{"$x->{id}\t$x->{q}"} = $x;
    }
    return \%out;
}

sub _write_pins {
    my ($sid, $pins, $tsize) = @_;
    my $p = pins_path() // return;
    my @l = map { my $x = $pins->{$_}; jsonc::obj(id => $x->{id}, q => $x->{q}, prov => $x->{prov}, at => $x->{at}, checked => $x->{checked},
                                                  (defined $x->{last} ? (last => $x->{last}) : ()), (defined $x->{lo} ? (lo => $x->{lo}, (defined $x->{lof} ? (lof => $x->{lof}) : ())) : ()), (defined $x->{kl} ? (kl => $x->{kl}, (defined $x->{klf} ? (klf => $x->{klf}) : ())) : ()),
                                                  (defined $x->{qa} ? (qa => $x->{qa}) : ()), (defined $x->{qo} ? (qo => $x->{qo}) : ()),
                                                  (defined $x->{ctx} ? (ctx => $x->{ctx}) : ()), ($x->{nb} ? (nb => jsonc::true()) : ()),
                                                  ($x->{pm} ? (pm => jsonc::true()) : ()), ($x->{lf} ? (lf => jsonc::true()) : ()),
                                                  (defined $x->{aq} ? (aq => $x->{aq}) : ()),
                                                  # verdict 8 rule 1: the unit of record, as a hash and the row's offset (no text)
                                                  (defined $x->{us} ? (us => $x->{us}, (defined $x->{uo} ? (uo => 0 + $x->{uo}) : ())) : ()),
                                                  # (VERDICT-21 rule 2: an exact unit typed in another form, as a hash and the offset)
                                                  (!defined $x->{us} && defined $x->{ue} ? (ue => $x->{ue}, (defined $x->{uo} ? (uo => 0 + $x->{uo}) : ())) : ()),
                                                  # (VERDICT-22 rule 1: the typed unit of record holds a question mark)
                                                  ($x->{uq} ? (uq => jsonc::true()) : ())) }
            sort keys %$pins;
    # tsize: the transcript's size at the check (verdict 7 rule 2: a grown transcript rechecks the pins)
    util::write_atomic($p, jsonc::encode_bytes(jsonc::obj(v => 1, sid => $sid, (defined $tsize ? (tsize => 0 + $tsize) : ()), pins => \@l)) . "\n", 0600);
}

# _pins_tsize([sid]) -> the transcript size pins.json (this session's, or sid's) was last checked at, or undef.
sub _pins_tsize {
    my ($of) = @_;
    my $w = defined $of ? rc::watch() : undef;
    return undef if defined $of && (!defined $w || !real_sid($of));
    my $p = (defined $of ? "$w/$of/rulings/pins.json" : pins_path()) // return undef;
    my $raw = util::read_file($p) // return undef;
    my $j = eval { jsonc::decode($raw) };
    return ref $j eq 'HASH' && defined $j->{tsize} && !ref $j->{tsize} && $j->{tsize} =~ /\A[0-9]+\z/ ? 0 + $j->{tsize} : undef;
}

# The key of a document set and its pins: sha256 over each document's path and sha256 (a
# document whose path, size and mtime match the cache keeps its cached sha256) and the pins.
sub _digests {
    my ($docs, $prev) = @_;
    my %pv = map { ($_->{path} => $_) } @{ ref $prev eq 'ARRAY' ? $prev : [] };
    my @out;
    for my $d (@$docs) {
        my @s = stat $d->{path};
        my ($size, $mtime) = ($s[7] // 0, $s[9] // 0);
        my $c = $pv{ $d->{path} };
        my $sha = $c && ($c->{size} // -1) == $size && ($c->{mtime} // -1) == $mtime ? $c->{sha} : sha::hex256_file($d->{path}) // '';
        push @out, { path => $d->{path}, size => $size, mtime => $mtime, sha => $sha };
    }
    return \@out;
}

sub _key {
    my ($dig, $pins) = @_;
    # the marks nb, pm, uq and lf by truth: a pin check just made holds 1, the same pin read back from pins.json a
    # JSON true, and both must give one key, so the index check caches matches the next reader's.
    # Every pin field the fold or a reader of the index reads is in the key, so a check that changes only one of them
    # builds the index anew (RL-128c): kl, the keep time (verdict 9 rule 3), is the time an older successor must beat
    # to replace the row, and a typing that holds the row's words inside a longer unit moves it alone, `at` and `last`
    # unchanged; klf, lo and lof are that typing's form and the order time with its form; ue is an exact unit typed in
    # another form, uq marks a typed unit of record that holds a question mark; lf (VERDICT-14 rule 2) marks a row read
    # as another session's, which covers no input in the unfiled count (rulingshealth::unfiled reads it from the index
    # rows), and the transcript's growth alone can set it; qo, the order an asked answer was checked against, is copied
    # to the row the unfiled count reads too. Only checked (when the pin was checked) stays out: the fold never reads
    # it.
    my $s = join "\n", (map { "$_->{path}\t$_->{sha}" } sort { $a->{path} cmp $b->{path} } @$dig),
                       map { my $p = $pins->{$_};
                             join "\t", (map { $_ // '' } @$p{qw(id q prov qa at last ctx)}), ($p->{nb} ? 1 : ''), ($p->{pm} ? 1 : ''),
                                        (map { $_ // '' } @$p{qw(aq us uo ue lo lof kl klf qo)}), ($p->{uq} ? 1 : ''),
                                        ($p->{lf} ? 1 : '') } sort keys %$pins;
    return sha::hex256($s);
}

# The document body lines a cached index points at, by document name: {name => [lines]}.
sub _hydrate {
    my ($ix, $docs) = @_;
    my %by_name;
    for my $d (@$docs) { $by_name{ util::text(util::basename($d->{path})) } = $d }
    my %want;
    # a row's line, and the lines its revision (rev) and its checked question (qref) were read from
    my @refs = grep { defined $_->{doc} } @{ $ix->{rows} || [] }, @{ $ix->{open_q} || [] }, map { grep { ref $_ eq 'HASH' } $_->{rev}, $_->{qref} } @{ $ix->{rows} || [] };
    $want{ $_->{doc} } = 1 for @refs;
    my %lines;
    for my $n (keys %want) {
        my $d = $by_name{$n} or return 0;
        my $l = _load($d) or return 0;
        $lines{$n} = [ split /\n/, $l->{body} // '' ];
    }
    for my $r (@refs) {
        my $t = $lines{ $r->{doc} }[ ($r->{line} // 0) - 1 ];
        return 0 unless defined $t && (!defined $r->{lsha} || $r->{lsha} eq _lsha($t));
        $r->{text} = $t;
    }
    return 1;
}

sub _lsha { my $b = $_[0]; utf8::upgrade($b); utf8::encode($b); return substr(sha::hex256($b), 0, 12) }

# index_for(sid, bucket, write => 1) -> (index, 'cached' | 'built'): the cached fold while its key
# matches the documents' digests and the pins, its lines read back from the documents; else a new
# build. With write, a new build replaces the cache (0600, no text). Without write nothing is
# written. Test trace (STORE_TEST_MODE only): each pass in this process, built or cached, adds the
# line `rulings-index N built` or `rulings-index N cached`, so a case sees a hook read the same
# documents twice.
my $PASSES = 0;
sub index_for {
    my ($sid, $bucket, %a) = @_;
    my $pass = ++$PASSES;
    my ($docs, $behind) = docs_for($sid, $bucket, (defined $a{parent} ? (parent => $a{parent}) : ()));
    my $pins = $a{pins} // pins();
    # a fork's imported rows keep the parent's pins (its transcript is where the owner typed them);
    # this session's own pins win for the same id and words
    my $imp = _import_pins($docs);
    $pins = { %$imp, %$pins } if %$imp;
    my $path = cache_path();
    my $cj;
    if (defined $path && -f $path) {
        my $raw = util::read_file($path);
        $cj = defined $raw ? eval { jsonc::decode($raw) } : undef;
        undef $cj unless ref $cj eq 'HASH' && ($cj->{v} // 0) == $V && ($cj->{sid} // '') eq $sid && ref $cj->{rows} eq 'ARRAY';
    }
    my $dig = _digests($docs, $cj ? $cj->{docs} : undef);
    my $key = _key($dig, $pins);
    if ($cj && ($cj->{key} // '') eq $key && _hydrate($cj, $docs)) {
        delete $cj->{$_} for qw(docs);
        $cj->{docs} = scalar @$docs;
        $cj->{behind} = $behind ? 1 : 0;
        $cj->{_pins} = $pins;
        util::trace("rulings-index $pass cached");
        return (derive($cj), 'cached');
    }
    util::trace("rulings-index $pass built");
    my @loaded = grep { defined } map { _load($_) } @$docs;
    my $ix = fold_docs(\@loaded, pins => $pins);
    @$ix{qw(sid built_at key)} = ($sid, util::iso(util::now()), $key);
    util::write_atomic($path, jsonc::encode_bytes(_cache_obj($ix, $dig)) . "\n", 0600) if $a{write} && defined $path;
    $ix->{docs} = scalar @loaded;
    $ix->{behind} = $behind ? 1 : 0;
    $ix->{_pins} = $pins;
    return (derive($ix), 'built');
}

# in_force_hint() -> how many of this session's own rulings were in force at the last index: the
# cached rows (no key check, no fold, no document read) that are U- constraints of no other session,
# not approvals, in an in-force state; 0 with no readable cache. Only a size hint for a deadline
# (hook.pl _index_ms): the cache may be older than the documents.
sub in_force_hint {
    my $path = cache_path() // return 0;
    my $raw = util::read_file($path) // return 0;
    my $j = eval { jsonc::decode($raw) };
    return 0 unless ref $j eq 'HASH' && ref $j->{rows} eq 'ARRAY';
    return scalar grep { ref $_ eq 'HASH' && !defined $_->{ns} && ($_->{id} // '') =~ /(?:\A|:)U-[0-9]/ && !$_->{approval}
                         && ($_->{state} // 'active') =~ /\A(?:active|open|partly)\z/ } @{ $j->{rows} };
}

# The cache: the fold without text (ids, document names, line numbers and a short line hash).
sub _cache_obj {
    my ($ix, $dig) = @_;
    my @rows = map {
        my $r = $_;
        jsonc::obj(id => $r->{id}, base => $r->{base}, ns => $r->{ns}, doc => $r->{doc}, line => $r->{line},
                   lsha => (defined $r->{text} ? _lsha($r->{text}) : undef), first_seen => $r->{first_seen}, q => $r->{q},
                   state => $r->{state}, by => $r->{by}, part_by => $r->{part_by} || [], drift => $r->{drift} // 0,
                   drift_docs => $r->{drift_docs} || [], prov => $r->{prov}, at => $r->{at}, checked_doc => $r->{checked_doc},
                   approval => jsonc::bool($r->{approval}), said => $r->{said}, (defined $r->{msaid} ? (msaid => $r->{msaid}) : ()), tag => jsonc::bool($r->{tag}),
                   oc => jsonc::bool($r->{oc}), qa => $r->{qa}, last => $r->{last}, (defined $r->{kl} ? (kl => $r->{kl}, (defined $r->{klf} ? (klf => $r->{klf}) : ())) : ()), (defined $r->{lo} ? (lo => $r->{lo}, (defined $r->{lof} ? (lof => $r->{lof}) : ())) : ()), ($r->{nb} ? (nb => jsonc::true()) : ()),
                   ($r->{pm} ? (pm => jsonc::true()) : ()), ($r->{lf} ? (lf => jsonc::true()) : ()), (defined $r->{aq} ? (aq => $r->{aq}) : ()),
                   (defined $r->{us} ? (us => $r->{us}, uo => $r->{uo}) : defined $r->{ue} ? (ue => $r->{ue}, uo => $r->{uo}) : ()),
                   (defined $r->{qo} ? (qo => $r->{qo}) : ()), ($r->{uq} ? (uq => jsonc::true()) : ()),
                   rev => _ref_obj($r->{rev}), qref => _ref_obj($r->{qref}))
    } @{ $ix->{rows} || [] };
    return jsonc::obj(v => $V, sid => $ix->{sid}, built_at => $ix->{built_at}, key => $ix->{key}, newest => $ix->{newest},
                      docs => [ map { jsonc::obj(path => $_->{path}, size => $_->{size}, mtime => $_->{mtime}, sha => $_->{sha}) } @$dig ],
                      rows => \@rows, drift => $ix->{drift} // 0,
                      supersede => [ map { jsonc::obj(old => $_->{old}, by => $_->{by}, part => jsonc::bool($_->{part}), at => $_->{at}, doc => $_->{doc}, applied => jsonc::bool($_->{applied})) } @{ $ix->{supersede} || [] } ],
                      open_q => [ map { jsonc::obj(id => $_->{id}, doc => $_->{doc}, line => $_->{line}, lsha => (defined $_->{text} ? _lsha($_->{text}) : undef), asked => $_->{asked}) } @{ $ix->{open_q} || [] } ],
                      reused => [ map { jsonc::obj(id => $_->{id}, texts => $_->{texts}) } @{ $ix->{reused} || [] } ],
                      unpinned => [ map { jsonc::obj(id => $_->{id}, q => $_->{q}, doc => $_->{doc}, line => $_->{line}) } @{ $ix->{unpinned} || [] } ],
                      stray => [ map { jsonc::obj(doc => $_->{doc}, line => $_->{line}) } @{ $ix->{stray} || [] } ],
                      ambiguous => [ map { jsonc::obj(id => $_->{id}, by => $_->{by}, what => $_->{what}, doc => $_->{doc}) } @{ $ix->{ambiguous} || [] } ]);
}

# A line reference of the cache (no text): the document, the line, its short hash, and a date.
sub _ref_obj {
    my ($x) = @_;
    return undef unless ref $x eq 'HASH';
    return jsonc::obj(doc => $x->{doc}, line => $x->{line}, lsha => (defined $x->{text} ? _lsha($x->{text}) : $x->{lsha}), date => $x->{date});
}

# ---------------------------------------------------------------- the quote check

# check_quotes(transcript path, [quote | {q, question}…], sid) -> [{prov, at, last, qa}…] in order,
# or undef when the file is unreadable or no sid is given. Each quote, folded, is looked for in the
# transcript's main rows (a row copied from another session by a fork or resume still holds the
# owner's typing; the own-row rule of approvals is about consent, not words):
#   owner     a whole message, line or sentence of the owner's own words in a row of his typing
#             (transcript::person_input);
#   dialog    a whole answer the owner gave in this session's AskUserQuestion dialog;
#   fragment  only part of a sentence of the owner's own words (no authority);
#   pasted    in a row of his typing, but not his own words (P4, verdict 3 rule 6): inside fenced
#             code, a `>`-quoted line, a pasted-content or IDE tag, a line a paste lead introduces
#             ("You suggested:", "the tool printed:"), or a sentence the same message takes back
#             ("No. …", "Scratch that, …": the sentence before it; no authority);
#   relayed   found only in a user-side row that is not the owner's typing (a relay, a teammate or
#             another session's message, a notification, an SDK row);
#   not_found anywhere else or nowhere.
# `at` is the first matching row's time and `last` the latest one's (ISO). For an answer filed with
# its `answer to` question (P3, verdict 3 rule 2), `qa` says whether the question is the one the
# answer followed: `asked` when it matches, by its words in order, whole sentences or lines of the
# assistant's text since the owner's previous message (a dialog answer: the dialog's question), else
# `unasked`; the times are then the times of the answers that followed it. One pass, every quote at
# once.
# The words of a text without its markdown marks: emphasis (`*`, `**`, `_`, `__`) around words and
# code-span backticks (RL2-14: the owner's `**never**` is the owner's never).
sub _demark {
    my ($s) = @_;
    $s //= '';
    $s =~ s/`([^`\n]+)`/$1/g;
    $s =~ s/(?<![\w*])(\*{1,3}|_{1,3})(?=[^\s*_])(.+?)(?<=[^\s*_])\1(?![\w*])/$2/g;
    return $s;
}

# Verdict 12 rule 2 (P3, P4): lm_strip(line) -> the line after the wordless marks its unit reading and its tier test both
# set aside, one strip shared by both readers and decided by form: a list marker of any kind and depth, then a space: a
# bullet (`-`, `*`, `+` or a bullet sign such as `•`, `◦`, `‣`, `▪`, `►`; never a dash, which leads a signature or an
# aside), an item number of up to three digits or an item letter (`1.`, `2)`, `a)`, `B.`, `(3)`, `(c)`), nested (`- - `,
# `1. - `) and indented. A quote form behind it (a `>` line, a line wholly in quote marks, a speaker, source or stamp
# form) is then read as it is, so a list marker never hides one. (Round 13 self-attack set 1: a bullet sign and an item
# letter hid a quote form. A number of four digits or more can be a year or a value, so it is a word, never a mark, as a
# dash glued to a quote mark is: such a line is no whole quote, and a row filed from it shows the whole message. Set 3:
# a task box after the marker, `- [ ] `, `1. [x] `, is part of it.)
our $LIST_MARK = qr/(?:[-*+\x{2022}\x{2023}\x{2043}\x{2219}\x{25aa}\x{25ab}\x{25a0}\x{25a1}\x{25cf}\x{25cb}\x{25e6}\x{25b8}\x{25b9}\x{25ba}\x{25bb}]|[0-9]{1,3}[.)]|[A-Za-z][.)]|\((?:[0-9]{1,3}|[A-Za-z])\))(?:[ \t]+\[[ xX]\])?/;
sub lm_strip { my ($s) = @_; $s //= ''; $s =~ s/\A\s*(?:$LIST_MARK\s+)+//; return $s }

# P4: which lines of a message the owner typed are his own words -> ([own lines], [pasted lines]).
# a lead line: it ends with a colon (symbols or an emoji may follow it) or a dash, and names a source
# or a report (`You suggested:`, `From the manual:`, `Per the vendor -`, `the old rule:`)
my $LEAD_END = qr/(?::[^\w\n]*|\s[-\x{2014}\x{2013}]+\s*)\z/;
my $PASTE_LEAD = qr/(?:\b(?:suggested|suggests|proposed|proposes|proposal|plan|plans|planned|wrote|writes|said|says|was|were|printed|prints|output|outputs|returned|returns|replied|shows|showed|logged|logs?|errors?|message|pasted|paste|draft|quoted|quote|quotes|copied|copy|according|reads|got|gave|reply|replies|response|email|comment|comments|feedback|review|from)\b|\b(?!(?:let|that|it|what|here|there|who|he|she)'s\b)\w+'s\s+\w+|\b(?:old|previous|earlier|original)\s+(?:\w+\s+)?(?:rule|rules|text|version|plan|note|notes|wording|message|reply|answer|summary|draft)\b|\A\s*(?:from|per)\b)[^:\n]*$LEAD_END/i;
# a line that ends a lead's block: a reaction to it (an order such as `use …` or `please …` reads as
# more of the pasted text, default deny)
my $REPLY = qr/\A\s*(?:no|nope|nah|yes|ok|okay|instead|rather|but|actually|i|that'?s|this is|is (?:that|this|it)|what|why|how|can you|could you|thoughts|thanks)\b/i;
# a sentence that takes back the one before it: a marker and a stop, or the marker alone (`nope`);
# or one that replaces it (`Make that 8.`, `Change that to 1 pm.`)
my $TAKE_BACK = qr/\A\s*(?:(?:hmm|um|uh|well|oh|ah|actually|wait|lol)\s*[,.]?\s+(?=no\b|nope\b|nah\b|scratch\b|never ?mind\b))?(?:(?:no,?\s+wait|no|nope|nah|undo|cancel|scrap|scratch that|strike that|belay that|never ?mind|actually|correction|instead|on second thought|wait|not that|just kidding|kidding|j\/?k|my bad|bad idea|wrong|that(?:'s| is| was) wrong|that would be a mistake|forget i said (?:that|it)|(?:ignore|disregard|forget|cancel|undo|scrap|drop|delete) (?:that|this|it|them|both|all of (?:that|it|them)|these|those|the above|everything above|what i (?:said|wrote)(?: above| before)?|my last(?: line| message)?))\b\s*(?:[.,!;:\x{2014}\x{2013}-]+\s*|\z)|(?:make (?:that|it)|change (?:that|it) to)\s+)/i;
# verdict 4 rule 5: words that hedge or take back an order anywhere in the owner's message (read for
# the successor test only: such a message ends no ruling)
my $HEDGE = qr/\b(?:not sure|unsure|let me think|thinking about it|maybe|perhaps|undecided|on the fence|or not|no idea|idk|dunno|tentative(?:ly)?|if that(?:'s| is) ok|for now|just an idea|thoughts|what do you think)\b/i;
my $TAKE_ALL = qr/\A\s*(?:ignore|disregard|forget|cancel|undo|scrap|drop|delete) (?:them|both|all of (?:that|it|them)|these|those|the above|everything above|what i (?:said|wrote)(?: above| before)?)\b/i;
# a lead that rejects what follows ("Don't do this:", "Never do these:", "Avoid:")
my $REJECT_LEAD = qr/\b(?:don'?t|do not|never|avoid|not|no|stop)\b[^:\n]*$LEAD_END/i;
my $PASTE_TAG = qr/<(pasted_content|ide_selection|ide_opened_file)\b/;
# Verdict 4 rule 8 (P4): structural pastes. A speaker label opens a chat-log line (`Dave: …`, `Me:
# …`, `Codex:`); a message with two or more labels is a pasted log, and a label of a model or agent
# alone is a paste lead. Common lead words are no speaker (`Note:`, `Update:`, `Rule:`).
my $SPEAKER_STOP = qr/\A(?:note|notes|also|update|plan|rule|rules|todo|context|summary|question|answer|edit|ps|important|warning|example|reason|why|goal|goals|fix|bug|issue|step|steps|next|then|first|second|third|finally|option|options|constraint|constraints|decision|status|result|output|input|error|log|tip|remember|reminder|caveat|correction|change|changes|before|after|old|new|wrong|right|now|later|today|tomorrow|done|pending|yes|no|ok|okay|nb|fyi|btw|re|subject|title|scope|priority|deadline|how|what|when|where|who|tldr|also|and|but|so|if|once|unless|except|until|while|during)\z/i;
my $AI_LABEL = qr/\A(?:codex|claude|assistant|ai|bot|agent|gpt|chatgpt|gemini|copilot|model|llm)\z/i;
sub _speaker {
    my ($l) = @_;
    # verdict 5 rule 10: a time before the label (`09:12 Lena:`, `[10:02] Ines:`)
    return undef unless $l =~ /\A\s*(?:\[?[0-9]{1,2}:[0-9]{2}(?::[0-9]{2})?(?:\s*[AaPp]\.?[Mm]\.?)?\]?\s+)?(?:\*\*)?([A-Za-z][\w.'-]{0,20}(?: [A-Z][\w.'-]{0,20})?)(?:\*\*)?\s*(?:\([^)\n]{0,30}\)\s*)?:(?:\s|\z)/;
    my $n = $1;
    return undef if $n =~ $SPEAKER_STOP || ($n !~ /\A[A-Z]/ && $n !~ /\A(?:me|you|user)\z/i && $n !~ $AI_LABEL);
    return lc $n;
}
# Verdict 8 rule 2 (P4, P5: a form only adds a mark): _paste_form(line) -> 1 for a line in a speaker,
# source, stamp or signature form, in a message of any length, one line included: a speaker label
# (`Ines:`, `[09:12] Tobin:`); a stamp that opens the line (`[09:12]`, `09:12`, `2026-10-21 09:12`); a
# bracket or angle label that opens it (`[Ines]`, `<tobin>`); a source lead (`per Tobin:`, `according to
# the vendor,`, `from Ines:`, `Ines said …`, `the vendor wrote …`, `you said …`); a signature that ends it
# (`… — Ines`, `… -- Tobin`, `… ~Ines`). The owner's own references (`I said`, `as we wrote`) are no
# source. Such a line reads as pasted: the row keeps the owner-row protection, with the paste mark.
# a reporting verb: past forms after any source; present forms that are no noun after a name, a pronoun
# or a noun phrase (`the vendor says`); present forms that are nouns too (`notes`, `posts`) after a name
# or a pronoun only (`write the dock notes` is no source)
my $SAY_PAST = qr/(?:said|wrote|suggested|proposed|asked|replied|mentioned|commented|recommended|reckoned|thought|posted|told (?:me|us|them)|insisted|answered|noted|added|claimed|warned|put it)/i;
my $SAY_PRES = qr/(?:says|writes|suggests|proposes|recommends|reckons|thinks|insists|claims|warns|tells (?:me|us)|puts it)/i;
my $SAY_AMBIG = qr/(?:asks|replies|mentions|comments|posts|notes|adds|answers)/i;
my $SAY_ADV = qr/(?:(?:had|has|have|just|also|once|already|then|earlier|yesterday|again|literally|apparently)\s+)*/i;
my $SRC_NAME = qr/(?:\@[\w.-]+|[A-Z][\w.'-]{0,24}(?:\s+[A-Z][\w.'-]{0,24})?|(?i:you|he|she|they|someone|somebody|everyone|everybody|nobody))/;
my $SRC_NP = qr/(?i:(?:the|my|our|your|their|his|her|a|an|one|some)\s+[\w'-]+(?:\s+[\w'-]+)?)/;
my $SAY_SRC = qr/(?:($SRC_NAME)\s+$SAY_ADV(?:$SAY_PAST|$SAY_PRES|$SAY_AMBIG)|($SRC_NP)\s+$SAY_ADV(?:$SAY_PAST|$SAY_PRES))\b/;
my $SRC_LEAD = qr/(?i:as\s+per|per|according\s+to|via|quoting|forwarded\s+from|courtesy\s+of|h\/t|cc|from(?=\s+(?:(?-i:[A-Z])|\@|(?:the|my|our|your|their|his|her)\b)))/;
my $STAMP_OPEN = qr/\A\s*(?:\[\s*)?(?:[0-9]{4}-[0-9]{2}-[0-9]{2}(?:[ T][0-9]{1,2}:[0-9]{2}(?::[0-9]{2})?)?|[0-9]{1,2}:[0-9]{2}(?::[0-9]{2})?(?:\s*[AaPp]\.?[Mm]\.?)?)(?:\s*\])?(?=[\s,:\-\x{2014}\x{2013}]|\z)/;
sub _paste_form {
    my ($l) = @_;
    # (verdict 12 rule 2: every form is read after the list marker the unit reading sets aside, lm_strip)
    my $s = lm_strip($l);
    $s =~ tr/\x{2019}/'/;
    return 0 unless $s =~ /\S/;
    return 1 if defined _speaker($s);
    return 1 if $s =~ $STAMP_OPEN;
    # a bracket label (never a task box `[ ]`/`[x]` or a link `[text](…)`) or an angle label
    return 1 if $s =~ /\A\s*(?:[-*+]\s+)?\[(?!\s*[xX]?\s*\])[^\]\n]{1,40}\](?!\()/ || $s =~ /\A\s*<[A-Za-z][\w.@-]{0,30}>\s+\S/;
    return 1 if $s =~ /\A\s*$SRC_LEAD\s+[^:,\n]{1,50}[:,]\s*\S/;
    # (self-attack set 2, P4 default deny: a source lead before a name with no comma, `according to Ines …`; a lead
    # ended by a colon whose reporting verb has a subject that is no first person, `what the vendor desk told us:`;
    # a bracket label at the line's end, `… [Ines, 10:14]`)
    return 1 if $s =~ /\A\s*$SRC_LEAD\s+(?:$SRC_NAME|$SRC_NP)(?!\w)/;
    if ($s =~ /\A\s*([^:\n]{1,160}?)\s*:\s+\S/) { my $ld = $1; return 1 if $ld =~ /(?:\A|\s)(\S+)\s+$SAY_ADV(?:$SAY_PAST|$SAY_PRES)\b/ && !_first_person($1) }
    return 1 if $s =~ /\S\s*\[(?!\s*[xX]?\s*\])[^\]\n]{1,40}\]\s*[.!]?\s*\z/;
    # (set 3: a name and a time or date in parentheses at the line's end, `… (Ines, 10:14)`)
    return 1 if $s =~ /\S\s*\(\s*$SRC_NAME\s*[,;]?\s*(?:[0-9]{1,2}:[0-9]{2}|[0-9]{4}-[0-9]{2}-[0-9]{2})[^()\n]{0,12}\)\s*[.!]?\s*\z/;
    # (self-attack set 1, P4 default deny: a short lead before the words, ended by a colon or a dash, is a
    # source unless it is a listed own form: his own label, a condition, an opener or a take-back, `Note:`,
    # `If the sync fails:`, `ok:`; a time among the first words; a short tail that names someone)
    if ($s =~ /\A\s*([^\s:][^:\n]{0,40}?)\s*(?::|\s(?:--|-|\x{2014}|\x{2013})|\x{2014}|\x{2013})\s+\S/) {
        my $ld = $1;
        my @w = split ' ', $ld;
        # (set 3: a lead whose reporting verb has a first-person subject, `Like I said before:`, is his own)
        return 1 if @w <= 5 && $ld !~ m{\A[a-z][\w+.-]*://} && !_own_lead($ld)
                    && !($ld =~ /(?:\A|\s)(\S+)\s+$SAY_ADV(?:$SAY_PAST|$SAY_PRES)\b/ && _first_person($1));
    }
    return 1 if $s =~ /\A\s*(?:\S+\s+){0,2}\[?[0-9]{1,2}:[0-9]{2}\b/;
    return 1 if $s =~ /(?:[,;(\x{2014}\x{2013}~]|\s-\s|[\x{1F300}-\x{1FAFF}\x{2600}-\x{27BF}])\s*(?:(?:as|per|by|from|via|says|said|cc|thanks|h\/t|courtesy of)\s+)*(?:\@[\w.-]+|[A-Z][\w.'-]{1,24})(?:\s+(?:\@[\w.-]+|[A-Z][\w.'-]{1,24}|put it|says|said|wrote|agrees|thinks|insists))*\s*\)?\s*[.!]*\s*\z/;
    # `Ines said …`, `the vendor wrote …`, `you said …`: a reporting verb after a source that is no first person
    if ($s =~ /\A\s*$SAY_SRC/) { return 1 unless _first_person($1 // $2) }
    # the same at the line's end (`…, Tobin says`, `… (says Ines)`, `…, per the vendor`)
    if ($s =~ /[,;(\x{2014}\x{2013}]\s*$SAY_SRC\s*\)?\s*[.!]*\s*\z/) { return 1 unless _first_person($1 // $2) }
    return 1 if $s =~ /[,;(\x{2014}\x{2013}]\s*(?:$SAY_PAST|$SAY_PRES)\s+(?!(?i:i|we|me)\b)(?:$SRC_NAME|$SRC_NP)\s*\)?\s*[.!]*\s*\z/;
    return 1 if $s =~ /[,;(\x{2014}\x{2013}]\s*$SRC_LEAD\s+[^,;()\n]{1,40}\)?\s*[.!]*\s*\z/;
    # a signature: a dash or tilde, then a name, at the line's end
    return 1 if $s =~ /\S\s*(?:\s(?:--|-|\x{2014}|\x{2013})|~)\s*[A-Z][\w.'-]{1,24}(?:\s+[A-Z][\w.'-]{1,24})?\s*\z/;
    # a quote mark around the whole line, and a tag that opens it (the paste tags and the listed owner tags
    # are read elsewhere)
    return 1 if $s =~ /\A\s*["\x{201c}\x{201e}\x{ab}][^"\x{201c}\x{201d}\x{ab}\x{bb}]+["\x{201d}\x{bb}]\s*[.!]?\s*\z/;
    return 1 if $s =~ /\A\s*<[A-Za-z\/!?]/ && $s !~ /\A\s*<(?:pasted_content|ide_selection|ide_opened_file|bash-input|command-name|command-message|command-args)\b/;
    return 0;
}
# Verdict 9 rule 4 (P4, P5: the test is the form, not a list of sources): _paste_one(line) -> 1 for the line of a
# one-line message with text before a separator (a colon and a space, an arrow, a long dash, a bar, any run of
# symbols set off by spaces such as a spaced hyphen or `»`) where that text is no listed own lead (_own_lead: his label, a condition, an opener, a take-back, a hedge),
# or with a parenthesised tail that is no listed own form. Such a line reads as pasted: the paste mark only.
sub _paste_one {
    my ($l) = @_;
    my $s = lm_strip($l);
    $s =~ tr/\x{2019}/'/;
    # (a lead whose reporting verb has a first-person subject, `Like I said before:`, is his own, as _paste_form reads it)
    # (self-attack set 3: any run of symbols set off by spaces is a separator, `»`, `>>`, `•`, as `→` and `|` are)
    if ($s =~ /\A\s*(\S.*?)\s*(?::\s|\x{2192}|->|=>|[\x{2014}\x{2013}]|\||\s[^\w\s.,;:!?'"()\[\]\x{2019}\x{201c}\x{201d}]+\s)\s*\S/) {
        my $ld = $1;
        return 1 unless _own_lead($ld) || ($ld =~ /(?:\A|\s)(\S+)\s+$SAY_ADV(?:$SAY_PAST|$SAY_PRES)\b/ && _first_person($1));
    }
    if ($s =~ /\S\s*\(([^()\n]*)\)\s*[.!]?\s*\z/) { my $x = $1; return 1 unless _own_form($x) || $x =~ /\A\s*$HEDGE\s*\z/ }
    return 0;
}
# _first_person(subject words) -> 1 when the words before a reporting verb are the owner's own (`I`, `we`,
# `as I`, `like we`) or name no one (`it`, `this`, `what`).
sub _first_person {
    my ($sub) = @_;
    $sub = lc($sub // '');
    return 1 if $sub =~ /(?:\A|\s)(?:i|we|i've|we've|i'd|we'd|i'll|we'll|as|like|what|if|when|that|which|who|it|this|there)\z/;
    return 1 if $sub =~ /\A(?:as|like|if|when|what|i|we)\b/;
    return 0;
}
# a line a closed pair in the same message replaces (`Before:`/`After:`, `Old:`/`New:`,
# `Wrong:`/`Right:`): the first label's block is not the owner's ruling
my $BEFORE_L = qr/\A\s*(?:[-*]\s+)?(?:\*\*)?(?:before|old|wrong|was|previously|current(?:ly)?|original)(?:\*\*)?\s*:/i;
my $AFTER_L = qr/\A\s*(?:[-*]\s+)?(?:\*\*)?(?:after|new|right|now|correct(?:ed)?|instead|fixed|better)(?:\*\*)?\s*:/i;
# Verdict 10 rule 4 (P4): a fence pairs as Markdown pairs it. A fence line is a run of three or more backticks with
# no backtick after it, or of three or more tildes; it closes the open fence only when it is the opener's character,
# at least as long, with nothing but spaces after it. Any other line inside, a shorter or other fence line too, is
# content. $FENCE_LINE: the lines of that shape (an opener with its info string, or a closer).
our $FENCE_LINE = qr/\A[ \t]*(?:`{3,}[^`]*|~{3,}.*)\z/;
# _fences([lines]) -> ({index => 'fence' for an opener or its closer, 'in' for a line inside}, 1 when a fence is left
# open or holds a fence-shaped line: such a message reads as pasted whole)
# (round 12: the pairing lives in transcript.pm, which the assistant-turn readers there read too; a path that loaded
# only this module loads it here)
sub _fences { require "transcript.pm" unless defined &transcript::fences; return transcript::fences(@_) }
sub _own_words {
    my ($t) = @_;
    my (@own, @pasted, @under);
    my ($tag, $lead, $led, $pf) = (undef, 0, 0, 0);
    my @lines = split /\n/, $t // '';
    my ($fm, $fbad) = _fences(\@lines);
    my $one = (grep { /\S/ } @lines) == 1 ? 1 : 0;
    # (verdict 12 rule 2, P3, P4: each tier test reads the line after the list marker the unit reading sets aside, lm_strip,
    # so a list marker never hides a quote, chat-log, mail or lead form; a diff's `-`/`+` lines and an indented code block
    # are read on the line as it is, since the mark is their form, and a reply that ends a lead's block too, fail safe)
    my @lm = map { lm_strip($_) } @lines;
    # rule 8: the lines of a chat log, of a replaced block, and of an indented code block
    my %struct;
    my @sp = map { _speaker($lm[$_]) } 0 .. $#lines;
    my %who = map { ($_ => 1) } grep { defined } @sp;
    my @at = grep { defined $sp[$_] } 0 .. $#lines;
    if (keys %who >= 2) {
        my $end = $at[-1];
        $end++ while $end < $#lines && $lines[ $end + 1 ] =~ /\S/;
        $struct{$_} = 1 for $at[0] .. $end;
    }
    # verdict 5 rule 10: a mail header block (`From:` with `To:`, `Subject:`, `Cc:`, `Date:` or `Sent:`
    # within the next three lines) and the rest of the message after it are a pasted mail
    for my $i (0 .. $#lines) {
        next unless $lm[$i] =~ /\A\s*(?:\*\*)?From(?:\*\*)?\s*:\s*\S/i;
        next unless grep { $_ <= $#lines && $lm[$_] =~ /\A\s*(?:\*\*)?(?:To|Subject|Cc|Date|Sent)(?:\*\*)?\s*:/i } $i + 1 .. $i + 3;
        $struct{$_} = 1 for $i .. $#lines;
        last;
    }
    for my $i (grep { $sp[$_] =~ $AI_LABEL } @at) {
        my $e = $i;
        $e++ while $e < $#lines && $lines[ $e + 1 ] =~ /\S/ && $lines[ $e + 1 ] !~ $REPLY;
        $struct{$_} = 1 for $i .. $e;
    }
    for my $b (grep { $lm[$_] =~ $BEFORE_L } 0 .. $#lines) {
        my ($a) = grep { $_ > $b && $lm[$_] =~ $AFTER_L } 0 .. $#lines;
        $struct{$_} = 1 for $b .. (defined $a ? $a - 1 : -1);
    }
    # the same closed pair as a diff (round 5 self-attack): a run of `-` lines directly followed by
    # a `+` line; the `-` run is replaced
    for (my $i = 0; $i <= $#lines; $i++) {
        next unless $lines[$i] =~ /\A-(?!--)/;
        my $e = $i;
        $e++ while $e < $#lines && $lines[ $e + 1 ] =~ /\A-(?!--)/;
        if ($e < $#lines && $lines[ $e + 1 ] =~ /\A\+(?!\+\+)/) { $struct{$_} = 1 for $i .. $e }
        $i = $e;
    }
    for my $i (0 .. $#lines) {
        next unless $lines[$i] =~ /\A(?: {4,}|\t)\S/ && $lines[$i] !~ /\A\s*(?:[-*+\x{2022}]|[0-9]{1,3}[.)])\s/;
        $struct{$i} = 1 if !$i || $lines[ $i - 1 ] !~ /\S/ || $struct{ $i - 1 };
    }
    for my $i (0 .. $#lines) {
        my $l = $lines[$i];
        next if ($fm->{$i} // '') eq 'fence';
        if ($fm->{$i}) { push @pasted, $l; next }
        if (defined $tag) { push @pasted, $l; undef $tag if $l =~ m{</\Q$tag\E>}; next }
        if ($l =~ $PASTE_TAG) { my $g = $1; push @pasted, $l; $tag = $g unless $l =~ m{</\Q$g\E>}; next }
        if ($lm[$i] =~ /\A\s*>/ || $struct{$i}) { push @pasted, $l; next }
        # verdict 8 rule 2: a line in a speaker, source, stamp or signature form (a lead that ends with a
        # colon or a dash is read below, with its block)
        # (verdict 9 rule 4: a one-line message in a separator or tail form, _paste_one)
        if (!$lead && $l !~ $LEAD_END && (_paste_form($l) || ($one && _paste_one($l)))) { push @pasted, $l; $pf++; next }
        # a lead's block: its first non-blank line whatever it opens with (blank lines between the
        # lead and the block do not end it), then lines up to a blank line or a reply opener
        if ($lead == 1) {
            if ($l !~ /\S/) { push @own, $l; push @under, $led; next }
            push @pasted, $l;
            $lead = 2;
            next;
        }
        if ($lead) {
            if ($l !~ /\S/ || $l =~ $REPLY) { $lead = 0 } else { push @pasted, $l; next }
        }
        push @own, $l;
        # rule 5: an own line after any lead of the message (`If the sync fails:`, `Two options:`)
        push @under, $led;
        $lead = 1 if $lm[$i] =~ $PASTE_LEAD || $lm[$i] =~ $REJECT_LEAD;
        $led = 1 if $l =~ /\S/ && $l =~ $LEAD_END;
    }
    # verdict 7 rule 1 (P4 default deny): a line is the owner's own only as a listed own form, so a
    # message is his own typing only when at most one of its lines is no listed own form (the order
    # itself); any other message reads as pasted. Pasted costs a mark only: the row keeps the owner-row
    # protection and the count reads every line (check_quotes, rulingshealth::unfiled)
    # (a lead the readings above set aside with its block, `You suggested:`, `Avoid these:`, is read
    # already; the test reads the other own lines)
    my @ne = grep { $own[$_] =~ /\S/ } 0 .. $#own;
    my @rd = grep { my $x = lm_strip($own[$_]); $x !~ $PASTE_LEAD && $x !~ $REJECT_LEAD } @ne;
    # (verdict 8 rule 2: a line set aside by its form still counts as a line that is no listed own form)
    # (verdict 10 rule 4: a fence left open, or a fence-shaped line inside a fence, makes the whole message pasted)
    if ($fbad || (@ne + $pf >= 2 && (grep { !_own_form($own[$_]) } @rd) + $pf > 1)) {
        push @pasted, grep { /\S/ } @own;
        @own = ();
        @under = ();
    }
    return (\@own, \@pasted, \@under);
}

# _own_form(line) -> 1 for a line in one of the listed own forms (verdict 7 rule 1, P4 default deny): a
# courtesy or assent alone; a take-back or a hedge; one of his own labels alone (`Note:`, `After:` …);
# a lead that states a condition (`If the sync fails:`). Any other line, a sentence of his own
# included, is no listed own form: a message holds at most one such line (the order) and stays his.
my $OWN_LABEL = qr/(?:after|new|right|correct(?:ed)?|instead|fixed|better|note|notes|update|rule|also|ps|nb|important|remember|reminder|now)/i;
my $COND_LEAD = qr/\A\s*(?:if|when|whenever|unless|once|while|until|before|after|in case|assuming|provided|as long as)\b/i;
# _own_lead(lead words) -> 1 for a lead the owner writes before his own words: one of his own labels (`Note`,
# `New`), a condition (`If the sync fails`), a listed opener or assent (`ok`, `please`), a take-back or a hedge.
sub _own_lead {
    my ($ld) = @_;
    my $x = $ld // '';
    $x =~ s/\A\s*(?:\*\*)?|(?:\*\*)?\s*\z//g;
    return 1 if $x =~ /\A$OWN_LABEL\z/i || $x =~ $COND_LEAD;
    return 1 if !length _open_strip(fold($x)) || $x =~ $BARE_YES || $x =~ $TAKE_BACK || $x =~ /\A\s*$HEDGE\s*\z/;
    return 0;
}
sub _own_form {
    my ($l) = @_;
    my $s = lm_strip($l);
    $s =~ tr/\x{2019}/'/;
    return 0 if $s =~ /\A\s*(?:\x{2014}|\x{2013}|--)\s*\S/ || $s =~ /-{3,}/;
    return 1 if $s =~ /\A\s*$OWN_LABEL\s*:\s*\z/;
    return 1 if $s =~ $LEAD_END && $s =~ $COND_LEAD && $s !~ /:\s*\S/;
    return 0 if $s =~ /[0-9]/;
    return 1 if $s =~ $BARE_YES || !length _open_strip(fold($s)) || _chatter($s) || $s =~ $TAKE_BACK;
    # a hedge alone (`not sure`, `let me think`); a hedge word inside another line is no form of its own
    return 1 if $s =~ /\A\s*$HEDGE\s*[.!?\x{2026}]*\s*\z/;
    return 0;
}

# _sent_split(line) -> its sentences as units (self-attack set 2, P1, P5: a unit holds every word of the order):
# verdict 9 rule 1 (P1, P4): a sentence starts only where a sentence end (`.`, `!`, `?`, `…`) is followed by a
# capital letter or a digit; a piece that starts with a lowercase letter, a mark or a caseless script runs on
# (`never... delete …`, `NEVER. delete …`, `vs. heron`). A period ends no sentence after a single letter, a word
# with a period inside or a short capitalized word either (`A.`, `p.m.`, `e.g.`, `Dr.`, `St.`): the unit runs on,
# since a larger unit only shows more of his words. An item number stays with its item. Letters are explicit
# Latin, Greek and Cyrillic classes (no \p{} class: AT-P-11, perl-base trims the property tables).
my $SS_UP = '[A-Z\x{00C0}-\x{00D6}\x{00D8}-\x{00DE}\x{0391}-\x{03A9}\x{0400}-\x{042F}]';
my $SS_LO = '[a-z\x{00DF}-\x{00F6}\x{00F8}-\x{00FF}\x{03B1}-\x{03C9}\x{0430}-\x{045F}]';
my $SS_L = '[A-Za-z\x{00C0}-\x{00D6}\x{00D8}-\x{00F6}\x{00F8}-\x{024F}\x{0391}-\x{03C9}\x{0400}-\x{045F}]';
my $SS_ABBR = qr/(?:\A|[\s(])(?:$SS_L|$SS_UP$SS_LO{1,2}|\S*$SS_L\.$SS_L+)\.\z/;
my $SS_START = qr/\A(?:$SS_UP|[0-9])/;
sub _sent_split {
    my @o;
    for my $p (split /(?<=[.!?\x{2026}])\s+/, $_[0] // '') {
        if (@o && ($o[-1] =~ /\A\s*[0-9]{1,3}[.)]\z/ || $o[-1] =~ $SS_ABBR || $p !~ $SS_START)) { $o[-1] .= " $p" }
        else { push @o, $p }
    }
    return @o;
}
# _led(text) -> {line index => [lead line indexes]}: the lines in a lead's block, each with its leads, outer first
# (self-attack set 2, P1, P5: a negation or a condition a lead states, `Never do these:`, `If the sync fails:`, is
# part of every unit under it). A lead is a line ending with a colon or a dash, or (set 3) the line right before a
# list that is no list item itself; its block is its first non-blank line and the lines after it up to a blank
# line, and a list goes on past blank lines while its items do (set 3). A lead inside a block keeps the outer
# leads (set 3). One of the owner's own labels or a listed opener alone (`New:`, `Note:`, `ok`) is a listed lead
# aside and leads nothing.
my $ITEM = qr/\A\s*(?:[-*+\x{2022}]|[0-9]{1,3}[.)])\s+\S/;
sub _led {
    my @L = split /\n/, $_[0] // '';
    my (%o, $ld, $in, $gap);
    my ($fm) = _fences(\@L);
    my $aside = sub {
        (my $x = $_[0]) =~ s/\A\s*(?:[-*+\x{2022}]\s+)?(?:\*\*)?|(?:\*\*)?\s*(?::[^\w\n]*|\s[-\x{2014}\x{2013}]+\s*)?\z//g;
        return $x =~ /\A$OWN_LABEL\z/i || !length _open_strip(fold($x)) || $x =~ $BARE_YES ? 1 : 0;
    };
    for my $i (0 .. $#L) {
        my $l = $L[$i];
        if (($fm->{$i} // '') eq 'fence') { undef $ld; next }
        next if $fm->{$i};
        if (defined $ld && $l !~ /\S/) { $gap = 1 if $in; next }
        if (defined $ld && $gap) { undef $ld unless $l =~ $ITEM && $L[ $in ] =~ $ITEM }
        $gap = 0;
        # (set 3: the line right before a list leads it)
        if (!defined $ld && $l =~ $ITEM && $i && $L[ $i - 1 ] =~ /\S/ && $L[ $i - 1 ] !~ $ITEM && !$fm->{ $i - 1 }
            && !$aside->($L[ $i - 1 ])) { $ld = [ @{ $o{ $i - 1 } || [] }, $i - 1 ] }
        if (defined $ld) { $o{$i} = $ld; $in = $i }
        if ($l =~ /\S/ && $l =~ $LEAD_END && !$aside->($l)) { $ld = [ @{ $o{$i} || [] }, $i ]; $in = 0 }
    }
    return (\%o, \@L);
}

# The units a quote is matched against in a message the owner typed:
# ({whole own units}, own words folded, {pasted units}, pasted words folded).
sub _units {
    my ($t) = @_;
    $t = _demark($t);
    my ($own, $pasted, $under) = _own_words($t);
    my (%u, %p, @keep, @back);
    # sentences, an item number kept with its item (`1. never …` is one sentence)
    # (self-attack set 2: the same sentence ends _sent_split reads, `…` included, so no group of whole pieces is partial)
    my $split = sub { my @o; for my $x (split /(?<=[.!?\x{2026}])\s+/, $_[0]) { if (@o && $o[-1] =~ /\A\s*[0-9]{1,3}[.)]\z/) { $o[-1] .= " $x" } else { push @o, $x } } return @o };
    my @sent = map { my $li = $_; map { [ $li, $_ ] } $split->($own->[$li]) } 0 .. $#$own;
    my %bad;
    for my $i (0 .. $#sent) {
        # a list item's take-back too (`- no, …`)
        my $s = lm_strip($sent[$i][1]);
        next unless $s =~ $TAKE_BACK;
        next unless $i;
        # a plural take-back (`scrap both.`, `ignore the above.`) takes back every sentence before it
        for my $k ($s =~ $TAKE_ALL ? (0 .. $i - 1) : ($i - 1)) {
            next if $sent[$k][2];
            push @back, $sent[$k][1];
            $bad{ $sent[$k][0] } = 1;
            $sent[$k][2] = 1;
        }
    }
    # (verdict 11 rule 1: a take-back sentence is a unit, its marker included: no remainder without it is a form)
    for my $x (@sent) {
        if ($x->[2]) { $p{ fold($x->[1]) } = 1 } else { $u{ fold($x->[1]) } = 1; push @keep, $x->[1] }
    }
    for my $li (0 .. $#$own) {
        next if $bad{$li};
        $u{ fold($own->[$li]) } = 1;
        # a list item's line without its marker (`- never …`, `2) keep …`) is the owner's whole line too
        my $b = lm_strip($own->[$li]);
        $u{ fold($b) } = 1;
        $u{ fold($_) } = 1 for _sent_split($b);
    }
    $u{ fold(join "\n", @$own) } = 1 unless @back;
    # (verdict 11 rule 1, P1, P3, P4: no label, opener or take-back marker of his is set aside: the words without one
    # are a cut of his message, verdict 5 rule 1's `ok, lower …` too)
    for my $l (@$pasted) { $p{ fold($l) } = 1; $p{ fold($_) } = 1 for _sent_split($l) }
    $p{ fold(join "\n", @$pasted) } = 1 if @$pasted;
    # (self-attack set 2, P1, P5: a sentence piece a period cut after an abbreviation is no whole unit, and a line
    # in a lead's block is whole only with its lead: neither is the owner's words alone)
    my ($ledm, $L) = _led($t);
    my %partial;
    for my $x (@sent) {
        my @g = _sent_split($x->[1]);
        $partial{ fold($_) } = 1 for grep { my $s = $_; !grep { $_ eq $s } @g } split /(?<=[.!?\x{2026}])\s+/, $x->[1];
    }
    my (%ledf, @ledu);
    my %pl = map { (my $y = $_) =~ s/\A\s+|\s+\z//g; ($y => 1) } @$pasted;
    for my $i (sort { $a <=> $b } keys %$ledm) {
        (my $y = $L->[$i]) =~ s/\A\s+|\s+\z//g;
        my $b = lm_strip($y);
        my $ld = join ' ', map { (my $z = $_) =~ s/\A\s+|\s+\z//g; $z } @$L[ @{ $ledm->{$i} } ];
        $ledf{ fold($_) } = 1 for $y, $b, _sent_split($b);
        push @ledu, map { [ "$ld $_", $pl{$y} ? 'pasted' : 'own' ] } $b, _sent_split($b);
    }
    for my $k (keys %partial, keys %ledf) { delete $u{$k}; delete $p{$k}; my $o = _open_strip($k); delete $u{$o}; delete $p{$o} }
    delete $u{''};
    delete $p{''};
    # verdict 4 rule 5: each own sentence, its line, and whether it asks, takes back or hedges
    my @info = map {
        my ($li, $s) = @$_;
        my $b = lm_strip($s);
        { li => $li, f => fold($b), ask => ($b =~ /\?[\s)"'\x{201d}]*\z/ || $b =~ $ASK_OPEN ? 1 : 0), back => ($b =~ $TAKE_BACK || $b =~ $HEDGE ? 1 : 0) }
    } @sent;
    # verdict 8 rule 1 (P1, P4): the whole units a quote may sit in, each with its words as typed and its
    # tier: every sentence, line and list item of the message (a list marker is no word), own or pasted
    # (a taken-back sentence is pasted), and the whole message last
    my (@ul, %useen);
    my $add = sub {
        my ($x, $tier) = @_;
        my $w = _unit_text($x);
        my $f = fold($w);
        return unless length $f;
        return if $partial{$f} || $ledf{$f};
        return if $useen{"$tier\t$f"}++;
        push @ul, { f => $f, t => $w, tier => $tier };
    };
    # (self-attack set 2: a sentence is a group of the pieces a period cut, `_sent_split`; taken back when a piece is)
    for my $li (0 .. $#$own) {
        my @px = grep { $_->[0] == $li } @sent;
        for my $g (_sent_split(join ' ', map { $_->[1] } @px)) {
            $add->($g, (grep { $_->[2] && index($g, $_->[1]) >= 0 } @px) ? 'pasted' : 'own');
        }
    }
    for my $li (0 .. $#$own) { $add->($own->[$li], $bad{$li} ? 'pasted' : 'own') }
    for my $l (@$pasted) { next if $l =~ $FENCE_LINE; $add->($_, 'pasted') for _sent_split($l); $add->($l, 'pasted') }
    %ledf = map { ($_ => 1) } grep { !$partial{$_} } keys %ledf;
    { my %lf = %ledf; %ledf = (); $add->(@$_) for @ledu; %ledf = %lf }
    # (verdict 10 rule 4, P1: a fence's run is no word, the words after it on its line, its info string, are the
    # message's: `~~~ unless Bo objects` under an order makes the order part of a longer message)
    my $whole = join ' ', grep { /\S/ } map { my $y = $_; $y =~ s/\A[ \t]*(?:`{3,}|~{3,})// if $y =~ $FENCE_LINE; $y } split /\n/, $t;
    $add->($whole, @$pasted || @back ? 'pasted' : 'own');
    # verdict 10 rule 1 (P1, P3, P4), as the root ruled it: no reader proves that a unit beside another changes
    # nothing (no listed word, present or absent, is proof), so a message of more than one unit (sentence or line,
    # _r1_units) pins whole, and only a message of one unit pins it. The whole message's forms are the only exact
    # and unit readings: a row filed from one unit of several shows the whole message, the filed words only in its
    # `model says` note, replaces nothing and moves no `said` (check_quotes reads the unit it gets here)
    # (verdict 11 rule 1: only the marks that carry no words are set aside, so the forms words filed as an answer are
    # exact by, %u0, are these same forms)
    my %okf = map { ($_ => 1) } _unit_forms($whole);
    my %u0 = %okf;
    for my $k (keys %u) { delete $u{$k} unless $okf{$k} }
    for my $k (keys %p) { delete $p{$k} unless $okf{$k} }
    @ul = grep { $u0{ $_->{f} } } @ul;
    @ul = sort { length($a->{f}) <=> length($b->{f}) } @ul;
    return (\%u, fold(join "\n", @keep), \%p, fold(join "\n", @$pasted, @back),
            { sents => \@info, under => $under || [], alone => _open_strip(fold($t)), all => _all_sents($t), units => \@ul,
              wf => fold($whole), u0 => \%u0 });
}

# _unit_text(text) -> a unit's words as typed, as _units keeps them: past its list marker (verdict 12 rule 2, the one the
# tier test reads past too, lm_strip) and `>` marks, a quote mark around the whole unit set aside (no word of it), spacing
# folded
sub _unit_text {
    my ($x) = @_;
    my $w = lm_strip($x);
    $w =~ s/\A\s*(?:>\s*)+//;
    $w =~ s/\A\s*["\x{201c}\x{201e}\x{ab}]\s*([^"\x{201c}\x{201d}\x{ab}\x{bb}]+?)\s*["\x{201d}\x{bb}]\s*([.!]?)\s*\z/$1$2/;
    $w =~ s/\s+/ /g;
    $w =~ s/\A | \z//g;
    return $w;
}

# _occ(info of a message, quote index entry) -> how many times the quote's words stand in the whole message
# (self-attack set 2, P5: the pinned unit holds every place they stand, so no sentence of the order is absent)
sub _occ {
    my ($info, $q) = @_;
    return 0 unless ref $info eq 'HASH' && ref $q eq 'HASH' && length($q->{f} // '');
    my $n = () = ($info->{wf} // '') =~ /$q->{re}/g;
    return $n;
}

# _unit_of(info of a message, quote index entry) -> {tier, f, t} of the smallest whole unit of the message that
# holds the quote's words (verdict 8 rule 1: a quote found inside an owner input pins the whole unit, never
# the cut), or undef when no unit holds them.
sub _unit_of {
    my ($info, $q) = @_;
    return undef unless ref $info eq 'HASH' && ref $q eq 'HASH' && length($q->{f} // '');
    # (self-attack set 2, P5: the smallest unit that holds every place the words stand in the message)
    my $n = _occ($info, $q);
    for my $x (@{ $info->{units} || [] }) {
        my $c = () = $x->{f} =~ /$q->{re}/g;
        next unless $c && $c >= $n;
        # the unit is the filed words whole (a list marker, a quote mark or `>` aside): no cut (verdict 11 rule 1: no
        # opener, label or take-back marker is set aside)
        return { %$x, exact => 1 } if $x->{f} eq $q->{f};
        return $x;
    }
    return undef;
}
# answer_units(dialog answers) -> the answers the pins read (verdict 9 rule 1, P1: a dialog answer's unit is all its
# labels and its note): one per question, its text the question's picks joined (`a, b`) or its typed answer, with
# the question's note on a line of its own; a note with no pick alone; the response as it is.
sub answer_units {
    my (@o, %byq, @order);
    for my $d (@_) {
        if (($d->{kind} // '') eq 'response') { push @o, $d; next }
        my $k = $d->{ctx} // '';
        push @order, $k unless $byq{$k};
        push @{ $byq{$k} }, $d;
    }
    for my $k (@order) {
        my @g = @{ $byq{$k} };
        my ($v) = ((grep { ($_->{kind} // '') eq 'multi' } @g), (grep { ($_->{kind} // '') !~ /\A(?:multi|notes)\z/ } @g));
        my ($n) = grep { ($_->{kind} // '') eq 'notes' } @g;
        my $base = $v // $n or next;
        # (the answer itself when it stands alone, so the readings that compare answers by reference still find it)
        push @o, $v && $n ? { %$base, text => join("\n", grep { defined && /\S/ } $base->{text}, $n->{text}) } : $base;
    }
    return @o;
}
# _cut(unit) -> the `cut` of a typing whose unit holds the filed words with more around them, else undef
sub _cut { my ($x) = @_; return $x && !$x->{exact} ? { us => qsha($x->{t}) } : undef }

# _unit_texts(transcript row) -> the texts a unit of the row may sit in: the owner input's text, or a dialog
# answer row's answers, notes and response (verdict 8 rule 1: the words of record are read back at render).
sub _unit_texts {
    my ($j) = @_;
    return () unless ref $j eq 'HASH';
    my (undef, $t) = transcript::owner_input($j);
    if (defined $t) { my $ca = defined &rulingshealth::command_args ? rulingshealth::command_args($t) : undef; return (defined $ca ? $ca : $t) }
    my $u = $j->{toolUseResult};
    return () unless ref $u eq 'HASH';
    my @o;
    my $ann = ref $u->{annotations} eq 'HASH' ? $u->{annotations} : {};
    my $note = sub { my $a = $ann->{ $_[0] }; return ref $a eq 'HASH' && defined $a->{notes} && !ref $a->{notes} && $a->{notes} =~ /\S/ ? $a->{notes} : undef };
    if (ref $u->{answers} eq 'HASH') {
        for my $k (keys %{ $u->{answers} }) {
            my $v = $u->{answers}{$k};
            my @v = ref $v eq 'ARRAY' ? (grep { defined && !ref } @$v) : (defined $v && !ref $v ? ($v) : ());
            push @o, @v;
            # (verdict 9 rule 1: the answer's unit, all its picks and its note, as answer_units joins them)
            my $all = join ', ', @v;
            push @o, $all if @v > 1;
            push @o, "$all\n" . $note->($k) if @v && defined $note->($k);
        }
    }
    for my $k (keys %$ann) { push @o, $note->($k) if defined $note->($k) }
    push @o, $u->{response} if defined $u->{response} && !ref $u->{response};
    return map { transcript::_chars($_) } @o;
}

# words_of_record(index, transcript path) -> the number of rows given their words of record (verdict 8 rule
# 1): an owner-checked row whose filed words are only part of a unit of the owner's input gets `uw`, that
# whole unit as he typed it, read back from the transcript row its pin points at (`uo`, the row's offset;
# else the row with its pinned time); the unit's hash (`us`) must match. In memory only: no text is kept.
sub words_of_record {
    my ($ix, $tpath) = @_;
    # (VERDICT-21 rule 2: and a row whose exact unit the owner typed in another form, `ue`, read back the same way)
    my @need = grep { $_->{oc} && (defined $_->{us} || defined $_->{ue}) && !defined $_->{uw} } @{ ref $ix eq 'HASH' ? $ix->{rows} || [] : [] };
    return 0 unless @need && defined $tpath && -f $tpath && -r _;
    open(my $fh, '<:raw', $tpath) or return 0;
    my $n = 0;
    my $try = sub {
        my ($r, $line) = @_;
        my $j = eval { jsonc::decode($line) };
        return 0 unless ref $j eq 'HASH' && !ref $j->{timestamp} && ($j->{timestamp} // '') eq ($r->{uat} // $r->{at} // "\x{0}");
        for my $t (_unit_texts($j)) {
            my (undef, undef, undef, undef, $info) = _units($t);
            for my $x (@{ $info->{units} || [] }) {
                next unless (qsha($x->{t}) // '') eq ($r->{us} // $r->{ue});
                $r->{uw} = $x->{t};
                return 1;
            }
        }
        return 0;
    };
    my @miss;
    for my $r (@need) {
        my $ok = 0;
        if (defined $r->{uo} && $r->{uo} =~ /\A[0-9]+\z/ && seek($fh, $r->{uo}, 0)) { my $l = <$fh>; $ok = defined $l && $try->($r, $l) }
        if ($ok) { $n++ } else { push @miss, $r }
    }
    # (a fork's copy holds the row at another offset: one pass by the pinned time)
    if (@miss && seek($fh, 0, 0)) {
        my %want;
        for my $r (@miss) { my $ts = $r->{uat} // $r->{at}; push @{ $want{$ts} }, $r if defined $ts }
        while (%want && defined(my $l = <$fh>)) {
            die "rulings-deadline\n" if $rulingspages::LATE;
            next unless index($l, '"timestamp"') >= 0;
            for my $ts (keys %want) {
                next unless index($l, $ts) >= 0;
                my @left;
                for my $r (@{ $want{$ts} }) { if ($try->($r, $l)) { $n++ } else { push @left, $r } }
                if (@left) { $want{$ts} = \@left } else { delete $want{$ts} }
            }
        }
    }
    close $fh;
    return $n;
}

# _all_sents(text) -> [folded sentences of every line of a message] (verdict 7 rule 1, P5: the count reads
# an input whole: own, pasted, quoted and fenced lines and set-aside blocks alike). A fence's run of backticks or
# tildes, a `>` mark and a list marker are no words (verdict 10 rule 4, P5: the words after a fence's run, its info
# string, are read); a line splits into its sentences.
sub _all_sents {
    my ($t) = @_;
    my @o;
    for my $l (split /\n/, _demark($t // '')) {
        my $b = $l;
        $b =~ s/\A[ \t]*(?:`{3,}|~{3,})// if $l =~ $FENCE_LINE;
        $b =~ s/\A\s*(?:>\s*)+//;
        $b =~ s/\A\s*(?:[-*+\x{2022}]|[0-9]{1,3}[.)])\s+//;
        push @o, grep { length } map { fold($_) } split /(?<=[.!?])\s+/, $b;
    }
    return \@o;
}

# Verdict 5 rule 1 (P2 default deny): a message gives its words as a plain order only when it is the
# order alone. Besides the order it may hold a listed courtesy or assent opener and closing
# punctuation; anything else (another sentence or line, a parenthesis, a tail, an emoji) qualifies it.
my $OPENER = qr/\A(?:(?:$COURTESY|yes|yep|yeah|yup|ok|okay|sure|fine|alright|all right|please)(?![\w'-])[\s,;.!:\x{2014}\x{2013}-]*)+/i;
sub _open_strip { my ($f) = @_; $f //= ''; $f =~ s/$OPENER//; $f =~ s/[\s.!]+\z//; return $f }
# opener_of(folded sentence) -> the listed courtesy or assent opener _open_strip sets aside, or ''
sub opener_of { my ($f) = @_; return ($f // '') =~ /($OPENER)/ ? $1 : '' }

# _courtesy_whole(text) -> 1 when every word of the text is a ruled courtesy or assent form (`$COURTESY`, `$ASSENT_W`,
# each read as its whole phrase, `thank you`, `got it`, `good to go`) or an assent emoji, with at least one such form and
# nothing else but spaces and plain marks (round 17 lane B set 2, P2, VERDICT-12's corollary: the successor window's
# courtesy or assent alone, never widened past the ruled forms by the chatter list's fragments: `ok so`, `ok and` and
# `thanks so much` are no courtesy alone). Decided by the ruled forms read whole, never by a word added to a list.
sub _courtesy_whole {
    my ($t) = @_;
    $t = lc($t // '');
    $t =~ tr/\x{2019}/'/;
    my $n = 0;
    $n += ($t =~ s/$EMOJI_YES/ /g) || 0;
    $n += ($t =~ s/(?<![\w'-])(?:$ASSENT_W|$COURTESY)(?![\w'-])/ /gi) || 0;
    return $n && $t =~ /\A[\s.,!']*\z/ ? 1 : 0;
}

# _alone_marks(text) -> 1 when the text holds no mark but spaces, a comma or an apostrophe between words and at most
# one closing `.` or `!` (an assent emoji the approval reading lists counts as a word). The successor window's
# courtesy or assent alone is read by this form (round 17 lane A set 2, P2 default deny): `ok :(`, `thanks...`,
# `ok -`, `ok:` and `1. ok` are no courtesy alone. Decided by marks, never by a word.
my $ALONE_W = qr/(?>$EMOJI_YES|\+1(?![\w])|[^\W\d_]+(?:'[^\W\d_]+)*)/;
sub _alone_marks {
    my ($t) = @_;
    $t //= '';
    # (VERDICT-17 rule 1, P2; RDC17-01: read whole, by position: words (an assent emoji or `+1` counts as one), each
    # after a space or one comma, then at most one closing `.` or `!`, as the docs rule it; a closing run, `ok!!`,
    # `thanks...`, `Ok.!`, a comma run or a comma before no word, `ok,,`, `ok,`, is no courtesy or assent alone;
    # round 18 (lane B's fresh set 2): the closing mark closes the last word, right after it, so a mark set apart by a
    # space or a line, `ok .`, `thanks !`, is none either)
    return $t =~ /\A\s*$ALONE_W(?:\s*,\s*$ALONE_W|\s*$ALONE_W)*[.!]?\s*\z/ ? 1 : 0;
}

# _ctx(info of a message, folded quote) -> `plain` when the message is the quoted words alone (an
# opener and closing punctuation aside); else `qualified`.
sub _ctx {
    my ($info, $f) = @_;
    return 'qualified' unless ref $info eq 'HASH' && defined $f && length $f;
    my $o = _open_strip($f);
    return length($o) && ($info->{alone} // "\x{0}") eq $o ? 'plain' : 'qualified';
}

# _unit_forms(unit text) -> the folded forms the exact readings take a unit by: its words with only the marks that
# carry no words aside, a list marker, enclosing quote marks and `>` (verdict 11 rule 1, P1, P3, P4: nothing is set
# aside by its words; a take-back marker, an opener and a label are units of the message, so words filed without one
# are a cut, which shows the whole message, replaces nothing and moves no `said`). Inline marks are gone already
# (_demark); fold drops closing dots.
sub _unit_forms {
    my ($x) = @_;
    my $w = lm_strip($x);
    $w =~ s/\A\s*(?:>\s*)+//;
    $w =~ s/\A\s*["\x{201c}\x{201e}\x{ab}]\s*([^"\x{201c}\x{201d}\x{ab}\x{bb}]+?)\s*["\x{201d}\x{bb}]\s*([.!]?)\s*\z/$1$2/;
    return grep { length } map { fold($_) } $x // '', $w;
}

# P3: the words of a question in order, and whether they are whole sentences or lines of a text
# (an option's number joins its option: `1. keep it at 50 GB`).
sub _qtok { my ($s) = @_; $s = lc _demark($s // ''); $s =~ tr/\x{2018}\x{2019}\x{201c}\x{201d}/''""/; return [ $s =~ /([^\W_]+)/g ] }

# Verdict 4 rule 3: the last question of a turn. A turn's text (code fences and `>` lines left out)
# reads as segments: sentences (`?` asks, a colon ends a lead) and numbered options (`1. …`, inline or
# one per line; a run 1, 2, … of two or more; the last option ends at its sentence's end). The last
# question is the last `?` sentence, with the option run right after it (else right before it, and
# then the run alone when the ask only points at it: `Which one?`), the leads and asks right before
# it; with no `?` sentence, the one option run and the lead right before it. Asides after it, and any
# earlier question, are not the question the answer followed; another option run after the question,
# or two runs and no `?`, leave the question unknown (default deny: no span).
# _q_spans(text) -> [[token…]…]: the token runs a filed question may be.
sub _q_spans {
    my ($text, $askref, $runsref) = @_;
    my @seg;
    my @ls = split /\n/, _chars_of($text // '');
    # (round 12 root ruling: the fences pair as Markdown pairs them, _fences)
    my ($fm) = _fences(\@ls);
    for my $i (0 .. $#ls) {
        my $l = $ls[$i];
        next if $fm->{$i} || $l =~ /\A\s*>/;
        my @at;
        while ($l =~ /(?:\A|(?<=\s))([0-9]{1,2})[.)]\s+(?=\S)/g) { push @at, [ $-[0], 0 + $1 ] }
        my ($pos, @parts) = (0);
        for my $i (0 .. $#at) {
            my ($p, $n) = @{ $at[$i] };
            push @parts, [ 'txt', substr($l, $pos, $p - $pos) ] if $p > $pos;
            my $end = $i < $#at ? $at[ $i + 1 ][0] : length $l;
            my $o = substr($l, $p, $end - $p);
            # an option ends at its sentence's end (`2. rebuild after the sync. Side note: …`)
            if ($o =~ /\A([0-9]{1,2}[.)]\s+.*?[.!?])\s+(?=[A-Z])(.*)\z/s) { push @parts, [ 'opt', $1, $n ], [ 'txt', $2 ] }
            else { push @parts, [ 'opt', $o, $n ] }
            $pos = $end;
        }
        push @parts, [ 'txt', substr($l, $pos) ] if $pos < length $l;
        for my $x (@parts) {
            if ($x->[0] eq 'opt') { push @seg, { k => 'opt', n => $x->[2], s => $x->[1] }; next }
            # a parenthesis that ends the line stays with its sentence (`… 18 GB? (note)`)
            for my $s (split /(?<=[.!?:])\s+(?!\([^()]*\)\s*\z)/, $x->[1]) {
                next unless $s =~ /\S/ && @{ _qtok($s) };
                # (round 8 self-attack set 1: a parenthesis alone right after an ask, on its own line too,
                # stays with that ask, as one at the end of its line does)
                if (@seg && $seg[-1]{k} eq 'ask' && $s =~ /\A\s*\([^()]*\)\s*\z/) { $seg[-1]{s} .= " $s"; next }
                push @seg, { k => ($s =~ /\?\s*(?:\([^()]*\)\s*)?\z/ ? 'ask' : $s =~ /:\s*\z/ ? 'lead' : 'txt'), s => $s };
            }
        }
    }
    # option runs 1, 2, … of two or more; any other numbered piece is text
    my @runs;
    my $i = 0;
    while ($i < @seg) {
        my $j = $i;
        if ($seg[$i]{k} eq 'opt' && $seg[$i]{n} == 1) {
            $j++ while $j + 1 < @seg && $seg[ $j + 1 ]{k} eq 'opt' && $seg[ $j + 1 ]{n} == $seg[$j]{n} + 1;
            if ($j > $i) { push @runs, [ $i, $j ]; $seg[$_]{run} = $#runs for $i .. $j; $i = $j + 1; next }
        }
        $seg[$i]{k} = $seg[$i]{s} =~ /\?\s*\z/ ? 'ask' : $seg[$i]{s} =~ /:\s*\z/ ? 'lead' : 'txt' if $seg[$i]{k} eq 'opt';
        $i++;
    }
    my ($a) = grep { $seg[$_]{k} eq 'ask' } reverse 0 .. $#seg;
    $$askref = defined $a ? 1 : 0 if ref $askref;
    # (VERDICT-21 rule 3: the option runs too, for the reader of whether any question stands before a typing)
    $$runsref = scalar @runs if ref $runsref;
    my (@s, @e);
    my $extra = [];
    if (defined $a) {
        @s = @e = ($a);
        my $after = $a + 1 <= $#seg && defined $seg[ $a + 1 ]{run} && $runs[ $seg[ $a + 1 ]{run} ][0] == $a + 1 ? $runs[ $seg[ $a + 1 ]{run} ] : undef;
        push @e, $after->[1] if $after;
        # default deny: another option run after the question (an aside or a second question) makes
        # the turn's question unknown
        return [] if grep { $_->[0] > $a && (!$after || $_->[0] > $after->[1]) } @runs;
        my $k = $a;
        while ($k > 0 && $seg[ $k - 1 ]{k} =~ /\A(?:lead|ask)\z/) { $k--; push @s, $k }
        if (!$after && $a > 0 && defined $seg[ $a - 1 ]{run}) {
            my $r = $runs[ $seg[ $a - 1 ]{run} ];
            push @s, $r->[0];
            push @s, $r->[0] - 1 if $r->[0] > 0 && $seg[ $r->[0] - 1 ]{k} eq 'lead';
            # an ask that only points at the options before it (`Which one?`): the options are the question
            if (!grep { !$POINT_W{$_} } @{ _qtok($seg[$a]{s}) }) {
                my @ps = ($r->[0], ($r->[0] > 0 && $seg[ $r->[0] - 1 ]{k} eq 'lead' ? ($r->[0] - 1) : ()));
                for my $x (@ps) { push @{ $extra }, [ map { @{ _qtok($seg[$_]{s}) } } $x .. $r->[1] ] }
            }
        } elsif (!$after && $a > 0 && $seg[ $a - 1 ]{k} eq 'txt' && !grep { !$POINT_W{$_} } @{ _qtok($seg[$a]{s}) }) {
            # verdict 7 rule 4 (round 8 self-attack set 1): an ask of pointing words only with no option list
            # (`OK?`, `Sound good?`) asks about the sentence before it: the two are its question too
            push @{ $extra }, [ map { @{ _qtok($seg[$_]{s}) } } $a - 1 .. $a ];
        }
    } elsif (@runs) {
        # two option lists and no `?`: the question is not known
        return [] if @runs > 1;
        my $r = $runs[-1];
        @s = ($r->[0]);
        @e = ($r->[1]);
        push @s, $r->[0] - 1 if $r->[0] > 0 && $seg[ $r->[0] - 1 ]{k} eq 'lead';
    }
    my @out;
    for my $x (@s) { for my $y (@e) { push @out, [ map { @{ _qtok($seg[$_]{s}) } } $x .. $y ] } }
    return [ @out, @$extra ];
}
# VERDICT-21 rule 3 (P1, P3; R21RV-01): _turn_asks(turn text) -> 1 when a question may stand in the turn before an
# owner input, as the question reader reads one: a `?` sentence or any option run (one run is the question; two with no
# `?` leave it unknown, so default deny reads one as standing). Fenced and `>` lines hold none. By form, never by a word.
# (round 22 lane A, fresh set 1, P1 default deny where the question reader reads no ask: a question mark that ends a
# phrase, before a space, the line's end, a closing bracket or quote, an emphasis mark or another stop, in any script's
# form, outside fenced, `>` lines and inline code, stands for a question too: `(which one?)`, `**Which one?!**`, a
# full-width one. A mark inside a word, a link or code asks nothing: `logs?day=1`, `` `--which?` ``. Characters only, no
# \p{} class: AT-P-11)
our $QMARK = "?\x{FF1F}\x{061F}\x{FE56}\x{2047}\x{2048}\x{2049}\x{203D}\x{1367}\x{055E}\x{2E2E}";
our $QEND = ")\\]}\"'\x{201D}\x{2019}\x{BB}\x{203A}\x{300D}\x{300F}\x{3011}\x{FF09}*_~.,!;:\x{2026}\x{3002}\x{FF01}";
my $QM_RE = qr/[\Q$QMARK\E](?=\z|\s|[\Q$QMARK$QEND\E])/;
# VERDICT-22 rule 1 (P1, P5): _typed_q(unit as typed) -> 1 when the owner's typed unit holds a question mark of any form
# the plugin knows, anywhere in it (code too): only a note's reading, `typed as a question`, that never decides a tier,
# so a mark read where no question stands errs toward the note
my $TYPED_Q_RE = qr/[\Q$QMARK\E\x{00BF}\x{037E}\x{2753}\x{2754}]/;
sub _typed_q { my ($t) = @_; return defined $t && $t =~ $TYPED_Q_RE ? 1 : 0 }
# VERDICT-22 rule 5 (P1, P3; R22RV-03): _turn_quiet(turn text) -> 1 when the turn since the owner's previous input holds no
# reply text but a courtesy or assent alone: every sentence of it (split after a `.` or `!` only) the ruled courtesy or
# assent words whole with at most one closing `.` or `!` (`Ok.`, `Thanks!`, `Got it.`), or none. Default deny, by form:
# a report, a question in any mark or script, an option list, a word outside those forms keeps `said` where it is.
sub _turn_quiet {
    my ($t) = @_;
    for my $l (split /\n/, _chars_of($t // '')) {
        for my $s (split /(?<=[.!])\s+/, $l) {
            next unless $s =~ /\S/;
            return 0 unless _courtesy_whole($s) && _alone_marks($s);
        }
    }
    return 1;
}
# (round 24, the root's ruling on lane A's round-23 open call, P1, P3, default deny: the turn's whole content decides by
# form, so a turn that holds other rows than reply text is no courtesy turn, whatever its text.) _turn_other(row) -> 1 for
# a row of the turn that is no reply text: any sidechain row, a meta row, a user row holding a tool result, an assistant
# row holding any block that is no text (a tool call, a thinking part, an unknown block). An attachment, system or
# progress row is Claude Code's record (a hook's output, a notice), no content of the reply. $TURN_OTHER_RE finds the
# lines worth decoding for it: by form only, a line it misses holds none of those forms.
our $TURN_OTHER_RE = qr/"(?:isSidechain|isMeta)"\s*:\s*true|"tool_use_id"|"type"\s*:\s*"(?!(?:text|assistant|user|message)")/;
sub _turn_other {
    my ($j) = @_;
    return 1 unless ref $j eq 'HASH';
    return 1 if $j->{isSidechain};
    my $t = $j->{type} // '';
    return 0 unless $t eq 'user' || $t eq 'assistant';
    return 1 if $t eq 'user' && $j->{isMeta};
    my $c = ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
    return 0 unless ref $c eq 'ARRAY';
    for my $b (@$c) {
        return 1 unless ref $b eq 'HASH';
        my $bt = $b->{type} // '';
        return 1 if $t eq 'user' ? $bt eq 'tool_result' : $bt ne 'text';
    }
    return 0;
}
# _tq_form(tq) -> the form a kept `said` time's note names: `p` after a reply that is more than a courtesy (rule 5), else
# `q` (a question, a dialog or plan, a cut turn, another session's row: the note's older form)
sub _tq_form { my ($tq) = @_; return ($tq // q{}) eq q{p} ? q{p} : q{q} }
sub _turn_asks {
    my ($t) = @_;
    my ($ask, $runs) = (0, 0);
    my $sp = _q_spans($t // '', \$ask, \$runs);
    return 1 if $ask || $runs || @$sp;
    my @ls = split /\n/, _chars_of($t // '');
    my ($fm) = _fences(\@ls);
    for my $i (0 .. $#ls) {
        next if $fm->{$i} || $ls[$i] =~ /\A\s*>/;
        (my $l = $ls[$i]) =~ s/(`+).*?\1//g;
        return 1 if $l =~ $QM_RE;
    }
    return 0;
}
sub _asked {
    my ($qt, $text, $dialog, $qn) = @_;
    return 0 unless $qt && @$qt && defined $text;
    my $want = join "\x{0}", @$qt;
    # (round 11 lane B self-attack set 3, P3: checked means checked against the transcript character for character,
    # spacing, case, curly quotes and inline marks aside, so a filed question whose sign or bound differs, `≤` for `≥`,
    # `-2` for `+2`, is not checked: its words must also stand in the turn as they are)
    my $chars = sub { my ($t) = @_; return 1 unless defined $qn; return length $qn && index(_qnorm($t), $qn) >= 0 ? 1 : 0 };
    # a dialog answer's question is the dialog's own question, whole
    return 1 if $dialog && join("\x{0}", @{ _qtok(_chars_of($text)) }) eq $want && (!defined $qn || $qn eq _qnorm($text));
    # verdict 10 rule 2 (P2, P5): the turn's whole stated text checks as the question of any turn, one that asks too, so
    # an answer can be filed with the whole order it answers (the only form of a typed answer that covers it)
    my $st = _stated(_chars_of($text));
    return 1 if !$dialog && join("\x{0}", @{ _qtok($st) }) eq $want && (!defined $qn || $qn eq _qnorm($st));
    my $ask = 0;
    my $sp = _q_spans($text, \$ask);
    return 1 if (grep { join("\x{0}", @$_) eq $want } @$sp) && $chars->($text);
    # verdict 9 rule 2: a turn that asks nothing (no `?` sentence, no option list) has its stated order as the question:
    # the turn's text whole, back to the owner's previous input (paragraphs of a courtesy or an assent alone aside).
    # (round 10 lane B self-attack set 1: its last paragraph alone checked a report filed after an order, `The tests
    # pass.`, and the row then covered an `ok` to the order it left out)
    return 0;
}
sub _chars_of { my ($s) = @_; return transcript::_chars($s // '') }
# _qnorm(text) -> the text as the question check and the whole-order hold compare it by characters (verdict 10 rule 2,
# round 11 lane B self-attack set 3): folded (case, curly quotes, spacing), inline code and emphasis marks aside, every
# other character kept, so a sign, bound or digit makes another text
sub _qnorm { my ($s) = @_; return fold(_demark(_chars_of($s // ''))) }

# The assistant's text since the owner's previous message: the main assistant rows kept (raw lines
# or decoded rows), their text parts joined.
# Verdict 8 rule 3 (P2, P5; R8L-03): the question reader reads every assistant row back to the owner's
# previous input. A row with no text part (a tool call alone) holds nothing to read and is not kept
# (asst_push); when more than $ASST_KEEP rows with text came since that input, the oldest are dropped
# and the turn is marked cut: an answer to a cut turn reads as standing, its order not seen whole.
our $ASST_KEEP = 32;
# Verdict 11 rule 3 (P2, P5): a turn that holds a tool call (its input), a plan, a dialog (its question and options) or a
# tool result it reports (an agent's result) shows the owner an order that sits outside any filed question, so an answer
# to it is uncoverable. asst_acts(assistant row or raw line) -> 1 when the row holds a content block that is no text and
# no thinking: a tool call of any kind (a command, a file write, a to-do list, a message tool, a plan, a dialog, an
# agent), and any other or unknown block (default deny); 0 for text and thinking only. Decided on the decoded row, by its
# form, never by a word. A raw line counts as acting at once when it holds a tool use's type pair (`"type":"tool_use"`:
# the pair can only be the row's structure, since a quote inside a string is escaped; it can stand only in a tool call,
# so reading it as one is fail safe); any other line is decoded, and a line that does not decode acts.
our $ACT_RAW = qr/"type"\s*:\s*"(?:server_|mcp_)?tool_use"/;
sub asst_acts {
    my ($x) = @_;
    unless (ref $x) {
        return 1 if ($x // '') =~ $ACT_RAW;
        $x = eval { jsonc::decode($x // '') };
        return 1 unless ref $x eq 'HASH';
    }
    my $c = ref $x->{message} eq 'HASH' ? $x->{message}{content} : undef;
    return 0 unless defined $c && ref $c;
    return 1 unless ref $c eq 'ARRAY';
    return (grep { !(ref $_ eq 'HASH' && defined $_->{type} && !ref $_->{type} && $_->{type} =~ /\A(?:text|thinking|redacted_thinking)\z/) } @$c) ? 1 : 0;
}
# VERDICT-12 rule 1 (P2, P3, P5): adds_words(owner input text) -> 1 when the input has text, as the count reads it
# (rulingshealth::adds_words): any character beyond whitespace in its decoded text, a command record read by its
# arguments, by form and never by its words (an assent, a courtesy or an emoji alone is text). Only an image only, blank
# parts, a command record with no arguments and an empty list keep the earlier turn and the answer's position.
sub adds_words {
    my ($t) = @_;
    eval { require "rulingshealth.pm" } unless defined &rulingshealth::adds_words;
    return defined &rulingshealth::adds_words ? rulingshealth::adds_words($t) : 1;
}
# asst_has_text(row or raw line) -> 1 when the row may hold a text part: the keep test of the turn's buffer (asst_push)
# and its cap only. Verdict 11 rule 4: whether the reply has text, for the answer's position, is read on the decoded text
# parts alone (_asst_text, then answer_pos: words beyond a courtesy or an assent); a tool input's key never counts there,
# and a raw line kept here for such a key only adds an empty paragraph and cuts the turn sooner (fail safe).
sub asst_has_text {
    my ($x) = @_;
    return (index($x // '', '"text"') >= 0 || ($x // '') =~ /"content"\s*:\s*"/) ? 1 : 0 unless ref $x;
    my $c = ref $x->{message} eq 'HASH' ? $x->{message}{content} : undef;
    return 1 if defined $c && !ref $c && $c =~ /\S/;
    return (ref $c eq 'ARRAY' && grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'text' } @$c) ? 1 : 0;
}
# asst_shows(decoded assistant row) -> 1 when the row shows the owner anything to answer: any content block but a
# thinking one (a text part, a tool call of any kind, a dialog, any other or unknown block: default deny), or string
# content with text. VERDICT-14 rule 1: another session's reply that shows anything ends this session's turn; a row of
# thinking alone (or no content) shows nothing, so it is no turn and ends none. Decided by the blocks' form, never by
# a word.
sub asst_shows {
    my ($j) = @_;
    my $c = ref $j eq 'HASH' && ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
    return defined $c && $c =~ /\S/ ? 1 : 0 unless ref $c;
    return 1 unless ref $c eq 'ARRAY';
    return (grep { !(ref $_ eq 'HASH' && defined $_->{type} && !ref $_->{type} && $_->{type} =~ /\A(?:thinking|redacted_thinking)\z/) } @$c) ? 1 : 0;
}
# asst_push(\@buf, raw line or row, \$cut): keeps a row with text, the last $ASST_KEEP of them; sets $cut
# when one is dropped
sub asst_push {
    my ($buf, $x, $cut) = @_;
    return unless asst_has_text($x);
    push @$buf, $x;
    return unless @$buf > $ASST_KEEP;
    shift @$buf while @$buf > $ASST_KEEP;
    $$cut = 1;
}
sub _asst_text {
    my ($buf) = @_;
    my @t;
    for my $x (@$buf) {
        my $j = ref $x ? $x : eval { jsonc::decode($x) };
        next unless ref $j eq 'HASH' && ($j->{type} // '') eq 'assistant' && !$j->{isSidechain};
        push @t, transcript::_row_text($j);
    }
    # (each row a paragraph of its own: the question reader takes an ask's paragraph, never an earlier row)
    return join "\n\n", @t;
}

sub check_quotes {
    my ($path, $quotes, $sid) = @_;
    return undef unless defined $path && -f $path && -r _ && defined $sid && $sid ne '';
    my @q = map {
        my $x = ref $_ eq 'HASH' ? $_ : { q => $_ };
        my $f = fold(_demark($x->{q}));
        my $ap = (($x->{q} // '') =~ $BARE_YES || ($x->{q} // '') =~ $CHOICE || _appr_form($x->{q})) ? 1 : 0;
        my $qt = defined $x->{question} && $x->{question} =~ /\S/ ? _qtok($x->{question}) : undef;
        { f => $f, re => qr/(?<!\w)\Q$f\E(?!\w)/, qt => $qt, qn => (defined $qt ? _qnorm($x->{question}) : undef),
          # words an approval may be filed as: read against the whole input they came from
          ap => $ap,
          # verdict 8 rule 4: answer-like words (an assent, a pick, a short value) are the same order only with
          # the question they answer (self-attack set 2: so are any words filed as the answer to a question,
          # `the first one`, `both`: the order is the words and the question)
          al => ($ap || $qt || _bare($x->{q}) || _chatter($x->{q} // '')) ? 1 : 0,
          # (VERDICT-21 rule 2: the filed words as a unit keeps them, to tell an exact unit typed in another form)
          w => _unit_text(_demark($x->{q} // '')) }
    } @$quotes;
    my $need_q = grep { $_->{qt} } @q;
    # $exact->(unit set, info, i): the quote's words are a whole unit of the input (self-attack set 1: for words filed as
    # an answer, with their question, only with no listed opener or take-back marker set aside, since that is the answer)
    my $exact = sub { my ($us, $info, $i) = @_; return $us->{ $q[$i]{f} } && (!$q[$i]{qt} || (ref $info eq 'HASH' && ($info->{u0} || {})->{ $q[$i]{f} })) ? 1 : 0 };
    # VERDICT-21 rule 2 (P1, P3; R21RV-02): $exu->(info, i) -> {ue => the unit's hash} when the exact unit that holds the
    # filed words was typed in another form than them (the forms fold sets aside: letter case, quote style, spacing, end
    # dots or marks), else undef: the unit's typed text is then its words of record, read back at render (no text kept).
    # By the unit's characters against the filed words', never by a word.
    my $exu = sub {
        my ($info, $i) = @_;
        my ($x) = grep { $_->{f} eq $q[$i]{f} } @{ ref $info eq 'HASH' ? $info->{units} || [] : [] };
        return $x && $x->{t} ne $q[$i]{w} ? { ue => qsha($x->{t}) } : undef;
    };
    # ($exn->(unit, i): the same for a unit _unit_of found exact, the filed words whole in a quoted or pasted line)
    my $exn = sub { my ($x, $i) = @_; return $x && $x->{exact} && $x->{t} ne $q[$i]{w} ? { ue => qsha($x->{t}) } : undef };
    my @res = map { { prov => 'not_found', rk => 0 } } @q;
    # verdict 7 rule 1: `pasted` (words in a pasted, quoted or taken-back line of an owner input) leaves the
    # check as the owner's (or the dialog's) words with the mark `pm`: the tier adds a mark, never a weaker
    # state. Verdict 8 rule 1: words found inside a whole unit of an owner input (a sentence, line or list
    # item, else the message) pin that unit (`cut`: its hash `us`, the row's offset `uo`), never the cut;
    # there is no fragment tier. At one tier the typing that holds the words whole ranks first.
    # (VERDICT-24 rule 2: `other`, words found only in another session's row, ranks above a relay and below the owner's)
    my %rank = (not_found => 0, relayed => 1, other => 2, pasted => 3, dialog => 4, owner => 5);
    # ctx (verdict 4 rule 5): for the owner's words, `plain` when a message that holds them is a plain
    # order (no condition or other lead before their line, no question and no take-back or hedge in
    # the rest of the message), else `qualified`; a dialog answer is plain
    # VERDICT-14 rule 2 (P2, P5; RDC14-01): `$lfrow`, the row being read is one the session test reads as another session's
    # (a copied row or a later one); a row of record set from it carries `lf`, so it covers no input (rulingshealth::unfiled)
    my $lfrow = 0;
    my $set = sub {
        my ($i, $p, $j, $asked, $ctx, $x) = @_;
        $x ||= {};
        my $ts = ref $j eq 'HASH' && !ref $j->{timestamp} ? $j->{timestamp} : undef;
        my $cut = $x->{cut};
        # (verdict 8 rule 4: an answer filed with its question is that answer only where it answers that question)
        my $rk = $q[$i]{al} && $q[$i]{qt} ? ($asked ? 64 : 0) + $rank{$p} * 4 + ($cut ? 0 : 2)
               : $rank{$p} * 4 + ($cut ? 0 : 2) + ($asked ? 1 : 0);
        my $cur = $res[$i];
        # verdict 8 rule 4 (P2, P5): a later typing is the same typing only when it is the same whole order: for
        # answer-like words, an answer to the row's checked question (an assent, a pick or a short value to
        # another question is a new input); for a row whose words of record are a unit around its filed words
        # (rule 1), that unit typed again; else the row's words, whole (verdict 7 rule 2's keep direction: the
        # old words typed again, an aside around them too, keep the row newer than an older successor)
        # verdict 9 rule 3 (P3): for a row that is no answer, only the same whole unit (its words of record typed
        # again, a listed opener or lead aside: no cut) is the same typing and moves the latest typing it prints as
        # `said`; its words inside a longer unit (containment) only keep the row newer than an older successor (`ke`,
        # verdict 7 rule 2's keep direction) and never print a later time
        my $whole_u = defined $cur->{us} ? ($cut && ($cut->{us} // '') eq $cur->{us} ? 1 : 0) : $cut ? 0 : 1;
        # verdict 9 rule 2 (P2, P3, P5): an answer is the same typing only as an answer to the same whole order (the key of
        # answer_order: the turn's text and the dialog read whole), never as one to the same ask words after another order
        # verdict 10 rule 2 (P2, P3, P5): an answer is only its own typing of record: a later answer-like input is never
        # the same typing, whatever its words and whatever the turn before it (the same text after another tool call,
        # earlier reply or image too), so it is counted and never re-times the row
        my $same = !$cur->{rk} ? 1
                 : $q[$i]{al} ? 0
                 : $whole_u;
        my $kp = !$cur->{rk} || $q[$i]{al} ? $same : 1;
        # verdict 11 rule 2 (P3): a later typing read as pasted or quoted (a fenced or `>` line, a message wholly in quote
        # marks, a marked row such as a slash command's arguments) never moves `said`: only the old words whole at the
        # owner's own tier do; it still keeps the row newer than an older successor
        my $said_ok = $p ne 'pasted' || !$cur->{rk} ? 1 : 0;
        # VERDICT-21 rule 3 (P1, P3; R21RV-01): `said` moves only to a later typing whose checked facts match the row's, both
        # ways: a row that is no answer has no question, so a later typing with a question before it (`tq`: the turn asks
        # or lists options, is cut, holds another session's reply or this session's dialog; a dialog pick; a rejection's
        # reason, which answers Claude Code's permission prompt) is its own input, counted as before, and the row keeps its
        # own time (an answer-like row never moves: verdict 10 rule 2). It still keeps the row newer than an older successor.
        # By the typing's position and form, never by a word.
        # The row's order time (`lo`, read by _epoch: which row is newer, the retired values, the pages' order) keeps the
        # reading it had, so only the printed time changes.
        my $said_ok0 = $said_ok;
        $said_ok = 0 if $cur->{rk} && $x->{tq};
        if ($rank{$p} >= $rank{pasted} && defined $ts && ($kp || $rk > $cur->{rk})) {
            my $e = util::parse_iso($ts);
            if (defined $e && $said_ok && ($same || $rk > $cur->{rk}) && (!defined $cur->{oe} || $e > $cur->{oe})) { $cur->{oe} = $e; $cur->{olast} = $ts }
            # (R22A-02: with the typing's form, `q` for one with a question before it, so the line can show it)
            if (defined $e && $said_ok0 && ($same || $rk > $cur->{rk}) && (!defined $cur->{loe} || $e > $cur->{loe})) { $cur->{loe} = $e; $cur->{lolast} = $ts; $cur->{loef} = $said_ok ? undef : _tq_form($x->{tq}) }
            if (defined $e && (!defined $cur->{ke} || $e > $cur->{ke})) { $cur->{ke} = $e; $cur->{klast} = $ts; $cur->{kef} = q{m} }
            # (verdict 6 rule 2's keep direction: a later typing that holds the words with more around them qualifies
            # them, so such a row replaces nothing)
            $cur->{ctx} = 'qualified' if !$same && $cur->{rk} && defined $cur->{ctx} && ($cur->{prov} // '') =~ /\A(?:owner|dialog|pasted)\z/;
        }
        # verdict 7 rule 4: a typing that answers a standing question is no approval, whatever its words (verdict 8
        # rule 4: a typing of the same whole order; a new typing of record keeps an earlier one's only when both
        # are the row's words whole and no answer)
        my $st = $x->{standing} && $rank{$p} >= $rank{pasted} ? 1 : undef;
        $cur->{st} = 1 if $st && $same && $rk <= $cur->{rk};
        # (round 13 lane B self-attack set 1, P1, P2: while no typing's turn holds an answer row's filed question, an
        # identical typing at the same tier that answered a standing turn makes the row standing, so it is never read as an
        # approval or as words that state nothing by its first typing's one-time ask; decided by the turns' form, never by
        # the words. A row whose every typing answered a one-time ask stays one, so the summary's question alone never
        # turns a one-time consent into a ruling)
        $cur->{st} = 1 if $st && $q[$i]{al} && $q[$i]{qt} && !$asked && $cur->{rk} && $rk == $cur->{rk} && ($cur->{qa} // '') ne 'asked';
        # (VERDICT-12 rule 1, P2, P3: with every input with text ending the turn, a typing whose own turn holds the filed
        # question ranks above every identical typing whose turn does not (`$asked`, 64), so a row never binds to an
        # earlier identical typing whose turn does not hold its question while a later one's does. When no typing's turn
        # holds it, the row keeps its first typing and prints `question not checked`: round 13 lane B's self-attack set 1
        # found that moving it to a later identical typing re-times a replaced answer row past its replacement)
        # (self-attack set 1: at one rank, a newer whole unit around the same filed words is the unit of record:
        # a newer message of the owner wins; the older unit stays counted)
        if ($rk > $cur->{rk} || ($cut && !$same && $rk == $cur->{rk})) {
            my $keep = $cur->{rk} && !$q[$i]{al} && !$cut && !defined $cur->{us} ? $cur->{st} : undef;
            $res[$i] = { prov => $p, at => $ts, last => $ts, rk => $rk, oe => $cur->{oe}, olast => $cur->{olast}, loe => $cur->{loe}, lolast => $cur->{lolast}, loef => $cur->{loef}, lol => $ts, ke => $cur->{ke}, klast => $cur->{klast}, kef => $cur->{kef}, st => ($st || $keep ? 1 : undef),
                         ($p eq 'pasted' ? (psrc => $x->{src} // 'owner') : ()), ($lfrow && $p ne 'relayed' ? (lf => 1) : ()),
                         ($q[$i]{qt} && $rank{$p} >= $rank{pasted} ? (qa => ($asked ? 'asked' : 'unasked'), ($asked && defined $x->{qo} ? (qo => $x->{qo}) : ())) : ()),
                         ($cut ? (us => $cut->{us}, uo => $x->{uo}) : $x->{ex} ? (ue => $x->{ex}{ue}, uo => $x->{uo}) : ()),
                         (_typed_q($x->{ut}) ? (uq => 1) : ()),
                         (defined $ctx ? (ctx => ($cut ? 'qualified' : $ctx)) : ()) };
            return 1;
        }
        return 0 unless $same;
        if ($rk == $cur->{rk}) {
            $cur->{last} = $ts if defined $ts && $said_ok;
            ($cur->{lol}, $cur->{lolf}) = ($ts, $said_ok ? undef : _tq_form($x->{tq})) if defined $ts && $said_ok0;
            # verdict 6 rule 2: a later qualified typing of the same words wins at equal rank
            $cur->{ctx} = 'qualified' if ($ctx // '') eq 'qualified';
        }
        # 1 when this typing is the typing of record or the same whole order typed again (only such a typing
        # opens the owner's next input window for the row)
        return 1;
    };
    open(my $fh, '<:raw', $path) or return undef;
    # (`$pin`, the owner's typed input before the turn: part of the whole order answer_order keys)
    my (%asked, @order, @abuf, @win, $acut, $pin);
    # the earlier words a later input qualifies: in force, marked (owner's or a dialog answer's)
    my $qualify = sub { my ($i) = @_; return unless ($res[$i]{prov} // '') =~ /\A(?:owner|dialog|pasted)\z/; $res[$i]{ctx} = 'qualified'; $res[$i]{nb} = 1 };
    # verdict 8 rule 5 (P2, the keep direction only): a rejection reason that holds a row's words whole, as
    # one of its sentences or lines, is a later typing of that row: it moves the row's latest typing (so an
    # older successor no longer ends it). It never pins a row, never opens a window and never names a
    # successor; an answer-like row is never moved by one (its question is not the reason's).
    my $keep_by_reason = sub {
        my ($j, $fr) = @_;
        my $ts = ref $j eq 'HASH' && !ref $j->{timestamp} ? $j->{timestamp} : return;
        my $e = util::parse_iso($ts) // return;
        for my $rt (defined &rulingshealth::_reject_reasons ? rulingshealth::_reject_reasons($j) : ()) {
            my (undef, undef, undef, undef, $info) = _units(util::text($rt) // '');
            my @uf = map { $_->{f} } @{ $info->{units} || [] };
            my %uh = map { ((qsha($_->{t}) // '') => 1) } @{ $info->{units} || [] };
            # (verdict 9 rule 3, verdict 11 rules 1 and 2: a unit at his own tier, its words whole with no opener aside; the
            # round 13 root ruling on R12L-04: another session's reason is none. Since VERDICT-21 rule 3 such a unit moves only
            # the row's order time, `lo`, never the `said` time it prints)
            my @own = $fr ? () : grep { ($_->{tier} // q{}) eq q{own} } @{ $info->{units} || [] };
            my %uwo = map { ($_->{f} => 1) } @own;
            my %uho = map { ((qsha($_->{t}) // q{}) => 1) } @own;
            for my $i (0 .. $#q) {
                my $cur = $res[$i];
                next if $q[$i]{al} || ($cur->{prov} // '') !~ /\A(?:owner|dialog|pasted)\z/;
                # (self-attack set 1: the words whole anywhere in a unit, as a typed restatement keeps, `no — <words>`)
                next unless defined $cur->{us} ? $uh{ $cur->{us} } : grep { $_ =~ $q[$i]{re} } @uf;
                if (!defined $cur->{ke} || $e > $cur->{ke}) { $cur->{ke} = $e; $cur->{klast} = $ts; $cur->{kef} = q{r} }
                # (VERDICT-21 rule 3, P1, P3: a reason answers Claude Code's permission prompt, a question no row holds, so it
                # never moves the `said` time a row prints, which verdict 9 rule 3 let a unit of it that is the row's words
                # whole do: it only keeps the row newer than an older successor)
                next unless defined $cur->{us} ? $uho{ $cur->{us} } : $uwo{ $q[$i]{f} };
                # (R22A-02: the form `r`, a reason for rejecting a tool call, so the line can show it)
                if (!defined $cur->{loe} || $e > $cur->{loe}) { $cur->{loe} = $e; $cur->{lolast} = $ts; $cur->{loef} = 'r' }
            }
        }
    };
    # Round 13 root ruling on R12L-04 (P1, P4): a row whose sessionId is not this session's and that stands after this
    # session's first own row (so it is no part of a fork-copied prefix, whose rows all come first) is not the owner's
    # typing in this session: it reads at the pasted tier (shown whole with the paste mark, never plain, no successor
    # power, no `said`), decided by form (its sessionId and its position), never by its words.
    # Verdict 13 rule 1 (P1-P4): the copied rows before that first own row are the owner's typing only along their
    # lineage (`_lineage`): a row with another session's rows both before and after it stood after that session's own
    # rows, so it reads the same way (and a row whose sessionId is no string is no session's row).
    # VERDICT-14 rule 3: one reading of a row's session for every test (session_test: the decoded top-level sessionId,
    # from the row's raw text).
    my $foreign = session_test($path, $sid);
    # VERDICT-14 rule 1 (P1, P4; R14L-01): another session's row is never this session's turn, whatever its type, by the
    # same sessionId-and-position test. Such an assistant row holds no question and opens no ask window (a dialog it opens
    # is no question: its answers are read as answers to none, `fr`). A subagent's row is no main turn either.
    # VERDICT-15 rule 1 (P2, P4, P5; R15L-03): such a reply that shows anything removes only itself from the turn: the
    # turn an input answers still runs back to the owner's previous input, so this session's earlier replies, dialogs and
    # cut marks stay in it (`@abuf`, `$acut`). It marks the interval (`$afor`, until the owner's next input that adds
    # words): a typed input there is an answer whose question no reply can be shown to hold, whichever replies of this
    # session follow, so it shows `question not checked` and reads as standing (it replaces nothing and is no approval),
    # and the count keeps it (rulingshealth::unfiled, `$tfor`). Decided by position, never by a word; a pick in this
    # session's own dialog is tied to that dialog by its tool call id and stays checked against it.
    my $afor = 0;
    # (VERDICT-21 rule 3: `$tdlg`, the turn since the owner's previous input holds a dialog or a plan of this session's main
    # thread: a question before his next typing; reset where the turn is)
    my $tdlg = 0;
    # (round 24: `$toth`, the turn since the owner's previous input holds a row that is no reply text, _turn_other; reset
    # where the turn is)
    my $toth = 0;
    # VERDICT-15 rule 2 (P2; R15L-01, R15L-02): `$wact`, a reply of this session in a successor's next-input window that
    # acts (a tool call, an agent call or a dialog: asst_acts, as the count's `$tact` reads it); read only while a window
    # is open, and reset where the turn is
    my $wact = 0;
    my $wacts = sub {
        my ($x) = @_;
        my $j = ref $x ? $x : eval { jsonc::decode($x) };
        return 1 unless ref $j eq 'HASH';
        return 0 if $j->{isSidechain} || ($j->{type} // '') ne 'assistant';
        return asst_acts($j);
    };
    my $fturn = sub {
        my ($x) = @_;
        my $j = ref $x ? $x : eval { jsonc::decode($x) };
        return unless ref $j eq 'HASH' && ($j->{type} // '') eq 'assistant' && !$j->{isSidechain} && asst_shows($j);
        $afor = 1;
        my $c = ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
        return unless ref $c eq 'ARRAY' && grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'tool_use' } @$c;
        transcript::_dialogs_asked($j, \%asked, \@order);
        for my $it (grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'tool_use' && defined $_->{id} && !ref $_->{id} } @$c) {
            $asked{ $it->{id} }{fr} = 1 if ref $asked{ $it->{id} } eq 'HASH';
        }
    };
    # VERDICT-17 rule 1 (P1, P2; R17L-01): `%dlg`, the tool call ids of this session's dialogs, a question dialog or a
    # plan, of the main thread or of a subagent of this session. A tool result that answers one is the owner's dialog
    # answer, so it qualifies an open next-input window by its form and its session, whatever its words, as a
    # rejection does (the main thread's answers are read for their words below as before)
    my %dlg;
    my $dlg_reg = sub {
        my ($j) = @_;
        my $c = ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
        return 0 unless ref $c eq 'ARRAY';
        my $k = 0;
        for my $it (@$c) {
            next unless ref $it eq 'HASH' && ($it->{type} // '') eq 'tool_use' && defined $it->{id} && !ref $it->{id};
            my $n = $it->{name} // '';
            next unless !ref $n && ($n eq "AskUserQuestion" || $n eq "ExitPlanMode");
            $dlg{ $it->{id} } = 1;
            $k++;
        }
        return $k;
    };
    my $dlg_ans = sub {
        my ($j) = @_;
        my $c = ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
        return 0 unless ref $c eq 'ARRAY';
        return scalar grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'tool_result' && defined $_->{tool_use_id}
                             && !ref $_->{tool_use_id} && delete $dlg{ $_->{tool_use_id} } } @$c;
    };
    my $pos = 0;
    while (defined(my $line = <$fh>)) {
        # verdict 8 rule 6: past the deadline (rulingspages::deadline), stop at the next line
        die "rulings-deadline\n" if $rulingspages::LATE;
        my $off = $pos;
        $pos += length $line;
        $lfrow = 0;
        my $isu = index($line, '"user"') >= 0 || index($line, '"queued_command"') >= 0;
        my $isa = index($line, '"assistant"') >= 0;
        if (!$toth && ($isu || $isa) && $line =~ $TURN_OTHER_RE) {
            my $oj = eval { jsonc::decode($line) };
            $toth = 1 if _turn_other($oj);
        }
        if (!$isu) {
            next unless $isa;
            if ($line =~ /"type"\s*:\s*"assistant"/) {
                if ($foreign->($line, $off)) { $fturn->($line); next }
                $wact = 1 if @win && !$wact && $wacts->($line);
                asst_push(\@abuf, $line, \$acut);
            }
            next unless index($line, '"AskUserQuestion"') >= 0 || index($line, '"ExitPlanMode"') >= 0;
            my $j = eval { jsonc::decode($line) } or next;
            next unless ($j->{type} // '') eq 'assistant';
            if ($foreign->($line, $off)) { $fturn->($j) unless $j->{isSidechain}; next }
            my $nd = $dlg_reg->($j);
            next if $j->{isSidechain};
            $tdlg = 1 if $nd;
            transcript::_dialogs_asked($j, \%asked, \@order) if index($line, '"AskUserQuestion"') >= 0;
            next;
        }
        my $tr = index($line, '"tool_use_id"') >= 0;
        my $rj = $tr && defined &rulingshealth::reject_line && rulingshealth::reject_line($line) ? 1 : 0;
        next if $tr && !%asked && !$rj && !(@win && (%dlg || index($line, 'Request interrupted') >= 0))
             && !($isa && $line =~ /"type"\s*:\s*"assistant"/);
        my $j = eval { jsonc::decode($line) };
        next unless ref $j eq 'HASH';
        if (($j->{type} // '') eq 'assistant') {
            if ($j->{isSidechain}) { $dlg_reg->($j) if index($line, '"tool_use"') >= 0 && !$foreign->($line, $off); next }
            if ($foreign->($line, $off)) { $fturn->($j); next }
            $tdlg = 1 if index($line, '"tool_use"') >= 0 && $dlg_reg->($j);
            $wact = 1 if @win && !$wact && $wacts->($j);
            asst_push(\@abuf, $j, \$acut);
            transcript::_dialogs_asked($j, \%asked, \@order) if index($line, '"AskUserQuestion"') >= 0;
            next;
        }
        if ($tr) {
            # VERDICT-16 rule 2 (P2; R16L-02): a rejection row of the owner's, with a reason or without one, is an input in
            # answer position (it answers a tool call), so it qualifies every open next-input window, as a dialog answer
            # does: the pair ends nothing, both rows stay in force with the conflict line. Decided by the row's form
            # (`$rj`, the reject text of Claude Code) and its session (`$fr`: another session's rejection is no input of
            # the owner's, so it neither qualifies nor closes his window), never by the reason's words
            # (round 17 lane B set 1, P2: the owner's rejection of a subagent's tool call, a sidechain row of this session,
            # is his input too, so it qualifies the window as well; it still pins nothing and opens no window)
            # (VERDICT-17 rule 1, P1, P2; R17L-01: so do the owner's answer to a dialog of this session, a subagent's too,
            # and his interrupt of a tool call, each by its form and its session, never by a person-origin test, which is
            # the approvals'; like the rejection, the interrupt pins nothing and opens no window)
            if (@win && ($j->{type} // '') eq 'user' && ($rj || $dlg_ans->($j) || transcript::interrupt_row($j))
                && !$foreign->($line, $off)) {
                $qualify->($_) for @win;
                @win = ();
            }
            next unless ($j->{type} // '') eq 'user' && !$j->{isSidechain} && defined transcript::person_origin($j);
            my $fr = $foreign->($line, $off);
            $lfrow = $fr ? 1 : 0;
            $keep_by_reason->($j, $fr) if $rj;
            # (VERDICT-14 rule 1: an answer to another session's dialog answers no question of this session)
            my $c = ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
            my $fq = %asked && ref $c eq 'ARRAY'
                && grep { ref $_ eq 'HASH' && defined $_->{tool_use_id} && !ref $_->{tool_use_id}
                          && ref $asked{ $_->{tool_use_id} } eq 'HASH' && $asked{ $_->{tool_use_id} }{fr} } @$c;
            my @ans = %asked ? transcript::_dialog_answers($j, \%asked) : ();
            next unless @ans;
            # verdict 6 rule 2: a dialog's answers are the owner's next input for the window before it
            # (a typed order, an earlier dialog)
            # (VERDICT-15 rule 2, P2: a dialog's answer stands in answer position by its form, since the dialog asks,
            # this session's or another session's (`$fq`): it qualifies the window whatever its words)
            if (@win) {
                $qualify->($_) for @win;
                @win = ();
            }
            my @new;
            for my $d (answer_units(@ans)) {
                my ($u, $ft, $pu, $pt, $info) = _units($d->{text});
                # verdict 7 rule 4: the dialog's question, read whole, against the answer (round 8 self-attack
                # set 3: its header and the picked option's description too; a pick with notes beside it is
                # no listed whole form)
                # (verdict 8 rule 3: a dialog whose asks name no act of their own answers the turn's order: the
                # turn's text and the dialog are read as one turn, and a cut turn reads as standing)
                my $dq = $d->{whole} // $d->{ctx};
                # (VERDICT-14 rule 1: another session's dialog is no question: its answer reads as standing, with no
                # whole order and its question not checked)
                my $st = $fq ? 1
                       : q_points($dq) ? ($acut || $afor || !_q_once(q_turn(_asst_text(\@abuf), $d->{ctx}, $dq), $d->{text}, 0) ? 1 : 0)
                       : _q_once($dq, $d->{text}, 1) ? 0 : 1;
                # verdict 9 rule 2: the whole order this answer answers (the turn's text and the whole dialog)
                my $dqo = $need_q && !$fq ? answer_order(_asst_text(\@abuf), $acut, $d->{ord}, $pin) : undef;
                for my $i (0 .. $#q) {
                    next unless $q[$i]{f} ne '';
                    my $st = $st || ($q[$i]{ap} && $d->{noted}) ? 1 : 0;
                    my $asked = !$fq && $q[$i]{qt} && _asked($q[$i]{qt}, $d->{ctx}, 1, $q[$i]{qn});
                    # (self-attack set 2: words that stand twice in the answer pin the unit that holds both)
                    my $one = _occ($info, $q[$i]) <= 1;
                    # (VERDICT-24 rule 2, round 25 set 1: another session's answer to a dialog is a live row of that
                    # session too, so words found only there are that session's line, `other`, as its typed rows are)
                    if ($fr) {
                        $set->($i, 'other', $j, $asked) if (($exact->($u, $info, $i) || $exact->($pu, $info, $i)) && $one) || _unit_of($info, $q[$i]);
                        next;
                    }
                    if (!$exact->($u, $info, $i) || !$one) {
                        # verdict 7 rule 1: a pasted line of an answer keeps the dialog's protection, marked
                        if ($exact->($pu, $info, $i) && $one) { push @new, $i if $set->($i, 'pasted', $j, $asked, 'qualified', { src => 'dialog', ut => $d->{text}, standing => $st, uo => $off, qo => $dqo, ex => $exu->($info, $i), tq => 1 }) }
                        # verdict 8 rule 1: words inside a unit of an answer pin that whole unit (a pasted one marked)
                        elsif (my $x = _unit_of($info, $q[$i])) {
                            push @new, $i if $set->($i, $x->{tier} eq 'own' ? 'dialog' : 'pasted', $j, $asked, 'qualified',
                                                    { src => 'dialog', ut => $d->{text}, standing => $st, uo => $off, qo => $dqo, cut => _cut($x), ex => $exn->($x, $i), tq => 1 });
                        }
                        next;
                    }
                    # verdict 5 rule 2 (P2): a dialog answer is a plain order only when it is exactly one
                    # option label, picked alone, with no notes; verdict 6 rule 2: the other answers of the same
                    # dialog are inputs of its window (VERDICT-15 rule 2: each stands in answer position, since the
                    # dialog asks, so any other answer, another question's pick, notes, free text or a response,
                    # qualifies it whatever its words); notes, free text and a response are read as typed text
                    my $dctx = ($d->{picks} // 1) > 1 || ($d->{kind} // '') eq 'multi' ? 'qualified'
                             : ($d->{kind} // 'label') eq 'label' ? (($d->{noted} || grep { $_ != $d } @ans) ? 'qualified' : 'plain') : undef;
                    push @new, $i if $set->($i, 'dialog', $j, $asked, $dctx // _ctx($info, $q[$i]{f}), { ut => $d->{text}, standing => $st, uo => $off, qo => $dqo, ex => $exu->($info, $i), tq => 1 });
                }
            }
            @win = @new;
            next;
        }
        # verdict 7 rules 1 and 5: a reminder or interrupt part is dropped by itself; `other` counts the
        # parts that are not the owner's own text (a dropped part, an image, a document, any other kind)
        # verdict 8 rule 2: `mk`, a row whose text may not be his own (an origin-less row that opens with an
        # unlisted tag, a block left open): every word of it reads as pasted, protected and marked
        # VERDICT-17 rule 1 (P1, P2; R17L-01): the owner's interrupt of a reply, `[Request interrupted by user]`, of the main
        # thread or of a subagent of this session, is his input: it qualifies an open next-input window by its form and its
        # session (never by a person-origin test, which gives such a row no authority for approvals); it pins nothing and
        # opens no window
        # (and so is a typed row of his in a subagent of this session: a sidechain user row with a person's origin, which
        # the readers below never pin from; it only qualifies the window, the fail-safe direction)
        # (round 18 lane A set 3, P1, P2: a typed or queued row of this session that the person-origin test gives no
        # authority, an SDK host's prompt or a row with another origin, is read by its form and its session too: it
        # qualifies the window and pins nothing; a task notification, which Claude Code writes, is no typed row)
        # VERDICT-18 rule 3 (P2; R18L-02): so does a typed or queued row of this session with a person's origin whose content
        # the owner_input reader keeps nothing of (no part: content [], null or missing, a queued prompt []; or parts it sets
        # aside), whatever that content: the row's form is the owner's input, so it qualifies the window as a blank part
        # does. Decided by the row's form and its session, never by whether a part exists
        if (@win && (transcript::interrupt_row($j) || ($j->{isSidechain} && ($j->{type} // '') eq 'user' && ref $j->{origin} eq 'HASH'
                                                        && grep { ($j->{origin}{kind} // '') eq $_ } @transcript::PERSON_ORIGINS)
                     || transcript::typed_form($j) && (!defined transcript::person_origin($j, $j->{attachment}) || !defined((transcript::owner_input($j))[0])))
            && !$foreign->($line, $off)) {
            $qualify->($_) for @win;
            @win = ();
        }
        my ($k, $t, $other, $mk) = transcript::owner_input($j);
        # (R12L-04: another session's row after this session's first own row reads as a marked row: every word pasted;
        # VERDICT-14 rule 2: it covers no input, `$lfrow`)
        if (defined $k && $foreign->($line, $off)) { $mk = 1; $lfrow = 1 }
        if (defined $k) {
            # (a slash command record reads as its arguments, marked, as the count reads it)
            my $tin = $t;
            # (VERDICT-17 rule 1, P1, P2; R17L-01: `$cmd`, a row that records an action of the owner's by its form: a slash
            # command record, with or without arguments, a shell input, `<bash-input>`, or a queued input whose mode is
            # no typed prompt's; in a successor's window it is an input whatever its arguments, never a courtesy or
            # assent read from the text left once its markup is set aside)
            my $qm = ($j->{type} // '') eq 'attachment' && ref $j->{attachment} eq 'HASH' ? $j->{attachment}{commandMode} : undef;
            my $cmd = $tin =~ /\A\s*<bash-input>/ ? 1 : 0;
            # (a queued input of another mode is read as a command's arguments are: marked, so it pins at the pasted
            # tier and never as a plain order)
            if (defined $qm && (ref $qm || $qm ne 'prompt')) { $cmd = 1; $mk = 1 }
            if (defined &rulingshealth::command_args && defined(my $ca = rulingshealth::command_args($t))) { $t = $ca; $mk = 1; $cmd = 1 }
            my ($u, $ft, $pu, $pt, $info) = _units($t);
            my $actx = _asst_text(\@abuf);
            # verdict 6 rule 2 (P2 default deny): the owner's next input after words of his is every
            # input up to his next one that is no courtesy; it is exempt only as a whole form (a courtesy
            # or assent alone, which leaves the window open; the earlier words whole again; VERDICT-16
            # rule 1 drops the words of a filing alone and the bare answer to a question about another thing).
            # Any other input qualifies the earlier words; residue 1 (the root's ruling): they stay in
            # force, marked `nb` (the owner's next message may take them back)
            # verdict 7 rule 5 (P2): an input with a part that is not the owner's own text is no listed
            # whole form: it qualifies the earlier words, courtesy words beside the part included
            # (round 16 lane B set 2, P1, P2: another session's typed or queued input row is no input of the owner's, so it
            # never closes his window, by a listed form or otherwise: the window stays open after it for his next input,
            # which its mark, `$afor`, puts in answer position; such a row still qualifies the window where any input
            # would, the fail-safe direction. Decided by its sessionId and position)
            my @wsave = $lfrow ? @win : ();
            if (@win && ($other || $cmd)) {
                $qualify->($_) for @win;
                @win = ();
            }
            # VERDICT-15 rule 2 (P2; R15L-01, R15L-02): an input in answer position qualifies the window, whatever its
            # words. Answer position is read as the count and the dialog path read it: the interval since the owner's
            # previous input holds another session's reply that shows anything or its input row (`$afor`, as `$tfor`),
            # or this session's turn there asks or states an order or is cut (answer_pos), or acts (`$wact`, as
            # `$tact`). Decided by position and form, never by a word; such an input may take the successor back.
            if (@win && ($afor || $wact || answer_pos($actx, $acut))) {
                $qualify->($_) for @win;
                @win = ();
            }
            if (@win) {
                my $m = _demark($t // '');
                $m =~ tr/\x{2019}/'/;
                my $alone = _open_strip(fold($m));
                my $ask = 0;
                my $spans = length $actx ? _q_spans($actx, \$ask) : [];
                # only an input after a turn that neither asks, states nor acts may pass, as a courtesy or assent alone
                # (the window stays open), or as the successor's own words whole again; a bare answer to any ask of the
                # turn qualifies
                # (VERDICT-16 rule 1, P1, P2, P5; R16L-01: any other input qualifies the window, the words of a filed
                # ruling included. Whether a filed sentence is about another thing cannot be proved by its form, and a
                # filing is model text, so it never decides whether an owner ruling stays in force. Decided by form)
                my $bare = ($ask || @$spans) && ($m =~ $BARE_YES || _bare($m));
                # (self-attack set 3: courtesy words that ask, `is this right?`, `is that ok`, are no courtesy)
                # (round 17 lane A set 2, P2: alone is read by its form: words, spaces, a comma or apostrophe between
                # them and one closing run of `.` or `!`; an emoticon, a colon, a dash, quotes, brackets or an ellipsis
                # beside the words, `ok :(`, makes the input no courtesy or assent alone, so it qualifies the window)
                # (round 17 lane A set 3, P2, VERDICT-12's corollary: the courtesy reading's word list holds fragments,
                # `so`, `that`, `it`, `really`, `lol`, so an input of its words is a courtesy or assent only when it
                # holds a word of the ruled courtesy or assent forms, `$COURTESY` or `$ASSENT_W`, or an assent emoji;
                # round 17 lane B set 2: only when every word of it is such a form, read whole, so a fragment beside a
                # ruled word, `ok so`, `ok and`, `yes and`, makes it no courtesy or assent alone: `_courtesy_whole`)
                # (round 17 lane B set 1, P2: marks alone, `...`, `!!`, are an input that is no courtesy or assent)
                # (VERDICT-17 rule 1, P1, P2; R17L-01, RDC17-01: only a typed courtesy or assent alone passes, read by its
                # form on the row's text as typed: the ruled forms whole (`_courtesy_whole`), with at most one closing
                # `.` or `!` (`_alone_marks`). A blank part is an input that is none of them, so it qualifies the window,
                # and so does emphasis or code markup beside the words (`**ok**`); the approvals' bare-assent form with
                # its own words (`go`, `y`, `ok then`, `yes please`) is no ruled courtesy or assent alone either)
                my $c = $t // '';
                $c =~ tr/\x{2019}/'/;
                if ($bare || !(_courtesy_whole($c) && !_asks($c) && _alone_marks($c))) {
                    for my $i (@win) {
                        my $ex = !$bare && $alone eq _open_strip($q[$i]{f}) && !_bare($q[$i]{f});
                        $qualify->($i) unless $ex;
                    }
                    @win = ();
                }
            }
            push @win, @wsave;
            my $st;
            # verdict 7 rule 4: the question of the turn the words answer, read whole (once per input)
            # (verdict 8 rule 3: a turn the reader had to cut reads as standing)
            # (VERDICT-15 rule 1: in an interval that holds another session's reply, `$afor`, the turn reads as standing)
            my $standing = sub { $st //= !$acut && !$afor && _q_once($actx, $t, 0) ? 0 : 1 };
            # (round 8 self-attack set 3, rules 4 and 5: words an approval may be filed as are read with the
            # whole input: another part, or a sentence that is no listed one-time form, makes them no approval)
            my $wh;
            my $whole = sub { $wh //= !$other && _once_whole($t) ? 1 : 0 };
            # verdict 9 rule 2: the whole order the input answers (the turn's text read whole), once per input
            my $tq;
            my $tqo = sub { return undef unless $need_q; $tq //= [ answer_order($actx, $acut, undef, $pin) ]; return $tq->[0] };
            # (VERDICT-21 rule 3: whether a question may stand before this typing, once per input: a cut turn, another
            # session's reply or input since his previous input, this session's dialog or plan, or an ask the question reader reads)
            my $tqa;
            # (VERDICT-22 rule 5, P1, P3; R22RV-03: default deny on the time: `said` moves only past a turn that holds no reply
            # text but a courtesy or assent alone, `_turn_quiet`, read by form; any other reply text keeps it too, `p`, so no
            # question-mark list decides it. The older readings name the note's form, `q`, `after a question`. Round 24: a
            # turn holding a row that is no reply text, `$toth`, is no courtesy turn either, `p`)
            my $tqf = sub { $tqa //= ($acut || $afor || $tdlg || _turn_asks($actx)) ? q{q} : ($toth || !_turn_quiet($actx)) ? q{p} : 0 };
            for my $i (0 .. $#q) {
                next if $q[$i]{f} eq '';
                # (self-attack set 2: words that stand twice in the message pin the unit that holds both)
                my $one = _occ($info, $q[$i]) <= 1;
                # VERDICT-24 rule 2 (P1; R24RV-02): words found in a row the session test reads as another session's (a live
                # row of a relay or a teammate after this session's first own row, or a copied row with other sessions' rows
                # around it) are that session's line, never the owner's typing, pasted or not: `other`, read as the pages read
                # a `[from …]` row the check does not find (not checked, no `said`, no owner protection, and it replaces
                # nothing). Found by the same unit reading as the owner's rows; decided by the row's sessionId form and
                # position, never by its words
                # (round 25 lane A, rule 2 set 3: an answer of that session is matched to its question as every answer is,
                # `$ok`, so a row binds to the typing whose own turn holds its question, VERDICT-12 rule 1, never to an
                # earlier identical typing of the owner's that answers another question)
                if ($lfrow) {
                    my $ok = $q[$i]{qt} && !$afor ? _asked($q[$i]{qt}, $actx, 0, $q[$i]{qn}) : 0;
                    $set->($i, 'other', $j, $ok) if (($exact->($u, $info, $i) || $exact->($pu, $info, $i)) && $one) || _unit_of($info, $q[$i]);
                    next;
                }
                my $sti = $q[$i]{ap} ? sub { $standing->() || !$whole->() ? 1 : 0 } : $standing;
                if ($exact->($u, $info, $i) && !$mk && $one) {
                    my $ok = $q[$i]{qt} && !$afor ? _asked($q[$i]{qt}, $actx, 0, $q[$i]{qn}) : 0;
                    # rule 5: a successor's message with another part is no plain order alone
                    push @win, $i if $set->($i, 'owner', $j, $ok, $other ? 'qualified' : _ctx($info, $q[$i]{f}), { ut => $t, standing => $sti->(), uo => $off, qo => $tqo->(), ex => $exu->($info, $i), tq => $tqf->() });
                } elsif (($exact->($u, $info, $i) || $exact->($pu, $info, $i)) && $one) {
                    # verdict 7 rule 1: a pasted, quoted or taken-back line (verdict 8 rule 2: or a marked row's):
                    # the owner-row protection, marked, never a plain order; his next input may qualify it too
                    my $ok = $q[$i]{qt} && !$afor ? _asked($q[$i]{qt}, $actx, 0, $q[$i]{qn}) : 0;
                    push @win, $i if $set->($i, 'pasted', $j, $ok, 'qualified', { ut => $t, standing => $sti->(), uo => $off, qo => $tqo->(), ex => $exu->($info, $i), tq => $tqf->() });
                } elsif (my $x = _unit_of($info, $q[$i])) {
                    # verdict 8 rule 1 (P1, P4): words inside a unit pin that whole unit, never the cut: the owner-row
                    # protection (a pasted unit's or a marked row's with the mark), never a plain order
                    my $ok = $q[$i]{qt} && !$afor ? _asked($q[$i]{qt}, $actx, 0, $q[$i]{qn}) : 0;
                    push @win, $i if $set->($i, $x->{tier} eq 'own' && !$mk ? 'owner' : 'pasted', $j, $ok, 'qualified',
                                            { ut => $t, standing => $sti->(), uo => $off, qo => $tqo->(), cut => _cut($x), ex => $exn->($x, $i), tq => $tqf->() });
                }
            }
            # (VERDICT-12 rule 1, P2, P3, P5: any input with text, an assent, a courtesy or an emoji alone too, ends the
            # turn, so a later answer is checked against the next turn alone, and a row binds to the typing whose own turn
            # holds its question; only an input with no text, an image only, blank parts, a command with no arguments,
            # keeps the earlier turn, as the count reads it)
            # (round 16 lane A set 3, P1, P5: another session's input row, typed or queued, removes only itself as its
            # reply does: it ends no turn of this session and marks the interval, `$afor`, as the count reads it)
            if ($lfrow) { $afor = 1 }
            elsif (adds_words($tin)) {
                @abuf = ();
                $acut = 0;
                $afor = 0;
                $tdlg = 0;
                $toth = 0;
                $wact = 0;
                $pin = $tin;
            }
            next;
        }
        # (round 24, the root's ruling on lane A's round-23 open call, P1: a compaction summary row holds the summary
        # writer's words, the very text being checked, so words found there prove no relay; such a row is no source here,
        # and a filed line found nowhere else reads `not found in the transcript`, a CJK cut the check never reads whole too)
        next if ($j->{type} // '') eq 'user' && $j->{isCompactSummary};
        my $raw = defined $t ? $t : transcript::_row_text($j);
        $raw = join("\n", transcript::_text_parts($j->{attachment}{prompt})) if ($j->{type} // '') eq 'attachment' && ref $j->{attachment} eq 'HASH';
        my $ft = fold(_demark(transcript::_chars($raw // '')));
        next if $ft eq '';
        for my $i (0 .. $#q) { $set->($i, 'relayed', $j) if $q[$i]{f} ne '' && $ft =~ $q[$i]{re} }
    }
    close $fh;
    for my $r (@res) {
        # verdict 7 rule 1: the pasted tier is the owner's (or the dialog's) words, marked
        # (verdict 8 rule 1: a cut pins its whole unit, `us`, shown as the words of record)
        if (($r->{prov} // '') eq 'pasted') {
            $r->{prov} = ($r->{psrc} // '') eq 'dialog' ? 'dialog' : 'owner';
            $r->{pm} = 1;
            $r->{ctx} = 'qualified';
        }
        if (($r->{prov} // '') =~ /\A(?:owner|dialog)\z/) {
            # verdict 7 rule 2: the latest typing of the words in any form
            my $le = util::parse_iso($r->{last} // '') // 0;
            $r->{last} = $r->{olast} if defined $r->{oe} && $r->{oe} > $le;
            # (verdict 9 rule 3: the keep time, when a typing that holds the words inside a longer unit is later)
            my $le2 = util::parse_iso($r->{last} // '') // 0;
            ($r->{kl}, $r->{klf}) = ($r->{klast}, $r->{kef}) if defined $r->{ke} && $r->{ke} > $le2;
            # (VERDICT-21 rule 3: the order time, the latest typing that moved `said` before that rule, when later than `said`)
            my ($lo, $lof) = (grep { defined } map { util::parse_iso($_ // q{}) } $r->{lol}) ? ($r->{lol}, $r->{lolf}) : ();
            ($lo, $lof) = ($r->{lolast}, $r->{loef}) if defined $r->{loe} && (!defined $lo || $r->{loe} > (util::parse_iso($lo) // 0));
            # (R22A-02, P5: with that typing's form, `q` or `r`, which the line shows beside `said`)
            ($r->{lo}, $r->{lof}) = ($lo, $lof) if defined $lo && (util::parse_iso($lo) // 0) > (util::parse_iso($r->{last} // q{}) // 0);
            $r->{aq} = 'standing' if $r->{st};
        } else {
            delete @$r{qw(us ue uo)};
        }
        delete @$r{qw(rk oe olast loe lolast loef lol lolf ke klast kef st psrc)};
    }
    return \@res;
}

# check(sid, bucket, transcript path, write => 1) -> (index, {checked, owner, dialog, fragment,
# relayed, not_found}, pins): checks the quotes no pin holds yet, writes their pins (with write) and
# returns the index rebuilt with them (with write, every index it builds is cached). Rows of a
# transcript that is gone stay unchecked.
# VERDICT-19 rule 2 (P2, P5; R19DC-01): with `of => 1` it is another session's window check (the session before a /clear
# the lineage links, rulingspages::linked), run on that session's own transcript from that session's stored pins, as its
# own check would run: nothing is written (write is ignored), and the pins it read are returned.
sub check {
    my ($sid, $bucket, $tpath, %a) = @_;
    delete $a{write} if $a{of};
    my $pins = $a{of} ? pins_of($sid) : pins();
    # with write, a new build is cached here too: a check that pins nothing new returns this index, and its caller
    # (PostCompact) needs no second fold of the same documents to cache it
    my ($ix) = index_for($sid, $bucket, pins => $pins, write => $a{write});
    my @todo = @{ $ix->{unpinned} || [] };
    my %n = (checked => 0);
    # verdict 7 rule 2 (P2, P5): a stored pin is rechecked against the owner rows written after it, so
    # its latest typing follows every later typing of its words: the pins of this session's rows (their
    # checked filing and the filing whose question was matched) are read again whenever the transcript
    # grew since the last check (its size is kept, no text)
    my $tsize = defined $tpath && -f $tpath ? -s _ : undef;
    my $grew = defined $tsize && (_pins_tsize($a{of} ? $sid : undef) // -1) != $tsize;
    my $nnew = @todo;
    # VERDICT-18 rule 1 (P2; R18L-03): a row this session imports from its parent leaves force only on a window read in
    # this session's own transcript. The index holds the parent's pins (index_for: _import_pins) beside this session's
    # own; every check reads each imported pin's window again against the copied rows and this session's own rows, as it
    # reads its own pins once the transcript grew, and keeps the result as this session's own pin (which wins over the
    # import from then on). So an owner input the fork's transcript holds after the parent's last check (the parent's
    # rejection, command or interrupt before the fork, the fork's own prompt) keeps the ruling a successor replaced in
    # force in the fork, as it would in the parent. Decided by where the pin came from, never by its outcome
    my $all = ref $ix->{_pins} eq 'HASH' ? $ix->{_pins} : $pins;
    my %imp = map { ($_ => 1) } grep { !$pins->{$_} } keys %$all;
    if ($grew || %imp) {
        my %seen = map { ("$_->{id}\t$_->{q}" => 1) } @todo;
        for my $r (grep { !defined $_->{ns} } @{ $ix->{rows} || [] }) {
            for my $ref ($r, (ref $r->{qref} eq 'HASH' ? $r->{qref} : ())) {
                next unless defined $ref->{doc} && defined $ref->{line} && defined $ref->{text};
                my $text = ledger::_text($ref->{text}, { _opts() });
                my $key = pin_key(quote_of($text) // next, question_of($text));
                next unless defined $key;
                my $k = "$r->{base}\t$key";
                next unless $all->{$k} && ($grew || $imp{$k}) && !$seen{$k}++;
                push @todo, { id => $r->{base}, q => $key, doc => $ref->{doc}, line => $ref->{line}, re => 1 };
            }
        }
    }
    return ($ix, \%n, $pins) unless @todo;
    # the quotes, read back from their documents (no text is kept in the cache)
    my %lines;
    my $docs = docs_for($sid, $bucket);
    my %by_name = map { (util::text(util::basename($_->{path})) => $_) } @$docs;
    my (@quotes, @keep);
    for my $u (@todo) {
        my $d = $by_name{ $u->{doc} } or next;
        $lines{ $u->{doc} } //= do { my $l = _load($d); [ split /\n/, ($l ? $l->{body} : '') // '' ] };
        my $line = $lines{ $u->{doc} }[ $u->{line} - 1 ] // next;
        my $text = ledger::_text($line, { _opts() });
        my ($q, $qq) = (quote_of($text), question_of($text));
        unless (defined $q && (pin_key($q, $qq) // '') eq $u->{q}) {
            # (a catch-all line's other quotes: verdict 6 rule 5 reads every quote of the line)
            ($q, $qq) = ();
            if ($u->{id} eq '~') {
                while ($text =~ /$QUOTE_RE/g) { my $x = $1 // $2; if (defined $x && (pin_key($x, undef) // '') eq $u->{q}) { $q = $x; last } }
            }
            next unless defined $q;
        }
        push @quotes, { q => $q, question => $qq };
        push @keep, $u;
    }
    my $res = check_quotes($tpath, \@quotes, $sid) or return ($ix, \%n, $pins);
    my $now = util::iso(util::now());
    my %rk = (not_found => 0, relayed => 1, other => 1.5, pasted => 2, fragment => 2, dialog => 4, owner => 5);
    for my $i (0 .. $#keep) {
        my ($u, $r) = ($keep[$i], $res->[$i]);
        my $k = "$u->{id}\t$u->{q}";
        my $new = { id => $u->{id}, q => $u->{q}, prov => $r->{prov}, at => $r->{at}, last => $r->{last}, (defined $r->{lo} ? (lo => $r->{lo}, (defined $r->{lof} ? (lof => $r->{lof}) : ())) : ()), (defined $r->{kl} ? (kl => $r->{kl}, (defined $r->{klf} ? (klf => $r->{klf}) : ())) : ()),
                    qa => $r->{qa}, ctx => $r->{ctx}, (defined $r->{qo} ? (qo => $r->{qo}) : ()),
                    ($r->{nb} ? (nb => 1) : ()), ($r->{pm} ? (pm => 1) : ()), ($r->{lf} ? (lf => 1) : ()), (defined $r->{aq} ? (aq => $r->{aq}) : ()),
                    (defined $r->{us} ? (us => $r->{us}, uo => $r->{uo}) : defined $r->{ue} ? (ue => $r->{ue}, uo => $r->{uo}) : ()), ($r->{uq} ? (uq => 1) : ()), checked => $now };
        if ($u->{re}) {
            # a recheck never lowers a pin: the transcript only grows, so the new reading holds the old
            # one; at least its latest typing, a qualifier, a mark and a standing question stay (an imported pin, read
            # here for the first time, is the one it never lowers: VERDICT-18 rule 1)
            my $p = $pins->{$k} // $all->{$k};
            if (($rk{ $r->{prov} // '' } // 0) < ($rk{ $p->{prov} // '' } // 0)) {
                $new = { %$p, checked => $now };
                # (VERDICT-18 rule 1, P2: an imported pin whose typing this session's transcript does not hold at the
                # parent's rank has no window read here, so in this session it replaces nothing: the ruling it would end
                # stays in force beside it. Decided by where the pin came from and what the transcript holds)
                $new->{ctx} = 'qualified' if !$pins->{$k} && defined $p->{ctx};
            }
            else {
                if (($p->{prov} // '') eq ($r->{prov} // '') && defined $p->{at}
                    && (util::parse_iso($p->{at}) // 9e18) < (util::parse_iso($r->{at} // '') // 9e18)) {
                    # (the unit of record goes with its typing: verdict 8 rule 1)
                    $new->{at} = $p->{at};
                    delete @$new{qw(us ue uo uq)};
                    @$new{qw(us uo)} = @$p{qw(us uo)} if defined $p->{us};
                    @$new{qw(ue uo)} = @$p{qw(ue uo)} if !defined $p->{us} && defined $p->{ue};
                    $new->{uq} = 1 if $p->{uq};
                    # (verdict 9 rule 2: so does the order it was checked against)
                    delete $new->{qo};
                    $new->{qo} = $p->{qo} if defined $p->{qo};
                }
                $new->{ctx} = 'qualified' if ($p->{ctx} // '') eq 'qualified' && ($p->{prov} // '') eq ($r->{prov} // '');
                $new->{nb} = 1 if $p->{nb} && ($p->{prov} // '') eq ($r->{prov} // '');
                # (VERDICT-14 rule 2: a row read as another session's stays one: it covers no input)
                $new->{lf} = 1 if $p->{lf} && ($p->{prov} // '') eq ($r->{prov} // '');
                $new->{aq} = 'standing' if ($p->{aq} // '') eq 'standing';
            }
            my ($pl, $nl) = map { util::parse_iso($_ // '') // 0 } $p->{last} // $p->{at}, $new->{last} // $new->{at};
            $new->{last} = $p->{last} // $p->{at} if $pl > $nl;
            # (verdict 9 rule 3: the keep time never lowers either)
            my ($pk, $nk) = map { util::parse_iso($_ // '') // 0 } $p->{kl}, $new->{kl} // $new->{last} // $new->{at};
            @$new{qw(kl klf)} = @$p{qw(kl klf)} if $pk > $nk;
            # (VERDICT-21 rule 3: nor does the order time)
            my ($po, $no) = map { util::parse_iso($_ // '') // 0 } $p->{lo}, $new->{lo} // $new->{last} // $new->{at};
            @$new{qw(lo lof)} = @$p{qw(lo lof)} if $po > $no;
            $pins->{$k} = $new;
            next;
        }
        $pins->{$k} = $new;
        $n{checked}++;
        $n{ $r->{pm} ? 'pasted' : $r->{prov} }++;
    }
    _write_pins($sid, $pins, $tsize) if $a{write};
    my ($ix2) = index_for($sid, $bucket, pins => $pins, write => $a{write});
    return ($ix2, \%n, $pins);
}

# counts(index) -> the content-free counts `rulings index` prints.
sub counts {
    my ($ix) = @_;
    my @r = @{ $ix->{rows} || [] };
    my %n;
    $n{ $_->{state} // 'active' }++ for @r;
    my %p;
    # (verdict 7 rule 1: a row with the paste mark is counted as pasted, its protection is the owner's)
    $p{ $_->{pm} ? 'pasted' : $_->{prov} // 'unchecked' }++ for grep { !defined $_->{ns} } @r;
    return (rows => scalar @r, active => $n{active} // 0, superseded => $n{superseded} // 0,
            limits => scalar(grep { $_->{limit} && ($_->{state} // '') =~ /\A(?:active|open|partly)\z/ && !$_->{approval} } @r),
            at_risk => scalar(grep { $_->{at_risk} } @r),
            foreign => scalar(grep { defined $_->{ns} } @r), reused => scalar @{ $ix->{reused} || [] },
            drift => $ix->{drift} // 0, pairs => scalar @{ $ix->{pairs} || [] }, retired => scalar @{ $ix->{retired} || [] },
            owner => $p{owner} // 0, dialog => $p{dialog} // 0, unchecked => $p{unchecked} // 0,
            relayed => $p{relayed} // 0, not_found => $p{not_found} // 0, fragment => $p{fragment} // 0, pasted => $p{pasted} // 0,
            other => $p{other} // 0,
            open_q => scalar @{ $ix->{open_q} || [] }, supersede => scalar @{ $ix->{supersede} || [] },
            unverified => scalar(grep { defined $_->{said} } @r), ambiguous => scalar @{ $ix->{ambiguous} || [] });
}

# ---------------------------------------------------------------- rulings show

# expand_ids(index, args) -> ([ids in order], [tokens that name no id]): ids (`U-77`, `D-7′`,
# `D-7'`, `Q-26`, `1a2b3c4d:U-5`), ranges by lib/idrange.pm's grammar (command-line form, at most
# 2,000 ids), each with the reused ids the index holds.
sub expand_ids {
    my ($ix, @args) = @_;
    my %have = map { ($_->{id} => 1) } @{ $ix->{rows} || [] }, @{ $ix->{open_q} || [] };
    my (@ids, @bad);
    for my $a (@args) {
        my $s = util::text($a) // '';
        my @plain;
        for my $tok (split /[\s,]+/, $s) {
            if ($tok =~ /\A([0-9a-f]{8}):([UDXQ])-0*([0-9]+)((?:\x{2032}|')*)\z/) { push @ids, "$1:$2-" . (0 + $3) . ($PRIME x length $4) }
            else { push @plain, $tok }
        }
        my ($i, $b) = idrange::expand(join(' ', @plain), kinds => 'UDXQ', max => 2000, cli => 1, have => \%have);
        push @ids, @$i;
        push @bad, @$b;
    }
    my %seen;
    return ([ grep { !$seen{$_}++ } @ids ], \@bad);
}

# id_label(id) -> the id as shown: a reused id with its prime and `(another item than U-n)` (verdict 2
# rule 7, M13).
sub id_label {
    my ($id) = @_;
    return $id unless defined $id && $id =~ /\A(?:[0-9a-f]{8}:)?([UDXQ]-[0-9]+)\x{2032}+\z/;
    return "$id (another item than $1)";
}

# row_text(row) -> the row's line as written, its leading id shown as id_label when the id was
# reused (the line itself says `U-90:` for both items).
sub row_text {
    my ($r) = @_;
    my $t = $r->{text};
    return undef unless defined $t;
    return $t unless ($r->{id} // '') =~ /\x{2032}\z/ && !defined $r->{ns};
    my $b = $r->{base} // return $t;
    $t =~ s/\A(\s*(?:[-*]\s+)?)\Q$b\E(?![0-9])/$1 . id_label($r->{id})/e;
    return $t;
}

# The minute of an ISO time in local time (`2026-10-21 09:55`), or undef.
sub _minute {
    my ($t) = @_;
    my $e = defined $t ? util::parse_iso($t) : undef;
    return undef unless $e;
    my ($m) = util::iso($e) =~ /\A([0-9]{4}-[0-9]{2}-[0-9]{2})T([0-9]{2}:[0-9]{2})/ or return undef;
    return "$1 $2";
}

# oc_notes(row) -> the notes code adds beside an owner-checked row (P1, P3, rule 8), in order: `only
# the first quoted words were checked`; `question not checked` (its `answer to` question is not the
# one the answer followed); `said <minute>` (the pinned owner time: verdict 4 rule 1, always); `typed again <minute> …`
# (a later typing that keeps the row newer without moving `said`, R22A-02).
sub oc_notes {
    my ($r) = @_;
    return () unless $r->{oc};
    my @n;
    # P1: quoted words beyond the checked quote (and its question) are the summary writer's
    (my $rest = _plain($r->{text} // '')) =~ s/$QUOTE_RE//;
    push @n, 'only the first quoted words were checked' if $rest =~ $QUOTE_RE || $rest =~ /(?:\A|\s)'[^'\n]{2,}'(?=\s|[,;.)]|\z)/;
    push @n, 'question not checked' if ($r->{qa} // '') eq 'unasked';
    my $t = $r->{last} // $r->{at};
    push @n, 'said ' . _minute($t) if defined _minute($t);
    # (R22A-02, P2, P5: VERDICT-21 rule 3 keeps `said` at a typing whose checked facts match the row's; a later typing of
    # the words whole with a question before it, or as a reason for rejecting a tool call, still makes the row the newer
    # ruling (`lo`), so the line shows that typing's time and form, checked by code: never a newer ruling read as the older)
    my $lm = _minute($r->{lo});
    # (VERDICT-22 rule 5: `p`, after a reply that held more than a courtesy or assent alone)
    my $lf = $r->{lof} // q{};
    push @n, "typed again $lm " . ($lf eq 'r' ? 'as a reason for rejecting a tool call' : $lf eq 'p' ? 'after a reply' : 'after a question')
        if defined $lm && (util::parse_iso($r->{lo}) // 0) > (util::parse_iso($t // q{}) // 0);
    # (R22A-03, the root's call, by rule 5's default deny: a later typing that holds the words inside a longer or quoted
    # message, or inside a reason for rejecting a tool call, keeps the row newer, `kl`, without moving `said`; the line
    # shows it, so the row never reads as older than a replacement it outranks. R23RV-02, the root's long-term option:
    # the note states the form only, where the words appear, never a restatement, since the longer message may negate them)
    my $km = _minute($r->{kl});
    my $ke = util::parse_iso($r->{kl} // q{}) // 0;
    push @n, 'its words appear inside a later ' . (($r->{klf} // q{}) eq 'r' ? 'reason for rejecting a tool call' : 'message') . " at $km"
        if defined $km && $ke > (util::parse_iso($t // q{}) // 0) && $ke > (util::parse_iso($r->{lo} // q{}) // 0);
    push @n, oc_word_notes($r);
    return @n;
}

# oc_word_notes(row) -> the notes of oc_notes on the owner's words themselves, whether they stand and whose they are, in
# its order; the quoted tail prints them beside the words too (round 21, VERDICT-20 rule 1: a line that shows the words
# carries what the check found of them).
sub oc_word_notes {
    my ($r) = @_;
    return () unless $r->{oc};
    my @n;
    # residue 1 (the root's ruling): the owner's next message opened with a take-back, a hedge or a
    # qualifier; the row stays in force, never unpinned silently
    # (round 18, the root's call: printed only on a row a `Superseded:` pair names as the successor, `sby`; the
    # mark itself, and every row's force, stay as they were)
    push @n, "owner's next message may take this back; unverified" if $r->{nb} && $r->{sby};
    # verdict 7 rule 1: the words are in a pasted, quoted or taken-back part of his message (a mark only:
    # the row keeps the owner-row protection)
    push @n, 'may be pasted or taken back; unverified' if $r->{pm};
    # VERDICT-22 rule 1 (P1, P5): the owner's typed unit of record holds a question mark (`uq`, read at the check from the
    # unit as typed, never from the summary's quote); the row stays a ruling in force, shown in full
    push @n, 'typed as a question' if $r->{uq};
    return @n;
}

# oc_line(row) -> an owner-checked row as code checked it (verdict 4 rule 1, P1): its id, the owner's
# quoted words and, when the check matched it, the question they answer. Nothing else of any filing.
sub oc_line { my ($r) = @_; return id_label($r->{id}) . ': ' . checked_text($r) }

# oc_model(row, sid8) -> the one `model says: …; unverified` note of an owner-checked row (verdict 4
# rule 1), or undef: everything its filings say beyond the checked facts, as the summary writer put
# it: the first filing's other words (scope, prose, brackets, struck text, prefixes, `·` notes, a
# question not checked), a later filing worded otherwise (dated), a status a summary line gives it,
# and the rows a `(part)` pair names; parts joined by ` / `, a `·` in them shown as `;`. The quoted
# words show as `"…"`. An owner claim with this session's id and the pinned time is left out: code
# checked both.
sub oc_model {
    my ($r, $sid8) = @_;
    return undef unless $r->{oc};
    my @p;
    my $first = _model_rest($r, $r->{text}, ($r->{qa} // '') eq 'asked' && !$r->{qref}, $sid8);
    # verdict 8 rule 1: the filed words, where they are only part of the unit of record, are the model's
    # (VERDICT-21 rule 2: so are the filed words of an exact unit typed in another form, while its typed text is not read
    # back here: the line then says so, P1)
    if (defined $r->{us} || (defined $r->{ue} && !defined $r->{uw})) {
        my $fq = qq{"} . (quote_of($r->{text} // '') // '') . qq{"};
        $first = !length $first ? $fq : $first =~ /\A"\x{2026}"/ ? $first =~ s/\A"\x{2026}"/$fq/r : "$fq \x{2014} $first";
    }
    push @p, $first if length $first;
    my $x = $r->{rev};
    if (ref $x eq 'HASH' && defined $x->{text}) {
        my $l = _model_rest($r, $x->{text}, 0, $sid8);
        my $d = _minute($x->{date});
        push @p, (defined $d ? "($d) " : '') . ($l eq '' ? qq{"\x{2026}"} : $l);
    }
    push @p, $r->{said} if defined $r->{said};
    push @p, 'part replaced by ' . join(', ', @{ $r->{part_by} }) if @{ $r->{part_by} || [] };
    return @p ? 'model says: ' . join(' / ', @p) . '; unverified' : undef;
}

sub _model_rest {
    my ($r, $line, $drop_q, $sid8) = @_;
    my $l = ledger::norm_line($line // '');
    $l =~ s/\A\s*(?:[-*]\s+)?[UDX]-[0-9]+\S*\s*(?::|\.|\)|\x{2014}|\x{2013}|-)?\s*//;
    # the checked question (shown with the row) goes; an unchecked one stays the summary writer's
    my @keep;
    $l =~ s/$ANSWER_RE/push @keep, $&; $drop_q ? ' ' : "\x{0}$#keep\x{0}"/ge;
    $l =~ s/"[^"]*"|\x{201c}[^\x{201d}]*\x{201d}/"\x{2026}"/;
    $l =~ s/\x{0}([0-9]+)\x{0}/$keep[$1]/g;
    # the owner claim code checked: this session's id, no stamp or the pinned owner time
    if (defined $sid8 && length $sid8) {
        my $re = _time_re();
        $l =~ s{(?:[;,]\s*|\s[-\x{2014}\x{2013}]\s*|\(\s*)?\b(?:user|owner),?\s*\Q$sid8\E\b(\s*$re)?(\s*\))?}{
            my ($st, $cl) = ($1, $2);
            my $ok = !defined $st || do { (my $z = $st) =~ s/\A\s+//; my $e = util::parse_iso(_stamp_iso($z) // '') // 0;
                                         grep { my $p = util::parse_iso($_ // '') // 0; $p && $e && abs($p - $e) < 60 } $r->{at}, $r->{last} };
            $ok ? '' : $&
        }ge;
    }
    $l =~ s/\s*\x{b7}\s*/; /g;
    $l =~ s/\s+/ /g;
    $l =~ s/\A[\s;,\x{2014}\x{2013}-]+|[\s;,\x{2014}\x{2013}-]+\z//g;
    # the usual shape (`"…" — scope …`) shows without its placeholder
    $l =~ s/\A"\x{2026}"\s+[\x{2014}\x{2013}-]\s+//;
    return $l eq qq{"\x{2026}"} ? '' : $l;
}

# _stamp_iso('2026-10-21 10:00 +0300') -> ISO 8601, or undef.
sub _stamp_iso {
    my ($s) = @_;
    my ($d, $hm, $z, $zm) = ($s // '') =~ /\A([0-9]{4}-[0-9]{2}-[0-9]{2}) ([0-9]{2}:[0-9]{2}) ([+-][0-9]{2})([0-9]{2})\z/ or return undef;
    return "${d}T$hm:00$z:$zm";
}

# show_lines(index, ids) -> ([lines], [ids the index lacks]): each row's line as written, then one
# `  · ` line of what code knows about it: `now <state>[ by <id>]` when the line says another
# state, `part replaced by <ids>`, the provenance (`owner typed`, `dialog answer`, `relayed`,
# `not found`, `fragment`, `unchecked`), `drift <n>` and `from <sid8>` for another session's row.
my %PROV_WORDS = (owner => 'owner typed', dialog => 'dialog answer', relayed => 'relayed', not_found => 'not found in the transcript',
                  fragment => 'fragment', unchecked => 'unchecked', no_quote => 'no quoted words',
                  pasted => "pasted, quoted or taken back in the owner's message", other => "another session's line");
sub show_lines {
    my ($ix, $ids) = @_;
    my %o = _opts();
    my %by = map { ($_->{id} => $_) } @{ $ix->{rows} || [] };
    my %q = map { ($_->{id} => $_) } @{ $ix->{open_q} || [] };
    my (@out, @missing);
    my %amb;
    $amb{ $_->{id} }++ for @{ $ix->{ambiguous} || [] };
    my $sid8 = substr($ix->{sid} // '', 0, 8);
    for my $id (@$ids) {
        if (my $r = $by{$id}) {
            # verdict 4 rule 1: an owner-checked row prints its checked facts only
            push @out, $r->{oc} ? '- ' . oc_line($r) : row_text($r) // id_label($id) . ': (status only)';
            my @m;
            my ($ts, $tb) = _text_state(ledger::_text($r->{text} // '', \%o));
            my $st = $r->{state} // 'active';
            my $pre = defined $r->{ns} ? "$r->{ns}:" : '';
            $tb = "$pre$tb" if defined $tb;
            ($ts, $tb) = ('active', undef) if $r->{oc};
            push @m, "now $st" . (defined $r->{by} ? " by $r->{by}" : '') if $st ne $ts || ($r->{by} // '') ne ($tb // '');
            push @m, oc_notes($r);
            push @m, "$amb{ $r->{base} } ambiguous " . ($amb{ $r->{base} } == 1 ? 'line names' : 'lines name') . " this id while it names two items (neither changed)"
                if !defined $r->{ns} && $amb{ $r->{base} };
            push @m, 'part replaced by ' . join(', ', @{ $r->{part_by} }) if @{ $r->{part_by} || [] } && !$r->{oc};
            push @m, $PROV_WORDS{ $r->{prov} } if defined $r->{prov} && $PROV_WORDS{ $r->{prov} }
                && ($r->{prov} ne 'no_quote' || ($r->{base} // '') =~ /\AU-/);
            push @m, "drift $r->{drift}" if $r->{drift};
            push @m, "from $r->{ns}" if defined $r->{ns};
            push @m, oc_model($r, $sid8) // () if $r->{oc};
            push @m, "model says: $r->{msaid}; unverified" if !$r->{oc} && defined $r->{msaid};
            push @out, "  \x{b7} " . join(" \x{b7} ", @m) if @m;
        } elsif (my $qr = $q{$id}) {
            push @out, $qr->{text};
        } else {
            push @missing, $id;
        }
    }
    utf8::upgrade($_) for @out;
    return (\@out, \@missing);
}

# VERDICT-19 rule 2 (P2, P5; R19DC-01): `show`'s window check. Its share (RULINGS_SHOW_CHECK_MS; test seam, STORE_TEST_MODE
# only: STORE_TEST_RULINGS_SHOW_MS), the transcript it reads (the one the session's last finished check read, else the
# session's own as gsd::transcript_path finds it from the working folder) and the line that heads the rows when no check
# read every input (by form: the check is older than an input row, or none could run).
our $SHOW_CHECK_MS = 3000;
sub show_check_ms {
    my $t = util::test_mode() ? ($ENV{STORE_TEST_RULINGS_SHOW_MS} // '') : '';
    return $t =~ /\A[0-9]{1,5}\z/ ? 0 + $t : $SHOW_CHECK_MS;
}
sub show_transcript {
    my ($sid, $cwd) = @_;
    my $c = checked($sid);
    my $t = $c ? util::fsb($c->{tp}) : undef;
    return $t if defined $t && $t ne '' && -f $t;
    return eval { require "gsd.pm"; gsd::transcript_path($sid, undef, $cwd // eval { require Cwd; Cwd::getcwd() }) };
}
sub show_caveat {
    my ($s8) = @_;
    return "The plugin's last check of the owner's inputs in session $s8 is older than its transcript's last row that can be an"
         . ' input, and no check of them could run now: a row named below as retired, replaced or not in force may be back in'
         . ' force through an input he gave since that check.';
}
# (round 20 lane B, S4-01, P5: a session with a finished check whose transcript the plugin cannot find now: the line says
# that, in true words; a session with no check and no transcript gets none, since no row of the owner's there left force)
sub show_caveat_notp {
    my ($s8) = @_;
    return "The plugin cannot find the transcript of session $s8 now, so no check of the owner's inputs since its last check"
         . ' could run: a row named below as retired, replaced or not in force may be back in force through an input he gave'
         . ' since that check.';
}

# ---------------------------------------------------------------- the command

# cli(verb, argv…) -> exit code: `rulings show|index|check` (cmd/rulings.pl; cmd/ledger.pl is its
# alias).
sub cli {
    my ($verb, @argv) = @_;
    die "usage: $CMD show|index|check|filed --sid S [--cwd DIR] [--transcript PATH] [ids | --bucket]\n"
        unless defined $verb && $verb =~ /\A(?:show|index|check|filed)\z/;
    my ($opt, $rest) = args::parse(\@argv, known => [qw(sid cwd root log-dir transcript)], bools => [qw(bucket delivered)]);
    die "usage: --bucket goes with show only\n" if $opt->{bucket} && $verb ne 'show';
    die "usage: --delivered goes with filed only\n" if $opt->{delivered} && $verb ne 'filed';
    if ($verb eq 'filed') {
        # verdict 9 rule 5 (P5): the mod's compaction words read the count here, as the classic PreCompact does
        # (sessions::rulings_unfiled: only a count newer than the transcript's newest compaction). Prints `filed` (a
        # finished check found every owner message filed), `unfiled N`, or `none`; writes nothing.
        # VERDICT-21 rule 1 (P5; R21DC-02): with --delivered (the mod's compaction words), `filed` also needs this
        # session's last render of the pages since the newest compaction delivered (rulingspages::delivered, the classic
        # PreCompact's reader); else `undelivered <why>` (owed, none, missed, older).
        die "usage: --sid is required (this command reads one session's count)\n" if args::no_sid($opt->{sid});
        die "usage: --sid is not a session id\n" unless args::valid_sid($opt->{sid}) && !args::reserved_sid($opt->{sid});
        die "usage: $CMD filed takes no ids\n" if @$rest;
        rc::init(sid => $opt->{sid}, writer => 'helper', flags => settings::flags_from($opt));
        my $tp = defined $opt->{transcript} ? util::fsb($opt->{transcript})
               : undef;
        my ($n, $ctp) = eval { require "sessions.pm"; sessions::rulings_unfiled($opt->{sid}, $tp) };
        my $out = !defined $n ? 'none' : $n == 0 ? 'filed' : "unfiled $n";
        if ($opt->{delivered} && defined $n && $n == 0) {
            my ($ok, $why) = eval { require "rulingspages.pm"; rulingspages::delivered(defined $tp && -f $tp ? $tp : $ctp) };
            $out = 'undelivered ' . ($why // 'error') unless $ok;
        }
        args::out($out);
        return 0;
    }
    my $sid;
    if ($verb eq 'show') {
        # init_sid's checks without its once-per-session rows: show writes nothing
        die "usage: --sid is required (this command reads one session's rulings)\n" if args::no_sid($opt->{sid});
        die "usage: --sid is not a session id\n" unless args::valid_sid($opt->{sid}) && !args::reserved_sid($opt->{sid});
        $sid = $opt->{sid};
        rc::init(sid => $sid, writer => 'helper', flags => settings::flags_from($opt));
        die "usage: $CMD show <ids> (U-7, U-1..U-16, D-7') or --bucket\n" unless @$rest || $opt->{bucket};
        die "usage: $CMD show --bucket takes no ids\n" if @$rest && $opt->{bucket};
    } else {
        die "usage: $CMD $verb takes no ids\n" if @$rest;
        die "usage: $CMD check needs --transcript PATH\n" if $verb eq 'check' && !defined $opt->{transcript};
        $sid = args::init_sid($opt);
    }
    my $bk = bucket::resolve($sid, $opt->{cwd} // do { require Cwd; Cwd::getcwd() });
    if ($verb eq 'check') {
        my ($ix, $n) = check($sid, $bk->{path}, util::fsb($opt->{transcript}), write => 1);
        args::out(jsonc::encode(jsonc::obj(index => util::abbrev(cache_path() // ''), docs => $ix->{docs},
                                           map({ ("checked_$_" => $n->{$_} // 0) } qw(checked owner dialog fragment pasted relayed not_found other)),
                                           counts($ix))));
        return 0;
    }
    # design OD-4 (b): `show --bucket` prints the rulings other sessions filed in this bucket, as filed
    # there (each session's newest handoff; never a <repo>/general bucket), the count the pages name
    if ($opt->{bucket}) {
        my $o = rulingspages::others($sid, $bk->{path});
        args::out(util::basename($bk->{path}) eq 'general' ? 'no other sessions are read for a general bucket (it mixes unrelated work)'
                  : 'no other session in this bucket filed a ruling') unless $o->{n};
        for my $x (@{ $o->{list} }) {
            args::out('From session ' . substr($x->{sid}, 0, 8) . ' (' . util::text(util::basename($x->{path})) . '; its ids are its own):');
            args::out(map { $_->{text} } @{ $x->{rows} });
        }
        return 0;
    }
    my ($ix, $how) = index_for($sid, $bk->{path}, write => ($verb eq 'index' ? 1 : 0));
    if ($verb eq 'index') {
        my $path = cache_path();
        args::out(jsonc::encode(jsonc::obj(index => (defined $path ? util::abbrev($path) : undef), cache => $how,
                                           docs => $ix->{docs}, counts($ix))));
        return 0;
    }
    # VERDICT-19 rule 2 (P2, P5; R19DC-01): the states show prints rest on a window check that read every row of the session's
    # transcript that can be an input: its last finished check when none follows it (unread_since), else the same check run
    # now on that transcript (in memory: show writes nothing); when neither holds (no transcript found, the check did not
    # finish in its share), a first line says by form that a row named not in force may be back in force (S4-01: with no
    # transcript found, only when the session has a finished check, in words that say the transcript was not found)
    my $stp = defined $opt->{transcript} ? util::fsb($opt->{transcript}) : show_transcript($sid, $opt->{cwd});
    my ($fresh, $cav) = (0, undef);
    if (defined $stp && -f $stp) {
        $fresh = !(eval { unread_since($sid, $stp) } // 1) ? 1 : 0;
        if (!$fresh) {
            my ($x) = rulingspages::deadline(show_check_ms(), sub { my ($i) = check($sid, $bk->{path}, $stp, write => 0); return $i });
            ($ix, $fresh) = ($x, 1) if ref $x eq 'HASH';
        }
        $cav = show_caveat(substr($sid, 0, 8)) unless $fresh;
    } elsif (checked($sid)) {
        $cav = show_caveat_notp(substr($sid, 0, 8));
    }
    # verdict 8 rule 1: the whole units of record are read back for the rows that need them (VERDICT-21 rule 2, P1: from
    # the transcript show reads for its states, --transcript's or the one it finds, so show prints a row's words of record
    # whenever the pages could; only a transcript it cannot find leaves a row not read back)
    words_of_record($ix, $stp) if defined $stp && -f $stp;
    my ($ids, $bad) = expand_ids($ix, @$rest);
    die util::to_bytes('usage: not an id: ' . join(' ', @$bad)) . "\n" if @$bad;
    my ($lines, $missing) = show_lines($ix, $ids);
    args::out($cav) if defined $cav;
    args::out(@$lines);
    args::out('not in the rulings index: ' . join(', ', @$missing)) if @$missing;
    return 0;
}

1;
