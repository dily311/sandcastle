//! Memory jobs, viewer-scoped projections and immutable generation provenance.
use super::phase1_commands::{content, decimal, ids, ready, required, track};
use crate::generation::{
    self,
    memory_jobs::{self, Job},
};
use memory_core as m;
use story_core as s;

use tauri::State;

use crate::{
    ipc::{
        contract::{IpcErrorV1, TaskSubmitResultV1},
        phase1_contract::CharacterMemoryV1,
        phase4_contract::*,
    },
    AppState,
};

impl From<m::recall::UsedMemoryRef> for UsedMemoryRefV1 {
    fn from(x: m::recall::UsedMemoryRef) -> Self {
        Self {
            position: x.position,
            memory_kind: x.memory_kind,
            memory_id: x.memory_id,
            label: x.label,
            story_date: x.story_date,
        }
    }
}
async fn submit(state: &AppState, job: Job) -> Result<TaskSubmitResultV1, IpcErrorV1> {
    let mgr = super::require_engine(state)?;
    let store = ready(state)?;
    if !store.settings.get().memory_summaries {
        return Err(super::phase1_commands::error("MEMORY_OFF"));
    }
    let result = memory_jobs::admit(store, &mgr, job).await?;
    Ok(TaskSubmitResultV1 {
        task: super::convert::from_task(result.task),
        deduplicated: result.deduplicated,
    })
}
fn summary(x: m::Summary) -> MemorySummaryItemV1 {
    let v = x.version;
    MemorySummaryItemV1 {
        id: v.id,
        kind: v.kind,
        lineage_id: x.lineage_id,
        start_seq: x.start_seq.to_string(),
        end_seq: x.end_seq.to_string(),
        title: x.title,
        summary: x.summary,
        story_date: x.story_date,
        witness_ids: x.witness_ids,
        status: v.status,
        pinned: v.pinned,
        user_override: v.user_override,
        suppressed: v.suppressed,
    }
}
pub(crate) fn summaries(tx: &s::StoryTransaction<'_>, story: String, viewers: Vec<String>, all: bool) -> s::Result<MemorySummariesV1> {
    m::validate_viewers(tx, &viewers)?;
    let snap = m::list_memories(tx, &story, &viewers, viewers.len() >= 2, all)?;
    let mut arcs = vec![];
    for v in m::visible_arcs(tx, &story, &snap.arc_blocks, all)? {
        let (tier, start, end, start_date, end_date): (u8, i64, i64, String, String) =
            tx.query_row("SELECT tier,start_seq,end_seq,start_date,end_date FROM arcs WHERE id=?", [&v.id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?;
        arcs.push(MemoryArcItemV1 {
            id: v.id,
            lineage_id: v.key1,
            tier,
            start_seq: start.to_string(),
            end_seq: end.to_string(),
            start_date,
            end_date,
            title: m::compress::neutral_title(tier, start, end),
            status: v.status,
            pinned: v.pinned,
            user_override: v.user_override,
            suppressed: v.suppressed,
        });
    }
    Ok(MemorySummariesV1 {
        story_id: story,
        arcs,
        episodes: snap.episodes.into_iter().map(summary).collect(),
        arc_blocks: snap.arc_blocks.into_iter().map(summary).collect(),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn memory_extract_start_v1(state: State<'_, AppState>, input: StartMemoryExtractInputV1) -> Result<TaskSubmitResultV1, IpcErrorV1> {
    submit(&state, Job::Extract(input)).await
}

#[tauri::command]
#[specta::specta]
pub async fn memory_compress_start_v1(state: State<'_, AppState>, input: StartMemoryCompressInputV1) -> Result<TaskSubmitResultV1, IpcErrorV1> {
    submit(&state, Job::Compress(input)).await
}

#[tauri::command]
#[specta::specta]
pub async fn memory_upsert_character_memory_v1(state: State<'_, AppState>, input: UpsertCharacterMemoryInputV1) -> Result<CharacterMemoryV1, IpcErrorV1> {
    let x = m::CharacterMemoryInput {
        story_id: required(input.story_id)?,
        owner_id: required(input.owner_id)?,
        topic_key: required(input.topic_key)?,
        summary: content(input.summary)?,
        emotion: input.emotion,
        tension: input.tension,
        story_date: input.story_date,
        origin_seq: input.origin_seq.map(decimal).transpose()?,
        is_private: input.is_private,
    };
    ready(&state)?
        .operation()
        .await
        .db
        .execute_write(move |tx| {
            m::validate_viewers(tx, std::slice::from_ref(&x.owner_id))?;
            m::upsert_character_memory(tx, x)
        })
        .await
        .map_err(|e| track(&state, e))?
        .try_into()
}

pub(crate) fn character_memories(tx: &s::StoryTransaction<'_>, story: &str, viewers: &[String], group: bool, all: bool) -> s::Result<Vec<m::CharacterMemory>> {
    m::validate_viewers(tx, viewers)?;
    Ok(m::list_memories(tx, story, viewers, group || viewers.len() >= 2, all)?.character_memories)
}

#[tauri::command]
#[specta::specta]
pub async fn memory_list_character_memories_v1(
    state: State<'_, AppState>,
    story_id: String,
    viewer_ids: Vec<String>,
    group_secret_filter: bool,
    include_suppressed: bool,
) -> Result<Vec<CharacterMemoryV1>, IpcErrorV1> {
    let story = required(story_id)?;
    let viewers = ids(viewer_ids)?;
    ready(&state)?
        .db
        .execute_read(move |tx| character_memories(tx, &story, &viewers, group_secret_filter, include_suppressed))
        .await
        .map_err(|e| track(&state, e))?
        .into_iter()
        .map(TryInto::try_into)
        .collect()
}

#[tauri::command]
#[specta::specta]
pub async fn memory_list_summaries_v1(
    state: State<'_, AppState>,
    story_id: String,
    viewer_ids: Vec<String>,
    include_suppressed: bool,
) -> Result<MemorySummariesV1, IpcErrorV1> {
    let story = required(story_id)?;
    let viewers = ids(viewer_ids)?;
    ready(&state)?
        .db
        .execute_read(move |tx| summaries(tx, story, viewers, include_suppressed))
        .await
        .map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn memory_get_used_for_event_v1(state: State<'_, AppState>, story_id: String, event_seq: String) -> Result<Vec<UsedMemoryRefV1>, IpcErrorV1> {
    let story = required(story_id)?;
    let seq = decimal(event_seq)?;
    let rows = ready(&state)?
        .db
        .execute_read(move |tx| {
            s::authorize_event_access(tx, &story, seq)?;
            m::recall::used_for_event(tx, &story, seq)
        })
        .await
        .map_err(|e| track(&state, e))?;
    Ok(rows.into_iter().map(Into::into).collect())
}

#[tauri::command]
#[specta::specta]
pub async fn memory_get_watermark_v1(state: State<'_, AppState>, story_id: String, channel: String) -> Result<MemoryWatermarkV1, IpcErrorV1> {
    let story_id = required(story_id)?;
    let channel = required(channel)?;
    ready(&state)?
        .db
        .execute_read(move |tx| {
            let (ex, co, stale_count) = m::watermarks(tx, &story_id, &channel)?;
            Ok(MemoryWatermarkV1 {
                story_id,
                channel,
                last_extracted_seq: ex.to_string(),
                last_compressed_seq: co.to_string(),
                stale_count,
            })
        })
        .await
        .map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn memory_recall_preview_v1(state: State<'_, AppState>, input: MemoryRecallPreviewInputV1) -> Result<MemoryRecallPreviewV1, IpcErrorV1> {
    generation::preview_recall(ready(&state)?, input).await.map_err(|e| track(&state, e))
}
