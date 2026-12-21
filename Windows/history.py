"""Local run history. Persistent content is encrypted with the current Windows user."""

import base64
import ctypes as ct
from ctypes import wintypes as wt
from contextlib import contextmanager
from dataclasses import asdict, dataclass, replace
import json
from pathlib import Path
import sqlite3
import time
import uuid

from settings import DIRECTORY


class Blob(ct.Structure):
    _fields_ = [("size", wt.DWORD), ("data", ct.POINTER(ct.c_ubyte))]


crypt32 = ct.WinDLL("crypt32", use_last_error=True)
kernel32 = ct.WinDLL("kernel32", use_last_error=True)
crypt32.CryptProtectData.argtypes = [ct.POINTER(Blob), wt.LPCWSTR, ct.POINTER(Blob), ct.c_void_p,
                                     ct.c_void_p, wt.DWORD, ct.POINTER(Blob)]
crypt32.CryptProtectData.restype = wt.BOOL
crypt32.CryptUnprotectData.argtypes = [ct.POINTER(Blob), ct.c_void_p, ct.POINTER(Blob), ct.c_void_p,
                                       ct.c_void_p, wt.DWORD, ct.POINTER(Blob)]
crypt32.CryptUnprotectData.restype = wt.BOOL
kernel32.LocalFree.argtypes = [ct.c_void_p]
kernel32.LocalFree.restype = ct.c_void_p


def protect(content, decrypt=False):
    buffer = (ct.c_ubyte * len(content)).from_buffer_copy(content)
    incoming = Blob(len(content), ct.cast(buffer, ct.POINTER(ct.c_ubyte)))
    outgoing = Blob()
    operation = crypt32.CryptUnprotectData if decrypt else crypt32.CryptProtectData
    if not operation(ct.byref(incoming), None, None, None, None, 1, ct.byref(outgoing)):
        raise OSError("Windows could not access protected history data.")
    try:
        return ct.string_at(outgoing.data, outgoing.size)
    finally:
        kernel32.LocalFree(outgoing.data)


@dataclass(frozen=True)
class Run:
    id: str
    created: float
    raw: str = ""
    text: str = ""
    status: str = ""
    selected: str = ""
    nearby: str = ""
    image: str = ""
    audio: str = ""
    preference: str = "Global"
    edit: bool = False
    speech_model: str = ""
    cleanup_model: str = ""
    vocabulary: str = ""
    prompt: str = ""
    context_prompt: str = ""

    @classmethod
    def create(cls, settings, snapshot, preference, raw="", text="", status="", audio=None):
        return cls(uuid.uuid4().hex, time.time(), raw, text, status,
                   snapshot.selected if settings.retain_context else "",
                   snapshot.nearby if settings.retain_context else "",
                   snapshot.image if settings.retain_context else "",
                   base64.b64encode(audio).decode("ascii") if audio and settings.retain_audio else "",
                   preference, settings.edit_mode and bool(snapshot.selected),
                   settings.transcription_model, settings.cleanup_model,
                   settings.vocabulary if settings.retain_context else "",
                   settings.prompt if settings.retain_context else "",
                   settings.context_prompt if settings.retain_context else "")

    def recording(self):
        return base64.b64decode(self.audio) if self.audio else None


class RunLog:
    def __init__(self, path=None):
        self.path = Path(path) if path is not None else DIRECTORY / "run-history.sqlite3"
        self.items = []
        self.persist = False
        self.maximum = 30

    def configure(self, settings):
        self.maximum = settings.history_limit
        if settings.save_history and not self.persist:
            self.persist = True
            try:
                self.load()
            except (OSError, sqlite3.Error):
                self.persist = False
                raise
        else:
            self.persist = settings.save_history
        self.trim()

    @contextmanager
    def connect(self):
        self.path.parent.mkdir(parents=True, exist_ok=True)
        connection = sqlite3.connect(self.path)
        try:
            with connection:
                connection.execute("PRAGMA secure_delete = ON")
                connection.execute("CREATE TABLE IF NOT EXISTS runs (id TEXT PRIMARY KEY, created REAL, payload BLOB)")
                yield connection
        finally:
            connection.close()

    def load(self):
        known = {item.id: item for item in self.items}
        with self.connect() as connection:
            rows = connection.execute("SELECT payload FROM runs ORDER BY created DESC LIMIT ?", (self.maximum,))
            for (payload,) in rows:
                try:
                    item = Run(**json.loads(protect(payload, decrypt=True)))
                    known.setdefault(item.id, item)
                except (TypeError, OSError, ValueError):
                    continue
        self.items = sorted(known.values(), key=lambda item: item.created, reverse=True)

    def put(self, item):
        self.items = [previous for previous in self.items if previous.id != item.id]
        self.items.append(item)
        self.items.sort(key=lambda run: run.created, reverse=True)
        if self.persist:
            payload = protect(json.dumps(asdict(item), ensure_ascii=False).encode("utf-8"))
            with self.connect() as connection:
                connection.execute("INSERT OR REPLACE INTO runs VALUES (?, ?, ?)", (item.id, item.created, payload))
        self.trim()

    def trim(self):
        self.items = self.items[:self.maximum]
        audio_budget = 96 * 1024 * 1024
        image_budget = 24 * 1024 * 1024
        changed = []
        for index, item in enumerate(self.items):
            audio_budget -= len(item.audio)
            image_budget -= len(item.image)
            if (audio_budget < 0 and item.audio) or (image_budget < 0 and item.image):
                item = replace(item, audio="" if audio_budget < 0 else item.audio,
                               image="" if image_budget < 0 else item.image)
                self.items[index] = item
                changed.append(item)
        if self.persist:
            with self.connect() as connection:
                connection.execute("DELETE FROM runs WHERE id IN (SELECT id FROM runs ORDER BY created DESC LIMIT -1 OFFSET ?)",
                                   (self.maximum,))
                for item in changed:
                    payload = protect(json.dumps(asdict(item), ensure_ascii=False).encode("utf-8"))
                    connection.execute("UPDATE runs SET payload = ? WHERE id = ?", (payload, item.id))

    def delete(self, identifier):
        self.items = [item for item in self.items if item.id != identifier]
        if self.path.exists():
            with self.connect() as connection:
                connection.execute("DELETE FROM runs WHERE id = ?", (identifier,))

    def clear(self):
        self.items.clear()
        if self.path.exists():
            with self.connect() as connection:
                connection.execute("DELETE FROM runs")
