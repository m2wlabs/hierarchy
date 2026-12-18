"use client";

import { useEffect, useRef, useState } from "react";
import Button from "@/components/ui/Button";
import IconButton from "@/components/ui/IconButton";
import Input from "@/components/ui/Input";
import Select from "@/components/ui/Select";
import Tag from "@/components/ui/Tag";
import { TablerIcon } from "@/components/ui/Icon";
import type { IconDto } from "@/lib/hub/bindings/IconDto";
import { hub, HubError } from "@/lib/hub/client";
import { useHub, useHubQuery } from "@/lib/hub/react";

export type IconPickerProps = {
  open: boolean;
  busy: boolean;
  results: IconDto[];
  error: string | null;
  onSearch: (query: string) => void;
  onPick: (icon: IconDto) => void;
  onUpload: (name: string, svg: string) => void;
  onClose: () => void;
};

export function IconPickerPanel({
  open,
  busy,
  results,
  error,
  onSearch,
  onPick,
  onUpload,
  onClose,
}: IconPickerProps) {
  const [query, setQuery] = useState("");
  const [uploadName, setUploadName] = useState("");
  const [uploadSvg, setUploadSvg] = useState("");

  useEffect(() => {
    if (open) onSearch("");
    // Only fetch the initial catalog when the picker opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  if (!open) return null;

  return (
    <div className="canvas-picker" role="dialog" aria-label="Icon picker">
      <header className="canvas-picker__head">
        <strong>Architecture icons</strong>
        <IconButton icon="x" label="Close icon picker" size={24} iconSize={14} onClick={onClose} />
      </header>
      <div className="canvas-picker__search-row">
        <Input
          label=""
          hint=""
          placeholder="Search icons, e.g. database, shield, queue"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") onSearch(query);
          }}
        />
        <Button size="sm" tone="secondary" disabled={busy} onClick={() => onSearch(query)}>
          <TablerIcon name="search" size={14} /> Search
        </Button>
      </div>
      {error ? <p className="canvas-picker__error">{error}</p> : null}
      <div className="canvas-picker__results">
        {results.length === 0 ? (
          <p className="canvas-picker__empty">No icons match. Try a shorter query or upload custom SVG.</p>
        ) : (
          results.map((icon) => (
            <button
              key={`${icon.library}:${icon.name}`}
              type="button"
              className="canvas-picker__item"
              disabled={busy}
              title={`${icon.library}:${icon.name}`}
              onClick={() => onPick(icon)}
            >
              <span className="canvas-picker__swatch" aria-hidden="true">
                {icon.name.slice(0, 1).toUpperCase()}
              </span>
              <span className="canvas-picker__name">{icon.name}</span>
              <span className="canvas-picker__lib">{icon.library}</span>
            </button>
          ))
        )}
      </div>
      <div className="canvas-picker__upload">
        <p className="canvas-picker__subhead">Upload custom SVG</p>
        <Input
          label=""
          hint=""
          placeholder="Icon name"
          value={uploadName}
          onChange={(event) => setUploadName(event.target.value)}
        />
        <textarea
          className="canvas-picker__textarea"
          aria-label="SVG markup"
          placeholder='<svg viewBox="0 0 24 24">...</svg>'
          rows={3}
          value={uploadSvg}
          onChange={(event) => setUploadSvg(event.target.value)}
        />
        <Button
          size="sm"
          tone="secondary"
          disabled={busy || !uploadName.trim() || !uploadSvg.trim()}
          onClick={() => onUpload(uploadName.trim(), uploadSvg.trim())}
        >
          Upload & apply
        </Button>
      </div>
    </div>
  );
}

export type ChangeOrderState = {
  mode: "change" | "resolve";
  nodeLabel: string;
  rationale: string;
  proposalLabel: string;
  orderId: string | null;
  error: string | null;
};

export type ChangeOrderDialogProps = {
  state: ChangeOrderState | null;
  busy: boolean;
  onChange: (next: ChangeOrderState) => void;
  onCancel: () => void;
  onPropose: () => void;
  onApply: (approved: boolean) => void;
};

