import tempfile
import unittest
from pathlib import Path

from context import Snapshot
from history import Run, RunLog, protect
from settings import Settings


class HistoryTests(unittest.TestCase):
    def test_dpapi_round_trip(self):
        data = b"synthetic history fixture"
        encrypted = protect(data)
        self.assertNotIn(data, encrypted)
        self.assertEqual(protect(encrypted, decrypt=True), data)

    def test_retention_is_opt_in_and_encrypted(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "runs.sqlite3"
            store = RunLog(path)
            default = Settings()
            store.configure(default)
            session = Run.create(default, Snapshot(selected="synthetic selection"), "Global", raw="example", audio=b"test")
            store.put(session)
            self.assertFalse(path.exists())
            self.assertFalse(session.audio)
            self.assertFalse(session.selected)
            persisted = Settings(save_history=True, retain_audio=True, retain_context=True)
            store.configure(persisted)
            entry = Run.create(persisted, Snapshot(selected="mock selection"), "Global", raw="synthetic raw", audio=b"fixture")
            store.put(entry)
            self.assertNotIn(b"synthetic raw", path.read_bytes())
            second = RunLog(path)
            second.configure(persisted)
            self.assertEqual(second.items[0], entry)
            self.assertEqual(second.items[0].recording(), b"fixture")
            second.clear()
            self.assertEqual(second.items, [])


if __name__ == "__main__":
    unittest.main()
