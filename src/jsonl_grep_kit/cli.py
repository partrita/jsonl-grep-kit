"""Command line interface for jsonl-grep-kit."""

from __future__ import annotations

import argparse
import gzip
import json
import re
import sys
from collections.abc import Iterator
from pathlib import Path
from typing import Any, TextIO

from . import __version__, render
from .filters import FilterError, FilterSpec, Match, parse_where
from .stats import Summary

PROG = "jsonl-grep-kit"
SKIP_DIRS = frozenset(
    {".git", ".venv", "venv", "node_modules", "__pycache__", ".pytest_cache", ".ruff_cache"}
)
TRACE_SUFFIXES = (".jsonl", ".ndjson", ".jsonl.gz", ".ndjson.gz")
MAX_BAD_MESSAGES = 20


class UsageError(Exception):
    """Invalid command line option -> exit code 2."""


class InputError(Exception):
    """Missing / unreadable input file or strict-mode parse failure -> exit code 1."""


class _Parser(argparse.ArgumentParser):
    def error(self, message: str) -> None:  # type: ignore[override]
        raise UsageError(message)


def build_parser() -> argparse.ArgumentParser:
    parser = _Parser(
        prog=PROG,
        description=(
            "Streaming grep and summary toolkit for large JSONL/NDJSON AI-agent traces. "
            "Zero dependencies. Exit codes: 0 ok, 1 input/parse error, 2 invalid option."
        ),
        epilog="Run 'jsonl-grep-kit filter --help' or 'jsonl-grep-kit summary --help' for field aliases and examples.",
    )
    parser.add_argument("--version", action="version", version=f"{PROG} {__version__}")
    sub = parser.add_subparsers(dest="command", metavar="COMMAND")
    sub.required = True

    f = sub.add_parser(
        "filter",
        help="print records matching tool / latency / error / field / regex predicates",
        description=(
            "Filter JSONL records (streaming, one record at a time). All options are AND-ed; "
            "repeat --tool or --where to OR / add conditions. Exit code 1 when malformed lines were "
            "found (they are reported to stderr and skipped), or when --strict stops on the first one."
        ),
    )
    f.add_argument("files", nargs="+", metavar="FILE", help="JSONL/NDJSON(.gz) files or directories")
    f.add_argument(
        "--tool", action="append", default=[], metavar="NAME", help="match tool name (repeatable, OR)"
    )
    f.add_argument("--min-ms", type=float, metavar="N", help="latency >= N ms")
    f.add_argument("--max-ms", type=float, metavar="N", help="latency <= N ms")
    f.add_argument("--errors", action="store_true", help="only records considered errors")
    f.add_argument(
        "--where",
        action="append",
        default=[],
        metavar="KEY=VAL",
        help="nested field condition with dot-path; ops: = != >= <= > < ~ (repeatable, AND)",
    )
    f.add_argument("--grep", metavar="REGEX", help="regex search on the raw JSON line")
    f.add_argument("-i", "--ignore-case", action="store_true", help="case-insensitive --grep/--tool/--where")
    f.add_argument("--limit", type=int, metavar="N", help="stop after N matches")
    f.add_argument(
        "--format", choices=["text", "jsonl", "markdown", "json"], default="text", help="output format"
    )
    f.add_argument("--output", metavar="FILE", help="write the report to FILE instead of stdout")
    f.add_argument("--skip-bad", action="store_true", help="silently skip malformed lines (exit 0)")
    f.add_argument("--strict", action="store_true", help="abort at the first malformed line (exit 1)")

    s = sub.add_parser(
        "summary",
        help="one-pass summary: records, latency percentiles, tools, errors, slowest steps, tokens",
        description=(
            "Aggregate JSONL records online (bounded memory: no full-file load). Reports record count, "
            "time range, latency mean/p50/p95/max, per-tool calls/errors/latency/tokens, status counts, "
            "the N slowest steps and the N most frequent error messages."
        ),
    )
    s.add_argument("files", nargs="+", metavar="FILE", help="JSONL/NDJSON(.gz) files or directories")
    s.add_argument("--top", type=int, default=5, metavar="N", help="rows shown in ranking tables (default 5)")
    s.add_argument("--format", choices=["text", "json", "markdown"], default="text", help="output format")
    s.add_argument("--output", metavar="FILE", help="write the report to FILE instead of stdout")
    s.add_argument("--skip-bad", action="store_true", help="silently skip malformed lines (exit 0)")
    s.add_argument("--strict", action="store_true", help="abort at the first malformed line (exit 1)")

    sub.add_parser("version", help="print the version")
    return parser


