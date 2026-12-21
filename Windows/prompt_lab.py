"""Explicit provider tests with user-supplied sample text or a selected image."""

import base64
import io
import queue
import threading
import tkinter as tk
from tkinter import filedialog, ttk

from PIL import Image

from provider import ProviderError, cleanup, summarize_context


class PromptLab:
    def __init__(self, app):
        self.app = app
        self.responses = queue.Queue()
        self.window = tk.Toplevel(app.root)
        self.window.title("Prompt test")
        self.window.geometry("630x520")
        self.window.transient(app.root)
        frame = ttk.Frame(self.window, padding=18)
        frame.pack(fill="both", expand=True)
        ttk.Label(frame, text="Prompt test", style="Heading.TLabel").pack(anchor="w")
        ttk.Label(frame, text="Enter a sample dictation and optional context. Your sample is sent only when you run a test.",
                  wraplength=560).pack(anchor="w", pady=(5, 8))
        self.sample = tk.Text(frame, height=5, wrap="word", font=("Figtree", 11))
        self.sample.insert("1.0", "Um, this is a synthetic sample for testing.")
        self.sample.pack(fill="both", expand=True)
        ttk.Label(frame, text="Optional context").pack(anchor="w", pady=(8, 4))
        self.context = tk.Text(frame, height=3, wrap="word", font=("Figtree", 10))
        self.context.pack(fill="both", expand=True)
        actions = ttk.Frame(frame)
        actions.pack(fill="x", pady=(8, 6))
        ttk.Button(actions, text="Test cleanup prompt", command=self.test_cleanup).pack(side="left")
        ttk.Button(actions, text="Test vision prompt with image…", command=self.test_image).pack(side="left", padx=8)
        self.status = tk.StringVar(value="Ready")
        ttk.Label(frame, textvariable=self.status).pack(anchor="w")
        self.output = tk.Text(frame, height=5, wrap="word", font=("Figtree", 11))
        self.output.pack(fill="both", expand=True, pady=(3, 0))
        self.window.after(100, self.poll)

    def provider(self):
        base = self.app.options["cleanup_url"].get()
        key = self.app.keys[1].get().strip()
        if not key and base == self.app.options["transcription_url"].get():
            key = self.app.keys[0].get().strip()
        return key, base

    def run(self, operation):
        self.status.set("Waiting for provider…")
        def task():
            try:
                self.responses.put((True, operation()))
            except (ProviderError, ValueError, OSError):
                self.responses.put((False, "The prompt test failed. Check provider settings and model support."))
        threading.Thread(target=task, daemon=True).start()

    def test_cleanup(self):
        key, base = self.provider()
        sample = self.sample.get("1.0", "end-1c")
        context = self.context.get("1.0", "end-1c")
        model = self.app.options["cleanup_model"].get()
        vocabulary = self.app.vocabulary.get("1.0", "end-1c")
        prompt = self.app.prompt.get("1.0", "end-1c")
        self.run(lambda: cleanup(sample, key, base, model, vocabulary=vocabulary, context=context, custom_prompt=prompt))

    def test_image(self):
        selected = filedialog.askopenfilename(parent=self.window, filetypes=[("Images", "*.png *.jpg *.jpeg *.webp")])
        if not selected:
            return
        key, base = self.provider()
        model = self.app.options["context_model"].get()
        prompt = self.app.context_prompt.get("1.0", "end-1c")
        nearby = self.context.get("1.0", "end-1c")
        dimension = self.app.options["context_dimension"].get()
        def test():
            with Image.open(selected) as image:
                image.thumbnail((dimension, dimension))
                buffer = io.BytesIO()
                image.convert("RGB").save(buffer, "JPEG", quality=78)
            encoded = "data:image/jpeg;base64," + base64.b64encode(buffer.getvalue()).decode("ascii")
            return summarize_context(encoded, nearby, key, base, model, prompt)
        self.run(test)

    def poll(self):
        try:
            success, result = self.responses.get_nowait()
            self.output.delete("1.0", "end")
            self.output.insert("1.0", result)
            self.status.set("Test complete" if success else "Test failed")
        except queue.Empty:
            pass
        if self.window.winfo_exists():
            self.window.after(100, self.poll)
