//! Evidence validation pipeline (Phase 3, decision D11):
//! structural -> per-kind validators -> anti-fake -> hooks(before_complete,
//! before_review). Deterministic Rust only; no LLM calls.
//!
//! Findings are stored in the append-only `validation_runs` table and returned
//! to the agent in `post_evidence` and `get_task_context`.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Cursor;

use rusqlite::{Connection, params};
use serde_json::{Value, json};

use crate::Hub;
use crate::actor::Actor;
use crate::audit::{self, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::evidence::EvidenceKind;
use crate::evidence::diff::TaskDiffData;
use crate::evidence::findings::{Finding, codes};
use crate::evidence::parsers::{TestSummary, parse_test_output};
use crate::evidence::store::{Evidence, EvidenceValidator, StructuralEvidenceValidator};
use crate::hooks::secrets;
use crate::hooks::{EvaluationInput, HookBoundary, HookFinding, evaluate_hooks};
use crate::ids::{TaskId, ValidationRunId};
use crate::plan::model::EvidenceRequirement;
use crate::state::{EventInput, TaskEvent, TaskState};
use crate::task::{Task, repo as task_repo};

pub const DEFAULT_MAX_ITEMS_PER_TASK: usize = 100;
pub const DEFAULT_MIN_SCREENSHOT_DIMENSION: u32 = 200;
pub const DEFAULT_MAX_SCREENSHOT_BYTES: usize = 5 * 1024 * 1024;
pub const DEFAULT_MAX_LOG_BYTES: usize = 256 * 1024;
pub const DEFAULT_VALIDATION_FAILURE_THRESHOLD: i64 = 5;

#[derive(Debug, Clone)]
pub struct ValidationOutcome {
    /// False when the task was not in `evidence_posted` (nothing was run).
    pub ran: bool,
    pub passed: bool,
    pub run_id: Option<ValidationRunId>,
    pub findings: Vec<Finding>,
    pub missing: Vec<EvidenceKind>,
}

impl ValidationOutcome {
    fn skipped() -> Self {
        Self {
            ran: false,
            passed: true,
            run_id: None,
            findings: vec![],
            missing: vec![],
        }
    }

    pub fn message(&self) -> String {
        if let Some(first) = self.findings.iter().find(|f| f.is_error()) {
            if self.findings.len() > 1 {
                format!(
                    "{} (+{} more finding(s))",
                    first.message,
                    self.findings.len() - 1
                )
            } else {
                first.message.clone()
            }
        } else {
            "validation failed".to_string()
        }
    }
}

#[derive(Debug, Clone)]
pub struct ValidationRun {
    pub id: ValidationRunId,
    pub task_id: TaskId,
    pub attempt_id: Option<String>,
    pub findings_json: String,
    pub outcome: String,
    pub created_at: i64,
}

pub fn latest_validation_run(hub: &Hub, task_id: TaskId) -> HubResult<Option<ValidationRun>> {
    hub.db().read(|conn| validation_run_in_conn(conn, task_id))
}

pub fn validation_run_in_conn(
    conn: &Connection,
    task_id: TaskId,
) -> HubResult<Option<ValidationRun>> {
    use rusqlite::OptionalExtension;
    Ok(conn
        .query_row(
            "SELECT id, task_id, attempt_id, findings_json, outcome, created_at
             FROM validation_runs WHERE task_id = ?1 ORDER BY created_at DESC, id DESC LIMIT 1",
            [task_id.to_string()],
            |row| {
                Ok(ValidationRun {
                    id: row.get::<_, String>(0)?.parse().map_err(|err| {
                        rusqlite::Error::FromSqlConversionFailure(
                            0,
                            rusqlite::types::Type::Text,
                            Box::new(err),
                        )
                    })?,
                    task_id: row.get::<_, String>(1)?.parse().map_err(|err| {
                        rusqlite::Error::FromSqlConversionFailure(
                            1,
                            rusqlite::types::Type::Text,
                            Box::new(err),
                        )
                    })?,
                    attempt_id: row.get(2)?,
                    findings_json: row.get(3)?,
                    outcome: row.get(4)?,
                    created_at: row.get(5)?,
                })
            },
        )
        .optional()?)
}

pub fn list_validation_runs(hub: &Hub, task_id: TaskId) -> HubResult<Vec<ValidationRun>> {
    hub.db().read(|conn| {
        let mut stmt = conn.prepare(
            "SELECT id, task_id, attempt_id, findings_json, outcome, created_at
             FROM validation_runs WHERE task_id = ?1 ORDER BY created_at, id",
        )?;
        let rows = stmt
            .query_map([task_id.to_string()], |row| {
                Ok(ValidationRun {
                    id: row.get::<_, String>(0)?.parse().map_err(|err| {
                        rusqlite::Error::FromSqlConversionFailure(
                            0,
                            rusqlite::types::Type::Text,
                            Box::new(err),
                        )
                    })?,
                    task_id: row.get::<_, String>(1)?.parse().map_err(|err| {
                        rusqlite::Error::FromSqlConversionFailure(
                            1,
                            rusqlite::types::Type::Text,
                            Box::new(err),
                        )
                    })?,
                    attempt_id: row.get(2)?,
                    findings_json: row.get(3)?,
                    outcome: row.get(4)?,
                    created_at: row.get(5)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })
}

fn setting_usize(conn: &Connection, key: &str, default: usize) -> usize {
    match crate::settings::get_in_conn(conn, crate::settings::Scope::Computer, None, key) {
        Ok(Some(Value::Number(number))) => number
            .as_u64()
            .map(|value| value as usize)
            .unwrap_or(default),
        _ => default,
    }
}

fn setting_i64(conn: &Connection, key: &str, default: i64) -> i64 {
    match crate::settings::get_in_conn(conn, crate::settings::Scope::Computer, None, key) {
        Ok(Some(Value::Number(number))) => number.as_i64().unwrap_or(default),
        _ => default,
    }
}

/// Claim lexicon (decision: documented in `.docs/decisions.md`).
pub struct ClaimRule {
    pub phrases: &'static [&'static str],
    pub requires: EvidenceKind,
    pub label: &'static str,
}

pub struct ClaimLexiconEntry {
    pub rule: &'static ClaimRule,
}

pub const CLAIM_LEXICON: &[ClaimRule] = &[
    ClaimRule {
        phrases: &[
            "tests pass",
            "all tests pass",
            "tests are passing",
            "all green",
            "all tests green",
            "test suite passes",
            "tests succeeded",
        ],
        requires: EvidenceKind::TestOutput,
        label: "tests pass",
    },
    ClaimRule {
        phrases: &[
            "builds successfully",
            "build succeeds",
            "build passes",
            "compiles cleanly",
            "build is green",
        ],
        requires: EvidenceKind::CommandResult,
        label: "build succeeds",
    },
    ClaimRule {
        phrases: &[
            "ui complete",
            "ui is complete",
            "ui is done",
            "screenshot attached",
            "screenshots attached",
        ],
        requires: EvidenceKind::Screenshot,
        label: "UI complete / screenshot attached",
    },
    ClaimRule {
        phrases: &["lint passes", "lint is clean"],
        requires: EvidenceKind::CommandResult,
        label: "lint passes",
    },
];

fn command_matches(actual: &str, expected: &str) -> bool {
    let actual = actual.trim();
    let expected = expected.trim();
    actual == expected || actual.starts_with(&format!("{expected} "))
}

fn payload_text<'a>(payload: &'a Value, keys: &[&str]) -> Option<&'a str> {
    for key in keys {
        if let Some(text) = payload.get(*key).and_then(Value::as_str) {
            return Some(text);
        }
    }
    None
}

fn requirement_for(task: &Task, kind: EvidenceKind) -> Option<EvidenceRequirement> {
    task.required_evidence()
        .into_iter()
        .find(|requirement| requirement.kind == kind)
}

fn validate_test_output(
    evidence: &Evidence,
    payload: &Value,
    requirement: Option<&EvidenceRequirement>,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    let kind = evidence.kind.as_str();
    let raw = payload_text(payload, &["output", "raw", "stdout", "text", "result"]);
    let Some(raw) = raw else {
        findings.push(
            Finding::error(
                codes::UNPARSEABLE_TEST_OUTPUT,
                "test_output payload needs a raw runner output string",
            )
            .kind(kind)
            .evidence(evidence.id.to_string()),
        );
        return findings;
    };
    let Some(summary) = parse_test_output(raw) else {
        findings.push(
            Finding::error(
                codes::UNPARSEABLE_TEST_OUTPUT,
                "no recognizable test runner summary line (cargo, vitest/jest, bun, pytest, go, phpunit)",
            )
            .kind(kind)
            .evidence(evidence.id.to_string()),
        );
        return findings;
    };
    if summary.failed > 0 {
        findings.push(
            Finding::error(
                codes::TESTS_FAILED,
                format!(
                    "test run reports {} failed test(s) ({} passed, {} skipped)",
                    summary.failed, summary.passed, summary.skipped
                ),
            )
            .kind(kind)
            .evidence(evidence.id.to_string()),
        );
    }
    if summary.passed == 0 {
        findings.push(
            Finding::error(
                codes::NO_TESTS_RAN,
                format!(
                    "test run has zero passing tests ({} failed, {} skipped)",
                    summary.failed, summary.skipped
                ),
            )
            .kind(kind)
            .evidence(evidence.id.to_string()),
        );
    }
    let command = payload
        .get("command")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if command.is_empty() {
        findings.push(
            Finding::error(
                codes::COMMAND_MISMATCH,
                "test_output requires the `command` field",
            )
            .kind(kind)
            .evidence(evidence.id.to_string()),
        );
    } else if let Some(requirement) = requirement {
        if let Some(expected) = requirement.command.as_deref()
            && !command_matches(command, expected)
        {
            findings.push(
                Finding::error(
                    codes::COMMAND_MISMATCH,
                    format!("command '{command}' does not match required '{expected}'"),
                )
                .kind(kind)
                .evidence(evidence.id.to_string()),
            );
        }
        if let Some(pattern) = requirement.pattern.as_deref()
            && !raw.contains(pattern)
        {
            findings.push(
                Finding::error(
                    codes::PATTERN_MISSING,
                    format!("test output does not contain the required pattern '{pattern}'"),
                )
                .kind(kind)
                .evidence(evidence.id.to_string()),
            );
        }
    }
    check_structured_counts(evidence, payload, &summary, &mut findings);
    findings
}

fn check_structured_counts(
    evidence: &Evidence,
    payload: &Value,
    summary: &TestSummary,
    findings: &mut Vec<Finding>,
) {
    let kind = evidence.kind.as_str();
    if let Some(claimed) = payload.get("passed").and_then(Value::as_u64)
        && claimed != summary.passed
    {
        findings.push(
            Finding::error(
                codes::CLAIM_UNBACKED,
                format!(
                    "claimed passed={claimed} does not match the raw output ({} passed)",
                    summary.passed
                ),
            )
            .kind(kind)
            .evidence(evidence.id.to_string()),
        );
    }
    if let Some(claimed) = payload.get("failed").and_then(Value::as_u64)
        && claimed != summary.failed
    {
        findings.push(
            Finding::error(
                codes::CLAIM_UNBACKED,
                format!(
                    "claimed failed={claimed} does not match the raw output ({} failed)",
                    summary.failed
                ),
            )
            .kind(kind)
            .evidence(evidence.id.to_string()),
        );
    }
}

fn normalize_path(path: &str) -> String {
    path.trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .to_string()
}

pub(crate) fn validate_file_diff(
    evidence: &Evidence,
    payload: &Value,
    diff: Option<&TaskDiffData>,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    let kind = evidence.kind.as_str();
    let Some(diff) = diff else {
        findings.push(
            Finding::error(
                codes::DIFF_MISMATCH,
                "cannot recompute the task diff: no worktree or base commit",
            )
            .kind(kind)
            .evidence(evidence.id.to_string()),
        );
        return findings;
    };
    if diff.is_empty() {
        findings.push(
            Finding::error(
                codes::DIFF_EMPTY,
                "the real task diff is empty; commit the work before posting a file_diff",
            )
            .kind(kind)
            .evidence(evidence.id.to_string()),
        );
    }
    let real_paths: HashSet<&str> = diff.changed_paths.iter().map(|p| p.as_str()).collect();
    let claimed: Vec<String> = match payload.get("files") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| match item {
                Value::String(path) => Some(normalize_path(path)),
                Value::Object(map) => map
                    .get("path")
                    .or_else(|| map.get("file"))
                    .and_then(Value::as_str)
                    .map(normalize_path),
                _ => None,
            })
            .collect(),
        _ => {
            findings.push(
                Finding::error(
                    codes::DIFF_MISMATCH,
                    "file_diff payload must list the claimed `files`",
                )
                .kind(kind)
                .evidence(evidence.id.to_string()),
            );
            Vec::new()
        }
    };
    for path in &claimed {
        if !real_paths.contains(path.as_str()) {
            findings.push(
                Finding::error(
                    codes::DIFF_MISMATCH,
                    format!("claimed file '{path}' was not changed on the task branch"),
                )
                .kind(kind)
                .evidence(evidence.id.to_string()),
            );
        }
    }
    let stats = payload.get("stats");
    let additions = stats
        .and_then(|s| s.get("additions"))
        .or_else(|| payload.get("additions"))
        .and_then(Value::as_u64);
    let deletions = stats
        .and_then(|s| s.get("deletions"))
        .or_else(|| payload.get("deletions"))
        .and_then(Value::as_u64);
    let files_count = stats.and_then(|s| s.get("files")).and_then(Value::as_u64);
    if let Some(additions) = additions
        && additions != diff.total_added as u64
    {
        findings.push(
            Finding::error(
                codes::DIFF_MISMATCH,
                format!(
                    "claimed additions={additions} does not match the real diff ({} added)",
                    diff.total_added
                ),
            )
            .kind(kind)
            .evidence(evidence.id.to_string()),
        );
    }
    if let Some(deletions) = deletions
        && deletions != diff.total_deleted as u64
    {
        findings.push(
            Finding::error(
                codes::DIFF_MISMATCH,
                format!(
                    "claimed deletions={deletions} does not match the real diff ({} deleted)",
                    diff.total_deleted
                ),
            )
            .kind(kind)
            .evidence(evidence.id.to_string()),
        );
    }
    if let Some(files_count) = files_count
        && files_count != diff.files.len() as u64
    {
        findings.push(
            Finding::error(
                codes::DIFF_MISMATCH,
                format!(
                    "claimed stats.files={files_count} does not match the real diff ({} files)",
                    diff.files.len()
                ),
            )
            .kind(kind)
            .evidence(evidence.id.to_string()),
        );
    }
    findings
}

