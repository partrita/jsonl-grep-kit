use jsonl_grep_kit::json::{parse, JsonValue};
use jsonl_grep_kit::records::{
    as_int, as_number, detail, display_status, error_summary, is_error, latency_ms, level,
    message_text, resolve, status, timestamp, tokens, tool_name,
};

fn obj(text: &str) -> JsonValue {
    parse(text).unwrap()
}

fn s(v: &str) -> JsonValue {
    JsonValue::Str(v.to_string())
}

#[test]
fn resolve_nested_dict_and_list() {
    let record = obj(r#"{"a": {"b": {"c": 1}}, "items": [{"id": "x"}, {"id": "y"}]}"#);
    assert_eq!(resolve(&record, "a.b.c"), Some(&JsonValue::Int(1)));
    assert_eq!(resolve(&record, "items.1.id"), Some(&s("y")));
    assert_eq!(resolve(&record, "items.-1.id"), Some(&s("y")));
    assert_eq!(resolve(&record, "a.b.missing"), None);
    assert_eq!(resolve(&record, "items.9"), None);
    assert_eq!(resolve(&record, "a.b.c.d"), None);
    assert_eq!(resolve(&record, "items.x"), None);
}

#[test]
fn as_number_accepts_numbers_and_numeric_strings() {
    assert_eq!(as_number(&JsonValue::Int(5)), Some(5.0));
    assert_eq!(as_number(&JsonValue::Float(2.5)), Some(2.5));
    assert_eq!(as_number(&s("420")), Some(420.0));
    assert_eq!(as_number(&s(" 420ms ")), Some(420.0));
    assert_eq!(as_number(&s("1,234")), Some(1234.0));
    assert_eq!(as_number(&JsonValue::Bool(true)), None);
    assert_eq!(as_number(&JsonValue::Null), None);
    assert_eq!(as_number(&s("abc")), None);
    assert_eq!(as_number(&JsonValue::Float(f64::NAN)), None);
    assert_eq!(as_number(&JsonValue::Float(f64::INFINITY)), None);
    assert_eq!(as_number(&s("nan")), None);
    assert_eq!(as_number(&s("inf")), None);
    assert_eq!(as_int(&s("17")), Some(17));
    assert_eq!(as_int(&JsonValue::Int(5)), Some(5));
    assert_eq!(as_int(&JsonValue::Bool(false)), None);
    assert_eq!(as_number(&s("1_000")), Some(1000.0));
}

#[test]
fn timestamp_aliases() {
    assert_eq!(
        timestamp(&obj(r#"{"ts": "2026-01-01T00:00:00Z"}"#)).as_deref(),
        Some("2026-01-01T00:00:00Z")
    );
    assert_eq!(
        timestamp(&obj(r#"{"timestamp": "t"}"#)).as_deref(),
        Some("t")
    );
    assert_eq!(timestamp(&obj(r#"{"time": "t"}"#)).as_deref(), Some("t"));
    assert_eq!(
        timestamp(&obj(r#"{"created_at": "t"}"#)).as_deref(),
        Some("t")
    );
    assert_eq!(
        timestamp(&obj(r#"{"started_at": "t"}"#)).as_deref(),
        Some("t")
    );
    assert_eq!(
        timestamp(&obj(r#"{"created_at": "t", "ts": "first"}"#)).as_deref(),
        Some("first")
    );
    assert_eq!(timestamp(&obj(r#"{"nope": 1}"#)), None);
    assert_eq!(
        timestamp(&obj(r#"{"ts": 1767000000}"#)).as_deref(),
        Some("1767000000")
    );
    assert_eq!(timestamp(&obj(r#"{"ts": 5.0}"#)).as_deref(), Some("5.0"));
    assert_eq!(timestamp(&obj(r#"{"ts": true}"#)), None);
    assert_eq!(timestamp(&obj(r#"{"ts": ""}"#)), None);
}

#[test]
fn tool_name_aliases_and_precedence() {
    assert_eq!(
        tool_name(&obj(r#"{"tool": {"name": "search"}}"#)).as_deref(),
        Some("search")
    );
    assert_eq!(
        tool_name(&obj(r#"{"tool_name": "browser"}"#)).as_deref(),
        Some("browser")
    );
    assert_eq!(
        tool_name(&obj(r#"{"tool": "database"}"#)).as_deref(),
        Some("database")
    );
    assert_eq!(
        tool_name(&obj(r#"{"function": {"name": "python"}}"#)).as_deref(),
        Some("python")
    );
    assert_eq!(
        tool_name(&obj(r#"{"name": "filesystem"}"#)).as_deref(),
        Some("filesystem")
    );
    assert_eq!(
        tool_name(&obj(r#"{"tool": {"id": "t-42"}}"#)).as_deref(),
        Some("t-42")
    );
    assert_eq!(
        tool_name(&obj(r#"{"tool_name": "outer", "name": "inner"}"#)).as_deref(),
        Some("outer")
    );
    assert_eq!(
        tool_name(&obj(r#"{"tool": {"name": ""}, "name": "fallback"}"#)).as_deref(),
        Some("fallback")
    );
    assert_eq!(tool_name(&obj(r#"{"tool": {"name": 5}}"#)), None);
    assert_eq!(tool_name(&obj(r#"{}"#)), None);
}

#[test]
fn latency_aliases() {
    assert_eq!(latency_ms(&obj(r#"{"latency_ms": 120}"#)), Some(120.0));
    assert_eq!(latency_ms(&obj(r#"{"duration_ms": "95"}"#)), Some(95.0));
    assert_eq!(latency_ms(&obj(r#"{"elapsed_ms": 30012}"#)), Some(30012.0));
    assert_eq!(
        latency_ms(&obj(r#"{"tool": {"duration_ms": 8}}"#)),
        Some(8.0)
    );
    assert_eq!(
        latency_ms(&obj(r#"{"metrics": {"latency_ms": 40}}"#)),
        Some(40.0)
    );
    assert_eq!(latency_ms(&obj(r#"{"latency": {"ms": 77}}"#)), Some(77.0));
    assert_eq!(
        latency_ms(&obj(r#"{"latency_ms": 5, "duration_ms": 9}"#)),
        Some(5.0)
    );
    assert_eq!(latency_ms(&obj(r#"{"duration_ms": "fast"}"#)), None);
    assert_eq!(latency_ms(&obj(r#"{"duration_ms": true}"#)), None);
    assert_eq!(latency_ms(&obj(r#"{}"#)), None);
}

#[test]
fn level_and_status_aliases() {
    assert_eq!(level(&obj(r#"{"level": "WARN"}"#)).as_deref(), Some("WARN"));
    assert_eq!(
        level(&obj(r#"{"severity": "error"}"#)).as_deref(),
        Some("error")
    );
    assert_eq!(
        level(&obj(r#"{"log_level": "debug"}"#)).as_deref(),
        Some("debug")
    );
    assert_eq!(level(&obj(r#"{}"#)), None);
    assert_eq!(status(&obj(r#"{"status": "ok"}"#)).as_deref(), Some("ok"));
    assert_eq!(
        status(&obj(r#"{"state": "failed"}"#)).as_deref(),
        Some("failed")
    );
    assert_eq!(
        status(&obj(r#"{"outcome": "timeout"}"#)).as_deref(),
        Some("timeout")
    );
    assert_eq!(status(&obj(r#"{}"#)), None);
}

#[test]
fn is_error_detection_variants() {
    assert!(is_error(&obj(r#"{"error": "connection reset"}"#)));
    assert!(is_error(&obj(
        r#"{"error": {"type": "TimeoutError", "message": "x"}}"#
    )));
    assert!(is_error(&obj(r#"{"error": true}"#)));
    assert!(!is_error(&obj(r#"{"error": null}"#)));
    assert!(!is_error(&obj(r#"{"error": ""}"#)));
    assert!(!is_error(&obj(r#"{"error": {}}"#)));
    assert!(!is_error(&obj(r#"{"error": false}"#)));
    assert!(is_error(&obj(r#"{"level": "ERROR"}"#)));
    assert!(is_error(&obj(r#"{"level": "fatal"}"#)));
    assert!(is_error(&obj(r#"{"severity": "critical"}"#)));
    assert!(!is_error(&obj(r#"{"level": "warn"}"#)));
    assert!(is_error(&obj(r#"{"status": "failed"}"#)));
    assert!(is_error(&obj(r#"{"status": "timeout"}"#)));
    assert!(is_error(&obj(r#"{"status": "Error"}"#)));
    assert!(!is_error(&obj(r#"{"status": "ok"}"#)));
    assert!(is_error(&obj(r#"{"is_error": true}"#)));
    assert!(is_error(&obj(r#"{"ok": false}"#)));
    assert!(is_error(&obj(r#"{"success": false}"#)));
    assert!(is_error(&obj(r#"{"status_code": 503}"#)));
    assert!(!is_error(&obj(r#"{"status_code": 200}"#)));
    assert!(!is_error(&obj(
        r#"{"message": "all fine", "level": "info"}"#
    )));
    assert!(!is_error(&obj(r#"{}"#)));
}

#[test]
fn error_summary_formats() {
    let cases: &[(&str, Option<&str>)] = &[
        (
            r#"{"error": {"type": "TimeoutError", "message": "after 30s"}}"#,
            Some("TimeoutError: after 30s"),
        ),
        (
            r#"{"error": {"message": "only message"}}"#,
            Some("only message"),
        ),
        (r#"{"error": {"type": "ToolError"}}"#, Some("ToolError")),
        (
            r#"{"error": {"code": 502, "reason": "bad gateway"}}"#,
            Some("bad gateway"),
        ),
        (
            r#"{"error": "connection reset by peer"}"#,
            Some("connection reset by peer"),
        ),
        (
            r#"{"error": {"z": 1, "a": 2}}"#,
            Some(r#"{"a": 2, "z": 1}"#),
        ),
        (
            r#"{"level": "error", "status": "failed"}"#,
            Some("error: failed"),
        ),
        (r#"{"level": "error"}"#, Some("error")),
        (r#"{"status": "timeout"}"#, Some("timeout")),
        (r#"{"error": true, "message": "boom"}"#, Some("boom")),
        (r#"{"error": true}"#, Some("error")),
        (r#"{"status": "ok"}"#, None),
    ];
    for (input, expected) in cases {
        assert_eq!(
            error_summary(&obj(input), 120).as_deref(),
            *expected,
            "{}",
            input
        );
    }
    let long = error_summary(&obj(&format!(r#"{{"error": "{}"}}"#, "x".repeat(500))), 40).unwrap();
    assert_eq!(long.chars().count(), 40);
}

#[test]
fn message_and_detail() {
    assert_eq!(
        message_text(&obj(r#"{"message": "hello"}"#)).as_deref(),
        Some("hello")
    );
    assert_eq!(
        message_text(&obj(r#"{"msg": "hi"}"#)).as_deref(),
        Some("hi")
    );
    assert_eq!(
        message_text(&obj(r#"{"tool": {"args": {"query": "abc"}}}"#)).as_deref(),
        Some("abc")
    );
    assert_eq!(message_text(&obj(r#"{"input": {"query": "abc"}}"#)), None);
    assert_eq!(
        detail(&obj(r#"{"message": "  multi   space\nline  "}"#), 84),
        "multi space line"
    );
    assert_eq!(
        detail(
            &obj(r#"{"error": {"type": "E", "message": "boom"}, "message": "ignored"}"#),
            84
        ),
        "E: boom"
    );
    assert_eq!(
        detail(&obj(r#"{"input": {"query": "retry"}}"#), 84),
        r#"{"query": "retry"}"#
    );
    assert_eq!(detail(&obj(r#"{"nothing": 1}"#), 84), "");
    let truncated = detail(
        &obj(&format!(r#"{{"message": "{}"}}"#, "x".repeat(200))),
        20,
    );
    assert!(truncated.ends_with('…'));
    assert_eq!(truncated.chars().count(), 20);
}

#[test]
fn display_status_rules() {
    assert_eq!(display_status(&obj(r#"{"status": "ok"}"#)), "ok");
    assert_eq!(display_status(&obj(r#"{"level": "warn"}"#)), "warn");
    assert_eq!(
        display_status(&obj(r#"{"level": "info", "status": "ok"}"#)),
        "ok"
    );
    assert_eq!(display_status(&obj(r#"{"error": "x"}"#)), "error");
    assert_eq!(display_status(&obj(r#"{}"#)), "ok");
}

#[test]
fn tokens_aliases_and_fallback() {
    assert_eq!(
        tokens(&obj(
            r#"{"usage": {"total_tokens": 10, "prompt_tokens": 6, "completion_tokens": 4}}"#
        )),
        (Some(10), Some(6), Some(4))
    );
    assert_eq!(
        tokens(&obj(r#"{"total_tokens": 12}"#)),
        (Some(12), None, None)
    );
    assert_eq!(
        tokens(&obj(r#"{"prompt_tokens": 7, "completion_tokens": 3}"#)),
        (Some(10), Some(7), Some(3))
    );
    assert_eq!(
        tokens(&obj(
            r#"{"usage": {"input_tokens": 5, "output_tokens": 2}}"#
        )),
        (Some(7), Some(5), Some(2))
    );
    assert_eq!(
        tokens(&obj(r#"{"tokens": {"total": 9}}"#)),
        (Some(9), None, None)
    );
    assert_eq!(
        tokens(&obj(r#"{"usage": {"total_tokens": "1,000"}}"#)),
        (Some(1000), None, None)
    );
    assert_eq!(tokens(&obj(r#"{"message": "hi"}"#)), (None, None, None));
    assert_eq!(
        tokens(&obj(r#"{"usage": {"total_tokens": 0}}"#)),
        (Some(0), None, None)
    );
}

#[test]
fn duplicate_keys_and_key_order_are_preserved() {
    let v = obj(r#"{"b": 1, "a": 2, "b": 3}"#);
    assert_eq!(
        jsonl_grep_kit::json::dump_sorted_compact(&v),
        r#"{"a": 2, "b": 3}"#
    );
}
