//! System graph repository: persisted nodes and edges for the Blueprint and
//! Live Codebase Map.
//!
//! Phase 1 ships schema + repository only. The renderer and the codebase
//! indexer that populate this graph are Phases 5-6.

pub mod repo;

pub use repo::{
    GraphEdge, GraphKind, GraphNode, Layout, NewGraphEdge, NewGraphNode, delete_edge, delete_node,
    get_node, insert_edge, insert_node, list_edges, list_nodes, update_node_layout,
};
