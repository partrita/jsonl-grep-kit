mod common;

use common::{run_cli, TempDir};

const RECORDS: &[&str] = &[
    r#"{"ts": "2026-12-29T10:00:00Z", "tool": "search", "latency_ms": 120, "status": "ok", "message": "fast search", "usage": {"prompt_tokens": 70, "completion_tokens": 30, "total_tokens": 100}}"#,
    r#"{"ts": "2026-12-29T10:00:01Z", "tool": "browser", "duration_ms": 5000, "status": "ok", "message": "slow page", "step": 2}"#,
    r#"{"ts": "2026-12-29T10:00:02Z", "tool": {"name": "planner"}, "duration_ms": 800, "level": "error", "error": {"type": "RateLimitError", "message": "429 Too Many Requests"}, "usage": {"prompt_tokens": 600, "completion_tokens": 100, "total_tokens": 700}}"#,
    r#"{"ts": "2026-12-29T10:00:03Z", "tool_name": "python", "elapsed_ms": 40, "status": "failed", "error": "SyntaxError: invalid syntax", "step": 4}"#,
    r#"{"timestamp": "2026-12-29T10:00:04Z", "function": {"name": "search"}, "duration_ms": 310, "level": "info", "message": "second search", "step": 5}"#,
];

fn write_trace(dir: &TempDir) -> String {
    dir.write("trace.jsonl", &(RECORDS.join("\n") + "\n"))
}

fn write_broken(dir: &TempDir) -> String {
    dir.write(
        "broken.jsonl",
        "{\"tool\": \"search\", \"latency_ms\": 10}\n\nnot json\n[1, 2]\n{\"tool\": \"python\", \"error\": \"boom\", \"latency_ms\": 20,}\n{\"tool\": \"python\", \"latency_ms\": 30}\n",
    )
}

// --------------------------------------------------------------------------- basic commands

#[test]
fn version_subcommand() {
    let r = run_cli(&["version"]);
    assert_eq!(r.code, 0);
    assert_eq!(
        r.out.trim(),
        format!("jsonl-grep-kit {}", jsonl_grep_kit::VERSION)
    );
}

#[test]
fn version_flag() {
    let r = run_cli(&["--version"]);
    assert_eq!(r.code, 0);
    assert!(r
        .out
        .contains(&format!("jsonl-grep-kit {}", jsonl_grep_kit::VERSION)));
}

#[test]
fn help_returns_zero() {
    let r = run_cli(&["--help"]);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("filter"));
    assert_eq!(run_cli(&["filter", "--help"]).code, 0);
    assert_eq!(run_cli(&["summary", "--help"]).code, 0);
}

#[test]
fn no_command_is_usage_error() {
    let r = run_cli(&[]);
    assert_eq!(r.code, 2);
    assert!(r.err.contains("error"));
}

#[test]
fn unknown_command_is_usage_error() {
    assert_eq!(run_cli(&["explode"]).code, 2);
}

#[test]
fn unknown_option_is_usage_error() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let r = run_cli(&["filter", &trace, "--nope"]);
    assert_eq!(r.code, 2);
}

#[test]
fn missing_file_is_input_error() {
    let d = TempDir::new();
    let missing = d.join("missing.jsonl");
    let r = run_cli(&["filter", missing.to_str().unwrap()]);
    assert_eq!(r.code, 1);
    assert!(r.err.contains("no such file"));
}

// --------------------------------------------------------------------------- filter

#[test]
fn filter_text_default() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let r = run_cli(&["filter", &trace]);
    assert_eq!(r.code, 0);
    let lines: Vec<&str> = r.out.lines().collect();
    let head: Vec<&str> = lines[0].split_whitespace().take(6).collect();
    assert_eq!(
        head,
        vec!["#", "TIMESTAMP", "TOOL", "MS", "STATUS", "DETAIL"]
    );
    assert!(lines[lines.len() - 1].contains("5 of 5 records matched"));
    assert_eq!(lines[1].split_whitespace().next(), Some("1"));
    assert!(lines[1].contains("fast search"));
}

