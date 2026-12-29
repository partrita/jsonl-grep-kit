"""Online (single-pass, bounded-memory) aggregation for ``jsonl-grep-kit summary``.

Nothing here keeps the records themselves: the only per-record state that is
retained is a fixed-size top-N heap of the slowest steps and counters/histograms.
"""

from __future__ import annotations

import heapq
import math
from collections import Counter
from dataclasses import dataclass, field
from typing import Any

from .records import (
    detail,
    display_status,
    error_summary,
    is_error,
    latency_ms,
    timestamp,
    tokens,
    tool_name,
)

#: Tool label used for records that carry no tool field.
NO_TOOL = "(none)"


class Histogram:
    """Bounded log-linear histogram for approximate latency percentiles.

    Values below ``LINEAR_LIMIT`` ms get one exact 1 ms bucket each; values at
    or above it are bucketed with 16 buckets per power of two (about 4.4 %
    resolution).  Memory is therefore bounded no matter how many records are
    streamed.  ``count``, ``total``, ``min`` and ``max`` are exact.
    """

    LINEAR_LIMIT = 1024.0
    RESOLUTION = 16

    __slots__ = ("buckets", "count", "total", "min", "max")

    def __init__(self) -> None:
        self.buckets: dict[int, int] = {}
        self.count = 0
        self.total = 0.0
        self.min: float | None = None
        self.max: float | None = None

    @classmethod
    def _index(cls, value: float) -> int:
        if value < 0:
            return 0
        if value < cls.LINEAR_LIMIT:
            return int(value)
        return int(cls.LINEAR_LIMIT) + int(math.log2(value / cls.LINEAR_LIMIT) * cls.RESOLUTION)

    @classmethod
    def _value(cls, index: int) -> float:
        if index < cls.LINEAR_LIMIT:
            # 1 ms buckets: integer latencies are reported exactly
            return float(index)
        return cls.LINEAR_LIMIT * (2.0 ** ((index - cls.LINEAR_LIMIT + 0.5) / cls.RESOLUTION))

    def add(self, value: float) -> None:
        number = float(value)
        self.count += 1
        self.total += number
        if self.min is None or number < self.min:
            self.min = number
        if self.max is None or number > self.max:
            self.max = number
        index = self._index(number)
        self.buckets[index] = self.buckets.get(index, 0) + 1

    @property
    def mean(self) -> float | None:
        return self.total / self.count if self.count else None

    def percentile(self, pct: float) -> float | None:
        """Nearest-rank percentile from the histogram buckets (rounded to an int)."""
        if not self.count:
            return None
        rank = max(1, math.ceil(pct / 100.0 * self.count))
        seen = 0
        for index in sorted(self.buckets):
            seen += self.buckets[index]
            if seen >= rank:
                return round(self._value(index))
        return round(self.max) if self.max is not None else None

    def to_dict(self) -> dict[str, Any]:
        return {
            "count": self.count,
            "mean": round(self.mean, 1) if self.mean is not None else None,
            "p50": self.percentile(50),
            "p95": self.percentile(95),
            "min": round(self.min, 1) if self.min is not None else None,
            "max": round(self.max, 1) if self.max is not None else None,
        }


@dataclass
class ToolStats:
    calls: int = 0
    errors: int = 0
    latency: Histogram = field(default_factory=Histogram)
    tokens_total: int = 0
    tokens_prompt: int = 0
    tokens_completion: int = 0
    token_records: int = 0

    def add(self, is_err: bool, lat: float | None, tok: tuple[int | None, int | None, int | None]) -> None:
        self.calls += 1
        if is_err:
            self.errors += 1
        if lat is not None:
            self.latency.add(lat)
        total, prompt, completion = tok
        if total is not None:
            self.token_records += 1
            self.tokens_total += total
            self.tokens_prompt += prompt or 0
            self.tokens_completion += completion or 0

    @property
    def error_rate(self) -> float:
        return self.errors / self.calls if self.calls else 0.0

    def to_dict(self) -> dict[str, Any]:
        return {
            "name": "",
            "calls": self.calls,
            "errors": self.errors,
            "error_rate": round(self.error_rate, 4),
            "latency_ms": self.latency.to_dict(),
            "tokens": {
                "total": self.tokens_total,
                "prompt": self.tokens_prompt,
                "completion": self.tokens_completion,
                "records": self.token_records,
            },
        }


@dataclass
class Step:
    """A single (slowest N) step retained in the bounded heap."""

    ms: float
    seq: int
    file: str
    line: int
    timestamp: str | None
    tool: str | None
    status: str
    detail: str

    def to_dict(self) -> dict[str, Any]:
        return {
            "ms": round(self.ms, 1),
            "file": self.file,
            "line": self.line,
            "timestamp": self.timestamp,
            "tool": self.tool,
            "status": self.status,
            "detail": self.detail,
        }


