"use client";

import { useState } from "react";
import Button from "@/components/ui/Button";
import Input from "@/components/ui/Input";
import NavItem from "@/components/ui/NavItem";
import ScrollArea from "@/components/ui/ScrollArea";
import StatusBadge, { type StatusBadgeTone } from "@/components/ui/StatusBadge";
import type { TablerIconName } from "@/components/ui/Icon";
import { HubErrorAlert, LoadingLine, formatFinding } from "@/components/dashboard/HubStates";
import { hub } from "@/lib/hub/client";
import type { EvidenceDto } from "@/lib/hub/bindings/EvidenceDto";
import { useHub, useHubMutation, useHubQuery } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";
import { useAppShell } from "./AppShell";
import type { LeftSidebarPage } from "./LeftSidebar";

type WorkspaceNavEntry = {
  id: Exclude<LeftSidebarPage, "group-chat"> | "group-chat";
  label: string;
  icon: TablerIconName;
  count?: number;
  href?: string;
};

function stateTone(state: string): StatusBadgeTone {
  if (state === "approved" || state === "done") return "approved";
  if (state === "blocked") return "blocked";
  if (state === "in_review") return "in-review";
  if (state === "in_progress") return "in-progress";
  if (state === "claimed") return "claimed";
  return "pending";
}

function formatTime(ms: number | null | undefined): string {
  if (!ms) return "—";
  return new Date(ms).toLocaleString();
}

