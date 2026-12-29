"""Text, Markdown and JSON rendering for filter results and summaries."""

from __future__ import annotations

import json
from typing import Any

from .records import detail, display_status, latency_ms, timestamp, tool_name
from .stats import NO_TOOL, Summary

# ---------------------------------------------------------------------------
# small formatting helpers
# ---------------------------------------------------------------------------


def _int(value: float | None, dash: str = "-") -> str:
    if value is None:
        return dash
    return f"{round(value):,}"


def _num(value: float | None, digits: int = 0, dash: str = "-") -> str:
    if value is None:
        return dash
    if digits:
        return f"{value:,.{digits}f}"
    return f"{round(value):,}"


def _pct(rate: float) -> str:
    return f"{rate * 100:.1f}%"


def _cell(text: str) -> str:
    """Make text safe for a Markdown table cell."""
    return text.replace("\\", "\\\\").replace("|", "\\|").replace("\n", " ")


def _truncate(text: str, width: int) -> str:
    if len(text) <= width:
        return text
    return text[: width - 1].rstrip() + "…"


def _table(headers: list[str], rows: list[list[str]], right: set[int] | None = None) -> list[str]:
    """Aligned plain-text table; ``right`` holds column indexes to right-align."""
    right = right or set()
    widths = [len(h) for h in headers]
    for row in rows:
        for i, cell in enumerate(row):
            widths[i] = max(widths[i], len(cell))
    lines = []
    header = "  ".join(
        h.rjust(widths[i]) if i in right else h.ljust(widths[i]) for i, h in enumerate(headers)
    )
    lines.append(header.rstrip())
    for row in rows:
        line = "  ".join(
            cell.rjust(widths[i]) if i in right else cell.ljust(widths[i]) for i, cell in enumerate(row)
        )
        lines.append(line.rstrip())
    return lines


# ---------------------------------------------------------------------------
# filter
# ---------------------------------------------------------------------------


def filter_terms(spec_dict: dict[str, Any]) -> str:
    """One-line description of the active filter options."""
    terms: list[str] = []
    for tool in spec_dict.get("tools") or []:
        terms.append(f"--tool {tool}")
    if spec_dict.get("min_ms") is not None:
        terms.append(f"--min-ms {spec_dict['min_ms']:g}")
    if spec_dict.get("max_ms") is not None:
        terms.append(f"--max-ms {spec_dict['max_ms']:g}")
    if spec_dict.get("errors"):
        terms.append("--errors")
    for clause in spec_dict.get("where") or []:
        terms.append(f"--where {clause}")
    if spec_dict.get("grep") is not None:
        terms.append(f"--grep {spec_dict['grep']}")
    if spec_dict.get("ignore_case"):
        terms.append("--ignore-case")
    if spec_dict.get("limit") is not None:
        terms.append(f"--limit {spec_dict['limit']}")
    return " ".join(terms) if terms else "(none: all records)"


def filter_row(ordinal: int, record: dict) -> list[str]:
    lat = latency_ms(record)
    return [
        str(ordinal),
        timestamp(record) or "-",
        tool_name(record) or "-",
        _int(lat),
        display_status(record),
        detail(record, width=84),
    ]


def render_filter_text(matches: list[Any], scanned: int, bad_lines: int, files: int) -> str:
    lines: list[str] = []
    if matches:
        rows = [filter_row(i, m.record) for i, m in enumerate(matches, 1)]
        lines.extend(_table(["#", "TIMESTAMP", "TOOL", "MS", "STATUS", "DETAIL"], rows, right={0, 3}))
    else:
        lines.append("(no records matched)")
    lines.append("")
    lines.append(f"{len(matches)} of {scanned} records matched · {files} file(s) · {bad_lines} bad line(s)")
    return "\n".join(lines) + "\n"


def render_filter_markdown(
    matches: list[Any], scanned: int, bad_lines: int, files: int, spec_dict: dict
) -> str:
    lines: list[str] = ["## jsonl-grep-kit filter", ""]
    lines.append(
        f"**{len(matches)}** of **{scanned}** records matched from {files} file(s) · {bad_lines} bad line(s)"
    )
    lines.append("")
    lines.append(f"Filters: `{filter_terms(spec_dict)}`")
    lines.append("")
    if matches:
        lines.append("| # | timestamp | tool | ms | status | detail |")
        lines.append("|--:|---|---|--:|---|---|")
        for i, m in enumerate(matches, 1):
            cells = [_cell(c) for c in filter_row(i, m.record)]
            lines.append("| " + " | ".join(cells) + " |")
    else:
        lines.append("_No records matched._")
    lines.append("")
    return "\n".join(lines)


