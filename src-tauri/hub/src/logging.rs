//! Tracing setup: a rolling log file under `<app_data_dir>/logs/` plus a
//! console layer in debug builds.
//!
//! Never log secrets: hold sensitive values in [`crate::security::Secret`],
//! which always formats as `***`.

use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::error::HubError;

/// Keeps the non-blocking file writer alive; dropping it flushes pending lines.
#[derive(Debug)]
pub struct LogGuard {
    _file_guard: WorkerGuard,
}

/// Install the global tracing subscriber.
///
/// `console` should be true in debug builds. Returns an error if a global
/// subscriber is already installed or the log directory cannot be created.
pub fn init(log_dir: &Path, console: bool) -> Result<LogGuard, HubError> {
    std::fs::create_dir_all(log_dir).map_err(|err| HubError::Internal {
        message: format!("cannot create log directory {}: {err}", log_dir.display()),
    })?;

    let file_appender = tracing_appender::rolling::daily(log_dir, "hierarchy.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let file_layer = fmt::layer().with_writer(non_blocking).with_ansi(false);

    let registry = tracing_subscriber::registry().with(filter).with(file_layer);
    let result = if console {
        registry
            .with(fmt::layer().with_writer(std::io::stdout))
            .try_init()
    } else {
        registry.try_init()
    };

    result.map_err(|err| HubError::Internal {
        message: format!("cannot install tracing subscriber: {err}"),
    })?;

    Ok(LogGuard { _file_guard: guard })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_events_to_the_rolling_file() {
        let dir = tempfile::tempdir().unwrap();
        let log_dir = dir.path().join("logs");
        let guard = init(&log_dir, false).unwrap();

        tracing::info!(target: "hub_test", "logging smoke test");
        drop(guard); // flush the non-blocking writer

        let mut contents = String::new();
        for entry in std::fs::read_dir(&log_dir).unwrap() {
            let entry = entry.unwrap();
            contents.push_str(&std::fs::read_to_string(entry.path()).unwrap());
        }
        assert!(contents.contains("logging smoke test"), "log: {contents}");
    }
}