export function ChangeOrderDialog({
  state,
  busy,
  onChange,
  onCancel,
  onPropose,
  onApply,
}: ChangeOrderDialogProps) {
  if (!state) return null;
  const isPending = Boolean(state.orderId);
  return (
    <div className="canvas-dialog__scrim" role="presentation">
      <div className="canvas-dialog" role="dialog" aria-label="Change order">
        <header className="canvas-dialog__head">
          <div>
            <p className="canvas-inspector__eyebrow">Change Order</p>
            <h3>{state.mode === "resolve" ? "Resolve drift violation" : `Amend ${state.nodeLabel}`}</h3>
          </div>
          <IconButton icon="x" label="Close change order" size={26} iconSize={14} onClick={onCancel} />
        </header>
        {isPending ? (
          <div className="canvas-dialog__body">
            <p className="canvas-dialog__note">
              Change order <code>{state.orderId}</code> is pending human approval. Approving writes an
              immutable graph snapshot under the current plan version.
            </p>
            <div className="canvas-dialog__actions">
              <Button
                size="sm"
                tone="primary"
                disabled={busy}
                onClick={() => onApply(true)}
              >
                Approve & apply
              </Button>
              <Button size="sm" tone="secondary" disabled={busy} onClick={() => onApply(false)}>
                Reject
              </Button>
            </div>
          </div>
        ) : (
          <div className="canvas-dialog__body">
            {state.mode === "change" ? (
              <Input
                label="Proposed label"
                hint="Applied to the blueprint when approved."
                value={state.proposalLabel}
                disabled={busy}
                onChange={(event) =>
                  onChange({ ...state, proposalLabel: event.target.value, error: null })
                }
              />
            ) : (
              <p className="canvas-dialog__note">
                Approving amends the locked blueprint and marks open drift violations as resolved by
                change order. An immutable snapshot is recorded.
              </p>
            )}
            <label className="canvas-dialog__field" htmlFor="change-order-rationale">
              Rationale
              <textarea
                id="change-order-rationale"
                rows={3}
                value={state.rationale}
                disabled={busy}
                placeholder="Why does the architecture need this change?"
                onChange={(event) =>
                  onChange({ ...state, rationale: event.target.value, error: null })
                }
              />
            </label>
            {state.error ? <p className="canvas-dialog__error">{state.error}</p> : null}
            <div className="canvas-dialog__actions">
              <Button
                size="sm"
                tone="primary"
                disabled={
                  busy ||
                  !state.rationale.trim() ||
                  (state.mode === "change" && !state.proposalLabel.trim())
                }
                onClick={onPropose}
              >
                Submit change order
              </Button>
              <Button size="sm" tone="secondary" disabled={busy} onClick={onCancel}>
                Cancel
              </Button>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

type DesignMessage = { id: string; role: "human" | "assistant"; body: string };

export function AIDesignDrawer({
  open,
  workspaceId,
  projectId,
  onClose,
}: {
  open: boolean;
  workspaceId: string;
  projectId: string;
  onClose: () => void;
}) {
  const { available } = useHub();
  const providersQuery = useHubQuery(
    `providers:${workspaceId}`,
    () => hub.providerList(workspaceId),
    { enabled: available && Boolean(workspaceId) },
  );
  const choices = (providersQuery.data ?? []).flatMap((provider) =>
    provider.connected && provider.enabled
      ? provider.models.map((model) => ({
          label: `${provider.display_name} · ${model.label ?? model.model_id}`,
          providerId: provider.id,
          modelId: model.model_id,
        }))
      : [],
  );
  const labels = choices.map((choice) => choice.label);
  const [modelLabel, setModelLabel] = useState("");
  const effectiveLabel = labels.includes(modelLabel) ? modelLabel : (labels[0] ?? "");
  const choice = choices.find((item) => item.label === effectiveLabel) ?? null;
  const [prompt, setPrompt] = useState("");
  const [messages, setMessages] = useState<DesignMessage[]>([]);
  const [conversationId, setConversationId] = useState<string | null>(null);
  const conversationRef = useRef<string | null>(null);
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    conversationRef.current = conversationId;
  }, [conversationId]);

  if (!open) return null;

  const send = async () => {
    const text = prompt.trim();
    if (!text) return;
    if (!choice) {
      setError("Connect an AI provider in Settings to start AI Co-Design.");
      return;
    }
    setSending(true);
    setError(null);
    setPrompt("");
    setMessages((items) => [...items, { id: `h-${Date.now()}`, role: "human", body: text }]);
    try {
      let id = conversationRef.current;
      if (!id) {
        const conversation = await hub.conversationCreate(
          projectId,
          "group_chat",
          "Canvas Co-Design",
        );
        id = conversation.id;
        conversationRef.current = id;
        setConversationId(id);
      }
      const result = await hub.chatSend(id, text, {
        providerId: choice.providerId,
        modelId: choice.modelId,
      });
      const reply = result.reply;
      if (reply) {
        setMessages((items) => [
          ...items,
          { id: reply.id, role: "assistant", body: reply.body },
        ]);
      }
    } catch (caught) {
      setError(HubError.from(caught).message);
    } finally {
      setSending(false);
    }
  };

  return (
    <aside className="canvas-ai" aria-label="AI Co-Design">
      <header className="canvas-ai__head">
        <div>
          <p className="canvas-inspector__eyebrow">AI Co-Design</p>
          <strong>Draft the blueprint together</strong>
        </div>
        <IconButton icon="x" label="Close AI co-design" size={24} iconSize={14} onClick={onClose} />
      </header>
      <p className="canvas-ai__hint">
        Ask for systems, modules or flows. Connected agents with Canvas MCP tools can write draft
        boxes and wires; the canvas updates live from graph events.
      </p>
      <Select
        size="sm"
        options={labels.length > 0 ? labels : ["No model connected"]}
        value={effectiveLabel || "No model connected"}
        onChange={setModelLabel}
        disabled={labels.length === 0}
      />
      <div className="canvas-ai__messages">
        {messages.length === 0 ? (
          <p className="canvas-ai__empty">
            Try: “Split the billing service into invoice and payment modules.”
          </p>
        ) : (
          messages.map((message) => (
            <div key={message.id} className={`canvas-ai__msg canvas-ai__msg--${message.role}`}>
              <span className="canvas-ai__role">
                {message.role === "human" ? "You" : "Assistant"}
              </span>
              <p>{message.body}</p>
            </div>
          ))
        )}
      </div>
      {error ? <p className="canvas-ai__error">{error}</p> : null}
      <div className="canvas-ai__composer">
        <textarea
          aria-label="Co-design prompt"
          rows={3}
          value={prompt}
          placeholder="Describe an architecture change…"
          onChange={(event) => setPrompt(event.target.value)}
        />
        <Button
          size="sm"
          tone="primary"
          disabled={sending || !prompt.trim()}
          onClick={() => void send()}
        >
          <TablerIcon name="send" size={14} /> {sending ? "Sending…" : "Send"}
        </Button>
      </div>
      <div className="canvas-ai__tags">
        <Tag tone="neutral">Draft edits through Canvas MCP</Tag>
      </div>
    </aside>
  );
}
