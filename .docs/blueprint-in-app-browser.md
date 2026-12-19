# Blueprint — Hierarchy In-App Browser & Agentic Browser-Use System

> **Build-ready specification for agentic research, live UI testing, visual evidence capture, and human-in-the-loop browsing inside Hierarchy (Tauri 2 + Rust Hub + React 19).**
>
> **Provenance & Research Synthesis:**
> 1. **Base schematics ported & evolved from `aurer-studio/aurer`** (`src-tauri/src/browser.rs`, `src-tauri/src/ai_browser.rs`, `src-tauri/capabilities/ai-browser.json`, `.docs/studio/ai-browser-search-todo.md`, `components/studio/browser/*`).
> 2. **Agentic browser-use, subagent isolation, host-verified facts, and actuation security modeled on Google Antigravity's built-in browser & browser subagent architecture** (`antigravity.google/docs/ide/browser.md`, `antigravity.google/docs/permissions.md`, CDP / Accessibility Tree / Browser Actuation Rules / `BROWSER_HOST_FACTS`).

---

## 0. Ground Rules for Building Agents

1. **Read first:** `AGENTS.md`, `.docs/hierarchy.md` (§3, §4 III, §7, §10), `.docs/decisions.md`, `.docs/ui-contract.md`, and `.docs/build-prompt-phase-3.md` (especially Evidence Vault D17 and Hook Engine).
2. **One Hub code path:** Every browser action invoked by an agent via MCP (`src-tauri/hub/src/mcp/tools.rs`) and every human control invoked via Tauri IPC calls the **same** `hierarchy_hub::browser` service layer, emits events on `hub://event`, and writes to the hash-chained `audit_log`.
3. **Never weaken security boundaries:**
   - Never run untrusted external web pages inside the privileged `"main"` capability scope.
   - Never expose Hub DB, Keychain, or filesystem commands to browser webviews.
   - Never allow agents to bypass CAPTCHAs, identity-provider logins, payment pages, or origin-denial prompts.
   - Never allow external web content (or browser subagent prose) to forge `BrowserHostFacts` or Evidence Vault records.
4. **Verify crate APIs against current docs** (`chromiumoxide`, `dom_smoothie`, `tauri` v2 `WebviewBuilder` / `Channel`) before coding. Never edit applied migrations; add the next numbered migration. Follow `.githooks/commit-msg` (no AI attribution lines).

---

## 1. What Aurer's Base Schematics Give Us — And What Is Missing

### 1.1 Reuse Directly from `aurer-studio` (Base Schematics)
Aurer Studio already solved the hardest Tauri 2 native child-webview & zero-key web-research problems cleanly:

| Capability from Aurer | Reference Pattern | Role in Hierarchy |
| :--- | :--- | :--- |
| **Strict Tauri 2 Capability Isolation** | Narrow `capabilities/default.json` from `"windows": ["main"]` → `"webviews": ["main"]`; add dedicated `capabilities/ai-browser.json` scoped strictly to `"webviews": ["ai-research"]` allowing **only** one nonce-checked report command (`plugin:ai-browser\|browser_ai_report`). Prevents CVE-2026-40501-class IPC leakage. | **Mandatory foundation (WP B1)** |
| **Hidden Research Child Webview** | Dedicated `ai-research` hidden child webview (`1280×900`), `async` Tauri commands (avoids Windows WebView2 main-thread `add_child` deadlock!), `tokio::sync::Mutex` queue, generation-based cancellation, 7-min TTL cache (64 entries). | **Engine 1 — Research Layer** |
| **CSP-Proof Nonce Extraction** | `eval_extract`: 32-byte CSPRNG hex `nonce` + `tokio::sync::oneshot` channel via inlined plugin command. Works on strict-CSP sites where `fetch("http://127.0.0.1:...")` is blocked; cannot be spoofed or replayed by page JS. | **Research extraction bridge** |
| **Zero-Key Multi-Engine Search** | `DuckDuckGo → Bing → Brave` automatic fallback chain, ad stripping, redirect unwrapping (`/l/?uddg=`, Bing base64url `/ck/a`), `__isChallenge()` CAPTCHA/interstitial detection. | **`browser_web_search` MCP tool** |
| **Rust Readability (`dom_smoothie`)** | Extract rendered HTML → parse clean article in Rust via `dom_smoothie`, strict char budget (default 8,000 / max 24,000 chars), public-IP + DNS-resolution SSRF guard. | **`browser_read_page` MCP tool** |
| **Human In-App Browser Panel** | `inapp-browser` child webview, URL normalization, Back/Forward/Reload, Device presets (`desktop 1440`, `tablet 768`, `mobile 390`), `ResizeObserver` + scroll-clamping + `MutationObserver` overlay occlusion detection. | **Human browsing & local preview** |

### 1.2 What Aurer Does NOT Have (The Browser-Use Gap)
Aurer's `ai-browser` is **strictly read-only web/image search**. It cannot act as an interactive testing or automation browser because native child-webview JS injection hits five hard limits:
1. **Untrusted synthetic events:** `el.click()` / `dispatchEvent` sets `event.isTrusted === false`, breaking native `<select>`, `<dialog>`, file pickers, focus rings, popups, and security-sensitive handlers.
2. **No cross-platform native screenshots:** `tauri::Webview` has no unified screenshot API (HTML-to-canvas hacks fail on CORS/WebGL/Canvas/Shadow DOM).
3. **No Accessibility (AX) Tree or real DevTools telemetry:** Injected JS cannot pull `Accessibility.getFullAXTree`, intercept subresource 404s/500s/CORS errors, capture uncaught worker errors, or throttle network/CPU.
4. **HWND Z-Order Occlusion:** Native OS child webviews float above HTML/CSS — you **cannot** render an animated agent cursor, Set-of-Mark `[12]` element overlays, click ripples, or a floating "Stop / Take Over" bar on top of a native child webview.
5. **No multi-tab parallel sessions, file uploads, session recordings, or localhost dev-server testing** (Aurer hard-blocks `localhost` across the board).

