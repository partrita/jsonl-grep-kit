//! Text, Markdown and JSON rendering for filter results and summaries.

use crate::filters::FilterSpec;
use crate::json::{dump_pretty, py_float_repr, JsonValue};
use crate::records::{detail, display_status, latency_ms, timestamp, tool_name};
use crate::stats::{py_round_int, round_digits, Summary, NO_TOOL};
use crate::VERSION;

/// One matched record together with where it came from.
#[derive(Debug, Clone)]
pub struct Match {
    pub file: String,
    pub line: u64,
    pub record: JsonValue,
    pub raw: String,
}

// --------------------------------------------------------------------------- helpers

pub fn comma_u128(value: u128) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    let len = digits.len();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn int_fmt(value: Option<f64>, dash: &str) -> String {
    match value {
        None => dash.to_string(),
        Some(v) => {
            let n = py_round_int(v);
            if n < 0 {
                format!("-{}", comma_u128(n.unsigned_abs() as u128))
            } else {
                comma_u128(n as u128)
            }
        }
    }
}

fn num_fmt(value: Option<f64>, digits: usize, dash: &str) -> String {
    match value {
        None => dash.to_string(),
        Some(v) => {
            if digits == 0 {
                let n = py_round_int(v);
                if n < 0 {
                    format!("-{}", comma_u128(n.unsigned_abs() as u128))
                } else {
                    comma_u128(n as u128)
                }
            } else {
                let text = format!("{:.*}", digits, v);
                let (sign, body) = match text.strip_prefix('-') {
                    Some(rest) => ("-", rest),
                    None => ("", text.as_str()),
                };
                let (int_part, frac) = body.split_once('.').unwrap_or((body, ""));
                let int_num: u128 = int_part.parse().unwrap_or(0);
                if frac.is_empty() {
                    format!("{}{}", sign, comma_u128(int_num))
                } else {
                    format!("{}{}.{}", sign, comma_u128(int_num), frac)
                }
            }
        }
    }
}

fn pct_fmt(rate: f64) -> String {
    format!("{:.1}%", rate * 100.0)
}

fn cell(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('|', "\\|")
        .replace('\n', " ")
}

fn ljust(text: &str, width: usize) -> String {
    let n = text.chars().count();
    if n >= width {
        text.to_string()
    } else {
        format!("{}{}", text, " ".repeat(width - n))
    }
}

fn rjust(text: &str, width: usize) -> String {
    let n = text.chars().count();
    if n >= width {
        text.to_string()
    } else {
        format!("{}{}", " ".repeat(width - n), text)
    }
}

fn table(headers: &[&str], rows: &[Vec<String>], right: &[usize]) -> Vec<String> {
    let mut widths: Vec<usize> = headers.iter().map(|h| h.chars().count()).collect();
    for row in rows {
        for (i, c) in row.iter().enumerate() {
            if i < widths.len() {
                widths[i] = widths[i].max(c.chars().count());
            }
        }
    }
    let fmt_cell = |text: &str, i: usize| -> String {
        if right.contains(&i) {
            rjust(text, widths[i])
        } else {
            ljust(text, widths[i])
        }
    };
    let mut lines: Vec<String> = Vec::new();
    let header: String = headers
        .iter()
        .enumerate()
        .map(|(i, h)| fmt_cell(h, i))
        .collect::<Vec<_>>()
        .join("  ");
    lines.push(header.trim_end().to_string());
    for row in rows {
        let line: String = row
            .iter()
            .enumerate()
            .map(|(i, c)| fmt_cell(c, i))
            .collect::<Vec<_>>()
            .join("  ");
        lines.push(line.trim_end().to_string());
    }
    lines
}

/// Python `%g` formatting (6 significant digits, trailing zeros stripped).
pub fn fmt_g(value: f64) -> String {
    if value.is_nan() {
        return "nan".to_string();
    }
    if value.is_infinite() {
        return if value > 0.0 { "inf" } else { "-inf" }.to_string();
    }
    if value == 0.0 {
        return if value.is_sign_negative() { "-0" } else { "0" }.to_string();
    }
    let precision: i32 = 6;
    let sci = format!("{:.*e}", (precision - 1) as usize, value);
    let (mantissa, exp_part) = sci.split_once('e').unwrap();
    let exp: i32 = exp_part.parse().unwrap();
    let negative = mantissa.starts_with('-');
    let digits: String = mantissa
        .trim_start_matches('-')
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    let digits = digits.trim_end_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    let sign = if negative { "-" } else { "" };
    if exp < -4 || exp >= precision {
        let (first, rest) = digits.split_at(1);
        let mant = if rest.is_empty() {
            first.to_string()
        } else {
            format!("{}.{}", first, rest)
        };
        let exp_sign = if exp < 0 { '-' } else { '+' };
        format!("{}{}e{}{:02}", sign, mant, exp_sign, exp.abs())
    } else if exp >= 0 {
        let int_len = (exp + 1) as usize;
        if digits.len() <= int_len {
            let mut int_part = digits.to_string();
            int_part.push_str(&"0".repeat(int_len - digits.len()));
            format!("{}{}", sign, int_part)
        } else {
            format!("{}{}.{}", sign, &digits[..int_len], &digits[int_len..])
        }
    } else {
        let zeros = "0".repeat((-exp - 1) as usize);
        format!("{}0.{}{}", sign, zeros, digits)
    }
}

