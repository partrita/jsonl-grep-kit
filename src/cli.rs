//! Command line interface for jsonl-grep-kit.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use regex::RegexBuilder;

use crate::filters::{parse_where, FilterSpec};
use crate::json::{self, py_repr_str, JsonValue};
use crate::render::{
    render_filter_json, render_filter_jsonl, render_filter_markdown, render_filter_text,
    render_summary_json, render_summary_markdown, render_summary_text, Match,
};
use crate::stats::Summary;
use crate::VERSION;

pub const PROG: &str = "jsonl-grep-kit";
const SKIP_DIRS: &[&str] = &[
    ".git",
    ".venv",
    "venv",
    "node_modules",
    "__pycache__",
    ".pytest_cache",
    ".ruff_cache",
];
const TRACE_SUFFIXES: &[&str] = &[".jsonl", ".ndjson", ".jsonl.gz", ".ndjson.gz"];
const MAX_BAD_MESSAGES: u64 = 20;

const TOP_HELP: &str = "\
usage: jsonl-grep-kit [-h] [--version] COMMAND ...

Streaming grep and summary toolkit for large JSONL/NDJSON AI-agent traces.
Pure Rust, single static binary. Exit codes: 0 ok, 1 input/parse error,
2 invalid option.

positional arguments:
  COMMAND
    filter      print records matching tool / latency / error / field / regex predicates
    summary     one-pass summary: records, latency percentiles, tools, errors, slowest steps, tokens
    version     print the version

options:
  -h, --help    show this help message and exit
  --version     show program's version number and exit

Run 'jsonl-grep-kit filter --help' or 'jsonl-grep-kit summary --help' for field aliases and examples.
";

const FILTER_HELP: &str = "\
usage: jsonl-grep-kit filter [-h] [--tool NAME] [--min-ms N] [--max-ms N] [--errors]
                             [--where KEY=VAL] [--grep REGEX] [-i] [--limit N]
                             [--format {text,jsonl,markdown,json}] [--output FILE]
                             [--skip-bad | --strict] FILE [FILE ...]

Filter JSONL records (streaming, one record at a time). All options are AND-ed;
repeat --tool or --where to OR / add conditions. Exit code 1 when malformed lines
were found (reported to stderr and skipped), or when --strict stops on the first.

options:
  FILE ...                  JSONL/NDJSON(.gz) files or directories
  --tool NAME               match tool name (repeatable, OR)
  --min-ms N                latency >= N ms
  --max-ms N                latency <= N ms
  --errors                  only records considered errors
  --where KEY=VAL           nested field condition with dot-path; ops: = != >= <= > < ~ (repeatable, AND)
  --grep REGEX              regex search on the raw JSON line
  -i, --ignore-case         case-insensitive --grep/--tool/--where
  --limit N                 stop after N matches
  --format {text,jsonl,markdown,json}
  --output FILE             write the report to FILE instead of stdout
  --skip-bad                silently skip malformed lines (exit 0)
  --strict                  abort at the first malformed line (exit 1)
  -h, --help                show this help message and exit
";

const SUMMARY_HELP: &str = "\
usage: jsonl-grep-kit summary [-h] [--top N] [--format {text,json,markdown}]
                              [--output FILE] [--skip-bad | --strict] FILE [FILE ...]

Aggregate JSONL records online (bounded memory: no full-file load). Reports record
count, time range, latency mean/p50/p95/max, per-tool calls/errors/latency/tokens,
status counts, the N slowest steps and the N most frequent error messages.

options:
  FILE ...                  JSONL/NDJSON(.gz) files or directories
  --top N                   rows shown in ranking tables (default 5)
  --format {text,json,markdown}
  --output FILE             write the report to FILE instead of stdout
  --skip-bad                silently skip malformed lines (exit 0)
  --strict                  abort at the first malformed line (exit 1)
  -h, --help                show this help message and exit
";

pub enum CliError {
    Usage(String),
    Input(String),
}

fn io_strerror(err: &io::Error) -> String {
    let text = err.to_string();
    match text.find(" (os error") {
        Some(idx) => text[..idx].to_string(),
        None => text,
    }
}

// --------------------------------------------------------------------------- input handling