#[test]
fn filter_tool() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let r = run_cli(&["filter", &trace, "--tool", "search"]);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("2 of 5 records matched"));
    assert!(r.out.contains("fast search") && r.out.contains("second search"));
    assert!(!r.out.contains("slow page"));
}

#[test]
fn filter_multiple_tools_or() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let r = run_cli(&["filter", &trace, "--tool", "search", "--tool", "python"]);
    assert!(r.out.contains("3 of 5 records matched"));
}

#[test]
fn filter_min_and_max_ms() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    assert!(run_cli(&["filter", &trace, "--min-ms", "300"])
        .out
        .contains("3 of 5 records matched"));
    let r = run_cli(&["filter", &trace, "--min-ms", "300", "--max-ms", "1000"]);
    assert!(r.out.contains("2 of 5 records matched"));
}

#[test]
fn filter_errors() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let r = run_cli(&["filter", &trace, "--errors"]);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("2 of 5 records matched"));
    assert!(r.out.contains("RateLimitError: 429 Too Many Requests"));
    assert!(r.out.contains("SyntaxError: invalid syntax"));
}

#[test]
fn filter_where_nested() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    assert!(
        run_cli(&["filter", &trace, "--where", "usage.total_tokens>=500"])
            .out
            .contains("1 of 5 records matched")
    );
    assert!(run_cli(&["filter", &trace, "--where", "step=2"])
        .out
        .contains("1 of 5 records matched"));
}

#[test]
fn filter_where_multiple_is_and() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let r = run_cli(&[
        "filter",
        &trace,
        "--where",
        "tool.name~^(search|planner)$",
        "--where",
        "usage.total_tokens>=500",
    ]);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("1 of 5 records matched"));
    assert!(r.out.contains("RateLimitError: 429 Too Many Requests"));
}

#[test]
fn filter_grep_and_ignore_case() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    assert!(
        run_cli(&["filter", &trace, "--grep", "RATE", "--ignore-case"])
            .out
            .contains("1 of 5 records matched")
    );
    assert!(run_cli(&["filter", &trace, "--grep", "RATE"])
        .out
        .contains("0 of 5 records matched"));
}

#[test]
fn filter_tool_ignore_case() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let r = run_cli(&["filter", &trace, "--tool", "SEARCH", "--ignore-case"]);
    assert!(r.out.contains("2 of 5 records matched"));
}

#[test]
fn filter_limit() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let r = run_cli(&["filter", &trace, "--limit", "2", "--format", "json"]);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("\"matched\": 2"));
    assert!(r.out.contains("\"scanned\": 2"));
}

#[test]
fn filter_output_json() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let r = run_cli(&["filter", &trace, "--errors", "--format", "json"]);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("\"tool\": \"jsonl-grep-kit\""));
    assert!(r.out.contains("\"matched\": 2"));
    assert!(r.out.contains("\"scanned\": 5"));
    assert!(r.out.contains("\"errors\": true"));
    assert!(r.out.contains("\"line\": 3"));
    assert!(r.out.contains("\"line\": 4"));
    assert!(r
        .out
        .contains("\"tool\": {\n          \"name\": \"planner\"\n        }"));
}

#[test]
fn filter_output_jsonl_is_raw_lines() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let r = run_cli(&["filter", &trace, "--tool", "search", "--format", "jsonl"]);
    let lines: Vec<&str> = r.out.lines().collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0], RECORDS[0]);
    assert_eq!(lines[1], RECORDS[4]);
}

#[test]
fn filter_output_markdown() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let r = run_cli(&["filter", &trace, "--errors", "--format", "markdown"]);
    assert!(r.out.starts_with("## jsonl-grep-kit filter"));
    assert!(r
        .out
        .contains("| # | timestamp | tool | ms | status | detail |"));
    assert!(r.out.contains("Filters: `--errors`"));
    assert!(r
        .out
        .contains("| 1 | 2026-12-29T10:00:02Z | planner | 800 | error | RateLimitError: 429 Too Many Requests |"));
}

#[test]
fn filter_markdown_escapes_pipe() {
    let d = TempDir::new();
    let path = d.write(
        "pipe.jsonl",
        "{\"tool\": \"x\", \"message\": \"a|b\", \"latency_ms\": 1}\n",
    );
    let r = run_cli(&["filter", &path, "--format", "markdown"]);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("a\\|b"));
}

