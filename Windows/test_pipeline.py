import unittest
from unittest.mock import patch

from context import Snapshot
from pipeline import COOLDOWNS, process_text
from provider import ProviderError
from routing import RunningApp, macro_text, route_transcript, split_submit
from settings import Settings


class RoutingTests(unittest.TestCase):
    def test_route_to_running_application_and_preserve_terminal_words(self):
        terminal = RunningApp("WindowsTerminal", 12)
        result = route_transcript("Type in terminal, git status", [terminal])
        self.assertEqual((result.text, result.app), ("git status", terminal))
        self.assertTrue(result.terminal)
        self.assertIsNone(route_transcript("Let's discuss this in Terminal", [terminal]))

    def test_google_and_macros(self):
        self.assertTrue(route_transcript("Search green apples on Google", []).google)
        self.assertEqual(macro_text("My address!", "my address => Synthetic street"), "Synthetic street")
        self.assertEqual(split_submit("synthetic command, press enter", True), ("synthetic command", True))
        self.assertEqual(split_submit("press enter", False), ("press enter", False))


class PipelineTests(unittest.TestCase):
    @patch("pipeline.cleanup", side_effect=[ProviderError("failed"), "Clean text"])
    def test_fallback(self, cleanup):
        result = process_text("raw text", Settings(fallback_model="fallback"), "test", Snapshot(), "Global")
        self.assertEqual(result.text, "Clean text")
        self.assertEqual(cleanup.call_args.args[3], "fallback")

    @patch("pipeline.cleanup", side_effect=ProviderError("failed"))
    def test_edit_failure_does_not_return_instruction_as_replacement(self, _):
        with self.assertRaises(ProviderError):
            process_text("make shorter", Settings(edit_mode=True), "test", Snapshot(selected="Synthetic"), "Global")

    @patch("pipeline.cleanup")
    def test_macro_does_not_call_cleanup(self, cleanup):
        result = process_text("my signature", Settings(macros="my signature => Synthetic"), "test", Snapshot(), "Global")
        self.assertEqual(result.text, "Synthetic")
        cleanup.assert_not_called()

    @patch("pipeline.cleanup", side_effect=[ProviderError("limited", 429, 60), "Fallback one", "Fallback two"])
    def test_rate_limit_cooldown_uses_fallback_for_next_run(self, cleanup):
        settings = Settings(cleanup_model="synthetic-primary", fallback_model="synthetic-backup")
        try:
            self.assertEqual(process_text("test", settings, "key", Snapshot(), "Global").text, "Fallback one")
            self.assertEqual(process_text("test again", settings, "key", Snapshot(), "Global").text, "Fallback two")
            self.assertEqual([call.args[3] for call in cleanup.call_args_list],
                             ["synthetic-primary", "synthetic-backup", "synthetic-backup"])
        finally:
            COOLDOWNS.clear()


if __name__ == "__main__":
    unittest.main()
