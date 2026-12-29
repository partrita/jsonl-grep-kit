"""Filter predicates for ``jsonl-grep-kit filter``."""

from __future__ import annotations

import json
import re
from dataclasses import dataclass, field
from typing import Any

from .records import MISSING, as_number, is_error, latency_ms, resolve, tool_name

_WHERE_RE = re.compile(r"^\s*([A-Za-z0-9_.\-\[\]]+)\s*(!=|>=|<=|=|>|<|~)\s*(.*)$", re.DOTALL)

OPERATORS = ("=", "!=", ">", ">=", "<", "<=", "~")


class FilterError(ValueError):
    """Raised for an invalid ``--where`` clause or regex (exit code 2)."""


def parse_literal(text: str) -> tuple[Any, bool]:
    """Parse the right-hand side of a ``--where`` clause.

    Returns ``(value, quoted)``.  ``true``/``false``/``null`` become Python
    values, numbers become int/float, quoted text is always a string and
    anything else stays a string.
    """
    raw = text.strip()
    if len(raw) >= 2 and raw[0] == raw[-1] and raw[0] in ("'", '"'):
        return raw[1:-1], True
    lowered = raw.lower()
    if lowered == "true":
        return True, False
    if lowered == "false":
        return False, False
    if lowered in ("null", "none"):
        return None, False
    try:
        return int(raw), False
    except ValueError:
        pass
    try:
        return float(raw), False
    except ValueError:
        pass
    return raw, False


def _equals(actual: Any, expected: Any, force_string: bool, ignore_case: bool) -> bool:
    if actual is MISSING:
        return False
    if isinstance(actual, list):
        return any(_equals(item, expected, force_string, ignore_case) for item in actual)
    if isinstance(expected, bool) or isinstance(actual, bool):
        return isinstance(expected, bool) and isinstance(actual, bool) and actual is expected
    if expected is None:
        return actual is None
    if actual is None:
        return False
    if isinstance(expected, (int, float)) and not force_string:
        if isinstance(actual, (dict, list)):
            return False
        actual_number = as_number(actual)
        if actual_number is not None:
            return actual_number == float(expected)
        return False
    if isinstance(expected, str):
        if isinstance(actual, str):
            if ignore_case:
                return actual.lower() == expected.lower()
            return actual == expected
        if force_string or actual is None:
            return False
        return json.dumps(actual, ensure_ascii=False, sort_keys=True) == expected
    return actual == expected


def _ordered(actual: Any, expected: Any, op: str, force_string: bool) -> bool:
    if actual is MISSING or force_string:
        return False
    if isinstance(actual, list):
        return any(_ordered(item, expected, op, force_string) for item in actual)
    left = as_number(actual)
    right = as_number(expected)
    if left is None or right is None:
        if isinstance(actual, str) and isinstance(expected, str):
            left, right = actual, expected  # type: ignore[assignment]
        else:
            return False
    if op == ">":
        return left > right
    if op == ">=":
        return left >= right
    if op == "<":
        return left < right
    return left <= right


@dataclass(frozen=True)
class WhereClause:
    """A single ``--where KEY OP VALUE`` condition."""

    key: str
    op: str
    source: str
    value: Any
    quoted: bool = False
    ignore_case: bool = False
    pattern: re.Pattern[str] | None = None

    def matches(self, record: dict) -> bool:
        actual = resolve(record, self.key)
        if actual is MISSING:
            return False
        if self.op == "=":
            return _equals(actual, self.value, self.quoted, ignore_case=self.ignore_case)
        if self.op == "!=":
            return not _equals(actual, self.value, self.quoted, ignore_case=self.ignore_case)
        if self.op == "~":
            return self._regex(actual)
        return _ordered(actual, self.value, self.op, self.quoted)

    def _regex(self, actual: Any) -> bool:
        assert self.pattern is not None
        if isinstance(actual, list):
            return any(self._regex(item) for item in actual)
        if isinstance(actual, str):
            text = actual
        else:
            text = json.dumps(actual, ensure_ascii=False, sort_keys=True)
        return self.pattern.search(text) is not None


def parse_where(text: str, ignore_case: bool = False) -> WhereClause:
    """Parse ``KEY=VAL`` / ``KEY>=N`` / ``KEY~REGEX`` / ``KEY!=VAL``."""
    match = _WHERE_RE.match(text)
    if not match:
        raise FilterError(
            f"invalid --where clause {text!r}: expected KEY=VALUE, KEY!=VALUE, KEY>=N, KEY<STR, KEY~REGEX"
        )
    key, op, rhs = match.group(1), match.group(2), match.group(3)
    if rhs == "" and op != "=":
        raise FilterError(f"invalid --where clause {text!r}: missing value after {op!r}")
    value, quoted = parse_literal(rhs)
    pattern = None
    if op == "~":
        try:
            pattern = re.compile(rhs, re.IGNORECASE if ignore_case else 0)
        except re.error as exc:
            raise FilterError(f"invalid regex in --where {text!r}: {exc}") from exc
    return WhereClause(
        key=key,
        op=op,
        source=text,
        value=value,
        quoted=quoted,
        ignore_case=ignore_case,
        pattern=pattern,
    )


@dataclass(frozen=True)
class Match:
    """One matched record together with where it came from."""

    file: str
    line: int
    record: dict
    raw: str


@dataclass
class FilterSpec:
    """All predicates of one ``filter`` run (AND across options, OR within ``--tool``)."""

    tools: list[str] = field(default_factory=list)
    min_ms: float | None = None
    max_ms: float | None = None
    errors_only: bool = False
    wheres: list[WhereClause] = field(default_factory=list)
    grep: re.Pattern[str] | None = None
    limit: int | None = None
    ignore_case: bool = False

    def matches(self, record: dict, raw: str) -> bool:
        if self.errors_only and not is_error(record):
            return False
        if self.tools:
            tool = tool_name(record)
            if tool is None:
                return False
            if self.ignore_case:
                if tool.lower() not in {t.lower() for t in self.tools}:
                    return False
            elif tool not in self.tools:
                return False
        if self.min_ms is not None or self.max_ms is not None:
            lat = latency_ms(record)
            if lat is None:
                return False
            if self.min_ms is not None and lat < self.min_ms:
                return False
            if self.max_ms is not None and lat > self.max_ms:
                return False
        for clause in self.wheres:
            if not clause.matches(record):
                return False
        if self.grep is not None and self.grep.search(raw) is None:
            return False
        return True

    def to_dict(self) -> dict:
        return {
            "tools": list(self.tools),
            "min_ms": self.min_ms,
            "max_ms": self.max_ms,
            "errors": self.errors_only,
            "where": [clause.source for clause in self.wheres],
            "grep": self.grep.pattern if self.grep is not None else None,
            "ignore_case": self.ignore_case,
            "limit": self.limit,
        }
