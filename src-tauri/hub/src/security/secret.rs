//! A value that must never be printed or serialized in clear text.

use std::fmt;

use serde::Serialize;

/// Wraps sensitive material (keys, tokens, passwords).
///
/// The inner value is only reachable through [`Secret::expose_secret`], which
/// call sites use deliberately and locally. Formatting and serialization are
/// always redacted.
#[derive(Clone)]
pub struct Secret<T>(T);

impl<T> Secret<T> {
    pub fn new(value: T) -> Self {
        Self(value)
    }

    /// Deliberately reveal the inner value. Use only where the clear value is
    /// actually required (e.g. opening the database), never for logging.
    pub fn expose_secret(&self) -> &T {
        &self.0
    }

    pub fn into_inner(self) -> T {
        self.0
    }
}

const REDACTED: &str = "***";

impl<T> fmt::Display for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

impl<T> fmt::Debug for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

impl<T> Serialize for Secret<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(REDACTED)
    }
}

impl<T: PartialEq> PartialEq for Secret<T> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<T: Eq> Eq for Secret<T> {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_prints_or_serializes_the_value() {
        let secret = Secret::new("sk-super-secret-key".to_string());

        assert_eq!(format!("{secret}"), "***");
        assert_eq!(format!("{secret:?}"), "***");
        assert_eq!(serde_json::to_string(&secret).unwrap(), "\"***\"");
        assert!(!format!("{secret:?}").contains("sk-"));
    }

    #[test]
    fn exposes_only_on_request() {
        let secret = Secret::new(vec![1u8, 2, 3]);
        assert_eq!(secret.expose_secret(), &vec![1, 2, 3]);
        assert_eq!(secret.into_inner(), vec![1, 2, 3]);
    }

    #[test]
    fn equality_compares_inner_values() {
        assert_eq!(Secret::new(1u8), Secret::new(1u8));
        assert_ne!(Secret::new(1u8), Secret::new(2u8));
    }
}
