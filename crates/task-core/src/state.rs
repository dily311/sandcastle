//! Private Task lifecycle transition matrix (single source of truth).
//!
//! Visible ONLY inside `task-core`; external callers cannot mutate state directly.

use crate::model::{TaskCoreError, TaskStatus};

pub(crate) fn can_transition(from: TaskStatus, to: TaskStatus) -> bool {
    use TaskStatus::*;
    matches!(
        (from, to),
        (Pending, Running)
            | (Pending, Cancelled)
            | (Pending, Interrupted)
            | (Running, Completed)
            | (Running, Failed)
            | (Running, Cancelled)
            | (Running, Interrupted)
            | (Failed, Pending)
            | (Failed, Cancelled)
            | (Interrupted, Pending)
            | (Interrupted, Cancelled)
    )
}

pub(crate) fn validate_transition(from: TaskStatus, to: TaskStatus) -> Result<(), TaskCoreError> {
    if can_transition(from, to) {
        Ok(())
    } else {
        Err(TaskCoreError::InvalidTransition { from, to })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TaskStatus::*;

    const ALL: [TaskStatus; 6] = [Pending, Running, Completed, Failed, Cancelled, Interrupted];

    #[test]
    fn exhaustive_6x6_transition_matrix() {
        let allowed = [
            (Pending, Running),
            (Pending, Cancelled),
            (Pending, Interrupted),
            (Running, Completed),
            (Running, Failed),
            (Running, Cancelled),
            (Running, Interrupted),
            (Failed, Pending),
            (Failed, Cancelled),
            (Interrupted, Pending),
            (Interrupted, Cancelled),
        ];

        for from in ALL {
            for to in ALL {
                let expected = allowed.contains(&(from, to));
                assert_eq!(
                    can_transition(from, to),
                    expected,
                    "unexpected transition result for {from:?} -> {to:?}"
                );
                assert_eq!(validate_transition(from, to).is_ok(), expected);
            }
        }
    }

    #[test]
    fn terminal_states_have_zero_outgoing_transitions() {
        for to in ALL {
            assert!(!can_transition(Completed, to));
            assert!(!can_transition(Cancelled, to));
        }
    }
}
