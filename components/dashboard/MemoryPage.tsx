"use client";

import { useState } from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import EmptyState from "@/components/ui/EmptyState";
import IconButton from "@/components/ui/IconButton";
import Input from "@/components/ui/Input";
import Select from "@/components/ui/Select";
import Tabs from "@/components/ui/Tabs";
import Tag from "@/components/ui/Tag";
import { SessionPageHeading } from "@/components/session/SessionPrimitives";
import { HubErrorAlert, LoadingLine } from "@/components/dashboard/HubStates";
import type { MemoryDto } from "@/lib/hub/bindings/MemoryDto";
import type { MemoryKind, MemoryScope } from "@/lib/hub/client";
import { hub, HubError } from "@/lib/hub/client";
import { useHub, useHubQuery } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";

const SCOPES: MemoryScope[] = ["project", "workspace", "global"];
const KIND_OPTIONS: { value: MemoryKind; label: string }[] = [
  { value: "lesson", label: "Lesson" },
  { value: "fix", label: "Fix" },
  { value: "failure_pattern", label: "Failure pattern" },
  { value: "verified_solution", label: "Verified solution" },
  { value: "risk", label: "Risk" },
  { value: "architectural_decision", label: "Architectural decision" },
  { value: "compliance_note", label: "Compliance note" },
  { value: "policy_exception", label: "Policy exception" },
];

const SCOPE_TABS = ["All", "Project", "Workspace", "Global"] as const;

function scopeLabel(scope: string): string {
  return scope.replace(/_/g, " ");
}

function kindLabel(kind: string): string {
  return KIND_OPTIONS.find((item) => item.value === kind)?.label ?? scopeLabel(kind);
}

