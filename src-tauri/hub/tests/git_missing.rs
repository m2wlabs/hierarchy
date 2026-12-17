//! Failure injection: `git` is not on PATH.
//!
//! This test lives in its own integration-test binary because it replaces the
//! process-wide PATH, and it is the only test in that process.

#[test]
fn missing_git_returns_git_unavailable() {
    let empty = tempfile::tempdir().unwrap();
    let old_path = std::env::var_os("PATH");
    // SAFETY: this binary contains exactly one test, so no other thread reads
    // or writes the process environment concurrently.
    unsafe {
        std::env::set_var("PATH", empty.path());
    }
    let result = hierarchy_hub::git::ensure_supported_version();
    if let Some(old_path) = old_path {
        // SAFETY: as above; restore before panicking on assertion.
        unsafe {
            std::env::set_var("PATH", old_path);
        }
    }

    let err = result.expect_err("git must be unavailable with an empty PATH");
    assert_eq!(err.code(), "git.unavailable");
    assert!(
        err.to_string().contains("git"),
        "message should mention git: {err}"
    );
}
