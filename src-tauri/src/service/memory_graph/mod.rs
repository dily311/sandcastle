//! 구조화 기억 그래프 코어 서비스 (5-P-1, ADR-042).
//!
//! - 별도 코어 플러그인 `memory_graph`(기본 꺼짐, `memory`·`summary`와 무종속).
//! - 그래프 본체는 `app.db`(`1004_memory.sql`, 1차 백업 포함·동기화 제외),
//!   파생 벡터 캐시는 기존 `memory.db`(v2 `vectors.role`·`node_vectors`)와 공용.
//! - `rev`는 내용·`MemoryType`·`MemorySubjectType`·수명주기·승격·잠금·핀 변경에만 올라가는 의미적 버전이며,
//!   `reinforce`·회상 통계·캔버스 좌표·`source_stale`은 `rev`를 올리지 않는다.

pub mod branch;
pub mod extract;
pub mod extract_game;
pub mod extract_sns;
pub mod hooks;
pub mod lang_rules;
pub mod quotes;
pub mod recall;
pub mod repo;
pub mod sources;
pub mod state;
pub mod static_block;
pub mod summarize;
pub mod sync_index;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename = "MemoryGraphScope")]
pub enum MemoryScope {
    #[serde(rename = "chat")]
    Chat,
    #[serde(rename = "phone.msg")]
    PhoneMsg,
    #[serde(rename = "phone.sns")]
    PhoneSns,
    #[serde(rename = "game")]
    Game,
}

impl MemoryScope {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::PhoneMsg => "phone.msg",
            Self::PhoneSns => "phone.sns",
            Self::Game => "game",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "chat" => Some(Self::Chat),
            "phone.msg" => Some(Self::PhoneMsg),
            "phone.sns" => Some(Self::PhoneSns),
            "game" => Some(Self::Game),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum MemoryFrame {
    Story,
    Real,
}

impl MemoryFrame {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Story => "story",
            Self::Real => "real",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "story" => Some(Self::Story),
            "real" => Some(Self::Real),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum MemoryType {
    Fact,
    Event,
    Relationship,
    Preference,
    Promise,
    Summary,
}

impl MemoryType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fact => "fact",
            Self::Event => "event",
            Self::Relationship => "relationship",
            Self::Preference => "preference",
            Self::Promise => "promise",
            Self::Summary => "summary",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "fact" => Some(Self::Fact),
            "event" => Some(Self::Event),
            "relationship" => Some(Self::Relationship),
            "preference" => Some(Self::Preference),
            "promise" => Some(Self::Promise),
            "summary" => Some(Self::Summary),
            _ => None,
        }
    }
}

/// 기억의 주된 대상 분류 (`MemoryType`과 별도 축, 검색 facet 메타데이터 전용 — 임베딩 본문에는 삽입하지 않는다).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum MemorySubjectType {
    Person,
    Event,
    Item,
    Place,
    Group,
    Concept,
    #[default]
    Unknown,
}

impl MemorySubjectType {
    pub const ALL: [Self; 7] = [Self::Person, Self::Event, Self::Item, Self::Place, Self::Group, Self::Concept, Self::Unknown];

    /// 신선도가 깎이는 빠르기 배수 (M86). 사람·장소·집단·개념은 오래 가고, 물건은 중간, 사건은 기본
    pub const fn decay_factor(self) -> f64 {
        match self {
            Self::Person | Self::Place | Self::Group | Self::Concept => 0.5,
            Self::Item => 0.75,
            Self::Event | Self::Unknown => 1.0,
        }
    }