def render_filter_json(matches: list[Any], scanned: int, bad_lines: int, files: int, spec_dict: dict) -> str:
    payload = {
        "tool": "jsonl-grep-kit",
        "version": _version(),
        "filters": spec_dict,
        "files": files,
        "scanned": scanned,
        "matched": len(matches),
        "bad_lines": bad_lines,
        "records": [{"file": m.file, "line": m.line, "record": m.record} for m in matches],
    }
    return json.dumps(payload, ensure_ascii=False, indent=2) + "\n"


def render_filter_jsonl(matches: list[Any]) -> str:
    return "".join(m.raw + "\n" for m in matches)


# ---------------------------------------------------------------------------
# summary: text
# ---------------------------------------------------------------------------


def _inputs_line(inputs: list[str]) -> str:
    if len(inputs) <= 3:
        return ", ".join(inputs)
    return ", ".join(inputs[:3]) + f" (+{len(inputs) - 3} more)"


def render_summary_text(summary: Summary) -> str:
    lat = summary.latency
    lines: list[str] = []
    lines.append(f"jsonl-grep-kit summary · {len(summary.inputs)} file(s) · {summary.records} records")
    lines.append("")
    lines.append(f"  Inputs       {_inputs_line(summary.inputs)}")
    lines.append(f"  Records      {summary.records:,} valid · {summary.bad_lines:,} bad line(s) skipped")
    if summary.first_ts and summary.last_ts:
        lines.append(f"  Time range   {summary.first_ts} → {summary.last_ts}")
    else:
        lines.append("  Time range   (no timestamp field found)")
    if lat.count:
        lines.append(
            f"  Latency      mean {_num(lat.mean)} ms · p50 {_int(lat.percentile(50))} ms · "
            f"p95 {_int(lat.percentile(95))} ms · max {_num(lat.max)} ms ({lat.count:,}/{summary.records:,} measured)"
        )
    else:
        lines.append("  Latency      (no latency field found: latency_ms, duration_ms, elapsed_ms, ...)")
    lines.append(
        f"  Errors       {summary.error_count:,} ({_pct(summary.error_rate)}) · "
        f"{len(summary.error_messages):,} distinct message(s)"
    )
    per_record = summary.tokens_per_record()
    if summary.token_records:
        lines.append(
            f"  Tokens       {summary.tokens_total:,} total · {summary.tokens_prompt:,} prompt · "
            f"{summary.tokens_completion:,} completion · {_num(per_record)} / record"
        )
    else:
        lines.append("  Tokens       (no usage/token fields found)")
    lines.append("")

    ranked = summary.ranked_tools()
    shown = ranked[: summary.top]
    if shown:
        lines.append(f"  TOOLS (top {len(shown)} of {len(ranked)} by calls)")
        rows = [
            [
                name,
                f"{st.calls:,}",
                f"{st.errors:,}",
                _pct(st.error_rate),
                _num(st.latency.mean),
                _int(st.latency.percentile(50)),
                _int(st.latency.percentile(95)),
                _num(st.latency.max),
                f"{st.tokens_total:,}",
            ]
            for name, st in shown
        ]
        for line in _table(
            ["TOOL", "CALLS", "ERRORS", "ERR%", "MEAN", "P50", "P95", "MAX", "TOKENS"],
            rows,
            right={1, 2, 3, 4, 5, 6, 7, 8},
        ):
            lines.append("  " + line)
        if len(ranked) > len(shown):
            lines.append(f"  … +{len(ranked) - len(shown)} more tool(s) (use --top to show more)")
    else:
        lines.append("  TOOLS (no tool field found in any record)")
    lines.append("")

    if summary.statuses:
        lines.append("  STATUS")
        for label, count in sorted(summary.statuses.items(), key=lambda item: (-item[1], item[0])):
            lines.append(f"    {label:<12} {count:,}")
        lines.append("")

    slow = summary.slowest()
    if slow:
        lines.append(f"  SLOWEST STEPS (top {len(slow)})")
        rows = [
            [
                str(i),
                _int(step.ms),
                step.tool or NO_TOOL,
                step.timestamp or "-",
                step.status,
                step.detail,
            ]
            for i, step in enumerate(slow, 1)
        ]
        for line in _table(["#", "MS", "TOOL", "TIMESTAMP", "STATUS", "DETAIL"], rows, right={0, 1}):
            lines.append("  " + line)
        lines.append("")

    errors = summary.top_errors()
    if errors:
        total_distinct = len(summary.error_messages)
        lines.append(f"  TOP ERROR MESSAGES (top {len(errors)} of {total_distinct})")
        for message, count in errors:
            lines.append(f"    {count:>5,}  {message}")
        lines.append("")

    return "\n".join(lines).rstrip("\n") + "\n"


