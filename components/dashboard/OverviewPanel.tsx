"use client";

import { useState } from "react";
import AgentCard from "@/components/ui/AgentCard";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import EmptyState from "@/components/ui/EmptyState";
import KpiCard from "@/components/ui/KpiCard";
import Progress from "@/components/ui/Progress";
import TaskRow from "@/components/ui/TaskRow";
import type { ImportedPlanDto } from "@/lib/hub/bindings/ImportedPlanDto";
import type { ProjectDto } from "@/lib/hub/bindings/ProjectDto";
import type { WorkspaceDto } from "@/lib/hub/bindings/WorkspaceDto";
import { hub } from "@/lib/hub/client";
import { useHub, useHubMutation, useHubQuery } from "@/lib/hub/react";
import type { LeftSidebarPage } from "@/components/shell/LeftSidebar";
import { HubErrorAlert, LoadingLine } from "./HubStates";

export default function OverviewPanel({
  workspace,
  project,
  onSelectTask,
  onNavigate,
}: {
  workspace: WorkspaceDto;
  project: ProjectDto;
  onSelectTask: (id: string) => void;
  onNavigate: (page: Exclude<LeftSidebarPage, "group-chat">) => void;
}) {
  const { available } = useHub();
  const planId = project.current_plan_version_id;
  const [draftText, setDraftText] = useState("");
  const [lockError, setLockError] = useState<string | null>(null);
  const [imported, setImported] = useState<ImportedPlanDto | null>(null);

  const tasksQuery = useHubQuery(
    `tasks:${project.id}`,
    () => hub.taskList({ projectId: project.id }),
    { enabled: available },
  );
  const planQuery = useHubQuery(`plan:${planId ?? "none"}`, () => hub.planTree(planId ?? ""), {
    enabled: available && planId !== null,
  });
  const agentsQuery = useHubQuery("agents", () => hub.agentList(), { enabled: available });
  const escalationsQuery = useHubQuery("escalations", () => hub.escalationList(), {
    enabled: available,
  });
  const reviewQuery = useHubQuery(
    `reviewQueue:${project.id}`,
    () => hub.reviewQueue(project.id),
    { enabled: available },
  );
  const metersQuery = useHubQuery("costMeters", () => hub.costMeters(), { enabled: available });

  const importPlan = useHubMutation((draft: unknown) => hub.planImport(project.id, draft));
  const lockPlan = useHubMutation((id: string) => hub.planLock(id));
  const signOff = useHubMutation((stageId: string) => hub.stageSignOff(stageId));

  const tasks = tasksQuery.data ?? [];
  const plan = planQuery.data;
  const escalations = (escalationsQuery.data ?? []).filter(
    (item) => item.status === "open",
  );
  const reviewQueue = reviewQuery.data ?? [];
  const meters = metersQuery.data ?? [];
  const totalUsed = meters.reduce((sum, item) => sum + item.used_cost_micro_usd, 0);
  const totalLimit = meters.reduce(
    (sum, item) => sum + (item.budget.cost_limit_micro_usd ?? 0),
    0,
  );

  const approvedCount = tasks.filter((task) => task.state === "approved").length;
  const blockedTasks = tasks.filter(
    (task) =>
      task.state === "blocked" ||
      task.merge_status === "failed" ||
      task.merge_status === "conflict",
  );
  const totalTasks = tasks.length || plan?.stages.flatMap((stage) => stage.phases.flatMap((phase) => phase.tasks)).length || 0;

  const submitImport = async () => {
    let parsed: unknown;
    try {
      parsed = JSON.parse(draftText);
    } catch {
      setLockError("Plan draft is not valid JSON.");
      return;
    }
    setLockError(null);
    const result = await importPlan.run(parsed);
    if (result) {
      setDraftText("");
      setImported(result);
    }
  };

  const submitLock = async () => {
    if (!planId) return;
    setLockError(null);
    const result = await lockPlan.run(planId);
    if (!result) setLockError("Could not lock the plan. See the error below.");
  };

  return (
    <div style={{ display: "grid", gap: 20 }}>
      <header style={{ display: "grid", gap: 4 }}>
        <h1 className="settings-page-title" style={{ margin: 0 }}>{project.name}</h1>
        <p className="settings-page-desc">
          {workspace.name} · {project.status} · branch {project.integration_branch ?? project.base_branch ?? "—"}
          {project.paused_reason ? ` · paused: ${project.paused_reason}` : ""}
        </p>
        {project.status === "paused" ? (
          <Alert tone="warning" title="Project paused" text={`Reason: ${project.paused_reason ?? "paused"}. Use Resume in the titlebar to continue.`} />
        ) : null}
      </header>

      {tasksQuery.error ? <HubErrorAlert error={tasksQuery.error} onRetry={tasksQuery.refresh} /> : null}
      {planQuery.error ? <HubErrorAlert error={planQuery.error} onRetry={planQuery.refresh} /> : null}

      {!planId ? (
        <section aria-label="Import plan" style={{ display: "grid", gap: 8 }}>
          <h2 className="settings-section-label">IMPORT PLAN</h2>
          <p className="settings-page-desc">
            Paste a plan draft JSON (schema version 1 or 2). Import validates the plan and creates the stages, phases and tasks.
          </p>
          <label className="h-input__label" htmlFor="plan-draft">Plan draft JSON</label>
          <textarea
            id="plan-draft"
            rows={8}
            value={draftText}
            onChange={(event) => setDraftText(event.target.value)}
            placeholder='{"schema_version": 1, ...}'
            style={{ width: "100%", fontFamily: "var(--font-roboto-mono, monospace)", fontSize: 12 }}
          />
          {importPlan.error ? <HubErrorAlert error={importPlan.error} /> : null}
          {lockError ? <Alert tone="warning" title="Check the plan" text={lockError} /> : null}
          {imported ? (
            <Alert
              tone="success"
              title="Plan imported"
              text={`Plan v${imported.version}: ${imported.stages} stages, ${imported.phases} phases, ${imported.tasks} tasks.${imported.warnings.length ? ` Warnings: ${imported.warnings.join("; ")}` : ""}`}
            />
          ) : null}
          <div>
            <Button tone="primary" onClick={() => void submitImport()} disabled={importPlan.pending || !draftText.trim()}>
              {importPlan.pending ? "Importing…" : "Import plan"}
            </Button>
          </div>
        </section>
      ) : null}

      <div className="settings-kpis" style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(150px, 1fr))", gap: 10 }}>
        <KpiCard label="Tasks" value={String(totalTasks)} delta={`${approvedCount} approved`} foot="planned tasks" />
        <KpiCard
          label="Cost burn"
          value={`$${(totalUsed / 1_000_000).toFixed(2)}`}
          delta={totalLimit > 0 ? `${Math.round((totalUsed / totalLimit) * 100)}%` : "no cap"}
          foot={totalLimit > 0 ? `of $${(totalLimit / 1_000_000).toFixed(2)} budget` : "no budget limit"}
        />
        <KpiCard label="Open escalations" value={String(escalations.length)} delta={escalations.length ? "needs human" : "clear"} foot="escalation inbox" />
        <KpiCard label="Review queue" value={String(reviewQueue.length)} delta={`${reviewQueue.length} waiting`} foot="eligible reviews" />
      </div>

      {planId ? (
        <section aria-label="Plan and stages" style={{ display: "grid", gap: 10 }}>
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <h2 className="settings-section-label" style={{ margin: 0 }}>
              PLAN {plan ? `v${plan.plan.version} · ${plan.plan.status}` : ""}
            </h2>
            <span style={{ flex: 1 }} />
            {plan && plan.plan.status !== "locked" ? (
              <Button tone="primary" size="sm" onClick={() => void submitLock()} disabled={lockPlan.pending}>
                {lockPlan.pending ? "Locking…" : "Lock plan"}
              </Button>
            ) : null}
          </div>
          {lockPlan.error ? <HubErrorAlert error={lockPlan.error} /> : null}
          {lockError ? <Alert tone="warning" title="Plan lock failed" text={lockError} /> : null}
          {signOff.error ? <HubErrorAlert error={signOff.error} /> : null}
          {planQuery.loading && !plan ? <LoadingLine /> : null}
          {plan ? (
            <>
              <Progress
                label="Plan progress"
                percent={totalTasks === 0 ? 0 : (approvedCount / totalTasks) * 100}
                value={`${approvedCount}/${totalTasks} approved`}
              />
              <ol style={{ listStyle: "none", margin: 0, padding: 0, display: "grid", gap: 8 }}>
                {plan.stages.map((stage) => {
                  const stageTasks = stage.phases.flatMap((phase) => phase.tasks);
                  const done = stageTasks.filter((task) => task.state === "approved").length;
                  return (
                    <li key={stage.id} className="s-row s-row--line">
                      <div className="s-row__copy">
                        <span className="s-row__title">
                          {stage.ordinal + 1}. {stage.name} · {stage.status}
                        </span>
                        <span className="s-row__desc">
                          {stage.phases.length} phases · {done}/{stageTasks.length} tasks approved
                        </span>
                      </div>
                      {stage.status === "active" ? (
                        <Button
                          tone="secondary"
                          size="sm"
                          disabled={signOff.pending}
                          onClick={() => void signOff.run(stage.id)}
                        >
                          Sign off stage
                        </Button>
                      ) : null}
                    </li>
                  );
                })}
              </ol>
            </>
          ) : null}
        </section>
      ) : null}

      <section aria-label="Live agents" style={{ display: "grid", gap: 10 }}>
        <h2 className="settings-section-label">LIVE AGENTS</h2>
        {agentsQuery.loading && !agentsQuery.data ? <LoadingLine /> : null}
        {agentsQuery.error ? <HubErrorAlert error={agentsQuery.error} onRetry={agentsQuery.refresh} /> : null}
        {(agentsQuery.data ?? []).length === 0 ? (
          <EmptyState icon="box" title="No agents registered" text="Issue an agent token in Agents & Tokens, then connect an MCP client.">
            <Button tone="secondary" size="sm" onClick={() => onNavigate("agents")}>
              Open Agents & Tokens
            </Button>
          </EmptyState>
        ) : (
          <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(200px, 1fr))", gap: 8 }}>
            {(agentsQuery.data ?? []).map((agent) => {
              const assigned = tasks.filter((task) => task.assigned_agent_id === agent.id).length;
              const initials = agent.name.slice(0, 2).toUpperCase();
              return (
                <AgentCard
                  key={agent.id}
                  initials={initials}
                  name={`${agent.name} · ${agent.tier}`}
                  model={`${agent.provider} / ${agent.model} · ${agent.status}`}
                  task={assigned > 0 ? `${assigned} assigned task${assigned === 1 ? "" : "s"}` : "Idle"}
                  live={agent.status === "active"}
                />
              );
            })}
          </div>
        )}
      </section>

      <section aria-label="Blockers" style={{ display: "grid", gap: 10 }}>
        <h2 className="settings-section-label">BLOCKERS</h2>
        {blockedTasks.length === 0 && escalations.length === 0 ? (
          <EmptyState icon="shield-check" title="No blockers" text="No blocked tasks, failed merges or open escalations." />
        ) : (
          <div style={{ display: "grid", gap: 8 }}>
            {blockedTasks.map((task) => (
              <TaskRow
                key={task.id}
                title={task.title}
                meta={`${task.id.slice(0, 8)} · ${task.block_reason ?? task.merge_error ?? task.merge_status}`}
                status={task.state}
                avatar={(task.assigned_agent_id ?? "?").slice(0, 1).toUpperCase()}
                onOpen={() => onSelectTask(task.id)}
              />
            ))}
            {escalations.map((item) => (
              <div key={item.id} className="s-row s-row--line">
                <div className="s-row__copy">
                  <span className="s-row__title">Escalation · level {item.level} · {item.reason ?? "review"}</span>
                  <span className="s-row__desc">Task {item.task_id.slice(0, 8)} · {item.status}</span>
                </div>
                <Button tone="secondary" size="sm" onClick={() => onSelectTask(item.task_id)}>
                  Open task
                </Button>
              </div>
            ))}
          </div>
        )}
      </section>

      <section aria-label="All tasks" style={{ display: "grid", gap: 10 }}>
        <h2 className="settings-section-label">TASKS · {tasks.length}</h2>
        {tasksQuery.loading && !tasksQuery.data ? <LoadingLine /> : null}
        {tasks.length === 0 ? (
          <EmptyState icon="list-check" title="No tasks yet" text="Import a plan to create tasks." />
        ) : (
          tasks.map((task) => (
            <TaskRow
              key={task.id}
              title={task.title}
              meta={`${task.min_tier} · v${task.version}${task.rejection_count ? ` · rejected ${task.rejection_count}×` : ""}`}
              status={task.state.replace(/_/g, " ")}
              avatar={(task.assigned_agent_id ?? "?").slice(0, 1).toUpperCase()}
              onOpen={() => onSelectTask(task.id)}
            />
          ))
        )}
      </section>
    </div>
  );
}
