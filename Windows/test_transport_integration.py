"""Synthetic audio and a loopback provider exercise the actual HTTP pipeline."""

from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import threading
import unittest

from context import Snapshot
from pipeline import process_audio
from provider import USER_AGENT, wav_bytes
from settings import Settings


class TestProvider(BaseHTTPRequestHandler):
    def log_message(self, *_args):
        pass

    def do_POST(self):
        if self.headers.get("User-Agent") != USER_AGENT:
            self.send_error(403)
            return
        body = self.rfile.read(int(self.headers["Content-Length"]))
        if self.path == "/v1/audio/transcriptions":
            self.server.transcription = body
            response = {"text": "Um synthetic recording"}
        elif self.path == "/v1/chat/completions":
            self.server.cleanup = json.loads(body)
            response = {"choices": [{"message": {"content": "Synthetic recording."}}]}
        else:
            self.send_error(404)
            return
        content = json.dumps(response).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(content)))
        self.end_headers()
        self.wfile.write(content)


class TransportTests(unittest.TestCase):
    def test_recording_to_cleaned_transcript(self):
        server = ThreadingHTTPServer(("127.0.0.1", 0), TestProvider)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            url = f"http://127.0.0.1:{server.server_port}/v1"
            settings = Settings(transcription_url=url, cleanup_url=url, transcription_language="en")
            audio = wav_bytes(b"\x00\x00" * 800, 16000)
            result = process_audio(audio, settings, "test", "test", Snapshot(), "Global")
            self.assertEqual(result.raw, "Um synthetic recording")
            self.assertEqual(result.text, "Synthetic recording.")
            self.assertIn(audio, server.transcription)
            self.assertIn(b'name="language"', server.transcription)
            self.assertEqual(json.loads(server.cleanup["messages"][1]["content"])["RAW_TRANSCRIPTION"], result.raw)
        finally:
            server.shutdown()
            server.server_close()
            thread.join()


if __name__ == "__main__":
    unittest.main()
