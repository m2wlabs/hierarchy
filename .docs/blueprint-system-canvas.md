# Build Blueprint — Hierarchy WebGL2 System Canvas (Architecture Plan & Live Codebase Map)

> **Build-ready specification & implementation guide for Hierarchy's pure-WebGL2 System Canvas.**
> Designed to be **100% programming-language agnostic**, **100% WebGL2 rendered** (offscreen Canvas2D used strictly for text/icon texture rasterization — exact Aurer Studio boundary), with **90° curved-bend orthogonal wires**, **4 semantic zoom levels**, a **Hybrid System Architecture Icon Library**, **Interactive Path Tracing**, **Human + AI Live Co-Design**, and **Hard-Block Architectural Drift Enforcement**.

---

## 0. Role & Non-Negotiable Ground Rules for Building Agents

1. **Read before writing a single line of code:**
   - `AGENTS.md` (Next.js 16 static export rules — read `node_modules/next/dist/docs/` before frontend code).
   - `.docs/hierarchy.md` (§5, §6, §8, §10), `.docs/decisions.md`, `.docs/ui-contract.md`.
   - Existing Phase 1 graph schema & repo: `src-tauri/hub/migrations/0001_initial.sql` (`graph_nodes`, `graph_edges`) and `src-tauri/hub/src/graph/`.
   - **Reference patterns from `aurer-studio` (read for proven architecture, do NOT copy Figma/design-editor bloat):**
     - `C:\Users\tedy\Desktop\aurer-studio\aurer\lib\canvas\camera.ts`
     - `C:\Users\tedy\Desktop\aurer-studio\aurer\lib\canvas\spatial.ts`
     - `C:\Users\tedy\Desktop\aurer-studio\aurer\lib\canvas\textTexture.ts`
     - `C:\Users\tedy\Desktop\aurer-studio\aurer\lib\canvas\iconTexture.ts`
     - `C:\Users\tedy\Desktop\aurer-studio\aurer\lib\icons\{catalog,search,svg}.ts`
