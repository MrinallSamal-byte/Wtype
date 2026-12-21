"""Shared dictation decisions, with explicit routing and fail-safe edit behavior."""

from dataclasses import dataclass
import threading
import time

from context import Snapshot
from letters import block_text, compose
from provider import ProviderError, cleanup, summarize_context, transcribe
from routing import Route, macro_text, route_transcript, split_submit

COOLDOWNS = {}
COOLDOWN_LOCK = threading.Lock()


def cooling_down(base, model):
    with COOLDOWN_LOCK:
        return COOLDOWNS.get((base, model), 0) > time.monotonic()


def remember_rate_limit(base, model, error):
    if error.status == 429:
        with COOLDOWN_LOCK:
            COOLDOWNS[base, model] = time.monotonic() + error.retry_after


@dataclass(frozen=True)
class Result:
    text: str
    raw: str
    snapshot: Snapshot
    warning: str = ""
    edit: bool = False
    original_field: bool = False
    route: Route | None = None
    submit: bool = False
    pieces: list | None = None


class PipelineFailure(ProviderError):
    def __init__(self, message, raw):
        super().__init__(message)
        self.raw = raw


def process_audio(audio, settings, speech_key, cleanup_key, snapshot, preference, apps=(), realtime_text=None,
                  typewriter=False):
    raw = realtime_text if realtime_text else transcribe(
        audio, speech_key, settings.transcription_url, settings.transcription_model, settings.transcription_language
    )
    if typewriter and not (settings.edit_mode and snapshot.selected):
        pieces = compose(raw, settings, cleanup_key)
        return Result("\n\n".join(block_text(piece) for piece in pieces), raw, snapshot, pieces=pieces)
    return process_text(raw, settings, cleanup_key, snapshot, preference, apps)


def process_text(raw, settings, key, snapshot, preference, apps=()):
    exact = settings.exact if preference == "Global" else preference == "Exact wording"
    edit = settings.edit_mode and bool(snapshot.selected)
    text = raw.strip()
    submit = False
    route = None
    warning = ""
    if not edit:
        text, submit = split_submit(text, settings.press_enter)
        macro = macro_text(text, settings.macros)
        if macro is not None:
            return Result(macro, raw, snapshot, original_field=settings.original_field, submit=submit)
        if settings.voice_routing:
            route = route_transcript(text, apps)
            if route:
                text = route.text
                exact |= route.terminal
    if text and (edit or not exact or settings.language):
        nearby = "" if route else snapshot.nearby
        if snapshot.image and not route:
            try:
                nearby = summarize_context(snapshot.image, nearby, key, settings.cleanup_url,
                                           settings.context_model, settings.context_prompt)
            except ProviderError as error:
                warning = f"Screenshot context unavailable: {error} "
        arguments = dict(vocabulary=settings.vocabulary, context=nearby,
                         language=settings.language, custom_prompt=settings.prompt,
                         selection=snapshot.selected if edit else "", exact=exact,
                         instruction_guard=settings.instruction_guard)
        models = [settings.cleanup_model]
        if settings.fallback_model.strip() and settings.fallback_model != settings.cleanup_model:
            models.append(settings.fallback_model)
        last_error = None
        for model in models:
            if len(models) > 1 and cooling_down(settings.cleanup_url, model):
                continue
            try:
                cleaned = cleanup(text, key, settings.cleanup_url, model, **arguments)
                if model != settings.cleanup_model:
                    warning += "Used the fallback cleanup model. "
                return Result(cleaned, raw, snapshot, warning, edit, settings.original_field, route, submit)
            except ProviderError as error:
                last_error = error
                remember_rate_limit(settings.cleanup_url, model, error)
        if edit:
            raise PipelineFailure("Edit failed. Your selected text was left intact.", raw) from None
        warning += f"Cleanup unavailable; raw transcription used. {last_error or 'Models are cooling down.'} "
    return Result(text, raw, snapshot, warning, edit, settings.original_field, route, submit)
