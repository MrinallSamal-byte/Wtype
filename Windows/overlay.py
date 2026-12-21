"""Non-activating, click-through Windows recording overlay."""

import ctypes as ct
from ctypes import wintypes as wt
import math
import os
import time

from PIL import Image, ImageDraw, ImageFont

from letters import resource_path
from windows_input import user32, kernel32

gdi32 = ct.WinDLL("gdi32", use_last_error=True)
WNDPROC = ct.WINFUNCTYPE(ct.c_ssize_t, wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM)


class MonitorInfo(ct.Structure):
    _fields_ = [("size", wt.DWORD), ("monitor", wt.RECT), ("work", wt.RECT), ("flags", wt.DWORD)]


class ExtendedMonitorInfo(ct.Structure):
    _fields_ = MonitorInfo._fields_ + [("device", wt.WCHAR * 32)]


class WindowClass(ct.Structure):
    _fields_ = [("style", wt.UINT), ("procedure", WNDPROC), ("class_extra", ct.c_int), ("window_extra", ct.c_int),
                ("instance", wt.HINSTANCE), ("icon", wt.HANDLE), ("cursor", wt.HANDLE), ("brush", wt.HANDLE),
                ("menu", wt.LPCWSTR), ("name", wt.LPCWSTR)]


class BitmapHeader(ct.Structure):
    _fields_ = [("size", wt.DWORD), ("width", wt.LONG), ("height", wt.LONG), ("planes", wt.WORD),
                ("bits", wt.WORD), ("compression", wt.DWORD), ("image_size", wt.DWORD),
                ("x_resolution", wt.LONG), ("y_resolution", wt.LONG), ("colors", wt.DWORD), ("important", wt.DWORD)]


class BitmapInfo(ct.Structure):
    _fields_ = [("header", BitmapHeader), ("colors", wt.DWORD * 1)]


class Blend(ct.Structure):
    _fields_ = [("operation", wt.BYTE), ("flags", wt.BYTE), ("opacity", wt.BYTE), ("alpha_format", wt.BYTE)]


user32.MonitorFromWindow.argtypes = [wt.HWND, wt.DWORD]
user32.MonitorFromWindow.restype = wt.HANDLE
user32.GetMonitorInfoW.argtypes = [wt.HANDLE, ct.POINTER(MonitorInfo)]
user32.GetMonitorInfoW.restype = wt.BOOL
user32.RegisterClassW.argtypes = [ct.POINTER(WindowClass)]
user32.RegisterClassW.restype = wt.ATOM
user32.UnregisterClassW.argtypes = [wt.LPCWSTR, wt.HINSTANCE]
user32.CreateWindowExW.argtypes = [wt.DWORD, wt.LPCWSTR, wt.LPCWSTR, wt.DWORD, ct.c_int, ct.c_int, ct.c_int, ct.c_int,
                                  wt.HWND, wt.HMENU, wt.HINSTANCE, ct.c_void_p]
user32.CreateWindowExW.restype = wt.HWND
user32.DestroyWindow.argtypes = [wt.HWND]
user32.DefWindowProcW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
user32.DefWindowProcW.restype = ct.c_ssize_t
user32.GetDC.argtypes = [wt.HWND]
user32.GetDC.restype = wt.HDC
user32.ReleaseDC.argtypes = [wt.HWND, wt.HDC]
user32.SetWindowPos.argtypes = [wt.HWND, wt.HWND, ct.c_int, ct.c_int, ct.c_int, ct.c_int, wt.UINT]
user32.SetWindowPos.restype = wt.BOOL
user32.UpdateLayeredWindow.argtypes = [wt.HWND, wt.HDC, ct.POINTER(wt.POINT), ct.POINTER(wt.SIZE), wt.HDC,
                                       ct.POINTER(wt.POINT), wt.DWORD, ct.POINTER(Blend), wt.DWORD]
user32.UpdateLayeredWindow.restype = wt.BOOL
gdi32.CreateCompatibleDC.argtypes = [wt.HDC]
gdi32.CreateCompatibleDC.restype = wt.HDC
gdi32.DeleteDC.argtypes = [wt.HDC]
gdi32.CreateDIBSection.argtypes = [wt.HDC, ct.POINTER(BitmapInfo), wt.UINT, ct.POINTER(ct.c_void_p), wt.HANDLE, wt.DWORD]
gdi32.CreateDIBSection.restype = wt.HANDLE
gdi32.SelectObject.argtypes = [wt.HDC, wt.HANDLE]
gdi32.SelectObject.restype = wt.HANDLE
gdi32.DeleteObject.argtypes = [wt.HANDLE]


def monitors():
    available = {}
    callback_type = ct.WINFUNCTYPE(wt.BOOL, wt.HANDLE, wt.HDC, ct.POINTER(wt.RECT), wt.LPARAM)

    @callback_type
    def visit(handle, _dc, _rect, _data):
        info = ExtendedMonitorInfo(size=ct.sizeof(ExtendedMonitorInfo))
        if user32.GetMonitorInfoW(handle, ct.cast(ct.byref(info), ct.POINTER(MonitorInfo))):
            name = info.device.rsplit("\\", 1)[-1].replace("DISPLAY", "Display ")
            available[name] = handle
        return True

    user32.EnumDisplayMonitors.argtypes = [wt.HDC, ct.POINTER(wt.RECT), callback_type, wt.LPARAM]
    user32.EnumDisplayMonitors(None, None, visit, 0)
    return available