# ---------------------------------------------------------------------------
# input handling
# ---------------------------------------------------------------------------


def expand_paths(paths: list[str]) -> list[str]:
    """Expand directories to their JSONL files, in deterministic sorted order."""
    expanded: list[str] = []
    for raw in paths:
        path = Path(raw)
        if path.is_dir():
            found = []
            for candidate in sorted(path.rglob("*")):
                if not candidate.is_file() or not candidate.name.lower().endswith(TRACE_SUFFIXES):
                    continue
                rel_parts = candidate.relative_to(path).parts[:-1]
                if any(part in SKIP_DIRS for part in rel_parts):
                    continue
                found.append(str(candidate))
            if not found:
                raise InputError(f"{raw}: directory contains no .jsonl/.ndjson files")
            expanded.extend(found)
        elif path.exists():
            expanded.append(str(path))
        else:
            raise InputError(f"{raw}: no such file or directory")
    return expanded


def _open(path: str) -> TextIO:
    if path.lower().endswith(".gz"):
        return gzip.open(path, "rt", encoding="utf-8-sig", newline=None)
    return open(path, encoding="utf-8-sig", newline=None)


class Scanner:
    """Streams valid JSON objects out of JSONL files and classifies bad lines."""

    def __init__(
        self,
        paths: list[str],
        *,
        skip_bad: bool = False,
        strict: bool = False,
        err_stream: TextIO | None = None,
    ) -> None:
        self.paths = paths
        self.skip_bad = skip_bad
        self.strict = strict
        self.err_stream = err_stream if err_stream is not None else sys.stderr
        self.files = len(paths)
        self.scanned = 0
        self.bad = 0
        self.had_bad = False
        self._reported = 0
        self._suppressed = 0

    def _bad(self, path: str, lineno: int, message: str) -> None:
        self.bad += 1
        if self.strict:
            raise InputError(f"{path}:{lineno}: {message}")
        if self.skip_bad:
            return
        self.had_bad = True
        if self._reported < MAX_BAD_MESSAGES:
            print(f"{PROG}: {path}:{lineno}: {message} — line skipped", file=self.err_stream)
            self._reported += 1
        else:
            self._suppressed += 1

    def finish(self) -> None:
        if self._suppressed:
            print(
                f"{PROG}: … {self._suppressed} more malformed line(s) not shown (total {self.bad})",
                file=self.err_stream,
            )
            self._suppressed = 0

    def records(self) -> Iterator[tuple[str, int, dict[str, Any], str]]:
        for path in self.paths:
            try:
                handle = _open(path)
            except OSError as exc:
                raise InputError(f"{path}: cannot open ({exc.strerror or exc})") from exc
            with handle:
                lineno = 0
                try:
                    for lineno, line in enumerate(handle, 1):
                        raw = line.strip()
                        if not raw:
                            continue
                        try:
                            record = json.loads(raw)
                        except json.JSONDecodeError as exc:
                            self._bad(path, lineno, f"invalid JSON: {exc.msg} (column {exc.colno})")
                            continue
                        if not isinstance(record, dict):
                            kind = type(record).__name__
                            self._bad(path, lineno, f"expected a JSON object, got {kind}")
                            continue
                        self.scanned += 1
                        yield path, lineno, record, raw
                except UnicodeDecodeError as exc:
                    raise InputError(f"{path}: not valid UTF-8 ({exc.reason})") from exc
                except OSError as exc:
                    raise InputError(f"{path}: read error ({exc.strerror or exc})") from exc


# ---------------------------------------------------------------------------
# option validation
# ---------------------------------------------------------------------------


def _validate_common(args: argparse.Namespace) -> None:
    if args.skip_bad and args.strict:
        raise UsageError("--skip-bad and --strict cannot be combined")


