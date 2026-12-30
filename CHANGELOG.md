# Changelog

All notable changes to this project are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this project adheres to [Semantic Versioning](https://semver.org/).

## [0.2.0] - 2026-12-30

### Changed

- **Rewritten in pure Rust** — the CLI is now a single statically linked binary (x86_64 Linux musl,
  2.15 MB, stripped) with no Python runtime, no libc and no C compiler needed. The v0.1.0 Python
  implementation remains in git history at tag `v0.1.0`.
- CLI parity preserved 1:1: every flag (`filter`, `summary`, `--tool`, `--min-ms`, `--max-ms`,
  `--errors`, `--where`, `--grep`, `-i/--ignore-case`, `--limit`, `--top`, `--format`, `--output`,
  `--skip-bad`, `--strict`, `version`, `--version`), all four filter formats / three summary formats
  and all exit codes (`0`/`1`/`2`) produce byte-identical output to v0.1.0 (only the embedded version
  string changed to `0.2.0`).
- Built-in pure-Rust JSON parser and Python-compatible serializer (`src/json.rs`) replaces
  `serde_json`/`json`: insertion-order objects, int/float distinction, `sort_keys`-equivalent error
  serialisation, `indent=2` output, and the same `invalid JSON: ... (column N)` messages and columns
  for common syntax errors.
- Only two pure-Rust dependencies: `regex` (grep / `--where ~`) and `flate2` with the `zlib-rs` gzip
  backend. No `-sys` or proc-macro crates.
- Crate layout: `Cargo.toml`, `src/lib.rs` + modules (`json`, `records`, `filters`, `stats`, `render`,
  `cli`, `main`), `tests/` (Rust integration tests replace the pytest suite); obsolete Python
  packaging (`pyproject.toml`, `src/jsonl_grep_kit/`, pytest tests) removed.
- `examples/run_demo.sh` now runs the Rust binary (`JSONL_GREP_KIT_BIN` or
  `target/.../jsonl-grep-kit`); the committed `examples/summary.json` was regenerated for `0.2.0`
  (text/markdown/errors/slow outputs were already byte-identical).
- `ci/ci.yml` rewritten for Rust CI: `cargo fmt --check`, `cargo clippy --all-targets -D warnings`,
  `cargo test --locked`, release build, reproducible fixture check, demo-reproducibility diff, exit-code
  smoke tests, and a static `x86_64-unknown-linux-musl` build job that uploads the binary as an artifact.

### Added

- **Benchmarks (Python v0.1.0 → Rust v0.2.0, warm median of 3 runs, byte-identical output)** on a
  deterministic 150,000-record agent trace (30.05 MB plain, 3.81 MB gzip):
  - `summary` text: **1.982 s → 0.240 s (8.2×)**; JSON: **1.905 s → 0.244 s (7.8×)**
  - `summary` gzipped JSON incl. gunzip: **1.946 s → 0.268 s (7.3×)**
  - `filter --errors` text (14.9k matches): **0.664 s → 0.240 s (2.8×)**
  - `filter --tool browser --min-ms 5000 --format jsonl`: **0.454 s → 0.165 s (2.8×)**
  - `filter --where 'usage.total_tokens>=3000'` text: **0.446 s → 0.192 s (2.3×)**
  - `filter --max-ms 100 --format json` (10.5 MB output): **0.796 s → 0.276 s (2.9×)**
- 95 Rust tests (9 JSON parser/serializer unit tests, 12 field-resolution/record tests, 11 filter
  predicate tests, 12 histogram/summary tests, 45 CLI tests, 6 bundled-example/demo tests) covering
  JSON parsing edge cases, field aliases, error detection, `--where` operators, malformed-line modes,
  directory/gzip/BOM/UTF-8 inputs, all output formats and exit codes.
- Prebuilt static binary asset attached to the GitHub Release: `jsonl-grep-kit-x86_64-unknown-linux-musl`.

### Removed

- Python packaging and test files (`pyproject.toml`, `src/jsonl_grep_kit/*.py`, pytest tests) —
  recover them from tag `v0.1.0`.

## [0.1.0] - 2026-12-29

### Added

- `jsonl-grep-kit filter FILE...` — streaming filter over JSONL/NDJSON (and `.jsonl.gz`/`.ndjson.gz`) agent traces:
  `--tool NAME` (repeatable, OR), `--min-ms N`, `--max-ms N`, `--errors`, `--where KEY OP VAL` (repeatable, AND),
  `--grep REGEX`, `-i/--ignore-case`, `--limit N`.
- `--where` dot-path conditions with operators `=`, `!=`, `>`, `>=`, `<`, `<=`, `~` (regex); literal values for `true`/`false`/`null`,
  numbers, quoted strings; numeric string coercion; list membership; missing keys never match.
- Four filter output formats: aligned `text` table, raw `jsonl` lines, `markdown` (GitHub Step Summary-ready) and `json`
  (`{tool, version, filters, files, scanned, matched, bad_lines, records:[{file,line,record}]}`); `--output FILE`.
- `jsonl-grep-kit summary FILE...` — single-pass, bounded-memory aggregate: record and bad-line counts, time range,
  latency count/mean/min/max and approximate p50/p95, per-tool calls/errors/error rate/latency/tokens, status histogram,
  the `--top N` (default 5) slowest steps and most frequent error messages, token totals and mean per record.
  Formats `text`, `markdown`, `json`; `--output FILE`.
- Field alias resolution for heterogeneous traces: timestamp (`timestamp`/`ts`/`time`/`created_at`/…),
  tool (`tool.name`/`tool_name`/`tool`/`function.name`/`name`/`tool.id`/…), latency (`latency_ms`/`duration_ms`/`elapsed_ms`/…),
  level (`level`/`severity`/`log_level`/`lvl`), status (`status`/`state`/`outcome`), error (`error`/`err`/`exception`),
  token usage (`usage.total_tokens`, `prompt_tokens`/`input_tokens`, `completion_tokens`/`output_tokens`, …).
- Error detection from error fields, `level` (error/err/fatal/critical/crit/severe), `status` (error/failed/failure/timeout/…),
  `is_error: true`, `ok: false`/`success: false`, or an HTTP `status_code >= 400`; one-line error summaries
  (`Type: message`, message, type, or raw string).
- Malformed-line handling: default reports each bad line to stderr (first 20 shown, then a capped count), keeps processing and
  exits `1`; `--skip-bad` counts them silently and exits `0`; `--strict` aborts at the first bad line; blank lines ignored;
  BOM stripped; non-UTF-8 input reported as an input error.
- Directory inputs expanded recursively to `*.jsonl`, `*.ndjson`, `*.jsonl.gz`, `*.ndjson.gz` (`.git`, `.venv`, `node_modules`,
  `__pycache__`, caches skipped), in sorted order.
- Exit codes: `0` success, `1` input/parse error, `2` invalid option (bad regex, bad `--where`, `--limit`/`--top` < 1,
  negative latency bounds, `--min-ms > --max-ms`, `--skip-bad` with `--strict`, unknown format, unwritable output).
- `jsonl-grep-kit version`, `--version`, `--help`.
- Demo assets: `examples/agent_trace.jsonl` (244 records, 8 runs, 6 tools, 14 errors, mixed field aliases, token usage),
  `examples/gen_agent_trace.py` (deterministic generator), `examples/bad_lines.jsonl` (3 malformed lines out of 6),
  `examples/run_demo.sh`, and committed outputs `summary.txt`, `summary.md`, `summary.json`, `errors.txt`, `slow.txt`.
- 98 pytest tests (field resolution, filters, histogram/summary, CLI exit codes and formats, committed-example dogfood)
  and a CI workflow template in `ci/ci.yml` (Python 3.10–3.13, ruff, pytest, reproducible fixture, demo diff, build).

[0.2.0]: https://github.com/partrita/jsonl-grep-kit/releases/tag/v0.2.0
[0.1.0]: https://github.com/partrita/jsonl-grep-kit/releases/tag/v0.1.0
