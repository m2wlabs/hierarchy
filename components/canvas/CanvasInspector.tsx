"use client";

import { useState } from "react";
import Button from "@/components/ui/Button";
import IconButton from "@/components/ui/IconButton";
import Input from "@/components/ui/Input";
import Tag from "@/components/ui/Tag";
import { TablerIcon } from "@/components/ui/Icon";
import type { CanvasNode, CanvasViolation, GraphKind } from "@/lib/canvas/types";

export type CanvasInspectorProps = {
  node: CanvasNode | null;
  planLocked: boolean;
  violations: CanvasViolation[];
  nodeCount: number;
  edgeCount: number;
  unmappedCount: number;
  busy: boolean;
  onSaveLabel: (node: CanvasNode, label: string) => Promise<void>;
  onDelete: (node: CanvasNode) => void;
  onUnpin: (node: CanvasNode) => void;
  onOpenIcons: () => void;
  onProposeChangeOrder: (kind: "change" | "resolve", node: CanvasNode | null, label: string, violation: CanvasViolation | null) => void;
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

export default function CanvasInspector({
  node,
  planLocked,
  violations,
  nodeCount,
  edgeCount,
  unmappedCount,
  busy,
  onSaveLabel,
  onDelete,
  onUnpin,
  onOpenIcons,
  onProposeChangeOrder,
  onFocusNode,
  onSelectNode,
}: CanvasInspectorProps) {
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

  return (
    <aside className="canvas-inspector" aria-label="Canvas inspector">
      <header className="canvas-inspector__head">
        <div>
          <p className="canvas-inspector__eyebrow">Inspector</p>
          <h3 className="canvas-inspector__title">{node ? node.label : "Scene overview"}</h3>
        </div>
        {node ? (
          <span className="canvas-inspector__kind">{kind === "blueprint" ? "Blueprint" : "Live"}</span>
        ) : null}
      </header>

      {node ? (
        <div className="canvas-inspector__body">
          <section className="canvas-inspector__section">
            <div className="canvas-inspector__tags">
              <Tag tone={lockedBlueprint ? "danger" : "neutral"}>Z{node.zoom_level}</Tag>
              <Tag tone="neutral">{node.node_type.replace(/_/g, " ")}</Tag>
              {node.lane ? <Tag tone="neutral">{node.lane}</Tag> : null}
              <Tag tone={node.mapped_state === "unmapped" ? "sun" : "success"}>
                {stateLabel(node.mapped_state)}
              </Tag>
              {node.pinned ? <Tag tone="sun">Pinned</Tag> : null}
            </div>
            <Input
              label="Label"
              hint={lockedBlueprint ? "Blueprint is locked for the current stage." : ""}
              value={label}
              disabled={!editable || busy}
              onChange={(event) => setDraft({ id: node.id, label: event.target.value })}
              onKeyDown={(event) => {
                if (event.key === "Enter" && dirty) saveLabel();
              }}
            />
            <div className="canvas-inspector__actions">
              <Button
                size="sm"
                tone="secondary"
                disabled={!editable || !dirty || busy}
                onClick={saveLabel}
              >
                Save label
              </Button>
              {lockedBlueprint ? (
                <Button
                  size="sm"
                  tone="primary"
                  disabled={busy}
                  onClick={() => onProposeChangeOrder("change", node, label.trim() || node.label, null)}
                >
                  Propose change order
                </Button>
              ) : null}
            </div>
          </section>

          <section className="canvas-inspector__section">
            <h4 className="canvas-inspector__subhead">Details</h4>
            <dl className="canvas-inspector__facts">
              <div><dt>ID</dt><dd title={node.id}>{node.id.slice(0, 12)}</dd></div>
              {node.path ? <div><dt>Path</dt><dd title={node.path}>{node.path}</dd></div> : null}
              {node.contract_kind ? <div><dt>Contract</dt><dd>{node.contract_kind}</dd></div> : null}
              {node.plan_task_id ? <div><dt>Plan task</dt><dd title={node.plan_task_id}>{node.plan_task_id.slice(0, 12)}</dd></div> : null}
              {node.blueprint_node_id ? (
                <div>
                  <dt>Blueprint node</dt>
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
              {node.status ? <div><dt>Status</dt><dd>{node.status}</dd></div> : null}
              <div>
                <dt>Icon</dt>
                <dd>{node.icon_library && node.icon_name ? `${node.icon_library}:${node.icon_name}` : "None"}</dd>
              </div>
              <div><dt>Globs</dt><dd title={node.path_globs_json}>{node.path_globs_json}</dd></div>
            </dl>
          </section>

          <section className="canvas-inspector__section">
            <h4 className="canvas-inspector__subhead">Actions</h4>
            <div className="canvas-inspector__actions">
              <Button size="sm" tone="secondary" disabled={!editable || busy} onClick={onOpenIcons}>
                <TablerIcon name="palette" size={14} /> Icon
              </Button>
              <Button
                size="sm"
                tone="secondary"
                disabled={!editable || !node.pinned || busy}
                onClick={() => onUnpin(node)}
              >
                <TablerIcon name="pin" size={14} /> Unpin
              </Button>
              <Button
                size="sm"
                tone="danger"
                disabled={!editable || busy}
                onClick={() => onDelete(node)}
              >
                <TablerIcon name="trash" size={14} /> Delete
              </Button>
            </div>
            {lockedBlueprint ? (
              <p className="canvas-inspector__note">
                Locked plan. Structural changes require an approved Change Order.
              </p>
            ) : null}
          </section>
        </div>
      ) : (
        <div className="canvas-inspector__body">
          <section className="canvas-inspector__section">
            <dl className="canvas-inspector__stats">
              <div><dt>Nodes</dt><dd>{nodeCount}</dd></div>
              <div><dt>Edges</dt><dd>{edgeCount}</dd></div>
              <div><dt>Unmapped</dt><dd>{unmappedCount}</dd></div>
              <div><dt>Open drift</dt><dd>{openViolations.length}</dd></div>
            </dl>
            <p className="canvas-inspector__note">
              Select a node to inspect its task, files, contract and drift state. Drag boxes to pin them,
              drag a wire segment to nudge it, double-click a label to rename.
            </p>
          </section>
        </div>
      )}

      <section className="canvas-inspector__section canvas-inspector__drift" aria-label="Architecture drift">
        <h4 className="canvas-inspector__subhead">
          {openViolations.length > 0 ? (
            <span className="canvas-inspector__alert">
              <TablerIcon name="alert-triangle" size={14} /> {openViolations.length} open violation
              {openViolations.length === 1 ? "" : "s"}
            </span>
          ) : (
            <span className="canvas-inspector__ok">
              <TablerIcon name="shield-check" size={14} /> No open drift
            </span>
          )}
        </h4>
        {openViolations.length > 0 ? (
          <ul className="canvas-violations">
            {openViolations.map((violation) => (
              <li key={violation.id} className="canvas-violation">
                <div className="canvas-violation__top">
                  <span className="canvas-violation__kind">{violation.kind.replace(/_/g, " ")}</span>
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
                <p className="canvas-violation__msg">{violation.message}</p>
                <div className="canvas-violation__actions">
                  <Button
                    size="compact"
                    tone="secondary"
                    disabled={busy}
                    onClick={() => onProposeChangeOrder("resolve", null, "", violation)}
                  >
                    Resolve via Change Order
                  </Button>
                </div>
              </li>
            ))}
          </ul>
        ) : null}
      </section>
    </aside>
  );
}
