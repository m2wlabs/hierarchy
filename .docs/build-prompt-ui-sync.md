# Hierarchy — 1:1 Aurer UI Extraction & Sync Build Prompt

You are implementing a **1:1 UI extraction, refactor, and sync** of the Hierarchy desktop frontend against the live Aurer design file (`.design/Hierarchy.aur`) served over the **Aurer Studio MCP server**.

Your job is to make the Next.js + Tauri desktop UI match `.design/Hierarchy.aur` **pixel-for-pixel and component-for-component**, **remove UI elements that were removed in Aurer**, **preserve all Phase 1–3 Hub wiring and native Windows frame controls**, and leave **zero hardcoded styles, zero hallucinated components, and zero fake data**.

---

## 0. Hard Ground Rules (Non-Negotiable)

1. **Aurer MCP is the single source of truth for visuals, layout, spacing, typography, radii, borders, icons, and copy structure.**
   - Do **not** guess measurements, colors, icon names, or layouts from memory or from old code in the repo.
   - Before editing any component or page, read the live design directly from the Aurer MCP server (`list_files` → `select_file` → `get_state` / `list_variables` / `list_components` / `list_pages` → `read_nodes` → `screenshot`).
   - If the Aurer MCP server is unavailable or `.design/Hierarchy.aur` is not open, **STOP and report the block**. Do not approximate from old CSS or memory.
2. **Read `AGENTS.md` and `node_modules/next/dist/docs/` before writing Next.js code.**
   - This project runs **Next.js 16.5.2** (`output: "export"` static export for Tauri), React 19, TypeScript 5, Tailwind CSS 4.
   - Keep `AGENTS.md` intact. Never touch `next.config.ts`'s scoped `"globals.css"` Turbopack rule or `package.json`'s `"build": "next build --webpack"` script.
3. **Zero hardcoded values, zero inline-styled fake widgets.**
   - Every color, font family, font size, line-height, spacing step, radius, border width, and shadow **MUST** reference CSS custom properties in `app/styles/tokens.css` synced 1:1 with `Hierarchy.aur` variables.
   - Every UI control **MUST** use its dedicated reusable component in `components/ui/*` (e.g., `Select`, `Tabs`, `PillTab`, `Breadcrumb`, `Alert`, `Button`, `IconButton`, `Search`, `Tag`, `StatusBadge`, `NavItem`, `Avatar`, `Switch`, `KpiCard`, `ChatComposer`, `ChatMessage`, `ParticipantRow`, `ReviewFileRow`, etc.).
   - **Never** draw inline `style={{ ... }}` faux buttons, faux selects, faux tabs, faux pills, or ad-hoc `<div>` layouts to imitate a kit component. Audit and eliminate the inline `style={{ ... }}` blocks left over in `DashboardPage.tsx`, `OverviewPanel.tsx`, `Phase3Panels.tsx`, `RightSidebar.tsx`, and `LeftSidebar.tsx`.
4. **Zero hallucinations — never invent backend APIs or fake live data.**
   - Do **not** modify `src-tauri/` Rust code or `lib/hub/bindings/*` unless a strictly necessary shell window height tweak is required (see §2.2).
   - Never fabricate Tauri `invoke()` commands that do not exist in `lib/hub/client.ts`.
   - Never hardcode Aurer mockup numbers (`"12"`, `"128"`, `"+11606 -5511"`, `"Casual Greeting"`, `"traderzeye"`, `"Opus"`, `"$1.42"`, fake agent replies, fake diff hunks) into live components as if they were real Hub state. See **§6 (Data Integrity & Wiring Rules)** for the exact mapping of every screen to live Hub queries vs. honest empty/unconnected states.
5. **Remove everything removed in Aurer.**
   - Do not leave deprecated nav entries, duplicate sidebars, unused panels, or dead CSS selectors behind. See **§3 (Mandatory Removals)**.
6. **Preserve native Tauri desktop chrome and Phase 1–3 invariants.**
   - Preserve `components/shell/WindowControls.tsx` (Windows 11 `Segoe Fluent Icons` caption buttons + non-Windows SVG fallback) and `components/shell/WindowDragStrip.tsx` (used on `/brand`).
   - Preserve `data-tauri-drag-region` on the Titlebar drag areas and keep interactive controls (`button`, `a`, `input`, tabs, toggles) clickable without hijacking drag.
   - Preserve `AppShell`'s `<HubProvider>` and non-Tauri `<HubUnavailable />` fallback, `SettingsModal` (`Cmd/Ctrl+,`), `LiveSettingsPanel`, `ReviewPolicyForm`, and all existing Vitest tests (updating tests where UI structure legitimately changes — never deleting coverage).
7. **TypeScript & lint strictness.**
   - Zero `any`, zero `@ts-ignore` / `@ts-expect-error`, zero ESLint disables unless strictly justified.
   - All icons come from `components/ui/Icon.tsx` (`@tabler/icons-react` + `@phosphor-icons/react` for `SidebarSimple` / `Plus`). Add every missing Tabler icon referenced in `Hierarchy.aur` cleanly to `ICONS` in `components/ui/Icon.tsx`.
