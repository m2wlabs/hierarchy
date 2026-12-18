//! Built-in secret patterns shared by hooks and evidence validation.
//!
//! Scanning is deterministic and linear-time (`regex` crate). Matches are
//! redacted before anything is shown to a user or agent.

use std::sync::LazyLock;

use regex::Regex;

pub struct SecretPattern {
    pub name: &'static str,
    pub regex: Regex,
}

static PATTERNS: LazyLock<Vec<SecretPattern>> = LazyLock::new(|| {
    let raw: &[(&'static str, &str)] = &[
        ("aws_access_key", r"AKIA[0-9A-Z]{16}"),
        ("github_token", r"gh[pousr]_[A-Za-z0-9]{36}"),
        ("github_pat", r"github_pat_[A-Za-z0-9_]{20,}"),
        ("stripe_key", r"sk_(?:live|test)_[0-9A-Za-z]{16,}"),
        ("private_key", r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----"),
        (
            "jwt",
            r"eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}",
        ),
        ("bearer_token", r"(?i)bearer\s+[A-Za-z0-9._~+/-]{16,}=*"),
        (
            "generic_assignment",
            r#"(?i)(?:api[_-]?key|secret|password|passwd|token)\s*[:=]\s*["']?[A-Za-z0-9+/=_-]{16,}"#,
        ),
        ("slack_token", r"xox[baprs]-[A-Za-z0-9-]{10,}"),
    ];
    raw.iter()
        .map(|(name, pattern)| SecretPattern {
            name,
            regex: Regex::new(pattern).expect("built-in secret pattern compiles"),
        })
        .collect()
});

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretMatch {
    pub pattern: &'static str,
    /// Redacted preview (never the raw secret).
    pub preview: String,
}

/// Scan text for all built-in secret patterns.
pub fn scan(text: &str) -> Vec<SecretMatch> {
    let mut hits = Vec::new();
    for pattern in PATTERNS.iter() {
        for found in pattern.regex.find_iter(text) {
            let raw = found.as_str();
            hits.push(SecretMatch {
                pattern: pattern.name,
                preview: redact_fragment(raw),
            });
            if hits.len() >= 32 {
                return hits;
            }
        }
    }
    hits
}

/// Replace built-in secret patterns with `[REDACTED]`.
pub fn redact(text: &str) -> String {
    let mut out = text.to_string();
    for pattern in PATTERNS.iter() {
        out = pattern.regex.replace_all(&out, "[REDACTED]").into_owned();
    }
    out
}

/// Redact secret-looking values inside a JSON payload for display.
pub fn redact_json(value: &serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::String(text) => serde_json::Value::String(redact(text)),
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.iter().map(redact_json).collect())
        }
        serde_json::Value::Object(map) => serde_json::Value::Object(
            map.iter()
                .map(|(key, value)| (key.clone(), redact_json(value)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn redact_fragment(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    if chars.len() <= 8 {
        return "[REDACTED]".to_string();
    }
    let head: String = chars[..4].iter().collect();
    format!("{head}…[REDACTED]")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_and_redacts_common_secrets() {
        for sample in [
            "AKIAIOSFODNN7EXAMPLE",
            "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
            "sk_live_abcdefghijklmnop1234",
            "-----BEGIN RSA PRIVATE KEY-----",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefghijklmnop",
            "api_key = \"supersecretvalue123456\"",
        ] {
            let hits = scan(sample);
            assert!(!hits.is_empty(), "expected a hit for {sample}");
            assert!(!redact(sample).contains("supersecretvalue123456"));
            assert!(redact(sample).contains("[REDACTED]"));
        }
        assert!(scan("fn main() { println!(\"hello\"); }").is_empty());
    }
}
