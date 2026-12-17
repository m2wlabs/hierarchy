// Subscription to the single `hub://event` channel.
//
// Events are best-effort notifications; the database is authoritative. On a
// `seq` gap (or after a reconnect), refetch the data you are showing.

import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export const HUB_EVENT_CHANNEL = "hub://event";

export type HubEntityRef = {
  type: string;
  id: string;
};

export type HubEvent<T = unknown> = {
  seq: number;
  ts: number;
  kind: string;
  workspace_id: string | null;
  project_id: string | null;
  entity: HubEntityRef;
  data: T;
};

/** Event kinds the Hub publishes on `hub://event`. */
export const HUB_EVENT_KINDS = [
  "app.first_run",
  "workspace.created",
  "workspace.renamed",
  "workspace.archived",
  "workspace.unarchived",
  "workspace.opened",
  "setting.changed",
  "project.created",
  "project.integration_initialized",
  "plan.imported",
  "plan.locked",
  "stage.activated",
  "stage.completed",
  "stage.signed_off",
  "phase.completed",
  "task.transition",
  "task.lease_renewed",
  "task.merged",
  "task.conflict",
  "task.merge_failed",
  "task.worktree_created",
  "escalation.opened",
  "budget.warning",
  "budget.paused",
  "agent.token_issued",
  "agent.token_revoked",
  "recovery.inconsistent_tasks",
  "mcp.status",
] as const;

export type HubEventKind = (typeof HUB_EVENT_KINDS)[number];

/**
 * Listen for Hub events. Pass `null` as `kind` to receive every event.
 * Resolves to an unsubscribe function.
 */
export function subscribe(
  kind: string | null,
  handler: (event: HubEvent) => void,
): Promise<UnlistenFn> {
  return listen<HubEvent>(HUB_EVENT_CHANNEL, (event) => {
    if (kind === null || event.payload.kind === kind) {
      handler(event.payload);
    }
  });
}