class Summary:
    """Online summary over one or more JSONL inputs."""

    def __init__(self, inputs: list[str], top: int = 5) -> None:
        self.inputs = list(inputs)
        self.top = top
        self.records = 0
        self.bad_lines = 0
        self.first_ts: str | None = None
        self.last_ts: str | None = None
        self.latency = Histogram()
        self.tools: dict[str, ToolStats] = {}
        self.statuses: Counter[str] = Counter()
        self.error_messages: Counter[str] = Counter()
        self.error_count = 0
        self.tokens_total = 0
        self.tokens_prompt = 0
        self.tokens_completion = 0
        self.token_records = 0
        self._slow: list[tuple[float, int, Step]] = []
        self._seq = 0

    # -- ingestion ---------------------------------------------------------
    def add(self, record: dict, file: str, line: int) -> None:
        self.records += 1
        self._seq += 1
        err = is_error(record)
        lat = latency_ms(record)
        tool = tool_name(record)
        tok = tokens(record)

        ts = timestamp(record)
        if ts:
            if self.first_ts is None or ts < self.first_ts:
                self.first_ts = ts
            if self.last_ts is None or ts > self.last_ts:
                self.last_ts = ts

        stats = self.tools.get(tool or NO_TOOL)
        if stats is None:
            stats = ToolStats()
            self.tools[tool or NO_TOOL] = stats
        stats.add(err, lat, tok)

        if lat is not None:
            self.latency.add(lat)

        self.statuses[display_status(record)] += 1

        if err:
            self.error_count += 1
            message = error_summary(record, width=120) or "error"
            self.error_messages[message] += 1

        total, prompt, completion = tok
        if total is not None:
            self.token_records += 1
            self.tokens_total += total
            self.tokens_prompt += prompt or 0
            self.tokens_completion += completion or 0

        if lat is not None:
            step = Step(
                ms=lat,
                seq=self._seq,
                file=file,
                line=line,
                timestamp=ts,
                tool=tool,
                status=display_status(record),
                detail=detail(record, width=72),
            )
            if len(self._slow) < self.top:
                # Heap key: smallest latency (and latest sequence on ties) is evicted first.
                heapq.heappush(self._slow, (lat, -self._seq, step))
            elif (lat, -self._seq) > (self._slow[0][0], self._slow[0][1]):
                heapq.heapreplace(self._slow, (lat, -self._seq, step))

    # -- results -----------------------------------------------------------
    @property
    def error_rate(self) -> float:
        return self.error_count / self.records if self.records else 0.0

    def ranked_tools(self) -> list[tuple[str, ToolStats]]:
        return sorted(self.tools.items(), key=lambda item: (-item[1].calls, item[0]))

    def slowest(self) -> list[Step]:
        return sorted((entry[2] for entry in self._slow), key=lambda s: (-s.ms, s.seq))

    def top_errors(self) -> list[tuple[str, int]]:
        return sorted(self.error_messages.items(), key=lambda item: (-item[1], item[0]))[: self.top]

    def tokens_per_record(self) -> float | None:
        if not self.token_records:
            return None
        return self.tokens_total / self.token_records

    def to_dict(self) -> dict[str, Any]:
        ranked = self.ranked_tools()
        tools = []
        for name, stats in ranked:
            entry = stats.to_dict()
            entry["name"] = name
            tools.append(entry)
        per_record = self.tokens_per_record()
        return {
            "tool": "jsonl-grep-kit",
            "version": _version(),
            "inputs": self.inputs,
            "records": self.records,
            "bad_lines": self.bad_lines,
            "time_range": {"first": self.first_ts, "last": self.last_ts},
            "latency_ms": self.latency.to_dict(),
            "errors": {
                "count": self.error_count,
                "rate": round(self.error_rate, 4),
                "distinct_messages": len(self.error_messages),
            },
            "statuses": dict(sorted(self.statuses.items(), key=lambda item: (-item[1], item[0]))),
            "tools_total": len(self.tools),
            "tools": tools,
            "slowest_steps": [step.to_dict() for step in self.slowest()],
            "top_errors": [{"message": message, "count": count} for message, count in self.top_errors()],
            "tokens": {
                "total": self.tokens_total,
                "prompt": self.tokens_prompt,
                "completion": self.tokens_completion,
                "records": self.token_records,
                "mean_per_record": round(per_record, 1) if per_record is not None else None,
            },
        }


def _version() -> str:
    from . import __version__

    return __version__
