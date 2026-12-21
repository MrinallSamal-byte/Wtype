"""Windows clipboard paste with conditional restoration of the full OLE data object."""

import ctypes as ct
from ctypes import wintypes as wt

from windows_input import focused_target, modifiers_released, paste_keys, user32, kernel32

user32.GetClipboardSequenceNumber.restype = wt.DWORD
user32.OpenClipboard.argtypes = [wt.HWND]
user32.OpenClipboard.restype = wt.BOOL
user32.EmptyClipboard.restype = wt.BOOL
user32.CloseClipboard.restype = wt.BOOL
user32.CountClipboardFormats.restype = ct.c_int
user32.RegisterClipboardFormatW.argtypes = [wt.LPCWSTR]
user32.RegisterClipboardFormatW.restype = wt.UINT
user32.SetClipboardData.argtypes = [wt.UINT, wt.HANDLE]
user32.SetClipboardData.restype = wt.HANDLE
kernel32.GlobalAlloc.argtypes = [wt.UINT, ct.c_size_t]
kernel32.GlobalAlloc.restype = wt.HANDLE
kernel32.GlobalLock.argtypes = [wt.HANDLE]
kernel32.GlobalLock.restype = ct.c_void_p
kernel32.GlobalUnlock.argtypes = [wt.HANDLE]
kernel32.GlobalFree.argtypes = [wt.HANDLE]
kernel32.GlobalFree.restype = wt.HANDLE


def sequence():
    return user32.GetClipboardSequenceNumber()


def write_data(format_id, data):
    handle = kernel32.GlobalAlloc(0x0002, len(data))
    if not handle:
        raise OSError("Could not allocate clipboard data.")
    pointer = kernel32.GlobalLock(handle)
    if not pointer:
        kernel32.GlobalFree(handle)
        raise OSError("Could not access clipboard data.")
    try:
        ct.memmove(pointer, data, len(data))
    finally:
        kernel32.GlobalUnlock(handle)
    if not user32.SetClipboardData(format_id, handle):
        kernel32.GlobalFree(handle)
        raise OSError("Could not set clipboard data.")


class Clipboard:
    def __init__(self, root, error_callback=None):
        self.root = root
        self.owner = root.winfo_id()
        self.pending = None
        self.timer = None
        self.error_callback = error_callback
        self.ole_ready = False
        try:
            import pythoncom
            pythoncom.OleInitialize()
            self.ole_ready = True
        except Exception:
            pass

    def restore(self):
        if self.timer is not None:
            self.root.after_cancel(self.timer)
            self.timer = None
        if self.pending is None:
            return
        original, temporary_sequence = self.pending
        self.pending = None
        if sequence() != temporary_sequence:
            return  # A new user copy takes precedence.
        try:
            import pythoncom
            if original is not None:
                pythoncom.OleSetClipboard(original)
                pythoncom.OleFlushClipboard()
            elif user32.OpenClipboard(self.owner):
                try:
                    if sequence() == temporary_sequence:
                        user32.EmptyClipboard()
                finally:
                    user32.CloseClipboard()
        except Exception:
            if self.error_callback:
                self.error_callback("The clipboard could not be restored automatically.")

    def stage(self, text, preserve=True, history=False):
        if "\x00" in text:
            return False
        self.restore()
        old_sequence = sequence()
        original = None
        if preserve:
            if not self.ole_ready:
                return False
            try:
                import pythoncom
                original = pythoncom.OleGetClipboard()
            except Exception:
                if not user32.OpenClipboard(self.owner):
                    return False
                try:
                    if user32.CountClipboardFormats():
                        return False
                finally:
                    user32.CloseClipboard()
        if not user32.OpenClipboard(self.owner):
            return False
        changed = False
        successful = False
        try:
            if sequence() != old_sequence or not user32.EmptyClipboard():
                return False
            changed = True
            write_data(13, text.encode("utf-16-le") + b"\x00\x00")
            history_format = user32.RegisterClipboardFormatW("CanIncludeInClipboardHistory")
            upload_format = user32.RegisterClipboardFormatW("CanUploadToCloudClipboard")
            if history_format:
                write_data(history_format, int(history).to_bytes(4, "little"))
            if upload_format:
                write_data(upload_format, b"\x00" * 4)
            successful = True
        except (OSError, UnicodeError):
            successful = False
        finally:
            user32.CloseClipboard()
            if changed and preserve:
                self.pending = (original, sequence())
        if not successful:
            self.restore()
            return False
        return True

    def paste(self, text, target, preserve=True, history=False):
        if not target or focused_target() != target or not modifiers_released():
            return False
        if not self.stage(text, preserve, history) or not paste_keys(target):
            self.restore()
            return False
        if preserve:
            self.timer = self.root.after(300, self.restore)
        return True

    def record(self, text, preserve=True):
        if not self.stage(text, preserve, True):
            return False
        if preserve:
            self.timer = self.root.after(300, self.restore)
        return True

    def close(self):
        self.restore()
        if self.ole_ready:
            ole32 = ct.WinDLL("ole32")
            ole32.OleUninitialize.restype = None
            ole32.OleUninitialize()
            self.ole_ready = False
