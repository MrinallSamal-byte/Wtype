"""Voice macros, explicit submit commands and routing to running Windows apps."""

from dataclasses import dataclass
import re

FILLER = r"(?:(?:ok(?:ay)?|hey|so|alright|now)[,.]?\s+)?(?:please\s+)?(?:can you\s+)?"
VERB = r"(?:type|write|paste|put|send|enter|search(?:\s+for)?|google)"
PRONOUN = r"(?:\s+(?:this|that|it|the following))?(?:\s+(?:thing|text|message|one))?"
PREPOSITION = r"(?:in|into|on|to|inside)"
TARGET = r"([\w][\w .+&'-]{0,40}?)"
LEADING = re.compile(r"^" + FILLER + VERB + PRONOUN + r"\s+" + PREPOSITION +
                     r"\s+(?:the\s+)?" + TARGET + r"\s*[,:;.\-–—]+\s*(.+)$", re.I)
LEADING_UNSEPARATED = re.compile(r"^" + FILLER + VERB + PRONOUN + r"\s+" + PREPOSITION +
                                 r"\s+(?:the\s+)?(.+)$", re.I)
WRAPPED = re.compile(r"^" + FILLER + VERB + r"\s+(.+?)\s+" + PREPOSITION +
                     r"\s+(?:the\s+)?" + TARGET + r"[\s.!?]*$", re.I)
TRAILING = re.compile(r"^(.+?)[\s,.;:]+(?:and\s+)?(?:then\s+)?" + VERB + PRONOUN +
                      r"\s+" + PREPOSITION + r"\s+(?:the\s+)?" + TARGET + r"[\s.!?]*$", re.I)

TERMINALS = ("windowsterminal", "cmd", "powershell", "pwsh", "conhost", "wt", "wezterm-gui", "alacritty", "warp")
BROWSERS = ("chrome", "msedge", "firefox", "brave", "opera")
ALIASES = {
    "terminal": TERMINALS, "command line": TERMINALS, "shell": TERMINALS,
    "command prompt": ("cmd", "conhost"), "powershell": ("powershell", "pwsh"),
    "browser": BROWSERS, "edge": ("msedge",), "vs code": ("code",),
    "visual studio code": ("code",), "vscode": ("code",),
    "word": ("winword",), "notepad": ("notepad",), "outlook": ("outlook", "olk"),
    "whatsapp": ("whatsapp",), "slack": ("slack",), "cursor": ("cursor",),
}


@dataclass(frozen=True)
class RunningApp:
    name: str
    handle: int


@dataclass(frozen=True)
class Route:
    text: str
    app: RunningApp | None = None
    google: bool = False

    @property
    def terminal(self):
        return self.app is not None and self.app.name.lower() in TERMINALS


def normalize(text):
    return re.sub(r"[^\w]+", " ", text.casefold()).strip()


def parse_macros(text):
    macros = {}
    for line in text.splitlines():
        if not line.strip():
            continue
        command, separator, payload = line.partition("=>")
        normalized = normalize(command)
        if not separator or not normalized or not payload.strip():
            raise ValueError("Each voice macro needs a command and replacement separated by =>.")
        if normalized in macros:
            raise ValueError("Voice macro commands must be unique.")
        macros[normalized] = payload.strip().replace("\\n", "\n")
    return macros


def macro_text(transcript, macros):
    return parse_macros(macros).get(normalize(transcript))


def split_submit(text, enabled):
    if not enabled:
        return text, False
    match = re.search(r"(?:^|[\s,.;:])(?:and\s+)?press\s+enter[.!?\s]*$", text, re.I)
    return (text[:match.start()].rstrip(" ,.;:"), True) if match else (text, False)


def candidates(text):
    text = text.strip()
    match = LEADING.match(text)
    if match:
        yield match.group(1), match.group(2)
    match = LEADING_UNSEPARATED.match(text)
    if match:
        words = match.group(1).split()
        for length in range(min(3, len(words) - 1), 0, -1):
            yield " ".join(words[:length]), " ".join(words[length:])
    match = WRAPPED.match(text)
    if match:
        yield match.group(2), match.group(1)
    match = TRAILING.match(text)
    if match:
        yield match.group(2), match.group(1)


def route_transcript(text, apps):
    for spoken, payload in candidates(text):
        payload = payload.strip(" \t\r\n\"“”'‘’ ,;:")
        if not payload:
            continue
        key = normalize(spoken)
        for suffix in (" app", " application", " window", " tab"):
            if key.endswith(suffix):
                key = key[:-len(suffix)]
        if key in ("google", "google search", "google com"):
            return Route(payload, google=True)
        names = ALIASES.get(key, (key,))
        for name in names:
            for app in apps:
                if normalize(app.name).replace(" ", "") == normalize(name).replace(" ", ""):
                    return Route(payload, app)
    return None
