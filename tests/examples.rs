mod common;

use common::TempDir;
use std::process::Command;

#[test]
fn committed_reports_match_fresh_runs() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let bin = env!("CARGO_BIN_EXE_jsonl-grep-kit");
    let cases: Vec<(Vec<&str>, &str)> = vec![
        (
            vec!["summary", "examples/agent_trace.jsonl", "--format", "text"],
            "summary.txt",
        ),
        (
            vec![
                "summary",
                "examples/agent_trace.jsonl",
                "--format",
                "markdown",
            ],
            "summary.md",
        ),
        (
            vec!["summary", "examples/agent_trace.jsonl", "--format", "json"],
            "summary.json",
        ),
        (
            vec![
                "filter",
                "examples/agent_trace.jsonl",
                "--errors",
                "--format",
                "text",
            ],
            "errors.txt",
        ),
        (
            vec![
                "filter",
                "examples/agent_trace.jsonl",
                "--min-ms",
                "5000",
                "--format",
                "text",
            ],
            "slow.txt",
        ),
    ];
    for (argv, filename) in cases {
        let output = Command::new(bin)
            .args(&argv)
            .current_dir(&root)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(0), "{:?}", argv);
        let rendered = String::from_utf8_lossy(&output.stdout);
        let committed = std::fs::read_to_string(root.join("examples").join(filename)).unwrap();
        assert_eq!(
            rendered, committed,
            "examples/{} is stale - run examples/run_demo.sh",
            filename
        );
    }
}

#[test]
fn run_demo_script_reproduces_examples() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    // Work on a copy so the test never mutates the committed examples.
    let d = TempDir::new();
    let copy = d.join("repo");
    std::fs::create_dir_all(copy.join("examples")).unwrap();
    for f in ["agent_trace.jsonl", "bad_lines.jsonl", "run_demo.sh"] {
        std::fs::copy(root.join("examples").join(f), copy.join("examples").join(f)).unwrap();
    }
    let output = Command::new("bash")
        .arg("examples/run_demo.sh")
        .current_dir(&copy)
        .env("JSONL_GREP_KIT_BIN", env!("CARGO_BIN_EXE_jsonl-grep-kit"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("examples regenerated"));
    for name in [
        "summary.txt",
        "summary.md",
        "summary.json",
        "errors.txt",
        "slow.txt",
    ] {
        let fresh = std::fs::read_to_string(copy.join("examples").join(name)).unwrap();
        let committed = std::fs::read_to_string(root.join("examples").join(name)).unwrap();
        assert_eq!(fresh, committed, "examples/{} is stale", name);
    }
}

#[test]
fn example_trace_shape() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(root.join("examples/agent_trace.jsonl")).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 244);
    let mut saw_tool_dict = false;
    let mut saw_tool_name = false;
    let mut saw_name_only = false;
    let mut saw_function = false;
    let mut saw_error = false;
    let mut saw_usage = false;
    for line in &lines {
        let v = jsonl_grep_kit::json::parse(line).unwrap();
        assert!(matches!(v, jsonl_grep_kit::json::JsonValue::Object(_)));
        if let Some(t) = v.get("tool") {
            if matches!(t, jsonl_grep_kit::json::JsonValue::Object(entries) if entries.iter().any(|(k, _)| k == "name"))
            {
                saw_tool_dict = true;
            }
        }
        if v.get("tool_name").is_some() {
            saw_tool_name = true;
        }
        if v.get("name").is_some() && v.get("tool").is_none() && v.get("tool_name").is_none() {
            saw_name_only = true;
        }
        if v.get("function").is_some() {
            saw_function = true;
        }
        if v.get("error").is_some() {
            saw_error = true;
        }
        if v.get("usage").is_some() {
            saw_usage = true;
        }
    }
    assert!(
        saw_tool_dict && saw_tool_name && saw_name_only && saw_function && saw_error && saw_usage
    );
}

#[test]
fn summary_json_numbers() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let d = TempDir::new();
    let out = d.join("summary.json");
    let output = Command::new(env!("CARGO_BIN_EXE_jsonl-grep-kit"))
        .args([
            "summary",
            "examples/agent_trace.jsonl",
            "--format",
            "json",
            "--output",
            out.to_str().unwrap(),
        ])
        .current_dir(&root)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("\"records\": 244"));
    assert!(text.contains("\"bad_lines\": 0"));
    assert!(text.contains("\"distinct_messages\": 11"));
    assert!(text.contains("\"tools_total\": 6"));
    assert!(text.contains("\"name\": \"planner\""));
    assert!(text.contains("\"total\": 91600"));
    assert!(text.contains("\"max\": 30077.0"));
    assert!(text.contains("\"ms\": 30077.0"));
    assert!(text.contains("\"tool\": \"browser\""));
    assert!(text.contains("\"count\": 2"));
}

#[test]
fn slow_example_numbers() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let output = Command::new(env!("CARGO_BIN_EXE_jsonl-grep-kit"))
        .args([
            "filter",
            "examples/agent_trace.jsonl",
            "--min-ms",
            "5000",
            "--format",
            "json",
        ])
        .current_dir(&root)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("\"matched\": 18"));
    assert!(text.contains("\"scanned\": 244"));
}

#[test]
fn bad_lines_example() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let output = Command::new(env!("CARGO_BIN_EXE_jsonl-grep-kit"))
        .args(["filter", "examples/bad_lines.jsonl", "--format", "json"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("\"matched\": 3"));
    assert!(text.contains("\"bad_lines\": 3"));

    let output = Command::new(env!("CARGO_BIN_EXE_jsonl-grep-kit"))
        .args([
            "filter",
            "examples/bad_lines.jsonl",
            "--skip-bad",
            "--format",
            "json",
        ])
        .current_dir(&root)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("\"matched\": 3"));
    assert!(text.contains("\"bad_lines\": 3"));
}
