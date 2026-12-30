//! Online (single-pass, bounded-memory) aggregation for `jsonl-grep-kit summary`.
//!
//! Nothing here keeps the records themselves: the only per-record state that is
//! retained is a fixed-size top-N heap of the slowest steps and counters/histograms.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

use crate::json::JsonValue;
use crate::records::{
    detail, display_status, error_summary, is_error, latency_ms, timestamp, tokens, tool_name,
};
use crate::VERSION;

/// Tool label used for records that carry no tool field.
pub const NO_TOOL: &str = "(none)";

/// Round to `digits` decimal places (Python `round(x, digits)` equivalent).
pub fn round_digits(value: f64, digits: usize) -> f64 {
    let text = format!("{:.*}", digits, value);
    text.parse::<f64>().unwrap_or(value)
}

pub fn round1(value: f64) -> f64 {
    round_digits(value, 1)
}

/// Python `round(x)` with no digits: banker's rounding to an integer.
pub fn py_round_int(value: f64) -> i64 {
    let floor = value.floor();
    let diff = value - floor;
    if diff > 0.5 {
        (floor as i64) + 1
    } else if diff < 0.5 {
        floor as i64
    } else {
        let f = floor as i64;
        if f % 2 == 0 {
            f
        } else {
            f + 1
        }
    }
}

/// Bounded log-linear histogram for approximate latency percentiles.
///
/// Values below `LINEAR_LIMIT` ms get one exact 1 ms bucket each; values at or
/// above it are bucketed with 16 buckets per power of two (~4.4% resolution).
#[derive(Debug, Clone, Default)]
pub struct Histogram {
    pub buckets: BTreeMap<u32, u64>,
    pub count: u64,
    pub total: f64,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl Histogram {
    pub const LINEAR_LIMIT: f64 = 1024.0;
    pub const RESOLUTION: f64 = 16.0;

    pub fn new() -> Self {
        Histogram::default()
    }

    fn index(value: f64) -> u32 {
        if value < 0.0 {
            return 0;
        }
        if value < Self::LINEAR_LIMIT {
            return value as u32;
        }
        Self::LINEAR_LIMIT as u32 + ((value / Self::LINEAR_LIMIT).log2() * Self::RESOLUTION) as u32
    }

    fn value(index: u32) -> f64 {
        if (index as f64) < Self::LINEAR_LIMIT {
            return index as f64;
        }
        Self::LINEAR_LIMIT * 2f64.powf((index as f64 - Self::LINEAR_LIMIT + 0.5) / Self::RESOLUTION)
    }

    pub fn add(&mut self, value: f64) {
        let number = value;
        self.count += 1;
        self.total += number;
        if self.min.map(|m| number < m).unwrap_or(true) {
            self.min = Some(number);
        }
        if self.max.map(|m| number > m).unwrap_or(true) {
            self.max = Some(number);
        }
        let index = Self::index(number);
        *self.buckets.entry(index).or_insert(0) += 1;
    }

    pub fn mean(&self) -> Option<f64> {
        if self.count > 0 {
            Some(self.total / self.count as f64)
        } else {
            None
        }
    }

    /// Nearest-rank percentile from the histogram buckets (rounded to an int).
    pub fn percentile(&self, pct: f64) -> Option<i64> {
        if self.count == 0 {
            return None;
        }
        let rank = ((pct / 100.0 * self.count as f64).ceil() as u64).max(1);
        let mut seen: u64 = 0;
        for (&index, &count) in &self.buckets {
            seen += count;
            if seen >= rank {
                return Some(py_round_int(Self::value(index)));
            }
        }
        self.max.map(py_round_int)
    }

    pub fn to_json(&self) -> JsonValue {
        JsonValue::Object(vec![
            ("count".to_string(), JsonValue::Int(self.count as i64)),
            (
                "mean".to_string(),
                self.mean()
                    .map(|m| JsonValue::Float(round1(m)))
                    .unwrap_or(JsonValue::Null),
            ),
            (
                "p50".to_string(),
                self.percentile(50.0)
                    .map(JsonValue::Int)
                    .unwrap_or(JsonValue::Null),
            ),
            (
                "p95".to_string(),
                self.percentile(95.0)
                    .map(JsonValue::Int)
                    .unwrap_or(JsonValue::Null),
            ),
            (
                "min".to_string(),
                self.min
                    .map(|m| JsonValue::Float(round1(m)))
                    .unwrap_or(JsonValue::Null),
            ),
            (
                "max".to_string(),
                self.max
                    .map(|m| JsonValue::Float(round1(m)))
                    .unwrap_or(JsonValue::Null),
            ),
        ])
    }
}

#[derive(Debug, Clone, Default)]
pub struct ToolStats {
    pub calls: u64,
    pub errors: u64,
    pub latency: Histogram,
    pub tokens_total: u64,
    pub tokens_prompt: u64,
    pub tokens_completion: u64,
    pub token_records: u64,
}

impl ToolStats {
    pub fn add(
        &mut self,
        is_err: bool,
        lat: Option<f64>,
        tok: (Option<i64>, Option<i64>, Option<i64>),
    ) {
        self.calls += 1;
        if is_err {
            self.errors += 1;
        }
        if let Some(l) = lat {
            self.latency.add(l);
        }
        let (total, prompt, completion) = tok;
        if let Some(t) = total {
            self.token_records += 1;
            self.tokens_total += t as u64;
            self.tokens_prompt += prompt.unwrap_or(0) as u64;
            self.tokens_completion += completion.unwrap_or(0) as u64;
        }
    }