// --------------------------------------------------------------------------- filter

/// One-line description of the active filter options.
pub fn filter_terms(spec: &FilterSpec) -> String {
    let mut terms: Vec<String> = Vec::new();
    for tool in &spec.tools {
        terms.push(format!("--tool {}", tool));
    }
    if let Some(min_ms) = spec.min_ms {
        terms.push(format!("--min-ms {}", fmt_g(min_ms)));
    }
    if let Some(max_ms) = spec.max_ms {
        terms.push(format!("--max-ms {}", fmt_g(max_ms)));
    }
    if spec.errors_only {
        terms.push("--errors".to_string());
    }
    for clause in &spec.wheres {
        terms.push(format!("--where {}", clause.source));
    }
    if let Some((_, source)) = &spec.grep {
        terms.push(format!("--grep {}", source));
    }
    if spec.ignore_case {
        terms.push("--ignore-case".to_string());
    }
    if let Some(limit) = spec.limit {
        terms.push(format!("--limit {}", limit));
    }
    if terms.is_empty() {
        "(none: all records)".to_string()
    } else {
        terms.join(" ")
    }
}

pub fn filter_row(ordinal: usize, record: &JsonValue) -> Vec<String> {
    let lat = latency_ms(record);
    vec![
        ordinal.to_string(),
        timestamp(record).unwrap_or_else(|| "-".to_string()),
        tool_name(record).unwrap_or_else(|| "-".to_string()),
        int_fmt(lat, "-"),
        display_status(record),
        detail(record, 84),
    ]
}

pub fn render_filter_text(matches: &[Match], scanned: u64, bad_lines: u64, files: usize) -> String {
    let mut lines: Vec<String> = Vec::new();
    if !matches.is_empty() {
        let rows: Vec<Vec<String>> = matches
            .iter()
            .enumerate()
            .map(|(i, m)| filter_row(i + 1, &m.record))
            .collect();
        lines.extend(table(
            &["#", "TIMESTAMP", "TOOL", "MS", "STATUS", "DETAIL"],
            &rows,
            &[0, 3],
        ));
    } else {
        lines.push("(no records matched)".to_string());
    }
    lines.push(String::new());
    lines.push(format!(
        "{} of {} records matched · {} file(s) · {} bad line(s)",
        matches.len(),
        scanned,
        files,
        bad_lines
    ));
    lines.join("\n") + "\n"
}

pub fn render_filter_markdown(
    matches: &[Match],
    scanned: u64,
    bad_lines: u64,
    files: usize,
    spec: &FilterSpec,
) -> String {
    let mut lines: Vec<String> = vec!["## jsonl-grep-kit filter".to_string(), String::new()];
    lines.push(format!(
        "**{}** of **{}** records matched from {} file(s) · {} bad line(s)",
        matches.len(),
        scanned,
        files,
        bad_lines
    ));
    lines.push(String::new());
    lines.push(format!("Filters: `{}`", filter_terms(spec)));
    lines.push(String::new());
    if !matches.is_empty() {
        lines.push("| # | timestamp | tool | ms | status | detail |".to_string());
        lines.push("|--:|---|---|--:|---|---|".to_string());
        for (i, m) in matches.iter().enumerate() {
            let cells: Vec<String> = filter_row(i + 1, &m.record)
                .iter()
                .map(|c| cell(c))
                .collect();
            lines.push(format!("| {} |", cells.join(" | ")));
        }
    } else {
        lines.push("_No records matched._".to_string());
    }
    lines.push(String::new());
    lines.join("\n")
}

