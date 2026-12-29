#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
pub mod surface_tags;
pub use surface_tags::*;
mod bgm;
pub use bgm::{
    bgm_directives, is_stop_label, normalize_bgm_label, BgmDirective, MAX_BGM_INNER_BYTES,
    MAX_BGM_LABEL_CHARS,
};
pub mod archive;
pub use archive::*;
pub mod cards;
pub use cards::*;
mod speech;
pub use speech::*;
pub mod packs;
pub mod variables;
pub use packs::*;
pub use variables::*;
pub mod export;
pub use export::*;
pub mod chat_jsonl;
pub use chat_jsonl::*;
pub mod slash;
pub use slash::*;
mod lint;
mod lore;
pub use lore::{LoreCache, LoreIssue, LoreMatcher};
mod parser;
mod png;
pub mod regex_bridge;
pub mod regex_engine;
pub use lint::*;
pub use parser::*;
pub use png::*;
pub use regex_bridge::*;
pub use regex_engine::*;
pub type Result<T> = std::result::Result<T, TavernError>;
#[derive(Debug, thiserror::Error)]
pub enum TavernError {
    #[error("Import exceeds size limit")]
    Limit,
    #[error("Invalid PNG chunk")]
    InvalidChunk,
    #[error("Compressed PNG text is unsupported")]
    UnsupportedCompressedChunk,
    #[error("Invalid asset")]
    Invalid,
    #[error("Invalid regex script")]
    Regex,
    #[error("Cannot write the archive")]
    Write,
    #[error("Invalid JSON")]
    Json(#[from] serde_json::Error),
}
#[cfg(test)]
mod tests;