def build_filter_spec(args: argparse.Namespace) -> FilterSpec:
    if args.min_ms is not None and args.min_ms < 0:
        raise UsageError("--min-ms must be >= 0")
    if args.max_ms is not None and args.max_ms < 0:
        raise UsageError("--max-ms must be >= 0")
    if args.min_ms is not None and args.max_ms is not None and args.min_ms > args.max_ms:
        raise UsageError("--min-ms cannot be greater than --max-ms")
    if args.limit is not None and args.limit < 1:
        raise UsageError("--limit must be >= 1")
    grep = None
    if args.grep is not None:
        if args.grep == "":
            raise UsageError("--grep must not be empty")
        try:
            grep = re.compile(args.grep, re.IGNORECASE if args.ignore_case else 0)
        except re.error as exc:
            raise UsageError(f"invalid --grep regex: {exc}") from exc
    try:
        wheres = [parse_where(clause, ignore_case=args.ignore_case) for clause in args.where]
    except FilterError as exc:
        raise UsageError(str(exc)) from exc
    return FilterSpec(
        tools=list(args.tool),
        min_ms=args.min_ms,
        max_ms=args.max_ms,
        errors_only=args.errors,
        wheres=wheres,
        grep=grep,
        limit=args.limit,
        ignore_case=args.ignore_case,
    )


def emit(text: str, output: str | None, label: str) -> None:
    if output:
        try:
            with open(output, "w", encoding="utf-8", newline="\n") as handle:
                handle.write(text)
        except OSError as exc:
            raise UsageError(f"cannot write output file {output!r}: {exc.strerror or exc}") from exc
        print(f"{PROG}: wrote {label} to {output}", file=sys.stderr)
    else:
        sys.stdout.write(text)


# ---------------------------------------------------------------------------
# commands
# ---------------------------------------------------------------------------


def run_filter(args: argparse.Namespace) -> int:
    _validate_common(args)
    spec = build_filter_spec(args)
    paths = expand_paths(args.files)
    scanner = Scanner(paths, skip_bad=args.skip_bad, strict=args.strict)
    matches: list[Match] = []
    generator = scanner.records()
    try:
        for path, lineno, record, raw in generator:
            if spec.matches(record, raw):
                matches.append(Match(file=path, line=lineno, record=record, raw=raw))
                if spec.limit is not None and len(matches) >= spec.limit:
                    break
    finally:
        generator.close()
    scanner.finish()

    spec_dict = spec.to_dict()
    if args.format == "text":
        text = render.render_filter_text(matches, scanner.scanned, scanner.bad, scanner.files)
    elif args.format == "markdown":
        text = render.render_filter_markdown(matches, scanner.scanned, scanner.bad, scanner.files, spec_dict)
    elif args.format == "json":
        text = render.render_filter_json(matches, scanner.scanned, scanner.bad, scanner.files, spec_dict)
    else:
        text = render.render_filter_jsonl(matches)

    emit(text, args.output, f"filter report ({len(matches)} match(es))")
    return 1 if scanner.had_bad else 0


def run_summary(args: argparse.Namespace) -> int:
    _validate_common(args)
    if args.top < 1:
        raise UsageError("--top must be >= 1")
    paths = expand_paths(args.files)
    scanner = Scanner(paths, skip_bad=args.skip_bad, strict=args.strict)
    summary = Summary(paths, top=args.top)
    for path, lineno, record, _raw in scanner.records():
        summary.add(record, path, lineno)
    scanner.finish()
    summary.bad_lines = scanner.bad

    if args.format == "text":
        text = render.render_summary_text(summary)
    elif args.format == "markdown":
        text = render.render_summary_markdown(summary)
    else:
        text = render.render_summary_json(summary)

    emit(text, args.output, f"summary report ({summary.records} records)")
    return 1 if scanner.had_bad else 0


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    try:
        args = parser.parse_args(argv)
    except UsageError as exc:
        print(f"{PROG}: error: {exc}", file=sys.stderr)
        print(f"Try '{PROG} --help'.", file=sys.stderr)
        return 2
    except SystemExit as exc:  # --help / --version
        code = exc.code
        return code if isinstance(code, int) else 0

    try:
        if args.command == "version":
            print(f"{PROG} {__version__}")
            return 0
        if args.command == "filter":
            return run_filter(args)
        if args.command == "summary":
            return run_summary(args)
        raise UsageError(f"unknown command {args.command!r}")
    except UsageError as exc:
        print(f"{PROG}: error: {exc}", file=sys.stderr)
        return 2
    except InputError as exc:
        print(f"{PROG}: error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":  # pragma: no cover
    raise SystemExit(main())
