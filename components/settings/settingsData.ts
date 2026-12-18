import type { TablerIconName } from "@/components/ui/Icon";

export type SettingsScreenId =
  | "hierarchy"
  | "model"
  | "chat"
  | "appearance"
  | "workspace"
  | "safety"
  | "access-security"
  | "memory-context"
  | "advanced"
  | "notifications"
  | "usage-budgets"
  | "providers"
  | "keyboard-shortcuts"
  | "tools-keys"
  | "sessions"
  | "about";

export type SettingsNavEntry =
  | {
      kind: "item";
      id: SettingsScreenId;
      label: string;
      icon: TablerIconName;
    }
  | {
      kind: "section";
      id: "appearance";
      label: string;
      icon: TablerIconName;
      subitems: string[];
    };

export const SETTINGS_APPEARANCE_SUBITEMS = [
  "General",
  "Theme",
  "Typography",
  "Window & layout",
  "Chat display",
  "Canvas",
];

export const SETTINGS_NAV: SettingsNavEntry[] = [
  { kind: "item", id: "hierarchy", label: "Hierarchy", icon: "sitemap" },
  { kind: "item", id: "model", label: "Model", icon: "box" },
  { kind: "item", id: "chat", label: "Chat", icon: "message-circle" },
  {
    kind: "section",
    id: "appearance",
    label: "Appearance",
    icon: "palette",
    subitems: SETTINGS_APPEARANCE_SUBITEMS,
  },
  { kind: "item", id: "workspace", label: "Workspace", icon: "folder" },
  { kind: "item", id: "safety", label: "Safety", icon: "lock" },
  { kind: "item", id: "access-security", label: "Access & Security", icon: "shield-lock" },
  { kind: "item", id: "memory-context", label: "Memory & Context", icon: "brain" },
  { kind: "item", id: "advanced", label: "Advanced", icon: "wrench" },
  { kind: "item", id: "notifications", label: "Notifications", icon: "bell" },
  { kind: "item", id: "usage-budgets", label: "Usage & Budgets", icon: "chart-bar" },
  { kind: "item", id: "providers", label: "Providers", icon: "bolt" },
  { kind: "item", id: "keyboard-shortcuts", label: "Keyboard Shortcuts", icon: "keyboard" },
  { kind: "item", id: "tools-keys", label: "Tools & Keys", icon: "key" },
  { kind: "item", id: "sessions", label: "Sessions", icon: "archive" },
  { kind: "item", id: "about", label: "About", icon: "info-circle" },
];

export type SettingsRow =
  | {
      kind: "toggle";
      title: string;
      description: string;
      defaultOn: boolean;
      variant?: "line" | "card";
    }
  | { kind: "select"; title: string; description: string; value: string }
  | { kind: "input"; title: string; description: string; value: string }
  | { kind: "action"; title: string; description: string; actionLabel: string }
  | { kind: "danger"; title: string; description: string; actionLabel: string }
  | { kind: "list"; title: string; description: string; value: string }
  | {
      kind: "account";
      title: string;
      description: string;
      connected: boolean;
      actionLabel: string;
    }
  | { kind: "version"; title: string; meta: string; tag: string }
  | { kind: "key"; title: string; description: string; shortcut: string };

export type SettingsAlert = {
  tone: "info" | "success" | "warning" | "danger";
  title: string;
  text: string;
};

export type SettingsKpi = {
  label: string;
  value: string;
  delta: string;
  foot: string;
};

export type SettingsBlock =
  | { kind: "kpis"; items: SettingsKpi[] }
  | { kind: "section"; label: string; rows: SettingsRow[]; alert?: SettingsAlert }
  | { kind: "alert"; alert: SettingsAlert };

export type SettingsScreen = {
  id: SettingsScreenId;
  title: string;
  description: string;
  crumb: string;
  tabs?: string[];
  footerNote: string;
  blocks: SettingsBlock[];
};

