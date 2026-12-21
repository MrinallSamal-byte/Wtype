"""The local Typewriter letter library and paper editor."""

from dataclasses import asdict
from datetime import datetime
from pathlib import Path
import json
import random
import threading
from array import array
import math
import queue
import tkinter as tk
from tkinter import ttk, filedialog, messagebox
import winsound

from PIL import ImageTk
from PIL import ImageColor

from letters import (DEFAULT_STYLE, FLOWERS, FORMATS, INKS, LIMIT, MARGINS, PAPERS, STAMPS, SWIFT_EPOCH,
                     Letter, LetterStore, block_text, export_letter, render_letter, ribbon_color)
from provider import wav_bytes

PAPER = "#ece7dc"
GREEN = "#034f46"
FINISHES = {"Walnut": "#694a36", "Cherry": "#904e36", "Ebony": "#242422", "Cream enamel": "#e8e2d7",
            "Sea glass": "#8eb9ad", "Brass": "#c6a36b"}
RAILS = {"Chrome": "#a5a8a7", "Gunmetal": "#5e6264", "Brass": "#b39764"}


def typewriter_audio(bell=False):
    rate = 16000
    duration = 0.14 if bell else 0.032
    count = int(duration * rate)
    noise = random.Random(42)
    samples = array("h")
    for index in range(count):
        time = index / rate
        envelope = math.exp(-time * (28 if bell else 130))
        if bell:
            value = (math.sin(2 * math.pi * 1600 * time) + 0.35 * math.sin(2 * math.pi * 2810 * time)) * 2200
        else:
            value = (noise.uniform(-1, 1) + .5 * math.sin(2 * math.pi * 510 * time)) * 3500
        samples.append(int(value * envelope))
    return wav_bytes(samples.tobytes(), rate)


class TypewriterSounds:
    def __init__(self):
        self.queue = queue.Queue(maxsize=2)
        self.clack = typewriter_audio()
        self.bell = typewriter_audio(True)
        threading.Thread(target=self.play, daemon=True).start()

    def emit(self, bell=False):
        try:
            self.queue.put_nowait(self.bell if bell else self.clack)
        except queue.Full:
            pass

    def play(self):
        while True:
            data = self.queue.get()
            try:
                winsound.PlaySound(data, winsound.SND_MEMORY)
            except RuntimeError:
                pass


