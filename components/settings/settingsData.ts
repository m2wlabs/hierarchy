import type { TablerIconName } from "@/components/ui/Icon";

export type SettingsScreenId =
  | "hierarchy"
  | "models"
  | "governance"
  | "context"
  | "workspace"
  | "preferences"
  | "hub";

export type SettingsGroupId = "command" | "system";

export type SettingsNavItem = {
  id: SettingsScreenId;
  group: SettingsGroupId;
  label: string;
  icon: TablerIconName;
};

export type SettingsNavGroup = {
  id: SettingsGroupId;
  label: string;
  items: SettingsNavItem[];
};

export type SettingsScreen = {
  id: SettingsScreenId;
  group: SettingsGroupId;
  crumb: string;
  title: string;
  description: string;
  tabs: string[];
  keywords: string[];
};

export type SettingsShortcut = {
  group: "Global" | "System Canvas" | "Conversations";
  title: string;
  description: string;
  shortcut: string;
};

export const SETTINGS_NAV_GROUPS: SettingsNavGroup[] = [
  {
    id: "command",
    label: "COMMAND",
    items: [
      { id: "hierarchy", group: "command", label: "Hierarchy", icon: "sitemap" },
      { id: "models", group: "command", label: "Models & Cost", icon: "bolt" },
      { id: "governance", group: "command", label: "Governance", icon: "shield-lock" },
      { id: "context", group: "command", label: "Context & Tools", icon: "database" },
    ],
  },
  {
    id: "system",
    label: "SYSTEM",
    items: [
      { id: "workspace", group: "system", label: "Workspace", icon: "folder" },
      { id: "preferences", group: "system", label: "Preferences", icon: "palette" },
      { id: "hub", group: "system", label: "Hub & About", icon: "stack-2" },
    ],
  },
];

export const SETTINGS_NAV: SettingsNavItem[] = SETTINGS_NAV_GROUPS.flatMap((group) => group.items);

export const SETTINGS_SCREENS: Record<SettingsScreenId, SettingsScreen> = {
  hierarchy: {
    id: "hierarchy",
    group: "command",
    crumb: "Hierarchy",
    title: "Hierarchy",
    description:
      "Configure chain of command, tier permissions, named agent roster, and review rules.",
    tabs: ["Overview & Presets", "Structure", "Agent Roster", "Review & Escalation"],
    keywords: [
      "hierarchy",
      "chain",
      "command",
      "tiers",
      "presets",
      "agents",
      "roster",
      "leader",
      "specialist",
      "worker",
      "review",
      "escalation",
      "human",
    ],
  },
  models: {
    id: "models",
    group: "command",
    crumb: "Models & Cost",
    title: "Models & Cost",
    description:
      "Connected AI providers, per-tier model routing chains, and live spend guardrails.",
    tabs: ["Providers", "Tier Routing", "Budgets & Rates"],
    keywords: [
      "providers",
      "accounts",
      "oauth",
      "api keys",
      "custom endpoints",
      "local models",
      "ollama",
      "models",
      "routing",
      "fallback",
      "auxiliary",
      "delegation",
      "usage",
      "budgets",
      "cost",
      "price table",
      "spend",
      "anthropic",
      "openai",
      "gemini",
    ],
  },
  governance: {
    id: "governance",
    group: "command",
    crumb: "Governance",
    title: "Governance",
    description:
      "Emergency stops, approval thresholds, loopback MCP server, leases, and vault security.",
    tabs: ["Safety", "MCP & Leases", "Vault & Security"],
    keywords: [
      "safety",
      "emergency stop",
      "pause",
      "review policy",
      "hooks",
      "mcp",
      "tokens",
      "agents",
      "sessions",
      "leases",
      "escalations",
      "vault",
      "audit",
      "security",
      "keys",
    ],
  },
  context: {
    id: "context",
    group: "command",
    crumb: "Context & Tools",
    title: "Context & Tools",
    description:
      "Shared workspace memory, in-app CDP browser actuation policy, and agent skills.",
    tabs: ["Memory", "Browser", "Skills"],
    keywords: [
      "memory",
      "lessons",
      "user profile",
      "context",
      "browser",
      "cdp",
      "actuation",
      "search engine",
      "allowlist",
      "skills",
      "plugins",
    ],
  },
  workspace: {
    id: "workspace",
    group: "system",
    crumb: "Workspace",
    title: "Workspace",
    description:
      "Project verification commands, Git worktree defaults, and System Canvas preferences.",
    tabs: ["Projects & Git", "Canvas & Chat"],
    keywords: [
      "workspace",
      "project",
      "verify",
      "git",
      "branch",
      "worktree",
      "canvas",
      "blueprint",
      "grid",
      "wires",
      "chat",
    ],
  },
  preferences: {
    id: "preferences",
    group: "system",
    crumb: "Preferences",
    title: "Preferences",
    description: "Application theme, interface density, keyboard shortcuts, and notifications.",
    tabs: ["Appearance", "Shortcuts", "Notifications"],
    keywords: [
      "appearance",
      "theme",
      "light",
      "dark",
      "density",
      "motion",
      "keyboard",
      "shortcuts",
      "hotkeys",
      "notifications",
      "alerts",
    ],
  },
  hub: {
    id: "hub",
    group: "system",
    crumb: "Hub & About",
    title: "Hub & About",
    description: "Local Hub runtime intervals, SQLCipher diagnostics, and desktop build details.",
    tabs: ["Local Hub", "Diagnostics", "About"],
    keywords: [
      "hub",
      "port",
      "leases",
      "intervals",
      "diagnostics",
      "database",
      "sqlcipher",
      "recovery",
      "integrity",
      "about",
      "version",
      "advanced",
    ],
  },
};

export const SETTINGS_SHORTCUTS: SettingsShortcut[] = [
  {
    group: "Global",
    title: "Open Settings",
    description: "Open or focus the Settings dialog from anywhere in the desktop shell.",
    shortcut: "Ctrl+,",
  },
  {
    group: "Global",
    title: "Close modal or popover",
    description: "Dismiss Settings, drawers, or open menus without discarding live Hub edits.",
    shortcut: "Esc",
  },
  {
    group: "System Canvas",
    title: "Select / Pan tool",
    description: "Switch between node selection (V) and infinite canvas panning (H).",
    shortcut: "V / H",
  },
  {
    group: "System Canvas",
    title: "Add node / Connect wire",
    description: "Insert a new architecture box (B) or route an orthogonal 90° wire (C).",
    shortcut: "B / C",
  },
  {
    group: "System Canvas",
    title: "Zoom in, out, or fit",
    description: "Inspect Z0–Z3 semantic levels of detail or re-center the full architecture graph.",
    shortcut: "+ / - / 0",
  },
  {
    group: "Conversations",
    title: "Send message / New line",
    description: "Submit to the active Hierarchy conversation or insert a newline.",
    shortcut: "Enter / Shift+Enter",
  },
];
