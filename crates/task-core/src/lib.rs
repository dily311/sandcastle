#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

//! Sandcastle v3 pure-Rust Task engine (Step 0B scaffold; full implementation in Step 1).

/// Crate version marker for diagnostics.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");
