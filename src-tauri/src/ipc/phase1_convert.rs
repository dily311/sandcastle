use super::{contract::IpcErrorV1, phase1_contract::*};
fn decode<T: serde::de::DeserializeOwned>(value: String) -> Result<T, IpcErrorV1> {
    serde_json::from_value(serde_json::Value::String(value)).map_err(|_| IpcErrorV1 {
        code: "STORY_DB_ERROR".into(),
        message: "Unknown stored enum value".into(),
        retryable: false,
    })
}
impl TryFrom<story_core::PersonRecord> for PersonRecordV1 {
    type Error = IpcErrorV1;
    fn try_from(x: story_core::PersonRecord) -> Result<Self, Self::Error> {
        Ok(Self {
            id: x.id,
            kind: decode(x.kind)?,
            name: x.name,
            card_json: x.card_json,
            meta_json: x.meta_json,
            deleted_at_ms: x.deleted_at_ms.map(|n| n.to_string()),
            created_at_ms: x.created_at_ms.to_string(),
            updated_at_ms: x.updated_at_ms.to_string(),
        })
    }
}
impl TryFrom<story_core::StoryClockSnapshot> for StoryClockSnapshotV1 {
    type Error = IpcErrorV1;
    fn try_from(x: story_core::StoryClockSnapshot) -> Result<Self, Self::Error> {
        Ok(Self {
            story_id: x.story_id,
            driver: decode(x.driver)?,
            stored_clock_at_ms: x.stored_clock_at_ms.to_string(),
            effective_clock_at_ms: x.effective_clock_at_ms.to_string(),
            anchor_real_at_ms: x.anchor_real_at_ms.map(|n| n.to_string()),
            paused: x.paused,
            story_cap_hours: x.story_cap_hours,
            cap_exceeded: x.cap_exceeded,
        })
    }
}
impl TryFrom<story_core::StoryRecord> for StoryRecordV1 {
    type Error = IpcErrorV1;
    fn try_from(x: story_core::StoryRecord) -> Result<Self, Self::Error> {
        let meta_json = story_core::shown_story_meta(&x.meta_json, x.persona_id.as_deref());
        Ok(Self {
            id: x.id,
            title: x.title,
            parent_id: x.parent_id,
            fork_seq: x.fork_seq.map(|n| n.to_string()),
            fork_revision: x.fork_revision.map(|n| n.to_string()),
            persona_id: x.persona_id,
            clock: x.clock.try_into()?,
            cache_epoch: x.cache_epoch.to_string(),
            meta_json,
            deleted_at_ms: x.deleted_at_ms.map(|n| n.to_string()),
            purged: x.purged,
            created_at_ms: x.created_at_ms.to_string(),
            updated_at_ms: x.updated_at_ms.to_string(),
            visibility_epoch: None,
            restore_generation: None,
        })
    }
}
impl TryFrom<story_core::EventRecord> for EventRecordV1 {
    type Error = IpcErrorV1;
    fn try_from(x: story_core::EventRecord) -> Result<Self, Self::Error> {
        Ok(Self {
            story_id: x.story_id,
            owner_story_id: x.owner_story_id,
            seq: x.seq.to_string(),
            uid: x.uid,
            origin_uid: x.origin_uid,
            at_ms: x.at_ms.to_string(),
            real_at_ms: x.real_at_ms.to_string(),
            channel: x.channel,
            kind: x.kind,
            actor_id: x.actor_id,
            actor_name: x.actor_name,
            place: x.place,
            body: x.body,
            audience_ids: x.audience_ids,
            meta_json: story_core::shown_event_meta(&x.meta_json),
            deleted: x.deleted,
            purged: x.purged,
            rev: x.rev.to_string(),
        })
    }
}
impl TryFrom<story_core::StoryTimeline> for StoryTimelineV1 {
    type Error = IpcErrorV1;
    fn try_from(x: story_core::StoryTimeline) -> Result<Self, Self::Error> {
        Ok(Self {
            story: x.story.try_into()?,
            database_id: x.database_id,
            revision: x.revision.to_string(),
            events: x.events.into_iter().map(TryInto::try_into).collect::<Result<_, _>>()?,
        })
    }
}
impl TryFrom<memory_core::ShortTermNote> for ShortTermNoteV1 {
    type Error = IpcErrorV1;
    fn try_from(x: memory_core::ShortTermNote) -> Result<Self, Self::Error> {
        Ok(Self {
            id: x.id,
            story_id: x.story_id,
            kind: decode(x.kind)?,
            note_key: x.note_key,
            body: x.body,
            status: decode(x.status)?,
            pinned: x.pinned,
            user_override: x.user_override,
            suppressed: x.suppressed,
            origin_seq: x.origin_seq.to_string(),
            created_rev: x.created_rev.to_string(),
            witness_ids: x.witness_ids,
        })
    }
}
impl TryFrom<memory_core::WorldFact> for WorldFactV1 {
    type Error = IpcErrorV1;
    fn try_from(x: memory_core::WorldFact) -> Result<Self, Self::Error> {
        Ok(Self {
            id: x.id,
            story_id: x.story_id,
            kind: decode(x.kind)?,
            fact_key: x.fact_key,
            title: x.title,
            status: decode(x.status)?,
            detail: x.detail,
            origin_seq: x.origin_seq.to_string(),
            created_rev: x.created_rev.to_string(),
            story_date: x.story_date,
            volatile: x.volatile,
            pinned: x.pinned,
            user_override: x.user_override,
            suppressed: x.suppressed,
            witness_ids: x.witness_ids,
        })
    }
}
impl TryFrom<memory_core::CharacterBelief> for CharacterBeliefV1 {
    type Error = IpcErrorV1;
    fn try_from(x: memory_core::CharacterBelief) -> Result<Self, Self::Error> {
        Ok(Self {
            id: x.id,
            story_id: x.story_id,
            owner_id: x.owner_id,
            topic_key: x.topic_key,
            value: x.value,
            detail: x.detail,
            source_kind: decode(x.source_kind)?,
            origin_fact_id: x.origin_fact_id,
            origin_seq: x.origin_seq.to_string(),
            created_rev: x.created_rev.to_string(),
            is_private: x.is_private,
            status: decode(x.status)?,
            pinned: x.pinned,
            user_override: x.user_override,
            suppressed: x.suppressed,
        })
    }
}
impl TryFrom<memory_core::CharacterMemory> for CharacterMemoryV1 {
    type Error = IpcErrorV1;
    fn try_from(x: memory_core::CharacterMemory) -> Result<Self, Self::Error> {
        Ok(Self {
            id: x.id,
            story_id: x.story_id,
            owner_id: x.owner_id,
            topic_key: x.topic_key,
            summary: x.summary,
            emotion: x.emotion,
            tension: x.tension,
            origin_seq: x.origin_seq.to_string(),
            created_rev: x.created_rev.to_string(),
            story_date: x.story_date,
            is_private: x.is_private,
            status: decode(x.status)?,
            pinned: x.pinned,
            user_override: x.user_override,
            suppressed: x.suppressed,
        })
    }
}
impl TryFrom<memory_core::SharedBeliefProjection> for SharedBeliefProjectionV1 {
    type Error = IpcErrorV1;
    fn try_from(x: memory_core::SharedBeliefProjection) -> Result<Self, Self::Error> {
        Ok(Self {
            topic_key: x.topic_key,
            value: x.value,
            speaker_ids: x.speaker_ids,
        })
    }
}
impl From<provider_core::ProviderApiKey> for ProviderApiKeyV1 {
    fn from(x: provider_core::ProviderApiKey) -> Self {
        Self {
            id: x.id,
            profile_id: x.profile_id,
            label: x.label,
            is_active: x.is_active,
            sort_order: i32::try_from(x.sort_order).unwrap_or(i32::MAX),
            created_at_ms: x.created_at_ms.to_string(),
            updated_at_ms: x.updated_at_ms.to_string(),
        }
    }
}
impl TryFrom<provider_core::ProviderProfile> for ProviderProfileV1 {
    type Error = IpcErrorV1;
    fn try_from(x: provider_core::ProviderProfile) -> Result<Self, Self::Error> {
        Ok(Self {
            id: x.id,
            name: x.name,
            provider_kind: decode(x.provider_kind)?,
            base_url: x.base_url,
            default_model: x.default_model,
            has_secret: x.has_secret,
            max_context_tokens: x.max_context_tokens,
            max_output_tokens: x.max_output_tokens,
            enabled: x.enabled,
            created_at_ms: x.created_at_ms.to_string(),
            updated_at_ms: x.updated_at_ms.to_string(),
            api_keys: x.api_keys.into_iter().map(Into::into).collect(),
            active_key_id: x.active_key_id,
        })
    }
}
impl TryFrom<provider_core::BudgetPolicy> for BudgetPolicyV1 {
    type Error = IpcErrorV1;
    fn try_from(x: provider_core::BudgetPolicy) -> Result<Self, Self::Error> {
        Ok(Self {
            daily_limit_microusd: x.daily_limit_microusd.map(|n| n.to_string()),
            monthly_limit_microusd: x.monthly_limit_microusd.map(|n| n.to_string()),
            updated_at_ms: x.updated_at_ms.to_string(),
        })
    }
}
impl TryFrom<provider_core::BudgetSnapshot> for BudgetSnapshotV1 {
    type Error = IpcErrorV1;
    fn try_from(x: provider_core::BudgetSnapshot) -> Result<Self, Self::Error> {
        Ok(Self {
            policy: x.policy.try_into()?,
            daily_spent_microusd: x.daily_spent_microusd.to_string(),
            monthly_spent_microusd: x.monthly_spent_microusd.to_string(),
            reserved_microusd: x.reserved_microusd.to_string(),
            unresolved_count: x.unresolved_count,
        })
    }
}
impl TryFrom<provider_core::ContextPlanResult> for ContextPlanResultV1 {
    type Error = IpcErrorV1;
    fn try_from(x: provider_core::ContextPlanResult) -> Result<Self, Self::Error> {
        Ok(Self {
            available_tokens: x.available_tokens,
            mandatory_tokens: x.mandatory_tokens,
            bucket1_used_tokens: x.bucket1_used_tokens,
            bucket2_dynamic_budget: x.bucket2_dynamic_budget,
            bucket3_zone1_summary_budget: x.bucket3_zone1_summary_budget,
            bucket4_zone1_history_budget: x.bucket4_zone1_history_budget,
            total_allocated_tokens: x.total_allocated_tokens,
        })
    }
}
