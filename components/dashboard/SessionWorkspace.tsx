"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import ChatComposer from "@/components/ui/ChatComposer";
import ChatMessage from "@/components/ui/ChatMessage";
import EmptyState from "@/components/ui/EmptyState";
import IconButton from "@/components/ui/IconButton";
import Input from "@/components/ui/Input";
import NavItem from "@/components/ui/NavItem";
import ScrollArea from "@/components/ui/ScrollArea";
import Tabs from "@/components/ui/Tabs";
import Tag from "@/components/ui/Tag";
import { TablerIcon } from "@/components/ui/Icon";
import { HubErrorAlert, LoadingLine } from "@/components/dashboard/HubStates";
import { HooksPanel } from "@/components/dashboard/Phase3Panels";
import SessionBar from "@/components/session/SessionBar";
import SessionNavigationCompact, { type SessionSection } from "@/components/session/SessionNavigationCompact";
import {
  ActivityRunRow,
  ArtifactIndexRow,
  BoardTaskCard,
  HookFlowRow,
  ListToolbar,
  SessionDetailHeading,
  SessionMetric,
  SessionPageHeading,
  SessionRecord,
} from "@/components/session/SessionPrimitives";
import type { ProjectDto } from "@/lib/hub/bindings/ProjectDto";
import type { WorkspaceDto } from "@/lib/hub/bindings/WorkspaceDto";
import { hub, HubError } from "@/lib/hub/client";
import { subscribe } from "@/lib/hub/events";
import { useHub, useHubMutation, useHubQuery } from "@/lib/hub/react";
import { bytesToText, decodeBase64, stateTone } from "@/components/right-pane/rightPaneUtils";

const SESSION_SECTIONS: SessionSection[] = ["Chat", "Tasks", "Law", "Evidence", "Hooks"];
const SECTION_ICONS: Record<SessionSection, "messages" | "list-check" | "scale" | "shield-check" | "webhook"> = {
  Chat: "messages",
  Tasks: "list-check",
  Law: "scale",
  Evidence: "shield-check",
  Hooks: "webhook",
};

function stateLabel(state: string): "pending" | "claimed" | "in-progress" | "in-review" | "approved" | "blocked" {
  return stateTone(state);
}