fn validate_screenshot(
    hub: &Hub,
    evidence: &Evidence,
    payload: &Value,
    requirement: Option<&EvidenceRequirement>,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    let kind = evidence.kind.as_str();
    let err = |code: &str, message: String, findings: &mut Vec<Finding>| {
        findings.push(
            Finding::error(code, message)
                .kind(kind)
                .evidence(evidence.id.to_string()),
        );
    };

    let sha = payload
        .get("artifact")
        .and_then(|artifact| artifact.get("sha256"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            hub.db()
                .read(|conn| {
                    crate::evidence::vault::artifact_for_evidence(conn, &evidence.id.to_string())
                })
                .ok()
                .flatten()
                .map(|artifact| artifact.sha256)
        });
    let Some(sha) = sha else {
        err(
            codes::SCREENSHOT_INVALID,
            "screenshot evidence has no stored vault artifact".into(),
            &mut findings,
        );
        return findings;
    };
    let bytes = match crate::evidence::vault::get(hub, &sha) {
        Ok(bytes) => bytes,
        Err(error) => {
            err(
                codes::SCREENSHOT_INVALID,
                format!("screenshot artifact cannot be read: {}", error.code()),
                &mut findings,
            );
            return findings;
        }
    };
    let max_bytes = {
        let default = DEFAULT_MAX_SCREENSHOT_BYTES;
        hub.db()
            .read(|conn| {
                Ok(setting_usize(
                    conn,
                    "evidence.max_screenshot_bytes",
                    default,
                ))
            })
            .unwrap_or(default)
    };
    if bytes.len() > max_bytes {
        err(
            codes::TOO_LARGE,
            format!(
                "screenshot is {} bytes; the limit is {max_bytes}",
                bytes.len()
            ),
            &mut findings,
        );
        return findings;
    }
    let magic_ok = bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || (bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP");
    if !magic_ok {
        err(
            codes::SCREENSHOT_INVALID,
            "artifact is not a PNG, JPEG or WebP image".into(),
            &mut findings,
        );
        return findings;
    }
    let dimensions = image::ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_dimensions().ok());
    let Some((width, height)) = dimensions else {
        err(
            codes::SCREENSHOT_INVALID,
            "image dimensions cannot be read".into(),
            &mut findings,
        );
        return findings;
    };
    let default_min = hub
        .db()
        .read(|conn| {
            Ok(setting_usize(
                conn,
                "evidence.min_screenshot_dimension",
                DEFAULT_MIN_SCREENSHOT_DIMENSION as usize,
            ))
        })
        .unwrap_or(DEFAULT_MIN_SCREENSHOT_DIMENSION as usize) as u32;
    let min_width = requirement
        .and_then(|req| req.min_width)
        .unwrap_or(default_min);
    let min_height = requirement
        .and_then(|req| req.min_height)
        .unwrap_or(default_min);
    if width < min_width || height < min_height {
        err(
            codes::SCREENSHOT_INVALID,
            format!("screenshot is {width}x{height}; minimum is {min_width}x{min_height}"),
            &mut findings,
        );
        return findings;
    }
    match image::load_from_memory(&bytes) {
        Ok(image) => {
            let rgb = image.to_rgb8();
            let total = (rgb.width() as usize) * (rgb.height() as usize);
            let step = (total / 2_000).max(1);
            let first = rgb.get_pixel(0, 0);
            let mut flat = true;
            let mut index = 0usize;
            while index < total {
                let (x, y) = ((index as u32) % rgb.width(), (index as u32) / rgb.width());
                if rgb.get_pixel(x, y) != first {
                    flat = false;
                    break;
                }
                index += step;
            }
            if flat {
                err(
                    codes::SCREENSHOT_INVALID,
                    "screenshot is a single flat colour".into(),
                    &mut findings,
                );
            }
        }
        Err(_) => err(
            codes::SCREENSHOT_INVALID,
            "screenshot image cannot be decoded".into(),
            &mut findings,
        ),
    }

    // Anti-fake provenance verification (Track D, B7): any screenshot claiming
    // `provenance == "hub_browser_verified"` must have a matching SHA-256 entry
    // written by the Rust Hub in the append-only `browser_host_facts` table.
    if payload.get("provenance").and_then(Value::as_str) == Some("hub_browser_verified") {
        let verified = crate::browser::host_facts::has_verified_browser_screenshot_sha(hub, &sha)
            .unwrap_or(false);
        if !verified {
            err(
                codes::CLAIM_UNBACKED,
                format!(
                    "screenshot claims provenance 'hub_browser_verified' but sha256 {sha} is not recorded in browser_host_facts"
                ),
                &mut findings,
            );
        }
    }
    findings
}

