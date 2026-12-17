"use client";

// Minimal manual-verification page for the Hub. Not product UI.
// Only routed when NEXT_PUBLIC_HUB_DEV=1 (see next.config.ts pageExtensions).

import { useCallback, useEffect, useState } from "react";

import type { AgentDto } from "@/lib/hub/bindings/AgentDto";
import type { AuditRecordDto } from "@/lib/hub/bindings/AuditRecordDto";
import type { BudgetUsageDto } from "@/lib/hub/bindings/BudgetUsageDto";
import type { EscalationDto } from "@/lib/hub/bindings/EscalationDto";
import type { IntegrityReportDto } from "@/lib/hub/bindings/IntegrityReportDto";
import type { LeaseDto } from "@/lib/hub/bindings/LeaseDto";
import type { McpStatusDto } from "@/lib/hub/bindings/McpStatusDto";
import type { PlanTreeDto } from "@/lib/hub/bindings/PlanTreeDto";
import type { ProjectDto } from "@/lib/hub/bindings/ProjectDto";
import type { RecoveryReportDto } from "@/lib/hub/bindings/RecoveryReportDto";
import type { TaskDto } from "@/lib/hub/bindings/TaskDto";
import type { TransitionDto } from "@/lib/hub/bindings/TransitionDto";
import type { VerifyReportDto } from "@/lib/hub/bindings/VerifyReportDto";
import type { WorkspaceDto } from "@/lib/hub/bindings/WorkspaceDto";
import { hub, HubError, type AgentTier } from "@/lib/hub/client";
import { subscribe } from "@/lib/hub/events";

export default function HubDevPage() {
  return <HubDevPanel />;
}

