"""Unit test of tools/helper-replay's per-record time zone (review of 762cf78): $RUNNER_LSTART and
$LSTART1 are `ps -o lstart` texts in local time, and the helper reads them in the record's own TZ,
so the replay must make them in that zone, whatever zone the replay itself runs in.
Run: python3 -B -m unittest discover -s tools/lib -p 'test_*.py'
"""
import calendar, importlib.machinery, importlib.util, os, shutil, sys, threading, time, unittest
from unittest import mock

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)


def load_replay():
    path = os.path.join(HERE, "..", "helper-replay")
    loader = importlib.machinery.SourceFileLoader("helper_replay", path)
    spec = importlib.util.spec_from_loader("helper_replay", loader)
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


def epoch_of(lstart, offset_s):
    """Epoch seconds of a `ps -o lstart` text written in a zone offset_s east of UTC."""
    return calendar.timegm(time.strptime(" ".join(lstart.split()), "%a %b %d %H:%M:%S %Y")) - offset_s


@unittest.skipIf(os.name == "nt" or not shutil.which("ps"), "needs ps (not on Windows)")
class RecordZone(unittest.TestCase):
    def setUp(self):
        self.hr = load_replay()
        self.old_tz = os.environ.get("TZ")
        # the replay runs in another zone than the records' Etc/GMT-3 (+03:00)
        os.environ["TZ"] = "Etc/GMT-2"
        time.tzset()

    def tearDown(self):
        if self.old_tz is None:
            os.environ.pop("TZ", None)
        else:
            os.environ["TZ"] = self.old_tz
        time.tzset()

    def replayer(self):
        rp = object.__new__(self.hr.Replayer)
        rp.machine, rp._lstarts, rp._lstart_lock = {}, {}, threading.Lock()
        return rp

    def test_runner_start_in_the_records_zone(self):
        rp = self.replayer()
        rec = {"env": {"TZ": "Etc/GMT-3"}, "vars": {}}
        self.assertEqual(self.hr.record_tz(rec), "Etc/GMT-3")
        rec_zone = rp.lstarts(self.hr.record_tz(rec))["RUNNER_LSTART"].decode()
        own_zone = rp.lstarts(None)["RUNNER_LSTART"].decode()
        # the same instant, written an hour apart
        self.assertEqual(epoch_of(rec_zone, 3 * 3600), epoch_of(own_zone, 2 * 3600))
        self.assertNotEqual(rec_zone, own_zone)
        # what the helper is handed ($RUNNER_LSTART in its env and restored state) is the
        # record's zone's text, and so is the placeholder its outputs are encoded with
        values = rp.values_for(rec, "/nonexistent/replay-x")
        self.assertEqual(values["RUNNER_LSTART"], rec_zone.encode())
        self.assertEqual(epoch_of(values["LSTART1"].decode(), 3 * 3600),
                         epoch_of(rp.lstarts(None)["LSTART1"].decode(), 2 * 3600))

    def test_a_record_without_tz_gets_the_replays_own_zone(self):
        rp = self.replayer()
        rec = {"env": {}, "vars": {}}
        self.assertIsNone(self.hr.record_tz(rec))
        self.assertEqual(rp.values_for(rec, "/nonexistent/replay-x")["RUNNER_LSTART"], rp.lstarts(None)["RUNNER_LSTART"])