# ---------------------------------------------------------------------------
# summary: markdown
# ---------------------------------------------------------------------------


def render_summary_markdown(summary: Summary) -> str:
    lat = summary.latency
    lines: list[str] = []
    lines.append("## jsonl-grep-kit summary")
    lines.append("")
    lines.append(
        f"**{summary.records:,} records** from {len(summary.inputs)} file(s) · "
        f"{summary.bad_lines:,} bad line(s) · **{summary.error_count:,} errors ({_pct(summary.error_rate)})**"
    )
    lines.append("")
    lines.append("| Metric | Value |")
    lines.append("|---|---|")
    if summary.first_ts and summary.last_ts:
        lines.append(f"| Time range | `{summary.first_ts}` → `{summary.last_ts}` |")
    else:
        lines.append("| Time range | (no timestamp field found) |")
    if lat.count:
        lines.append(
            f"| Latency (ms) | mean {_num(lat.mean)} · p50 {_int(lat.percentile(50))} · "
            f"p95 {_int(lat.percentile(95))} · max {_num(lat.max)} ({lat.count:,} measured) |"
        )
    else:
        lines.append("| Latency (ms) | (no latency field found) |")
    lines.append(
        f"| Errors | {summary.error_count:,} ({_pct(summary.error_rate)}) · "
        f"{len(summary.error_messages):,} distinct messages |"
    )
    if summary.token_records:
        per_record = summary.tokens_per_record()
        lines.append(
            f"| Tokens | {summary.tokens_total:,} total · {summary.tokens_prompt:,} prompt · "
            f"{summary.tokens_completion:,} completion · {_num(per_record)} / record |"
        )
    else:
        lines.append("| Tokens | (no usage/token fields found) |")
    lines.append("")

    ranked = summary.ranked_tools()
    shown = ranked[: summary.top]
    lines.append(f"### Tools (top {len(shown)} of {len(ranked)} by calls)")
    lines.append("")
    if shown:
        lines.append("| Tool | Calls | Errors | Err% | Mean ms | p50 ms | p95 ms | Max ms | Tokens |")
        lines.append("|---|---:|---:|---:|---:|---:|---:|---:|---:|")
        for name, st in shown:
            lines.append(
                "| "
                + " | ".join(
                    [
                        _cell(name),
                        f"{st.calls:,}",
                        f"{st.errors:,}",
                        _pct(st.error_rate),
                        _num(st.latency.mean),
                        _int(st.latency.percentile(50)),
                        _int(st.latency.percentile(95)),
                        _num(st.latency.max),
                        f"{st.tokens_total:,}",
                    ]
                )
                + " |"
            )
    else:
        lines.append("_No tool field found in any record._")
    lines.append("")

    if summary.statuses:
        lines.append("### Status")
        lines.append("")
        lines.append("| Status | Count |")
        lines.append("|---|---:|")
        for label, count in sorted(summary.statuses.items(), key=lambda item: (-item[1], item[0])):
            lines.append(f"| {_cell(label)} | {count:,} |")
        lines.append("")

    slow = summary.slowest()
    lines.append(f"### Slowest steps (top {len(slow)})")
    lines.append("")
    if slow:
        lines.append("| # | ms | tool | timestamp | status | detail |")
        lines.append("|--:|---:|---|---|---|---|")
        for i, step in enumerate(slow, 1):
            lines.append(
                "| "
                + " | ".join(
                    [
                        str(i),
                        _int(step.ms),
                        _cell(step.tool or NO_TOOL),
                        _cell(step.timestamp or "-"),
                        _cell(step.status),
                        _cell(step.detail) or " ",
                    ]
                )
                + " |"
            )
    else:
        lines.append("_No latency field found in any record._")
    lines.append("")

    errors = summary.top_errors()
    if errors:
        lines.append(f"### Top error messages (top {len(errors)} of {len(summary.error_messages)})")
        lines.append("")
        lines.append("| Count | Message |")
        lines.append("|---:|---|")
        for message, count in errors:
            lines.append(f"| {count:,} | {_cell(message)} |")
        lines.append("")

    return "\n".join(lines).rstrip("\n") + "\n"


# ---------------------------------------------------------------------------
# summary: json
# ---------------------------------------------------------------------------


def render_summary_json(summary: Summary) -> str:
    return json.dumps(summary.to_dict(), ensure_ascii=False, indent=2) + "\n"


def _version() -> str:
    from . import __version__

    return __version__
