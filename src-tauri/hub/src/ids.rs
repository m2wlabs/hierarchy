//! Typed identifiers. All are UUIDv7 (time-sortable) wrapped in a newtype so a
//! task id can never be passed where a project id is expected.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

macro_rules! id_newtype {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(Uuid);

        impl $name {
            /// Generate a new time-sortable UUIDv7 id.
            pub fn new() -> Self {
                Self(Uuid::now_v7())
            }

            pub fn from_uuid(uuid: Uuid) -> Self {
                Self(uuid)
            }

            pub fn as_uuid(&self) -> &Uuid {
                &self.0
            }

            pub fn into_uuid(self) -> Uuid {
                self.0
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }

        impl FromStr for $name {
            type Err = uuid::Error;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Ok(Self(Uuid::from_str(s)?))
            }
        }

        impl From<Uuid> for $name {
            fn from(value: Uuid) -> Self {
                Self(value)
            }
        }

        impl From<$name> for Uuid {
            fn from(value: $name) -> Self {
                value.0
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(&self.0.to_string())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let uuid = Uuid::deserialize(deserializer)?;
                Ok(Self(uuid))
            }
        }
    };
}

id_newtype!(
    /// A workspace row.
    WorkspaceId
);
id_newtype!(
    /// A project row.
    ProjectId
);
id_newtype!(
    /// A plan version row.
    PlanVersionId
);
id_newtype!(
    /// A stage row.
    StageId
);
id_newtype!(
    /// A phase row.
    PhaseId
);
id_newtype!(
    /// A task row.
    TaskId
);
id_newtype!(
    /// A registered agent.
    AgentId
);
id_newtype!(
    /// A lease row.
    LeaseId
);
id_newtype!(
    /// A task attempt (one agent's run at a task).
    AttemptId
);
id_newtype!(
    /// A usage accounting event.
    UsageEventId
);
id_newtype!(
    /// A budget row.
    BudgetId
);
id_newtype!(
    /// An evidence record.
    EvidenceId
);
id_newtype!(
    /// A review record.
    ReviewId
);
id_newtype!(
    /// An escalation row.
    EscalationId
);
id_newtype!(
    /// A graph node (blueprint or live codebase map).
    GraphNodeId
);
id_newtype!(
    /// An audit log record.
    AuditId
);
id_newtype!(
    /// A graph edge.
    GraphEdgeId
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_string_and_json() {
        let id = TaskId::new();
        let text = id.to_string();
        assert_eq!(TaskId::from_str(&text).unwrap(), id);

        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, format!("\"{text}\""));
        let back: TaskId = serde_json::from_str(&json).unwrap();
        assert_eq!(back, id);
    }

    #[test]
    fn ids_are_uuid_v7_and_time_sortable() {
        use std::thread::sleep;
        use std::time::Duration;

        let first = WorkspaceId::new();
        // UUIDv7 ids sort by creation time; a later id must compare greater.
        sleep(Duration::from_millis(2));
        let second = WorkspaceId::new();
        assert!(first < second);
        assert_eq!(first.as_uuid().get_version_num(), 7);
    }

    #[test]
    fn distinct_types_are_not_interchangeable() {
        // Compile-time property: the following would not compile if uncommented.
        // let _: TaskId = ProjectId::new();
        let id = ProjectId::new();
        assert_eq!(ProjectId::from_uuid(id.into_uuid()), id);
    }
}
