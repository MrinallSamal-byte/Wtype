"""Notype's Windows desktop application and dictation pipeline."""

from dataclasses import replace
import hashlib
import base64
import io
import os
import queue
import sqlite3
import sys
import threading
from datetime import datetime
import tkinter as tk
from tkinter import ttk, messagebox, filedialog
import webbrowser
from urllib.parse import quote_plus

import sounddevice as sd
from PIL import Image, ImageDraw, ImageTk
import pystray

from context import ContextTask, Snapshot, capture, insertion_target, reactivate_original
from audio import AudioMute, AudioPlayer, Microphone, alert
from branding import CREAM, GREEN, INK, app_icon, register_fonts
from clipboard import Clipboard
from history import Run, RunLog
from onboarding import Onboarding
from overlay import RecordingOverlay, monitors
from pipeline import Result, process_audio, process_text
from prompt_lab import PromptLab
from prompts import CLEANUP_PROMPT, CONTEXT_PROMPT
from provider import ProviderError, models
from realtime import RealtimeSession
from settings import Settings, load_keys, save_keys
from startup import set_startup
from shortcut_capture import ShortcutCapture
from typewriter import TypewriterDesk
from updater import check_release, current_version, install_download, trusted_download
from windows_input import (Hotkey, SingleInstance, get_shortcuts, modifiers_released,
                           activate_app, native_field, press_enter, replace_native, restore_window, running_apps, type_text)

BACKGROUND = CREAM
ACCENT = GREEN


