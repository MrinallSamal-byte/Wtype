"""Microphone capture, idle warmup, recording level, and optional audio mute."""

from array import array
import io
import math
import threading
import time
import winsound
import wave

import sounddevice as sd

from provider import wav_bytes


def device_index(label):
    if label == "Default":
        return None
    index, name = label.split(": ", 1)
    index = int(index)
    if sd.query_devices(index)["name"] != name:
        raise ValueError("The microphone selection has changed; select it again.")
    return index


class Capture:
    def __init__(self, microphone, rate, limit_bytes):
        self.microphone = microphone
        self.rate = rate
        self.chunks = []
        self.overflow = False
        self.level = 0.0
        self.started = time.monotonic()
        self.realtime = None
        self.limit_bytes = limit_bytes
        self.bytes_recorded = 0
        self.limited = False

    def stop(self):
        self.microphone.end(self)
        return wav_bytes(b"".join(self.chunks), self.rate)


class Microphone:
    def __init__(self):
        self.lock = threading.Lock()
        self.stream = None
        self.capture = None
        self.device = None
        self.warm = False
        self.rate = 0

    def configure(self, label, warm):
        device = device_index(label)
        if self.stream and (device != self.device or not warm):
            self.close()
        self.device = device
        self.warm = warm
        if warm and not self.stream:
            self.open()

    def open(self):
        native_rate = int(sd.query_devices(device=self.device, kind="input")["default_samplerate"])
        self.rate = native_rate
        try:
            sd.check_input_settings(device=self.device, samplerate=16000, channels=1, dtype="int16")
            self.rate = 16000  # Speech-sized WAVs allow much longer dictations when the device supports this rate.
        except sd.PortAudioError:
            pass
        for rate in dict.fromkeys((self.rate, native_rate)):
            try:
                stream = sd.RawInputStream(device=self.device, samplerate=rate, channels=1,
                                          dtype="int16", callback=self.receive)
                try:
                    stream.start()
                except Exception:
                    stream.close()
                    raise
                self.rate = rate
                self.stream = stream
                return
            except sd.PortAudioError:
                if rate == native_rate:
                    raise

    def start(self, label, limit_bytes=24_000_000):
        device = device_index(label)
        if self.stream and device != self.device:
            self.close()
        self.device = device
        if not self.stream:
            self.open()
        with self.lock:
            self.capture = Capture(self, self.rate, limit_bytes)
            return self.capture

    def receive(self, data, frames, timestamp, status):
        with self.lock:
            capture = self.capture
            if capture is None:
                return  # An explicitly warmed microphone never retains idle audio.
            remaining = capture.limit_bytes - capture.bytes_recorded
            pcm = bytes(data)[:remaining - remaining % 2]
            if not pcm:
                capture.limited = True
                return
            capture.chunks.append(pcm)
            capture.bytes_recorded += len(pcm)
            capture.limited = capture.bytes_recorded >= capture.limit_bytes - 1
            capture.overflow |= bool(status.input_overflow)
            samples = array("h", pcm)[::4]
            if samples:
                capture.level = min(1.0, math.sqrt(sum(sample * sample for sample in samples) / len(samples)) / 8192)
            if capture.realtime:
                capture.realtime.append(pcm)

    def attach_realtime(self, capture, session):
        with self.lock:
            if self.capture is capture:
                for chunk in capture.chunks:
                    session.append(chunk)
                capture.realtime = session

    def end(self, capture):
        self.detach(capture)
        if not self.warm:
            self.close()

    def detach(self, capture):
        with self.lock:
            if self.capture is capture:
                self.capture = None

    def close(self):
        with self.lock:
            capture, self.capture = self.capture, None
            stream, self.stream = self.stream, None
        if capture and capture.realtime:
            capture.realtime.cancel()
        if stream:
            try:
                stream.stop()
            finally:
                stream.close()


class AudioMute:
    def __init__(self):
        self.endpoint = None

    def begin(self):
        try:
            from pycaw.pycaw import AudioUtilities
            endpoint = AudioUtilities.GetSpeakers().EndpointVolume
            if not endpoint.GetMute():
                endpoint.SetMute(1, None)
                self.endpoint = endpoint
        except Exception:
            return False
        return True

    def end(self):
        if self.endpoint:
            try:
                if self.endpoint.GetMute():
                    self.endpoint.SetMute(0, None)
            except Exception:
                pass
            self.endpoint = None


class AudioPlayer:
    """Local retained-recording playback with pause, seek and progress."""

    def __init__(self, audio, error):
        with wave.open(io.BytesIO(audio), "rb") as source:
            self.rate = source.getframerate()
            self.frames = source.getnframes()
            self.width = source.getsampwidth() * source.getnchannels()
            self.channels = source.getnchannels()
            self.samples = source.readframes(self.frames)
        if self.width != self.channels * 2:
            raise ValueError("Only PCM16 recording playback is supported.")
        self.error = error
        self.position = 0
        self.lock = threading.Lock()
        self.wake = threading.Event()
        self.terminated = threading.Event()
        self.paused = False
        self.thread = threading.Thread(target=self.run, daemon=True)
        self.thread.start()

    def toggle(self):
        with self.lock:
            if self.paused and self.position >= self.frames:
                self.position = 0
        self.paused = not self.paused
        self.wake.set()

    def seek(self, fraction):
        with self.lock:
            self.position = min(self.frames, max(0, int(fraction * self.frames)))
        self.wake.set()

    def progress(self):
        with self.lock:
            return self.position / self.rate, self.frames / self.rate

    def close(self):
        self.terminated.set()
        self.wake.set()

    def run(self):
        try:
            with sd.RawOutputStream(samplerate=self.rate, channels=self.channels, dtype="int16") as stream:
                while not self.terminated.is_set():
                    if self.paused:
                        self.wake.wait(.1)
                        self.wake.clear()
                        continue
                    with self.lock:
                        start = self.position
                        end = min(self.frames, start + max(1, self.rate // 40))
                    if start >= end:
                        self.paused = True
                        self.wake.wait(.1)
                        self.wake.clear()
                        continue
                    stream.write(self.samples[start * self.width:end * self.width])
                    with self.lock:
                        if self.position == start:
                            self.position = end
        except (sd.PortAudioError, OSError):
            self.error()


def alert(volume, ending=False):
    if not volume:
        return
    def play():
        frequency = 600 if ending else 880
        rate = 16000
        count = int(rate * 0.075)
        amplitude = 3800 * volume / 100
        samples = array("h", (int(amplitude * math.sin(2 * math.pi * frequency * i / rate) *
                                  math.sin(math.pi * i / count)) for i in range(count)))
        try:
            winsound.PlaySound(wav_bytes(samples.tobytes(), rate), winsound.SND_MEMORY)
        except RuntimeError:
            pass
    threading.Thread(target=play, daemon=True).start()
