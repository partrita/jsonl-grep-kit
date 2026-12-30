//! Field resolution for heterogeneous JSONL agent traces.
//!
//! Every helper is a *lookup convention*: the first dotted path in the alias list
//! that resolves to a usable value wins.

use crate::json::{dump_sorted_compact, py_float_repr, py_str, JsonValue};

pub const TIMESTAMP_PATHS: &[&str] = &[
    "timestamp",
    "ts",
    "time",
    "created_at",
    "started_at",
    "start_time",
    "at",
];
pub const TOOL_PATHS: &[&str] = &["tool.name", "tool_name", "tool", "function.name", "name"];
pub const TOOL_ID_PATHS: &[&str] = &["tool.id", "tool_id", "function.id"];
pub const LATENCY_PATHS: &[&str] = &[
    "latency_ms",
    "duration_ms",
    "elapsed_ms",
    "tool.duration_ms",
    "tool.latency_ms",
    "metrics.latency_ms",
    "metrics.duration_ms",
    "latency.ms",
    "duration.ms",
    "timing.ms",
];
pub const LEVEL_PATHS: &[&str] = &["level", "severity", "log_level", "lvl"];
pub const STATUS_PATHS: &[&str] = &["status", "state", "outcome"];
pub const ERROR_PATHS: &[&str] = &["error", "err", "exception"];
pub const MESSAGE_PATHS: &[&str] = &[
    "message",
    "msg",
    "detail",
    "output",
    "summary",
    "tool.args.query",
];
pub const TOTAL_TOKEN_PATHS: &[&str] = &[
    "usage.total_tokens",
    "total_tokens",
    "tokens.total",
    "usage.tokens",
];
pub const PROMPT_TOKEN_PATHS: &[&str] = &[
    "usage.prompt_tokens",
    "usage.input_tokens",
    "prompt_tokens",
    "input_tokens",
    "tokens.prompt",
    "tokens.input",
];
pub const COMPLETION_TOKEN_PATHS: &[&str] = &[
    "usage.completion_tokens",
    "usage.output_tokens",
    "completion_tokens",
    "output_tokens",
    "tokens.completion",
    "tokens.output",
];

pub const ERROR_LEVELS: &[&str] = &["error", "err", "fatal", "critical", "crit", "severe"];
pub const ERROR_STATUSES: &[&str] = &[
    "error",
    "err",
    "failed",
    "failure",
    "timeout",
    "timed_out",
    "crashed",
    "aborted",
];

/// Resolve a dotted `path` inside `record`; `None` is the Python `MISSING` sentinel.
///
/// Mapping keys are looked up verbatim; a numeric segment indexes a list.
pub fn resolve<'a>(record: &'a JsonValue, path: &str) -> Option<&'a JsonValue> {
    let mut current = record;
    for segment in path.split('.') {
        match current {
            JsonValue::Object(_) => {
                current = current.get(segment)?;
            }
            JsonValue::Array(items) => {
                let stripped = segment.trim_start_matches('-');
                if stripped.is_empty() || !stripped.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                // A segment may carry several leading '-' characters; reject those.
                if segment.starts_with("--") {
                    return None;
                }
                let index: isize = segment.parse().ok()?;
                let len = items.len() as isize;
                if index < -len || index >= len {
                    return None;
                }
                let idx = if index < 0 {
                    (len + index) as usize
                } else {
                    index as usize
                };
                current = &items[idx];
            }
            _ => return None,
        }
    }
    Some(current)
}

fn is_missing_value(value: Option<&JsonValue>) -> bool {
    match value {
        None => true,
        Some(JsonValue::Null) => true,
        Some(v) => v.is_empty_str(),
    }
}

fn first_present<'a>(record: &'a JsonValue, paths: &[&str]) -> Option<(String, &'a JsonValue)> {
    for path in paths {
        let value = resolve(record, path);
        if !is_missing_value(value) {
            return Some(((*path).to_string(), value.unwrap()));
        }
    }
    None
}

