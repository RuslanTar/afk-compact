"""tools/lib/perllex.py: a small Perl lexer for the R0a inventories (tools/inventory-gen, T05).

It does not parse Perl. It walks one source file and marks what each character is (code, a
comment, a string, a regex) and returns the regex literals with their parts, the `=~`/`!~`
operators, the call sites of named functions with their argument spans, and the named sub each
position sits in. That is enough to tell `$x / 2` from `/x/2/`, `$s` and `-s _` from `s///`, and
`s => 1` from `s{a}{b}`, and to read a multi-line `/x` pattern with its flags.

What it knows of Perl (enough for plugin/helper, standard library only):
  - comments (`#` outside strings and regexes), POD blocks (`=word` at a line start up to
    `=cut`), `__END__`/`__DATA__`;
  - strings: '...', "...", `...`, q qq qw qx with any delimiter, here-documents
    (<<'TAG', <<"TAG", <<TAG, <<~TAG), whose bodies start on the next line;
  - regexes: m// qr// s/// tr/// y/// with any delimiter (bracket pairs nest; s{..}{..} may
    have space or comments between its parts) and a bare /.../ where Perl expects a term;
  - variables, so `$/`, `$#a`, `$#{$r}`, `$s`, `@{...}`, `%$h` are not taken for operators;
  - `/` after a term is division, and `//` after a term is defined-or;
  - file tests (`-s $f`, `-d _`) and barewords before `=>` or inside `{...}` subscripts.
The rule for "Perl expects a term" (so `/` starts a regex): after an operator, an opening
bracket, `,`, `;`, the start of the file, a closing block brace, or one of OPERATOR_WORDS.
"""
import bisect, re

QUOTE_OPS = {"m": 1, "qr": 1, "s": 2, "tr": 2, "y": 2, "q": 0, "qq": 0, "qw": 0, "qx": 0}
REGEX_OPS = ("m", "qr", "s", "tr", "y")
# Words after which Perl expects a term (so a following `/` starts a regex, `?` is not used as a
# delimiter in this code). Any other bareword counts as a term (a constant or a sub with no
# parenthesised list), as `time / 60` is division.
OPERATOR_WORDS = frozenset("""
    and or not xor if unless elsif else while until for foreach when return split grep map join
    push unshift print printf die warn x lt gt le ge eq ne cmp defined ref scalar lc uc lcfirst
    ucfirst length sort reverse keys values each exists delete local my our state wantarray
    first any all none sum max min do eval last next redo sprintf chomp chop chr ord lock
    BEGIN END INIT CHECK package use no require
    """.split())
FILETESTS = set("rwxoRWXOezsfdlpSbcugktTBAMC")
PAIRS = {"(": ")", "[": "]", "{": "}", "<": ">"}
IDENT = re.compile(r"(?:::)?[A-Za-z_][A-Za-z0-9_]*(?:::[A-Za-z0-9_]+)*(?:::)?")
NUMBER = re.compile(r"0[xX][0-9a-fA-F_]+|0[bB][01_]+|(?:\d[\d_]*)?\.?\d[\d_]*(?:[eE][-+]?\d+)?|v\d+(?:\.\d+)+")
SPECIAL_VAR = set("&`'+!@/\\,;.0123456789<>[]^~=-:?\"|$()")
WS = " \t\r\n\f\v"
ANON = "<anon>"


class LexError(Exception):
    pass


class Literal:
    """One regex literal. op: m, qr, s, tr, y or '' (a bare /.../). pattern and replacement are
    the source text between the delimiters (replacement None for m/qr/bare). start/end are
    offsets in the file; line is the 1-based line of `start`."""
    __slots__ = ("op", "open", "close", "pattern", "replacement", "flags", "start", "end", "line", "bind")

    def __init__(self, op, open_, close, pattern, replacement, flags, start, end, line):
        self.op, self.open, self.close = op, open_, close
        self.pattern, self.replacement, self.flags = pattern, replacement, flags
        self.start, self.end, self.line = start, end, line
        self.bind = None   # the =~ / !~ operator before it, if any: (op, offset)

    def kind(self):
        if self.op in ("tr", "y"):
            return "tr"
        if self.op == "s":
            return "subst"
        if self.op == "qr":
            return "qr"
        return "match"


