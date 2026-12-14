"""tools/lib/gh_expr.py: parse and evaluate GitHub Actions expressions, the language of a workflow's
`if:` and of ${{ }} (helper port Windows CI; tools/windows-ci reads job and step conditions with it).
Python 3.9+, standard library only.

Grammar (GitHub's "Expressions" docs; not checked against the runner's source): literals null,
true, false, numbers (decimal with an optional fraction and exponent, 0x hex) and 'strings' (''
is a quote); context names and property access (a.b, a['b'], a.*); calls f(x, ...); and the
operators, tightest first: ( ), [ ] and ., !, < <= > >=, == !=, &&, ||.

Evaluation follows the docs: == compares strings ignoring case and, between two types, compares
the values as numbers (null 0, true 1, false 0, a string by its number, '' 0, else NaN); && and
|| give one of their operands; false, 0, NaN, '' and null are false. A condition with no status
call (success, always, failure, cancelled) is read as success() && (it), as GitHub does.

Reading a context the caller did not give, an unknown function or a filter (.*) raises
Unmodelled: tools/windows-ci treats that as "this check cannot show what it gives".
"""
import json, math, re

KEYWORDS = {"true": True, "false": False, "null": None}
STATUS = ("success", "always", "failure", "cancelled")
FUNCTIONS = ("contains", "startswith", "endswith", "format")
TOKEN = re.compile(r"""
    (?P<ws>\s+)
  | (?P<num>0x[0-9a-fA-F]+|-?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)
  | (?P<str>'(?:[^']|'')*')
  | (?P<ident>[A-Za-z_][A-Za-z0-9_-]*)
  | (?P<op>&&|\|\||==|!=|<=|>=|[<>!()\[\].,*])
""", re.X)


class ExprError(ValueError):
    """The text is no expression."""


class Unmodelled(Exception):
    """The expression reads something the caller gave no value for."""


def tokens(text):
    out, i = [], 0
    while i < len(text):
        m = TOKEN.match(text, i)
        if not m:
            raise ExprError("cannot read {!r} at {}".format(text[i:i + 12], i))
        i = m.end()
        kind = m.lastgroup
        if kind == "ws":
            continue
        out.append((kind, m.group(kind)))
    return out


class Parser:
    def __init__(self, text):
        self.toks, self.i = tokens(text), 0

    def peek(self, *vals):
        t = self.toks[self.i] if self.i < len(self.toks) else (None, None)
        return t if not vals or (t[0] == "op" and t[1] in vals) else None

    def take(self, val=None):
        if self.i >= len(self.toks):
            raise ExprError("the expression ends early" if self.toks else "an empty expression")
        t = self.toks[self.i]
        if val is not None and not (t[0] == "op" and t[1] == val):
            raise ExprError("want {!r}, got {!r}".format(val, t[1]))
        self.i += 1
        return t

    def parse(self):
        node = self.or_()
        if self.i != len(self.toks):
            raise ExprError("unexpected {!r}".format(self.toks[self.i][1]))
        return node

    def binary(self, ops, sub):
        node = sub()
        while self.peek(*ops):
            op = self.take()[1]
            node = ("bin", op, node, sub())
        return node

    def or_(self):
        return self.binary(("||",), self.and_)

    def and_(self):
        return self.binary(("&&",), self.eq)

    def eq(self):
        return self.binary(("==", "!="), self.cmp)

    def cmp(self):
        return self.binary(("<", "<=", ">", ">="), self.unary)

    def unary(self):
        if self.peek("!"):
            self.take()
            return ("not", self.unary())
        return self.postfix()

    def postfix(self):
        node = self.primary()
        while True:
            if self.peek("."):
                self.take()
                kind, val = self.take()
                if kind == "op" and val == "*":
                    node = ("filter", node)
                elif kind == "ident":
                    node = ("prop", node, val.lower())
                else:
                    raise ExprError("want a property name after '.', got {!r}".format(val))
            elif self.peek("["):
                self.take()
                if self.peek("*"):
                    self.take()
                    node = ("filter", node)
                else:
                    key = self.or_()
                    node = ("index", node, key) if key[0] != "lit" or not isinstance(key[1], str) else \
                        ("prop", node, key[1].lower())
                self.take("]")
            else:
                return node

    def primary(self):
        kind, val = self.take()
        if kind == "num":
            return ("lit", float(int(val, 16)) if val.lower().startswith("0x") else float(val))
        if kind == "str":
            return ("lit", val[1:-1].replace("''", "'"))
        if kind == "ident":
            low = val.lower()
            if self.peek("("):
                self.take()
                args = []
                if not self.peek(")"):
                    args.append(self.or_())
                    while self.peek(","):
                        self.take()
                        args.append(self.or_())
                self.take(")")
                return ("call", low, tuple(args))
            if low in KEYWORDS:
                return ("lit", KEYWORDS[low])
            return ("ctx", low)
        if kind == "op" and val == "(":
            node = self.or_()
            self.take(")")
            return node
        raise ExprError("unexpected {!r}".format(val))


