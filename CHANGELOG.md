# Changelog

All notable changes to this project are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this project adheres to [Semantic Versioning](https://semver.org/).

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

[0.1.0]: https://github.com/partrita/jsonl-grep-kit/releases/tag/v0.1.0