class Lexed:
    """The result for one file."""

    def __init__(self, text):
        self.text = text
        self.line_starts = [0] + [m.end() for m in re.finditer(r"\n", text)]
        self.regions = []      # (start, end, kind) for comment, string, regex, pod; sorted by start
        self.literals = []     # Literal
        self.binds = []        # (op, offset) for =~ and !~ in code
        self.subs = []         # (start, end, name) of named sub bodies, outermost first
        self.anon_subs = []    # (start, end) of anonymous sub bodies
        self.idents = []       # (start, end, word, after_arrow) of barewords in code
        self.parens = {}       # offset of a code `(` -> offset of its `)`
        self.filetests = []    # (offset, letter) of the file tests (-e, -f, -l ...) in code
        self.special_blocks = []   # (start, end, name) of BEGIN, END, INIT, CHECK and UNITCHECK blocks
        self.split_ops = []    # offset of each `split` whose pattern is not a // or m literal: perl
                               # compiles its own match op for it (split $re, split ' ', split qr//)
        self.end_of_code = len(text)

    def line_of(self, off):
        return bisect.bisect_right(self.line_starts, off)

    def line_text(self, no):
        a = self.line_starts[no - 1]
        b = self.line_starts[no] - 1 if no < len(self.line_starts) else len(self.text)
        return self.text[a:b]

    def where(self, off):
        """code, comment, string, regex or pod for the character at off."""
        i = bisect.bisect_right(self._starts(), off) - 1
        if i >= 0:
            a, b, k = self.regions[i]
            if a <= off < b:
                return k
        return "code" if off < self.end_of_code else "data"

    def _starts(self):
        if not hasattr(self, "_rs"):
            self._rs = [r[0] for r in self.regions]
        return self._rs

    def sub_at(self, off):
        """The innermost named sub whose body holds off, or '' (file level)."""
        name = ""
        for a, b, n in self.subs:
            if a <= off < b:
                name = n
        return name


SPECIAL_BLOCKS = ("BEGIN", "END", "INIT", "CHECK", "UNITCHECK")


