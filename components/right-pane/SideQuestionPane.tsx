"use client";

import { useEffect, useRef, useState } from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import ChatComposer from "@/components/ui/ChatComposer";
import ChatMessage from "@/components/ui/ChatMessage";
import EmptyState from "@/components/ui/EmptyState";
import IconButton from "@/components/ui/IconButton";
import Select from "@/components/ui/Select";
import Tag from "@/components/ui/Tag";
import { TablerIcon } from "@/components/ui/Icon";
import { HubErrorAlert, LoadingLine } from "@/components/dashboard/HubStates";
import type { MessageDto } from "@/lib/hub/bindings/MessageDto";
import { hub, HubError } from "@/lib/hub/client";
import { subscribe } from "@/lib/hub/events";
import { useHub, useHubQuery } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";

type ModelChoice = { label: string; providerId: string; modelId: string };

function messageTime(ms: number): string {
  return new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

export default function SideQuestionPane({ selectedTaskId }: { selectedTaskId: string | null }) {
  const { available } = useHub();
  const { workspace, project } = useHubWorkspace();
  const providersQuery = useHubQuery(
    `providers:${workspace?.id ?? "none"}`,
    () => hub.providerList(workspace?.id ?? ""),
    { enabled: available && Boolean(workspace?.id) },
  );
  const modelChoices: ModelChoice[] = (providersQuery.data ?? []).flatMap((provider) =>
    provider.connected && provider.enabled
      ? provider.models.map((model) => ({
          label: `${provider.display_name} · ${model.label ?? model.model_id}`,
          providerId: provider.id,
          modelId: model.model_id,
        }))
      : [],
  );
  const modelLabels = modelChoices.map((choice) => choice.label);
  const [selectedLabel, setSelectedLabel] = useState("");
  const effectiveLabel = modelLabels.includes(selectedLabel)
    ? selectedLabel
    : (modelLabels[0] ?? "No model connected");
  const selectedModel = modelChoices.find((choice) => choice.label === effectiveLabel) ?? null;

  const [conversationId, setConversationId] = useState<string | null>(null);
  const conversationRef = useRef<string | null>(null);
  const [messages, setMessages] = useState<MessageDto[]>([]);
  const [streaming, setStreaming] = useState("");
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<HubError | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [promoting, setPromoting] = useState(false);

  useEffect(() => {
    conversationRef.current = conversationId;
  }, [conversationId]);

  useEffect(() => {
    if (!available) return;
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void subscribe("chat.stream_delta", (event) => {
      if (disposed) return;
      const data = event.data as { conversation_id?: string; delta?: string } | null;
      if (!data) return;
      if (data.conversation_id !== conversationRef.current) return;
      if (typeof data.delta === "string") setStreaming((text) => text + data.delta);
    })
      .then((stop) => {
        if (disposed) stop();
        else unlisten = stop;
      })
      .catch(() => {
        // Event subscription is best effort; the final reply still loads.
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [available]);

  const clearThread = () => {
    conversationRef.current = null;
    setConversationId(null);
    setMessages([]);
    setStreaming("");
    setError(null);
    setNotice(null);
    setStreaming("");
  };

  const send = async (text: string) => {
    if (!project) {
      setError(HubError.from({ code: "project.not_found", message: "Select a project first.", retryable: false }));
      return;
    }
    if (!selectedModel) {
      setError(HubError.from({ code: "provider.not_configured", message: "Connect an AI provider first.", retryable: false }));
      return;
    }
    setSending(true);
    setError(null);
    setNotice(null);
    setStreaming("");
    try {
      let activeId = conversationRef.current;
      if (!activeId) {
        const conversation = await hub.conversationCreate(
          project.id,
          "side_question",
          "Side Question",
          selectedTaskId ?? undefined,
        );
        activeId = conversation.id;
        conversationRef.current = activeId;
        setConversationId(activeId);
      }
      const result = await hub.chatSend(activeId, text, {
        providerId: selectedModel.providerId,
        modelId: selectedModel.modelId,
      });
      setMessages((items) => [
        ...items,
        result.sent,
        ...(result.reply ? [result.reply] : []),
      ]);
      setStreaming("");
    } catch (caught) {
      setError(HubError.from(caught));
      setStreaming("");
    } finally {
      setSending(false);
    }
  };

  const lastAgentMessage = [...messages].reverse().find((message) => message.sender_kind !== "human");

  const promote = async () => {
    if (!conversationId || !lastAgentMessage) return;
    setPromoting(true);
    setError(null);
    setNotice(null);
    try {
      await hub.chatSideQuestionPromote(conversationId, lastAgentMessage.id);
      setNotice("Answer promoted to Chat.");
    } catch (caught) {
      setError(HubError.from(caught));
    } finally {
      setPromoting(false);
    }
  };

  const composerDisabled = !project || !selectedModel || sending;

  return (
    <section className="right-pane right-pane--side-question" aria-label="Side Question">
      <header className="right-pane__bar right-pane__bar--side-question">
        <div className="right-pane__bar-left">
          <TablerIcon name="message-plus" size={14} />
          <strong className="right-pane__bar-title">Side Question</strong>
          {selectedTaskId ? <Tag tone="neutral">{selectedTaskId.slice(0, 8)}</Tag> : null}
        </div>
        <div className="right-pane__bar-right">
          <Select
            size="sm"
            options={modelLabels.length ? modelLabels : ["No model connected"]}
            value={effectiveLabel}
            onChange={setSelectedLabel}
            disabled={modelLabels.length === 0}
            className="right-pane__model-select"
          />
          <Button
            tone="secondary"
            size="compact"
            disabled={!conversationId || !lastAgentMessage || promoting || sending}
            onClick={() => void promote()}
          >
            {promoting ? "Promoting…" : "Promote"}
          </Button>
          <IconButton
            icon="trash"
            label="Clear side question"
            size={22}
            iconSize={13}
            disabled={!conversationId && messages.length === 0}
            onClick={clearThread}
          />
        </div>
      </header>
      <div className="right-pane__scroll right-pane__scroll--side-question">
        {providersQuery.error ? (
          <HubErrorAlert error={providersQuery.error} onRetry={providersQuery.refresh} />
        ) : null}
        {providersQuery.loading && !providersQuery.data ? (
          <LoadingLine label="Loading models…" />
        ) : null}
        {notice ? <Alert tone="success" title="Promoted" text={notice} /> : null}
        {error ? <HubErrorAlert error={error} /> : null}
        {messages.length === 0 && !streaming ? (
          <EmptyState
            icon="message-plus"
            title="No side questions yet"
            text={
              modelLabels.length
                ? "Ask a private side question without changing the Chat."
                : "Connect an AI provider in Settings to start a side question."
            }
          />
        ) : (
          <div className="session-chat-messages" aria-label="Side question transcript">
            {messages
              .filter((message) => message.sender_kind === "human")
              .map((message) => (
                <ChatMessage
                  key={message.id}
                  role="human"
                  name={message.sender_name}
                  time={messageTime(message.created_at)}
                >
                  {message.body}
                </ChatMessage>
              ))}
            {(() => {
              const agentMessages = messages.filter((message) => message.sender_kind !== "human");
              if (agentMessages.length === 0 && !streaming) return null;
              type SideAgentWidget = {
                key: string;
                agentId: string | null;
                name: string;
                roleLabel: string;
                latestTime: string;
                latestText: string;
                replies: { time: string; text: string }[];
                steps: { icon?: "terminal-2" | "clock"; label: string; time?: string }[];
                workflow: string;
                workflowStatus: { label: string; tone: "approved" | "in-progress" };
              };
              const list: SideAgentWidget[] = [];
              for (const message of agentMessages) {
                const timeLabel = messageTime(message.created_at);
                let widget =
                  list.find((w) => message.sender_id && w.agentId === message.sender_id) ??
                  list.find((w) => w.name.toLowerCase() === message.sender_name.toLowerCase()) ??
                  null;
                if (!widget) {
                  widget = {
                    key: message.sender_id ?? message.sender_name.toLowerCase(),
                    agentId: message.sender_id ?? null,
                    name: message.sender_name,
                    roleLabel: message.sender_tier ?? message.sender_kind,
                    latestTime: timeLabel,
                    latestText: message.body,
                    replies: [],
                    steps: [],
                    workflow: message.model_used ?? "Side question reply",
                    workflowStatus: { label: "Passed", tone: "approved" },
                  };
                  list.push(widget);
                }
                widget.latestTime = timeLabel;
                widget.latestText = message.body;
                widget.replies.push({ time: timeLabel, text: message.body });
                widget.workflow = message.model_used ?? "Side question reply";
                widget.workflowStatus = { label: "Passed", tone: "approved" };
                if (message.model_used) {
                  widget.steps.push({
                    icon: "terminal-2",
                    label: `Model ${message.model_used}`,
                    time: timeLabel,
                  });
                }
              }
              if (streaming) {
                let target = list[list.length - 1] ?? null;
                if (!target) {
                  target = {
                    key: "side-agent-live",
                    agentId: null,
                    name: selectedModel ? "Agent" : "Assistant",
                    roleLabel: "Leader",
                    latestTime: "now",
                    latestText: streaming,
                    replies: [],
                    steps: [],
                    workflow: "Streaming response",
                    workflowStatus: { label: "Streaming", tone: "in-progress" },
                  };
                  list.push(target);
                }
                target.latestTime = "now";
                target.latestText = streaming;
                target.replies.push({ time: "now", text: streaming });
                target.workflow = "Streaming response";
                target.workflowStatus = { label: "Streaming", tone: "in-progress" };
                target.steps.push({ icon: "clock", label: "Streaming live response", time: "now" });
              }
              return list.map((widget) => (
                <ChatMessage
                  key={widget.key}
                  role="agent"
                  name={widget.name}
                  roleLabel={widget.roleLabel}
                  avatarTone="brand"
                  time={widget.latestTime}
                  chat={widget.latestText}
                  replies={widget.replies}
                  workflow={widget.workflow}
                  workflowStatus={widget.workflowStatus}
                  defaultChatOpen
                  steps={widget.steps}
                />
              ));
            })()}
          </div>
        )}
      </div>
      <div className="right-pane__composer-dock">
        <ChatComposer
          placeholder={
            modelLabels.length
              ? "Ask a side question…"
              : "Connect an AI provider to ask a side question"
          }
          disabled={composerDisabled}
          onSend={(value) => void send(value)}
        />
      </div>
    </section>
  );
}
