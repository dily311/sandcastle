use super::*;

/// A single indexed lookup on the bypass path. The matching definition and
/// the device's approval must agree even when an external edit left a stale row.
pub(crate) fn script_state_hash(tx: &Tx<'_>, story: &str, channel: &str) -> s::Result<Option<String>> {
    let wildcard = channel.split_once(':').map(|(prefix, _)| format!("{prefix}:*"));
    let mut stmt = tx.prepare_cached(
        "SELECT i.id,i.sort_order,i.order_key,i.data_json,a.approved_sha256
         FROM story s JOIN user_script_approvals a ON a.story_id=s.id
         JOIN library_items i ON i.id=a.script_id AND i.scope_id=s.id
         WHERE s.id=?1 AND coalesce(json_extract(s.meta_json,'$.scriptsPaused'),0)=0
         AND i.kind=?2 AND i.scope='story' AND i.enabled=1 AND i.purged=0 AND i.deleted_at IS NULL
         AND EXISTS(SELECT 1 FROM json_each(i.data_json,'$.hooks') WHERE value='before_generate')
         AND EXISTS(SELECT 1 FROM json_each(i.data_json,'$.channels') WHERE value IN ('*',?3,?4))
         ORDER BY i.sort_order,i.order_key,i.id",
    )?;
    let mut rows = stmt.query((story, s::STORY_SCRIPT, channel, wildcard))?;
    let mut active = vec![];
    while let Some(r) = rows.next()? {
        let data: script_core::StoryScriptData = serde_json::from_str(&r.get::<_, String>(3)?).map_err(|_| s::INVALID)?;
        let sha = r.get::<_, String>(4)?;
        if data.approval_sha256() == sha && data.matches_channel(channel) {
            active.push((r.get::<_, String>(0)?, r.get::<_, i32>(1)?, r.get::<_, String>(2)?, sha));
        }
    }
    Ok((!active.is_empty()).then(|| s::payload_hash(&json!(active))))
}

#[derive(Default)]
pub(crate) struct PromptScripts {
    pub(crate) script_state_hash: Option<String>,
    pub(crate) results: Vec<ScriptResultV1>,
    pub(crate) upto: Option<i64>,
    pub(crate) base_bytes: usize,
    pub(crate) base_tokens: u32,
    pub(crate) changes: u64,
    #[cfg(test)]
    pub(crate) evaluations: u32,
}

/// None means the preparation is still current. Some with no results clears
/// the old suffix when approval was withdrawn or automation paused.
pub(crate) async fn before_generate(
    store: &StoryStore,
    spec: &StartGenerateInputV1,
    viewers: &[String],
    upto: Option<i64>,
    previous: Option<&PromptScripts>,
) -> s::Result<Option<PromptScripts>> {
    let spec = spec.clone();
    let viewers = viewers.to_vec();
    let prior = previous.map(|p| (p.changes, p.script_state_hash.clone()));
    let read = store
        .db
        .execute_control_read(move |tx| {
            let changes = tx.total_changes();
            if prior.as_ref().is_some_and(|(n, _)| *n == changes) {
                return Ok(None);
            }
            let hash = script_state_hash(tx, &spec.story_id, &spec.channel)?;
            if prior.as_ref().is_some_and(|(_, old)| *old == hash) {
                return Ok(None);
            }
            let snap = if hash.is_some() {
                let req = Request {
                    story: spec.story_id.clone(),
                    channel: spec.channel.clone(),
                    script: None,
                    hook: ScriptHook::BeforeGenerate,
                    trigger: format!("before_generate:{}", spec.request_id),
                    fence: crate::generation::spec_fence(&spec)?,
                    target_seq: None,
                };
                let mut snap = scoped_snapshot(tx, &req, s::now_ms(), upto, Some((&spec, &viewers)), None, None)?;
                snap.scripts.retain(|s| s.enabled && s.approved);
                Some(snap)
            } else {
                None
            };
            Ok(Some((changes, hash, snap)))
        })
        .await?;
    let Some((changes, script_state_hash, snap)) = read else { return Ok(None) };
    Ok(Some(PromptScripts {
        changes,
        script_state_hash,
        upto,
        #[cfg(test)]
        evaluations: previous.map_or(0, |p| p.evaluations) + u32::from(snap.is_some()),
        results: match snap {
            Some(snapshot) => snapshot.evaluate(false).await?.results,
            None => vec![],
        },
        ..Default::default()
    }))
}
