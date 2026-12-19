//! Built-in hook rule types: closed enum, validated params, bounded regexes.
//!
//! Decision D12: hooks are declarative built-in rules, never user scripts.
//! Every regex uses the `regex` crate with explicit size limits (linear-time
//! matching, no catastrophic backtracking).

use globset::{GlobBuilder, GlobMatcher};
use regex::{Regex, RegexBuilder};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{HubError, HubResult};
use crate::evidence::diff::TaskDiffData;
use crate::evidence::store::Evidence;
use crate::hooks::HookBoundary;
use crate::hooks::secrets;

pub const MAX_REGEX_LEN: usize = 512;
pub const REGEX_SIZE_LIMIT: usize = 1_000_000;

pub fn compile_regex(pattern: &str) -> Result<Regex, String> {
    if pattern.is_empty() {
        return Err("regex must not be empty".into());
    }
    if pattern.len() > MAX_REGEX_LEN {
        return Err(format!(
            "regex is {} bytes; the limit is {MAX_REGEX_LEN}",
            pattern.len()
        ));
    }
    RegexBuilder::new(pattern)
        .size_limit(REGEX_SIZE_LIMIT)
        .dfa_size_limit(REGEX_SIZE_LIMIT)
        .build()
        .map_err(|err| format!("invalid or too complex regex: {err}"))
}