function TaskDetail({
  taskId,
  onClose,
}: {
  taskId: string;
  onClose: () => void;
}) {
  const { available } = useHub();
  const taskQuery = useHubQuery(`task:${taskId}`, () => hub.taskGet(taskId), { enabled: available });
  const historyQuery = useHubQuery(`history:${taskId}`, () => hub.taskHistory(taskId), {
    enabled: available,
  });
  const leaseQuery = useHubQuery(`lease:${taskId}`, () => hub.leaseActive(taskId), {
    enabled: available,
  });
  const evidenceQuery = useHubQuery(`evidence:${taskId}`, () => hub.evidenceList(taskId), {
    enabled: available,
  });
  const validationQuery = useHubQuery(
    `validationRuns:${taskId}`,
    () => hub.validationRuns(taskId),
    { enabled: available },
  );
  const hookRunsQuery = useHubQuery(`hookRuns:${taskId}`, () => hub.hookRuns(taskId), {
    enabled: available,
  });
  const escalationsQuery = useHubQuery("escalations", () => hub.escalationList(), {
    enabled: available,
  });
  const reviewsQuery = useHubQuery("reviewRequests:list", () => hub.reviewRequestsList(), {
    enabled: available,
  });
  const guidanceQuery = useHubQuery(`taskGuidance:${taskId}`, () => hub.taskGuidance(taskId), {
    enabled: available,
  });
  const policyQuery = useHubQuery(
    `reviewPolicy:task:${taskId}`,
    () => hub.reviewPolicyEffective(taskId),
    { enabled: available },
  );

  const [feedback, setFeedback] = useState("");
  const decide = useHubMutation(
    (approved: boolean, inspected: { id: string; checksum_sha256: string }[]) =>
      hub.reviewHumanDecide(taskId, approved, feedback.trim() || null, inspected),
  );

  const task = taskQuery.data;
  const evidence: EvidenceDto[] = evidenceQuery.data ?? [];
  const escalations = (escalationsQuery.data ?? []).filter((item) => item.task_id === taskId);
  const reviews = (reviewsQuery.data ?? []).filter((item) => item.task_id === taskId);
  const findings = (validationQuery.data ?? []).flatMap((run) =>
    Array.isArray(run.findings) ? run.findings : [],
  );

  const inspected = evidence.map((item) => ({
    id: item.id,
    checksum_sha256: item.checksum_sha256,
  }));

  return (
    <section aria-label="Task detail" style={{ display: "grid", gap: 12, padding: 12 }}>
      <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
        <h2 className="settings-section-label" style={{ margin: 0 }}>Task detail</h2>
        <span style={{ flex: 1 }} />
        <Button tone="ghost" size="sm" onClick={onClose}>
          Close
        </Button>
      </div>

      {taskQuery.loading && !task ? <LoadingLine /> : null}
      {taskQuery.error ? <HubErrorAlert error={taskQuery.error} onRetry={taskQuery.refresh} /> : null}

      {task ? (
        <>
          <div>
            <p className="s-row__title">{task.title}</p>
            <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginTop: 6 }}>
              <StatusBadge status={stateTone(task.state)}>{task.state.replace(/_/g, " ")}</StatusBadge>
              <span className="h-tag h-tag--neutral">v{task.version}</span>
              {task.merge_status !== "none" ? (
                <span className="h-tag h-tag--neutral">merge: {task.merge_status}</span>
              ) : null}
              {task.rejection_count > 0 ? (
                <span className="h-tag h-tag--danger">rejections: {task.rejection_count}</span>
              ) : null}
            </div>
            {task.block_reason ? (
              <p className="s-row__desc">Block reason: {task.block_reason}</p>
            ) : null}
          </div>

          <div className="s-row s-row--line">
            <div className="s-row__copy">
              <span className="s-row__title">Workspace</span>
              <span className="s-row__desc">
                branch: {task.branch_name ?? "—"} · merge: {task.merge_status}
                {task.merge_error ? ` (${task.merge_error})` : ""}
              </span>
              <span className="s-row__desc">worktree: {task.worktree_path ?? "—"}</span>
            </div>
          </div>

          <div className="s-row s-row--line">
            <div className="s-row__copy">
              <span className="s-row__title">Lease & agent</span>
              {leaseQuery.loading ? (
                <span className="s-row__desc">Loading lease…</span>
              ) : leaseQuery.data ? (
                <span className="s-row__desc">
                  agent {leaseQuery.data.agent_id} · fencing {leaseQuery.data.fencing_token} ·
                  expires {formatTime(leaseQuery.data.expires_at)}
                </span>
              ) : (
                <span className="s-row__desc">No active lease</span>
              )}
              <span className="s-row__desc">
                assigned agent: {task.assigned_agent_id ?? "—"}
              </span>
            </div>
          </div>

          <div className="s-row s-row--line">
            <div className="s-row__copy">
              <span className="s-row__title">Review</span>
              {policyQuery.data ? (
                <span className="s-row__desc">
                  min tier {policyQuery.data.min_tier} · approvals {policyQuery.data.approvals_required}
                  {policyQuery.data.pinned_agent_id
                    ? ` · pinned ${policyQuery.data.pinned_agent_id}`
                    : ""}
                  {policyQuery.data.require_human_approval ? " · human approval required" : ""}
                </span>
              ) : null}
              {reviews.length === 0 ? (
                <span className="s-row__desc">No open review request</span>
              ) : (
                reviews.map((review) => (
                  <span key={review.id} className="s-row__desc">
                    {review.status} · claimed by {review.claimed_by ?? "nobody"} · attempt{" "}
                    {review.attempt_id ?? "—"}
                  </span>
                ))
              )}
            </div>
          </div>

          <div className="s-row s-row--line">
            <div className="s-row__copy">
              <span className="s-row__title">Guidance</span>
              {(guidanceQuery.data ?? []).length === 0 ? (
                <span className="s-row__desc">No guidance</span>
              ) : (
                (guidanceQuery.data ?? []).map((item, index) => (
                  <span key={index} className="s-row__desc">
                    {String((item as Record<string, unknown>).text ?? (item as Record<string, unknown>).note ?? JSON.stringify(item))}
                  </span>
                ))
              )}
            </div>
          </div>

          <div>
            <h3 className="settings-section-label">Evidence · {evidence.length}</h3>
            {evidence.length === 0 ? (
              <p className="s-row__desc">No evidence posted yet.</p>
            ) : (
              <ul style={{ margin: 0, paddingLeft: 18, fontSize: 12 }}>
                {evidence.map((item) => (
                  <li key={item.id}>
                    <strong>{item.kind}</strong> by {item.agent_id ?? "agent"} · sha{" "}
                    {item.checksum_sha256.slice(0, 12)}… · {formatTime(item.created_at)}
                  </li>
                ))}
              </ul>
            )}
          </div>

          <div>
            <h3 className="settings-section-label">Validation findings</h3>
            {findings.length === 0 ? (
              <p className="s-row__desc">No validation findings.</p>
            ) : (
              <ul style={{ margin: 0, paddingLeft: 18, fontSize: 12 }}>
                {findings.map((finding, index) => (
                  <li key={index}>{formatFinding(finding)}</li>
                ))}
              </ul>
            )}
          </div>

          <div>
            <h3 className="settings-section-label">Hook runs · {(hookRunsQuery.data ?? []).length}</h3>
            {(hookRunsQuery.data ?? []).length === 0 ? (
              <p className="s-row__desc">No hook runs for this task.</p>
            ) : (
              <ul style={{ margin: 0, paddingLeft: 18, fontSize: 12 }}>
                {(hookRunsQuery.data ?? []).map((run) => (
                  <li key={run.id}>
                    {run.boundary} · {run.outcome} · hook {run.hook_id.slice(0, 8)}…
                  </li>
                ))}
              </ul>
            )}
          </div>

          <div>
            <h3 className="settings-section-label">Escalation</h3>
            {escalations.length === 0 ? (
              <p className="s-row__desc">No escalations.</p>
            ) : (
              escalations.map((item) => (
                <p key={item.id} className="s-row__desc">
                  {item.status} · level {item.level}
                  {item.reason ? ` · ${item.reason}` : ""}
                  {item.leader_agent_id ? ` · leader ${item.leader_agent_id}` : ""}
                  {item.deadline_at ? ` · deadline ${formatTime(item.deadline_at)}` : ""}
                </p>
              ))
            )}
          </div>

          <div>
            <h3 className="settings-section-label">History</h3>
            <ul style={{ margin: 0, paddingLeft: 18, fontSize: 12 }}>
              {(historyQuery.data ?? []).map((item) => (
                <li key={item.id}>
                  {item.from_state} → {item.to_state} ({item.event}) · {item.actor_type}
                  {item.reason ? ` · ${item.reason}` : ""} · {formatTime(item.ts)}
                </li>
              ))}
            </ul>
          </div>

          <div style={{ display: "grid", gap: 8 }}>
            <h3 className="settings-section-label">Human review decision</h3>
            <Input
              label="Feedback"
              hint="Optional; sent with the decision"
              placeholder="Why approve or reject?"
              value={feedback}
              onChange={(event) => setFeedback(event.target.value)}
            />
            <p className="s-row__desc">
              Sends {inspected.length} inspected evidence item{inspected.length === 1 ? "" : "s"} with
              checksum{inspected.length === 1 ? "" : "s"} verbatim.
            </p>
            {decide.error ? (
              <HubErrorAlert error={decide.error} />
            ) : null}
            <div style={{ display: "flex", gap: 8 }}>
              <Button
                tone="primary"
                size="sm"
                disabled={decide.pending}
                onClick={() => void decide.run(true, inspected)}
              >
                Approve
              </Button>
              <Button
                tone="danger"
                size="sm"
                disabled={decide.pending}
                onClick={() => void decide.run(false, inspected)}
              >
                Reject
              </Button>
            </div>
          </div>
        </>
      ) : null}
    </section>
  );
}