/// Return `value` as a float when it is a number or a numeric string.
///
/// Booleans are *not* numbers here, and NaN/inf are rejected.
pub fn as_number(value: &JsonValue) -> Option<f64> {
    match value {
        JsonValue::Bool(_) | JsonValue::Null => None,
        JsonValue::Int(v) => Some(*v as f64),
        JsonValue::Float(v) => {
            if v.is_finite() {
                Some(*v)
            } else {
                None
            }
        }
        JsonValue::Str(s) => {
            let stripped = s.trim();
            let no_commas = stripped.replace(',', "");
            let mut text = no_commas.as_str();
            if text.to_lowercase().ends_with("ms") {
                text = text[..text.len() - 2].trim();
            }
            // Python's float() accepts underscores between digits.
            let cleaned: String = if text.contains('_') {
                let mut out = String::with_capacity(text.len());
                let mut prev_digit = false;
                for ch in text.chars() {
                    if ch == '_' {
                        if !prev_digit {
                            return None;
                        }
                        prev_digit = false;
                        continue;
                    }
                    prev_digit = ch.is_ascii_digit();
                    out.push(ch);
                }
                out
            } else {
                text.to_string()
            };
            let number = cleaned.parse::<f64>().ok()?;
            if number.is_finite() {
                Some(number)
            } else {
                None
            }
        }
        JsonValue::Array(_) | JsonValue::Object(_) => None,
    }
}

pub fn as_int(value: &JsonValue) -> Option<i64> {
    as_number(value).map(|n| n as i64)
}

pub fn timestamp(record: &JsonValue) -> Option<String> {
    let (_, value) = first_present(record, TIMESTAMP_PATHS)?;
    match value {
        JsonValue::Str(s) => Some(s.clone()),
        JsonValue::Int(v) => Some(v.to_string()),
        JsonValue::Float(v) => Some(py_float_repr(*v)),
        _ => None,
    }
}

