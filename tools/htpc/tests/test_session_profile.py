"""Synthetic frame packets. No running game or Tracy installation required."""

import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import session_profile as sp


class SessionProfile(unittest.TestCase):
    def test_gameplay_and_capture_are_counted_separately(self):
        session = sp.Session()
        for n in range(1, 151):
            session.sample(n, 16667, 1, 123, 0, -2, 1, 0)
        self.assertTrue(session.sample(151, 40000, 1, 123, 0, -2, 2, 1))
        self.assertEqual(session.play.count, 92)
        self.assertEqual(session.crossings, 1)
        self.assertEqual(session.recorded.count, 1)
        self.assertEqual(session.worst[0][3], "0000007b:-2,2")
        self.assertEqual(session.play.report()["max_ms"], 40)
        self.assertEqual(session.play.report()["p95_ms"], 16.7)
        self.assertEqual(session.play.report()["gt20"], 1)
        self.assertEqual(session.gaps, 0)

    def test_load_pause_and_gap_do_not_create_fake_spikes(self):
        session = sp.Session()
        for n in range(100):
            session.sample(n + 1, 20000, 1, 1, 0, 1, 1, 0)
        for n, phase in [(101, 2), (102, 0), (104, 1), (105, 3)]:
            self.assertFalse(session.sample(n, 900000, phase, 0, 44, 0, 0, 0))
        self.assertEqual(session.gaps, 1)
        self.assertEqual(session.crossings, 0)
        self.assertEqual(session.hitches, 0)
        self.assertEqual(session.play.peak, 20000)

    def test_session_is_small_and_retention_leaves_unrelated_files(self):
        with tempfile.TemporaryDirectory() as d:
            folder = Path(d)
            manual = folder / "manual.tracy"
            manual.touch()
            session = sp.Session()
            for n in range(1, 5000):
                session.sample(n, 55000 if n % 10 == 0 else 16667, 1, 0, 42, 0, 0, 0)
            for n in range(30):
                path = folder / f"20260101T1200{n:02}Z-123.json"
                session.save(path, "rev", True)
                path.with_suffix(".tracy").with_name(path.stem + "-350.tracy").touch()
            sp.prune(folder)
            self.assertTrue(manual.exists())
            self.assertEqual(len(list(folder.glob("*.json"))), 24)
            self.assertEqual(len(list(folder.glob("20*.tracy"))), 8)
            self.assertLess(path.stat().st_size, 1500)
            self.assertEqual(len(json.loads(path.read_text())["worst_ms_s_frame_cell_traced"]), 8)

    def test_retention_keeps_latest_frames_across_digit_boundaries(self):
        with tempfile.TemporaryDirectory() as d:
            folder = Path(d)
            for n in range(998, 1008):
                (folder / f"20260101T120000Z-123-{n}.tracy").touch()
            sp.prune(folder)
            self.assertEqual(sorted(int(f.stem.split("-")[-1]) for f in folder.iterdir()), list(range(1000, 1008)))

    def test_low_memory_suppresses_capture_not_summary(self):
        session = sp.Session()
        session.stable = session.play.total = 5000000
        cap = sp.Capture(42, Path("test.json"))
        with mock.patch.object(sp.Path, "read_text", return_value="MemAvailable: 1024 kB"), mock.patch.object(sp.subprocess, "Popen") as run:
            cap.update(session, False)
            cap.update(session, True)
            run.assert_not_called()
        self.assertEqual([v["status"] for v in session.windows], ["low resources"])
