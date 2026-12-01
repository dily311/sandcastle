use sqlx::{sqlite::SqlitePoolOptions, SqlitePool};

use super::{
    repo::{self, CreateNodeInput, DedupeUpsertOutcome, EditNodeInput, ListNodesFilter, ProposeUpdateInput, SupersedeInput},
    state, ConfidenceLevel, EdgeKind, MemoryFrame, MemoryScope, MemoryType, NodeLifecycle, NodeOrigin, PromotionState, ProposalKind, ProposalStatus,
    RestoreConflictPolicy, SourceRef, TombstoneReason,
};

async fn setup_db() -> SqlitePool {
    let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::query("PRAGMA foreign_keys = ON").execute(&pool).await.unwrap();
    sqlx::migrate!("src/db/migrations").run(&pool).await.unwrap();
    // 기본 캐릭터·대화·게임 세션 픽스처
    sqlx::query("INSERT INTO characters (id, name, created_at, updated_at) VALUES ('c1', '유나', 1, 1)")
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
        node_type: MemoryType::Fact,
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
        valid_from_story: Some("1일차".into()),
        expires_at_real: None,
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
        node_type: MemoryType::Event,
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
        valid_from_story: None,
        expires_at_real: None,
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

    // Demoted blocks automatic candidate & automatic shared promotion, allows manual shared
    assert!(state::transition_mark_candidate(PromotionState::Demoted).is_err());
    assert!(state::transition_promote_shared(PromotionState::Demoted, false).is_err());
    assert_eq!(state::transition_promote_shared(PromotionState::Demoted, true).unwrap(), PromotionState::Shared);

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
            keywords: None,
            pinned: Some(true),
            locked: Some(true),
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
            keywords: None,
            pinned: None,
            locked: None,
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
