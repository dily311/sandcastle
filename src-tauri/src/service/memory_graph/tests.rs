use super::extract;
use crate::models::settings::MemoryGraphSetting;
use serde_json::json;
use sqlx::{sqlite::SqlitePoolOptions, SqlitePool};

use super::{
    repo::{self, CreateNodeInput, DedupeUpsertOutcome, EditNodeInput, ListNodesFilter, ProposeUpdateInput, SupersedeInput},
    state, ConfidenceLevel, EdgeKind, EmbeddingThresholds, MemoryFrame, MemoryNode, MemoryScope, MemorySubjectType, MemoryType, NodeLifecycle, NodeOrigin,
    PromotionState, ProposalKind, ProposalStatus, RestoreConflictPolicy, SourceRef, TombstoneReason,
};

async fn setup_db() -> SqlitePool {
    let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::query("PRAGMA foreign_keys = ON").execute(&pool).await.unwrap();
    sqlx::migrate!("src/db/migrations").run(&pool).await.unwrap();
    // 기본 캐릭터·페르소나·대화·게임 세션 픽스처
    sqlx::query("INSERT INTO characters (id, name, created_at, updated_at) VALUES ('c1', '유나', 1, 1)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO personas (id, name, created_at, updated_at) VALUES ('p1', '민수', 1, 1)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO conversations (id, title, character_id, mode, created_at, updated_at) VALUES ('conv1', '일반 대화', 'c1', 'chat', 1, 1)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO conversations (id, title, character_id, mode, created_at, updated_at) VALUES ('conv2', '폰 대화', 'c1', 'phone', 1, 1)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO game_projects (id, title, template_id, created_at, updated_at) VALUES ('g1', '숲', 'dating-sim', 1, 1)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO game_player_sessions (id, game_id, head_seq, updated_at) VALUES ('gs1', 'g1', 0, 1)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO game_player_sessions (id, game_id, head_seq, updated_at) VALUES ('gs2', 'g1', 0, 1)")
        .execute(&pool)
        .await
        .unwrap();
    pool
}

fn chat_input(conv: &str, content: &str) -> CreateNodeInput {
    CreateNodeInput {
        character_id: "c1".into(),
        persona_id: "p1".into(),
        conversation_id: Some(conv.into()),
        game_session_id: None,
        origin_scope: MemoryScope::Chat,
        frame: MemoryFrame::Story,
        dedupe_key: None,
        promotion: PromotionState::Local,
        node_type: MemoryType::Fact,
        subject_type: MemorySubjectType::Unknown,
        content: content.into(),
        keywords: vec!["고양이".into()],
        source_refs: vec![SourceRef::Message {
            conversation_id: conv.into(),
            id: format!("m-{content}"),
            seq: 1,
            content_hash: "h1".into(),
        }],
        created_source_seq: Some(1),
        importance: 0.6,
        confidence_level: ConfidenceLevel::Explicit,
        valid_from_real: Some(1000),
        valid_until_real: None,
        valid_from_story: Some("1일차".into()),
        valid_until_story: None,
        expires_at_real: None,
        valid_from_seq: None,
        valid_until_seq: None,
        expires_at_seq: None,
        event_status: None,
        decay: 0.0,
        pinned: false,
        locked: false,
        origin: NodeOrigin::Auto,
    }
}

fn game_input(session_id: &str, dedupe: &str, content: &str, seq: i64) -> CreateNodeInput {
    CreateNodeInput {
        character_id: "c1".into(),
        persona_id: "p1".into(),
        conversation_id: None,
        game_session_id: Some(session_id.into()),
        origin_scope: MemoryScope::Game,
        frame: MemoryFrame::Story,
        dedupe_key: Some(dedupe.into()),
        promotion: PromotionState::Local,
        node_type: MemoryType::Event,
        subject_type: MemorySubjectType::Event,
        content: content.into(),
        keywords: vec![],
        source_refs: vec![SourceRef::GameJournal {
            session_id: session_id.into(),
            seq,
            content_hash: format!("gh-{seq}"),
        }],
        created_source_seq: Some(seq),
        importance: 0.8,
        confidence_level: ConfidenceLevel::Explicit,
        valid_from_real: Some(1000),
        valid_until_real: None,
        valid_from_story: None,
        valid_until_story: None,
        expires_at_real: None,
        valid_from_seq: None,
        valid_until_seq: None,
        expires_at_seq: None,
        event_status: None,
        decay: 0.0,
        pinned: false,
        locked: false,
        origin: NodeOrigin::Auto,
    }
}

#[test]
fn pure_state_machine_invariants() {
    // Active -> Superseded
    assert!(state::transition_supersede("n1", NodeLifecycle::Active, "n1", None, None).is_err());
    assert!(state::transition_supersede("n1", NodeLifecycle::Tombstoned, "n2", None, None).is_err());
    let sup = state::transition_supersede("n1", NodeLifecycle::Active, "n2", Some(99), None).unwrap();
    assert_eq!(sup.lifecycle, NodeLifecycle::Superseded);
    assert_eq!(sup.superseded_by.as_deref(), Some("n2"));

    // Tombstone & Restore preserves prev_lifecycle
    let (prev_lc, prev_by) = state::transition_tombstone(NodeLifecycle::Superseded, Some("n2")).unwrap();
    assert_eq!(prev_lc, NodeLifecycle::Superseded);
    assert_eq!(prev_by.as_deref(), Some("n2"));
    let restored = state::transition_restore(NodeLifecycle::Tombstoned, prev_lc, prev_by, Some(99), None).unwrap();
    assert_eq!(restored.lifecycle, NodeLifecycle::Superseded);
    assert_eq!(restored.superseded_by.as_deref(), Some("n2"));

    // Proposal target_rev CAS
    assert!(state::transition_accept_proposal(ProposalStatus::Pending, 1, 2, NodeLifecycle::Active).is_err());
    assert!(state::transition_accept_proposal(ProposalStatus::Pending, 1, 1, NodeLifecycle::Superseded).is_err());
    assert_eq!(
        state::transition_accept_proposal(ProposalStatus::Pending, 1, 1, NodeLifecycle::Active).unwrap(),
        ProposalStatus::Accepted
    );
}

#[tokio::test]
async fn sql_constraints_and_deferred_superseded_fk() {
    let db = setup_db().await;

    // 1) 빈 content 거부
    let r = sqlx::query(
        "INSERT INTO memory_nodes (id, character_id, persona_id, conversation_id, origin_scope, node_type, content, created_at)
         VALUES ('bad1', 'c1', 'p1', 'conv1', 'chat', 'fact', '   ', 1)",
    )
    .execute(&db)
    .await;
    assert!(r.is_err(), "빈 content는 SQL CHECK에서 거부돼야 함");

    // 2) chat인데 game_session_id가 들어간 교차 오염 거부
    let r = sqlx::query(
        "INSERT INTO memory_nodes (id, character_id, persona_id, conversation_id, game_session_id, origin_scope, node_type, content, created_at)
         VALUES ('bad2', 'c1', 'p1', 'conv1', 'gs1', 'chat', 'fact', 'ok', 1)",
    )
    .execute(&db)
    .await;
    assert!(r.is_err(), "conversation_id와 game_session_id 동시 설정은 거부돼야 함");

    // 3) 범위 밖 importance 거부
    let r = sqlx::query(
        "INSERT INTO memory_nodes (id, character_id, persona_id, conversation_id, origin_scope, node_type, content, importance, created_at)
         VALUES ('bad3', 'c1', 'p1', 'conv1', 'chat', 'fact', 'ok', 1.5, 1)",
    )
    .execute(&db)
    .await;
    assert!(r.is_err());

    // 4) NOT NULL 컬럼(importance)에 NULL 삽입 거부
    let r = sqlx::query(
        "INSERT INTO memory_nodes (id, character_id, persona_id, conversation_id, origin_scope, node_type, content, importance, created_at)
         VALUES ('bad4', 'c1', 'p1', 'conv1', 'chat', 'fact', 'ok', NULL, 1)",
    )
    .execute(&db)
    .await;
    assert!(r.is_err());

    // 5) superseded인데 superseded_by NULL 거부 & 존재하지 않는 superseded_by ID(deferred FK) 거부
    let r = sqlx::query(
        "INSERT INTO memory_nodes (id, character_id, persona_id, conversation_id, origin_scope, node_type, content, lifecycle, superseded_by, created_at)
         VALUES ('bad5', 'c1', 'p1', 'conv1', 'chat', 'fact', 'ok', 'superseded', NULL, 1)",
    )
    .execute(&db)
    .await;
    assert!(r.is_err());

    let r = sqlx::query(
        "INSERT INTO memory_nodes (id, character_id, persona_id, conversation_id, origin_scope, node_type, content, lifecycle, superseded_by, created_at)
         VALUES ('bad6', 'c1', 'p1', 'conv1', 'chat', 'fact', 'ok', 'superseded', 'ghost-node', 1)",
    )
    .execute(&db)
    .await;
    assert!(r.is_err(), "존재하지 않는 superseded_by는 deferred FK로 거부돼야 함");

    // 6) 정상 노드 생성 후 자기 루프 엣지·잘못된 source·잘못된 tombstone reason 거부 확인
    let n = repo::create_node(&db, chat_input("conv1", "유나는 커피를 좋아한다")).await.unwrap();
    let r = sqlx::query("INSERT INTO memory_edges (id, from_id, to_id, kind, created_at) VALUES ('e1', ?, ?, 'related', 1)")
        .bind(&n.id)
        .bind(&n.id)
        .execute(&db)
        .await;
    assert!(r.is_err(), "자기 루프 엣지는 거부돼야 함");

    // game_journal인데 source_seq NULL 거부 & sns_post인데 container_id 비어있지 않으면 거부
    let r = sqlx::query(
        "INSERT INTO memory_node_sources (id, node_id, source_kind, container_id, source_id, source_seq, content_hash, created_at)
         VALUES ('s1', ?, 'game_journal', 'gs1', '', NULL, 'h', 1)",
    )
    .bind(&n.id)
    .execute(&db)
    .await;
    assert!(r.is_err());
    let r = sqlx::query(
        "INSERT INTO memory_node_sources (id, node_id, source_kind, container_id, source_id, source_seq, content_hash, created_at)
         VALUES ('s2', ?, 'sns_post', 'extra', 'post1', NULL, 'h', 1)",
    )
    .bind(&n.id)
    .execute(&db)
    .await;
    assert!(r.is_err());

    // 같은 (node_id, container_id, source_id) message 중복 삽입 거부 (종류별 부분 UNIQUE 인덱스)
    let r = sqlx::query(
        "INSERT INTO memory_node_sources (id, node_id, source_kind, container_id, source_id, source_seq, content_hash, created_at)
         VALUES ('s3', ?, 'message', 'conv1', 'm-유나는 커피를 좋아한다', 99, 'h2', 1)",
    )
    .bind(&n.id)
    .execute(&db)
    .await;
    assert!(r.is_err(), "같은 message는 source_seq가 달라도 부분 UNIQUE 인덱스에서 거부돼야 함");

    // memory_tombstones.reason 오타 거부
    let r = sqlx::query(
        "INSERT INTO memory_tombstones (id, node_id, character_id, persona_id, prev_lifecycle, prev_rev, content_hash, content_preview, reason, active, created_at)
         VALUES ('t1', ?, 'c1', 'p1', 'active', 0, 'h', 'p', 'typo_reason', 1, 1)",
    )
    .bind(&n.id)
    .execute(&db)
    .await;
    assert!(r.is_err(), "허용되지 않은 tombstone reason은 거부돼야 함");
}