class TypewriterDesk:
    def __init__(self, parent, error):
        self.parent = parent
        self.error = error
        try:
            self.store = LetterStore()
        except (OSError, ValueError, TypeError, AttributeError):
            self.store = None
        self.current = None
        self.mini = None
        self.mini_editor = None
        self.mini_revision = 0
        self.mini_note = None
        self.sounds = TypewriterSounds()
        self.preferences_path = self.store.path.with_name("studio.json") if self.store else None
        try:
            prefs = json.loads(self.preferences_path.read_text(encoding="utf-8")) if self.preferences_path else {}
        except (OSError, ValueError):
            prefs = {}
        self.preferences = prefs if isinstance(prefs, dict) else {}
        self.loading = False
        self.pending = None
        self.feed = []
        self.feed_timer = None
        self.revision = 0
        self.block_tags = {}
        self.trash = tk.BooleanVar(value=False)
        self.query = tk.StringVar()
        self.correction = tk.StringVar(value=self.preferences.get("correction", "Erase"))
        self.lamp = tk.BooleanVar(value=self.preferences.get("lamp", False))
        self.machine_visible = tk.BooleanVar(value=self.preferences.get("machine", True))
        self.capsule = tk.StringVar(value=self.preferences.get("capsule", "Walnut"))
        self.rail = tk.StringVar(value=self.preferences.get("rail", "Chrome"))
        self.sound = tk.BooleanVar(value=self.preferences.get("sound", True))
        self.bell = tk.BooleanVar(value=self.preferences.get("bell", True))
        self.curved = tk.BooleanVar(value=self.preferences.get("curved", True))
        self.warmth = tk.DoubleVar(value=self.preferences.get("warmth", 0.6))
        self.intensity = tk.DoubleVar(value=self.preferences.get("intensity", 0.7))
        self.beam = tk.DoubleVar(value=self.preferences.get("beam", 0.55))
        self.count = tk.StringVar(value="0 / 3000")
        self.style_options = {}

        body = ttk.Frame(parent)
        body.pack(fill="both", expand=True)
        sidebar = ttk.Frame(body, padding=(0, 0, 12, 0))
        sidebar.pack(side="left", fill="y")
        ttk.Label(sidebar, text="YOUR LETTERS", font=("Courier New", 10, "bold")).pack(anchor="w", pady=(0, 7))
        ttk.Entry(sidebar, textvariable=self.query, width=22).pack(fill="x")
        self.query.trace_add("write", lambda *_: self.refresh())
        self.list = tk.Listbox(sidebar, width=25, font=("Courier New", 10), background=PAPER,
                               foreground="#2a2825", selectbackground=GREEN, relief="flat", borderwidth=0)
        self.list.pack(fill="both", expand=True, pady=8)
        self.list.bind("<<ListboxSelect>>", self.select)
        ttk.Button(sidebar, text="+ New letter", command=self.new).pack(fill="x", pady=(0, 4))
        ttk.Checkbutton(sidebar, text="Recently deleted", variable=self.trash, command=self.refresh).pack(anchor="w")
        ttk.Button(sidebar, text="Delete / restore", command=self.delete_restore).pack(fill="x", pady=(5, 0))

        paper = ttk.Frame(body)
        paper.pack(side="left", fill="both", expand=True)
        self.machine = tk.Canvas(paper, height=62, background=PAPER, highlightthickness=0)
        self.machine.pack(fill="x")
        self.machine.bind("<Configure>", self.draw_machine)
        self.editor = tk.Text(paper, wrap="word", undo=True, font=("Special Elite", 14), background=PAPER,
                              foreground=INKS["black"], insertbackground=GREEN, padx=30, pady=22,
                              relief="flat", borderwidth=0, spacing1=3, spacing3=4)
        self.editor.pack(fill="both", expand=True)
        self.editor.tag_configure("struck", overstrike=True)
        self.editor.bind("<<Modified>>", self.modified)
        self.editor.bind("<BackSpace>", self.backspace)
        self.editor.bind("<KeyPress>", lambda _event: self.finish_feed())
        self.editor.bind("<Button-1>", lambda _event: self.finish_feed())
        self.editor.bind("<KeyRelease>", self.key_release)
        self.editor.edit_modified(False)
        toolbar = ttk.Frame(paper)
        toolbar.pack(fill="x", pady=(4, 0))
        ttk.Label(toolbar, textvariable=self.count, font=("Courier New", 9)).pack(side="right")
        ttk.Button(toolbar, text="Style", command=self.style_dialog).pack(side="left")
        ttk.Button(toolbar, text="Share / export", command=self.export_menu).pack(side="left", padx=5)
        ttk.Button(toolbar, text="First line", command=self.first_line).pack(side="left")
        ttk.Button(toolbar, text="Mini", command=self.open_mini).pack(side="left", padx=5)
        self.refresh()
        if self.store and self.store.notes:
            active = next((note for note in self.store.notes if note.deletedAt is None), None)
            if active:
                self.open(active)
        if self.store is None:
            self.error("The existing Typewriter library could not be read. Export any new writing manually.")
        elif self.preferences.get("showWidget", False):
            self.parent.after(250, self.open_mini)

    def save_preferences(self):
        if not self.preferences_path:
            return
        self.preferences.update(correction=self.correction.get(), lamp=self.lamp.get(), machine=self.machine_visible.get(),
                                capsule=self.capsule.get(), rail=self.rail.get(), sound=self.sound.get(), bell=self.bell.get(),
                                curved=self.curved.get(), warmth=self.warmth.get(), intensity=self.intensity.get(),
                                beam=self.beam.get())
        try:
            self.preferences_path.parent.mkdir(parents=True, exist_ok=True)
            temporary = self.preferences_path.with_suffix(".tmp")
            temporary.write_text(json.dumps(self.preferences), encoding="utf-8")
            temporary.replace(self.preferences_path)
        except OSError:
            self.error("Could not save Typewriter studio preferences.")

    def key_release(self, event):
        self.draw_machine()
        if self.sound.get() and (self.current is None or self.current.soundOn):
            if event.keysym == "Return" and self.bell.get():
                self.sounds.emit(True)
            elif event.char and event.char.isprintable():
                self.sounds.emit()

    def focused_editor(self):
        for editor in (self.editor, self.mini_editor):
            if editor is not None and editor.winfo_exists() and editor.focus_displayof() == editor:
                return editor
        return None

    def open_mini(self):
        if self.mini is not None:
            self.mini.lift()
            self.mini_editor.focus_set()
            return
        if not self.store:
            return
        try:
            identifier = self.preferences.get("quickID")
            self.mini_note = next((note for note in self.store.notes if note.id == identifier and note.deletedAt is None), None)
            if not self.mini_note:
                self.mini_note = self.store.new()
                self.mini_note.flower = "yellow"
                self.store.update(self.mini_note)
                self.preferences["quickID"] = self.mini_note.id
                self.save_preferences()
            self.mini = tk.Toplevel(self.parent)
            self.mini.title("Notype — Mini typewriter")
            self.mini.geometry("390x240")
            self.mini.attributes("-topmost", True)
            self.mini.configure(background=PAPER)
            self.mini.protocol("WM_DELETE_WINDOW", self.close_mini)
            ttk.Label(self.mini, text="notype  ·  quick letter", font=("Special Elite", 12)).pack(pady=(9, 4))
            self.mini_editor = tk.Text(self.mini, font=("Special Elite", 13), wrap="word", undo=True,
                                       background=PAPER, foreground=INKS["black"], padx=14, pady=12, relief="flat")
            self.mini_editor.insert("1.0", self.mini_note.text)
            self.mini_editor.edit_modified(False)
            self.mini_editor.pack(fill="both", expand=True, padx=8, pady=(0, 8))
            self.mini_editor.bind("<<Modified>>", self.mini_modified)
            self.mini_editor.focus_set()
            self.preferences["showWidget"] = True
            self.save_preferences()
            self.refresh()
        except OSError:
            self.error("Could not open the quick letter.")

    def mini_modified(self, _event):
        if not self.mini_editor or not self.mini_editor.edit_modified():
            return
        self.mini_editor.edit_modified(False)
        self.mini_revision += 1
        self.flush_mini()

    def flush_mini(self):
        if not self.mini_editor or not self.mini_note:
            return
        text = self.mini_editor.get("1.0", "end-1c")
        if len(text) > LIMIT:
            self.mini_editor.delete(f"1.0 + {LIMIT} chars", "end-1c")
            self.mini_editor.edit_modified(False)
            text = text[:LIMIT]
        if self.mini_note.text != text:
            self.mini_note.glyphs = [{"text": character, "struck": False, "jitter": 0} for character in text]
            self.mini_note.blocks = []
            if self.store:
                self.store.update(self.mini_note)
            if self.current is self.mini_note:
                self.open(self.current)
            self.refresh()

    def close_mini(self, preserve=False):
        self.flush_mini()
        if self.mini:
            self.mini.destroy()
        self.mini = self.mini_editor = self.mini_note = None
        if not preserve:
            self.preferences["showWidget"] = False
            self.save_preferences()

    def close(self):
        self.flush()
        self.close_mini(preserve=True)
        self.save_preferences()

    def refresh(self):
        query = self.query.get().casefold()
        notes = self.store.notes if self.store else ([self.current] if self.current else [])
        self.filtered = [note for note in notes if (note.deletedAt is not None) == self.trash.get()
                         and query in note.text.casefold()]
        self.list.delete(0, "end")
        self.rows = []
        month = None
        for note in self.filtered:
            date = datetime.fromtimestamp((note.deletedAt if self.trash.get() else note.updatedAt) + SWIFT_EPOCH)
            group = date.strftime("%B %Y")
            if group != month:
                self.list.insert("end", group.upper())
                self.list.itemconfigure("end", foreground="#81796d", selectbackground=PAPER)
                self.rows.append(None)
                month = group
            flower = "✳ " if note.flower != "none" else "  "
            self.list.insert("end", flower + note.title)
            self.rows.append(note)
            if note.flower != "none":
                self.list.itemconfigure("end", foreground=note.flower if note.flower != "yellow" else "#ad861c")
        if self.current is not None and self.current in self.rows:
            self.list.selection_set(self.rows.index(self.current))

    def select(self, _event):
        selected = self.list.curselection()
        if selected:
            note = self.rows[selected[0]]
            if note is None:
                return
            if note is not self.current:
                self.flush()
                self.open(note)

    def open(self, note):
        self.finish_feed()
        self.loading = True
        self.current = note
        self.revision += 1
        self.editor.configure(state="normal")
        self.editor.delete("1.0", "end")
        self.block_tags.clear()
        blocks = {block["id"]: block for block in note.blocks}
        for glyph in note.glyphs:
            if glyph.get("block") in blocks:
                self.add_block(blocks[glyph["block"]], "end-1c")
            else:
                self.editor.insert("end-1c", glyph.get("text", ""), ("struck",) if glyph.get("struck") else ())
        self.editor.edit_reset()
        self.editor.edit_modified(False)
        self.editor.mark_set("insert", "end-1c")
        self.editor.configure(state="disabled" if note.deletedAt is not None else "normal")
        self.loading = False
        self.apply_style()
        self.refresh()

    def new(self):
        self.flush()
        try:
            note = self.store.new(self.preferences.get("defaultStyle")) if self.store else Letter()
            self.trash.set(False)
            self.open(note)
            self.editor.focus_set()
        except OSError:
            self.error("Could not create a local letter.")

    def delete_restore(self):
        if not self.current or not self.store:
            return
        self.flush()
        try:
            if self.current.deletedAt is not None:
                if messagebox.askyesno("Notype", "Restore this letter to your library?"):
                    self.store.restore(self.current)
                    self.trash.set(False)
                    self.open(self.current)
                elif messagebox.askyesno("Notype", "Permanently delete this letter?"):
                    self.store.purge(self.current)
                    self.current = None
            elif messagebox.askyesno("Notype", "Move this letter to Recently Deleted?"):
                self.store.delete(self.current)
                self.current = None
            if self.current is None:
                active = next((note for note in self.store.notes if note.deletedAt is None), None)
                if active:
                    self.open(active)
                else:
                    self.loading = True
                    self.editor.configure(state="normal")
                    self.editor.delete("1.0", "end")
                    self.editor.edit_modified(False)
                    self.loading = False
            self.refresh()
        except OSError:
            self.error("Could not update the library.")

    def modified(self, _event):
        if self.loading or not self.editor.edit_modified():
            return
        self.editor.edit_modified(False)
        self.revision += 1
        if self.pending:
            self.parent.after_cancel(self.pending)
        self.pending = self.parent.after(300, self.flush)

    def add_block(self, block, position):
        identifier = "block_" + block["id"]
        self.block_tags[identifier] = block
        font_size = 14 if block["kind"] == "title" else 11
        self.editor.tag_configure(identifier, font=("Courier New", font_size, "bold" if block["kind"] == "title" else "normal"),
                                  spacing1=7, spacing3=7)
        self.editor.insert(position, block_text(block), (identifier,))

    def insert_composition(self, pieces, start, end, editor=None):
        if editor is self.mini_editor and editor is not None:
            editor.delete(start, end)
            editor.insert(start, "\n\n".join(block_text(piece) for piece in pieces))
            self.flush_mini()
            return True
        if self.editor.cget("state") == "disabled":
            return False
        self.finish_feed()
        self.editor.edit_separator()
        self.editor.delete(start, end)
        self.editor.mark_set("insert", start)
        for index, piece in enumerate(pieces):
            if index:
                self.feed.append(("text", "\n\n"))
            if piece["kind"] == "text":
                text = piece["text"]
                self.feed.extend(("text", text[offset:offset + 4]) for offset in range(0, len(text), 4))
            else:
                self.feed.append(("block", piece))
        self.feed_next()
        return True

    def apply_feed(self, action):
        kind, data = action
        if kind == "text":
            self.editor.insert("insert", data)
        else:
            self.add_block(data, "insert")

    def feed_next(self):
        self.feed_timer = None
        if not self.feed:
            self.editor.edit_separator()
            self.flush()
            return
        self.apply_feed(self.feed.pop(0))
        self.editor.see("insert")
        self.draw_machine()
        if self.sound.get() and (self.current is None or self.current.soundOn):
            self.sounds.emit()
        self.feed_timer = self.parent.after(24, self.feed_next)

    def finish_feed(self):
        if self.feed_timer is not None:
            self.parent.after_cancel(self.feed_timer)
            self.feed_timer = None
        if self.feed:
            for action in self.feed:
                self.apply_feed(action)
            self.feed.clear()
            self.editor.edit_separator()

    def editor_glyphs(self):
        text = self.editor.get("1.0", "end-1c")
        blocks = {}
        strikes = set()
        for tag in self.editor.tag_names():
            if tag != "struck" and tag not in self.block_tags:
                continue
            ranges = self.editor.tag_ranges(tag)
            for start, end in zip(ranges[::2], ranges[1::2]):
                begin = len(self.editor.get("1.0", start))
                finish = begin + len(self.editor.get(start, end))
                if tag == "struck":
                    strikes.update(range(begin, finish))
                elif text[begin:finish] == block_text(self.block_tags[tag]):
                    blocks[begin] = (finish, self.block_tags[tag])
        glyphs, attached = [], []
        position, count = 0, 0
        while position < len(text):
            if text[position] != "\n" and count >= LIMIT:
                break
            if position in blocks:
                finish, block = blocks[position]
                glyphs.append({"text": "\ufffc", "struck": False, "jitter": 0, "block": block["id"]})
                attached.append(block)
                count += 1
                position = finish
                continue
            character = text[position]
            prior = self.current.glyphs[len(glyphs)] if self.current and len(glyphs) < len(self.current.glyphs) else {}
            jitter = prior.get("jitter", 0) if prior.get("text") == character else random.choice((-1, 0, 1))
            glyphs.append({"text": character, "struck": position in strikes, "jitter": 0 if character == "\n" else jitter})
            count += character != "\n"
            position += 1
        return glyphs, attached, position, count

    def flush(self):
        self.finish_feed()
        if self.pending:
            self.parent.after_cancel(self.pending)
            self.pending = None
        if self.loading or self.editor.cget("state") == "disabled":
            return
        glyphs, blocks, position, count = self.editor_glyphs()
        if self.current is None and not glyphs:
            return
        try:
            if self.current is None:
                self.current = self.store.new() if self.store else Letter()
            if position < len(self.editor.get("1.0", "end-1c")):
                self.loading = True
                self.editor.delete(f"1.0 + {position} chars", "end-1c")
                self.editor.edit_modified(False)
                self.loading = False
            changed = glyphs != self.current.glyphs or blocks != self.current.blocks
            self.current.glyphs, self.current.blocks = glyphs, blocks
            self.count.set(f"{count} / {LIMIT}")
            if changed and self.store:
                self.store.update(self.current)
            self.refresh()
        except OSError:
            self.error("Could not autosave the letter. Export a copy before closing.")

    def backspace(self, _event):
        self.finish_feed()
        if self.correction.get() != "Strike through" or self.editor.tag_ranges("sel"):
            return None
        if self.editor.compare("insert", "==", "1.0"):
            return "break"
        position = self.editor.index("insert -1c")
        while self.editor.compare(position, ">=", "1.0"):
            char = self.editor.get(position, f"{position}+1c")
            if not char:
                return "break"
            if "struck" not in self.editor.tag_names(position):
                if char in (" ", "\n"):
                    self.editor.delete(position, f"{position}+1c")
                else:
                    self.editor.tag_add("struck", position, f"{position}+1c")
                    self.editor.edit_modified(True)
                return "break"
            if position == "1.0":
                break
            position = self.editor.index(f"{position}-1c")
        return "break"

    def apply_style(self):
        style = self.current.style if self.current else DEFAULT_STYLE
        paper = PAPERS.get(style["paper"], PAPER)
        ink = ribbon_color(style)
        if self.lamp.get():
            base = ImageColor.getrgb(paper)
            warmth = self.warmth.get()
            intensity = self.intensity.get() * .22
            light = (255, int(254 - 55 * warmth), int(245 - 105 * warmth))
            paper = "#" + "".join(f"{int(a * (1 - intensity) + b * intensity):02x}" for a, b in zip(base, light))
        self.editor.configure(background=paper, foreground=ink, font=("Special Elite", int(12 * style["scale"] / 100)),
                              padx=int(180 * MARGINS.get(style["margin"], 0.16)))
        self.machine.configure(background="#bd9570" if self.lamp.get() else paper)
        self.draw_machine()
        self.count.set(f"{self.current.character_count if self.current else 0} / {LIMIT}")

    def draw_machine(self, _event=None):
        canvas = self.machine
        canvas.delete("all")
        if not self.machine_visible.get():
            return
        width = max(200, canvas.winfo_width())
        rail = RAILS.get(self.rail.get(), "#a5a8a7")
        finish = FINISHES.get(self.capsule.get(), "#694a36")
        if self.lamp.get():
            beam_width = width * (.25 + .6 * self.beam.get())
            canvas.create_oval((width - beam_width) / 2, -70, (width + beam_width) / 2, 48,
                               fill="#e4c395", outline="")
        if self.curved.get():
            canvas.create_oval(0, 20, width, 76, fill="#c7bdac", outline="")
        canvas.create_rectangle(0, 26, width, 42, fill="#5a5750", outline="")
        canvas.create_rectangle(0, 28, width, 38, fill=rail, outline="")
        canvas.create_line(0, 29, width, 29, fill="#f2f2e9", width=2)
        canvas.create_line(0, 38, width, 38, fill="#4a4841", width=2)
        typed_count = len(self.editor.get("1.0", "end-1c")) if hasattr(self, "editor") else 0
        center = min(width - 45, max(45, 45 + (typed_count % 50) * (width - 90) / 50))
        canvas.create_oval(center - 36, 11, center + 36, 47, fill=finish, outline="#3d352b", width=2)
        canvas.create_text(center, 28, text="notype", fill="#f4efe5", font=("Courier New", 9, "bold"))
        canvas.create_oval(center + 24, 23, center + 29, 28, fill="#66b99f", outline="")

    def style_dialog(self):
        if self.current is None:
            self.new()
        if self.current is None:
            return
        dialog = tk.Toplevel(self.parent)
        dialog.title("Letter settings")
        dialog.transient(self.parent.winfo_toplevel())
        frame = ttk.Frame(dialog, padding=16)
        frame.pack(fill="both", expand=True)
        variables = {}
        options = {"paper": tuple(PAPERS), "ink": tuple(INKS), "ribbon": ("fresh", "seasoned", "worn", "clean"),
                   "scale": (100, 125, 150), "margin": tuple(MARGINS), "format": tuple(FORMATS),
                   "flower": FLOWERS, "stamp": STAMPS}
        for name, values in options.items():
            row = ttk.Frame(frame)
            row.pack(fill="x", pady=3)
            default = getattr(self.current, name) if name in ("format", "flower", "stamp") else self.current.style[name]
            variable = tk.StringVar(value=default)
            variables[name] = variable
            ttk.Label(row, text=name.title()).pack(side="left")
            ttk.Combobox(row, textvariable=variable, values=values, state="readonly", width=18).pack(side="right")
        for label, variable, values in (("Correction", self.correction, ("Erase", "Strike through")),
                                        ("Capsule", self.capsule, tuple(FINISHES)), ("Rail", self.rail, tuple(RAILS))):
            row = ttk.Frame(frame)
            row.pack(fill="x", pady=3)
            ttk.Label(row, text=label).pack(side="left")
            ttk.Combobox(row, textvariable=variable, values=values, state="readonly", width=18).pack(side="right")
        margin_rule = tk.BooleanVar(value=self.current.style["printedMargin"])
        use_default = tk.BooleanVar(value=False)
        ttk.Checkbutton(frame, text="Printed margin", variable=margin_rule).pack(anchor="w")
        ttk.Checkbutton(frame, text="Use this style for new letters", variable=use_default).pack(anchor="w")
        ttk.Checkbutton(frame, text="Desk lamp", variable=self.lamp).pack(anchor="w")
        ttk.Checkbutton(frame, text="Show typewriter machine", variable=self.machine_visible).pack(anchor="w")
        ttk.Checkbutton(frame, text="Curved paper", variable=self.curved).pack(anchor="w")
        ttk.Checkbutton(frame, text="Typewriter sounds", variable=self.sound).pack(anchor="w")
        ttk.Checkbutton(frame, text="Carriage bell", variable=self.bell).pack(anchor="w")
        sound_on = tk.BooleanVar(value=self.current.soundOn)
        ttk.Checkbutton(frame, text="Sound on this letter", variable=sound_on).pack(anchor="w")
        for label, variable in (("Lamp warmth", self.warmth), ("Lamp intensity", self.intensity), ("Lamp beam", self.beam)):
            row = ttk.Frame(frame)
            row.pack(fill="x")
            ttk.Label(row, text=label).pack(side="left")
            ttk.Scale(row, from_=0, to=1, variable=variable, orient="horizontal").pack(side="right", fill="x", expand=True)
        def apply():
            for name, variable in variables.items():
                value = int(variable.get()) if name == "scale" else variable.get()
                if name in ("format", "flower", "stamp"):
                    setattr(self.current, name, value)
                else:
                    self.current.style[name] = value
            self.current.style["printedMargin"] = margin_rule.get()
            self.current.soundOn = sound_on.get()
            if use_default.get():
                self.preferences["defaultStyle"] = self.current.style.copy()
            if self.store:
                self.store.update(self.current)
            self.apply_style()
            self.save_preferences()
            self.refresh()
            dialog.destroy()
        ttk.Button(frame, text="Apply", command=apply).pack(anchor="e", pady=(12, 0))

    def first_line(self):
        lines = ("Dear future me,", "It started with a sound.", "Here is what I know so far:",
                 "Things I want to remember about today:", "Hello from my desk.", "Before I forget,")
        if self.editor.cget("state") == "normal":
            self.editor.insert("insert", random.choice(lines) + "\n\n")
            self.editor.focus_set()

    def export_menu(self):
        self.flush()
        menu = tk.Menu(self.parent, tearoff=False)
        menu.add_command(label="Copy letter", command=self.copy)
        menu.add_command(label="Preview letter", command=self.preview)
        menu.add_command(label="Export plain text…", command=lambda: self.export(".txt"))
        menu.add_command(label="Export PDF…", command=lambda: self.export(".pdf"))
        menu.add_command(label="Export image…", command=lambda: self.export(".png"))
        menu.add_command(label="Export story image…", command=lambda: self.export(".png", True))
        menu.add_separator()
        menu.add_command(label="Back up all letters…", command=self.backup)
        menu.add_command(label="Import letters or text…", command=self.import_file)
        menu.tk_popup(self.parent.winfo_pointerx(), self.parent.winfo_pointery())

    def preview(self):
        if not self.current:
            return
        try:
            image = render_letter(self.current)[0]
            image.thumbnail((540, 760))
            window = tk.Toplevel(self.parent)
            window.title(self.current.title)
            photo = ImageTk.PhotoImage(image)
            label = tk.Label(window, image=photo, background=PAPER)
            label.image = photo
            label.pack()
        except (OSError, ValueError):
            self.error("Could not render this letter.")

    def copy(self):
        if self.current:
            self.parent.clipboard_clear()
            self.parent.clipboard_append(self.current.text)

    def export(self, suffix, story=False):
        if not self.current:
            return
        path = filedialog.asksaveasfilename(defaultextension=suffix, initialfile="Letter" + suffix)
        if path:
            try:
                if suffix == ".txt":
                    Path(path).write_text(self.current.text, encoding="utf-8")
                else:
                    export_letter(self.current, path, story)
            except (OSError, ValueError):
                self.error("Could not export the letter.")

    def backup(self):
        if not self.store:
            return
        path = filedialog.asksaveasfilename(defaultextension=".json", initialfile="Notype-Letters.json")
        if path:
            try:
                Path(path).write_text(json.dumps([asdict(note) for note in self.store.notes], ensure_ascii=False), encoding="utf-8")
            except OSError:
                self.error("Could not back up the library.")

    def import_file(self):
        path = filedialog.askopenfilename(filetypes=[("Notype letters and text", "*.json *.txt"), ("All files", "*.*")])
        if not path:
            return
        try:
            if Path(path).suffix.lower() == ".json" and self.store:
                incoming = [Letter.from_data(item) for item in json.loads(Path(path).read_text(encoding="utf-8"))]
                known = {note.id: note for note in self.store.notes}
                for note in incoming:
                    if note.id not in known or known[note.id].updatedAt < note.updatedAt:
                        known[note.id] = note
                self.store.notes = sorted(known.values(), key=lambda note: note.updatedAt, reverse=True)
                self.store.save()
                self.refresh()
            else:
                self.new()
                self.editor.insert("1.0", Path(path).read_text(encoding="utf-8"))
                self.flush()
        except (OSError, ValueError, TypeError, AttributeError):
            self.error("Could not import the selected file.")
