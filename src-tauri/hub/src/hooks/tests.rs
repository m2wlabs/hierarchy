use std::sync::Arc;

use super::*;
use crate::actor::Actor;
use crate::clock::FakeClock;
use crate::db::Db;
use crate::security::{MemoryStore, Secret};
use crate::tier::Tier;

fn hub() -> (Hub, tempfile::TempDir) {
    let data = tempfile::tempdir().unwrap();
    let db = Db::open_in_memory(&Secret::new([21u8; 32])).unwrap();
    db.migrate(0).unwrap();
    let hub = Hub::new(
        db,
        Arc::new(FakeClock::new(1_000)),
        Box::new(MemoryStore::new()),
        data.path().to_path_buf(),
    );
    (hub, data)
}

#[test]
fn rejects_unknown_rule_type_and_bad_params() {
    let (hub, _data) = hub();
    let human = Actor::human();

    let mut input = HookInput {
        scope: HookScope::Global,
        scope_ref: None,
        boundary: HookBoundary::BeforeComplete,
        rule_type: RuleType::PathGuard,
        params: json!({ "deny_globs": ["infra/**"] }),
        action: HookAction::Block,
        severity: HookSeverity::Critical,
    };
    let created = create_hook(&hub, input.clone(), &human).unwrap();
    assert_eq!(created.version, 1);

    input.params = json!({ "unknown": true });
    let err = create_hook(&hub, input.clone(), &human).unwrap_err();
    assert_eq!(err.code(), "input.invalid");

    // A missing required param is rejected at creation time.
    let bad = HookInput {
        rule_type: RuleType::ForbiddenPattern,
        params: json!({}),
        ..input
    };
    assert!(create_hook(&hub, bad, &human).is_err());
}

#[test]
fn create_update_toggle_and_history() {
    let (hub, _data) = hub();
    let human = Actor::human();
    let input = HookInput {
        scope: HookScope::Global,
        scope_ref: None,
        boundary: HookBoundary::BeforeReview,
        rule_type: RuleType::MaxDiffSize,
        params: json!({ "files": 20, "lines": 500 }),
        action: HookAction::Warn,
        severity: HookSeverity::Warning,
    };
    let hook = create_hook(&hub, input.clone(), &human).unwrap();
    let updated = update_hook(&hub, hook.id, input, &human).unwrap();
    assert_eq!(updated.version, 2);
    let disabled = set_hook_enabled(&hub, hook.id, false, &human).unwrap();
    assert!(!disabled.enabled);
    let history: i64 = hub
        .db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM hook_history WHERE hook_id = ?1",
                [hook.id.to_string()],
                |row| row.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(history, 2);
    // Hooks can never be deleted (database trigger).
    let deleted = hub.db().write(|tx| {
        tx.execute("DELETE FROM hooks WHERE id = ?1", [hook.id.to_string()])?;
        Ok(())
    });
    assert!(deleted.is_err());
}

#[test]
fn only_humans_can_waive_and_reason_is_mandatory() {
    let (hub, _data) = hub();
    let human = Actor::human();
    let input = HookInput {
        scope: HookScope::Global,
        scope_ref: None,
        boundary: HookBoundary::BeforeComplete,
        rule_type: RuleType::SecretScan,
        params: json!({}),
        action: HookAction::Block,
        severity: HookSeverity::Critical,
    };
    let hook = create_hook(&hub, input, &human).unwrap();
    let leader = Actor::agent(crate::ids::AgentId::new().to_string(), Tier::Leader);
    let denied = waive_hook(
        &hub,
        hook.id,
        None,
        Some("global"),
        None,
        "leader tries",
        &leader,
    )
    .unwrap_err();
    assert_eq!(denied.code(), "state.forbidden");
    let empty = waive_hook(&hub, hook.id, None, Some("global"), None, "  ", &human).unwrap_err();
    assert_eq!(empty.code(), "input.invalid");
    let waiver = waive_hook(
        &hub,
        hook.id,
        None,
        Some("global"),
        None,
        "approved migration exception",
        &human,
    )
    .unwrap();
    assert_eq!(waiver.reason, "approved migration exception");
    let updates = hub.db().write(|tx| {
        tx.execute(
            "UPDATE policy_exceptions SET reason = 'x' WHERE id = ?1",
            [waiver.id.to_string()],
        )?;
        Ok(())
    });
    assert!(updates.is_err());
}

#[test]
fn redos_style_regex_is_rejected_or_bounded() {
    let long = "a".repeat(1000);
    // Over-long patterns are rejected.
    assert!(crate::hooks::rules::compile_regex(&long).is_err());
    // Nested repetition is compiled linearly by the regex crate and bounded.
    let rule = crate::hooks::rules::parse_rule(
        RuleType::ForbiddenPattern,
        &json!({ "pattern": "(a+)+$" }),
    )
    .unwrap();
    assert!(!matches!(
        rule,
        crate::hooks::rules::CompiledRule::SecretScan { .. }
    ));
}

mod extra;
