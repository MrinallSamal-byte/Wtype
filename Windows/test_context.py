import unittest
from unittest.mock import patch

from context import Snapshot, insertion_target, reactivate_original
from windows_input import NativeField


class ContextTests(unittest.TestCase):
    @patch("context.focused_target", return_value=(1, 2))
    @patch("context.capture", return_value=Snapshot((1, 2), (1,), "changed"))
    def test_selection_change_blocks_edit(self, _capture, _focus):
        self.assertIsNone(insertion_target(Snapshot((1, 2), (1,), "original"), True, False))

    @patch("context.focused_target", return_value=(3, 4))
    @patch("context.capture", return_value=Snapshot((3, 4), (3,)))
    def test_focused_and_original_field_modes(self, _capture, _focus):
        original = Snapshot((1, 2), (1,))
        self.assertEqual(insertion_target(original, False, False), (3, 4))
        self.assertIsNone(insertion_target(original, False, True))

    @patch("context.focused_target", return_value=(1, 2))
    @patch("context.capture", return_value=Snapshot((1, 2), (1,), password=True))
    def test_protected_field_blocks_paste(self, _capture, _focus):
        self.assertIsNone(insertion_target(Snapshot(), False, False))

    @patch("context.activate_window", return_value=True)
    @patch("context.insertion_target", return_value=(1, 2))
    @patch("context.native_field")
    @patch("context.user32.GetForegroundWindow", return_value=15)
    def test_original_reactivation_checks_native_state(self, _foreground, field, _target, activate):
        original = NativeField(2, 10, (0, 1), "synthetic")
        snapshot = Snapshot((1, 2), native=original)
        field.return_value = (original, "Synthetic")
        self.assertEqual(reactivate_original(snapshot, None), ((1, 2), 15))
        activate.assert_called_once_with(1)
        activate.reset_mock()
        field.return_value = (NativeField(2, 10, (1, 2), "changed"), "Changed")
        self.assertEqual(reactivate_original(snapshot, None), (None, None))
        activate.assert_not_called()
