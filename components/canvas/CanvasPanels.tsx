"use client";

import { useEffect, useRef, useState } from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import ChatComposer from "@/components/ui/ChatComposer";
import ChatMessage from "@/components/ui/ChatMessage";
import EmptyState from "@/components/ui/EmptyState";
import IconButton from "@/components/ui/IconButton";
import Input from "@/components/ui/Input";
import Search from "@/components/ui/Search";
import Tag from "@/components/ui/Tag";
import { TablerIcon, type TablerIconName } from "@/components/ui/Icon";
import { resolveSvgMarkup } from "@/lib/canvas/iconTexture";
import type { IconDto } from "@/lib/hub/bindings/IconDto";
import { hub, HubError } from "@/lib/hub/client";

function categoryFallbackIcon(icon: IconDto): TablerIconName {
  const cat = (icon.category ?? "").toLowerCase();
  const name = icon.name.toLowerCase();
  if (cat.includes("data") || name.includes("db") || name.includes("sql") || name.includes("redis")) return "database";
  if (cat.includes("sec") || name.includes("auth") || name.includes("lock") || name.includes("shield")) return "shield-lock";
  if (cat.includes("messag") || name.includes("queue") || name.includes("kafka") || name.includes("event")) return "webhook";
  if (cat.includes("cloud") || cat.includes("net") || name.includes("cdn") || name.includes("gateway")) return "world";
  if (cat.includes("ai") || name.includes("agent") || name.includes("llm") || name.includes("model")) return "brain";
  if (cat.includes("tech") || cat.includes("logo") || name.includes("code")) return "code";
  return "box";
}

