use super::*;
use crate::clock::Clock;
use crate::review::policy::{
    claim_review, human_decide, pin_reviewer, reassign_review, release_review,
    review_queue_for_actor, set_policy, sweep_expired_review_leases,
};

fn in_review(fx: &Fixture, title: &str) -> TaskId {
    let task = task(fx, title);
    let result = claim(fx, task);
    let token = result.lease.unwrap().fencing_token;
    start(fx, task, token);
    post(fx, task, token, EvidenceKind::Assertion).unwrap();
    task
}

fn audit_count(fx: &Fixture, action: &str, actor_type: Option<&str>) -> i64 {
    fx.hub
        .db()
        .read(|conn| {
            Ok(match actor_type {
                Some(kind) => conn.query_row(
                    "SELECT count(*) FROM audit_log WHERE action = ?1 AND actor_type = ?2",
                    params![action, kind],
                    |row| row.get(0),
                )?,
                None => conn.query_row(
                    "SELECT count(*) FROM audit_log WHERE action = ?1",
                    [action],
                    |row| row.get(0),
                )?,
            })
        })
        .unwrap()
}

#[test]
fn worker_tier_reviewer_is_rejected_under_default_policy() {
    let fx = setup(vec![task_draft("a", &[EvidenceKind::Assertion])]);
    let a = in_review(&fx, "Task a");

    let err = claim_review(&fx.hub, a, &fx.worker).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::REVIEW_NOT_ELIGIBLE);
    let err = post_review(&fx.hub, a, &fx.worker, true, None, inspected(&fx, a)).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::REVIEW_NOT_ELIGIBLE);
    assert!(reviews(&fx).is_empty());
    // The worker is also excluded from the filtered queue.
    assert!(
        review_queue_for_actor(&fx.hub, None, &fx.worker)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        review_queue_for_actor(&fx.hub, None, &fx.reviewer)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn two_reviewers_cannot_hold_the_same_lease() {
    let fx = setup(vec![task_draft("a", &[EvidenceKind::Assertion])]);
    let a = in_review(&fx, "Task a");
    let second = register_agent(&fx.hub, Tier::Leader);

    let first_grant = claim_review(&fx.hub, a, &fx.reviewer).unwrap();
    assert_eq!(first_grant.task_id, a);
    // Re-claiming as the holder is idempotent and keeps the fencing token.
    let again = claim_review(&fx.hub, a, &fx.reviewer).unwrap();
    assert_eq!(again.fencing_token, first_grant.fencing_token);

    let err = claim_review(&fx.hub, a, &second).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::REVIEW_LEASE_HELD);
    // Another reviewer sees no queue entry while the lease is held.
    assert!(
        review_queue_for_actor(&fx.hub, None, &second)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        review_queue_for_actor(&fx.hub, None, &fx.reviewer)
            .unwrap()
            .len(),
        1
    );

    // Only the holder with the right fencing token can release it.
    let err = release_review(&fx.hub, a, Some(first_grant.fencing_token), &second).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::REVIEW_LEASE_NOT_HELD);
    let err = release_review(
        &fx.hub,
        a,
        Some(first_grant.fencing_token + 1),
        &fx.reviewer,
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::REVIEW_LEASE_NOT_HELD);
    release_review(&fx.hub, a, Some(first_grant.fencing_token), &fx.reviewer).unwrap();
    assert_eq!(
        review_queue_for_actor(&fx.hub, None, &second)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(audit_count(&fx, "review.claimed", None), 1);
    assert_eq!(audit_count(&fx, "review.released", None), 1);
}

#[test]
fn expired_lease_returns_to_the_queue() {
    let fx = setup(vec![task_draft("a", &[EvidenceKind::Assertion])]);
    let a = in_review(&fx, "Task a");
    let second = register_agent(&fx.hub, Tier::Leader);
    let grant = claim_review(&fx.hub, a, &fx.reviewer).unwrap();
    // Default lease is 30 minutes.
    assert_eq!(grant.expires_at, fx.clock.now_ms() + 30 * 60_000);
    assert!(
        review_queue_for_actor(&fx.hub, None, &second)
            .unwrap()
            .is_empty()
    );

    let now = fx.clock.now_ms() + 30 * 60_000 + 1;
    assert_eq!(sweep_expired_review_leases(&fx.hub, now).unwrap(), 1);
    assert_eq!(audit_count(&fx, "review.lease_expired", Some("system")), 1);
    assert_eq!(
        review_queue_for_actor(&fx.hub, None, &second)
            .unwrap()
            .len(),
        1
    );
    let new_grant = claim_review(&fx.hub, a, &second).unwrap();
    assert!(new_grant.fencing_token > grant.fencing_token);
    assert_eq!(
        new_grant.reviewer_agent_id.to_string(),
        second.id_str().unwrap()
    );
}