fn validate_command_result(
    evidence: &Evidence,
    payload: &Value,
    requirement: Option<&EvidenceRequirement>,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    let kind = evidence.kind.as_str();
    let command = payload
        .get("command")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if command.is_empty() {
        findings.push(
            Finding::error(
                codes::COMMAND_MISMATCH,
                "command_result needs the `command` field",
            )
            .kind(kind)
            .evidence(evidence.id.to_string()),
        );
    } else if let Some(expected) = requirement.and_then(|req| req.command.as_deref())
        && !command_matches(command, expected)
    {
        findings.push(
            Finding::error(
                codes::COMMAND_MISMATCH,
                format!("command '{command}' does not match required '{expected}'"),
            )
            .kind(kind)
            .evidence(evidence.id.to_string()),
        );
    }
    let exit_code = payload.get("exit_code").and_then(Value::as_i64);
    match exit_code {
        Some(0) => {}
        Some(code) => findings.push(
            Finding::error(
                codes::COMMAND_FAILED,
                format!("command '{command}' exited with code {code}"),
            )
            .kind(kind)
            .evidence(evidence.id.to_string()),
        ),
        None => findings.push(
            Finding::error(
                codes::COMMAND_FAILED,
                "command_result needs a numeric `exit_code`",
            )
            .kind(kind)
            .evidence(evidence.id.to_string()),
        ),
    }
    if let Some(pattern) = requirement.and_then(|req| req.pattern.as_deref()) {
        let haystack = payload
            .get("stdout_tail")
            .or_else(|| payload.get("stdout"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if !haystack.contains(pattern) {
            findings.push(
                Finding::error(
                    codes::PATTERN_MISSING,
                    format!("command output does not contain the required pattern '{pattern}'"),
                )
                .kind(kind)
                .evidence(evidence.id.to_string()),
            );
        }
    }
    findings
}

fn validate_log_output(
    hub: &Hub,
    evidence: &Evidence,
    payload: &Value,
    requirement: Option<&EvidenceRequirement>,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    let kind = evidence.kind.as_str();
    let text = payload_text(payload, &["output", "log", "text", "stdout"]).unwrap_or("");
    if text.trim().is_empty() {
        findings.push(
            Finding::error(codes::LOG_INVALID, "log_output is empty")
                .kind(kind)
                .evidence(evidence.id.to_string()),
        );
        return findings;
    }
    let max_bytes = hub
        .db()
        .read(|conn| {
            Ok(setting_usize(
                conn,
                "evidence.max_log_bytes",
                DEFAULT_MAX_LOG_BYTES,
            ))
        })
        .unwrap_or(DEFAULT_MAX_LOG_BYTES);
    if text.len() > max_bytes {
        findings.push(
            Finding::error(
                codes::TOO_LARGE,
                format!("log is {} bytes; the limit is {max_bytes}", text.len()),
            )
            .kind(kind)
            .evidence(evidence.id.to_string()),
        );
    }
    let trimmed = text.trim();
    let chars: HashSet<char> = trimmed.chars().collect();
    let lines: Vec<&str> = trimmed
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let unique_lines: HashSet<&&str> = lines.iter().collect();
    if chars.len() <= 1 || (lines.len() > 1 && unique_lines.len() <= 1) {
        findings.push(
            Finding::error(codes::LOG_INVALID, "log is a repeated or trivial string")
                .kind(kind)
                .evidence(evidence.id.to_string()),
        );
    }
    if let Some(pattern) = requirement.and_then(|req| req.pattern.as_deref())
        && !text.contains(pattern)
    {
        findings.push(
            Finding::error(
                codes::PATTERN_MISSING,
                format!("log does not contain the required pattern '{pattern}'"),
            )
            .kind(kind)
            .evidence(evidence.id.to_string()),
        );
    }
    findings
}

fn validate_assertion(evidence: &Evidence, payload: &Value) -> Vec<Finding> {
    let text = payload_text(
        payload,
        &[
            "text",
            "statement",
            "claim",
            "assertion",
            "message",
            "summary",
            "output",
        ],
    )
    .unwrap_or("");
    if text.trim().is_empty() {
        return vec![
            Finding::error(codes::ASSERTION_EMPTY, "assertion text is empty")
                .kind(evidence.kind.as_str())
                .evidence(evidence.id.to_string()),
        ];
    }
    Vec::new()
}

fn check_claims(
    evidence: &[Evidence],
    failing_kinds: &HashSet<&'static str>,
    findings: &mut Vec<Finding>,
) {
    let present: HashSet<EvidenceKind> = evidence.iter().map(|record| record.kind).collect();
    let mut claim_texts: Vec<String> = Vec::new();
    for record in evidence {
        let Ok(payload) = serde_json::from_str::<Value>(&record.payload_json) else {
            continue;
        };
        for key in [
            "summary",
            "message",
            "claim",
            "description",
            "statement",
            "text",
        ] {
            if let Some(text) = payload.get(key).and_then(Value::as_str) {
                claim_texts.push(text.to_lowercase());
            }
        }
    }
    for text in &claim_texts {
        for rule in CLAIM_LEXICON {
            let mut claimed = false;
            for phrase in rule.phrases {
                let Some(index) = text.find(phrase) else {
                    continue;
                };
                let before = &text[index.saturating_sub(12)..index];
                if before.contains("not ") || before.contains("n't") || before.contains("never ") {
                    continue;
                }
                claimed = true;
                break;
            }
            if !claimed {
                continue;
            }
            let kind_name = rule.requires.as_str();
            if !present.contains(&rule.requires) {
                findings.push(Finding::error(
                    codes::CLAIM_UNBACKED,
                    format!(
                        "submission claims '{}' but has no {} evidence",
                        rule.label, kind_name
                    ),
                ));
            } else if failing_kinds.contains(kind_name) {
                findings.push(Finding::error(
                    codes::CLAIM_UNBACKED,
                    format!(
                        "submission claims '{}' but its {} evidence failed validation",
                        rule.label, kind_name
                    ),
                ));
            }
        }
    }
}

fn check_replay_freshness_secrets(
    hub: &Hub,
    task: &Task,
    evidence: &[Evidence],
    attempt: Option<(&str, i64)>,
    fencing_token: Option<i64>,
    findings: &mut Vec<Finding>,
) {
    let _ = hub;
    for record in evidence {
        if record.payload_json.len() > crate::evidence::store::MAX_PAYLOAD_BYTES {
            findings.push(
                Finding::error(codes::TOO_LARGE, "evidence payload exceeds the size limit")
                    .kind(record.kind.as_str())
                    .evidence(record.id.to_string()),
            );
        }
        if let Some((_attempt_id, started_at)) = attempt
            && record.created_at < started_at
        {
            findings.push(
                Finding::error(
                    codes::STALE,
                    "evidence predates the current attempt (stale)",
                )
                .kind(record.kind.as_str())
                .evidence(record.id.to_string()),
            );
        }
        if let Ok(payload) = serde_json::from_str::<Value>(&record.payload_json)
            && let Some(token) = payload.get("fencing_token").and_then(Value::as_i64)
            && fencing_token != Some(token)
        {
            findings.push(
                Finding::error(
                    codes::STALE,
                    "evidence references a fencing token that is not the current lease",
                )
                .kind(record.kind.as_str())
                .evidence(record.id.to_string()),
            );
        }
        for hit in secrets::scan(&record.payload_json) {
            findings.push(
                Finding::error(
                    codes::SECRET_DETECTED,
                    format!(
                        "secret pattern '{}' detected in evidence payload ({})",
                        hit.pattern, hit.preview
                    ),
                )
                .kind(record.kind.as_str())
                .evidence(record.id.to_string()),
            );
        }
        let _ = attempt;
        let _ = task;
    }
}

fn check_replay(
    hub: &Hub,
    task_id: TaskId,
    attempt_id: Option<&str>,
    evidence: &[Evidence],
    findings: &mut Vec<Finding>,
) -> HubResult<()> {
    for record in evidence {
        let others: Vec<(String, Option<String>)> = hub.db().read(|conn| {
            let mut stmt = conn.prepare(
                "SELECT task_id, attempt_id FROM evidence
                 WHERE checksum_sha256 = ?1 AND id <> ?2",
            )?;
            let rows = stmt
                .query_map(
                    params![record.checksum_sha256, record.id.to_string()],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
                )?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })?;
        let mut replayed = false;
        for (other_task, other_attempt) in others {
            if other_task != task_id.to_string() {
                replayed = true;
            } else if other_attempt.as_deref() != attempt_id {
                // Same task, an earlier (already-rejected) attempt: replay.
                replayed = true;
            }
        }
        if replayed {
            findings.push(
                Finding::error(
                    codes::REPLAYED,
                    "identical evidence payload was already used by another task or an earlier attempt",
                )
                .kind(record.kind.as_str())
                .evidence(record.id.to_string()),
            );
        }
    }
    Ok(())
}

fn hook_finding_to_finding(finding: &HookFinding) -> Finding {
    let blocked = finding.action == "block" || finding.action == "require_evidence";
    let code = if finding.message.contains("hook.timeout") {
        codes::HOOK_TIMEOUT
    } else if blocked {
        codes::HOOK_BLOCKED
    } else {
        "hook.fired"
    };
    let mut mapped = if blocked {
        Finding::error(
            code,
            format!(
                "[{} {}] {}",
                finding.rule_type, finding.hook_id, finding.message
            ),
        )
    } else {
        Finding::warning(
            code,
            format!(
                "[{} {}] {}",
                finding.rule_type, finding.hook_id, finding.message
            ),
        )
    };
    if let Some(path) = finding.paths.first() {
        mapped = mapped.kind(path.clone());
    }
    mapped.evidence_id = Some(finding.hook_id.clone());
    mapped
}

/// Run the full validation pipeline for a task in `evidence_posted` and apply
/// the system transition.
pub fn validate_and_apply(hub: &Hub, task_id: TaskId) -> HubResult<ValidationOutcome> {
    let task = hub
        .db()
        .read(|conn| task_repo::get(conn, task_id))?
        .ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
    if task.state != TaskState::EvidencePosted {
        return Ok(ValidationOutcome::skipped());
    }

    let (evidence, attempt_row, max_items, active_token) = hub.db().read(|conn| {
        let evidence = crate::evidence::store::latest_for_task(conn, task_id)?;
        let attempt_row: Option<(String, i64)> = conn
            .query_row(
                "SELECT id, started_at FROM task_attempts WHERE task_id = ?1
                 ORDER BY attempt_no DESC LIMIT 1",
                [task_id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .ok();
        let max_items = setting_usize(
            conn,
            "evidence.max_items_per_task",
            DEFAULT_MAX_ITEMS_PER_TASK,
        );
        let active_token = crate::lease::active_for_task(conn, task_id)?.map(|l| l.fencing_token);
        Ok((evidence, attempt_row, max_items, active_token))
    })?;
    let attempt_id = attempt_row.as_ref().map(|(id, _)| id.clone());
    let attempt = attempt_row.as_ref().map(|(id, ts)| (id.as_str(), *ts));

    let now = hub.clock().now_ms();
    let mut findings: Vec<Finding> = Vec::new();

    // 1. Structural: required kinds and their counts.
    let required = task.required_evidence();
    let mut required_counts: HashMap<EvidenceKind, u32> = HashMap::new();
    for requirement in &required {
        let entry = required_counts.entry(requirement.kind).or_insert(0);
        *entry = (*entry).max(requirement.min_count.unwrap_or(1)).max(1);
        // Multiple requirement rows for one kind each need a distinct record
        // unless min_count says otherwise.
    }
    let mut per_kind_rows: HashMap<EvidenceKind, u32> = HashMap::new();
    for requirement in &required {
        *per_kind_rows.entry(requirement.kind).or_insert(0) += 1;
    }
    for (kind, rows) in &per_kind_rows {
        let entry = required_counts.entry(*kind).or_insert(1);
        *entry = (*entry).max(*rows);
    }
    let mut missing: Vec<EvidenceKind> = Vec::new();
    if let Err(error) =
        StructuralEvidenceValidator.validate(&crate::evidence::store::EvidenceContext {
            task: &task,
            evidence: &evidence,
        })
    {
        missing = error.missing.clone();
    }
    for (kind, needed) in &required_counts {
        let distinct: BTreeSet<&str> = evidence
            .iter()
            .filter(|record| record.kind == *kind)
            .map(|record| record.checksum_sha256.as_str())
            .collect();
        if (distinct.len() as u32) < *needed && !missing.contains(kind) {
            missing.push(*kind);
        }
        if (distinct.len() as u32) < *needed {
            findings.push(
                Finding::error(
                    codes::MISSING_KIND,
                    format!(
                        "missing required evidence kind '{}' (need {needed} distinct record(s), found {})",
                        kind.as_str(),
                        distinct.len()
                    ),
                )
                .kind(kind.as_str()),
            );
        }
    }
    for kind in &missing {
        if !findings
            .iter()
            .any(|f| f.code == codes::MISSING_KIND && f.kind.as_deref() == Some(kind.as_str()))
        {
            findings.push(
                Finding::error(
                    codes::MISSING_KIND,
                    format!("missing required evidence kind '{}'", kind.as_str()),
                )
                .kind(kind.as_str()),
            );
        }
    }

    if evidence.len() > max_items {
        findings.push(Finding::error(
            codes::TOO_MANY,
            format!(
                "task has {} evidence records; the limit is {max_items}",
                evidence.len()
            ),
        ));
    }

    // Shared Hub-recomputed diff for file_diff validation and hooks.
    let diff = crate::evidence::diff::task_diff_data(hub, &task)?;

    // 2. Per-kind validators.
    let mut failing_kinds: HashSet<&'static str> = HashSet::new();
    for record in &evidence {
        let payload: Value = serde_json::from_str(&record.payload_json).unwrap_or(Value::Null);
        let requirement = requirement_for(&task, record.kind);
        let record_findings = match record.kind {
            EvidenceKind::TestOutput => {
                validate_test_output(record, &payload, requirement.as_ref())
            }
            EvidenceKind::FileDiff => validate_file_diff(record, &payload, diff.as_ref()),
            EvidenceKind::Screenshot => {
                validate_screenshot(hub, record, &payload, requirement.as_ref())
            }
            EvidenceKind::CommandResult => {
                validate_command_result(record, &payload, requirement.as_ref())
            }
            EvidenceKind::LogOutput => {
                validate_log_output(hub, record, &payload, requirement.as_ref())
            }
            EvidenceKind::Assertion => validate_assertion(record, &payload),
        };
        if record_findings.iter().any(Finding::is_error) {
            failing_kinds.insert(record.kind.as_str());
        }
        findings.extend(record_findings);
    }

    // 3. Anti-fake checks.
    check_replay(
        hub,
        task_id,
        attempt_id.as_deref(),
        &evidence,
        &mut findings,
    )?;
    check_replay_freshness_secrets(hub, &task, &evidence, attempt, active_token, &mut findings);
    check_claims(&evidence, &failing_kinds, &mut findings);

    // 4. Hooks at before_complete and before_review.
    for boundary in [HookBoundary::BeforeComplete, HookBoundary::BeforeReview] {
        let report = evaluate_hooks(
            hub,
            &EvaluationInput {
                task: &task,
                attempt_id: attempt_id.as_deref(),
                boundary,
                diff: diff.as_ref(),
                evidence: &evidence,
            },
            false,
        )?;
        for hook_finding in &report.findings {
            findings.push(hook_finding_to_finding(hook_finding));
        }
    }

    let passed = !findings.iter().any(Finding::is_error);
    let run_id = ValidationRunId::new();
    let outcome = if passed { "passed" } else { "failed" };
    hub.db().write(|tx| {
        tx.execute(
            "INSERT INTO validation_runs (id, task_id, attempt_id, findings_json, outcome, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                run_id.to_string(),
                task_id.to_string(),
                attempt_id,
                json!(findings).to_string(),
                outcome,
                now
            ],
        )?;
        audit::append(
            tx,
            AuditEntry::new(now, crate::audit::ActorType::System, "evidence.validated", "task")
                .entity_id(task_id.to_string())
                .payload(json!({
                    "outcome": outcome,
                    "findings": findings.len(),
                    "codes": findings.iter().map(|f| f.code.clone()).collect::<Vec<_>>(),
                })),
        )?;
        Ok(())
    })?;

    let system = Actor::system();
    if passed {
        hub.events().publish(HubEvent::new(
            now,
            "evidence.validated",
            EntityRef::new("task", task_id.to_string()),
            json!({ "taskId": task_id.to_string(), "outcome": "passed", "findings": findings }),
        ));
        hub.apply_event(
            task_id,
            TaskEvent::ValidationPassed,
            &system,
            EventInput::default(),
        )?;
        crate::review::on_validation_passed(hub, task_id)?;
    } else {
        let message = if let Some(first) = findings.iter().find(|f| f.is_error()) {
            if findings.iter().filter(|f| f.is_error()).count() > 1 {
                format!(
                    "{} (+{} more)",
                    first.message,
                    findings.iter().filter(|f| f.is_error()).count() - 1
                )
            } else {
                first.message.clone()
            }
        } else {
            "validation failed".into()
        };
        hub.events().publish(HubEvent::new(
            now,
            "evidence.rejected",
            EntityRef::new("task", task_id.to_string()),
            json!({ "taskId": task_id.to_string(), "outcome": "failed", "findings": findings }),
        ));
        hub.apply_event(
            task_id,
            TaskEvent::ValidationFailed,
            &system,
            EventInput {
                reason: Some(message),
                ..Default::default()
            },
        )?;
        // Validation-failure loop escalation.
        let threshold = hub
            .db()
            .read(|conn| {
                Ok(setting_i64(
                    conn,
                    "agents.validation_failure_threshold",
                    DEFAULT_VALIDATION_FAILURE_THRESHOLD,
                ))
            })
            .unwrap_or(DEFAULT_VALIDATION_FAILURE_THRESHOLD)
            .max(1);
        let failed_runs: i64 = hub.db().read(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM validation_runs WHERE task_id = ?1 AND outcome = 'failed'",
                [task_id.to_string()],
                |row| row.get(0),
            )?)
        })?;
        if failed_runs >= threshold {
            crate::escalation::open_escalation(hub, task_id, "validation_failure_loop", None)?;
        }
    }

    Ok(ValidationOutcome {
        ran: true,
        passed,
        run_id: Some(run_id),
        findings,
        missing,
    })
}

