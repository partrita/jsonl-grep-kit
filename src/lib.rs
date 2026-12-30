//! jsonl-grep-kit — streaming grep and summary toolkit for JSONL/NDJSON agent traces, pure Rust.

pub mod cli;
pub mod filters;
pub mod json;
pub mod records;
pub mod render;
pub mod stats;

/// Crate version (kept in sync with `Cargo.toml`).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