8. **Git hygiene.**
   - Do **not** commit `.design/*`, `.docs/blueprint-*.md`, or `*.pdf`.
   - Never include AI attribution lines (`Co-Authored-By`, `Generated with`) in commit messages (`.githooks/commit-msg` rejects them).

---

## 1. Mandatory Aurer MCP Discovery Procedure (Do This First)

Before modifying a single file, run these Aurer MCP calls to inspect the live design at the latest revision:

1. `list_files` → verify `Hierarchy.aur` (`C:\Users\tedy\Desktop\Hierarchy\.design\Hierarchy.aur`) is open.
2. `select_file` targeting `Hierarchy.aur` (with `focus: false`).
3. `list_variables` → extract all 50 design tokens verbatim (`$brand-sun` through `$bg-glass-7`).
4. `list_components` and `list_pages` → confirm every reusable component, variant set, and desktop page:
   - **Pages (13):** `brand`, `dashboard`, `group-chat`, `tasks`, `hooks`, `law`, `evidence`, `review`, `open-file`, `terminal`, `n-browser`, `side-question`, `plugins`, `right-sidebar-new-tab` (14 frames total).
5. `read_nodes` (with `includeHeader: true` on the first read) + `screenshot` on each section you build before coding it:
   - **Tokens & Core Chrome:** `dashboard.Titlebar`, `dashboard.body.Left-sidebar`, `dashboard.body.Right-sidebar`, `Settings-modal`.
   - **New / Updated Kit Components:** `components.Pill-tab`, `components.Review-file-row`, `components.Chatmessage`, `components.Session-bar`, `components.Session-navigation-compact`, `components.Session-page-heading`, `components.Session-metric`, `components.Session-record`, `components.Session-detail-heading`, `components.Activity-run-row`, `components.List-toolbar`, `components.Inner-left-sidebar`, `components.Board-task-card`, `components.Hook-flow-row`, `components.Artifact-index-row`, plus verify deltas on `components.Navitem`, `components.Select`, `components.Tabs`, `components.Breadcrumb`, `components.Button`, `components.Iconbutton`, `components.Search`, `components.Tag`, `components.Statusbadge`, `components.Alert`, `components.Participantrow`.
   - **Center Pages:** `dashboard` (New Conversation), `group-chat`, `tasks`, `hooks`, `law`, `evidence`.
   - **Right-Pane Tabbed Pages:** `review`, `open-file`, `terminal`, `n-browser`, `side-question`, `plugins`, `right-sidebar-new-tab`.
6. Also inspect responsive overrides (`@tablet`, `@mobile`) on every page and component via `read_nodes` and `screenshot({ path, breakpoint: "tablet" | "mobile" })`.

---

## 2. Exact Design Architecture & Token Sync

### 2.1 Token Sync (`app/styles/tokens.css`)
Diff every variable from `list_variables` in `Hierarchy.aur` against `app/styles/tokens.css`. Add all missing tokens and verify every existing value matches 1:1:
- Confirm all existing brand, surface, ink, border, accent, semantic, font, type-scale, spacing, radius, stroke, and shadow tokens.
- Add missing tokens present in `Hierarchy.aur`:
  - `--sidebar-bg: #111212;`
  - `--sidebar-line: #2a2c2b;`
  - `--sidebar-fg: #d1d4d1;`
  - `--sidebar-muted: #979e99;`
  - `--sidebar-soft: #828983;`
  - `--sidebar-chip: #232624;`
  - `--bg-glass-7: #f8f9f512;`
- Add explicit layout dimension tokens derived from `Hierarchy.aur` so no CSS rule hardcodes magic numbers across files:
  - `--bar-height: 30px;` (Titlebar, `Session-bar`, `chat-head`, `Settings-modal` topbar, and all 6 right-pane top/breadcrumb bars are **30px**!)
  - `--left-sidebar-w: 232px;`
  - `--inner-sidebar-w: 176px;`
  - `--right-sidebar-w: 261px;` (collapsed launcher width in `Hierarchy.aur`)
  - `--right-pane-w: 540px;` (open right-pane tab / split width in `Hierarchy.aur`)

### 2.2 Shell Chrome & Exact Geometry (1:1 with `Hierarchy.aur`)