    pub fn error_rate(&self) -> f64 {
        if self.calls > 0 {
            self.errors as f64 / self.calls as f64
        } else {
            0.0
        }
    }

    pub fn to_json(&self, name: &str) -> JsonValue {
        JsonValue::Object(vec![
            ("name".to_string(), JsonValue::Str(name.to_string())),
            ("calls".to_string(), JsonValue::Int(self.calls as i64)),
            ("errors".to_string(), JsonValue::Int(self.errors as i64)),
            (
                "error_rate".to_string(),
                JsonValue::Float(round_digits(self.error_rate(), 4)),
            ),
            ("latency_ms".to_string(), self.latency.to_json()),
            (
                "tokens".to_string(),
                JsonValue::Object(vec![
                    (
                        "total".to_string(),
                        JsonValue::Int(self.tokens_total as i64),
                    ),
                    (
                        "prompt".to_string(),
                        JsonValue::Int(self.tokens_prompt as i64),
                    ),
                    (
                        "completion".to_string(),
                        JsonValue::Int(self.tokens_completion as i64),
                    ),
                    (
                        "records".to_string(),
                        JsonValue::Int(self.token_records as i64),
                    ),
                ]),
            ),
        ])
    }
}

/// A single (slowest N) step retained in the bounded heap.
#[derive(Debug, Clone)]
pub struct Step {
    pub ms: f64,
    pub seq: u64,
    pub file: String,
    pub line: u64,
    pub timestamp: Option<String>,
    pub tool: Option<String>,
    pub status: String,
    pub detail: String,
}

impl Step {
    pub fn to_json(&self) -> JsonValue {
        JsonValue::Object(vec![
            ("ms".to_string(), JsonValue::Float(round1(self.ms))),
            ("file".to_string(), JsonValue::Str(self.file.clone())),
            ("line".to_string(), JsonValue::Int(self.line as i64)),
            (
                "timestamp".to_string(),
                match &self.timestamp {
                    Some(t) => JsonValue::Str(t.clone()),
                    None => JsonValue::Null,
                },
            ),
            (
                "tool".to_string(),
                match &self.tool {
                    Some(t) => JsonValue::Str(t.clone()),
                    None => JsonValue::Null,
                },
            ),
            ("status".to_string(), JsonValue::Str(self.status.clone())),
            ("detail".to_string(), JsonValue::Str(self.detail.clone())),
        ])
    }
}

/// Heap item ordered so that `BinaryHeap::peek` returns the smallest `(lat, -seq)` key
/// (the eviction candidate), mirroring Python's min-heap of `(lat, -seq, step)`.
struct HeapItem {
    lat: f64,
    seq: u64,
}

impl PartialEq for HeapItem {
    fn eq(&self, other: &Self) -> bool {
        self.lat == other.lat && self.seq == other.seq
    }
}
impl Eq for HeapItem {}

impl PartialOrd for HeapItem {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for HeapItem {
    fn cmp(&self, other: &Self) -> Ordering {
        // Reversed ordering: smaller (lat, -seq) compares as Greater so it sits on top.
        other
            .lat
            .partial_cmp(&self.lat)
            .unwrap_or(Ordering::Equal)
            .then_with(|| self.seq.cmp(&other.seq))
    }
}

/// Online summary over one or more JSONL inputs.
pub struct Summary {
    pub inputs: Vec<String>,
    pub top: usize,
    pub records: u64,
    pub bad_lines: u64,
    pub first_ts: Option<String>,
    pub last_ts: Option<String>,
    pub latency: Histogram,
    pub tools: Vec<(String, ToolStats)>,
    pub statuses: HashMap<String, u64>,
    pub error_messages: HashMap<String, u64>,
    pub error_count: u64,
    pub tokens_total: u64,
    pub tokens_prompt: u64,
    pub tokens_completion: u64,
    pub token_records: u64,
    slow_heap: BinaryHeap<HeapItem>,
    slow_steps: HashMap<u64, Step>,
    seq: u64,
}

impl Summary {
    pub fn new(inputs: Vec<String>, top: usize) -> Self {
        Summary {
            inputs,
            top,
            records: 0,
            bad_lines: 0,
            first_ts: None,
            last_ts: None,
            latency: Histogram::new(),
            tools: Vec::new(),
            statuses: HashMap::new(),
            error_messages: HashMap::new(),
            error_count: 0,
            tokens_total: 0,
            tokens_prompt: 0,
            tokens_completion: 0,
            token_records: 0,
            slow_heap: BinaryHeap::new(),
            slow_steps: HashMap::new(),
            seq: 0,
        }
    }

