"use client";

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import EmptyState from "@/components/ui/EmptyState";
import IconButton from "@/components/ui/IconButton";
import Input from "@/components/ui/Input";
import ReviewFileRow from "@/components/ui/ReviewFileRow";
import ScrollArea from "@/components/ui/ScrollArea";
import Search from "@/components/ui/Search";
import Select from "@/components/ui/Select";
import StatusBadge from "@/components/ui/StatusBadge";
import { TablerIcon } from "@/components/ui/Icon";
import { HubErrorAlert, LoadingLine } from "@/components/dashboard/HubStates";
import { hub, type EscalationAction } from "@/lib/hub/client";
import { useHub, useHubMutation, useHubQuery } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";
import { formatTime, parseDiffFiles, stateTone } from "./rightPaneUtils";

type ReviewScope = "uncommitted" | "branch" | "last-commit" | "staged" | "agent-edits" | "review-queue" | "task-diff";

type NumberedDiffLine = {
  kind: "meta" | "add" | "del" | "ctx";
  lineNo: string;
  text: string;
};

function fileIcon(path: string): { icon: "file-code" | "braces" | "photo" | "file"; tone: "muted" | "info" | "warning" } {
  if (/\.(png|jpg|jpeg|webp|gif|svg|ico)$/i.test(path)) return { icon: "photo", tone: "muted" };
  if (/\.(css|json|toml|yaml|yml)$/i.test(path)) return { icon: "braces", tone: "info" };
  if (/\.(rs)$/i.test(path)) return { icon: "file-code", tone: "warning" };
  if (/\.(tsx?|jsx?|py|md|aur)$/i.test(path)) return { icon: "file-code", tone: "info" };
  return { icon: "file", tone: "muted" };
}

function statusBadgeTone(status: string): "approved" | "in-progress" | "blocked" | "pending" {
  if (status === "added" || status === "untracked") return "approved";
  if (status === "deleted" || status === "conflicted") return "blocked";
  if (status === "modified" || status === "renamed") return "in-progress";
  return "pending";
}