export default function MemoryPage() {
  const { available } = useHub();
  const { workspace, project } = useHubWorkspace();
  const [scopeTab, setScopeTab] = useState(0);
  const [kindFilter, setKindFilter] = useState("All kinds");
  const [searchInput, setSearchInput] = useState("");
  const [appliedSearch, setAppliedSearch] = useState("");
  const [formOpen, setFormOpen] = useState(false);
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const [formKind, setFormKind] = useState<MemoryKind>("lesson");
  const [formScope, setFormScope] = useState<MemoryScope>("project");
  const [tags, setTags] = useState("");
  const [formError, setFormError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [actionError, setActionError] = useState<HubError | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const scopeFilter: MemoryScope | undefined =
    scopeTab === 1 ? "project" : scopeTab === 2 ? "workspace" : scopeTab === 3 ? "global" : undefined;
  const kindFilterValue = KIND_OPTIONS.find((item) => item.label === kindFilter)?.value;
  const filters = {
    workspaceId: workspace?.id,
    projectId: project?.id,
    scope: scopeFilter,
    kind: kindFilterValue,
  };
  const queryKey = `memory:${workspace?.id ?? "none"}:${project?.id ?? "none"}:${scopeTab}:${kindFilterValue ?? "all"}:${appliedSearch.trim()}`;
  const memoryQuery = useHubQuery(
    queryKey,
    () =>
      appliedSearch.trim()
        ? hub.memorySearch(appliedSearch.trim(), filters)
        : hub.memoryList(filters),
    { enabled: available },
  );

  const entries = memoryQuery.data ?? [];

  const submitSearch = () => {
    setNotice(null);
    setAppliedSearch(searchInput);
  };

  const clearSearch = () => {
    setSearchInput("");
    setAppliedSearch("");
  };

  const openForm = () => {
    const defaultScope: MemoryScope =
      scopeTab === 2 ? "workspace" : scopeTab === 3 ? "global" : project ? "project" : workspace ? "workspace" : "global";
    setFormScope(defaultScope);
    setFormError(null);
    setNotice(null);
    setFormOpen((open) => !open);
  };

  const submitMemory = async () => {
    setFormError(null);
    setNotice(null);
    if (!title.trim()) {
      setFormError("Enter a title.");
      return;
    }
    if (!body.trim()) {
      setFormError("Enter the memory body.");
      return;
    }
    if (formScope === "project" && !project) {
      setFormError("Select a project before saving project-scoped memory.");
      return;
    }
    if (formScope === "workspace" && !workspace) {
      setFormError("Select a workspace before saving workspace-scoped memory.");
      return;
    }
    try {
      await hub.memoryCreate({
        workspace_id: formScope === "global" ? null : (workspace?.id ?? null),
        project_id: formScope === "project" ? project?.id ?? null : null,
        task_id: null,
        scope: formScope,
        kind: formKind,
        title: title.trim(),
        body: body.trim(),
        tags: tags
          .split(",")
          .map((tag) => tag.trim())
          .filter(Boolean),
      });
      setTitle("");
      setBody("");
      setTags("");
      setFormScope("project");
      setFormOpen(false);
      setNotice("Memory saved.");
      memoryQuery.refresh();
    } catch (error) {
      setActionError(HubError.from(error));
    }
  };

  const upvote = async (entry: MemoryDto) => {
    setActionError(null);
    setNotice(null);
    setBusyId(entry.id);
    try {
      await hub.memoryUpvote(entry.id);
      memoryQuery.refresh();
    } catch (error) {
      setActionError(HubError.from(error));
    } finally {
      setBusyId(null);
    }
  };

  const promote = async (entry: MemoryDto) => {
    setActionError(null);
    setNotice(null);
    setBusyId(entry.id);
    try {
      const promoted = await hub.memoryPromote(entry.id);
      setNotice(`Promoted to ${scopeLabel(promoted.scope)} scope.`);
      memoryQuery.refresh();
    } catch (error) {
      setActionError(HubError.from(error));
    } finally {
      setBusyId(null);
    }
  };

  return (
    <section className="audit-page memory-page" aria-label="Memory">
      <SessionPageHeading
        eyebrow="WORKSPACE"
        icon="brain"
        title="Memory"
        description="Shared lessons, fixes and decisions available to agents."
        action={
          <Button tone="primary" size="sm" onClick={openForm}>
            {formOpen ? "Close form" : "+ Add memory"}
          </Button>
        }
      />
      {formOpen ? (
        <section className="memory-form" aria-label="Add memory">
          <h3 className="settings-section-label">ADD MEMORY</h3>
          <Input
            label="Memory title"
            hint="1 to 240 characters"
            placeholder="Short lesson title"
            value={title}
            onChange={(event) => setTitle(event.target.value)}
          />
          <div className="memory-form__field">
            <label className="h-input__label" htmlFor="memory-body-input">
              Memory body
            </label>
            <textarea
              id="memory-body-input"
              aria-label="Memory body"
              className="memory-form__body"
              rows={4}
              placeholder="What should agents remember?"
              value={body}
              onChange={(event) => setBody(event.target.value)}
            />
          </div>
          <div className="memory-form__row">
            <Select
              label="Kind"
              options={KIND_OPTIONS.map((item) => item.label)}
              value={kindLabel(formKind)}
              onChange={(label) => {
                const found = KIND_OPTIONS.find((item) => item.label === label);
                if (found) setFormKind(found.value);
              }}
            />
            <Select
              label="Scope"
              options={SCOPES.map(scopeLabel)}
              value={scopeLabel(formScope)}
              onChange={(label) => {
                const found = SCOPES.find((scope) => scopeLabel(scope) === label);
                if (found) setFormScope(found);
              }}
            />
            <Input
              label="Tags"
              hint="Comma separated"
              placeholder="build, gotcha"
              value={tags}
              onChange={(event) => setTags(event.target.value)}
            />
          </div>
          {formError ? <Alert tone="warning" title="Check the memory" text={formError} /> : null}
          <div className="settings-actions">
            <Button tone="primary" size="sm" onClick={() => void submitMemory()}>
              Save memory
            </Button>
            <Button tone="ghost" size="sm" onClick={() => setFormOpen(false)}>
              Cancel
            </Button>
          </div>
        </section>
      ) : null}
      <div className="memory-toolbar">
        <form
          className="memory-search"
          onSubmit={(event) => {
            event.preventDefault();
            submitSearch();
          }}
        >
          <Input
            label="Search memory"
            hint=""
            placeholder="Search lessons, fixes, tags…"
            value={searchInput}
            onChange={(event) => setSearchInput(event.target.value)}
          />
          <Button tone="secondary" size="sm" type="submit">
            Search
          </Button>
          {appliedSearch ? (
            <Button tone="ghost" size="sm" type="button" onClick={clearSearch}>
              Clear
            </Button>
          ) : null}
        </form>
        <Select
          label="Kind filter"
          options={["All kinds", ...KIND_OPTIONS.map((item) => item.label)]}
          value={kindFilter}
          onChange={setKindFilter}
        />
      </div>
      <Tabs
        size="sm"
        items={SCOPE_TABS.map((label) => ({ label }))}
        value={scopeTab}
        onChange={setScopeTab}
        ariaLabel="Filter memory by scope"
      />
      {notice ? <Alert tone="success" title="Memory updated" text={notice} /> : null}
      {actionError ? <HubErrorAlert error={actionError} /> : null}
      {memoryQuery.error ? (
        <HubErrorAlert error={memoryQuery.error} onRetry={memoryQuery.refresh} />
      ) : null}
      {memoryQuery.loading && !memoryQuery.data ? <LoadingLine label="Loading memory…" /> : null}
      {!memoryQuery.loading && entries.length === 0 ? (
        <EmptyState
          icon="brain"
          title="No memory entries found"
          text="Add a lesson or change the search and scope filters."
        />
      ) : (
        <div className="memory-list">
          {entries.map((entry) => (
            <article key={entry.id} className="memory-card" aria-label={entry.title}>
              <header className="memory-card__head">
                <div className="memory-card__title-row">
                  <h3>{entry.title}</h3>
                  <Tag tone="neutral">{kindLabel(entry.kind)}</Tag>
                  <Tag tone={entry.scope === "global" ? "sun" : "neutral"}>
                    {scopeLabel(entry.scope)}
                  </Tag>
                </div>
                <div className="memory-card__actions">
                  <Button
                    tone="secondary"
                    size="compact"
                    disabled={busyId === entry.id}
                    onClick={() => void upvote(entry)}
                  >
                    Upvote ({entry.upvotes})
                  </Button>
                  <Button
                    tone="secondary"
                    size="compact"
                    disabled={entry.scope === "global" || busyId === entry.id}
                    onClick={() => void promote(entry)}
                  >
                    Promote
                  </Button>
                  <IconButton
                    icon="refresh"
                    label={`Refresh memory ${entry.title}`}
                    size={24}
                    iconSize={13}
                    onClick={() => memoryQuery.refresh()}
                  />
                </div>
              </header>
              <p className="memory-card__body">{entry.body}</p>
              <footer className="memory-card__meta">
                <span>Reused {entry.reuse_count} time(s)</span>
                {entry.tags.length ? (
                  <span className="memory-card__tags">
                    {entry.tags.map((tag) => (
                      <Tag key={tag} tone="neutral">
                        #{tag}
                      </Tag>
                    ))}
                  </span>
                ) : null}
              </footer>
            </article>
          ))}
        </div>
      )}
    </section>
  );
}
