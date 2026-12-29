"""Field resolution for heterogeneous JSONL agent traces.

Agent frameworks (LangChain, the OpenAI Agents SDK, Claude Code, hand-rolled
loops) record the same concepts under different keys.  Every helper here is a
*lookup convention*: the first dotted path in the alias list that resolves to a
usable value wins.

Aliases
-------
timestamp : timestamp, ts, time, created_at, started_at, start_time, at
tool      : tool.name, tool_name, tool, function.name, name, tool.id, tool_id, function.id
latency   : latency_ms, duration_ms, elapsed_ms, tool.duration_ms, tool.latency_ms,
            metrics.latency_ms, metrics.duration_ms, latency.ms, duration.ms, timing.ms
level     : level, severity, log_level, lvl
status    : status, state, outcome
error     : error, err, exception
usage     : usage.total_tokens, total_tokens, tokens.total, usage.tokens
            (prompt/completion have their own alias lists below)
message   : message, msg, detail, output, summary, tool.args.query
"""

from __future__ import annotations

import json
from typing import Any

#: Sentinel returned by :func:`resolve` when a dotted path does not exist.
MISSING = object()

TIMESTAMP_PATHS = ("timestamp", "ts", "time", "created_at", "started_at", "start_time", "at")
TOOL_PATHS = ("tool.name", "tool_name", "tool", "function.name", "name")
TOOL_ID_PATHS = ("tool.id", "tool_id", "function.id")
LATENCY_PATHS = (
    "latency_ms",
    "duration_ms",
    "elapsed_ms",
    "tool.duration_ms",
    "tool.latency_ms",
    "metrics.latency_ms",
    "metrics.duration_ms",
    "latency.ms",
    "duration.ms",
    "timing.ms",
)
LEVEL_PATHS = ("level", "severity", "log_level", "lvl")
STATUS_PATHS = ("status", "state", "outcome")
ERROR_PATHS = ("error", "err", "exception")
MESSAGE_PATHS = ("message", "msg", "detail", "output", "summary", "tool.args.query")
TOTAL_TOKEN_PATHS = ("usage.total_tokens", "total_tokens", "tokens.total", "usage.tokens")
PROMPT_TOKEN_PATHS = (
    "usage.prompt_tokens",
    "usage.input_tokens",
    "prompt_tokens",
    "input_tokens",
    "tokens.prompt",
    "tokens.input",
)
COMPLETION_TOKEN_PATHS = (
    "usage.completion_tokens",
    "usage.output_tokens",
    "completion_tokens",
    "output_tokens",
    "tokens.completion",
    "tokens.output",
)

#: ``level`` values that mark a record as an error.
ERROR_LEVELS = frozenset({"error", "err", "fatal", "critical", "crit", "severe"})
#: ``status`` values that mark a record as an error.
ERROR_STATUSES = frozenset(
    {"error", "err", "failed", "failure", "timeout", "timed_out", "crashed", "aborted"}
)
#: ``level``/``status`` values that mark an explicit success.
OK_VALUES = frozenset({"ok", "success", "succeeded", "pass", "passed", "done", "completed", "info"})


def resolve(record: Any, path: str) -> Any:
    """Resolve a dotted ``path`` inside ``record``.

    Mapping keys are looked up verbatim; a numeric segment indexes a list.
    Returns :data:`MISSING` when any segment is absent.
    """
    current = record
    for segment in path.split("."):
        if isinstance(current, dict):
            if segment not in current:
                return MISSING
            current = current[segment]
        elif isinstance(current, list):
            if not segment.lstrip("-").isdigit():
                return MISSING
            index = int(segment)
            if not -len(current) <= index < len(current):
                return MISSING
            current = current[index]
        else:
            return MISSING
    return current


def _first_present(record: dict, paths: tuple[str, ...]) -> tuple[str | None, Any]:
    for path in paths:
        value = resolve(record, path)
        if value is not MISSING and value is not None and value != "":
            return path, value
    return None, MISSING


def as_number(value: Any) -> float | None:
    """Return ``value`` as a float when it is a number or a numeric string.

    Booleans are *not* numbers here, and NaN/inf are rejected.
    """
    if isinstance(value, bool) or value is None:
        return None
    if isinstance(value, (int, float)):
        number = float(value)
        if number != number or number in (float("inf"), float("-inf")):
            return None
        return number
    if isinstance(value, str):
        text = value.strip().replace(",", "")
        if text.lower().endswith("ms"):
            text = text[:-2].strip()
        try:
            number = float(text)
        except ValueError:
            return None
        if number != number or number in (float("inf"), float("-inf")):
            return None
        return number
    return None


def as_int(value: Any) -> int | None:
    number = as_number(value)
    if number is None:
        return None
    return int(number)


def timestamp(record: dict) -> str | None:
    _, value = _first_present(record, TIMESTAMP_PATHS)
    if value is MISSING:
        return None
    if isinstance(value, str):
        return value
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return str(value)
    return None


def tool_name(record: dict) -> str | None:
    for path in TOOL_PATHS:
        value = resolve(record, path)
        if isinstance(value, str) and value.strip():
            return value.strip()
    for path in TOOL_ID_PATHS:
        value = resolve(record, path)
        if isinstance(value, str) and value.strip():
            return value.strip()
    return None


def latency_ms(record: dict) -> float | None:
    _, value = _first_present(record, LATENCY_PATHS)
    if value is MISSING:
        return None
    return as_number(value)


