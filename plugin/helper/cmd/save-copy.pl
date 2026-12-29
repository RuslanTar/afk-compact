# cmd/save-copy.pl: `save-copy --sid S --nonce N|- --from FILE --writer mod|postcompact
# --scope main|sub|unknown [--form native|handoff] [--agent ID] [--tokens B,A] [--cwd DIR] [--transcript PATH]`
# line 1 `VERDICT <v> marker_line=<n|-> sentinel_from_end=<k|->`; line 2 one of
# `Saved copy: <path>` · `EXISTS: <path> sha-match` · `EXISTS: <path> sha-differs` ·
# `EXISTS: <path> sha-differs-trailer` (the text is the copy plus lines after the copy's own
# end: the copy is complete) · `REFUSED: <reason>` (exit 3).
# --from -: the text the PostCompact hook left for this nonce's after-step (a native summary the mod
# did not find among the messages); `REFUSED: no-stash` when it left none.
# A third line, `Summary text: not saved; transcript <path or ->`, when that file is a pointer: the text is not
# provably in the plugin's form (copies::ours) and stays in Claude Code's transcript only.
# --form: the summary's form as the caller asked for it (else the nonce's dispatch record says it): `native`
# judges the text as Claude Code's own. --from may be a stub in place of a text (copies::stub).
use strict;
use warnings;
use utf8;

package cmd_save_copy;

sub run {
    my ($opt) = args::parse(\@_, known => [qw(sid nonce from writer scope form agent tokens cwd transcript root log-dir)]);
    my $sid = args::init_sid($opt);
    args::need($opt, qw(nonce from writer scope));
    my $nonce = $opt->{nonce} eq '-' ? undef : $opt->{nonce};
    die "usage: --nonce is 8 lowercase hex or -\n" if defined $nonce && !nonce::valid($nonce);
    die "usage: --writer mod|postcompact\n" unless $opt->{writer} =~ /^(mod|postcompact|postcompact-fallback)$/;
    # the label before 0.1.3 names the same path: written under its new name
    $opt->{writer} = $copies::POSTCOMPACT if copies::postcompact_writer($opt->{writer});
    die "usage: --scope main|sub|unknown\n" unless $opt->{scope} =~ /^(main|sub|unknown)$/;
    die "usage: --form native|handoff\n" if defined $opt->{form} && $opt->{form} !~ /^(native|handoff)$/;
    my $tokens;
    if (defined $opt->{tokens}) {
        die "usage: --tokens B,A\n" unless $opt->{tokens} =~ /^(\d*),(\d*)$/;
        $tokens = [length $1 ? 0 + $1 : undef, length $2 ? 0 + $2 : undef];
    }
    if ($opt->{from} eq '-') {
        my $sd = rc::sid_dir();
        my $f = defined $sd && defined $nonce ? "$sd/pending/" . substr($nonce, 0, 6) . '.post' : undef;
        my $m = defined $f ? eval { jsonc::decode(util::read_file("$f.json") // '') } : undef;
        my $have = ref $m eq 'HASH' && $m->{native} && ($m->{nonce} // '') eq $nonce && -f "$f.md";
        if (!$have) { args::out('REFUSED: no-stash'); return 3 }
        $opt->{from} = "$f.md";
    }
    my $text = util::read_file($opt->{from});
    die "usage: --from cannot be read\n" unless defined $text;
    my $w = rc::watch();
    my $rec = defined $nonce && defined $w ? dispatch::read($w, $sid, $nonce) : undef;
    my $agent = $opt->{agent} // ($rec ? $rec->{agent_id} : undef);
    my $cwd = $opt->{cwd} // do { require Cwd; Cwd::getcwd() };
    my $native = defined $opt->{form} ? $opt->{form} eq 'native' : dispatch::is_native($rec);
    my $s = copies::stub_scan($text) // ($native ? detect::scan_native($text) : detect::scan($text));
    my %vc = (dispatch_nonce => $nonce);
    $vc{marker_has_record} = (defined $s->{nonce} && defined $w && -e dispatch::path($w, $sid, $s->{nonce})) ? 1 : 0 if defined $s->{nonce};
    my $r = copies::save(sid => $sid, text => $text, scan => $s, nonce => $nonce, writer => $opt->{writer}, scope => $opt->{scope},
                         agent => $agent, tokens => $tokens, cwd => $cwd, transcript => $opt->{transcript},
                         dispatch => $rec, channel => ($rec ? $rec->{channel} : 'none'),
                         seat_state => ($rec ? (postcompact::seat_state($rec, $opt->{transcript}))[0] : 'none'),
                         verdict_ctx => \%vc);
    # the mod's own stash (pending/<nonce>.mod.md) goes once the copy holds it (F2-7)
    copies::drop_stash($opt->{from}, $r->{result}, $r);
    # EXISTS sha-differs with --from inside this session's pending/: the stash is settled once:
    # dropped when redundant, else kept redacted
    copies::settle_mismatch(path => $opt->{from}, save => $r, scan => $s);
    args::out($r->{line1}, $r->{line2}, (defined $r->{transcript} ? 'Summary text: not saved; transcript ' . util::abbrev($r->{transcript}) : ()));
    return $r->{exit};
}

exit(args::main(\&run, @ARGV));
