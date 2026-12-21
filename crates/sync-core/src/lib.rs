#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

pub use story_core::Result;
pub fn invalid() -> story_core::StoryCoreError {
    story_core::StoryCoreError::Domain("SYNC_BUNDLE_INVALID")
}
pub fn sha(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}
#[cfg(test)]
pub(crate) fn test_db(dir: &std::path::Path) -> story_core::StoryDbActor {
    use sha2::{Digest, Sha256};
    use story_core::*;
    install_pair_digest(|bytes| Sha256::digest(bytes).into());
    StoryDbActor::open_file(
        dir.join("story.db"),
        vec![
            STORY_MIGRATION,
            SchemaMigration {
                id: 2,
                needs_fk_rebuild: false,
                name: "0002_memory_v1",
                sql: memory_core::SCHEMA_V1_SQL,
            },
            SchemaMigration {
                id: 3,
                needs_fk_rebuild: false,
                name: "0003_provider_meta_v1",
                sql: provider_core::SCHEMA_V1_SQL,
            },
            GENERATION_MIGRATION,
            LIBRARY_MIGRATION,
            MEMORY_OPS_MIGRATION,
            SURFACES_MIGRATION,
            SYNC_BACKUP_MIGRATION,
        ],
    )
    .unwrap()
}
#[cfg(test)]
mod tests;

pub mod backup;
pub mod blobs;
pub mod config;
pub mod crypto;
pub mod engine;
pub mod fs_confined;
pub mod merge;
pub mod oauth;
pub mod target;
