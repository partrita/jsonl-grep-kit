//! Filter predicates for `jsonl-grep-kit filter`.

use crate::json::{dump_sorted_compact, py_repr_str, JsonValue};
use crate::records::{as_number, is_error, latency_ms, resolve, tool_name};
use regex::{Regex, RegexBuilder};

const WHERE_PATTERN: &str = r"(?s)^\s*([A-Za-z0-9_.\-\[\]]+)\s*(!=|>=|<=|=|>|<|~)\s*(.*)$";

/// Raised for an invalid `--where` clause or regex (exit code 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterError(pub String);

impl std::fmt::Display for FilterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for FilterError {}

/// Literal right-hand side of a `--where` clause.
#[derive(Debug, Clone, PartialEq)]
pub enum Lit {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

/// Parse the right-hand side of a `--where` clause.
///
/// Returns `(value, quoted)`. `true`/`false`/`null` become literals, numbers become
/// int/float, quoted text is always a string and anything else stays a string.
pub fn parse_literal(text: &str) -> (Lit, bool) {
    let raw = text.trim();
    let chars: Vec<char> = raw.chars().collect();
    if chars.len() >= 2
        && chars[0] == chars[chars.len() - 1]
        && (chars[0] == '\'' || chars[0] == '"')
    {
        let inner: String = chars[1..chars.len() - 1].iter().collect();
        return (Lit::Str(inner), true);
    }
    let lowered = raw.to_lowercase();
    if lowered == "true" {
        return (Lit::Bool(true), false);
    }
    if lowered == "false" {
        return (Lit::Bool(false), false);
    }
    if lowered == "null" || lowered == "none" {
        return (Lit::Null, false);
    }
    if let Ok(v) = raw.parse::<i64>() {
        return (Lit::Int(v), false);
    }
    if let Ok(v) = raw.parse::<f64>() {
        return (Lit::Float(v), false);
    }
    (Lit::Str(raw.to_string()), false)
}

fn lit_as_number(lit: &Lit) -> Option<f64> {
    match lit {
        Lit::Int(v) => Some(*v as f64),
        Lit::Float(v) => Some(*v),
        _ => None,
    }
}

fn equals(actual: &JsonValue, expected: &Lit, force_string: bool, ignore_case: bool) -> bool {
    // `actual` is never MISSING here (caller checks first).
    if let JsonValue::Array(items) = actual {
        return items
            .iter()
            .any(|item| equals(item, expected, force_string, ignore_case));
    }
    if expected_is_bool(expected) || actual.is_bool() {
        return match (expected, actual) {
            (Lit::Bool(e), JsonValue::Bool(a)) => e == a,
            _ => false,
        };
    }
    if matches!(expected, Lit::Null) {
        return actual.is_null();
    }
    if actual.is_null() {
        return false;
    }
    if let Some(expected_num) = lit_as_number(expected) {
        if !force_string {
            match actual {
                JsonValue::Object(_) | JsonValue::Array(_) => return false,
                _ => {}
            }
            if let Some(actual_num) = as_number(actual) {
                return actual_num == expected_num;
            }
            return false;
        }
    }
    if let Lit::Str(expected_str) = expected {
        if let JsonValue::Str(actual_str) = actual {
            if ignore_case {
                return actual_str.to_lowercase() == expected_str.to_lowercase();
            }
            return actual_str == expected_str;
        }
        if force_string || actual.is_null() {
            return false;
        }
        return dump_sorted_compact(actual) == *expected_str;
    }
    false
}

fn expected_is_bool(lit: &Lit) -> bool {
    matches!(lit, Lit::Bool(_))
}

fn ordered(actual: &JsonValue, expected: &Lit, op: &str, force_string: bool) -> bool {
    if force_string {
        return false;
    }
    if let JsonValue::Array(items) = actual {
        return items
            .iter()
            .any(|item| ordered(item, expected, op, force_string));
    }
    let left_num = as_number(actual);
    let right_num = lit_as_number(expected);
    enum Cmp<'a> {
        Num(f64, f64),
        Str(&'a str, &'a str),
    }
    let cmp = match (left_num, right_num) {
        (Some(l), Some(r)) => Cmp::Num(l, r),
        _ => {
            if let (JsonValue::Str(a), Lit::Str(e)) = (actual, expected) {
                Cmp::Str(a.as_str(), e.as_str())
            } else {
                return false;
            }
        }
    };
    match (cmp, op) {
        (Cmp::Num(l, r), ">") => l > r,
        (Cmp::Num(l, r), ">=") => l >= r,
        (Cmp::Num(l, r), "<") => l < r,
        (Cmp::Num(l, r), _) => l <= r,
        (Cmp::Str(l, r), ">") => l > r,
        (Cmp::Str(l, r), ">=") => l >= r,
        (Cmp::Str(l, r), "<") => l < r,
        (Cmp::Str(l, r), _) => l <= r,
    }
}

fn regex_matches(pattern: &Regex, actual: &JsonValue) -> bool {
    if let JsonValue::Array(items) = actual {
        return items.iter().any(|item| regex_matches(pattern, item));
    }
    match actual {
        JsonValue::Str(s) => pattern.is_match(s),
        other => pattern.is_match(&dump_sorted_compact(other)),
    }
}

