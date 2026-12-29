import re

import pytest

from jsonl_grep_kit.filters import FilterError, FilterSpec, parse_literal, parse_where


def test_parse_literal_types():
    assert parse_literal("42") == (42, False)
    assert parse_literal("2.5") == (2.5, False)
    assert parse_literal("true") == (True, False)
    assert parse_literal("FALSE") == (False, False)
    assert parse_literal("null") == (None, False)
    assert parse_literal("search") == ("search", False)
    assert parse_literal('"42"') == ("42", True)
    assert parse_literal("'hello world'") == ("hello world", True)


def test_parse_where_operators():
    clause = parse_where("usage.total_tokens>=3000")
    assert (clause.key, clause.op, clause.value) == ("usage.total_tokens", ">=", 3000)
    assert parse_where("step<5").op == "<"
    assert parse_where("step>5").op == ">"
    assert parse_where("step<=5").op == "<="
    assert parse_where("status!=ok").op == "!="
    assert parse_where("status=ok").op == "="
    regex = parse_where("error.message~timeout.*")
    assert regex.op == "~"
    assert regex.pattern is not None and regex.pattern.search("TimeoutError: timeout x")
    assert parse_where("tool.name=search").key == "tool.name"
    assert parse_where("items.0.id=abc").value == "abc"


@pytest.mark.parametrize(
    "text",
    ["no-operator", "=value", "key>", "key~", "   "],
)
def test_parse_where_rejects_malformed(text):
    with pytest.raises(FilterError):
        parse_where(text)


def test_parse_where_rejects_bad_regex():
    with pytest.raises(FilterError):
        parse_where("message~[unclosed")


def test_parse_where_ignore_case():
    clause = parse_where("level=ERROR", ignore_case=True)
    assert clause.matches({"level": "error"})
    assert not parse_where("level=ERROR").matches({"level": "error"})
    regex = parse_where("message~timeout", ignore_case=True)
    assert regex.matches({"message": "TimeoutError"})
    assert not parse_where("message~timeout").matches({"message": "TimeoutError"})


def test_where_equals_variants():
    assert parse_where("status=ok").matches({"status": "ok"})
    assert not parse_where("status=ok").matches({"status": "OK"})
    assert parse_where("status=ok").matches({"status": "ok", "n": 1})
    assert not parse_where("missing=ok").matches({"status": "ok"})
    assert parse_where("ok=false").matches({"ok": False})
    assert parse_where("ok=true").matches({"ok": True})
    assert parse_where("usage.total_tokens=3000").matches({"usage": {"total_tokens": 3000}})
    assert parse_where("usage.total_tokens=3000").matches({"usage": {"total_tokens": "3,000"}})
    assert parse_where('step="5"').matches({"step": "5"})
    assert not parse_where('step="5"').matches({"step": 5})
    assert parse_where("error=null").matches({"error": None})
    assert not parse_where("error=null").matches({"error": "x"})
    assert parse_where("tags=retry").matches({"tags": ["retry", "backoff"]})
    assert not parse_where("tags=retry").matches({"tags": ["other"]})
    assert parse_where("status=ok").matches({"status": ["failed", "ok"]})


def test_where_ordering_and_inequality():
    assert parse_where("latency_ms>100").matches({"latency_ms": 101})
    assert not parse_where("latency_ms>100").matches({"latency_ms": 100})
    assert parse_where("latency_ms>=100").matches({"latency_ms": 100})
    assert parse_where("latency_ms<100").matches({"latency_ms": 99.5})
    assert parse_where("latency_ms<=100").matches({"latency_ms": "100"})
    assert not parse_where("latency_ms>100").matches({"latency_ms": "slow"})
    assert not parse_where("latency_ms>100").matches({})
    assert parse_where("status!=ok").matches({"status": "failed"})
    assert not parse_where("status!=ok").matches({"status": "ok"})
    assert not parse_where("status!=ok").matches({})
    assert parse_where("step>2").matches({"step": 3})
    assert parse_where("name>alpha").matches({"name": "beta"})


def test_where_regex_operators():
    clause = parse_where("error.message~^Timeout")
    assert clause.matches({"error": {"message": "TimeoutError: 30s"}})
    assert not clause.matches({"error": {"message": "rate limit"}})
    assert not clause.matches({})
    assert parse_where("usage~tokens").matches({"usage": {"total_tokens": 5}})
    assert parse_where("tags~^re").matches({"tags": ["retry"]})


def make_spec(**kwargs):
    kwargs.setdefault("wheres", [])
    return FilterSpec(**kwargs)


def test_spec_matches_tools_or_and_ignore_case():
    spec = make_spec(tools=["search", "browser"])
    assert spec.matches({"tool_name": "search"}, "{}")
    assert spec.matches({"tool": {"name": "browser"}}, "{}")
    assert not spec.matches({"tool": "database"}, "{}")
    assert not spec.matches({"message": "no tool"}, "{}")
    lower = make_spec(tools=["Search"], ignore_case=True)
    assert lower.matches({"tool_name": "search"}, "{}")
    assert not make_spec(tools=["Search"]).matches({"tool_name": "search"}, "{}")


def test_spec_matches_latency_and_errors():
    spec = make_spec(min_ms=1000, max_ms=5000)
    assert spec.matches({"latency_ms": 1000}, "{}")
    assert spec.matches({"duration_ms": 5000}, "{}")
    assert not spec.matches({"latency_ms": 5001}, "{}")
    assert not spec.matches({"latency_ms": 999}, "{}")
    assert not spec.matches({"message": "no latency"}, "{}")
    errors = make_spec(errors_only=True)
    assert errors.matches({"status": "error"}, "{}")
    assert not errors.matches({"status": "ok"}, "{}")


def test_spec_where_and_grep_combined():
    clauses = [parse_where("level=error"), parse_where("tool.name=planner")]
    spec = make_spec(wheres=clauses, grep=re.compile("rate limit"))
    hit = {"level": "error", "tool": {"name": "planner"}, "message": "429 rate limit"}
    assert spec.matches(hit, '{"message": "429 rate limit"}')
    assert not spec.matches(hit, '{"message": "429 something else"}')
    assert not spec.matches({"level": "info", "tool": {"name": "planner"}}, "rate limit")


def test_spec_to_dict_roundtrip():
    spec = make_spec(tools=["search"], min_ms=10, errors_only=True, wheres=[parse_where("step>=2")], limit=4)
    data = spec.to_dict()
    assert data["tools"] == ["search"]
    assert data["min_ms"] == 10
    assert data["errors"] is True
    assert data["where"] == ["step>=2"]
    assert data["limit"] == 4
    assert data["grep"] is None
