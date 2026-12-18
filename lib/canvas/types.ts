export type GraphKind = "blueprint" | "live";
export type CanvasMode = "blueprint" | "live" | "overlay";
export type ZoomLevel = 0 | 1 | 2 | 3;
export type PortSide = "N" | "S" | "E" | "W";

export type Rect = { x: number; y: number; w: number; h: number };
export type Point = { x: number; y: number };

export type Camera = {
  x: number;
  y: number;
  zoom: number;
  viewportWidth: number;
  viewportHeight: number;
};

export type CanvasNode = {
  id: string;
  graph_kind: GraphKind;
  node_type: string;
  label: string;
  parent_id: string | null;
  path: string | null;
  plan_task_id: string | null;
  x: number | null;
  y: number | null;
  w: number | null;
  h: number | null;
  status: string | null;
  zoom_level: ZoomLevel;
  lane: string | null;
  icon_library: string | null;
  icon_name: string | null;
  icon_palette: boolean;
  pinned: boolean;
  mapped_state: string;
  blueprint_node_id: string | null;
  path_globs_json: string;
  contract_kind: string | null;
  agent_id: string | null;
  phase_id: string | null;
};

export type CanvasEdge = {
  id: string;
  graph_kind: GraphKind;
  source_id: string;
  target_id: string;
  edge_type: string;
  label: string | null;
  direction: string;
  source_port: PortSide;
  target_port: PortSide;
  waypoints_json: string | null;
  drift_status: string;
  evidence_paths_json: string;
};

export type CanvasViolation = {
  id: string;
  task_id: string | null;
  kind: string;
  source_node_id: string | null;
  target_node_id: string | null;
  live_edge_id: string | null;
  message: string;
  status: string;
  created_at: number;
};

export type ThemeTokens = {
  name: "light" | "dark";
  background: [number, number, number, number];
  grid: [number, number, number, number];
  gridMajor: [number, number, number, number];
  ink: [number, number, number, number];
  boxFill: [number, number, number, number];
  boxStroke: [number, number, number, number];
  selection: [number, number, number, number];
  highlight: [number, number, number, number];
  claimed: [number, number, number, number];
  inReview: [number, number, number, number];
  approved: [number, number, number, number];
  danger: [number, number, number, number];
  text: [number, number, number, number];
  textMuted: [number, number, number, number];
};

function hex(value: string, alpha = 1): [number, number, number, number] {
  const clean = value.replace("#", "");
  const r = parseInt(clean.slice(0, 2), 16) / 255;
  const g = parseInt(clean.slice(2, 4), 16) / 255;
  const b = parseInt(clean.slice(4, 6), 16) / 255;
  return [r, g, b, alpha];
}

export const LIGHT_THEME: ThemeTokens = {
  name: "light",
  background: hex("#F8F9F5"),
  grid: hex("#CBD0C1"),
  gridMajor: hex("#D8DDD0"),
  ink: hex("#001010"),
  boxFill: hex("#FFFFFF"),
  boxStroke: hex("#B5BAA7"),
  selection: hex("#001010"),
  highlight: hex("#FDFFA1"),
  claimed: hex("#2C6C8A"),
  inReview: hex("#D58810"),
  approved: hex("#46B872"),
  danger: hex("#DD300F"),
  text: hex("#001010"),
  textMuted: hex("#58645F"),
};

export const DARK_BLUEPRINT_THEME: ThemeTokens = {
  name: "dark",
  background: hex("#0B1212"),
  grid: hex("#1E2C2A"),
  gridMajor: hex("#263431"),
  ink: hex("#F0F4ED"),
  boxFill: hex("#121C1C"),
  boxStroke: hex("#485650"),
  selection: hex("#FDFFA1"),
  highlight: hex("#FDFFA1"),
  claimed: hex("#88CBE6"),
  inReview: hex("#F5BD64"),
  approved: hex("#79D8A2"),
  danger: hex("#FF806A"),
  text: hex("#F0F4ED"),
  textMuted: hex("#9AA8A2"),
};

export const LANE_ORDER = ["client", "edge", "api", "service", "worker", "data", "external"] as const;
export type Lane = (typeof LANE_ORDER)[number];

export const LANE_LABELS: Record<Lane, string> = {
  client: "Client",
  edge: "Edge",
  api: "API",
  service: "Service",
  worker: "Worker",
  data: "Data",
  external: "External",
};

export function isLane(value: string | null | undefined): value is Lane {
  return Boolean(value && (LANE_ORDER as readonly string[]).includes(value));
}

export function statusColor(status: string | null | undefined, theme: ThemeTokens): [number, number, number, number] {
  switch (status) {
    case "claimed":
    case "in_progress":
      return theme.claimed;
    case "in_review":
    case "evidence_posted":
      return theme.inReview;
    case "approved":
    case "merged":
      return theme.approved;
    case "blocked":
    case "drift":
      return theme.danger;
    default:
      return theme.boxStroke;
  }
}

export function nodeRect(node: CanvasNode): Rect {
  const zoom = node.zoom_level ?? 0;
  return {
    x: node.x ?? 0,
    y: node.y ?? 0,
    w: node.w ?? (260 + zoom * 48),
    h: node.h ?? (116 + zoom * 28),
  };
}