2. **100% Pure WebGL2 Viewport — HARD RULE:**
   - Every visual element inside the canvas viewport — dot grid, lane headers, system boxes, module frames, file cards, contract chips, status borders, agent badges, 90° curved-bend wires, arrowheads, ports, selection rings, marquee box, drift highlights, and path-trace overlays — **MUST be drawn by WebGL2 shaders**.
   - **ZERO** 2D HTML Canvas compositing layers, **ZERO** SVG edges/nodes, and **ZERO** DOM node cards inside the viewport.
   - Offscreen Canvas2D is permitted **ONLY** as a texture rasterizer uploaded into WebGL2 textures (for text labels and SVG icons, matching Aurer Studio's `textTexture.ts` / `iconTexture.ts` boundary).
   - React renders **only** surrounding chrome (top mode bar, toolbar, icon picker popover, AI co-design drawer, right inspector sidebar, and a transient `<input>` only while actively double-click renaming a label).
3. **100% Programming-Language Agnostic — HARD RULE:**
   - Do **NOT** add `tree-sitter` or language-specific AST parsers to the Hub.
   - Codebase awareness is achieved via: (a) Hub filesystem/git-diff auto-tracking on `task.merged`, plus (b) **Leader agents** maintaining semantic architecture, edges, contracts, and icons through Canvas MCP tools as an enforced part of their workflow.
4. **Standard Hierarchy Hub rules:**
   - One code path: MCP tools and Tauri commands call the **same** `hierarchy_hub::graph` service functions.
   - Never edit applied migrations — add the next numbered migration (`001x_system_canvas.sql`).
   - Run blocking Hub DB/git work via `hierarchy_hub::blocking` (`spawn_blocking`), never on tokio worker threads.
   - Every mutating service writes to the hash-chained `audit_log` (extend `audit/coverage_tests.rs`).
   - Conventional commits with **no AI attribution lines** (`.githooks/commit-msg`). Never stage `.design/*` or `*.pdf`.
   - Verify all crate/package versions against current docs before adding dependencies.

---

## 1. Binding Product & Architecture Decisions (Locked — Do Not Relitigate)

| # | Decision |
| :-- | :-- |
| **C1** | **One Coordinate Space, Two Graphs + Overlay:** `graph_kind = 'blueprint'` (Architecture Plan — "What Should Be Built") and `graph_kind = 'live'` (Live Codebase Map — "What Has Been Built") share one world `(x, y, w, h)` coordinate plane, plus an **Overlay** mode comparing both side-by-side in place. |
| **C2** | **Authority & Live Co-Design:** **Architecture Plan (`blueprint`):** Human-owned. Before locking (draft mode), the **Human can freely draw, edit, connect, and test ideas alongside ANY chosen AI provider** (via Canvas MCP tools). Once locked into a Plan Version, **Workers never touch it**, and Leaders may only propose formal **Change Orders** (human approval required). **Live Codebase Map (`live`):** Hub auto-tracks real merged files on `task.merged`; **Leaders** own the semantic map (system boxes, modules, typed edges, contracts, icons) via MCP. |
| **C3** | **Hybrid Map Freshness Gate:** On every `task.merged`, the Hub immediately upserts real file nodes (0 friction for Workers). A **Phase-level Gate** blocks closing any Phase (`phase_advance` / `stage_advance`) while unmapped merged files exist (`canvas.unmapped_files_remaining`), forcing the Leader to organize & connect them. |
| **C4** | **Always Hard-Block on Architectural Drift:** Any mismatch between Live code and the locked Architecture Plan (e.g., an undeclared or forbidden cross-box connection, or a file violating a container boundary) **always hard-blocks merge / phase advancement** via a non-bypassable Phase 3 `MergeCheck` + Hook (`architecture_drift`) until either the code is fixed or the Human approves a formal Plan Amendment (Change Order). |
| **C5** | **4 Language-Agnostic Semantic Zoom Levels:** `Z0` System Boxes (`< 0.35x`) → `Z1` Modules / Folders (`0.35x – 0.75x`) → `Z2` Files (`0.75x – 1.35x`) → `Z3` Agent-Registered Contracts (`> 1.35x`: API routes, RPCs, DB tables, queue topics, events, exported interfaces). |
| **C6** | **Auto-Arranged Lanes + Pin-on-Drag:** Nodes auto-arrange into clean left-to-right architectural lanes (`client → edge → api → service → worker → data → external`). The moment the human drags a box, `pinned = 1` locks its `(x, y)` until explicitly unpinned or reset. Child nodes auto-pack deterministically inside their parent container. |
| **C7** | **90° Orthogonal Wires ONLY, Curved at Every Bend:** Every connector consists strictly of horizontal and vertical segments joined by smooth quarter-circle arcs (`r = 10px` world units, clamped to `min(segA, segB) / 2`). Obstacle-avoiding Manhattan router with distributed side ports + manual segment nudging persisted as `waypoints_json`. |
| **C8** | **100% Pure WebGL2 Viewport:** Exact Aurer boundary — GPU WebGL2 shaders draw all geometry, grid, boxes, wires, arcs, arrowheads, and chrome; offscreen Canvas2D is strictly an upload source for `textTexture` and mipmapped `iconTexture`. |
| **C9** | **Hybrid System Architecture Icon System:** Bundle an **Offline Architecture Core Pack (~1,500 curated icons)** (AWS, GCP, Azure, K8s, Cloudflare, `logos`, `devicon`, `simple-icons`, `carbon`, `lucide`, `tabler`, `mdi`) + live Iconify search (200k+ icons cached locally in SQLite so offline works after first fetch) + sanitized Custom SVG upload. Supports monochrome tinting AND native multicolour (`palette: true`) icons. |
| **C10** | **Hierarchy Brand Aesthetic + Optional Dark Blueprint:** Default light sheet (`#F8F9F5` bg, `#E0E3D7` dot grid, `#001010` ink boxes/wires, `#FDFFA1` / `#E8EC6A` selection & path-trace highlight; semantic borders `#2C6C8A` claimed, `#8A5A0F` in_review, `#2F7D5C` approved, `#BE4430` blocked/drift) + optional Dark Blueprint theme toggle. |
| **C11** | **Clean Status View Telemetry:** Crisp status-colored borders + compact agent badge + click to open Task/Drift Inspector in the right sidebar. **No pulsing animations, no build replay scrubber.** |
| **C12** | **Interactive Flow & Path Tracer:** Click any node or `Z3` contract (in either Architecture Plan or Live Map) to highlight downstream hops or upstream callers along the 90° curved wires and instantly flag **cycles**, **dead ends / orphans**, **unguarded entrypoints (no auth/gateway)**, and **high fan-in hotspots**. |

Record **C1–C12** in `.docs/decisions.md`.

---

## 2. System Overview

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ HIERARCHY DESKTOP UI — SYSTEM CANVAS (100% WebGL2 Viewport + Thin React HUD) │
│                                                                              │
│  React Chrome ONLY (outside viewport):                                       │
│   • Top Mode Bar: [Architecture Plan] [Live Map] [Overlay] · Theme · Fit     │
│   • Left Tool Strip: Select · Pan · Add System Box · Connect · Path Trace    │
│   • Popovers / Drawers: Icon Picker · AI Co-Design Chat · Right Inspector    │
│                                                                              │
│  WebGL2 Viewport (<canvas>, 100% GPU rendered, 60fps @ 5,000+ nodes):        │
│   1. Procedural Dot-Grid Shader (zero vertices, zoom-adaptive LOD)           │
│   2. Instanced SDF Box/Chrome Shader (cards, lanes, dashed ghosts, borders)  │
│   3. Instanced 90° Orthogonal Wire + Analytical Quarter-Circle Arc Shader    │
│   4. Instanced Atlas Quad Shader (offscreen textTexture + iconTexture LRU)   │
└────────────────────────────────────┬─────────────────────────────────────────┘
                                     │ Tauri IPC (commands) + hub://event (`graph.delta`)
┌────────────────────────────────────▼─────────────────────────────────────────┐
│ HIERARCHY HUB — GRAPH, DRIFT & ICON ENGINE (src-tauri/hub/src/graph/)        │
│                                                                              │
│  • Graph Service (service.rs): CRUD, batch sync, pin/unpin, auto-lane layout │
│  • Auto-File Syncer (sync.rs): Hooks `task.merged` -> upserts Z2 file nodes, │
│    matches `path_globs_json`, marks unmapped files, verifies paths on disk   │
│  • Drift Gate (drift.rs): Phase 3 `MergeCheck` + Hook (`architecture_drift`) │
│    ALWAYS HARD-BLOCKS undeclared/forbidden edges or boundary escapes         │
│  • Phase Freshness Gate: Blocks `phase_advance` if unmapped files > 0        │
│  • Path Analyzer (analyze.rs): Downstream/upstream BFS, Tarjan SCC cycles,   │
│    dead ends, unguarded entrypoints, fan-in hotspots                         │
│  • Icon Cache & SVG Sanitizer (icons.rs): SQLite cache + strict SVG strip    │
│  • SQLite (SQLCipher): graph_nodes, graph_edges, graph_snapshots,            │
│    graph_drift_violations, icon_cache                                        │
└────────────────────────────────────┬─────────────────────────────────────────┘
                                     │ Loopback MCP Server (existing rmcp)
┌────────────────────────────────────▼─────────────────────────────────────────┐
│ AGENTS (Language-Agnostic Workflow)                                          │
│  • Human + Chosen AI (Draft Plan): Live co-design via canvas_upsert_* + trace│
│  • Leaders (Execution): Own Live Map via canvas_sync_live_map, register      │
│    Z0/Z1/Z3 contracts & edges, pick icons via canvas_search_icons            │
│  • Workers: Zero manual map overhead — Hub auto-tracks their merged files    │
└──────────────────────────────────────────────────────────────────────────────┘
```

---

## 3. Data Model & SQLite Schema Migration

Extend the existing `graph_nodes` and `graph_edges` tables from `0001_initial.sql` via a **new** migration (`001x_system_canvas.sql` — never edit `0001_initial.sql`):

```sql
-- 1. Extend graph_nodes for 4-level zoom, lanes, icons, pinning, and plan<->live linkage
ALTER TABLE graph_nodes ADD COLUMN zoom_level        INTEGER NOT NULL DEFAULT 0 CHECK (zoom_level BETWEEN 0 AND 3);
ALTER TABLE graph_nodes ADD COLUMN lane              TEXT CHECK (lane IN ('client','edge','api','service','worker','data','external'));
ALTER TABLE graph_nodes ADD COLUMN icon_library      TEXT;                -- e.g. 'carbon', 'logos', 'aws', 'custom'
ALTER TABLE graph_nodes ADD COLUMN icon_name         TEXT;                -- e.g. 'postgresql', 'api-gateway'
ALTER TABLE graph_nodes ADD COLUMN icon_palette      INTEGER NOT NULL DEFAULT 0; -- 1 = multicolour brand icon, 0 = tintable mono
ALTER TABLE graph_nodes ADD COLUMN pinned            INTEGER NOT NULL DEFAULT 0; -- 1 = human pinned (x,y), never auto-moved
ALTER TABLE graph_nodes ADD COLUMN mapped_state      TEXT NOT NULL DEFAULT 'mapped' CHECK (mapped_state IN ('mapped','unmapped','ghost','drift'));
ALTER TABLE graph_nodes ADD COLUMN blueprint_node_id TEXT REFERENCES graph_nodes(id) ON DELETE SET NULL;
ALTER TABLE graph_nodes ADD COLUMN path_globs_json   TEXT NOT NULL DEFAULT '[]'; -- e.g. '["src/api/**","routes/**"]' on Z0/Z1 blueprint boxes
ALTER TABLE graph_nodes ADD COLUMN contract_kind     TEXT CHECK (contract_kind IN ('api_route','rpc','db_table','queue_topic','event','interface'));
ALTER TABLE graph_nodes ADD COLUMN agent_id          TEXT;                -- active claimed agent badge
ALTER TABLE graph_nodes ADD COLUMN phase_id          TEXT;                -- phase that introduced/touched this node
ALTER TABLE graph_nodes ADD COLUMN updated_by        TEXT NOT NULL DEFAULT 'system';

-- 2. Extend graph_edges for orthogonal ports, waypoints, labels, and hard-block drift tracking
ALTER TABLE graph_edges ADD COLUMN label             TEXT;                -- e.g. 'HTTPS REST', 'SQL', 'Events'
ALTER TABLE graph_edges ADD COLUMN direction         TEXT NOT NULL DEFAULT 'uni' CHECK (direction IN ('uni','bi'));
ALTER TABLE graph_edges ADD COLUMN source_port       TEXT NOT NULL DEFAULT 'E' CHECK (source_port IN ('N','S','E','W'));
ALTER TABLE graph_edges ADD COLUMN target_port       TEXT NOT NULL DEFAULT 'W' CHECK (target_port IN ('N','S','E','W'));
ALTER TABLE graph_edges ADD COLUMN waypoints_json    TEXT;                -- optional user-nudged orthogonal bends [{x,y},...]
ALTER TABLE graph_edges ADD COLUMN drift_status      TEXT NOT NULL DEFAULT 'ok' CHECK (drift_status IN ('ok','undeclared','forbidden','missing'));
ALTER TABLE graph_edges ADD COLUMN blueprint_edge_id TEXT REFERENCES graph_edges(id) ON DELETE SET NULL;
ALTER TABLE graph_edges ADD COLUMN evidence_paths_json TEXT NOT NULL DEFAULT '[]'; -- verified repo paths proving this live edge
ALTER TABLE graph_edges ADD COLUMN updated_by        TEXT NOT NULL DEFAULT 'system';

-- 3. Immutable Architecture Plan snapshots (locked at plan_lock & Change Orders)
CREATE TABLE graph_snapshots (
  id              TEXT PRIMARY KEY,
  project_id      TEXT NOT NULL REFERENCES projects(id) ON DELETE RESTRICT,
  plan_version_id TEXT NOT NULL REFERENCES plan_versions(id) ON DELETE RESTRICT,
  nodes_json      TEXT NOT NULL,
  edges_json      TEXT NOT NULL,
  checksum_sha256 TEXT NOT NULL,
  locked_by       TEXT NOT NULL,
  locked_at       INTEGER NOT NULL
);

-- Abort UPDATE/DELETE on locked snapshots
CREATE TRIGGER graph_snapshots_no_update BEFORE UPDATE ON graph_snapshots
BEGIN SELECT RAISE(ABORT, 'graph_snapshots are immutable'); END;
CREATE TRIGGER graph_snapshots_no_delete BEFORE DELETE ON graph_snapshots
BEGIN SELECT RAISE(ABORT, 'graph_snapshots are immutable'); END;

-- 4. Append-only drift violation ledger (drives hard-block MergeCheck & Inspector)
CREATE TABLE graph_drift_violations (
  id              TEXT PRIMARY KEY,
  project_id      TEXT NOT NULL REFERENCES projects(id) ON DELETE RESTRICT,
  task_id         TEXT REFERENCES tasks(id),
  kind            TEXT NOT NULL CHECK (kind IN ('forbidden_edge','undeclared_edge','boundary_escape','missing_target')),
  source_node_id  TEXT,
  target_node_id  TEXT,
  live_edge_id    TEXT,
  message         TEXT NOT NULL,
  status          TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','fixed','amended_by_change_order')),
  resolved_by     TEXT,
  resolved_at     INTEGER,
  created_at      INTEGER NOT NULL
);

-- 5. Local icon cache (fetched Iconify SVGs + sanitized custom uploaded SVGs)
CREATE TABLE icon_cache (
  library         TEXT NOT NULL,
  name            TEXT NOT NULL,
  svg_body        TEXT NOT NULL,     -- sanitized inner SVG + viewBox metadata
  view_box        TEXT NOT NULL DEFAULT '0 0 24 24',
  palette         INTEGER NOT NULL DEFAULT 0,
  category        TEXT,
  source          TEXT NOT NULL CHECK (source IN ('core','iconify','custom')),
  cached_at       INTEGER NOT NULL,
  PRIMARY KEY (library, name)
);

CREATE INDEX graph_nodes_project_zoom ON graph_nodes (project_id, graph_kind, zoom_level);
CREATE INDEX graph_nodes_unmapped ON graph_nodes (project_id, graph_kind, mapped_state);
CREATE INDEX graph_drift_open ON graph_drift_violations (project_id, status);
```

---

## 4. Pure WebGL2 Graph Engine (`lib/canvas/`)

### 4.1 Directory Layout (Clean, Focused — Zero Design-Editor Bloat)

```text
lib/canvas/
  ├── types.ts              # GraphScene, CanvasNode, CanvasEdge, Camera, ThemeTokens, ZoomLevel
  ├── camera.ts             # World<->Screen math, cursor-anchored wheel zoom, pan, fit-to-bounds
  ├── spatial.ts            # Uniform grid / BVH spatial index for culling + node/port/edge hit-test
  ├── lod.ts                # 4-level semantic zoom visibility & edge bundling rules (Z0..Z3)
  ├── laneLayout.ts         # Deterministic left-to-right lane layout + inner container auto-packer
  ├── orthogonalRouter.ts   # 90-degree H/V obstacle-avoiding router + circular-arc fillet builder
  ├── pathTracer.ts         # Client-side mirror/cache of downstream/upstream/cycle highlight sets
  ├── textTexture.ts        # Offscreen Canvas2D text rasterizer -> mipmapped GPU texture LRU
  ├── iconTexture.ts        # Offscreen Canvas2D SVG rasterizer -> 256/512/1024 GPU mipmap LRU
  └── webgl/
      ├── glUtils.ts        # WebGL2 shader compile/link, VAO/VBO helpers, context-loss recovery
      ├── gridProgram.ts    # Full-screen procedural dot-grid shader (0 vertices, zoom LOD)
      ├── boxProgram.ts     # Instanced SDF rounded-rect / dashed-ghost / border / port / badge shader
      ├── wireProgram.ts    # Instanced 90-degree segment + analytical quarter-circle arc + arrow shader
      ├── atlasProgram.ts   # Instanced textured quad shader (text + mono/palette icons)
      └── renderer.ts       # Main frame loop: cull -> LOD -> pack instance buffers -> 4 GPU passes
```

### 4.2 Exact WebGL2 Rendering Pipeline (4 GPU Passes, Zero 2D Compositing)

Each frame runs purely in WebGL2 (`gl.enable(gl.BLEND)`, premultiplied alpha `gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA)`):

1. **Pass 1 — Procedural Dot Grid (`gridProgram.ts`):**
   - Full-screen triangle (3 vertices, no VBO).
   - Fragment shader maps `gl_FragCoord` → world coordinates via `u_invCamera`, computes `fract(worldPos / gridStep)` with two nested grid frequencies (minor 24px, major 120px) that cross-fade smoothly with `u_zoom`, anti-aliased via `fwidth()`.
   - Renders clean technical lane background strips and vertical lane separators directly on GPU.

2. **Pass 2 — Instanced SDF Boxes, Containers, Ports & Chrome (`boxProgram.ts`):**
   - Single unit quad (`[0,1]×[0,1]`) drawn with `gl.drawArraysInstanced`.
   - Per-instance attributes (packed `Float32Array`, ~28 floats/instance):
     - `a_rect (x, y, w, h)` in world space
     - `a_fillColor (r, g, b, a)`
     - `a_strokeColor (r, g, b, a)`
     - `a_params (cornerRadius, strokeWidth, dashPeriod, flags)` — `flags` toggles: solid rect, dashed Blueprint ghost rect, header band, circular port dot, pill status badge, or marquee selection box!
   - Fragment shader computes exact **rounded-box Signed Distance Field** `sdRoundedBox(p, b, r)` with `fwidth()` anti-aliasing — crisp hairline borders at any zoom from `5%` to `800%`!
   - **Flat, Glow-Free Borders:** Zero glows, halos, or drop shadows on boxes or wires. Default boxes use `$border-thin` (`0.6px`), escalating to `$border-thick` (`1px`) strictly on **hover or selection**.
   - **Overlay Mode Ghosting:** Unbuilt Blueprint shells draw with dashed ink strokes (`dashPeriod > 0`, `$border-thin`) and subtle translucent fill; merged Live boxes draw solid `#FFFFFF` (light) / dark slate (dark) with status-colored borders (`$info` claimed, `$warning` review, `$success` approved, `$danger` blocked/drift).