function chatTime(ms: number): string {
  return new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

function tierAvatarTone(tier: string | null | undefined): "brand" | "info" | "success" {
  if (tier === "reviewer") return "info";
  if (tier === "worker" || tier === "specialist") return "success";
  return "brand";
}

function tierDisplayLabel(tier: string | null | undefined, fallback: string): string {
  const raw = (tier || fallback || "agent").trim();
  return raw.charAt(0).toUpperCase() + raw.slice(1);
}

export default function SessionWorkspace({
  page,
  onPage,
  project,
  workspace,
  onOpenTask,
  conversationId = null,
  onConversationCreated,
  externalChatError = null,
  externalSending = false,
}: {
  page: SessionSection;
  onPage: (page: SessionSection) => void;
  project: ProjectDto;
  workspace: WorkspaceDto;
  onOpenTask: (taskId: string) => void;
  conversationId?: string | null;
  onConversationCreated?: (conversationId: string) => void;
  externalChatError?: HubError | null;
  externalSending?: boolean;
}) {
  const { available } = useHub();
  const projectId = project.id;
  const planId = project.current_plan_version_id ?? null;
  const conversationsQuery = useHubQuery(
    `conversations:${projectId}`,
    () => hub.conversationList(projectId),
    { enabled: available },
  );
  const conversations = conversationsQuery.data ?? [];
  const activeConversation =
    conversations.find((conversation) => conversation.id === conversationId) ??
    conversations.find((conversation) => conversation.kind === "group_chat") ??
    conversations[0] ??
    null;
  const activeConversationRef = useRef<string | null>(null);
  const chatScrollRef = useRef<HTMLDivElement | null>(null);
  const prevExternalSendingRef = useRef(externalSending);
  const messagesQuery = useHubQuery(
    `conversationMessages:${activeConversation?.id ?? "none"}`,
    () => hub.conversationMessages(activeConversation?.id ?? ""),
    { enabled: available && Boolean(activeConversation?.id) },
  );
  const [streamState, setStreamState] = useState<{
    conversationId: string;
    agentId: string | null;
    text: string;
  } | null>(null);
  const streamingText =
    streamState && streamState.conversationId === (activeConversation?.id ?? null)
      ? streamState.text
      : "";
  const streamingAgentId =
    streamState && streamState.conversationId === (activeConversation?.id ?? null)
      ? streamState.agentId
      : null;
  const [sendingMessage, setSendingMessage] = useState(false);
  const [chatError, setChatError] = useState<HubError | null>(null);
  const tasksQuery = useHubQuery(`tasks:${projectId}`, () => hub.taskList({ projectId }), { enabled: available });
  const hooksQuery = useHubQuery("hooks", () => hub.hooksList(), { enabled: available });
  const agentsQuery = useHubQuery("agents", () => hub.agentList(), { enabled: available });
  const escalationsQuery = useHubQuery("escalations", () => hub.escalationList(), { enabled: available });
  const artifactsQuery = useHubQuery(`artifacts:${projectId}`, async () => {
    const tasks = await hub.taskList({ projectId });
    const lists = await Promise.all(tasks.map((task) => hub.artifactsList(task.id)));
    return lists.flat();
  }, { enabled: available });
  const planQuery = useHubQuery(`plan:${planId ?? "none"}`, () => hub.planTree(planId ?? ""), { enabled: available && planId !== null });
  const vaultQuery = useHubQuery("vault", () => hub.vaultVerify(), { enabled: available && page === "Evidence" });
  const policyQuery = useHubQuery(`reviewPolicy:project:${projectId}`, () => hub.reviewPolicyGet("project", projectId), { enabled: available && page === "Law" });
  const [innerSidebarOpen, setInnerSidebarOpen] = useState(true);
  const [search, setSearch] = useState("");
  const [taskFilterTab, setTaskFilterTab] = useState(0);
  const [selectedTask, setSelectedTask] = useState<string | null>(null);
  const [artifactId, setArtifactId] = useState<string | null>(null);
  const [exportPath, setExportPath] = useState("");
  const [exportedPath, setExportedPath] = useState<string | null>(null);
  const [showHookManager, setShowHookManager] = useState(false);
  const [showPlanImport, setShowPlanImport] = useState(false);
  const [planDraft, setPlanDraft] = useState("");
  const [planError, setPlanError] = useState<string | null>(null);
  const [importedPlan, setImportedPlan] = useState<Awaited<ReturnType<typeof hub.planImport>> | null>(null);
  const [lockError, setLockError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const pauseProject = useHubMutation(() => hub.projectPause(projectId));
  const resumeProject = useHubMutation(() => hub.projectResume(projectId));
  const hookToggle = useHubMutation((id: string, enabled: boolean) => hub.hookToggle(id, enabled));
  const importPlan = useHubMutation((draft: unknown) => hub.planImport(projectId, draft));
  const lockPlan = useHubMutation((id: string) => hub.planLock(id));
  const signOff = useHubMutation((stageId: string) => hub.stageSignOff(stageId));
  const exportArtifact = useHubMutation((id: string, path: string) => hub.evidenceExport(id, path));
  const resumeTask = useHubMutation((taskId: string) => hub.taskResume(taskId));
  const retryMerge = useHubMutation((taskId: string) => hub.mergeRetry(taskId));

  useEffect(() => {
    activeConversationRef.current = activeConversation?.id ?? null;
  }, [activeConversation?.id]);

  useEffect(() => {
    if (prevExternalSendingRef.current && !externalSending) {
      setStreamState(null);
      conversationsQuery.refresh();
      messagesQuery.refresh();
    }
    prevExternalSendingRef.current = externalSending;
  }, [externalSending, conversationsQuery, messagesQuery]);

  const messageCount = messagesQuery.data?.length ?? 0;
  useEffect(() => {
    if (page !== "Chat") return;
    const region = chatScrollRef.current;
    if (region) region.scrollTop = region.scrollHeight;
  }, [page, messageCount, streamingText, sendingMessage, externalSending]);

  useEffect(() => {
    if (!available || page !== "Chat") return;
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void subscribe("chat.stream_delta", (event) => {
      if (disposed) return;
      const data = event.data as { conversation_id?: string; agent_id?: string; delta?: string } | null;
      if (!data || data.conversation_id !== activeConversationRef.current) return;
      const conversation = data.conversation_id;
      const agentId = typeof data.agent_id === "string" ? data.agent_id : null;
      const delta = data.delta;
      if (typeof delta === "string") {
        setStreamState((previous) =>
          previous && previous.conversationId === conversation
            ? {
                conversationId: conversation,
                agentId: agentId ?? previous.agentId,
                text: previous.text + delta,
              }
            : { conversationId: conversation, agentId, text: delta },
        );
      }
    })
      .then((stop) => {
        if (disposed) stop();
        else unlisten = stop;
      })
      .catch(() => {
        // Streaming is best effort; the stored reply still arrives on completion.
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [available, page]);

  const sendChatMessage = async (text: string) => {
    setSendingMessage(true);
    setChatError(null);
    setStreamState(null);
    try {
      let targetId = activeConversation?.id ?? activeConversationRef.current;
      if (!targetId) {
        const conversation = await hub.conversationCreate(projectId, "group_chat");
        targetId = conversation.id;
        activeConversationRef.current = targetId;
        onConversationCreated?.(targetId);
        conversationsQuery.refresh();
      }
      await hub.chatSend(targetId, text);
      setStreamState(null);
      conversationsQuery.refresh();
      messagesQuery.refresh();
    } catch (caught) {
      setChatError(HubError.from(caught));
      setStreamState(null);
    } finally {
      setSendingMessage(false);
    }
  };

  const tasks = tasksQuery.data ?? [];
  const hooks = hooksQuery.data ?? [];
  const agents = agentsQuery.data ?? [];
  const escalations = (escalationsQuery.data ?? []).filter((item) => item.status === "open");
  const artifacts = (artifactsQuery.data ?? []).filter((artifact) => `${artifact.filename ?? ""} ${artifact.kind} ${artifact.task_id}`.toLowerCase().includes(search.toLowerCase()));
  const selected = tasks.find((task) => task.id === selectedTask) ?? null;
  const filteredTasks = tasks.filter((task) => `${task.title} ${task.id} ${task.state}`.toLowerCase().includes(search.toLowerCase()));
  const sections = planQuery.data?.stages.flatMap((stage) => stage.phases.flatMap((phase) => phase.tasks.map((task) => ({ task, stage, phase })))) ?? [];
  const selectedSection = sections.find((item) => item.task.id === selectedTask) ?? null;
  const blockedTasks = tasks.filter((task) => task.state === "blocked" || task.merge_status === "failed" || task.merge_status === "conflict");
  const activeLeases = tasks.filter((task) => task.state === "claimed" || task.state === "in_progress");
  const runTaskId = selectedTask ?? tasks[0]?.id ?? "";
  const hookRunsQuery = useHubQuery(`hookRuns:${runTaskId || "none"}`, () => hub.hookRuns(runTaskId), { enabled: available && page === "Hooks" && runTaskId.length > 0 });
  const artifactQuery = useHubQuery(`artifact:${artifactId ?? "none"}`, () => hub.evidenceArtifactRead(artifactId ?? ""), { enabled: available && artifactId !== null });
  const validationQuery = useHubQuery(`validationRuns:${selectedTask ?? "none"}`, () => hub.validationRuns(selectedTask ?? ""), { enabled: available && page === "Evidence" && selectedTask !== null });
  const selectedArtifact = artifacts.find((artifact) => artifact.id === artifactId) ?? null;
  const artifactText = useMemo(() => {
    if (!artifactQuery.data) return "";
    return bytesToText(decodeBase64(artifactQuery.data.data_base64));
  }, [artifactQuery.data]);

  const submitPlanImport = async () => {
    setPlanError(null);
    let parsed: unknown;
    try {
      parsed = JSON.parse(planDraft);
    } catch {
      setPlanError("Plan draft is not valid JSON.");
      return;
    }
    const result = await importPlan.run(parsed);
    if (result) {
      setPlanDraft("");
      setImportedPlan(result);
      setShowPlanImport(false);
    }
  };

  const submitLock = async () => {
    if (!planId) return;
    setLockError(null);
    const result = await lockPlan.run(planId);
    if (!result) setLockError("Could not lock the plan. See the error below.");
  };

  const submitSignOff = async (stageId: string) => {
    setNotice(null);
    const result = await signOff.run(stageId);
    if (result) setNotice(`Stage signed off. ${result.stages_completed} stage(s) completed.`);
  };

  const submitExport = async () => {
    if (!artifactId || !exportPath.trim()) return;
    setExportedPath(null);
    const result = await exportArtifact.run(artifactId, exportPath.trim());
    if (result) setExportedPath(result);
  };

  return (
    <div className="session-workspace">
      <SessionBar
        project={project.name}
        session={activeConversation?.title || "Chat"}
        sidebarOpen={innerSidebarOpen}
        onToggleSidebar={() => setInnerSidebarOpen((open) => !open)}
        paused={project.status === "paused"}
        onPause={() => void (project.status === "paused" ? resumeProject.run() : pauseProject.run())}
      />
      <SessionNavigationCompact value={page} onChange={onPage} />
      <div className="session-workspace__layout">
        <div className="session-inner-sidebar-slot" data-open={innerSidebarOpen}>
          <nav className="session-inner-sidebar" aria-label="Session sections" aria-hidden={!innerSidebarOpen}>
            {SESSION_SECTIONS.map((item) => (
              <NavItem
                key={item}
                icon={SECTION_ICONS[item]}
                label={item}
                active={page === item}
                count={item === "Tasks" ? tasks.length : item === "Evidence" ? artifactsQuery.data?.length : item === "Hooks" ? hooks.length : item === "Law" ? sections.length : undefined}
                onClick={() => onPage(item)}
              />
            ))}
          </nav>
        </div>
        <main className={`session-content session-content--${page.toLowerCase()}`}>
          {page === "Chat" ? (
            <section className="session-chat-panel">
              <header className="session-section-head">
                <div>
                  <h2>Agent activity</h2>
                  <p>Open Chat or Workflow independently for each agent.</p>
                </div>
                <Tag tone="neutral" className="session-section-head__tag">
                  {activeConversation?.title || `${agents.length} agents`}
                </Tag>
              </header>
              <ScrollArea className="session-chat-scroll" regionRef={chatScrollRef}>
                <div className="session-chat-feed" aria-label="Chat messages">
                  {conversationsQuery.error ? (
                    <HubErrorAlert error={conversationsQuery.error} onRetry={conversationsQuery.refresh} />
                  ) : null}
                  {messagesQuery.error ? (
                    <HubErrorAlert error={messagesQuery.error} onRetry={messagesQuery.refresh} />
                  ) : null}
                  {chatError ? <HubErrorAlert error={chatError} /> : null}
                  {externalChatError ? <HubErrorAlert error={externalChatError} /> : null}
                  {messagesQuery.loading && !messagesQuery.data ? (
                    <LoadingLine label="Loading messages…" />
                  ) : null}
                  {(messagesQuery.data ?? []).length === 0 &&
                  !streamingText &&
                  !sendingMessage &&
                  !externalSending ? (
                    <EmptyState
                      icon="messages"
                      title="No messages yet"
                      text="Send a message to start the conversation with your agents."
                    />
                  ) : (
                    (() => {
                      const allMessages = messagesQuery.data ?? [];
                      const humanMessages = allMessages.filter((item) => item.sender_kind === "human");
                      const agentMessages = allMessages.filter((item) => item.sender_kind !== "human");
                      const isBusy = sendingMessage || externalSending;
                      const activeStreamAgent =
                        (streamingAgentId ? agents.find((a) => a.id === streamingAgentId) : null) ??
                        agents.find((a) => a.status === "active" && a.tier === "leader") ??
                        agents.find((a) => a.status === "active") ??
                        null;
                      const activeLeaderName = activeStreamAgent?.name ?? "Leader";

                      type AgentWidget = {
                        key: string;
                        agentId: string | null;
                        name: string;
                        roleLabel: string;
                        avatarTone: "brand" | "info" | "success";
                        latestTime: string;
                        latestText: string;
                        replies: { time: string; text: string }[];
                        steps: { icon?: "terminal-2" | "circle-check" | "clock"; label: string; time?: string; done?: boolean }[];
                        attachments: { name: string; meta: string; icon?: "file-text" | "photo" | "file" }[];
                        workflow: string;
                        workflowStatus: { label: string; tone: "approved" | "in-progress" | "pending" };
                      };

                      const widgetList: AgentWidget[] = [];
                      const findWidget = (senderId: string | null, senderName: string) => {
                        const lowerName = senderName.trim().toLowerCase();
                        return (
                          widgetList.find((w) => senderId && w.agentId === senderId) ??
                          widgetList.find((w) => w.name.trim().toLowerCase() === lowerName) ??
                          null
                        );
                      };

                      for (const message of agentMessages) {
                        const timeLabel = chatTime(message.created_at);
                        const workflowRecord =
                          message.workflow && typeof message.workflow === "object"
                            ? (message.workflow as Record<string, unknown>)
                            : null;
                        const actionRequest = workflowRecord?.action_request === true;
                        let widget = findWidget(message.sender_id ?? null, message.sender_name);
                        if (!widget) {
                          widget = {
                            key: message.sender_id ?? message.sender_name.trim().toLowerCase(),
                            agentId: message.sender_id ?? null,
                            name: message.sender_name,
                            roleLabel: tierDisplayLabel(message.sender_tier, message.sender_kind),
                            avatarTone: tierAvatarTone(message.sender_tier),
                            latestTime: timeLabel,
                            latestText: message.body,
                            replies: [],
                            steps: [],
                            attachments: [],
                            workflow: "Session turn",
                            workflowStatus: { label: "Passed", tone: "approved" },
                          };
                          widgetList.push(widget);
                        }

                        widget.latestTime = timeLabel;
                        widget.latestText = message.body;
                        widget.replies.push({ time: timeLabel, text: message.body });
                        widget.workflow = actionRequest
                          ? "Agent action request"
                          : message.model_used ?? "Session turn";
                        widget.workflowStatus = actionRequest
                          ? { label: "Request", tone: "in-progress" }
                          : { label: "Passed", tone: "approved" };

                        if (message.model_used) {
                          widget.steps.push({
                            icon: "terminal-2",
                            label: `Model ${message.model_used}`,
                            time: timeLabel,
                          });
                        }
                        if (message.tokens_in > 0 || message.tokens_out > 0) {
                          widget.steps.push({
                            icon: "circle-check",
                            label: `${message.tokens_in.toLocaleString()} in · ${message.tokens_out.toLocaleString()} out tokens`,
                            time: timeLabel,
                            done: true,
                          });
                        }
                        for (const rawAtt of message.attachments ?? []) {
                          if (!rawAtt || typeof rawAtt !== "object") continue;
                          const rec = rawAtt as Record<string, unknown>;
                          const attName = typeof rec.name === "string" ? rec.name : null;
                          if (!attName || widget.attachments.some((a) => a.name === attName)) continue;
                          widget.attachments.push({
                            name: attName,
                            meta: typeof rec.meta === "string" ? rec.meta : "Attachment",
                            icon: /\.(png|jpg|jpeg|webp|gif|svg)$/i.test(attName) ? "photo" : "file-text",
                          });
                        }
                      }

                      if (streamingText || isBusy) {
                        const targetAgentId = streamingAgentId ?? activeStreamAgent?.id ?? null;
                        const targetTier = activeStreamAgent?.tier ?? "leader";
                        let widget =
                          findWidget(targetAgentId, activeLeaderName) ??
                          (widgetList.length === 1 && !streamingAgentId ? widgetList[0] : null);
                        if (!widget) {
                          widget = {
                            key: targetAgentId ?? activeLeaderName.trim().toLowerCase(),
                            agentId: targetAgentId,
                            name: activeLeaderName,
                            roleLabel: tierDisplayLabel(targetTier, "leader"),
                            avatarTone: tierAvatarTone(targetTier),
                            latestTime: "now",
                            latestText: streamingText || "Thinking…",
                            replies: [],
                            steps: [],
                            attachments: [],
                            workflow: streamingText ? "Streaming response" : "Contacting provider",
                            workflowStatus: {
                              label: streamingText ? "Streaming" : "Thinking",
                              tone: "in-progress",
                            },
                          };
                          widgetList.push(widget);
                        }
                        const liveText = streamingText || "Thinking…";
                        widget.latestTime = "now";
                        widget.latestText = liveText;
                        widget.replies.push({ time: "now", text: liveText });
                        widget.workflow = streamingText ? "Streaming response" : "Contacting provider";
                        widget.workflowStatus = {
                          label: streamingText ? "Streaming" : "Thinking",
                          tone: "in-progress",
                        };
                        widget.steps.push({
                          icon: "clock",
                          label: streamingText ? "Streaming live response" : "Waiting for model response",
                          time: "now",
                        });
                      }

                      const sessionCount = Math.max(agents.length, widgetList.length);
                      const latestWidgetKey =
                        widgetList.length > 0 ? widgetList[widgetList.length - 1].key : null;

                      return (
                        <div className="session-chat-messages">
                          {humanMessages.map((message) => (
                            <ChatMessage
                              key={message.id}
                              role="human"
                              name={message.sender_name}
                              time={chatTime(message.created_at)}
                            >
                              {message.body}
                            </ChatMessage>
                          ))}
                          {widgetList.length > 0 ? (
                            <div className="session-chat-agent-group">
                              <div className="session-roster-heading">
                                <span>AGENTS</span>
                                <span>{String(sessionCount).padStart(2, "0")} IN SESSION</span>
                              </div>
                              {widgetList.map((widget) => (
                                <ChatMessage
                                  key={widget.key}
                                  role="agent"
                                  name={widget.name}
                                  roleLabel={widget.roleLabel}
                                  avatarTone={widget.avatarTone}
                                  time={widget.latestTime}
                                  chat={widget.latestText}
                                  replies={widget.replies}
                                  defaultChatOpen={widget.key === latestWidgetKey}
                                  workflow={widget.workflow}
                                  workflowTaskRef={
                                    activeConversation?.task_id
                                      ? activeConversation.task_id.slice(0, 8)
                                      : undefined
                                  }
                                  workflowStatus={widget.workflowStatus}
                                  steps={widget.steps}
                                  attachments={widget.attachments}
                                />
                              ))}
                            </div>
                          ) : null}
                        </div>
                      );
                    })()
                  )}
                  {blockedTasks.length || escalations.length ? (
                    <Alert
                      tone="warning"
                      title="Session attention"
                      text={`${blockedTasks.length} blocked task(s) and ${escalations.length} open escalation(s) need attention.`}
                    />
                  ) : null}
                </div>
              </ScrollArea>
              <div className="session-chat-composer">
                <ChatComposer
                  placeholder="Message the room or @mention an agent…"
                  disabled={!available || sendingMessage || externalSending}
                  onSend={(value) => void sendChatMessage(value)}
                />
              </div>
            </section>
          ) : null}

          {page === "Tasks" ? (
            <>
              <SessionPageHeading eyebrow="SESSION BOARD" icon="list-check" title="Tasks" description="Track assignments, blockers, and handoffs." />
              {tasksQuery.error ? <HubErrorAlert error={tasksQuery.error} onRetry={tasksQuery.refresh} /> : null}
              {resumeTask.error ? <HubErrorAlert error={resumeTask.error} /> : null}
              {retryMerge.error ? <HubErrorAlert error={retryMerge.error} /> : null}
              <ListToolbar placeholder="Filter tasks by title, id, or state…" value={search} onChange={setSearch} filterLabel={`${filteredTasks.length} shown`} />
              <Tabs
                size="sm"
                items={[
                  { label: "All", count: filteredTasks.length },
                  { label: "Queued", count: filteredTasks.filter((t) => t.state === "pending").length },
                  { label: "In progress", count: filteredTasks.filter((t) => t.state === "claimed" || t.state === "in_progress").length },
                  { label: "In review", count: filteredTasks.filter((t) => t.state === "in_review").length },
                  { label: "Blocked", count: filteredTasks.filter((t) => t.state === "blocked").length },
                  { label: "Done", count: filteredTasks.filter((t) => t.state === "approved").length },
                ]}
                value={taskFilterTab}
                onChange={setTaskFilterTab}
                ariaLabel="Filter task board lanes"
              />
              {blockedTasks.length || escalations.length ? (
                <div className="session-blocker-alert">
                  <span className="session-blocker-alert__icon"><TablerIcon name="alert-triangle" size={15} /></span>
                  <div className="session-blocker-alert__copy">
                    <strong>{blockedTasks.length} blocked task(s) · {escalations.length} open escalation(s)</strong>
                    <span>Resolve blockers or open the task review to continue.</span>
                  </div>
                  <Button tone="secondary" size="compact" className="session-blocker-alert__action" onClick={() => onPage("Law")}>Open Law</Button>
                </div>
              ) : null}
              <section className="task-board">
                <header className="task-board__header">
                  <h2>Task board</h2>
                  <span>{filteredTasks.length} shown / {tasks.length} total</span>
                </header>
                <div className="task-board__lanes">
                  {[
                    { idx: 1, key: "queued", label: "Queued", states: ["pending"] },
                    { idx: 2, key: "progress", label: "In progress", states: ["claimed", "in_progress"] },
                    { idx: 3, key: "review", label: "In review", states: ["in_review"] },
                    { idx: 4, key: "blocked", label: "Blocked", states: ["blocked"] },
                    { idx: 5, key: "done", label: "Done", states: ["approved"] },
                  ]
                    .filter((lane) => taskFilterTab === 0 || taskFilterTab === lane.idx)
                    .map((lane) => {
                      const laneTasks = filteredTasks.filter((task) => lane.states.includes(task.state));
                      return (
                        <section className="task-board__column" key={lane.key}>
                          <header><h3>{lane.label}</h3><span>{laneTasks.length}</span></header>
                          {laneTasks.map((task) => (
                            <BoardTaskCard
                              key={task.id}
                              id={task.id.slice(0, 8)}
                              title={task.title}
                              agent={agents.find((agent) => agent.id === task.assigned_agent_id)?.name ?? task.assigned_agent_id}
                              onClick={() => setSelectedTask(task.id)}
                            />
                          ))}
                          {laneTasks.length === 0 ? <p className="task-board__empty">No tasks</p> : null}
                        </section>
                      );
                    })}
                </div>
              </section>
              {tasksQuery.loading && !tasksQuery.data ? <LoadingLine /> : null}
              {!tasksQuery.loading && tasks.length === 0 ? <EmptyState icon="list-check" title="No tasks found" text="Import and lock a plan to create tasks for this project." /> : null}
              {selected ? (
                <footer className="session-selection-footer">
                  <span>{selected.title}</span>
                  {selected.state === "blocked" ? (
                    <Button
                      tone="primary"
                      size="compact"
                      disabled={resumeTask.pending}
                      onClick={() => void resumeTask.run(selected.id).then(() => tasksQuery.refresh())}
                    >
                      Resume task
                    </Button>
                  ) : null}
                  {selected.merge_status === "failed" || selected.merge_status === "conflict" ? (
                    <Button
                      tone="secondary"
                      size="compact"
                      disabled={retryMerge.pending}
                      onClick={() => void retryMerge.run(selected.id).then(() => tasksQuery.refresh())}
                    >
                      Retry merge
                    </Button>
                  ) : null}
                  <Button tone="secondary" size="compact" onClick={() => onOpenTask(selected.id)}>Open review details</Button>
                  <IconButton icon="x" label="Clear selected task" size={24} iconSize={14} onClick={() => setSelectedTask(null)} />
                </footer>
              ) : null}
            </>
          ) : null}

          {page === "Hooks" ? (
            <>
              <SessionPageHeading
                eyebrow="SESSION AUTOMATION"
                icon="webhook"
                title="Hooks"
                description="See what runs at each stage of the session."
                action={<Button tone="primary" size="sm" onClick={() => setShowHookManager((open) => !open)}>+ New hook</Button>}
              />
              <div className="session-metrics">
                <SessionMetric label="Hooks" value={hooks.length} meta="Configured in Hub" />
                <SessionMetric label="Enabled" value={hooks.filter((hook) => hook.enabled).length} meta="Active rules" />
                <SessionMetric label="Live tasks" value={activeLeases.length} meta="Claimed or running" />
              </div>
              {hooksQuery.error ? <HubErrorAlert error={hooksQuery.error} onRetry={hooksQuery.refresh} /> : null}
              {hookToggle.error ? <HubErrorAlert error={hookToggle.error} /> : null}
              {hooks.length ? (
                <div className="hook-flow-list">
                  {hooks.map((hook) => (
                    <HookFlowRow
                      key={hook.id}
                      icon="code"
                      title={hook.rule_type}
                      trigger={`${hook.boundary} · ${hook.scope} · ${hook.enabled ? "enabled" : "disabled"}`}
                      checked={hook.enabled}
                      disabled={hookToggle.pending}
                      onChange={(enabled) => void hookToggle.run(hook.id, enabled).then(() => hooksQuery.refresh())}
                    />
                  ))}
                </div>
              ) : <EmptyState icon="webhook" title="No hooks configured" text="Hooks created in the Hub will appear here." />}
              {showHookManager ? (
                <section className="session-manager">
                  <header className="session-section-head"><h2>Hook manager</h2></header>
                  <HooksPanel projectId={projectId} workspaceId={workspace.id} selectedTaskId={selectedTask} />
                </section>
              ) : null}
              <section className="session-activity">
                <header className="session-section-head">
                  <h2>Recent hook runs</h2>
                  <span className="session-section-head__meta">{runTaskId ? `Task ${runTaskId.slice(0, 8)}` : "No task selected"}</span>
                </header>
                {hookRunsQuery.error ? <HubErrorAlert error={hookRunsQuery.error} onRetry={hookRunsQuery.refresh} /> : null}
                {(hookRunsQuery.data ?? []).length ? (hookRunsQuery.data ?? []).map((run) => (
                  <ActivityRunRow
                    key={run.id}
                    icon={run.outcome === "passed" ? "circle-check" : "alert-triangle"}
                    title={`${run.boundary} · ${run.outcome}`}
                    detail={`hook ${run.hook_id.slice(0, 8)} · v${run.hook_version}`}
                    time={new Date(run.created_at).toLocaleTimeString()}
                  />
                )) : <p className="session-empty-note">No hook runs recorded for this task.</p>}
              </section>
            </>
          ) : null}

          {page === "Law" ? (
            <>
              <SessionPageHeading
                eyebrow="SESSION GOVERNANCE"
                icon="scale"
                title="Law"
                description="Review the rules agents must follow in this session."
                action={planId ? (
                  planQuery.data && planQuery.data.plan.status !== "locked" ? (
                    <Button tone="primary" size="sm" disabled={lockPlan.pending} onClick={() => void submitLock()}>{lockPlan.pending ? "Locking…" : "Lock plan"}</Button>
                  ) : null
                ) : (
                  <Button tone="primary" size="sm" onClick={() => setShowPlanImport((open) => !open)}>+ Import plan</Button>
                )}
              />
              {planQuery.error ? <HubErrorAlert error={planQuery.error} onRetry={planQuery.refresh} /> : null}
              {lockPlan.error ? <HubErrorAlert error={lockPlan.error} /> : null}
              {signOff.error ? <HubErrorAlert error={signOff.error} /> : null}
              {importPlan.error ? <HubErrorAlert error={importPlan.error} /> : null}
              {lockError ? <Alert tone="warning" title="Plan lock failed" text={lockError} /> : null}
              {notice ? <Alert tone="success" title="Stage updated" text={notice} /> : null}
              {importedPlan ? <Alert tone="success" title="Plan imported" text={`Plan v${importedPlan.version}: ${importedPlan.stages} stages, ${importedPlan.phases} phases, ${importedPlan.tasks} tasks.`} /> : null}
              {!planId || showPlanImport ? (
                <section className="session-plan-import">
                  <header className="session-section-head"><h2>Import plan</h2></header>
                  <p className="session-empty-note">Paste a plan draft JSON (schema version 1 or 2). Import validates the plan and creates stages, phases, and tasks.</p>
                  <label className="h-input__label" htmlFor="plan-draft">Plan draft JSON</label>
                  <textarea id="plan-draft" className="h-textarea" rows={8} value={planDraft} onChange={(event) => setPlanDraft(event.target.value)} placeholder='{"schema_version": 1, ...}' />
                  {planError ? <Alert tone="warning" title="Check the plan" text={planError} /> : null}
                  <div className="session-inline-actions">
                    <Button tone="primary" size="sm" disabled={importPlan.pending || !planDraft.trim()} onClick={() => void submitPlanImport()}>{importPlan.pending ? "Importing…" : "Import plan"}</Button>
                    {planId ? <Button tone="ghost" size="sm" onClick={() => setShowPlanImport(false)}>Cancel</Button> : null}
                  </div>
                </section>
              ) : null}
              {planQuery.loading && !planQuery.data ? <LoadingLine /> : null}
              {!planQuery.data && planId ? <EmptyState icon="scale" title="No locked plan" text="This project does not have a current plan. Import and lock a plan to view its stages and tasks." /> : null}
              {planQuery.data ? (
                <div className="law-layout">
                  <div className="session-record-list">
                    {sections.map(({ task, stage, phase }) => (
                      <SessionRecord
                        key={task.id}
                        icon="list-check"
                        title={task.title}
                        meta={`${stage.name} · ${phase.name} · ${task.state.replace(/_/g, " ")}`}
                        status={stateLabel(task.state)}
                        selected={selectedTask === task.id}
                        onClick={() => setSelectedTask(task.id)}
                      />
                    ))}
                    {sections.length === 0 ? <EmptyState icon="scale" title="No plan tasks" text="The current plan has no tasks yet." /> : null}
                  </div>
                  {selected && selectedSection ? (
                    <aside className="session-detail">
                      <SessionDetailHeading
                        label={`${selected.id.slice(0, 8)} / TASK`}
                        title={selected.title}
                        description={selected.description ?? undefined}
                        status={stateLabel(selected.state)}
                      />
                      <div className="session-detail__meta">
                        <span>Stage {selectedSection.stage.name} · {selectedSection.stage.status}</span>
                        <span>Phase {selectedSection.phase.name}</span>
                        <span>Tier {selected.min_tier} · rejections {selected.rejection_count}</span>
                      </div>
                      <p className="session-detail__text">{selected.block_reason ?? "No block reason."}</p>
                      {selectedSection.stage.status === "active" ? (
                        <Button tone="secondary" size="sm" disabled={signOff.pending} onClick={() => void submitSignOff(selectedSection.stage.id)}>Sign off stage</Button>
                      ) : null}
                    </aside>
                  ) : null}
                </div>
              ) : null}
              <section className="session-policy-summary">
                <header className="session-section-head"><h2>Review policy</h2></header>
                {policyQuery.error ? <HubErrorAlert error={policyQuery.error} onRetry={policyQuery.refresh} /> : null}
                {policyQuery.data ? (
                  <p className="session-empty-note">
                    Minimum tier {policyQuery.data.min_tier} · approvals {policyQuery.data.approvals_required}
                    {policyQuery.data.require_human_approval ? " · human approval required" : ""}
                  </p>
                ) : <LoadingLine label="Loading review policy…" />}
              </section>
            </>
          ) : null}

          {page === "Evidence" ? (
            <>
              <SessionPageHeading
                eyebrow="SESSION RECORDS"
                icon="shield-check"
                title="Evidence"
                description="Inspect artifacts and verify where they came from."
                action={<Button tone="secondary" size="sm" onClick={() => vaultQuery.refresh()}>Verify vault</Button>}
              />
              <div className="session-metrics">
                <SessionMetric label="Artifacts" value={artifacts.length} meta="Live artifact index" />
                <SessionMetric label="Vault check" value={vaultQuery.data?.ok ? "OK" : vaultQuery.data ? "Issues" : "—"} meta={vaultQuery.data ? `${vaultQuery.data.checked} checked · ${vaultQuery.data.corrupt.length} corrupt` : "Integrity not loaded"} />
              </div>
              {artifactsQuery.error ? <HubErrorAlert error={artifactsQuery.error} onRetry={artifactsQuery.refresh} /> : null}
              {vaultQuery.error ? <HubErrorAlert error={vaultQuery.error} onRetry={vaultQuery.refresh} /> : null}
              <ListToolbar placeholder="Find an artifact…" value={search} onChange={setSearch} filterLabel="All types" />
              <div className="artifact-table">
                {artifacts.map((artifact) => (
                  <ArtifactIndexRow
                    key={artifact.id}
                    icon="file-text"
                    filename={artifact.filename ?? artifact.id}
                    meta={`${artifact.kind} · ${artifact.size_bytes} bytes`}
                    taskId={artifact.task_id.slice(0, 8)}
                    status={vaultQuery.data?.ok ? "verified" : "unverified"}
                    label={vaultQuery.data?.ok ? "Verified" : "Not verified"}
                    onClick={() => { setArtifactId(artifact.id); setSelectedTask(artifact.task_id); setExportedPath(null); }}
                  />
                ))}
                {artifacts.length === 0 ? <EmptyState icon="shield-check" title="No artifacts found" text="Evidence artifacts posted to project tasks will appear here." /> : null}
              </div>
              {artifactId ? (
                <section className="evidence-detail">
                  <header className="session-section-head">
                    <h2>{selectedArtifact?.filename ?? artifactQuery.data?.artifact.filename ?? "Artifact detail"}</h2>
                    <IconButton icon="x" label="Close artifact detail" size={24} iconSize={14} onClick={() => setArtifactId(null)} />
                  </header>
                  {artifactQuery.loading ? <LoadingLine /> : null}
                  {artifactQuery.error ? <HubErrorAlert error={artifactQuery.error} onRetry={artifactQuery.refresh} /> : null}
                  {artifactQuery.data ? (
                    <>
                      <p className="session-empty-note">{artifactQuery.data.artifact.mime} · {artifactQuery.data.artifact.size_bytes} bytes · checksum {artifactQuery.data.artifact.sha256}</p>
                      <pre className="evidence-detail__preview">{artifactText || "(empty artifact)"}</pre>
                    </>
                  ) : null}
                  <div className="evidence-export">
                    <Input label="Export path" hint="Must be outside the Hub data directory" placeholder="C:\\Exports\\artifact" value={exportPath} onChange={(event) => setExportPath(event.target.value)} />
                    <Button tone="secondary" size="sm" disabled={exportArtifact.pending || !exportPath.trim()} onClick={() => void submitExport()}>Export</Button>
                  </div>
                  {exportArtifact.error ? <HubErrorAlert error={exportArtifact.error} /> : null}
                  {exportedPath ? <Alert tone="success" title="Artifact exported" text={exportedPath} /> : null}
                  {selectedTask ? (
                    <section className="session-activity">
                      <header className="session-section-head"><h2>Validation runs</h2></header>
                      {validationQuery.error ? <HubErrorAlert error={validationQuery.error} onRetry={validationQuery.refresh} /> : null}
                      {(validationQuery.data ?? []).length ? (validationQuery.data ?? []).map((run) => (
                        <ActivityRunRow key={run.id} icon={run.outcome === "passed" ? "circle-check" : "alert-triangle"} title={`Validation ${run.outcome}`} detail={`${Array.isArray(run.findings) ? run.findings.length : 0} finding(s)`} time={new Date(run.created_at).toLocaleTimeString()} />
                      )) : <p className="session-empty-note">No validation runs recorded for this task.</p>}
                    </section>
                  ) : null}
                </section>
              ) : null}
            </>
          ) : null}
        </main>
      </div>
    </div>
  );
}

