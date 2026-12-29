from jsonl_grep_kit.records import (
    MISSING,
    as_int,
    as_number,
    detail,
    display_status,
    error_summary,
    is_error,
    latency_ms,
    level,
    message_text,
    resolve,
    status,
    timestamp,
    tokens,
    tool_name,
)


def test_resolve_nested_dict_and_list():
    record = {"a": {"b": {"c": 1}}, "items": [{"id": "x"}, {"id": "y"}]}
    assert resolve(record, "a.b.c") == 1
    assert resolve(record, "items.1.id") == "y"
    assert resolve(record, "items.-1.id") == "y"
    assert resolve(record, "a.b.missing") is MISSING
    assert resolve(record, "items.9") is MISSING
    assert resolve(record, "a.b.c.d") is MISSING
    assert resolve(record, "items.x") is MISSING


def test_as_number_accepts_numbers_and_numeric_strings():
    assert as_number(5) == 5.0
    assert as_number(2.5) == 2.5
    assert as_number("420") == 420.0
    assert as_number(" 420ms ") == 420.0
    assert as_number("1,234") == 1234.0
    assert as_number(True) is None
    assert as_number(None) is None
    assert as_number("abc") is None
    assert as_number(float("nan")) is None
    assert as_number(float("inf")) is None
    assert as_int("17") == 17


def test_timestamp_aliases():
    assert timestamp({"ts": "2026-01-01T00:00:00Z"}) == "2026-01-01T00:00:00Z"
    assert timestamp({"timestamp": "t"}) == "t"
    assert timestamp({"time": "t"}) == "t"
    assert timestamp({"created_at": "t"}) == "t"
    assert timestamp({"started_at": "t"}) == "t"
    assert timestamp({"created_at": "t", "ts": "first"}) == "first"
    assert timestamp({"nope": 1}) is None
    assert timestamp({"ts": 1767000000}) == "1767000000"


def test_tool_name_aliases_and_precedence():
    assert tool_name({"tool": {"name": "search"}}) == "search"
    assert tool_name({"tool_name": "browser"}) == "browser"
    assert tool_name({"tool": "database"}) == "database"
    assert tool_name({"function": {"name": "python"}}) == "python"
    assert tool_name({"name": "filesystem"}) == "filesystem"
    assert tool_name({"tool": {"id": "t-42"}}) == "t-42"
    assert tool_name({"tool_name": "outer", "name": "inner"}) == "outer"
    assert tool_name({"tool": {"name": ""}, "name": "fallback"}) == "fallback"
    assert tool_name({"tool": {"name": 5}}) is None
    assert tool_name({}) is None


def test_latency_aliases():
    assert latency_ms({"latency_ms": 120}) == 120.0
    assert latency_ms({"duration_ms": "95"}) == 95.0
    assert latency_ms({"elapsed_ms": 30012}) == 30012.0
    assert latency_ms({"tool": {"duration_ms": 8}}) == 8.0
    assert latency_ms({"metrics": {"latency_ms": 40}}) == 40.0
    assert latency_ms({"latency": {"ms": 77}}) == 77.0
    assert latency_ms({"latency_ms": 5, "duration_ms": 9}) == 5.0
    assert latency_ms({"duration_ms": "fast"}) is None
    assert latency_ms({"duration_ms": True}) is None
    assert latency_ms({}) is None


def test_level_and_status_aliases():
    assert level({"level": "WARN"}) == "WARN"
    assert level({"severity": "error"}) == "error"
    assert level({"log_level": "debug"}) == "debug"
    assert level({}) is None
    assert status({"status": "ok"}) == "ok"
    assert status({"state": "failed"}) == "failed"
    assert status({"outcome": "timeout"}) == "timeout"
    assert status({}) is None


def test_is_error_detection_variants():
    assert is_error({"error": "connection reset"})
    assert is_error({"error": {"type": "TimeoutError", "message": "x"}})
    assert is_error({"error": True})
    assert not is_error({"error": None})
    assert not is_error({"error": ""})
    assert not is_error({"error": {}})
    assert not is_error({"error": False})
    assert is_error({"level": "ERROR"})
    assert is_error({"level": "fatal"})
    assert is_error({"severity": "critical"})
    assert not is_error({"level": "warn"})
    assert is_error({"status": "failed"})
    assert is_error({"status": "timeout"})
    assert is_error({"status": "Error"})
    assert not is_error({"status": "ok"})
    assert is_error({"is_error": True})
    assert is_error({"ok": False})
    assert is_error({"success": False})
    assert is_error({"status_code": 503})
    assert not is_error({"status_code": 200})
    assert not is_error({"message": "all fine", "level": "info"})
    assert not is_error({})


def test_error_summary_formats():
    assert (
        error_summary({"error": {"type": "TimeoutError", "message": "after 30s"}})
        == "TimeoutError: after 30s"
    )
    assert error_summary({"error": {"message": "only message"}}) == "only message"
    assert error_summary({"error": {"type": "ToolError"}}) == "ToolError"
    assert error_summary({"error": {"code": 502, "reason": "bad gateway"}}) == "bad gateway"
    assert error_summary({"error": "connection reset by peer"}) == "connection reset by peer"
    assert error_summary({"error": {"z": 1, "a": 2}}) == '{"a": 2, "z": 1}'
    assert error_summary({"level": "error", "status": "failed"}) == "error: failed"
    assert error_summary({"level": "error"}) == "error"
    assert error_summary({"status": "timeout"}) == "timeout"
    assert error_summary({"error": True, "message": "boom"}) == "boom"
    assert error_summary({"error": True}) == "error"
    assert error_summary({"status": "ok"}) is None
    assert len(error_summary({"error": "x" * 500}, width=40)) == 40


def test_message_and_detail():
    assert message_text({"message": "hello"}) == "hello"
    assert message_text({"msg": "hi"}) == "hi"
    assert message_text({"tool": {"args": {"query": "abc"}}}) == "abc"
    assert message_text({"input": {"query": "abc"}}) is None
    assert detail({"message": "  multi   space\nline  "}) == "multi space line"
    assert detail({"error": {"type": "E", "message": "boom"}, "message": "ignored"}) == "E: boom"
    assert detail({"input": {"query": "retry"}}) == '{"query": "retry"}'
    assert detail({"nothing": 1}) == ""
    assert detail({"message": "x" * 200}, width=20).endswith("…")
    assert len(detail({"message": "x" * 200}, width=20)) == 20


def test_display_status():
    assert display_status({"status": "ok"}) == "ok"
    assert display_status({"level": "warn"}) == "warn"
    assert display_status({"level": "info", "status": "ok"}) == "ok"
    assert display_status({"error": "x"}) == "error"
    assert display_status({}) == "ok"


def test_tokens_aliases_and_fallback():
    assert tokens({"usage": {"total_tokens": 10, "prompt_tokens": 6, "completion_tokens": 4}}) == (10, 6, 4)
    assert tokens({"total_tokens": 12}) == (12, None, None)
    assert tokens({"prompt_tokens": 7, "completion_tokens": 3}) == (10, 7, 3)
    assert tokens({"usage": {"input_tokens": 5, "output_tokens": 2}}) == (7, 5, 2)
    assert tokens({"tokens": {"total": 9}}) == (9, None, None)
    assert tokens({"usage": {"total_tokens": "1,000"}}) == (1000, None, None)
    assert tokens({"message": "hi"}) == (None, None, None)
    assert tokens({"usage": {"total_tokens": 0}}) == (0, None, None)