pub fn tool_name(record: &JsonValue) -> Option<String> {
    for path in TOOL_PATHS {
        if let Some(JsonValue::Str(s)) = resolve(record, path) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    for path in TOOL_ID_PATHS {
        if let Some(JsonValue::Str(s)) = resolve(record, path) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

pub fn latency_ms(record: &JsonValue) -> Option<f64> {
    let (_, value) = first_present(record, LATENCY_PATHS)?;
    as_number(value)
}

pub fn level(record: &JsonValue) -> Option<String> {
    let (_, value) = first_present(record, LEVEL_PATHS)?;
    Some(py_str(value).trim().to_string())
}

pub fn status(record: &JsonValue) -> Option<String> {
    let (_, value) = first_present(record, STATUS_PATHS)?;
    Some(py_str(value).trim().to_string())
}

fn error_value(record: &JsonValue) -> Option<&JsonValue> {
    for path in ERROR_PATHS {
        let Some(value) = resolve(record, path) else {
            continue;
        };
        if value.is_null() {
            continue;
        }
        if let JsonValue::Str(s) = value {
            if s.trim().is_empty() {
                continue;
            }
        }
        if value.is_empty_container() {
            continue;
        }
        if value.is_false() {
            continue;
        }
        return Some(value);
    }
    None
}

/// True when the record represents a failed step.
pub fn is_error(record: &JsonValue) -> bool {
    if error_value(record).is_some() {
        return true;
    }
    if let Some(lvl) = level(record) {
        if ERROR_LEVELS.contains(&lvl.to_lowercase().as_str()) {
            return true;
        }
    }
    if let Some(st) = status(record) {
        if ERROR_STATUSES.contains(&st.to_lowercase().as_str()) {
            return true;
        }
    }
    for key in ["is_error", "isError"] {
        if record.get(key).map(|v| v.is_true()).unwrap_or(false) {
            return true;
        }
    }
    for key in ["ok", "success"] {
        if record.get(key).map(|v| v.is_false()).unwrap_or(false) {
            return true;
        }
    }
    for key in ["status_code", "http_status", "statusCode"] {
        if let Some(value) = record.get(key) {
            if let Some(code) = as_int(value) {
                if code >= 400 {
                    return true;
                }
            }
        }
    }
    false
}

/// Collapse whitespace to single spaces and truncate to `width` characters with `…`.
pub fn collapse(text: &str, width: Option<usize>) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some(w) = width {
        if flat.chars().count() > w {
            let truncated: String = flat.chars().take(w.saturating_sub(1)).collect();
            return format!("{}…", truncated.trim_end());
        }
    }
    flat
}

/// Human readable one-line error description, or `None` if not an error.
pub fn error_summary(record: &JsonValue, width: usize) -> Option<String> {
    if let Some(value) = error_value(record) {
        match value {
            JsonValue::Object(_) => {
                let mut kind: Option<String> = None;
                for key in ["type", "kind", "name", "code", "class"] {
                    if let Some(JsonValue::Str(s)) = value.get(key) {
                        let trimmed = s.trim();
                        if !trimmed.is_empty() {
                            kind = Some(trimmed.to_string());
                            break;
                        }
                    }
                }
                let mut message: Option<String> = None;
                for key in ["message", "msg", "detail", "reason", "description"] {
                    if let Some(JsonValue::Str(s)) = value.get(key) {
                        let trimmed = s.trim();
                        if !trimmed.is_empty() {
                            message = Some(trimmed.to_string());
                            break;
                        }
                    }
                }
                if let (Some(k), Some(m)) = (&kind, &message) {
                    return Some(collapse(&format!("{}: {}", k, m), Some(width)));
                }
                if let Some(m) = message {
                    return Some(collapse(&m, Some(width)));
                }
                if let Some(k) = kind {
                    return Some(collapse(&k, Some(width)));
                }
                return Some(collapse(&dump_sorted_compact(value), Some(width)));
            }
            JsonValue::Bool(true) => {
                // `error: true` carries no message — fall through to level/status/message.
            }
            other => {
                return Some(collapse(&py_str(other), Some(width)));
            }
        }
    }
    if !is_error(record) {
        return None;
    }
    let lvl = level(record).filter(|s| !s.is_empty());
    let st = status(record).filter(|s| !s.is_empty());
    if let (Some(l), Some(s)) = (&lvl, &st) {
        if l.to_lowercase() != s.to_lowercase() {
            return Some(collapse(&format!("{}: {}", l, s), Some(width)));
        }
    }
    if let Some(l) = lvl {
        return Some(collapse(&l, Some(width)));
    }
    if let Some(s) = st {
        return Some(collapse(&s, Some(width)));
    }
    if let Some(message) = message_text(record) {
        return Some(collapse(&message, Some(width)));
    }
    Some("error".to_string())
}

pub fn message_text(record: &JsonValue) -> Option<String> {
    for path in MESSAGE_PATHS {
        if let Some(JsonValue::Str(s)) = resolve(record, path) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn jsonable(value: &JsonValue) -> String {
    match value {
        JsonValue::Str(s) => s.clone(),
        other => dump_sorted_compact(other),
    }
}

/// One-line description used in filter tables: the error, else the message.
pub fn detail(record: &JsonValue, width: usize) -> String {
    if is_error(record) {
        if let Some(summary) = error_summary(record, width) {
            if !summary.is_empty() {
                return collapse(&summary, Some(width));
            }
        }
    }
    if let Some(message) = message_text(record) {
        return collapse(&message, Some(width));
    }
    for path in ["input", "args", "tool.args", "function.arguments", "prompt"] {
        if let Some(value) = resolve(record, path) {
            if !is_missing_value(Some(value)) {
                return collapse(&jsonable(value), Some(width));
            }
        }
    }
    String::new()
}

/// Status shown in tables: `status`, else `level`, else ok/error.
pub fn display_status(record: &JsonValue) -> String {
    if let Some(st) = status(record) {
        return st;
    }
    if let Some(lvl) = level(record) {
        return lvl;
    }
    if is_error(record) {
        "error".to_string()
    } else {
        "ok".to_string()
    }
}

/// Return `(total, prompt, completion)` token counts; missing parts are `None`.
pub fn tokens(record: &JsonValue) -> (Option<i64>, Option<i64>, Option<i64>) {
    let total_v = first_present(record, TOTAL_TOKEN_PATHS).map(|(_, v)| v);
    let prompt_v = first_present(record, PROMPT_TOKEN_PATHS).map(|(_, v)| v);
    let completion_v = first_present(record, COMPLETION_TOKEN_PATHS).map(|(_, v)| v);
    let mut total = total_v.and_then(as_int);
    let prompt = prompt_v.and_then(as_int);
    let completion = completion_v.and_then(as_int);
    if total.is_none() && (prompt.is_some() || completion.is_some()) {
        total = Some(prompt.unwrap_or(0) + completion.unwrap_or(0));
    }
    if total.is_none() {
        return (None, None, None);
    }
    (total, prompt, completion)
}