export const SETTINGS_SCREENS: Record<SettingsScreenId, SettingsScreen> = {
  hierarchy: {
    id: "hierarchy",
    title: "Hierarchy",
    description: "Create, customize, and structure your agent chain of command, roster, and review rules.",
    crumb: "Hierarchy",
    tabs: ["Overview & Presets", "Structure", "Agent Roster", "Review & Escalation"],
    footerNote: "Saved directly to the Hub for the selected workspace or project.",
    blocks: [],
  },
  model: {
    id: "model",
    title: "Model",
    description: "Default models, tier routing, and delegation.",
    crumb: "Model",
    tabs: ["Main model", "Tier models", "Fallback models", "Auxiliary models", "Delegation"],
    footerNote: "Changes apply to new and running sessions.",
    blocks: [
      {
        kind: "section",
        label: "MAIN MODEL",
        rows: [
          {
            kind: "select",
            title: "Provider",
            description: "Service that new projects and the Leader tier start with.",
            value: "Anthropic",
          },
          {
            kind: "select",
            title: "Model",
            description: "Default model for new projects and Leader sessions.",
            value: "Claude Sonnet 4.5",
          },
          {
            kind: "select",
            title: "Reasoning effort",
            description: "How hard the main model thinks before it replies.",
            value: "High",
          },
          {
            kind: "input",
            title: "Context window override",
            description: "Leave at 0 to use the model's detected context window.",
            value: "0 tokens",
          },
        ],
        alert: {
          tone: "info",
          title: "Heads up",
          text: "Switching models mid-chat resets the prompt cache and re-reads the conversation at full input price.",
        },
      },
    ],
  },
  chat: {
    id: "chat",
    title: "Chat",
    description: "How the Group Chat behaves and handles attachments.",
    crumb: "Chat",
    tabs: ["Behavior", "Attachments"],
    footerNote: "Applies to Group Chat in this workspace.",
    blocks: [
      {
        kind: "section",
        label: "BEHAVIOR",
        rows: [
          {
            kind: "toggle",
            title: "Show agent-to-agent messages",
            description: "Mirror all agent traffic into the human-visible group chat.",
            defaultOn: true,
          },
          {
            kind: "toggle",
            title: "Streaming replies",
            description: "Show tokens as agents write, with live tool activity.",
            defaultOn: true,
          },
          {
            kind: "toggle",
            title: "Typing indicators",
            description: "Show which agent is working before its first token.",
            defaultOn: true,
          },
          {
            kind: "select",
            title: "Reply style",
            description: "Default tone for new agent messages.",
            value: "Concise",
          },
          {
            kind: "select",
            title: "Timezone",
            description: "Used for timestamps in transcripts and audit entries.",
            value: "System (UTC+1)",
          },
        ],
      },
    ],
  },
  appearance: {
    id: "appearance",
    title: "Appearance",
    description: "Look and feel, plus System Canvas display.",
    crumb: "Appearance",
    footerNote: "Display preferences apply to this computer.",
    blocks: [
      {
        kind: "section",
        label: "GENERAL",
        rows: [
          {
            kind: "select",
            title: "Interface mode",
            description: "Simple keeps chat first. Standard shows every tool panel.",
            value: "Standard",
          },
          {
            kind: "select",
            title: "Sidebar style",
            description: "How dense the navigation and session lists look.",
            value: "Comfortable",
          },
          {
            kind: "select",
            title: "Density",
            description: "Spacing between rows and controls across the app.",
            value: "Comfortable",
          },
          {
            kind: "toggle",
            variant: "card",
            title: "Reduce motion",
            description: "Disable transitions and animated previews.",
            defaultOn: false,
          },
        ],
      },
    ],
  },
  workspace: {
    id: "workspace",
    title: "Workspace",
    description: "Local projects, Git worktrees, and file access.",
    crumb: "Workspace",
    tabs: ["Projects & discovery", "Git & worktrees", "Shell environment", "Files & execution"],
    footerNote: "Changes apply to new and existing projects.",
    blocks: [
      {
        kind: "section",
        label: "PROJECTS & DISCOVERY",
        rows: [
          {
            kind: "input",
            title: "Default workspace folder",
            description: "Where new projects open by default.",
            value: "~/Hierarchy/Projects",
          },
          {
            kind: "toggle",
            title: "Automatic repository discovery",
            description: "Scan local folders for Git repositories to show in the sidebar.",
            defaultOn: true,
          },
          {
            kind: "input",
            title: "Discovery roots",
            description: "Folders to scan. Leave empty to scan your home directory.",
            value: "~/Desktop, ~/Projects",
          },
          {
            kind: "input",
            title: "Excluded paths",
            description: "Folders and their descendants to skip during discovery.",
            value: "node_modules, .cache",
          },
        ],
      },
    ],
  },
  safety: {
    id: "safety",
    title: "Safety",
    description: "Guardrails for agent actions and trust.",
    crumb: "Safety",
    tabs: ["Approvals", "Tool access", "Boundaries", "Privacy & network", "Checkpoints"],
    footerNote: "Changes apply to every project in this workspace.",
    blocks: [
      {
        kind: "section",
        label: "APPROVALS",
        rows: [
          {
            kind: "select",
            title: "Approval mode",
            description: "How agents ask before risky tool calls: shell, writes, and network.",
            value: "Smart",
          },
          {
            kind: "input",
            title: "Approval timeout",
            description: "Seconds to wait before a pending approval is denied.",
            value: "120 seconds",
          },
          {
            kind: "input",
            title: "Command allowlist",
            description: "Commands agents may run without an approval prompt.",
            value: "git status, npm test",
          },
          {
            kind: "danger",
            title: "Emergency stop",
            description:
              "Pause all agents and lock this workspace. Every use is recorded in the audit log.",
            actionLabel: "Pause all agents",
          },
        ],
        alert: {
          tone: "warning",
          title: "Human override",
          text: "Emergency stop pauses every agent and locks the workspace. The action is written to the audit log.",
        },
      },
    ],
  },
  "access-security": {
    id: "access-security",
    title: "Access & Security",
    description: "Human access, roles, and encryption.",
    crumb: "Access & Security",
    tabs: ["App lock", "Members & roles", "Single sign-on", "Encryption"],
    footerNote: "App lock applies to this computer.",
    blocks: [
      {
        kind: "section",
        label: "APP LOCK",
        rows: [
          {
            kind: "toggle",
            title: "Require unlock at launch",
            description: "Ask for the OS keychain or biometrics before Hierarchy opens.",
            defaultOn: true,
          },
          {
            kind: "select",
            title: "Auto-lock after idle",
            description: "Lock the workspace after this much inactive time.",
            value: "15 minutes",
          },
          {
            kind: "toggle",
            title: "OS keychain & biometrics",
            description: "Use the system keychain and available biometrics for unlock.",
            defaultOn: true,
          },
        ],
        alert: {
          tone: "info",
          title: "Local secret",
          text: "Hierarchy never stores your unlock secret. It stays in the OS keychain on this computer.",
        },
      },
    ],
  },
  "memory-context": {
    id: "memory-context",
    title: "Memory & Context",
    description: "What agents remember, and how much context they carry.",
    crumb: "Memory & Context",
    tabs: ["Persistent memory", "Context & compression", "Promotion", "Embeddings"],
    footerNote: "Memory stays on this computer unless you export it.",
    blocks: [
      {
        kind: "section",
        label: "PERSISTENT MEMORY",
        rows: [
          {
            kind: "toggle",
            title: "Shared memory",
            description: "Share durable memory across all projects in this workspace.",
            defaultOn: true,
          },
          {
            kind: "toggle",
            title: "Auto-extract lessons",
            description: "Let agents propose lessons after long tasks. You approve each one.",
            defaultOn: true,
          },
          {
            kind: "toggle",
            title: "User profile",
            description: "Let agents read your stated preferences in every chat.",
            defaultOn: true,
          },
          {
            kind: "input",
            title: "Memory budget",
            description: "Maximum size of the shared memory index per project.",
            value: "8,000 characters",
          },
        ],
      },
    ],
  },
  advanced: {
    id: "advanced",
    title: "Advanced",
    description: "Desktop app behavior, local Hub, and data controls.",
    crumb: "Advanced",
    tabs: [
      "Desktop & startup",
      "Agent limits",
      "Output limits",
      "Local Hub",
      "Data & storage",
      "Logs & diagnostics",
    ],
    footerNote: "Desktop settings apply to this computer.",
    blocks: [
      {
        kind: "section",
        label: "DESKTOP & STARTUP",
        rows: [
          {
            kind: "toggle",
            title: "Start on login",
            description: "Open Hierarchy when you sign in to this computer.",
            defaultOn: true,
          },
          {
            kind: "toggle",
            variant: "card",
            title: "Keep computer awake",
            description: "Prevent sleep while agents are running.",
            defaultOn: false,
          },
          {
            kind: "toggle",
            title: "Minimize to system tray",
            description: "Keep Hierarchy running in the tray when you close the window.",
            defaultOn: true,
          },
          {
            kind: "input",
            title: "Quick-entry hotkey",
            description: "Global shortcut to open a new chat from any app.",
            value: "Ctrl+Shift+Space",
          },
        ],
      },
    ],
  },
  notifications: {
    id: "notifications",
    title: "Notifications",
    description: "Which events reach you on this computer.",
    crumb: "Notifications",
    tabs: ["Desktop alerts", "Sounds"],
    footerNote: "Alerts apply to this computer.",
    blocks: [
      {
        kind: "section",
        label: "DESKTOP ALERTS",
        rows: [
          {
            kind: "toggle",
            title: "Approval needed",
            description: "An agent is waiting for your decision.",
            defaultOn: true,
          },
          {
            kind: "toggle",
            title: "Review requested",
            description: "A task is ready for your review.",
            defaultOn: true,
          },
          {
            kind: "toggle",
            title: "Task blocked",
            description: "An agent stopped and cannot continue.",
            defaultOn: true,
          },
          {
            kind: "toggle",
            title: "Hook fired",
            description: "A project hook or automation finished.",
            defaultOn: true,
          },
          {
            kind: "toggle",
            title: "Cost limit reached",
            description: "Spend crossed a budget limit you set.",
            defaultOn: true,
          },
          {
            kind: "toggle",
            title: "Project complete",
            description: "All queued tasks in a project are done.",
            defaultOn: true,
          },
        ],
      },
    ],
  },
  "usage-budgets": {
    id: "usage-budgets",
    title: "Usage & Budgets",
    description: "Spend, token use, and budget limits for this workspace.",
    crumb: "Usage & Budgets",
    tabs: ["Overview", "Budgets", "Price table"],
    footerNote: "Totals cover this month across the workspace.",
    blocks: [
      {
        kind: "kpis",
        items: [
          {
            label: "Spend this month",
            value: "$$24.80",
            delta: "On track",
            foot: "64% of $100 budget",
          },
          {
            label: "Tokens",
            value: "4.2M",
            delta: "+18%",
            foot: "across 6 projects",
          },
          {
            label: "Saved by routing",
            value: "$$11.40",
            delta: "−31%",
            foot: "cost-aware routing",
          },
        ],
      },
      {
        kind: "section",
        label: "USAGE BY PROJECT",
        rows: [
          {
            kind: "list",
            title: "aurer",
            description: "1.8M tokens · 42 tasks",
            value: "$$9.20",
          },
          {
            kind: "list",
            title: "traderzeye",
            description: "1.4M tokens · 18 tasks",
            value: "$$6.80",
          },
          {
            kind: "list",
            title: "Lekkegaan",
            description: "1.0M tokens · 11 tasks",
            value: "$$5.10",
          },
        ],
      },
    ],
  },
  providers: {
    id: "providers",
    title: "Providers",
    description: "AI accounts and API keys for agents.",
    crumb: "Providers",
    tabs: ["Accounts", "API keys", "Custom endpoints", "Local models"],
    footerNote: "Accounts are shared with every project in this workspace.",
    blocks: [
      {
        kind: "section",
        label: "ACCOUNTS",
        rows: [
          {
            kind: "account",
            title: "Anthropic",
            description: "OAuth account · you@studio.dev",
            connected: true,
            actionLabel: "Manage",
          },
          {
            kind: "account",
            title: "OpenAI",
            description: "API key added 12 days ago · sk-••••4f2a",
            connected: true,
            actionLabel: "Manage",
          },
          {
            kind: "account",
            title: "Google",
            description: "No account connected yet.",
            connected: false,
            actionLabel: "Connect",
          },
          {
            kind: "account",
            title: "OpenRouter",
            description: "OAuth account · you@studio.dev",
            connected: true,
            actionLabel: "Manage",
          },
        ],
        alert: {
          tone: "info",
          title: "Keys stay in your keychain",
          text: "API keys are stored in the OS keychain. Hierarchy never shows a full key again.",
        },
      },
    ],
  },
  "keyboard-shortcuts": {
    id: "keyboard-shortcuts",
    title: "Keyboard Shortcuts",
    description: "Change how keys work on this computer.",
    crumb: "Keyboard Shortcuts",
    footerNote: "Click a shortcut to record a new key. Applies to this computer.",
    blocks: [
      {
        kind: "section",
        label: "KEY BINDINGS",
        rows: [
          {
            kind: "key",
            title: "Open command palette",
            description: "Search every command in Hierarchy.",
            shortcut: "⌘K",
          },
          {
            kind: "key",
            title: "Open settings",
            description: "Open this settings window.",
            shortcut: "⌘,",
          },
          {
            kind: "key",
            title: "New chat session",
            description: "Start a new chat in the active project.",
            shortcut: "⌘N",
          },
          {
            kind: "key",
            title: "Search sessions",
            description: "Find sessions by title or content.",
            shortcut: "⌘⇧F",
          },
          {
            kind: "key",
            title: "Toggle Group Chat",
            description: "Switch the active chat to Group Chat.",
            shortcut: "⌘.",
          },
          {
            kind: "key",
            title: "Pause all agents",
            description: "Stop all running agents at once.",
            shortcut: "⌘⇧.",
          },
          {
            kind: "key",
            title: "Fit canvas",
            description: "Fit all projects on the canvas.",
            shortcut: "⌘0",
          },
        ],
      },
    ],
  },
  "tools-keys": {
    id: "tools-keys",
    title: "Tools & Keys",
    description: "Connections for agents, automations, and external tools.",
    crumb: "Tools & Keys",
    tabs: ["MCP server", "Agent tokens", "Tool keys"],
    footerNote: "Server settings apply to this workspace.",
    blocks: [
      {
        kind: "section",
        label: "MCP SERVER",
        rows: [
          {
            kind: "toggle",
            title: "Enable MCP server",
            description: "Let approved agents and tools connect to Hierarchy on this computer.",
            defaultOn: true,
          },
          {
            kind: "select",
            title: "Transport",
            description: "Protocol used by the local MCP server.",
            value: "HTTP (SSE)",
          },
          {
            kind: "input",
            title: "Port",
            description: "Local port for the MCP server.",
            value: "7331",
          },
          {
            kind: "input",
            title: "Allowed origins",
            description: "Browser origins allowed to call the local server.",
            value: "http://localhost:3000",
          },
          {
            kind: "action",
            title: "Client setup",
            description: "Copy the MCP config block for Claude Desktop, Cursor, or other clients.",
            actionLabel: "Copy config",
          },
        ],
        alert: {
          tone: "success",
          title: "Server healthy",
          text: "3 agents connected. Last request 12 seconds ago.",
        },
      },
    ],
  },
  sessions: {
    id: "sessions",
    title: "Sessions",
    description: "Archive rules and history for agent sessions.",
    crumb: "Sessions",
    tabs: ["Archive & retention", "Active agents & leases"],
    footerNote: "Retention applies to this computer.",
    blocks: [
      {
        kind: "section",
        label: "ARCHIVE & RETENTION",
        rows: [
          {
            kind: "toggle",
            title: "Auto-archive idle sessions",
            description: "Move sessions with no new messages to the archive.",
            defaultOn: true,
          },
          {
            kind: "select",
            title: "Archive after",
            description: "Idle time before a session is archived.",
            value: "14 days",
          },
          {
            kind: "select",
            title: "Keep history for",
            description: "How long archived sessions stay available.",
            value: "12 months",
          },
          {
            kind: "action",
            title: "Export session history",
            description: "Download every session in this workspace as a JSON file.",
            actionLabel: "Export",
          },
          {
            kind: "danger",
            title: "Clear local history",
            description: "Delete every archived session on this computer. This cannot be undone.",
            actionLabel: "Clear history",
          },
        ],
      },
    ],
  },
  about: {
    id: "about",
    title: "About",
    description: "Version, updates, and app information for this computer.",
    crumb: "About",
    tabs: ["Version & updates", "Uninstall"],
    footerNote: "Updates apply to this computer.",
    blocks: [
      {
        kind: "section",
        label: "VERSION",
        rows: [
          {
            kind: "version",
            title: "Hierarchy",
            meta: "Version 0.1.0 · build 128 · released Nov 2026",
            tag: "Stable",
          },
          {
            kind: "select",
            title: "Update channel",
            description: "Choose which release channel new updates come from.",
            value: "Stable",
          },
          {
            kind: "toggle",
            title: "Install updates automatically",
            description: "Download and install updates when Hierarchy is not running.",
            defaultOn: true,
          },
          {
            kind: "action",
            title: "Check for updates",
            description: "Look for a newer version now.",
            actionLabel: "Check now",
          },
        ],
        alert: {
          tone: "success",
          title: "Hierarchy is up to date",
          text: "Version 0.1.0 is the latest stable release for this computer.",
        },
      },
    ],
  },
};
