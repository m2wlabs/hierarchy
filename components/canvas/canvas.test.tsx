import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();
const listenMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: (...args: unknown[]) => listenMock(...args),
}));

vi.mock("@/components/shell/AppShell", () => ({
  useAppShell: () => ({ openSettings: vi.fn(), closeSettings: vi.fn() }),
}));

import CanvasPage from "@/components/canvas/CanvasPage";
import type { GraphEdgeDto } from "@/lib/hub/bindings/GraphEdgeDto";
import type { GraphNodeDto } from "@/lib/hub/bindings/GraphNodeDto";
import type { GraphSceneDto } from "@/lib/hub/bindings/GraphSceneDto";
import type { GraphViolationDto } from "@/lib/hub/bindings/GraphViolationDto";
import type { PathTraceDto } from "@/lib/hub/bindings/PathTraceDto";
import { HubProvider } from "@/lib/hub/react";

class ResizeObserverMock {
  observe() {}
  unobserve() {}
  disconnect() {}
}

globalThis.ResizeObserver = ResizeObserverMock as unknown as typeof ResizeObserver;

function nodeDto(id: string, overrides: Partial<GraphNodeDto> = {}): GraphNodeDto {
  return {
    id,
    project_id: "p1",
    graph_kind: "blueprint",
    node_type: "system",
    label: `Node ${id}`,
    parent_id: null,
    path: null,
    plan_task_id: null,
    x: 0,
    y: 140,
    w: 260,
    h: 116,
    status: null,
    metadata_json: "{}",
    created_at: 1,
    updated_at: 1,
    zoom_level: 0,
    lane: "api",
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
    updated_by: "human",
    ...overrides,
  };
}

function edgeDto(id: string, source: string, target: string): GraphEdgeDto {
  return {
    id,
    project_id: "p1",
    graph_kind: "blueprint",
    source_id: source,
    target_id: target,
    edge_type: "depends_on",
    metadata_json: "{}",
    created_at: 1,
    label: "depends on",
    direction: "forward",
    source_port: "E",
    target_port: "W",
    waypoints_json: null,
    drift_status: "ok",
    blueprint_edge_id: null,
    evidence_paths_json: "[]",
    updated_by: "human",
  };
}

function violationDto(overrides: Partial<GraphViolationDto> = {}): GraphViolationDto {
  return {
    id: "v1",
    project_id: "p1",
    task_id: null,
    kind: "forbidden_edge",
    source_node_id: "n1",
    target_node_id: "n2",
    live_edge_id: "le1",
    message: "Forbidden edge: API must not call the database directly.",
    status: "open",
    resolved_by: null,
    resolved_at: null,
    created_at: 1,
    ...overrides,
  };
}

function scene(
  kind: "blueprint" | "live",
  nodes: GraphNodeDto[],
  edges: GraphEdgeDto[] = [],
  overrides: Partial<GraphSceneDto> = {},
): GraphSceneDto {
  return {
    project_id: "p1",
    graph_kind: kind,
    nodes,
    edges,
    violations: [],
    unmapped_count: 0,
    plan_locked: false,
    plan_version_id: null,
    ...overrides,
  };
}

let handlers: Record<string, (args: Record<string, unknown>) => unknown> = {};
let eventListeners: Array<(event: { payload: unknown }) => void> = [];

function emitHubEvent(event: Record<string, unknown>) {
  for (const listener of eventListeners) listener({ payload: event });
}

function renderCanvas(node: ReactNode) {
  return render(<HubProvider available>{node}</HubProvider>);
}

function statValue(label: string): string {
  const inspector = screen.getByLabelText("Canvas inspector");
  const term = within(inspector).getByText(label);
  return term.parentElement?.textContent ?? "";
}

beforeEach(() => {
  handlers = {};
  eventListeners = [];
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args: Record<string, unknown> = {}) => {
    if (handlers[command]) return handlers[command](args);
    switch (command) {
      case "settings_get":
        return null;
      case "canvas_graph_load": {
        const kind = String(args.graphKind);
        return scene(kind as "blueprint" | "live", [
          nodeDto("n1", { graph_kind: kind, x: 0, label: "Gateway" }),
          nodeDto("n2", { graph_kind: kind, x: 600, label: "Orders" }),
        ], [edgeDto("e1", "n1", "n2")]);
      }
      case "provider_list":
      case "canvas_icon_search":
        return [];
      default:
        return null;
    }
  });
  listenMock.mockReset();
  listenMock.mockImplementation(
    async (channel: string, callback: (event: { payload: unknown }) => void) => {
      if (channel === "hub://event") eventListeners.push(callback);
      return () => {};
    },
  );
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null as never);
});

