use std::sync::Arc;

use rusqlite::params;
use serde_json::json;

use super::*;
use crate::clock::FakeClock;
use crate::db::Db;
use crate::evidence::EvidenceKind;
use crate::evidence::findings::codes;
use crate::evidence::store::Evidence;
use crate::ids::{ProjectId, TaskId, WorkspaceId};
use crate::plan::model::{
    Criterion, EvidenceRequirement, PhaseDraft, PlanDraft, StageDraft, TaskDraft,
};
use crate::security::{MemoryStore, Secret};
use crate::tier::Tier;

fn test_hub_with_tasks(count: usize) -> (crate::Hub, tempfile::TempDir, Vec<TaskId>) {
    let data = tempfile::tempdir().unwrap();
    let db = Db::open_in_memory(&Secret::new([13u8; 32])).unwrap();
    db.migrate(0).unwrap();
    let hub = crate::Hub::new(
        db,
        Arc::new(FakeClock::new(1_000)),
        Box::new(MemoryStore::new()),
        data.path().to_path_buf(),
    );
    let workspace = WorkspaceId::new();
    let project = ProjectId::new();
    hub.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO workspaces (id, name, status, created_at, updated_at) VALUES (?1, 'ws', 'active', 0, 0)",
                [workspace.to_string()],
            )?;
            tx.execute(
                "INSERT INTO projects (id, workspace_id, name, slug, status, created_at, updated_at)
                 VALUES (?1, ?2, 'proj', 'proj', 'active', 0, 0)",
                params![project.to_string(), workspace.to_string()],
            )?;
            Ok(())
        })
        .unwrap();
    let tasks: Vec<TaskDraft> = (0..count)
        .map(|index| TaskDraft {
            key: format!("t{index}"),
            title: format!("Task {index}"),
            description: None,
            min_tier: Tier::Worker,
            required_capabilities: vec![],
            required_evidence: vec![EvidenceRequirement {
                kind: EvidenceKind::Assertion,
                description: None,
                command: None,
                pattern: None,
                min_count: None,
                min_width: None,
                min_height: None,
            }],
            lock_keys: vec![],
            touches_paths: vec![],
            depends_on: vec![],
        })
        .collect();
    let draft = PlanDraft {
        schema_version: 1,
        spec_hash: None,
        blueprint_hash: None,
        hooks: vec![],
        stages: vec![StageDraft {
            name: "Stage".into(),
            description: None,
            entry_criteria: vec![Criterion::Text("go".into())],
            exit_criteria: vec![Criterion::Text("done".into())],
            phases: vec![PhaseDraft {
                name: "Phase".into(),
                description: None,
                tasks,
            }],
        }],
    };
    crate::plan::import(&hub, project, draft).unwrap();
    let mut ids = Vec::new();
    for index in 0..count {
        let id: TaskId = hub
            .db()
            .read(|conn| {
                let raw: String = conn.query_row(
                    "SELECT id FROM tasks WHERE title = ?1",
                    [format!("Task {index}")],
                    |row| row.get(0),
                )?;
                Ok(raw.parse().unwrap())
            })
            .unwrap();
        ids.push(id);
    }
    (hub, data, ids)
}

fn evidence(kind: EvidenceKind, payload: serde_json::Value) -> Evidence {
    Evidence {
        id: crate::ids::EvidenceId::new(),
        task_id: TaskId::new(),
        attempt_id: None,
        agent_id: None,
        kind,
        payload_json: payload.to_string(),
        checksum_sha256: "abc".into(),
        created_at: 10,
    }
}

fn png_bytes(width: u32, height: u32, flat: bool) -> Vec<u8> {
    use image::ImageEncoder as _;
    let mut image = image::RgbImage::new(width, height);
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        *pixel = if flat {
            image::Rgb([20, 40, 60])
        } else {
            image::Rgb([
                (x % 251) as u8,
                (y % 241) as u8,
                ((x * 3 + y * 5) % 239) as u8,
            ])
        };
    }
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(
            image.as_raw(),
            width,
            height,
            image::ExtendedColorType::Rgb8,
        )
        .unwrap();
    out
}

