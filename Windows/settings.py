"""Local preferences and opt-in Windows Credential Manager storage."""

from dataclasses import asdict, dataclass, fields
import json
import os
from pathlib import Path

from provider import BASE_URL, CLEANUP_MODEL, TRANSCRIPTION_MODEL, validate_url
from routing import parse_macros

DIRECTORY = Path(os.environ.get("LOCALAPPDATA", Path.home())) / "Notype"
FILE = DIRECTORY / "settings.json"


@dataclass
class Settings:
    transcription_url: str = BASE_URL
    transcription_model: str = TRANSCRIPTION_MODEL
    cleanup_url: str = BASE_URL
    cleanup_model: str = CLEANUP_MODEL
    hold: str = "Ctrl+Shift+Space"
    toggle: str = "Ctrl+Alt+Space"
    paste: str = "Ctrl+Alt+V"
    hold_cleanup: str = "Global"
    toggle_cleanup: str = "Global"
    exact: bool = False
    double_tap: bool = False
    original_field: bool = False
    context: bool = False
    edit_mode: bool = False
    vocabulary: str = ""
    language: str = ""
    prompt: str = ""
    microphone: str = "Default"
    remember_keys: bool = False
    voice_routing: bool = True
    press_enter: bool = False
    macros: str = ""
    transcription_language: str = ""
    fallback_model: str = "qwen/qwen3.8-27b"
    instruction_guard: bool = True
    edit_style: str = "Automatic"
    edit_modifier: str = "Win"
    start_delay: int = 0
    warm_microphone: bool = False
    mute_audio: bool = False
    alert_sounds: bool = True
    alert_volume: int = 60
    show_overlay: bool = True
    overlay_style: str = "Compact"
    overlay_display: str = "Active display"
    show_timer: bool = True
    realtime_streaming: bool = False
    realtime_model: str = "gpt-4o-mini-transcribe"
    vision_context: bool = False
    desktop_fallback: bool = False
    context_dimension: int = 1280
    context_model: str = "qwen/qwen3.8-27b"
    context_prompt: str = ""
    save_history: bool = False
    retain_audio: bool = False
    retain_context: bool = False
    history_limit: int = 30
    launch_at_login: bool = False
    completed_setup: bool = False
    insertion_method: str = "Automatic"
    preserve_clipboard: bool = True
    clipboard_history: bool = False
    auto_update_checks: bool = True
    max_audio_mb: int = 24
    prompt_modified: str = ""
    context_prompt_modified: str = ""

    def validate(self):
        self.transcription_url = validate_url(self.transcription_url)
        self.cleanup_url = validate_url(self.cleanup_url)
        for model in (self.transcription_model, self.cleanup_model):
            if not model.strip() or "\r" in model or "\n" in model:
                raise ValueError("Enter a valid model name for each provider.")
        parse_macros(self.macros)
        if self.transcription_language and (not self.transcription_language.isascii() or
                not self.transcription_language.isalpha() or len(self.transcription_language) not in (2, 3)):
            raise ValueError("Use a two- or three-letter spoken language code.")
        if not 0 <= self.start_delay <= 500:
            raise ValueError("The shortcut start delay must be between 0 and 500 milliseconds.")
        if not 0 <= self.alert_volume <= 100:
            raise ValueError("Alert volume must be between 0 and 100 percent.")
        if not 480 <= self.context_dimension <= 2048:
            raise ValueError("Context image size must be between 480 and 2048 pixels.")
        if self.vision_context and not self.context_model.strip():
            raise ValueError("Enter a vision-capable model for screenshot context.")
        if self.realtime_streaming and not self.realtime_model.strip():
            raise ValueError("Enter a realtime transcription model.")
        if not 5 <= self.history_limit <= 100:
            raise ValueError("Run history must retain between 5 and 100 entries.")
        if not 1 <= self.max_audio_mb <= 100:
            raise ValueError("The audio upload limit must be between 1 and 100 megabytes.")

    @classmethod
    def load(cls):
        try:
            data = json.loads(FILE.read_text(encoding="utf-8"))
            defaults = cls()
            for field in fields(cls):
                value = data.get(field.name)
                if isinstance(value, type(getattr(defaults, field.name))):
                    setattr(defaults, field.name, value)
            return defaults
        except (OSError, ValueError, AttributeError):
            return cls()

    def save(self):
        DIRECTORY.mkdir(parents=True, exist_ok=True)
        temporary = FILE.with_suffix(".tmp")
        temporary.write_text(json.dumps(asdict(self), indent=2), encoding="utf-8")
        temporary.replace(FILE)


def credential_store():
    from keyring.backends.Windows import WinVaultKeyring
    return WinVaultKeyring()


def load_keys(settings):
    keys = [os.environ.get("GROQ_API_KEY", ""), ""]
    if settings.remember_keys:
        vault = credential_store()
        for index, name in enumerate(("transcription", "cleanup")):
            keys[index] = vault.get_password("Notype Windows", name) or keys[index]
    return keys


def save_keys(remember, keys):
    vault = credential_store()
    from keyring.errors import PasswordDeleteError
    for name, key in zip(("transcription", "cleanup"), keys):
        if remember and key:
            vault.set_password("Notype Windows", name, key)
        else:
            try:
                vault.delete_password("Notype Windows", name)
            except PasswordDeleteError:
                pass