function iconPreviewSrc(icon: IconDto, themeName: "light" | "dark"): string | null {
  if (!icon.svg_body) return null;
  let markup = resolveSvgMarkup(icon);
  if (!icon.palette) {
    const strokeColor = themeName === "dark" ? "#f0f4ed" : "#001010";
    markup = markup.replace(/currentColor/gi, strokeColor);
  }
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(markup)}`;
}

export type IconPickerProps = {
  open: boolean;
  busy: boolean;
  results: IconDto[];
  loadedIcons?: Map<string, IconDto>;
  themeName?: "light" | "dark";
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
  loadedIcons,
  themeName = "light",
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
    <div className="canvas-popover canvas-picker" role="dialog" aria-label="Icon picker">
      <header className="canvas-popover__head">
        <strong>Architecture icons</strong>
        <IconButton icon="x" label="Close icon picker" size={22} iconSize={13} onClick={onClose} />
      </header>
      <div className="canvas-picker__search">
        <Search
          size="sm"
          radius="sm"
          shortcut=""
          placeholder="Search icons (database, shield, queue…)"
          value={query}
          onChange={(next) => {
            setQuery(next);
            onSearch(next);
          }}
        />
      </div>
      {error ? (
        <div className="canvas-popover__pad">
          <Alert tone="danger" title="Icon error" text={error} />
        </div>
      ) : null}
      <div className="canvas-picker__results">
        {results.length === 0 ? (
          <EmptyState
            icon="sparkles"
            title="No icons match"
            text="Try a shorter query or upload custom SVG below."
          />
        ) : (
          <div className="canvas-picker__grid">
            {results.map((icon) => {
              const resolved = loadedIcons?.get(`${icon.library}:${icon.name}`) ?? icon;
              const src = iconPreviewSrc(resolved, themeName);
              return (
                <button
                  key={`${icon.library}:${icon.name}`}
                  type="button"
                  className="canvas-picker__item"
                  disabled={busy}
                  title={`${icon.library}:${icon.name}`}
                  onClick={() => onPick(resolved)}
                >
                  <span className="canvas-picker__swatch" aria-hidden="true">
                    {src ? (
                      // eslint-disable-next-line @next/next/no-img-element
                      <img src={src} alt="" width={16} height={16} className="canvas-picker__svg" />
                    ) : (
                      <TablerIcon name={categoryFallbackIcon(resolved)} size={15} />
                    )}
                  </span>
                  <span className="canvas-picker__name">{icon.name}</span>
                  <span className="canvas-picker__lib">{icon.library}</span>
                </button>
              );
            })}
          </div>
        )}
      </div>
      <div className="canvas-picker__upload">
        <p className="canvas-inspector__eyebrow">Custom SVG</p>
        <Input
          label="Icon name"
          placeholder="e.g. billing-core"
          value={uploadName}
          onChange={(event) => setUploadName(event.target.value)}
        />
        <textarea
          className="canvas-textarea"
          aria-label="SVG markup"
          placeholder='<svg viewBox="0 0 24 24">...</svg>'
          rows={3}
          value={uploadSvg}
          onChange={(event) => setUploadSvg(event.target.value)}
        />
        <Button
          size="compact"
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
        <header className="canvas-popover__head">
          <div>
            <p className="canvas-inspector__eyebrow">Change Order</p>
            <h3>{state.mode === "resolve" ? "Resolve drift violation" : `Amend ${state.nodeLabel}`}</h3>
          </div>
          <IconButton icon="x" label="Close change order" size={24} iconSize={14} onClick={onCancel} />
        </header>
        {isPending ? (
          <div className="canvas-dialog__body">
            <Alert
              tone="info"
              title={`Pending approval · ${state.orderId}`}
              text="Approving writes an immutable graph snapshot under the current plan version."
            />
            <div className="canvas-dialog__actions">
              <Button size="sm" tone="primary" disabled={busy} onClick={() => onApply(true)}>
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
              <span>Rationale</span>
              <textarea
                id="change-order-rationale"
                className="canvas-textarea"
                rows={3}
                value={state.rationale}
                disabled={busy}
                placeholder="Why does the architecture need this change?"
                onChange={(event) =>
                  onChange({ ...state, rationale: event.target.value, error: null })
                }
              />
            </label>
            {state.error ? <Alert tone="danger" title="Change order failed" text={state.error} /> : null}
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

type DesignMessage = { id: string; role: "human" | "assistant"; body: string; time: string };

function nowLabel(): string {
  return new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

export function AIDesignDrawer({
  open,
  projectId,
  onClose,
}: {
  open: boolean;
  projectId: string;
  onClose: () => void;
}) {
  const [messages, setMessages] = useState<DesignMessage[]>([]);
  const [conversationId, setConversationId] = useState<string | null>(null);
  const conversationRef = useRef<string | null>(null);
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    conversationRef.current = conversationId;
  }, [conversationId]);

  if (!open) return null;

  const send = async (raw: string) => {
    const text = raw.trim();
    if (!text) return;
    setSending(true);
    setError(null);
    setMessages((items) => [...items, { id: `h-${Date.now()}`, role: "human", body: text, time: nowLabel() }]);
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
      const result = await hub.chatSend(id, text, {});
      const reply = result.reply;
      if (reply) {
        setMessages((items) => [
          ...items,
          { id: reply.id, role: "assistant", body: reply.body, time: nowLabel() },
        ]);
      }
    } catch (caught) {
      setError(HubError.from(caught).message);
    } finally {
      setSending(false);
    }
  };

  return (
    <aside className="canvas-popover canvas-ai" aria-label="AI Co-Design">
      <header className="canvas-popover__head">
        <div>
          <p className="canvas-inspector__eyebrow">AI Co-Design</p>
          <strong>Draft the blueprint together</strong>
        </div>
        <IconButton icon="x" label="Close AI co-design" size={22} iconSize={13} onClick={onClose} />
      </header>
      <div className="canvas-ai__body">
        {error ? <Alert tone="danger" title="Co-design error" text={error} /> : null}
        {messages.length === 0 ? (
          <EmptyState
            icon="sparkles"
            title="Co-design your architecture"
            text="Describe systems, modules, or flows and tag @agent or @model inline. Canvas updates stream live from graph events."
          />
        ) : (
          <div className="canvas-ai__messages">
            {messages.map((message) =>
              message.role === "human" ? (
                <ChatMessage key={message.id} role="human" name="You" time={message.time}>
                  {message.body}
                </ChatMessage>
              ) : (
                <ChatMessage
                  key={message.id}
                  role="agent"
                  name="Architect"
                  roleLabel="co-design"
                  time={message.time}
                  chat={message.body}
                  defaultChatOpen
                />
              ),
            )}
          </div>
        )}
      </div>
      <div className="canvas-ai__footer">
        <ChatComposer
          placeholder="Describe a change, @ to tag a model or agent…"
          disabled={sending}
          onSend={(text) => void send(text)}
        />
        <Tag tone="neutral">Live via Canvas MCP</Tag>
      </div>
    </aside>
  );
}