#[test]
fn screenshot_validator_accepts_real_image_and_rejects_bad_ones() {
    let (hub, _data, _tasks) = test_hub_with_tasks(1);
    let record = evidence(EvidenceKind::Screenshot, json!({}));

    let good = png_bytes(320, 240, false);
    let stored = crate::evidence::vault::put(&hub, &good).unwrap();
    let payload = json!({ "artifact": { "sha256": stored.sha256 } });
    let findings = validate_screenshot(&hub, &record, &payload, None);
    assert!(findings.is_empty(), "{findings:?}");

    // Too small under the default minimum dimension.
    let small = png_bytes(120, 120, false);
    let small_sha = crate::evidence::vault::put(&hub, &small).unwrap().sha256;
    let findings = validate_screenshot(
        &hub,
        &record,
        &json!({ "artifact": { "sha256": small_sha } }),
        None,
    );
    assert!(findings.iter().any(|f| f.code == codes::SCREENSHOT_INVALID));

    // Flat single-colour image.
    let flat = png_bytes(300, 300, true);
    let flat_sha = crate::evidence::vault::put(&hub, &flat).unwrap().sha256;
    let findings = validate_screenshot(
        &hub,
        &record,
        &json!({ "artifact": { "sha256": flat_sha } }),
        None,
    );
    assert!(findings.iter().any(|f| f.code == codes::SCREENSHOT_INVALID));

    // Not an image at all.
    let junk_sha = crate::evidence::vault::put(&hub, b"not a png")
        .unwrap()
        .sha256;
    let findings = validate_screenshot(
        &hub,
        &record,
        &json!({ "artifact": { "sha256": junk_sha } }),
        None,
    );
    assert!(findings.iter().any(|f| f.code == codes::SCREENSHOT_INVALID));

    // Missing artifact reference.
    let findings = validate_screenshot(&hub, &record, &json!({}), None);
    assert!(findings.iter().any(|f| f.code == codes::SCREENSHOT_INVALID));

    // Requirement can raise the minimum dimensions.
    let requirement = EvidenceRequirement {
        kind: EvidenceKind::Screenshot,
        description: None,
        command: None,
        pattern: None,
        min_count: None,
        min_width: Some(800),
        min_height: Some(600),
    };
    let findings = validate_screenshot(&hub, &record, &payload, Some(&requirement));
    assert!(findings.iter().any(|f| f.code == codes::SCREENSHOT_INVALID));
}

#[test]
fn tests_pass_claim_without_test_output_is_rejected() {
    let assertion = evidence(
        EvidenceKind::Assertion,
        json!({ "text": "All tests pass and the suite is green" }),
    );
    let mut findings = Vec::new();
    check_claims(&[assertion], &HashSet::new(), &mut findings);
    assert!(
        findings
            .iter()
            .any(|finding| finding.code == codes::CLAIM_UNBACKED),
        "{findings:?}"
    );
    // Claiming tests pass while the test_output evidence itself failed is
    // equally rejected.
    let failing = HashSet::from(["test_output"]);
    let mut findings = Vec::new();
    check_claims(
        &[evidence(
            EvidenceKind::Assertion,
            json!({ "text": "tests pass" }),
        )],
        &failing,
        &mut findings,
    );
    assert!(findings.iter().any(|f| f.code == codes::CLAIM_UNBACKED));
}

#[test]
fn fabricated_diff_rejected() {
    let real = crate::evidence::diff::TaskDiffData {
        files: vec![crate::evidence::diff::FileDiff {
            path: "src/a.rs".into(),
            added_lines: vec!["fn main() {}".into()],
            added_count: 1,
            deleted_count: 0,
            binary: false,
        }],
        changed_paths: vec!["src/a.rs".into()],
        total_added: 1,
        total_deleted: 0,
    };
    let record = evidence(EvidenceKind::FileDiff, json!({}));
    let fabricated = json!({
        "files": ["src/fake.rs"],
        "stats": { "additions": 99, "deletions": 7, "files": 3 }
    });
    let findings = validate_file_diff(&record, &fabricated, Some(&real));
    assert!(
        findings
            .iter()
            .filter(|f| f.code == codes::DIFF_MISMATCH)
            .count()
            >= 4,
        "{findings:?}"
    );
    // Truthful claim passes.
    let truthful = json!({
        "files": ["src/a.rs"],
        "stats": { "additions": 1, "deletions": 0, "files": 1 }
    });
    assert!(validate_file_diff(&record, &truthful, Some(&real)).is_empty());
}

#[test]
fn replayed_evidence_rejected() {
    let (hub, _data, tasks) = test_hub_with_tasks(2);
    let original = Evidence {
        id: crate::ids::EvidenceId::new(),
        task_id: tasks[0],
        attempt_id: None,
        agent_id: None,
        kind: EvidenceKind::Assertion,
        payload_json: json!({ "text": "same proof" }).to_string(),
        checksum_sha256: "replayed-checksum".into(),
        created_at: 10,
    };
    hub.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO evidence (id, task_id, attempt_id, agent_id, kind, payload_json, checksum_sha256, created_at)
                 VALUES (?1, ?2, NULL, NULL, ?3, ?4, ?5, 10)",
                params![
                    original.id.to_string(),
                    original.task_id.to_string(),
                    original.kind.as_str(),
                    original.payload_json,
                    original.checksum_sha256
                ],
            )?;
            Ok(())
        })
        .unwrap();
    let replayed = Evidence {
        id: crate::ids::EvidenceId::new(),
        task_id: tasks[1],
        ..original.clone()
    };
    let mut findings = Vec::new();
    check_replay(&hub, tasks[1], None, &[replayed], &mut findings).unwrap();
    assert!(
        findings.iter().any(|f| f.code == codes::REPLAYED),
        "{findings:?}"
    );
}
