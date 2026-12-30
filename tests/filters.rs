use jsonl_grep_kit::filters::{parse_literal, parse_where, FilterSpec, Lit};
use jsonl_grep_kit::json::{parse, JsonValue};
use regex::RegexBuilder;

fn obj(text: &str) -> JsonValue {
    parse(text).unwrap()
}

#[test]
fn parse_literal_types() {
    assert_eq!(parse_literal("42"), (Lit::Int(42), false));
    assert_eq!(parse_literal("2.5"), (Lit::Float(2.5), false));
    assert_eq!(parse_literal("true"), (Lit::Bool(true), false));
    assert_eq!(parse_literal("FALSE"), (Lit::Bool(false), false));
    assert_eq!(parse_literal("null"), (Lit::Null, false));
    assert_eq!(
        parse_literal("search"),
        (Lit::Str("search".to_string()), false)
    );
    assert_eq!(parse_literal("\"42\""), (Lit::Str("42".to_string()), true));
    assert_eq!(
        parse_literal("'hello world'"),
        (Lit::Str("hello world".to_string()), true)
    );
}

#[test]
fn parse_where_operators() {
    let clause = parse_where("usage.total_tokens>=3000", false).unwrap();
    assert_eq!(clause.key, "usage.total_tokens");
    assert_eq!(clause.op, ">=");
    assert_eq!(clause.value, Lit::Int(3000));
    assert_eq!(parse_where("step<5", false).unwrap().op, "<");
    assert_eq!(parse_where("step>5", false).unwrap().op, ">");
    assert_eq!(parse_where("step<=5", false).unwrap().op, "<=");
    assert_eq!(parse_where("status!=ok", false).unwrap().op, "!=");
    assert_eq!(parse_where("status=ok", false).unwrap().op, "=");
    let regex = parse_where("error.message~timeout.*", false).unwrap();
    assert_eq!(regex.op, "~");
    assert!(regex
        .pattern
        .as_ref()
        .unwrap()
        .is_match("TimeoutError: timeout x"));
    assert_eq!(
        parse_where("tool.name=search", false).unwrap().key,
        "tool.name"
    );
    assert_eq!(
        parse_where("items.0.id=abc", false).unwrap().value,
        Lit::Str("abc".to_string())
    );
}

#[test]
fn parse_where_rejects_malformed() {
    for text in ["no-operator", "=value", "key>", "key~", "   "] {
        assert!(parse_where(text, false).is_err(), "{}", text);
    }
    assert!(parse_where("message~[unclosed", false).is_err());
}