#[test]
fn filter_no_matches_text() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let r = run_cli(&["filter", &trace, "--tool", "nothing"]);
    assert!(r.out.contains("(no records matched)"));
    assert!(r.out.contains("0 of 5 records matched"));
}

#[test]
fn filter_output_file() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let out = d.join("out.json");
    let r = run_cli(&[
        "filter",
        &trace,
        "--errors",
        "--format",
        "json",
        "--output",
        out.to_str().unwrap(),
    ]);
    assert_eq!(r.code, 0);
    assert_eq!(r.out, "");
    assert!(r.err.contains("wrote filter report (2 match(es))"));
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("\"matched\": 2"));
}

#[test]
fn output_unwritable_is_usage_error() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let out = d.join("no").join("such").join("dir").join("out.txt");
    let r = run_cli(&["filter", &trace, "--output", out.to_str().unwrap()]);
    assert_eq!(r.code, 2);
    assert!(r.err.contains("cannot write output"));
}

// --------------------------------------------------------------------------- malformed lines

#[test]
fn bad_lines_reported_and_exit_one() {
    let d = TempDir::new();
    let broken = write_broken(&d);
    let r = run_cli(&["filter", &broken]);
    assert_eq!(r.code, 1);
    assert!(r.err.contains("broken.jsonl:3: invalid JSON"));
    assert!(r
        .err
        .contains("broken.jsonl:4: expected a JSON object, got list"));
    assert!(r.err.contains("broken.jsonl:5: invalid JSON"));
    assert!(r.out.contains("2 of 2 records matched"));
    assert!(r.out.contains("3 bad line(s)"));
}

#[test]
fn skip_bad_silences_and_exits_zero() {
    let d = TempDir::new();
    let broken = write_broken(&d);
    let r = run_cli(&["filter", &broken, "--skip-bad"]);
    assert_eq!(r.code, 0);
    assert_eq!(r.err, "");
    assert!(r.out.contains("3 bad line(s)"));
}

#[test]
fn strict_aborts_on_first_bad_line() {
    let d = TempDir::new();
    let broken = write_broken(&d);
    let r = run_cli(&["filter", &broken, "--strict"]);
    assert_eq!(r.code, 1);
    assert!(r.err.contains("broken.jsonl:3: invalid JSON"));
    assert_eq!(r.out, "");
}

#[test]
fn skip_bad_and_strict_conflict() {
    let d = TempDir::new();
    let broken = write_broken(&d);
    let r = run_cli(&["filter", &broken, "--skip-bad", "--strict"]);
    assert_eq!(r.code, 2);
    assert!(r.err.contains("cannot be combined"));
}

#[test]
fn summary_counts_bad_lines() {
    let d = TempDir::new();
    let broken = write_broken(&d);
    let r = run_cli(&["summary", &broken, "--format", "json"]);
    assert_eq!(r.code, 1);
    assert!(r.out.contains("\"records\": 2"));
    assert!(r.out.contains("\"bad_lines\": 3"));
}

#[test]
fn many_bad_lines_are_capped() {
    let d = TempDir::new();
    let path = d.write("many.jsonl", &"oops\n".repeat(30));
    let r = run_cli(&["filter", &path]);
    assert_eq!(r.code, 1);
    assert_eq!(r.err.matches("invalid JSON").count(), 20);
    assert!(r
        .err
        .contains("10 more malformed line(s) not shown (total 30)"));
}

// --------------------------------------------------------------------------- invalid options

#[test]
fn invalid_options_exit_two() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let cases: Vec<(&str, Vec<&str>)> = vec![
        ("filter", vec!["--grep", "["]),
        ("filter", vec!["--where", "no-operator"]),
        ("filter", vec!["--where", "step~[bad"]),
        ("filter", vec!["--limit", "0"]),
        ("filter", vec!["--min-ms", "-1"]),
        ("filter", vec!["--max-ms", "-5"]),
        ("filter", vec!["--min-ms", "100", "--max-ms", "10"]),
        ("filter", vec!["--format", "xml"]),
        ("summary", vec!["--top", "0"]),
        ("filter", vec!["--grep", ""]),
        ("filter", vec!["--skip-bad", "--strict"]),
    ];
    for (command, extra) in cases {
        let mut args = vec![command, trace.as_str()];
        args.extend(extra.iter());
        let r = run_cli(&args);
        assert_eq!(r.code, 2, "{:?}", args);
        assert!(r.err.contains("error"), "{:?}", args);
    }
}

