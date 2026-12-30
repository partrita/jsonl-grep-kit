# jsonl-grep-kit

[![CI](https://github.com/partrita/jsonl-grep-kit/actions/workflows/ci.yml/badge.svg)](https://github.com/partrita/jsonl-grep-kit/actions/workflows/ci.yml)
[![GitHub release](https://img.shields.io/github/v/release/partrita/jsonl-grep-kit?color=blue)](https://github.com/partrita/jsonl-grep-kit/releases)
[![Rust 1.80+](https://img.shields.io/badge/rust-1.80%2B-orange.svg?logo=rust&logoColor=white)](Cargo.toml)
[![pure Rust](https://img.shields.io/badge/pure%20Rust-2%20crates-brightgreen.svg)](Cargo.toml)
[![License: MIT](https://img.shields.io/badge/license-MIT-yellow.svg)](LICENSE)

**Point it at a multi-gigabyte AI-agent trace. Get the failed tool call, the 30-second step and the 400k-token prompt — in one streaming pass, without loading the file into memory.**

`jsonl-grep-kit` **v0.2.0 — a pure Rust rewrite (single static binary)** — is a CLI for JSONL / NDJSON agent traces (LangChain, the OpenAI Agents SDK, Claude Code, or your own loop). It does two things:

- **`filter`** — print the records where the tool is `browser`, the latency is over 5 s, the record is an error, a nested field matches `usage.total_tokens>=3000`, or the raw line matches a regex. Output as `text`, `jsonl`, `markdown` (GitHub Step Summary) or `json`.
- **`summary`** — one-pass aggregate over any number of files: record count, time range, latency mean / p50 / p95 / max, per-tool calls / errors / latency / tokens, status histogram, the N slowest steps and the N most frequent error messages.

- **Zero runtime dependencies** — pure Rust binary (only `regex` + `flate2`/`zlib-rs`, compiled in); no Python, no libc needed
- **Streaming** — records are parsed one line at a time; `summary` keeps only counters, bounded histograms and a top-N heap
- **Forgiving about field names** — `latency_ms` / `duration_ms` / `elapsed_ms`, `tool_name` / `tool` / `tool.name` / `function.name`, `level` / `status` / `error`, … (full alias table below)
- **Offline** — no network, no API keys, nothing leaves your machine
- **CI-ready exit codes** — `0` ok · `1` input/parse error (incl. malformed lines) · `2` invalid option
- **Deterministic output** — no run timestamps in reports, so `git diff --exit-code` makes a clean CI dogfood test

## Install

**Prebuilt static binary (Linux x86_64, musl — no libc, no Python):** download the
`jsonl-grep-kit-x86_64-unknown-linux-musl` asset from the
[v0.2.0 release](https://github.com/partrita/jsonl-grep-kit/releases/tag/v0.2.0), `chmod +x` it and run it:

```bash
curl -LO https://github.com/partrita/jsonl-grep-kit/releases/download/v0.2.0/jsonl-grep-kit-x86_64-unknown-linux-musl
chmod +x jsonl-grep-kit-x86_64-unknown-linux-musl
mv jsonl-grep-kit-x86_64-unknown-linux-musl ~/.local/bin/jsonl-grep-kit
jsonl-grep-kit summary trace.jsonl
```

**Build from source** (Rust 1.80+):

```bash
cargo build --release                 # native binary at target/release/jsonl-grep-kit
cargo install --path .                # or install into ~/.cargo/bin
cargo build --release --target x86_64-unknown-linux-musl   # static binary (rustup target add x86_64-unknown-linux-musl)
```

The v0.1.0 Python implementation is still available in git history: `git checkout v0.1.0` (or
`pip install git+https://github.com/partrita/jsonl-grep-kit@v0.1.0`).

## Quick start

The repository ships a realistic 244-record agent trace in [`examples/agent_trace.jsonl`](examples/agent_trace.jsonl)
(8 runs over 19 hours, 6 tools, 14 errors, 3 slow steps over 15 s, mixed field aliases, token usage on every LLM call):

```bash
# 1. one-pass summary of the whole trace
jsonl-grep-kit summary examples/agent_trace.jsonl

# 2. every failing step
jsonl-grep-kit filter examples/agent_trace.jsonl --errors

# 3. slow browser steps, first 3 only
jsonl-grep-kit filter examples/agent_trace.jsonl --tool browser --min-ms 5000 --limit 3

# 4. a nested field condition, emitted as raw JSON lines for jq
jsonl-grep-kit filter examples/agent_trace.jsonl --where 'error.type~Timeout' --format jsonl

# 5. markdown for $GITHUB_STEP_SUMMARY
jsonl-grep-kit summary examples/agent_trace.jsonl --format markdown --output summary.md
jsonl-grep-kit filter examples/agent_trace.jsonl --errors --format markdown --output errors.md

# 6. a directory (recursively *.jsonl / *.ndjson / *.jsonl.gz, hidden/cache dirs skipped)
jsonl-grep-kit summary ./logs --top 10 --format json --output summary.json
```

## `filter`

```
jsonl-grep-kit filter FILE [FILE ...] [--tool NAME] [--min-ms N] [--max-ms N] [--errors]
                           [--where KEY=VAL]... [--grep REGEX] [--ignore-case] [--limit N]
                           [--format text|jsonl|markdown|json] [--output FILE]
                           [--skip-bad | --strict]
```

| Option | Meaning |
|---|---|
| `FILE ...` | JSONL/NDJSON files (`.gz` is read transparently) or directories |
| `--tool NAME` | keep records whose tool name equals `NAME`; repeat to OR several tools |
| `--min-ms N` / `--max-ms N` | keep records whose latency is `>= N` / `<= N` milliseconds |
| `--errors` | keep records that look like errors (see *Error detection*) |
| `--where KEY=VAL` | nested dot-path condition; repeat to AND. Ops: `=` `!=` `>` `>=` `<` `<=` `~` (regex) |
| `--grep REGEX` | regex search on the raw JSON line (cheap, no parsing of the match) |
| `-i`, `--ignore-case` | case-insensitive `--grep`, `--tool` and string `--where` |
| `--limit N` | stop scanning after N matches (the footer reports `matched of scanned`) |
| `--format` | `text` (default), `jsonl` (raw matched lines), `markdown`, `json` |
| `--output FILE` | write the report to `FILE`; a note goes to stderr |
| `--skip-bad` | silently skip malformed lines and exit `0` |
| `--strict` | stop at the first malformed line and exit `1` |

All options are **AND**-ed together; repeated `--tool` values are OR-ed.

### Real output: `--errors`

```console
$ jsonl-grep-kit filter examples/agent_trace.jsonl --errors
 #  TIMESTAMP                 TOOL            MS  STATUS  DETAIL
 1  2026-12-28T10:05:34.058Z  planner      1,430  error   RateLimitError: 429 Too Many Requests; retry after 18s
 2  2026-12-28T10:08:29.310Z  planner      1,180  error   RateLimitError: 429 Too Many Requests; retry after 18s
 3  2026-12-28T11:28:19.509Z  python         128  failed  SyntaxError: invalid syntax (line 4)
 4  2026-12-28T12:36:28.704Z  browser     30,077  error   TimeoutError: navigation timeout after 30000ms
 5  2026-12-28T14:04:06.241Z  browser     10,000  error   TimeoutError: navigation timeout after 10000ms (low budget)
 6  2026-12-28T15:02:31.265Z  search         655  error   ToolError: search backend returned 502
 7  2026-12-28T15:56:04.204Z  browser     30,012  error   TimeoutError: navigation timeout after 30000ms
 8  2026-12-28T16:49:37.143Z  database    10,004  error   connection reset by peer
 9  2026-12-28T17:07:08.650Z  planner        990  error   RateLimitError: 429 Too Many Requests; retry after 31s
10  2026-12-28T17:23:41.740Z  filesystem       7  error   PermissionError: path outside allowed roots: /root/.ssh/id_rsa
11  2026-12-28T17:38:17.996Z  database       312  error   connection reset by peer
12  2026-12-28T17:48:02.167Z  database       480  error   ValidationError: column 'score' does not exist
13  2026-12-28T18:02:38.423Z  browser      2,205  error   ValidationError: url must start with http:// or https://
14  2026-12-28T18:17:14.679Z  planner      2,760  error   ContextLengthError: prompt is 412k tokens; limit is 200k

14 of 244 records matched · 1 file(s) · 0 bad line(s)
```

### Real output: `--tool browser --min-ms 5000 --limit 3`

```console
$ jsonl-grep-kit filter examples/agent_trace.jsonl --tool browser --min-ms 5000 --limit 3
#  TIMESTAMP                 TOOL         MS  STATUS  DETAIL
1  2026-12-28T09:12:10.840Z  browser   8,160  ok      fetched https://peps.python.org/pep-0621/ (10916 bytes)
2  2026-12-28T09:12:27.096Z  browser   6,609  ok      fetched https://peps.python.org/pep-0621/ (52365 bytes)
3  2026-12-28T11:08:51.168Z  browser  18,400  ok      rendered 14 pages for docs crawl (JS hydration)

3 of 37 records matched · 1 file(s) · 0 bad line(s)
```

`--limit` stops the scan as soon as 3 matches are found, so the footer reads *3 matched of 37 scanned*.
Without `--limit` the browser-only query matches 16 steps; `--min-ms 5000` across all tools matches 18 (see [`examples/slow.txt`](examples/slow.txt)).

### Real output: `--where` with nested dot-paths

```console
$ jsonl-grep-kit filter examples/agent_trace.jsonl --where 'usage.total_tokens>=3000'
#  TIMESTAMP                 TOOL        MS  STATUS  DETAIL
1  2026-12-28T18:17:14.679Z  planner  2,760  error   ContextLengthError: prompt is 412k tokens; limit is 200k

1 of 244 records matched · 1 file(s) · 0 bad line(s)
```

```console
$ jsonl-grep-kit filter examples/agent_trace.jsonl --where 'error.type~Timeout' --format jsonl
{"ts": "2026-12-28T12:36:28.704Z", "run_id": "run_03_docs", "step": 42, "tool": "browser", "elapsed_ms": 30077, "status": "error", "url": "https://httpwg.org/specs/rfc9110.html#field.retry-after", "error": {"type": "TimeoutError", "message": "navigation timeout after 30000ms"}}
{"ts": "2026-12-28T14:04:06.241Z", "run_id": "run_04_eval", "step": 9, "tool": "browser", "elapsed_ms": 10000, "status": "error", "url": "https://peps.python.org/pep-0621/", "error": {"type": "TimeoutError", "message": "navigation timeout after 10000ms (low budget)"}}
{"ts": "2026-12-28T15:56:04.204Z", "run_id": "run_05_eval", "step": 18, "tool": "browser", "elapsed_ms": 30012, "status": "error", "url": "https://duckdb.org/docs/data/json/overview", "error": {"type": "TimeoutError", "message": "navigation timeout after 30000ms"}}
```

### `--where` rules

- The key is a **literal dotted path** into the record: `usage.total_tokens`, `error.message`, `tool.name`, `items.0.id`.
  (Alias resolution applies to `--tool`, `--min-ms`, `--errors` and `summary`, not to `--where` keys.)
- Values: `true` / `false` / `null` become booleans/null, `42` / `2.5` become numbers, `"42"` stays a string, anything else is a string.
- `=` and `!=` compare numbers numerically (so `3000` matches `"3,000"` and `3000.0`), booleans strictly, strings exactly (or case-insensitively with `-i`).
  If the field holds a list, `=` matches when any element matches.
- `>` `>=` `<` `<=` compare as numbers (or as strings when both sides are non-numeric strings).
- `~` is a regular-expression `search` against the field (non-strings are JSON-encoded first). It uses Rust's `regex` crate (RE2-style): the common syntax is supported, but look-around and back-references are not.
- A clause on a **missing** key never matches — not even `!=`.

### Formats

| `--format` | Output |
|---|---|
| `text` | aligned table + `N of M records matched` footer (default) |
| `jsonl` | the matched lines **exactly as they appear in the input**, one per line — pipe to `jq` |
| `markdown` | heading, `Filters: ...` line and a table — paste into `$GITHUB_STEP_SUMMARY` |
| `json` | `{tool, version, filters, files, scanned, matched, bad_lines, records:[{file,line,record}]}` |

Markdown example:

```markdown
## jsonl-grep-kit filter

**4** of **244** records matched from 1 file(s) · 0 bad line(s)

Filters: `--tool planner --errors`

| # | timestamp | tool | ms | status | detail |
|--:|---|---|--:|---|---|
| 1 | 2026-12-28T10:05:34.058Z | planner | 1,430 | error | RateLimitError: 429 Too Many Requests; retry after 18s |
| 2 | 2026-12-28T10:08:29.310Z | planner | 1,180 | error | RateLimitError: 429 Too Many Requests; retry after 18s |
| 3 | 2026-12-28T17:07:08.650Z | planner | 990 | error | RateLimitError: 429 Too Many Requests; retry after 31s |
| 4 | 2026-12-28T18:17:14.679Z | planner | 2,760 | error | ContextLengthError: prompt is 412k tokens; limit is 200k |
```

JSON output (first fields shown):

```json
{
  "tool": "jsonl-grep-kit",
  "version": "0.2.0",
  "filters": {
    "tools": ["browser"],
    "min_ms": 5000.0,
    "max_ms": null,
    "errors": false,
    "where": [],
    "grep": null,
    "ignore_case": false,
    "limit": 1
  },
  "files": 1,
  "scanned": 6,
  "matched": 1,
  "bad_lines": 0,
  "records": [
    {
      "file": "examples/agent_trace.jsonl",
      "line": 6,
      "record": {"ts": "2026-12-28T09:12:10.840Z", "...": "..."}
    }
  ]
}
```

## `summary`

```
jsonl-grep-kit summary FILE [FILE ...] [--top N] [--format text|json|markdown]
                          [--output FILE] [--skip-bad | --strict]
```

A single streaming pass computes:

- record count, bad-line count, first/last timestamp
- latency: exact count, mean, min, max and approximate p50 / p95
- per tool: calls, errors, error rate, latency mean / p50 / p95 / max, tokens
- status histogram (`status` → `level` → ok/error fallback)
- the **N slowest steps** (`--top N`, default 5) — kept in a bounded heap, ties keep the earlier line
- the **N most frequent error messages**
- token totals: total / prompt / completion and mean per record that carries usage

### Real output (`examples/summary.txt`)

```console
$ jsonl-grep-kit summary examples/agent_trace.jsonl
jsonl-grep-kit summary · 1 file(s) · 244 records

  Inputs       examples/agent_trace.jsonl
  Records      244 valid · 0 bad line(s) skipped
  Time range   2026-12-28T09:12:01.120Z → 2026-12-29T04:40:21.605Z
  Latency      mean 1,604 ms · p50 773 ms · p95 6,741 ms · max 30,077 ms (244/244 measured)
  Errors       14 (5.7%) · 11 distinct message(s)
  Tokens       91,600 total · 77,013 prompt · 14,587 completion · 1,502 / record

  TOOLS (top 5 of 6 by calls)
  TOOL      CALLS  ERRORS   ERR%   MEAN    P50     P95     MAX  TOKENS
  planner      77       4   5.2%  1,065  1,093   2,186   2,760  91,600
  search       46       1   2.2%  1,176  1,004   1,685   9,120       0
  database     35       3   8.6%    608    319     621  10,004       0
  browser      30       4  13.3%  7,129  5,198  29,405  30,077       0
  python       30       1   3.3%    639    562   1,300   1,296       0
  … +1 more tool(s) (use --top to show more)

  STATUS
    ok           164
    info         60
    error        13
    warn         6
    failed       1

  SLOWEST STEPS (top 5)
  #      MS  TOOL      TIMESTAMP                 STATUS  DETAIL
  1  30,077  browser   2026-12-28T12:36:28.704Z  error   TimeoutError: navigation timeout after 30000ms
  2  30,012  browser   2026-12-28T15:56:04.204Z  error   TimeoutError: navigation timeout after 30000ms
  3  18,400  browser   2026-12-28T11:08:51.168Z  ok      rendered 14 pages for docs crawl (JS hydration)
  4  10,004  database  2026-12-28T16:49:37.143Z  error   connection reset by peer
  5  10,000  browser   2026-12-28T14:04:06.241Z  error   TimeoutError: navigation timeout after 10000ms (low budget)

  TOP ERROR MESSAGES (top 5 of 11)
        2  RateLimitError: 429 Too Many Requests; retry after 18s
        2  TimeoutError: navigation timeout after 30000ms
        2  connection reset by peer
        1  ContextLengthError: prompt is 412k tokens; limit is 200k
        1  PermissionError: path outside allowed roots: /root/.ssh/id_rsa
```

### Markdown output (`examples/summary.md`)

```markdown
## jsonl-grep-kit summary

**244 records** from 1 file(s) · 0 bad line(s) · **14 errors (5.7%)**

| Metric | Value |
|---|---|
| Time range | `2026-12-28T09:12:01.120Z` → `2026-12-29T04:40:21.605Z` |
| Latency (ms) | mean 1,604 · p50 773 · p95 6,741 · max 30,077 (244 measured) |
| Errors | 14 (5.7%) · 11 distinct messages |
| Tokens | 91,600 total · 77,013 prompt · 14,587 completion · 1,502 / record |

### Tools (top 5 of 6 by calls)

| Tool | Calls | Errors | Err% | Mean ms | p50 ms | p95 ms | Max ms | Tokens |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| planner | 77 | 4 | 5.2% | 1,065 | 1,093 | 2,186 | 2,760 | 91,600 |
| search | 46 | 1 | 2.2% | 1,176 | 1,004 | 1,685 | 9,120 | 0 |
| database | 35 | 3 | 8.6% | 608 | 319 | 621 | 10,004 | 0 |
| browser | 30 | 4 | 13.3% | 7,129 | 5,198 | 29,405 | 30,077 | 0 |
| python | 30 | 1 | 3.3% | 639 | 562 | 1,300 | 1,296 | 0 |
```

### JSON output (`examples/summary.json`)

```json
{
  "tool": "jsonl-grep-kit",
  "version": "0.2.0",
  "inputs": ["examples/agent_trace.jsonl"],
  "records": 244,
  "bad_lines": 0,
  "time_range": {"first": "2026-12-28T09:12:01.120Z", "last": "2026-12-29T04:40:21.605Z"},
  "latency_ms": {"count": 244, "mean": 1603.7, "p50": 773, "p95": 6741, "min": 2.0, "max": 30077.0},
  "errors": {"count": 14, "rate": 0.0574, "distinct_messages": 11},
  "statuses": {"ok": 164, "info": 60, "error": 13, "warn": 6, "failed": 1},
  "tools_total": 6,
  "tools": [{"name": "planner", "calls": 77, "errors": 4, "error_rate": 0.0519, "latency_ms": {"...": "..."}, "tokens": {"...": "..."}}],
  "slowest_steps": [{"ms": 30077.0, "file": "examples/agent_trace.jsonl", "line": 64, "timestamp": "2026-12-28T12:36:28.704Z", "tool": "browser", "status": "error", "detail": "TimeoutError: navigation timeout after 30000ms"}],
  "top_errors": [{"message": "RateLimitError: 429 Too Many Requests; retry after 18s", "count": 2}],
  "tokens": {"total": 91600, "prompt": 77013, "completion": 14587, "records": 61, "mean_per_record": 1501.6}
}
```

`--top N` limits the *ranking* rows in every format (tools table, slowest steps, top error messages).
The JSON `tools` array always contains **all** tools so downstream code never misses a tool; `tools_total` gives the count.
`"..."` placeholders above mark elided sub-objects — the committed file is complete.

## Field aliases and error detection

The first path that resolves to a usable value wins. Dotted paths walk nested objects; numeric segments index lists.

| Concept | Aliases (in priority order) |
|---|---|
| timestamp | `timestamp`, `ts`, `time`, `created_at`, `started_at`, `start_time`, `at` |
| tool | `tool.name`, `tool_name`, `tool`, `function.name`, `name`, `tool.id`, `tool_id`, `function.id` |
| latency (ms) | `latency_ms`, `duration_ms`, `elapsed_ms`, `tool.duration_ms`, `tool.latency_ms`, `metrics.latency_ms`, `metrics.duration_ms`, `latency.ms`, `duration.ms`, `timing.ms` |
| level | `level`, `severity`, `log_level`, `lvl` |
| status | `status`, `state`, `outcome` |
| error | `error`, `err`, `exception` |
| message (for the DETAIL column) | `message`, `msg`, `detail`, `output`, `summary`, `tool.args.query`, then `input` / `args` / `tool.args` / `function.arguments` |
| total tokens | `usage.total_tokens`, `total_tokens`, `tokens.total`, `usage.tokens` |
| prompt tokens | `usage.prompt_tokens`, `usage.input_tokens`, `prompt_tokens`, `input_tokens`, `tokens.prompt`, `tokens.input` |
| completion tokens | `usage.completion_tokens`, `usage.output_tokens`, `completion_tokens`, `output_tokens`, `tokens.completion`, `tokens.output` |

Numeric strings (`"420"`, `"1,234"`, `"420ms"`) are accepted as numbers. Booleans are never numbers. `total_tokens` falls back to `prompt + completion`.

**A record is an error** when any of these holds:

- `error` / `err` / `exception` is present and truthy (non-empty string or object, or `true`);
- `level` is `error`, `err`, `fatal`, `critical`, `crit` or `severe` (case-insensitive);
- `status` is `error`, `err`, `failed`, `failure`, `timeout`, `timed_out`, `crashed` or `aborted`;
- `is_error` is `true`, or `ok` / `success` is `false`;
- `status_code` / `http_status` is an integer `>= 400`.

**Error message** for `TOP ERROR MESSAGES`: `type: message` when the `error` object has both (e.g. `TimeoutError: navigation timeout after 30000ms`), else the message, else the type; string errors are used verbatim; records with only `level`/`status` fall back to those.

## Malformed lines

A line is *bad* when it is not valid JSON or is not a JSON object (arrays, scalars). Blank lines are ignored silently.

| Mode | Behaviour | Exit code |
|---|---|---|
| default | each bad line is reported to stderr as `file:line: invalid JSON: ... — line skipped` (first 20 shown, then a capped count); valid records are still processed | `1` |
| `--skip-bad` | bad lines are counted in the footer / `bad_lines` field and otherwise ignored | `0` |
| `--strict` | abort at the first bad line with `error: file:line: ...` on stderr, no report | `1` |

```console
$ jsonl-grep-kit filter examples/bad_lines.jsonl --format text
jsonl-grep-kit: examples/bad_lines.jsonl:3: invalid JSON: Expecting property name enclosed in double quotes (column 114) — line skipped
jsonl-grep-kit: examples/bad_lines.jsonl:4: invalid JSON: Expecting value (column 1) — line skipped
jsonl-grep-kit: examples/bad_lines.jsonl:5: expected a JSON object, got list — line skipped
#  TIMESTAMP             TOOL         MS  STATUS  DETAIL
1  2026-12-29T09:00:00Z  search      420  ok      fine record
2  2026-12-29T09:00:01Z  browser   1,200  ok      fine record too
3  2026-12-29T09:00:05Z  database     88  error   connection reset by peer

3 of 3 records matched · 1 file(s) · 3 bad line(s)
$ echo $?
1
```

With `--skip-bad` the same command prints only the table and exits `0`.

## Exit codes

| Code | Meaning |
|---|---|
| `0` | success (no malformed lines, or `--skip-bad`) |
| `1` | input error: missing/unreadable file, directory without `.jsonl`/`.ndjson` files, non-UTF-8 input, malformed lines (default or `--strict`) |
| `2` | invalid option: unknown flag, bad `--format` value, invalid regex, invalid `--where` clause, `--limit`/`--top` `< 1`, negative `--min-ms`/`--max-ms`, `--min-ms > --max-ms`, `--skip-bad` + `--strict`, unwritable `--output` |

## Benchmarks — Python v0.1.0 vs Rust v0.2.0

Real measured numbers on a deterministic synthetic 150,000-record agent trace (30.05 MB plain, 3.81 MB gzip;
7 tools, 40 runs, 6 % errors, 4 % slow steps 5–30 s, mixed field aliases `tool.name`/`tool_name`/`function.name`/`name`,
`latency_ms`/`duration_ms`/`elapsed_ms`/`metrics.latency_ms`, numeric strings like `"1,234ms"`, token usage on planner calls).
Warm median of 3 runs on Linux x86_64 (single CPU, includes process start-up). Every Rust run was verified to produce
**byte-identical output** to the Python v0.1.0 baseline (after normalising only the version string `0.1.0` → `0.2.0`):

| Workload | Python v0.1.0 | Rust v0.2.0 | Speed-up |
|---|---:|---:|---:|
| `summary big.jsonl` (text) | 1.982 s | 0.240 s | **8.2×** |
| `summary big.jsonl --format json` | 1.905 s | 0.244 s | **7.8×** |
| `summary big.jsonl.gz --format json` (incl. gunzip) | 1.946 s | 0.268 s | **7.3×** |
| `filter big.jsonl --errors` (text, 14.9k output rows) | 0.664 s | 0.240 s | **2.8×** |
| `filter big.jsonl --tool browser --min-ms 5000 --format jsonl` | 0.454 s | 0.165 s | **2.8×** |
| `filter big.jsonl --where 'usage.total_tokens>=3000'` (text) | 0.446 s | 0.192 s | **2.3×** |
| `filter big.jsonl --max-ms 100 --format json` (10.5 MB output) | 0.796 s | 0.276 s | **2.9×** |

The release binary is 2.15 MB (static musl, stripped) and parses JSON with a built-in pure-Rust parser/serializer
(no `serde`), so the crate builds with no C toolchain and has only two pure-Rust dependencies: `regex` and
`flate2` (with the `zlib-rs` gzip backend).

## Streaming and memory

- `filter` reads one line at a time; `--format jsonl` never buffers a record, and `--limit` closes the file as soon as it is reached.
- `summary` is a single pass over each file. The only state kept per trace is: counters, a fixed-size top-N heap of the slowest steps, and a **bounded log-linear histogram** per tool (1 ms buckets below 1 s, 16 buckets per doubling above; a few thousand buckets no matter how many records are streamed).
- Percentiles (`p50`, `p95`) are therefore *approximate* above 1 s (within about ±2 %); `count`, `mean`, `min` and `max` are exact.
- `.jsonl.gz` / `.ndjson.gz` files are read through gzip transparently (magic/extension based, pure-Rust `zlib-rs`).
- **Rust port (v0.2.0)**: CLI flags, output formats (text / jsonl / markdown / json) and exit codes are kept 1:1
  with the Python v0.1.0 CLI (verified by a 133-case parity harness comparing stdout, output files and exit codes).
  `--help` text was rewritten for the Rust binary; regex syntax follows Rust's `regex` crate (no look-around /
  back-references); the JSON parser reports the same `invalid JSON: ... (column N)` messages and column numbers
  as Python's `json` for common syntax errors.

## Examples

| File | What it is |
|---|---|
| `examples/agent_trace.jsonl` | 244-record realistic trace: 8 runs, 6 tools, 14 errors, 3 slow steps > 15 s, mixed alias styles, token usage |
| `examples/gen_agent_trace.py` | deterministic generator for the trace (`python examples/gen_agent_trace.py`) |
| `examples/bad_lines.jsonl` | 6 lines of which 3 are malformed (bad JSON, plain text, JSON array) |
| `examples/summary.txt` / `.md` / `.json` | committed `summary` outputs (text / markdown / json) |
| `examples/errors.txt` | `filter --errors --format text` |
| `examples/slow.txt` | `filter --min-ms 5000 --format text` (18 steps) |
| `examples/run_demo.sh` | regenerates all five reports and checks the bad-line exit codes |

```bash
bash examples/run_demo.sh   # rewrites examples/*.txt|md|json; git diff must stay clean
```

## CI

The workflow lives in [`ci/ci.yml`](ci/ci.yml) (kept out of `.github/workflows/` only because the token that pushed this repository
lacks the *workflows* scope). Copy it to enable CI:

```bash
mkdir -p .github/workflows && cp ci/ci.yml .github/workflows/ci.yml
git add .github/workflows/ci.yml && git commit -m "ci: add workflow" && git push
```

or in the GitHub web UI: **Add file → Create new file →** `.github/workflows/ci.yml` → paste the contents of `ci/ci.yml`.

It runs on Rust stable: `cargo fmt --check`, `cargo clippy --all-targets -D warnings`, `cargo test --locked`, a release build,
the bundled demo (regenerating the trace fixture and all reports and failing on any diff), CLI exit-code smoke tests, and a
static `x86_64-unknown-linux-musl` build job that uploads the binary as an artifact.

A minimal gate inside an existing workflow:

```yaml
- name: Trace summary for the step summary
  run: |
    curl -LO https://github.com/partrita/jsonl-grep-kit/releases/download/v0.2.0/jsonl-grep-kit-x86_64-unknown-linux-musl
    chmod +x jsonl-grep-kit-x86_64-unknown-linux-musl
    ./jsonl-grep-kit-x86_64-unknown-linux-musl summary traces/ --format markdown --output trace-summary.md
    cat trace-summary.md >> "$GITHUB_STEP_SUMMARY"
    ./jsonl-grep-kit-x86_64-unknown-linux-musl filter traces/ --errors --min-ms 5000 --skip-bad --format jsonl --limit 20
```

## Development

```bash
cargo test                                    # 95 tests (unit + integration + demo reproducibility)
cargo clippy --all-targets -- -D warnings
cargo fmt --all -- --check
cargo build --release --target x86_64-unknown-linux-musl
JSONL_GREP_KIT_BIN=target/x86_64-unknown-linux-musl/release/jsonl-grep-kit bash examples/run_demo.sh
# regenerate examples/ (then `git diff --exit-code -- examples/`)
```

## License

MIT — see [LICENSE](LICENSE).
