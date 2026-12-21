"""Local shortcut capture while the global shortcut service is suspended."""

import tkinter as tk
from tkinter import ttk

from windows_input import Shortcut

MODIFIERS = {"Control_L": "Left Ctrl", "Control_R": "Right Ctrl", "Shift_L": "Left Shift", "Shift_R": "Right Shift",
             "Alt_L": "Left Alt", "Alt_R": "Right Alt", "Super_L": "Left Win", "Super_R": "Right Win",
             "Win_L": "Left Win", "Win_R": "Right Win"}
SPECIAL = {"space": "Space", "Return": "Enter", "Tab": "Tab"}


class ShortcutCapture:
    def __init__(self, parent, variable, on_close):
        self.variable = variable
        self.on_close = on_close
        self.down = set()
        self.seen = set()
        self.primary = None
        self.candidate = tk.StringVar(value=variable.get())
        self.distinguish = tk.BooleanVar(value=False)
        self.window = tk.Toplevel(parent)
        self.window.title("Record shortcut")
        self.window.transient(parent)
        self.window.protocol("WM_DELETE_WINDOW", self.close)
        self.window.grab_set()
        self.window.resizable(False, False)
        frame = ttk.Frame(self.window, padding=24)
        frame.pack(fill="both", expand=True)
        ttk.Label(frame, text="Press the keys for the shortcut, then release them.", wraplength=330).pack(anchor="w")
        ttk.Label(frame, textvariable=self.candidate, style="Status.TLabel").pack(pady=22)
        ttk.Checkbutton(frame, text="Distinguish left and right modifiers", variable=self.distinguish).pack(anchor="w")
        buttons = ttk.Frame(frame)
        buttons.pack(fill="x", pady=(18, 0))
        ttk.Button(buttons, text="Disable", command=self.disable).pack(side="left")
        ttk.Button(buttons, text="Cancel", command=self.close).pack(side="right")
        ttk.Button(buttons, text="Use shortcut", command=self.accept).pack(side="right", padx=6)
        self.window.bind("<KeyPress>", self.press)
        self.window.bind("<KeyRelease>", self.release)
        self.window.focus_force()

    def display(self):
        modifiers = sorted(self.seen, key=lambda name: (name.split()[-1], name))
        if self.primary and not self.distinguish.get():
            modifiers = list(dict.fromkeys(name.split()[-1] for name in modifiers))
        parts = modifiers + ([self.primary] if self.primary else [])
        candidate = "+".join(parts)
        try:
            if candidate and Shortcut.parse(candidate):
                self.candidate.set(candidate)
        except ValueError:
            pass

    def press(self, event):
        if event.keysym == "Escape":
            self.close()
            return "break"
        if not self.down:
            self.seen.clear()
            self.primary = None
        if event.keysym in MODIFIERS:
            self.down.add(event.keysym)
            self.seen.add(MODIFIERS[event.keysym])
            self.display()
        else:
            name = SPECIAL.get(event.keysym, event.keysym.upper())
            if len(name) == 1 and name.isalnum() or name in SPECIAL.values() or name.startswith("F"):
                self.primary = name
                self.down.add(event.keysym)
                self.display()
        return "break"

    def release(self, event):
        self.down.discard(event.keysym)
        return "break"

    def accept(self):
        self.variable.set(self.candidate.get())
        self.close()

    def disable(self):
        self.variable.set("Disabled")
        self.close()

    def close(self):
        self.window.destroy()
        self.on_close()