    /// 기억 줄 앞에 붙는 주제 표시 (M86, 사건·모름은 없음)
    pub const fn line_tag(self) -> Option<&'static str> {
        match self {
            Self::Person => Some("person"),
            Self::Place => Some("place"),
            Self::Item => Some("item"),
            Self::Group => Some("group"),
            Self::Concept => Some("concept"),
            Self::Event | Self::Unknown => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::Event => "event",
            Self::Item => "item",
            Self::Place => "place",
            Self::Group => "group",
            Self::Concept => "concept",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "person" => Some(Self::Person),
            "event" => Some(Self::Event),
            "item" => Some(Self::Item),
            "place" => Some(Self::Place),
            "group" => Some(Self::Group),
            "concept" => Some(Self::Concept),
            "unknown" => Some(Self::Unknown),
            _ => None,
        }
    }

    /// 모델 출력·외부 입력을 정규화한다. 불확실하거나 허용되지 않은 값은 기억 자체를 버리지 않고 `Unknown`으로 수용한다.
    pub fn parse_or_unknown(s: Option<&str>) -> Self {
        s.and_then(|v| Self::parse(v.trim())).unwrap_or(Self::Unknown)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum NodeLifecycle {
    Active,
    Superseded,
    Tombstoned,
}

impl NodeLifecycle {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Superseded => "superseded",
            Self::Tombstoned => "tombstoned",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "active" => Some(Self::Active),
            "superseded" => Some(Self::Superseded),
            "tombstoned" => Some(Self::Tombstoned),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum PromotionState {
    Local,
    Candidate,
    Shared,
    Demoted,
}

impl PromotionState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Candidate => "candidate",
            Self::Shared => "shared",
            Self::Demoted => "demoted",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "local" => Some(Self::Local),
            "candidate" => Some(Self::Candidate),
            "shared" => Some(Self::Shared),
            "demoted" => Some(Self::Demoted),
            _ => None,
        }
    }
}

/// LLM이 보정되지 않은 0~1 실수 대신 enum으로 출력하고 코드에서 고정 수치로 매핑한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ConfidenceLevel {
    User,
    Explicit,
    Implied,
    Inferred,
}

impl ConfidenceLevel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Explicit => "explicit",
            Self::Implied => "implied",
            Self::Inferred => "inferred",
        }
    }

    pub const fn score(self) -> f64 {
        match self {
            Self::User => 1.0,
            Self::Explicit => 0.85,
            Self::Implied => 0.60,
            Self::Inferred => 0.40,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "user" => Some(Self::User),
            "explicit" => Some(Self::Explicit),
            "implied" => Some(Self::Implied),
            "inferred" => Some(Self::Inferred),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum NodeOrigin {
    Auto,
    User,
}

impl NodeOrigin {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::User => "user",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "auto" => Some(Self::Auto),
            "user" => Some(Self::User),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    Related,
    Cause,
    Contradicts,
    Updates,
    UserLinked,
}

impl EdgeKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Related => "related",
            Self::Cause => "cause",
            Self::Contradicts => "contradicts",
            Self::Updates => "updates",
            Self::UserLinked => "user_linked",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "related" => Some(Self::Related),
            "cause" => Some(Self::Cause),
            "contradicts" => Some(Self::Contradicts),
            "updates" => Some(Self::Updates),
            "user_linked" => Some(Self::UserLinked),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename = "MemoryProposalKind", rename_all = "snake_case")]
pub enum ProposalKind {
    Updates,
    Contradicts,
}

impl ProposalKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Updates => "updates",
            Self::Contradicts => "contradicts",
        }
    }

    pub const fn to_edge_kind(self) -> EdgeKind {
        match self {
            Self::Updates => EdgeKind::Updates,
            Self::Contradicts => EdgeKind::Contradicts,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "updates" => Some(Self::Updates),
            "contradicts" => Some(Self::Contradicts),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ProposalStatus {
    Pending,
    Accepted,
    Rejected,
    Stale,
}

impl ProposalStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
            Self::Stale => "stale",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pending" => Some(Self::Pending),
            "accepted" => Some(Self::Accepted),
            "rejected" => Some(Self::Rejected),
            "stale" => Some(Self::Stale),
            _ => None,
        }
    }
}

/// Tombstone 생성 사유 (SQL CHECK enum과 1:1 일치 — 오타로 사용자 삭제가 부활하는 사고를 막는다)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum TombstoneReason {
    UserDelete,
    SourceDeletedAuto,
    GameRollback,
}

