"use client";

import { useState } from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import EmptyState from "@/components/ui/EmptyState";
import IconButton from "@/components/ui/IconButton";
import Input from "@/components/ui/Input";
import ScrollArea from "@/components/ui/ScrollArea";
import Select from "@/components/ui/Select";
import StatusBadge, { type StatusBadgeTone } from "@/components/ui/StatusBadge";
import Tabs from "@/components/ui/Tabs";
import Tag from "@/components/ui/Tag";
import { TablerIcon } from "@/components/ui/Icon";
import type { PathTraceDto } from "@/lib/hub/bindings/PathTraceDto";
import type { CanvasNode, CanvasViolation, GraphKind } from "@/lib/canvas/types";

export type TraceDirection = "downstream" | "upstream" | "both";
const TRACE_DIRECTIONS: TraceDirection[] = ["downstream", "upstream", "both"];
const INSPECTOR_TABS = ["Inspector", "Drift", "Trace"];

export type CanvasInspectorProps = {
  node: CanvasNode | null;
  planLocked: boolean;
  violations: CanvasViolation[];
  nodeCount: number;
  edgeCount: number;
  unmappedCount: number;
  busy: boolean;
  traceReport: PathTraceDto | null;
  traceDirection: TraceDirection;
  nodesById: Map<string, CanvasNode>;
  onTraceDirectionChange: (direction: TraceDirection) => void;
  onClearTrace: () => void;
  onSaveLabel: (node: CanvasNode, label: string) => Promise<void>;
  onDelete: (node: CanvasNode) => void;
  onUnpin: (node: CanvasNode) => void;
  onOpenIcons: () => void;
  onProposeChangeOrder: (
    kind: "change" | "resolve",
    node: CanvasNode | null,
    label: string,
    violation: CanvasViolation | null,
  ) => void;
  onFocusNode: (id: string) => void;
  onSelectNode: (id: string) => void;
};

function stateLabel(state: string): string {
  switch (state) {
    case "unmapped":
      return "Unmapped";
    case "mapped":
      return "Mapped";
    case "partial":
      return "Partial";
    default:
      return state;
  }
}

function nodeStatusTone(status: string | null | undefined): StatusBadgeTone {
  switch (status) {
    case "approved":
    case "merged":
      return "approved";
    case "in_review":
    case "evidence_posted":
      return "in-review";
    case "claimed":
      return "claimed";
    case "in_progress":
      return "in-progress";
    case "blocked":
    case "drift":
      return "blocked";
    default:
      return "pending";
  }
}

