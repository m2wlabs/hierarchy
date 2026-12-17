use std::sync::Arc;

use super::*;
use crate::clock::FakeClock;
use crate::db::Db;
use crate::security::MemoryStore;

fn test_hub() -> Hub {
    let db = Db::open_in_memory(&Secret::new([6u8; 32])).unwrap();
    db.migrate(0).unwrap();
    Hub::new(
        db,
        Arc::new(FakeClock::new(1_000)),
        Box::new(MemoryStore::new()),
        std::env::temp_dir(),
    )
}

fn new_agent(name: &str, tier: Tier, caps: &[&str]) -> NewAgent {
    NewAgent {
        name: name.into(),
        provider: "anthropic".into(),
        model: "test-model".into(),
        tier,
        declared_capabilities: caps.iter().map(|s| s.to_string()).collect(),
    }
}

#[test]
fn issues_a_token_and_authenticates() {
    let hub = test_hub();
    let issued = issue_token(&hub, new_agent("worker-1", Tier::Worker, &["git"])).unwrap();

    assert_eq!(issued.agent.name, "worker-1");
    assert_eq!(issued.agent.tier, Tier::Worker);
    assert_eq!(issued.agent.status, AgentStatus::Active);
    assert_eq!(issued.agent.trust_state, TrustState::Unverified);

    let actor = authenticate(&hub, issued.token.expose_secret()).unwrap();
    assert_eq!(actor.id_str(), Some(issued.agent.id.to_string().as_str()));
    assert_eq!(actor.tier, Some(Tier::Worker));

    // last_seen updated
    assert_eq!(
        get(&hub, issued.agent.id).unwrap().last_seen_at,
        Some(1_000)
    );
}

#[test]
fn plaintext_token_is_never_stored_or_audited() {
    let hub = test_hub();
    let issued = issue_token(&hub, new_agent("worker-1", Tier::Worker, &[])).unwrap();
    let plaintext = issued.token.expose_secret().clone();

    // Redacted in formatting.
    assert_eq!(format!("{}", issued.token), "***");
    assert_eq!(format!("{:?}", issued.token), "***");

    // Not in the agents table.
    hub.db()
        .read(|conn| {
            let stored: String = conn.query_row(
                "SELECT token_hash FROM agents WHERE id = ?1",
                [issued.agent.id.to_string()],
                |row| row.get(0),
            )?;
            assert!(!stored.contains(&plaintext));
            assert!(stored.starts_with("sha256$"));
            Ok(())
        })
        .unwrap();

    // Not in the audit log.
    hub.db()
        .read(|conn| {
            let payload: String = conn.query_row(
                "SELECT payload_json FROM audit_log ORDER BY seq DESC LIMIT 1",
                [],
                |row| row.get(0),
            )?;
            assert!(!payload.contains(&plaintext));
            assert!(payload.contains("worker-1"));
            Ok(())
        })
        .unwrap();
}

#[test]
fn tokens_are_unique_and_names_distinct() {
    let hub = test_hub();
    let a = issue_token(&hub, new_agent("a", Tier::Worker, &[])).unwrap();
    let b = issue_token(&hub, new_agent("b", Tier::Worker, &[])).unwrap();
    assert_ne!(a.token.expose_secret(), b.token.expose_secret());

    let err = issue_token(&hub, new_agent("A", Tier::Worker, &[])).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::AGENT_NAME_TAKEN);
}

#[test]
fn revoked_and_unknown_tokens_are_rejected() {
    let hub = test_hub();
    let issued = issue_token(&hub, new_agent("a", Tier::Worker, &[])).unwrap();
    let token = issued.token.expose_secret().clone();

    revoke_token(&hub, issued.agent.id).unwrap();
    assert_eq!(
        authenticate(&hub, &token).unwrap_err().code(),
        crate::error::codes::AUTH_INVALID_TOKEN
    );
    assert_eq!(
        authenticate(&hub, "hier_nope").unwrap_err().code(),
        crate::error::codes::AUTH_INVALID_TOKEN
    );
    assert_eq!(
        authenticate(&hub, "").unwrap_err().code(),
        crate::error::codes::AUTH_INVALID_TOKEN
    );

    let listed = list(&hub).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].status, AgentStatus::Revoked);
}

#[test]
fn tampered_hash_does_not_verify() {
    assert!(verify_token("hier_abc", &hash_token("hier_abc")));
    assert!(!verify_token("hier_abd", &hash_token("hier_abc")));
    assert!(!verify_token("hier_abc", "garbage"));
    assert!(!verify_token("hier_abc", "sha256$zz$zz"));
}