1. **Titlebar (`components/shell/Titlebar.tsx` + `app/styles/layout.css`):**
   - **Height:** `30px` (+ `0.6px` bottom hairline `var(--border-thin) solid var(--border)`). Update `.window-controls__btn` height to `30px` (keep width `46px` for Windows 11 caption ergonomics) and `.window-strip` height to `30px` so caption buttons align flush inside the `30px` titlebar.
   - **Left cluster (`TB Left`):**
     - Brand mark (`Logo` scaled to `20 × 23` matching `tb-mark`) + `"Hierarchy"` wordmark (`Link` to `/brand`, `var(--text-body)`, `Work Sans` regular, `var(--brand-ink)`).
     - `Left-toggle` (`24 × 24` button, `SidebarSimpleGlyph` size `18`, filled when left sidebar is open).
   - **Center cluster (`stage-phase`):**
     - Visible **only** when a project/session with an active stage/phase is open (hidden on `New Conversation` / `dashboard` when no stage is active).
     - Shows real stage & phase mono readout (e.g. `S0,` + `Ph1.3`) centered in the free region between `TB Left` and `TB Right`.
     - If live Hub statuses exist (e.g. MCP stopped warning, Project paused + Resume action), display them compactly using `StatusBadge` / `Button` without crowding `TB Left` or `TB Right`.
   - **Right cluster (`TB Right`) — exact left border alignment:**
     - Left hairline border (`border-left: var(--border-thin) solid var(--border)`).
     - Width matches the right side below it: `min-width: var(--right-sidebar-w)` (`261px` minus right titlebar padding) when `RightSidebar` launcher is shown, and `width: var(--right-pane-w)` (`540px`) when a right-pane tab is open (so the vertical `0.6px` divider aligns pixel-for-pixel from the very top of the window to the bottom of the window!). When the right pane is closed (`rightOpen === false`), `TB Right` shrinks to fit its toggle cleanly.
     - Contains:
       1. **`TB Tabs`** (`PillTab` strip): renders open right-pane tabs (`Review`, open file tabs, `Terminal`, `Browser`, `Side Question`, `Plugins`) using the `PillTab` component (`22px` height, full pill `var(--radius-pill)`, ghost default, `var(--surface-2)` hover, `var(--surface)` + `var(--border-thin)` active, close `×` icon revealed on hover/focus).
       2. **`+` (`tab-add`)** (`22 × 22` circular `IconButton`, `tabler:plus`): clicking **`+`** opens/displays `RightSidebar` (the launcher with Search/URL, Quick Actions, and Background Tasks) in the right pane while keeping all existing open tabs in `TB Tabs` (1:1 with `right-sidebar-new-tab`!). Clicking `+` highlights it with the active `$surface` + `$border-thin` circular pill state while the launcher is showing.
       3. **`Right-toggle`** (`24 × 24`, flipped `SidebarSimpleGlyph` size `18`) to collapse/expand the right pane.
     - **`<WindowControls />`** sits at the far right end inside `<header className="titlebar">` (Tauri desktop only; renders `null` in plain web browser).
   - **Remove** the duplicate `left-toggle` button that currently sits in `titlebar__right` (`components/shell/Titlebar.tsx` lines 99–108). It was removed in Aurer.

2. **Left Sidebar (`components/shell/LeftSidebar.tsx` + `app/styles/layout.css`):**
   - Width `232px`, padding `var(--space-sm)` (`8px`), right border `var(--border-thin) solid var(--border)`.
   - **Top Nav (EXACTLY 4 items, in this exact order — NO others):**
     1. `New Conversation` (`tabler:edit`, no count, active on the default New Conversation canvas)
     2. `Architecture` (`tabler:sitemap`)
     3. `Memory` (`tabler:brain`)
     4. `Audit Log` (`tabler:history`, live total count from `hub.auditList`)
   - **Projects Section (below top nav, `padding-top: var(--space-md)`):**
     - Header `"Projects"` + `adjustments` icon (can toggle workspace selector / project filter popover so users with multiple workspaces can still switch/create workspaces cleanly without adding unapproved sidebar sections!).
     - Expandable project rows (`folder` when collapsed, `folder-filled` when active/expanded) from live `useHubWorkspace().projects`.
     - Active/expanded project row shows hover/active actions on the right: `dots-vertical` (`ProjectMenu` trigger) and `plus` (starts a new conversation / new project action).
     - **Group Chat sessions live directly under an expanded project** as indented (`14px` indent) titled rows (`28px` active with `var(--surface-2)`, `26px` inactive, `var(--text-xs)` label, right-aligned mono relative timestamp). Clicking a titled conversation opens that project's session workspace (`Chat` / `Tasks` / `Law` / `Evidence` / `Hooks`).
   - **Footer (pinned bottom):**
     - `Settings` `NavItem` (`tabler:settings`, opens `SettingsModal`).

