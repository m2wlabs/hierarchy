"use client";

import { useMemo, useState } from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import EmptyState from "@/components/ui/EmptyState";
import IconButton from "@/components/ui/IconButton";
import Input from "@/components/ui/Input";
import ReviewFileRow from "@/components/ui/ReviewFileRow";
import Search from "@/components/ui/Search";
import Select from "@/components/ui/Select";
import StatusBadge from "@/components/ui/StatusBadge";
import { HubErrorAlert, LoadingLine } from "@/components/dashboard/HubStates";
import { hub, type EscalationAction } from "@/lib/hub/client";
import { useHub, useHubMutation, useHubQuery } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";
import { formatTime, parseDiffFiles, stateTone } from "./rightPaneUtils";

function fileIcon(path: string): { icon: "file-code" | "braces" | "photo" | "file"; tone: "muted" | "info" | "warning" } {
  if (/\.(png|jpg|jpeg|webp|gif|svg)$/i.test(path)) return { icon: "photo", tone: "muted" };
  if (/\.(css|json|toml|yaml|yml)$/i.test(path)) return { icon: "braces", tone: "info" };
  if (/\.(tsx?|jsx?|rs|py|md)$/i.test(path)) return { icon: "file-code", tone: "info" };
  return { icon: "file", tone: "muted" };
}