fn sorted_walk(dir: &Path, root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    children.sort();
    for path in children {
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            sorted_walk(&path, root, out);
            continue;
        }
        if !meta.is_file() && !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name() else {
            continue;
        };
        let name_lower = name.to_string_lossy().to_lowercase();
        if !TRACE_SUFFIXES.iter().any(|s| name_lower.ends_with(s)) {
            continue;
        }
        let rel = path.strip_prefix(root).unwrap_or(&path);
        let skip = rel
            .parent()
            .map(|p| {
                p.components().any(|comp| {
                    let part = comp.as_os_str().to_string_lossy();
                    SKIP_DIRS.contains(&part.as_ref())
                })
            })
            .unwrap_or(false);
        if !skip {
            out.push(path);
        }
    }
}

/// Expand directories to their JSONL files, in deterministic sorted order.
pub fn expand_paths(paths: &[String]) -> Result<Vec<String>, CliError> {
    let mut expanded: Vec<String> = Vec::new();
    for raw in paths {
        let path = Path::new(raw);
        if path.is_dir() {
            let mut found: Vec<PathBuf> = Vec::new();
            sorted_walk(path, path, &mut found);
            found.sort_by(|a, b| {
                let ka: Vec<String> = a
                    .strip_prefix(path)
                    .unwrap_or(a)
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                let kb: Vec<String> = b
                    .strip_prefix(path)
                    .unwrap_or(b)
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                ka.cmp(&kb)
            });
            if found.is_empty() {
                return Err(CliError::Input(format!(
                    "{}: directory contains no .jsonl/.ndjson files",
                    raw
                )));
            }
            for p in found {
                expanded.push(p.to_string_lossy().into_owned());
            }
        } else if path.exists() {
            expanded.push(raw.clone());
        } else {
            return Err(CliError::Input(format!(
                "{}: no such file or directory",
                raw
            )));
        }
    }
    Ok(expanded)
}

struct LineReader {
    reader: Box<dyn BufRead>,
    buf: Vec<u8>,
    first: bool,
}

impl LineReader {
    fn open(path: &str) -> Result<Self, CliError> {
        let file = File::open(path)
            .map_err(|e| CliError::Input(format!("{}: cannot open ({})", path, io_strerror(&e))))?;
        let reader: Box<dyn BufRead> = if path.to_lowercase().ends_with(".gz") {
            Box::new(BufReader::with_capacity(64 * 1024, GzDecoder::new(file)))
        } else {
            Box::new(BufReader::with_capacity(64 * 1024, file))
        };
        Ok(LineReader {
            reader,
            buf: Vec::with_capacity(4096),
            first: true,
        })
    }

    /// Next line (newline stripped, BOM stripped at file start, UTF-8 validated).
    fn next_line(&mut self, path: &str) -> Result<Option<&str>, CliError> {
        self.buf.clear();
        let n = self
            .reader
            .read_until(b'\n', &mut self.buf)
            .map_err(|e| CliError::Input(format!("{}: read error ({})", path, io_strerror(&e))))?;
        if n == 0 {
            return Ok(None);
        }
        while matches!(self.buf.last(), Some(b'\n') | Some(b'\r')) {
            self.buf.pop();
        }
        let mut slice: &[u8] = &self.buf;
        if self.first {
            self.first = false;
            if slice.starts_with(&[0xEF, 0xBB, 0xBF]) {
                slice = &slice[3..];
            }
        }
        match std::str::from_utf8(slice) {
            Ok(s) => Ok(Some(s)),
            Err(e) => Err(CliError::Input(format!(
                "{}: not valid UTF-8 ({})",
                path,
                e.to_string()
                    .split(" at index")
                    .next()
                    .unwrap_or("invalid sequence")
            ))),
        }
    }
}

// --------------------------------------------------------------------------- option parsing

#[derive(Debug, Clone)]
pub struct FilterArgs {
    files: Vec<String>,
    tools: Vec<String>,
    min_ms: Option<f64>,
    max_ms: Option<f64>,
    errors: bool,
    where_clauses: Vec<String>,
    grep: Option<String>,
    ignore_case: bool,
    limit: Option<i64>,
    format: String,
    output: Option<String>,
    skip_bad: bool,
    strict: bool,
}