    pub fn add(&mut self, record: &JsonValue, file: &str, line: u64) {
        self.records += 1;
        self.seq += 1;
        let err = is_error(record);
        let lat = latency_ms(record);
        let tool = tool_name(record);
        let tok = tokens(record);

        let ts = timestamp(record);
        if let Some(ts_val) = &ts {
            if !ts_val.is_empty() {
                if self.first_ts.as_ref().map(|f| ts_val < f).unwrap_or(true) {
                    self.first_ts = Some(ts_val.clone());
                }
                if self.last_ts.as_ref().map(|l| ts_val > l).unwrap_or(true) {
                    self.last_ts = Some(ts_val.clone());
                }
            }
        }

        let tool_key = tool.clone().unwrap_or_else(|| NO_TOOL.to_string());
        if let Some(index) = self.tools.iter().position(|(name, _)| name == &tool_key) {
            self.tools[index].1.add(err, lat, tok);
        } else {
            let mut stats = ToolStats::default();
            stats.add(err, lat, tok);
            self.tools.push((tool_key, stats));
        }

        if let Some(l) = lat {
            self.latency.add(l);
        }

        let shown_status = display_status(record);
        *self.statuses.entry(shown_status.clone()).or_insert(0) += 1;

        if err {
            self.error_count += 1;
            let message = error_summary(record, 120).unwrap_or_else(|| "error".to_string());
            *self.error_messages.entry(message).or_insert(0) += 1;
        }

        let (total, prompt, completion) = tok;
        if let Some(t) = total {
            self.token_records += 1;
            self.tokens_total += t as u64;
            self.tokens_prompt += prompt.unwrap_or(0) as u64;
            self.tokens_completion += completion.unwrap_or(0) as u64;
        }

        if let Some(l) = lat {
            if self.top > 0 {
                let should_insert = if self.slow_heap.len() < self.top {
                    true
                } else if let Some(top_item) = self.slow_heap.peek() {
                    l > top_item.lat || (l == top_item.lat && self.seq < top_item.seq)
                } else {
                    true
                };
                if should_insert {
                    if self.slow_heap.len() >= self.top {
                        if let Some(old) = self.slow_heap.pop() {
                            self.slow_steps.remove(&old.seq);
                        }
                    }
                    let step = Step {
                        ms: l,
                        seq: self.seq,
                        file: file.to_string(),
                        line,
                        timestamp: ts,
                        tool,
                        status: shown_status,
                        detail: detail(record, 72),
                    };
                    self.slow_steps.insert(self.seq, step);
                    self.slow_heap.push(HeapItem {
                        lat: l,
                        seq: self.seq,
                    });
                }
            }
        }
    }

    pub fn error_rate(&self) -> f64 {
        if self.records > 0 {
            self.error_count as f64 / self.records as f64
        } else {
            0.0
        }
    }

    pub fn ranked_tools(&self) -> Vec<(&str, &ToolStats)> {
        let mut ranked: Vec<(&str, &ToolStats)> = self
            .tools
            .iter()
            .map(|(name, stats)| (name.as_str(), stats))
            .collect();
        ranked.sort_by(|a, b| b.1.calls.cmp(&a.1.calls).then_with(|| a.0.cmp(b.0)));
        ranked
    }