def tray_image(state):
    original = app_icon()
    if original is not None:
        if state in ("recording", "processing"):
            color = "#c95a50" if state == "recording" else "#bf912f"
            marker = ImageDraw.Draw(original)
            marker.ellipse((43, 43, 62, 62), fill=color, outline="white", width=2)
        return original
    image = Image.new("RGBA", (64, 64), (0, 0, 0, 0))
    draw = ImageDraw.Draw(image)
    color = {"recording": "#c95a50", "processing": "#bf912f"}.get(state, ACCENT)
    draw.rounded_rectangle((1, 1, 62, 62), radius=15, fill=color)
    for index, height in enumerate((15, 27, 37, 26, 15)):
        x = 12 + index * 8
        draw.rounded_rectangle((x, 32 - height // 2, x + 4, 32 + height // 2), radius=2, fill="white")
    return image


class Notype:
    def __init__(self, root, instance=None):
        self.root = root
        self.instance = instance
        self.messages = queue.Queue()
        self.settings = Settings.load()
        self.runlog = RunLog()
        self.player = None
        self.playing_run = None
        try:
            self.runlog.configure(self.settings)
        except (OSError, sqlite3.Error):
            pass
        self.microphone = Microphone()
        self.audio_mute = AudioMute()
        try:
            keys = load_keys(self.settings)
        except Exception:
            keys = [os.environ.get("GROQ_API_KEY", ""), ""]
        self.keys = [tk.StringVar(value=key) for key in keys]
        self.options = {}
        self.options["completed_setup"] = tk.BooleanVar(value=self.settings.completed_setup)
        self.model_widgets = {}
        self.scroll_canvases = {}
        self.setup_testing = None
        self.local_test_active = False
        self.onboarding = None
        self.latest_release = None
        self.recorder = None
        self.processing = False
        self.mode = None
        self.timer = None
        self.release_timer = None
        self.pending_start = None
        self.pending_mode = None
        self.last_text = ""
        self.history = []
        self.writer_target = None
        self.original_control = None
        self.status = tk.StringVar(value="Ready to dictate")
        self.detail = tk.StringVar(value="Use your shortcut from any application.")
        root.title("Notype")
        icon = app_icon()
        if icon:
            self.window_icon = ImageTk.PhotoImage(icon)
            root.iconphoto(True, self.window_icon)
        root.geometry("900x680")
        root.minsize(770, 590)
        root.configure(background=BACKGROUND)
        root.protocol("WM_DELETE_WINDOW", self.hide)
        self.style = ttk.Style()
        self.style.theme_use("clam")
        self.style.configure("TFrame", background=BACKGROUND)
        self.style.configure("TLabel", background=BACKGROUND, foreground=INK, font=("Figtree", 10))
        self.style.configure("TCheckbutton", background=BACKGROUND, foreground=INK, font=("Figtree", 10))
        self.style.configure("TButton", padding=(11, 8), font=("Figtree", 10))
        self.style.configure("TNotebook", background=BACKGROUND, borderwidth=0)
        self.style.configure("TNotebook.Tab", padding=(14, 9), font=("Figtree", 10))
        self.style.configure("Title.TLabel", font=("EB Garamond", 31, "bold"), foreground=ACCENT)
        self.style.configure("Heading.TLabel", font=("EB Garamond", 16, "bold"))
        self.style.configure("Status.TLabel", font=("EB Garamond", 20, "bold"), foreground=ACCENT)
        self.build_ui()
        self.overlay = RecordingOverlay(root)
        self.clipboard = Clipboard(root, self.detail.set)

        try:
            self.shortcuts = get_shortcuts(self.settings)
        except ValueError:
            self.shortcuts = get_shortcuts(Settings())
        self.hotkey = Hotkey(self.messages, self.shortcuts)
        self.tray = pystray.Icon("Notype", tray_image("ready"), "Notype — Ready", pystray.Menu(
            pystray.MenuItem("Open Notype", lambda: self.messages.put(("show", None)), default=True),
            pystray.MenuItem("Settings", lambda: self.messages.put(("show_settings", None))),
            pystray.MenuItem("Start / stop dictation", lambda: self.messages.put(("toggle", None))),
            pystray.MenuItem("Copy latest transcript", lambda: self.messages.put(("copy_latest", None))),
            pystray.MenuItem("Quit", lambda: self.messages.put(("quit", None))),
        ))
        threading.Thread(target=self.tray.run, daemon=True).start()
        if self.settings.warm_microphone:
            try:
                self.microphone.configure(self.settings.microphone, True)
            except (sd.PortAudioError, ValueError):
                self.set_status("Microphone warmup unavailable", "Dictation will use normal microphone startup.")
        self.root.after(40, self.poll)
        self.root.bind_all("<MouseWheel>", self.scroll_settings, add="+")

    def build_ui(self):
        header = ttk.Frame(self.root, padding=(24, 18, 24, 12))
        header.pack(fill="x")
        ttk.Label(header, text="Notype", style="Title.TLabel").pack(anchor="w")
        ttk.Label(header, text="Stop typing. Start talking.").pack(anchor="w")
        tabs = ttk.Notebook(self.root)
        tabs.pack(fill="both", expand=True, padx=24)
        self.tabs = tabs
        home = self.tab(tabs, "Dictation")
        writing = self.tab(tabs, "Letters")
        general = self.tab(tabs, "General", scroll=True)
        self.general_page = tabs.tabs()[-1]
        providers = self.tab(tabs, "Providers", scroll=True)
        self.providers_page = tabs.tabs()[-1]
        words = self.tab(tabs, "Prompts", scroll=True)
        advanced = self.tab(tabs, "Advanced", scroll=True)
        runs = self.tab(tabs, "Run log")

        ttk.Label(home, textvariable=self.status, style="Status.TLabel").pack(anchor="w", pady=(8, 4))
        ttk.Label(home, textvariable=self.detail, wraplength=610).pack(anchor="w", pady=(0, 16))
        self.shortcut_label = ttk.Label(home, text="")
        self.shortcut_label.pack(anchor="w", pady=(0, 15))
        self.refresh_shortcut_label()
        self.record_button = ttk.Button(home, text="Record test", command=self.record_test)
        self.record_button.pack(anchor="w", pady=(0, 12))
        ttk.Label(home, text="Latest transcript", style="Heading.TLabel").pack(anchor="w", pady=(3, 5))
        self.transcript = tk.Text(home, height=7, wrap="word", font=("Segoe UI", 11),
                                  borderwidth=1, relief="solid", padx=12, pady=10)
        self.transcript.pack(fill="both", expand=True)
        actions = ttk.Frame(home)
        actions.pack(fill="x", pady=(8, 12))
        ttk.Button(actions, text="Copy", command=self.copy).pack(side="left")
        ttk.Button(actions, text="Clear", command=self.clear).pack(side="left", padx=8)
        ttk.Button(actions, text="Minimize to tray", command=self.hide).pack(side="right")
        ttk.Label(home, text="Session history").pack(anchor="w")
        self.history_list = tk.Listbox(home, height=3, font=("Segoe UI", 10), relief="solid", borderwidth=1)
        self.history_list.pack(fill="x", pady=(4, 0))
        self.history_list.bind("<<ListboxSelect>>", self.select_history)

        self.entry(general, "Hold to talk", "hold")
        self.entry(general, "Tap to toggle", "toggle")
        self.entry(general, "Paste Again", "paste")
        self.combo(general, "Hold cleanup", "hold_cleanup", ("Global", "Exact wording", "Cleanup"))
        self.combo(general, "Toggle cleanup", "toggle_cleanup", ("Global", "Exact wording", "Cleanup"))
        self.check(general, "Double-tap hold shortcut to lock recording", "double_tap")
        self.check(general, "Preserve exact wording", "exact")
        self.check(general, "Insert into the original field when it is still available", "original_field")
        self.combo(general, "Text insertion method", "insertion_method", ("Automatic", "Unicode typing", "Clipboard paste"))
        self.check(general, "Preserve the clipboard after paste", "preserve_clipboard")
        self.check(general, "Keep dictated text in Windows clipboard history", "clipboard_history")
        self.check(general, "Enable Edit Mode for selected text", "edit_mode")
        self.combo(general, "Edit invocation", "edit_style", ("Automatic", "Manual"))
        self.combo(general, "Manual Edit extra modifier", "edit_modifier", ("Win", "Shift", "Ctrl", "Alt"))
        self.check(general, "Allow nearby text context to be sent for cleanup", "context")
        self.check(general, "Allow active-window screenshots to be sent to the vision model", "vision_context")
        self.check(general, "Allow desktop screenshot fallback when a window capture fails", "desktop_fallback")
        devices = ["Default"]
        try:
            devices += [f"{index}: {device['name']}" for index, device in enumerate(sd.query_devices())
                        if device["max_input_channels"] > 0]
        except sd.PortAudioError:
            pass
        self.combo(general, "Microphone", "microphone", devices)
        ttk.Button(general, text="Open microphone privacy settings", command=lambda: os.startfile("ms-settings:privacy-microphone")).pack(anchor="w", pady=4)

        ttk.Label(providers, text="Speech to text", style="Heading.TLabel").pack(anchor="w", pady=(4, 8))
        self.entry(providers, "API base URL", "transcription_url")
        self.entry(providers, "Model", "transcription_model")
        self.entry(providers, "Spoken language code (optional)", "transcription_language")
        self.check(providers, "Stream transcription in real time when supported", "realtime_streaming")
        self.entry(providers, "Realtime transcription model", "realtime_model")
        audio_limit = tk.IntVar(value=self.settings.max_audio_mb)
        self.options["max_audio_mb"] = audio_limit
        audio_row = ttk.Frame(providers)
        audio_row.pack(fill="x", pady=5)
        ttk.Label(audio_row, text="Audio upload limit (MB)").pack(side="left")
        ttk.Spinbox(audio_row, from_=1, to=100, textvariable=audio_limit, width=7).pack(side="right")
        self.key_entry(providers, "API key", self.keys[0])
        ttk.Button(providers, text="Validate provider / load speech models", command=lambda: self.load_models("speech")).pack(anchor="w", pady=4)
        ttk.Label(providers, text="Text cleanup & editing", style="Heading.TLabel").pack(anchor="w", pady=(16, 8))
        self.entry(providers, "API base URL", "cleanup_url")
        self.entry(providers, "Model", "cleanup_model")
        self.entry(providers, "Fallback cleanup model (optional)", "fallback_model")
        self.entry(providers, "Vision context model", "context_model")
        self.key_entry(providers, "API key (optional, uses the speech key for the same URL)", self.keys[1])
        ttk.Button(providers, text="Validate provider / load cleanup models", command=lambda: self.load_models("cleanup")).pack(anchor="w", pady=4)
        self.check(providers, "Remember API keys in Windows Credential Manager", "remember_keys")
        ttk.Button(providers, text="Get a free Groq API key", command=lambda: webbrowser.open(
            "https://console.groq.com/keys")).pack(anchor="w", pady=(12, 0))
        ttk.Label(providers, text="Audio and enabled text-processing inputs go directly to your configured providers.",
                  wraplength=580).pack(anchor="w", pady=(10, 0))

        self.entry(words, "Output language (blank preserves the spoken language)", "language")
        ttk.Label(words, text="Custom vocabulary", style="Heading.TLabel").pack(anchor="w", pady=(14, 5))
        ttk.Label(words, text="Add names and terms, one per line.").pack(anchor="w")
        self.vocabulary = tk.Text(words, height=6, font=("Segoe UI", 10), wrap="word", padx=8, pady=6)
        self.vocabulary.insert("1.0", self.settings.vocabulary)
        self.vocabulary.pack(fill="both", expand=True, pady=(5, 8))
        ttk.Label(words, text="Custom cleanup prompt", style="Heading.TLabel").pack(anchor="w", pady=(8, 5))
        self.prompt = tk.Text(words, height=5, font=("Segoe UI", 10), wrap="word", padx=8, pady=6)
        self.prompt.insert("1.0", self.settings.prompt)
        self.prompt.pack(fill="both", expand=True)
        prompt_actions = ttk.Frame(words)
        prompt_actions.pack(fill="x", pady=2)
        ttk.Button(prompt_actions, text="View default cleanup prompt", command=lambda: self.view_default_prompt(CLEANUP_PROMPT, "Default cleanup prompt")).pack(side="left")
        ttk.Button(prompt_actions, text="Restore default", command=lambda: self.prompt.delete("1.0", "end")).pack(side="left", padx=5)
        self.prompt_date = tk.StringVar(value=self.settings.prompt_modified or "Default · 2026-10-10")
        ttk.Label(prompt_actions, textvariable=self.prompt_date).pack(side="right")
        self.check(words, "Guard against instructions embedded in dictation", "instruction_guard")
        ttk.Label(words, text="Custom context prompt (optional)").pack(anchor="w", pady=(8, 4))
        self.context_prompt = tk.Text(words, height=3, font=("Segoe UI", 10), wrap="word", padx=8, pady=6)
        self.context_prompt.insert("1.0", self.settings.context_prompt)
        self.context_prompt.pack(fill="both", expand=True)
        context_actions = ttk.Frame(words)
        context_actions.pack(fill="x", pady=2)
        ttk.Button(context_actions, text="View default context prompt", command=lambda: self.view_default_prompt(CONTEXT_PROMPT, "Default context prompt")).pack(side="left")
        ttk.Button(context_actions, text="Restore default", command=lambda: self.context_prompt.delete("1.0", "end")).pack(side="left", padx=5)
        self.context_date = tk.StringVar(value=self.settings.context_prompt_modified or "Default · 2026-02-24")
        ttk.Label(context_actions, textvariable=self.context_date).pack(side="right")
        ttk.Button(words, text="Test prompts…", command=lambda: PromptLab(self)).pack(anchor="e", pady=(6, 0))

        self.check(advanced, "Voice routing (type in Notepad, search on Google)", "voice_routing")
        self.check(advanced, "Say 'press enter' to submit after insertion", "press_enter")
        self.check(advanced, "Keep the selected microphone ready between dictations", "warm_microphone")
        self.check(advanced, "Mute playback during dictation", "mute_audio")
        self.check(advanced, "Play alert sounds", "alert_sounds")
        self.combo(advanced, "Recording overlay", "overlay_style", ("Pill", "Compact"))
        self.combo(advanced, "Overlay display", "overlay_display", ("Active display", "Primary display", *monitors().keys()))
        self.check(advanced, "Show recording overlay", "show_overlay")
        self.check(advanced, "Show recording timer", "show_timer")
        self.check(advanced, "Launch Notype in the tray when I sign in", "launch_at_login")
        self.check(advanced, "Automatically check for official updates", "auto_update_checks")
        ttk.Label(advanced, text=f"Notype for Windows · source version {current_version()}").pack(anchor="w", pady=(8, 4))
        ttk.Button(advanced, text="Check for updates", command=lambda: self.check_update(True)).pack(anchor="w")
        ttk.Button(advanced, text="Copy build information", command=self.copy_build_info).pack(anchor="w", pady=3)
        self.check(advanced, "Save run history locally (encrypted for this Windows user)", "save_history")
        self.check(advanced, "Retain captured audio for playback and retries", "retain_audio")
        self.check(advanced, "Retain selected text and context for retries", "retain_context")
        history_limit = tk.IntVar(value=self.settings.history_limit)
        self.options["history_limit"] = history_limit
        history_row = ttk.Frame(advanced)
        history_row.pack(fill="x", pady=4)
        ttk.Label(history_row, text="Maximum retained runs").pack(side="left")
        ttk.Spinbox(history_row, from_=5, to=100, increment=5, textvariable=history_limit, width=7).pack(side="right")
        volume = tk.IntVar(value=self.settings.alert_volume)
        self.options["alert_volume"] = volume
        sound_row = ttk.Frame(advanced)
        sound_row.pack(fill="x", pady=4)
        ttk.Label(sound_row, text="Alert volume (%)").pack(side="left")
        ttk.Spinbox(sound_row, from_=0, to=100, increment=10, textvariable=volume, width=7).pack(side="right")
        ttk.Button(sound_row, text="Preview", command=lambda: alert(volume.get())).pack(side="right", padx=8)
        delay = tk.IntVar(value=self.settings.start_delay)
        self.options["start_delay"] = delay
        delay_row = ttk.Frame(advanced)
        delay_row.pack(fill="x", pady=5)
        ttk.Label(delay_row, text="Shortcut start delay (milliseconds)").pack(side="left")
        ttk.Spinbox(delay_row, from_=0, to=500, increment=25, textvariable=delay, width=7).pack(side="right")
        dimension = tk.IntVar(value=self.settings.context_dimension)
        self.options["context_dimension"] = dimension
        dimension_row = ttk.Frame(advanced)
        dimension_row.pack(fill="x", pady=5)
        ttk.Label(dimension_row, text="Maximum context screenshot dimension (pixels)").pack(side="left")
        ttk.Spinbox(dimension_row, from_=480, to=2048, increment=128, textvariable=dimension, width=7).pack(side="right")
        ttk.Label(advanced, text="Voice macros", style="Heading.TLabel").pack(anchor="w", pady=(10, 4))
        ttk.Label(advanced, text="One command => replacement per line. Use \\n for a new line.").pack(anchor="w")
        self.macros = tk.Text(advanced, height=7, font=("Segoe UI", 10), wrap="word", padx=8, pady=6)
        self.macros.insert("1.0", self.settings.macros)
        self.macros.pack(fill="both", expand=True, pady=(6, 8))

        self.typewriter = TypewriterDesk(writing, lambda message: messagebox.showerror("Notype", message))
        self.writer = self.typewriter.editor

        self.run_query = tk.StringVar()
        ttk.Entry(runs, textvariable=self.run_query).pack(fill="x", pady=(0, 6))
        self.run_query.trace_add("write", lambda *_: self.refresh_runs())
        self.run_list = tk.Listbox(runs, height=5, font=("Segoe UI", 10), relief="solid", borderwidth=1)
        self.run_list.pack(fill="x")
        self.run_list.bind("<<ListboxSelect>>", lambda _event: self.show_run())
        self.run_status = tk.StringVar()
        ttk.Label(runs, textvariable=self.run_status, wraplength=700).pack(anchor="w", pady=(5, 0))
        ttk.Label(runs, text="Raw transcript").pack(anchor="w", pady=(8, 3))
        self.run_raw = tk.Text(runs, height=3, wrap="word", font=("Segoe UI", 10), padx=6, pady=4)
        self.run_raw.pack(fill="both", expand=True)
        ttk.Label(runs, text="Processed transcript").pack(anchor="w", pady=(6, 3))
        self.run_clean = tk.Text(runs, height=3, wrap="word", font=("Segoe UI", 10), padx=6, pady=4)
        self.run_clean.pack(fill="both", expand=True)
        run_actions = ttk.Frame(runs)
        run_actions.pack(fill="x", pady=6)
        ttk.Button(run_actions, text="Copy raw", command=lambda: self.copy_run(False)).pack(side="left")
        ttk.Button(run_actions, text="Copy result", command=lambda: self.copy_run(True)).pack(side="left", padx=4)
        ttk.Button(run_actions, text="Retry cleanup", command=lambda: self.retry_run(False)).pack(side="left", padx=4)
        ttk.Button(run_actions, text="Retry audio", command=lambda: self.retry_run(True)).pack(side="left", padx=4)
        run_actions2 = ttk.Frame(runs)
        run_actions2.pack(fill="x")
        ttk.Button(run_actions2, text="Play / pause", command=self.play_run).pack(side="left")
        ttk.Button(run_actions2, text="Stop", command=self.stop_playback).pack(side="left", padx=4)
        ttk.Button(run_actions2, text="Export report", command=self.export_run).pack(side="left", padx=4)
        ttk.Button(run_actions2, text="Context", command=self.view_run_context).pack(side="left", padx=4)
        ttk.Button(run_actions2, text="Clear all", command=self.clear_runs).pack(side="right")
        ttk.Button(run_actions2, text="Delete", command=self.delete_run).pack(side="right", padx=4)
        playback = ttk.Frame(runs)
        playback.pack(fill="x", pady=(4, 0))
        self.playback_position = tk.DoubleVar(value=0)
        self.playback_label = tk.StringVar(value="0:00 / 0:00")
        self.updating_playback = False
        ttk.Scale(playback, from_=0, to=1, variable=self.playback_position,
                  command=self.seek_playback).pack(side="left", fill="x", expand=True)
        ttk.Label(playback, textvariable=self.playback_label).pack(side="right", padx=(7, 0))
        self.refresh_runs()

        footer = ttk.Frame(self.root, padding=(24, 12, 24, 17))
        footer.pack(fill="x")
        ttk.Label(footer, text="Free · Local settings · No Notype server").pack(side="left")
        ttk.Button(footer, text="Save settings", command=self.save).pack(side="right")
        ttk.Button(footer, text="Quit", command=self.close).pack(side="right", padx=(0, 8))

    def tab(self, tabs, title, scroll=False):
        if not scroll:
            page = ttk.Frame(tabs, padding=15)
            tabs.add(page, text=title)
            return page
        container = ttk.Frame(tabs)
        tabs.add(container, text=title)
        canvas = tk.Canvas(container, background=BACKGROUND, highlightthickness=0)
        scrollbar = ttk.Scrollbar(container, orient="vertical", command=canvas.yview)
        canvas.configure(yscrollcommand=scrollbar.set)
        scrollbar.pack(side="right", fill="y")
        canvas.pack(side="left", fill="both", expand=True)
        self.scroll_canvases[container] = canvas
        page = ttk.Frame(canvas, padding=15)
        item = canvas.create_window(0, 0, window=page, anchor="nw")
        page.bind("<Configure>", lambda _event: canvas.configure(scrollregion=canvas.bbox("all")))
        canvas.bind("<Configure>", lambda event: canvas.itemconfigure(item, width=event.width))
        return page

    def scroll_settings(self, event):
        widget = event.widget
        if not hasattr(widget, "winfo_class") or widget.winfo_class() in ("Text", "Listbox", "TCombobox", "TSpinbox", "Spinbox"):
            return
        while widget is not None:
            if widget in self.scroll_canvases:
                self.scroll_canvases[widget].yview_scroll(-event.delta // 120, "units")
                return "break"
            widget = getattr(widget, "master", None)

    def entry(self, parent, label, name):
        row = ttk.Frame(parent)
        row.pack(fill="x", pady=4)
        ttk.Label(row, text=label).pack(side="left")
        variable = tk.StringVar(value=getattr(self.settings, name))
        self.options[name] = variable
        if name in ("hold", "toggle", "paste"):
            ttk.Button(row, text="Record", command=lambda: self.record_shortcut(name)).pack(side="right", padx=(6, 0))
        if name.endswith("_model"):
            defaults = ("whisper-large-v3", "whisper-large-v3-turbo") if name == "transcription_model" else (
                "openai/gpt-oss-20b", "openai/gpt-oss-120b", "qwen/qwen3.8-27b")
            widget = ttk.Combobox(row, textvariable=variable, values=defaults, width=29)
            self.model_widgets[name] = widget
        else:
            widget = ttk.Entry(row, textvariable=variable, width=30)
        widget.pack(side="right", fill="x", expand=True, padx=(14, 0))

    def record_shortcut(self, name, parent=None):
        if self.recorder or self.processing or self.pending_start is not None:
            messagebox.showinfo("Notype", "Finish the current dictation before recording a shortcut.")
            return
        self.hotkey.close()
        def resume():
            if not self.onboarding or self.onboarding.closed or self.setup_testing is not None:
                self.hotkey = Hotkey(self.messages, self.shortcuts)
        ShortcutCapture(parent or self.root, self.options[name], resume)

    def combo(self, parent, label, name, values):
        row = ttk.Frame(parent)
        row.pack(fill="x", pady=4)
        ttk.Label(row, text=label).pack(side="left")
        variable = tk.StringVar(value=getattr(self.settings, name))
        self.options[name] = variable
        ttk.Combobox(row, textvariable=variable, values=values, state="readonly", width=29).pack(side="right")

    def check(self, parent, label, name):
        variable = tk.BooleanVar(value=getattr(self.settings, name))
        self.options[name] = variable
        ttk.Checkbutton(parent, text=label, variable=variable).pack(anchor="w", pady=3)

    def key_entry(self, parent, label, variable):
        ttk.Label(parent, text=label).pack(anchor="w", pady=(6, 2))
        ttk.Entry(parent, textvariable=variable, show="•").pack(fill="x")

    def load_models(self, group):
        speech = group == "speech"
        base = self.options["transcription_url" if speech else "cleanup_url"].get()
        key = self.keys[0 if speech else 1].get().strip()
        if not speech and not key and base == self.options["transcription_url"].get():
            key = self.keys[0].get().strip()
        def fetch():
            try:
                self.messages.put(("models", (group, models(key, base))))
            except (ProviderError, ValueError):
                self.messages.put(("models_error", group))
        threading.Thread(target=fetch, daemon=True).start()

    def view_default_prompt(self, text, title):
        window = tk.Toplevel(self.root)
        window.title(title)
        window.geometry("650x480")
        editor = tk.Text(window, wrap="word", font=("Figtree", 11), padx=12, pady=12)
        editor.insert("1.0", text)
        editor.configure(state="disabled")
        editor.pack(fill="both", expand=True)

    def copy_build_info(self):
        import platform
        text = f"Notype for Windows\nSource version: {current_version()}\nWindows: {platform.release()}\nArchitecture: {platform.machine()}"
        self.root.clipboard_clear()
        self.root.clipboard_append(text)
        self.detail.set("Build information copied.")

    def check_update(self, interactive=False):
        def check():
            try:
                release = check_release()
                self.messages.put(("update", (release, interactive)))
            except (OSError, ValueError):
                if interactive:
                    self.messages.put(("update_error", None))
        threading.Thread(target=check, daemon=True).start()

    def update_dialog(self, release, interactive):
        self.latest_release = release
        if not release.available:
            if interactive:
                messagebox.showinfo("Notype", "No newer official release was found.")
            return
        if not interactive:
            self.detail.set(f"Official release {release.tag} is available. See Advanced settings.")
            return
        if release.download and getattr(sys, "frozen", False):
            if messagebox.askyesno("Notype", f"Release {release.tag} is available. Download the verified update?"):
                def download():
                    try:
                        self.messages.put(("downloaded_update", (release, trusted_download(release))))
                    except (OSError, ValueError):
                        self.messages.put(("update_error", None))
                threading.Thread(target=download, daemon=True).start()
        elif messagebox.askyesno("Notype", f"Release {release.tag} is available. Open its official release page?"):
            webbrowser.open(release.page)

    def refresh_shortcut_label(self):
        self.shortcut_label.configure(text=f"Hold  {self.settings.hold}     ·     Toggle  {self.settings.toggle}\n"
                                          f"Paste Again  {self.settings.paste}")

    def save(self):
        if self.recorder or self.processing or self.pending_start is not None:
            messagebox.showinfo("Notype", "Finish the current dictation before saving settings.")
            return
        try:
            settings = replace(self.settings, **{name: variable.get() for name, variable in self.options.items()},
                               vocabulary=self.vocabulary.get("1.0", "end-1c"),
                               prompt=self.prompt.get("1.0", "end-1c"), macros=self.macros.get("1.0", "end-1c"),
                               context_prompt=self.context_prompt.get("1.0", "end-1c"))
            if settings.prompt != self.settings.prompt:
                settings.prompt_modified = datetime.now().date().isoformat() if settings.prompt else ""
            if settings.context_prompt != self.settings.context_prompt:
                settings.context_prompt_modified = datetime.now().date().isoformat() if settings.context_prompt else ""
            settings.validate()
            shortcuts = get_shortcuts(settings)
            save_keys(settings.remember_keys, [key.get().strip() for key in self.keys])
            if settings.launch_at_login != self.settings.launch_at_login:
                set_startup(settings.launch_at_login)
            settings.save()
            self.runlog.configure(settings)
        except ValueError as error:
            messagebox.showerror("Notype", str(error))
            return
        except Exception:
            messagebox.showerror("Notype", "Could not save preferences or credentials.")
            return
        self.settings = settings
        self.prompt_date.set(settings.prompt_modified or "Default · 2026-10-10")
        self.context_date.set(settings.context_prompt_modified or "Default · 2026-02-24")
        self.refresh_runs()
        try:
            self.microphone.configure(settings.microphone, settings.warm_microphone)
        except (sd.PortAudioError, ValueError):
            self.set_status("Microphone warmup unavailable", "Check the selected microphone.")
        self.refresh_shortcut_label()
        if shortcuts != self.shortcuts:
            self.hotkey.close()
            self.shortcuts = shortcuts
            self.hotkey = Hotkey(self.messages, shortcuts)
        self.set_status("Ready to dictate", "Settings saved.")
        return True

    def set_status(self, title, detail, state="ready"):
        self.status.set(title)
        self.detail.set(detail)
        self.tray.icon = tray_image(state)
        self.tray.title = "Notype — " + title
        self.record_button.configure(text="Stop recording" if state == "recording" else "Record test",
                                     state="disabled" if state == "processing" else "normal")

    def hide(self):
        self.root.withdraw()

    def show(self):
        self.root.deiconify()
        self.root.lift()
        if self.onboarding and not self.onboarding.closed:
            self.onboarding.window.lift()

    def record_test(self):
        if self.recorder is not None:
            self.finish()
        elif not self.processing:
            self.start("toggle", None, local_test=True)

    def clear(self):
        self.transcript.delete("1.0", "end")
        self.last_text = ""
        self.history.clear()
        self.history_list.delete(0, "end")

    def copy(self):
        text = self.transcript.get("1.0", "end-1c")
        if text:
            self.root.clipboard_clear()
            self.root.clipboard_append(text)

    def select_history(self, _event):
        selected = self.history_list.curselection()
        if selected:
            self.last_text = self.history[selected[0]]
            self.transcript.delete("1.0", "end")
            self.transcript.insert("1.0", self.last_text)

    def writer_focused(self):
        editor = self.typewriter.focused_editor()
        if editor is None and self.typewriter.parent.winfo_ismapped() and self.root.focus_displayof() is not None and self.setup_testing is None:
            editor = self.typewriter.editor
        if editor is not None:
            self.writer = editor
            return True
        return False

    def writer_state(self):
        if self.writer is self.typewriter.editor:
            self.typewriter.flush()
        text = self.writer.get("1.0", "end-1c")
        indexes = self.writer.tag_ranges("sel")
        start, end = (str(indexes[0]), str(indexes[1])) if indexes else (self.writer.index("insert"),) * 2
        digest = hashlib.sha256(text.encode()).hexdigest()
        note = self.typewriter.mini_note if self.writer is self.typewriter.mini_editor else self.typewriter.current
        return digest, start, end, (str(self.writer), note.id if note else None)

    def writer_snapshot(self, settings):
        self.writer_target = self.writer_state()
        _, start, end, _ = self.writer_target
        selection = self.writer.get(start, end) if settings.edit_mode else ""
        nearby = self.writer.get(f"{start} -800c", f"{end} +800c")[:1600] if settings.context else ""
        return Snapshot(selected=selection[:8000], nearby=nearby)

    def write_to_desk(self, text, pieces=None):
        if not self.writer_target or not self.writer.winfo_exists() or self.writer_state() != self.writer_target:
            return False
        _, start, end, _ = self.writer_target
        return self.typewriter.insert_composition(pieces or [{"kind": "text", "text": text}], start, end, self.writer)

    def refresh_runs(self):
        query = self.run_query.get().casefold().strip()
        self.filtered_runs = [run for run in self.runlog.items if query in (
            run.raw + " " + run.text + " " + run.status).casefold()]
        self.run_list.delete(0, "end")
        for run in self.filtered_runs:
            stamp = datetime.fromtimestamp(run.created).strftime("%b %d  %H:%M")
            summary = (run.text or run.raw or run.status).replace("\n", " ")[:78]
            self.run_list.insert("end", f"{stamp}   {summary}")
        self.show_run()

    def selected_run(self):
        selected = self.run_list.curselection()
        return self.filtered_runs[selected[0]] if selected else None

    def show_run(self):
        run = self.selected_run()
        self.run_status.set(f"{run.status} · {run.speech_model} / {run.cleanup_model}" if run else "Select a run to view its details.")
        for widget, text in ((self.run_raw, run.raw if run else ""),
                             (self.run_clean, run.text if run else "")):
            widget.configure(state="normal")
            widget.delete("1.0", "end")
            widget.insert("1.0", text)
            widget.configure(state="disabled")

    def copy_run(self, processed):
        run = self.selected_run()
        if run:
            text = run.text if processed else run.raw
            if text:
                self.root.clipboard_clear()
                self.root.clipboard_append(text)

    def play_run(self):
        run = self.selected_run()
        if not run or not run.audio:
            messagebox.showinfo("Notype", "This run has no retained audio.")
            return
        if self.player and self.playing_run == run.id:
            self.player.toggle()
            return
        self.stop_playback()
        try:
            self.player = AudioPlayer(run.recording(), lambda: self.messages.put(("playback_error", None)))
            self.playing_run = run.id
        except (OSError, ValueError):
            messagebox.showerror("Notype", "Could not play the retained recording.")

    def stop_playback(self):
        if self.player:
            self.player.close()
        self.player = self.playing_run = None

    def seek_playback(self, value):
        if self.player and not self.updating_playback:
            self.player.seek(float(value))

    def update_playback(self):
        self.updating_playback = True
        if self.player:
            elapsed, duration = self.player.progress()
            self.playback_position.set(elapsed / duration if duration else 0)
            self.playback_label.set(f"{int(elapsed)//60}:{int(elapsed)%60:02d} / {int(duration)//60}:{int(duration)%60:02d}")
        else:
            self.playback_position.set(0)
            self.playback_label.set("0:00 / 0:00")
        self.updating_playback = False

    def export_run(self):
        run = self.selected_run()
        if not run:
            return
        if not messagebox.askyesno("Notype", "Export this run as a local JSON report? It may contain your raw and processed text, retained context, and retained audio."):
            return
        path = filedialog.asksaveasfilename(defaultextension=".json", initialfile="Notype-run.json")
        if path:
            try:
                from dataclasses import asdict
                from pathlib import Path
                import json
                Path(path).write_text(json.dumps(asdict(run), ensure_ascii=False, indent=2), encoding="utf-8")
            except OSError:
                messagebox.showerror("Notype", "Could not export this run.")

    def view_run_context(self):
        run = self.selected_run()
        if not run:
            return
        window = tk.Toplevel(self.root)
        window.title("Saved run context")
        window.geometry("650x460")
        details = tk.Text(window, wrap="word", font=("Figtree", 10), padx=10, pady=8)
        details.insert("1.0", "Selected text\n" + run.selected + "\n\nNearby context\n" + run.nearby +
                       "\n\nVocabulary\n" + run.vocabulary + "\n\nCleanup prompt\n" + run.prompt +
                       "\n\nContext prompt\n" + run.context_prompt)
        if run.image:
            try:
                encoded = run.image.partition(",")[2]
                with Image.open(io.BytesIO(base64.b64decode(encoded))) as image:
                    image.thumbnail((520, 260))
                    photo = ImageTk.PhotoImage(image.copy())
                details.insert("end", "\n\nRetained screenshot\n")
                details.image_create("end", image=photo)
                details.photo = photo
            except (OSError, ValueError):
                details.insert("end", "\nScreenshot could not be displayed.")
        details.configure(state="disabled")
        details.pack(fill="both", expand=True)

    def delete_run(self):
        run = self.selected_run()
        if run and messagebox.askyesno("Notype", "Delete this captured run?"):
            if self.playing_run == run.id:
                self.stop_playback()
            try:
                self.runlog.delete(run.id)
                self.refresh_runs()
            except (OSError, sqlite3.Error):
                messagebox.showerror("Notype", "Unable to delete this run.")

    def clear_runs(self):
        if messagebox.askyesno("Notype", "Delete all saved and session run history?"):
            self.stop_playback()
            try:
                self.runlog.clear()
                self.refresh_runs()
            except (OSError, sqlite3.Error):
                messagebox.showerror("Notype", "Unable to clear run history.")

    def retry_run(self, audio):
        run = self.selected_run()
        if not run or self.processing or self.recorder:
            return
        if (audio and not run.audio) or (not audio and not run.raw):
            messagebox.showinfo("Notype", "This run does not contain the data required for that retry.")
            return
        if run.edit and not run.selected:
            messagebox.showinfo("Notype", "The original selection was not retained for this Edit Mode run.")
            return
        settings = replace(self.settings, voice_routing=False, press_enter=False, edit_mode=run.edit,
                           vocabulary=run.vocabulary or self.settings.vocabulary,
                           prompt=run.prompt or self.settings.prompt,
                           context_prompt=run.context_prompt or self.settings.context_prompt)
        speech_key, cleanup_key = [key.get().strip() for key in self.keys]
        if settings.cleanup_url == settings.transcription_url and not cleanup_key:
            cleanup_key = speech_key
        self.processing = True
        self.set_status("Retrying run", "Processing saved data without inserting text.", "processing")
        def retry():
            try:
                snapshot = Snapshot(selected=run.selected, nearby=run.nearby, image=run.image)
                if audio:
                    result = process_audio(run.recording(), settings, speech_key, cleanup_key, snapshot, run.preference)
                else:
                    result = process_text(run.raw, settings, cleanup_key, snapshot, run.preference)
                self.messages.put(("retry_result", replace(run, raw=result.raw, text=result.text,
                                                           status=result.warning or "Retry completed")))
            except (ProviderError, ValueError):
                self.messages.put(("error", "Retry failed. The saved run is still available."))
        threading.Thread(target=retry, daemon=True).start()

    def request_start(self, mode, target, manual=False):
        if self.pending_start is not None:
            return
        self.hold_binding = self.shortcuts.get("edit_hold" if manual else "hold")
        self.toggle_binding = self.shortcuts.get("edit_toggle" if manual else "toggle")
        minimum_delay = 150 if mode == "hold" and self.hold_binding and not self.hold_binding.key else 0
        delay = max(self.settings.start_delay, minimum_delay)
        if delay:
            self.pending_mode = mode
            self.pending_start = self.root.after(delay, self.start, mode, target, manual)
        else:
            self.start(mode, target, manual)

    def cancel_start(self):
        if self.pending_start is not None:
            self.root.after_cancel(self.pending_start)
        self.pending_start = self.pending_mode = None

    def cancel_modifier_hold(self):
        if self.pending_mode == "hold" and self.hold_binding and not self.hold_binding.key:
            self.cancel_start()
            return
        if self.recorder is None or self.mode != "hold" or not self.hold_binding or self.hold_binding.key:
            return
        for timer in (self.timer, self.release_timer):
            if timer is not None:
                self.root.after_cancel(timer)
        self.timer = self.release_timer = None
        recorder, self.recorder = self.recorder, None
        self.mode = None
        self.session = None
        self.writer_target = self.original_control = None
        self.microphone.detach(recorder)
        if recorder.realtime:
            recorder.realtime.cancel()
        try:
            recorder.stop()
        except sd.PortAudioError:
            pass
        self.audio_mute.end()
        self.overlay.hide()
        self.set_status("Ready to dictate", "Modifier-only dictation was cancelled by another key.")

    def start(self, mode, target, manual=False, local_test=False):
        self.pending_start = self.pending_mode = None
        if mode == "hold" and (not self.hold_binding or not self.hold_binding.pressed()):
            return
        settings = replace(self.settings)
        settings.edit_mode = settings.edit_mode and (settings.edit_style == "Automatic" or manual)
        if self.setup_testing is not None or local_test:
            settings = replace(settings, context=False, vision_context=False, edit_mode=False,
                               voice_routing=False, press_enter=False, original_field=False)
        try:
            settings.validate()
        except ValueError as error:
            self.set_status("Settings need attention", str(error))
            return
        speech_key, cleanup_key = [key.get().strip() for key in self.keys]
        if settings.transcription_url == "https://api.groq.com/openai/v1" and not speech_key:
            self.set_status("API key required", "Enter your Groq API key on the Providers tab.")
            self.show()
            self.tabs.select(self.providers_page)
            return
        if settings.cleanup_url == settings.transcription_url and not cleanup_key:
            cleanup_key = speech_key
        self.writer_target = None
        if not local_test and target is None and self.writer_focused():
            self.snapshot = self.writer_snapshot(settings)
        else:
            self.snapshot = capture(target, retain_control=settings.original_field)
        self.original_control = self.snapshot.control
        self.snapshot = replace(self.snapshot, control=None)
        if self.snapshot.password:
            self.set_status("Protected field", "Dictation is disabled in password fields.")
            return
        try:
            self.recorder = self.microphone.start(settings.microphone, settings.max_audio_mb * 1_000_000)
        except (sd.PortAudioError, ValueError):
            self.writer_target = None
            self.original_control = None
            self.set_status("Microphone unavailable", "Check the selected microphone and Windows microphone access.")
            return
        self.mode = mode
        self.local_test_active = local_test
        context_task = None
        if not self.writer_target and (settings.context or settings.vision_context or settings.edit_mode or settings.original_field):
            context_task = ContextTask(self.snapshot, settings)
        if settings.realtime_streaming and (self.snapshot.identity or self.writer_target or not target):
            session = RealtimeSession(settings.transcription_url, speech_key, settings.realtime_model,
                                      settings.transcription_language, self.recorder.rate,
                                      lambda text: self.messages.put(("partial", text)))
            self.microphone.attach_realtime(self.recorder, session)
        if settings.mute_audio:
            self.audio_mute.begin()
        elif settings.alert_sounds:
            alert(settings.alert_volume)
        self.session = (settings, speech_key, cleanup_key, self.snapshot,
                        settings.hold_cleanup if mode == "hold" else settings.toggle_cleanup, bool(self.writer_target), context_task)
        self.snapshot = Snapshot()
        self.set_status("Recording", "Speak naturally. Click Stop recording when finished." if local_test else
                        "Release the hold shortcut or press toggle to finish.", "recording")
        self.overlay.show(target, settings)

    def hold(self, target, manual=False):
        if self.processing:
            return
        if self.release_timer is not None:
            self.root.after_cancel(self.release_timer)
            self.release_timer = None
            self.mode = "locked"
            self.set_status("Recording locked", "Press the hold or toggle shortcut again to finish.", "recording")
        elif self.recorder is None:
            self.request_start("hold", target, manual)
        elif self.mode == "locked":
            self.finish()

    def toggle(self, target, manual=False):
        if self.processing:
            return
        if self.pending_start is not None:
            self.cancel_start()
            return
        if self.recorder is None:
            self.request_start("toggle", target, manual)
        elif self.mode == "hold":
            self.mode = "locked"
            if self.release_timer is not None:
                self.root.after_cancel(self.release_timer)
                self.release_timer = None
            self.set_status("Recording locked", "Press toggle or hold again to finish.", "recording")
        else:
            self.finish()

    def check_hold(self):
        if self.pending_mode == "hold" and (not self.hold_binding or not self.hold_binding.pressed()):
            self.cancel_start()
        if self.recorder is None or self.mode != "hold" or self.release_timer is not None:
            return
        if self.toggle_binding and self.toggle_binding.key and self.toggle_binding.pressed():
            self.toggle(None)
        elif not self.hold_binding or not self.hold_binding.pressed():
            if self.session[0].double_tap:
                self.release_timer = self.root.after(300, self.finish)
            else:
                self.finish()

    def finish(self):
        if self.recorder is None:
            return
        for timer in (self.timer, self.release_timer):
            if timer is not None:
                self.root.after_cancel(timer)
        self.timer = self.release_timer = None
        recorder, self.recorder = self.recorder, None
        self.microphone.detach(recorder)
        self.mode = None
        self.audio_mute.end()
        if self.session[0].alert_sounds:
            alert(self.session[0].alert_volume, ending=True)
        self.processing = True
        self.set_status("Transcribing", "Processing your recording…", "processing")
        self.overlay.draw(None, self.session[0], processing=True)
        threading.Thread(target=self.process, args=(recorder, *self.session), daemon=True).start()
        self.session = None

    def process(self, recorder, settings, speech_key, cleanup_key, snapshot, preference, typewriter, context_task):
        audio = None
        try:
            audio = recorder.stop()
            if context_task is not None:
                snapshot = context_task.resolve()
            if snapshot.password:
                raise ProviderError("Dictation was cancelled because the original field is protected.")
            if settings.edit_mode and settings.edit_style == "Manual" and not snapshot.selected:
                raise ProviderError("No editable selection could be confirmed for manual Edit Mode.")
            if recorder.overflow:
                raise ProviderError("Microphone input overflowed. Please record again.")
            if len(audio) <= 44:
                raise ProviderError("No audio was captured.")
            realtime_text = recorder.realtime.final() if recorder.realtime else None
            result = process_audio(audio, settings, speech_key, cleanup_key, snapshot, preference,
                                   running_apps() if settings.voice_routing else (), realtime_text, typewriter)
            if recorder.realtime and not realtime_text:
                result = replace(result, warning="Realtime unavailable; used file transcription. " + result.warning)
        except (ProviderError, sd.PortAudioError, ValueError) as error:
            if recorder.realtime:
                recorder.realtime.cancel()
            message = str(error) if isinstance(error, ProviderError) else "Could not finish recording."
            self.messages.put(("run", Run.create(settings, snapshot, preference, raw=getattr(error, "raw", ""),
                                                  status=message, audio=audio)))
            self.messages.put(("error", message))
            return
        self.messages.put(("run", Run.create(settings, snapshot, preference, raw=result.raw, text=result.text,
                                              status=result.warning or "Completed", audio=audio)))
        self.messages.put(("result", result))

    def insert(self, result, attempts=25):
        if not modifiers_released() and attempts:
            self.root.after(40, self.insert, result, attempts - 1)
            return
        text, warning = result.text, result.warning
        self.overlay.hide()
        snapshot, edit, original_field = result.snapshot, result.edit, result.original_field
        previous = None
        if result.route:
            self.writer_target = None
            self.original_control = None
            if result.route.google:
                sent = webbrowser.open("https://www.google.com/search?q=" + quote_plus(text))
                self.set_status("Search ready", "Opened Google search." if sent else "Copy the query to your browser.")
                self.processing = False
                return
            target = activate_app(result.route.app)
            target = insertion_target(Snapshot(), False, False) if target else None
            original_field = False
        else:
            target = None if self.writer_target else insertion_target(snapshot, edit, original_field)
            if not target and original_field and (not snapshot.native or result.submit):
                target, previous = reactivate_original(snapshot, self.original_control, edit)
        self.original_control = None
        if not text and result.submit and not self.writer_target:
            sent = press_enter(target)
            self.set_status("Ready to dictate", "Enter sent." if sent else "Could not confirm the target for Enter.")
            self.processing = False
            if previous:
                self.root.after(150, restore_window, previous, target)
            return
        if self.writer_target:
            sent = self.write_to_desk(text + ("\n" if result.submit else ""), result.pieces)
            self.writer_target = None
        elif snapshot.native and (original_field or (edit and target == snapshot.target)):
            sent = replace_native(snapshot.target, snapshot.native, text)
            if sent and self.settings.clipboard_history:
                self.clipboard.record(text, self.settings.preserve_clipboard)
        elif target and (self.settings.insertion_method == "Clipboard paste" or self.settings.clipboard_history
                         or not self.settings.preserve_clipboard):
            sent = self.clipboard.paste(text, target, self.settings.preserve_clipboard, self.settings.clipboard_history)
        elif target and ("\n" in text or "\r" in text):
            native = native_field(target)
            if native:
                sent = replace_native(target, native[0], text)
            elif self.settings.insertion_method == "Automatic":
                sent = self.clipboard.paste(text, target, self.settings.preserve_clipboard, self.settings.clipboard_history)
            else:
                sent = False
        else:
            sent = type_text(text, target)
        if sent and result.submit and target:
            if not press_enter(target):
                warning += "Enter was not sent because the active field could not be confirmed. "
        elif sent and result.submit and original_field and not target:
            warning += "Enter was not sent because the original window could not be activated. "
        if previous:
            self.root.after(200, restore_window, previous, target)
        self.set_status("Dictation ready", warning + ("Text sent to the active field." if sent else
                        "Insertion could not be confirmed. Use Paste Again or copy the transcript."))
        self.processing = False

    def paste_again(self):
        if not self.last_text or self.processing or self.recorder is not None:
            return
        self.processing = True
        self.writer_target = None
        if self.writer_focused():
            self.writer_target = self.writer_state()
        self.insert(Result(self.last_text, self.last_text, Snapshot()))

    def result(self, result):
        text = result.text
        local_test = self.local_test_active
        self.local_test_active = False
        if self.setup_testing is not None:
            self.setup_testing.set(text or "No speech detected. You can try again.")
            self.overlay.hide()
            self.processing = False
            self.set_status("Ready to dictate", "Setup test completed.")
            return
        if not text:
            if result.submit:
                self.insert(result)
                return
            self.writer_target = None
            self.original_control = None
            self.overlay.hide()
            self.set_status("Ready to dictate", "No speech detected.")
            self.processing = False
            return
        self.last_text = text
        self.history.insert(0, text)
        self.history = self.history[:20]
        self.history_list.delete(0, "end")
        for transcript in self.history:
            self.history_list.insert("end", transcript.replace("\n", " ")[:90])
        self.transcript.delete("1.0", "end")
        self.transcript.insert("1.0", text)
        if local_test:
            self.overlay.hide()
            self.processing = False
            self.set_status("Test completed", result.warning or "Your transcript is ready to copy. Try the global shortcut in another app.")
            return
        self.insert(result)

    def poll(self):
        if self.instance and self.instance.show_requested():
            self.show()
        while True:
            try:
                event, data = self.messages.get_nowait()
            except queue.Empty:
                break
            if event == "toggle":
                self.toggle(data)
            elif event == "hold":
                self.hold(data)
            elif event == "edit_hold":
                self.hold(data, True)
            elif event == "edit_toggle":
                self.toggle(data, True)
            elif event == "paste":
                self.paste_again()
            elif event == "shortcut_interference":
                self.cancel_modifier_hold()
            elif event == "hotkey_error":
                self.set_status("Shortcut unavailable", f"The {data} shortcut is in use. Change it in General settings.")
            elif event == "error":
                self.overlay.hide()
                self.local_test_active = False
                if self.setup_testing is not None:
                    self.setup_testing.set(data)
                self.set_status("Dictation failed", data)
                self.processing = False
                self.writer_target = None
                self.original_control = None
            elif event == "result":
                self.result(data)
            elif event == "run":
                try:
                    self.runlog.put(data)
                    self.refresh_runs()
                except (OSError, sqlite3.Error):
                    self.detail.set("Run history could not be saved locally.")
            elif event == "retry_result":
                try:
                    if any(run.id == data.id for run in self.runlog.items):
                        self.runlog.put(data)
                        self.refresh_runs()
                        self.last_text = data.text
                        self.transcript.delete("1.0", "end")
                        self.transcript.insert("1.0", data.text)
                        self.set_status("Retry complete", "Result is available through Paste Again.")
                except (OSError, sqlite3.Error):
                    self.set_status("Retry complete", "Unable to update the saved run.")
                self.processing = False
            elif event == "partial" and self.recorder is not None:
                self.detail.set(data[-240:])
            elif event == "models":
                group, available = data
                names = ("transcription_model", "realtime_model") if group == "speech" else (
                    "cleanup_model", "fallback_model", "context_model")
                for name in names:
                    self.model_widgets[name].configure(values=available)
                messagebox.showinfo("Notype", f"Provider connected. {len(available)} models available.")
            elif event == "models_error":
                messagebox.showerror("Notype", "Could not validate the provider. Check the API key and URL.")
            elif event == "playback_error":
                self.stop_playback()
                messagebox.showerror("Notype", "Could not play the retained recording.")
            elif event == "update":
                self.update_dialog(*data)
            elif event == "update_error":
                messagebox.showinfo("Notype", "A verified Windows update could not be downloaded. Visit the official releases page.")
            elif event == "downloaded_update":
                release, path = data
                if messagebox.askyesno("Notype", "The signed update is verified. Install it and restart Notype?"):
                    try:
                        install_download(path, release)
                        self.close()
                        return
                    except (OSError, ValueError):
                        messagebox.showerror("Notype", "The update could not be installed safely.")
            elif event == "show":
                self.show()
            elif event == "show_settings":
                self.show()
                self.tabs.select(self.general_page)
            elif event == "copy_latest":
                if self.last_text:
                    self.root.clipboard_clear()
                    self.root.clipboard_append(self.last_text)
            elif event == "quit":
                self.close()
                return
        self.check_hold()
        if self.recorder is not None and self.recorder.limited:
            self.finish()
        self.update_playback()
        if self.recorder is not None:
            self.overlay.draw(self.recorder, self.session[0])
        self.root.after(40, self.poll)

    def close(self):
        self.stop_playback()
        self.typewriter.close()
        self.clipboard.close()
        self.overlay.close()
        self.hotkey.close()
        self.tray.stop()
        self.audio_mute.end()
        if self.instance:
            self.instance.close()
        try:
            self.microphone.close()
        except sd.PortAudioError:
            pass
        self.root.destroy()


if __name__ == "__main__":
    if "--self-test" in sys.argv:
        import traceback
        from pathlib import Path
        from smoke import desktop_smoke
        log = os.environ.get("NOTYPE_SELF_TEST_LOG")
        try:
            desktop_smoke(Notype)
        except Exception:
            if log:
                Path(log).write_text(traceback.format_exc(), encoding="utf-8")
                sys.exit(1)
            raise
        if log:
            Path(log).write_text("Synthetic desktop smoke test passed.\n", encoding="utf-8")
        sys.exit(0)
    instance = SingleInstance()
    if instance.already_running:
        instance.close()
    else:
        register_fonts()
        window = tk.Tk()
        notype = Notype(window, instance)
        if "--background" in sys.argv:
            notype.hide()
        elif not notype.settings.completed_setup:
            window.after(80, lambda: setattr(notype, "onboarding", Onboarding(notype)))
        if notype.settings.auto_update_checks:
            window.after(1800, notype.check_update)
        if os.environ.pop("NOTYPE_UPDATE_FAILED", None):
            notype.detail.set("The previous update could not be installed. Your existing build is still available.")
        window.mainloop()