#[test]
fn approvals_required_two_needs_two_distinct_reviewers() {
    let fx = setup(vec![task_draft("a", &[EvidenceKind::Assertion])]);
    let a = in_review(&fx, "Task a");
    let second = register_agent(&fx.hub, Tier::Leader);
    let policy = ReviewPolicy {
        approvals_required: 2,
        ..Default::default()
    };
    set_policy(
        &fx.hub,
        ReviewScope::Task,
        &a.to_string(),
        policy,
        &Actor::human(),
    )
    .unwrap();

    let outcome = post_review(
        &fx.hub,
        a,
        &fx.reviewer,
        true,
        Some("one"),
        inspected(&fx, a),
    )
    .unwrap();
    assert_eq!(outcome.task.state, TaskState::InReview);
    let progress = fx
        .hub
        .db()
        .read(|conn| crate::review::policy::approval_progress_in_conn(conn, a))
        .unwrap();
    assert_eq!(progress, (1, false));

    // The same reviewer cannot approve twice for the same request.
    let err = post_review(&fx.hub, a, &fx.reviewer, true, None, inspected(&fx, a)).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::REVIEW_NOT_ELIGIBLE);

    let outcome = post_review(&fx.hub, a, &second, true, Some("two"), inspected(&fx, a)).unwrap();
    assert_eq!(outcome.task.state, TaskState::Approved);
    assert_eq!(reviews(&fx).len(), 2);
}

#[test]
fn human_policy_pin_reassign_and_human_decide() {
    let fx = setup(vec![task_draft("a", &[EvidenceKind::Assertion])]);
    let a = in_review(&fx, "Task a");
    let second = register_agent(&fx.hub, Tier::Leader);
    let human = Actor::human();

    // Pin to fx.reviewer: second is not eligible and sees an empty queue.
    let policy = ReviewPolicy {
        pinned_agent_id: Some(fx.reviewer.id_str().unwrap().parse().unwrap()),
        ..Default::default()
    };
    set_policy(&fx.hub, ReviewScope::Task, &a.to_string(), policy, &human).unwrap();
    assert_eq!(audit_count(&fx, "review.policy_changed", Some("human")), 1);
    assert!(
        review_queue_for_actor(&fx.hub, None, &second)
            .unwrap()
            .is_empty()
    );
    let err = claim_review(&fx.hub, a, &second).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::REVIEW_NOT_ELIGIBLE);

    // Reassign mid-flight to `second`, releasing any lease.
    let _grant = claim_review(&fx.hub, a, &fx.reviewer).unwrap();
    reassign_review(
        &fx.hub,
        a,
        Some(second.id_str().unwrap().parse().unwrap()),
        &human,
    )
    .unwrap();
    assert_eq!(audit_count(&fx, "review.reassigned", Some("human")), 1);
    assert_eq!(
        review_queue_for_actor(&fx.hub, None, &second)
            .unwrap()
            .len(),
        1
    );
    assert!(
        review_queue_for_actor(&fx.hub, None, &fx.reviewer)
            .unwrap()
            .is_empty()
    );

    // A human sovereign can pin/unpin and then approve directly; the decision
    // is recorded and audited as a human actor.
    pin_reviewer(&fx.hub, a, None, &human).unwrap();
    assert_eq!(audit_count(&fx, "review.pinned", Some("human")), 1);
    let outcome = human_decide(
        &fx.hub,
        a,
        true,
        Some("human approval"),
        inspected(&fx, a),
        &human,
    )
    .unwrap();
    assert_eq!(outcome.task.state, TaskState::Approved);
    assert!(audit_count(&fx, "task.approve", Some("human")) >= 1);
    assert_eq!(audit_count(&fx, "review.reassigned", Some("human")), 1);
    let (actor_type, reviewer): (String, Option<String>) = fx
        .hub
        .db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT actor_type, reviewer_agent_id FROM reviews WHERE task_id = ?1",
                [a.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?)
        })
        .unwrap();
    assert_eq!(actor_type, "human");
    assert_eq!(reviewer.as_deref(), Some("local-owner"));
}

#[test]
fn zombie_agent_cannot_post_evidence_after_lease_expiry() {
    let fx = setup(vec![task_draft("a", &[EvidenceKind::Assertion])]);
    let a = task(&fx, "Task a");
    let result = claim(&fx, a);
    let token = result.lease.unwrap().fencing_token;
    start(&fx, a, token);
    // Advance past the work lease expiry and run the sweep so the lease is
    // definitely expired/reclaimed.
    let now = fx.clock.now_ms() + 24 * 60 * 60 * 1000;
    fx.clock.set(now);
    let expired = crate::lease::sweep(&fx.hub, now).unwrap();
    assert_eq!(expired, vec![a]);
    let err = post(&fx, a, token, EvidenceKind::Assertion).unwrap_err();
    assert!(
        matches!(
            err.code(),
            crate::error::codes::LEASE_STALE
                | crate::error::codes::LEASE_NOT_HELD
                | crate::error::codes::LEASE_NOT_FOUND
        ),
        "unexpected code {}: {err}",
        err.code()
    );
}