pub fn render_filter_json(
    matches: &[Match],
    scanned: u64,
    bad_lines: u64,
    files: usize,
    spec: &FilterSpec,
) -> String {
    let records: Vec<JsonValue> = matches
        .iter()
        .map(|m| {
            JsonValue::Object(vec![
                ("file".to_string(), JsonValue::Str(m.file.clone())),
                ("line".to_string(), JsonValue::Int(m.line as i64)),
                ("record".to_string(), m.record.clone()),
            ])
        })
        .collect();
    let payload = JsonValue::Object(vec![
        (
            "tool".to_string(),
            JsonValue::Str("jsonl-grep-kit".to_string()),
        ),
        ("version".to_string(), JsonValue::Str(VERSION.to_string())),
        ("filters".to_string(), spec.to_json()),
        ("files".to_string(), JsonValue::Int(files as i64)),
        ("scanned".to_string(), JsonValue::Int(scanned as i64)),
        ("matched".to_string(), JsonValue::Int(matches.len() as i64)),
        ("bad_lines".to_string(), JsonValue::Int(bad_lines as i64)),
        ("records".to_string(), JsonValue::Array(records)),
    ]);
    dump_pretty(&payload) + "\n"
}

pub fn render_filter_jsonl(matches: &[Match]) -> String {
    let mut out = String::new();
    for m in matches {
        out.push_str(&m.raw);
        out.push('\n');
    }
    out
}

// --------------------------------------------------------------------------- summary: text

fn inputs_line(inputs: &[String]) -> String {
    if inputs.len() <= 3 {
        inputs.join(", ")
    } else {
        format!("{} (+{} more)", inputs[..3].join(", "), inputs.len() - 3)
    }
}

pub fn render_summary_text(summary: &Summary) -> String {
    let lat = &summary.latency;
    let mut lines: Vec<String> = Vec::new();
    lines.push(format!(
        "jsonl-grep-kit summary · {} file(s) · {} records",
        summary.inputs.len(),
        summary.records
    ));
    lines.push(String::new());
    lines.push(format!("  Inputs       {}", inputs_line(&summary.inputs)));
    lines.push(format!(
        "  Records      {} valid · {} bad line(s) skipped",
        comma_u128(summary.records as u128),
        comma_u128(summary.bad_lines as u128)
    ));
    if let (Some(first), Some(last)) = (&summary.first_ts, &summary.last_ts) {
        if !first.is_empty() && !last.is_empty() {
            lines.push(format!("  Time range   {} → {}", first, last));
        } else {
            lines.push("  Time range   (no timestamp field found)".to_string());
        }
    } else {
        lines.push("  Time range   (no timestamp field found)".to_string());
    }
    if lat.count > 0 {
        lines.push(format!(
            "  Latency      mean {} ms · p50 {} ms · p95 {} ms · max {} ms ({}/{} measured)",
            num_fmt(lat.mean(), 0, "-"),
            int_fmt(lat.percentile(50.0).map(|v| v as f64), "-"),
            int_fmt(lat.percentile(95.0).map(|v| v as f64), "-"),
            num_fmt(lat.max, 0, "-"),
            comma_u128(lat.count as u128),
            comma_u128(summary.records as u128)
        ));
    } else {
        lines.push(
            "  Latency      (no latency field found: latency_ms, duration_ms, elapsed_ms, ...)"
                .to_string(),
        );
    }
    lines.push(format!(
        "  Errors       {} ({}) · {} distinct message(s)",
        comma_u128(summary.error_count as u128),
        pct_fmt(summary.error_rate()),
        comma_u128(summary.error_messages.len() as u128)
    ));
    let per_record = summary.tokens_per_record();
    if summary.token_records > 0 {
        lines.push(format!(
            "  Tokens       {} total · {} prompt · {} completion · {} / record",
            comma_u128(summary.tokens_total as u128),
            comma_u128(summary.tokens_prompt as u128),
            comma_u128(summary.tokens_completion as u128),
            num_fmt(per_record, 0, "-")
        ));
    } else {
        lines.push("  Tokens       (no usage/token fields found)".to_string());
    }
    lines.push(String::new());

    let ranked = summary.ranked_tools();
    let shown = &ranked[..summary.top.min(ranked.len())];
    if !shown.is_empty() {
        lines.push(format!(
            "  TOOLS (top {} of {} by calls)",
            shown.len(),
            ranked.len()
        ));
        let rows: Vec<Vec<String>> = shown
            .iter()
            .map(|(name, st)| {
                vec![
                    (*name).to_string(),
                    comma_u128(st.calls as u128),
                    comma_u128(st.errors as u128),
                    pct_fmt(st.error_rate()),
                    num_fmt(st.latency.mean(), 0, "-"),
                    int_fmt(st.latency.percentile(50.0).map(|v| v as f64), "-"),
                    int_fmt(st.latency.percentile(95.0).map(|v| v as f64), "-"),
                    num_fmt(st.latency.max, 0, "-"),
                    comma_u128(st.tokens_total as u128),
                ]
            })
            .collect();
        for line in table(
            &[
                "TOOL", "CALLS", "ERRORS", "ERR%", "MEAN", "P50", "P95", "MAX", "TOKENS",
            ],
            &rows,
            &[1, 2, 3, 4, 5, 6, 7, 8],
        ) {
            lines.push(format!("  {}", line));
        }
        if ranked.len() > shown.len() {
            lines.push(format!(
                "  … +{} more tool(s) (use --top to show more)",
                ranked.len() - shown.len()
            ));
        }
    } else {
        lines.push("  TOOLS (no tool field found in any record)".to_string());
    }
    lines.push(String::new());

    if !summary.statuses.is_empty() {
        lines.push("  STATUS".to_string());
        for (label, count) in summary.sorted_statuses() {
            lines.push(format!(
                "    {} {}",
                ljust(&label, 12),
                comma_u128(count as u128)
            ));
        }
        lines.push(String::new());
    }

    let slow = summary.slowest();
    if !slow.is_empty() {
        lines.push(format!("  SLOWEST STEPS (top {})", slow.len()));
        let rows: Vec<Vec<String>> = slow
            .iter()
            .enumerate()
            .map(|(i, step)| {
                vec![
                    (i + 1).to_string(),
                    int_fmt(Some(step.ms), "-"),
                    step.tool.clone().unwrap_or_else(|| NO_TOOL.to_string()),
                    step.timestamp.clone().unwrap_or_else(|| "-".to_string()),
                    step.status.clone(),
                    step.detail.clone(),
                ]
            })
            .collect();
        for line in table(
            &["#", "MS", "TOOL", "TIMESTAMP", "STATUS", "DETAIL"],
            &rows,
            &[0, 1],
        ) {
            lines.push(format!("  {}", line));
        }
        lines.push(String::new());
    }

    let errors = summary.top_errors();
    if !errors.is_empty() {
        let total_distinct = summary.error_messages.len();
        lines.push(format!(
            "  TOP ERROR MESSAGES (top {} of {})",
            errors.len(),
            total_distinct
        ));
        for (message, count) in errors {
            lines.push(format!(
                "    {}  {}",
                rjust(&comma_u128(count as u128), 5),
                message
            ));
        }
        lines.push(String::new());
    }

    let joined = lines.join("\n");
    format!("{}\n", joined.trim_end_matches('\n'))
}