export default function RightSidebar({
  selectedTaskId = null,
  onClearSelection,
  onNavigate,
}: {
  selectedTaskId?: string | null;
  onClearSelection?: () => void;
  onNavigate?: (page: Exclude<LeftSidebarPage, "group-chat">) => void;
}) {
  const { openSettings } = useAppShell();
  const { available } = useHub();
  const { project } = useHubWorkspace();
  const projectId = project?.id ?? null;

  const reviewQuery = useHubQuery(
    `reviewQueue:${projectId ?? "all"}`,
    () => hub.reviewQueue(projectId ?? undefined),
    { enabled: available },
  );
  const escalationsQuery = useHubQuery("escalations", () => hub.escalationList(), {
    enabled: available,
  });
  const hooksQuery = useHubQuery("hooks", () => hub.hooksList(), { enabled: available });
  const auditQuery = useHubQuery("auditCount", () => hub.auditList({}, 1, 0), {
    enabled: available,
  });

  const WORKSPACE_NAV: WorkspaceNavEntry[] = [
    { id: "overview", label: "Overview", icon: "dashboard" },
    { id: "review", label: "Review Queue", icon: "scale", count: reviewQuery.data?.length },
    { id: "vault", label: "Evidence Vault", icon: "shield-check" },
    { id: "hooks", label: "Skills & Hooks", icon: "sparkles", count: hooksQuery.data?.length },
    {
      id: "escalations",
      label: "Escalations",
      icon: "alert-triangle",
      count: (escalationsQuery.data ?? []).filter((item) => item.status === "open").length,
    },
    { id: "agents", label: "Agents & Tokens", icon: "key" },
    { id: "group-chat", label: "Group Chat", icon: "messages", href: "/group-chat" },
    { id: "audit", label: "Audit Log", icon: "history", count: auditQuery.data?.total },
  ];

  return (
    <aside className="sidebar-right" aria-label="Workspace tools">
      <ScrollArea className="sidebar-right__scroll">
        {selectedTaskId ? (
          <TaskDetail taskId={selectedTaskId} onClose={() => onClearSelection?.()} />
        ) : (
          <nav className="sidebar-nav" aria-label="Tools">
            {WORKSPACE_NAV.map((item) => (
              <NavItem
                key={item.id}
                icon={item.icon}
                label={item.label}
                count={item.count}
                href={item.href}
                onClick={
                  item.href ? undefined : () => onNavigate?.(item.id as Exclude<LeftSidebarPage, "group-chat">)
                }
              />
            ))}
          </nav>
        )}
      </ScrollArea>
      <div className="sidebar-right__footer">
        <NavItem icon="settings" label="Settings" onClick={() => openSettings()} />
      </div>
    </aside>
  );
}
