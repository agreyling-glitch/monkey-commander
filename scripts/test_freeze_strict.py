"""Run with python -m unittest discover -s scripts -p test_freeze_strict.py."""
import unittest
from freeze_results import assess


class StrictPilot(unittest.TestCase):
    def setUp(self):
        self.run_data = dict(strict=True, seconds=30, phase="complete",
                             trace="Strict application restore\nApplication restore PC=1234",
                             application="Application check passed", application_restore=True)
        for phase in ("launch", "resume", "restore"):
            self.run_data[phase+"IRQ"] = "load fffe"
            self.run_data[phase+"Samples"] = [dict(seconds=30, IRQ=True)]
            self.run_data[phase+"End"] = {}
            for i in range(3):
                self.run_data[phase+str(i)] = dict(pc="1234", irq="2345", cycles=i, screen=i, ram=i)

    def test_requires_checked_restore(self):
        self.assertEqual(assess(self.run_data)[0], "Strict pass")
        self.run_data["trace"] = "Restored PC=1234"
        self.assertNotEqual(assess(self.run_data)[0], "Strict pass")
        self.run_data["application"] = "Application check blocked · IRQ"
        self.assertEqual(assess(self.run_data)[0], "Restore blocked")

    def test_cold_reload_needs_three_windows_and_refreeze(self):
        r = self.run_data
        r.update(cold='slot', cold_reload='slot')
        self.assertEqual(assess(r)[0], "Missing evidence")
        r['trace'] += "\nRefrozen after reload PC=4321"
        self.assertEqual(assess(r)[0], "Strict pass")
        r['launchSamples'][0]['seconds'] = 29
        self.assertEqual(assess(r)[0], "Incomplete")
        self.assertEqual(assess(dict(strict=True, cold_block="CIA timing"))[0], "Cold blocked")

    def test_requires_both_windows(self):
        for phase in ("resume", "restore"):
            sample = self.run_data[phase+"Samples"][0]
            sample["seconds"] = 29.99
            self.assertEqual(assess(self.run_data)[0], "Incomplete")
            sample["seconds"] = 30
            sample["IRQ"] = False
            self.assertEqual(assess(self.run_data)[0], "Activity lost")
            sample["IRQ"] = True

    def test_runtime_failure_precedes_rejection(self):
        self.run_data.update(application="Application check blocked", activity_failure="CPU JAM")
        self.assertEqual(assess(self.run_data)[0], "Activity lost")
        self.run_data["adapter_error"] = "Disconnected after halt"
        self.assertEqual(assess(self.run_data)[0], "Activity lost")
        del self.run_data["adapter_error"]
        del self.run_data["activity_failure"]
        self.run_data["resumeEnd"]["basic"] = True
        self.assertEqual(assess(self.run_data)[0], "BASIC detected")

    def test_pair_requires_identical_file_and_refreeze(self):
        from freeze_matrix import pair
        from pathlib import Path
        from tempfile import TemporaryDirectory
        from hashlib import sha256
        with TemporaryDirectory() as tmp:
            folder = Path(tmp)
            (folder / "candidate.mfreeze").write_bytes(b"test")
            live = dict(self.run_data, sha256="prg")
            cold = dict(live, cold="slot", cold_reload="slot", candidate_sha256="wrong",
                        trace=live["trace"] + "\nRefrozen after reload PC=1234")
            with self.assertRaises(ValueError):
                pair([(live, folder)], [(cold, folder)])
            cold["candidate_sha256"] = sha256(b"test").hexdigest()
            self.assertEqual(pair([(live, folder)], [(cold, folder)])["result"], "Passed")
            cold.pop("cold_reload")
            with self.assertRaises(ValueError):
                pair([(live, folder)], [(cold, folder)])

    def test_retries_preserve_runtime_failures(self):
        from freeze_matrix import summarize
        passed = assess(self.run_data)
        timeout = assess(dict(strict=True, failure='Error: "timeout: global"', phase="freeze"))
        self.assertEqual(summarize([timeout, passed]), passed)
        jam = assess(dict(strict=True, activity_failure="CPU JAM"))
        self.assertEqual(summarize([jam, passed])[0], "Mixed")
        self.assertEqual(summarize([jam, ("Restore blocked", "CIA1")])[0], "Mixed")