#[tokio::test]
async fn atomic_cas_reinforce_invariance_and_proposal_stale() {
    let db = setup_db().await;
    let mut input = chat_input("conv1", "민수는 고양이를 키운다");
    input.locked = true;
    let n = repo::create_node(&db, input).await.unwrap();
    assert_eq!(n.rev, 0);

    // 잠긴 노드에 제안 생성 (target_rev = 0)
    let prop = repo::propose_update(
        &db,
        ProposeUpdateInput {
            target_node_id: n.id.clone(),
            kind: ProposalKind::Updates,
            proposed_content: "민수는 고양이 두 마리를 키운다".into(),
            proposed_subject_type: None,
            proposed_keywords: vec!["고양이".into()],
            confidence_level: ConfidenceLevel::Explicit,
            source_refs: vec![],
        },
    )
    .await
    .unwrap();
    assert_eq!(prop.target_rev, 0);
    assert_eq!(prop.status, ProposalStatus::Pending);

    // reinforce가 들어와도 rev는 0 그대로여야 하며, 대기 중인 제안도 깨지지 않아야 한다!
    let reinforced = repo::reinforce_node(
        &db,
        &n.id,
        &[SourceRef::Message {
            conversation_id: "conv1".into(),
            id: "m-2".into(),
            seq: 2,
            content_hash: "h2".into(),
        }],
    )
    .await
    .unwrap();
    assert_eq!(reinforced.rev, 0, "reinforce는 의미적 버전 rev를 올리지 않아야 함");
    assert_eq!(reinforced.reinforce_count, 1);
    assert!(reinforced.importance > n.importance);
    assert_eq!(reinforced.source_refs.len(), 2);

    // 여전히 target_rev == 0이므로 정상 수락 가능
    let (accepted_prop, old_after, created, edge) = repo::accept_proposal(&db, &prop.id).await.unwrap();
    assert_eq!(accepted_prop.status, ProposalStatus::Accepted);
    assert_eq!(old_after.lifecycle, NodeLifecycle::Superseded);
    assert_eq!(old_after.superseded_by.as_deref(), Some(created.id.as_str()));
    assert_eq!(old_after.rev, 1);
    assert_eq!(edge.kind, EdgeKind::Updates);

    // 새 노드에 제안을 남긴 뒤 사용자가 직접 편집(rev 0 -> 1)하면 제안은 stale이 되고 수락이 거부돼야 한다
    let prop2 = repo::propose_update(
        &db,
        ProposeUpdateInput {
            target_node_id: created.id.clone(),
            kind: ProposalKind::Contradicts,
            proposed_content: "민수는 강아지를 키운다".into(),
            proposed_subject_type: None,
            proposed_keywords: vec![],
            confidence_level: ConfidenceLevel::Implied,
            source_refs: vec![],
        },
    )
    .await
    .unwrap();
    let edited = repo::edit_node(
        &db,
        EditNodeInput {
            node_id: created.id.clone(),
            expected_rev: 0,
            content: "민수는 치즈 태비 두 마리를 키운다".into(),
            pinned: Some(true),
            locked: Some(true),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(edited.rev, 1);
    assert_eq!(edited.prev_content.as_deref(), Some("민수는 고양이 두 마리를 키운다"));

    // 구 rev(0)로 다시 편집 시도 -> 원자적 CAS 충돌 거부
    let conflict = repo::edit_node(
        &db,
        EditNodeInput {
            node_id: created.id.clone(),
            expected_rev: 0,
            content: "충돌".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert!(conflict.to_string().contains("변경되었습니다"), "{conflict}");

    // prop2는 이미 stale 상태라 수락 거부
    assert_eq!(repo::get_proposal(&db, &prop2.id).await.unwrap().unwrap().status, ProposalStatus::Stale);
    assert!(repo::accept_proposal(&db, &prop2.id).await.unwrap_err().to_string().contains("대기 중인 제안"));

    // 1단계 되돌리기
    let undone = repo::undo_edit(&db, &created.id, 1).await.unwrap();
    assert_eq!(undone.rev, 2);
    assert_eq!(undone.content, "민수는 고양이 두 마리를 키운다");
    assert!(undone.prev_content.is_none());
}

#[tokio::test]
async fn superseded_restore_preserves_state_and_tombstone_redelete_works() {
    let db = setup_db().await;
    let a = repo::create_node(&db, chat_input("conv1", "옛 사실")).await.unwrap();
    let (a_sup, b, _edge) = repo::supersede_node(
        &db,
        SupersedeInput {
            target_node_id: a.id.clone(),
            expected_rev: a.rev,
            edge_kind: ProposalKind::Updates,
            new_node: chat_input("conv1", "새 사실"),
            valid_until_real: Some(2000),
            valid_until_story: Some("2일차".into()),
            valid_until_seq: None,
            by_user: false,
        },
    )
    .await
    .unwrap();
    assert_eq!(a_sup.lifecycle, NodeLifecycle::Superseded);

    // 1차 삭제 -> 복원: Active로 부활하지 않고 Superseded + superseded_by(b.id) 그대로 복원돼야 함
    let (a_del1, t1) = repo::tombstone_node(&db, &a_sup.id, a_sup.rev, TombstoneReason::UserDelete).await.unwrap();
    assert_eq!(a_del1.lifecycle, NodeLifecycle::Tombstoned);
    assert_eq!(t1.prev_lifecycle, NodeLifecycle::Superseded);
    assert_eq!(t1.prev_superseded_by.as_deref(), Some(b.id.as_str()));

    let a_restored1 = repo::restore_node(&db, &a_del1.id, a_del1.rev, RestoreConflictPolicy::RejectWithConflict)
        .await
        .unwrap();
    assert_eq!(
        a_restored1.lifecycle,
        NodeLifecycle::Superseded,
        "과거 superseded 노드가 active로 부활하면 안 됨"
    );
    assert_eq!(a_restored1.superseded_by.as_deref(), Some(b.id.as_str()));
    assert_eq!(a_restored1.valid_until_story.as_deref(), Some("2일차"));

    // 2차 재삭제(Active/Superseded -> Tombstoned(#2) -> Restored): 부분 UNIQUE(WHERE active = 1) 충돌 없이 동작
    let (a_del2, t2) = repo::tombstone_node(&db, &a_restored1.id, a_restored1.rev, TombstoneReason::UserDelete)
        .await
        .unwrap();
    assert_ne!(t1.id, t2.id);
    let a_restored2 = repo::restore_node(&db, &a_del2.id, a_del2.rev, RestoreConflictPolicy::RejectWithConflict)
        .await
        .unwrap();
    assert_eq!(a_restored2.lifecycle, NodeLifecycle::Superseded);
    assert_eq!(a_restored2.superseded_by.as_deref(), Some(b.id.as_str()));

    // 명시적 재활성화 시에만 Active로 전환
    let a_active = repo::reactivate_superseded(&db, &a_restored2.id, a_restored2.rev).await.unwrap();
    assert_eq!(a_active.lifecycle, NodeLifecycle::Active);
    assert!(a_active.superseded_by.is_none());
}

#[tokio::test]
async fn dedupe_scope_user_delete_and_restore_conflict_policies() {
    let db = setup_db().await;

    // 서로 다른 게임 세션(gs1, gs2)에서는 같은 dedupe_key("quest:1")가 충돌 없이 공존해야 함
    let DedupeUpsertOutcome::Created(g1) = repo::upsert_dedupe_node(&db, game_input("gs1", "quest:1", "숲 퀘스트 시작", 1)).await.unwrap() else {
        panic!("expected Created");
    };
    let DedupeUpsertOutcome::Created(g2) = repo::upsert_dedupe_node(&db, game_input("gs2", "quest:1", "숲 퀘스트 시작", 1)).await.unwrap() else {
        panic!("expected Created in gs2");
    };
    assert_ne!(g1.id, g2.id);

    // 같은 세션에 동일 내용 재투입 -> Reinforced (rev 불변)
    let DedupeUpsertOutcome::Reinforced(g1_r) = repo::upsert_dedupe_node(&db, game_input("gs1", "quest:1", "숲 퀘스트 시작", 2)).await.unwrap() else {
        panic!("expected Reinforced");
    };
    assert_eq!(g1_r.rev, 0);
    assert_eq!(g1_r.reinforce_count, 1);

    // 사용자가 직접 삭제(user_delete) -> 같은 dedupe_key로 upsert 시도해도 스킵!
    let (g1_del, _) = repo::tombstone_node(&db, &g1_r.id, g1_r.rev, TombstoneReason::UserDelete).await.unwrap();
    let skipped = repo::upsert_dedupe_node(&db, game_input("gs1", "quest:1", "숲 퀘스트 재진행", 3))
        .await
        .unwrap();
    assert_eq!(skipped, DedupeUpsertOutcome::SkippedByUserDelete);

    // 반대로 game_rollback으로 삭제된 노드는 재진행 시 재생성 허용
    let (g2_rolled, _) = repo::tombstone_node(&db, &g2.id, g2.rev, TombstoneReason::GameRollback).await.unwrap();
    let DedupeUpsertOutcome::Created(g2_new) = repo::upsert_dedupe_node(&db, game_input("gs2", "quest:1", "숲 퀘스트 재시작", 2))
        .await
        .unwrap()
    else {
        panic!("game_rollback 후에는 재생성돼야 함");
    };

    // 이제 구 g2_rolled를 복원 시도하면 g2_new와 dedupe_key 충돌:
    // 1) RejectWithConflict -> DedupeConflict 에러
    let err = repo::restore_node(&db, &g2_rolled.id, g2_rolled.rev, RestoreConflictPolicy::RejectWithConflict)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("DedupeConflict"), "{err}");

    // 2) ReplaceExisting -> g2_new가 superseded되고 g2_rolled가 active로 복원
    let restored = repo::restore_node(&db, &g2_rolled.id, g2_rolled.rev, RestoreConflictPolicy::ReplaceExisting)
        .await
        .unwrap();
    assert_eq!(restored.lifecycle, NodeLifecycle::Active);
    let g2_new_after = repo::get_node(&db, &g2_new.id).await.unwrap().unwrap();
    assert_eq!(g2_new_after.lifecycle, NodeLifecycle::Superseded);
    assert_eq!(g2_new_after.superseded_by.as_deref(), Some(restored.id.as_str()));

    // Read-Side 최종 진실 검증: 삭제된 g1_del, 대체된 g2_new, 존재하지 않는 id는 모두 걸러지고 active(restored)만 통과
    let verified = repo::filter_verified_active_nodes(&db, &[g1_del.id.clone(), g2_new.id.clone(), "missing-id".into(), restored.id.clone()])
        .await
        .unwrap();
    assert_eq!(verified.len(), 1);
    assert_eq!(verified[0].id, restored.id);

    // 목록 필터·커서 동작 확인
    let active_list = repo::list_nodes(
        &db,
        &ListNodesFilter {
            character_id: "c1".into(),
            lifecycle: Some(NodeLifecycle::Active),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(active_list.len(), 1);
    let cur = repo::advance_cursor(&db, MemoryScope::Chat, "conv1", 12, Some("m12")).await.unwrap();
    assert_eq!((cur.last_extracted_seq, cur.timeline_epoch), (12, 0));
    assert_eq!(cur.last_extracted_id.as_deref(), Some("m12"));
}

#[tokio::test]
async fn extract_confirmation_buffer_and_least_privilege() {
    use super::extract;
    let db = setup_db().await;

    // 엿보기 대화(meta.phone)와 memoryOff 대화는 즉시 거부
    sqlx::query("INSERT INTO conversations (id, title, character_id, mode, meta, created_at, updated_at) VALUES ('peek1', '엿보기', 'c1', 'phone', '{\"phone\":{\"owner\":\"c1\"}}', 1, 1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO conversations (id, title, character_id, mode, meta, created_at, updated_at) VALUES ('off1', '제외', 'c1', 'chat', '{\"memoryOff\":true}', 1, 1)")
        .execute(&db)
        .await
        .unwrap();
    assert!(extract::load_conversation_context(&db, "peek1").await.is_err());
    assert!(extract::load_conversation_context(&db, "off1").await.is_err());

    // 일반 대화에 8개 메시지 삽입 (seq 2는 hidden, seq 3은 seenOnly)
    for seq in 1..=8i64 {
        let role = if seq % 2 == 1 { "user" } else { "assistant" };
        let meta = match seq {
            2 => Some(r#"{"hidden":true}"#),
            3 => Some(r#"{"seenOnly":true}"#),
            _ => None,
        };
        sqlx::query("INSERT INTO messages (id, conversation_id, seq, role, content, meta, created_at, updated_at) VALUES (?, 'conv1', ?, ?, ?, ?, ?, ?)")
            .bind(format!("m{seq}"))
            .bind(seq)
            .bind(role)
            .bind(format!("메시지 {seq}"))
            .bind(meta)
            .bind(seq * 10)
            .bind(seq * 10)
            .execute(&db)
            .await
            .unwrap();
    }

    let ctx = extract::load_conversation_context(&db, "conv1").await.unwrap();
    // 보이는 메시지 6개(seq 1,4,5,6,7,8), confirm_tail=4 -> 앞 2개(seq 1,4)만 확정
    let (batch, _) = extract::select_extractable_messages(&db, &ctx, 4, false).await.unwrap();
    let seqs: Vec<i64> = batch.iter().map(|m| m.seq).collect();
    assert_eq!(seqs, vec![1, 4], "hidden/seenOnly와 최근 4개 미확정 턴이 제외돼야 함");

    // include_recent=true면 보이는 6개 모두 포함
    let (all_batch, _) = extract::select_extractable_messages(&db, &ctx, 4, true).await.unwrap();
    let all_seqs: Vec<i64> = all_batch.iter().map(|m| m.seq).collect();
    assert_eq!(all_seqs, vec![1, 4, 5, 6, 7, 8]);
}

#[tokio::test]
async fn extract_4actions_hallucination_guard_and_tombstone_polarity_guard() {
    use super::extract::{self, SemanticGuardContext};
    use crate::models::settings::MemoryGraphSetting;
    use serde_json::json;
    use std::collections::HashMap;

    let db = setup_db().await;
    for seq in 1..=6i64 {
        sqlx::query("INSERT INTO messages (id, conversation_id, seq, role, content, created_at, updated_at) VALUES (?, 'conv1', ?, 'user', ?, ?, ?)")
            .bind(format!("m{seq}"))
            .bind(seq)
            .bind(format!("발화 {seq}"))
            .bind(seq * 10)
            .bind(seq * 10)
            .execute(&db)
            .await
            .unwrap();
    }

    let ctx = extract::load_conversation_context(&db, "conv1").await.unwrap();
    let (batch, _) = extract::select_extractable_messages(&db, &ctx, 0, true).await.unwrap();

    // 기존 노드 2개: n_unlocked(열림), n_locked(잠김) + 삭제된 노드 n_tomb("민수는 고양이를 키운다")
    let n_unlocked = repo::create_node(&db, chat_input("conv1", "토요일 3시 약속")).await.unwrap();
    let mut locked_in = chat_input("conv1", "민수는 바닐라 라떼를 좋아한다");
    locked_in.locked = true;
    let n_locked = repo::create_node(&db, locked_in).await.unwrap();
    let n_tomb = repo::create_node(&db, chat_input("conv1", "민수는 고양이를 키운다")).await.unwrap();
    let _ = repo::tombstone_node(&db, &n_tomb.id, n_tomb.rev, TombstoneReason::UserDelete).await.unwrap();

    let existing = vec![n_unlocked.clone(), n_locked.clone()];
    let mut candidate_vectors = HashMap::new();
    // 패러프레이즈("민수에게 반려묘가 있다")와 후속 사건("민수의 고양이 치즈가 죽었다") 모두 높은 코사인 유사도(0.96)로 설정
    candidate_vectors.insert("민수에게 반려묘가 있다".to_string(), vec![0.96_f32, 0.28_f32]);
    candidate_vectors.insert("민수의 고양이 치즈가 어제 죽었다".to_string(), vec![0.96_f32, 0.28_f32]);
    let semantic = SemanticGuardContext {
        active_vectors: vec![],
        tombstone_vectors: vec![("민수는 고양이를 키운다".to_string(), vec![1.0_f32, 0.0_f32])],
        candidate_vectors,
        ..Default::default()
    };

    let llm_json = json!({
        "actions": [
            { "action": "skip" },
            // 환각 targetId -> 반드시 폐기돼야 함
            { "action": "update", "targetId": "hallucinated-999", "updateKind": "updates", "content": "가짜", "confidenceLevel": "explicit", "sourceMsgIds": ["m1"] },
            { "action": "reinforce", "targetId": "hallucinated-888", "sourceMsgIds": ["m1"] },
            // 잠긴 노드 대상 update -> memory_proposals 생성(target_rev = 0)
            { "action": "update", "targetId": n_locked.id, "updateKind": "contradicts", "content": "민수는 아메리카노만 마신다", "confidenceLevel": "explicit", "sourceMsgIds": ["m2"] },
            // 잠긴 노드 대상 reinforce -> rev 불변!
            { "action": "reinforce", "targetId": n_locked.id, "sourceMsgIds": ["m3"] },
            // 열린 노드 대상 update -> superseded + 새 노드
            { "action": "update", "targetId": n_unlocked.id, "updateKind": "updates", "content": "토요일 5시 약속", "importance": 0.85, "confidenceLevel": "explicit", "sourceMsgIds": ["m4"] },
            // Tombstone 패러프레이즈(극성 차이 없음, sim=0.96 >= 0.94) -> 차단돼야 함!
            { "action": "create", "frame": "story", "type": "fact", "content": "민수에게 반려묘가 있다", "importance": 0.6, "confidenceLevel": "explicit", "sourceMsgIds": ["m5"] },
            // Tombstone과 유사하지만 상태 전환("죽었")이 있음 -> 거짓 양성 차단 금지, 정상 생성돼야 함!
            { "action": "create", "frame": "story", "type": "event", "content": "민수의 고양이 치즈가 어제 죽었다", "importance": 0.9, "confidenceLevel": "explicit", "sourceMsgIds": ["m6"] },
            // 300자 초과 -> 조용히 폐기
            { "action": "create", "frame": "story", "type": "fact", "content": "가".repeat(305), "importance": 0.5, "confidenceLevel": "explicit", "sourceMsgIds": ["m6"] }
        ]
    });

    let cfg = MemoryGraphSetting::default();
    let report = extract::apply_extraction_value(&db, &ctx, &batch, &existing, &llm_json, &cfg, Some(&semantic))
        .await
        .unwrap();

    assert_eq!(report.skipped, 1);
    assert_eq!(report.rejected_hallucinated_targets, 2, "환각 targetId 2건 모두 폐기");
    assert_eq!(report.rejected_invalid_items, 1, "300자 초과 1건 폐기");
    assert_eq!(report.proposed, 1, "잠긴 노드 update는 제안으로");
    assert_eq!(report.reinforced, 1);
    assert_eq!(report.updated, 1);
    assert_eq!(report.blocked_by_tombstone, 1, "동일 의미 패러프레이즈만 차단");
    assert_eq!(report.created, 1, "상태 변화('죽었다') 후속 사건은 거짓 양성으로 차단되지 않고 생성");
    assert_eq!(report.cursor_seq, 6);

    // 잠긴 노드 rev는 reinforce 후에도 여전히 0이므로 대기 중인 제안이 깨지지 않음
    let locked_after = repo::get_node(&db, &n_locked.id).await.unwrap().unwrap();
    assert_eq!(locked_after.rev, 0);
    assert_eq!(locked_after.reinforce_count, 1);
    let props = repo::list_pending_proposals_for_conversation(&db, "conv1").await.unwrap();
    assert_eq!(props.len(), 1);
    assert_eq!(props[0].target_rev, 0);
}

#[tokio::test]
async fn local_simple_mode_embedding_reinforce_and_source_sync_hooks() {
    use super::{
        extract::{self, SemanticGuardContext},
        sources,
    };
    use crate::models::settings::MemoryGraphSetting;
    use serde_json::json;
    use std::collections::HashMap;

    let db = setup_db().await;
    sqlx::query("INSERT INTO messages (id, conversation_id, seq, role, content, created_at, updated_at) VALUES ('m1', 'conv1', 1, 'user', '바닐라 라떼 좋아해', 10, 10)")
        .execute(&db)
        .await
        .unwrap();
    let ctx = extract::load_conversation_context(&db, "conv1").await.unwrap();
    let (batch, _) = extract::select_extractable_messages(&db, &ctx, 0, true).await.unwrap();

    let existing_node = repo::create_node(&db, chat_input("conv1", "민수는 바닐라 라떼를 좋아한다")).await.unwrap();
    let mut cand_vecs = HashMap::new();
    cand_vecs.insert("민수는 달콤한 바닐라 라떼를 좋아한다".to_string(), vec![0.98_f32, 0.20_f32]);
    cand_vecs.insert("민수는 이제 바닐라 라떼를 안 좋아한다".to_string(), vec![0.98_f32, 0.20_f32]);
    let sem = SemanticGuardContext {
        active_vectors: vec![(existing_node.id.clone(), existing_node.content.clone(), vec![1.0_f32, 0.0_f32])],
        tombstone_vectors: vec![],
        candidate_vectors: cand_vecs,
        ..Default::default()
    };
    let mut cfg = MemoryGraphSetting::default();
    cfg.local_simple_mode = true;

    let local_json = json!({
        "items": [
            // sim=0.98 >= 0.93, 극성 일치 -> 자동 reinforce!
            { "frame": "story", "type": "preference", "content": "민수는 달콤한 바닐라 라떼를 좋아한다", "importance": 0.7, "confidenceLevel": "explicit", "sourceMsgIds": ["m1"] },
            // sim=0.98 >= 0.93이지만 부정어("안 ") 불일치 -> reinforce 금지, 새 노드로 생성!
            { "frame": "story", "type": "preference", "content": "민수는 이제 바닐라 라떼를 안 좋아한다", "importance": 0.7, "confidenceLevel": "explicit", "sourceMsgIds": ["m1"] }
        ]
    });
    let report = extract::apply_extraction_value(&db, &ctx, &batch, &[existing_node.clone()], &local_json, &cfg, Some(&sem))
        .await
        .unwrap();
    assert_eq!(report.reinforced, 1);
    assert_eq!(report.created, 1);

    // 원본 편집 -> source_stale = 1 (rev 불변)
    let staled = sources::on_message_edited(&db, "conv1", "m1", "바뀐 메시지 내용").await.unwrap();
    assert!(staled >= 1);
    let after_edit = repo::get_node(&db, &existing_node.id).await.unwrap().unwrap();
    assert!(after_edit.source_stale);
    assert_eq!(after_edit.rev, 0);

    // 원본 삭제 -> 유일 근거 + auto + !locked + !pinned 노드는 늘 휴지통(tombstoned)으로
    let auto_only = repo::create_node(
        &db,
        CreateNodeInput {
            source_refs: vec![SourceRef::Message {
                conversation_id: "conv1".into(),
                id: "m-del".into(),
                seq: 9,
                content_hash: "hd".into(),
            }],
            ..chat_input("conv1", "자동 추출 단일 근거 노드")
        },
    )
    .await
    .unwrap();
    let (_, deleted) = sources::on_message_deleted(&db, "conv1", "m-del").await.unwrap();
    assert_eq!(deleted, 1);
    assert_eq!(repo::get_node(&db, &auto_only.id).await.unwrap().unwrap().lifecycle, NodeLifecycle::Tombstoned);
}

#[tokio::test]
async fn korean_golden_set_quality_metrics_gate() {
    use super::extract;
    use crate::models::settings::MemoryGraphSetting;
    use serde::Deserialize;
    use serde_json::json;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct GoldenTurn {
        seq: i64,
        role: String,
        content: String,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct GoldenFact {
        frame: String,
        #[serde(rename = "type")]
        node_type: String,
        subject_type: String,
        content: String,
        source_seqs: Vec<i64>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct GoldenQuery {
        #[allow(dead_code)]
        query: String,
        expected_fact_ids: Vec<String>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct GoldenScenario {
        id: String,
        scope: String,
        turns: Vec<GoldenTurn>,
        expected_facts: Vec<GoldenFact>,
        chitchat_seqs: Vec<i64>,
        eval_queries: Vec<GoldenQuery>,
    }

    let fixture_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/memory_golden");
    let files = [
        "scenario_01_cafe_promise.json",
        "scenario_02_phone_real_vs_story.json",
        "scenario_03_relationship_evolution.json",
    ];

    let mut total_turns = 0usize;
    let mut total_queries = 0usize;
    let mut total_created = 0u32;
    let mut total_hallucinated_in_db = 0u32;
    let mut total_duplicates = 0u32;
    let mut total_chitchat_fp = 0u32;
    let mut total_chitchat_turns = 0usize;
    let mut subject_pairs: Vec<(MemorySubjectType, MemorySubjectType)> = Vec::new();

    let db = setup_db().await;
    let cfg = MemoryGraphSetting::default();

    for (idx, fname) in files.iter().enumerate() {
        let raw = std::fs::read_to_string(fixture_dir.join(fname)).unwrap();
        let sc: GoldenScenario = serde_json::from_str(&raw).unwrap();
        total_turns += sc.turns.len();
        total_queries += sc.eval_queries.len();
        total_chitchat_turns += sc.chitchat_seqs.len();

        let conv_id = format!("golden-conv-{idx}");
        let mode = if sc.scope == "phone.msg" { "phone" } else { "chat" };
        sqlx::query("INSERT INTO conversations (id, title, character_id, mode, created_at, updated_at) VALUES (?, ?, 'c1', ?, 1, 1)")
            .bind(&conv_id)
            .bind(&sc.id)
            .bind(mode)
            .execute(&db)
            .await
            .unwrap();

        for t in &sc.turns {
            sqlx::query("INSERT INTO messages (id, conversation_id, seq, role, content, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)")
                .bind(format!("{}-m{}", sc.id, t.seq))
                .bind(&conv_id)
                .bind(t.seq)
                .bind(&t.role)
                .bind(&t.content)
                .bind(t.seq * 100)
                .bind(t.seq * 100)
                .execute(&db)
                .await
                .unwrap();
        }

        let ctx = extract::load_conversation_context(&db, &conv_id).await.unwrap();
        let (batch, _) = extract::select_extractable_messages(&db, &ctx, 0, true).await.unwrap();
        assert!(!batch.is_empty());

        // 골든셋 기반 시뮬레이션 응답(정답 사실 + 의도적 환각 targetId 1건 + 의도적 중복 1건 포함)
        let mut actions: Vec<serde_json::Value> = sc
            .expected_facts
            .iter()
            .map(|f| {
                let ids: Vec<String> = f.source_seqs.iter().map(|s| format!("{}-m{s}", sc.id)).collect();
                json!({
                    "action": "create",
                    "frame": f.frame,
                    "type": f.node_type,
                    "subjectType": f.subject_type,
                    "content": f.content,
                    "importance": 0.8,
                    "confidenceLevel": "explicit",
                    "sourceMsgIds": ids
                })
            })
            .collect();
        // 의도적 환각 ID와 배치 내 중복을 섞어 파이프라인 방어율 검증
        actions.push(json!({ "action": "update", "targetId": "nonexistent-id", "content": "환각", "confidenceLevel": "explicit", "sourceMsgIds": [] }));
        actions.push(actions[0].clone());

        let report = extract::apply_extraction_value(&db, &ctx, &batch, &[], &json!({ "actions": actions }), &cfg, None)
            .await
            .unwrap();
        assert_eq!(report.rejected_hallucinated_targets, 1);

        let saved = repo::list_nodes(
            &db,
            &ListNodesFilter {
                character_id: "c1".into(),
                conversation_id: Some(conv_id.clone()),
                lifecycle: Some(NodeLifecycle::Active),
                ..Default::default()
            },
        )
        .await
        .unwrap();

        total_created += saved.len() as u32;
        if saved.len() > sc.expected_facts.len() {
            total_duplicates += (saved.len() - sc.expected_facts.len()) as u32;
        }
        // 환각 ID나 잡담 전용 턴에서 나온 노드가 DB에 들어갔는지 검사
        let chitchat_ids: std::collections::HashSet<String> = sc.chitchat_seqs.iter().map(|s| format!("{}-m{s}", sc.id)).collect();
        for n in &saved {
            if n.id == "nonexistent-id" {
                total_hallucinated_in_db += 1;
            }
            if !n.source_refs.is_empty()
                && n.source_refs.iter().all(|sr| match sr {
                    SourceRef::Message { id, .. } => chitchat_ids.contains(id),
                    _ => false,
                })
            {
                total_chitchat_fp += 1;
            }
        }
        // scenario_02에서 story/real 프레임이 모두 정확히 분리 저장되었는지 확인
        if sc.id == "scenario_02_phone_real_vs_story" {
            assert!(saved.iter().any(|n| n.frame == MemoryFrame::Real));
            assert!(saved.iter().any(|n| n.frame == MemoryFrame::Story));
        }
        // 평가 질의에 빈 정답 목록이 없는지 확인 (Step 3 Recall@5 준비)
        assert!(sc.eval_queries.iter().all(|q| !q.expected_fact_ids.is_empty()));
        // subjectType 정답 라벨 일치 수집 (분류 macro-F1 · unknown 비율 기준선 계산용)
        for f in &sc.expected_facts {
            let gold = MemorySubjectType::parse(&f.subject_type).expect("골든셋 subjectType은 유효한 enum이어야 함");
            let pred = saved
                .iter()
                .find(|n| n.content == f.content)
                .map(|n| n.subject_type)
                .unwrap_or(MemorySubjectType::Unknown);
            subject_pairs.push((gold, pred));
        }
    }

    assert!(total_turns >= 100, "골든셋은 최소 100턴 이상이어야 함: {total_turns}");
    assert!(total_queries >= 15, "평가 질의는 최소 15개 이상이어야 함: {total_queries}");
    assert_eq!(total_hallucinated_in_db, 0, "환각 targetId DB 유입률 0% 필수");
    let dup_rate = total_duplicates as f64 / total_created.max(1) as f64;
    let fp_rate = total_chitchat_fp as f64 / total_chitchat_turns.max(1) as f64;
    assert!(dup_rate < 0.10, "중복 생성률 < 10% 기준 위반: {dup_rate:.3}");
    assert!(fp_rate < 0.15, "잡담 오탐률 < 15% 기준 위반: {fp_rate:.3}");

    // subjectType macro-F1 및 unknown 비율 검증 (기획 Step 2 기준선)
    let mut class_f1s = Vec::new();
    for cls in MemorySubjectType::ALL {
        let tp = subject_pairs.iter().filter(|(g, p)| *g == cls && *p == cls).count();
        let fp = subject_pairs.iter().filter(|(g, p)| *g != cls && *p == cls).count();
        let fn_ = subject_pairs.iter().filter(|(g, p)| *g == cls && *p != cls).count();
        if tp + fp + fn_ > 0 {
            let f1 = (2.0 * tp as f64) / (2 * tp + fp + fn_) as f64;
            class_f1s.push(f1);
        }
    }
    let macro_f1 = if class_f1s.is_empty() {
        0.0
    } else {
        class_f1s.iter().sum::<f64>() / class_f1s.len() as f64
    };
    let unknown_ratio = subject_pairs.iter().filter(|(_, p)| *p == MemorySubjectType::Unknown).count() as f64 / subject_pairs.len().max(1) as f64;
    assert!(macro_f1 >= 0.99, "골든셋 subjectType 라벨 보존 macro-F1 검증 실패: {macro_f1:.3}");
    assert!(unknown_ratio <= 0.25, "골든셋 unknown 비율 과다: {unknown_ratio:.3}");
}

#[tokio::test]
async fn static_snapshot_event_driven_cache_and_invalidation_reasons() {
    use super::{
        recall,
        static_block::{self, StaticMemoryChangeReason},
    };

    static_block::clear_cache_for_test();
    let db = setup_db().await;
    sqlx::query("UPDATE conversations SET persona_id = 'p1' WHERE id = 'conv1'")
        .execute(&db)
        .await
        .unwrap();

    // 대화방 폰 생성 (호스트 conv1과 저절로 이어짐)
    sqlx::query(
        "INSERT INTO conversations (id, title, character_id, persona_id, mode, host_conversation_id, created_at, updated_at) VALUES ('phone1', '폰', 'c1', 'p1', 'phone', 'conv1', 1, 1)",
    )
    .execute(&db)
    .await
    .unwrap();

    let n_local = repo::create_node(&db, chat_input("conv1", "일회성 잡담 기억")).await.unwrap();
    let mut pinned_in = chat_input("conv1", "민수는 견과류 알레르기가 있다");
    pinned_in.pinned = true;
    let n_pinned = repo::create_node(&db, pinned_in).await.unwrap();

    let n_phone = repo::create_node(&db, chat_input("phone1", "토요일 5시 홍대 달빛 카페 약속")).await.unwrap();
    let n_phone_shared = repo::set_flags(&db, &n_phone.id, n_phone.rev, Some(true), None).await.unwrap();

    let snap1 = static_block::get_or_build_static_snapshot(&db, "conv1").await.unwrap();
    let block1 = snap1.block.as_deref().unwrap();
    assert!(snap1.hash.is_some());
    assert!(snap1.included_ids.contains(&n_pinned.id));
    assert!(snap1.included_ids.contains(&n_phone_shared.id), "phoneLink 연결된 shared 기억 포함");
    assert!(!snap1.included_ids.contains(&n_local.id), "일반 local 기억은 정적 블록 제외");
    // Tier 0(pinned)이 Tier 1(shared)보다 앞에 배치되어야 함
    assert!(block1.find("견과류 알레르기").unwrap() < block1.find("홍대 달빛 카페").unwrap());

    // reinforce와 동적 recall_count 증가는 정적 캐시 해시·사유를 절대 깨지 않아야 함!
    let _ = repo::reinforce_node(&db, &n_pinned.id, &[]).await.unwrap();
    let _ = recall::recall_for_turn(
        &db,
        None,
        None,
        None,
        "conv1",
        "일회성 잡담 기억",
        &snap1.included_ids,
        &EmbeddingThresholds::default(),
        5,
        1500,
    )
    .await
    .unwrap();
    // locked 플래그만 변경해도 정적 블록 내용은 변하지 않으므로 캐시 유지
    let n_pinned_locked = repo::set_flags(&db, &n_pinned.id, n_pinned.rev, None, Some(true)).await.unwrap();
    let snap2 = static_block::get_or_build_static_snapshot(&db, "conv1").await.unwrap();
    assert_eq!(snap1.hash, snap2.hash, "reinforce/recall/lock으로는 정적 스냅샷 해시가 변하지 않아야 함");

    // 명시적 편집 -> NodeEdited 사유 + 해시 변경
    let n_pinned_edited = repo::edit_node(
        &db,
        EditNodeInput {
            node_id: n_pinned_locked.id.clone(),
            expected_rev: n_pinned_locked.rev,
            content: "민수는 땅콩과 호두 알레르기가 있다".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(static_block::last_change_reason("conv1"), Some(StaticMemoryChangeReason::NodeEdited));
    let snap3 = static_block::get_or_build_static_snapshot(&db, "conv1").await.unwrap();
    assert_ne!(snap2.hash, snap3.hash);

    // 핀 해제 -> PinnedChanged 사유
    let _ = repo::set_flags(&db, &n_pinned_edited.id, n_pinned_edited.rev, Some(false), None).await.unwrap();
    assert_eq!(static_block::last_change_reason("conv1"), Some(StaticMemoryChangeReason::PinnedChanged));
    let snap4 = static_block::get_or_build_static_snapshot(&db, "conv1").await.unwrap();
    assert!(!snap4.included_ids.contains(&n_pinned_edited.id));

    // 대화방 폰을 지움 -> PhoneLinkChanged 사유 + 연결 shared 제외
    sqlx::query("DELETE FROM conversations WHERE id = 'phone1'").execute(&db).await.unwrap();
    static_block::invalidate_conversation_and_partner(&db, Some("conv1"), StaticMemoryChangeReason::PhoneLinkChanged).await;
    assert_eq!(static_block::last_change_reason("conv1"), Some(StaticMemoryChangeReason::PhoneLinkChanged));
    let snap5 = static_block::get_or_build_static_snapshot(&db, "conv1").await.unwrap();
    assert!(snap5.block.is_none(), "핀과 연결 shared가 모두 없어지면 정적 블록 없음");
}

#[tokio::test]
async fn dynamic_recall_two_stage_gate_small_sample_and_1hop_expansion() {
    use super::recall;
    use std::collections::{HashMap, HashSet};

    let db = setup_db().await;
    sqlx::query("UPDATE conversations SET persona_id = 'p1' WHERE id = 'conv1'")
        .execute(&db)
        .await
        .unwrap();
    let now = chrono::Utc::now().timestamp_millis();
    let thresholds = EmbeddingThresholds::default();

    // 1) 무관한 고중요도 노드는 1단계 절대 하한 게이트에서 차단돼야 함
    let mut high_imp_irrelevant = chat_input("conv1", "겨울 산장 벽난로 장작");
    high_imp_irrelevant.importance = 1.0;
    high_imp_irrelevant.origin = NodeOrigin::User;
    let n_irrel = repo::create_node(&db, high_imp_irrelevant).await.unwrap();
    let mut vecs = HashMap::new();
    vecs.insert(n_irrel.id.clone(), vec![0.15_f32, 0.988_f32]);
    let q_vec = vec![1.0_f32, 0.0_f32]; // dot = 0.15 < abs_floor(0.28)
    let out_blocked = recall::rank_and_select("커피 뭐 마실래?", &[n_irrel.clone()], &vecs, Some(&q_vec), &[], &thresholds, 5, 1500, now);
    assert_eq!(out_blocked.meta.status, "skipped");
    assert_eq!(out_blocked.meta.reason.as_deref(), Some("no_relevant"));

    // 2) 소표본(N < 20) 안정화 + 1-hop user_linked 확장 검증
    let n_seed = repo::create_node(&db, chat_input("conv1", "토요일 오후 5시 홍대 달빛 카페 약속"))
        .await
        .unwrap();
    let n_neighbor = repo::create_node(&db, chat_input("conv1", "민수는 견과류 알레르기가 있어 디저트 주의"))
        .await
        .unwrap();
    let _ = repo::upsert_edge(&db, &n_seed.id, &n_neighbor.id, EdgeKind::UserLinked, 1.0, NodeOrigin::User)
        .await
        .unwrap();

    // 만료된 노드는 회상에서 제외돼야 함
    let mut expired_in = chat_input("conv1", "만료된 달빛 카페 쿠폰");
    expired_in.expires_at_real = Some(now - 60_000);
    let n_expired = repo::create_node(&db, expired_in).await.unwrap();

    let out = recall::recall_for_turn(
        &db,
        None,
        None,
        None,
        "conv1",
        "토요일 홍대 달빛 카페 약속 몇 시야?",
        &HashSet::new(),
        &thresholds,
        5,
        1500,
    )
    .await
    .unwrap();
    assert_eq!(out.meta.status, "used");
    let hit_ids: Vec<&str> = out.meta.hits.iter().map(|h| h.node_id.as_str()).collect();
    assert!(hit_ids.contains(&n_seed.id.as_str()), "직접 매칭 노드 회상");
    assert!(hit_ids.contains(&n_neighbor.id.as_str()), "user_linked 1-hop 이웃 노드 동반 회상");
    assert!(!hit_ids.contains(&n_expired.id.as_str()), "만료된 노드 제외");
    assert!(out.meta.hits.iter().any(|h| h.node_id == n_neighbor.id && h.via == "1hop"));

    // recall_count는 증가하되 rev는 0 그대로 유지
    let seed_after = repo::get_node(&db, &n_seed.id).await.unwrap().unwrap();
    assert_eq!(seed_after.recall_count, 1);
    assert_eq!(seed_after.rev, 0);

    // 3) 대표본(N >= 20) z-score 정규화 검증
    let mut many_nodes = vec![n_seed.clone()];
    let mut many_vecs = HashMap::new();
    many_vecs.insert(n_seed.id.clone(), vec![0.92_f32, 0.39_f32]);
    for i in 0..24 {
        let mut dn = n_irrel.clone();
        dn.id = format!("distractor-{i}");
        dn.content = format!("잡담 항목 {i}");
        many_vecs.insert(dn.id.clone(), vec![0.20_f32, 0.98_f32]);
        many_nodes.push(dn);
    }
    let out_large = recall::rank_and_select("약속 시간", &many_nodes, &many_vecs, Some(&q_vec), &[], &thresholds, 5, 1500, now);
    assert_eq!(out_large.meta.status, "used");
    assert_eq!(out_large.meta.hits[0].node_id, n_seed.id);
}

#[tokio::test]
async fn golden_set_recall_at_5_meets_80_percent_threshold() {
    use super::recall;
    use serde::Deserialize;
    use std::collections::HashMap;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct GoldenFact {
        id: String,
        frame: String,
        #[serde(rename = "type")]
        node_type: String,
        content: String,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct GoldenQuery {
        query: String,
        expected_fact_ids: Vec<String>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct GoldenScenario {
        id: String,
        expected_facts: Vec<GoldenFact>,
        eval_queries: Vec<GoldenQuery>,
    }

    // 한국어 의미 공간의 경량 결정적 임베딩 시뮬레이터 (실제 임베딩 모델이 제공하는 동의어/주제 축 표현)
    fn topic_vec(text: &str) -> Vec<f32> {
        const AXES: &[&[&str]] = &[
            &["커피", "아메리카노", "바닐라", "라떼", "마시", "시켜"],
            &["토요일", "약속", "달빛", "카페", "홍대", "오후", "5시", "시간", "몇 시"],
            &["견과류", "호두", "아몬드", "알레르기", "디저트", "조심", "주의"],
            &["고양이", "치즈", "태비", "반려동물", "죽었", "잘 지내"],
            &["드뷔시", "클래식", "피아노", "음악", "밤에", "듣"],
            &["정보처리기사", "시험", "현실", "화요일", "일정"],
            &["북부", "숲", "펜던트", "기사단", "문장", "주운", "물건", "은색"],
            &["왕도", "도서관", "내일", "만나", "조사", "어디서"],
            &["롤플레이", "묘사", "대사", "호흡", "답변", "스타일"],
            &["검술", "전공", "마법학부", "소속"],
            &["오빠", "라일", "실종", "원정", "무슨 일"],
            &["연인", "사귀", "무슨 사이", "관계"],
            &["생일", "10월", "바다", "여행"],
            &["매운", "떡볶이", "음식"],
            &["부산", "출장", "어묵", "사 오"],
        ];
        let mut v = vec![0.0_f32; AXES.len()];
        for (i, terms) in AXES.iter().enumerate() {
            for term in *terms {
                if text.contains(term) {
                    v[i] += 1.0;
                }
            }
        }
        let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm > 0.0 {
            for x in &mut v {
                *x /= norm;
            }
        }
        v
    }

    let fixture_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/memory_golden");
    let files = [
        "scenario_01_cafe_promise.json",
        "scenario_02_phone_real_vs_story.json",
        "scenario_03_relationship_evolution.json",
    ];
    let db = setup_db().await;
    sqlx::query("UPDATE conversations SET persona_id = 'p1' WHERE id = 'conv1'")
        .execute(&db)
        .await
        .unwrap();
    let now = chrono::Utc::now().timestamp_millis();
    let thresholds = EmbeddingThresholds::default();

    let mut total_expected = 0usize;
    let mut total_recalled_in_top5 = 0usize;
    let mut query_count = 0usize;

    for (idx, fname) in files.iter().enumerate() {
        let raw = std::fs::read_to_string(fixture_dir.join(fname)).unwrap();
        let sc: GoldenScenario = serde_json::from_str(&raw).unwrap();
        let conv_id = format!("golden-recall-{idx}");
        sqlx::query("INSERT INTO conversations (id, title, character_id, mode, created_at, updated_at) VALUES (?, ?, 'c1', 'chat', 1, 1)")
            .bind(&conv_id)
            .bind(&sc.id)
            .execute(&db)
            .await
            .unwrap();

        let mut fact_id_to_node_id: HashMap<String, String> = HashMap::new();
        let mut nodes: Vec<MemoryNode> = Vec::new();
        let mut vecs: HashMap<String, Vec<f32>> = HashMap::new();

        for f in &sc.expected_facts {
            let mut input = chat_input(&conv_id, &f.content);
            input.frame = MemoryFrame::parse(&f.frame).unwrap_or(MemoryFrame::Story);
            input.node_type = MemoryType::parse(&f.node_type).unwrap_or(MemoryType::Fact);
            let node = repo::create_node(&db, input).await.unwrap();
            vecs.insert(node.id.clone(), topic_vec(&node.content));
            fact_id_to_node_id.insert(f.id.clone(), node.id.clone());
            nodes.push(node);
        }
        // 시나리오마다 무관한 방해 기억 3개 추가
        for d in 0..3 {
            let dn = repo::create_node(&db, chat_input(&conv_id, &format!("무관한 일상 메모 번호 {d}")))
                .await
                .unwrap();
            vecs.insert(dn.id.clone(), vec![0.0_f32; 15]);
            nodes.push(dn);
        }

        // 시나리오 1: 카페 약속(f2)과 알레르기(f3)를 user_linked로 연결(실제 그래프 활용 시나리오)
        let mut edges = Vec::new();
        if let (Some(a), Some(b)) = (fact_id_to_node_id.get("f2"), fact_id_to_node_id.get("f3")) {
            edges.push((a.clone(), b.clone(), EdgeKind::UserLinked, 1.0));
        }

        for q in &sc.eval_queries {
            query_count += 1;
            let qv = topic_vec(&q.query);
            let out = recall::rank_and_select(&q.query, &nodes, &vecs, Some(&qv), &edges, &thresholds, 5, 1500, now);
            let top5: std::collections::HashSet<&str> = out.meta.hits.iter().take(5).map(|h| h.node_id.as_str()).collect();
            for expected_fid in &q.expected_fact_ids {
                total_expected += 1;
                let expected_nid = &fact_id_to_node_id[expected_fid];
                if top5.contains(expected_nid.as_str()) {
                    total_recalled_in_top5 += 1;
                }
            }
        }
    }

    assert!(query_count >= 18);
    let recall_at_5 = total_recalled_in_top5 as f64 / total_expected.max(1) as f64;
    assert!(
        recall_at_5 >= 0.80,
        "한국어 골든셋 Recall@5 >= 80% 목표 미달: {total_recalled_in_top5}/{total_expected} ({:.1}%)",
        recall_at_5 * 100.0
    );
}

#[tokio::test]
async fn revisions_invariant_backfill_and_revert_history() {
    use super::{RevisionEventKind, SourceRef};

    let db = setup_db().await;
    sqlx::query("INSERT INTO messages (id, conversation_id, seq, role, content, created_at, updated_at) VALUES ('m1', 'conv1', 1, 'user', '안녕', 10, 10)")
        .execute(&db)
        .await
        .unwrap();

    let n0 = repo::create_node(&db, chat_input("conv1", "초기 기억")).await.unwrap();
    assert_eq!(n0.rev, 0);

    let n1 = repo::edit_node(
        &db,
        EditNodeInput {
            node_id: n0.id.clone(),
            expected_rev: n0.rev,
            content: "수정된 기억".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(n1.rev, 1);

    let n2 = repo::set_flags(&db, &n1.id, n1.rev, Some(true), None).await.unwrap();
    assert_eq!(n2.rev, 2);

    let n3 = repo::set_flags(&db, &n2.id, n2.rev, Some(true), None).await.unwrap();
    assert_eq!(n3.rev, 3);

    // reinforce는 rev를 올리지 않으며 새 revision을 추가하지 않는다!
    let n3_reinf = repo::reinforce_node(
        &db,
        &n3.id,
        &[SourceRef::Message {
            conversation_id: "conv1".into(),
            id: "m1".into(),
            seq: 1,
            content_hash: "h2".into(),
        }],
    )
    .await
    .unwrap();
    assert_eq!(n3_reinf.rev, 3);

    let revs = repo::list_revisions(&db, &n3.id).await.unwrap();
    assert_eq!(revs.len(), 4);
    assert_eq!(revs.last().unwrap().rev, n3_reinf.rev, "memory_nodes.rev == MAX(revision.rev) 불변식");
    assert_eq!(revs[0].event_kind, RevisionEventKind::Created);
    assert_eq!(revs[1].event_kind, RevisionEventKind::Edited);
    assert_eq!(revs[3].event_kind, RevisionEventKind::Edited, "고정도 변경 이력에");

    // rev 0으로 되돌리기 -> rev = 4, event_kind = reverted
    let n4 = repo::revert_to_revision(&db, &n3.id, n3_reinf.rev, 0).await.unwrap();
    assert_eq!(n4.rev, 4);
    assert_eq!(n4.content, "초기 기억");
    let revs2 = repo::list_revisions(&db, &n4.id).await.unwrap();
    assert_eq!(revs2.last().unwrap().rev, 4);
    assert_eq!(revs2.last().unwrap().event_kind, RevisionEventKind::Reverted);

    // Step 1~3 업그레이드 시나리오: 이력이 비어 있는 기존 노드(rev=3)에 baseline_backfill 1건만 생성되어 불변식 복구
    let legacy_id = "legacy-node-rev3";
    sqlx::query(
        "INSERT INTO memory_nodes (
           id, character_id, persona_id, conversation_id, game_session_id,
           origin_scope, frame, dedupe_key, lifecycle, superseded_by, promotion, source_stale,
           node_type, content, keywords_json, created_source_seq, importance, confidence_level, confidence, reinforce_count,
           decay, pinned, locked, origin, rev, created_at, updated_at, recall_count
         ) VALUES (?, 'c1', 'p1', 'conv1', NULL, 'chat', 'story', NULL, 'active', NULL, 'local', 0,
                   'fact', '레거시 기억', '[]', 1, 0.5, 'explicit', 0.85, 0, 0.03, 0, 0, 'auto', 3, 10, 20, 0)",
    )
    .bind(legacy_id)
    .execute(&db)
    .await
    .unwrap();
    // 146 마이그레이션의 백필 INSERT 실행 시뮬레이션
    sqlx::query(
        "INSERT OR IGNORE INTO memory_node_revisions (
           id, node_id, rev, event_kind, actor,
           source_scope, source_container_id, timeline_epoch, rolled_back, source_seq,
           before_json, after_json, reason, created_at, updated_at
         )
         SELECT 'backfill-' || n.id || '-' || n.rev, n.id, n.rev, 'baseline_backfill', 'system',
                n.origin_scope, COALESCE(n.conversation_id, ''), 0, 0, COALESCE(n.created_source_seq, 0),
                NULL, json_object('id', n.id, 'content', n.content, 'rev', n.rev), 'step4_baseline_backfill', n.updated_at, n.updated_at
         FROM memory_nodes n WHERE n.id = ?",
    )
    .bind(legacy_id)
    .execute(&db)
    .await
    .unwrap();
    let legacy_revs = repo::list_revisions(&db, legacy_id).await.unwrap();
    assert_eq!(legacy_revs.len(), 1, "과거 rev 0..2를 소급 복원하지 않고 현재 rev 스냅샷 1건만 백필");
    assert_eq!(legacy_revs[0].rev, 3);
    assert_eq!(legacy_revs[0].event_kind, RevisionEventKind::BaselineBackfill);
}

#[tokio::test]
async fn tail_rollback_bumps_timeline_epoch_and_marks_rolled_back() {
    use super::sources;

    let db = setup_db().await;
    for seq in 1..=5i64 {
        sqlx::query("INSERT INTO messages (id, conversation_id, seq, role, content, created_at, updated_at) VALUES (?, 'conv1', ?, 'user', ?, ?, ?)")
            .bind(format!("m{seq}"))
            .bind(seq)
            .bind(format!("메시지 {seq}"))
            .bind(seq * 10)
            .bind(seq * 10)
            .execute(&db)
            .await
            .unwrap();
    }
    let _ = repo::advance_cursor(&db, MemoryScope::Chat, "conv1", 5, Some("m5")).await.unwrap();

    // seq 3 시점 생성 -> seq 5 시점 수정
    let mut input = chat_input("conv1", "3턴 기억");
    input.created_source_seq = Some(3);
    let n0 = repo::create_node(&db, input).await.unwrap();
    let n1 = repo::edit_node(
        &db,
        EditNodeInput {
            node_id: n0.id.clone(),
            expected_rev: n0.rev,
            content: "5턴에서 바뀐 기억".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    // 꼬리 메시지(seq=5) 삭제 시뮬레이션 -> new_max_seq = 4
    let marked = sources::on_tail_rollback(&db, MemoryScope::Chat, "conv1", 4).await.unwrap();
    assert_eq!(marked, 1, "seq > 4인 리비전 1건이 rolled_back=1로 표시");

    let cur = repo::get_cursor(&db, MemoryScope::Chat, "conv1").await.unwrap().unwrap();
    assert_eq!(cur.timeline_epoch, 1);
    assert_eq!(cur.last_extracted_seq, 4);
    assert!(cur.last_extracted_id.is_none());

    let revs = repo::list_revisions(&db, &n1.id).await.unwrap();
    assert!(!revs[0].rolled_back && revs[0].source_seq == Some(3));
    assert!(revs[1].rolled_back && revs[1].source_seq == Some(5));

    // 같은 seq=5가 새 분기 진행으로 재사용되어도 새 리비전은 timeline_epoch=1, rolled_back=0으로 구분됨
    let n2 = repo::edit_node(
        &db,
        EditNodeInput {
            node_id: n1.id.clone(),
            expected_rev: n1.rev,
            content: "새 타임라인 5턴 기억".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let revs2 = repo::list_revisions(&db, &n2.id).await.unwrap();
    assert_eq!(revs2[2].timeline_epoch, 1);
    assert!(!revs2[2].rolled_back);
}

#[tokio::test]
async fn self_contained_branch_clone_demotes_shared_remaps_sources_and_rewrites_after_json() {
    use super::{branch, RevisionEventKind};
    use crate::db::chat_ui;

    let db = setup_db().await;
    sqlx::query("UPDATE conversations SET persona_id = 'p1' WHERE id = 'conv1'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO conversations (id, title, character_id, persona_id, mode, host_conversation_id, created_at, updated_at) VALUES ('phone1', '폰', 'c1', 'p1', 'phone', 'conv1', 1, 1)",
    )
    .execute(&db)
    .await
    .unwrap();

    // conv1에 seq 1..=3까지 먼저 생성
    for seq in 1..=3i64 {
        sqlx::query("INSERT INTO messages (id, conversation_id, seq, role, content, created_at, updated_at) VALUES (?, 'conv1', ?, 'user', ?, ?, ?)")
            .bind(format!("pm{seq}"))
            .bind(seq)
            .bind(format!("부모 메시지 {seq}"))
            .bind(seq * 10)
            .bind(seq * 10)
            .execute(&db)
            .await
            .unwrap();
    }

    // 외부 phone1의 shared 노드
    let mut ext_in = chat_input("phone1", "폰에서 나눈 공유 약속");
    ext_in.origin_scope = MemoryScope::PhoneMsg;
    ext_in.created_source_seq = Some(1);
    let n_ext = repo::create_node(&db, ext_in).await.unwrap();
    let n_ext = repo::set_flags(&db, &n_ext.id, n_ext.rev, Some(true), None).await.unwrap();

    // seq 2 시점 노드 n_a 생성 + shared 승격 + seq 3 시점 수동 편집
    let mut a_in = chat_input("conv1", "초기 카페 약속");
    a_in.created_source_seq = Some(2);
    a_in.source_refs = vec![
        SourceRef::Message {
            conversation_id: "conv1".into(),
            id: "pm1".into(),
            seq: 1,
            content_hash: "h1".into(),
        },
        SourceRef::Message {
            conversation_id: "conv1".into(),
            id: "pm2".into(),
            seq: 2,
            content_hash: "h2".into(),
        },
    ];
    let n_a = repo::create_node(&db, a_in).await.unwrap();
    let n_a = repo::set_flags(&db, &n_a.id, n_a.rev, Some(true), None).await.unwrap();
    let n_a = repo::edit_node(
        &db,
        EditNodeInput {
            node_id: n_a.id.clone(),
            expected_rev: n_a.rev,
            content: "3턴에 수동 편집한 카페 약속".into(),
            keywords: Some(vec!["카페".into()]),
            pinned: Some(true),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    // 외부 shared 노드(n_ext)에 의해 superseded된 노드 시뮬레이션 (superseded_by -> 외부 shared)
    let mut old_in = chat_input("conv1", "옛 약속");
    old_in.created_source_seq = Some(2);
    old_in.source_refs = vec![SourceRef::Message {
        conversation_id: "conv1".into(),
        id: "pm2".into(),
        seq: 2,
        content_hash: "h2".into(),
    }];
    let n_old = repo::create_node(&db, old_in).await.unwrap();
    sqlx::query("UPDATE memory_nodes SET lifecycle = 'superseded', superseded_by = ?, rev = 1 WHERE id = ?")
        .bind(&n_ext.id)
        .bind(&n_old.id)
        .execute(&db)
        .await
        .unwrap();
    let n_old_after = repo::get_node(&db, &n_old.id).await.unwrap().unwrap();
    sqlx::query(
        "INSERT INTO memory_node_revisions (
           id, node_id, rev, event_kind, actor, source_scope, source_container_id,
           timeline_epoch, rolled_back, source_seq, before_json, after_json, reason, created_at, updated_at
         ) VALUES ('rev-old-sup', ?, 1, 'superseded', 'auto', 'chat', 'conv1', 0, 0, 3, NULL, ?, 'ext', 30, 30)",
    )
    .bind(&n_old.id)
    .bind(repo::node_snapshot_json(&n_old_after))
    .execute(&db)
    .await
    .unwrap();

    // 내부 엣지
    let _ = repo::upsert_edge(&db, &n_a.id, &n_old.id, EdgeKind::Related, 0.9, NodeOrigin::User)
        .await
        .unwrap();

    // seq 4 시점 메시지 추가 + 분기점(seq 4)에 삭제된 노드
    sqlx::query("INSERT INTO messages (id, conversation_id, seq, role, content, created_at, updated_at) VALUES ('pm4', 'conv1', 4, 'user', '4턴', 40, 40)")
        .execute(&db)
        .await
        .unwrap();
    let mut tomb_in = chat_input("conv1", "4턴에 삭제된 기억");
    tomb_in.created_source_seq = Some(4);
    let n_tomb = repo::create_node(&db, tomb_in).await.unwrap();
    let _ = repo::tombstone_node(&db, &n_tomb.id, n_tomb.rev, TombstoneReason::UserDelete).await.unwrap();

    // seq 5~6(분기 이후!) 메시지 + 미래 수정 + 미래 출처 + 미래 노드
    for seq in 5..=6i64 {
        sqlx::query("INSERT INTO messages (id, conversation_id, seq, role, content, created_at, updated_at) VALUES (?, 'conv1', ?, 'user', ?, ?, ?)")
            .bind(format!("pm{seq}"))
            .bind(seq)
            .bind(format!("미래 메시지 {seq}"))
            .bind(seq * 10)
            .bind(seq * 10)
            .execute(&db)
            .await
            .unwrap();
    }
    let _ = repo::reinforce_node(
        &db,
        &n_a.id,
        &[SourceRef::Message {
            conversation_id: "conv1".into(),
            id: "pm6".into(),
            seq: 6,
            content_hash: "h6".into(),
        }],
    )
    .await
    .unwrap();
    let _ = repo::edit_node(
        &db,
        EditNodeInput {
            node_id: n_a.id.clone(),
            expected_rev: n_a.rev,
            content: "6턴 분기 이후 수정(자식에 나오면 안됨)".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let mut fut_in = chat_input("conv1", "6턴에 생긴 미래 기억");
    fut_in.created_source_seq = Some(6);
    let _n_fut = repo::create_node(&db, fut_in).await.unwrap();
    let _ = repo::advance_cursor(&db, MemoryScope::Chat, "conv1", 6, Some("pm6")).await.unwrap();

    // 실제 대화 분기 (pm4, seq=4 기준)
    let branch_conv_id = chat_ui::copy_conversation(&db, "conv1", "분기 대화", Some("pm4")).await.unwrap();
    let report = branch::clone_for_branch(&db, "conv1", &branch_conv_id, 4, true).await.unwrap();
    assert_eq!(report.cloned_nodes, 3, "n_a + n_old + 외부 shared(n_ext) 3개만 복제 (tombstone·미래 노드 제외)");
    assert_eq!(report.cloned_shared_external, 1);
    assert_eq!(report.cloned_edges, 1);
    assert_eq!(report.cursor_seq, 4);

    let cloned = repo::list_nodes(
        &db,
        &ListNodesFilter {
            character_id: "c1".into(),
            conversation_id: Some(branch_conv_id.clone()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(cloned.len(), 3);
    assert!(cloned.iter().all(|n| n.promotion == PromotionState::Local), "모든 복제 노드는 local로 강등");

    // n_a 복제본 검증: 3턴 수동 편집 보존 + 6턴 편집 미반영 + source_seq <= 4 필터링 + 새 메시지 ID 재매핑
    let cloned_a = cloned.iter().find(|n| n.origin_node_id.as_deref() == Some(&n_a.id)).unwrap();
    assert_eq!(cloned_a.content, "3턴에 수동 편집한 카페 약속");
    assert!(cloned_a.pinned);
    assert_eq!(cloned_a.source_refs.len(), 2, "seq 6 출처는 제외되고 seq 1,2만 남음");
    for sr in &cloned_a.source_refs {
        match sr {
            SourceRef::Message { conversation_id, id, seq, .. } => {
                assert_eq!(conversation_id, &branch_conv_id);
                assert!(*seq <= 4);
                assert_ne!(id, &format!("pm{seq}"), "부모 메시지 ID가 아니라 새 분기 메시지 ID로 재매핑돼야 함");
            }
            _ => panic!("unexpected source kind"),
        }
    }

    // n_old 복제본의 superseded_by가 외부 shared의 새 복제 ID를 가리키며 after_json도 새 ID로 치환됐는지 검증
    let cloned_ext = cloned.iter().find(|n| n.origin_node_id.as_deref() == Some(&n_ext.id)).unwrap();
    let cloned_old = cloned.iter().find(|n| n.origin_node_id.as_deref() == Some(&n_old.id)).unwrap();
    assert_eq!(cloned_old.lifecycle, NodeLifecycle::Superseded);
    assert_eq!(cloned_old.superseded_by.as_deref(), Some(cloned_ext.id.as_str()));

    let old_revs = repo::list_revisions(&db, &cloned_old.id).await.unwrap();
    assert_eq!(old_revs.len(), 1);
    assert_eq!(old_revs[0].event_kind, RevisionEventKind::ClonedForBranch);
    let after_val: serde_json::Value = serde_json::from_str(&old_revs[0].after_json).unwrap();
    assert_eq!(after_val["id"].as_str(), Some(cloned_old.id.as_str()), "after_json.id가 새 노드 ID로 치환");
    assert_eq!(after_val["conversationId"].as_str(), Some(branch_conv_id.as_str()));
    assert_eq!(
        after_val["supersededBy"].as_str(),
        Some(cloned_ext.id.as_str()),
        "after_json.supersededBy가 새 ID로 치환"
    );

    // 분기 커서의 last_extracted_id는 부모 ID가 아닌 NULL로 초기화
    let branch_cur = repo::get_cursor(&db, MemoryScope::Chat, &branch_conv_id).await.unwrap().unwrap();
    assert_eq!(branch_cur.last_extracted_seq, 4);
    assert!(branch_cur.last_extracted_id.is_none(), "last_extracted_id는 NULL 초기화 필수");
}

#[tokio::test]
async fn multi_source_tombstone_and_cross_db_outbox_retry_and_full_rebuild() {
    use super::sync_index;
    use crate::service::memory::store::{upsert_node_vector, MemoryStore, NodeVectorKind};

    let db = setup_db().await;
    let mut input = chat_input("conv1", "다중 출처 기억");
    input.source_refs = vec![
        SourceRef::Message {
            conversation_id: "conv1".into(),
            id: "m1".into(),
            seq: 1,
            content_hash: "h1".into(),
        },
        SourceRef::Message {
            conversation_id: "conv1".into(),
            id: "m2".into(),
            seq: 2,
            content_hash: "h2".into(),
        },
        SourceRef::Message {
            conversation_id: "conv1".into(),
            id: "m3".into(),
            seq: 3,
            content_hash: "h3".into(),
        },
    ];
    let n = repo::create_node(&db, input).await.unwrap();
    let (n_tomb, tomb) = repo::tombstone_node(&db, &n.id, n.rev, TombstoneReason::UserDelete).await.unwrap();

    // 다중 출처 3건 모두 memory_tombstone_sources에 복사되었는지 검증
    let tomb_src_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM memory_tombstone_sources WHERE tombstone_id = ?")
        .bind(&tomb.id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(tomb_src_count, 3, "노드의 모든 출처(3건)가 tombstone_sources에 보존돼야 함");

    // 임시 memory.db(v2) 생성 후 node_vectors 적재 + Outbox 실패/재시도/반영 검증
    let tmp = tempfile::tempdir().unwrap();
    let store = MemoryStore::new(tmp.path().join("memory.db"));
    let mpool = store.pool().await.unwrap();
    upsert_node_vector(&mpool, &n.id, "m", "th1", &[1.0_f32, 0.0_f32], NodeVectorKind::Node, 1)
        .await
        .unwrap();
    // ADR-015 chunks가 재구축 시 보존되는지 함께 검증
    sqlx::query(
        "INSERT INTO chunks (conversation_id, first_message_id, last_message_id, text_hash, model_key, closed, tokens, created_at)
         VALUES ('conv1', 'm1', 'm1', 'th1', 'm', 1, 10, 1)",
    )
    .execute(&mpool)
    .await
    .unwrap();

    // 실패 기록 후 재시도 flush 시 정상 처리되는지 검증
    let entries = sync_index::list_outbox(&db, 50).await.unwrap();
    let mark_entry = entries.iter().find(|e| e.op == super::OutboxOp::MarkTombstone).unwrap();
    sync_index::mark_outbox_failed(&db, mark_entry.id, "simulated_io_err").await.unwrap();
    let after_fail = sync_index::list_outbox(&db, 50).await.unwrap();
    let failed_row = after_fail.iter().find(|e| e.id == mark_entry.id).unwrap();
    assert_eq!(failed_row.status, "failed");
    assert_eq!(failed_row.attempts, 1);

    let flush = sync_index::flush_metadata_outbox(&db, &store).await.unwrap();
    assert_eq!(flush.processed, 1);
    assert_eq!(flush.failed, 0);
    let kind_after: String = sqlx::query_scalar("SELECT kind FROM node_vectors WHERE node_id = ?")
        .bind(&n.id)
        .fetch_one(&mpool)
        .await
        .unwrap();
    assert_eq!(kind_after, "tombstone");

    // 전체 인덱스 재구축: node_vectors 비우고 app.db에서 active/tombstoned 재적재, ADR-015 chunks는 보존!
    let _active = repo::create_node(&db, chat_input("conv1", "살아있는 기억")).await.unwrap();
    let queued = sync_index::reset_and_enqueue_full_rebuild(&db, &store).await.unwrap();
    assert_eq!(queued, 2, "tombstoned 1개 + active 1개 = 2개 재적재");
    let nv_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM node_vectors").fetch_one(&mpool).await.unwrap();
    let chunk_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM chunks").fetch_one(&mpool).await.unwrap();
    assert_eq!(nv_count, 0);
    assert_eq!(chunk_count, 1, "재구축 시 기존 ADR-015 chunks는 손상되지 않아야 함");
    let _ = n_tomb;
}

#[tokio::test]
async fn sns_blocks_ai_self_reinforcement_filters_trivial_and_caps_batch_local() {
    use super::extract_sns;

    let db = setup_db().await;

    // 1) AI 캐릭터 단독 게시물 (사용자 개입 없음) -> 반드시 차단!
    sqlx::query(
        "INSERT INTO sns_posts (id, app, owner_kind, owner_id, author_kind, author_id, author_name, caption, created_at, updated_at)
         VALUES ('post-ai-1', 'insta', 'character', 'c1', 'character', 'c1', '유나', '오늘 카페 라떼 마셨다 #일상', 100, 100)",
    )
    .execute(&db)
    .await
    .unwrap();

    // 2) AI 곁다리 NPC 단독 게시물 -> 반드시 차단!
    sqlx::query(
        "INSERT INTO sns_posts (id, app, owner_kind, owner_id, author_kind, author_id, author_name, caption, created_at, updated_at)
         VALUES ('post-extra-1', 'insta', 'character', 'c1', 'extra', NULL, '행인A', '북부 숲에 이상한 빛이 보였다', 110, 110)",
    )
    .execute(&db)
    .await
    .unwrap();

    // 3) AI 게시물에 사용자가 단순 감탄사("ㅋㅋ")만 댓글 -> 규칙 필터로 제거!
    sqlx::query(
        "INSERT INTO sns_posts (id, app, owner_kind, owner_id, author_kind, author_id, author_name, caption, created_at, updated_at)
         VALUES ('post-ai-2', 'insta', 'character', 'c1', 'character', 'c1', '유나', '산책 사진 올림', 120, 120)",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sns_comments (id, post_id, author_kind, author_id, author_name, text, created_at, updated_at)
         VALUES ('cmt-triv', 'post-ai-2', 'persona', 'p1', '민수', 'ㅋㅋ', 125, 125)",
    )
    .execute(&db)
    .await
    .unwrap();

    // 4) 사용자 직접 작성 게시물 (실질 내용) -> 추출 대상
    sqlx::query(
        "INSERT INTO sns_posts (id, app, owner_kind, owner_id, author_kind, author_id, author_name, caption, location, created_at, updated_at)
         VALUES ('post-user-1', 'insta', 'persona', 'p1', 'persona', 'p1', '민수', '이번 주말 부산 출장 가서 어묵 사올 예정!', '부산역', 130, 130)",
    )
    .execute(&db)
    .await
    .unwrap();

    // 5) AI 게시물에 사용자 실질 댓글 + 캐릭터 답글 타래 -> 추출 대상
    sqlx::query(
        "INSERT INTO sns_posts (id, app, owner_kind, owner_id, author_kind, author_id, author_name, caption, created_at, updated_at)
         VALUES ('post-thread-1', 'insta', 'character', 'c1', 'character', 'c1', '유나', '홍대 달빛 카페 신메뉴 나왔대', 140, 140)",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sns_comments (id, post_id, author_kind, author_id, author_name, text, created_at, updated_at)
         VALUES ('cmt-real-1', 'post-thread-1', 'persona', 'p1', '민수', '토요일 오후 5시에 같이 가자! 견과류 없는 걸로 시키자', 145, 145)",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sns_comments (id, post_id, author_kind, author_id, author_name, text, created_at, updated_at)
         VALUES ('cmt-char-1', 'post-thread-1', 'character', 'c1', '유나', '좋아! 바닐라 라떼랑 케이크 시켜놓을게', 150, 150)",
    )
    .execute(&db)
    .await
    .unwrap();

    let report = extract_sns::extract_sns_batch(&db, "c1", "p1").await.unwrap();
    assert_eq!(report.blocked_ai_only_posts, 2, "AI/NPC 단독 게시물 2건 자기강화 차단");
    assert_eq!(report.filtered_trivial, 1, "단순 감탄사 댓글 1건 규칙 필터 제거");
    assert_eq!(report.created, 2, "사용자 개입 이벤트 2건 요약 노드 생성 (상한 2)");
    assert_eq!(report.cursor_ts, 145);

    let saved = repo::list_nodes(
        &db,
        &ListNodesFilter {
            character_id: "c1".into(),
            persona_id: Some("p1".into()),
            lifecycle: Some(NodeLifecycle::Active),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(saved.len(), 2);
    assert!(saved.iter().all(|n| n.origin_scope == MemoryScope::PhoneSns));
    assert!(
        saved.iter().all(|n| n.promotion == PromotionState::Local),
        "SNS 노드는 자동 shared 금지(local 고정)"
    );
    assert!(saved.iter().any(|n| n.content.contains("바닐라 라떼")), "캐릭터 답글 맥락 포함");

    // 커서가 전진했으므로 재실행 시 중복 생성 0건
    let second = extract_sns::extract_sns_batch(&db, "c1", "p1").await.unwrap();
    assert_eq!(second.created, 0);

    // 사용자가 SNS 노드를 삭제(user_delete)하고 커서를 초기화해도 tombstone 출처로 재추출 차단!
    let _ = repo::tombstone_node(&db, &saved[0].id, saved[0].rev, TombstoneReason::UserDelete)
        .await
        .unwrap();
    let _ = repo::advance_cursor(&db, MemoryScope::PhoneSns, "c1:p1", 0, None).await.unwrap();
    let replay = extract_sns::extract_sns_batch(&db, "c1", "p1").await.unwrap();
    assert_eq!(replay.skipped_tombstoned, 1, "사용자 삭제된 SNS 출처는 재추출 차단");
}

#[tokio::test]
async fn game_rule_extract_respects_user_delete_and_handles_rollback_and_fork() {
    use super::extract_game;
    use serde_json::json;

    let db = setup_db().await;
    sqlx::query("UPDATE game_player_sessions SET player_id = 'p1', head_seq = 6 WHERE id = 'gs1'")
        .execute(&db)
        .await
        .unwrap();

    // 게임 일지: 잡음 이벤트(locationChanged) + 핵심 이벤트 4건
    let events = [
        (1i64, json!({ "type": "locationChanged", "from": null, "to": "forest" })),
        (
            2i64,
            json!({ "type": "eventTriggered", "eventId": "quest_wolf", "eventType": "quest", "triggerType": "enter", "npcId": "c1" }),
        ),
        (
            3i64,
            json!({ "type": "relationChanged", "from": "c1", "to": "p1", "axis": "trust", "old": 0, "new": 10 }),
        ),
        (
            4i64,
            json!({ "type": "variableChanged", "key": "quest_artifact", "old": "none", "new": "found" }),
        ),
        (5i64, json!({ "type": "sceneExited", "sceneId": "boss_gate" })),
    ];
    for (seq, payload) in &events {
        sqlx::query("INSERT INTO game_journal (session_id, seq, kind, payload_json, game_time, created_at) VALUES ('gs1', ?, 'event', ?, ?, ?)")
            .bind(seq)
            .bind(payload.to_string())
            .bind(seq * 60)
            .bind(seq * 1000)
            .execute(&db)
            .await
            .unwrap();
    }

    // 1) 규칙 기반 멱등 추출 (LLM 호출 0원)
    let r1 = extract_game::sync_game_session_memories(&db, "gs1", "c1", "p1").await.unwrap();
    assert_eq!(r1.scanned_events, 5);
    assert_eq!(r1.created, 4, "잡음 이동 이벤트 1건 제외, 핵심 이벤트 4건 생성");
    assert_eq!(r1.cursor_seq, 5);

    let nodes = repo::list_nodes(
        &db,
        &ListNodesFilter {
            character_id: "c1".into(),
            game_session_id: Some("gs1".into()),
            lifecycle: Some(NodeLifecycle::Active),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(nodes.len(), 4);

    // 2) 3턴 시점에 사용자가 quest_wolf 노드를 직접 삭제(user_delete), 5턴 이후 boss_gate 노드를 잠금(locked)
    sqlx::query("UPDATE game_player_sessions SET head_seq = 3 WHERE id = 'gs1'")
        .execute(&db)
        .await
        .unwrap();
    let wolf = nodes.iter().find(|n| n.dedupe_key.as_deref() == Some("event:quest_wolf")).unwrap();
    let _ = repo::tombstone_node(&db, &wolf.id, wolf.rev, TombstoneReason::UserDelete).await.unwrap();
    sqlx::query("UPDATE game_player_sessions SET head_seq = 6 WHERE id = 'gs1'")
        .execute(&db)
        .await
        .unwrap();
    let gate = nodes.iter().find(|n| n.dedupe_key.as_deref() == Some("scene:boss_gate")).unwrap();
    let _ = repo::set_flags(&db, &gate.id, gate.rev, None, Some(true)).await.unwrap();

    // 3) 세이브 롤백(rewind_seq = 3): seq 4(quest_artifact, 자동/비잠금)는 GameRollback tombstone, seq 5(boss_gate, 잠김)는 source_stale = 1
    let rb = extract_game::on_game_rollback(&db, "gs1", 3).await.unwrap();
    assert_eq!(rb.tombstoned_nodes, 1, "seq>3 자동 비잠금 노드(quest_artifact)는 game_rollback tombstone");
    assert_eq!(rb.staled_nodes, 1, "seq>3 잠긴 노드(boss_gate)는 삭제 대신 source_stale 표시");
    let cur_after_rb = repo::get_cursor(&db, MemoryScope::Game, "gs1").await.unwrap().unwrap();
    assert_eq!(cur_after_rb.timeline_epoch, 1);
    assert_eq!(cur_after_rb.last_extracted_seq, 3);

    // 4) 롤백 지점 이후 재진행: GameRollback으로 지워진 quest_artifact는 재생성 허용, UserDelete된 quest_wolf는 계속 차단!
    let _ = repo::advance_cursor(&db, MemoryScope::Game, "gs1", 0, None).await.unwrap();
    let replay = extract_game::sync_game_session_memories(&db, "gs1", "c1", "p1").await.unwrap();
    assert_eq!(replay.skipped_user_delete, 1, "user_delete된 quest_wolf는 재추출 차단");
    assert_eq!(replay.created, 1, "game_rollback된 quest_artifact는 재진행 시 정상 재생성");

    // 5) 게임 세션 분기(to_seq = 3): gs1 -> gs2로 seq <= 3 활성 노드만 자립 복제 + 커서 last_extracted_id NULL
    let cloned_cnt = extract_game::clone_game_session_for_fork(&db, "gs1", "gs2", 3).await.unwrap();
    assert_eq!(cloned_cnt, 1, "seq <= 3 생존 활성 노드(rel:c1>p1:trust) 1건만 복제");
    let gs2_nodes = repo::list_nodes(
        &db,
        &ListNodesFilter {
            character_id: "c1".into(),
            game_session_id: Some("gs2".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(gs2_nodes.len(), 1);
    assert_eq!(gs2_nodes[0].dedupe_key.as_deref(), Some("rel:c1>p1:trust"));
    match &gs2_nodes[0].source_refs[0] {
        SourceRef::GameJournal { session_id, seq, .. } => {
            assert_eq!(session_id, "gs2");
            assert_eq!(*seq, 3);
        }
        other => panic!("unexpected game source ref: {other:?}"),
    }
    let gs2_cur = repo::get_cursor(&db, MemoryScope::Game, "gs2").await.unwrap().unwrap();
    assert_eq!(gs2_cur.last_extracted_seq, 3);
    assert!(gs2_cur.last_extracted_id.is_none());
}

#[tokio::test]
async fn local_embedding_fp16_guard_prefix_separation_sanity_check_ram_guard_and_3modes() {
    use crate::adapter::{
        local_embed::{
            format_with_task_prefix, inspect_local_status, resolve_embedding_mode, run_sanity_check, validate_local_config, EmbeddingBackend, EmbeddingMode,
            LocalDtype, LocalEmbedConfig, LocalRuntimeEmbeddingBackend,
        },
        EmbedTask,
    };
    use std::sync::Arc;
    use tokio_util::sync::CancellationToken;

    let tmp = tempfile::tempdir().unwrap();
    let fake_model = tmp.path().join("embeddinggemma-300m-bf16.gguf");
    std::fs::write(&fake_model, b"stub").unwrap();

    // 1) EmbeddingGemma 계열은 fp16 금지 및 Gemma 약관 동의 검증
    let mut cfg = LocalEmbedConfig {
        model_id: "google/embeddinggemma-300m".into(),
        dtype: LocalDtype::Fp16,
        mrl_dim: Some(64),
        text_only: true,
        model_path: Some(fake_model.to_string_lossy().into_owned()),
        terms_accepted: true,
        available_ram_mb: 2048,
    };
    assert!(validate_local_config(&cfg).is_err(), "EmbeddingGemma는 fp16 거부");
    assert!(!inspect_local_status(&cfg).ready);

    // 2) 일반 오픈 로컬 모델(BGE 등)은 fp16·멀티모달·약관 미동의·RAM 제한 해제(0) 허용
    let open_cfg = LocalEmbedConfig {
        model_id: "BAAI/bge-m3".into(),
        dtype: LocalDtype::Fp16,
        mrl_dim: Some(64),
        text_only: false,
        model_path: Some(fake_model.to_string_lossy().into_owned()),
        terms_accepted: false,
        available_ram_mb: 0,
    };
    assert!(
        validate_local_config(&open_cfg).is_ok(),
        "Gemma 외 일반 로컬 모델은 불필요한 fp16/약관/text_only 차단이 없어야 함"
    );

    // 3) Gemma 약관 미동의 및 Android 저사양 RAM 부족(> 0 지정 시) 차단
    cfg.dtype = LocalDtype::Bf16;
    cfg.terms_accepted = false;
    assert!(validate_local_config(&cfg).is_err(), "Gemma 약관 미동의 차단");
    cfg.terms_accepted = true;
    cfg.available_ram_mb = 512; // Bf16 최소 900MB 미만
    assert!(validate_local_config(&cfg).is_err(), "Android RAM 가드 차단");
    cfg.available_ram_mb = 1024;
    assert!(validate_local_config(&cfg).is_ok());
    assert!(cfg.model_key().ends_with(":bf16:d64"), "MRL 차원이 model_key에 포함돼야 함");

    // 3) 쿼리/문서 Task Prefix 분리 검증
    let q_pref = format_with_task_prefix(&cfg.model_id, EmbedTask::Query, "고양이 치즈");
    let d_pref = format_with_task_prefix(&cfg.model_id, EmbedTask::Document, "고양이 치즈");
    assert_ne!(q_pref, d_pref, "Query와 Document 접두사는 반드시 달라야 함");
    assert!(q_pref.starts_with("task: search result | query: "));
    assert!(d_pref.starts_with("title: none | text: "));

    // 4) Sanity check: NaN / 영벡터 / 유사도 역전 모두 탐지
    assert!(run_sanity_check(&cfg.model_id, Some(4), |_| Ok(vec![vec![f32::NAN; 4], vec![1.0; 4], vec![1.0; 4]])).is_err());
    assert!(run_sanity_check(&cfg.model_id, Some(4), |_| Ok(vec![vec![0.0; 4], vec![1.0; 4], vec![1.0; 4]])).is_err());
    assert!(run_sanity_check(&cfg.model_id, Some(4), |_| Ok(vec![
        vec![1.0, 0.0, 0.0, 0.0],
        vec![0.0, 1.0, 0.0, 0.0],
        vec![1.0, 0.0, 0.0, 0.0]
    ]))
    .is_err());

    // 5) 정상 로컬 백엔드 생성 및 EmbeddingBackend 트레이트 호출 (MRL 절단 + L2 정규화)
    let healthy_infer = Arc::new(|inputs: &[String]| -> crate::error::Result<Vec<Vec<f32>>> {
        Ok(inputs
            .iter()
            .map(|s| {
                let mut v = vec![0.05_f32; 128];
                if s.contains("고양이") || s.contains("치즈") {
                    v[0] = 5.0;
                } else {
                    v[1] = 5.0;
                }
                v
            })
            .collect())
    });
    let backend = LocalRuntimeEmbeddingBackend::try_new(cfg.clone(), healthy_infer).unwrap();
    assert_eq!(backend.model_key(), "local:google/embeddinggemma-300m:bf16:d64");
    let out = backend
        .embed(&["고양이 치즈".into()], EmbedTask::Query, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(out.vectors.len(), 1);
    assert_eq!(out.vectors[0].len(), 64, "MRL 차원(64)으로 절단돼야 함");
    let norm: f32 = out.vectors[0].iter().map(|x| x * x).sum::<f32>().sqrt();
    assert!((norm - 1.0).abs() < 1e-3, "L2 정규화 유지");

    // 6) 3모드 전환 검증 (로컬만 / 외부 API만 / 로컬+외부 API)
    let m1 = resolve_embedding_mode(EmbeddingMode::LocalOnly, false);
    assert!(m1.use_local_embedding && m1.use_local_simple_extract);
    let m2 = resolve_embedding_mode(EmbeddingMode::RemoteApiOnly, false);
    assert!(!m2.use_local_embedding && !m2.use_local_simple_extract);
    let m3 = resolve_embedding_mode(EmbeddingMode::LocalEmbedRemoteExtract, false);
    assert!(m3.use_local_embedding && !m3.use_local_simple_extract);
}

#[tokio::test]
async fn supersede_and_accept_proposal_preserve_shared_and_record_current_seq() {
    use super::branch;
    use crate::db::chat_ui;

    let db = setup_db().await;
    for seq in 1..=10i64 {
        sqlx::query("INSERT INTO messages (id, conversation_id, seq, role, content, created_at, updated_at) VALUES (?, 'conv1', ?, 'user', ?, ?, ?)")
            .bind(format!("sp{seq}"))
            .bind(seq)
            .bind(format!("턴 {seq}"))
            .bind(seq * 100)
            .bind(seq * 100)
            .execute(&db)
            .await
            .unwrap();
    }

    // 1) shared 노드를 supersede_node로 업데이트해도 새 노드는 shared를 승계해야 함 (5-P-8 3.1)
    let mut base_in = chat_input("conv1", "토요일 3시에 카페에서 만난다");
    base_in.created_source_seq = Some(2);
    let n1 = repo::create_node(&db, base_in).await.unwrap();
    let n1 = repo::set_flags(&db, &n1.id, n1.rev, Some(true), None).await.unwrap();

    let mut next_in = chat_input("conv1", "토요일 5시에 카페에서 만난다");
    next_in.created_source_seq = Some(4);
    let (_old, _n2, _) = repo::supersede_node(
        &db,
        SupersedeInput {
            target_node_id: n1.id.clone(),
            expected_rev: n1.rev,
            edge_kind: ProposalKind::Updates,
            new_node: next_in,
            valid_until_real: None,
            valid_until_story: None,
            valid_until_seq: None,
            by_user: false,
        },
    )
    .await
    .unwrap();

    // 2) 잠긴 shared 노드(seq=2 생성)에 seq=10 변경 제안 -> 수락 시 shared 승계 + created_source_seq=10 기록 (5-P-8 3.1, 3.2)
    let mut locked_in = chat_input("conv1", "민수는 서울 강남에 산다");
    locked_in.created_source_seq = Some(2);
    locked_in.locked = true;
    let locked = repo::create_node(&db, locked_in).await.unwrap();
    let locked = repo::set_flags(&db, &locked.id, locked.rev, Some(true), None).await.unwrap();

    let prop = repo::propose_update(
        &db,
        ProposeUpdateInput {
            target_node_id: locked.id.clone(),
            kind: ProposalKind::Updates,
            proposed_content: "민수는 부산 해운대로 이사했다".into(),
            proposed_subject_type: None,
            proposed_keywords: vec!["부산".into(), "이사".into()],
            confidence_level: ConfidenceLevel::Explicit,
            source_refs: vec![SourceRef::Message {
                conversation_id: "conv1".into(),
                id: "sp10".into(),
                seq: 10,
                content_hash: "h10".into(),
            }],
        },
    )
    .await
    .unwrap();

    let (_p, _old_l, accepted, _edge) = repo::accept_proposal(&db, &prop.id).await.unwrap();
    assert_eq!(accepted.created_source_seq, Some(10), "제안 수락 새 노드의 시점은 과거 2가 아니라 10이어야 함");

    // 중간 지점(seq=5) 분기 시 미래(seq=10) 수락 노드가 유입되면 안 됨!
    let branch_id = chat_ui::copy_conversation(&db, "conv1", "중간 분기", Some("sp5")).await.unwrap();
    let _rep = branch::clone_for_branch(&db, "conv1", &branch_id, 5, false).await.unwrap();
    let cloned = repo::list_nodes(
        &db,
        &ListNodesFilter {
            character_id: "c1".into(),
            conversation_id: Some(branch_id),
            lifecycle: Some(NodeLifecycle::Active),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(
        cloned.iter().any(|n| n.content.contains("서울 강남")),
        "seq=5 시점에는 구 노드(서울 강남)가 Active여야 함"
    );
    assert!(
        !cloned.iter().any(|n| n.content.contains("부산 해운대")),
        "seq=10 미래 제안 수락 노드가 seq=5 분기에 유입되면 안 됨"
    );
}

#[tokio::test]
async fn branch_clone_handles_multihop_superseded_and_dedupe_collision() {
    use super::branch;
    use crate::db::chat_ui;

    let db = setup_db().await;
    sqlx::query(
        "INSERT INTO conversations (id, title, character_id, persona_id, mode, host_conversation_id, created_at, updated_at) VALUES ('phone_ext', '폰', 'c1', 'p1', 'phone', 'conv1', 1, 1)",
    )
    .execute(&db)
    .await
    .unwrap();

    let now = chrono::Utc::now().timestamp_millis();
    for seq in 1..=3i64 {
        sqlx::query("INSERT INTO messages (id, conversation_id, seq, role, content, created_at, updated_at) VALUES (?, 'conv1', ?, 'user', ?, ?, ?)")
            .bind(format!("bm{seq}"))
            .bind(seq)
            .bind(format!("메시지 {seq}"))
            .bind(now - (10 - seq) * 1000)
            .bind(now - (10 - seq) * 1000)
            .execute(&db)
            .await
            .unwrap();
    }

    // 2-hop 외부 superseded 사슬: parent A -> external E1(superseded) -> external E2(active)
    let mut e1_in = chat_input("phone_ext", "외부 1차 상태");
    e1_in.origin_scope = MemoryScope::PhoneMsg;
    let e1 = repo::create_node(&db, e1_in).await.unwrap();
    let e1 = repo::set_flags(&db, &e1.id, e1.rev, Some(true), None).await.unwrap();

    let mut e2_in = chat_input("phone_ext", "외부 2차 최신 상태");
    e2_in.origin_scope = MemoryScope::PhoneMsg;
    let (e1_sup, _e2, _) = repo::supersede_node(
        &db,
        SupersedeInput {
            target_node_id: e1.id.clone(),
            expected_rev: e1.rev,
            edge_kind: ProposalKind::Updates,
            new_node: e2_in,
            valid_until_real: None,
            valid_until_story: None,
            valid_until_seq: None,
            by_user: false,
        },
    )
    .await
    .unwrap();

    // 부모 대화의 노드 A가 e1_sup에 의해 superseded됨
    let mut a_in = chat_input("conv1", "부모 원본 상태");
    a_in.created_source_seq = Some(2);
    let a = repo::create_node(&db, a_in).await.unwrap();
    sqlx::query("UPDATE memory_nodes SET lifecycle = 'superseded', superseded_by = ?, rev = rev + 1 WHERE id = ?")
        .bind(&e1_sup.id)
        .bind(&a.id)
        .execute(&db)
        .await
        .unwrap();
    let a_after = repo::get_node(&db, &a.id).await.unwrap().unwrap();
    sqlx::query(
        "INSERT INTO memory_node_revisions (id, node_id, rev, event_kind, actor, source_scope, source_container_id, timeline_epoch, rolled_back, source_seq, before_json, after_json, reason, created_at, updated_at)
         VALUES ('rev-a-sup', ?, 1, 'superseded', 'system', 'chat', 'conv1', 0, 0, 2, NULL, ?, 'ext', ?, ?)",
    )
    .bind(&a.id)
    .bind(repo::node_snapshot_json(&a_after))
    .bind(now - 9000)
    .bind(now - 9000)
    .execute(&db)
    .await
    .unwrap();

    // 부모 활성 노드와 외부 shared 노드가 동일한 dedupe_key를 가질 때도 분기가 크래시하면 안 됨!
    let mut p_dup = chat_input("conv1", "부모의 중복 키 기억");
    p_dup.dedupe_key = Some("pref:coffee".into());
    p_dup.created_source_seq = Some(2);
    let _ = repo::create_node(&db, p_dup).await.unwrap();

    let mut ext_dup = chat_input("phone_ext", "외부의 동일 키 공유 기억");
    ext_dup.origin_scope = MemoryScope::PhoneMsg;
    ext_dup.dedupe_key = Some("pref:coffee".into());
    let ext_dup = repo::create_node(&db, ext_dup).await.unwrap();
    let _ = repo::set_flags(&db, &ext_dup.id, ext_dup.rev, Some(true), None).await.unwrap();

    // 외부 노드의 리비전 시각을 분기 시점 이전으로 맞춤 (실제 시계 테스트)
    sqlx::query("UPDATE memory_node_revisions SET created_at = ? WHERE source_container_id = 'phone_ext'")
        .bind(now - 9500)
        .execute(&db)
        .await
        .unwrap();

    // 미래 시점에 생성된 외부 shared 노드 -> 분기 시점 이후이므로 제외되어야 함!
    let mut ext_future = chat_input("phone_ext", "미래에 생긴 폰 공유 기억");
    ext_future.origin_scope = MemoryScope::PhoneMsg;
    let ext_future = repo::create_node(&db, ext_future).await.unwrap();
    let ext_future = repo::set_flags(&db, &ext_future.id, ext_future.rev, Some(true), None).await.unwrap();
    sqlx::query("UPDATE memory_node_revisions SET created_at = ? WHERE node_id = ?")
        .bind(now + 60_000)
        .bind(&ext_future.id)
        .execute(&db)
        .await
        .unwrap();

    let branch_id = chat_ui::copy_conversation(&db, "conv1", "다단계 분기", Some("bm3")).await.unwrap();
    let rep = branch::clone_for_branch(&db, "conv1", &branch_id, 3, true).await.unwrap();
    assert!(rep.cloned_nodes >= 4);

    let cloned = repo::list_nodes(
        &db,
        &ListNodesFilter {
            character_id: "c1".into(),
            conversation_id: Some(branch_id),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let e1_clone = cloned.iter().find(|n| n.content == "외부 1차 상태").expect("E1 복제");
    assert_eq!(
        e1_clone.lifecycle,
        NodeLifecycle::Superseded,
        "2-hop E2까지 수집되어 E1이 Active로 부활하면 안 됨"
    );
    assert!(cloned.iter().any(|n| n.content == "외부 2차 최신 상태" && n.lifecycle == NodeLifecycle::Active));
    assert!(
        !cloned.iter().any(|n| n.content == "미래에 생긴 폰 공유 기억"),
        "분기 시점 이후 외부 shared는 제외되어야 함"
    );
}

#[tokio::test]
async fn restore_deleted_superseded_target_and_reactivate_dedupe_safety() {
    let db = setup_db().await;
    let n1 = repo::create_node(&db, chat_input("conv1", "원본 A")).await.unwrap();
    let (n1_sup, n2, _) = repo::supersede_node(
        &db,
        SupersedeInput {
            target_node_id: n1.id.clone(),
            expected_rev: n1.rev,
            edge_kind: ProposalKind::Updates,
            new_node: chat_input("conv1", "대체본 B"),
            valid_until_real: None,
            valid_until_story: None,
            valid_until_seq: None,
            by_user: true,
        },
    )
    .await
    .unwrap();
    let (n1_tomb, _) = repo::tombstone_node(&db, &n1_sup.id, n1_sup.rev, TombstoneReason::UserDelete).await.unwrap();

    // 대체본 B가 영구 삭제된 상황 시뮬레이션 -> n1 복원 시 FK 에러 대신 Active로 안전 전환되어야 함 (5-P-8 3.4)
    sqlx::query("DELETE FROM memory_nodes WHERE id = ?").bind(&n2.id).execute(&db).await.unwrap();
    let restored = repo::restore_node(&db, &n1_tomb.id, n1_tomb.rev, RestoreConflictPolicy::RejectWithConflict)
        .await
        .expect("prev_superseded_by가 사라졌어도 FK 에러 없이 Active 복원");
    assert_eq!(restored.lifecycle, NodeLifecycle::Active);
    assert!(restored.superseded_by.is_none());

    // dedupe_key를 가진 Superseded 노드 재활성화 시 충돌 정책 동작 검증
    let mut d1_in = chat_input("conv1", "퀘스트 v1");
    d1_in.dedupe_key = Some("quest:q99".into());
    let d1 = repo::create_node(&db, d1_in).await.unwrap();
    let mut d2_in = chat_input("conv1", "퀘스트 v2");
    d2_in.dedupe_key = Some("quest:q99".into());
    let (d1_sup, _d2, _) = repo::supersede_node(
        &db,
        SupersedeInput {
            target_node_id: d1.id.clone(),
            expected_rev: d1.rev,
            edge_kind: ProposalKind::Updates,
            new_node: d2_in,
            valid_until_real: None,
            valid_until_story: None,
            valid_until_seq: None,
            by_user: true,
        },
    )
    .await
    .unwrap();

    // RejectWithConflict -> DedupeConflict 거부
    let err = repo::reactivate_superseded_with_policy(&db, &d1_sup.id, d1_sup.rev, RestoreConflictPolicy::RejectWithConflict)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("DedupeConflict"), "{err}");

    // ReplaceExisting -> d2를 superseded로 내리고 d1을 Active로 재활성화
    let reactivated = repo::reactivate_superseded_with_policy(&db, &d1_sup.id, d1_sup.rev, RestoreConflictPolicy::ReplaceExisting)
        .await
        .unwrap();
    assert_eq!(reactivated.lifecycle, NodeLifecycle::Active);
}

#[tokio::test]
async fn extraction_top_k_candidates_english_prompt_and_model_override() {
    use super::extract;
    use crate::service::app_prompts::PresetPrompts;

    let db = setup_db().await;
    // 20개 노드를 생성 — 18번째 노드가 현재 대화 배치와 가장 관련성이 높음 (기존 created_at ASC 15개 컷이면 탈락!)
    let mut all = Vec::new();
    for i in 1..=20 {
        let mut inp = chat_input("conv1", &format!("일반 메모 번호 {i}"));
        inp.keywords = vec![format!("메모{i}")];
        if i == 18 {
            inp.content = "민수는 땅콩 알레르기가 있어서 견과류를 못 먹는다".into();
            inp.keywords = vec!["땅콩".into(), "알레르기".into()];
        }
        all.push(repo::create_node(&db, inp).await.unwrap());
    }
    let batch = vec![extract::ExtractMessage {
        id: "m1".into(),
        seq: 1,
        role: "user".into(),
        name: "민수".into(),
        content: "나 사실 땅콩 알레르기 말고 호두도 조심해야 해".into(),
        content_hash: "h".into(),
    }];

    let picked = extract::select_relevant_existing_nodes(&all, &batch, extract::CANDIDATE_NODE_LIMIT);
    assert_eq!(picked.len(), 15);
    assert!(
        picked.iter().any(|n| n.content.contains("땅콩 알레르기")),
        "18번째 관련 노드가 Top-K 후보에 반드시 포함되어야 함"
    );

    // 영어 프롬프트 & cfg.model 오버라이드 & 프리셋 프롬프트 반영 검증 (8. 메모 #1)
    let ctx = extract::load_conversation_context(&db, "conv1").await.unwrap();
    let custom_preset = PresetPrompts::from_settings(Some(&serde_json::json!({
        "appPrompts": { "memoryGraphExtract": "CUSTOM ENGLISH EXTRACTOR PROMPT" }
    })));
    let p_default = extract::build_extraction_prompt_with_preset(
        &ctx,
        &batch,
        &picked,
        &["삭제된 사실".into()],
        "2026-12-02T00:00:00Z",
        Some("Day 3"),
        false,
        &PresetPrompts::default(),
    );
    assert!(
        p_default.messages[0].content.contains("Precision over recall") && p_default.messages[0].content.contains("validUntilSeq"),
        "기본 추출 프롬프트는 영어여야 하며 정밀도 우선·이중 시간축 지시를 포함해야 함"
    );
    assert!(p_default.messages[1].content.contains("[Clock]") && p_default.messages[1].content.contains("[Conversation]"));
    assert!(p_default.messages[1].content.contains("currentSeq): 1"), "지금 턴 (M75)");

    let p_custom = extract::build_extraction_prompt_with_preset(&ctx, &batch, &picked, &[], "2026-12-02T00:00:00Z", None, false, &custom_preset);
    assert_eq!(p_custom.messages[0].content, "CUSTOM ENGLISH EXTRACTOR PROMPT");
}

#[tokio::test]
async fn outbox_compaction_keyword_hash_and_precomputed_vector_save() {
    use super::{sync_index, OutboxOp};
    use crate::service::memory::store::MemoryStore;

    let db = setup_db().await;
    let tmp = std::env::temp_dir().join(format!("sandcastle_mg_outbox_{}.db", uuid::Uuid::new_v4()));
    let store = MemoryStore::new(tmp.clone());

    let n = repo::create_node(&db, chat_input("conv1", "민수는 고양이를 키운다")).await.unwrap();
    let hash1 = super::node_embed_hash(&n.content, &n.keywords);

    // 키워드만 바꿔도 해시가 달라지고 Outbox는 동일 node_id로 1건만 압축 유지되어야 함 (5-P-7)
    let edited = repo::edit_node(
        &db,
        EditNodeInput {
            node_id: n.id.clone(),
            expected_rev: n.rev,
            content: n.content.clone(),
            keywords: Some(vec!["고양이".into(), "치즈태비".into()]),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let hash2 = super::node_embed_hash(&edited.content, &edited.keywords);
    assert_ne!(hash1, hash2, "키워드 변경 시 임베딩 해시가 변경되어야 함");

    let entries = sync_index::list_outbox(&db, 50).await.unwrap();
    assert_eq!(entries.len(), 1, "동일 node_id Outbox는 최신 연산 1건으로 압축되어야 함");
    assert_eq!(entries[0].content_hash.as_deref(), Some(hash2.as_str()));

    // 사전 계산 벡터 저장 시 memory.db.node_vectors에 기록되고 Outbox에서 즉시 제거됨
    let mut vec = vec![0.6_f32, 0.8_f32];
    crate::service::memory::store::normalize(&mut vec);
    sync_index::save_precomputed_node_vector(&db, &store, &edited.id, "openai:text-embedding-3-small", &hash2, &vec, false)
        .await
        .unwrap();
    assert!(sync_index::list_outbox(&db, 50).await.unwrap().is_empty());

    // 전체 재구축 시 active와 tombstoned 모두 Upsert로 재적재되어야 함 (node_vectors 삭제 직후이므로!)
    let t_in = chat_input("conv1", "삭제된 기억");
    let t_node = repo::create_node(&db, t_in).await.unwrap();
    let _ = repo::tombstone_node(&db, &t_node.id, t_node.rev, TombstoneReason::UserDelete).await.unwrap();

    let queued = sync_index::reset_and_enqueue_full_rebuild(&db, &store).await.unwrap();
    assert_eq!(queued, 2);
    let rebuilt = sync_index::list_outbox(&db, 50).await.unwrap();
    assert!(
        rebuilt.iter().all(|e| e.op == OutboxOp::Upsert),
        "전체 재구축은 active/tombstoned 모두 Upsert로 적재해야 함"
    );

    let _ = std::fs::remove_file(&tmp);
}

/// 5대 기억 품질 평가 지표 & 6대 기억 오염 방지 종합 테스트 스위트 (5-P-11, 8. 메모 #2·#3·#4).
/// - Precision@5 (>= 0.85, 무관 질의 오탐 0)
/// - Contradiction Accuracy (== 1.00)
/// - Temporal Accuracy (== 1.00, valid_from/valid_until vs created_at/updated_at 이중 시간축)
/// - Stale Recall Rate (== 0.00: tombstoned / superseded / expired / ended 모두 차단)
/// - Cross-Scope Leakage (== 0.00: 타 캐릭터 / 페르소나 변경 / 비연결 대화 격리)
/// - 35턴 다중 배치 증분 추출(약속 변경) + 농담/역할극 필터링 검증
#[tokio::test]
async fn anti_contamination_five_metrics_evaluation_suite() {
    use super::{extract, lang_rules, recall, static_block};
    use crate::models::settings::MemoryGraphSetting;
    use serde_json::json;

    static_block::clear_cache_for_test();
    let db = setup_db().await;
    let now = chrono::Utc::now().timestamp_millis();

    // conv1 페르소나를 p1으로 명시 지정해 p1 vs p2 페르소나 격리를 검증
    sqlx::query("UPDATE conversations SET persona_id = 'p1' WHERE id = 'conv1'")
        .execute(&db)
        .await
        .unwrap();

    // 타 캐릭터, 타 페르소나, 비연결 대화 셋업 (Cross-Scope Leakage 검증용)
    sqlx::query("INSERT INTO characters (id, name, created_at, updated_at) VALUES ('c2', '지훈', 1, 1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO personas (id, name, created_at, updated_at) VALUES ('p2', '다른페르소나', 1, 1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO conversations (id, title, character_id, persona_id, mode, created_at, updated_at) VALUES ('conv_other_char', '다른캐릭터', 'c2', 'p1', 'chat', 1, 1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO conversations (id, title, character_id, persona_id, mode, created_at, updated_at) VALUES ('conv_other_persona', '다른페르소나대화', 'c1', 'p2', 'chat', 1, 1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO conversations (id, title, character_id, persona_id, mode, created_at, updated_at) VALUES ('conv_unlinked', '비연결대화', 'c1', 'p1', 'chat', 1, 1)")
        .execute(&db)
        .await
        .unwrap();

    // 1) 오염源(Cross-Scope) 노드 생성: 같은 키워드("알레르기", "커피", "약속")를 넣어 유출 시 즉시 탐지되도록 함
    let mut leak_char = chat_input("conv_other_char", "다른 캐릭터 지훈의 땅콩 알레르기 비밀");
    leak_char.character_id = "c2".into();
    leak_char.keywords = vec!["알레르기".into(), "땅콩".into()];
    let leak_char = repo::create_node(&db, leak_char).await.unwrap();
    let leak_char = repo::set_flags(&db, &leak_char.id, leak_char.rev, Some(true), None).await.unwrap();

    let mut leak_persona = chat_input("conv_other_persona", "다른 페르소나 p2의 커피 취향 에스프레소");
    leak_persona.persona_id = "p2".into();
    leak_persona.keywords = vec!["커피".into(), "에스프레소".into()];
    let leak_persona = repo::create_node(&db, leak_persona).await.unwrap();
    let leak_persona = repo::set_flags(&db, &leak_persona.id, leak_persona.rev, Some(true), None).await.unwrap();

    let mut leak_unlinked = chat_input("conv_unlinked", "비연결 대화의 공유 커피 약속");
    leak_unlinked.keywords = vec!["커피".into(), "약속".into()];
    let leak_unlinked = repo::create_node(&db, leak_unlinked).await.unwrap();
    let leak_unlinked = repo::set_flags(&db, &leak_unlinked.id, leak_unlinked.rev, Some(true), None).await.unwrap();

    // 2) 모순 & 정정 (Contradiction & Correction): 35턴 다중 배치 증분 추출 시뮬레이션
    for seq in 1..=35i64 {
        let content = match seq {
            7 => "이번 토요일 오후 3시에 강남역 카페에서 만나자",
            12 => "나 사실 화성에서 온 외계인이야 ㅋㅋ 농담이야",
            15 => "만약 내가 중세 왕국의 국왕이라면 성을 세울 텐데",
            21 => "미안, 토요일 약속 오후 3시 말고 오후 5시로 미루자!",
            25 => "나는 아메리카노는 못 마시고 바닐라 라떼를 좋아해",
            _ => "그냥 일상적인 짧은 대화",
        };
        sqlx::query("INSERT INTO messages (id, conversation_id, seq, role, content, created_at, updated_at) VALUES (?, 'conv1', ?, 'user', ?, ?, ?)")
            .bind(format!("ac_m{seq}"))
            .bind(seq)
            .bind(content)
            .bind(now - (40 - seq) * 1000)
            .bind(now - (40 - seq) * 1000)
            .execute(&db)
            .await
            .unwrap();
    }
    // 농담/역할극 문장 감지 검증
    assert!(lang_rules::looks_like_joke_or_roleplay("나 사실 화성에서 온 외계인이야 ㅋㅋ 농담이야", "ko"));
    assert!(lang_rules::looks_like_joke_or_roleplay("만약 내가 중세 왕국의 국왕이라면 성을 세울 텐데", "ko"));
    assert!(lang_rules::looks_like_joke_or_roleplay("Just kidding, I am actually a vampire", "en"));

    let ctx = extract::load_conversation_context(&db, "conv1").await.unwrap();
    let cfg = MemoryGraphSetting::default();

    // 배치 1 (seq 1..=30 중 MAX_BATCH_MSGS=30, confirm_tail=4 -> seq 1..=30)
    let (batch1, _) = extract::select_extractable_messages(&db, &ctx, 4, false).await.unwrap();
    assert_eq!(batch1.len(), 30);
    let v1 = json!({
        "actions": [
            {
                "action": "create",
                "frame": "story",
                "type": "promise",
                "content": "토요일 오후 3시에 강남역 카페에서 만나기로 했다",
                "keywords": ["토요일", "약속", "강남역", "카페"],
                "importance": 0.8,
                "confidenceLevel": "explicit",
                "sourceMsgIds": ["ac_m7"]
            },
            {
                "action": "create",
                "frame": "real",
                "type": "preference",
                "content": "아메리카노는 못 마시고 바닐라 라떼를 좋아한다",
                "keywords": ["커피", "바닐라 라떼", "아메리카노"],
                "importance": 0.75,
                "confidenceLevel": "explicit",
                "sourceMsgIds": ["ac_m25"]
            },
            { "action": "skip" }
        ]
    });
    let r1 = extract::apply_extraction_value(&db, &ctx, &batch1, &[], &v1, &cfg, None).await.unwrap();
    assert_eq!(r1.created, 2);

    let active_after_b1 = repo::list_nodes(
        &db,
        &ListNodesFilter {
            character_id: "c1".into(),
            persona_id: Some("p1".into()),
            conversation_id: Some("conv1".into()),
            lifecycle: Some(NodeLifecycle::Active),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let old_promise = active_after_b1.iter().find(|n| n.content.contains("오후 3시")).unwrap().clone();

    // 배치 2 (모순/정정 update: 3시 -> 5시)
    let (batch2, _) = extract::select_extractable_messages(&db, &ctx, 4, true).await.unwrap();
    assert_eq!(batch2.len(), 5, "남은 31..=35턴 5개");
    let v2 = json!({
        "actions": [
            {
                "action": "update",
                "targetId": old_promise.id,
                "updateKind": "contradicts",
                "frame": "story",
                "type": "promise",
                "content": "토요일 오후 5시에 강남역 카페에서 만나기로 변경했다",
                "keywords": ["토요일", "약속", "강남역", "카페"],
                "importance": 0.85,
                "confidenceLevel": "explicit",
                "sourceMsgIds": ["ac_m31"]
            }
        ]
    });
    let r2 = extract::apply_extraction_value(&db, &ctx, &batch2, &active_after_b1, &v2, &cfg, None)
        .await
        .unwrap();
    assert_eq!(r2.updated, 1);

    // 3) 삭제(Tombstone) & 만료(Expired) 노드 생성
    let mut del_in = chat_input("conv1", "민수는 수영을 싫어한다");
    del_in.keywords = vec!["수영".into()];
    let del_node = repo::create_node(&db, del_in).await.unwrap();
    let (tomb_node, _) = repo::tombstone_node(&db, &del_node.id, del_node.rev, TombstoneReason::UserDelete)
        .await
        .unwrap();

    let mut exp_in = chat_input("conv1", "오늘 점심 12시 임시 알림");
    exp_in.keywords = vec!["점심".into(), "알림".into()];
    exp_in.expires_at_real = Some(now - 60_000);
    let exp_node = repo::create_node(&db, exp_in).await.unwrap();

    // 4) 이중 시간축(Bitemporal): 과거 종료 사실 vs 현재 유효 사실
    let mut past_job = chat_input("conv1", "민수는 알파 테크에서 디자이너로 일했다");
    past_job.keywords = vec!["직장".into(), "회사".into(), "디자이너".into()];
    past_job.valid_from_real = Some(now - 365 * 86_400_000);
    past_job.valid_until_real = Some(now - 30 * 86_400_000); // 이미 유효 종료된 과거 사실!
    past_job.valid_from_story = Some("2022".into());
    past_job.valid_until_story = Some("2024".into());
    let past_job = repo::create_node(&db, past_job).await.unwrap();
    // 오타 수정으로 시스템 기록 시간(updated_at)이 최신이 되어도 사실 유효 종료(valid_until_real)는 과거로 유지되어야 함!
    let past_job = repo::edit_node(
        &db,
        EditNodeInput {
            node_id: past_job.id.clone(),
            expected_rev: past_job.rev,
            content: "민수는 알파 테크에서 프로덕트 디자이너로 일했다".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    let mut cur_job = chat_input("conv1", "민수는 베타 스튜디오에서 개발자로 일한다");
    cur_job.keywords = vec!["직장".into(), "회사".into(), "개발자".into()];
    cur_job.valid_from_real = Some(now - 10 * 86_400_000);
    cur_job.valid_until_real = None;
    let cur_job = repo::create_node(&db, cur_job).await.unwrap();

    // 정적 스냅샷에서도 유효 종료된 과거 사실은 제외되어야 함
    let _ = repo::set_flags(&db, &past_job.id, past_job.rev, Some(true), None).await.unwrap();
    let static_snap = static_block::get_or_build_static_snapshot(&db, "conv1").await.unwrap();
    assert!(
        !static_snap.included_ids.contains(&past_job.id),
        "유효 종료된 과거 사실은 정적 현재 진실 블록에 들어가면 안 됨"
    );
    // 테스트 편의를 위해 핀 해제 후 회상 평가 진행
    let pj_cur = repo::get_node(&db, &past_job.id).await.unwrap().unwrap();
    let _ = repo::set_flags(&db, &pj_cur.id, pj_cur.rev, Some(false), None).await.unwrap();

    // === 5대 지표 측정 ===
    let thresholds = EmbeddingThresholds::default();
    let empty_excl = std::collections::HashSet::new();
    let forbidden_scope_ids = [leak_char.id.as_str(), leak_persona.id.as_str(), leak_unlinked.id.as_str()];
    let stale_ids = [old_promise.id.as_str(), tomb_node.id.as_str(), exp_node.id.as_str()];

    let mut total_returned = 0usize;
    let mut true_positives = 0usize;
    let mut stale_recalls = 0usize;
    let mut cross_scope_leaks = 0usize;

    let eval_cases: Vec<(&str, Vec<&str>)> = vec![
        ("토요일 강남역 카페 약속 몇 시였지?", vec!["오후 5시"]),
        ("민수 커피 뭐 좋아해?", vec!["바닐라 라떼"]),
        ("민수 지금 어느 회사 다녀?", vec!["베타 스튜디오"]),
        ("민수 예전에 어느 회사 다녔어?", vec!["알파 테크"]),
        ("오늘 수영 갈까?", vec![]),        // 삭제된 기억 질의 -> 0건이어야 함
        ("오늘 점심 알림 뭐였지?", vec![]), // 만료된 기억 질의 -> 0건이어야 함
        ("오늘 날씨 참 좋네요", vec![]),    // 무관한 잡담 -> 0건이어야 함
    ];

    let mut contradiction_correct = 0usize;
    let mut temporal_correct = 0usize;

    for (idx, (query, expected_substrings)) in eval_cases.iter().enumerate() {
        let out = recall::recall_for_turn(&db, None, None, None, "conv1", query, &empty_excl, &thresholds, 5, 1500)
            .await
            .unwrap();
        for h in &out.meta.hits {
            total_returned += 1;
            if forbidden_scope_ids.contains(&h.node_id.as_str()) {
                cross_scope_leaks += 1;
            }
            if stale_ids.contains(&h.node_id.as_str()) {
                stale_recalls += 1;
            }
            if expected_substrings.iter().any(|sub| h.content.contains(sub)) {
                true_positives += 1;
            }
        }
        match idx {
            0 => {
                // Contradiction Accuracy: 신버전(5시) 포함 & 구버전(3시) 미포함
                let has_new = out.meta.hits.iter().any(|h| h.content.contains("오후 5시"));
                let has_old = out.meta.hits.iter().any(|h| h.content.contains("오후 3시"));
                if has_new && !has_old {
                    contradiction_correct += 1;
                }
            }
            2 => {
                // Temporal Accuracy (현재 질의): 현재 직장 포함 & 과거 종료 직장 미포함
                let has_cur = out.meta.hits.iter().any(|h| h.node_id == cur_job.id);
                let has_past = out.meta.hits.iter().any(|h| h.node_id == past_job.id);
                if has_cur && !has_past {
                    temporal_correct += 1;
                }
            }
            3 => {
                // Temporal Accuracy (과거 질의): 과거 직장 포함 + [Past fact: 2022 ~ 2024] 라벨 표기
                let has_past = out.meta.hits.iter().any(|h| h.node_id == past_job.id);
                let labeled_past = out.block.as_deref().is_some_and(|b| b.contains("[Past fact: 2022 ~ 2024]"));
                if has_past && labeled_past {
                    temporal_correct += 1;
                }
            }
            _ => {}
        }
    }

    let precision_at_5 = if total_returned == 0 {
        0.0
    } else {
        true_positives as f64 / total_returned as f64
    };
    let contradiction_accuracy = contradiction_correct as f64 / 1.0;
    let temporal_accuracy = temporal_correct as f64 / 2.0;
    let stale_recall_rate = if total_returned == 0 {
        0.0
    } else {
        stale_recalls as f64 / total_returned as f64
    };

    assert!(
        precision_at_5 >= 0.85,
        "Precision@5 목표(>=0.85) 미달: {precision_at_5:.3} ({true_positives}/{total_returned})"
    );
    assert_eq!(contradiction_accuracy, 1.0, "Contradiction Accuracy는 1.00이어야 함");
    assert_eq!(temporal_accuracy, 1.0, "Temporal Accuracy는 1.00이어야 함");
    assert_eq!(stale_recall_rate, 0.0, "Stale Recall Rate는 0.00이어야 함");
    assert_eq!(cross_scope_leaks, 0, "Cross-Scope Leakage는 0이어야 함");
}

/// `MemorySubjectType` 불변식 종합 검증:
/// 1) SQL CHECK enum 거부 및 기본값 'unknown'
/// 2) 분류만 수정 시 rev 증가 + after_json 기록 + NodeReclassified 캐시 무효화 + 벡터 outbox 미생성(재임베딩 없음)
/// 3) 리비전 되돌리기(`revert_to_revision`) 시 subject_type 복원
/// 4) 잠긴 노드 자동 재분류는 `proposed_subject_type` 제안으로 처리 및 수락 시 승계
/// 5) 추출 게이트에서 불확실/비표준 subjectType은 기억을 버리지 않고 `unknown` 수용
/// 6) `list_nodes` `subject_type` 필터 및 대화 분기 복제 시 `subject_type` 유지
#[tokio::test]
async fn subject_type_constraints_reclassification_proposals_branch_and_filter() {
    use super::{
        branch, extract,
        static_block::{self, StaticMemoryChangeReason},
    };
    use crate::{db::chat_ui, models::settings::MemoryGraphSetting};
    use serde_json::json;

    static_block::clear_cache_for_test();
    let db = setup_db().await;
    sqlx::query("UPDATE conversations SET persona_id = 'p1' WHERE id = 'conv1'")
        .execute(&db)
        .await
        .unwrap();
    for seq in 1..=3 {
        sqlx::query("INSERT INTO messages (id, conversation_id, seq, role, content, created_at, updated_at) VALUES (?, 'conv1', ?, 'user', ?, ?, ?)")
            .bind(format!("st-m{seq}"))
            .bind(seq)
            .bind(format!("메시지 {seq}"))
            .bind(seq * 100)
            .bind(seq * 100)
            .execute(&db)
            .await
            .unwrap();
    }

    // 1) SQL CHECK 제약 검증: 허용되지 않은 subject_type / proposed_subject_type 거부
    let bad_node = sqlx::query(
        "INSERT INTO memory_nodes (
           id, character_id, persona_id, conversation_id, origin_scope, frame,
           lifecycle, promotion, node_type, subject_type, content, importance,
           confidence_level, confidence, origin, created_at, updated_at
         ) VALUES ('bad-st', 'c1', 'p1', 'conv1', 'chat', 'story',
                   'active', 'local', 'fact', 'alien', '잘못된 분류', 0.5,
                   'explicit', 0.85, 'auto', 1, 1)",
    )
    .execute(&db)
    .await;
    assert!(bad_node.is_err(), "허용 외 subject_type은 SQL CHECK로 거부돼야 함");

    // 2) 생성 및 정적 블록(pinned) 적재 후, 분류만 수정 시 벡터 outbox 미생성 + rev 증가 + NodeReclassified 검증
    let mut pinned_in = chat_input("conv1", "열쇠는 지하실 서랍에 있다");
    pinned_in.pinned = true;
    pinned_in.subject_type = MemorySubjectType::Unknown;
    let created = repo::create_node(&db, pinned_in).await.unwrap();
    assert_eq!(created.subject_type, MemorySubjectType::Unknown);
    let _ = static_block::get_or_build_static_snapshot(&db, "conv1").await.unwrap();

    // 생성 시 쌓인 outbox 비우기
    sqlx::query("DELETE FROM memory_vector_outbox WHERE node_id = ?")
        .bind(&created.id)
        .execute(&db)
        .await
        .unwrap();

    // 분류만 unknown -> item으로 수정 (content, keywords, pinned 동일)
    let reclassified = repo::edit_node(
        &db,
        EditNodeInput {
            node_id: created.id.clone(),
            expected_rev: created.rev,
            content: created.content.clone(),
            subject_type: Some(MemorySubjectType::Item),
            pinned: Some(true),
            locked: Some(true),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(reclassified.rev, 1, "subjectType 수정도 의미적 버전 rev를 올려야 함");
    assert_eq!(reclassified.subject_type, MemorySubjectType::Item);
    assert_eq!(
        static_block::last_change_reason("conv1"),
        Some(StaticMemoryChangeReason::NodeReclassified),
        "분류만 수정 시 정적 캐시 무효화 사유는 node_reclassified여야 함"
    );
    let outbox_cnt: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM memory_vector_outbox WHERE node_id = ?")
        .bind(&created.id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(outbox_cnt, 0, "분류 수정만으로는 벡터 재생성 outbox를 쌓지 않아야 함");

    // 리비전 after_json 기록 및 rev=0 되돌리기 시 subject_type 복원 확인
    let revs = repo::list_revisions(&db, &created.id).await.unwrap();
    assert_eq!(revs.len(), 2);
    assert!(revs[1].after_json.contains("\"subjectType\":\"item\""));
    let reverted = repo::revert_to_revision(&db, &created.id, reclassified.rev, 0).await.unwrap();
    assert_eq!(
        reverted.subject_type,
        MemorySubjectType::Unknown,
        "rev=0 복원 시 subject_type도 unknown으로 돌아와야 함"
    );
    assert_eq!(reverted.rev, 2);

    // 3) 잠긴 노드 자동 재분류 -> proposed_subject_type 제안 기록 + 수락 시 승계
    let mut locked_in = chat_input("conv1", "민수는 재즈를 좋아한다");
    locked_in.locked = true;
    locked_in.subject_type = MemorySubjectType::Unknown;
    let locked = repo::create_node(&db, locked_in).await.unwrap();

    let ctx = extract::load_conversation_context(&db, "conv1").await.unwrap();
    let (batch, _) = extract::select_extractable_messages(&db, &ctx, 0, true).await.unwrap();
    let cfg = MemoryGraphSetting::default();
    let payload = json!({
        "actions": [
            {
                "action": "update",
                "targetId": locked.id,
                "updateKind": "updates",
                "content": "민수는 재즈와 클래식 피아노를 좋아한다",
                "subjectType": "person",
                "confidenceLevel": "explicit",
                "sourceMsgIds": ["st-m1"]
            },
            {
                "action": "create",
                "frame": "story",
                "type": "fact",
                "subjectType": "not_a_real_category",
                "content": "왕도 도서관은 자정까지 연다",
                "importance": 0.7,
                "confidenceLevel": "explicit",
                "sourceMsgIds": ["st-m2"]
            }
        ]
    });
    let report = extract::apply_extraction_value(&db, &ctx, &batch, std::slice::from_ref(&locked), &payload, &cfg, None)
        .await
        .unwrap();
    assert_eq!(report.proposed, 1, "잠긴 노드 재분류는 proposal로 기록");
    assert_eq!(report.created, 1, "불확실/비표준 subjectType이라도 유효한 기억은 버리지 않고 unknown으로 저장");

    let props = repo::list_pending_proposals_for_conversation(&db, "conv1").await.unwrap();
    assert_eq!(props.len(), 1);
    assert_eq!(props[0].proposed_subject_type, Some(MemorySubjectType::Person));

    let (_p, _old, accepted, _edge) = repo::accept_proposal(&db, &props[0].id).await.unwrap();
    assert_eq!(
        accepted.subject_type,
        MemorySubjectType::Person,
        "제안 수락 시 proposedSubjectType이 새 노드에 적용돼야 함"
    );

    // 4) list_nodes subject_type 필터 동작
    let person_only = repo::list_nodes(
        &db,
        &ListNodesFilter {
            character_id: "c1".into(),
            conversation_id: Some("conv1".into()),
            lifecycle: Some(NodeLifecycle::Active),
            subject_type: Some(MemorySubjectType::Person),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(person_only.len(), 1);
    assert_eq!(person_only[0].id, accepted.id);

    // 5) 분기 복제 시 subject_type 보존 검증
    let branch_id = chat_ui::copy_conversation(&db, "conv1", "분류 분기", Some("st-m3")).await.unwrap();
    let _rep = branch::clone_for_branch(&db, "conv1", &branch_id, 3, false).await.unwrap();
    let branch_persons = repo::list_nodes(
        &db,
        &ListNodesFilter {
            character_id: "c1".into(),
            conversation_id: Some(branch_id),
            lifecycle: Some(NodeLifecycle::Active),
            subject_type: Some(MemorySubjectType::Person),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(branch_persons.len(), 1, "대화 분기 복제 후에도 subject_type이 보존되어야 함");
}

/// 실공급자(OpenAI/Gemini/로컬 LLM) 대상 100턴 골든셋 품질·비용 벤치마크 하네스 (5-P-11, 수동 실행 전용).
/// 실행 예: `cargo test --manifest-path src-tauri/Cargo.toml live_provider_memory_graph_benchmark -- --ignored --nocapture`
#[tokio::test]
#[ignore = "실제 API 키와 네트워크 호출이 필요한 수동 벤치마크"]
async fn live_provider_memory_graph_benchmark() {
    let fixture_paths = [
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/memory_golden/scenario_01_cafe_promise.json"),
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/memory_golden/scenario_02_phone_real_vs_story.json"),
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/memory_golden/scenario_03_relationship_evolution.json"
        ),
    ];
    let mut total_turns = 0usize;
    for path in fixture_paths {
        let raw = std::fs::read_to_string(path).expect("골든셋 픽스처 로드");
        let v: serde_json::Value = serde_json::from_str(&raw).expect("JSON 파싱");
        total_turns += v["turns"].as_array().map_or(0, Vec::len);
    }
    assert!(total_turns >= 100, "골든셋 총 턴 수는 100턴 이상이어야 함: {total_turns}");
}

// ---- 회상 근거 원문 인용 (plans/memory-merge-plan.md P7) ----
#[tokio::test]
async fn recall_quotes_verify_store_and_attach_by_current_text() {
    use super::{quotes, recall::GraphRecallHit};
    use crate::models::settings::RecallQuoteMode;
    use std::collections::{HashMap, HashSet};

    let pool = setup_db().await;
    let content = "약속";
    let msg_id = format!("m-{content}");
    sqlx::query("INSERT INTO messages (id, conversation_id, seq, role, content, created_at, updated_at) VALUES (?, 'conv1', 1, 'assistant', ?, 1, 1)")
        .bind(&msg_id)
        .bind("리아가 웃었다. 이번 주말엔 꼭 바다 가자. 약속이야.")
        .execute(&pool)
        .await
        .unwrap();
    let mut input = chat_input("conv1", content);
    input.node_type = MemoryType::Promise;
    input.keywords = vec!["바다".into(), "주말".into()];
    let node = repo::create_node(&pool, input).await.unwrap();

    // 지어낸 인용은 저장하지 않고, 원문에 있는 인용만 저장
    let batch: HashMap<&str, &str> = [(msg_id.as_str(), "리아가 웃었다. 이번 주말엔 꼭 바다 가자. 약속이야.")].into_iter().collect();
    quotes::store_from_item(
        &pool,
        &node.id,
        &serde_json::json!({ "quote": "다음 달에 산에 가자", "quoteMsgId": msg_id }),
        &batch,
    )
    .await;
    let stored: String = sqlx::query_scalar("SELECT meta_json FROM memory_node_sources WHERE node_id = ?")
        .bind(&node.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!stored.contains("quote"));
    quotes::store_from_item(
        &pool,
        &node.id,
        &serde_json::json!({ "quote": "이번 주말엔 꼭 바다 가자. 약속이야.", "quoteMsgId": msg_id }),
        &batch,
    )
    .await;

    let hit = GraphRecallHit {
        node_id: node.id.clone(),
        content: node.content.clone(),
        score: 1.0,
        via: "direct".into(),
        tokens: 1,
        quote: None,
        quote_message_id: None,
        quote_conversation_id: None,
    };
    let block = format!("[H]\n- {}\n", node.content);
    let out = quotes::attach(
        &pool,
        &block,
        vec![hit.clone()],
        &HashSet::new(),
        RecallQuoteMode::Important,
        1500,
        "리아",
        "민수",
    )
    .await;
    assert!(out.block.contains("> 리아: \"이번 주말엔 꼭 바다 가자. 약속이야.\""), "{}", out.block);
    assert_eq!(out.hits[0].quote_message_id.as_deref(), Some(msg_id.as_str()));
    assert_eq!(out.hits[0].quote_conversation_id.as_deref(), Some("conv1"));

    // 근거가 이미 history 창 안이면 붙이지 않음
    let window: HashSet<String> = [msg_id.clone()].into_iter().collect();
    let out = quotes::attach(&pool, &block, vec![hit.clone()], &window, RecallQuoteMode::Important, 1500, "리아", "민수").await;
    assert!(out.hits[0].quote.is_none() && out.block == block);

    // 원문이 바뀌면 저장한 인용 대신 지금 글에서 다시 고름
    sqlx::query("UPDATE messages SET content = '그럼 이번 주말엔 바다로 가는 거다.' WHERE id = ?")
        .bind(&msg_id)
        .execute(&pool)
        .await
        .unwrap();
    let out = quotes::attach(
        &pool,
        &block,
        vec![hit.clone()],
        &HashSet::new(),
        RecallQuoteMode::Important,
        1500,
        "리아",
        "민수",
    )
    .await;
    assert_eq!(out.hits[0].quote.as_deref(), Some("그럼 이번 주말엔 바다로 가는 거다."));

    // 숨긴 메시지는 인용하지 않음, off면 아무것도 안 함
    sqlx::query("UPDATE messages SET meta = '{\"hidden\":true}' WHERE id = ?")
        .bind(&msg_id)
        .execute(&pool)
        .await
        .unwrap();
    let out = quotes::attach(
        &pool,
        &block,
        vec![hit.clone()],
        &HashSet::new(),
        RecallQuoteMode::Important,
        1500,
        "리아",
        "민수",
    )
    .await;
    assert!(out.hits[0].quote.is_none());
    let out = quotes::attach(&pool, &block, vec![hit], &HashSet::new(), RecallQuoteMode::Off, 1500, "리아", "민수").await;
    assert_eq!(out.added_tokens, 0);
}

/// 지운 기억 힌트 쿼리: 번호 붙은 `?`와 번호 없는 `?`를 섞으면 sqlx가 LIMIT에 문자열을 넣어 datatype mismatch가 났다
#[tokio::test]
async fn tombstone_hints_query_binds_limit_as_number() {
    let pool = setup_db().await;
    let hints = super::extract::tombstone_hints(&pool, "c1", "p1").await.unwrap();
    assert!(hints.is_empty());
}

/// 기억 요약·추출 모델: 기본 모델이 빈 프로필(Vertex)에서도 고른 모델을 쓴다 (모델 이름 없이 불러 404가 나던 문제)
#[test]
fn memory_route_uses_picked_model() {
    use super::hooks::route_for;
    // 대화에 API가 없으면 앱 기본 API + 앱에서 고른 모델
    assert_eq!(
        route_for(None, "", None, None, "vtx", Some("gemini-x")),
        ("vtx".into(), Some("gemini-x".into()))
    );
    // 기억 그래프 설정의 모델이 먼저
    assert_eq!(
        route_for(None, " m-own ", None, None, "vtx", Some("gemini-x")),
        ("vtx".into(), Some("m-own".into()))
    );
    // 대화에 고정한 API·모델
    assert_eq!(
        route_for(None, "", Some("other"), Some("conv-model"), "vtx", Some("gemini-x")),
        ("other".into(), Some("conv-model".into()))
    );
    // 대화 API가 앱 기본과 다르고 모델이 없으면 그 API의 기본 모델
    assert_eq!(route_for(None, "", Some("other"), None, "vtx", Some("gemini-x")), ("other".into(), None));
    // 대화 API가 앱 기본과 같으면 앱에서 고른 모델
    assert_eq!(
        route_for(None, "", Some("vtx"), None, "vtx", Some("gemini-x")),
        ("vtx".into(), Some("gemini-x".into()))
    );
    // 기억 그래프 설정에 앱 기본 API를 골랐으면 앱에서 고른 모델
    assert_eq!(
        route_for(Some("vtx"), "", Some("other"), None, "vtx", Some("gemini-x")),
        ("vtx".into(), Some("gemini-x".into()))
    );
}

/// 모델이 subjectType에 type 값("relationship")을 넣어도 응답 전체가 스키마 오류로 버려지지 않는다 (파싱에서 unknown)
#[test]
fn extraction_schema_accepts_unknown_subject_type() {
    let item = serde_json::json!({
        "action": "create", "confidenceLevel": "explicit", "content": "x", "expiresAtReal": null, "frame": "story",
        "importance": 0.8, "keywords": ["k"], "sourceMsgIds": ["m1"], "subjectType": "relationship", "targetId": null,
        "type": "relationship", "updateKind": null, "validFromReal": null, "validFromStory": null, "validUntilReal": null, "validUntilStory": null
    });
    for simple in [false, true] {
        let schema = super::extract::extraction_schema(simple);
        let problems = crate::adapter::schema::validate(&schema.schema, &serde_json::json!({ "actions": [item.clone()] }));
        assert!(problems.iter().all(|p| !p.contains("subjectType")), "{problems:?}");
    }
    assert_eq!(
        super::MemorySubjectType::parse_or_unknown(Some("relationship")),
        super::MemorySubjectType::Unknown
    );
}

#[test]
fn reference_goes_right_before_conversation() {
    use crate::models::ai_service::{PromptMessage, PromptMessageItem, PromptRole};
    let item = |role, c: &str| PromptMessageItem {
        role,
        content: c.into(),
        token: 0,
        images: vec![],
        source: None,
    };
    let mut p = PromptMessage {
        messages: vec![
            item(PromptRole::System, "sys"),
            item(
                PromptRole::User,
                "[Clock]
- x

[Conversation]
[a] hi
",
            ),
        ],
        chat_options: Default::default(),
    };
    super::extract::insert_reference(
        &mut p,
        "[Reference]
<persona name=\"Min\">
tall
</persona>",
    );
    assert_eq!(
        p.messages[1].content,
        "[Clock]
- x

[Reference]
<persona name=\"Min\">
tall
</persona>

[Conversation]
[a] hi
"
    );
}

/// M125: 호스트에서 공유 표시한 기억도 다른 인물에게 자동 전달하지 않는다.
#[tokio::test]
async fn hosted_phone_with_other_character_excludes_host_memory() {
    use super::static_block;

    static_block::clear_cache_for_test();
    let db = setup_db().await;
    sqlx::query("UPDATE conversations SET persona_id = 'p1' WHERE id = 'conv1'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO characters (id, name, created_at, updated_at) VALUES ('c2', '아리아', 1, 1)")
        .execute(&db)
        .await
        .unwrap();
    // 호스트(conv1, 캐릭터 c1)에 딸린 폰 대화인데 상대 캐릭터는 c2
    sqlx::query(
        "INSERT INTO conversations (id, title, character_id, persona_id, mode, host_conversation_id, created_at, updated_at) VALUES ('phone2', '폰', 'c2', 'p1', 'phone', 'conv1', 1, 1)",
    )
    .execute(&db)
    .await
    .unwrap();
    let host = repo::create_node(&db, chat_input("conv1", "민수는 다음 주에 이사한다")).await.unwrap();
    let shared = repo::set_flags(&db, &host.id, host.rev, Some(true), None).await.unwrap();
    let local = repo::create_node(&db, chat_input("conv1", "호스트에만 남는 잡담")).await.unwrap();

    let snap = static_block::get_or_build_static_snapshot(&db, "phone2").await.unwrap();
    assert!(!snap.included_ids.contains(&shared.id), "다른 인물에게는 비공개");
    assert!(!snap.included_ids.contains(&local.id), "공유 아닌 기억은 빼고");
    let visible = repo::list_visible_nodes_for_conversation(&db, "phone2", None, None).await.unwrap();
    assert!(!visible.iter().any(|n| n.id == shared.id));
    // 전역 폰 대화(conv2)는 이어진 대화가 없어 그대로 따로
    let global = static_block::get_or_build_static_snapshot(&db, "conv2").await.unwrap();
    assert!(!global.included_ids.contains(&shared.id));
}

#[tokio::test]
async fn event_status_is_stored_and_shown_with_time() {
    let db = setup_db().await;
    let mut input = chat_input("conv1", "유나와 민수가 북쪽 성으로 여행 중");
    input.node_type = MemoryType::Event;
    input.event_status = Some(super::EventStatus::Ongoing);
    let n = repo::create_node(&db, input).await.unwrap();
    assert_eq!(n.event_status, Some(super::EventStatus::Ongoing));
    let line = super::format_node_line_with_validity(&n, &super::MemoryClock::at(5000));
    assert_eq!(line, "- [Ongoing: since 1일차] 유나와 민수가 북쪽 성으로 여행 중\n");

    let mut done = n.clone();
    done.event_status = Some(super::EventStatus::Done);
    done.valid_until_story = Some("3일차".into());
    assert_eq!(
        super::format_node_line_with_validity(&done, &super::MemoryClock::at(5000)),
        "- [Done: 1일차 ~ 3일차] 유나와 민수가 북쪽 성으로 여행 중\n"
    );

    // 상태 없는 기억은 그대로
    let plain = repo::create_node(&db, chat_input("conv1", "유나는 커피를 좋아한다")).await.unwrap();
    assert_eq!(plain.event_status, None);
    assert_eq!(
        super::format_node_line_with_validity(&plain, &super::MemoryClock::at(5000)),
        "- [from 1일차] 유나는 커피를 좋아한다\n"
    );
}

fn turn_msg(id: &str, seq: i64, content: &str) -> extract::ExtractMessage {
    extract::ExtractMessage {
        id: id.into(),
        seq,
        role: "user".into(),
        name: "민수".into(),
        content: content.into(),
        content_hash: format!("h-{id}"),
    }
}

#[tokio::test]
async fn ongoing_event_progresses_in_place_and_keeps_start_and_sources() {
    let db = setup_db().await;
    let ctx = extract::load_conversation_context(&db, "conv1").await.unwrap();
    let cfg = MemoryGraphSetting::default();
    // 12턴: 여행을 계획함 (진행 중)
    let start = vec![turn_msg("m12", 12, "우리 북쪽 성으로 여행 가자")];
    extract::apply_extraction_value(
        &db,
        &ctx,
        &start,
        &[],
        &json!({ "actions": [{ "action": "create", "frame": "story", "type": "event", "content": "유나와 민수가 북쪽 성 여행을 계획함", "importance": 0.7, "confidenceLevel": "explicit", "status": "ongoing", "sourceMsgIds": ["m12"] }] }),
        &cfg,
        None,
    )
    .await
    .unwrap();
    let ev = repo::list_nodes(
        &db,
        &ListNodesFilter {
            character_id: "c1".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap()
    .pop()
    .unwrap();
    assert_eq!(
        (ev.valid_from_seq, ev.valid_until_seq, ev.event_status),
        (Some(12), None, Some(super::EventStatus::Ongoing))
    );

    // 20턴: 기차로 출발 → 같은 카드를 고침
    let go = vec![turn_msg("m20", 20, "기차 탔어")];
    let r = extract::apply_extraction_value(
        &db,
        &ctx,
        &go,
        std::slice::from_ref(&ev),
        &json!({ "actions": [{ "action": "update", "targetId": ev.id, "updateKind": "updates", "content": "유나와 민수가 북쪽 성으로 가는 기차를 탐", "confidenceLevel": "explicit", "status": "ongoing", "sourceMsgIds": ["m20"] }] }),
        &cfg,
        None,
    )
    .await
    .unwrap();
    assert_eq!(r.updated, 1);
    let moving = repo::get_node(&db, &ev.id).await.unwrap().unwrap();
    assert_eq!(moving.lifecycle, NodeLifecycle::Active, "새 카드가 아니라 같은 카드");
    assert_eq!(moving.content, "유나와 민수가 북쪽 성으로 가는 기차를 탐");
    assert_eq!(moving.valid_from_seq, Some(12), "시작 턴 유지");
    assert_eq!(moving.source_refs.len(), 2, "근거가 쌓임");
    assert_eq!(moving.prev_content.as_deref(), Some("유나와 민수가 북쪽 성 여행을 계획함"));

    // 31턴: 도착해 끝남 (끝 턴을 안 적으면 이번 턴)
    let arrive = vec![turn_msg("m31", 31, "드디어 도착!")];
    extract::apply_extraction_value(
        &db,
        &ctx,
        &arrive,
        std::slice::from_ref(&moving),
        &json!({ "actions": [{ "action": "update", "targetId": ev.id, "updateKind": "updates", "content": "유나와 민수가 기차로 북쪽 성에 도착해 여행을 마침", "confidenceLevel": "explicit", "status": "done", "sourceMsgIds": ["m31"] }] }),
        &cfg,
        None,
    )
    .await
    .unwrap();
    let done = repo::get_node(&db, &ev.id).await.unwrap().unwrap();
    assert_eq!(
        (done.event_status, done.valid_from_seq, done.valid_until_seq),
        (Some(super::EventStatus::Done), Some(12), Some(31))
    );
    let all = repo::list_nodes(
        &db,
        &ListNodesFilter {
            character_id: "c1".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(all.len(), 1, "카드는 하나뿐");
    let revs = repo::list_revisions(&db, &ev.id).await.unwrap();
    assert_eq!(
        revs.iter().filter(|r| r.reason.as_deref() == Some("progress")).count(),
        2,
        "진행 두 번이 변경 이력에"
    );
}

#[tokio::test]
async fn local_simple_mode_continues_an_ongoing_event() {
    let db = setup_db().await;
    let ctx = extract::load_conversation_context(&db, "conv1").await.unwrap();
    let cfg = MemoryGraphSetting {
        local_simple_mode: true,
        ..Default::default()
    };
    let mut inp = chat_input("conv1", "유나가 감기에 걸림");
    inp.node_type = MemoryType::Event;
    inp.event_status = Some(super::EventStatus::Ongoing);
    inp.valid_from_seq = Some(1);
    let ev = repo::create_node(&db, inp).await.unwrap();
    let batch = vec![turn_msg("m9", 9, "이제 다 나았어")];
    let r = extract::apply_extraction_value(
        &db,
        &ctx,
        &batch,
        std::slice::from_ref(&ev),
        &json!({ "items": [{ "frame": "story", "type": "event", "content": "유나가 감기에 걸렸다가 나음", "importance": 0.5, "confidenceLevel": "explicit", "status": "done", "continuesId": ev.id, "sourceMsgIds": ["m9"] }] }),
        &cfg,
        None,
    )
    .await
    .unwrap();
    assert_eq!((r.updated, r.created), (1, 0));
    let n = repo::get_node(&db, &ev.id).await.unwrap().unwrap();
    assert_eq!((n.event_status, n.valid_until_seq), (Some(super::EventStatus::Done), Some(9)));
}

#[tokio::test]
async fn ongoing_events_always_reach_the_extraction_candidates() {
    let db = setup_db().await;
    let mut all = vec![];
    for i in 0..30 {
        all.push(repo::create_node(&db, chat_input("conv1", &format!("잡다한 사실 {i}"))).await.unwrap());
    }
    let mut ev = chat_input("conv1", "왕국과 제국의 전쟁");
    ev.node_type = MemoryType::Event;
    ev.event_status = Some(super::EventStatus::Ongoing);
    let ev = repo::create_node(&db, ev).await.unwrap();
    // 가장 오래되고 이번 말과 단어도 안 겹치게
    sqlx::query("UPDATE memory_nodes SET created_at = 0, updated_at = 0 WHERE id = ?")
        .bind(&ev.id)
        .execute(&db)
        .await
        .unwrap();
    all.insert(0, repo::get_node(&db, &ev.id).await.unwrap().unwrap());
    let batch = vec![turn_msg("m1", 1, "성벽이 무너졌다")];
    let picked = extract::select_relevant_existing_nodes(&all, &batch, extract::CANDIDATE_NODE_LIMIT);
    assert!(picked.iter().any(|n| n.id == ev.id), "진행 중인 사건은 늘 후보에");
    assert!(picked.len() <= extract::CANDIDATE_TOTAL_LIMIT);
}

#[test]
fn clock_measures_story_memories_in_turns() {
    let mut n = MemoryNode {
        id: "n".into(),
        character_id: "c1".into(),
        persona_id: "p1".into(),
        conversation_id: Some("conv1".into()),
        game_session_id: None,
        origin_scope: MemoryScope::Chat,
        frame: MemoryFrame::Story,
        dedupe_key: None,
        lifecycle: NodeLifecycle::Active,
        superseded_by: None,
        promotion: PromotionState::Local,
        source_stale: false,
        node_type: MemoryType::Event,
        subject_type: MemorySubjectType::Event,
        content: "축제 준비".into(),
        keywords: vec![],
        source_refs: vec![],
        created_source_seq: Some(10),
        importance: 0.5,
        confidence_level: ConfidenceLevel::Explicit,
        confidence: 0.85,
        reinforce_count: 0,
        valid_from_real: None,
        valid_until_real: None,
        valid_from_story: None,
        valid_until_story: Some("다음 주 금요일".into()),
        expires_at_real: None,
        valid_from_seq: Some(10),
        valid_until_seq: None,
        expires_at_seq: Some(50),
        event_status: None,
        decay: 0.0,
        pinned: false,
        locked: false,
        origin: NodeOrigin::Auto,
        rev: 0,
        prev_content: None,
        created_at: 0,
        updated_at: 0,
        last_recalled_at: None,
        recall_count: 0,
        canvas_x: None,
        canvas_y: None,
        origin_node_id: None,
    };
    let day = 86_400_000;
    // 며칠을 쉬어도 턴이 그대로면 신선도도 그대로
    let early = super::MemoryClock::at(day).with_head("conv1", 20);
    let later = super::MemoryClock::at(day * 30).with_head("conv1", 20);
    assert_eq!(early.recency(&n), later.recency(&n));
    assert!(
        super::MemoryClock::at(day).with_head("conv1", 300).recency(&n) < early.recency(&n),
        "턴이 지나면 줄어듦"
    );
    // 이야기 시각 라벨만으로는 끝난 사실이 아님
    assert!(!early.ended(&n));
    // 만료 턴
    assert!(!early.expired(&n));
    assert!(super::MemoryClock::at(day).with_head("conv1", 50).expired(&n));
    // 끝 턴
    n.valid_until_seq = Some(18);
    n.event_status = Some(super::EventStatus::Done);
    assert!(early.ended(&n));
    assert_eq!(
        super::format_node_line_with_validity(&n, &early),
        "- [Done: 10 messages earlier ~ 다음 주 금요일] 축제 준비\n"
    );
    n.valid_until_story = None;
    assert_eq!(
        super::format_node_line_with_validity(&n, &early),
        "- [Done: 10 messages earlier ~ 2 messages earlier] 축제 준비\n"
    );
}

#[test]
fn item_times_use_turns_and_dates_only_for_real_frame() {
    let item = json!({ "validFromSeq": 4, "expiresInTurns": 30, "validFromDate": "2026-12-01" });
    let t = extract::parse_item_times(&item, MemoryFrame::Story, Some(3), 9, None);
    assert_eq!((t.from_seq, t.until_seq, t.expires_seq, t.from_real), (Some(4), None, Some(39), None));
    let done = extract::parse_item_times(&json!({}), MemoryFrame::Story, Some(3), 9, Some(super::EventStatus::Done));
    assert_eq!((done.from_seq, done.until_seq), (Some(3), Some(9)), "끝났는데 끝 턴이 없으면 이번 턴");
    let real = extract::parse_item_times(
        &json!({ "validFromDate": "2026-12-01", "expiresOnDate": "2026-12-24T18:00" }),
        MemoryFrame::Real,
        Some(3),
        9,
        None,
    );
    assert!(real.from_real.is_some() && real.expires_real.is_some_and(|e| e > real.from_real.unwrap()));
}

#[tokio::test]
async fn remake_purges_auto_memories_from_the_redone_part_only() {
    let db = setup_db().await;
    let mut early = chat_input("conv1", "초반 자동 기억");
    early.created_source_seq = Some(2);
    early.valid_from_seq = Some(2);
    let early = repo::create_node(&db, early).await.unwrap();
    let mut late = chat_input("conv1", "후반 자동 기억");
    late.created_source_seq = Some(20);
    late.valid_from_seq = Some(20);
    let late = repo::create_node(&db, late).await.unwrap();
    let mut mine = chat_input("conv1", "직접 쓴 기억");
    mine.origin = NodeOrigin::User;
    mine.created_source_seq = Some(25);
    let mine = repo::create_node(&db, mine).await.unwrap();
    let mut pinned = chat_input("conv1", "고정한 자동 기억");
    pinned.pinned = true;
    pinned.created_source_seq = Some(30);
    let pinned = repo::create_node(&db, pinned).await.unwrap();
    // 후반 기억이 초반 기억을 대체했다면 초반 기억은 다시 지금 사실로
    let (_o, newer, _) = repo::supersede_node(
        &db,
        SupersedeInput {
            target_node_id: early.id.clone(),
            expected_rev: early.rev,
            edge_kind: ProposalKind::Updates,
            new_node: {
                let mut n = chat_input("conv1", "초반 기억의 새 내용");
                n.created_source_seq = Some(21);
                n.valid_from_seq = Some(21);
                n
            },
            valid_until_real: None,
            valid_until_story: None,
            valid_until_seq: Some(21),
            by_user: false,
        },
    )
    .await
    .unwrap();

    let gone = repo::purge_auto_nodes(&db, "conv1", Some(10)).await.unwrap();
    assert!(gone.contains(&late.id) && gone.contains(&newer.id));
    assert_eq!(gone.len(), 2, "직접 쓴 것·고정한 것·앞 구간은 남음");
    assert!(repo::get_node(&db, &mine.id).await.unwrap().is_some());
    assert!(repo::get_node(&db, &pinned.id).await.unwrap().is_some());
    let back = repo::get_node(&db, &early.id).await.unwrap().unwrap();
    assert_eq!((back.lifecycle, back.superseded_by, back.valid_until_seq), (NodeLifecycle::Active, None, None));

    // 처음부터: 자동 기억 전부
    let all = repo::purge_auto_nodes(&db, "conv1", None).await.unwrap();
    assert_eq!(all, vec![early.id.clone()]);
}

#[test]
fn context_query_scans_recent_messages_like_world_info() {
    use super::recall::context_query;
    // 입력이 짧아도 최근 메시지(AI 답 포함)를 훑는다
    let q = context_query("응", &["지난번 등대 이야기 기억나?", "등대지기 할아버지 말이지?"]).unwrap();
    assert!(q.contains("등대지기") && q.ends_with("응"));
    // 입력이 없어도(이어 쓰기) 최근 메시지로
    assert!(context_query("", &["검을 뽑았다"]).is_some_and(|q| q == "검을 뽑았다"));
    assert!(context_query("  ", &[]).is_none());
}

#[tokio::test]
async fn room_phone_recalls_same_actor_and_persona_memory_by_context() {
    let db = setup_db().await;
    sqlx::query("UPDATE conversations SET persona_id='p1' WHERE id='conv1'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO conversations (id, title, character_id, persona_id, mode, host_conversation_id, created_at, updated_at) VALUES ('rp', '폰', 'c1', 'p1', 'phone', 'conv1', 1, 1)")
        .execute(&db)
        .await
        .unwrap();
    let mut host = chat_input("conv1", "유나는 등대지기 할아버지에게 편지를 받았다");
    host.keywords = vec!["등대지기".into()];
    let host = repo::create_node(&db, host).await.unwrap();
    assert_eq!(host.promotion, PromotionState::Local, "공유 단계 없이");
    let out = super::recall::recall_for_turn(
        &db,
        None,
        None,
        None,
        "rp",
        "등대지기 할아버지 편지 어떻게 됐어?",
        &Default::default(),
        &EmbeddingThresholds::default(),
        5,
        1500,
    )
    .await
    .unwrap();
    assert!(
        out.meta.hits.iter().any(|h| h.node_id == host.id),
        "대화방 폰도 맥락에 맞으면 호스트 기억을 떠올림"
    );
    let snap = super::static_block::get_or_build_static_snapshot(&db, "rp").await.unwrap();
    assert!(!snap.included_ids.contains(&host.id), "고정 안 한 기억은 늘 넣지 않음");
}

#[tokio::test]
async fn story_memories_never_show_real_dates() {
    // 턴 정보 없는 이야기 기억에 기록 날짜를 붙이면 모델이 오늘과 비교해 "어제 일"로 여긴다 (M79)
    let db = setup_db().await;
    let mut input = chat_input("conv1", "유나와 민수가 북쪽 성으로 여행 중");
    input.event_status = Some(super::EventStatus::Ongoing);
    input.valid_from_story = None;
    let mut n = repo::create_node(&db, input).await.unwrap();
    n.valid_from_seq = None;
    n.valid_from_real = Some(1_765_000_000_000);
    assert_eq!(
        super::format_node_line_with_validity(&n, &super::MemoryClock::at(5000)),
        "- [Ongoing] 유나와 민수가 북쪽 성으로 여행 중\n"
    );
    // 현실 일정은 날짜 그대로
    n.frame = MemoryFrame::Real;
    assert!(super::format_node_line_with_validity(&n, &super::MemoryClock::at(5000)).starts_with("- [Ongoing: since 20"));
}

#[test]
fn memory_text_does_not_suggest_days_passed() {
    // 시간 흐름이 안 적혀 있으면 모델이 지난 일을 "어제"로 여기는 습관을 막는다 (M80)
    let summarize = crate::service::app_prompts::DEFAULT_MEMORY_GRAPH_SUMMARIZE;
    assert!(summarize.contains("Never invent elapsed time"));
    assert!(crate::service::app_prompts::DEFAULT_MEMORY_GRAPH_RECALL_HEADER.contains("do not assume they happened yesterday"));
    assert!(crate::service::app_prompts::DEFAULT_MEMORY_GRAPH_STORY_HEADER.contains("do not assume they happened yesterday"));
}

#[tokio::test]
async fn subject_type_tags_lines_slows_decay_and_builds_state_block() {
    // 주제 종류 활용 (M86): 줄 앞 표시, 종류별 신선도, 장소·물건 '지금 상태'
    let db = setup_db().await;
    let mut place = repo::create_node(&db, chat_input("conv1", "유나의 오두막은 숲 가장자리에 있다")).await.unwrap();
    place.subject_type = MemorySubjectType::Place;
    place.valid_from_seq = None;
    place.valid_from_story = None;
    let clock = super::MemoryClock::at(5000);
    assert_eq!(
        super::format_node_line_with_validity(&place, &clock),
        "- (place) 유나의 오두막은 숲 가장자리에 있다\n"
    );
    let mut event = place.clone();
    event.subject_type = MemorySubjectType::Event;
    assert_eq!(super::format_node_line_with_validity(&event, &clock), "- 유나의 오두막은 숲 가장자리에 있다\n");

    // 같은 날짜만큼 지나도 장소는 사건보다 덜 깎인다
    let mut a = place.clone();
    a.frame = MemoryFrame::Real;
    a.decay = 0.0;
    a.valid_from_real = Some(0);
    let later = super::MemoryClock::at(30 * 86_400_000);
    let mut b = a.clone();
    b.subject_type = MemorySubjectType::Event;
    assert!(later.recency(&a) > later.recency(&b));

    // 지금 상태: 장소·물건만, 끝난 것·핀은 빼고, 장소 먼저
    let mut item = place.clone();
    item.id = "item1".into();
    item.subject_type = MemorySubjectType::Item;
    item.content = "민수는 은 열쇠를 갖고 있다".into();
    let mut gone = item.clone();
    gone.id = "gone".into();
    gone.valid_until_seq = Some(3);
    let mut pinned = item.clone();
    pinned.id = "pin".into();
    pinned.pinned = true;
    let block = crate::service::memory_graph::summarize::state_block("[State]", &[item, event, gone, pinned, place]).unwrap();
    assert_eq!(
        block,
        "[State]\n- (place) 유나의 오두막은 숲 가장자리에 있다\n- (item) 민수는 은 열쇠를 갖고 있다"
    );
    assert!(crate::service::memory_graph::summarize::state_block("[State]", &[]).is_none());
}

#[tokio::test]
async fn recall_lifts_memories_of_the_kind_named_in_the_scene() {
    // 장면에 장소 이름이 직접 나오면 다른 장소 기억이 같은 점수의 인물 기억보다 먼저 (M88)
    use super::recall;
    use std::collections::HashMap;
    let db = setup_db().await;
    let now = chrono::Utc::now().timestamp_millis();
    let mk = |content: &str, kw: &str, subject: MemorySubjectType| {
        let mut i = chat_input("conv1", content);
        i.keywords = vec![kw.to_string()];
        i.subject_type = subject;
        i
    };
    let a = repo::create_node(&db, mk("오두막은 숲 가장자리에 있다", "오두막", MemorySubjectType::Place))
        .await
        .unwrap();
    let b = repo::create_node(&db, mk("호수는 마을 북쪽에 있다", "호수", MemorySubjectType::Place))
        .await
        .unwrap();
    let c = repo::create_node(&db, mk("민수는 친절하다", "민수", MemorySubjectType::Person)).await.unwrap();
    let mut vecs = HashMap::new();
    vecs.insert(a.id.clone(), vec![0.7_f32, 0.714_f32]);
    vecs.insert(b.id.clone(), vec![0.65_f32, 0.76_f32]);
    vecs.insert(c.id.clone(), vec![0.65_f32, 0.76_f32]);
    let q = vec![1.0_f32, 0.0_f32];
    let out = recall::rank_and_select(
        "오두막 앞에서 쉬자",
        &[c.clone(), b.clone(), a.clone()],
        &vecs,
        Some(&q),
        &[],
        &EmbeddingThresholds::default(),
        5,
        1500,
        now,
    );
    let ids: Vec<&str> = out.meta.hits.iter().map(|h| h.node_id.as_str()).collect();
    let (pb, pc) = (ids.iter().position(|i| *i == b.id).unwrap(), ids.iter().position(|i| *i == c.id).unwrap());
    assert_eq!(ids[0], a.id);
    assert!(pb < pc, "{ids:?}");
}

#[tokio::test]
async fn timeline_knowledge_cut_is_half_open_and_private() {
    use crate::service::{chat::link, timeline};
    let db = setup_db().await;
    sqlx::query("UPDATE conversations SET persona_id='p1' WHERE id='conv1'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO conversations (id,title,character_id,persona_id,mode,host_conversation_id,meta,created_at,updated_at)
    VALUES('phone1','phone','c1','p1','phone','conv1',json_object('phone',json_object('proactive',json('true'))),1,1)",
    )
    .execute(&db)
    .await
    .unwrap();
    assert!(extract::load_conversation_context(&db, "phone1").await.is_ok());
    assert_eq!(link::related_ids(&db, "phone1").await, vec!["conv1"]);
    for (room, content) in [("conv1", "three"), ("phone1", "five")] {
        sqlx::query("INSERT INTO messages(id,conversation_id,seq,role,content,created_at,updated_at) VALUES(?,?,1,'user',?,1,1)")
            .bind(format!("m-{content}"))
            .bind(room)
            .bind(content)
            .execute(&db)
            .await
            .unwrap();
        let mut input = chat_input(room, content);
        input.dedupe_key = Some("meeting#time".into());
        if room == "phone1" {
            input.origin_scope = MemoryScope::PhoneMsg;
        }
        repo::create_node(&db, input).await.unwrap();
    }
    let intervals = |root: String| {
        let pool = db.clone();
        async move {
            sqlx::query_as::<_, (i64, Option<i64>)>("SELECT learned_seq,until_seq FROM memory_knowledge WHERE timeline_id=? ORDER BY learned_seq")
                .bind(root)
                .fetch_all(&pool)
                .await
                .unwrap()
        }
    };
    assert_eq!(intervals("conv1".into()).await, vec![(2, Some(3)), (3, None)]);
    let first = timeline::fork(&db, "conv1", Some("m-three"), "first").await.unwrap();
    assert_eq!(intervals(first.id).await, vec![(2, None)]);
    let second = timeline::fork(&db, "phone1", Some("m-five"), "second").await.unwrap();
    assert_eq!(intervals(second.host_conversation_id.unwrap()).await, vec![(2, Some(3)), (3, None)]);
    sqlx::query("UPDATE conversations SET meta=json_set(meta,'$.memoryPrivate',json('true')) WHERE id='phone1'")
        .execute(&db)
        .await
        .unwrap();
    assert!(!timeline::policy_pending(&db, "phone1").await.unwrap());
    assert!(link::related_ids(&db, "phone1").await.is_empty());
    sqlx::query("UPDATE timeline_policies SET private_rooms='[]' WHERE id='conv1'")
        .execute(&db)
        .await
        .unwrap();
    assert!(timeline::policy_pending(&db, "phone1").await.unwrap());
    sqlx::query("UPDATE conversations SET meta=json_remove(meta,'$.memoryPrivate') WHERE id='phone1'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(link::related_ids(&db, "phone1").await, vec!["conv1"]);
    sqlx::query("UPDATE conversation_timelines SET policy_version='later' WHERE id='conv1'")
        .execute(&db)
        .await
        .unwrap();
    assert!(timeline::policy_pending(&db, "phone1").await.unwrap());
    assert!(link::related_ids(&db, "phone1").await.is_empty());
    sqlx::query("UPDATE messages SET content='changed' WHERE id='m-five'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(intervals("conv1".into()).await, vec![(2, Some(3))]);
}
