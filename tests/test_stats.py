import pytest

from jsonl_grep_kit.stats import NO_TOOL, Histogram, Summary


def test_histogram_exact_statistics():
    hist = Histogram()
    for value in (10, 20, 30, 40, 100):
        hist.add(value)
    assert hist.count == 5
    assert hist.total == 200
    assert hist.mean == 40
    assert hist.min == 10
    assert hist.max == 100
    assert hist.percentile(50) == 30
    assert hist.percentile(95) == 100
    assert hist.percentile(1) == 10


def test_histogram_empty():
    hist = Histogram()
    assert hist.mean is None
    assert hist.percentile(50) is None
    assert hist.to_dict() == {"count": 0, "mean": None, "p50": None, "p95": None, "min": None, "max": None}


def test_histogram_is_bounded_and_approximate_for_large_values():
    hist = Histogram()
    for i in range(20000):
        hist.add(1000.0 + i * 37.5)  # 1 s .. 750 s
    # 2048 linear buckets + 16 buckets per doubling: a few thousand keys at most
    assert len(hist.buckets) < 2500
    p95 = hist.percentile(95)
    exact_p95 = 1000.0 + 0.95 * (20000 - 1) * 37.5
    assert abs(p95 - exact_p95) / exact_p95 < 0.05
    assert hist.max == 1000.0 + (20000 - 1) * 37.5
    assert round(hist.mean, 2) == round(hist.total / hist.count, 2)


def test_histogram_negative_values_clamp_into_first_bucket():
    hist = Histogram()
    hist.add(-5)
    assert hist.count == 1
    assert hist.percentile(50) == 0
    assert hist.min == -5


def rec(**kwargs):
    return kwargs


def test_summary_counts_tools_errors_and_tokens():
    summary = Summary(["a.jsonl"], top=5)
    summary.add({"tool_name": "search", "latency_ms": 100, "status": "ok", "message": "hit"}, "a.jsonl", 1)
    summary.add(
        {"tool": {"name": "search"}, "duration_ms": 300, "status": "error", "error": "boom"}, "a.jsonl", 2
    )
    summary.add(
        {
            "tool": "browser",
            "elapsed_ms": 5000,
            "level": "warn",
            "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15},
        },
        "a.jsonl",
        3,
    )
    summary.add({"message": "no tool, no latency"}, "a.jsonl", 4)
    assert summary.records == 4
    assert summary.error_count == 1
    assert summary.error_rate == 0.25
    assert summary.error_messages == {"boom": 1}
    assert set(summary.tools) == {"search", "browser", NO_TOOL}
    assert summary.tools["search"].calls == 2
    assert summary.tools["search"].errors == 1
    assert summary.tokens_total == 15
    assert summary.token_records == 1
    assert summary.tokens_per_record() == 15
    assert summary.statuses["ok"] == 2
    assert summary.statuses["warn"] == 1
    assert summary.statuses["error"] == 1
    assert summary.latency.count == 3


def test_summary_slowest_is_bounded_top_n_and_ordered():
    summary = Summary(["a.jsonl"], top=3)
    for i, ms in enumerate([50, 900, 400, 900, 10, 250], start=1):
        summary.add({"tool": "x", "latency_ms": ms, "message": f"step {i}"}, "a.jsonl", i)
    slow = summary.slowest()
    assert [step.ms for step in slow] == [900, 900, 400]
    assert [step.seq for step in slow] == [2, 4, 3]  # ties keep the earlier line first
    assert len(summary._slow) == 3


def test_summary_top_errors_limit_and_order():
    summary = Summary(["a.jsonl"], top=2)
    summary.add({"error": "b"}, "a.jsonl", 1)
    summary.add({"error": "a"}, "a.jsonl", 2)
    summary.add({"error": "b"}, "a.jsonl", 3)
    summary.add({"error": "c"}, "a.jsonl", 4)
    assert summary.top_errors() == [("b", 2), ("a", 1)]
    assert len(summary.error_messages) == 3


def test_summary_ranked_tools_ordering():
    summary = Summary(["a.jsonl"], top=5)
    summary.add({"tool": "b"}, "a.jsonl", 1)
    summary.add({"tool": "a"}, "a.jsonl", 2)
    summary.add({"tool": "b"}, "a.jsonl", 3)
    assert [name for name, _ in summary.ranked_tools()] == ["b", "a"]


def test_summary_time_range_and_dict_shape():
    summary = Summary(["a.jsonl"], top=5)
    summary.add({"ts": "2026-12-29T10:00:00Z", "tool": "a", "latency_ms": 10}, "a.jsonl", 1)
    summary.add({"ts": "2026-12-28T09:00:00Z", "tool": "a", "latency_ms": 20}, "a.jsonl", 2)
    summary.add({"timestamp": "2026-12-29T12:00:00Z", "tool": "b", "latency_ms": 30}, "a.jsonl", 3)
    data = summary.to_dict()
    assert data["time_range"] == {"first": "2026-12-28T09:00:00Z", "last": "2026-12-29T12:00:00Z"}
    assert data["records"] == 3
    assert data["tools_total"] == 2
    assert [t["name"] for t in data["tools"]] == ["a", "b"]
    assert data["latency_ms"]["count"] == 3
    assert data["errors"]["count"] == 0
    assert data["tokens"]["mean_per_record"] is None
    assert data["slowest_steps"][0]["ms"] == 30.0
    assert data["version"] == "0.1.0"


def test_summary_empty_has_no_crash():
    summary = Summary(["empty.jsonl"], top=3)
    data = summary.to_dict()
    assert data["records"] == 0
    assert data["latency_ms"]["mean"] is None
    assert data["tools"] == []
    assert data["slowest_steps"] == []


@pytest.mark.parametrize("value,expected", [(0, 0), (1, 1), (1023, 1023)])
def test_histogram_linear_buckets_exact(value, expected):
    hist = Histogram()
    hist.add(value)
    assert hist.percentile(50) == expected
