import json
from pathlib import Path

from jsonl_grep_kit.cli import main

ROOT = Path(__file__).resolve().parents[1]
EXAMPLES = ROOT / "examples"


def run_in_root(monkeypatch, argv):
    monkeypatch.chdir(ROOT)
    return main(argv)


def test_committed_reports_match_fresh_runs(monkeypatch, capsys):
    cases = [
        (["summary", "examples/agent_trace.jsonl", "--format", "text"], "summary.txt"),
        (["summary", "examples/agent_trace.jsonl", "--format", "markdown"], "summary.md"),
        (["summary", "examples/agent_trace.jsonl", "--format", "json"], "summary.json"),
        (["filter", "examples/agent_trace.jsonl", "--errors", "--format", "text"], "errors.txt"),
        (["filter", "examples/agent_trace.jsonl", "--min-ms", "5000", "--format", "text"], "slow.txt"),
    ]
    for argv, filename in cases:
        assert run_in_root(monkeypatch, argv) == 0, filename
        rendered = capsys.readouterr().out
        committed = (EXAMPLES / filename).read_text(encoding="utf-8")
        assert rendered == committed, f"examples/{filename} is stale - run examples/run_demo.sh"


def test_example_trace_shape():
    lines = (EXAMPLES / "agent_trace.jsonl").read_text(encoding="utf-8").splitlines()
    assert len(lines) == 244
    records = [json.loads(line) for line in lines]
    assert all(isinstance(r, dict) for r in records)
    # every record carries a timestamp under one of the aliases
    assert all(("ts" in r) or ("timestamp" in r) for r in records)
    # the fixture exercises several field alias styles on purpose
    assert any("tool" in r and isinstance(r["tool"], dict) and "name" in r["tool"] for r in records)
    assert any("tool_name" in r for r in records)
    assert any("name" in r and "tool" not in r and "tool_name" not in r for r in records)
    assert any("function" in r for r in records)
    assert any("latency_ms" in r for r in records)
    assert any("duration_ms" in r for r in records)
    assert any("elapsed_ms" in r for r in records)
    assert any("error" in r for r in records)
    assert any("level" in r and r["level"] == "error" for r in records)
    assert any("usage" in r for r in records)


def test_summary_json_numbers(monkeypatch, tmp_path, capsys):
    out = tmp_path / "summary.json"
    assert (
        run_in_root(
            monkeypatch,
            ["summary", "examples/agent_trace.jsonl", "--format", "json", "--output", str(out)],
        )
        == 0
    )
    capsys.readouterr()
    data = json.loads(out.read_text(encoding="utf-8"))
    assert data["records"] == 244
    assert data["bad_lines"] == 0
    assert data["errors"]["count"] == 14
    assert data["errors"]["distinct_messages"] == 11
    assert data["tools_total"] == 6
    assert data["tools"][0]["name"] == "planner"
    assert data["tokens"]["total"] == 91600
    assert data["latency_ms"]["max"] == 30077.0
    assert data["slowest_steps"][0]["ms"] == 30077.0
    assert data["slowest_steps"][0]["tool"] == "browser"
    assert data["top_errors"][0]["count"] == 2
    assert data["time_range"]["first"] < data["time_range"]["last"]


def test_errors_example_numbers(monkeypatch, tmp_path, capsys):
    out = tmp_path / "errors.json"
    assert (
        run_in_root(
            monkeypatch,
            ["filter", "examples/agent_trace.jsonl", "--errors", "--format", "json", "--output", str(out)],
        )
        == 0
    )
    capsys.readouterr()
    data = json.loads(out.read_text(encoding="utf-8"))
    assert data["matched"] == 14
    assert data["scanned"] == 244
    assert {r["record"].get("status") or r["record"].get("level") for r in data["records"]} <= {
        "error",
        "failed",
        None,
    }


def test_slow_example_numbers(monkeypatch, tmp_path, capsys):
    out = tmp_path / "slow.json"
    assert (
        run_in_root(
            monkeypatch,
            [
                "filter",
                "examples/agent_trace.jsonl",
                "--min-ms",
                "5000",
                "--format",
                "json",
                "--output",
                str(out),
            ],
        )
        == 0
    )
    capsys.readouterr()
    data = json.loads(out.read_text(encoding="utf-8"))
    assert data["matched"] == 18
    assert all(
        (r["record"].get("latency_ms") or r["record"].get("duration_ms") or r["record"].get("elapsed_ms"))
        >= 5000
        for r in data["records"]
    )


def test_bad_lines_example(monkeypatch, capsys):
    assert run_in_root(monkeypatch, ["filter", "examples/bad_lines.jsonl", "--format", "json"]) == 1
    data = json.loads(capsys.readouterr().out)
    assert data["matched"] == 3
    assert data["bad_lines"] == 3

    assert (
        run_in_root(monkeypatch, ["filter", "examples/bad_lines.jsonl", "--skip-bad", "--format", "json"])
        == 0
    )
    data = json.loads(capsys.readouterr().out)
    assert data["matched"] == 3
    assert data["bad_lines"] == 3
