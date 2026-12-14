"""Tests of tools/lib/gh_expr.py: GitHub Actions expressions parsed, printed in their
canonical form and evaluated as GitHub's docs describe them."""
import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gh_expr as G  # noqa: E402

GREEN = {"success": True, "always": True, "failure": False, "cancelled": False}


def ev(text, contexts=None, status=None):
    return G.Evaluator(contexts or {}, status or GREEN).value(G.parse(text))


class Parse(unittest.TestCase):
    def test_canonical(self):
        for given, want in (("${{ !cancelled() && needs.record.result == 'success' }}",
                             "!cancelled() && needs.record.result == 'success'"),
                            ("  ${{  (always())   }} ", "always()"),
                            ("((a || b)) && !(c == 'X')", "(a || b) && !(c == 'X')"),
                            ("a || b && c", "a || b && c"),
                            ("(a || b) && c", "(a || b) && c"),
                            ("Matrix.Git_Bash == 'Present'", "matrix.git_bash == 'Present'"),
                            ("a['B-c'].d", "a.b-c.d"),
                            ("a['x y']", "a['x y']"),
                            ("'it''s'", "'it''s'"),
                            ("0x1F == 31.0", "31 == 31"),
                            ("contains(fromJSON('[1]'), 1)", "contains(fromjson('[1]'), 1)"),
                            ("matrix.*", "matrix.*"),
                            (False, "false"), (True, "true"), (0, "0")):
            self.assertEqual(G.canonical(given), want, given)

    def test_same_condition(self):
        self.assertEqual(G.canonical("${{ !cancelled() && (x == 'a') }}"), G.canonical("!cancelled()&&x=='a'"))
        self.assertNotEqual(G.canonical("a && b || c"), G.canonical("a && (b || c)"))

    def test_errors(self):
        for bad in ("", "a ==", "(a", "a b", "{ x }", "a.", "f(", "${{ a }} && b", "'open"):
            with self.assertRaises(G.ExprError, msg=bad):
                G.canonical(bad)
        with self.assertRaises(G.ExprError):
            G.parse_condition({"a": 1})

    def test_reads(self):
        self.assertEqual(G.reads(G.parse("!cancelled() && needs.record.result == 'success' && matrix['git_bash']")),
                         {"cancelled()", "needs.record.result", "matrix.git_bash"})
        self.assertIn(".*", G.reads(G.parse("contains(needs.*.result, 'failure')")))


class Evaluate(unittest.TestCase):
    def test_equality(self):
        # strings ignore case; across types both sides become numbers
        for text, want in (("'abc' == 'ABC'", True), ("1 == '1'", True), ("'' == 0", True), ("null == 0", True),
                           ("true == 1", True), ("false == ''", True), ("'x' == 0", False), ("null == ''", True),
                           ("'1.0' == 1", True), ("1 != 2", True), ("'a' != 'A'", False), ("'0x10' == 16", True)):
            self.assertIs(ev(text), want, text)

    def test_order(self):
        for text, want in (("1 < 2", True), ("'b' > 'A'", True), ("'x' < 1", False), ("2 >= 2", True), ("null <= 0", True)):
            self.assertIs(ev(text), want, text)

    def test_and_or_give_an_operand(self):
        self.assertEqual(ev("'' || 'x'"), "x")
        self.assertEqual(ev("'a' && 'b'"), "b")
        self.assertEqual(ev("0 && 'b'"), 0.0)
        self.assertIs(ev("!''"), True)
        self.assertIs(ev("!'false'"), False)    # a non-empty string is true

    def test_contexts(self):
        ctx = {"needs": {"Build-Native": {"result": "skipped"}}, "matrix": {"git_bash": "hidden"}}
        self.assertEqual(ev("needs.build-native.result", ctx), "skipped")
        self.assertIsNone(ev("needs.record.result", ctx))
        self.assertIsNone(ev("matrix.git_bash.x", ctx))
        self.assertEqual(ev("matrix['GIT_BASH']", ctx), "hidden")
        with self.assertRaises(G.Unmodelled):
            ev("inputs.helper", ctx)

    def test_functions(self):
        ctx = {"matrix": {"git_bash": "hidden"}}
        self.assertIs(ev("contains(matrix.git_bash, 'HID')", ctx), True)
        self.assertIs(ev("startsWith(matrix.git_bash, 'hi')", ctx), True)
        self.assertIs(ev("endsWith(matrix.git_bash, 'x')", ctx), False)
        self.assertEqual(ev("format('{0}-{1}{{', 'a', 1)"), "a-1{")
        for bad in ("hashFiles('x')", "fromJSON('1')", "success(1)"):
            with self.assertRaises(G.Unmodelled, msg=bad):
                ev(bad)

    def test_implicit_success(self):
        # with no status function a condition is success() && (it)
        e = G.Evaluator({"needs": {"a": {"result": "skipped"}}}, {"success": False, "always": True, "failure": False,
                                                                  "cancelled": False})
        self.assertFalse(e.holds(G.parse("needs.a.result != 'failure'")))
        self.assertTrue(e.holds(G.parse("!cancelled() && needs.a.result != 'failure'")))
        self.assertTrue(e.holds(G.parse("always()")))
        self.assertEqual(G.show(G.with_status(G.parse("x"))), "success() && x")

    def test_unread_context_refused_before_a_short_circuit(self):
        e = G.Evaluator({}, {"success": False, "always": True, "failure": False, "cancelled": False})
        for text in ("inputs.x", "false && inputs.x", "always() || env.X", "matrix.*"):
            with self.assertRaises(G.Unmodelled, msg=text):
                e.holds(G.parse(text))


if __name__ == "__main__":
    unittest.main()