def lex(text):
    """Lex one Perl source text. Raises LexError on an unterminated literal."""
    L = Lexed(text)
    n = len(text)
    i = 0
    expect_term = True          # Perl expects a term here (a `/` starts a regex)
    stack = []                  # open brackets: [char, kind, sub name or None, offset]
    pending_sub = None
    heredocs = []               # (tag, indent, offset of the `<<`)
    after_arrow = False

    def add(a, b, kind):
        if b > a:
            L.regions.append((a, b, kind))

    def code_regions(a, b):
        """Lex text[a:b] (an s///e replacement) as code and merge what it holds, shifted to a."""
        S = lex(text[a:b])
        for r0, r1, k in S.regions:
            add(a + r0, a + r1, k)
        for x in S.literals:
            L.literals.append(Literal(x.op, x.open, x.close, x.pattern, x.replacement, x.flags, a + x.start,
                                      a + x.end, L.line_of(a + x.start)))
        L.binds.extend((op, a + off) for op, off in S.binds)
        L.idents.extend((a + s0, a + s1, w, ar) for s0, s1, w, ar in S.idents)
        L.filetests.extend((a + off, letter) for off, letter in S.filetests)
        L.parens.update({a + o: a + c for o, c in S.parens.items()})
        L.anon_subs.extend((a + s0, a + s1) for s0, s1 in S.anon_subs)
        L.special_blocks.extend((a + s0, a + s1, w) for s0, s1, w in S.special_blocks)
        L.split_ops.extend(a + off for off in S.split_ops)

    def delimited(j, open_):
        """From j just after an opening delimiter, return (body, offset after the closing one)."""
        close = PAIRS.get(open_, open_)
        depth = 1
        k = j
        while k < n:
            c = text[k]
            if c == "\\":
                k += 2
                continue
            if open_ != close and c == open_:
                depth += 1
            elif c == close:
                depth -= 1
                if depth == 0:
                    return text[j:k], k + 1
            k += 1
        raise LexError("unterminated {!r} literal from line {}".format(open_, L.line_of(j)))

    def skip_space_comments(j):
        while j < n:
            if text[j] in WS:
                j += 1
            elif text[j] == "#":
                e = text.find("\n", j)
                e = n if e < 0 else e
                add(j, e, "comment")
                j = e
            else:
                break
        return j

    def heredoc_bodies(j):
        """j is just after a newline: consume the pending here-document bodies."""
        while heredocs:
            tag, indent, _ = heredocs.pop(0)
            k = j
            while True:
                if k >= n:
                    raise LexError("unterminated here-document {}".format(tag))
                e = text.find("\n", k)
                e = n if e < 0 else e
                line = text[k:e]
                if (line.strip() if indent else line) == tag:
                    add(j, e, "string")
                    j = min(e + 1, n)
                    break
                k = e + 1
        return j

    while i < n:
        c = text[i]
        # line-start forms
        if i == 0 or text[i - 1] == "\n":
            if c == "=" and i + 1 < n and text[i + 1].isalpha():
                m = re.compile(r"^=cut\b.*$", re.M).search(text, i)
                e = n if not m else min(m.end() + 1, n)
                add(i, e, "pod")
                i = e
                continue
            if text.startswith("__END__", i) or text.startswith("__DATA__", i):
                L.end_of_code = i
                break
        if c == "\n":
            i += 1
            if heredocs:
                i = heredoc_bodies(i)
            continue
        if c in WS:
            i += 1
            continue
        if c == "#":
            e = text.find("\n", i)
            e = n if e < 0 else e
            add(i, e, "comment")
            i = e
            continue
        arrow = after_arrow
        after_arrow = False
        # variables
        if text.startswith("&&", i) or text.startswith("||", i):
            i += 3 if text.startswith("=", i + 2) else 2
            expect_term = True
            continue
        if c in "$@" or (c == "%" and expect_term) or (c == "&" and expect_term and i + 1 < n and (text[i + 1] in "${_:" or text[i + 1].isalpha())):
            j = i + 1
            if c == "$" and j < n and text[j] == "#":
                # $#array, $#{expr}, $#$ref
                j += 1
                if j < n and text[j] in "{$":
                    if text[j] == "$":
                        while j < n and text[j] == "$":
                            j += 1
                        m = IDENT.match(text, j)
                        j = m.end() if m else j
                else:
                    m = IDENT.match(text, j)
                    j = m.end() if m else j
                i = j
                expect_term = False
                continue
            while j < n and text[j] == "$" and j + 1 < n and (text[j + 1] in "${_" or text[j + 1].isalpha() or text[j + 1] == ":"):
                j += 1
            if j < n and text[j] == "{":
                # ${name}, ${^NAME}, ${ expr }: the brace is a block that ends in a term
                i = j
                expect_term = True
                stack.append(["{", "deref", None, i])
                i += 1
                continue
            m = IDENT.match(text, j)
            if m:
                j = m.end()
            elif c == "$" and j < n and text[j] == "^" and j + 1 < n and text[j + 1].isalpha():
                j += 2
            elif c == "$" and j < n and text[j] in SPECIAL_VAR:
                j += 1
            elif c in "@%" and j < n and text[j] in "-+_":
                j += 1
            elif c in "@%&" and j < n and text[j] == "$":
                j += 1
                m = IDENT.match(text, j)
                j = m.end() if m else j
            i = j
            expect_term = False
            continue
        # numbers
        if c.isdigit() or (c == "." and i + 1 < n and text[i + 1].isdigit() and expect_term):
            m = NUMBER.match(text, i)
            i = m.end() if m and m.end() > i else i + 1
            expect_term = False
            continue
        # words: quote-like operators, here-docs aside, barewords
        m = IDENT.match(text, i) if (c.isalpha() or c in "_:") else None
        if m:
            word = m.group(0)
            j = m.end()
            if word in ("__END__", "__DATA__"):
                L.end_of_code = i
                break
            if word in QUOTE_OPS and not arrow:
                k = j
                while k < n and text[k] in " \t":
                    k += 1
                nxt = text[k] if k < n else ""
                # a bareword, not an operator: a hash key before `=>` or alone in `{...}`, or a
                # word followed by a list separator, `=`, the end, or (after a space) a comment
                bare = (text.startswith("=>", k) or nxt in ("", ",", ";", ")", "=", "}", "\n")
                        or (nxt == "#" and k > j))
                if not bare and not nxt.isalnum() and nxt != "_" and nxt not in WS:
                    start = i
                    parts = QUOTE_OPS[word]
                    if parts == 0:
                        body, e = delimited(k + 1, nxt)
                        add(start, e, "string")
                        i = e
                        expect_term = False
                        continue
                    pat, e = delimited(k + 1, nxt)
                    repl = None
                    rs = None
                    close = PAIRS.get(nxt, nxt)
                    if parts == 2:
                        if nxt in PAIRS:
                            e2 = skip_space_comments(e)
                            if e2 >= n:
                                raise LexError("unterminated {} at line {}".format(word, L.line_of(start)))
                            rs = e2 + 1
                            repl, e = delimited(e2 + 1, text[e2])
                        else:
                            rs = e
                            repl, e = delimited(e, nxt)
                    fm = re.compile(r"[a-zA-Z]*").match(text, e)
                    flags = fm.group(0)
                    lit = Literal(word, nxt, close, pat, repl, flags, start, fm.end(), L.line_of(start))
                    L.literals.append(lit)
                    if word == "s" and "e" in flags and repl is not None:
                        # s///e: perl compiles the replacement as code, so its literals, file
                        # tests, words and strings are lexed as code (the delimiters stay regex)
                        code_regions(rs, rs + len(repl))
                        add(start, rs, "regex")
                        add(rs + len(repl), fm.end(), "regex")
                    else:
                        add(start, fm.end(), "regex")
                    e = fm.end()
                    i = e
                    expect_term = False
                    continue
            # a bareword
            if word == "sub" and not arrow:
                k = skip_space_comments(j)
                m2 = IDENT.match(text, k)
                if m2:
                    pending_sub = m2.group(0)
                    L.idents.append((i, j, word, arrow))
                    i = m2.end()
                    expect_term = True
                    continue
                pending_sub = ""     # an anonymous sub: its block is not a named body
            L.idents.append((i, j, word, arrow))
            if word == "split" and not arrow:
                k = j
                while k < n and text[k] in " \t(":
                    k += 1
                if not (text.startswith("/", k) or re.match(r"m\s*[^\w\s]", text[k:k + 3])):
                    L.split_ops.append(i)
            i = j
            k = j
            while k < n and text[k] in " \t":
                k += 1
            if word in OPERATOR_WORDS and not arrow and not text.startswith("=>", k):
                expect_term = True
            else:
                expect_term = False
            continue
        # strings
        if c in "'\"`":
            body, e = delimited(i + 1, c)
            add(i, e, "string")
            i = e
            expect_term = False
            continue
        # here-documents
        if c == "<" and text.startswith("<<", i) and expect_term:
            m = re.compile(r"<<(~?)(?:\"([^\"\n]*)\"|'([^'\n]*)'|([A-Za-z_]\w*))").match(text, i)
            if m:
                tag = m.group(2) if m.group(2) is not None else m.group(3) if m.group(3) is not None else m.group(4)
                heredocs.append((tag, bool(m.group(1)), i))
                add(i, m.end(), "string")
                i = m.end()
                expect_term = False
                continue
        # <FH>, <$fh>
        if c == "<" and expect_term:
            m = re.compile(r"<\$?\w*>").match(text, i)
            if m:
                i = m.end()
                expect_term = False
                continue
        # a bare regex, or division / defined-or
        if c == "/":
            if expect_term:
                pat, e = delimited(i + 1, "/")
                fm = re.compile(r"[a-zA-Z]*").match(text, e)
                lit = Literal("", "/", "/", pat, None, fm.group(0), i, fm.end(), L.line_of(i))
                L.literals.append(lit)
                add(i, fm.end(), "regex")
                i = fm.end()
                expect_term = False
                continue
            i += 3 if text.startswith("//=", i) else 2 if text.startswith("//", i) or text.startswith("/=", i) else 1
            expect_term = True
            continue
        # file tests and arrows
        if c == "-":
            if text.startswith("->", i):
                i += 2
                after_arrow = True
                expect_term = False
                if i < n and text[i] in "[{(":
                    expect_term = False
                continue
            if expect_term and i + 1 < n and text[i + 1] in FILETESTS and (i + 2 >= n or not (text[i + 2].isalnum() or text[i + 2] == "_")):
                k = i + 2
                while k < n and text[k] in " \t":
                    k += 1
                if not text.startswith("=>", k):
                    L.filetests.append((i, text[i + 1]))
                    i += 2
                    expect_term = True
                    continue
        if c in "=!" and i + 1 < n and text[i + 1] == "~":
            L.binds.append((text[i:i + 2], i))
            i += 2
            expect_term = True
            continue
        # brackets
        if c in "([{":
            if c == "{":
                b = i - 1
                while b >= 0 and text[b] in WS:
                    b -= 1
                last_word = L.idents[-1] if L.idents and L.idents[-1][1] == b + 1 else None
                if pending_sub is not None:
                    # a named sub's body ends a statement; an anonymous sub is a term
                    kind, name = ("block", pending_sub) if pending_sub else ("termblock", ANON)
                    pending_sub = None
                elif last_word and last_word[2] in ("eval", "do") and not last_word[3]:
                    kind, name = "termblock", None  # eval { ... } // default
                elif last_word and last_word[2] in SPECIAL_BLOCKS and not last_word[3]:
                    kind, name = "block", ("special", last_word[2])
                elif b >= 0 and text[b] == ")":
                    kind, name = "block", None      # if (...) {, for (...) {
                elif not expect_term:
                    kind, name = "subscript", None  # $h{k}, ->{k}, $a[0]{k}
                else:
                    kind, name = "block", None      # a block or an anonymous hash
            else:
                kind, name = c, None
            stack.append([c, kind, name, i])
            i += 1
            expect_term = True
            continue
        if c in ")]}":
            if stack:
                top = stack.pop()
                if top[0] == "(" and c == ")":
                    L.parens[top[3]] = i
                if c == "}" and top[2] == ANON:
                    L.anon_subs.append((top[3], i + 1))
                elif c == "}" and isinstance(top[2], tuple):
                    L.special_blocks.append((top[3], i + 1, top[2][1]))
                elif c == "}" and top[2]:
                    L.subs.append((top[3], i + 1, top[2]))
                expect_term = c == "}" and top[1] == "block"
            else:
                expect_term = False
            i += 1
            continue
        if c == ";":
            pending_sub = None
            i += 1
            expect_term = True
            continue
        # every other operator
        i += 1
        expect_term = True
    # mark each literal's binding operator
    for op, off in L.binds:
        for lit in L.literals:
            if lit.start > off:
                between = text[off + 2:lit.start]
                if between.strip() == "":
                    lit.bind = (op, off)
                break
    L.regions.sort()
    L.subs.sort(key=lambda s: (s[0], -s[1]))
    L.anon_subs.sort()
    return L


def calls(L, names):
    """Call sites of the named functions in code: [(name, offset of the name, offset of `(` or
    None, offset after `)` or None)]. A name preceded by `->` (a method) or by `sub` is skipped."""
    out = []
    want = set(names)
    for idx, (a, b, word, arrow) in enumerate(L.idents):
        if word not in want or arrow:
            continue
        if idx > 0 and L.idents[idx - 1][2] == "sub" and L.text[L.idents[idx - 1][1]:a].strip() == "":
            continue
        k = b
        while k < len(L.text) and L.text[k] in " \t":
            k += 1
        if k < len(L.text) and L.text[k] == "(" and k in L.parens:
            out.append((word, a, k, L.parens[k] + 1))
        else:
            out.append((word, a, None, None))
    return out
