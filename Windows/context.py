"""Best-effort UI Automation context and guarded original-field activation."""

from dataclasses import dataclass, field
import base64
import hashlib
import io
import threading

from windows_input import NativeField, activate_window, focused_target, native_field, native_password, user32, window_metadata


@dataclass(frozen=True)
class Snapshot:
    target: tuple | None = None
    identity: tuple | None = None
    selected: str = ""
    nearby: str = ""
    password: bool = False
    fingerprint: str = ""
    native: NativeField | None = None
    image: str = ""
    control: object = field(default=None, compare=False, repr=False)


def control_fingerprint(pattern, selected_range, uia):
    document = pattern.DocumentRange
    full = document.GetText(32001)
    if len(full) > 32000:
        return ""
    prefix = document.Clone()
    if not prefix.MoveEndpointByRange(uia.TextPatternRangeEndpoint.End, selected_range,
                                     uia.TextPatternRangeEndpoint.Start):
        return ""
    offset = len(prefix.GetText(32001))
    length = len(selected_range.GetText(32001))
    return hashlib.sha256(f"{offset}:{length}:{full}".encode()).hexdigest()


def capture(target, context=False, edit=False, original=False, retain_control=False):
    if not target or focused_target() != target:
        return Snapshot(target)
    if native_password(target):
        return Snapshot(target, password=True)
    native = native_field(target) if original or edit or context else None
    selected_native = ""
    if native and edit:
        start, end = native[0].selection
        selected_native = native[1].encode("utf-16-le")[start * 2:end * 2].decode("utf-16-le", errors="replace")
        if len(selected_native) > 8000:
            selected_native = ""
    try:
        import uiautomation as uia
        with uia.UIAutomationInitializerInThread():
            control = uia.GetFocusedControl()
            if not control:
                return Snapshot(target, selected=selected_native, native=native[0] if native else None)
            identity = tuple(control.GetRuntimeId())
            if control.IsPassword:
                return Snapshot(target, identity, password=True)
            selected = selected_native
            nearby = ""
            fingerprint = ""
            if context or edit or original:
                pattern = control.GetPattern(uia.PatternId.TextPattern)
                if pattern:
                    ranges = pattern.GetSelection()
                    if ranges:
                        selected_range = ranges[0]
                        if edit:
                            selected = selected_range.GetText(8001)
                            if len(selected) > 8000:
                                selected = ""
                        if context or original or edit:
                            nearby_range = selected_range.Clone()
                            nearby_range.MoveEndpointByUnit(uia.TextPatternRangeEndpoint.Start,
                                                            uia.TextUnit.Character, -800)
                            nearby_range.MoveEndpointByUnit(uia.TextPatternRangeEndpoint.End,
                                                            uia.TextUnit.Character, 800)
                            local_text = nearby_range.GetText(1600)
                            if original or edit:
                                fingerprint = control_fingerprint(pattern, selected_range, uia)
                            if context:
                                nearby = local_text
                if context:
                    if not nearby and native:
                        start = native[0].selection[0]
                        nearby = native[1][max(0, start - 800):start + 800]
                    app, title = window_metadata(target)
                    nearby = f"Application: {app}\nWindow: {title}\nField: {control.Name[:200]}\nNearby text: {nearby}"
            if focused_target() != target:
                return Snapshot(target)
            return Snapshot(target, identity, selected, nearby, fingerprint=fingerprint,
                            native=native[0] if native else None, control=control if retain_control else None)
    except Exception:
        # Some apps expose no UI Automation provider or become unavailable.
        return Snapshot(target, selected=selected_native, native=native[0] if native else None)


def insertion_target(original, edit, original_field):
    current = focused_target()
    if not current:
        return None
    snapshot = capture(current, edit=edit, original=original_field)
    if snapshot.password:
        return None
    if original_field or edit:
        if original.native and snapshot.native == original.native and original.target == snapshot.target:
            return current
        if (not original.identity or original.target != snapshot.target
                or original.identity != snapshot.identity):
            return None
        if edit and original.selected != snapshot.selected:
            return None
        if (original_field or edit) and (not original.fingerprint or original.fingerprint != snapshot.fingerprint):
            return None
    return current


def reactivate_original(snapshot, control, edit=False):
    """Focus a confirmed unchanged starting field, preserving the previous window for restoration."""
    if not snapshot.target or snapshot.password:
        return None, None
    unchanged = False
    if snapshot.native:
        state = native_field(snapshot.target)
        unchanged = bool(state and state[0] == snapshot.native)
    elif control is not None and snapshot.fingerprint:
        try:
            import uiautomation as uia
            if tuple(control.GetRuntimeId()) != snapshot.identity or control.IsPassword:
                return None, None
            pattern = control.GetPattern(uia.PatternId.TextPattern)
            ranges = pattern.GetSelection() if pattern else []
            unchanged = bool(ranges and control_fingerprint(pattern, ranges[0], uia) == snapshot.fingerprint)
        except Exception:
            return None, None
    if not unchanged:
        return None, None
    previous = user32.GetForegroundWindow()
    if not activate_window(snapshot.target[0]):
        return None, None
    try:
        if control is not None and focused_target() != snapshot.target:
            control.SetFocus()
        target = insertion_target(snapshot, edit, True)
        if target:
            return target, previous if previous != target[0] else None
    except Exception:
        pass
    if user32.GetForegroundWindow() == snapshot.target[0] and previous != snapshot.target[0]:
        activate_window(previous)
    return None, None


def capture_image(snapshot, max_dimension, desktop_fallback=False):
    """Capture a user-authorized active window entirely in memory."""
    if not snapshot.target or not snapshot.identity or snapshot.password or focused_target() != snapshot.target:
        return ""
    try:
        from PIL import ImageGrab
        try:
            image = ImageGrab.grab(window=snapshot.target[0])
        except OSError:
            if not desktop_fallback or focused_target() != snapshot.target:
                return ""
            image = ImageGrab.grab(all_screens=True)
        if focused_target() != snapshot.target:
            return ""
        image.thumbnail((max_dimension, max_dimension))
        buffer = io.BytesIO()
        image.convert("RGB").save(buffer, format="JPEG", quality=78)
        return "data:image/jpeg;base64," + base64.b64encode(buffer.getvalue()).decode("ascii")
    except (OSError, ValueError, TypeError):
        return ""


class ContextTask:
    """Collect optional context concurrently with microphone recording."""

    def __init__(self, initial, settings):
        self.initial = initial
        self.settings = settings
        self.value = initial
        self.done = threading.Event()
        threading.Thread(target=self.collect, daemon=True).start()

    def collect(self):
        try:
            settings = self.settings
            result = capture(self.initial.target, settings.context, settings.edit_mode, settings.original_field)
            if result.target != self.initial.target or (self.initial.identity and result.identity != self.initial.identity):
                return
            if settings.vision_context:
                from dataclasses import replace
                result = replace(result, image=capture_image(result, settings.context_dimension, settings.desktop_fallback))
            self.value = result
        finally:
            self.done.set()

    def resolve(self):
        self.done.wait(2)
        return self.value
