import gzip
import json

import pytest

from jsonl_grep_kit import __version__
from jsonl_grep_kit.cli import main

RECORDS = [
    {
        "ts": "2026-12-29T10:00:00Z",
        "tool": "search",
        "latency_ms": 120,
        "status": "ok",
        "message": "fast search",
        "usage": {"prompt_tokens": 70, "completion_tokens": 30, "total_tokens": 100},
    },
    {
        "ts": "2026-12-29T10:00:01Z",
        "tool": "browser",
        "duration_ms": 5000,
        "status": "ok",
        "message": "slow page",
        "step": 2,
    },
    {
        "ts": "2026-12-29T10:00:02Z",
        "tool": {"name": "planner"},
        "duration_ms": 800,
        "level": "error",
        "error": {"type": "RateLimitError", "message": "429 Too Many Requests"},
        "usage": {"prompt_tokens": 600, "completion_tokens": 100, "total_tokens": 700},
    },
    {
        "ts": "2026-12-29T10:00:03Z",
        "tool_name": "python",
        "elapsed_ms": 40,
        "status": "failed",
        "error": "SyntaxError: invalid syntax",
        "step": 4,
    },
    {
        "timestamp": "2026-12-29T10:00:04Z",
        "function": {"name": "search"},
        "duration_ms": 310,
        "level": "info",
        "message": "second search",
        "step": 5,
    },
]


def write_jsonl(path, records):
    path.write_text("".join(json.dumps(r) + "\n" for r in records), encoding="utf-8")
    return path


@pytest.fixture
def trace(tmp_path):
    return write_jsonl(tmp_path / "trace.jsonl", RECORDS)


# ---------------------------------------------------------------------------
# basic commands
# ---------------------------------------------------------------------------


def test_version_subcommand(capsys):
    assert main(["version"]) == 0
    assert capsys.readouterr().out.strip() == f"jsonl-grep-kit {__version__}"


def test_version_flag(capsys):
    assert main(["--version"]) == 0
    assert f"jsonl-grep-kit {__version__}" in capsys.readouterr().out


def test_help_returns_zero(capsys):
    assert main(["--help"]) == 0
    assert "filter" in capsys.readouterr().out


def test_no_command_is_usage_error(capsys):
    assert main([]) == 2
    assert "error" in capsys.readouterr().err


def test_unknown_command_is_usage_error(capsys):
    assert main(["explode"]) == 2


def test_unknown_option_is_usage_error(trace, capsys):
    assert main(["filter", str(trace), "--nope"]) == 2


def test_missing_file_is_input_error(tmp_path, capsys):
    assert main(["filter", str(tmp_path / "missing.jsonl")]) == 1
    assert "no such file" in capsys.readouterr().err


# ---------------------------------------------------------------------------
# filter
# ---------------------------------------------------------------------------


def test_filter_text_default(trace, capsys):
    assert main(["filter", str(trace)]) == 0
    out = capsys.readouterr().out
    lines = out.splitlines()
    assert lines[0].split()[:6] == ["#", "TIMESTAMP", "TOOL", "MS", "STATUS", "DETAIL"]
    assert "5 of 5 records matched" in lines[-1]
    assert lines[1].split()[0] == "1"
    assert "fast search" in lines[1]


def test_filter_tool(trace, capsys):
    assert main(["filter", str(trace), "--tool", "search"]) == 0
    out = capsys.readouterr().out
    assert "2 of 5 records matched" in out
    assert "fast search" in out and "second search" in out
    assert "slow page" not in out


def test_filter_multiple_tools_or(trace, capsys):
    assert main(["filter", str(trace), "--tool", "search", "--tool", "python"]) == 0
    assert "3 of 5 records matched" in capsys.readouterr().out


def test_filter_min_and_max_ms(trace, capsys):
    assert main(["filter", str(trace), "--min-ms", "300"]) == 0
    assert "3 of 5 records matched" in capsys.readouterr().out
    assert main(["filter", str(trace), "--min-ms", "300", "--max-ms", "1000"]) == 0
    assert "2 of 5 records matched" in capsys.readouterr().out


def test_filter_errors(trace, capsys):
    assert main(["filter", str(trace), "--errors"]) == 0
    out = capsys.readouterr().out
    assert "2 of 5 records matched" in out
    assert "RateLimitError: 429 Too Many Requests" in out
    assert "SyntaxError: invalid syntax" in out