3. **Right Sidebar & Tabbed Right Pane (`components/shell/RightSidebar.tsx` + `components/right-pane/*`):**
   - **Behavior (EXACT match to `Hierarchy.aur`):**
     - Default state (no right-pane tab active, or after clicking `+` in `TB Right`): shows **`RightSidebar`** (`261px` default width, or `540px` when open tabs exist and `+` was clicked — matching `right-sidebar-new-tab`):
       - **Search & menu row:** borderless `Search` (`"Search or enter a URL"`, `stroke: none`, `30px` height) + `more` `IconButton` (`32 × 32`, `dots-vertical`).
       - **Quick Actions (6 `NavItem` rows, `28px` height, `0 var(--space-sm)` padding):**
         1. `Review` (`tabler:files`)
         2. `Open File` (`tabler:file`)
         3. `Terminal` (`tabler:terminal-2`)
         4. `Browser` (`tabler:world`)
         5. `Side Question` (`tabler:message-plus`)
         6. `Plugins` (`tabler:puzzle`, with `showDisclosure`)
       - **Background Tasks section** (`border-top: var(--border-thin) solid var(--border)`):
         - Heading `"Background Tasks"` + pending count `StatusBadge` (live count of active leases / running tasks / open escalations — `0` when empty).
         - Recent task rows (`NavItem` wrapping label, `tabler:terminal-2`) + ghost `Button` `"See all"`.
     - **When any Quick Action item is clicked (or a file/review/task is opened):**
       - It opens as a **`PillTab`** in `TB Right` and **replaces `RightSidebar` in the right pane (`540px` wide)** — the center main page stays open on the left!
       - Closing a tab via its hover `×` button removes the tab and switches to the adjacent open tab (or back to `RightSidebar` if no tabs remain).
       - Clicking **`+`** in `TB Right` shows `RightSidebar` again in the right pane while keeping existing tabs open in `TB Right`.
     - **Right-pane border & flush-margin rule (EXACT match to `Hierarchy.aur`):**
       - The outer right-pane container has `border-left: var(--border-thin) solid var(--border)` and **zero** left padding (`padding-left: 0`).
       - Every direct internal section inside the right pane (`*-bar`, content body, `agent-control-strip`, footer/composer dock) has **`margin-left: 0.6px` (`var(--border-thin)`)** so it sits completely flush against the left hairline without covering it.
       - **No per-section horizontal borders** inside the right pane below the `30px` top/breadcrumb bar (no footer top borders, no composer-dock top border, no `inline-diff` bottom border, no `agent-control-strip` / `app-preview-head` borders). Only the `30px` top/breadcrumb bar keeps its bottom `var(--border-thin)` hairline flush with `chat-head` / `Session-bar`.

---

## 3. Mandatory Removals (Clean Up Everything Removed in Aurer)

You **MUST** remove these deprecated items and dead UI paths:

1. **From `LeftSidebar.tsx`:**
   - Remove **`Overview`** from top nav.
   - Remove **`Group Chat`** from top nav (Group Chat is now accessed by selecting a titled conversation under an open project).
   - Remove **`Review Queue`**, **`Evidence Vault`**, **`Skills & Hooks`**, **`Escalations`**, and **`Agents & Tokens`** from `LeftSidebar`'s top nav:
     - `Review` → lives in `RightSidebar` Quick Actions & Right Pane `Review` tab.
     - `Tasks`, `Law`, `Evidence`, `Hooks` → live in the Session workspace `InnerSidebar` (`Chat`, `Tasks`, `Law`, `Evidence`, `Hooks`) and responsive `SessionNavigationCompact`.
     - `Agents & Tokens` & `Escalations` → wire cleanly into existing Settings (`Access & Security` / `Tools & Keys` / `Sessions`) and Session `Law`/`Tasks` + `Review` attention banners without keeping unapproved top-level left-nav rows. (Keep `AgentsPanel` / `EscalationsPanel` / `ReviewPolicyForm` reachable from Settings & session/review drawers so zero Phase 3 functionality is lost!)
   - Remove the separate `"Workspaces"` list block stacked above `"Projects"` in `LeftSidebar.tsx` (move workspace switching/creation to the `"Projects"` header `adjustments` popover and the `New Conversation` host/workspace `Select` bar, plus first-run onboarding inside `New Conversation` when zero workspaces exist).
2. **From `RightSidebar.tsx`:**
   - Remove the old `WORKSPACE_NAV` duplicate list (`Overview`, `Review Queue`, `Evidence Vault`, `Skills & Hooks`, `Escalations`, `Agents & Tokens`, `Group Chat`, `Audit Log`) and the duplicate `Settings` footer item (Settings lives only in `LeftSidebar` footer per `Hierarchy.aur`).
3. **From `Titlebar.tsx`:**
   - Remove the duplicate `left-toggle` button inside `titlebar__right`.
   - Remove the old `33px` / `35px` height; standardize on `30px`.
4. **From `GroupChatPage.tsx` & `InnerSidebar.tsx`:**
   - Replace the old hardcoded flat chat transcript (`ChatMessage` with fake `"evidence-142.png"` / `"lease-test.log"` / `"Good. T-142 is back in review..."`) and old `35px` `chat-head`.
   - Consolidate routing so navigating between `New Conversation` (`/`), Session tabs (`Chat`, `Tasks`, `Law`, `Evidence`, `Hooks`), `Audit Log`, `Architecture`, `Memory`, and Right-Pane tabs (`Review`, `Open File`, `Terminal`, `Browser`, `Side Question`, `Plugins`) happens smoothly inside one unified desktop shell (keep `/group-chat` route working or delegating to the unified shell so nothing breaks links or static export).
5. **From CSS & inline styles:**
   - Remove unused CSS rules left behind by removed layouts.
   - Remove ad-hoc inline `style={{ ... }}` layout hacks that bypass `app/styles/*.css` and `components/ui/*`.

---

## 4. Complete Component Kit Inventory (`components/ui/*`)

Inspect each component in `Hierarchy.aur` via `read_nodes` + `screenshot`, then **create missing components** and **sync existing ones** 1:1:

### 4.1 New Kit Components to Create
1. `components/ui/PillTab.tsx` (`components.Pill-tab`):
   - Props: `icon: TablerIconName`, `label: string`, `active?: boolean`, `onSelect?: () => void`, `onClose?: () => void`, `closable?: boolean`.
   - Exact geometry: `22px` height, `border-radius: var(--radius-pill)`, `gap: 6px`, `padding: 0 10px`, `font-size: var(--text-xs)`.
   - States: default (transparent, `--ink-muted`), hover (`--surface-2`, `--ink`, close `×` visible), active (`--surface`, `--border-thin solid var(--border)`, `--ink` medium), active-hover (close `×` visible). Close button must `stopPropagation()` and have accessible `aria-label="Close <label>"`.
2. `components/ui/ReviewFileRow.tsx` (`components.Review-file-row`):
   - Props: `icon: TablerIconName`, `iconTone?: "muted" | "info" | "warning" | "danger"`, `fileName: string`, `directory: string`, `additions?: number`, `deletions?: number`, `expanded?: boolean`, `onClick?: () => void`.
   - Exact geometry: `36px` height, `padding: 0 12px`, `gap: 8px`, bottom `var(--border-thin) solid var(--border)`, mono path (`--ink-soft`), mono `+N` (`--success`) / `-M` (`--danger`), rotating chevron (`chevron-right` / `chevron-down`).
3. `components/session/SessionBar.tsx` (`components.Session-bar`):
   - `30px` height, `var(--bg-glass-7)` with `backdrop-filter: blur(16px)`, bottom `var(--border-thin) solid var(--border)`.
   - Breadcrumb identity (`folder` icon + project name + `chevron-right` + session title) on left; `24 × 24` search `IconButton` + `22px` secondary `Button` (`Pause agents` / action) on right.
4. `components/session/SessionNavigationCompact.tsx` (`components.Session-navigation-compact`):
   - Horizontal compact tab bar (`Chat`, `Tasks`, `Law`, `Evidence`, `Hooks`) shown on tablet/mobile (`<= 1024px`) when `InnerLeftSidebar` hides.
5. `components/session/SessionPrimitives.tsx` (or separate files per component):
   - `SessionPageHeading` (`components.Session-page-heading`)
   - `SessionMetric` (`components.Session-metric`)
   - `SessionRecord` (`components.Session-record`: `default` / `selected`)
   - `SessionDetailHeading` (`components.Session-detail-heading`)
   - `ActivityRunRow` (`components.Activity-run-row`)
   - `ListToolbar` (`components.List-toolbar`: `Search` + filter `Button`)
   - `BoardTaskCard` (`components.Board-task-card`)
   - `HookFlowRow` (`components.Hook-flow-row`: icon + title + mono trigger + `Switch`)
   - `ArtifactIndexRow` (`components.Artifact-index-row`: icon tile + filename/meta + task id + status dot/label)

### 4.2 Existing Kit Components to Verify & Sync 1:1
Read each in Aurer and align CSS/props:
- `ChatMessage.tsx` (`components.Chatmessage`): **major upgrade** — support `role="human"` (soft `$accent-soft` bar with avatar, name, timestamp, body) AND `role="agent"` (card with independently collapsible **Chat** accordion and **Workflow** accordion containing steps + `Attachment` artifacts + status `StatusBadge`!).
- `NavItem.tsx`: already synced (`28px`, `8px` pad, `12px` text, `14px` icon); verify disabled/active/hover/count/disclosure states.
- `Select.tsx`: support optional `label` (omit/hide label when used inline in `30px` toolbars or `New Conversation` context/composer bars!) and compact `size?: "sm" | "md"` (`22px` in `30px` bars, `26px`–`28px` in composer, `30px` default) so `Select` works cleanly everywhere without hardcoded dropdown fakes.
- `Tabs.tsx`: support `size?: "sm" | "md"` (`22px` outer / `18px` inner inside `30px` right-pane bars; `30px` / `26px` default) and controlled `value` / `onChange`.
- `Breadcrumb.tsx`: support compact `size?: "sm" | "md"` (`11px` / `4px` gap inside `30px` `Open File` bar; `12px` / `8px` gap default).
- `Button.tsx` & `IconButton.tsx`: verify compact sizes (`22px`, `24px`, `26px`, `28px`, `30px`, `35px`), `radius="pill" | "sm" | "card"`, and all 4 tones (`primary`, `secondary`, `ghost`, `danger`).
- `Search.tsx`: verify `variant="flat"` (no border, used in `RightSidebar` and `SettingsModal`), `radius="pill" | "sm" | "card"`, custom `icon` prop (`lock` in Browser URL bar), and optional `shortcut`.
- `SettingsModal.tsx` + `app/styles/settings.css`: update `.settings-topbar` height `35px` → `30px` and close button to `24 × 24` to match `Settings-modal.content.topbar`.
- `Icon.tsx`: add every Tabler icon used across `Hierarchy.aur` (`edit`, `files`, `file`, `file-code`, `file-diff`, `terminal-2`, `world`, `message-plus`, `puzzle`, `braces`, `photo`, `arrow-left`, `arrow-right`, `arrow-up`, `camera`, `code`, `external-link`, `layout-columns`, `player-stop`, `list-details`, `list-tree`, `brand-github`, `database`, `paperclip`, `git-compare`, `git-branch`, `device-desktop`, `clipboard-list`, `clock`, `flag`, `eye`, etc.).

