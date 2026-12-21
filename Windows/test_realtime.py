from array import array
import json
import unittest
from unittest.mock import patch

import websocket

from realtime import RealtimeSession, Resampler, websocket_url


class FakeSocket:
    def __init__(self):
        self.events = []

    def send(self, message):
        self.events.append(json.loads(message))

    def recv(self):
        if any(event["type"] == "input_audio_buffer.commit" for event in self.events):
            return json.dumps({"type": "conversation.item.input_audio_transcription.completed", "transcript": "Synthetic result"})
        raise websocket.WebSocketTimeoutException()

    def settimeout(self, _):
        pass

    def close(self, **_):
        pass


class RealtimeTests(unittest.TestCase):
    def test_url_derivation(self):
        self.assertEqual(websocket_url("https://example.com/openai/v1"),
                         "wss://example.com/openai/v1/realtime?intent=transcription")

    def test_stream_resampling_across_chunks(self):
        samples = array("h", range(960)).tobytes()
        whole = Resampler(48000).convert(samples)
        resampler = Resampler(48000)
        split = resampler.convert(samples[:600]) + resampler.convert(samples[600:])
        self.assertEqual(split, whole)
        self.assertTrue(470 <= len(whole) // 2 <= 480)

    @patch("websocket.create_connection")
    def test_stream_finalization(self, connect):
        socket = FakeSocket()
        connect.return_value = socket
        stream = RealtimeSession("https://example.com/v1", "test", "model", "en", 24000, lambda _: None)
        stream.append(b"\x00\x00" * 512)
        self.assertEqual(stream.final(), "Synthetic result")
        self.assertEqual(socket.events[0]["type"], "session.update")
        self.assertTrue(any(event["type"] == "input_audio_buffer.append" for event in socket.events))


if __name__ == "__main__":
    unittest.main()