3. **Pass 3 — Instanced 90° Orthogonal Wires + Analytical Quarter-Circle Bends (`wireProgram.ts`):**
   - **Rule C7 guarantee:** EVERY wire is strictly horizontal and vertical segments connected by circular-arc bends — NEVER diagonal lines, NEVER cubic beziers!
   - **Geometry decomposition of a routed orthogonal polyline `[P0, P1, ..., Pn]`:**
     - At each interior 90° corner `Pi` between incoming segment `(Pi-1 → Pi)` and outgoing segment `(Pi → Pi+1)`:
       - Compute bend radius `R = min(10.0, len(inSeg) * 0.45, len(outSeg) * 0.45)`.
       - Trim `R` off the end of `inSeg` and `R` off the start of `outSeg`.
       - Emit **1 straight-segment instance** for each trimmed H/V bar (`kind = 0`).
       - Emit **1 corner-arc instance** (`kind = 1`) as a square quad of side `2*R` centered at the arc's circle center `C` with `quadrant` ∈ `{0, 1, 2, 3}`!
         - In the fragment shader, a quarter-circle arc is simply: `abs(length(localPos) - R) - halfStrokeWidth` clamped to the target quadrant (`localPos.x >= 0 && localPos.y >= 0` after quadrant rotation) with `fwidth()` anti-aliasing!
         - Result: **mathematically perfect circular bends at every zoom level** in **1 single instanced draw call** for 10,000+ edges!
       - Emit **1 arrowhead instance** (`kind = 2`, SDF triangle oriented strictly N/S/E/W) at `Pn` (and at `P0` if `direction == 'bi'`).
   - Supports:
     - Dashed wire mode (`dashPeriod > 0` for planned/unbuilt Blueprint edges).
     - **Path-Tracer highlight:** active traced edges render crisp in `#001010` (`1.5px`, no glow/halo pass); non-traced edges dim to `0.25` alpha.
     - **Drift violation wire:** renders crisp in `$danger` (`1.5px`, no glow/halo) so illegal connections pop cleanly.

