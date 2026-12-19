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
  "project.paused",
  "project.resumed",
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
  "task.guidance",
  "evidence.posted",
  "evidence.validated",
  "evidence.rejected",
  "hook.fired",
  "hook.blocked",
  "hook.waived",
  "review.requested",
  "review.claimed",
  "review.released",
  "review.reassigned",
  "review.policy_changed",
  "escalation.opened",
  "escalation.level_changed",
  "escalation.resolved",
  "vault.integrity_failed",
  "budget.warning",
  "budget.paused",
  "agent.token_issued",
  "agent.token_revoked",
  "recovery.inconsistent_tasks",
  "mcp.status",
  "provider.connected",
  "provider.disconnected",
  "provider.auth_expired",
  "provider.health_changed",
  "provider.models_refreshed",
  "provider.route_changed",
  "provider.fallback_triggered",
  "chat.conversation_created",
  "chat.message_created",
  "chat.stream_delta",
  "memory.created",
  "memory.upvoted",
  "memory.promoted",
  "memory.deleted",
  "terminal.output",
  "graph.delta",
  "graph.layout_saved",
  "graph.drift_detected",
  "graph.drift_resolved",
  "graph.plan_locked",
  "graph.change_order_proposed",
  "graph.change_order_applied",
  "git.committed",
  "git.branch_changed",
  "browser.research_status",
  "browser.session_opened",
  "browser.session_updated",
  "browser.session_closed",
  "browser.cursor_moved",
  "browser.permission_required",
  "browser.permission_resolved",
  "browser.human_required",
  "browser.takeover_changed",
  "browser.host_facts_recorded",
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