---

## 5. Exact Page-by-Page Build Plan (Work Packages)

Execute in this order, verifying `read_nodes` + `screenshot` from Aurer MCP before each work package:

### UI-1: Tokens, Icons, & Kit Primitives
- Sync `app/styles/tokens.css` with all 50 variables in `Hierarchy.aur`.
- Update `components/ui/Icon.tsx` with all needed Tabler icons.
- Create `PillTab`, `ReviewFileRow`, `SessionBar`, `SessionNavigationCompact`, `SessionPageHeading`, `SessionMetric`, `SessionRecord`, `SessionDetailHeading`, `ActivityRunRow`, `ListToolbar`, `BoardTaskCard`, `HookFlowRow`, `ArtifactIndexRow`.
- Upgrade `ChatMessage` (human + independent Chat/Workflow collapsible agent cards), `Select` (inline/label-less + compact heights), `Tabs` (compact + controlled), `Breadcrumb` (compact), `Search` (custom icon + pill radius), and `SettingsModal` (`30px` topbar).

### UI-2: App Shell — `Titlebar`, `LeftSidebar`, `RightSidebar` & Tabbed Right Pane State
- Implement desktop shell state (workspace/project/session navigation + right-pane tab manager: `tabs[]`, `activeTabId`, `showLauncher`, `rightOpen`, `leftOpen`, `innerOpen`, `selectedTaskId`).
- Rebuild `Titlebar.tsx` to `30px` height with `TB Left`, conditional `stage-phase`, `TB Right` (`PillTab` strip + `+` launcher button + `right-toggle`, dynamically aligned to `RightSidebar` `261px` or open `RightPane` `540px`), and `<WindowControls />`.
- Rebuild `LeftSidebar.tsx` to exact 4-item top nav (`New Conversation`, `Architecture`, `Memory`, `Audit Log`) + `Projects` tree with titled sessions under expanded projects + `Settings` footer. Remove `Overview` and `Group Chat` from top nav.
- Rebuild `RightSidebar.tsx` to exact Aurer design (borderless `Search`, `more`, 6 Quick Actions `Review..Plugins`, `Background Tasks` section).
- Implement `RightPane.tsx` container (`540px`, `border-left: var(--border-thin) solid var(--border)`, `padding-left: 0`, `margin-left: var(--border-thin)` on every direct child section, `30px` top bar with bottom hairline only — zero per-section borders below it).

### UI-3: Center Pages — `New Conversation` (`dashboard`) & Session Workspace (`Chat`, `Tasks`, `Law`, `Evidence`, `Hooks`)
- **`New Conversation` (`dashboard` in `Hierarchy.aur`):**
  - Centered `$brand-ink` / `$brand-sun` emblem tile (`52 × 52`) + greeting + mono workspace/project/branch readout.
  - Grounded composer dock (`max-width: 680px`):
    - Context strip: `Select` (workspace/computer), `Select` (project), `Select` (branch) + `StatusBadge` (`N agents ready` from live `hub.agentList()`).
    - Elevated `Composer Card`: prompt textarea, bottom bar with `+` `IconButton`, model `Select`, review policy `Select` (reflecting effective policy), and solid `arrow-up` send `IconButton`.
    - Quick hint `Tag` row.
  - First-run state: if `workspaces.length === 0` or `projects.length === 0`, cleanly surface the create workspace / create project onboarding flow inside this center canvas using kit `Input` + `Button` + `EmptyState` (no raw inline styles).
- **`Group Chat` (`group-chat` in `Hierarchy.aur`):**
  - `30px` `chat-head` + `InnerSidebar` (`Chat`, `Tasks`, `Law`, `Evidence`, `Hooks`, with responsive `SessionNavigationCompact`) + thread using upgraded `ChatMessage` (Chat/Workflow accordions), `Alert` for live safety/hook blocks, and docked `ChatComposer`.
- **`Tasks` (`tasks` in `Hierarchy.aur`):**
  - `30px` `SessionBar` + `InnerSidebar` + `SessionPageHeading` + attention banner for live blocked tasks/escalations + 4-column kanban (`Queued`, `In progress`, `In review`, `Done`) using `BoardTaskCard` wired to live `hub.taskList()` + selected task footer bar that opens the task in the Right Pane `Review` / inspector!
- **`Hooks` (`hooks` in `Hierarchy.aur`):**
  - `30px` `SessionBar` + `InnerSidebar` + `SessionPageHeading` + `SessionMetric` cards + `HookFlowRow` list wired to live `hub.hooksList()`, `hub.hookToggle()`, `hub.hookCreate()`, `hub.hookWaive()`, and `ActivityRunRow` wired to `hub.hookRuns()`.
- **`Law` (`law` in `Hierarchy.aur`):**
  - `30px` `SessionBar` + `InnerSidebar` + `SessionPageHeading` + `SessionRecord` list + `SessionDetailHeading` wired to live `hub.planTree()`, `hub.planImport()`, `hub.planLock()`, `hub.stageSignOff()`, and `hub.reviewPolicyGet()`.