function HubDevPanel() {
  const [workspaces, setWorkspaces] = useState<WorkspaceDto[]>([]);
  const [audit, setAudit] = useState<AuditRecordDto[]>([]);
  const [name, setName] = useState("");
  const [rootPath, setRootPath] = useState("");
  const [message, setMessage] = useState<string | null>(null);
  const [verify, setVerify] = useState<VerifyReportDto | null>(null);
  const [integrity, setIntegrity] = useState<IntegrityReportDto | null>(null);
  const [recovery, setRecovery] = useState<RecoveryReportDto | null>(null);

  // Projects & plans
  const [workspaceId, setWorkspaceId] = useState("");
  const [projects, setProjects] = useState<ProjectDto[]>([]);
  const [projectName, setProjectName] = useState("");
  const [repoPath, setRepoPath] = useState("");
  const [projectId, setProjectId] = useState("");
  const [planDraft, setPlanDraft] = useState("");
  const [planTree, setPlanTree] = useState<PlanTreeDto | null>(null);

  // Tasks, leases, history
  const [tasks, setTasks] = useState<TaskDto[]>([]);
  const [leases, setLeases] = useState<Record<string, LeaseDto | null>>({});
  const [selectedTask, setSelectedTask] = useState<TaskDto | null>(null);
  const [history, setHistory] = useState<TransitionDto[]>([]);
  const [now, setNow] = useState(() => Date.now());

  // Escalations, cost, agents
  const [escalations, setEscalations] = useState<EscalationDto[]>([]);
  const [meters, setMeters] = useState<BudgetUsageDto[]>([]);
  const [usageTokens, setUsageTokens] = useState("1000");
  const [budgetLimit, setBudgetLimit] = useState("1000000");
  const [budgetAction, setBudgetAction] = useState("pause_task");
  const [agentName, setAgentName] = useState("worker-1");
  const [agentTier, setAgentTier] = useState<AgentTier>("worker");
  const [agents, setAgents] = useState<AgentDto[]>([]);
  const [issuedToken, setIssuedToken] = useState<string | null>(null);
  const [mcp, setMcp] = useState<McpStatusDto | null>(null);

  const refresh = useCallback(async () => {
    try {
      const [list, page, agentList, escalationsList, costMeters, mcpStatus] =
        await Promise.all([
          hub.workspaceList(true),
          hub.auditList({}, 50, 0),
          hub.agentList(),
          hub.escalationList(),
          hub.costMeters(),
          hub.mcpStatus(),
        ]);
      setWorkspaces(list);
      setAudit(page.records);
      setAgents(agentList);
      setEscalations(escalationsList);
      setMeters(costMeters);
      setMcp(mcpStatus);

      const activeWorkspace =
        workspaceId || list.find((w) => w.status === "active")?.id || "";
      if (activeWorkspace && activeWorkspace !== workspaceId) {
        setWorkspaceId(activeWorkspace);
      }
      if (activeWorkspace) {
        const projectList = await hub.projectList(activeWorkspace);
        setProjects(projectList);
        const activeProject =
          projectList.find((p) => p.id === projectId) ??
          projectList.find((p) => p.current_plan_version_id) ??
          projectList[0];
        if (activeProject) {
          if (activeProject.id !== projectId) setProjectId(activeProject.id);
          const planId = activeProject.current_plan_version_id;
          if (planId) {
            const [tree, taskList] = await Promise.all([
              hub.planTree(planId),
              hub.taskList({ planId }),
            ]);
            setPlanTree(tree);
            setTasks(taskList);
            const leasePairs = await Promise.all(
              taskList.map(
                async (task) =>
                  [task.id, await hub.leaseActive(task.id)] as const,
              ),
            );
            setLeases(Object.fromEntries(leasePairs));
          } else {
            setPlanTree(null);
            setTasks([]);
            setLeases({});
          }
        }
      }
    } catch (error) {
      setMessage(describe(error));
    }
  }, [workspaceId, projectId]);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;

    const load = () => {
      if (!cancelled) void refresh();
    };

    load();
    subscribe(null, load).then((stop) => {
      if (cancelled) stop();
      else unlisten = stop;
    });
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => {
      cancelled = true;
      unlisten?.();
      clearInterval(timer);
    };
  }, [refresh]);

  async function run(action: () => Promise<unknown>) {
    setMessage(null);
    try {
      await action();
      await refresh();
    } catch (error) {
      setMessage(describe(error));
    }
  }

  async function openTask(task: TaskDto) {
    setSelectedTask(task);
    try {
      setHistory(await hub.taskHistory(task.id));
    } catch (error) {
      setMessage(describe(error));
    }
  }

  async function loadProject(id: string) {
    setProjectId(id);
    await refresh();
  }

  return (
    <main className="flex flex-col gap-6 p-6 text-sm">
      <h1 className="text-lg font-semibold">Hub dev console</h1>

      {message ? (
        <p className="rounded border border-red-300 bg-red-50 p-2 text-red-800">
          {message}
        </p>
      ) : null}

      <section className="flex flex-col gap-3">
        <h2 className="font-semibold">Workspaces</h2>
        <div className="flex flex-wrap items-center gap-2">
          <input
            className="rounded border px-2 py-1"
            placeholder="workspace name"
            value={name}
            onChange={(event) => setName(event.target.value)}
          />
          <input
            className="min-w-64 rounded border px-2 py-1"
            placeholder="root folder (optional)"
            value={rootPath}
            onChange={(event) => setRootPath(event.target.value)}
          />
          <button
            className="rounded border px-2 py-1"
            onClick={() =>
              run(async () => {
                await hub.workspacePickFolder().then((picked) => {
                  if (picked) setRootPath(picked);
                });
              })
            }
          >
            Pick folder
          </button>
          <button
            className="rounded border px-2 py-1"
            disabled={!name.trim()}
            onClick={() =>
              run(async () => {
                await hub.workspaceCreate(name, {
                  rootPath: rootPath || undefined,
                });
                setName("");
                setRootPath("");
              })
            }
          >
            Create
          </button>
        </div>

        <table className="w-full border-collapse text-left">
          <thead>
            <tr className="border-b">
              <th className="py-1 pr-3">Name</th>
              <th className="py-1 pr-3">Status</th>
              <th className="py-1 pr-3">Root</th>
              <th className="py-1 pr-3">Last opened</th>
              <th className="py-1">Actions</th>
            </tr>
          </thead>
          <tbody>
            {workspaces.length === 0 ? (
              <tr>
                <td className="py-2 text-neutral-500" colSpan={5}>
                  No workspaces yet.
                </td>
              </tr>
            ) : (
              workspaces.map((workspace) => (
                <tr key={workspace.id} className="border-b">
                  <td className="py-1 pr-3">{workspace.name}</td>
                  <td className="py-1 pr-3">{workspace.status}</td>
                  <td className="max-w-64 truncate py-1 pr-3">
                    {workspace.root_path ?? "—"}
                  </td>
                  <td className="py-1 pr-3">
                    {workspace.last_opened_at
                      ? new Date(workspace.last_opened_at).toLocaleString()
                      : "never"}
                  </td>
                  <td className="flex gap-2 py-1">
                    <button
                      className="rounded border px-2 py-0.5"
                      onClick={() =>
                        run(async () => {
                          await hub.workspaceOpen(workspace.id);
                          setWorkspaceId(workspace.id);
                        })
                      }
                    >
                      Open
                    </button>
                    <button
                      className="rounded border px-2 py-0.5"
                      onClick={() =>
                        run(() => hub.workspaceArchive(workspace.id))
                      }
                    >
                      Archive
                    </button>
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </section>

      <section className="flex flex-col gap-3">
        <div className="flex items-center gap-3">
          <h2 className="font-semibold">Projects</h2>
          <select
            className="rounded border px-2 py-1"
            value={workspaceId}
            onChange={(event) => {
              setWorkspaceId(event.target.value);
              setProjectId("");
              setPlanTree(null);
            }}
          >
            <option value="">select workspace</option>
            {workspaces.map((w) => (
              <option key={w.id} value={w.id}>
                {w.name}
              </option>
            ))}
          </select>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <input
            className="rounded border px-2 py-1"
            placeholder="project name"
            value={projectName}
            onChange={(event) => setProjectName(event.target.value)}
          />
          <input
            className="min-w-64 rounded border px-2 py-1"
            placeholder="git repo folder"
            value={repoPath}
            onChange={(event) => setRepoPath(event.target.value)}
          />
          <button
            className="rounded border px-2 py-1"
            onClick={() =>
              run(async () => {
                const picked = await hub.workspacePickFolder();
                if (picked) setRepoPath(picked);
              })
            }
          >
            Pick repo
          </button>
          <button
            className="rounded border px-2 py-1"
            disabled={!workspaceId || !projectName.trim() || !repoPath.trim()}
            onClick={() =>
              run(async () => {
                await hub.projectCreate(
                  workspaceId,
                  projectName,
                  repoPath,
                );
                setProjectName("");
                setRepoPath("");
              })
            }
          >
            Create project
          </button>
        </div>
        <table className="w-full border-collapse text-left">
          <thead>
            <tr className="border-b">
              <th className="py-1 pr-3">Name</th>
              <th className="py-1 pr-3">Status</th>
              <th className="py-1 pr-3">Repo</th>
              <th className="py-1 pr-3">Branch</th>
              <th className="py-1">Actions</th>
            </tr>
          </thead>
          <tbody>
            {projects.length === 0 ? (
              <tr>
                <td className="py-2 text-neutral-500" colSpan={5}>
                  No projects in this workspace.
                </td>
              </tr>
            ) : (
              projects.map((project) => (
                <tr key={project.id} className="border-b">
                  <td className="py-1 pr-3">{project.name}</td>
                  <td className="py-1 pr-3">
                    {project.status}
                    {project.paused_reason ? ` (${project.paused_reason})` : ""}
                  </td>
                  <td className="max-w-64 truncate py-1 pr-3">
                    {project.repo_path ?? "—"}
                  </td>
                  <td className="py-1 pr-3">
                    {project.integration_branch ?? "—"}
                  </td>
                  <td className="flex gap-2 py-1">
                    <button
                      className="rounded border px-2 py-0.5"
                      onClick={() => run(() => loadProject(project.id))}
                    >
                      Select
                    </button>
                    <button
                      className="rounded border px-2 py-0.5"
                      disabled={project.status !== "paused"}
                      onClick={() =>
                        run(() => hub.projectResume(project.id))
                      }
                    >
                      Resume
                    </button>
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </section>

      {projectId ? (
        <section className="flex flex-col gap-3">
          <h2 className="font-semibold">Plan</h2>
          <div className="flex flex-col gap-2">
            <textarea
              className="min-h-24 rounded border px-2 py-1 font-mono text-xs"
              placeholder="Paste a plan draft JSON (schema_version 1)"
              value={planDraft}
              onChange={(event) => setPlanDraft(event.target.value)}
            />
            <div className="flex flex-wrap gap-2">
              <button
                className="rounded border px-2 py-0.5"
                disabled={!planDraft.trim()}
                onClick={() =>
                  run(async () => {
                    await hub.planImport(projectId, JSON.parse(planDraft));
                  })
                }
              >
                Import plan
              </button>
              {planTree && planTree.plan.status === "draft" ? (
                <button
                  className="rounded border px-2 py-0.5"
                  onClick={() =>
                    run(() => hub.planLock(planTree.plan.id))
                  }
                >
                  Lock plan
                </button>
              ) : null}
              {planTree ? (
                <span className="text-xs text-neutral-500">
                  plan {planTree.plan.id.slice(0, 8)} v{planTree.plan.version} ·{" "}
                  {planTree.plan.status}
                </span>
              ) : null}
            </div>
          </div>

          {planTree ? (
            <div className="flex flex-col gap-2">
              {planTree.stages.map((stage) => (
                <div key={stage.id} className="rounded border p-2">
                  <div className="flex items-center gap-2">
                    <strong>
                      {stage.ordinal}. {stage.name}
                    </strong>
                    <span className="rounded bg-neutral-100 px-1.5 text-xs">
                      {stage.status}
                    </span>
                    {stage.exit_criteria.length > 0 &&
                    stage.status === "active" ? (
                      <button
                        className="rounded border px-2 py-0.5 text-xs"
                        onClick={() =>
                          run(() => hub.stageSignOff(stage.id))
                        }
                      >
                        Sign off stage
                      </button>
                    ) : null}
                  </div>
                  {stage.phases.map((phase) => (
                    <div key={phase.id} className="ml-4 mt-1 text-xs">
                      <span className="font-medium">
                        {phase.ordinal}. {phase.name}
                      </span>{" "}
                      <span className="text-neutral-500">{phase.status}</span>
                      <ul className="ml-3">
                        {phase.tasks.map((task) => (
                          <li key={task.id} className="flex gap-2">
                            <button
                              className="underline"
                              onClick={() =>
                                run(() => openTask(task))
                              }
                            >
                              {task.title}
                            </button>
                            <span className="text-neutral-500">
                              {task.state}
                              {task.merge_status !== "not_ready"
                                ? ` · merge:${task.merge_status}`
                                : ""}
                              {task.block_reason
                                ? ` · blocked:${task.block_reason}`
                                : ""}
                            </span>
                          </li>
                        ))}
                      </ul>
                    </div>
                  ))}
                </div>
              ))}
            </div>
          ) : (
            <p className="text-neutral-500">
              No current plan version. Import a plan draft to start.
            </p>
          )}
        </section>
      ) : null}

      <section className="flex flex-col gap-3">
        <h2 className="font-semibold">Tasks</h2>
        <table className="w-full border-collapse text-left text-xs">
          <thead>
            <tr className="border-b">
              <th className="py-1 pr-3">Title</th>
              <th className="py-1 pr-3">State</th>
              <th className="py-1 pr-3">Agent</th>
              <th className="py-1 pr-3">Rej</th>
              <th className="py-1 pr-3">Merge</th>
              <th className="py-1 pr-3">Lease</th>
              <th className="py-1">Actions</th>
            </tr>
          </thead>
          <tbody>
            {tasks.length === 0 ? (
              <tr>
                <td className="py-2 text-neutral-500" colSpan={7}>
                  No tasks for this plan.
                </td>
              </tr>
            ) : (
              tasks.map((task) => {
                const lease = leases[task.id];
                return (
                  <tr key={task.id} className="border-b align-top">
                    <td className="py-1 pr-3">{task.title}</td>
                    <td className="py-1 pr-3">
                      {task.state}
                      {task.block_reason ? ` (${task.block_reason})` : ""}
                    </td>
                    <td className="py-1 pr-3">
                      {task.assigned_agent_id
                        ? task.assigned_agent_id.slice(0, 8)
                        : "—"}
                    </td>
                    <td className="py-1 pr-3">{task.rejection_count}</td>
                    <td className="py-1 pr-3">
                      {task.merge_status}
                      {task.merge_error ? (
                        <span className="text-red-700">
                          {" "}
                          {task.merge_error}
                        </span>
                      ) : null}
                    </td>
                    <td className="py-1 pr-3 font-mono">
                      {lease ? countdown(lease.expires_at - now) : "—"}
                    </td>
                    <td className="flex flex-wrap gap-1 py-1">
                      <button
                        className="rounded border px-2 py-0.5"
                        onClick={() => run(() => openTask(task))}
                      >
                        History
                      </button>
                      {lease ? (
                        <button
                          className="rounded border px-2 py-0.5"
                          onClick={() =>
                            run(() => hub.taskForceRelease(task.id))
                          }
                        >
                          Force release
                        </button>
                      ) : null}
                      {task.state === "blocked" ? (
                        <button
                          className="rounded border px-2 py-0.5"
                          onClick={() => run(() => hub.taskResume(task.id))}
                        >
                          Resume
                        </button>
                      ) : null}
                      {task.state === "approved" &&
                      task.merge_status !== "merged" ? (
                        <button
                          className="rounded border px-2 py-0.5"
                          onClick={() => run(() => hub.mergeRetry(task.id))}
                        >
                          Retry merge
                        </button>
                      ) : null}
                    </td>
                  </tr>
                );
              })
            )}
          </tbody>
        </table>

        {selectedTask ? (
          <div className="rounded border p-2">
            <div className="flex items-center justify-between">
              <strong>
                {selectedTask.title} · {selectedTask.state}
              </strong>
              <button
                className="rounded border px-2 py-0.5 text-xs"
                onClick={() => {
                  setSelectedTask(null);
                  setHistory([]);
                }}
              >
                Close
              </button>
            </div>
            <table className="mt-2 w-full border-collapse text-left text-xs">
              <thead>
                <tr className="border-b">
                  <th className="py-1 pr-3">Time</th>
                  <th className="py-1 pr-3">Event</th>
                  <th className="py-1 pr-3">From → To</th>
                  <th className="py-1 pr-3">Actor</th>
                  <th className="py-1">Reason</th>
                </tr>
              </thead>
              <tbody>
                {history.map((transition) => (
                  <tr key={transition.id} className="border-b">
                    <td className="py-1 pr-3">
                      {new Date(transition.ts).toLocaleTimeString()}
                    </td>
                    <td className="py-1 pr-3 font-mono">{transition.event}</td>
                    <td className="py-1 pr-3">
                      {transition.from_state} → {transition.to_state}
                    </td>
                    <td className="py-1 pr-3">
                      {transition.actor_type}
                      {transition.actor_id
                        ? `:${transition.actor_id.slice(0, 8)}`
                        : ""}
                    </td>
                    <td className="py-1">{transition.reason ?? "—"}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : null}
      </section>

      <section className="flex flex-col gap-3">
        <h2 className="font-semibold">Escalations</h2>
        {escalations.length === 0 ? (
          <p className="text-neutral-500">No escalations.</p>
        ) : (
          <table className="w-full border-collapse text-left text-xs">
            <thead>
              <tr className="border-b">
                <th className="py-1 pr-3">Task</th>
                <th className="py-1 pr-3">Level</th>
                <th className="py-1 pr-3">Status</th>
                <th className="py-1">Actions</th>
              </tr>
            </thead>
            <tbody>
              {escalations.map((escalation) => (
                <tr key={escalation.id} className="border-b">
                  <td className="py-1 pr-3 font-mono">
                    {escalation.task_id.slice(0, 8)}
                  </td>
                  <td className="py-1 pr-3">{escalation.level}</td>
                  <td className="py-1 pr-3">
                    {escalation.status}
                    {escalation.resolution
                      ? ` (${escalation.resolution})`
                      : ""}
                  </td>
                  <td className="flex gap-1 py-1">
                    {escalation.status === "open" ? (
                      <>
                        <button
                          className="rounded border px-2 py-0.5"
                          onClick={() =>
                            run(() =>
                              hub.escalationResolve(
                                escalation.id,
                                "reset_counter",
                              ),
                            )
                          }
                        >
                          Reset counter
                        </button>
                        <button
                          className="rounded border px-2 py-0.5"
                          onClick={() =>
                            run(() =>
                              hub.escalationResolve(
                                escalation.id,
                                "reassign",
                              ),
                            )
                          }
                        >
                          Reassign
                        </button>
                        <button
                          className="rounded border px-2 py-0.5"
                          onClick={() =>
                            run(() =>
                              hub.escalationResolve(
                                escalation.id,
                                "cancel_hold",
                              ),
                            )
                          }
                        >
                          Cancel hold
                        </button>
                      </>
                    ) : null}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </section>

      <section className="flex flex-col gap-3">
        <h2 className="font-semibold">Cost meters</h2>
        <table className="w-full border-collapse text-left text-xs">
          <thead>
            <tr className="border-b">
              <th className="py-1 pr-3">Scope</th>
              <th className="py-1 pr-3">Used tokens / limit</th>
              <th className="py-1 pr-3">Used cost / limit (micro-USD)</th>
              <th className="py-1 pr-3">Action</th>
              <th className="py-1">Warn %</th>
            </tr>
          </thead>
          <tbody>
            {meters.length === 0 ? (
              <tr>
                <td className="py-2 text-neutral-500" colSpan={5}>
                  No budgets configured.
                </td>
              </tr>
            ) : (
              meters.map((meter) => (
                <tr key={meter.budget.id} className="border-b">
                  <td className="py-1 pr-3">
                    {meter.budget.scope}:{meter.budget.scope_id.slice(0, 8)}
                  </td>
                  <td className="py-1 pr-3">
                    {meter.used_tokens} / {meter.budget.token_limit ?? "∞"}
                  </td>
                  <td className="py-1 pr-3">
                    {meter.used_cost_micro_usd} /{" "}
                    {meter.budget.cost_limit_micro_usd ?? "∞"}
                  </td>
                  <td className="py-1 pr-3">
                    {meter.budget.over_limit_action}
                  </td>
                  <td className="py-1">{meter.budget.warn_threshold_pct}</td>
                </tr>
              ))
            )}
          </tbody>
        </table>
        <div className="flex flex-wrap items-center gap-2">
          <input
            className="w-24 rounded border px-2 py-1"
            value={usageTokens}
            onChange={(event) => setUsageTokens(event.target.value)}
            placeholder="tokens"
          />
          <button
            className="rounded border px-2 py-0.5"
            disabled={!projectId}
            onClick={() =>
              run(async () => {
                const tokens = Number(usageTokens);
                await hub.reportUsage({
                  project_id: projectId,
                  task_id: selectedTask?.id ?? null,
                  stage_id: null,
                  agent_id: null,
                  provider: "openai",
                  model: "gpt-4o-mini",
                  input_tokens: tokens,
                  output_tokens: 0,
                  cached_tokens: 0,
                  cost_micro_usd: null,
                  source: "dev_console",
                });
              })
            }
          >
            Report usage (gpt-4o-mini)
          </button>
          <input
            className="w-32 rounded border px-2 py-1"
            value={budgetLimit}
            onChange={(event) => setBudgetLimit(event.target.value)}
            placeholder="cost limit"
          />
          <select
            className="rounded border px-2 py-1"
            value={budgetAction}
            onChange={(event) => setBudgetAction(event.target.value)}
          >
            <option value="pause_task">pause_task</option>
            <option value="pause_project">pause_project</option>
            <option value="notify">notify</option>
          </select>
          <button
            className="rounded border px-2 py-0.5"
            disabled={!projectId || !selectedTask}
            onClick={() =>
              run(() =>
                hub.budgetSet({
                  id: null,
                  scope: "task",
                  scope_id: selectedTask?.id ?? "",
                  token_limit: null,
                  cost_limit_micro_usd: Number(budgetLimit),
                  warn_threshold_pct: 80,
                  over_limit_action: budgetAction,
                }),
              )
            }
          >
            Set task budget (select a task first)
          </button>
        </div>
      </section>

      <section className="flex flex-col gap-3">
        <h2 className="font-semibold">Agents</h2>
        <div className="flex flex-wrap items-center gap-2">
          <input
            className="rounded border px-2 py-1"
            value={agentName}
            onChange={(event) => setAgentName(event.target.value)}
            placeholder="agent name"
          />
          <select
            className="rounded border px-2 py-1"
            value={agentTier}
            onChange={(event) =>
              setAgentTier(event.target.value as AgentTier)
            }
          >
            <option value="worker">worker</option>
            <option value="specialist">specialist</option>
            <option value="reviewer">reviewer</option>
            <option value="leader">leader</option>
          </select>
          <button
            className="rounded border px-2 py-0.5"
            disabled={!agentName.trim()}
            onClick={() =>
              run(async () => {
                const issued = await hub.agentTokenIssue({
                  name: agentName,
                  provider: "openai",
                  model: "gpt-4o-mini",
                  tier: agentTier,
                });
                setIssuedToken(issued.token);
              })
            }
          >
            Issue token
          </button>
        </div>
        {issuedToken ? (
          <p className="rounded border border-amber-300 bg-amber-50 p-2 font-mono text-xs break-all">
            Token (shown once): {issuedToken}
          </p>
        ) : null}
        <table className="w-full border-collapse text-left text-xs">
          <thead>
            <tr className="border-b">
              <th className="py-1 pr-3">Name</th>
              <th className="py-1 pr-3">Tier</th>
              <th className="py-1 pr-3">Status</th>
              <th className="py-1">Actions</th>
            </tr>
          </thead>
          <tbody>
            {agents.length === 0 ? (
              <tr>
                <td className="py-2 text-neutral-500" colSpan={4}>
                  No agents yet.
                </td>
              </tr>
            ) : (
              agents.map((agent) => (
                <tr key={agent.id} className="border-b">
                  <td className="py-1 pr-3">{agent.name}</td>
                  <td className="py-1 pr-3">{agent.tier}</td>
                  <td className="py-1 pr-3">{agent.status}</td>
                  <td className="py-1">
                    <button
                      className="rounded border px-2 py-0.5"
                      disabled={agent.status === "revoked"}
                      onClick={() =>
                        run(() => hub.agentTokenRevoke(agent.id))
                      }
                    >
                      Revoke
                    </button>
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </section>

      <section className="flex flex-col gap-3">
        <div className="flex items-center gap-3">
          <h2 className="font-semibold">MCP server</h2>
          <button
            className="rounded border px-2 py-0.5"
            disabled={mcp?.running}
            onClick={() => run(() => hub.mcpStart())}
          >
            Start
          </button>
          <button
            className="rounded border px-2 py-0.5"
            disabled={!mcp?.running}
            onClick={() => run(() => hub.mcpStop())}
          >
            Stop
          </button>
        </div>
        {mcp ? (
          <p className="rounded border border-neutral-300 bg-neutral-50 p-2 font-mono text-xs">
            {mcp.running
              ? `Running at ${mcp.url} (port ${mcp.port})`
              : `Stopped on port ${mcp.port ?? "unset"}`}
            {mcp.error ? ` | Error: ${mcp.error}` : ""}
          </p>
        ) : null}
      </section>

      <section className="flex flex-col gap-3">
        <div className="flex items-center gap-3">
          <h2 className="font-semibold">Audit log & diagnostics</h2>
          <button
            className="rounded border px-2 py-0.5"
            onClick={() =>
              run(async () => {
                setVerify(await hub.auditVerify());
              })
            }
          >
            Verify chain
          </button>
          <button
            className="rounded border px-2 py-0.5"
            onClick={() =>
              run(async () => {
                setIntegrity(await hub.dbIntegrityCheck());
              })
            }
          >
            DB integrity check
          </button>
          <button
            className="rounded border px-2 py-0.5"
            onClick={() =>
              run(async () => {
                setRecovery(await hub.recoveryRun());
              })
            }
          >
            Run recovery
          </button>
        </div>

        {verify ? (
          <p
            className={
              verify.ok
                ? "rounded border border-green-300 bg-green-50 p-2"
                : "rounded border border-red-300 bg-red-50 p-2"
            }
          >
            Chain {verify.ok ? "OK" : "BROKEN"}
            {verify.first_bad_seq !== null
              ? ` at seq ${verify.first_bad_seq}`
              : ""}{" "}
            ({verify.checked} rows checked)
          </p>
        ) : null}

        {integrity ? (
          <p
            className={
              integrity.ok
                ? "rounded border border-green-300 bg-green-50 p-2"
                : "rounded border border-red-300 bg-red-50 p-2"
            }
          >
            {integrity.ok
              ? "Database integrity OK."
              : `Integrity: ${integrity.integrity.join("; ")} | FKs: ${integrity.foreign_keys.join("; ")} | Inconsistent tasks: ${integrity.inconsistent_tasks.join(", ")}`}
          </p>
        ) : null}

        {recovery ? (
          <p className="rounded border border-neutral-300 bg-neutral-50 p-2 text-xs">
            Recovery: expired leases {recovery.expired_leases.length}, orphan
            worktrees {recovery.orphan_worktrees.length}, inconsistent tasks{" "}
            {recovery.inconsistent_tasks.length}, merge retries{" "}
            {recovery.merge_retries.length}.
          </p>
        ) : null}

        <table className="w-full border-collapse text-left text-xs">
          <thead>
            <tr className="border-b">
              <th className="py-1 pr-3">Seq</th>
              <th className="py-1 pr-3">Time</th>
              <th className="py-1 pr-3">Actor</th>
              <th className="py-1 pr-3">Action</th>
              <th className="py-1 pr-3">Entity</th>
              <th className="py-1">Hash</th>
            </tr>
          </thead>
          <tbody>
            {audit.map((record) => (
              <tr key={record.seq} className="border-b align-top">
                <td className="py-1 pr-3">{record.seq}</td>
                <td className="py-1 pr-3">
                  {new Date(record.ts).toLocaleString()}
                </td>
                <td className="py-1 pr-3">
                  {record.actor_type}
                  {record.actor_id ? `:${record.actor_id}` : ""}
                </td>
                <td className="py-1 pr-3 font-mono">{record.action}</td>
                <td className="py-1 pr-3">
                  {record.entity_type}
                  {record.entity_id ? `:${record.entity_id.slice(0, 8)}` : ""}
                </td>
                <td className="py-1 font-mono">{record.hash.slice(0, 12)}…</td>
              </tr>
            ))}
          </tbody>
        </table>
      </section>
    </main>
  );
}

function countdown(remainingMs: number): string {
  if (remainingMs <= 0) return "expired";
  const totalSeconds = Math.floor(remainingMs / 1000);
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return `${minutes}:${String(seconds).padStart(2, "0")}`;
}

function describe(error: unknown): string {
  if (error instanceof HubError) return `${error.code}: ${error.message}`;
  return String(error);
}