export default function CanvasInspector({
  node,
  planLocked,
  violations,
  nodeCount,
  edgeCount,
  unmappedCount,
  busy,
  traceReport,
  traceDirection,
  nodesById,
  onTraceDirectionChange,
  onClearTrace,
  onSaveLabel,
  onDelete,
  onUnpin,
  onOpenIcons,
  onProposeChangeOrder,
  onFocusNode,
  onSelectNode,
}: CanvasInspectorProps) {
  const [tab, setTab] = useState(0);
  const [draft, setDraft] = useState<{ id: string; label: string } | null>(null);
  const label = draft && node && draft.id === node.id ? draft.label : (node?.label ?? "");
  const saveLabel = () => {
    if (!node || !label.trim()) return;
    const value = label.trim();
    setDraft(null);
    void onSaveLabel(node, value);
  };

  const openViolations = violations.filter((violation) => violation.status === "open");
  const lockedBlueprint = Boolean(node && node.graph_kind === "blueprint" && planLocked);
  const editable = Boolean(node && !lockedBlueprint);
  const dirty = Boolean(node && label.trim() && label.trim() !== node.label);
  const kind: GraphKind | null = node?.graph_kind ?? null;

  const renderDriftList = () => (
    <section className="canvas-inspector__drift" aria-label="Architecture drift">
      <header className="canvas-card__head">
        <span className="canvas-card__title">Drift checks</span>
        {openViolations.length > 0 ? (
          <StatusBadge status="blocked">
            {openViolations.length} open violation{openViolations.length === 1 ? "" : "s"}
          </StatusBadge>
        ) : (
          <StatusBadge status="approved">No open drift</StatusBadge>
        )}
      </header>
      {openViolations.length > 0 ? (
        <div className="canvas-drift-list">
          {openViolations.map((violation) => (
            <div key={violation.id} className="canvas-drift-item">
              <Alert
                tone="danger"
                title={violation.kind.replace(/_/g, " ")}
                text={violation.message}
              />
              <div className="canvas-card__actions">
                <Button
                  size="compact"
                  tone="secondary"
                  disabled={busy}
                  onClick={() => onProposeChangeOrder("resolve", null, "", violation)}
                >
                  Resolve via Change Order
                </Button>
                {violation.source_node_id ? (
                  <IconButton
                    icon="focus-2"
                    label="Focus violation node"
                    size={22}
                    iconSize={13}
                    onClick={() => onFocusNode(violation.source_node_id ?? "")}
                  />
                ) : null}
              </div>
            </div>
          ))}
        </div>
      ) : tab === 1 ? (
        <EmptyState
          icon="shield-check"
          title="No drift violations"
          text="Live edges match the locked Architecture Plan."
        />
      ) : null}
    </section>
  );

  const renderTraceCard = () => {
    if (!traceReport) {
      if (tab !== 2) return null;
      return (
        <EmptyState
          icon="route-2"
          title="No active path trace"
          text="Pick the Path Trace tool from the left rail and click any node."
        />
      );
    }
    return (
      <section className="canvas-card" role="region" aria-label="Path trace diagnostics">
        <header className="canvas-card__head">
          <span className="canvas-card__title">
            {nodesById.get(traceReport.start_node_id)?.label ?? "Path Tracer"}
          </span>
          <div className="canvas-card__head-right">
            <Tag tone="sun">{traceReport.visited_node_ids.length} visited</Tag>
            <IconButton
              icon="x"
              label="Clear path trace"
              size={22}
              iconSize={13}
              onClick={onClearTrace}
            />
          </div>
        </header>
        <Select
          label="Direction"
          size="xs"
          options={TRACE_DIRECTIONS}
          value={traceDirection}
          onChange={(value) => onTraceDirectionChange(value as TraceDirection)}
        />
        {traceReport.diagnostics.length > 0 ? (
          <div className="canvas-trace-list">
            {traceReport.diagnostics.map((diagnostic, index) => (
              <div key={`${diagnostic.kind}-${index}`} className="canvas-trace-item">
                <Tag
                  tone={
                    diagnostic.kind === "cycle" || diagnostic.kind === "unguarded_entrypoint"
                      ? "danger"
                      : "neutral"
                  }
                >
                  {diagnostic.kind.replace(/_/g, " ")}
                </Tag>
                <p className="canvas-trace-item__msg">{diagnostic.message}</p>
                {diagnostic.node_ids[0] ? (
                  <Button
                    size="compact"
                    tone="ghost"
                    onClick={() => onFocusNode(diagnostic.node_ids[0])}
                  >
                    Focus node
                  </Button>
                ) : null}
              </div>
            ))}
          </div>
        ) : (
          <StatusBadge status="approved">No diagnostics on this path</StatusBadge>
        )}
      </section>
    );
  };

  return (
    <aside className="canvas-inspector" aria-label="Canvas inspector">
      <header className="canvas-inspector__bar">
        <Tabs
          size="sm"
          items={INSPECTOR_TABS}
          value={tab}
          onChange={setTab}
          ariaLabel="Inspector sections"
        />
        {node ? (
          <IconButton
            icon="pin"
            label={node.pinned ? "Unpin node" : "Unpinned"}
            size={22}
            iconSize={13}
            disabled={!editable || !node.pinned || busy}
            onClick={() => onUnpin(node)}
          />
        ) : null}
      </header>

      <ScrollArea className="canvas-inspector__scroll">
        <div className="canvas-inspector__body">
          {tab === 0 ? (
          <>
            {node ? (
              <>
                <section className="canvas-card">
                  <header className="canvas-card__head">
                    <div className="canvas-card__titles">
                      <h3 className="canvas-card__heading">{node.label}</h3>
                      <span className="canvas-card__sub">
                        Z{node.zoom_level} · {(node.lane ?? node.node_type).replace(/_/g, " ")}
                      </span>
                    </div>
                    <StatusBadge status={nodeStatusTone(node.status)}>
                      {node.status ? node.status.replace(/_/g, " ") : stateLabel(node.mapped_state)}
                    </StatusBadge>
                  </header>
                  <div className="canvas-card__tags">
                    <Tag tone="neutral">{kind === "blueprint" ? "Blueprint" : "Live"}</Tag>
                    <Tag tone={node.mapped_state === "unmapped" ? "sun" : "success"}>
                      {stateLabel(node.mapped_state)}
                    </Tag>
                    {node.pinned ? <Tag tone="sun">Pinned</Tag> : null}
                  </div>
                  <Input
                    label="Label"
                    hint={lockedBlueprint ? "Locked plan — changes require a Change Order." : ""}
                    value={label}
                    disabled={!editable || busy}
                    onChange={(event) => setDraft({ id: node.id, label: event.target.value })}
                    onKeyDown={(event) => {
                      if (event.key === "Enter" && dirty) saveLabel();
                    }}
                  />
                  <div className="canvas-card__actions">
                    <Button
                      size="compact"
                      tone="secondary"
                      disabled={!editable || !dirty || busy}
                      onClick={saveLabel}
                    >
                      Save label
                    </Button>
                    <Button size="compact" tone="secondary" disabled={!editable || busy} onClick={onOpenIcons}>
                      <TablerIcon name="palette" size={13} /> Icon
                    </Button>
                    <Button
                      size="compact"
                      tone="secondary"
                      disabled={!editable || !node.pinned || busy}
                      onClick={() => onUnpin(node)}
                    >
                      <TablerIcon name="pin" size={13} /> Unpin
                    </Button>
                    <Button size="compact" tone="danger" disabled={!editable || busy} onClick={() => onDelete(node)}>
                      <TablerIcon name="trash" size={13} /> Delete
                    </Button>
                    {lockedBlueprint ? (
                      <Button
                        size="compact"
                        tone="primary"
                        disabled={busy}
                        onClick={() => onProposeChangeOrder("change", node, label.trim() || node.label, null)}
                      >
                        Propose change order
                      </Button>
                    ) : null}
                  </div>
                </section>

                <section className="canvas-card">
                  <header className="canvas-card__head">
                    <span className="canvas-card__title">Details</span>
                  </header>
                  <dl className="canvas-facts">
                    <div><dt>ID</dt><dd title={node.id}>{node.id.slice(0, 12)}</dd></div>
                    {node.path ? <div><dt>Path</dt><dd title={node.path}>{node.path}</dd></div> : null}
                    {node.contract_kind ? <div><dt>Contract</dt><dd>{node.contract_kind}</dd></div> : null}
                    {node.plan_task_id ? <div><dt>Plan task</dt><dd title={node.plan_task_id}>{node.plan_task_id.slice(0, 12)}</dd></div> : null}
                    {node.blueprint_node_id ? (
                      <div>
                        <dt>Blueprint</dt>
                        <dd>
                          <button
                            type="button"
                            className="canvas-link"
                            onClick={() => {
                              onSelectNode(node.blueprint_node_id ?? "");
                              onFocusNode(node.blueprint_node_id ?? "");
                            }}
                          >
                            {node.blueprint_node_id.slice(0, 12)}
                          </button>
                        </dd>
                      </div>
                    ) : null}
                    {node.phase_id ? <div><dt>Phase</dt><dd title={node.phase_id}>{node.phase_id.slice(0, 12)}</dd></div> : null}
                    {node.agent_id ? <div><dt>Agent</dt><dd title={node.agent_id}>{node.agent_id.slice(0, 12)}</dd></div> : null}
                    <div>
                      <dt>Icon</dt>
                      <dd>{node.icon_library && node.icon_name ? `${node.icon_library}:${node.icon_name}` : "None"}</dd>
                    </div>
                    <div><dt>Globs</dt><dd title={node.path_globs_json}>{node.path_globs_json}</dd></div>
                  </dl>
                </section>
              </>
            ) : (
              <section className="canvas-card">
                <header className="canvas-card__head">
                  <span className="canvas-card__title">Scene overview</span>
                  <Tag tone="neutral">{planLocked ? "Locked" : "Draft"}</Tag>
                </header>
                <dl className="canvas-stats">
                  <div><dt>Nodes</dt><dd>{nodeCount}</dd></div>
                  <div><dt>Edges</dt><dd>{edgeCount}</dd></div>
                  <div><dt>Unmapped</dt><dd>{unmappedCount}</dd></div>
                  <div><dt>Open drift</dt><dd>{openViolations.length}</dd></div>
                </dl>
                <p className="canvas-card__note">
                  Select a node to inspect its contracts, files, and drift state. Drag boxes to pin,
                  drag wire segments to nudge, or double-click a label to rename.
                </p>
              </section>
            )}
            {renderTraceCard()}
            {renderDriftList()}
          </>
        ) : null}

          {tab === 1 ? renderDriftList() : null}
          {tab === 2 ? renderTraceCard() : null}
        </div>
      </ScrollArea>

      <footer className="canvas-inspector__foot">
        <span>WebGL2 · {nodeCount} boxes · {edgeCount} wires</span>
        <span>{planLocked ? "Locked" : "Draft"}</span>
      </footer>
    </aside>
  );
}
