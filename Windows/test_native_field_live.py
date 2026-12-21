"""Exercise real Win32 messages against a synthetic, hidden edit control."""

import subprocess
import sys
import unittest

from windows_input import native_field, replace_native

CHILD = r'''
import ctypes as ct
from ctypes import wintypes as wt
u = ct.WinDLL("user32", use_last_error=True)
u.CreateWindowExW.argtypes = [wt.DWORD, wt.LPCWSTR, wt.LPCWSTR, wt.DWORD, ct.c_int, ct.c_int, ct.c_int, ct.c_int, wt.HWND, wt.HMENU, wt.HINSTANCE, ct.c_void_p]
u.CreateWindowExW.restype = wt.HWND
u.SendMessageW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
u.GetMessageW.argtypes = [ct.POINTER(wt.MSG), wt.HWND, wt.UINT, wt.UINT]
handle = u.CreateWindowExW(0, "Edit", "Synthetic old text", 0x80000000 | 0x0004, 0, 0, 300, 100, None, None, None, None)
if not handle:
    raise OSError("Could not create hidden test control")
u.SendMessageW(handle, 0x00B1, 10, 13)
print(handle, flush=True)
message = wt.MSG()
while u.GetMessageW(ct.byref(message), None, 0, 0) > 0:
    u.TranslateMessage(ct.byref(message))
    u.DispatchMessageW(ct.byref(message))
'''


class NativeFieldIntegrationTests(unittest.TestCase):
    def test_cross_process_background_edit(self):
        child = subprocess.Popen([sys.executable, "-c", CHILD], stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                 text=True, creationflags=subprocess.CREATE_NO_WINDOW)
        try:
            line = child.stdout.readline()
            self.assertTrue(line.strip(), "Synthetic edit control did not start")
            handle = int(line.strip())
            field, text = native_field((handle, handle))
            self.assertEqual(text, "Synthetic old text")
            self.assertEqual(field.selection, (10, 13))
            self.assertTrue(replace_native((handle, handle), field, "new"))
            self.assertEqual(native_field((handle, handle))[1], "Synthetic new text")
        finally:
            child.terminate()
            child.wait(timeout=5)
            child.stdout.close()
            child.stderr.close()


if __name__ == "__main__":
    unittest.main()