impl Default for FilterArgs {
    fn default() -> Self {
        FilterArgs {
            files: Vec::new(),
            tools: Vec::new(),
            min_ms: None,
            max_ms: None,
            errors: false,
            where_clauses: Vec::new(),
            grep: None,
            ignore_case: false,
            limit: None,
            format: "text".to_string(),
            output: None,
            skip_bad: false,
            strict: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SummaryArgs {
    files: Vec<String>,
    top: i64,
    format: String,
    output: Option<String>,
    skip_bad: bool,
    strict: bool,
}

impl Default for SummaryArgs {
    fn default() -> Self {
        SummaryArgs {
            files: Vec::new(),
            top: 5,
            format: "text".to_string(),
            output: None,
            skip_bad: false,
            strict: false,
        }
    }
}

struct OptToken {
    name: String,
    inline: Option<String>,
}

fn split_long(token: &str) -> OptToken {
    let rest = &token[2..];
    match rest.split_once('=') {
        Some((n, v)) => OptToken {
            name: n.to_string(),
            inline: Some(v.to_string()),
        },
        None => OptToken {
            name: rest.to_string(),
            inline: None,
        },
    }
}

fn take_value(
    args: &[String],
    index: &mut usize,
    inline: Option<String>,
    flag: &str,
) -> Result<String, CliError> {
    if let Some(v) = inline {
        return Ok(v);
    }
    *index += 1;
    if *index >= args.len() {
        return Err(CliError::Usage(format!(
            "argument {}: expected one argument",
            flag
        )));
    }
    Ok(args[*index].clone())
}

fn parse_int(value: &str, flag: &str) -> Result<i64, CliError> {
    value
        .trim()
        .parse::<i64>()
        .map_err(|_| CliError::Usage(format!("argument {}: invalid int value: '{}'", flag, value)))
}

fn parse_float(value: &str, flag: &str) -> Result<f64, CliError> {
    value.trim().parse::<f64>().map_err(|_| {
        CliError::Usage(format!(
            "argument {}: invalid float value: '{}'",
            flag, value
        ))
    })
}

fn parse_filter_args(args: &[String]) -> Result<Option<FilterArgs>, CliError> {
    let mut parsed = FilterArgs::default();
    let mut i = 0usize;
    let mut positional_only = false;
    while i < args.len() {
        let token = &args[i];
        if positional_only {
            parsed.files.push(token.clone());
            i += 1;
            continue;
        }
        if token == "--" {
            positional_only = true;
            i += 1;
            continue;
        }
        if token == "-h" || token == "--help" {
            return Ok(None);
        }
        if token == "-i" {
            parsed.ignore_case = true;
            i += 1;
            continue;
        }
        if let Some(rest) = token.strip_prefix("--") {
            let opt = split_long(&format!("--{}", rest));
            match opt.name.as_str() {
                "tool" => {
                    let v = take_value(args, &mut i, opt.inline, "--tool")?;
                    parsed.tools.push(v);
                }
                "min-ms" => {
                    let v = take_value(args, &mut i, opt.inline, "--min-ms")?;
                    parsed.min_ms = Some(parse_float(&v, "--min-ms")?);
                }
                "max-ms" => {
                    let v = take_value(args, &mut i, opt.inline, "--max-ms")?;
                    parsed.max_ms = Some(parse_float(&v, "--max-ms")?);
                }
                "errors" => {
                    if opt.inline.is_some() {
                        return Err(CliError::Usage(
                            "argument --errors: ignored explicit argument".to_string(),
                        ));
                    }
                    parsed.errors = true;
                }
                "where" => {
                    let v = take_value(args, &mut i, opt.inline, "--where")?;
                    parsed.where_clauses.push(v);
                }
                "grep" => {
                    let v = take_value(args, &mut i, opt.inline, "--grep")?;
                    parsed.grep = Some(v);
                }
                "ignore-case" => {
                    parsed.ignore_case = true;
                }
                "limit" => {
                    let v = take_value(args, &mut i, opt.inline, "--limit")?;
                    parsed.limit = Some(parse_int(&v, "--limit")?);
                }
                "format" => {
                    let v = take_value(args, &mut i, opt.inline, "--format")?;
                    if !["text", "jsonl", "markdown", "json"].contains(&v.as_str()) {
                        return Err(CliError::Usage(format!(
                            "argument --format: invalid choice: '{}' (choose from 'text', 'jsonl', 'markdown', 'json')",
                            v
                        )));
                    }
                    parsed.format = v;
                }
                "output" => {
                    let v = take_value(args, &mut i, opt.inline, "--output")?;
                    parsed.output = Some(v);
                }
                "skip-bad" => {
                    parsed.skip_bad = true;
                }
                "strict" => {
                    parsed.strict = true;
                }
                _ => {
                    return Err(CliError::Usage(format!(
                        "unrecognized arguments: {}",
                        token
                    )));
                }
            }
            i += 1;
            continue;
        }
        if token.starts_with('-') && token != "-" && !looks_like_negative_number(token) {
            return Err(CliError::Usage(format!(
                "unrecognized arguments: {}",
                token
            )));
        }
        parsed.files.push(token.clone());
        i += 1;
    }
    if parsed.files.is_empty() {
        return Err(CliError::Usage(
            "the following arguments are required: FILE".to_string(),
        ));
    }
    Ok(Some(parsed))
}

fn looks_like_negative_number(token: &str) -> bool {
    let Some(rest) = token.strip_prefix('-') else {
        return false;
    };
    !rest.is_empty()
        && rest
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == 'e' || c == 'E' || c == '+' || c == '-')
        && rest.chars().any(|c| c.is_ascii_digit())
}

fn parse_summary_args(args: &[String]) -> Result<Option<SummaryArgs>, CliError> {
    let mut parsed = SummaryArgs::default();
    let mut i = 0usize;
    let mut positional_only = false;
    while i < args.len() {
        let token = &args[i];
        if positional_only {
            parsed.files.push(token.clone());
            i += 1;
            continue;
        }
        if token == "--" {
            positional_only = true;
            i += 1;
            continue;
        }
        if token == "-h" || token == "--help" {
            return Ok(None);
        }
        if let Some(rest) = token.strip_prefix("--") {
            let opt = split_long(&format!("--{}", rest));
            match opt.name.as_str() {
                "top" => {
                    let v = take_value(args, &mut i, opt.inline, "--top")?;
                    parsed.top = parse_int(&v, "--top")?;
                }
                "format" => {
                    let v = take_value(args, &mut i, opt.inline, "--format")?;
                    if !["text", "json", "markdown"].contains(&v.as_str()) {
                        return Err(CliError::Usage(format!(
                            "argument --format: invalid choice: '{}' (choose from 'text', 'json', 'markdown')",
                            v
                        )));
                    }
                    parsed.format = v;
                }
                "output" => {
                    let v = take_value(args, &mut i, opt.inline, "--output")?;
                    parsed.output = Some(v);
                }
                "skip-bad" => {
                    parsed.skip_bad = true;
                }
                "strict" => {
                    parsed.strict = true;
                }
                _ => {
                    return Err(CliError::Usage(format!(
                        "unrecognized arguments: {}",
                        token
                    )));
                }
            }
            i += 1;
            continue;
        }
        if token.starts_with('-') && token != "-" && !looks_like_negative_number(token) {
            return Err(CliError::Usage(format!(
                "unrecognized arguments: {}",
                token
            )));
        }
        parsed.files.push(token.clone());
        i += 1;
    }
    if parsed.files.is_empty() {
        return Err(CliError::Usage(
            "the following arguments are required: FILE".to_string(),
        ));
    }
    Ok(Some(parsed))
}

fn validate_common(skip_bad: bool, strict: bool) -> Result<(), CliError> {
    if skip_bad && strict {
        return Err(CliError::Usage(
            "--skip-bad and --strict cannot be combined".to_string(),
        ));
    }
    Ok(())
}

pub fn build_filter_spec(args: &FilterArgs) -> Result<FilterSpec, CliError> {
    if let Some(min_ms) = args.min_ms {
        if min_ms < 0.0 {
            return Err(CliError::Usage("--min-ms must be >= 0".to_string()));
        }
    }
    if let Some(max_ms) = args.max_ms {
        if max_ms < 0.0 {
            return Err(CliError::Usage("--max-ms must be >= 0".to_string()));
        }
    }
    if let (Some(min_ms), Some(max_ms)) = (args.min_ms, args.max_ms) {
        if min_ms > max_ms {
            return Err(CliError::Usage(
                "--min-ms cannot be greater than --max-ms".to_string(),
            ));
        }
    }
    if let Some(limit) = args.limit {
        if limit < 1 {
            return Err(CliError::Usage("--limit must be >= 1".to_string()));
        }
    }
    let mut grep = None;
    if let Some(source) = &args.grep {
        if source.is_empty() {
            return Err(CliError::Usage("--grep must not be empty".to_string()));
        }
        match RegexBuilder::new(source)
            .case_insensitive(args.ignore_case)
            .build()
        {
            Ok(re) => grep = Some((re, source.clone())),
            Err(exc) => {
                return Err(CliError::Usage(format!("invalid --grep regex: {}", exc)));
            }
        }
    }
    let mut wheres = Vec::new();
    for clause in &args.where_clauses {
        let parsed = parse_where(clause, args.ignore_case).map_err(|e| CliError::Usage(e.0))?;
        wheres.push(parsed);
    }
    Ok(FilterSpec {
        tools: args.tools.clone(),
        min_ms: args.min_ms,
        max_ms: args.max_ms,
        errors_only: args.errors,
        wheres,
        grep,
        limit: args.limit,
        ignore_case: args.ignore_case,
    })
}

// --------------------------------------------------------------------------- scanner

pub struct ScanStats {
    pub files: usize,
    pub scanned: u64,
    pub bad: u64,
    pub had_bad: bool,
}

struct Scanner<'a> {
    skip_bad: bool,
    strict: bool,
    err: &'a mut dyn Write,
    bad: u64,
    had_bad: bool,
    reported: u64,
    suppressed: u64,
}

impl<'a> Scanner<'a> {
    fn new(skip_bad: bool, strict: bool, err: &'a mut dyn Write) -> Self {
        Scanner {
            skip_bad,
            strict,
            err,
            bad: 0,
            had_bad: false,
            reported: 0,
            suppressed: 0,
        }
    }

