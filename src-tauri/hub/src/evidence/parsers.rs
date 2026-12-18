//! Real test-runner summary parsers (decision D11: deterministic, no LLM).
//!
//! Supported runners: cargo test, vitest, jest, bun test, pytest, go test,
//! phpunit. Each parser returns passed/failed/skipped counts from the raw
//! captured output; `None` means no recognizable summary line was found.

use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TestSummary {
    pub passed: u64,
    pub failed: u64,
    pub skipped: u64,
}

impl TestSummary {
    pub fn total(&self) -> u64 {
        self.passed + self.failed + self.skipped
    }
}

fn strip_ansi(input: &str) -> String {
    static ANSI: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\x1b\[[0-9;]*[A-Za-z]").expect("ansi regex"));
    ANSI.replace_all(input, "").into_owned()
}

fn number_before(text: &str, keyword: &str) -> Option<u64> {
    // Matches "<number> <keyword>" allowing an optional comma in the number.
    let needle = keyword;
    let idx = text.find(needle)?;
    let prefix = &text[..idx];
    let digits: String = prefix
        .chars()
        .rev()
        .skip_while(|c| c.is_whitespace())
        .take_while(|c| c.is_ascii_digit() || *c == ',')
        .collect::<String>()
        .chars()
        .rev()
        .filter(|c| *c != ',')
        .collect();
    digits.parse().ok()
}

fn parse_cargo(text: &str) -> Option<TestSummary> {
    let mut found = false;
    let mut passed = 0;
    let mut failed = 0;
    let mut skipped = 0;
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("test result:") {
            // e.g. "ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out"
            if let Some(p) = number_before(rest, "passed") {
                found = true;
                passed += p;
            }
            if let Some(f) = number_before(rest, "failed") {
                failed += f;
            }
            if let Some(s) = number_before(rest, "ignored") {
                skipped += s;
            }
        }
    }
    found.then_some(TestSummary {
        passed,
        failed,
        skipped,
    })
}

fn parse_jest_vitest(text: &str) -> Option<TestSummary> {
    // "Tests:  3 passed, 1 failed, 2 skipped, 5 total" (vitest)
    // "Tests:       1 failed, 2 passed, 3 total" (jest)
    let mut best: Option<TestSummary> = None;
    for line in text.lines() {
        let line = line.trim();
        if !(line.starts_with("Tests:") || line.starts_with("Tests ")) {
            continue;
        }
        let has_any = [" passed", " failed", " skipped", " todo", " total"]
            .iter()
            .any(|k| line.contains(k));
        if !has_any {
            continue;
        }
        let passed = number_before(line, "passed").unwrap_or(0);
        let failed = number_before(line, "failed").unwrap_or(0);
        let skipped =
            number_before(line, "skipped").unwrap_or(0) + number_before(line, "todo").unwrap_or(0);
        if passed > 0 || failed > 0 || skipped > 0 {
            best = Some(TestSummary {
                passed,
                failed,
                skipped,
            });
        }
    }
    best
}

fn parse_bun(text: &str) -> Option<TestSummary> {
    static LINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\s*(\d+)\s+(pass|fail|skip)\s*$").expect("bun summary regex")
    });
    let mut passed = 0;
    let mut failed = 0;
    let mut skipped = 0;
    let mut found = false;
    for line in text.lines() {
        if let Some(captures) = LINE.captures(line) {
            let count: u64 = captures[1].parse().unwrap_or(0);
            match &captures[2] {
                "pass" => passed += count,
                "fail" => failed += count,
                "skip" => skipped += count,
                _ => {}
            }
            found = true;
        }
    }
    if found {
        return Some(TestSummary {
            passed,
            failed,
            skipped,
        });
    }
    // Also accept the compact one-line form "3 pass, 1 fail".
    if text.contains(" pass") && (text.contains(" fail") || text.contains("Ran ")) {
        let passed = number_before(text, "pass").unwrap_or(0);
        let failed = number_before(text, "fail").unwrap_or(0);
        let skipped = number_before(text, "skip").unwrap_or(0);
        if passed > 0 || failed > 0 {
            return Some(TestSummary {
                passed,
                failed,
                skipped,
            });
        }
    }
    None
}

