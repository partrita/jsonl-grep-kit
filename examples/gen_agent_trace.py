"""Deterministic generator for examples/agent_trace.jsonl.

Run from the repository root:  python examples/gen_agent_trace.py
The generated file is committed; this script exists so the fixture can be
regenerated or extended without hand-editing 240 JSON lines.

It is intentionally NOT part of the package (examples only) and has no deps.
"""

from __future__ import annotations

import json
import random
from datetime import datetime, timedelta, timezone
from pathlib import Path

RNG = random.Random(20261229)

QUERIES = [
    "retry policy exponential backoff",
    "anthropic rate limit headers",
    "github actions cache pip",
    "jsonl streaming parser python",
    "duckdb read_ndjson auto detect",
    "httpx timeout connect read",
    "pytest monkeypatch capsys",
    "ruff ignore E501 line length",
    "postgres index jsonb path",
    "oauth token refresh clock skew",
    "asyncio task group cancel",
    "sqlite wal checkpoint",
]

URLS = [
    "https://docs.python.org/3/library/json.html",
    "https://docs.astral.sh/uv/guides/projects/",
    "https://www.rfc-editor.org/rfc/rfc9110",
    "https://api.github.com/repos/partrita/llm-cost-calc",
    "https://duckdb.org/docs/data/json/overview",
    "https://httpwg.org/specs/rfc9110.html#field.retry-after",
    "https://peps.python.org/pep-0621/",
    "https://docs.pytest.org/en/stable/how-to/capture-stdout-stderr.html",
]

TABLES = ["agent_runs", "tool_calls", "token_usage", "doc_chunks", "eval_results"]


def iso(dt: datetime) -> str:
    return dt.strftime("%Y-%m-%dT%H:%M:%S.") + f"{dt.microsecond // 1000:03d}Z"


def parse_ts(value: str | None) -> datetime | None:
    if not value:
        return None
    return datetime.strptime(value, "%Y-%m-%dT%H:%M:%S.%fZ").replace(tzinfo=timezone.utc)


START = datetime(2026, 12, 28, 9, 12, 1, 120000, tzinfo=timezone.utc)