EXPR_WHOLE = re.compile(r"\s*\$\{\{(.*)\}\}\s*", re.S)


def condition_text(value):
    """The expression text of an `if:` value (bool, number or string, with or without ${{ }}).
    A string with ${{ }} inside other text is a string template, which GitHub reads as a
    non-empty string, always true: ExprError says so."""
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, (int, float)):
        return repr(value)
    if not isinstance(value, str):
        raise ExprError("an `if` of type {}".format(type(value).__name__))
    m = EXPR_WHOLE.fullmatch(value)
    inner = m.group(1) if m else value
    if "${{" in inner or "}}" in inner:
        raise ExprError("${{ }} inside other text: GitHub reads that as a string, which is always true")
    return inner


def parse(text):
    return Parser(text).parse()


def parse_condition(value):
    return parse(condition_text(value))


def has_status(node):
    return any(f + "()" in reads(node) for f in STATUS)


def with_status(node):
    """GitHub's reading of a condition: success() && (node) when node calls no status function."""
    return node if has_status(node) else ("bin", "&&", ("call", "success", ()), node)


PREC = {"||": 1, "&&": 2, "==": 3, "!=": 3, "<": 4, "<=": 4, ">": 4, ">=": 4}


def show(node, prec=0):
    """The canonical text of a node: lower-case names, single-quoted strings, the fewest
    parentheses. Two conditions are the same condition when their canonical texts are equal."""
    kind = node[0]
    if kind == "lit":
        v = node[1]
        if v is None or isinstance(v, bool):
            return json.dumps(v)
        if isinstance(v, float):
            return str(int(v)) if v.is_integer() else repr(v)
        return "'" + v.replace("'", "''") + "'"
    if kind == "ctx":
        return node[1]
    if kind == "prop":
        return show(node[1], 9) + "." + node[2] if re.fullmatch(r"[a-z_][a-z0-9_-]*", node[2]) else \
            show(node[1], 9) + "[" + show(("lit", node[2])) + "]"
    if kind == "index":
        return show(node[1], 9) + "[" + show(node[2]) + "]"
    if kind == "filter":
        return show(node[1], 9) + ".*"
    if kind == "call":
        return node[1] + "(" + ", ".join(show(a) for a in node[2]) + ")"
    if kind == "not":
        return "!" + show(node[1], 8)
    if kind == "bin":
        p = PREC[node[1]]
        s = "{} {} {}".format(show(node[2], p), node[1], show(node[3], p + 1))
        return "(" + s + ")" if p < prec else s
    raise ValueError(node)


def canonical(value):
    """The canonical text of an `if:` value; ExprError when it is no expression."""
    return show(parse_condition(value))


def reads(node):
    """Every context path the node reads, as dotted lower-case text (a.b.c), every function as
    name(), and ".*" for a filter."""
    out = set()

    def walk(n):
        path = dotted(n)
        if path is not None:
            out.add(path)
            return
        if n[0] == "call":
            out.add(n[1] + "()")
        if n[0] == "filter":
            out.add(".*")
        for c in n[1:]:
            if isinstance(c, tuple) and c and isinstance(c[0], str):
                walk(c)
            elif isinstance(c, tuple):
                for a in c:
                    walk(a)
    walk(node)
    return out


def dotted(n):
    if n[0] == "ctx":
        return n[1]
    if n[0] == "prop":
        base = dotted(n[1])
        return None if base is None else base + "." + n[2]
    return None


def truthy(v):
    if v is None or v is False:
        return False
    if isinstance(v, float):
        return not (v == 0 or math.isnan(v))
    if isinstance(v, str):
        return v != ""
    return True


def number(v):
    if v is None:
        return 0.0
    if isinstance(v, bool):
        return 1.0 if v else 0.0
    if isinstance(v, float):
        return v
    if isinstance(v, str):
        s = v.strip()
        if s == "":
            return 0.0
        try:
            return float(int(s, 16)) if s.lower().startswith("0x") else float(s)
        except ValueError:
            return math.nan
    return math.nan


