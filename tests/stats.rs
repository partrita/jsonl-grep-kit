use jsonl_grep_kit::json::parse;
use jsonl_grep_kit::stats::{py_round_int, Histogram, Summary, NO_TOOL};

fn add_record(summary: &mut Summary, text: &str, file: &str, line: u64) {
    let record = parse(text).unwrap();
    summary.add(&record, file, line);
}

#[test]
fn histogram_exact_statistics() {
    let mut hist = Histogram::new();
    for value in [10.0, 20.0, 30.0, 40.0, 100.0] {
        hist.add(value);
    }
    assert_eq!(hist.count, 5);
    assert_eq!(hist.total, 200.0);
    assert_eq!(hist.mean(), Some(40.0));
    assert_eq!(hist.min, Some(10.0));
    assert_eq!(hist.max, Some(100.0));
    assert_eq!(hist.percentile(50.0), Some(30));
    assert_eq!(hist.percentile(95.0), Some(100));
    assert_eq!(hist.percentile(1.0), Some(10));
}

#[test]
fn histogram_empty() {
    let hist = Histogram::new();
    assert_eq!(hist.mean(), None);
    assert_eq!(hist.percentile(50.0), None);
    let text = jsonl_grep_kit::json::dump_sorted_compact(&hist.to_json());
    assert_eq!(
        text,
        r#"{"count": 0, "max": null, "mean": null, "min": null, "p50": null, "p95": null}"#
    );
}

#[test]
fn histogram_is_bounded_and_approximate_for_large_values() {
    let mut hist = Histogram::new();
    for i in 0..20000 {
        hist.add(1000.0 + i as f64 * 37.5);
    }
    assert!(hist.buckets.len() < 2500);
    let p95 = hist.percentile(95.0).unwrap() as f64;
    let exact_p95 = 1000.0 + 0.95 * (20000.0 - 1.0) * 37.5;
    assert!(((p95 - exact_p95) / exact_p95).abs() < 0.05);
    assert_eq!(hist.max, Some(1000.0 + (20000.0 - 1.0) * 37.5));
    assert!((hist.mean().unwrap() - hist.total / hist.count as f64).abs() < 1e-9);
}

#[test]
fn histogram_negative_values_clamp_into_first_bucket() {
    let mut hist = Histogram::new();
    hist.add(-5.0);
    assert_eq!(hist.count, 1);
    assert_eq!(hist.percentile(50.0), Some(0));
    assert_eq!(hist.min, Some(-5.0));
}

#[test]
fn histogram_linear_buckets_exact() {
    for (value, expected) in [(0.0, 0), (1.0, 1), (1023.0, 1023)] {
        let mut hist = Histogram::new();
        hist.add(value);
        assert_eq!(hist.percentile(50.0), Some(expected));
    }
}

#[test]
fn summary_counts_tools_errors_and_tokens() {
    let mut summary = Summary::new(vec!["a.jsonl".to_string()], 5);
    add_record(
        &mut summary,
        r#"{"tool_name": "search", "latency_ms": 100, "status": "ok", "message": "hit"}"#,
        "a.jsonl",
        1,
    );
    add_record(
        &mut summary,
        r#"{"tool": {"name": "search"}, "duration_ms": 300, "status": "error", "error": "boom"}"#,
        "a.jsonl",
        2,
    );
    add_record(
        &mut summary,
        r#"{"tool": "browser", "elapsed_ms": 5000, "level": "warn", "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}}"#,
        "a.jsonl",
        3,
    );
    add_record(
        &mut summary,
        r#"{"message": "no tool, no latency"}"#,
        "a.jsonl",
        4,
    );
    assert_eq!(summary.records, 4);
    assert_eq!(summary.error_count, 1);
    assert_eq!(summary.error_rate(), 0.25);
    assert_eq!(summary.error_messages.get("boom"), Some(&1));
    let names: Vec<&str> = summary.tools.iter().map(|(n, _)| n.as_str()).collect();
    assert!(names.contains(&"search"));
    assert!(names.contains(&"browser"));
    assert!(names.contains(&NO_TOOL));
    let search = summary.tools.iter().find(|(n, _)| n == "search").unwrap();
    assert_eq!(search.1.calls, 2);
    assert_eq!(search.1.errors, 1);
    assert_eq!(summary.tokens_total, 15);
    assert_eq!(summary.token_records, 1);
    assert_eq!(summary.tokens_per_record(), Some(15.0));
    assert_eq!(summary.statuses.get("ok"), Some(&2));
    assert_eq!(summary.statuses.get("warn"), Some(&1));
    assert_eq!(summary.statuses.get("error"), Some(&1));
    assert_eq!(summary.latency.count, 3);
}

