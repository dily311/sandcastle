//! 기억 그래프 공식 상태 머신 순수 전이 함수 (5-P-1, ADR-042, `docs/상태 머신 지도.md`).
//!
//! DB에 의존하지 않는 순수 함수로 허용/금지 전이를 강제한다:
//! 1. `NodeLifecycle`: `Active -> Superseded`, `Active|Superseded -> Tombstoned(직전 상태 보존)`, `Tombstoned -> prev_lifecycle`
//! 2. `PromotionState`: `Local -> Candidate -> Shared`, `Candidate|Shared -> Demoted` (`Demoted` 자동 후보 차단)
//! 3. `ProposalStatus`: `Pending(target_rev) -> Accepted | Rejected | Stale` (`target_rev` CAS 검증)

use crate::error::{AppError, ErrorCode, Result};

use super::{NodeLifecycle, PromotionState, ProposalStatus};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LifecycleSnapshot {
    pub lifecycle: NodeLifecycle,
    pub superseded_by: Option<String>,
    pub valid_until_real: Option<i64>,
    pub valid_until_story: Option<String>,
}

/// `Active -> Superseded` 전이 (Tombstoned·Superseded에서의 중복 대체 및 자기 대체 차단)
pub fn transition_supersede(
    node_id: &str,
    current: NodeLifecycle,
    by_node_id: &str,
    valid_until_real: Option<i64>,
    valid_until_story: Option<String>,
) -> Result<LifecycleSnapshot> {
    if current != NodeLifecycle::Active {
        return Err(AppError::Validation {
            code: ErrorCode::InvalidInput,
            message: format!("활성 상태가 아닌 노드는 대체할 수 없음: {:?}", current),
            details: None,
        });
    }
    let by = by_node_id.trim();
    if by.is_empty() || by == node_id {
        return Err(AppError::Validation {
            code: ErrorCode::InvalidInput,
            message: "자기 자신이나 빈 id로 노드를 대체할 수 없음".into(),
            details: None,
        });
    }
    Ok(LifecycleSnapshot {
        lifecycle: NodeLifecycle::Superseded,
        superseded_by: Some(by.to_string()),
        valid_until_real,
        valid_until_story,
    })
}

/// `Active | Superseded -> Tombstoned` 전이 시 보존할 직전 상태 검증
pub fn transition_tombstone(current: NodeLifecycle, current_superseded_by: Option<&str>) -> Result<(NodeLifecycle, Option<String>)> {
    match current {
        NodeLifecycle::Active => {
            if current_superseded_by.is_some() {
                return Err(AppError::Validation {
                    code: ErrorCode::InvalidInput,
                    message: "active 노드에 superseded_by가 남아 있는 불일치 상태".into(),
                    details: None,
                });
            }
            Ok((NodeLifecycle::Active, None))
        }
        NodeLifecycle::Superseded => {
            let by = current_superseded_by
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| AppError::Validation {
                    code: ErrorCode::InvalidInput,
                    message: "superseded 노드에 superseded_by가 없음".into(),
                    details: None,
                })?;
            Ok((NodeLifecycle::Superseded, Some(by.to_string())))
        }
        NodeLifecycle::Tombstoned => Err(AppError::Validation {
            code: ErrorCode::InvalidInput,
            message: "이미 삭제된(tombstoned) 노드입니다".into(),
            details: None,
        }),
    }
}

/// `Tombstoned -> prev_lifecycle` 복원 (Superseded였던 노드는 Superseded + superseded_by 그대로 복원해 부활 방지)
pub fn transition_restore(
    current: NodeLifecycle,
    prev_lifecycle: NodeLifecycle,
    prev_superseded_by: Option<String>,
    prev_valid_until_real: Option<i64>,
    prev_valid_until_story: Option<String>,
) -> Result<LifecycleSnapshot> {
    if current != NodeLifecycle::Tombstoned {
        return Err(AppError::Validation {
            code: ErrorCode::InvalidInput,
            message: format!("삭제된 노드가 아니라 복원할 수 없음: {:?}", current),
            details: None,
        });
    }
    match prev_lifecycle {
        NodeLifecycle::Active => Ok(LifecycleSnapshot {
            lifecycle: NodeLifecycle::Active,
            superseded_by: None,
            valid_until_real: None,
            valid_until_story: None,
        }),
        NodeLifecycle::Superseded => {
            let by = prev_superseded_by.filter(|s| !s.trim().is_empty()).ok_or_else(|| AppError::Validation {
                code: ErrorCode::InvalidInput,
                message: "superseded 복원에 필요한 prev_superseded_by가 없음".into(),
                details: None,
            })?;
            Ok(LifecycleSnapshot {
                lifecycle: NodeLifecycle::Superseded,
                superseded_by: Some(by),
                valid_until_real: prev_valid_until_real,
                valid_until_story: prev_valid_until_story,
            })
        }
        NodeLifecycle::Tombstoned => Err(AppError::Validation {
            code: ErrorCode::InvalidInput,
            message: "prev_lifecycle은 tombstoned일 수 없음".into(),
            details: None,
        }),
    }
}

