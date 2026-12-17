//! Security primitives: secret values, the secret store and crypto helpers.
//!
//! [`Secret`] is the only way sensitive material moves through the Hub. It
//! formats as `***` for `Display`/`Debug`/`Serialize` so it can never leak into
//! logs, audit payloads or error messages by accident.

pub mod secret;

pub use secret::Secret;
