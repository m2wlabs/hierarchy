import type { CanvasEdge, CanvasNode, CanvasViolation } from "./types";

export type TraceDirection = "downstream" | "upstream" | "both";

export type LocalTrace = {
  visited: Set<string>;
  edges: Set<string>;
  hop: Map<string, number>;
  upstream: Set<string>;
  downstream: Set<string>;
};

/** Client-side mirror of the Hub path tracer for instant hover/trace overlay. */
export function traceScene(
  nodes: CanvasNode[],
  edges: CanvasEdge[],
  startId: string,
  direction: TraceDirection,
): LocalTrace {
  const ids = new Set(nodes.map((node) => node.id));
  const hop = new Map<string, number>([[startId, 0]]);
  const visited = new Set<string>([startId]);
  const traversed = new Set<string>();
  const upstream = new Set<string>();
  const downstream = new Set<string>();
  const queue: Array<[string, number]> = [[startId, 0]];
  while (queue.length > 0) {
    const [current, depth] = queue.shift()!;
    if (depth >= 128) continue;
    for (const edge of edges) {
      let next: string | null = null;
      let side: "down" | "up" | null = null;
      if ((direction === "downstream" || direction === "both") && edge.source_id === current) {
        next = edge.target_id;
        side = "down";
      } else if ((direction === "upstream" || direction === "both") && edge.target_id === current) {
        next = edge.source_id;
        side = "up";
      }
      if (!next || !ids.has(next)) continue;
      traversed.add(edge.id);
      if (side === "down") downstream.add(next);
      if (side === "up") upstream.add(next);
      if (!hop.has(next)) {
        hop.set(next, depth + 1);
        visited.add(next);
        queue.push([next, depth + 1]);
      }
    }
  }
  return { visited, edges: traversed, hop, upstream, downstream };
}

/** Highlight downstream hops (default) or upstream callers for a node. */
export function traceHighlights(options: {
  nodes: CanvasNode[];
  edges: CanvasEdge[];
  startId: string | null;
  direction: TraceDirection;
  hoverId?: string | null;
  violations?: CanvasViolation[];
}): LocalTrace {
  const startId = options.startId ?? options.hoverId ?? null;
  if (!startId) {
    return {
      visited: new Set(),
      edges: new Set(),
      hop: new Map(),
      upstream: new Set(),
      downstream: new Set(),
    };
  }
  return traceScene(options.nodes, options.edges, startId, options.direction);
}

/** Nodes flagged by backend diagnostics or local drift violations. */
export function nodesWithDrift(violations: CanvasViolation[]): Set<string> {
  const out = new Set<string>();
  for (const violation of violations) {
    if (violation.status !== "open") continue;
    if (violation.source_node_id) out.add(violation.source_node_id);
    if (violation.target_node_id) out.add(violation.target_node_id);
  }
  return out;
}

export function edgeIdsWithDrift(violations: CanvasViolation[]): Set<string> {
  const out = new Set<string>();
  for (const violation of violations) {
    if (violation.status === "open" && violation.live_edge_id) out.add(violation.live_edge_id);
  }
  return out;
}