def test_filter_where_nested(trace, capsys):
    assert main(["filter", str(trace), "--where", "usage.total_tokens>=500"]) == 0
    assert "1 of 5 records matched" in capsys.readouterr().out
    assert main(["filter", str(trace), "--where", "step=2"]) == 0
    assert "1 of 5 records matched" in capsys.readouterr().out


def test_filter_where_multiple_is_and(trace, capsys):
    argv = [
        "filter",
        str(trace),
        "--where",
        "tool.name~^(search|planner)$",
        "--where",
        "usage.total_tokens>=500",
    ]
    assert main(argv) == 0
    out = capsys.readouterr().out
    assert "1 of 5 records matched" in out
    assert "RateLimitError: 429 Too Many Requests" in out


def test_filter_grep_and_ignore_case(trace, capsys):
    assert main(["filter", str(trace), "--grep", "RATE", "--ignore-case"]) == 0
    assert "1 of 5 records matched" in capsys.readouterr().out
    assert main(["filter", str(trace), "--grep", "RATE"]) == 0
    assert "0 of 5 records matched" in capsys.readouterr().out


def test_filter_tool_ignore_case(trace, capsys):
    assert main(["filter", str(trace), "--tool", "SEARCH", "--ignore-case"]) == 0
    assert "2 of 5 records matched" in capsys.readouterr().out


def test_filter_limit(trace, capsys):
    assert main(["filter", str(trace), "--limit", "2", "--format", "json"]) == 0
    data = json.loads(capsys.readouterr().out)
    assert data["matched"] == 2
    assert data["scanned"] == 2
    assert len(data["records"]) == 2


def test_filter_output_json(trace, capsys):
    assert main(["filter", str(trace), "--errors", "--format", "json"]) == 0
    data = json.loads(capsys.readouterr().out)
    assert data["tool"] == "jsonl-grep-kit"
    assert data["matched"] == 2
    assert data["scanned"] == 5
    assert data["filters"]["errors"] is True
    assert [r["line"] for r in data["records"]] == [3, 4]
    assert data["records"][0]["record"]["tool"] == {"name": "planner"}


def test_filter_output_jsonl_is_raw_lines(trace, capsys):
    assert main(["filter", str(trace), "--tool", "search", "--format", "jsonl"]) == 0
    lines = capsys.readouterr().out.splitlines()
    assert len(lines) == 2
    assert json.loads(lines[0]) == RECORDS[0]
    assert json.loads(lines[1]) == RECORDS[4]


def test_filter_output_markdown(trace, capsys):
    assert main(["filter", str(trace), "--errors", "--format", "markdown"]) == 0
    out = capsys.readouterr().out
    assert out.startswith("## jsonl-grep-kit filter")
    assert "| # | timestamp | tool | ms | status | detail |" in out
    assert "Filters: `--errors`" in out
    assert (
        "| 1 | 2026-12-29T10:00:02Z | planner | 800 | error | RateLimitError: 429 Too Many Requests |" in out
    )


def test_filter_markdown_escapes_pipe(tmp_path, capsys):
    path = tmp_path / "pipe.jsonl"
    write_jsonl(path, [{"tool": "x", "message": "a|b", "latency_ms": 1}])
    assert main(["filter", str(path), "--format", "markdown"]) == 0
    assert "a\\|b" in capsys.readouterr().out


def test_filter_no_matches_text(trace, capsys):
    assert main(["filter", str(trace), "--tool", "nothing"]) == 0
    out = capsys.readouterr().out
    assert "(no records matched)" in out
    assert "0 of 5 records matched" in out


def test_filter_output_file(trace, tmp_path, capsys):
    out = tmp_path / "out.json"
    assert main(["filter", str(trace), "--errors", "--format", "json", "--output", str(out)]) == 0
    captured = capsys.readouterr()
    assert captured.out == ""
    assert "wrote filter report (2 match(es))" in captured.err
    assert json.loads(out.read_text(encoding="utf-8"))["matched"] == 2


def test_output_unwritable_is_usage_error(trace, tmp_path, capsys):
    out = tmp_path / "no" / "such" / "dir" / "out.txt"
    assert main(["filter", str(trace), "--output", str(out)]) == 2
    assert "cannot write output" in capsys.readouterr().err


# ---------------------------------------------------------------------------
# malformed lines
# ---------------------------------------------------------------------------


@pytest.fixture
def broken(tmp_path):
    path = tmp_path / "broken.jsonl"
    path.write_text(
        '{"tool": "search", "latency_ms": 10}\n'
        "\n"
        "not json\n"
        "[1, 2]\n"
        '{"tool": "python", "error": "boom", "latency_ms": 20,}\n'
        '{"tool": "python", "latency_ms": 30}\n',
        encoding="utf-8",
    )
    return path