describe("System Canvas page", () => {
  it("loads the blueprint scene, shows the WebGL2 fallback when no context exists, and switches modes", async () => {
    renderCanvas(<CanvasPage workspaceId="ws-1" projectId="p1" />);

    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("canvas_graph_load", { projectId: "p1", graphKind: "blueprint" }));
    await waitFor(() => expect(statValue("Nodes")).toContain("2"));
    expect(statValue("Edges")).toContain("1");
    expect(screen.getByText("WebGL2 is required")).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Plan" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("button", { name: "Fit" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "AI Co-Design" })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("tab", { name: "Live Map" }));
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("canvas_graph_load", { projectId: "p1", graphKind: "live" }));
    expect(screen.getByRole("tab", { name: "Live Map" })).toHaveAttribute("aria-selected", "true");

    fireEvent.click(screen.getByRole("tab", { name: "Overlay" }));
    expect(screen.getByRole("tab", { name: "Overlay" })).toHaveAttribute("aria-selected", "true");

    fireEvent.click(screen.getByRole("button", { name: "AI Co-Design" }));
    expect(screen.getByRole("complementary", { name: "AI Co-Design" })).toBeInTheDocument();
    expect(screen.queryByText("No model connected")).not.toBeInTheDocument();
  });

  it("adds a system box at the clicked world position through the Hub command", async () => {
    handlers.canvas_node_upsert = (args) => {
      const input = args.node as Record<string, unknown>;
      return nodeDto("n-new", {
        graph_kind: String(args.graphKind),
        label: String(input.label),
        x: Number(input.x),
        y: Number(input.y),
        lane: String(input.lane),
      });
    };
    renderCanvas(<CanvasPage workspaceId="ws-1" projectId="p1" />);
    await waitFor(() => expect(statValue("Nodes")).toContain("2"));

    fireEvent.click(screen.getByRole("button", { name: "Add System Box" }));
    const canvas = screen.getByLabelText("System graph WebGL2 canvas");
    fireEvent.pointerDown(canvas, { clientX: 120, clientY: 110, button: 0, pointerId: 1 });

    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith(
      "canvas_node_upsert",
      expect.objectContaining({
        projectId: "p1",
        graphKind: "blueprint",
        node: expect.objectContaining({
          node_type: "system",
          label: expect.stringMatching(/^System \d+$/),
          zoom_level: 0,
          mapped_state: "unmapped",
        }),
      }),
    ));
  });

  it("routes a path trace from a node click and lists diagnostics", async () => {
    const trace: PathTraceDto = {
      start_node_id: "n1",
      direction: "downstream",
      visited_node_ids: ["n1", "n2"],
      hop_distance: { n1: 0, n2: 1 },
      traversed_edge_ids: ["e1"],
      diagnostics: [
        {
          kind: "cycle",
          message: "Circular dependency involving Gateway and Orders.",
          node_ids: ["n1"],
          edge_ids: ["e1"],
        },
      ],
      visited_nodes: [],
    };
    handlers.canvas_path_trace = () => trace;
    renderCanvas(<CanvasPage workspaceId="ws-1" projectId="p1" />);
    await waitFor(() => expect(statValue("Nodes")).toContain("2"));

    fireEvent.click(screen.getByRole("button", { name: "Path Trace" }));
    const canvas = screen.getByLabelText("System graph WebGL2 canvas");
    fireEvent.pointerDown(canvas, { clientX: 150, clientY: 330, button: 0, pointerId: 1 });

    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("canvas_path_trace", {
      projectId: "p1",
      graphKind: "blueprint",
      startNodeId: "n1",
      direction: "downstream",
    }));
    expect(await screen.findByText("Circular dependency involving Gateway and Orders.")).toBeInTheDocument();
    expect(screen.getByText(/2 visited/)).toBeInTheDocument();
    expect(within(screen.getByRole("region", { name: "Path trace diagnostics" })).getByText("Gateway")).toBeInTheDocument();
  });

  it("proposes and approves a Change Order for a locked blueprint violation", async () => {
    handlers.canvas_graph_load = () =>
      scene(
        "blueprint",
        [nodeDto("n1"), nodeDto("n2", { x: 600 })],
        [edgeDto("e1", "n1", "n2")],
        { plan_locked: true, plan_version_id: "pv-1", violations: [violationDto()] },
      );
    handlers.canvas_change_order_propose = () => ({ id: "co-1", status: "pending" });
    handlers.canvas_change_order_apply = () => ({ id: "co-1", status: "approved" });
    renderCanvas(<CanvasPage workspaceId="ws-1" projectId="p1" />);

    const resolveButton = await screen.findByRole("button", { name: "Resolve via Change Order" });
    expect(screen.getByText(/1 open violation/)).toBeInTheDocument();
    expect(screen.getByText("Plan locked")).toBeInTheDocument();
    fireEvent.click(resolveButton);

    const dialog = screen.getByRole("dialog", { name: "Change order" });
    fireEvent.change(within(dialog).getByLabelText("Rationale"), {
      target: { value: "Allow the temporary integration edge for this stage." },
    });
    fireEvent.click(within(dialog).getByRole("button", { name: "Submit change order" }));

    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("canvas_change_order_propose", {
      projectId: "p1",
      rationale: "Allow the temporary integration edge for this stage.",
      proposal: {},
    }));
    const approve = await within(dialog).findByRole("button", { name: "Approve & apply" });
    fireEvent.click(approve);
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("canvas_change_order_apply", {
      proposalId: "co-1",
      approved: true,
      reason: "Approved in canvas",
    }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Change order" })).not.toBeInTheDocument());
  });

  it("reloads the scene when a graph.delta event arrives", async () => {
    renderCanvas(<CanvasPage workspaceId="ws-1" projectId="p1" />);
    await waitFor(() => expect(statValue("Nodes")).toContain("2"));

    handlers.canvas_graph_load = (args) =>
      scene(String(args.graphKind) as "blueprint" | "live", [
        nodeDto("n1", { graph_kind: String(args.graphKind) }),
        nodeDto("n2", { graph_kind: String(args.graphKind), x: 600 }),
        nodeDto("n3", { graph_kind: String(args.graphKind), x: 1200, label: "Billing" }),
      ]);
    emitHubEvent({
      seq: 1,
      ts: 10,
      kind: "graph.delta",
      workspace_id: "ws-1",
      project_id: "p1",
      entity: { type: "project", id: "p1" },
      data: { graph_kind: "blueprint" },
    });

    await waitFor(() => expect(statValue("Nodes")).toContain("3"));
    expect(invokeMock.mock.calls.filter(([cmd]) => cmd === "canvas_graph_load").length).toBeGreaterThanOrEqual(2);
  });

  it("pins a dragged node and renames it on double-click", async () => {
    handlers.canvas_node_move_batch = (args) =>
      (args.moves as Array<Record<string, unknown>>).map((move) =>
        nodeDto(String(move.id), { x: Number(move.x), y: Number(move.y), pinned: true }),
      );
    handlers.canvas_node_upsert = (args) => {
      const input = args.node as Record<string, unknown>;
      return nodeDto(String(input.id), { label: String(input.label) });
    };
    renderCanvas(<CanvasPage workspaceId="ws-1" projectId="p1" />);
    await waitFor(() => expect(statValue("Nodes")).toContain("2"));
    await waitFor(() => expect(screen.getByLabelText("Zoom level")).toHaveTextContent("120%"));
    const canvas = screen.getByLabelText("System graph WebGL2 canvas");

    fireEvent.pointerDown(canvas, { clientX: 150, clientY: 330, button: 0, pointerId: 1 });
    fireEvent.pointerMove(canvas, { clientX: 210, clientY: 360, button: 0, pointerId: 1 });
    fireEvent.pointerUp(canvas, { clientX: 210, clientY: 360, button: 0, pointerId: 1 });

    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith(
      "canvas_node_move_batch",
      expect.objectContaining({
        projectId: "p1",
        graphKind: "blueprint",
        pin: true,
        moves: [expect.objectContaining({ id: "n1", pinned: true })],
      }),
    ));
    expect(await screen.findByText("Gateway")).toBeInTheDocument();

    fireEvent.doubleClick(canvas, { clientX: 150, clientY: 330 });
    const renameInput = await screen.findByLabelText("Rename node");
    fireEvent.change(renameInput, { target: { value: "Gateway API" } });
    fireEvent.keyDown(renameInput, { key: "Enter" });

    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("canvas_node_upsert", {
      projectId: "p1",
      graphKind: "blueprint",
      node: { id: "n1", label: "Gateway API" },
    }));
  });
});