    pub fn slowest(&self) -> Vec<&Step> {
        let mut steps: Vec<&Step> = self
            .slow_heap
            .iter()
            .filter_map(|item| self.slow_steps.get(&item.seq))
            .collect();
        steps.sort_by(|a, b| {
            b.ms.partial_cmp(&a.ms)
                .unwrap_or(Ordering::Equal)
                .then_with(|| a.seq.cmp(&b.seq))
        });
        steps
    }

    pub fn top_errors(&self) -> Vec<(String, u64)> {
        let mut items: Vec<(String, u64)> = self
            .error_messages
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        items.truncate(self.top);
        items
    }

    pub fn sorted_statuses(&self) -> Vec<(String, u64)> {
        let mut items: Vec<(String, u64)> =
            self.statuses.iter().map(|(k, v)| (k.clone(), *v)).collect();
        items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        items
    }

    pub fn tokens_per_record(&self) -> Option<f64> {
        if self.token_records == 0 {
            None
        } else {
            Some(self.tokens_total as f64 / self.token_records as f64)
        }
    }

    pub fn to_json(&self) -> JsonValue {
        let ranked = self.ranked_tools();
        let tools: Vec<JsonValue> = ranked
            .iter()
            .map(|(name, stats)| stats.to_json(name))
            .collect();
        let per_record = self.tokens_per_record();
        JsonValue::Object(vec![
            (
                "tool".to_string(),
                JsonValue::Str("jsonl-grep-kit".to_string()),
            ),
            ("version".to_string(), JsonValue::Str(VERSION.to_string())),
            (
                "inputs".to_string(),
                JsonValue::Array(self.inputs.iter().cloned().map(JsonValue::Str).collect()),
            ),
            ("records".to_string(), JsonValue::Int(self.records as i64)),
            (
                "bad_lines".to_string(),
                JsonValue::Int(self.bad_lines as i64),
            ),
            (
                "time_range".to_string(),
                JsonValue::Object(vec![
                    (
                        "first".to_string(),
                        match &self.first_ts {
                            Some(v) => JsonValue::Str(v.clone()),
                            None => JsonValue::Null,
                        },
                    ),
                    (
                        "last".to_string(),
                        match &self.last_ts {
                            Some(v) => JsonValue::Str(v.clone()),
                            None => JsonValue::Null,
                        },
                    ),
                ]),
            ),
            ("latency_ms".to_string(), self.latency.to_json()),
            (
                "errors".to_string(),
                JsonValue::Object(vec![
                    ("count".to_string(), JsonValue::Int(self.error_count as i64)),
                    (
                        "rate".to_string(),
                        JsonValue::Float(round_digits(self.error_rate(), 4)),
                    ),
                    (
                        "distinct_messages".to_string(),
                        JsonValue::Int(self.error_messages.len() as i64),
                    ),
                ]),
            ),
            (
                "statuses".to_string(),
                JsonValue::Object(
                    self.sorted_statuses()
                        .into_iter()
                        .map(|(k, v)| (k, JsonValue::Int(v as i64)))
                        .collect(),
                ),
            ),
            (
                "tools_total".to_string(),
                JsonValue::Int(self.tools.len() as i64),
            ),
            ("tools".to_string(), JsonValue::Array(tools)),
            (
                "slowest_steps".to_string(),
                JsonValue::Array(self.slowest().into_iter().map(|s| s.to_json()).collect()),
            ),
            (
                "top_errors".to_string(),
                JsonValue::Array(
                    self.top_errors()
                        .into_iter()
                        .map(|(message, count)| {
                            JsonValue::Object(vec![
                                ("message".to_string(), JsonValue::Str(message)),
                                ("count".to_string(), JsonValue::Int(count as i64)),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "tokens".to_string(),
                JsonValue::Object(vec![
                    (
                        "total".to_string(),
                        JsonValue::Int(self.tokens_total as i64),
                    ),
                    (
                        "prompt".to_string(),
                        JsonValue::Int(self.tokens_prompt as i64),
                    ),
                    (
                        "completion".to_string(),
                        JsonValue::Int(self.tokens_completion as i64),
                    ),
                    (
                        "records".to_string(),
                        JsonValue::Int(self.token_records as i64),
                    ),
                    (
                        "mean_per_record".to_string(),
                        match per_record {
                            Some(v) => JsonValue::Float(round1(v)),
                            None => JsonValue::Null,
                        },
                    ),
                ]),
            ),
        ])
    }
}