function parseNumberedDiff(diff: string): NumberedDiffLine[] {
  if (!diff.trim()) return [];
  const rawLines = diff.split(/\r?\n/);
  const out: NumberedDiffLine[] = [];
  let oldLn = 0;
  let newLn = 0;
  let inHunk = false;

  for (const line of rawLines) {
    if (
      line.startsWith("diff --git ") ||
      line.startsWith("index ") ||
      line.startsWith("new file mode") ||
      line.startsWith("deleted file mode") ||
      line.startsWith("--- ") ||
      line.startsWith("+++ ")
    ) {
      continue;
    }
    const hunk = line.match(/^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/);
    if (hunk) {
      oldLn = Number(hunk[1]);
      newLn = Number(hunk[2]);
      inHunk = true;
      out.push({ kind: "meta", lineNo: "…", text: line });
      continue;
    }
    if (!inHunk) continue;
    if (line.startsWith("+")) {
      out.push({ kind: "add", lineNo: String(newLn), text: line });
      newLn += 1;
    } else if (line.startsWith("-")) {
      out.push({ kind: "del", lineNo: String(oldLn), text: line });
      oldLn += 1;
    } else if (line.startsWith("\\ No newline")) {
      out.push({ kind: "meta", lineNo: "", text: line });
    } else {
      out.push({ kind: "ctx", lineNo: String(newLn), text: line });
      oldLn += 1;
      newLn += 1;
    }
  }
  return out;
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
  const { available, invalidate } = useHub();
  const { project } = useHubWorkspace();
  const projectId = project?.id ?? null;
  const planId = project?.current_plan_version_id ?? null;

  const [manualScope, setManualScope] = useState<ReviewScope | null>(null);
  const requestedScope = selectedTaskId ? "task-diff" : manualScope ?? "uncommitted";
  const statusScope = requestedScope === "branch" || requestedScope === "staged" || requestedScope === "last-commit"
    ? requestedScope : "uncommitted";
  const statusQuery = useHubQuery(
    `gitRepoStatus:${projectId ?? "none"}:${statusScope}`,
    () => hub.gitRepoStatus(projectId ?? "", statusScope),
    { enabled: available && projectId !== null },
  );
  // Keep polling local changes so a new edit replaces the automatic commit view.
  const showLatest = statusQuery.data?.clean && !statusQuery.error && !selectedTaskId &&
    (manualScope === null || (manualScope === "branch" && !statusQuery.data.upstream));
  const latestQuery = useHubQuery(
    `gitRepoStatus:${projectId ?? "none"}:last-commit`,
    () => hub.gitRepoStatus(projectId ?? "", "last-commit"),
    { enabled: available && projectId !== null && Boolean(showLatest) },
  );
  const repoStatusQuery = showLatest ? latestQuery : statusQuery;
  const activeScope = showLatest ? "last-commit" : requestedScope;
  const repoScope = showLatest ? "last-commit" : statusScope;
  const isRepoScope = activeScope === repoScope;
  const reviewQuery = useHubQuery(
    `reviewQueue:${planId ?? "none"}`,
    () => hub.reviewQueue(planId ?? undefined),
    { enabled: available },
  );
  const tasksQuery = useHubQuery(
    `tasks:${projectId ?? "none"}`,
    () => hub.taskList({ projectId: projectId ?? undefined }),
    { enabled: available && projectId !== null && activeScope === "agent-edits" },
  );
  const taskQuery = useHubQuery(`task:${selectedTaskId ?? "none"}`, () => hub.taskGet(selectedTaskId ?? ""), {
    enabled: available && selectedTaskId !== null,
  });
  const diffQuery = useHubQuery(`diff:${selectedTaskId ?? "none"}`, () => hub.gitTaskDiff(selectedTaskId ?? ""), {
    enabled: available && selectedTaskId !== null,
  });
  const evidenceQuery = useHubQuery(
    `evidence:${selectedTaskId ?? "none"}`,
    () => hub.evidenceList(selectedTaskId ?? ""),
    { enabled: available && selectedTaskId !== null },
  );
  const artifactsQuery = useHubQuery(
    `artifacts:${selectedTaskId ?? "none"}`,
    () => hub.artifactsList(selectedTaskId ?? ""),
    { enabled: available && selectedTaskId !== null },
  );
  const vaultQuery = useHubQuery("vault", () => hub.vaultVerify(), {
    enabled: available && selectedTaskId !== null,
  });
  const reviewsQuery = useHubQuery("reviewRequests:list", () => hub.reviewRequestsList(), {
    enabled: available && selectedTaskId !== null,
  });
  const policyQuery = useHubQuery(
    `reviewPolicy:task:${selectedTaskId ?? "none"}`,
    () => hub.reviewPolicyEffective(selectedTaskId ?? ""),
    { enabled: available && selectedTaskId !== null },
  );
  const agentsQuery = useHubQuery("agents", () => hub.agentList(), {
    enabled: available && selectedTaskId !== null,
  });
  const escalationsQuery = useHubQuery("escalations", () => hub.escalationList(), {
    enabled: available && selectedTaskId !== null,
  });

  const [expandedFile, setExpandedFile] = useState<string | null>(null);
  const [scopeMenuOpen, setScopeMenuOpen] = useState(false);
  const [commitMenuOpen, setCommitMenuOpen] = useState(false);
  const [moreMenuOpen, setMoreMenuOpen] = useState(false);
  const [searchOpen, setSearchOpen] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [commitOpen, setCommitOpen] = useState(false);
  const [commitMessage, setCommitMessage] = useState("");
  const [commitNotice, setCommitNotice] = useState<string | null>(null);
  const [feedback, setFeedback] = useState("");
  const [agentChoice, setAgentChoice] = useState("");
  const [escalationAction, setEscalationAction] = useState<EscalationAction>("reset_counter");
  const [notice, setNotice] = useState<string | null>(null);
  const barRef = useRef<HTMLElement | null>(null);

  const repoFileDiffQuery = useHubQuery(
    `gitRepoFileDiff:${projectId ?? "none"}:${repoScope}:${expandedFile ?? "none"}`,
    () => hub.gitRepoFileDiff(projectId ?? "", expandedFile ?? "", repoScope),
    { enabled: available && projectId !== null && (isRepoScope || activeScope === "agent-edits") && expandedFile !== null },
  );

  // Close popovers on outside click or Escape.
  useEffect(() => {
    if (!scopeMenuOpen && !commitMenuOpen && !moreMenuOpen) return;
    const closeAll = () => {
      setScopeMenuOpen(false);
      setCommitMenuOpen(false);
      setMoreMenuOpen(false);
    };
    const onPointerDown = (event: PointerEvent) => {
      if (barRef.current?.contains(event.target as Node)) return;
      closeAll();
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") closeAll();
    };
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [scopeMenuOpen, commitMenuOpen, moreMenuOpen]);

  // Refresh live git status when the window regains focus and periodically while visible.
  const refreshGit = useCallback(() => {
    invalidate(["gitRepoStatus", "gitRepoFileDiff", "gitRepoBranches"]);
  }, [invalidate]);

  useEffect(() => {
    if (!available || !projectId || typeof window === "undefined") return;
    refreshGit();
    const interval = window.setInterval(() => {
      if (document.visibilityState === "visible") {
        refreshGit();
      }
    }, 4000);
    window.addEventListener("focus", refreshGit);
    return () => {
      window.removeEventListener("focus", refreshGit);
      window.clearInterval(interval);
    };
  }, [available, projectId, repoScope, refreshGit]);

  const commitRepo = useHubMutation((msg: string) => hub.gitRepoCommit(projectId ?? "", msg));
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

  const repoStatus = repoStatusQuery.data;
  const agentTouchedPaths = useMemo(() => {
    const set = new Set<string>();
    for (const taskItem of tasksQuery.data ?? []) {
      for (const p of taskItem.touches_paths ?? []) {
        set.add(p.replace(/\\/g, "/"));
      }
    }
    return set;
  }, [tasksQuery.data]);

  const repoFilesAll = useMemo(() => {
    const list = repoStatus?.files ?? [];
    if (activeScope === "agent-edits") {
      if (agentTouchedPaths.size === 0) return [];
      return list.filter((item) => agentTouchedPaths.has(item.path));
    }
    return list;
  }, [repoStatus, activeScope, agentTouchedPaths]);

  const repoFiles = useMemo(() => {
    const needle = searchQuery.trim().toLowerCase();
    if (!needle) return repoFilesAll;
    return repoFilesAll.filter((file) => file.path.toLowerCase().includes(needle));
  }, [repoFilesAll, searchQuery]);

  const repoAdditions = repoFilesAll.reduce((sum, file) => sum + file.additions, 0);
  const repoDeletions = repoFilesAll.reduce((sum, file) => sum + file.deletions, 0);
  const expandedRepoLines = useMemo(
    () => parseNumberedDiff(repoFileDiffQuery.data?.diff ?? ""),
    [repoFileDiffQuery.data?.diff],
  );

  const queue = useMemo(() => reviewQuery.data ?? [], [reviewQuery.data]);
  const task = taskQuery.data;
  const evidence = evidenceQuery.data ?? [];
  const artifacts = artifactsQuery.data ?? [];
  const reviews = (reviewsQuery.data ?? []).filter((item) => item.task_id === selectedTaskId);
  const taskEscalations = (escalationsQuery.data ?? []).filter(
    (item) => item.task_id === selectedTaskId && item.status === "open",
  );
  const allTaskFiles = useMemo(() => parseDiffFiles(diffQuery.data?.diff ?? ""), [diffQuery.data?.diff]);
  const taskFiles = useMemo(() => {
    const needle = searchQuery.trim().toLowerCase();
    if (!needle) return allTaskFiles;
    return allTaskFiles.filter((file) => file.path.toLowerCase().includes(needle));
  }, [allTaskFiles, searchQuery]);
  const filteredQueue = useMemo(() => {
    const needle = searchQuery.trim().toLowerCase();
    if (!needle) return queue;
    return queue.filter((item) =>
      `${item.title} ${item.id} ${item.assigned_agent_id ?? ""}`.toLowerCase().includes(needle),
    );
  }, [queue, searchQuery]);
  const taskAdditions = allTaskFiles.reduce((sum, file) => sum + file.additions, 0);
  const taskDeletions = allTaskFiles.reduce((sum, file) => sum + file.deletions, 0);
  const inspected = evidence.map((item) => ({ id: item.id, checksum_sha256: item.checksum_sha256 }));
  const branch = (selectedTaskId && task?.branch_name) || repoStatus?.branch || "Unknown branch";
  const upstreamLabel = repoStatus?.upstream;
  const filteredOut = repoFilesAll.length > 0 && repoFiles.length === 0;
  const agentOptions = (agentsQuery.data ?? [])
    .filter((agent) => agent.status === "active")
    .map((agent) => `${agent.name} · ${agent.tier}`);

  const scopeButtonLabel =
    activeScope === "last-commit" ? "Last Commit" : activeScope === "uncommitted"
      ? "Uncommitted"
      : activeScope === "staged"
        ? "Staged"
        : activeScope === "branch"
          ? `Branch ${branch}`
          : activeScope === "agent-edits"
            ? "Agent Edits"
            : activeScope === "task-diff"
              ? "Task Diff"
              : "Review Queue";

  const selectScope = (next: ReviewScope) => {
    setScopeMenuOpen(false);
    setExpandedFile(null);
    if (next === "task-diff") {
      if (!selectedTaskId && queue.length > 0) onSelectTask(queue[0].id);
      return;
    }
    if (selectedTaskId) onClearSelection();
    setCommitOpen(false);
    setManualScope(next);
  };

  const submitCommit = async () => {
    const msg = commitMessage.trim();
    if (!msg || !projectId) return;
    setCommitNotice(null);
    const result = await commitRepo.run(msg);
    if (result) {
      setCommitMessage("");
      setCommitOpen(false);
      setExpandedFile(null);
      setCommitNotice(`Committed ${result.commit_sha} on ${result.branch}.`);
      repoStatusQuery.refresh();
    }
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

  const showingFilesList = isRepoScope || activeScope === "agent-edits";
  const showDiffStats = showingFilesList ? repoFilesAll.length > 0 : Boolean(selectedTaskId);
  const displayAdd = showingFilesList ? repoAdditions : taskAdditions;
  const displayDel = showingFilesList ? repoDeletions : taskDeletions;
  const canCommit = Boolean(projectId) && (repoStatus?.files.length ?? 0) > 0 && !commitRepo.pending;

  return (
    <section className="right-pane right-pane--review" aria-label="Review">
      <header className="right-pane__bar right-pane__bar--review" ref={barRef}>
        <div className="right-pane__bar-left">
          <div className="review-popover-anchor">
            <button
              type="button"
              className={`review-scope-trigger${scopeMenuOpen ? " is-open" : ""}`}
              aria-haspopup="menu"
              aria-expanded={scopeMenuOpen}
              onClick={() => {
                setScopeMenuOpen((open) => !open);
                setCommitMenuOpen(false);
                setMoreMenuOpen(false);
              }}
            >
              <span className="review-scope-trigger__label">{scopeButtonLabel}</span>
              <TablerIcon name="chevron-down" size={12} className="review-scope-trigger__chev" />
            </button>
            {scopeMenuOpen ? (
              <div className="review-scope-menu" role="menu" aria-label="Review diff scope">
                <button
                  type="button"
                  role="menuitemradio"
                  aria-checked={activeScope === "uncommitted"}
                  className={`review-scope-item${activeScope === "uncommitted" ? " is-active" : ""}`}
                  onClick={() => selectScope("uncommitted")}
                >
                  <span className="review-scope-item__copy">
                    <span className="review-scope-item__title">Uncommitted</span>
                    <span className="review-scope-item__desc">
                      Staged index changes and working tree changes
                    </span>
                  </span>
                  {activeScope === "uncommitted" ? (
                    <TablerIcon name="check" size={14} className="review-scope-item__check" />
                  ) : null}
                </button>
                <button
                  type="button"
                  role="menuitemradio"
                  aria-checked={activeScope === "branch"}
                  className={`review-scope-item${activeScope === "branch" ? " is-active" : ""}`}
                  onClick={() => selectScope("branch")}
                >
                  <span className="review-scope-item__copy">
                    <span className="review-scope-item__title">
                      Branch <span className="review-scope-item__meta">{branch}</span>
                    </span>
                    <span className="review-scope-item__desc">
                      {upstreamLabel ? `All changes since ${upstreamLabel}` : "Local changes only (no comparison branch)"}
                    </span>
                  </span>
                  {activeScope === "branch" ? (
                    <TablerIcon name="check" size={14} className="review-scope-item__check" />
                  ) : null}
                </button>
                <button
                  type="button"
                  role="menuitemradio"
                  aria-checked={activeScope === "last-commit"}
                  className={`review-scope-item${activeScope === "last-commit" ? " is-active" : ""}`}
                  onClick={() => selectScope("last-commit")}
                >
                  <span className="review-scope-item__copy">
                    <span className="review-scope-item__title">Last Commit</span>
                    <span className="review-scope-item__desc">Files changed in the latest commit on {branch}</span>
                  </span>
                </button>
                <button
                  type="button"
                  role="menuitemradio"
                  aria-checked={activeScope === "agent-edits"}
                  className={`review-scope-item${activeScope === "agent-edits" ? " is-active" : ""}`}
                  onClick={() => selectScope("agent-edits")}
                >
                  <span className="review-scope-item__copy">
                    <span className="review-scope-item__title">Agent Edits</span>
                    <span className="review-scope-item__desc">
                      Files modified by the agent in this conversation
                    </span>
                  </span>
                  {activeScope === "agent-edits" ? (
                    <TablerIcon name="check" size={14} className="review-scope-item__check" />
                  ) : null}
                </button>
                <div className="review-scope-menu__sep" />
                <button
                  type="button"
                  role="menuitemradio"
                  aria-checked={activeScope === "review-queue"}
                  className={`review-scope-item${activeScope === "review-queue" ? " is-active" : ""}`}
                  onClick={() => selectScope("review-queue")}
                >
                  <span className="review-scope-item__copy">
                    <span className="review-scope-item__title">
                      Review Queue <span className="review-scope-item__meta">{queue.length}</span>
                    </span>
                    <span className="review-scope-item__desc">
                      Hub tasks awaiting evidence approval
                    </span>
                  </span>
                  {activeScope === "review-queue" ? (
                    <TablerIcon name="check" size={14} className="review-scope-item__check" />
                  ) : null}
                </button>
              </div>
            ) : null}
          </div>

          {showDiffStats ? (
            <span className="right-pane__diff-stats right-pane__diff-stats--inline">
              <span className="right-pane__diff-add">+{displayAdd}</span>
              <span className="right-pane__diff-del">-{displayDel}</span>
            </span>
          ) : null}
        </div>

        <div className="right-pane__bar-right">
          {showingFilesList && activeScope !== "last-commit" ? (
            <div className="review-popover-anchor">
              <div className={`review-commit-split${!canCommit ? " is-disabled" : ""}`}>
                <button
                  type="button"
                  className="review-commit-split__main"
                  disabled={!canCommit}
                  onClick={() => {
                    setCommitOpen((open) => !open);
                    setCommitMenuOpen(false);
                  }}
                >
                  Commit
                </button>
                <button
                  type="button"
                  className="review-commit-split__toggle"
                  aria-label="Commit options"
                  aria-haspopup="menu"
                  aria-expanded={commitMenuOpen}
                  disabled={!projectId}
                  onClick={() => {
                    setCommitMenuOpen((open) => !open);
                    setScopeMenuOpen(false);
                    setMoreMenuOpen(false);
                  }}
                >
                  <TablerIcon name="chevron-down" size={11} />
                </button>
              </div>
              {commitMenuOpen ? (
                <div className="review-action-menu" role="menu" aria-label="Commit options">
                  <button
                    type="button"
                    role="menuitem"
                    disabled={!canCommit}
                    onClick={() => {
                      setCommitMenuOpen(false);
                      setCommitOpen(true);
                    }}
                  >
                    Stage all &amp; commit…
                  </button>
                  <button
                    type="button"
                    role="menuitem"
                    onClick={() => {
                      setCommitMenuOpen(false);
                      selectScope("staged");
                    }}
                  >
                    View staged changes only
                  </button>
                  <button
                    type="button"
                    role="menuitem"
                    onClick={() => {
                      setCommitMenuOpen(false);
                      repoStatusQuery.refresh();
                    }}
                  >
                    Refresh git status
                  </button>
                </div>
              ) : null}
            </div>
          ) : (
            <Button
              tone="primary"
              size="compact"
              className="right-pane__commit-btn"
              disabled={!selectedTaskId || decide.pending || evidence.length === 0}
              onClick={() => void submitDecision(true)}
            >
              Approve
            </Button>
          )}

          <div className="review-popover-anchor">
            <IconButton
              icon="dots-vertical"
              label="Review options"
              size={22}
              iconSize={13}
              tone={moreMenuOpen ? "solid" : "ghost"}
              onClick={() => {
                setMoreMenuOpen((open) => !open);
                setScopeMenuOpen(false);
                setCommitMenuOpen(false);
              }}
            />
            {moreMenuOpen ? (
              <div className="review-action-menu" role="menu" aria-label="Review options">
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    setMoreMenuOpen(false);
                    repoStatusQuery.refresh();
                    reviewQuery.refresh();
                    if (expandedFile) repoFileDiffQuery.refresh();
                  }}
                >
                  Refresh git status
                </button>
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    setMoreMenuOpen(false);
                    selectScope(activeScope === "branch" ? "uncommitted" : "branch");
                  }}
                >
                  {activeScope === "branch" ? "Switch to Uncommitted" : `Compare Branch ${branch}`}
                </button>
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    setMoreMenuOpen(false);
                    selectScope("review-queue");
                  }}
                >
                  Open Review Queue ({queue.length})
                </button>
              </div>
            ) : null}
          </div>

          <IconButton
            icon="search"
            label="Search review"
            size={22}
            iconSize={13}
            tone={searchOpen ? "solid" : "ghost"}
            onClick={() => setSearchOpen((open) => !open)}
          />
          <IconButton
            icon="list-details"
            label="Review queue"
            size={22}
            iconSize={13}
            className="review-bar__queue-btn"
            tone={activeScope === "review-queue" ? "solid" : "ghost"}
            onClick={() => selectScope(activeScope === "review-queue" ? "uncommitted" : "review-queue")}
          />
        </div>
      </header>

      {showDiffStats ? (
        <div className="review-narrow-stats">
          <span className="right-pane__mono">{branch}</span>
          <span className="right-pane__diff-stats">
            <span className="right-pane__diff-add">+{displayAdd}</span>
            <span className="right-pane__diff-del">-{displayDel}</span>
          </span>
        </div>
      ) : null}

      {searchOpen ? (
        <div className="right-pane__search-strip">
          <Search
            placeholder={
              activeScope === "review-queue" ? "Filter review queue…" : "Filter changed files…"
            }
            value={searchQuery}
            onChange={setSearchQuery}
            shortcut=""
            size="sm"
            radius="sm"
          />
        </div>
      ) : null}

      {showingFilesList && activeScope !== "last-commit" && commitOpen ? (
        <form
          className="right-pane__commit-bar"
          onSubmit={(event) => {
            event.preventDefault();
            void submitCommit();
          }}
        >
          <Input
            label=""
            hint=""
            aria-label="Commit message"
            placeholder={`Commit ${repoFilesAll.length} changed file(s) to ${branch}…`}
            value={commitMessage}
            onChange={(event) => setCommitMessage(event.target.value)}
          />
          <div className="right-pane__commit-bar-actions">
            <Button
              tone="primary"
              size="compact"
              type="submit"
              disabled={!commitMessage.trim() || commitRepo.pending}
            >
              {commitRepo.pending ? "Committing…" : "Stage all & commit"}
            </Button>
            <Button tone="ghost" size="compact" onClick={() => setCommitOpen(false)}>
              Cancel
            </Button>
          </div>
          {commitRepo.error ? <HubErrorAlert error={commitRepo.error} /> : null}
        </form>
      ) : null}

      {showingFilesList ? (
        <>
          <ScrollArea className="right-pane__scroll-area">
            <div className="right-pane__files-surface">
              {commitNotice ? (
                <div className="right-pane__inline-alert">
                  <Alert tone="success" title="Changes committed" text={commitNotice} />
                </div>
              ) : null}
              {!projectId ? (
                <div className="right-pane__inline-alert">
                  <EmptyState
                    icon="git-branch"
                    title="No project selected"
                    text="Select or create a project linked to a git repository to inspect live changes."
                  />
                </div>
              ) : !repoStatus && !repoStatusQuery.error ? (
                <div className="right-pane__inline-alert">
                  <LoadingLine label="Checking git status…" />
                </div>
              ) : repoStatusQuery.error ? (
                <div className="right-pane__inline-alert">
                  <HubErrorAlert error={repoStatusQuery.error} onRetry={repoStatusQuery.refresh} />
                </div>
              ) : filteredOut ? (
                <EmptyState icon="search" title="No matching files" text="Clear the search filter to see all modified files." />
              ) : repoFiles.length === 0 ? (
                <div className="right-pane__inline-alert">
                  <EmptyState
                    icon="circle-check"
                    title={
                      activeScope === "staged"
                        ? "No staged changes"
                        : activeScope === "branch" && upstreamLabel
                          ? `No file differences from ${upstreamLabel}`
                          : activeScope === "agent-edits"
                            ? "No agent edits yet"
                            : activeScope === "last-commit" ? "No committed files to show" : "No uncommitted changes"
                    }
                    text={
                      activeScope === "staged"
                        ? "Stage files in git or switch to Uncommitted to inspect working tree changes."
                        : activeScope === "branch"
                          ? upstreamLabel ? "Switch to Uncommitted to check local edits separately." : "No comparison branch. No local changes."
                          : activeScope === "agent-edits"
                            ? "Files edited by active Hub agent tasks will appear here."
                            : activeScope === "last-commit" ? "This branch has no commits or the last commit changed no files." : `Check Last Commit for files already committed on ${branch}.`
                    }
                    action={
                      <div className="right-pane__empty-actions">
                        {repoStatus?.repo_path ? (
                          <span className="right-pane__empty-path" title={repoStatus.repo_path}>
                            {repoStatus.repo_path}
                          </span>
                        ) : null}
                        <div className="right-pane__empty-buttons">
                          {activeScope === "uncommitted" && repoStatus?.upstream ? (
                            <Button tone="secondary" size="compact" onClick={() => selectScope("branch")}>
                              Compare since {repoStatus.upstream}
                            </Button>
                          ) : null}
                          {activeScope === "uncommitted" || activeScope === "branch" ? (
                            <Button tone="secondary" size="compact" onClick={() => selectScope("last-commit")}>
                              Show Last Commit
                            </Button>
                          ) : null}
                          {activeScope === "branch" || activeScope === "last-commit" ? (
                            <Button tone="secondary" size="compact" onClick={() => selectScope("uncommitted")}>
                              Show Uncommitted
                            </Button>
                          ) : null}
                          <Button tone="ghost" size="compact" onClick={refreshGit}>
                            Refresh
                          </Button>
                        </div>
                      </div>
                    }
                  />
                </div>
              ) : (
                repoFiles.map((file) => {
                  const meta = fileIcon(file.path);
                  const expanded = expandedFile === file.path;
                  return (
                    <div key={file.path} className="right-pane__file-group">
                      <ReviewFileRow
                        icon={meta.icon}
                        iconTone={meta.tone}
                        fileName={file.file_name}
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
                            <StatusBadge status={statusBadgeTone(file.status)}>
                              {file.staged && file.unstaged ? "staged + modified" : file.status}
                            </StatusBadge>
                          </div>
                          {repoFileDiffQuery.loading && !repoFileDiffQuery.data ? (
                            <LoadingLine label="Loading diff…" />
                          ) : repoFileDiffQuery.error ? (
                            <HubErrorAlert
                              error={repoFileDiffQuery.error}
                              onRetry={repoFileDiffQuery.refresh}
                            />
                          ) : repoFileDiffQuery.data?.is_binary || file.is_binary ? (
                            <p className="right-pane__meta-line">Binary file changed — diff preview omitted.</p>
                          ) : expandedRepoLines.length === 0 ? (
                            <p className="right-pane__meta-line">No textual diff hunks available.</p>
                          ) : (
                            <>
                              {repoFileDiffQuery.data?.truncated ? (
                                <Alert tone="info" title="Diff truncated" text="Preview capped at 256 KiB." />
                              ) : null}
                              <div className="right-pane__diff-lines">
                                {expandedRepoLines.map((line, index) => (
                                  <div
                                    key={`${index}-${line.lineNo}-${line.text.slice(0, 20)}`}
                                    className={`right-pane__diff-line right-pane__diff-line--${line.kind}`}
                                  >
                                    <span className="right-pane__diff-ln">{line.lineNo}</span>
                                    <code>{line.text}</code>
                                  </div>
                                ))}
                              </div>
                            </>
                          )}
                        </div>
                      ) : null}
                    </div>
                  );
                })
              )}
            </div>
          </ScrollArea>
          <footer className="right-pane__foot">
            <span title={repoStatus?.repo_path ?? project?.repo_path ?? undefined}>
              {repoFilesAll.length} {repoFilesAll.length === 1 ? "file" : "files"} ·{" "}
              {activeScope === "branch" && upstreamLabel ? `since ${upstreamLabel}` : scopeButtonLabel}
            </span>
            <span>
              {project?.name ?? "Workspace"} · {branch}
            </span>
          </footer>
        </>
      ) : selectedTaskId ? (
        <>
          <ScrollArea className="right-pane__scroll-area">
            <div className="right-pane__scroll">
              {taskQuery.loading && !task ? <LoadingLine /> : null}
              {taskQuery.error ? <HubErrorAlert error={taskQuery.error} onRetry={taskQuery.refresh} /> : null}
              {task ? (
                <section className="right-pane__task-summary">
                  <div className="right-pane__task-heading">
                    <h2>{task.title}</h2>
                    <StatusBadge status={stateTone(task.state)}>{task.state.replace(/_/g, " ")}</StatusBadge>
                  </div>
                  <p className="right-pane__mono">
                    {task.id.slice(0, 8)} · {branch} · merge {task.merge_status}
                  </p>
                  {task.block_reason ? <Alert tone="warning" title="Task blocked" text={task.block_reason} /> : null}
                  {policyQuery.data ? (
                    <p className="right-pane__meta-line">
                      Policy: min tier {policyQuery.data.min_tier} · approvals {policyQuery.data.approvals_required}
                      {policyQuery.data.require_human_approval ? " · human approval required" : ""}
                    </p>
                  ) : null}
                  {reviews.length ? (
                    reviews.map((review) => (
                      <p key={review.id} className="right-pane__meta-line">
                        {review.status} · claimed by {review.claimed_by ?? "nobody"}
                      </p>
                    ))
                  ) : (
                    <p className="right-pane__meta-line">No open review request.</p>
                  )}
                </section>
              ) : null}

              <section className="right-pane__section right-pane__section--files" aria-label="Changed files">
                <header className="right-pane__section-heading">
                  <h3>Changed files</h3>
                  <span className="right-pane__mono">{taskFiles.length} files</span>
                </header>
                {diffQuery.loading && !diffQuery.data ? <LoadingLine label="Loading diff…" /> : null}
                {diffQuery.error ? <HubErrorAlert error={diffQuery.error} onRetry={diffQuery.refresh} /> : null}
                {diffQuery.data?.truncated ? (
                  <Alert tone="info" title="Diff truncated" text="The diff is capped at 256 KiB." />
                ) : null}
                {taskFiles.length ? (
                  taskFiles.map((file) => {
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
                              <StatusBadge status={stateTone(task?.state ?? "pending")}>
                                {task?.state.replace(/_/g, " ") ?? "Pending"}
                              </StatusBadge>
                            </div>
                            <div className="right-pane__diff-lines">
                              {file.lines.map((line, index) => (
                                <div
                                  key={`${index}-${line.text}`}
                                  className={`right-pane__diff-line right-pane__diff-line--${line.kind}`}
                                >
                                  <span className="right-pane__diff-ln">{index + 1}</span>
                                  <code>{line.text}</code>
                                </div>
                              ))}
                            </div>
                          </div>
                        ) : null}
                      </div>
                    );
                  })
                ) : !diffQuery.loading && !diffQuery.error ? (
                  <EmptyState
                    icon="file-diff"
                    title="No diff available"
                    text="This task has no git diff yet. Evidence and artifacts are listed below."
                  />
                ) : null}
              </section>

              <section className="right-pane__section" aria-label="Evidence">
                <header className="right-pane__section-heading">
                  <h3>Evidence</h3>
                  <span className="right-pane__mono">{evidence.length} items</span>
                </header>
                {evidenceQuery.error ? (
                  <HubErrorAlert error={evidenceQuery.error} onRetry={evidenceQuery.refresh} />
                ) : null}
                {evidence.length === 0 ? (
                  <p className="right-pane__empty-note">No evidence posted yet.</p>
                ) : (
                  evidence.map((item) => (
                    <div key={item.id} className="right-pane__evidence-row">
                      <span className="right-pane__mono">{item.kind}</span>
                      <span>{item.checksum_sha256.slice(0, 12)}…</span>
                      <span className="right-pane__mono">{formatTime(item.created_at)}</span>
                    </div>
                  ))
                )}
                {artifacts.length ? (
                  <div className="right-pane__artifact-list">
                    {artifacts.map((artifact) => (
                      <div key={artifact.id} className="right-pane__evidence-row">
                        <span>{artifact.filename ?? artifact.id}</span>
                        <span className="right-pane__mono">
                          {artifact.kind} · {artifact.size_bytes} B
                        </span>
                      </div>
                    ))}
                  </div>
                ) : null}
              </section>

              <section className="right-pane__section" aria-label="Human review decision">
                <header className="right-pane__section-heading">
                  <h3>Human review decision</h3>
                </header>
                {vaultQuery.data ? (
                  <p className="right-pane__meta-line">
                    Vault {vaultQuery.data.ok ? "verified" : "has issues"} · {vaultQuery.data.checked} checked
                  </p>
                ) : null}
                {vaultQuery.error ? <HubErrorAlert error={vaultQuery.error} onRetry={vaultQuery.refresh} /> : null}
                <Input
                  label="Review feedback"
                  hint="Optional; stored with the transition"
                  value={feedback}
                  onChange={(event) => setFeedback(event.target.value)}
                />
                <p className="right-pane__meta-line">
                  {inspected.length} evidence item{inspected.length === 1 ? "" : "s"} will be submitted with its
                  checksum.
                </p>
                {decide.error ? <HubErrorAlert error={decide.error} /> : null}
                {reassign.error ? <HubErrorAlert error={reassign.error} /> : null}
                {pinReviewer.error ? <HubErrorAlert error={pinReviewer.error} /> : null}
                {retryMerge.error ? <HubErrorAlert error={retryMerge.error} /> : null}
                {forceRelease.error ? <HubErrorAlert error={forceRelease.error} /> : null}
                {resolveEsc.error ? <HubErrorAlert error={resolveEsc.error} /> : null}
                {notice ? <Alert tone="success" title="Review updated" text={notice} /> : null}
                <div className="right-pane__actions">
                  <Button
                    tone="primary"
                    size="sm"
                    disabled={decide.pending || evidence.length === 0}
                    onClick={() => void submitDecision(true)}
                  >
                    Approve
                  </Button>
                  <Button
                    tone="danger"
                    size="sm"
                    disabled={decide.pending || evidence.length === 0}
                    onClick={() => void submitDecision(false)}
                  >
                    Reject
                  </Button>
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
                  <Select
                    label="Reassign or pin reviewer"
                    options={agentOptions}
                    value={agentChoice}
                    onChange={setAgentChoice}
                    disabled={agentOptions.length === 0}
                  />
                  <Button
                    tone="secondary"
                    size="sm"
                    disabled={reassign.pending || agentOptions.length === 0}
                    onClick={() => void submitReassign()}
                  >
                    Reassign
                  </Button>
                  <Button
                    tone="ghost"
                    size="sm"
                    disabled={pinReviewer.pending || agentOptions.length === 0}
                    onClick={async () => {
                      const target = (agentsQuery.data ?? []).find(
                        (agent) => `${agent.name} · ${agent.tier}` === agentChoice,
                      );
                      const res = await pinReviewer.run(target?.id);
                      if (res) {
                        setNotice(target ? `Pinned reviewer ${target.name}.` : "Cleared pinned reviewer.");
                      }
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
                      options={[
                        "reset_counter",
                        "reassign",
                        "amend_feedback",
                        "send_back_with_guidance",
                        "cancel_hold",
                      ]}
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
          </ScrollArea>
          <footer className="right-pane__foot">
            <span>
              {taskFiles.length} files · Vault {vaultQuery.data?.ok ? "verified" : "unverified"} · {branch}
            </span>
            <span>
              {selectedTaskId.slice(0, 8)} · {branch}
            </span>
          </footer>
        </>
      ) : (
        <>
          <ScrollArea className="right-pane__scroll-area">
            <div className="right-pane__scroll">
              <section className="right-pane__section" aria-label="Review queue">
                <header className="right-pane__section-heading">
                  <h3>Review queue</h3>
                  <span className="right-pane__mono">{queue.length} tasks</span>
                </header>
                {reviewQuery.loading && !reviewQuery.data ? <LoadingLine /> : null}
                {reviewQuery.error ? <HubErrorAlert error={reviewQuery.error} onRetry={reviewQuery.refresh} /> : null}
                {!reviewQuery.loading && filteredQueue.length === 0 ? (
                  <EmptyState
                    icon="files"
                    title="Review queue is empty"
                    text="Tasks awaiting human or leader review will appear here."
                  />
                ) : null}
                {filteredQueue.map((item) => (
                  <button
                    key={item.id}
                    type="button"
                    className="right-pane__queue-row"
                    onClick={() => onSelectTask(item.id)}
                  >
                    <span className="right-pane__queue-copy">
                      <strong>{item.title}</strong>
                      <small>
                        {item.id.slice(0, 8)} · {item.assigned_agent_id ?? "Unassigned"}
                      </small>
                    </span>
                    <StatusBadge status="in-review" />
                  </button>
                ))}
              </section>
            </div>
          </ScrollArea>
          <footer className="right-pane__foot">
            <span>
              {queue.length} tasks · {repoFilesAll.length} uncommitted
            </span>
            <span>
              {project?.name ?? "Workspace"} · {branch}
            </span>
          </footer>
        </>
      )}
    </section>
  );
}