#[test]
fn summary_slowest_is_bounded_top_n_and_ordered() {
    let mut summary = Summary::new(vec!["a.jsonl".to_string()], 3);
    for (i, ms) in [50, 900, 400, 900, 10, 250].iter().enumerate() {
        let text = format!(
            r#"{{"tool": "x", "latency_ms": {}, "message": "step {}"}}"#,
            ms,
            i + 1
        );
        add_record(&mut summary, &text, "a.jsonl", (i + 1) as u64);
    }
    let slow = summary.slowest();
    let ms: Vec<f64> = slow.iter().map(|s| s.ms).collect();
    assert_eq!(ms, vec![900.0, 900.0, 400.0]);
    let seqs: Vec<u64> = slow.iter().map(|s| s.seq).collect();
    assert_eq!(seqs, vec![2, 4, 3]);
    assert_eq!(summary.records, 6);
}

#[test]
fn summary_top_errors_limit_and_order() {
    let mut summary = Summary::new(vec!["a.jsonl".to_string()], 2);
    add_record(&mut summary, r#"{"error": "b"}"#, "a.jsonl", 1);
    add_record(&mut summary, r#"{"error": "a"}"#, "a.jsonl", 2);
    add_record(&mut summary, r#"{"error": "b"}"#, "a.jsonl", 3);
    add_record(&mut summary, r#"{"error": "c"}"#, "a.jsonl", 4);
    assert_eq!(
        summary.top_errors(),
        vec![("b".to_string(), 2), ("a".to_string(), 1)]
    );
    assert_eq!(summary.error_messages.len(), 3);
}

#[test]
fn summary_ranked_tools_ordering() {
    let mut summary = Summary::new(vec!["a.jsonl".to_string()], 5);
    add_record(&mut summary, r#"{"tool": "b"}"#, "a.jsonl", 1);
    add_record(&mut summary, r#"{"tool": "a"}"#, "a.jsonl", 2);
    add_record(&mut summary, r#"{"tool": "b"}"#, "a.jsonl", 3);
    let names: Vec<&str> = summary.ranked_tools().iter().map(|(n, _)| *n).collect();
    assert_eq!(names, vec!["b", "a"]);
}

#[test]
fn summary_time_range_and_dict_shape() {
    let mut summary = Summary::new(vec!["a.jsonl".to_string()], 5);
    add_record(
        &mut summary,
        r#"{"ts": "2026-12-29T10:00:00Z", "tool": "a", "latency_ms": 10}"#,
        "a.jsonl",
        1,
    );
    add_record(
        &mut summary,
        r#"{"ts": "2026-12-28T09:00:00Z", "tool": "a", "latency_ms": 20}"#,
        "a.jsonl",
        2,
    );
    add_record(
        &mut summary,
        r#"{"timestamp": "2026-12-29T12:00:00Z", "tool": "b", "latency_ms": 30}"#,
        "a.jsonl",
        3,
    );
    let data = summary.to_json();
    assert_eq!(
        data.get("records"),
        Some(&jsonl_grep_kit::json::JsonValue::Int(3))
    );
    assert_eq!(
        data.get("tools_total"),
        Some(&jsonl_grep_kit::json::JsonValue::Int(2))
    );
    assert_eq!(
        data.get("version"),
        Some(&jsonl_grep_kit::json::JsonValue::Str("0.2.0".to_string()))
    );
    let text = jsonl_grep_kit::json::dump_pretty(&data);
    assert!(text.contains("\"first\": \"2026-12-28T09:00:00Z\""));
    assert!(text.contains("\"last\": \"2026-12-29T12:00:00Z\""));
    assert!(text.contains("\"ms\": 30.0"));
    assert!(text.contains("\"mean_per_record\": null"));
}

#[test]
fn summary_empty_has_no_crash() {
    let summary = Summary::new(vec!["empty.jsonl".to_string()], 3);
    let data = summary.to_json();
    let text = jsonl_grep_kit::json::dump_pretty(&data);
    assert!(text.contains("\"records\": 0"));
    assert!(text.contains("\"tools\": []"));
    assert!(text.contains("\"slowest_steps\": []"));
    assert!(text.contains("\"mean\": null"));
}

#[test]
fn python_round_helpers() {
    assert_eq!(py_round_int(0.5), 0);
    assert_eq!(py_round_int(1.5), 2);
    assert_eq!(py_round_int(2.5), 2);
    assert_eq!(py_round_int(1501.6), 1502);
    assert_eq!(py_round_int(1603.4), 1603);
}