    fn bad_line(&mut self, path: &str, lineno: u64, message: &str) -> Result<(), CliError> {
        self.bad += 1;
        if self.strict {
            return Err(CliError::Input(format!("{}:{}: {}", path, lineno, message)));
        }
        if self.skip_bad {
            return Ok(());
        }
        self.had_bad = true;
        if self.reported < MAX_BAD_MESSAGES {
            let _ = writeln!(
                self.err,
                "{}: {}:{}: {} — line skipped",
                PROG, path, lineno, message
            );
            self.reported += 1;
        } else {
            self.suppressed += 1;
        }
        Ok(())
    }

    fn finish(&mut self) {
        if self.suppressed > 0 {
            let _ = writeln!(
                self.err,
                "{}: … {} more malformed line(s) not shown (total {})",
                PROG, self.suppressed, self.bad
            );
            self.suppressed = 0;
        }
    }
}

/// Stream valid JSON objects out of the given files, calling `on_record` for each.
/// `on_record` returns `false` to stop scanning (used for `--limit`).
fn scan_files<F>(
    paths: &[String],
    skip_bad: bool,
    strict: bool,
    err: &mut dyn Write,
    mut on_record: F,
) -> Result<ScanStats, CliError>
where
    F: FnMut(&str, u64, JsonValue, &str) -> bool,
{
    let mut scanner = Scanner::new(skip_bad, strict, err);
    let mut scanned: u64 = 0;
    'files: for path in paths {
        let mut reader = LineReader::open(path)?;
        let mut lineno: u64 = 0;
        while let Some(line) = reader.next_line(path)? {
            lineno += 1;
            let raw = line.trim();
            if raw.is_empty() {
                continue;
            }
            match json::parse(raw) {
                Ok(value) => {
                    if !matches!(value, JsonValue::Object(_)) {
                        let message =
                            format!("expected a JSON object, got {}", value.python_type_name());
                        scanner.bad_line(path, lineno, &message)?;
                        continue;
                    }
                    scanned += 1;
                    if !on_record(path, lineno, value, raw) {
                        break 'files;
                    }
                }
                Err(e) => {
                    let message = format!("invalid JSON: {}", e);
                    scanner.bad_line(path, lineno, &message)?;
                }
            }
        }
    }
    scanner.finish();
    Ok(ScanStats {
        files: paths.len(),
        scanned,
        bad: scanner.bad,
        had_bad: scanner.had_bad,
    })
}