def build() -> list[dict]:
    records: list[dict] = []
    clock = START
    runs = 8
    for run_index in range(runs):
        run_id = f"run_{run_index + 1:02d}_{RNG.choice(['docs', 'triage', 'eval', 'crawl'])}"
        task = RNG.choice(
            [
                "Summarise the retry guidance in the HTTP RFC and list 5 pitfalls.",
                "Find every README link that 404s in the tools monorepo.",
                "Compare token spend of the planner across the last two weeks.",
                "Collect the top 20 issues mentioning 'streaming jsonl' and cluster them.",
            ]
        )
        records.append(
            {
                "ts": iso(clock),
                "run_id": run_id,
                "step": 0,
                "type": "run_start",
                "level": "info",
                "tool": {"name": "planner"},
                "message": f"start: {task}",
                "duration_ms": RNG.randint(3, 9),
            }
        )
        clock += timedelta(seconds=RNG.randint(1, 4), milliseconds=RNG.randint(0, 900))

        step = 1
        steps_in_run = RNG.randint(22, 34)
        while step < steps_in_run:
            roll = RNG.random()
            if roll < 0.24:
                prompt = RNG.randint(640, 1900)
                completion = RNG.randint(90, 420)
                records.append(
                    {
                        "ts": iso(clock),
                        "run_id": run_id,
                        "step": step,
                        "type": "llm_call",
                        "tool": {"name": "planner"},
                        "model": "claude-sonnet-4-5",
                        "status": "ok",
                        "duration_ms": RNG.randint(380, 2400),
                        "usage": {
                            "prompt_tokens": prompt,
                            "completion_tokens": completion,
                            "total_tokens": prompt + completion,
                        },
                        "message": RNG.choice(
                            [
                                "plan: search docs, then open 2 pages",
                                "decide: call search with refined query",
                                "answer draft ready (3 bullets)",
                                "reflect: one source looked stale, retry",
                            ]
                        ),
                    }
                )
            elif roll < 0.46:
                query = RNG.choice(QUERIES)
                records.append(
                    {
                        "timestamp": iso(clock),
                        "run_id": run_id,
                        "step": step,
                        "tool_name": "search",
                        "latency_ms": RNG.randint(210, 1750),
                        "level": "info",
                        "input": {"query": query, "top_k": 5},
                        "message": f'{RNG.randint(0, 9)} hits for "{query}"',
                    }
                )
            elif roll < 0.62:
                url = RNG.choice(URLS)
                records.append(
                    {
                        "ts": iso(clock),
                        "run_id": run_id,
                        "step": step,
                        "tool": "browser",
                        "elapsed_ms": RNG.randint(900, 9200),
                        "status": "ok",
                        "url": url,
                        "message": f"fetched {url} ({RNG.randint(1800, 90000)} bytes)",
                    }
                )
            elif roll < 0.74:
                records.append(
                    {
                        "ts": iso(clock),
                        "run_id": run_id,
                        "step": step,
                        "name": "python",
                        "duration_ms": RNG.randint(45, 1300),
                        "status": "ok",
                        "message": RNG.choice(
                            [
                                "exec: parsed 42 rows -> DataFrame",
                                "exec: computed 95p latency = 3.2s",
                                "exec: wrote /tmp/out/summary.md",
                                "exec: assert max_tokens < budget -> True",
                            ]
                        ),
                    }
                )
            elif roll < 0.86:
                table = RNG.choice(TABLES)
                records.append(
                    {
                        "ts": iso(clock),
                        "run_id": run_id,
                        "step": step,
                        "tool_name": "database",
                        "latency_ms": RNG.randint(12, 640),
                        "status": "ok",
                        "message": f"SELECT count(*) FROM {table} -> {RNG.randint(120, 98000)} rows",
                    }
                )
            elif roll < 0.95:
                records.append(
                    {
                        "ts": iso(clock),
                        "run_id": run_id,
                        "step": step,
                        "type": "tool_call",
                        "function": {
                            "name": "filesystem",
                            "arguments": {"path": f"notes/{run_id}/step-{step}.md", "mode": "w"},
                        },
                        "duration_ms": RNG.randint(4, 90),
                        "status": "ok",
                        "message": "wrote notes file",
                    }
                )
            else:
                records.append(
                    {
                        "ts": iso(clock),
                        "run_id": run_id,
                        "step": step,
                        "tool": {"name": "filesystem"},
                        "duration_ms": RNG.randint(2, 25),
                        "level": "warn",
                        "message": "write outside workspace blocked: ../../etc/passwd",
                    }
                )
            step += 1
            clock += timedelta(seconds=RNG.randint(0, 3), milliseconds=RNG.randint(0, 900))

        records.append(
            {
                "ts": iso(clock),
                "run_id": run_id,
                "step": step,
                "type": "run_end",
                "level": "info",
                "tool": {"name": "planner"},
                "duration_ms": RNG.randint(2, 12),
                "message": "run finished: 1 task completed",
            }
        )
        clock += timedelta(minutes=RNG.randint(70, 250), seconds=RNG.randint(0, 59))

    # --- hand-placed error and slow events -------------------------------------
    def put(record: dict) -> None:
        records.append(record)

    run_ids = sorted({r["run_id"] for r in records if r.get("run_id")})
    all_times = [parse_ts(r.get("ts") or r.get("timestamp")) for r in records]
    t_min = min(t for t in all_times if t is not None)
    t_max = max(t for t in all_times if t is not None)

    def stamp(ticks: int) -> str:
        # ticks are 1/1200 of the trace span so hand-placed events always land inside it
        return iso(t_min + (t_max - t_min) * (ticks / 1200))

    errors = [
        # two 30 s browser timeouts (the slowest steps of the whole trace)
        {
            "ts": stamp(210),
            "run_id": run_ids[2],
            "step": 42,
            "tool": "browser",
            "elapsed_ms": 30077,
            "status": "error",
            "url": "https://httpwg.org/specs/rfc9110.html#field.retry-after",
            "error": {"type": "TimeoutError", "message": "navigation timeout after 30000ms"},
        },
        {
            "ts": stamp(415),
            "run_id": run_ids[4],
            "step": 18,
            "tool": "browser",
            "elapsed_ms": 30012,
            "status": "error",
            "url": "https://duckdb.org/docs/data/json/overview",
            "error": {"type": "TimeoutError", "message": "navigation timeout after 30000ms"},
        },
        {
            "ts": stamp(470),
            "run_id": run_ids[5],
            "step": 27,
            "tool_name": "database",
            "latency_ms": 10004,
            "status": "error",
            "error": "connection reset by peer",
            "message": "SELECT * FROM eval_results WHERE score < 0.5",
        },
        # one slow but successful browser crawl
        {
            "ts": stamp(120),
            "run_id": run_ids[1],
            "step": 11,
            "tool": "browser",
            "elapsed_ms": 18400,
            "status": "ok",
            "url": "https://docs.astral.sh/uv/guides/projects/",
            "message": "rendered 14 pages for docs crawl (JS hydration)",
        },
        {
            "ts": stamp(95),
            "run_id": run_ids[1],
            "step": 6,
            "tool_name": "search",
            "latency_ms": 9120,
            "level": "warn",
            "message": "slow index shard: 9120ms for 5 hits",
        },
        # 10 s browser timeout from a shorter per-step budget
        {
            "ts": stamp(300),
            "run_id": run_ids[3],
            "step": 9,
            "tool": "browser",
            "elapsed_ms": 10000,
            "status": "error",
            "url": "https://peps.python.org/pep-0621/",
            "error": {"type": "TimeoutError", "message": "navigation timeout after 10000ms (low budget)"},
        },
        # LLM rate limits
        {
            "ts": stamp(55),
            "run_id": run_ids[0],
            "step": 8,
            "type": "llm_call",
            "tool": {"name": "planner"},
            "model": "claude-sonnet-4-5",
            "duration_ms": 1430,
            "level": "error",
            "usage": {"prompt_tokens": 1520, "completion_tokens": 0, "total_tokens": 1520},
            "error": {"type": "RateLimitError", "message": "429 Too Many Requests; retry after 18s"},
        },
        {
            "ts": stamp(58),
            "run_id": run_ids[0],
            "step": 9,
            "type": "llm_call",
            "tool": {"name": "planner"},
            "model": "claude-sonnet-4-5",
            "duration_ms": 1180,
            "level": "error",
            "usage": {"prompt_tokens": 1520, "completion_tokens": 0, "total_tokens": 1520},
            "error": {"type": "RateLimitError", "message": "429 Too Many Requests; retry after 18s"},
        },
        {
            "ts": stamp(488),
            "run_id": run_ids[6],
            "step": 14,
            "type": "llm_call",
            "tool": {"name": "planner"},
            "model": "claude-sonnet-4-5",
            "duration_ms": 990,
            "level": "error",
            "usage": {"prompt_tokens": 2104, "completion_tokens": 0, "total_tokens": 2104},
            "error": {"type": "RateLimitError", "message": "429 Too Many Requests; retry after 31s"},
        },
        # tool failures
        {
            "ts": stamp(140),
            "run_id": run_ids[1],
            "step": 19,
            "name": "python",
            "duration_ms": 128,
            "status": "failed",
            "error": "SyntaxError: invalid syntax (line 4)",
            "message": "exec: df.groupby('tool').agg(len)",
        },
        {
            "ts": stamp(360),
            "run_id": run_ids[4],
            "step": 23,
            "tool_name": "search",
            "latency_ms": 655,
            "status": "error",
            "error": {"type": "ToolError", "message": "search backend returned 502"},
        },
        {
            "ts": stamp(505),
            "run_id": run_ids[6],
            "step": 30,
            "type": "tool_call",
            "function": {"name": "filesystem", "arguments": {"path": "/root/.ssh/id_rsa", "mode": "r"}},
            "duration_ms": 7,
            "status": "error",
            "error": {"type": "PermissionError", "message": "path outside allowed roots: /root/.ssh/id_rsa"},
        },
        {
            "ts": stamp(520),
            "run_id": run_ids[7],
            "step": 12,
            "tool_name": "database",
            "latency_ms": 312,
            "status": "error",
            "error": "connection reset by peer",
        },
        {
            "ts": stamp(530),
            "run_id": run_ids[7],
            "step": 13,
            "tool_name": "database",
            "latency_ms": 480,
            "error": {"type": "ValidationError", "message": "column 'score' does not exist"},
        },
        {
            "ts": stamp(545),
            "run_id": run_ids[7],
            "step": 15,
            "tool": "browser",
            "elapsed_ms": 2205,
            "status": "error",
            "url": "not-a-url",
            "error": {"type": "ValidationError", "message": "url must start with http:// or https://"},
        },
        {
            "ts": stamp(560),
            "run_id": run_ids[7],
            "step": 16,
            "type": "llm_call",
            "tool": {"name": "planner"},
            "model": "claude-sonnet-4-5",
            "duration_ms": 2760,
            "level": "error",
            "usage": {"prompt_tokens": 3890, "completion_tokens": 0, "total_tokens": 3890},
            "error": {"type": "ContextLengthError", "message": "prompt is 412k tokens; limit is 200k"},
        },
    ]
    for record in errors:
        put(record)

    records.sort(key=lambda r: (r.get("ts") or r.get("timestamp") or "", r.get("step", 0)))
    return records


def main() -> None:
    out = Path(__file__).with_name("agent_trace.jsonl")
    records = build()
    with out.open("w", encoding="utf-8", newline="\n") as handle:
        for record in records:
            handle.write(json.dumps(record, ensure_ascii=False) + "\n")
    print(f"wrote {len(records)} records to {out}")


if __name__ == "__main__":
    main()