// --------------------------------------------------------------------------- summary: md

pub fn render_summary_markdown(summary: &Summary) -> String {
    let lat = &summary.latency;
    let mut lines: Vec<String> = Vec::new();
    lines.push("## jsonl-grep-kit summary".to_string());
    lines.push(String::new());
    lines.push(format!(
        "**{} records** from {} file(s) · {} bad line(s) · **{} errors ({})**",
        comma_u128(summary.records as u128),
        summary.inputs.len(),
        comma_u128(summary.bad_lines as u128),
        comma_u128(summary.error_count as u128),
        pct_fmt(summary.error_rate())
    ));
    lines.push(String::new());
    lines.push("| Metric | Value |".to_string());
    lines.push("|---|---|".to_string());
    if let (Some(first), Some(last)) = (&summary.first_ts, &summary.last_ts) {
        if !first.is_empty() && !last.is_empty() {
            lines.push(format!("| Time range | `{}` → `{}` |", first, last));
        } else {
            lines.push("| Time range | (no timestamp field found) |".to_string());
        }
    } else {
        lines.push("| Time range | (no timestamp field found) |".to_string());
    }
    if lat.count > 0 {
        lines.push(format!(
            "| Latency (ms) | mean {} · p50 {} · p95 {} · max {} ({} measured) |",
            num_fmt(lat.mean(), 0, "-"),
            int_fmt(lat.percentile(50.0).map(|v| v as f64), "-"),
            int_fmt(lat.percentile(95.0).map(|v| v as f64), "-"),
            num_fmt(lat.max, 0, "-"),
            comma_u128(lat.count as u128)
        ));
    } else {
        lines.push("| Latency (ms) | (no latency field found) |".to_string());
    }
    lines.push(format!(
        "| Errors | {} ({}) · {} distinct messages |",
        comma_u128(summary.error_count as u128),
        pct_fmt(summary.error_rate()),
        comma_u128(summary.error_messages.len() as u128)
    ));
    if summary.token_records > 0 {
        let per_record = summary.tokens_per_record();
        lines.push(format!(
            "| Tokens | {} total · {} prompt · {} completion · {} / record |",
            comma_u128(summary.tokens_total as u128),
            comma_u128(summary.tokens_prompt as u128),
            comma_u128(summary.tokens_completion as u128),
            num_fmt(per_record, 0, "-")
        ));
    } else {
        lines.push("| Tokens | (no usage/token fields found) |".to_string());
    }
    lines.push(String::new());

    let ranked = summary.ranked_tools();
    let shown = &ranked[..summary.top.min(ranked.len())];
    lines.push(format!(
        "### Tools (top {} of {} by calls)",
        shown.len(),
        ranked.len()
    ));
    lines.push(String::new());
    if !shown.is_empty() {
        lines.push(
            "| Tool | Calls | Errors | Err% | Mean ms | p50 ms | p95 ms | Max ms | Tokens |"
                .to_string(),
        );
        lines.push("|---|---:|---:|---:|---:|---:|---:|---:|---:|".to_string());
        for (name, st) in shown {
            let cells = [
                cell(name),
                comma_u128(st.calls as u128),
                comma_u128(st.errors as u128),
                pct_fmt(st.error_rate()),
                num_fmt(st.latency.mean(), 0, "-"),
                int_fmt(st.latency.percentile(50.0).map(|v| v as f64), "-"),
                int_fmt(st.latency.percentile(95.0).map(|v| v as f64), "-"),
                num_fmt(st.latency.max, 0, "-"),
                comma_u128(st.tokens_total as u128),
            ];
            lines.push(format!("| {} |", cells.join(" | ")));
        }
    } else {
        lines.push("_No tool field found in any record._".to_string());
    }
    lines.push(String::new());

    if !summary.statuses.is_empty() {
        lines.push("### Status".to_string());
        lines.push(String::new());
        lines.push("| Status | Count |".to_string());
        lines.push("|---|---:|".to_string());
        for (label, count) in summary.sorted_statuses() {
            lines.push(format!(
                "| {} | {} |",
                cell(&label),
                comma_u128(count as u128)
            ));
        }
        lines.push(String::new());
    }

    let slow = summary.slowest();
    lines.push(format!("### Slowest steps (top {})", slow.len()));
    lines.push(String::new());
    if !slow.is_empty() {
        lines.push("| # | ms | tool | timestamp | status | detail |".to_string());
        lines.push("|--:|---:|---|---|---|---|".to_string());
        for (i, step) in slow.iter().enumerate() {
            let detail_cell = cell(&step.detail);
            let detail_cell = if detail_cell.is_empty() {
                " ".to_string()
            } else {
                detail_cell
            };
            let cells = [
                (i + 1).to_string(),
                int_fmt(Some(step.ms), "-"),
                cell(&step.tool.clone().unwrap_or_else(|| NO_TOOL.to_string())),
                cell(&step.timestamp.clone().unwrap_or_else(|| "-".to_string())),
                cell(&step.status),
                detail_cell,
            ];
            lines.push(format!("| {} |", cells.join(" | ")));
        }
    } else {
        lines.push("_No latency field found in any record._".to_string());
    }
    lines.push(String::new());

    let errors = summary.top_errors();
    if !errors.is_empty() {
        lines.push(format!(
            "### Top error messages (top {} of {})",
            errors.len(),
            summary.error_messages.len()
        ));
        lines.push(String::new());
        lines.push("| Count | Message |".to_string());
        lines.push("|---:|---|".to_string());
        for (message, count) in errors {
            lines.push(format!(
                "| {} | {} |",
                comma_u128(count as u128),
                cell(&message)
            ));
        }
        lines.push(String::new());
    }

    let joined = lines.join("\n");
    format!("{}\n", joined.trim_end_matches('\n'))
}

// --------------------------------------------------------------------------- summary: json

pub fn render_summary_json(summary: &Summary) -> String {
    dump_pretty(&summary.to_json()) + "\n"
}

/// Unused helper kept for parity with the Python module's `_version()`.
pub fn version_string() -> String {
    VERSION.to_string()
}

/// Format a float with Python `repr` (exposed for tests).
pub fn float_repr(value: f64) -> String {
    py_float_repr(value)
}

/// Round helper exposed for tests.
pub fn round_to(value: f64, digits: usize) -> f64 {
    round_digits(value, digits)
}
