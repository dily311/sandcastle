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
    assert_eq!(report.promoted_candidates, 1, "중요도 0.9 + explicit(0.85) -> candidate 승격");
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

    // 원본 삭제 (auto_delete = false 기본값) -> 노드 보존, stale만 표시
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
    let (_, del_off) = sources::on_message_deleted(&db, "conv1", "m-del", false).await.unwrap();
    assert_eq!(del_off, 0);
    assert_eq!(repo::get_node(&db, &auto_only.id).await.unwrap().unwrap().lifecycle, NodeLifecycle::Active);

    // 원본 삭제 (auto_delete = true 옵트인) -> 유일 근거 + auto + !locked + !pinned 노드만 tombstoned
    let (_, del_on) = sources::on_message_deleted(&db, "conv1", "m-del", true).await.unwrap();
    assert_eq!(del_on, 1);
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
    }

    assert!(total_turns >= 100, "골든셋은 최소 100턴 이상이어야 함: {total_turns}");
    assert!(total_queries >= 15, "평가 질의는 최소 15개 이상이어야 함: {total_queries}");
    assert_eq!(total_hallucinated_in_db, 0, "환각 targetId DB 유입률 0% 필수");
    let dup_rate = total_duplicates as f64 / total_created.max(1) as f64;
    let fp_rate = total_chitchat_fp as f64 / total_chitchat_turns.max(1) as f64;
    assert!(dup_rate < 0.10, "중복 생성률 < 10% 기준 위반: {dup_rate:.3}");
    assert!(fp_rate < 0.15, "잡담 오탐률 < 15% 기준 위반: {fp_rate:.3}");
}
