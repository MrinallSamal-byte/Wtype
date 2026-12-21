from pathlib import Path
import tempfile
import unittest

from letters import Letter, LetterStore, block_text, parse_composition, render_letter


class LetterTests(unittest.TestCase):
    def test_structured_composition(self):
        response = '{"pieces":[{"type":"title","text":"Synthetic title"}, {"type":"table","columns":["A"],"rows":[["B"]]}, {"type":"diagram","nodes":[{"id":"x","label":"Start"},{"id":"y","label":"Finish"}],"edges":[{"from":"x","to":"y"}]}]}'
        pieces = parse_composition(response)
        self.assertEqual([item["kind"] for item in pieces], ["title", "table", "diagram"])
        self.assertEqual(block_text(pieces[0]), "SYNTHETIC TITLE")
        self.assertIn("Start → Finish", block_text(pieces[2]))

    def test_letter_persistence_and_trash(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "pages.json"
            store = LetterStore(path)
            note = store.new()
            note.glyphs = [{"text": "A", "struck": True}, {"text": "B", "struck": False}]
            store.update(note)
            self.assertEqual(note.text, "B")
            store.delete(note)
            restored_store = LetterStore(path)
            self.assertIsNotNone(restored_store.notes[0].deletedAt)
            restored_store.restore(restored_store.notes[0])
            self.assertIsNone(LetterStore(path).notes[0].deletedAt)

    def test_render_page_dimensions(self):
        note = Letter(glyphs=[{"text": "A", "struck": True}, {"text": "B", "struck": False}])
        self.assertEqual(render_letter(note)[0].size, (1190, 1684))


if __name__ == "__main__":
    unittest.main()
