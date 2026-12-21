"""First-run setup for the Windows equivalents of Notype's setup steps."""

import os
import queue
import threading
import tkinter as tk
from tkinter import ttk, messagebox
import webbrowser
import sounddevice as sd

from provider import ProviderError, models
from windows_input import Hotkey, get_shortcuts

STEPS = ("Welcome", "API key", "Microphone", "Text insertion", "Window context", "Hold to talk",
         "Tap to toggle", "Paste Again", "Edit Mode", "Vocabulary", "Launch at login",
         "Recording overlay", "Test dictation", "Ready")


class Onboarding:
    def __init__(self, app):
        self.app = app
        self.step = 0
        self.closed = False
        self.mic_capture = None
        self.responses = queue.Queue()
        self.window = tk.Toplevel(app.root)
        self.window.title("Welcome to Notype")
        self.window.geometry("800x520")
        self.window.minsize(650, 450)
        self.window.protocol("WM_DELETE_WINDOW", self.finish)
        self.window.transient(app.root)
        app.hotkey.close()
        self.checklist = tk.Listbox(self.window, width=24, relief="flat", background="#e4dfd4",
                                    foreground="#2a2825", font=("Figtree", 10), borderwidth=0,
                                    selectbackground="#034f46", selectforeground="white", exportselection=False)
        self.checklist.pack(side="left", fill="y", padx=(12, 0), pady=12)
        for number, name in enumerate(STEPS, 1):
            self.checklist.insert("end", f"{number:02d}   {name}")
        self.checklist.bind("<Button-1>", lambda _event: "break")
        right = ttk.Frame(self.window, padding=24)
        right.pack(side="left", fill="both", expand=True)
        self.content = ttk.Frame(right)
        self.content.pack(fill="both", expand=True)
        footer = ttk.Frame(right)
        footer.pack(fill="x", pady=(18, 0))
        ttk.Button(footer, text="Skip setup", command=self.finish).pack(side="left")
        self.next_button = ttk.Button(footer, text="Continue", command=self.next)
        self.next_button.pack(side="right")
        self.back_button = ttk.Button(footer, text="Back", command=self.back)
        self.back_button.pack(side="right", padx=8)
        self.render()
        self.poll_timer = self.window.after(100, self.poll)

    def label(self, text, title=False):
        ttk.Label(self.content, text=text, wraplength=470,
                  style="Title.TLabel" if title else "TLabel", justify="left").pack(anchor="w", pady=(0, 12))

    def check(self, text, name):
        ttk.Checkbutton(self.content, text=text, variable=self.app.options[name]).pack(anchor="w", pady=5)

    def entry(self, text, variable, secret=False):
        self.label(text)
        widget = ttk.Entry(self.content, textvariable=variable, show="•" if secret else "")
        widget.pack(fill="x", pady=(0, 10))

    def render(self):
        for child in self.content.winfo_children():
            child.destroy()
        self.checklist.selection_clear(0, "end")
        self.checklist.selection_set(self.step)
        self.checklist.see(self.step)
        self.back_button.configure(state="disabled" if self.step == 0 else "normal")
        self.next_button.configure(text="Finish" if self.step == len(STEPS) - 1 else "Continue")
        name = STEPS[self.step]
        self.label(name if self.step else "Notype", title=True)
        if name == "Welcome":
            self.label("Stop typing. Start talking.")
            self.label("Speak naturally, and Notype puts polished text into the application you are using. There is no Notype server or subscription.")
            self.label("Let's configure your microphone, AI providers and dictation shortcuts.")
        elif name == "API key":
            self.label("Get a free Groq API key, or use an OpenAI-compatible speech provider of your choice.")
            ttk.Button(self.content, text="Get a Groq key", command=lambda: webbrowser.open("https://console.groq.com/keys")).pack(anchor="w", pady=4)
            self.entry("Speech API key", self.app.keys[0], True)
            self.entry("Speech API base URL", self.app.options["transcription_url"])
            self.entry("Cleanup API base URL", self.app.options["cleanup_url"])
            ttk.Button(self.content, text="Validate speech provider", command=self.validate_key).pack(anchor="w")
            self.validation = ttk.Label(self.content, text="", wraplength=460)
            self.validation.pack(anchor="w", pady=6)
        elif name == "Microphone":
            self.label("Windows controls microphone access. Allow desktop applications to use your microphone in Settings.")
            ttk.Button(self.content, text="Open microphone privacy settings", command=lambda: os.startfile("ms-settings:privacy-microphone")).pack(anchor="w")
            devices = ["Default"]
            try:
                devices.extend(f"{index}: {device['name']}" for index, device in enumerate(sd.query_devices()) if device["max_input_channels"] > 0)
            except sd.PortAudioError:
                pass
            ttk.Combobox(self.content, textvariable=self.app.options["microphone"], values=devices, state="readonly").pack(fill="x", pady=8)
            ttk.Button(self.content, text="Test microphone (local only)", command=self.test_microphone).pack(anchor="w")
            self.mic_status = ttk.Label(self.content, text="")
            self.mic_status.pack(anchor="w", pady=5)
            self.label("The selected microphone can be changed from General settings at any time.")
        elif name == "Text insertion":
            self.label("Notype uses Windows Unicode input and UI Automation to deliver your text. Standard desktop applications work directly. For elevated or unsupported controls, use Paste Again or copy the transcript.")
            self.check("Keep dictation attached to the original field", "original_field")
        elif name == "Window context":
            self.label("Context can improve names and technical terms. You choose whether nearby text and screenshots may be sent to your configured model.")
            self.check("Allow nearby text context", "context")
            self.check("Allow active-window screenshots", "vision_context")
            self.check("Allow desktop screenshot fallback", "desktop_fallback")
        elif name in ("Hold to talk", "Tap to toggle", "Paste Again"):
            option = {"Hold to talk": "hold", "Tap to toggle": "toggle", "Paste Again": "paste"}[name]
            self.label({"hold": "Hold the shortcut while talking. Release it when you are done.",
                        "toggle": "Press once to start recording, and again to stop.",
                        "paste": "Send the most recent successful dictation again."}[option])
            self.entry("Shortcut (for example Ctrl+Alt+Space)", self.app.options[option])
            ttk.Button(self.content, text="Record shortcut", command=lambda: self.app.record_shortcut(option, self.window)).pack(anchor="w")
            if option == "hold":
                self.check("Double-tap the hold shortcut to lock recording", "double_tap")
        elif name == "Edit Mode":
            self.label("Highlight text and dictate a request such as 'make this shorter' to transform it.")
            self.check("Enable Edit Mode", "edit_mode")
            ttk.Combobox(self.content, textvariable=self.app.options["edit_style"], values=("Automatic", "Manual"),
                         state="readonly").pack(anchor="w", pady=6)
        elif name == "Vocabulary":
            self.label("Add names, abbreviations, and project-specific words that Notype should recognize.")
            self.vocabulary = tk.Text(self.content, height=8, wrap="word", font=("Figtree", 11))
            self.vocabulary.insert("1.0", self.app.vocabulary.get("1.0", "end-1c"))
            self.vocabulary.pack(fill="both", expand=True)
        elif name == "Launch at login":
            self.label("Keep Notype available in the Windows notification area when you sign in.")
            self.check("Launch Notype at sign-in", "launch_at_login")
        elif name == "Recording overlay":
            self.label("Choose the recording indicator that appears while dictating.")
            self.check("Show the recording overlay", "show_overlay")
            ttk.Combobox(self.content, textvariable=self.app.options["overlay_style"], values=("Pill", "Compact"),
                         state="readonly").pack(anchor="w", pady=8)
            self.check("Show recording timer", "show_timer")
        elif name == "Test dictation":
            self.label("Use your configured shortcut to dictate a short synthetic sentence. Your test result will appear here instead of being sent to another application.")
            self.label(f"Hold: {self.app.options['hold'].get()}   Toggle: {self.app.options['toggle'].get()}")
            self.test_result = tk.StringVar(value="Press Enable test to register your shortcuts.")
            ttk.Label(self.content, textvariable=self.test_result, wraplength=460).pack(anchor="w", pady=10)
            ttk.Button(self.content, text="Enable test", command=self.enable_test).pack(anchor="w")
        else:
            self.label("Your desk is ready.")
            self.label("Use your global shortcuts from any application, or open Letters to dictate into the typewriter.")

    def preserve_step(self):
        if self.mic_capture:
            messagebox.showinfo("Notype", "Wait for the local microphone test to finish.", parent=self.window)
            return False
        if STEPS[self.step] == "Vocabulary":
            self.app.vocabulary.delete("1.0", "end")
            self.app.vocabulary.insert("1.0", self.vocabulary.get("1.0", "end-1c"))
        if STEPS[self.step] == "Test dictation":
            if self.app.recorder or self.app.processing:
                messagebox.showinfo("Notype", "Finish your test recording before continuing.", parent=self.window)
                return False
            self.app.setup_testing = None
            self.app.hotkey.close()
        return True

    def test_microphone(self):
        if self.mic_capture:
            return
        try:
            self.mic_capture = self.app.microphone.start(self.app.options["microphone"].get())
            self.mic_status.configure(text="Testing microphone…")
            self.window.after(700, self.finish_microphone_test)
        except (sd.PortAudioError, ValueError):
            self.mic_status.configure(text="Could not open the selected microphone.")

    def finish_microphone_test(self):
        capture, self.mic_capture = self.mic_capture, None
        if capture:
            try:
                capture.stop()  # The test recording is discarded and is never uploaded.
                self.mic_status.configure(text="Microphone is available.")
            except sd.PortAudioError:
                self.mic_status.configure(text="Could not finish the microphone test.")

    def next(self):
        if not self.preserve_step():
            return
        if self.step == len(STEPS) - 1:
            self.finish()
        else:
            self.step += 1
            self.render()

    def back(self):
        if self.step and self.preserve_step():
            self.step -= 1
            self.render()

    def validate_key(self):
        key = self.app.keys[0].get().strip()
        base = self.app.options["transcription_url"].get()
        self.validation.configure(text="Checking provider…")
        def test():
            try:
                models(key, base)
                self.responses.put("Provider connection successful.")
            except (ProviderError, ValueError):
                self.responses.put("Could not validate the provider. Check the API key and URL.")
        threading.Thread(target=test, daemon=True).start()

    def poll(self):
        if self.closed:
            return
        try:
            message = self.responses.get_nowait()
            if STEPS[self.step] == "API key":
                self.validation.configure(text=message)
        except queue.Empty:
            pass
        self.poll_timer = self.window.after(100, self.poll)

    def enable_test(self):
        if not self.app.save():
            return
        self.app.hotkey.close()
        self.app.shortcuts = get_shortcuts(self.app.settings)
        self.app.hotkey = Hotkey(self.app.messages, self.app.shortcuts)
        self.app.setup_testing = self.test_result
        self.test_result.set("Start a dictation with your shortcut.")

    def finish(self):
        if self.closed or not self.preserve_step():
            return
        self.app.options["completed_setup"].set(True)
        if not self.app.save():
            self.app.options["completed_setup"].set(False)
            return
        self.app.hotkey.close()
        self.app.hotkey = Hotkey(self.app.messages, self.app.shortcuts)
        self.app.setup_testing = None
        self.closed = True
        if self.poll_timer:
            self.window.after_cancel(self.poll_timer)
        self.window.destroy()
        self.app.show()