fn parse_pytest(text: &str) -> Option<TestSummary> {
    let mut best: Option<TestSummary> = None;
    for line in text.lines() {
        let line = line.trim().trim_matches('=').trim();
        if !(line.contains(" passed")
            || line.contains(" failed")
            || line.contains(" error")
            || line.contains("no tests ran"))
        {
            continue;
        }
        if !line.contains(" in ") && !line.contains("no tests ran") {
            continue;
        }
        if line.contains("no tests ran") {
            return Some(TestSummary {
                passed: 0,
                failed: 0,
                skipped: 0,
            });
        }
        let passed = number_before(line, "passed").unwrap_or(0);
        let failed = number_before(line, "failed").unwrap_or(0)
            + number_before(line, "error").unwrap_or(0)
            + number_before(line, "errors").unwrap_or(0);
        let skipped = number_before(line, "skipped").unwrap_or(0)
            + number_before(line, "xfailed").unwrap_or(0)
            + number_before(line, "xpassed").unwrap_or(0);
        if passed > 0 || failed > 0 || skipped > 0 {
            best = Some(TestSummary {
                passed,
                failed,
                skipped,
            });
        }
    }
    best
}

fn parse_go(text: &str) -> Option<TestSummary> {
    let mut passed = 0;
    let mut failed = 0;
    let mut skipped = 0;
    let mut found = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with("--- PASS:") {
            passed += 1;
            found = true;
        } else if line.starts_with("--- FAIL:") {
            failed += 1;
            found = true;
        } else if line.starts_with("--- SKIP:") {
            skipped += 1;
            found = true;
        } else if line.starts_with("ok ") || line.starts_with("ok\t") {
            if !found {
                passed += 1;
            }
            found = true;
        } else if (line.starts_with("FAIL\t") || line.starts_with("FAIL "))
            && !line.contains("--- FAIL")
            && line != "FAIL"
        {
            // Package-level failure line; count only if no per-test line.
            if !text.contains("--- FAIL:") {
                failed += 1;
            }
            found = true;
        }
    }
    if !found {
        return None;
    }
    // Package-level "ok" lines alongside verbose per-test lines would double
    // count; the verbose lines already carry exact counts.
    if text.contains("--- PASS:") || text.contains("--- FAIL:") {
        let verbose_passed = text
            .lines()
            .filter(|l| l.trim().starts_with("--- PASS:"))
            .count() as u64;
        let verbose_failed = text
            .lines()
            .filter(|l| l.trim().starts_with("--- FAIL:"))
            .count() as u64;
        let verbose_skip = text
            .lines()
            .filter(|l| l.trim().starts_with("--- SKIP:"))
            .count() as u64;
        return Some(TestSummary {
            passed: verbose_passed,
            failed: verbose_failed,
            skipped: verbose_skip,
        });
    }
    Some(TestSummary {
        passed,
        failed,
        skipped,
    })
}

fn parse_phpunit(text: &str) -> Option<TestSummary> {
    static OK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"OK \((\d+) tests?").expect("phpunit ok regex"));
    for line in text.lines() {
        let line = line.trim();
        if let Some(captures) = OK.captures(line) {
            let total: u64 = captures[1].parse().unwrap_or(0);
            return Some(TestSummary {
                passed: total,
                failed: 0,
                skipped: 0,
            });
        }
        if line.starts_with("Tests:") || line.contains("Tests: ") {
            let total = number_after_label(line, "Tests:");
            if total > 0 {
                let failures = number_after_label(line, "Failures:");
                let errors = number_after_label(line, "Errors:");
                let skipped = number_after_label(line, "Skipped:");
                let failed = failures + errors;
                let passed = total.saturating_sub(failed + skipped);
                return Some(TestSummary {
                    passed,
                    failed,
                    skipped,
                });
            }
        }
    }
    None
}