impl TombstoneReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UserDelete => "user_delete",
            Self::SourceDeletedAuto => "source_deleted_auto",
            Self::GameRollback => "game_rollback",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "user_delete" => Some(Self::UserDelete),
            "source_deleted_auto" => Some(Self::SourceDeletedAuto),
            "game_rollback" => Some(Self::GameRollback),
            _ => None,
        }
    }
}

/// `dedupe_key`가 있는 `active` 노드를 복원할 때 동일 키의 다른 활성 노드가 이미 존재하면 적용할 정책
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum RestoreConflictPolicy {
    /// 충돌 에러(DedupeConflict)를 반환해 사용자가 선택하게 한다
    RejectWithConflict,
    /// 기존 활성 노드를 superseded(by = 복원 노드)로 전이하고 복원한다
    ReplaceExisting,
}

/// 모델·언어별 임베딩 유사도 임계값 프로필 (고정 상수 남용 방지, Step 2~3에서 사용)
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddingThresholds {
    /// 동적 회상 관련성 절대 하한
    pub abs_floor: f32,
    /// 로컬 소형 모델 규칙 reinforce 최소 유사도
    pub local_reinforce_min: f32,
    /// 로컬 소형 모델 related 엣지 연결 최소 유사도
    pub related_min: f32,
    /// Tombstone 의미 차단 최소 유사도 (거짓 양성 방지를 위해 보수적으로 높게 유지)
    pub tombstone_block_min: f32,
}

impl Default for EmbeddingThresholds {
    fn default() -> Self {
        Self {
            abs_floor: 0.35,
            local_reinforce_min: 0.93,
            related_min: 0.80,
            tombstone_block_min: 0.94,
        }
    }
}

/// 다형 원본 참조 (`memory_node_sources`의 종류별 필수/미사용 컬럼 제약과 일치)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceRef {
    Message {
        #[serde(rename = "conversationId")]
        conversation_id: String,
        id: String,
        seq: i64,
        #[serde(rename = "contentHash")]
        content_hash: String,
    },
    SnsPost {
        id: String,
        #[serde(rename = "contentHash")]
        content_hash: String,
    },
    SnsComment {
        #[serde(rename = "postId")]
        post_id: String,
        id: String,
        #[serde(rename = "contentHash")]
        content_hash: String,
    },
    GameJournal {
        #[serde(rename = "sessionId")]
        session_id: String,
        seq: i64,
        #[serde(rename = "contentHash")]
        content_hash: String,
    },
}

impl SourceRef {
    pub fn db_parts(&self) -> (&'static str, &str, &str, Option<i64>, &str) {
        match self {
            Self::Message {
                conversation_id,
                id,
                seq,
                content_hash,
            } => ("message", conversation_id.as_str(), id.as_str(), Some(*seq), content_hash.as_str()),
            Self::SnsPost { id, content_hash } => ("sns_post", "", id.as_str(), None, content_hash.as_str()),
            Self::SnsComment { post_id, id, content_hash } => ("sns_comment", post_id.as_str(), id.as_str(), None, content_hash.as_str()),
            Self::GameJournal { session_id, seq, content_hash } => ("game_journal", session_id.as_str(), "", Some(*seq), content_hash.as_str()),
        }
    }

    pub fn from_db_parts(kind: &str, container_id: String, source_id: String, source_seq: Option<i64>, content_hash: String) -> Option<Self> {
        match kind {
            "message" => Some(Self::Message {
                conversation_id: container_id,
                id: source_id,
                seq: source_seq?,
                content_hash,
            }),
            "sns_post" => Some(Self::SnsPost { id: source_id, content_hash }),
            "sns_comment" => Some(Self::SnsComment {
                post_id: container_id,
                id: source_id,
                content_hash,
            }),
            "game_journal" => Some(Self::GameJournal {
                session_id: container_id,
                seq: source_seq?,
                content_hash,
            }),
            _ => None,
        }
    }
}

/// 기억의 진행 상태 (M71): 사건·약속 등이 아직 진행 중인가, 끝났는가
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum EventStatus {
    Ongoing,
    Done,
}