// --------------------------------------------------------------------------- commands

fn emit(
    text: &str,
    output: Option<&str>,
    label: &str,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), CliError> {
    if let Some(path) = output {
        let result = File::create(path).and_then(|mut fh| fh.write_all(text.as_bytes()));
        if let Err(exc) = result {
            return Err(CliError::Usage(format!(
                "cannot write output file {}: {}",
                py_repr_str(path),
                io_strerror(&exc)
            )));
        }
        let _ = writeln!(err, "{}: wrote {} to {}", PROG, label, path);
    } else {
        let _ = out.write_all(text.as_bytes());
    }
    Ok(())
}

fn run_filter(args: FilterArgs, out: &mut dyn Write, err: &mut dyn Write) -> Result<i32, CliError> {
    validate_common(args.skip_bad, args.strict)?;
    let spec = build_filter_spec(&args)?;
    let paths = expand_paths(&args.files)?;
    let mut matches: Vec<Match> = Vec::new();
    let stats = scan_files(
        &paths,
        args.skip_bad,
        args.strict,
        err,
        |path, lineno, record, raw| {
            if spec.matches(&record, raw) {
                matches.push(Match {
                    file: path.to_string(),
                    line: lineno,
                    record,
                    raw: raw.to_string(),
                });
                if let Some(limit) = spec.limit {
                    if matches.len() as i64 >= limit {
                        return false;
                    }
                }
            }
            true
        },
    )?;

    let text = match args.format.as_str() {
        "text" => render_filter_text(&matches, stats.scanned, stats.bad, stats.files),
        "markdown" => {
            render_filter_markdown(&matches, stats.scanned, stats.bad, stats.files, &spec)
        }
        "json" => render_filter_json(&matches, stats.scanned, stats.bad, stats.files, &spec),
        _ => render_filter_jsonl(&matches),
    };
    let label = format!("filter report ({} match(es))", matches.len());
    emit(&text, args.output.as_deref(), &label, out, err)?;
    Ok(if stats.had_bad { 1 } else { 0 })
}

