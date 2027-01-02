#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

pub use story_core::Result;
pub fn invalid() -> story_core::StoryCoreError {
    story_core::StoryCoreError::Domain("SYNC_BUNDLE_INVALID")
}
pub(crate) const TOO_LARGE: story_core::StoryCoreError =
    story_core::StoryCoreError::Domain("SYNC_TOO_LARGE");
pub fn sha(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}
/// The whole schema in order. This crate is the lowest one that sees every part of it.
pub fn migrations() -> Vec<story_core::SchemaMigration> {
    use story_core::*;
    let part = |id, name, sql| SchemaMigration {
        needs_fk_rebuild: false,
        id,
        name,
        sql,
    };
    vec![
        STORY_MIGRATION,
        part(2, "0002_memory_v1", memory_core::SCHEMA_V1_SQL),
        part(3, "0003_provider_meta_v1", provider_core::SCHEMA_V1_SQL),
        GENERATION_MIGRATION,
        LIBRARY_MIGRATION,
        MEMORY_OPS_MIGRATION,
        SURFACES_MIGRATION,
        SYNC_BACKUP_MIGRATION,
        LIBRARY_KINDS_MIGRATION,
        TRANSLATION_CACHE_MIGRATION,
        STORY_CARDS_MIGRATION,
        part(12, "0012_model_prices_v1", provider_core::MODEL_PRICES_SQL),
        THEMES_MIGRATION,
        SYNC_PIECES_MIGRATION,
        EVENT_LOOKUP_MIGRATION,
        HELD_DRAFT_META_MIGRATION,
        AUTO_EXTRACT_FAILURES_MIGRATION,
        WRITINGS_MIGRATION,
        USER_SCRIPTS_MIGRATION,
        LAN_PEER_SYNC_MIGRATION,
        DELETED_BLOBS_MIGRATION,
        PENDING_IMAGE_RESULTS_MIGRATION,
        MEMORY_ASSISTANT_PROVENANCE_MIGRATION,
        part(24, "0024_provider_api_keys_v1", provider_core::API_KEYS_SQL),
    ]
}
pub fn open_db(dir: &std::path::Path) -> Result<story_core::StoryDbActor> {
    use sha2::{Digest, Sha256};
    story_core::install_pair_digest(|bytes| Sha256::digest(bytes).into());
    story_core::StoryDbActor::open_file(dir.join("story.db"), migrations())
}
#[cfg(test)]
pub(crate) fn test_db(dir: &std::path::Path) -> story_core::StoryDbActor {
    open_db(dir).unwrap()
}
#[cfg(test)]
mod tests;

pub mod backup;
pub mod blobs;
pub mod config;
pub mod crypto;
pub mod engine;
pub mod fs_confined;
mod memory;
pub mod merge;
pub mod oauth;
pub mod target;
