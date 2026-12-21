import unittest
from unittest.mock import Mock, patch

from clipboard import Clipboard


class ClipboardTests(unittest.TestCase):
    @patch("clipboard.sequence", return_value=99)
    @patch("pythoncom.OleSetClipboard")
    def test_does_not_restore_over_new_copy(self, restore, _sequence):
        clipboard = Clipboard.__new__(Clipboard)
        clipboard.root = Mock()
        clipboard.owner = 1
        clipboard.pending = (object(), 98)
        clipboard.timer = None
        clipboard.error_callback = None
        clipboard.restore()
        restore.assert_not_called()
        self.assertIsNone(clipboard.pending)

    @patch("clipboard.sequence", return_value=99)
    @patch("pythoncom.OleSetClipboard")
    @patch("pythoncom.OleFlushClipboard")
    def test_restores_retained_object_when_unchanged(self, flush, restore, _sequence):
        clipboard = Clipboard.__new__(Clipboard)
        clipboard.root = Mock()
        clipboard.owner = 1
        original = object()
        clipboard.pending = (original, 99)
        clipboard.timer = None
        clipboard.error_callback = None
        clipboard.restore()
        restore.assert_called_once_with(original)
        flush.assert_called_once()


if __name__ == "__main__":
    unittest.main()