fn run_summary(
    args: SummaryArgs,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32, CliError> {
    validate_common(args.skip_bad, args.strict)?;
    if args.top < 1 {
        return Err(CliError::Usage("--top must be >= 1".to_string()));
    }
    let paths = expand_paths(&args.files)?;
    let mut summary = Summary::new(paths.clone(), args.top as usize);
    let stats = scan_files(
        &paths,
        args.skip_bad,
        args.strict,
        err,
        |path, lineno, record, _raw| {
            summary.add(&record, path, lineno);
            true
        },
    )?;
    summary.bad_lines = stats.bad;

    let text = match args.format.as_str() {
        "text" => render_summary_text(&summary),
        "markdown" => render_summary_markdown(&summary),
        _ => render_summary_json(&summary),
    };
    let label = format!("summary report ({} records)", summary.records);
    emit(&text, args.output.as_deref(), &label, out, err)?;
    Ok(if stats.had_bad { 1 } else { 0 })
}

fn dispatch(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> Result<i32, CliError> {
    if args.is_empty() {
        return Err(CliError::Usage(
            "the following arguments are required: COMMAND".to_string(),
        ));
    }
    let first = args[0].as_str();
    if first == "-h" || first == "--help" {
        let _ = out.write_all(TOP_HELP.as_bytes());
        return Ok(0);
    }
    if first == "--version" {
        let _ = writeln!(out, "{} {}", PROG, VERSION);
        return Ok(0);
    }
    match first {
        "version" => {
            if args.len() > 1 {
                if args[1] == "-h" || args[1] == "--help" {
                    let _ = out.write_all(TOP_HELP.as_bytes());
                    return Ok(0);
                }
                return Err(CliError::Usage(format!(
                    "unrecognized arguments: {}",
                    args[1..].join(" ")
                )));
            }
            let _ = writeln!(out, "{} {}", PROG, VERSION);
            Ok(0)
        }
        "filter" => match parse_filter_args(&args[1..])? {
            None => {
                let _ = out.write_all(FILTER_HELP.as_bytes());
                Ok(0)
            }
            Some(parsed) => run_filter(parsed, out, err),
        },
        "summary" => match parse_summary_args(&args[1..])? {
            None => {
                let _ = out.write_all(SUMMARY_HELP.as_bytes());
                Ok(0)
            }
            Some(parsed) => run_summary(parsed, out, err),
        },
        other => Err(CliError::Usage(format!("unknown command {:?}", other))),
    }
}

/// Run the CLI with an explicit argument vector (excluding argv[0]).
pub fn run_with(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    match dispatch(args, out, err) {
        Ok(code) => code,
        Err(CliError::Usage(message)) => {
            let _ = writeln!(err, "{}: error: {}", PROG, message);
            let _ = writeln!(err, "Try '{} --help'.", PROG);
            2
        }
        Err(CliError::Input(message)) => {
            let _ = writeln!(err, "{}: error: {}", PROG, message);
            1
        }
    }
}

/// Run the CLI with the process arguments.
pub fn run(args: &[String]) -> i32 {
    let stdout = io::stdout();
    let stderr = io::stderr();
    let mut out = stdout.lock();
    let mut err = stderr.lock();
    run_with(args, &mut out, &mut err)
}