// --------------------------------------------------------------------------- inputs

#[test]
fn directory_input_is_expanded() {
    let d = TempDir::new();
    d.write("logs/a.jsonl", &(RECORDS[..2].join("\n") + "\n"));
    d.write("logs/nested/b.ndjson", &(RECORDS[2..3].join("\n") + "\n"));
    d.write(
        "logs/.venv/ignored.jsonl",
        &(RECORDS[3..4].join("\n") + "\n"),
    );
    d.write("logs/notes.txt", "not a trace\n");
    let logs = d.join("logs");
    let r = run_cli(&["summary", logs.to_str().unwrap(), "--format", "json"]);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("\"records\": 3"));
    let data = jsonl_grep_kit::json::parse(&r.out).unwrap();
    let inputs = data.get("inputs").unwrap();
    if let jsonl_grep_kit::json::JsonValue::Array(items) = inputs {
        assert_eq!(items.len(), 2);
        let joined: Vec<&str> = items.iter().map(|v| v.as_str().unwrap()).collect();
        assert!(joined.iter().any(|p| p.ends_with("a.jsonl")));
        assert!(joined.iter().any(|p| p.ends_with("b.ndjson")));
    } else {
        panic!("inputs should be an array");
    }
}

#[test]
fn directory_without_jsonl_is_input_error() {
    let d = TempDir::new();
    d.write("empty/readme.txt", "hi");
    let empty = d.join("empty");
    let r = run_cli(&["summary", empty.to_str().unwrap()]);
    assert_eq!(r.code, 1);
    assert!(r.err.contains("no .jsonl/.ndjson files"));
}

#[test]
fn gzip_input() {
    let d = TempDir::new();
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;
    let text: String = RECORDS.iter().map(|r| format!("{}\n", r)).collect();
    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    enc.write_all(text.as_bytes()).unwrap();
    let bytes = enc.finish().unwrap();
    let path = d.write_bytes("trace.jsonl.gz", &bytes);
    let r = run_cli(&["summary", &path, "--format", "json"]);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("\"records\": 5"));
}

#[test]
fn non_utf8_input_is_input_error() {
    let d = TempDir::new();
    let path = d.write_bytes("latin.jsonl", b"{\"tool\": \"\xff\xfe\"}\n");
    let r = run_cli(&["summary", &path]);
    assert_eq!(r.code, 1);
    assert!(r.err.contains("not valid UTF-8"));
}

#[test]
fn bom_is_stripped() {
    let d = TempDir::new();
    let mut bytes = b"\xef\xbb\xbf".to_vec();
    bytes.extend_from_slice(RECORDS[0].as_bytes());
    bytes.push(b'\n');
    let path = d.write_bytes("bom.jsonl", &bytes);
    let r = run_cli(&["summary", &path, "--format", "json"]);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("\"records\": 1"));
}

// --------------------------------------------------------------------------- summary rendering

#[test]
fn summary_text_sections() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let r = run_cli(&["summary", &trace]);
    assert_eq!(r.code, 0);
    assert!(r
        .out
        .contains("jsonl-grep-kit summary · 1 file(s) · 5 records"));
    assert!(r
        .out
        .contains("Time range   2026-12-29T10:00:00Z → 2026-12-29T10:00:04Z"));
    assert!(r
        .out
        .contains("Errors       2 (40.0%) · 2 distinct message(s)"));
    assert!(r
        .out
        .contains("Tokens       800 total · 670 prompt · 130 completion · 400 / record"));
    assert!(r.out.contains("TOOLS (top 4 of 4 by calls)"));
    assert!(r.out.contains("SLOWEST STEPS (top 5)"));
    assert!(r.out.contains("TOP ERROR MESSAGES (top 2 of 2)"));
    assert!(r.out.contains("RateLimitError: 429 Too Many Requests"));
}