4. **Pass 4 — Instanced Text & Architecture Icon Quads (`atlasProgram.ts` + `textTexture.ts` + `iconTexture.ts`):**
   - **Exact Aurer Studio Offscreen Raster Boundary:**
     - `textTexture.ts`: Renders node titles, lane headers, edge protocol pills (`HTTPS`, `SQL`), agent initials/names, and `Z3` contract signatures onto an offscreen scratch Canvas2D (capped at `MAX_CANVAS_FONT_SIZE = 256` with `fontDrawScale`, matching Aurer!), packs/uploads to WebGL2 `TEXTURE_2D` with `LINEAR_MIPMAP_LINEAR` + anisotropic filtering, cached in a byte-budgeted LRU (evicting offscreen entries).
     - `iconTexture.ts`: Renders each resolved SVG into proportional power-of-two buckets (`256 → 512 → 1024`) with GPU mipmaps (`MAX_ICON_CACHE_BYTES = 48 MB` LRU).
       - If `palette == 0` (monochrome icon): fragment shader multiplies alpha mask by `a_tintColor` (adapts seamlessly to Light/Dark Blueprint themes!).
       - If `palette == 1` (multicolour brand icon like Postgres, AWS, Docker, React): fragment shader draws native texture RGBA directly!
   - **WebGL2 Context Loss Handling:** Listen to `webglcontextlost` (`preventDefault()`) and `webglcontextrestored` → recompile 4 programs, clear texture LRUs, and redraw seamlessly without losing state.