#[test]
fn parse_where_ignore_case() {
    let clause = parse_where("level=ERROR", true).unwrap();
    assert!(clause.matches(&obj(r#"{"level": "error"}"#)));
    assert!(!parse_where("level=ERROR", false)
        .unwrap()
        .matches(&obj(r#"{"level": "error"}"#)));
    let regex = parse_where("message~timeout", true).unwrap();
    assert!(regex.matches(&obj(r#"{"message": "TimeoutError"}"#)));
    assert!(!parse_where("message~timeout", false)
        .unwrap()
        .matches(&obj(r#"{"message": "TimeoutError"}"#)));
}

#[test]
fn where_equals_variants() {
    let m = |clause: &str, record: &str| parse_where(clause, false).unwrap().matches(&obj(record));
    assert!(m("status=ok", r#"{"status": "ok"}"#));
    assert!(!m("status=ok", r#"{"status": "OK"}"#));
    assert!(m("status=ok", r#"{"status": "ok", "n": 1}"#));
    assert!(!m("missing=ok", r#"{"status": "ok"}"#));
    assert!(m("ok=false", r#"{"ok": false}"#));
    assert!(m("ok=true", r#"{"ok": true}"#));
    assert!(m(
        "usage.total_tokens=3000",
        r#"{"usage": {"total_tokens": 3000}}"#
    ));
    assert!(m(
        "usage.total_tokens=3000",
        r#"{"usage": {"total_tokens": "3,000"}}"#
    ));
    assert!(m("step=\"5\"", r#"{"step": "5"}"#));
    assert!(!m("step=\"5\"", r#"{"step": 5}"#));
    assert!(m("error=null", r#"{"error": null}"#));
    assert!(!m("error=null", r#"{"error": "x"}"#));
    assert!(m("tags=retry", r#"{"tags": ["retry", "backoff"]}"#));
    assert!(!m("tags=retry", r#"{"tags": ["other"]}"#));
    assert!(m("status=ok", r#"{"status": ["failed", "ok"]}"#));
}

#[test]
fn where_ordering_and_inequality() {
    let m = |clause: &str, record: &str| parse_where(clause, false).unwrap().matches(&obj(record));
    assert!(m("latency_ms>100", r#"{"latency_ms": 101}"#));
    assert!(!m("latency_ms>100", r#"{"latency_ms": 100}"#));
    assert!(m("latency_ms>=100", r#"{"latency_ms": 100}"#));
    assert!(m("latency_ms<100", r#"{"latency_ms": 99.5}"#));
    assert!(m("latency_ms<=100", r#"{"latency_ms": "100"}"#));
    assert!(!m("latency_ms>100", r#"{"latency_ms": "slow"}"#));
    assert!(!m("latency_ms>100", r#"{}"#));
    assert!(m("status!=ok", r#"{"status": "failed"}"#));
    assert!(!m("status!=ok", r#"{"status": "ok"}"#));
    assert!(!m("status!=ok", r#"{}"#));
    assert!(m("step>2", r#"{"step": 3}"#));
    assert!(m("name>alpha", r#"{"name": "beta"}"#));
}

#[test]
fn where_regex_operators() {
    let clause = parse_where("error.message~^Timeout", false).unwrap();
    assert!(clause.matches(&obj(r#"{"error": {"message": "TimeoutError: 30s"}}"#)));
    assert!(!clause.matches(&obj(r#"{"error": {"message": "rate limit"}}"#)));
    assert!(!clause.matches(&obj(r#"{}"#)));
    assert!(parse_where("usage~tokens", false)
        .unwrap()
        .matches(&obj(r#"{"usage": {"total_tokens": 5}}"#)));
    assert!(parse_where("tags~^re", false)
        .unwrap()
        .matches(&obj(r#"{"tags": ["retry"]}"#)));
}

fn make_spec() -> FilterSpec {
    FilterSpec::default()
}

#[test]
fn spec_matches_tools_or_and_ignore_case() {
    let spec = FilterSpec {
        tools: vec!["search".to_string(), "browser".to_string()],
        ..make_spec()
    };
    assert!(spec.matches(&obj(r#"{"tool_name": "search"}"#), "{}"));
    assert!(spec.matches(&obj(r#"{"tool": {"name": "browser"}}"#), "{}"));
    assert!(!spec.matches(&obj(r#"{"tool": "database"}"#), "{}"));
    assert!(!spec.matches(&obj(r#"{"message": "no tool"}"#), "{}"));
    let lower = FilterSpec {
        tools: vec!["Search".to_string()],
        ignore_case: true,
        ..make_spec()
    };
    assert!(lower.matches(&obj(r#"{"tool_name": "search"}"#), "{}"));
    let strict = FilterSpec {
        tools: vec!["Search".to_string()],
        ..make_spec()
    };
    assert!(!strict.matches(&obj(r#"{"tool_name": "search"}"#), "{}"));
}

#[test]
fn spec_matches_latency_and_errors() {
    let spec = FilterSpec {
        min_ms: Some(1000.0),
        max_ms: Some(5000.0),
        ..make_spec()
    };
    assert!(spec.matches(&obj(r#"{"latency_ms": 1000}"#), "{}"));
    assert!(spec.matches(&obj(r#"{"duration_ms": 5000}"#), "{}"));
    assert!(!spec.matches(&obj(r#"{"latency_ms": 5001}"#), "{}"));
    assert!(!spec.matches(&obj(r#"{"latency_ms": 999}"#), "{}"));
    assert!(!spec.matches(&obj(r#"{"message": "no latency"}"#), "{}"));
    let errors = FilterSpec {
        errors_only: true,
        ..make_spec()
    };
    assert!(errors.matches(&obj(r#"{"status": "error"}"#), "{}"));
    assert!(!errors.matches(&obj(r#"{"status": "ok"}"#), "{}"));
}

#[test]
fn spec_where_and_grep_combined() {
    let clauses = vec![
        parse_where("level=error", false).unwrap(),
        parse_where("tool.name=planner", false).unwrap(),
    ];
    let spec = FilterSpec {
        wheres: clauses,
        grep: Some((
            RegexBuilder::new("rate limit").build().unwrap(),
            "rate limit".to_string(),
        )),
        ..make_spec()
    };
    let hit =
        obj(r#"{"level": "error", "tool": {"name": "planner"}, "message": "429 rate limit"}"#);
    assert!(spec.matches(&hit, r#"{"message": "429 rate limit"}"#));
    assert!(!spec.matches(&hit, r#"{"message": "429 something else"}"#));
    assert!(!spec.matches(
        &obj(r#"{"level": "info", "tool": {"name": "planner"}}"#),
        "rate limit"
    ));
}

#[test]
fn spec_to_json_roundtrip() {
    let spec = FilterSpec {
        tools: vec!["search".to_string()],
        min_ms: Some(10.0),
        errors_only: true,
        wheres: vec![parse_where("step>=2", false).unwrap()],
        limit: Some(4),
        ..make_spec()
    };
    let text = jsonl_grep_kit::json::dump_pretty(&spec.to_json());
    assert!(text.contains("\"tools\""));
    assert!(!text.contains("\"name\": null"));
    assert!(text.contains("\"min_ms\": 10.0"));
    assert!(text.contains("\"errors\": true"));
    assert!(text.contains("\"step>=2\""));
    assert!(text.contains("\"grep\": null"));
    assert!(text.contains("\"ignore_case\": false"));
    assert!(text.contains("\"limit\": 4"));
}