- **`Evidence` (`evidence` in `Hierarchy.aur`):**
  - `30px` `SessionBar` + `InnerSidebar` + `SessionPageHeading` + `ArtifactIndexRow` list + detail pane wired to live `hub.artifactsList()`, `hub.evidenceArtifactRead()`, `hub.vaultVerify()`, `hub.evidenceExport()`, and `hub.validationRuns()`.
- **`Audit Log` (Left Sidebar nav):**
  - Built using `SessionPageHeading`, `ListToolbar`, `SessionRecord` / `ActivityRunRow`, wired to live `hub.auditList()` and `hub.auditVerify()`.
- **`Architecture` & `Memory` (Left Sidebar nav):**
  - Clean Aurer-styled placeholder states using `SessionPageHeading` + `EmptyState` clearly noting upcoming phases (zero fake nodes or fake memories).

### UI-4: Right-Pane Tabbed Pages (1:1 with `Hierarchy.aur`)
Every right-pane page renders inside the `540px` Right Pane with `30px` top bar, `margin-left: 0.6px` on each section, and zero internal section borders:
1. **`Review` (`review` in `Hierarchy.aur`):**
   - `30px` `review-bar`: `Select` scope (`Review Queue` / `Task Diff`), `+N -M` mono diff stats, primary `Button` (`Approve` / `Commit`), `IconButton`s (`dots-vertical`, `search`, `list-details`).
   - File list using `ReviewFileRow` (expandable inline Shiki diff hunk with `StatusBadge` reviewer status and live approve/reject/reassign controls wired to `hub.reviewQueue()`, `hub.gitTaskDiff()`, `hub.reviewHumanDecide()`, `hub.evidenceList()`).
   - Footer readout (`N files · Vault status · branch`).
2. **`Open File` (`open-file` in `Hierarchy.aur`):**
   - `30px` `file-bar`: `Breadcrumb` + `Tabs` (`Preview` | `Raw`) + `IconButton`s (`file-diff`, `refresh`, `list-tree`).
   - Document body using `Tag`, typography tokens, `Alert`, checklist/code card (wired to `hub.evidenceArtifactRead()` when inspecting a vault artifact/diff, or honest empty state when no local FS command exists yet).
   - Footer status readout.
3. **`Terminal` (`terminal` in `Hierarchy.aur`):**
   - `30px` `terminal-bar`: `PillTab` shell tabs + `+` `IconButton`, worktree `Tag`, split/clear/stop `IconButton`s.
   - Light **`var(--bg)`** terminal output canvas (NOT dark background!) with `$info` prompts, `$ink` commands, `$ink-muted` output, `$success` status, `$brand-ink` cursor, and `$bg` status footer. Displays real Hub/verify/hook command outputs when available, or honest idle shell state until the PTY phase ships.
4. **`Browser` (`n-browser` in `Hierarchy.aur`):**
   - `30px` `browser-bar`: back/forward/reload `IconButton`s, `Search` URL bar (`lock` icon, pill radius), `Tag` (`CDP`), camera/external `IconButton`s.
   - `Agent Control Strip` (`var(--accent-soft)`, `Take Over` secondary `Button` + `Stop` danger `Button` — shown when an agent browser session is active).
   - Viewport + append-only `Browser Host Facts` card (`StatusBadge` + mono event lines) + footer status. Honest standby state until the In-App Browser phase ships.
5. **`Side Question` (`side-question` in `Hierarchy.aur`):**
   - `30px` `side-question-bar`: icon + title + attached task `Tag`, `Select` model picker, `Promote` secondary `Button`, clear `IconButton`.
   - Thread using `Avatar`, `$accent-soft` human prompts, bordered `$surface` answers with `Tag` citations + `ChatComposer` dock. Honest empty state until the AI Providers phase ships.
6. **`Plugins` (`plugins` in `Hierarchy.aur`):**
   - `30px` `plugins-bar`: `Search`, `Tabs` (`All` | `On` | `MCP`), `+ Install` primary `Button`.
   - Card list using `Switch` + `Tag` + status — wire the **Hierarchy Hub MCP** card directly to live `hub.mcpStatus()`, `hub.mcpStart()`, `hub.mcpStop()`! Show honest unconnected/upcoming status for non-installed plugins.

### UI-5: Responsive Behavior, Accessibility, Tests & Cleanup
- Verify `@tablet` (`<= 1024px`) and `@mobile` (`<= 640px`) breakpoints match `Hierarchy.aur` (`LeftSidebar` collapses, `InnerSidebar` swaps to `SessionNavigationCompact`, right pane adapts cleanly).
- Keyboard accessibility: tab focus rings, `Escape` closes modals/popovers, `Cmd/Ctrl+,` opens Settings, `aria-current`, `aria-expanded`, `aria-selected`, `aria-label` on all icon buttons.
- Update and add Vitest + React Testing Library tests covering:
  - `LeftSidebar` exact 4 top items (asserts `Overview` and `Group Chat` are NOT in top nav, and `New Conversation` IS first).
  - `Titlebar` + `RightSidebar` + `RightPane` tab lifecycle (clicking a Quick Action opens a `PillTab` replacing `RightSidebar`, hovering reveals close `×`, clicking `×` closes the tab, clicking `+` restores `RightSidebar` while preserving open tabs).
  - Existing `lib/hub/react/react.test.tsx` and `components/settings/ReviewPolicyForm.test.tsx` continue to pass.