### 4.3 Orthogonal 90° Obstacle-Avoiding Router (`orthogonalRouter.ts`)

Algorithm (deterministic, pure TypeScript, fully unit-testable without a browser):
1. **Port Distribution:** For every box side (`N`, `S`, `E`, `W`), sort connected edges by the opposite endpoint's perpendicular coordinate (`y` for `E/W`, `x` for `N/S`) and space attachment points evenly across the middle 70% of that side. (Eliminates overlapping wire stubs!)
2. **Default Port Selection:** In left-to-right lanes, forward edges default `sourcePort = 'E'`, `targetPort = 'W'`; same-lane vertical edges use `'S' → 'N'`; backward/feedback edges route via `'S' → 'S'` or `'N' → 'N'` above/below the lane.
3. **Obstacle-Avoiding Manhattan Routing:**
   - Build a sparse Hanan visibility grid from the source/target port stubs (offset 16px clear of each box) plus obstacle bounding boxes inflated by `14px` margin.
   - Run A* with cost `distance + BEND_PENALTY (40) + CROSSING_PENALTY (120)` preferring fewest 90° bends and avoiding crossing through any node box.
   - Collapse collinear consecutive points so every remaining vertex is a true 90° corner.
4. **Manual Bend Nudging:**
   - Hovering any interior straight segment highlights it (`ns-resize` on horizontal segments, `ew-resize` on vertical segments).
   - Dragging shifts that segment strictly perpendicular to its axis, updating adjacent perpendicular segments automatically so all angles stay **strictly 90°**, and persists the result in `graph_edges.waypoints_json` on pointer-up!

### 4.4 Semantic Zoom LOD (`lod.ts`)

| Level | Camera Zoom | Rendered Nodes | Rendered Edges |
| :-- | :-- | :-- | :-- |
| **Z0 — System** | `< 0.35x` | Lane headers + `Z0` System boxes (icon + title + status border + `mapped/total` file badge + active agent count) | Bundled system-to-system 90° wires + protocol pill |
| **Z1 — Module** | `0.35x – 0.75x` | `Z0` containers expand smoothly into outer frames containing `Z1` Module/Folder boxes + active agent badges | System wires + inter-module 90° wires |
| **Z2 — File** | `0.75x – 1.35x` | `Z1` frames show `Z2` File cards (file icon + filename + task status dot + unmapped warning badge) | Module wires + selected/traced file-level wires (other file wires dimmed to avoid clutter) |
| **Z3 — Contract** | `> 1.35x` | `Z2` file cards expand to list `Z3` agent-registered Contracts (`POST /checkout`, `table: orders`, `topic: task.merged`, `trait MergeCheck`) | Exact contract-to-contract 90° wires on hover/select/trace |

> **Zero visual clutter rule:** At `Z2`/`Z3`, render inter-file/contract wires **only** for the hovered/selected node, active path trace, or drift violations — keeping the canvas clean and scannable even on 5,000-file repositories.

---

## 5. System Architecture Icon Library (`lib/icons/` + Hub `icons.rs`)

Model directly on Aurer Studio's `lib/icons/` architecture, curated specifically for **software & systems architecture**:

