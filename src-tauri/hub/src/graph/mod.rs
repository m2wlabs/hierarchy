//! System graph: WebGL2 System Canvas backend, live codebase map, drift gate,
//! path tracer and hybrid architecture icon library.

pub mod analyze;
pub mod drift;
pub mod icons;
pub mod repo;
pub mod service;
pub mod sync;

pub use repo::{
    GraphEdge, GraphKind, GraphNode, Layout, NewGraphEdge, NewGraphNode, delete_edge, delete_node,
    get_node, insert_edge, insert_node, list_edges, list_nodes, update_node_layout,
};

use crate::error::{HubError, HubResult};

/// Semantic zoom level: Z0 systems, Z1 modules, Z2 files, Z3 contracts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoomLevel {
    Z0,
    Z1,
    Z2,
    Z3,
}

impl ZoomLevel {
    pub fn from_i64(value: i64) -> HubResult<Self> {
        match value {
            0 => Ok(Self::Z0),
            1 => Ok(Self::Z1),
            2 => Ok(Self::Z2),
            3 => Ok(Self::Z3),
            other => Err(HubError::invalid_input(format!(
                "zoom_level must be between 0 and 3 (got {other})"
            ))),
        }
    }

    pub fn as_i64(self) -> i64 {
        match self {
            Self::Z0 => 0,
            Self::Z1 => 1,
            Self::Z2 => 2,
            Self::Z3 => 3,
        }
    }
}

#[cfg(test)]
mod tests;
