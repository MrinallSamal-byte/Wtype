"""Current-user Windows startup registration."""

from pathlib import Path
import subprocess
import sys
import winreg

RUN_KEY = r"Software\Microsoft\Windows\CurrentVersion\Run"
VALUE_NAME = "Notype"


def startup_command():
    if getattr(sys, "frozen", False):
        command = [sys.executable, "--background"]
    else:
        pythonw = Path(sys.executable).with_name("pythonw.exe")
        command = [str(pythonw), str(Path(__file__).with_name("app.py")), "--background"]
    return subprocess.list2cmdline(command)


def set_startup(enabled):
    with winreg.CreateKeyEx(winreg.HKEY_CURRENT_USER, RUN_KEY, 0, winreg.KEY_SET_VALUE) as key:
        if enabled:
            winreg.SetValueEx(key, VALUE_NAME, 0, winreg.REG_SZ, startup_command())
        else:
            try:
                winreg.DeleteValue(key, VALUE_NAME)
            except FileNotFoundError:
                pass