### 5.1 Curated Offline Architecture Core Pack (~1,500 icons bundled in app)
Guaranteed 100% instant availability offline / air-gapped across 7 structured categories:
1. **Compute & Clients:** browser, desktop, mobile, cli, server, container, vm, lambda/serverless, worker, cron, microservice, load-balancer, proxy.
2. **Data & Storage:** postgresql, mysql, sqlite, mongodb, redis, elasticsearch, clickhouse, s3/object-storage, blob, file-system, cache, vector-db, data-warehouse.
3. **Messaging & APIs:** rest-api, graphql, grpc, websocket, webhook, mcp, kafka, rabbitmq, sqs/queue, event-bus, pubsub, stream.
4. **Cloud & Infra:** aws, gcp, azure, cloudflare, vercel, docker, kubernetes, terraform, nginx, envoy, caddy, github-actions, prometheus, grafana, sentry.
5. **Security & Identity:** auth, oauth, oidc, jwt, keychain, vault, firewall, waf, vpn, tls-lock, rbac, audit-log, sandbox.
6. **AI & Agent Governance:** leader, reviewer, specialist, worker-agent, browser-agent, llm-provider, shared-memory, hook-gate, evidence-vault.
7. **Tech & Languages (Multicolour `palette: true`):** `logos`, `devicon`, `simple-icons` top stacks (Rust, TypeScript, Next.js, React, Python, Go, PHP, Laravel, Node, Bun, Tauri, Java, C#, Swift, Kotlin, Zig, Elixir, SQL, Stripe, Supabase, etc.).

### 5.2 Hybrid Resolution & Security
1. **Lookup order:** Offline Core Pack → SQLite `icon_cache` → Online Iconify API (pinned set versions from `ICON_SETS`, skipped cleanly when offline/air-gapped) → persist fetched SVG into `icon_cache` so future loads are 100% offline.
2. **Custom SVG Upload (`canvas_icon_upload`):**
   - Sanitized in **Rust** (`hub/src/graph/icons.rs`) before saving to `icon_cache`: allow only safe SVG geometry/presentation elements (`svg`, `g`, `path`, `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `defs`, `linearGradient`, `radialGradient`, `stop`, `clipPath`); **strip** `<script>`, `<foreignObject>`, `on*` attributes, `javascript:` URLs, and external `href`/`xlink:href` references. Size cap: 64 KB.
3. **Search Ranking:** Reuse Aurer's deterministic `rankName` ranking (`exact > prefix > whole words > substring`, plus architecture synonym aliases so searching `"postgres"` finds `logos:postgresql`, searching `"queue"` finds `carbon:message-queue`, `logos:rabbitmq`, `logos:apache-kafka`, etc.).

---

## 6. Language-Agnostic Agent Workflow, Phase Gate & Hard-Block Drift

### 6.1 Enforced Role Split

| Actor | Architecture Plan (`blueprint`) | Live Codebase Map (`live`) |
| :-- | :-- | :-- |
| **Human** | Full edit in draft mode (alongside any chosen AI); locks Plan v1; approves Change Orders after lock | Full inspect, pin/unpin layout, path trace, resolve drift via Change Order |
| **Chosen AI (Draft Co-Design)** | Proposes/edits draft boxes, 90° edges, icons & runs Path Tracer **only while Plan is unlocked** (every edit audited & undoable) | Read-only |
| **Leader Agent** | **Read-only** once locked; may call `canvas_propose_change_order` (waits for Human approval) | **Primary semantic owner:** calls `canvas_sync_live_map` to group files into `Z1` modules, link to `Z0` boxes, register `Z3` contracts, record real `live` edges, pick icons |
| **Worker Agent** | **Read-only** (can read via `canvas_get_graph` / `get_task_context` to respect boundaries!) | **Zero manual writes** — Hub auto-tracks their merged files on `task.merged` |

### 6.2 Hub Automatic File Sync (`hub/src/graph/sync.rs`)
Triggered synchronously inside the `task.merged` handler (using the existing `changed_files` diff list from `git/merge.rs`):
1. For each added/modified file path `P`:
   - Upsert a `Z2` node (`graph_kind = 'live'`, `path = P`, `plan_task_id = task.id`, `phase_id = task.phase_id`, `status = 'approved'`).
   - Match `P` against all locked `blueprint` `Z0`/`Z1` nodes' `path_globs_json` (most specific glob wins):
     - Match found → link `blueprint_node_id`, attach to matching live module container, set `mapped_state = 'mapped'`.
     - No match → attach under an `Unmapped Files` tray/bucket with `mapped_state = 'unmapped'`.
2. For each deleted file path `P`: remove its `Z2` node (and orphaned `Z3` children + incident live edges).
3. On `task.transition` (`claimed`, `in_progress`, `in_review`, `approved`, `blocked`): update `status` and `agent_id` on linked `graph_nodes` and emit a compact `graph.delta` event.
4. **Anti-Fake Path Check:** Whenever a Leader calls `canvas_sync_live_map` referencing file paths (on `Z2` nodes or `evidence_paths_json` on live edges), the Hub verifies every path actually exists in the project's integration worktree; nonexistent paths fail with `canvas.file_not_found`.

### 6.3 Phase-Level Freshness Gate (Decision C3)
Inside `plan/advance.rs` (`phase_complete` / `stage_advance`):
- Query `SELECT count(*) FROM graph_nodes WHERE project_id = ? AND graph_kind = 'live' AND phase_id = ? AND mapped_state = 'unmapped'`.
- If count `> 0`: **block phase advancement** with `HubError::CanvasUnmappedFiles { count, paths }`!
- The Leader's prompt/context (`get_task_context` / `SKILL.md` template) instructs Leaders to call `canvas_get_unmapped(phase_id)` → `canvas_search_icons(...)` → `canvas_sync_live_map(...)` before closing a phase.

### 6.4 Always Hard-Block Architectural Drift (`hub/src/graph/drift.rs` — Decision C4)
Implements Phase 2/3's `trait MergeCheck` (`ArchitectureDriftCheck`) **and** runs on every `canvas_sync_live_map` call:
1. **Cross-Box Edge Verification:** For every `live` edge `u → v`, climb `parent_id` / `blueprint_node_id` to their enclosing locked `Z0` Architecture Plan boxes `Box(u)` and `Box(v)`.
   - If `Box(u) != Box(v)` and **no** allowed edge `Box(u) → Box(v)` (or bidirectional `Box(v) ↔ Box(u)`) exists in the locked Architecture Plan:
     - Mark live edge `drift_status = 'forbidden'`.
     - Insert an `open` row in `graph_drift_violations` (`kind = 'forbidden_edge'`).
     - Emit `graph.drift_detected`.
     - **HARD BLOCK** merge / phase advancement with `HubError::ArchitectureDrift { violations }`!
2. **Scope Boundary Verification (at Merge Gate):** If a task declares target `blueprint_node_id`s (or `path_globs`), and `changed_files` modifies files inside a **different** locked Blueprint box with no allowed dependency edge → insert `boundary_escape` violation and **HARD BLOCK** merge!
3. **Only Two Legal Resolutions (Never Silently Bypassed):**
   - **Fix code:** Remove the violating dependency/file change and re-run `canvas_sync_live_map` / merge → violation transitions to `fixed`.
   - **Amend the Law (Human-Only):** Human approves a Change Order (`canvas_apply_change_order`) adding/updating the edge in the Architecture Plan → new immutable `graph_snapshots` row recorded + `audit_log` entry → violation transitions to `amended_by_change_order`.

---

## 7. Interactive Flow & Path Tracer (`hub/src/graph/analyze.rs`)

Available in **both** Architecture Plan mode (testing "what's possible" before coding) and Live Map mode:
- **Inputs:** `(project_id, graph_kind, start_node_id, direction: "downstream" | "upstream" | "both", max_depth?)`
- **Outputs (`PathTraceReportDto`):**
  - `visited_node_ids` + `hop_distance` per node (`0, 1, 2, …`)
  - `traversed_edge_ids` (ordered by hop for crisp visual highlighting along the 90° curved wires)
  - `diagnostics[]` (deterministic graph analysis, zero LLM calls):
    - `cycle` — Tarjan Strongly Connected Components (`|SCC| > 1` or self-loop) with exact node cycle list
    - `dead_end` — non-sink node (`lane` not in `data`, `external`) with out-degree `0`
    - `orphan` — node with in-degree `0` AND out-degree `0`
    - `unguarded_entrypoint` — path from `client`/`external` reaching `data`/`service` without traversing any node tagged `auth` / `gateway` / `edge`
    - `hotspot` — node with in-degree ≥ 5 (potential single point of failure)

---

## 8. MCP Tools, Tauri Commands & Events Surface

### 8.1 MCP Tools (Same Rust Services, Audited, Loopback Authenticated)

| MCP Tool | Allowed Roles | Purpose |
| :-- | :-- | :-- |
| `canvas_get_graph` | All agents | Read nodes & edges (`graph_kind`, optional `zoom_level`, `parent_id`, `only_unmapped`). Compact JSON summary. |
| `canvas_get_unmapped` | Leader, Reviewer | Returns list of `Z2` merged files in a project/phase with `mapped_state = 'unmapped'`. |
| `canvas_search_icons` | All agents | Search offline core + cached Iconify catalog (`query`, `category?`, `limit?`) → returns `{ library, name, palette }[]`. |
| `canvas_upsert_nodes` | **Draft Plan:** Human/Chosen AI; **Live:** Leader | Create/update `Z0/Z1/Z2/Z3` nodes (validates zoom hierarchy, icon existence, and file existence for `live` `Z2`). |
| `canvas_upsert_edges` | **Draft Plan:** Human/Chosen AI; **Live:** Leader | Create/update typed edges with protocol labels & evidence paths; runs immediate drift check on `live`. |
| `canvas_sync_live_map` | Leader only | Atomic batch transaction: map unmapped files, upsert modules/contracts/edges, verify file paths on disk, run drift check. |
| `canvas_trace_path` | All agents | Run downstream/upstream Path Tracer + structural diagnostics (cycles, dead ends, unguarded paths, hotspots). |
| `canvas_check_drift` | All agents | Returns all open `graph_drift_violations` and unmapped file counts. |
| `canvas_propose_change_order` | Leader only | Propose a structured diff against the locked Architecture Plan (`add/remove/modify nodes & edges + rationale`) for Human approval. |

### 8.2 Tauri Commands (Human UI Only)
- `canvas_graph_load(project_id, graph_kind)` → full `GraphSceneDto` (nodes, edges, open drift violations, lock state)
- `canvas_node_upsert` / `canvas_node_delete` / `canvas_node_move_batch` (persists pinned `(x, y)` on drag-end) / `canvas_node_unpin`
- `canvas_edge_upsert` / `canvas_edge_delete` / `canvas_edge_set_waypoints` (persists manual 90° bend nudges)
- `canvas_auto_layout(project_id, graph_kind, respect_pins: bool)` → runs deterministic lane layout & saves positions
- `canvas_path_trace(project_id, graph_kind, start_node_id, direction)` → `PathTraceReportDto`
- `canvas_plan_lock_snapshot(project_id, plan_version_id)` / `canvas_change_order_apply(proposal_id, approved, reason)`
- `canvas_icon_search(query, category?, allow_online: bool)` / `canvas_icon_fetch(library, name)` / `canvas_icon_upload(name, svg_text)`

### 8.3 Events (`hub://event`)
Add to `HUB_EVENT_KINDS` in `lib/hub/events.ts`:
`graph.delta`, `graph.layout_saved`, `graph.drift_detected`, `graph.drift_resolved`, `graph.plan_locked`, `graph.change_order_proposed`, `graph.change_order_applied`.

---

## 9. Ordered Implementation Work Packages (C-WP1 to C-WP10)

Build strictly in vertical slices so every step compiles, tests green, and requires zero rework:

| WP | Deliverable | Mandatory Acceptance Tests |
| :-- | :-- | :-- |
| **C-WP1** | **Migration `001x_system_canvas.sql` + Extended Graph Repo (`hub/src/graph/repo.rs`):** All new columns on `graph_nodes`/`graph_edges`, immutable `graph_snapshots` + triggers, `graph_drift_violations`, `icon_cache`, typed DTOs (`ts-rs`). | Trigger tests (immutable snapshot UPDATE/DELETE aborts); migration checksum test; CRUD roundtrip for `Z0..Z3` nodes and edges. |
| **C-WP2** | **Hub Auto-File Syncer + Phase Freshness Gate (`sync.rs`):** Hook into `task.merged` (`changed_files`) and `task.transition`; glob matching against `path_globs_json`; anti-fake file-path verification on disk; Phase gate rejecting close when `unmapped > 0`. | Merge creates `Z2` file nodes; glob-matched files auto-map while unmatched mark `unmapped`; `phase_advance` blocks with `canvas.unmapped_files_remaining` until Leader maps them; fake file path rejected. |
| **C-WP3** | **Hard-Block Drift Engine + Path Analyzer (`drift.rs`, `analyze.rs`):** Implement `ArchitectureDriftCheck` (`MergeCheck` + Hook) detecting `forbidden_edge` & `boundary_escape`; Human Change Order apply flow; Tarjan SCC cycle detector, dead-end, unguarded-entrypoint & hotspot analyzer. | Forbidden live edge hard-blocks merge; fixing edge unblocks; Human Change Order creates new immutable snapshot & resolves violation; Leader cannot approve own Change Order; cycle/unguarded/orphan graph unit tests. |
| **C-WP4** | **Hybrid Icon Library & Rust SVG Sanitizer (`icons.rs` + `lib/icons/`):** Bundle ~1,500 offline core architecture icons across 7 categories; Iconify API fetch + SQLite `icon_cache` (respecting offline/air-gap); custom SVG upload sanitizer. | Sanitizer strips `<script>`, `onload=`, `javascript:`, `<foreignObject>`; offline search finds AWS/K8s/Postgres/Kafka/Auth icons with zero network; cached Iconify fetch works offline on 2nd read. |
| **C-WP5** | **Canvas MCP Tools & Tauri Commands + Agent Workflow Prompt:** Register all 9 Canvas MCP tools & UI Tauri commands; enforce role guards (Workers read-only, Leaders own Live Map, draft Plan editable by Human + chosen AI only when unlocked); update `get_task_context` / `SKILL.md` instructions for Leaders; regenerate `lib/hub/bindings/*.ts` & update `.docs/ui-contract.md`. | `rmcp` integration test: Worker blocked from editing Blueprint; Leader maps unmapped files + registers `Z3` contracts + icons; illegal live edge triggers hard block; audit coverage test passes. |
| **C-WP6** | **Deterministic Lane Layout & 90° Curved-Bend Orthogonal Router (`laneLayout.ts`, `orthogonalRouter.ts`, `spatial.ts`, `camera.ts`):** Pure TS geometry layer (zero WebGL needed to unit test!). Auto-lane arrangement, pin-on-drag preservation, Hanan-grid obstacle avoidance, port distribution, circular-arc bend trimming, manual bend nudging. | Table-driven geometry tests: **every** emitted segment is strictly horizontal (`dy == 0`) or vertical (`dx == 0`), **zero** diagonal segments, bends clamp safely on short segments, routed wires never intersect obstacle rects, parallel ports never overlap, pinned nodes never move on auto-layout. |
| **C-WP7** | **Pure WebGL2 Core Engine (`lib/canvas/webgl/*`, `textTexture.ts`, `iconTexture.ts`, `lod.ts`):** 4 GPU shaders (procedural dot grid, instanced SDF boxes/chrome, instanced 90° segments + analytical quarter-circle arcs + arrows, instanced text/icon atlas quads); mipmapped `256/512/1024` icon LRU; `Z0..Z3` LOD; Light (`#F8F9F5`/`#001010`/`#FDFFA1`) + Dark Blueprint themes; context-loss recovery. | Shader compile tests; `textTexture`/`iconTexture` bucket & LRU tests; zero-2D-composite assertion; **Performance benchmark test:** 5,000 nodes + 8,000 orthogonal curved edges renders at `< 16.6 ms/frame` (60fps) during continuous pan/zoom (record measured FPS in `.docs/decisions.md`). |
| **C-WP8** | **Interactive Canvas Controls & Architecture Co-Design UX (`components/canvas/`):** Pan/zoom/fit (`⌘0`), drag-to-pin boxes, connect-port drag creating 90° wires, drag segment to nudge bend, double-click transient rename input, Icon Picker popover, **AI Co-Design Drawer** (choose any connected AI provider from Hierarchy's Provider System to live-edit draft Architecture Plan via Canvas MCP tools), live `graph.delta` sync without full re-layout. | Vitest interaction tests for pan/zoom/hit-test/pin/bend-nudge/icon-picker; live `graph.delta` updates scene smoothly. |
| **C-WP9** | **Overlay Mode, Path Tracer UX & Right Inspector:** Mode switcher (`Architecture Plan` · `Live Map` · `Overlay` with dashed unbuilt ghosts & red drift wires), Path Tracer tool (click node/contract → highlights hops + shows diagnostics list with click-to-focus), Clean Status View right sidebar (click node → Task Detail, linked files, `Z3` contracts, or Drift Violation resolution / Change Order trigger). | Overlay diff test (unbuilt ghost + mapped live + forbidden red wire); Path Tracer highlights exact downstream/upstream nodes & cycles; clicking a red drift wire focuses the violation in Inspector. |
| **C-WP10** | **End-to-End Verification & Smoke Test:** Full desktop E2E flow: Human + chosen AI co-design an Architecture Plan on canvas → run Path Tracer (catch an unguarded DB edge, add Auth gateway) → lock Plan v1 → Worker merges code → Hub auto-adds `Z2` files → Phase gate blocks until Leader maps files & registers `Z3` contracts → deliberate forbidden edge hard-blocks merge → Human approves Change Order (or Worker fixes) → green merge! | `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `bunx tsc --noEmit`, `bun run lint`, `bun run build`, Vitest suite, and documented manual `bun tauri dev` smoke test in `.docs/ui-contract.md`. |

---

## 10. Explicit Non-Goals (Do NOT Build)
- Language-specific AST parsers (`tree-sitter`, TypeScript compiler API, `syn`, etc.) — keep it 100% language-agnostic.
- 2D Canvas compositing overlays, SVG graph layers, or DOM-card node renderers (like React Flow).
- Diagonal or bezier/curved freeform wires — **90° horizontal/vertical segments with curved bends ONLY**.
- Figma/Aurer vector illustration tools (pen tool, boolean ops, blurs, image cropping, gradients).
- Pulsing glow animations, particle trails, or a timeline build-replay scrubber (keep Clean Status View calm and crisp).
- Executing user application code or simulating runtime network traffic inside the canvas.

---

## 11. Reporting Back
When done, report: commit list; per-WP status (`C-WP1..C-WP10`); exact test commands & counts; measured WebGL2 frame time at 5,000 nodes (recorded in `.docs/decisions.md`); confirmation that zero 2D/SVG/DOM graph rendering layers exist inside the viewport; and any deviations or blockers.