export default function ReviewPane({
  selectedTaskId,
  onSelectTask,
  onClearSelection,
}: {
  selectedTaskId: string | null;
  onSelectTask: (taskId: string) => void;
  onClearSelection: () => void;
}) {
  const { available } = useHub();
  const { project } = useHubWorkspace();
  const planId = project?.current_plan_version_id ?? null;
  const reviewQuery = useHubQuery(`reviewQueue:${planId ?? "none"}`, () => hub.reviewQueue(planId ?? undefined), { enabled: available });
  const taskQuery = useHubQuery(`task:${selectedTaskId ?? "none"}`, () => hub.taskGet(selectedTaskId ?? ""), { enabled: available && selectedTaskId !== null });
  const diffQuery = useHubQuery(`diff:${selectedTaskId ?? "none"}`, () => hub.gitTaskDiff(selectedTaskId ?? ""), { enabled: available && selectedTaskId !== null });
  const evidenceQuery = useHubQuery(`evidence:${selectedTaskId ?? "none"}`, () => hub.evidenceList(selectedTaskId ?? ""), { enabled: available && selectedTaskId !== null });
  const artifactsQuery = useHubQuery(`artifacts:${selectedTaskId ?? "none"}`, () => hub.artifactsList(selectedTaskId ?? ""), { enabled: available && selectedTaskId !== null });
  const vaultQuery = useHubQuery("vault", () => hub.vaultVerify(), { enabled: available && selectedTaskId !== null });
  const reviewsQuery = useHubQuery("reviewRequests:list", () => hub.reviewRequestsList(), { enabled: available && selectedTaskId !== null });
  const policyQuery = useHubQuery(`reviewPolicy:task:${selectedTaskId ?? "none"}`, () => hub.reviewPolicyEffective(selectedTaskId ?? ""), { enabled: available && selectedTaskId !== null });
  const agentsQuery = useHubQuery("agents", () => hub.agentList(), { enabled: available && selectedTaskId !== null });
  const escalationsQuery = useHubQuery("escalations", () => hub.escalationList(), { enabled: available && selectedTaskId !== null });
  const [expandedFile, setExpandedFile] = useState<string | null>(null);
  const [searchOpen, setSearchOpen] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [feedback, setFeedback] = useState("");
  const [agentChoice, setAgentChoice] = useState("");
  const [escalationAction, setEscalationAction] = useState<EscalationAction>("reset_counter");
  const [notice, setNotice] = useState<string | null>(null);

  const decide = useHubMutation((approved: boolean, inspected: { id: string; checksum_sha256: string }[]) =>
    hub.reviewHumanDecide(selectedTaskId ?? "", approved, feedback.trim() || null, inspected),
  );
  const reassign = useHubMutation((toAgentId?: string) => hub.reviewReassign(selectedTaskId ?? "", toAgentId));
  const pinReviewer = useHubMutation((agentId?: string) => hub.reviewPin(selectedTaskId ?? "", agentId));
  const retryMerge = useHubMutation(() => hub.mergeRetry(selectedTaskId ?? ""));
  const forceRelease = useHubMutation(() => hub.taskForceRelease(selectedTaskId ?? ""));
  const resolveEsc = useHubMutation((id: string, action: EscalationAction, note?: string) =>
    hub.escalationResolve(id, action, note),
  );

  const queue = useMemo(() => reviewQuery.data ?? [], [reviewQuery.data]);
  const task = taskQuery.data;
  const evidence = evidenceQuery.data ?? [];
  const artifacts = artifactsQuery.data ?? [];
  const reviews = (reviewsQuery.data ?? []).filter((item) => item.task_id === selectedTaskId);
  const taskEscalations = (escalationsQuery.data ?? []).filter(
    (item) => item.task_id === selectedTaskId && item.status === "open",
  );
  const allFiles = useMemo(() => parseDiffFiles(diffQuery.data?.diff ?? ""), [diffQuery.data?.diff]);
  const files = useMemo(() => {
    const needle = searchQuery.trim().toLowerCase();
    if (!needle) return allFiles;
    return allFiles.filter((file) => file.path.toLowerCase().includes(needle));
  }, [allFiles, searchQuery]);
  const filteredQueue = useMemo(() => {
    const needle = searchQuery.trim().toLowerCase();
    if (!needle) return queue;
    return queue.filter((item) =>
      `${item.title} ${item.id} ${item.assigned_agent_id ?? ""}`.toLowerCase().includes(needle),
    );
  }, [queue, searchQuery]);
  const additions = allFiles.reduce((sum, file) => sum + file.additions, 0);
  const deletions = allFiles.reduce((sum, file) => sum + file.deletions, 0);
  const inspected = evidence.map((item) => ({ id: item.id, checksum_sha256: item.checksum_sha256 }));
  const branch = task?.branch_name ?? project?.integration_branch ?? project?.base_branch ?? "—";
  const agentOptions = (agentsQuery.data ?? []).filter((agent) => agent.status === "active").map((agent) => `${agent.name} · ${agent.tier}`);

  const scopeValue = selectedTaskId ? "Task Diff" : "Review Queue";
  const changeScope = (value: string) => {
    if (value === "Review Queue") {
      onClearSelection();
      return;
    }
    if (!selectedTaskId && queue.length > 0) onSelectTask(queue[0].id);
  };

  const submitDecision = async (approved: boolean) => {
    setNotice(null);
    const result = await decide.run(approved, inspected);
    if (result) setNotice(approved ? "Review approved." : "Review rejected.");
  };

  const submitReassign = async () => {
    setNotice(null);
    const target = (agentsQuery.data ?? []).find((agent) => `${agent.name} · ${agent.tier}` === agentChoice);
    const result = await reassign.run(target?.id);
    if (result) setNotice("Review reassigned.");
  };

  return (
    <section className="right-pane right-pane--review" aria-label="Review">
      <header className="right-pane__bar right-pane__bar--review">
        <div className="right-pane__bar-left">
          <Select size="sm" options={["Review Queue", "Task Diff"]} value={scopeValue} onChange={changeScope} className="right-pane__scope-select" />
          {selectedTaskId ? (
            <span className="right-pane__diff-stats">
              <span className="right-pane__diff-add">+{additions}</span>
              <span className="right-pane__diff-del">-{deletions}</span>
            </span>
          ) : null}
        </div>
        <div className="right-pane__bar-right">
          <Button tone="primary" size="compact" className="right-pane__commit-btn" disabled={!selectedTaskId || decide.pending || evidence.length === 0} onClick={() => void submitDecision(true)}>
            Approve
          </Button>
          <IconButton icon="dots-vertical" label="Review options" size={22} iconSize={14} />
          <IconButton
            icon="search"
            label="Search review"
            size={22}
            iconSize={14}
            tone={searchOpen ? "solid" : "ghost"}
            onClick={() => setSearchOpen((open) => !open)}
          />
          <IconButton
            icon="list-details"
            label="Review queue"
            size={22}
            iconSize={14}
            onClick={() => onClearSelection()}
          />
        </div>
      </header>
      {searchOpen ? (
        <div className="right-pane__search-strip">
          <Search
            placeholder={selectedTaskId ? "Filter changed files…" : "Filter review queue…"}
            value={searchQuery}
            onChange={setSearchQuery}
            shortcut=""
            size="sm"
            radius="sm"
          />
        </div>
      ) : null}

      {selectedTaskId ? (
        <>
          <div className="right-pane__scroll">
            {taskQuery.loading && !task ? <LoadingLine /> : null}
            {taskQuery.error ? <HubErrorAlert error={taskQuery.error} onRetry={taskQuery.refresh} /> : null}
            {task ? (
              <section className="right-pane__task-summary">
                <div className="right-pane__task-heading">
                  <h2>{task.title}</h2>
                  <StatusBadge status={stateTone(task.state)}>{task.state.replace(/_/g, " ")}</StatusBadge>
                </div>
                <p className="right-pane__mono">{task.id.slice(0, 8)} · {branch} · merge {task.merge_status}</p>
                {task.block_reason ? <Alert tone="warning" title="Task blocked" text={task.block_reason} /> : null}
                {policyQuery.data ? (
                  <p className="right-pane__meta-line">
                    Policy: min tier {policyQuery.data.min_tier} · approvals {policyQuery.data.approvals_required}
                    {policyQuery.data.require_human_approval ? " · human approval required" : ""}
                  </p>
                ) : null}
                {reviews.length ? reviews.map((review) => (
                  <p key={review.id} className="right-pane__meta-line">{review.status} · claimed by {review.claimed_by ?? "nobody"}</p>
                )) : <p className="right-pane__meta-line">No open review request.</p>}
              </section>
            ) : null}

            <section className="right-pane__section right-pane__section--files" aria-label="Changed files">
              <header className="right-pane__section-heading">
                <h3>Changed files</h3>
                <span className="right-pane__mono">{files.length} files</span>
              </header>
              {diffQuery.loading && !diffQuery.data ? <LoadingLine label="Loading diff…" /> : null}
              {diffQuery.error ? <HubErrorAlert error={diffQuery.error} onRetry={diffQuery.refresh} /> : null}
              {diffQuery.data?.truncated ? <Alert tone="info" title="Diff truncated" text="The diff is capped at 256 KiB." /> : null}
              {files.length ? files.map((file) => {
                const meta = fileIcon(file.path);
                const expanded = expandedFile === file.path;
                return (
                  <div key={file.path} className="right-pane__file-group">
                    <ReviewFileRow
                      icon={meta.icon}
                      iconTone={meta.tone}
                      fileName={file.fileName}
                      directory={file.directory}
                      additions={file.additions}
                      deletions={file.deletions}
                      expanded={expanded}
                      onClick={() => setExpandedFile(expanded ? null : file.path)}
                    />
                    {expanded ? (
                      <div className="right-pane__diff">
                        <div className="right-pane__diff-head">
                          <span className="right-pane__mono">@@ {file.path} @@</span>
                          <StatusBadge status={stateTone(task?.state ?? "pending")}>{task?.state.replace(/_/g, " ") ?? "Pending"}</StatusBadge>
                        </div>
                        <div className="right-pane__diff-lines">
                          {file.lines.map((line, index) => (
                            <div key={`${index}-${line.text}`} className={`right-pane__diff-line right-pane__diff-line--${line.kind}`}>
                              <span className="right-pane__diff-ln">{index + 1}</span>
                              <code>{line.text}</code>
                            </div>
                          ))}
                        </div>
                      </div>
                    ) : null}
                  </div>
                );
              }) : !diffQuery.loading && !diffQuery.error ? (
                <EmptyState icon="file-diff" title="No diff available" text="This task has no git diff yet. Evidence and artifacts are listed below." />
              ) : null}
            </section>

            <section className="right-pane__section" aria-label="Evidence">
              <header className="right-pane__section-heading">
                <h3>Evidence</h3>
                <span className="right-pane__mono">{evidence.length} items</span>
              </header>
              {evidenceQuery.error ? <HubErrorAlert error={evidenceQuery.error} onRetry={evidenceQuery.refresh} /> : null}
              {evidence.length === 0 ? <p className="right-pane__empty-note">No evidence posted yet.</p> : evidence.map((item) => (
                <div key={item.id} className="right-pane__evidence-row">
                  <span className="right-pane__mono">{item.kind}</span>
                  <span>{item.checksum_sha256.slice(0, 12)}…</span>
                  <span className="right-pane__mono">{formatTime(item.created_at)}</span>
                </div>
              ))}
              {artifacts.length ? (
                <div className="right-pane__artifact-list">
                  {artifacts.map((artifact) => (
                    <div key={artifact.id} className="right-pane__evidence-row">
                      <span>{artifact.filename ?? artifact.id}</span>
                      <span className="right-pane__mono">{artifact.kind} · {artifact.size_bytes} B</span>
                    </div>
                  ))}
                </div>
              ) : null}
            </section>

            <section className="right-pane__section" aria-label="Human review decision">
              <header className="right-pane__section-heading"><h3>Human review decision</h3></header>
              {vaultQuery.data ? (
                <p className="right-pane__meta-line">Vault {vaultQuery.data.ok ? "verified" : "has issues"} · {vaultQuery.data.checked} checked</p>
              ) : null}
              {vaultQuery.error ? <HubErrorAlert error={vaultQuery.error} onRetry={vaultQuery.refresh} /> : null}
              <Input label="Review feedback" hint="Optional; stored with the transition" value={feedback} onChange={(event) => setFeedback(event.target.value)} />
              <p className="right-pane__meta-line">{inspected.length} evidence item{inspected.length === 1 ? "" : "s"} will be submitted with its checksum.</p>
              {decide.error ? <HubErrorAlert error={decide.error} /> : null}
              {reassign.error ? <HubErrorAlert error={reassign.error} /> : null}
              {pinReviewer.error ? <HubErrorAlert error={pinReviewer.error} /> : null}
              {retryMerge.error ? <HubErrorAlert error={retryMerge.error} /> : null}
              {forceRelease.error ? <HubErrorAlert error={forceRelease.error} /> : null}
              {resolveEsc.error ? <HubErrorAlert error={resolveEsc.error} /> : null}
              {notice ? <Alert tone="success" title="Review updated" text={notice} /> : null}
              <div className="right-pane__actions">
                <Button tone="primary" size="sm" disabled={decide.pending || evidence.length === 0} onClick={() => void submitDecision(true)}>Approve</Button>
                <Button tone="danger" size="sm" disabled={decide.pending || evidence.length === 0} onClick={() => void submitDecision(false)}>Reject</Button>
                {task && (task.merge_status === "failed" || task.merge_status === "conflict") ? (
                  <Button
                    tone="secondary"
                    size="sm"
                    disabled={retryMerge.pending}
                    onClick={async () => {
                      const res = await retryMerge.run();
                      if (res) {
                        setNotice(res.merged ? "Merge retry succeeded." : `Merge retry: ${res.message}`);
                        taskQuery.refresh();
                      }
                    }}
                  >
                    Retry merge
                  </Button>
                ) : null}
                {task && (task.state === "claimed" || task.state === "in_progress") ? (
                  <Button
                    tone="ghost"
                    size="sm"
                    disabled={forceRelease.pending}
                    onClick={async () => {
                      const res = await forceRelease.run();
                      if (res) {
                        setNotice("Lease force-released.");
                        taskQuery.refresh();
                      }
                    }}
                  >
                    Force release
                  </Button>
                ) : null}
              </div>
              <div className="right-pane__reassign">
                <Select label="Reassign or pin reviewer" options={agentOptions} value={agentChoice} onChange={setAgentChoice} disabled={agentOptions.length === 0} />
                <Button tone="secondary" size="sm" disabled={reassign.pending || agentOptions.length === 0} onClick={() => void submitReassign()}>Reassign</Button>
                <Button
                  tone="ghost"
                  size="sm"
                  disabled={pinReviewer.pending || agentOptions.length === 0}
                  onClick={async () => {
                    const target = (agentsQuery.data ?? []).find((agent) => `${agent.name} · ${agent.tier}` === agentChoice);
                    const res = await pinReviewer.run(target?.id);
                    if (res) setNotice(target ? `Pinned reviewer ${target.name}.` : "Cleared pinned reviewer.");
                  }}
                >
                  Pin
                </Button>
              </div>
              {taskEscalations.length > 0 ? (
                <div className="right-pane__escalation-box">
                  <h4 className="right-pane__mono">OPEN ESCALATIONS ({taskEscalations.length})</h4>
                  <Select
                    label="Escalation resolution"
                    options={["reset_counter", "reassign", "amend_feedback", "send_back_with_guidance", "cancel_hold"]}
                    value={escalationAction}
                    onChange={(val) => setEscalationAction(val as EscalationAction)}
                  />
                  {taskEscalations.map((esc) => (
                    <div key={esc.id} className="right-pane__evidence-row">
                      <span>{esc.reason ?? `Level ${esc.level} escalation`}</span>
                      <Button
                        tone="primary"
                        size="compact"
                        disabled={resolveEsc.pending}
                        onClick={async () => {
                          const res = await resolveEsc.run(esc.id, escalationAction, feedback.trim() || undefined);
                          if (res) {
                            setNotice("Escalation resolved.");
                            escalationsQuery.refresh();
                            taskQuery.refresh();
                          }
                        }}
                      >
                        Resolve
                      </Button>
                    </div>
                  ))}
                </div>
              ) : null}
            </section>
          </div>
          <footer className="right-pane__foot">
            <span>{files.length} files · Vault {vaultQuery.data?.ok ? "verified" : "unverified"} · {branch}</span>
            <span>{selectedTaskId.slice(0, 8)} · {branch}</span>
          </footer>
        </>
      ) : (
        <>
          <div className="right-pane__scroll">
            <section className="right-pane__section" aria-label="Review queue">
              <header className="right-pane__section-heading">
                <h3>Review queue</h3>
                <span className="right-pane__mono">{queue.length} tasks</span>
              </header>
              {reviewQuery.loading && !reviewQuery.data ? <LoadingLine /> : null}
              {reviewQuery.error ? <HubErrorAlert error={reviewQuery.error} onRetry={reviewQuery.refresh} /> : null}
              {!reviewQuery.loading && filteredQueue.length === 0 ? <EmptyState icon="files" title="Review queue is empty" text="Tasks that need human review will appear here." /> : null}
              {filteredQueue.map((item) => (
                <button key={item.id} type="button" className="right-pane__queue-row" onClick={() => onSelectTask(item.id)}>
                  <span className="right-pane__queue-copy">
                    <strong>{item.title}</strong>
                    <small>{item.id.slice(0, 8)} · {item.assigned_agent_id ?? "Unassigned"}</small>
                  </span>
                  <StatusBadge status="in-review" />
                </button>
              ))}
            </section>
          </div>
          <footer className="right-pane__foot">
            <span>{queue.length} tasks · Vault unverified</span>
            <span>{project?.name ?? "Workspace"} · {project?.integration_branch ?? project?.base_branch ?? "—"}</span>
          </footer>
        </>
      )}
    </section>
  );
}