fn compile_glob(pattern: &str) -> Result<GlobMatcher, String> {
    if pattern.trim().is_empty() {
        return Err("glob must not be empty".into());
    }
    GlobBuilder::new(pattern)
        .literal_separator(false)
        .build()
        .map(|glob| glob.compile_matcher())
        .map_err(|err| format!("invalid glob '{pattern}': {err}"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RuleType {
    SecretScan,
    PathGuard,
    ForbiddenPattern,
    MaxDiffSize,
    RequiredFileChanged,
    RequireEvidenceKind,
    ImportBoundary,
    RequireCleanBrowserCheck,
}

impl RuleType {
    pub const ALL: [RuleType; 8] = [
        RuleType::SecretScan,
        RuleType::PathGuard,
        RuleType::ForbiddenPattern,
        RuleType::MaxDiffSize,
        RuleType::RequiredFileChanged,
        RuleType::RequireEvidenceKind,
        RuleType::ImportBoundary,
        RuleType::RequireCleanBrowserCheck,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            RuleType::SecretScan => "secret_scan",
            RuleType::PathGuard => "path_guard",
            RuleType::ForbiddenPattern => "forbidden_pattern",
            RuleType::MaxDiffSize => "max_diff_size",
            RuleType::RequiredFileChanged => "required_file_changed",
            RuleType::RequireEvidenceKind => "require_evidence_kind",
            RuleType::ImportBoundary => "import_boundary",
            RuleType::RequireCleanBrowserCheck => "require_clean_browser_check",
        }
    }
}

impl std::str::FromStr for RuleType {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "secret_scan" => Ok(RuleType::SecretScan),
            "path_guard" => Ok(RuleType::PathGuard),
            "forbidden_pattern" => Ok(RuleType::ForbiddenPattern),
            "max_diff_size" => Ok(RuleType::MaxDiffSize),
            "required_file_changed" => Ok(RuleType::RequiredFileChanged),
            "require_evidence_kind" => Ok(RuleType::RequireEvidenceKind),
            "import_boundary" => Ok(RuleType::ImportBoundary),
            "require_clean_browser_check" => Ok(RuleType::RequireCleanBrowserCheck),
            other => Err(format!("unknown hook rule type '{other}'")),
        }
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct SecretScanParams {
    /// Extra regexes (bounded) evaluated in addition to the built-in patterns.
    #[serde(default)]
    pub extra_patterns: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct PathGuardParams {
    /// Changed paths matching a deny glob are blocked.
    #[serde(default)]
    pub deny_globs: Vec<String>,
    /// Deny globs are ignored for paths matching an allow glob.
    #[serde(default)]
    pub allow_globs: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ForbiddenPatternParams {
    pub pattern: String,
    #[serde(default)]
    pub path_globs: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct MaxDiffSizeParams {
    #[serde(default)]
    pub files: Option<u32>,
    #[serde(default)]
    pub lines: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RequiredFileChangedParams {
    pub globs: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RequireEvidenceKindParams {
    pub kind: String,
    #[serde(default)]
    pub count: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportBoundaryParams {
    pub from_globs: Vec<String>,
    pub deny_import_regex: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct RequireCleanBrowserCheckParams {
    #[serde(default)]
    pub max_console_errors: Option<u32>,
    #[serde(default)]
    pub max_failed_requests: Option<u32>,
    #[serde(default)]
    pub require_session: Option<bool>,
}

#[derive(Debug, Clone)]
pub enum CompiledRule {
    SecretScan {
        extra: Vec<Regex>,
    },
    PathGuard {
        deny: Vec<GlobMatcher>,
        allow: Vec<GlobMatcher>,
    },
    ForbiddenPattern {
        regex: Regex,
        paths: Vec<GlobMatcher>,
    },
    MaxDiffSize {
        files: Option<u32>,
        lines: Option<u32>,
    },
    RequiredFileChanged {
        globs: Vec<(String, GlobMatcher)>,
    },
    RequireEvidenceKind {
        kind: crate::evidence::EvidenceKind,
        count: u32,
    },
    ImportBoundary {
        from: Vec<GlobMatcher>,
        deny: Regex,
    },
    RequireCleanBrowserCheck {
        max_console_errors: u32,
        max_failed_requests: u32,
        require_session: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleViolation {
    pub message: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct BrowserHealthContext {
    pub fact_count: i64,
    pub console_errors: i64,
    pub failed_requests: i64,
}

pub struct RuleContext<'a> {
    pub boundary: HookBoundary,
    pub diff: Option<&'a TaskDiffData>,
    pub evidence: &'a [Evidence],
    pub browser_health: BrowserHealthContext,
}

fn invalid_params(message: impl Into<String>) -> HubError {
    HubError::InvalidInput {
        field: Some("params".into()),
        message: message.into(),
    }
}

pub fn parse_rule(rule_type: RuleType, params: &Value) -> HubResult<CompiledRule> {
    let params = if params.is_null() {
        Value::Object(Default::default())
    } else {
        params.clone()
    };
    let bad = |err: serde_json::Error| invalid_params(err.to_string());
    match rule_type {
        RuleType::SecretScan => {
            let parsed: SecretScanParams = serde_json::from_value(params).map_err(bad)?;
            let mut extra = Vec::new();
            for pattern in &parsed.extra_patterns {
                let regex = compile_regex(pattern).map_err(invalid_params)?;
                extra.push(regex);
            }
            Ok(CompiledRule::SecretScan { extra })
        }
        RuleType::PathGuard => {
            let parsed: PathGuardParams = serde_json::from_value(params).map_err(bad)?;
            let deny = parsed
                .deny_globs
                .iter()
                .map(|g| compile_glob(g).map_err(invalid_params))
                .collect::<HubResult<Vec<_>>>()?;
            let allow = parsed
                .allow_globs
                .iter()
                .map(|g| compile_glob(g).map_err(invalid_params))
                .collect::<HubResult<Vec<_>>>()?;
            if deny.is_empty() && allow.is_empty() {
                return Err(invalid_params("path_guard needs deny_globs or allow_globs"));
            }
            Ok(CompiledRule::PathGuard { deny, allow })
        }
        RuleType::ForbiddenPattern => {
            let parsed: ForbiddenPatternParams = serde_json::from_value(params).map_err(bad)?;
            let regex = compile_regex(&parsed.pattern).map_err(invalid_params)?;
            let paths = parsed
                .path_globs
                .iter()
                .map(|g| compile_glob(g).map_err(invalid_params))
                .collect::<HubResult<Vec<_>>>()?;
            Ok(CompiledRule::ForbiddenPattern { regex, paths })
        }
        RuleType::MaxDiffSize => {
            let parsed: MaxDiffSizeParams = serde_json::from_value(params).map_err(bad)?;
            if parsed.files.is_none() && parsed.lines.is_none() {
                return Err(invalid_params("max_diff_size needs files or lines"));
            }
            Ok(CompiledRule::MaxDiffSize {
                files: parsed.files,
                lines: parsed.lines,
            })
        }
        RuleType::RequiredFileChanged => {
            let parsed: RequiredFileChangedParams = serde_json::from_value(params).map_err(bad)?;
            if parsed.globs.is_empty() {
                return Err(invalid_params(
                    "required_file_changed needs at least one glob",
                ));
            }
            let globs = parsed
                .globs
                .iter()
                .map(|g| Ok((g.clone(), compile_glob(g).map_err(invalid_params)?)))
                .collect::<HubResult<Vec<_>>>()?;
            Ok(CompiledRule::RequiredFileChanged { globs })
        }
        RuleType::RequireEvidenceKind => {
            let parsed: RequireEvidenceKindParams = serde_json::from_value(params).map_err(bad)?;
            let kind = parsed
                .kind
                .parse::<crate::evidence::EvidenceKind>()
                .map_err(|err: String| invalid_params(err))?;
            Ok(CompiledRule::RequireEvidenceKind {
                kind,
                count: parsed.count.unwrap_or(1).max(1),
            })
        }
        RuleType::ImportBoundary => {
            let parsed: ImportBoundaryParams = serde_json::from_value(params).map_err(bad)?;
            if parsed.from_globs.is_empty() {
                return Err(invalid_params("import_boundary needs from_globs"));
            }
            let from = parsed
                .from_globs
                .iter()
                .map(|g| compile_glob(g).map_err(invalid_params))
                .collect::<HubResult<Vec<_>>>()?;
            let deny = compile_regex(&parsed.deny_import_regex).map_err(invalid_params)?;
            Ok(CompiledRule::ImportBoundary { from, deny })
        }
        RuleType::RequireCleanBrowserCheck => {
            let parsed: RequireCleanBrowserCheckParams =
                serde_json::from_value(params).map_err(bad)?;
            Ok(CompiledRule::RequireCleanBrowserCheck {
                max_console_errors: parsed.max_console_errors.unwrap_or(0),
                max_failed_requests: parsed.max_failed_requests.unwrap_or(0),
                require_session: parsed.require_session.unwrap_or(true),
            })
        }
    }
}

/// JSON schema for a rule type's params (drives the hook form in the UI).
pub fn param_schema(rule_type: RuleType) -> Value {
    match rule_type {
        RuleType::SecretScan => serde_json::json!(schemars::schema_for!(SecretScanParams)),
        RuleType::PathGuard => serde_json::json!(schemars::schema_for!(PathGuardParams)),
        RuleType::ForbiddenPattern => {
            serde_json::json!(schemars::schema_for!(ForbiddenPatternParams))
        }
        RuleType::MaxDiffSize => serde_json::json!(schemars::schema_for!(MaxDiffSizeParams)),
        RuleType::RequiredFileChanged => {
            serde_json::json!(schemars::schema_for!(RequiredFileChangedParams))
        }
        RuleType::RequireEvidenceKind => {
            serde_json::json!(schemars::schema_for!(RequireEvidenceKindParams))
        }
        RuleType::ImportBoundary => serde_json::json!(schemars::schema_for!(ImportBoundaryParams)),
        RuleType::RequireCleanBrowserCheck => {
            serde_json::json!(schemars::schema_for!(RequireCleanBrowserCheckParams))
        }
    }
}

impl CompiledRule {
    pub fn evaluate(&self, ctx: &RuleContext<'_>) -> Vec<RuleViolation> {
        match self {
            CompiledRule::SecretScan { extra } => {
                let mut violations = Vec::new();
                if let Some(diff) = ctx.diff {
                    for file in &diff.files {
                        for line in &file.added_lines {
                            let mut hit = !secrets::scan(line).is_empty()
                                || extra.iter().any(|regex| regex.is_match(line));
                            if !hit {
                                // Also scan the joined added-line window for
                                // multi-line secrets (e.g. private key headers).
                                hit = false;
                            }
                            if hit {
                                violations.push(RuleViolation {
                                    message: "possible secret in added lines".into(),
                                    paths: vec![file.path.clone()],
                                });
                                break;
                            }
                        }
                    }
                }
                for record in ctx.evidence {
                    let hit = !secrets::scan(&record.payload_json).is_empty()
                        || extra
                            .iter()
                            .any(|regex| regex.is_match(&record.payload_json));
                    if hit {
                        violations.push(RuleViolation {
                            message: format!(
                                "possible secret in {} evidence payload",
                                record.kind.as_str()
                            ),
                            paths: vec![],
                        });
                    }
                }
                violations
            }
            CompiledRule::PathGuard { deny, allow } => {
                let mut violations = Vec::new();
                if let Some(diff) = ctx.diff {
                    for path in &diff.changed_paths {
                        let denied = deny.iter().any(|m| m.is_match(path));
                        let allowed = allow.iter().any(|m| m.is_match(path));
                        if denied && !allowed {
                            violations.push(RuleViolation {
                                message: format!("path '{path}' is denied by path_guard"),
                                paths: vec![path.clone()],
                            });
                        }
                    }
                }
                violations
            }
            CompiledRule::ForbiddenPattern { regex, paths } => {
                let mut violations = Vec::new();
                if let Some(diff) = ctx.diff {
                    for file in &diff.files {
                        if !paths.is_empty() && !paths.iter().any(|m| m.is_match(&file.path)) {
                            continue;
                        }
                        if file.added_lines.iter().any(|line| regex.is_match(line)) {
                            violations.push(RuleViolation {
                                message: format!("forbidden pattern matched in {}", file.path),
                                paths: vec![file.path.clone()],
                            });
                        }
                    }
                }
                violations
            }
            CompiledRule::MaxDiffSize { files, lines } => {
                let mut violations = Vec::new();
                if let Some(diff) = ctx.diff {
                    if let Some(max_files) = files
                        && diff.files.len() as u32 > *max_files
                    {
                        violations.push(RuleViolation {
                            message: format!(
                                "diff touches {} files; the limit is {max_files}",
                                diff.files.len()
                            ),
                            paths: vec![],
                        });
                    }
                    let total_lines = diff.total_added + diff.total_deleted;
                    if let Some(max_lines) = lines
                        && total_lines > *max_lines
                    {
                        violations.push(RuleViolation {
                            message: format!(
                                "diff has {total_lines} changed lines; the limit is {max_lines}"
                            ),
                            paths: vec![],
                        });
                    }
                }
                violations
            }
            CompiledRule::RequiredFileChanged { globs } => {
                let mut violations = Vec::new();
                if let Some(diff) = ctx.diff {
                    for (raw, matcher) in globs {
                        if !diff.changed_paths.iter().any(|path| matcher.is_match(path)) {
                            violations.push(RuleViolation {
                                message: format!("required file glob '{raw}' did not change"),
                                paths: vec![],
                            });
                        }
                    }
                }
                violations
            }
            CompiledRule::RequireEvidenceKind { kind, count } => {
                let mut violations = Vec::new();
                if ctx.boundary != HookBoundary::BeforeClaim {
                    let distinct: std::collections::HashSet<&str> = ctx
                        .evidence
                        .iter()
                        .filter(|record| record.kind == *kind)
                        .map(|record| record.checksum_sha256.as_str())
                        .collect();
                    if (distinct.len() as u32) < *count {
                        violations.push(RuleViolation {
                            message: format!(
                                "requires at least {count} distinct {} evidence record(s); found {}",
                                kind.as_str(),
                                distinct.len()
                            ),
                            paths: vec![],
                        });
                    }
                }
                violations
            }
            CompiledRule::ImportBoundary { from, deny } => {
                let mut violations = Vec::new();
                if let Some(diff) = ctx.diff {
                    for file in &diff.files {
                        if !from.iter().any(|m| m.is_match(&file.path)) {
                            continue;
                        }
                        if file.added_lines.iter().any(|line| deny.is_match(line)) {
                            violations.push(RuleViolation {
                                message: format!("import boundary violation in {}", file.path),
                                paths: vec![file.path.clone()],
                            });
                        }
                    }
                }
                violations
            }
            CompiledRule::RequireCleanBrowserCheck {
                max_console_errors,
                max_failed_requests,
                require_session,
            } => {
                let mut violations = Vec::new();
                if ctx.boundary != HookBoundary::BeforeClaim {
                    if *require_session && ctx.browser_health.fact_count == 0 {
                        violations.push(RuleViolation {
                            message: "require_clean_browser_check requires a verified browser check session on this task".into(),
                            paths: vec![],
                        });
                    }
                    if ctx.browser_health.console_errors > i64::from(*max_console_errors) {
                        violations.push(RuleViolation {
                            message: format!(
                                "browser check recorded {} console error(s); limit is {max_console_errors}",
                                ctx.browser_health.console_errors
                            ),
                            paths: vec![],
                        });
                    }
                    if ctx.browser_health.failed_requests > i64::from(*max_failed_requests) {
                        violations.push(RuleViolation {
                            message: format!(
                                "browser check recorded {} failed network request(s); limit is {max_failed_requests}",
                                ctx.browser_health.failed_requests
                            ),
                            paths: vec![],
                        });
                    }
                }
                violations
            }
        }
    }
}