class RecordingOverlay:
    def __init__(self, _root):
        self.visible = False
        self.width, self.height = 240, 44
        self.x = self.y = 0
        self.instance = kernel32.GetModuleHandleW(None)
        self.name = f"NotypeRecordingOverlay{os.getpid()}_{id(self):x}"
        self.procedure = WNDPROC(self.window_proc)
        window_class = WindowClass(procedure=self.procedure, instance=self.instance, name=self.name)
        self.registered = bool(user32.RegisterClassW(ct.byref(window_class)))
        self.handle = None
        if self.registered:
            # Layered, topmost, transparent to mouse input and never activating.
            styles = 0x00080000 | 0x08000000 | 0x00000080 | 0x00000020 | 0x00000008
            self.handle = user32.CreateWindowExW(styles, self.name, "Notype recording", 0x80000000,
                                                 0, 0, self.width, self.height, None, None, self.instance, None)
        try:
            self.font = ImageFont.truetype(str(resource_path("Fonts/Figtree.ttf")), 12)
        except OSError:
            self.font = ImageFont.load_default()

    @staticmethod
    def window_proc(handle, message, wparam, lparam):
        if message == 0x0084:  # WM_NCHITTEST: ignore hit tests.
            return -1
        if message == 0x0021:  # WM_MOUSEACTIVATE: never take the foreground.
            return 3
        return user32.DefWindowProcW(handle, message, wparam, lparam)

    def show(self, target, settings):
        if not settings.show_overlay or not self.handle:
            return
        compact = settings.overlay_style == "Compact"
        self.width, self.height = (150, 30) if compact else (240, 44)
        window = target[0] if target and settings.overlay_display != "Primary display" else None
        monitor = monitors().get(settings.overlay_display) or user32.MonitorFromWindow(window, 1 if window is None else 2)
        info = MonitorInfo(size=ct.sizeof(MonitorInfo))
        if not user32.GetMonitorInfoW(monitor, ct.byref(info)):
            return
        self.x = (info.work.left + info.work.right - self.width) // 2
        self.y = info.work.bottom - self.height - 16
        self.visible = True

    def draw(self, capture, settings, processing=False):
        if not self.visible or not self.handle:
            return
        image = Image.new("RGBA", (self.width, self.height))
        draw = ImageDraw.Draw(image)
        draw.rounded_rectangle((0, 0, self.width - 1, self.height - 1), radius=self.height // 2, fill="#242522")
        center = self.height / 2
        draw.ellipse((11, center - 4, 19, center + 4), fill="#e26a65" if not processing else "#dfb258")
        if processing:
            draw.text((self.width / 2 + 5, center), "Processing…", fill="white", font=self.font, anchor="mm")
        else:
            elapsed = int(time.monotonic() - capture.started)
            bars = 11 if settings.show_timer else 15
            for index in range(bars):
                x = 28 + 6 * index
                height = 5 + capture.level * (self.height - 13) * (.4 + .6 * math.sin(index * 1.7 + elapsed) ** 2)
                draw.rounded_rectangle((x - 1, center - height / 2, x + 1, center + height / 2), radius=1, fill="#e5e7df")
            if settings.show_timer:
                draw.text((self.width - 12, center), f"{elapsed // 60}:{elapsed % 60:02d}", font=self.font, fill="white", anchor="rm")
        self.paint(image)

    def paint(self, image):
        screen = user32.GetDC(None)
        memory = gdi32.CreateCompatibleDC(screen)
        bits = ct.c_void_p()
        info = BitmapInfo(header=BitmapHeader(size=ct.sizeof(BitmapHeader), width=self.width,
                                              height=-self.height, planes=1, bits=32))
        bitmap = gdi32.CreateDIBSection(screen, ct.byref(info), 0, ct.byref(bits), None, 0)
        if not bitmap or not memory or not bits:
            if bitmap:
                gdi32.DeleteObject(bitmap)
            if memory:
                gdi32.DeleteDC(memory)
            user32.ReleaseDC(None, screen)
            return
        previous = gdi32.SelectObject(memory, bitmap)
        try:
            data = image.tobytes("raw", "BGRA")
            ct.memmove(bits, data, len(data))
            destination = wt.POINT(self.x, self.y)
            source = wt.POINT(0, 0)
            size = wt.SIZE(self.width, self.height)
            blend = Blend(0, 0, 255, 1)
            if user32.UpdateLayeredWindow(self.handle, screen, ct.byref(destination), ct.byref(size), memory,
                                          ct.byref(source), 0, ct.byref(blend), 2):
                user32.SetWindowPos(self.handle, wt.HWND(-1), self.x, self.y, self.width, self.height,
                                    0x0010 | 0x0040)  # SWP_NOACTIVATE | SWP_SHOWWINDOW
        finally:
            gdi32.SelectObject(memory, previous)
            gdi32.DeleteObject(bitmap)
            gdi32.DeleteDC(memory)
            user32.ReleaseDC(None, screen)

    def hide(self):
        if self.visible and self.handle:
            user32.ShowWindow(self.handle, 0)
        self.visible = False

    def close(self):
        self.hide()
        if self.handle:
            user32.DestroyWindow(self.handle)
            self.handle = None
        if self.registered:
            user32.UnregisterClassW(self.name, self.instance)