/// 사용자의 명시적 재활성화 요청(`Superseded -> Active`)
pub fn transition_reactivate_superseded(current: NodeLifecycle) -> Result<LifecycleSnapshot> {
    if current != NodeLifecycle::Superseded {
        return Err(AppError::Validation {
            code: ErrorCode::InvalidInput,
            message: format!("대체된(superseded) 노드만 재활성화할 수 있음: {:?}", current),
            details: None,
        });
    }
    Ok(LifecycleSnapshot {
        lifecycle: NodeLifecycle::Active,
        superseded_by: None,
        valid_until_real: None,
        valid_until_story: None,
    })
}

/// `PromotionState`: 자동 후보 판정 (`Local -> Candidate`). `Demoted`는 영구 차단.
pub fn transition_mark_candidate(current: PromotionState) -> Result<PromotionState> {
    match current {
        PromotionState::Local => Ok(PromotionState::Candidate),
        PromotionState::Candidate => Ok(PromotionState::Candidate),
        PromotionState::Shared => Err(AppError::Validation {
            code: ErrorCode::InvalidInput,
            message: "이미 공유(shared)된 노드는 후보로 되돌릴 수 없음".into(),
            details: None,
        }),
        PromotionState::Demoted => Err(AppError::Validation {
            code: ErrorCode::InvalidInput,
            message: "사용자가 강등(demoted)한 노드는 자동 승격 후보가 될 수 없음".into(),
            details: None,
        }),
    }
}

/// `PromotionState`: 공유 승격 (`Local | Candidate | Demoted(수동) -> Shared`)
pub fn transition_promote_shared(current: PromotionState, by_user: bool) -> Result<PromotionState> {
    match current {
        PromotionState::Local | PromotionState::Candidate => Ok(PromotionState::Shared),
        PromotionState::Shared => Ok(PromotionState::Shared),
        PromotionState::Demoted if by_user => Ok(PromotionState::Shared),
        PromotionState::Demoted => Err(AppError::Validation {
            code: ErrorCode::InvalidInput,
            message: "사용자가 강등(demoted)한 노드는 자동으로 공유 승격할 수 없음".into(),
            details: None,
        }),
    }
}

/// `PromotionState`: 거절/강등 (`Candidate | Shared | Local -> Demoted`)
pub fn transition_demote(current: PromotionState) -> PromotionState {
    let _ = current;
    PromotionState::Demoted
}

/// `ProposalStatus`: 수락 시 `Pending` 여부 + 대상 노드 활성 여부 + `target_rev` CAS 검증
pub fn transition_accept_proposal(
    status: ProposalStatus,
    proposal_target_rev: i64,
    actual_target_rev: i64,
    target_lifecycle: NodeLifecycle,
) -> Result<ProposalStatus> {
    if status != ProposalStatus::Pending {
        return Err(AppError::Validation {
            code: ErrorCode::InvalidInput,
            message: format!("대기 중인 제안만 수락할 수 있음: {:?}", status),
            details: Some(serde_json::json!({ "reason": "not_pending", "status": status.as_str() })),
        });
    }
    if target_lifecycle != NodeLifecycle::Active || actual_target_rev != proposal_target_rev {
        return Err(AppError::Validation {
            code: ErrorCode::InvalidInput,
            message: "대상 노드가 그사이 변경되어 이 제안은 오래되었습니다 (StaleProposal)".into(),
            details: Some(serde_json::json!({
                "reason": "stale_proposal",
                "expectedRev": proposal_target_rev,
                "actualRev": actual_target_rev,
                "targetLifecycle": target_lifecycle.as_str(),
            })),
        });
    }
    Ok(ProposalStatus::Accepted)
}

/// `ProposalStatus`: 거절 (`Pending | Stale -> Rejected`)
pub fn transition_reject_proposal(status: ProposalStatus) -> Result<ProposalStatus> {
    match status {
        ProposalStatus::Pending | ProposalStatus::Stale => Ok(ProposalStatus::Rejected),
        ProposalStatus::Accepted | ProposalStatus::Rejected => Err(AppError::Validation {
            code: ErrorCode::InvalidInput,
            message: format!("이미 처리된 제안은 거절할 수 없음: {:?}", status),
            details: None,
        }),
    }
}

/// 자동 수정 시 잠금 보호 검사 (`locked == true`이면 직접 수정 금지 → 제안 경로 사용)
pub fn assert_unlocked_for_auto(locked: bool) -> Result<()> {
    if locked {
        return Err(AppError::Validation {
            code: ErrorCode::InvalidInput,
            message: "잠긴 노드는 자동 수정할 수 없음 — memory_proposals로 제안하세요".into(),
            details: Some(serde_json::json!({ "reason": "node_locked" })),
        });
    }
    Ok(())
}

/// `reinforce` 시 포화 중요도 증가 (`min(1.0, imp + 0.05 * (1.0 - imp))`)
pub fn reinforced_importance(current: f64) -> f64 {
    let clamped = current.clamp(0.0, 1.0);
    (clamped + 0.05 * (1.0 - clamped)).min(1.0)
}