---

## 2. How Google Antigravity Built Its Browser — Lessons Adopted

Research into Google Antigravity's browser architecture reveals seven design invariants that make agentic browsing fast, trustworthy, and safe. Hierarchy adopts all seven, adapted for our **local-first Tauri 2 + Rust Hub + SQLCipher** stack:

1. **Dedicated Browser Subagent (Context & Model Isolation):**
   The main coding agent (Leader or Worker) never dumps raw DOM snapshots or multi-step click traces into its primary context window. Instead, it delegates browser goals (with an explicit completion condition) to a **Browser Subagent** running on a fast, cheap vision-capable model (Hierarchy's `browser_subagent` auxiliary tier) in an isolated context window. Idle sessions stay alive at **zero token cost** so follow-ups resume in the same tab without losing state.
2. **Dual Execution Modes (Zero-Setup Built-In + CDP Deep Control):**
   Antigravity provides both a side-panel built-in browser (parallel tabs, live cursor, 1-click screenshots, 1-click **Stop / Take Over**) and local Chrome/Chromium CDP control (`--user-data-dir` isolated profile + `--remote-debugging-port`, or attaching to an active Chrome instance via `chrome://inspect/#remote-debugging`).
3. **Accessibility Tree First + Visual Screenshots Second:**
   Raw HTML destroys context budgets. Agents perceive pages primarily via the browser's **Accessibility (AX) Tree** (`Accessibility.getFullAXTree`) compacted into deterministic short element refs (`@e1`, `@e2`, …) — reducing token usage by **90–95%** — paired with optional **Set-of-Mark (SoM)** viewport screenshots only when spatial/visual verification is needed.
4. **Batch Step Execution:**
   Repetitive UI work (checking 20 items, filling multi-field forms) executes via structured action batches (`browser_batch`) rather than one LLM round-trip per click.
5. **Host-Verified Facts (`BrowserHostFacts`) — Never Trust Subagent Prose:**
   Malicious web pages can prompt-inject a browser subagent into claiming *"tests passed"* or *"I never visited evil.com"*. The **Rust Hub Host** independently tracks and cryptographically binds a `BrowserHostFacts` record for every session turn: exact step-end origins visited, origins blocked, origins declined by the user, console/page errors, failed network requests, and Evidence Vault screenshot IDs + SHA-256 checksums. Hierarchy's Phase 3 **Evidence Validator** and **Reviewers** verify against `BrowserHostFacts`, never unverified subagent text.
6. **Three-Tier Browser Actuation Rules (`Deny > Ask > Allow`):**
   Separate policy primitives for `read_url` (passive research), `execute_url` (interactive actuation), and `download_url` (file downloads). Unapproved origins pause execution and open an interactive prompt in Hierarchy's UI: **Allow once (this task)** · **Allow origin for this session** · **Always allow origin** · **Deny**.
7. **Non-Negotiable Hard Blocks & Sensitive Surface Redaction:**
   Even in autonomous/auto-approve presets:
   - **Identity Providers** (`accounts.google.com`, `login.microsoftonline.com`, `appleid.apple.com`, `*.okta.com`, `*.auth0.com`, etc.) → `BLOCKED / AUTH_REQUIRED` → human signs in manually via Take Over, then agent resumes.
   - **Payment Processors** (`checkout.stripe.com`, `paypal.com`, `adyen.com`, `braintree`, `pay.google.com`, etc.) → `BLOCKED / PAYMENT_REQUIRED` → human completes payment.
   - **CAPTCHAs & Anti-Bot Gates** (reCAPTCHA, hCaptcha, Cloudflare Turnstile, Altcha) → `BLOCKED / CAPTCHA_REQUIRED` → never solve, wait out, or bypass.
   - **Masking & Stripping:** `input[type="password"]`, credit-card inputs (`autocomplete="cc-*"`), unapproved cross-origin iframes, cookies, `Authorization` headers, and OAuth/JWT tokens are redacted from AX snapshots, network diagnostics, and masked out of screenshots **before** leaving the Rust Host.

---

## 3. Target Architecture: Dual-Engine Hybrid Behind One Hub Governance Layer

```text
┌─────────────────────────────────────────────────────────────────────────────┐
│ AGENTS (External MCP Clients + Built-in Hierarchy Workers / Browser Subagent)│
│  Tools: browser_web_search · browser_read_page · browser_image_search       │
│         browser_open_session · browser_navigate · browser_snapshot          │
│         browser_act · browser_batch · browser_screenshot · browser_diag     │
│         browser_upload_stage · browser_close_session                        │
└────────────────────────────────────┬────────────────────────────────────────┘
                                     │ MCP (Loopback HTTP / stdio) or Hub Rust API
┌────────────────────────────────────▼────────────────────────────────────────┐
│ HIERARCHY HUB — BROWSER GOVERNANCE ENGINE (src-tauri/hub/src/browser/)      │
│                                                                             │
│  ┌──────────────────────┐  ┌─────────────────────┐  ┌────────────────────┐ │
│  │ Policy & Actuation   │  │ Host Facts Recorder │  │ Sandbox & Vault    │ │
│  │ Gate (policy.rs)     │  │ (host_facts.rs)     │  │ (sandbox.rs)       │ │
│  │ • Deny > Ask > Allow │  │ • Step-end origins  │  │ • AppData/sandbox/ │ │
│  │ • Split SSRF policy: │  │ • Blocked/declined  │  │   uploads/ (wiped) │ │
│  │   public vs dev-port │  │ • Console/net errs  │  │   downloads/ (safe)│ │
│  │ • Auth/Pay/CAPTCHA   │  │ • Screenshot SHA256 │  │   recordings/      │ │
│  │   hard blocks        │  │ → Audit + Evidence  │  │ → Evidence Vault   │ │
│  │ • Hub MCP port block │  │   Validator (P3)    │  │   (AES-256-GCM)    │ │
│  └──────────┬───────────┘  └──────────┬──────────┘  └─────────┬──────────┘ │
│             └─────────────────────────┼───────────────────────┘            │
│                                       ▼                                    │
│                     ┌───────────────────────────────────┐                  │
│                     │  Unified `BrowserEngine` Trait    │                  │
│                     │  + `BrowserSessionManager`        │                  │
│                     │  (Parallel tabs, TTL, idle reuse, │                  │
│                     │   human takeover lock, telemetry) │                  │
│                     └───────────┬────────────┬──────────┘                  │
└─────────────────────────────────┼────────────┼─────────────────────────────┘
                                  │            │
         ┌────────────────────────▼──┐      ┌──▼─────────────────────────────┐
         │ ENGINE 1: NATIVE WEBVIEW  │      │ ENGINE 2: CDP AUTOMATION ENGINE│
         │ (Aurer Base Schematics)   │      │ (`chromiumoxide` / Rust CDP)   │
         │                           │      │                                │
         │ • Hidden `ai-research`    │      │ • Auto-discovered local Chrome │
         │   child webview (1280×900)│      │   / Edge / Chromium (isolated  │
         │ • Zero-key Search:        │      │   `--user-data-dir` + ephemeral│
         │   DDG → Bing → Brave      │      │   `--remote-debugging-port=0`) │
         │ • `dom_smoothie` Reader   │      │ • Optional user-attached Chrome│
         │ • Stock Image Search      │      │   (`--remote-debugging-port`)  │
         │ • Human `inapp-browser`   │      │ • `Accessibility.getFullAXTree`│
         │   child webview           │      │   → compact `@eN` refs + rects │
         │ • Strict Tauri Capability │      │ • Native `Input.dispatch*`     │
         │   Isolation (`nonce` IPC) │      │   (`isTrusted === true`)       │
         └───────────────────────────┘      │ • `Page.captureScreenshot` PNG │
                                            │ • `Page.startScreencast` (JPEG │
                                            │   frames → Tauri IPC Channel)  │
                                            │ • Console + Network listeners  │
                                            │   (headers/cookies redacted!)  │
                                            │ • `DOM.setFileInputFiles`      │
                                            │ • Frame/WebM session recorder  │
                                            └────────────────┬───────────────┘
                                                             │ Tauri IPC Channel (15-30 fps)
┌────────────────────────────────────────────────────────────▼───────────────┐
│ HIERARCHY UI — IN-APP BROWSER PANEL (components/browser/)                  │
│  • Dual Viewport: Native Webview (human browsing) OR Live CDP `<canvas>`   │
│  • Zero HWND Z-index bugs on CDP view: overlays render cleanly in React!   │
│    - Animated agent cursor + click ripples + Set-of-Mark `[12]` labels     │
│    - Floating "Agent Controlling · [Stop / Take Over]" banner              │
│    - Interactive Permission Prompt overlay ("Allow executing on URL?")     │
│    - Human Takeover: forwards mouse/keyboard/wheel directly to CDP Input!  │
│  • Parallel Tab Strip (1 tab per agent session + user tabs)                │
│  • DevTools Drawer (Console, Redacted Network, AX Tree, Host Facts)        │
│  • 1-Click "Attach Screenshot to Task Evidence" / "Quote to Group Chat"    │
└────────────────────────────────────────────────────────────────────────────┘
```

### Why This Dual-Engine Hybrid Wins on Every OS (Windows, macOS, Linux)
1. **Zero-setup Research works immediately** with zero external binaries — using Tauri's native OS webview (`WebView2` / `WKWebView` / `WebKitGTK`) exactly like Aurer Studio.
2. **Full Interactive Browser-Use works identically across Windows, macOS, and Linux** via Rust-native CDP (`chromiumoxide`) talking to any installed Chromium-based browser (Edge is pre-installed on every Windows 10/11 machine; Chrome/Chromium/Brave/Arc are auto-detected on macOS/Linux, with an explicit one-click "Install Chromium for Testing" download helper if none is found — NEVER silently downloading binaries without user consent!).
3. **No HWND z-index fighting during agent control:** Streaming CDP `Page.startScreencast` frames (JPEG quality 75–80, backpressured via `Page.screencastFrameAck`) over a Tauri v2 `Channel` into a React `<canvas>` means:
   - Live animated agent cursor, element highlight boxes, Set-of-Mark tags, permission popups, and Hierarchy's modals/dropdowns layer flawlessly at 60fps CSS compositing!
   - When the human clicks **Take Over** (or pauses for login/payment/CAPTCHA), pointer/wheel/key events on the `<canvas>` forward cleanly to CDP `Input.dispatchMouseEvent` / `Input.dispatchKeyEvent`, **and** a **"Pop out in native window"** button is available for flows requiring OS passkeys/native autofill.

---

## 4. Deep-Dive Technical Specifications

### 4.1 Security & URL Policy (`src-tauri/hub/src/browser/policy.rs`)

Split the URL policy into **two distinct surfaces** — solving Aurer's localhost gap without reopening SSRF!

| Target | `read_url` (Research: `web_search`, `read_page`, `image_search`) | `execute_url` (Interactive `browser_use`) |
| :--- | :--- | :--- |
| Public `https://` / `http://` | Allowed (unless in Denylist); DNS checked for non-public IPs | Evaluated by **Actuation Rules (`Deny > Ask > Allow`)**; unapproved triggers UI prompt |
| **Project-bound loopback** (`http://localhost:<port>`, `http://127.0.0.1:<port>`) | **BLOCKED** (SSRF prevention) | **Allowed** *only* for ports explicitly registered on the active project (`projects.dev_ports_json`, e.g., `[3000, 5173, 8080]`) or approved once by human |
| **Hierarchy's own Hub MCP port** (`127.0.0.1:<mcp_port>`) | **HARD BLOCKED** | **HARD BLOCKED** (never overridable — prevents webpage-driven SSRF into Hub MCP!) |
| Private LAN (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `fc00::/7`) | **HARD BLOCKED** | **HARD BLOCKED** (unless human adds explicit LAN allow rule; never auto-allowed) |
| Cloud Metadata (`169.254.169.254`, `metadata.google.internal`, `fd00:ec2::254`) | **HARD BLOCKED** | **HARD BLOCKED** (never overridable) |
| Non-HTTP schemes (`file:`, `javascript:`, `chrome:`, `edge:`, `tauri:`, `about:` except `about:blank`) | **HARD BLOCKED** | **HARD BLOCKED** (never overridable) |
| **Protected Auth / IdP Hosts** (`accounts.google.com`, `login.microsoftonline.com`, `appleid.apple.com`, `*.okta.com`, `*.auth0.com`, `github.com/login`, etc.) | **BLOCKED** | **HARD BLOCKED from actuation** → emits `BLOCKED / AUTH_REQUIRED` → pauses for human Take Over |
| **Protected Payment Hosts** (`checkout.stripe.com`, `*.paypal.com`, `*.adyen.com`, `*.braintreegateway.com`, `pay.google.com`, etc.) | **BLOCKED** | **HARD BLOCKED from actuation** → emits `BLOCKED / PAYMENT_REQUIRED` → pauses for human Take Over |
| **CAPTCHA / Anti-Bot Gates** (DOM + title + iframe signatures: Turnstile, reCAPTCHA, hCaptcha, Altcha, PerimeterX) | Fallback to next engine / report block | **HARD BLOCKED** → emits `BLOCKED / CAPTCHA_REQUIRED` → pauses for human or returns blocked |

#### Browser Actuation Rule Storage & Resolution
- Evaluated in strict order: **Hard Blocks → `Deny` → `Ask` → `Allow`** across scopes (`global` → `workspace` → `project` → `session` → `task_once`).
- When an agent calls `browser_navigate` (or a click triggers a cross-origin redirect!) to an origin with no `Allow` rule:
  1. CDP `Fetch.enable` / `Page.setInterceptFileChooserDialog` / navigation interception pauses the navigation **before** the page loads or executes actions.
  2. Hub emits `browser.permission_required` on `hub://event` with `{ request_id, session_id, agent_id, task_id, action: "execute_url" | "download_url" | "upload_file", origin, url }`.
  3. UI presents the permission card: **Allow once (this task)** · **Allow origin in this session** · **Always allow origin** · **Deny** (+ optional note).
  4. Waiter blocks up to configurable timeout (default 120s); timeout or Deny returns `browser.origin_denied` and records the decline in `BrowserHostFacts` + `audit_log`.
- **Download Guard (`download_url`):**
  - Default `Ask` per origin; `data:` and `blob:` downloads **always** require one-time human approval.
  - Hard-blocked extensions (never downloaded in agent tabs): `.exe`, `.msi`, `.com`, `.scr`, `.dll`, `.bat`, `.cmd`, `.ps1`, `.vbs`, `.js`, `.mjs`, `.jse`, `.wsf`, `.sh`, `.dmg`, `.pkg`, `.app`, `.deb`, `.rpm`, `.appimage`, `.html`, `.htm`, `.xhtml`, `.svg`, `.wasm`, `.lnk`.
  - Allowed downloads land ONLY in `<AppData>/browser_sandbox/<session_id>/downloads/` with max size cap (default 50 MB) and SHA-256 checksum recorded in `BrowserHostFacts`.

### 4.2 Compact Accessibility Tree & Set-of-Mark Perception (`src-tauri/hub/src/browser/snapshot.rs`)

Instead of raw HTML, `browser_snapshot(session_id, options)` produces a **token-frugal semantic tree**:

1. **Fetch `Accessibility.getFullAXTree` + `DOM.getDocument` + `DOM.getBoxModel` (batched via CDP).**
2. **Prune noise:** Drop `ignored` nodes, empty generic containers, invisible (`display:none` / `0×0` offscreen outside scroll margin) nodes, decorative images, and duplicate static text.
3. **Mask sensitive nodes BEFORE serialization:**
   - Any node inside a cross-origin `<iframe>` whose origin is not allowed → replaced with `[redacted cross-origin iframe: <origin>]`.
   - Any `input[type="password"]` or `autocomplete` matching `cc-*` / `current-password` / `new-password` / `one-time-code` → value replaced with `"[REDACTED]"`, flagged `sensitive: true` (agent cannot read its value; typing into password fields on protected auth hosts is blocked).
4. **Assign deterministic per-snapshot refs (`@e1`, `@e2`, …)** mapped in Rust session memory to `(backend_dom_node_id, frame_id, bounding_box, role, name)`:
   ```text
   [url: http://localhost:3000/dashboard | viewport: 1280×800 | scroll: 0/1420]
   @e1  link     "Hierarchy"
   @e2  button   "New Project"
   @e3  textbox  "Search tasks" value=""
   @e4  tab      "Review Queue (3)" selected=false
   @e5  button   "Approve" disabled=true
   ... (capped at 400 interactive/semantic nodes or 12,000 chars; supports `scope_ref` to zoom into a subtree)
   ```
5. **Optional Set-of-Mark (SoM) Screenshot (`include_som_screenshot: true`):**
   - Renders clean numbered bounding-box badges (`1`, `2`, …) **in Rust on top of the captured PNG** (using `image` / `imageproc` — zero DOM mutation in the target page!), while simultaneously painting solid black redaction boxes over every masked sensitive rect (`password`, `cc-*`, unapproved cross-origin iframes) **before** encoding PNG!
   - Think about how clean that is: **page DOM is never polluted**, and **sensitive pixels are physically scrubbed in Rust before any LLM ever sees the image!**

### 4.3 Reliable Action Execution & Batching (`src-tauri/hub/src/browser/actions.rs`)

Every action uses **native CDP input dispatch** (so `event.isTrusted === true`) with automatic scroll-into-view, actionability checks (visible, enabled, hit-test not obscured), and post-action settle wait (network idle / DOM mutation settle, capped at 500ms–3000ms):

| Action | Params | Implementation |
| :--- | :--- | :--- |
| `click` | `ref` (or `x, y`), `button?`, `click_count?` | Resolve `backend_dom_node_id` → `DOM.scrollIntoViewIfNeeded` → `DOM.getContentQuads` center → `Input.dispatchMouseEvent` (move, pressed, released). Broadcasts live cursor coords `(x, y)` to UI overlay! |
| `type` / `fill` | `ref`, `text`, `clear_first?`, `press_enter?` | Focus node → optional SelectAll+Backspace → `Input.insertText` / `Input.dispatchKeyEvent`. Rejects sensitive auth/payment fields. |
| `press_key` | `key` (e.g., `Enter`, `Escape`, `Tab`, `Control+K`) | `Input.dispatchKeyEvent` (`rawKeyDown` + `keyUp`) with proper modifier bitmask. |
| `select_option` | `ref`, `value` or `label` | Selects option on `<select>` and dispatches native `input` + `change`. |
| `scroll` | `direction` (`up`/`down`/`left`/`right`), `amount_px?`, `ref?` | `Input.dispatchMouseEvent` (`mouseWheel`) at target rect or viewport center. |
| `hover` | `ref` | `Input.dispatchMouseEvent` (`mouseMoved`) to trigger tooltips/menus. |
| `wait_for` | `text?`, `selector?`, `url_contains?`, `network_idle_ms?`, `timeout_ms?` | Polls AX/DOM or waits for CDP network tracker idle (max 15s). |
| `set_input_files` | `ref`, `staged_filename` | Resolves **only** single-segment filename inside `<sandbox>/<session_id>/uploads/` (blocks `..`, symlinks, arbitrary host paths!), triggers `DOM.setFileInputFiles` after 1-time human approval unless pre-approved for task. |
| `browser_batch` | `steps: ActionStep[]` (max 25 steps), `stop_on_error: true`, `stop_on_navigation: true` | Runs multi-step form fills or list curation in one Hub turn, checking origin/CAPTCHA/auth guards between **every single step** and aborting immediately if a guard fires. |

### 4.4 Console, Network & Performance Diagnostics (`src-tauri/hub/src/browser/diagnostics.rs`)

Captured continuously per session via CDP (`Runtime.consoleAPICalled`, `Runtime.exceptionThrown`, `Log.entryAdded`, `Network.requestWillBeSent`, `Network.responseReceived`, `Network.loadingFailed`):
- **Ring buffers** (last 200 console messages, last 200 network entries) to bound memory.
- **Mandatory Redaction Pipeline (Rust-side):**
  - Strip `Cookie`, `Set-Cookie`, `Authorization`, `Proxy-Authorization`, `X-Api-Key`, `X-Auth-Token` headers.
  - Strip query params matching `(token|key|secret|auth|code|session|password|jwt|sig)`.
  - Run Phase 3's `secret_scan` regexes over console text before returning to agents.
- Exposes `browser_diagnostics(session_id, { console_levels?, failed_network_only?, clear? })` so agents testing a build immediately see React hydration errors, uncaught exceptions, 500 API responses, and CORS failures!

### 4.5 Host-Verified Provenance & Phase 3 Evidence Integration (`host_facts.rs`)

Every browser session tied to a Hierarchy `task_id` maintains an append-only **`BrowserHostFacts`** record written by the Rust Hub (never writable by agents):

```rust
pub struct BrowserHostFacts {
    pub session_id: BrowserSessionId,
    pub task_id: Option<TaskId>,
    pub attempt_id: Option<AttemptId>,
    pub agent_id: AgentId,
    pub engine: BrowserEngineKind,               // NativeWebview | CdpChromium
    pub visited_origins: Vec<VisitedOriginFact>, // step-end URL origin + timestamp + HTTP status
    pub blocked_origins: Vec<BlockedOriginFact>, // origin + reason (auth|payment|captcha|ssrf|denied)
    pub user_declined: Vec<DeclinedOriginFact>,  // origin + human note
    pub console_error_count: u32,
    pub uncaught_exception_count: u32,
    pub failed_request_count: u32,               // 4xx/5xx or net::ERR_*
    pub screenshots: Vec<VaultScreenshotFact>,   // evidence_artifact_id + sha256 + url + viewport
    pub recording_artifact_id: Option<String>,
}
```

**Integration with Phase 3 Evidence Vault & Anti-Fake Validator:**
1. When an agent calls `browser_screenshot(session_id, { full_page?, label?, attach_to_task_id? })`:
   - Rust CDP captures the real PNG (`Page.captureScreenshot`), masks sensitive rects in Rust, computes plaintext SHA-256, encrypts via AES-256-GCM (`vault-key`) straight into Phase 3's **Evidence Vault**, and inserts a `browser_host_facts` provenance link.
   - If `attach_to_task_id` is supplied (and the caller holds the valid `fencing_token` for that task!), the Hub records an `EvidenceKind::Screenshot` linked directly to that vault artifact and its verified URL + viewport + console error count!
2. **Anti-Fake Validator Upgrade:**
   - Screenshots produced by `browser_screenshot` carry `provenance: "hub_browser_verified"` + verified target URL (e.g., `http://localhost:3000/dashboard`) + `console_error_count`.
   - Tasks can declare a Phase 3 hook (`require_clean_browser_check`) requiring zero uncaught JS exceptions and zero 5xx network errors during the verified browser run!

### 4.6 Browser Sandbox & Recordings (`sandbox.rs`)

Directory layout strictly inside Hierarchy's AppData (NEVER inside the target workspace repo):
```text
<AppData>/Hierarchy/browser_sandbox/
  ├── profiles/<session_id>/     # Ephemeral isolated Chromium --user-data-dir (wiped on close)
  └── sessions/<session_id>/
       ├── uploads/              # Single-segment staged upload files (auto-wiped on cross-origin nav & session close)
       ├── downloads/            # Quarantined non-executable downloads (checksummed, size-capped)
       └── keyframes/            # Low-FPS JPEG keyframes (1–2 fps) for scrubbable session replay in Evidence Vault
```
- **Session Replay without FFmpeg bloat:** Store timestamped JPEG keyframes (captured automatically at every action + page load, max 120 frames/session, encrypted into the Evidence Vault on task completion) — rendered as a lightweight scrubbable filmstrip/player in Hierarchy's Evidence Vault & Browser Panel! Optional WebM export can be added later without requiring FFmpeg at runtime.

---

## 5. MCP Tool & Tauri Command Contract

### 5.1 MCP Tools (Exposed to Agents over Existing Loopback MCP Server)

All tools require valid agent bearer token, respect `fencing_token` when bound to a `task_id`, run off tokio worker threads where blocking, and emit `audit_log` entries:

| MCP Tool | Engine | Purpose |
| :--- | :--- | :--- |
| `browser_web_search` | Native (`ai-research`) | Zero-key search (`DuckDuckGo → Bing → Brave`), returns `{ engine, results: [{ title, url, snippet }], fallback_notes }`. |
| `browser_read_page` | Native (`ai-research`) | Public-URL `dom_smoothie` readable article extraction, capped `max_chars` (default 8,000). |
| `browser_image_search` | Native + Public API | Link-only stock image search (`Unsplash`, `Pexels`, `Pixabay`, `Openverse`, `Wikimedia`). |
| `browser_open_session` | CDP | Opens/reuses an isolated browser tab session (`task_id?`, `viewport?: desktop\|tablet\|mobile`, `dev_port?`). Returns `session_id`, `sandbox_upload_dir_hint`. Max 4 concurrent sessions per workspace (configurable). |
| `browser_navigate` | CDP | Navigates to URL after passing `policy.rs` (`Deny > Ask > Allow`, auth/payment/SSRF checks). Waits for load + returns compact URL, title, status, and challenge/auth block state if hit. |
| `browser_snapshot` | CDP | Returns compact AX Tree with `@eN` refs (`max_nodes?`, `scope_ref?`, `include_som_screenshot?`). |
| `browser_act` | CDP | Executes one trusted action (`click`, `fill`, `press_key`, `select_option`, `scroll`, `hover`, `wait_for`, `set_input_files`) and returns updated URL + brief diff/status + any triggered block. |
| `browser_batch` | CDP | Runs up to 25 actions with per-step guard checks; returns step results + stop reason. |
| `browser_screenshot` | CDP | Captures masked PNG → encrypts into Evidence Vault → returns `{ artifact_id, sha256, width, height, url }` (optionally attaches to `task_id`). |
| `browser_diagnostics` | CDP | Returns redacted console logs, uncaught exceptions, and network status table. |
| `browser_close_session` | CDP | Closes tab/session, wipes `uploads/` & ephemeral profile, finalizes `BrowserHostFacts` in DB. |

### 5.2 Tauri Commands (Human UI Control in `"main"` Webview Only)
- **Human In-App Browser (Engine 1):** `inapp_browser_open`, `inapp_browser_set_bounds`, `inapp_browser_set_visible`, `inapp_browser_reload`, `inapp_browser_close` (ported from Aurer `browser.rs`).
- **Live Agent Sessions & Screencast (Engine 2):**
  - `browser_session_list()` → active & recent sessions with status (`running` | `idle` | `waiting_permission` | `waiting_human` | `human_takeover` | `closed`)
  - `browser_session_stream(session_id, on_frame: Channel<ScreencastFrameDto>)` → streams live JPEG frames + cursor/highlight metadata to React `<canvas>`
  - `browser_session_takeover(session_id, active: bool)` → **Stop / Take Over** button: immediately pauses agent execution, locks session to human, routes UI mouse/key/wheel input (`browser_session_human_input`) straight to CDP; releasing takeover resumes the waiting agent!
  - `browser_session_popout(session_id)` → opens/focuses visible Chromium window for native passkey/autofill sign-in
  - `browser_session_close(session_id)` → force-kill an agent's browser tab
- **Permissions & Actuation Settings:**
  - `browser_permission_respond(request_id, decision: "allow_once" | "allow_session" | "allow_always" | "deny", note?)`
  - `browser_rules_list(scope, scope_ref)` / `browser_rules_upsert(...)` / `browser_rules_delete(id)`
  - `browser_runtime_detect()` → lists detected local Chrome/Edge/Chromium binaries + version + CDP availability
- **Evidence & Facts:**
  - `browser_host_facts_list(task_id | session_id)` → displays host-verified origins, errors, screenshots, and keyframe replay in Task Detail & Evidence Vault.

### 5.3 Events (`hub://event`)
Add to `HUB_EVENT_KINDS`:
`browser.research_status`, `browser.session_opened`, `browser.session_updated`, `browser.session_closed`, `browser.cursor_moved`, `browser.permission_required`, `browser.permission_resolved`, `browser.human_required` (auth/payment/CAPTCHA), `browser.takeover_changed`, `browser.host_facts_recorded`.

---

## 6. SQLite Schema Additions (Next Available Migration)

```sql
CREATE TABLE browser_actuation_rules (
  id           TEXT PRIMARY KEY,
  scope        TEXT NOT NULL CHECK (scope IN ('global','workspace','project')),
  scope_ref    TEXT NOT NULL,
  action_kind  TEXT NOT NULL CHECK (action_kind IN ('read_url','execute_url','download_url')),
  origin_glob  TEXT NOT NULL,          -- e.g. 'docs.rs', '*.github.com', 'localhost:3000'
  effect       TEXT NOT NULL CHECK (effect IN ('allow','ask','deny')),
  created_by   TEXT NOT NULL,
  created_at   INTEGER NOT NULL,
  UNIQUE (scope, scope_ref, action_kind, origin_glob)
);

CREATE TABLE browser_sessions (
  id                   TEXT PRIMARY KEY,
  workspace_id         TEXT NOT NULL REFERENCES workspaces(id),
  project_id           TEXT REFERENCES projects(id),
  task_id              TEXT REFERENCES tasks(id),
  attempt_id           TEXT,
  agent_id             TEXT,
  engine               TEXT NOT NULL CHECK (engine IN ('native_webview','cdp_chromium','cdp_attached')),
  status               TEXT NOT NULL CHECK (status IN ('running','idle','waiting_permission','waiting_human','human_takeover','closed')),
  current_url          TEXT,
  viewport_width       INTEGER NOT NULL DEFAULT 1280,
  viewport_height      INTEGER NOT NULL DEFAULT 800,
  created_at           INTEGER NOT NULL,
  last_active_at       INTEGER NOT NULL,
  closed_at            INTEGER
);

-- Append-only tamper-evident host provenance (protected by UPDATE/DELETE abort triggers like evidence/reviews!)
CREATE TABLE browser_host_facts (
  id                       TEXT PRIMARY KEY,
  session_id               TEXT NOT NULL REFERENCES browser_sessions(id),
  task_id                  TEXT REFERENCES tasks(id),
  attempt_id               TEXT,
  step_index               INTEGER NOT NULL,
  event_kind               TEXT NOT NULL CHECK (event_kind IN ('navigation','action','screenshot','blocked','permission_declined','download','session_closed')),
  origin                   TEXT,
  url_redacted             TEXT,
  status_code              INTEGER,
  block_reason             TEXT,
  vault_artifact_id        TEXT,
  vault_sha256             TEXT,
  console_error_delta      INTEGER NOT NULL DEFAULT 0,
  failed_request_delta     INTEGER NOT NULL DEFAULT 0,
  details_json             TEXT NOT NULL DEFAULT '{}',
  created_at               INTEGER NOT NULL
);
```

---

## 7. Ordered Implementation Work Packages (B1–B10)

| WP | Deliverable | Key Acceptance Tests |
| :--- | :--- | :--- |
| **B1** | **Capability Isolation & Migration:** Narrow `src-tauri/capabilities/default.json` from `"windows": ["main"]` → `"webviews": ["main"]`; add `src-tauri/capabilities/ai-browser.json` (`"webviews": ["ai-research"]`, `local: false`, only `plugin:ai-browser\|browser_ai_report`); add migration for `browser_actuation_rules`, `browser_sessions`, `browser_host_facts` (+ append-only triggers) and `projects.dev_ports_json`. | Trigger tests on `browser_host_facts`; verify untrusted webview cannot invoke any main-window Hub command; migration checksum test. |
| **B2** | **Engine 1 — Research & Human Webview (Port Aurer Schematics):** Port `browser.rs` (`inapp-browser`) and `ai_browser.rs` (`ai-research`, `dom_smoothie`, 32-byte nonce + `oneshot`, `DuckDuckGo→Bing→Brave`, stock image search, SSRF public-IP + DNS guard, 7-min TTL cache). | Unit tests for SSRF/private/IPv6-mapped/metadata blocking, DDG/Bing redirect unwrapping, `dom_smoothie` extraction, nonce replay rejection. |
| **B3** | **Policy Gate & Hard Blocks (`policy.rs`):** Implement `Deny > Ask > Allow` resolver, split loopback policy (project `dev_ports` allowed in `execute_url`, Hub MCP port **always** hard-blocked), protected Auth/IdP & Payment hostlists, CAPTCHA detector, download extension blocklist, interactive permission waiter channel (`browser.permission_required`). | Table-driven tests: `Deny` overrides `Allow`; Hub MCP port blocked even if `localhost:*` allowed; Stripe/Google Auth/Turnstile return typed `BLOCKED/*` errors; `.exe`/`.svg`/`.html` downloads blocked; cross-origin redirect triggers re-check. |
| **B4** | **Engine 2 — Managed CDP Driver (`cdp.rs`):** Auto-detect local Chrome/Edge/Chromium binary (Windows/macOS/Linux), launch isolated `--user-data-dir` + `--remote-debugging-port=0` with clean process-tree teardown on drop/exit (`kill_on_drop`), connect via `chromiumoxide`, support optional attached-Chrome mode (`--remote-debugging-port`), session pool (max 4 parallel tabs, idle TTL, crash recovery). | Integration test launching isolated headless Chromium against an ephemeral local HTTP test server (`axum`/`tiny_http`), multi-tab isolation (cookies don't leak across sessions), clean process exit. |
| **B5** | **AX Tree Snapshotter + Sensitive Masking (`snapshot.rs`):** `Accessibility.getFullAXTree` → pruned `@eN` ref map (`max_nodes`, `scope_ref`), cross-origin iframe redaction, password/CC value redaction, Rust-side Set-of-Mark badge + black-box sensitive-rect pixel masking on PNG screenshots. | Fixture HTML page with password input, `cc-number`, hidden elements, and cross-origin iframe → assert password value never appears in AX snapshot AND masked pixels are solid black in output PNG. |
| **B6** | **Trusted Actions, Batching & Sandbox (`actions.rs`, `sandbox.rs`):** Native CDP `click`/`fill`/`press_key`/`select_option`/`scroll`/`hover`/`wait_for`/`set_input_files`, `browser_batch` (max 25 steps, per-step policy checks), scoped `browser_sandbox/<session_id>/{uploads,downloads,keyframes}`, auto-wipe `uploads/` on cross-origin navigation and session exit. | Local test app E2E: form fill, `<select>`, dynamic modal click (`event.isTrusted === true` asserted by page!), file upload from `uploads/` works while `../secret` fails; cross-origin nav wipes `uploads/`. |
| **B7** | **Diagnostics, Host Facts & Phase 3 Evidence Integration (`diagnostics.rs`, `host_facts.rs`):** Redacted console/network ring buffers, append-only `browser_host_facts` recording, `browser_screenshot` direct-to-Evidence-Vault AES-256-GCM pipeline, Phase 3 Anti-Fake validator provenance check + optional `require_clean_browser_check` hook rule. | Assert `Authorization: Bearer ...` and `Cookie:` stripped from diagnostics; screenshot vault blob decrypts cleanly with matching SHA-256; task evidence referencing `browser_screenshot` passes anti-fake check while forged external claim fails. |
| **B8** | **Live Screencast & Human Takeover (`screencast.rs`):** `Page.startScreencast` with `Page.screencastFrameAck` backpressure over Tauri v2 `Channel`, live cursor coordinates emission, `browser_session_takeover` pausing agent turns and forwarding human mouse/keyboard/wheel events to CDP, plus keyframe recording to sandbox/vault. | Automated test verifying frame delivery + ack loop, takeover lock blocks agent `browser_act` with `browser.human_takeover_active` until released, human click dispatches to page. |
| **B9** | **MCP Tools, Browser Subagent Wiring & Bindings:** Register all 11 browser MCP tools on `src-tauri/hub/src/mcp/tools.rs`, wire `browser_subagent` auxiliary provider tier (from AI Provider Blueprint), regenerate `lib/hub/bindings/*.ts` (`bun run hub:bindings`), update `.docs/ui-contract.md` and `.docs/mcp-dev.md`. | Full `rmcp` client integration test: agent opens session → navigates to ephemeral localhost app → snapshots AX tree → fills & submits form → inspects console (0 errors) → captures vault screenshot → posts evidence → passes Phase 3 validation & review! |
| **B10** | **Hierarchy In-App Browser UI Panel (`components/browser/`):** Reuse Hierarchy's existing UI tokens & components (`.docs/ui-contract.md`, `components/ui/*`): Tab Strip (user + parallel agent tabs), Address Bar + Device Preset switcher, Dual Viewport (Native Webview for user tabs + Live CDP `<canvas>` with animated cursor, Set-of-Mark toggle, "Stop / Take Over" banner, interactive Permission Prompt modal), DevTools Drawer (Console, Redacted Network, AX Tree, Host Facts), and Evidence Vault keyframe filmstrip viewer. | Vitest tests for permission prompt, takeover state, URL normalization, overlay occlusion; manual `bun tauri dev` smoke test against `localhost:3000`. |

---

## 8. Explicit Non-Goals (Do NOT Build Here)
- Bundling a 150 MB Chromium binary inside the Hierarchy installer by default (use system Chrome/Edge/Chromium first, with opt-in user-confirmed download only if absent).
- CAPTCHA solving, stealth fingerprint spoofing, or anti-bot bypasses.
- Allowing agents to silently attach to or scrape cookies from the user's personal daily-driver browser profile.
- Storing downloaded executables or browser profiles inside the user's target Git repository.

---

## 9. Definition of Done
- [ ] All B1–B10 landed with unit + integration tests; `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `bunx tsc --noEmit`, `bun run lint`, `bun run build` all green.
- [ ] Zero-key `browser_web_search` and `browser_read_page` work in Tauri desktop without hijacking the human's browser tab or leaking Tauri IPC.
- [ ] An agent (via MCP) can launch a managed CDP session against a `localhost:<dev_port>` app, perceive the AX tree, execute trusted UI actions, capture a masked screenshot straight into the encrypted Evidence Vault, and pass Phase 3 review verified by tamper-proof `BrowserHostFacts`.
- [ ] Live CDP screencast renders inside Hierarchy's Browser Panel with animated cursor, 1-click **Stop / Take Over** human handoff, and interactive origin permission prompts — zero HWND z-order overlap with dialogs/menus.
- [ ] Every security negative test passes: Hub MCP port SSRF blocked, Auth/Payment/CAPTCHA hard-blocked, password/cookie/header redaction verified, untrusted webview IPC isolation verified.