impl EventStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ongoing => "ongoing",
            Self::Done => "done",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "ongoing" => Some(Self::Ongoing),
            "done" => Some(Self::Done),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryNode {
    pub id: String,
    pub character_id: String,
    pub persona_id: String,
    pub conversation_id: Option<String>,
    pub game_session_id: Option<String>,
    pub origin_scope: MemoryScope,
    pub frame: MemoryFrame,
    pub dedupe_key: Option<String>,
    pub lifecycle: NodeLifecycle,
    pub superseded_by: Option<String>,
    pub promotion: PromotionState,
    pub source_stale: bool,
    #[serde(rename = "type")]
    pub node_type: MemoryType,
    pub subject_type: MemorySubjectType,
    pub content: String,
    pub keywords: Vec<String>,
    pub source_refs: Vec<SourceRef>,
    pub created_source_seq: Option<i64>,
    pub importance: f64,
    pub confidence_level: ConfidenceLevel,
    pub confidence: f64,
    pub reinforce_count: i64,
    pub valid_from_real: Option<i64>,
    pub valid_until_real: Option<i64>,
    pub valid_from_story: Option<String>,
    pub valid_until_story: Option<String>,
    pub expires_at_real: Option<i64>,
    /// 턴 기준 시작·끝·만료 (M75): 기억이 속한 대화의 메시지 seq (게임은 세션 진행 seq). 이야기 기억의 시간은 이것으로 잰다
    pub valid_from_seq: Option<i64>,
    pub valid_until_seq: Option<i64>,
    pub expires_at_seq: Option<i64>,
    /// 진행 중·끝남 (M71, 없으면 상태 없음)
    pub event_status: Option<EventStatus>,
    pub decay: f64,
    pub pinned: bool,
    pub locked: bool,
    pub origin: NodeOrigin,
    pub rev: i64,
    pub prev_content: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_recalled_at: Option<i64>,
    pub recall_count: i64,
    pub canvas_x: Option<f64>,
    pub canvas_y: Option<f64>,
    pub origin_node_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryEdge {
    pub id: String,
    pub from_id: String,
    pub to_id: String,
    pub kind: EdgeKind,
    pub weight: f64,
    pub origin: NodeOrigin,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryProposal {
    pub id: String,
    pub target_node_id: String,
    pub target_rev: i64,
    pub kind: ProposalKind,
    pub proposed_content: String,
    pub proposed_subject_type: Option<MemorySubjectType>,
    pub proposed_keywords: Vec<String>,
    pub confidence_level: ConfidenceLevel,
    pub source_refs: Vec<SourceRef>,
    pub status: ProposalStatus,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryTombstone {
    pub id: String,
    pub node_id: String,
    pub character_id: String,
    pub persona_id: String,
    pub dedupe_key: Option<String>,
    pub prev_lifecycle: NodeLifecycle,
    pub prev_superseded_by: Option<String>,
    pub prev_valid_until_real: Option<i64>,
    pub prev_valid_until_story: Option<String>,
    pub prev_rev: i64,
    pub content_hash: String,
    pub content_preview: String,
    pub reason: TombstoneReason,
    pub active: bool,
    pub restored_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExtractCursor {
    pub scope: MemoryScope,
    pub owner_key: String,
    pub timeline_epoch: i64,
    pub last_extracted_seq: i64,
    pub last_extracted_id: Option<String>,
    pub last_extracted_at: i64,
    pub updated_at: i64,
}

/// 정규화(앞뒤·연속 공백 축약 + 소문자) SHA-256 16진수 해시
pub fn normalized_content_hash(content: &str) -> String {
    let normalized = content.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let mut hasher = Sha256::new();
    hasher.update(normalized.as_bytes());
    hasher.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum RevisionEventKind {
    Created,
    Edited,
    Superseded,
    Tombstoned,
    Restored,
    Promoted,
    Demoted,
    Reverted,
    ClonedForBranch,
    BaselineBackfill,
}

impl RevisionEventKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Edited => "edited",
            Self::Superseded => "superseded",
            Self::Tombstoned => "tombstoned",
            Self::Restored => "restored",
            Self::Promoted => "promoted",
            Self::Demoted => "demoted",
            Self::Reverted => "reverted",
            Self::ClonedForBranch => "cloned_for_branch",
            Self::BaselineBackfill => "baseline_backfill",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "created" => Some(Self::Created),
            "edited" => Some(Self::Edited),
            "superseded" => Some(Self::Superseded),
            "tombstoned" => Some(Self::Tombstoned),
            "restored" => Some(Self::Restored),
            "promoted" => Some(Self::Promoted),
            "demoted" => Some(Self::Demoted),
            "reverted" => Some(Self::Reverted),
            "cloned_for_branch" => Some(Self::ClonedForBranch),
            "baseline_backfill" => Some(Self::BaselineBackfill),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum RevisionActor {
    User,
    Auto,
    System,
}

impl RevisionActor {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Auto => "auto",
            Self::System => "system",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "user" => Some(Self::User),
            "auto" => Some(Self::Auto),
            "system" => Some(Self::System),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryNodeRevision {
    pub id: String,
    pub node_id: String,
    pub rev: i64,
    pub event_kind: RevisionEventKind,
    pub actor: RevisionActor,
    pub source_scope: MemoryScope,
    pub source_container_id: String,
    pub timeline_epoch: i64,
    pub rolled_back: bool,
    pub source_seq: Option<i64>,
    pub before_json: Option<String>,
    pub after_json: String,
    pub reason: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum OutboxOp {
    Upsert,
    MarkTombstone,
    MarkNode,
    Delete,
}

impl OutboxOp {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Upsert => "upsert",
            Self::MarkTombstone => "mark_tombstone",
            Self::MarkNode => "mark_node",
            Self::Delete => "delete",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "upsert" => Some(Self::Upsert),
            "mark_tombstone" => Some(Self::MarkTombstone),
            "mark_node" => Some(Self::MarkNode),
            "delete" => Some(Self::Delete),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct OutboxEntry {
    pub id: i64,
    pub node_id: String,
    pub op: OutboxOp,
    pub content_hash: Option<String>,
    pub status: String,
    pub attempts: i64,
    pub last_error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BranchCloneReport {
    pub cloned_nodes: u32,
    pub cloned_shared_external: u32,
    pub cloned_edges: u32,
    pub remapped_sources: u32,
    pub cursor_seq: i64,
}

/// Outbox 벡터 색인 배치 처리 결과 (5-P-7)
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct OutboxIndexReport {
    pub metadata_processed: u32,
    pub cache_hits: u32,
    pub embedded: u32,
    pub skipped_deleted: u32,
    pub failed: u32,
}

/// 노드 임베딩 표준 텍스트 (`content` + 정규화·정렬된 `keywords`).
/// 키워드 편집 시에도 해시와 벡터가 함께 갱신되도록 본문과 키워드를 결합한다.
pub fn node_embed_text(content: &str, keywords: &[String]) -> String {
    let body = content.trim();
    let mut kws: Vec<&str> = keywords.iter().map(|k| k.trim()).filter(|k| !k.is_empty()).collect();
    kws.sort_unstable();
    kws.dedup();
    if kws.is_empty() {
        body.to_string()
    } else {
        format!("{body}\nKeywords: {}", kws.join(", "))
    }
}

/// `node_embed_text`의 SHA-256 정규화 해시 (Outbox 및 `memory.db.vectors` 공용 키)
pub fn node_embed_hash(content: &str, keywords: &[String]) -> String {
    normalized_content_hash(&node_embed_text(content, keywords))
}

/// 기억의 시간을 재는 시계 (M75): 이야기 기억은 그 기억이 속한 대화(게임은 세션)의 지금 턴(seq)으로,
/// 현실 일정(frame = real)과 턴이 없는 기억(SNS)은 현실 시각으로 잰다.
#[derive(Debug, Clone, Default)]
pub struct MemoryClock {
    pub now_ms: i64,
    heads: std::collections::HashMap<String, i64>,
}

/// 턴 하나가 지날 때마다 줄어드는 신선도 비율 (약 170턴에 절반)
pub const TURN_DECAY: f64 = 0.004;
/// 현실 하루마다 줄어드는 신선도 비율 (현실 일정·SNS)
pub const DAY_DECAY: f64 = 0.03;

impl MemoryClock {
    pub fn at(now_ms: i64) -> Self {
        Self {
            now_ms,
            heads: Default::default(),
        }
    }

    pub fn with_head(mut self, container_id: &str, seq: i64) -> Self {
        self.heads.insert(container_id.to_string(), seq);
        self
    }

    /// 기억들이 속한 대화·게임 세션의 지금 턴을 한 번에 읽는다
    pub async fn load(db: &sqlx::SqlitePool, nodes: &[MemoryNode], now_ms: i64) -> Self {
        let mut clock = Self::at(now_ms);
        let mut convs: Vec<&str> = nodes.iter().filter_map(|n| n.conversation_id.as_deref()).collect();
        convs.sort_unstable();
        convs.dedup();
        for chunk in convs.chunks(400) {
            let mut qb = sqlx::QueryBuilder::<sqlx::Sqlite>::new("SELECT conversation_id, MAX(seq) FROM messages WHERE conversation_id IN (");
            let mut sep = qb.separated(", ");
            for c in chunk {
                sep.push_bind(*c);
            }
            sep.push_unseparated(") GROUP BY conversation_id");
            if let Ok(rows) = qb.build_query_as::<(String, i64)>().fetch_all(db).await {
                clock.heads.extend(rows);
            }
        }
        let mut games: Vec<&str> = nodes
            .iter()
            .filter(|n| n.conversation_id.is_none())
            .filter_map(|n| n.game_session_id.as_deref())
            .collect();
        games.sort_unstable();
        games.dedup();
        for g in games {
            if let Ok(Some(h)) = sqlx::query_scalar::<_, i64>("SELECT head_seq FROM game_player_sessions WHERE id = ?")
                .bind(g)
                .fetch_optional(db)
                .await
            {
                clock.heads.insert(g.to_string(), h);
            }
        }
        clock
    }

    /// 이 기억이 속한 곳의 지금 턴
    pub fn head(&self, n: &MemoryNode) -> Option<i64> {
        n.conversation_id
            .as_deref()
            .or(n.game_session_id.as_deref())
            .and_then(|c| self.heads.get(c).copied())
    }

    /// 만료됐나 (턴 또는 현실 시각)
    pub fn expired(&self, n: &MemoryNode) -> bool {
        n.expires_at_seq.is_some_and(|e| self.head(n).is_some_and(|h| e <= h)) || n.expires_at_real.is_some_and(|e| e <= self.now_ms)
    }

    /// 이미 끝난 과거 사실인가 — 끝 턴(또는 현실 일정의 끝 시각)이 지났을 때만. 이야기 시각 라벨은 판단에 쓰지 않는다
    pub fn ended(&self, n: &MemoryNode) -> bool {
        n.valid_until_seq.is_some_and(|u| self.head(n).is_none_or(|h| u <= h)) || n.valid_until_real.is_some_and(|u| u <= self.now_ms)
    }

    /// 지금 턴 - 그 턴 (지금 턴을 모르면 None)
    pub fn turns_since(&self, n: &MemoryNode, seq: i64) -> Option<i64> {
        self.head(n).map(|h| (h - seq).max(0))
    }

    /// 신선도 (1 → 0): 이야기 기억은 시작 턴부터 지난 턴 수로, 현실 일정·턴이 없는 기억은 지난 날 수로
    pub fn recency(&self, n: &MemoryNode) -> f64 {
        if n.frame == MemoryFrame::Story {
            if let Some(turns) = n.valid_from_seq.or(n.created_source_seq).and_then(|s| self.turns_since(n, s)) {
                return (-TURN_DECAY * n.subject_type.decay_factor() * turns as f64).exp();
            }
        }
        let since = n.valid_from_real.unwrap_or(n.created_at);
        let days = ((self.now_ms - since).max(0) as f64) / 86_400_000.0;
        let rate = if n.decay > 0.0 { n.decay } else { DAY_DECAY * n.subject_type.decay_factor() };
        (-rate * days).exp()
    }
}

/// 사실의 유효 시간이 있으면 프롬프트 주입 줄에 시간 맥락을 덧붙인다 (M75: 이야기 기억은 "N턴 전", 현실 일정은 날짜).
/// 시스템 기록 시간(`created_at`/`updated_at`)과 사실 유효 시간을 혼동하지 않도록 과거/기간 사실을 명시한다.
pub fn format_node_line_with_validity(node: &MemoryNode, clock: &MemoryClock) -> String {
    // 주제 표시 (M86): 사람·장소·물건 등이 무엇에 대한 기억인지 모델이 바로 알게
    let body_owned = match node.subject_type.line_tag() {
        Some(tag) => format!("({tag}) {}", node.content.trim()),
        None => node.content.trim().to_string(),
    };
    let body = body_owned.as_str();
    let ended = clock.ended(node);
    let label = |s: Option<&str>| s.map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    // 현실 날짜는 현실 일정(frame=real)과 턴이 없는 SNS 기억에만 (M79). 이야기 기억에 기록 날짜를 붙이면
    // 모델이 오늘 날짜와 비교해 지난 일을 모두 "어제"로 여긴다 — 턴 정보가 없으면 시각 표시를 하지 않는다
    let real_time = node.frame == MemoryFrame::Real || node.origin_scope == MemoryScope::PhoneSns;
    let date = |ms: Option<i64>| {
        ms.filter(|_| real_time)
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map(|t| t.format("%Y-%m-%d").to_string())
    };
    let ago = |seq: Option<i64>| {
        seq.and_then(|s| clock.turns_since(node, s)).map(|d| match d {
            // 메시지 순서이지 날짜 경과가 아님을 분명히 (M80): "turns ago"는 모델이 날짜 흐름("어제")으로 읽곤 했다
            0 => "the latest message".to_string(),
            1 => "1 message earlier".to_string(),
            d => format!("{d} messages earlier"),
        })
    };
    // 시작·끝 표시: 이야기 시각 라벨 > 턴 > 현실 날짜
    let from = label(node.valid_from_story.as_deref())
        .or_else(|| ago(node.valid_from_seq))
        .or_else(|| date(node.valid_from_real));
    let until = label(node.valid_until_story.as_deref())
        .or_else(|| ago(node.valid_until_seq))
        .or_else(|| date(node.valid_until_real));

    // 진행 상태가 있으면 (M71): [Ongoing: since …] / [Done: … ~ …]
    if let Some(status) = node.event_status {
        let tag = if status == EventStatus::Done || ended {
            match (from, until) {
                (Some(f), Some(u)) if f != u => format!("Done: {f} ~ {u}"),
                (Some(f), _) => format!("Done: {f}"),
                (None, Some(u)) => format!("Done: until {u}"),
                (None, None) => "Done".to_string(),
            }
        } else {
            match from {
                Some(f) => format!("Ongoing: since {f}"),
                None => "Ongoing".to_string(),
            }
        };
        return format!("- [{tag}] {body}\n");
    }

    if ended {
        return match (from, until) {
            (Some(f), Some(u)) if f != u => format!("- [Past fact: {f} ~ {u}] {body}\n"),
            (_, Some(u)) => format!("- [Past fact: until {u}] {body}\n"),
            (Some(f), None) => format!("- [Past fact: from {f}] {body}\n"),
            (None, None) => format!("- [Past fact] {body}\n"),
        };
    }
    // 아직 유효한 사실: 이야기 시각 라벨이 있을 때만 붙인다
    match (label(node.valid_from_story.as_deref()), label(node.valid_until_story.as_deref())) {
        (Some(f), Some(u)) => format!("- [{f} ~ {u}] {body}\n"),
        (Some(f), None) => format!("- [from {f}] {body}\n"),
        (None, Some(u)) => format!("- [until {u}] {body}\n"),
        (None, None) => format!("- {body}\n"),
    }
}
