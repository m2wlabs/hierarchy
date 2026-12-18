"use client";

import { useMemo, useState } from "react";
import Alert from "@/components/ui/Alert";
import Breadcrumb from "@/components/ui/Breadcrumb";
import EmptyState from "@/components/ui/EmptyState";
import IconButton from "@/components/ui/IconButton";
import Search from "@/components/ui/Search";
import Tabs from "@/components/ui/Tabs";
import Tag from "@/components/ui/Tag";
import { TablerIcon } from "@/components/ui/Icon";
import { HubErrorAlert, LoadingLine } from "@/components/dashboard/HubStates";
import { hub } from "@/lib/hub/client";
import { useHub, useHubQuery } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";
import { bytesToText, decodeBase64, parseDiffFiles } from "./rightPaneUtils";

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`;
}

export default function OpenFilePane({ selectedTaskId }: { selectedTaskId: string | null }) {
  const { available } = useHub();
  const { project } = useHubWorkspace();
  const projectId = project?.id ?? null;

  const [sourceTab, setSourceTab] = useState(0); // 0 = Repository, 1 = Vault Artifacts
  const [mode, setMode] = useState(0); // 0 = Preview, 1 = Raw
  const [treeOpen, setTreeOpen] = useState(true);
  const [showDiff, setShowDiff] = useState(false);
  const [fileFilter, setFileFilter] = useState("");
  const [selectedRelPath, setSelectedRelPath] = useState<string | null>(null);
  const [selectedArtifactId, setSelectedArtifactId] = useState<string | null>(null);

  const filesQuery = useHubQuery(
    `projectFiles:${projectId ?? "none"}`,
    () => hub.projectFilesList(projectId ?? ""),
    { enabled: available && projectId !== null && Boolean(project?.repo_path) },
  );

  const repoFiles = useMemo(() => filesQuery.data ?? [], [filesQuery.data]);
  const activeRelPath =
    selectedRelPath && repoFiles.some((f) => f.rel_path === selectedRelPath)
      ? selectedRelPath
      : (repoFiles.find((f) => /readme\.md$/i.test(f.rel_path))?.rel_path ?? repoFiles[0]?.rel_path ?? null);

  const fileContentQuery = useHubQuery(
    `projectFile:${projectId ?? "none"}:${activeRelPath ?? "none"}`,
    () => hub.projectFileRead(projectId ?? "", activeRelPath ?? ""),
    { enabled: available && sourceTab === 0 && projectId !== null && activeRelPath !== null },
  );

  const tasksQuery = useHubQuery(
    `tasks:${projectId ?? "none"}`,
    () => hub.taskList({ projectId: projectId ?? undefined }),
    { enabled: available && projectId !== null },
  );
  const taskId = selectedTaskId ?? tasksQuery.data?.[0]?.id ?? "";
  const artifactsQuery = useHubQuery(
    `artifacts:${taskId || "none"}`,
    () => hub.artifactsList(taskId),
    { enabled: available && taskId.length > 0 },
  );
  const artifacts = useMemo(() => artifactsQuery.data ?? [], [artifactsQuery.data]);
  const artifact =
    artifacts.find((a) => a.id === selectedArtifactId) ?? artifacts[0] ?? null;

  const artifactContentQuery = useHubQuery(
    `artifact:${artifact?.id ?? "none"}`,
    () => hub.evidenceArtifactRead(artifact?.id ?? ""),
    { enabled: available && sourceTab === 1 && artifact !== null },
  );

  const diffQuery = useHubQuery(
    `diff:${taskId || "none"}`,
    () => hub.gitTaskDiff(taskId),
    { enabled: available && showDiff && taskId.length > 0 },
  );

  const filteredRepoFiles = useMemo(() => {
    const needle = fileFilter.trim().toLowerCase();
    if (!needle) return repoFiles;
    return repoFiles.filter((f) => f.rel_path.toLowerCase().includes(needle));
  }, [fileFilter, repoFiles]);

  const matchedDiffFile = useMemo(() => {
    const rawDiff = diffQuery.data?.diff;
    if (!showDiff || !rawDiff || !activeRelPath) return null;
    const parsed = parseDiffFiles(rawDiff);
    return parsed.find((f) => f.path === activeRelPath || f.path.endsWith(`/${activeRelPath}`)) ?? null;
  }, [activeRelPath, diffQuery.data, showDiff]);

  const artifactText = useMemo(() => {
    if (!artifactContentQuery.data) return "";
    return bytesToText(decodeBase64(artifactContentQuery.data.data_base64));
  }, [artifactContentQuery.data]);

  const isArtifactText = artifact
    ? /^text\/|json|xml|javascript|markdown/i.test(artifact.mime) ||
      /\.(md|txt|log|json|diff|tsx?|css|rs)$/i.test(artifact.filename ?? "")
    : false;

  const activeFileName =
    sourceTab === 0
      ? (activeRelPath ?? "Open File")
      : (artifact?.filename ?? "Vault Artifact");

  const crumbItems = useMemo(() => {
    const root = project?.name ?? "Workspace";
    if (sourceTab === 0 && activeRelPath) {
      const parts = activeRelPath.split("/");
      return ["Hierarchy", root, ...parts.slice(-2)];
    }
    return ["Hierarchy", root, activeFileName];
  }, [activeFileName, activeRelPath, project?.name, sourceTab]);

  const repoLines = useMemo(() => {
    if (!fileContentQuery.data || fileContentQuery.data.is_binary) return [];
    return fileContentQuery.data.content.split(/\r?\n/);
  }, [fileContentQuery.data]);

  return (
    <section className="right-pane right-pane--open-file" aria-label="Open File">
      <header className="right-pane__bar right-pane__bar--file">
        <Breadcrumb size="sm" items={crumbItems} />
        <div className="right-pane__bar-right">
          <Tabs
            size="sm"
            items={["Preview", "Raw"]}
            value={mode}
            onChange={setMode}
            ariaLabel="File view mode"
          />
          <IconButton
            icon="file-diff"
            label="Toggle task diff"
            size={22}
            iconSize={13}
            tone={showDiff ? "solid" : "ghost"}
            onClick={() => setShowDiff((v) => !v)}
          />
          <IconButton
            icon="refresh"
            label="Refresh file"
            size={22}
            iconSize={13}
            onClick={() => {
              filesQuery.refresh();
              fileContentQuery.refresh();
              artifactsQuery.refresh();
              artifactContentQuery.refresh();
            }}
          />
          <IconButton
            icon="list-tree"
            label="Toggle file tree"
            size={22}
            iconSize={13}
            tone={treeOpen ? "solid" : "ghost"}
            onClick={() => setTreeOpen((v) => !v)}
          />
        </div>
      </header>

      <div className="right-pane__scroll right-pane__scroll--document">
        <div className="right-pane__file-source-bar">
          <Tabs
            size="sm"
            items={[
              { label: "Repository", count: repoFiles.length },
              { label: "Vault Artifacts", count: artifacts.length },
            ]}
            value={sourceTab}
            onChange={setSourceTab}
            ariaLabel="File source"
          />
          {treeOpen && sourceTab === 0 ? (
            <Search
              placeholder="Filter repo files…"
              value={fileFilter}
              onChange={setFileFilter}
              shortcut=""
              size="sm"
              radius="sm"
              className="right-pane__file-filter"
            />
          ) : null}
        </div>

        {sourceTab === 0 ? (
          <>
            {filesQuery.loading && !filesQuery.data ? <LoadingLine label="Scanning repository…" /> : null}
            {filesQuery.error ? <HubErrorAlert error={filesQuery.error} onRetry={filesQuery.refresh} /> : null}

            {treeOpen && filteredRepoFiles.length > 0 ? (
              <div className="right-pane__file-tree" role="list" aria-label="Repository files">
                {filteredRepoFiles.slice(0, 120).map((entry) => {
                  const selected = entry.rel_path === activeRelPath;
                  return (
                    <button
                      key={entry.rel_path}
                      type="button"
                      className={`right-pane__tree-row${selected ? " is-selected" : ""}`}
                      onClick={() => {
                        setSelectedRelPath(entry.rel_path);
                        setTreeOpen(false);
                      }}
                    >
                      <TablerIcon name="file-code" size={13} className="right-pane__tree-icon" />
                      <span className="right-pane__tree-name">{entry.name}</span>
                      <span className="right-pane__tree-dir">{entry.directory}</span>
                      <span className="right-pane__mono">{formatBytes(entry.size_bytes)}</span>
                    </button>
                  );
                })}
              </div>
            ) : null}

            {!filesQuery.loading && !activeRelPath ? (
              <EmptyState
                icon="file"
                title="No repository files"
                text="Select a project with a local git repository to inspect its files here."
              />
            ) : null}

            {activeRelPath ? (
              <>
                {showDiff ? (
                  matchedDiffFile ? (
                    <div className="right-pane__diff">
                      <div className="right-pane__diff-head">
                        <span className="right-pane__mono">@@ {matchedDiffFile.path} @@</span>
                        <span className="right-pane__mono">
                          +{matchedDiffFile.additions} -{matchedDiffFile.deletions}
                        </span>
                      </div>
                      <div className="right-pane__diff-lines">
                        {matchedDiffFile.lines.map((line, index) => (
                          <div key={`${index}-${line.text}`} className={`right-pane__diff-line right-pane__diff-line--${line.kind}`}>
                            <span className="right-pane__diff-ln">{index + 1}</span>
                            <code>{line.text}</code>
                          </div>
                        ))}
                      </div>
                    </div>
                  ) : (
                    <Alert
                      tone="info"
                      title="No task diff for this file"
                      text={taskId ? "This file is unchanged in the selected task worktree." : "Select a task to compare worktree diffs."}
                    />
                  )
                ) : null}

                {fileContentQuery.loading && !fileContentQuery.data ? (
                  <LoadingLine label={`Reading ${activeRelPath}…`} />
                ) : null}
                {fileContentQuery.error ? (
                  <HubErrorAlert error={fileContentQuery.error} onRetry={fileContentQuery.refresh} />
                ) : null}
                {fileContentQuery.data ? (
                  fileContentQuery.data.is_binary ? (
                    <EmptyState
                      icon="file"
                      title="Binary file"
                      text={`${activeRelPath} (${formatBytes(fileContentQuery.data.size_bytes)}) is binary and cannot be previewed as text.`}
                    />
                  ) : (
                    <>
                      <div className="right-pane__doc-meta">
                        <Tag tone="sun">Repo file</Tag>
                        <span className="right-pane__mono">
                          {fileContentQuery.data.line_count} lines · {formatBytes(fileContentQuery.data.size_bytes)}
                        </span>
                      </div>
                      <div className="right-pane__code-card">
                        <div className="right-pane__code-head">
                          <span>{mode === 0 ? "Preview" : "Raw"}</span>
                          <span className="right-pane__mono">{activeRelPath}</span>
                        </div>
                        {mode === 1 ? (
                          <div className="right-pane__diff-lines right-pane__raw-lines">
                            {repoLines.map((line, idx) => (
                              <div key={idx} className="right-pane__diff-line right-pane__diff-line--ctx">
                                <span className="right-pane__diff-ln">{idx + 1}</span>
                                <code>{line || " "}</code>
                              </div>
                            ))}
                          </div>
                        ) : (
                          <pre className="right-pane__code-body right-pane__code-body--tall">
                            {fileContentQuery.data.content || "(empty file)"}
                          </pre>
                        )}
                      </div>
                    </>
                  )
                ) : null}
              </>
            ) : null}
          </>
        ) : (
          <>
            {artifactsQuery.loading && !artifactsQuery.data ? <LoadingLine label="Loading artifacts…" /> : null}
            {artifactsQuery.error ? <HubErrorAlert error={artifactsQuery.error} onRetry={artifactsQuery.refresh} /> : null}
            {artifacts.length > 1 ? (
              <div className="right-pane__file-tree" role="list" aria-label="Vault artifacts">
                {artifacts.map((item) => (
                  <button
                    key={item.id}
                    type="button"
                    className={`right-pane__tree-row${item.id === artifact?.id ? " is-selected" : ""}`}
                    onClick={() => setSelectedArtifactId(item.id)}
                  >
                    <TablerIcon name="shield-check" size={13} className="right-pane__tree-icon" />
                    <span className="right-pane__tree-name">{item.filename ?? item.id}</span>
                    <span className="right-pane__mono">{item.kind}</span>
                  </button>
                ))}
              </div>
            ) : null}
            {!artifactsQuery.loading && !artifact ? (
              <EmptyState
                icon="file"
                title="No vault artifacts"
                text="Select a task with encrypted vault artifacts to preview them here."
              />
            ) : null}
            {artifact ? (
              <>
                <div className="right-pane__doc-meta">
                  <Tag tone="sun">Vault artifact</Tag>
                  <span className="right-pane__mono">
                    {artifact.size_bytes} bytes · {artifact.mime}
                  </span>
                </div>
                <h1 className="right-pane__doc-title">{artifact.filename ?? artifact.id}</h1>
                <p className="right-pane__doc-text">
                  Task {artifact.task_id.slice(0, 8)} · kind {artifact.kind} · SHA-256 {artifact.sha256.slice(0, 16)}…
                </p>
                <Alert
                  tone="info"
                  title="Decrypted vault preview"
                  text="Content is read through the Hub vault command. Redaction rules still apply."
                />
                {artifactContentQuery.loading ? <LoadingLine label="Decrypting artifact…" /> : null}
                {artifactContentQuery.error ? (
                  <HubErrorAlert error={artifactContentQuery.error} onRetry={artifactContentQuery.refresh} />
                ) : null}
                {artifactContentQuery.data ? (
                  isArtifactText ? (
                    <div className="right-pane__code-card">
                      <div className="right-pane__code-head">
                        <span>{mode === 0 ? "Preview" : "Raw"}</span>
                        <span className="right-pane__mono">{artifact.filename ?? artifact.id}</span>
                      </div>
                      <pre className="right-pane__code-body right-pane__code-body--tall">
                        {artifactText || "(empty file)"}
                      </pre>
                    </div>
                  ) : (
                    <EmptyState
                      icon="file"
                      title="Binary artifact"
                      text={`This artifact is ${artifact.mime}. Text preview is not available.`}
                    />
                  )
                ) : null}
              </>
            ) : null}
          </>
        )}
      </div>

      <footer className="right-pane__foot">
        <span>
          {sourceTab === 0
            ? fileContentQuery.data
              ? `${fileContentQuery.data.line_count} lines · ${formatBytes(fileContentQuery.data.size_bytes)}`
              : `${repoFiles.length} repo files`
            : artifact
              ? `${artifact.mime} · ${artifact.size_bytes} bytes`
              : "No artifact loaded"}
        </span>
        <span>
          {mode === 0 ? "Preview" : "Raw"} · {sourceTab === 0 ? "Repository" : "Vault"}
        </span>
      </footer>
    </section>
  );
}
