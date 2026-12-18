import { describe, expect, it } from "vitest";
import { autoLayout } from "./laneLayout";
import { buildWireGeometry } from "./orthogonalRouter";
import { SpatialIndex } from "./spatial";
import { nodeRect, type CanvasNode, type CanvasEdge } from "./types";

/**
 * Headless CPU benchmark for a dense scene: layout, spatial index build and
 * wire geometry packing into the same 17-float instance layout the WebGL2
 * wire program consumes. JavaScript cannot read a real GPU frame in Node, so
 * this measures the CPU part of a frame only.
 */
describe("dense canvas benchmark", () => {
  it("packs 5,000 nodes and 8,000 edges into one frame budget", () => {
    const nodes: CanvasNode[] = [];
    for (let i = 0; i < 5000; i += 1) {
      nodes.push({
        id: `n${i}`,
        graph_kind: "live",
        node_type: i % 40 === 0 ? "system" : i % 8 === 0 ? "module" : "file",
        label: `Node ${i}`,
        parent_id: null,
        path: i % 8 === 0 ? null : `src/feature-${i % 120}/file-${i}.ts`,
        plan_task_id: null,
        x: null,
        y: null,
        w: 260,
        h: 116,
        status: null,
        zoom_level: i % 8 === 0 ? 0 : 2,
        lane: ["client", "edge", "api", "service", "worker", "data", "external"][i % 7],
        icon_library: null,
        icon_name: null,
        icon_palette: false,
        pinned: false,
        mapped_state: "mapped",
        blueprint_node_id: null,
        path_globs_json: "[]",
        contract_kind: null,
        agent_id: null,
        phase_id: null,
      });
    }
    const edges: CanvasEdge[] = [];
    for (let i = 0; i < 8000; i += 1) {
      edges.push({
        id: `e${i}`,
        graph_kind: "live",
        source_id: `n${(i * 7) % 5000}`,
        target_id: `n${(i * 13 + 17) % 5000}`,
        edge_type: "depends_on",
        label: null,
        direction: "forward",
        source_port: "E",
        target_port: "W",
        waypoints_json: null,
        drift_status: "ok",
        evidence_paths_json: "[]",
      });
    }

    const started = performance.now();
    const laidOut = autoLayout(nodes, false);
    const byId = new Map(laidOut.map((node) => [node.id, node]));
    const index = new SpatialIndex(320);
    index.rebuild(laidOut.map((node) => ({ id: node.id, rect: nodeRect(node) })));

    const boxInstances = new Float32Array(laidOut.length * 16);
    for (let i = 0; i < laidOut.length; i += 1) {
      const rect = nodeRect(laidOut[i]);
      const offset = i * 16;
      boxInstances[offset] = rect.x;
      boxInstances[offset + 1] = rect.y;
      boxInstances[offset + 2] = rect.w;
      boxInstances[offset + 3] = rect.h;
      boxInstances[offset + 4] = 1;
      boxInstances[offset + 5] = 1;
      boxInstances[offset + 6] = 1;
      boxInstances[offset + 7] = 1;
    }

    const wireChunks: number[] = [];
    for (const edge of edges) {
      const source = byId.get(edge.source_id);
      const target = byId.get(edge.target_id);
      if (!source || !target) continue;
      const s = nodeRect(source);
      const t = nodeRect(target);
      const sx = s.x + s.w;
      const sy = s.y + s.h / 2;
      const tx = t.x;
      const ty = t.y + t.h / 2;
      const midX = (sx + tx) / 2;
      const primitives = buildWireGeometry(
        [
          { x: sx, y: sy },
          { x: midX, y: sy },
          { x: midX, y: ty },
          { x: tx, y: ty },
        ],
        { radius: 10 },
      );
      for (const primitive of primitives) {
        if (primitive.kind === 0) {
          const minX = Math.min(primitive.x1, primitive.x2) - 2;
          const minY = Math.min(primitive.y1, primitive.y2) - 2;
          const width = Math.max(1e-4, Math.abs(primitive.x2 - primitive.x1) + 4);
          const height = Math.max(1e-4, Math.abs(primitive.y2 - primitive.y1) + 4);
          wireChunks.push(
            minX, minY, width, height, 0,
            primitive.x1, primitive.y1, primitive.x2, primitive.y2,
            0, 0, 0, 1, 1.2, 0, 0, 0,
          );
        } else if (primitive.kind === 1) {
          wireChunks.push(
            primitive.cx - primitive.r - 2, primitive.cy - primitive.r - 2,
            (primitive.r + 2) * 2, (primitive.r + 2) * 2, 1,
            primitive.cx, primitive.cy, primitive.r, primitive.quadrant,
            0, 0, 0, 1, 1.2, 0, 0, 0,
          );
        } else {
          wireChunks.push(
            primitive.x - 14, primitive.y - 14, 28, 28, 2,
            primitive.x, primitive.y, 0, 10,
            0, 0, 0, 1, 1.2, 0, 0, 0,
          );
        }
      }
    }
    const wireInstances = new Float32Array(wireChunks);
    index.hitTest({ x: 100, y: 100 });
    const elapsed = performance.now() - started;

    expect(boxInstances.length).toBe(5000 * 16);
    expect(wireInstances.length % 17).toBe(0);
    expect(wireInstances.length / 17).toBeGreaterThan(8000 * 2);
    // Generous bound: records the realistic value in logs while catching O(n^2) regressions.
    console.info(`[canvas benchmark] 5000 nodes + 8000 edges packed in ${elapsed.toFixed(1)} ms`);
    expect(elapsed).toBeLessThan(5000);
  });
});