def level(record: dict) -> str | None:
    _, value = _first_present(record, LEVEL_PATHS)
    if value is MISSING:
        return None
    return str(value).strip()


def status(record: dict) -> str | None:
    _, value = _first_present(record, STATUS_PATHS)
    if value is MISSING:
        return None
    return str(value).strip()


def _error_value(record: dict) -> Any:
    for path in ERROR_PATHS:
        value = resolve(record, path)
        if value is MISSING or value is None:
            continue
        if isinstance(value, str) and not value.strip():
            continue
        if isinstance(value, (dict, list)) and not value:
            continue
        if value is False:
            continue
        return value
    return MISSING


def is_error(record: dict) -> bool:
    """True when the record represents a failed step.

    Any of these makes it an error:

    * ``error``/``err``/``exception`` is present and truthy (non-empty string,
      non-empty object, or ``true``);
    * ``level`` is one of error/err/fatal/critical/crit/severe (case-insensitive);
    * ``status`` is one of error/err/failed/failure/timeout/timed_out/crashed/aborted;
    * ``is_error`` is ``true``, or ``ok``/``success`` is ``false``;
    * ``status_code`` or ``http_status`` is an integer >= 400.
    """
    if _error_value(record) is not MISSING:
        return True
    lvl = level(record)
    if lvl is not None and lvl.lower() in ERROR_LEVELS:
        return True
    st = status(record)
    if st is not None and st.lower() in ERROR_STATUSES:
        return True
    for key in ("is_error", "isError"):
        if record.get(key) is True:
            return True
    for key in ("ok", "success"):
        if record.get(key) is False:
            return True
    for key in ("status_code", "http_status", "statusCode"):
        code = as_int(record.get(key))
        if code is not None and code >= 400:
            return True
    return False


def _collapse(text: str, width: int | None = None) -> str:
    flat = " ".join(text.split())
    if width is not None and len(flat) > width:
        return flat[: width - 1].rstrip() + "…"
    return flat


def error_summary(record: dict, width: int = 120) -> str | None:
    """Human readable one-line error description, or ``None`` if not an error."""
    value = _error_value(record)
    if value is not MISSING:
        if isinstance(value, dict):
            kind = None
            for key in ("type", "kind", "name", "code", "class"):
                candidate = value.get(key)
                if isinstance(candidate, str) and candidate.strip():
                    kind = candidate.strip()
                    break
            message = None
            for key in ("message", "msg", "detail", "reason", "description"):
                candidate = value.get(key)
                if isinstance(candidate, str) and candidate.strip():
                    message = candidate.strip()
                    break
            if kind and message:
                return _collapse(f"{kind}: {message}", width)
            if message:
                return _collapse(message, width)
            if kind:
                return _collapse(kind, width)
            return _collapse(json.dumps(value, ensure_ascii=False, sort_keys=True), width)
        if value is True:
            value = None
        else:
            return _collapse(str(value), width)
    if not is_error(record):
        return None
    lvl = level(record)
    st = status(record)
    if lvl and st and lvl.lower() != st.lower():
        return _collapse(f"{lvl}: {st}", width)
    if lvl:
        return _collapse(lvl, width)
    if st:
        return _collapse(st, width)
    message = message_text(record)
    if message:
        return _collapse(message, width)
    return "error"


def message_text(record: dict) -> str | None:
    for path in MESSAGE_PATHS:
        value = resolve(record, path)
        if isinstance(value, str) and value.strip():
            return value.strip()
    return None


def _jsonable(value: Any) -> str:
    if isinstance(value, str):
        return value
    return json.dumps(value, ensure_ascii=False, sort_keys=True)


def detail(record: dict, width: int = 84) -> str:
    """One-line description used in filter tables: the error, else the message."""
    if is_error(record):
        summary = error_summary(record, width=width)
        if summary:
            return _collapse(summary, width)
    message = message_text(record)
    if message:
        return _collapse(message, width)
    # Fall back to the first string-ish scalar: input, args or tool arguments.
    for path in ("input", "args", "tool.args", "function.arguments", "prompt"):
        value = resolve(record, path)
        if value is not MISSING and value is not None and value != "":
            return _collapse(_jsonable(value), width)
    return ""


def display_status(record: dict) -> str:
    """Status shown in tables: ``status``, else ``level``, else ok/error."""
    st = status(record)
    if st is not None:
        return st
    lvl = level(record)
    if lvl is not None:
        return lvl
    return "error" if is_error(record) else "ok"


def tokens(record: dict) -> tuple[int | None, int | None, int | None]:
    """Return ``(total, prompt, completion)`` token counts; missing parts are ``None``.

    ``total`` falls back to ``prompt + completion`` when both addends are present.
    """
    _, total_v = _first_present(record, TOTAL_TOKEN_PATHS)
    _, prompt_v = _first_present(record, PROMPT_TOKEN_PATHS)
    _, completion_v = _first_present(record, COMPLETION_TOKEN_PATHS)
    total = as_int(total_v) if total_v is not MISSING else None
    prompt = as_int(prompt_v) if prompt_v is not MISSING else None
    completion = as_int(completion_v) if completion_v is not MISSING else None
    if total is None and (prompt is not None or completion is not None):
        total = (prompt or 0) + (completion or 0)
    if total is None:
        return None, None, None
    return total, prompt, completion
