use super::*;
use crate::evidence::findings::codes;

fn evidence(kind: EvidenceKind, payload: serde_json::Value) -> Evidence {
    Evidence {
        id: crate::ids::EvidenceId::new(),
        task_id: crate::ids::TaskId::new(),
        attempt_id: None,
        agent_id: None,
        kind,
        payload_json: payload.to_string(),
        checksum_sha256: "abc".into(),
        created_at: 10,
    }
}

#[test]
fn test_output_requires_raw_summary_and_zero_failures() {
    let passing = evidence(
        EvidenceKind::TestOutput,
        json!({
            "command": "cargo test",
            "output": "test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"
        }),
    );
    let findings = validate_test_output(
        &passing,
        &json!({"command":"cargo test","output":"test result: ok. 5 passed; 0 failed; 0 ignored"}),
        None,
    );
    assert!(findings.is_empty(), "{findings:?}");

    let failing = evidence(
        EvidenceKind::TestOutput,
        json!({
            "command": "cargo test",
            "output": "test result: FAILED. 3 passed; 2 failed; 0 ignored\n"
        }),
    );
    let findings = validate_test_output(
        &failing,
        &json!({"command":"cargo test","output":"test result: FAILED. 3 passed; 2 failed; 0 ignored"}),
        None,
    );
    assert!(findings.iter().any(|f| f.code == codes::TESTS_FAILED));

    let zero = evidence(
        EvidenceKind::TestOutput,
        json!({
            "command": "cargo test",
            "output": "test result: ok. 0 passed; 0 failed; 3 ignored\n"
        }),
    );
    let findings = validate_test_output(
        &zero,
        &json!({"command":"cargo test","output":"test result: ok. 0 passed; 0 failed; 3 ignored"}),
        None,
    );
    assert!(findings.iter().any(|f| f.code == codes::NO_TESTS_RAN));

    let garbage = evidence(
        EvidenceKind::TestOutput,
        json!({"command": "cargo test", "output": "everything looks great"}),
    );
    let findings = validate_test_output(&garbage, &garbage_payload(), None);
    assert!(
        findings
            .iter()
            .any(|f| f.code == codes::UNPARSEABLE_TEST_OUTPUT)
    );
}

fn garbage_payload() -> serde_json::Value {
    json!({"command": "cargo test", "output": "everything looks great"})
}

#[test]
fn structured_claims_must_match_parsed_output() {
    let record = evidence(
        EvidenceKind::TestOutput,
        json!({
            "command": "cargo test",
            "passed": 5,
            "failed": 0,
            "output": "test result: ok. 1 passed; 0 failed; 0 ignored\n"
        }),
    );
    let payload = json!({
        "command": "cargo test",
        "passed": 5,
        "failed": 0,
        "output": "test result: ok. 1 passed; 0 failed; 0 ignored\n"
    });
    let findings = validate_test_output(&record, &payload, None);
    assert!(findings.iter().any(|f| f.code == codes::CLAIM_UNBACKED));
}

#[test]
fn test_output_checks_required_command_and_pattern() {
    let record = evidence(EvidenceKind::TestOutput, json!({}));
    let payload = json!({
        "command": "bun test",
        "output": "Tests  2 passed (2)\nmarker-ok\n"
    });
    let requirement = EvidenceRequirement {
        kind: EvidenceKind::TestOutput,
        description: None,
        command: Some("bun test".into()),
        pattern: Some("marker-ok".into()),
        min_count: None,
        min_width: None,
        min_height: None,
    };
    let findings = validate_test_output(&record, &payload, Some(&requirement));
    assert!(findings.is_empty(), "{findings:?}");

    let wrong = json!({
        "command": "npm test",
        "output": "Tests  2 passed (2)\n"
    });
    let findings = validate_test_output(&record, &wrong, Some(&requirement));
    assert!(findings.iter().any(|f| f.code == codes::COMMAND_MISMATCH));
    assert!(findings.iter().any(|f| f.code == codes::PATTERN_MISSING));
}

#[test]
fn command_result_requires_exit_zero() {
    let record = evidence(EvidenceKind::CommandResult, json!({}));
    let ok = json!({"command": "npm run build", "exit_code": 0});
    assert!(validate_command_result(&record, &ok, None).is_empty());
    let bad = json!({"command": "npm run build", "exit_code": 1});
    let findings = validate_command_result(&record, &bad, None);
    assert!(findings.iter().any(|f| f.code == codes::COMMAND_FAILED));
    let missing = json!({"command": "npm run build"});
    let findings = validate_command_result(&record, &missing, None);
    assert!(findings.iter().any(|f| f.code == codes::COMMAND_FAILED));
}

#[test]
fn assertion_must_not_be_empty() {
    let record = evidence(EvidenceKind::Assertion, json!({}));
    assert!(
        validate_assertion(&record, &json!({"text": "   "}))
            .iter()
            .any(|f| f.code == codes::ASSERTION_EMPTY)
    );
    assert!(validate_assertion(&record, &json!({"text": "done"})).is_empty());
}

#[test]
fn claim_lexicon_requires_backing_evidence() {
    let assertion = evidence(
        EvidenceKind::Assertion,
        json!({"text": "all tests pass and builds successfully"}),
    );
    let mut findings = Vec::new();
    check_claims(&[assertion], &HashSet::new(), &mut findings);
    assert_eq!(
        findings
            .iter()
            .filter(|f| f.code == codes::CLAIM_UNBACKED)
            .count(),
        2,
        "{findings:?}"
    );
    // Negated claims are ignored.
    let negated = evidence(
        EvidenceKind::Assertion,
        json!({"text": "tests do not pass yet"}),
    );
    let mut findings = Vec::new();
    check_claims(&[negated], &HashSet::new(), &mut findings);
    assert!(findings.is_empty(), "{findings:?}");
}

#[test]
fn command_matching_accepts_prefix_arguments() {
    assert!(command_matches("cargo test --all", "cargo test"));
    assert!(command_matches("cargo test", "cargo test"));
    assert!(!command_matches("cargo testx", "cargo test"));
}