class CaseNeeds(unittest.TestCase):
    """Review of 191639c: a record whose case needs darwin or a case-insensitive temp folder
    (case.json `needs`, which run.pl skips elsewhere) does not apply on a machine without it."""

    def setUp(self):
        self.hr = load_replay()

    def test_needs_are_read_from_the_cases(self):
        self.assertEqual(self.hr.case_needs("AT-P-14"), ["darwin"])
        self.assertEqual(self.hr.case_needs("CR-F5-repo-roots-case"), ["nocase-fs"])
        self.assertEqual(self.hr.case_needs("no-such-case"), [])

    def test_unmet_needs_follow_the_machine(self):
        hr = self.hr
        rec = {"case": "AT-P-14"}
        self.assertEqual(hr.unmet_needs(rec), [] if sys.platform == "darwin" else ["darwin"])
        real = hr.sys.platform
        try:
            hr.sys = type("S", (), {"platform": "linux"})
            self.assertEqual(hr.unmet_needs(rec), ["darwin"])
        finally:
            hr.sys = sys
        self.assertEqual(real, sys.platform)
        old = hr.nocase_fs
        try:
            hr.nocase_fs = lambda: False
            self.assertEqual(hr.unmet_needs({"case": "CR-F5-repo-roots-case"}), ["nocase-fs"])
            hr.nocase_fs = lambda: True
            self.assertEqual(hr.unmet_needs({"case": "CR-F5-repo-roots-case"}), [])
        finally:
            hr.nocase_fs = old
        # RRP-07 needs this checkout's tmp/ outside every temp root (run.pl's repo-tmp-off-temp):
        # a replay from a checkout under /private/tmp would put its $TMP in a temp root, where
        # the helper's sweep reads it as temp
        self.assertEqual(hr.case_needs("RRP-07-sweep-scope-real"), ["repo-tmp-off-temp"])
        old = hr.REPO
        try:
            for repo, want in (("/private/tmp/c/afk", ["repo-tmp-off-temp"]), ("/tmp/c/afk", ["repo-tmp-off-temp"]),
                               ("/private/var/folders/x/T/afk", ["repo-tmp-off-temp"]), ("/Users/u/src/afk", []),
                               ("/Users/u/tmp/afk", []), ("/var/foldersx/afk", [])):
                hr.REPO = repo
                self.assertEqual(hr.unmet_needs({"case": "RRP-07-sweep-scope-real"}), want, repo)
        finally:
            hr.REPO = old
        # as real too: a folder outside the temp roots whose real path leads into one
        with mock.patch.object(hr.os.path, "realpath", lambda p: "/private/tmp/elsewhere/tmp"):
            self.assertFalse(hr.repo_tmp_off_temp("/Users/u/src/afk/tmp"))
        self.assertTrue(hr.repo_tmp_off_temp("/Users/u/src/afk/tmp"))
        # a fixture need was met when the record was made: it applies anywhere
        self.assertEqual(hr.unmet_needs({"case": "AT-P5-05"}), [])
        self.assertEqual(hr.unmet_needs({"case": None}), [])


if __name__ == "__main__":
    unittest.main()


class ZoneData(unittest.TestCase):
    """A record whose TZ this machine cannot load (Python on Windows without tzdata) is named in
    a NOTE; fixed zones need no zone data (review of c8bd426)."""

    def setUp(self):
        import normalize
        self.n = normalize
        self.saved = dict(normalize._ZONES)

    def tearDown(self):
        self.n._ZONES.clear()
        self.n._ZONES.update(self.saved)

    def rec(self, tz):
        return {"env": {"TZ": tz}}

    def test_fixed_zones_without_zone_data(self):
        import zoneinfo
        real = zoneinfo.ZoneInfo

        def none(key):
            raise zoneinfo.ZoneInfoNotFoundError(key)
        zoneinfo.ZoneInfo = none
        self.n._ZONES.clear()
        try:
            for tz, off in (("UTC", 0), ("Etc/UTC", 0), ("Etc/GMT-3", 10800), ("Etc/GMT+5", -18000), (":Etc/GMT-3", 10800)):
                self.assertEqual(self.n.zone_offset(tz, 1792846800), off, tz)
            self.assertIsNone(self.n.zone_offset("Europe/Berlin", 1792846800))
            note = self.n.zones_note([self.rec("Etc/GMT-3"), self.rec("Europe/Berlin"), self.rec("Europe/Berlin"),
                                      self.rec("America/New_York"), {"env": {}}])
            self.assertIn("NOTE: 3 records ran under a TZ this machine's Python cannot load "
                          "(America/New_York x1, Europe/Berlin x2)", note)
        finally:
            zoneinfo.ZoneInfo = real
            self.n._ZONES.clear()

    def test_no_note_when_known(self):
        self.assertIsNone(self.n.zones_note([self.rec("Etc/GMT-3"), self.rec("UTC"), {"env": {}}]))
        self.assertIn("Nope/Zone x1", self.n.zones_note([self.rec("Nope/Zone")]))
