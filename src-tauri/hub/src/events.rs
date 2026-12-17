//! Event bus: best-effort notifications published after a transaction commits.
//!
//! The database is authoritative. Consumers (the Tauri shell, agents) treat
//! events as hints and can resync by sequence number.

use std::sync::atomic::{AtomicI64, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::broadcast;

/// The single Tauri channel events are forwarded on.
pub const EVENT_CHANNEL: &str = "hub://event";

/// What an event is about.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EntityRef {
    pub r#type: String,
    pub id: String,
}

impl EntityRef {
    pub fn new(entity_type: impl Into<String>, id: impl Into<String>) -> Self {
        Self {
            r#type: entity_type.into(),
            id: id.into(),
        }
    }
}

/// Event envelope from the build spec (§8).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HubEvent {
    /// Monotonic per-process sequence; a gap means the consumer fell behind.
    pub seq: i64,
    pub ts: i64,
    pub kind: String,
    pub workspace_id: Option<String>,
    pub project_id: Option<String>,
    pub entity: EntityRef,
    pub data: Value,
}

impl HubEvent {
    /// Build an event with `seq` unset; [`EventBus::publish`] assigns it.
    pub fn new(ts: i64, kind: impl Into<String>, entity: EntityRef, data: Value) -> Self {
        Self {
            seq: 0,
            ts,
            kind: kind.into(),
            workspace_id: None,
            project_id: None,
            entity,
            data,
        }
    }

    pub fn workspace(mut self, id: impl Into<String>) -> Self {
        self.workspace_id = Some(id.into());
        self
    }

    pub fn project(mut self, id: impl Into<String>) -> Self {
        self.project_id = Some(id.into());
        self
    }
}

/// Fan-out for [`HubEvent`]s. Publishing with no subscribers is a no-op.
pub struct EventBus {
    sender: broadcast::Sender<HubEvent>,
    seq: AtomicI64,
}

impl EventBus {
    pub fn new(capacity: usize) -> Self {
        let (sender, _receiver) = broadcast::channel(capacity.max(16));
        Self {
            sender,
            seq: AtomicI64::new(0),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<HubEvent> {
        self.sender.subscribe()
    }

    /// Assign the next sequence number and broadcast. Returns the event as
    /// sent (with `seq` filled in).
    pub fn publish(&self, mut event: HubEvent) -> HubEvent {
        event.seq = self.seq.fetch_add(1, Ordering::SeqCst) + 1;
        // Ignore send errors: no subscribers simply means nobody is listening.
        let _ = self.sender.send(event.clone());
        event
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new(256)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn publishes_monotonic_sequence_numbers() {
        let bus = EventBus::new(16);
        let mut rx = bus.subscribe();

        let first = bus.publish(HubEvent::new(
            10,
            "workspace.created",
            EntityRef::new("workspace", "w1"),
            json!({"name": "a"}),
        ));
        let second = bus.publish(HubEvent::new(
            11,
            "workspace.renamed",
            EntityRef::new("workspace", "w1"),
            json!({}),
        ));

        assert_eq!(first.seq, 1);
        assert_eq!(second.seq, 2);
        assert_eq!(rx.try_recv().unwrap(), first);
        assert_eq!(rx.try_recv().unwrap(), second);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn publish_without_subscribers_does_not_fail() {
        let bus = EventBus::new(16);
        let event = bus.publish(HubEvent::new(
            0,
            "app.first_run",
            EntityRef::new("app", "local"),
            json!({}),
        ));
        assert_eq!(event.seq, 1);
    }
}