def test_bad_lines_reported_and_exit_one(broken, capsys):
    assert main(["filter", str(broken)]) == 1
    captured = capsys.readouterr()
    assert "broken.jsonl:3: invalid JSON" in captured.err
    assert "broken.jsonl:4: expected a JSON object, got list" in captured.err
    assert "broken.jsonl:5: invalid JSON" in captured.err
    assert "2 of 2 records matched" in captured.out
    assert "3 bad line(s)" in captured.out


def test_skip_bad_silences_and_exits_zero(broken, capsys):
    assert main(["filter", str(broken), "--skip-bad"]) == 0
    captured = capsys.readouterr()
    assert captured.err == ""
    assert "3 bad line(s)" in captured.out


def test_strict_aborts_on_first_bad_line(broken, capsys):
    assert main(["filter", str(broken), "--strict"]) == 1
    captured = capsys.readouterr()
    assert "broken.jsonl:3: invalid JSON" in captured.err
    assert captured.out == ""


def test_skip_bad_and_strict_conflict(broken, capsys):
    assert main(["filter", str(broken), "--skip-bad", "--strict"]) == 2
    assert "cannot be combined" in capsys.readouterr().err


def test_summary_counts_bad_lines(broken, capsys):
    assert main(["summary", str(broken), "--format", "json"]) == 1
    data = json.loads(capsys.readouterr().out)
    assert data["records"] == 2
    assert data["bad_lines"] == 3


def test_many_bad_lines_are_capped(tmp_path, capsys):
    path = tmp_path / "many.jsonl"
    path.write_text("oops\n" * 30, encoding="utf-8")
    assert main(["filter", str(path)]) == 1
    err = capsys.readouterr().err
    assert err.count("invalid JSON") == 20
    assert "10 more malformed line(s) not shown (total 30)" in err


# ---------------------------------------------------------------------------
# invalid options -> exit 2
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(
    "extra",
    [
        ["--grep", "["],
        ["--where", "no-operator"],
        ["--where", "step~[bad"],
        ["--limit", "0"],
        ["--min-ms", "-1"],
        ["--max-ms", "-5"],
        ["--min-ms", "100", "--max-ms", "10"],
        ["--format", "xml"],
        ["--top", "0"],
    ],
)
def test_invalid_options_exit_two(trace, extra, capsys):
    command = "summary" if extra[0] == "--top" else "filter"
    assert main([command, str(trace), *extra]) == 2
    assert "error" in capsys.readouterr().err


# ---------------------------------------------------------------------------
# inputs: directories, gzip, encodings
# ---------------------------------------------------------------------------


def test_directory_input_is_expanded(tmp_path, capsys):
    logs = tmp_path / "logs"
    nested = logs / "nested"
    nested.mkdir(parents=True)
    skipped = logs / ".venv"
    skipped.mkdir()
    write_jsonl(logs / "a.jsonl", RECORDS[:2])
    write_jsonl(nested / "b.ndjson", RECORDS[2:3])
    write_jsonl(skipped / "ignored.jsonl", RECORDS[3:4])
    (logs / "notes.txt").write_text("not a trace\n", encoding="utf-8")
    assert main(["summary", str(logs), "--format", "json"]) == 0
    data = json.loads(capsys.readouterr().out)
    assert data["records"] == 3
    assert len(data["inputs"]) == 2


def test_directory_without_jsonl_is_input_error(tmp_path, capsys):
    empty = tmp_path / "empty"
    empty.mkdir()
    (empty / "readme.txt").write_text("hi", encoding="utf-8")
    assert main(["summary", str(empty)]) == 1
    assert "no .jsonl/.ndjson files" in capsys.readouterr().err


def test_gzip_input(tmp_path, capsys):
    path = tmp_path / "trace.jsonl.gz"
    with gzip.open(path, "wt", encoding="utf-8") as handle:
        for record in RECORDS:
            handle.write(json.dumps(record) + "\n")
    assert main(["summary", str(path), "--format", "json"]) == 0
    assert json.loads(capsys.readouterr().out)["records"] == 5


def test_non_utf8_input_is_input_error(tmp_path, capsys):
    path = tmp_path / "latin.jsonl"
    path.write_bytes(b'{"tool": "\xff\xfe"}\n')
    assert main(["summary", str(path)]) == 1
    assert "not valid UTF-8" in capsys.readouterr().err