---

## 6. Data Integrity & Wiring Rules (Zero Hallucinations)

| Area | Backend Status | Required Behavior |
|---|---|---|
| Workspaces & Projects (`LeftSidebar`, `New Conversation` selects, `ProjectMenu`) | **Live** (`useHubWorkspace`, `hub.workspace*`, `hub.project*`, `hub.projectReveal`) | 100% live data. No `"traderzeye"` / `"Lekkegaan"` / `"aurer"` hardcoded arrays. |
| Tasks, Plan, Stages, Law (`Tasks`, `Law`, `Titlebar` stage/phase) | **Live** (`hub.taskList`, `hub.planTree`, `hub.planImport`, `hub.planLock`, `hub.stageSignOff`) | 100% live data. Empty states when no plan is locked. |
| Review Queue, Diffs, Approvals, Policies (`Review`, `SettingsModal`) | **Live** (`hub.reviewQueue`, `hub.gitTaskDiff`, `hub.reviewHumanDecide`, `hub.reviewPolicy*`) | 100% live data. Never hardcode fake diff rows or fake `+11606 -5511` numbers. |
| Evidence Vault & Validation (`Evidence`, `Open File` artifact view) | **Live** (`hub.artifactsList`, `hub.evidenceList`, `hub.evidenceArtifactRead`, `hub.vaultVerify`, `hub.evidenceExport`, `hub.validationRuns`) | 100% live data. Redacted display preserved. |
| Hooks & Runs (`Hooks`) | **Live** (`hub.hooksList`, `hub.hookCreate`, `hub.hookUpdate`, `hub.hookToggle`, `hub.hookWaive`, `hub.hookRuns`) | 100% live data. |
| Audit Log (`Audit Log`) | **Live** (`hub.auditList`, `hub.auditVerify`) | 100% live data + real total count badge in `LeftSidebar`. |
| Agents, Tokens, Escalations, Cost, Settings, MCP (`SettingsModal`, `Plugins` Hub MCP card, `RightSidebar` Background Tasks) | **Live** (`hub.agentList`, `hub.agentToken*`, `hub.escalation*`, `hub.costMeters`, `hub.settings*`, `hub.mcpStatus/Start/Stop`, `hub.leaseActive`) | 100% live data. |
| `Group Chat` messages, `Side Question` LLM, `Architecture` canvas, `Memory`, `Terminal` PTY, `Browser` CDP, `Open File` arbitrary FS | **Future phases** (no Hub commands yet) | Render exact 1:1 Aurer layout & kit components with **honest empty/standby state** (and real Hub context like active project, branch, registered agents, and live hook/escalation alerts where available). Never invent Tauri commands or fake conversations. |

---

## 7. Verification Gates (All Must Pass Before Reporting Done)

Run from `c:\Users\tedy\Desktop\Hierarchy` (Windows PowerShell 5.1 — use `;`, not `&&`):

1. `bunx tsc --noEmit` — 0 errors.
2. `bun run lint` — 0 errors, 0 warnings.
3. `bun run test` — all Vitest tests pass (including new shell/sidebar/right-pane tests).
4. `bun run build` — static export (`next build --webpack`) succeeds cleanly with `/`, `/brand`, `/group-chat` exported and `/dev/hub` excluded.
5. **Visual 1:1 Diff Audit:**
   - Compare every built screen against Aurer MCP `screenshot` captures:
     - `Titlebar`, `SessionBar`, `chat-head`, `SettingsModal` topbar, and all 6 right-pane top bars measure exactly `30px` tall.
     - `LeftSidebar` has exactly `New Conversation`, `Architecture`, `Memory`, `Audit Log` at top (no `Overview`, no `Group Chat`), `Projects` with indented sessions, and `Settings` at bottom.
     - `RightSidebar` shows borderless `Search`, 6 Quick Actions (`Review`..`Plugins`), and `Background Tasks` (no duplicate nav, no `Settings`).
     - Opening any Right-Sidebar item replaces `RightSidebar` in the `540px` right pane, adds a `PillTab` in `TB Right` with hover `×`, keeps the main page visible on the left, shows an unbroken `0.6px` left border flush with every internal section (`margin-left: 0.6px`), and has zero internal section borders below the `30px` bar. Clicking `+` in `TB Right` restores `RightSidebar` while keeping open tabs intact.
     - `Terminal` uses `var(--bg)` light background.
     - Zero hardcoded hex colors or magic pixel values outside `app/styles/tokens.css` (grep check across `components/` and `app/styles/`).

---

## 8. Required Final Report Format

When finished, report concisely:
1. **Aurer MCP revision read** and list of every component/page extracted.
2. **Removed items** (exact components, nav entries, CSS blocks deleted).
3. **New & updated files** with brief descriptions.
4. **Verification outputs** (`tsc`, `lint`, `vitest`, `next build --webpack`, and visual/hardcode grep audit).
5. **Any design gaps or Hub-API gaps** encountered (stated plainly — never worked around with fake data).