#[test]
fn summary_markdown_sections() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let r = run_cli(&["summary", &trace, "--format", "markdown"]);
    assert_eq!(r.code, 0);
    assert!(r.out.starts_with("## jsonl-grep-kit summary"));
    assert!(r.out.contains("### Tools (top 4 of 4 by calls)"));
    assert!(r.out.contains(
        "| Tool | Calls | Errors | Err% | Mean ms | p50 ms | p95 ms | Max ms | Tokens |"
    ));
    assert!(r.out.contains("### Status"));
    assert!(r.out.contains("### Slowest steps (top 5)"));
    assert!(r.out.contains("### Top error messages (top 2 of 2)"));
}

#[test]
fn summary_top_limits_tables() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let r = run_cli(&["summary", &trace, "--top", "1", "--format", "text"]);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("TOOLS (top 1 of 4 by calls)"));
    assert!(r.out.contains("+3 more tool(s)"));
    assert!(r.out.contains("SLOWEST STEPS (top 1)"));
    assert!(r.out.contains("TOP ERROR MESSAGES (top 1 of 2)"));
}

#[test]
fn summary_json_fields() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let r = run_cli(&["summary", &trace, "--format", "json"]);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("\"records\": 5"));
    assert!(r.out.contains("\"count\": 2"));
    assert!(r.out.contains("\"rate\": 0.4"));
    assert!(r.out.contains("\"distinct_messages\": 2"));
    assert!(r.out.contains("\"ok\": 2"));
    assert!(r.out.contains("\"total\": 800"));
    assert!(r.out.contains("\"records\": 2"));
    assert!(r.out.contains("\"tools_total\": 4"));
    assert!(r.out.contains("\"ms\": 5000.0"));
    assert!(r.out.contains("\"tool\": \"browser\""));
    let data = jsonl_grep_kit::json::parse(&r.out).unwrap();
    let tools = data.get("tools").unwrap();
    if let jsonl_grep_kit::json::JsonValue::Array(items) = tools {
        let names: Vec<&str> = items
            .iter()
            .map(|t| t.get("name").unwrap().as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["search", "browser", "planner", "python"]);
    } else {
        panic!("tools should be an array");
    }
}

#[test]
fn summary_output_file() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let out = d.join("summary.md");
    let r = run_cli(&[
        "summary",
        &trace,
        "--format",
        "markdown",
        "--output",
        out.to_str().unwrap(),
    ]);
    assert_eq!(r.code, 0);
    assert!(r.err.contains("wrote summary report (5 records)"));
    assert!(std::fs::read_to_string(&out)
        .unwrap()
        .starts_with("## jsonl-grep-kit summary"));
}

#[test]
fn summary_handles_missing_fields() {
    let d = TempDir::new();
    let path = d.write("plain.jsonl", "{\"foo\": 1}\n{\"bar\": \"x\"}\n");
    let r = run_cli(&["summary", &path]);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("(no timestamp field found)"));
    assert!(r.out.contains("(no latency field found"));
    assert!(r.out.contains("(no usage/token fields found)"));
    assert!(r.out.contains("(none)"));
}

#[test]
fn summary_empty_file() {
    let d = TempDir::new();
    let path = d.write("empty.jsonl", "\n\n");
    let r = run_cli(&["summary", &path, "--format", "json"]);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("\"records\": 0"));
    assert!(r.out.contains("\"first\": null"));
    assert!(r.out.contains("\"last\": null"));
}

#[test]
fn summary_no_tool_records_use_placeholder() {
    let d = TempDir::new();
    let path = d.write("notool.jsonl", "{\"latency_ms\": 5, \"status\": \"ok\"}\n");
    let r = run_cli(&["summary", &path, "--format", "json"]);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("\"name\": \"(none)\""));
}

#[test]
fn missing_file_among_many_exits_input_error() {
    let d = TempDir::new();
    let trace = write_trace(&d);
    let missing = d.join("missing.jsonl");
    let r = run_cli(&["summary", &trace, missing.to_str().unwrap()]);
    // expand_paths validates every path before scanning; no report is emitted.
    assert_eq!(r.code, 1);
    assert_eq!(r.out, "");
}