/// Dry-run hook check used by the `check_hooks` MCP tool (no state change).
pub fn check_hooks_dry_run(hub: &Hub, task_id: TaskId) -> HubResult<serde_json::Value> {
    let task = hub
        .db()
        .read(|conn| task_repo::get(conn, task_id))?
        .ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
    let evidence = hub
        .db()
        .read(|conn| crate::evidence::store::latest_for_task(conn, task_id))?;
    let diff = crate::evidence::diff::task_diff_data(hub, &task)?;
    let attempt_id = hub
        .db()
        .read(|conn| task_repo::open_attempt_of(conn, task_id))?
        .map(|(id, _)| id);
    let mut all = Vec::new();
    let mut blocked = false;
    for boundary in HookBoundary::ALL {
        let report = evaluate_hooks(
            hub,
            &EvaluationInput {
                task: &task,
                attempt_id: attempt_id.as_deref(),
                boundary,
                diff: diff.as_ref(),
                evidence: &evidence,
            },
            true,
        )?;
        blocked |= report.blocked;
        all.push(json!({
            "boundary": boundary.as_str(),
            "blocked": report.blocked,
            "findings": report.findings,
        }));
    }
    Ok(json!({ "task_id": task_id.to_string(), "blocked": blocked, "boundaries": all }))
}

#[cfg(test)]
mod extra_tests;
#[cfg(test)]
mod tests;