/// A single `--where KEY OP VALUE` condition.
#[derive(Debug, Clone)]
pub struct WhereClause {
    pub key: String,
    pub op: String,
    pub source: String,
    pub value: Lit,
    pub quoted: bool,
    pub ignore_case: bool,
    pub pattern: Option<Regex>,
}

impl WhereClause {
    pub fn matches(&self, record: &JsonValue) -> bool {
        let Some(actual) = resolve(record, &self.key) else {
            return false;
        };
        match self.op.as_str() {
            "=" => equals(actual, &self.value, self.quoted, self.ignore_case),
            "!=" => !equals(actual, &self.value, self.quoted, self.ignore_case),
            "~" => match &self.pattern {
                Some(p) => regex_matches(p, actual),
                None => false,
            },
            _ => ordered(actual, &self.value, &self.op, self.quoted),
        }
    }
}

/// Parse `KEY=VAL` / `KEY>=N` / `KEY~REGEX` / `KEY!=VAL`.
pub fn parse_where(text: &str, ignore_case: bool) -> Result<WhereClause, FilterError> {
    let re = Regex::new(WHERE_PATTERN).expect("WHERE_PATTERN is valid");
    let Some(caps) = re.captures(text) else {
        return Err(FilterError(format!(
            "invalid --where clause {}: expected KEY=VALUE, KEY!=VALUE, KEY>=N, KEY<STR, KEY~REGEX",
            py_repr_str(text)
        )));
    };
    let key = caps.get(1).unwrap().as_str().to_string();
    let op = caps.get(2).unwrap().as_str().to_string();
    let rhs = caps.get(3).map(|m| m.as_str()).unwrap_or("");
    if rhs.is_empty() && op != "=" {
        return Err(FilterError(format!(
            "invalid --where clause {}: missing value after {}",
            py_repr_str(text),
            py_repr_str(&op)
        )));
    }
    let (value, quoted) = parse_literal(rhs);
    let pattern = if op == "~" {
        match RegexBuilder::new(rhs).case_insensitive(ignore_case).build() {
            Ok(p) => Some(p),
            Err(exc) => {
                return Err(FilterError(format!(
                    "invalid regex in --where {}: {}",
                    py_repr_str(text),
                    exc
                )))
            }
        }
    } else {
        None
    };
    Ok(WhereClause {
        key,
        op,
        source: text.to_string(),
        value,
        quoted,
        ignore_case,
        pattern,
    })
}

/// All predicates of one `filter` run (AND across options, OR within `--tool`).
#[derive(Debug, Clone, Default)]
pub struct FilterSpec {
    pub tools: Vec<String>,
    pub min_ms: Option<f64>,
    pub max_ms: Option<f64>,
    pub errors_only: bool,
    pub wheres: Vec<WhereClause>,
    pub grep: Option<(Regex, String)>,
    pub limit: Option<i64>,
    pub ignore_case: bool,
}

impl FilterSpec {
    pub fn matches(&self, record: &JsonValue, raw: &str) -> bool {
        if self.errors_only && !is_error(record) {
            return false;
        }
        if !self.tools.is_empty() {
            let Some(tool) = tool_name(record) else {
                return false;
            };
            if self.ignore_case {
                let lowered = tool.to_lowercase();
                if !self.tools.iter().any(|t| t.to_lowercase() == lowered) {
                    return false;
                }
            } else if !self.tools.iter().any(|t| t == &tool) {
                return false;
            }
        }
        if self.min_ms.is_some() || self.max_ms.is_some() {
            let Some(lat) = latency_ms(record) else {
                return false;
            };
            if let Some(min) = self.min_ms {
                if lat < min {
                    return false;
                }
            }
            if let Some(max) = self.max_ms {
                if lat > max {
                    return false;
                }
            }
        }
        for clause in &self.wheres {
            if !clause.matches(record) {
                return false;
            }
        }
        if let Some((pattern, _)) = &self.grep {
            if !pattern.is_match(raw) {
                return false;
            }
        }
        true
    }

    /// Mirror of Python `FilterSpec.to_dict()` (key order preserved for JSON output).
    pub fn to_json(&self) -> JsonValue {
        JsonValue::Object(vec![
            (
                "tools".to_string(),
                JsonValue::Array(self.tools.iter().cloned().map(JsonValue::Str).collect()),
            ),
            (
                "min_ms".to_string(),
                match self.min_ms {
                    Some(v) => JsonValue::Float(v),
                    None => JsonValue::Null,
                },
            ),
            (
                "max_ms".to_string(),
                match self.max_ms {
                    Some(v) => JsonValue::Float(v),
                    None => JsonValue::Null,
                },
            ),
            ("errors".to_string(), JsonValue::Bool(self.errors_only)),
            (
                "where".to_string(),
                JsonValue::Array(
                    self.wheres
                        .iter()
                        .map(|c| JsonValue::Str(c.source.clone()))
                        .collect(),
                ),
            ),
            (
                "grep".to_string(),
                match &self.grep {
                    Some((_, source)) => JsonValue::Str(source.clone()),
                    None => JsonValue::Null,
                },
            ),
            ("ignore_case".to_string(), JsonValue::Bool(self.ignore_case)),
            (
                "limit".to_string(),
                match self.limit {
                    Some(v) => JsonValue::Int(v),
                    None => JsonValue::Null,
                },
            ),
        ])
    }
}