def test_bom_is_stripped(tmp_path, capsys):
    path = tmp_path / "bom.jsonl"
    path.write_bytes(b"\xef\xbb\xbf" + json.dumps(RECORDS[0]).encode("utf-8") + b"\n")
    assert main(["summary", str(path), "--format", "json"]) == 0
    assert json.loads(capsys.readouterr().out)["records"] == 1


# ---------------------------------------------------------------------------
# summary rendering
# ---------------------------------------------------------------------------


def test_summary_text_sections(trace, capsys):
    assert main(["summary", str(trace)]) == 0
    out = capsys.readouterr().out
    assert "jsonl-grep-kit summary · 1 file(s) · 5 records" in out
    assert "Time range   2026-12-29T10:00:00Z → 2026-12-29T10:00:04Z" in out
    assert "Errors       2 (40.0%) · 2 distinct message(s)" in out
    assert "Tokens       800 total · 670 prompt · 130 completion · 400 / record" in out
    assert "TOOLS (top 4 of 4 by calls)" in out
    assert "SLOWEST STEPS (top 5)" in out
    assert "TOP ERROR MESSAGES (top 2 of 2)" in out
    assert "RateLimitError: 429 Too Many Requests" in out


def test_summary_markdown_sections(trace, capsys):
    assert main(["summary", str(trace), "--format", "markdown"]) == 0
    out = capsys.readouterr().out
    assert out.startswith("## jsonl-grep-kit summary")
    assert "### Tools (top 4 of 4 by calls)" in out
    assert "| Tool | Calls | Errors | Err% | Mean ms | p50 ms | p95 ms | Max ms | Tokens |" in out
    assert "### Status" in out
    assert "### Slowest steps (top 5)" in out
    assert "### Top error messages (top 2 of 2)" in out


def test_summary_top_limits_tables(trace, capsys):
    assert main(["summary", str(trace), "--top", "1", "--format", "text"]) == 0
    out = capsys.readouterr().out
    assert "TOOLS (top 1 of 4 by calls)" in out
    assert "+3 more tool(s)" in out
    assert "SLOWEST STEPS (top 1)" in out
    assert "TOP ERROR MESSAGES (top 1 of 2)" in out


def test_summary_json_fields(trace, capsys):
    assert main(["summary", str(trace), "--format", "json"]) == 0
    data = json.loads(capsys.readouterr().out)
    assert data["records"] == 5
    assert data["errors"] == {"count": 2, "rate": 0.4, "distinct_messages": 2}
    assert data["statuses"] == {"ok": 2, "error": 1, "failed": 1, "info": 1}
    assert data["tokens"]["total"] == 800
    assert data["tokens"]["records"] == 2
    assert data["tools_total"] == 4
    assert [t["name"] for t in data["tools"]] == ["search", "browser", "planner", "python"]
    assert data["slowest_steps"][0]["ms"] == 5000.0
    assert data["slowest_steps"][0]["tool"] == "browser"
    assert data["top_errors"][0]["count"] == 1


def test_summary_output_file(trace, tmp_path, capsys):
    out = tmp_path / "summary.md"
    assert main(["summary", str(trace), "--format", "markdown", "--output", str(out)]) == 0
    captured = capsys.readouterr()
    assert "wrote summary report (5 records)" in captured.err
    assert out.read_text(encoding="utf-8").startswith("## jsonl-grep-kit summary")


def test_summary_handles_missing_fields(tmp_path, capsys):
    path = tmp_path / "plain.jsonl"
    write_jsonl(path, [{"foo": 1}, {"bar": "x"}])
    assert main(["summary", str(path)]) == 0
    out = capsys.readouterr().out
    assert "(no timestamp field found)" in out
    assert "(no latency field found" in out
    assert "(no usage/token fields found)" in out
    assert "(none)" in out  # records without any tool field are bucketed as (none)


def test_summary_empty_file(tmp_path, capsys):
    path = tmp_path / "empty.jsonl"
    path.write_text("\n\n", encoding="utf-8")
    assert main(["summary", str(path), "--format", "json"]) == 0
    data = json.loads(capsys.readouterr().out)
    assert data["records"] == 0
    assert data["time_range"] == {"first": None, "last": None}


def test_summary_no_tool_records_use_placeholder(tmp_path, capsys):
    path = tmp_path / "notool.jsonl"
    write_jsonl(path, [{"latency_ms": 5, "status": "ok"}])
    assert main(["summary", str(path), "--format", "json"]) == 0
    data = json.loads(capsys.readouterr().out)
    assert data["tools"][0]["name"] == "(none)"
