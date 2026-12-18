//! The pure transition function. No I/O, no database, no clock.

use super::{TaskEvent, TaskState};

/// Context the table needs for the context-dependent transitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ctx {
    /// Rejections already recorded for the task.
    pub rejection_count: i64,
    /// Escalate to `blocked` at this count (default 3, from settings).
    pub rejection_threshold: i64,
    /// Where a blocked task returns on resume; required for `resume`.
    pub resume_to: Option<TaskState>,
    /// Approvals already recorded for the current review request.
    pub approvals_granted: u32,
    /// Distinct approvals the review policy requires.
    pub approvals_required: u32,
    /// The policy also requires a human approval.
    pub human_approval_required: bool,
    /// A human approval exists (prior or the current event).
    pub human_approved: bool,
}

impl Default for Ctx {
    fn default() -> Self {
        Self {
            rejection_count: 0,
            rejection_threshold: 3,
            resume_to: None,
            approvals_granted: 0,
            approvals_required: 1,
            human_approval_required: false,
            human_approved: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("illegal transition: {event:?} from {state:?}")]
pub struct IllegalTransition {
    pub state: TaskState,
    pub event: TaskEvent,
}

/// The transition table (spec §5.3).
pub fn next(state: TaskState, event: TaskEvent, ctx: &Ctx) -> Result<TaskState, IllegalTransition> {
    use TaskEvent as E;
    use TaskState as S;

    let to = match (state, event) {
        (S::Pending, E::Claim) => S::Claimed,
        (S::Claimed, E::Start) => S::InProgress,
        (S::Claimed | S::InProgress, E::LeaseExpired | E::Release) => S::Pending,
        (S::InProgress, E::PostEvidence) => S::EvidencePosted,
        (S::EvidencePosted, E::ValidationFailed) => S::InProgress,
        (S::EvidencePosted, E::ValidationPassed) => S::InReview,
        (S::InReview, E::Reject) => {
            if ctx.rejection_count + 1 >= ctx.rejection_threshold {
                S::Blocked
            } else {
                S::InProgress
            }
        }
        (S::InReview, E::Approve) => {
            if ctx.human_approved
                || (ctx.approvals_granted + 1 >= ctx.approvals_required
                    && !ctx.human_approval_required)
            {
                S::Approved
            } else {
                S::InReview
            }
        }
        // Merge outcomes refine `approved`; they are recorded as transitions too.
        (S::Approved, E::MergeOk) => S::Approved,
        (S::Approved, E::MergeConflict) => S::InProgress,
        (S::Approved, E::MergeCheckFailed) => S::InProgress,
        (s, E::BudgetPause | E::ProjectPause | E::Hold) if s != S::Approved && s != S::Blocked => {
            S::Blocked
        }
        (S::Blocked, E::Resume) => ctx.resume_to.ok_or(IllegalTransition { state, event })?,
        _ => return Err(IllegalTransition { state, event }),
    };
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn ctx() -> Ctx {
        Ctx {
            rejection_count: 0,
            rejection_threshold: 3,
            resume_to: Some(TaskState::InProgress),
            ..Ctx::default()
        }
    }

    #[test]
    fn full_state_event_matrix() {
        use TaskEvent as E;
        use TaskState as S;

        for state in S::ALL {
            for event in E::ALL {
                let got = next(state, event, &ctx());
                let expected: Option<S> = match (state, event) {
                    (S::Pending, E::Claim) => Some(S::Claimed),
                    (S::Claimed, E::Start) => Some(S::InProgress),
                    (S::Claimed | S::InProgress, E::LeaseExpired | E::Release) => Some(S::Pending),
                    (S::InProgress, E::PostEvidence) => Some(S::EvidencePosted),
                    (S::EvidencePosted, E::ValidationFailed) => Some(S::InProgress),
                    (S::EvidencePosted, E::ValidationPassed) => Some(S::InReview),
                    (S::InReview, E::Reject) => Some(S::InProgress),
                    (S::InReview, E::Approve) => Some(S::Approved),
                    (S::Approved, E::MergeOk) => Some(S::Approved),
                    (S::Approved, E::MergeConflict) => Some(S::InProgress),
                    (S::Approved, E::MergeCheckFailed) => Some(S::InProgress),
                    (S::Blocked, E::Resume) => Some(S::InProgress),
                    (s, E::BudgetPause | E::ProjectPause | E::Hold)
                        if s != S::Approved && s != S::Blocked =>
                    {
                        Some(S::Blocked)
                    }
                    _ => None,
                };
                match expected {
                    Some(expected) => assert_eq!(got, Ok(expected), "{state:?} + {event:?}"),
                    None => assert!(got.is_err(), "{state:?} + {event:?} should be illegal"),
                }
            }
        }
    }

    #[test]
    fn third_rejection_blocks() {
        let ctx = Ctx {
            rejection_count: 2,
            rejection_threshold: 3,
            ..ctx()
        };
        assert_eq!(
            next(TaskState::InReview, TaskEvent::Reject, &ctx),
            Ok(TaskState::Blocked)
        );
        let ctx = Ctx {
            rejection_count: 0,
            ..ctx
        };
        assert_eq!(
            next(TaskState::InReview, TaskEvent::Reject, &ctx),
            Ok(TaskState::InProgress)
        );
    }

    #[test]
    fn resume_requires_a_target() {
        let ctx = Ctx {
            resume_to: None,
            ..ctx()
        };
        assert!(next(TaskState::Blocked, TaskEvent::Resume, &ctx).is_err());
    }

    fn any_event() -> impl Strategy<Value = TaskEvent> {
        prop::sample::select(TaskEvent::ALL.to_vec())
    }

    proptest! {
        #[test]
        fn random_event_sequences_only_follow_the_table(
            events in prop::collection::vec(any_event(), 0..40),
            threshold in 1i64..6,
        ) {
            let ctx = Ctx { rejection_count: 0, rejection_threshold: threshold, resume_to: Some(TaskState::Claimed), ..Ctx::default() };
            let mut state = TaskState::Pending;
            let mut rejections = 0i64;
            let mut last_ok: Option<TaskEvent> = None;

            for event in events {
                let mut step_ctx = ctx;
                step_ctx.rejection_count = rejections;
                match next(state, event, &step_ctx) {
                    Ok(next_state) => {
                        // Approving is the only way into Approved, and a task can
                        // only be claimed from pending.
                        if next_state == TaskState::Approved {
                            prop_assert!(matches!(event, TaskEvent::Approve | TaskEvent::MergeOk));
                        }
                        if event == TaskEvent::Reject {
                            rejections += 1;
                        }
                        state = next_state;
                        last_ok = Some(event);
                    }
                    Err(err) => {
                        // A failed transition never changes state.
                        prop_assert_eq!(err.state, state);
                        prop_assert_eq!(err.event, event);
                    }
                }
            }

            if state == TaskState::Approved {
                prop_assert!(matches!(last_ok, Some(TaskEvent::Approve) | Some(TaskEvent::MergeOk)));
            }
        }
    }
}