fn number_after_label(line: &str, label: &str) -> u64 {
    let Some(idx) = line.find(label) else {
        return 0;
    };
    let rest = line[idx + label.len()..].trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().unwrap_or(0)
}

/// Parse a runner summary from raw captured output.
pub fn parse_test_output(raw: &str) -> Option<TestSummary> {
    let text = strip_ansi(raw);
    // Runner-specific parsers in order; a summary line is unambiguous.
    if let Some(summary) = parse_cargo(&text) {
        return Some(summary);
    }
    if let Some(summary) = parse_jest_vitest(&text) {
        return Some(summary);
    }
    if let Some(summary) = parse_bun(&text) {
        return Some(summary);
    }
    if let Some(summary) = parse_pytest(&text) {
        return Some(summary);
    }
    if let Some(summary) = parse_go(&text) {
        return Some(summary);
    }
    if let Some(summary) = parse_phpunit(&text) {
        return Some(summary);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_supported_runner() {
        let cases: &[(&str, &str, TestSummary)] = &[
            (
                "cargo",
                "running 2 tests\ntest a ... ok\ntest b ... ok\n\ntest result: ok. 2 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.01s\n",
                TestSummary {
                    passed: 2,
                    failed: 0,
                    skipped: 1,
                },
            ),
            (
                "vitest",
                " Test Files  1 passed (1)\n      Tests  3 passed | 1 skipped (4)\n",
                TestSummary {
                    passed: 3,
                    failed: 0,
                    skipped: 1,
                },
            ),
            (
                "vitest-failed",
                "Tests  2 failed | 4 passed (6)\n",
                TestSummary {
                    passed: 4,
                    failed: 2,
                    skipped: 0,
                },
            ),
            (
                "jest",
                "Tests:       1 failed, 2 passed, 3 total\n",
                TestSummary {
                    passed: 2,
                    failed: 1,
                    skipped: 0,
                },
            ),
            (
                "bun",
                " 3 pass\n 1 fail\n 0 skip\nRan 4 tests across 1 file.\n",
                TestSummary {
                    passed: 3,
                    failed: 1,
                    skipped: 0,
                },
            ),
            (
                "pytest",
                "===== 2 passed, 1 failed, 1 skipped in 0.12s =====\n",
                TestSummary {
                    passed: 2,
                    failed: 1,
                    skipped: 1,
                },
            ),
            (
                "go",
                "--- PASS: TestA (0.00s)\n--- PASS: TestB (0.00s)\n--- FAIL: TestC (0.00s)\nFAIL\n",
                TestSummary {
                    passed: 2,
                    failed: 1,
                    skipped: 0,
                },
            ),
            (
                "phpunit",
                "OK (12 tests, 30 assertions)\n",
                TestSummary {
                    passed: 12,
                    failed: 0,
                    skipped: 0,
                },
            ),
            (
                "phpunit-fail",
                "FAILURES!\nTests: 5, Assertions: 7, Failures: 1, Errors: 1, Skipped: 1.\n",
                TestSummary {
                    passed: 2,
                    failed: 2,
                    skipped: 1,
                },
            ),
        ];
        for (name, raw, expected) in cases {
            let got = parse_test_output(raw).unwrap_or_else(|| panic!("{name}: no summary parsed"));
            assert_eq!(&got, expected, "{name}");
        }
        assert!(parse_test_output("everything looks great").is_none());
        assert_eq!(
            parse_test_output("no tests ran in 0.01s"),
            Some(TestSummary {
                passed: 0,
                failed: 0,
                skipped: 0
            })
        );
    }

    #[test]
    fn parses_vitest_count_pairs() {
        // vitest uses "3 passed | 1 skipped (4)" too; accept the "passed"
        // variant rather than only comma lists.
        let raw = "Tests  3 passed (3)\n";
        let got = parse_test_output(raw);
        assert_eq!(
            got,
            Some(TestSummary {
                passed: 3,
                failed: 0,
                skipped: 0
            })
        );
    }
}