def equal(a, b):
    if isinstance(a, str) and isinstance(b, str):
        return a.lower() == b.lower()
    if type(a) is type(b) and not isinstance(a, (dict, list)):
        return a == b
    if isinstance(a, (dict, list)) or isinstance(b, (dict, list)):
        return a is b
    x, y = number(a), number(b)
    return not (math.isnan(x) or math.isnan(y)) and x == y


def order(a, b):
    if isinstance(a, str) and isinstance(b, str):
        x, y = a.lower(), b.lower()
    else:
        x, y = number(a), number(b)
        if math.isnan(x) or math.isnan(y):
            return None
    return (x > y) - (x < y)


def text(v):
    if v is None:
        return ""
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, float):
        return str(int(v)) if v.is_integer() else repr(v)
    if isinstance(v, str):
        return v
    raise Unmodelled("an object or array as text")


class Evaluator:
    """Evaluate nodes with the given contexts ({name: value}; dicts read case-insensitively,
    a missing property is null) and status values ({"success": bool, ...})."""

    def __init__(self, contexts, status):
        self.contexts = {k.lower(): v for k, v in contexts.items()}
        self.status = status

    def value(self, n):
        kind = n[0]
        if kind == "lit":
            return n[1]
        if kind == "ctx":
            if n[1] not in self.contexts:
                raise Unmodelled(n[1])
            return self.contexts[n[1]]
        if kind == "prop":
            base = self.value(n[1])
            if isinstance(base, dict):
                for k, v in base.items():
                    if k.lower() == n[2]:
                        return v
            return None
        if kind == "index":
            base, key = self.value(n[1]), self.value(n[2])
            if isinstance(base, list) and isinstance(key, float) and key.is_integer():
                return base[int(key)] if 0 <= key < len(base) else None
            if isinstance(base, dict) and isinstance(key, str):
                return next((v for k, v in base.items() if k.lower() == key.lower()), None)
            return None
        if kind == "filter":
            raise Unmodelled("a filter (.*)")
        if kind == "call":
            return self.call(n[1], n[2])
        if kind == "not":
            return not truthy(self.value(n[1]))
        if kind == "bin":
            op = n[1]
            if op == "&&":
                a = self.value(n[2])
                return self.value(n[3]) if truthy(a) else a
            if op == "||":
                a = self.value(n[2])
                return a if truthy(a) else self.value(n[3])
            a, b = self.value(n[2]), self.value(n[3])
            if op == "==":
                return equal(a, b)
            if op == "!=":
                return not equal(a, b)
            c = order(a, b)
            if c is None:
                return False
            return {"<": c < 0, "<=": c <= 0, ">": c > 0, ">=": c >= 0}[op]
        raise ValueError(n)

    def call(self, name, args):
        if name in STATUS:
            if args:
                raise Unmodelled("{}() with arguments".format(name))
            if name not in self.status:
                raise Unmodelled(name + "()")
            return self.status[name]
        vals = [self.value(a) for a in args]
        if name in ("contains", "startswith", "endswith") and len(vals) == 2:
            hay, needle = vals
            if name == "contains" and isinstance(hay, list):
                return any(equal(x, needle) for x in hay)
            h, s = text(hay).lower(), text(needle).lower()
            return s in h if name == "contains" else h.startswith(s) if name == "startswith" else h.endswith(s)
        if name == "format" and vals:
            fmt, rest = text(vals[0]), [text(v) for v in vals[1:]]
            return re.sub(r"\{\{|\}\}|\{(\d+)\}", lambda m: m.group(0)[0] if not m.group(1) else rest[int(m.group(1))], fmt)
        raise Unmodelled(name + "()")

    def check_reads(self, node):
        """Unmodelled for any context or function the node reads that this evaluator has no value
        for, whether or not a short-circuit would skip it."""
        for path in sorted(reads(node)):
            if path == ".*":
                raise Unmodelled("a filter (.*)")
            if path.endswith("()"):
                name = path[:-2]
                if name in STATUS and name not in self.status or name not in STATUS and name not in FUNCTIONS:
                    raise Unmodelled(path)
            elif path.split(".")[0] not in self.contexts:
                raise Unmodelled(path)

    def holds(self, node):
        """Whether the condition holds, read as GitHub reads it (with_status)."""
        node = with_status(node)
        self.check_reads(node)
        return truthy(self.value(node))

