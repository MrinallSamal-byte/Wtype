"""Synthetic desktop and frozen-package smoke check without microphone or network."""

from pathlib import Path
import ctypes as ct
from ctypes import wintypes as wt
import sys
import tempfile
import tkinter as tk
from unittest.mock import patch

import history
import letters
import settings
from branding import app_icon, register_fonts
from letters import resource_path
from onboarding import Onboarding, STEPS


def desktop_smoke(app_class):
    import pycaw.pycaw
    import pythoncom
    import sounddevice
    import text_unidecode
    import uiautomation
    import websocket
    user32 = ct.WinDLL("user32", use_last_error=True)
    user32.CreateWindowExW.argtypes = [wt.DWORD, wt.LPCWSTR, wt.LPCWSTR, wt.DWORD, ct.c_int, ct.c_int,
                                      ct.c_int, ct.c_int, wt.HWND, wt.HMENU, wt.HINSTANCE, ct.c_void_p]
    user32.CreateWindowExW.restype = wt.HWND
    user32.DestroyWindow.argtypes = [wt.HWND]
    handle = user32.CreateWindowExW(0, "Edit", "Synthetic UI Automation fixture", 0x80000000,
                                   0, 0, 320, 100, None, None, None, None)
    assert handle
    try:
        control = uiautomation.ControlFromHandle(handle)
        assert control and control.GetRuntimeId() and not control.IsPassword
    finally:
        user32.DestroyWindow(handle)
    assert text_unidecode.unidecode("स")
    register_fonts()
    assert app_icon() is not None
    assert resource_path("Fonts/SpecialElite-Regular.ttf").is_file()
    with tempfile.TemporaryDirectory() as folder:
        directory = Path(folder)
        with (patch.object(settings, "FILE", directory / "settings.json"),
              patch.object(history, "DIRECTORY", directory),
              patch.object(letters, "DIRECTORY", directory),
              patch.object(settings.Settings, "load", return_value=settings.Settings(
                  hold="Ctrl+Alt+F24", toggle="Ctrl+Alt+F23", paste="Ctrl+Alt+F22",
                  alert_sounds=False, auto_update_checks=False)),
              patch.object(sys.modules[app_class.__module__], "load_keys", return_value=["", ""])):
            window = tk.Tk()
            window.withdraw()
            app = app_class(window)
            app.typewriter.sound.set(False)
            app.typewriter.new()
            app.typewriter.editor.insert("1.0", "Synthetic desktop test")
            app.typewriter.flush()
            assert app.typewriter.current.text == "Synthetic desktop test"
            assert app.typewriter.store.path.exists()
            assert app.clipboard.ole_ready
            pieces = letters.parse_composition('{"pieces":[{"type":"title","text":"Synthetic heading"},'
                                               '{"type":"table","columns":["Name"],"rows":[["Example"]]}]}')
            app.typewriter.insert_composition(pieces, "end-1c", "end-1c")
            app.typewriter.finish_feed()
            app.typewriter.flush()
            assert len(app.typewriter.current.blocks) == 2
            wizard = Onboarding(app)
            for step in range(1, len(STEPS)):
                wizard.step = step
                wizard.render()
            wizard.closed = True
            if wizard.poll_timer:
                wizard.window.after_cancel(wizard.poll_timer)
            wizard.window.destroy()
            failure = []
            def report_callback_exception(_type, error, _trace):
                failure.append(error)
                window.quit()
            window.report_callback_exception = report_callback_exception
            window.after(500, app.close)
            window.mainloop()
            if failure:
                raise failure[0]
