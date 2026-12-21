"""Use the project's original icon, fonts and palette on the Windows desktop."""

import ctypes as ct
from ctypes import wintypes as wt

from PIL import Image

from letters import resource_path

CREAM = "#ece7dc"
INK = "#2a2825"
GREEN = "#034f46"


def register_fonts():
    gdi32 = ct.WinDLL("gdi32", use_last_error=True)
    gdi32.AddFontResourceExW.argtypes = [wt.LPCWSTR, wt.DWORD, ct.c_void_p]
    for path in resource_path("Fonts").glob("*.ttf"):
        gdi32.AddFontResourceExW(str(path), 0x10, None)  # FR_PRIVATE: this process only.


def app_icon():
    try:
        with Image.open(resource_path("AppIcon-Source.png")) as image:
            return image.convert("RGBA").resize((64, 64), Image.Resampling.LANCZOS)
    except OSError:
        return None
