"use client";

import { useState } from "react";
import Attachment from "./Attachment";
import Avatar from "./Avatar";
import StatusBadge, { type StatusBadgeTone } from "./StatusBadge";
import { TablerIcon, type TablerIconName } from "./Icon";

export type ChatRole = "human" | "agent";
export type ChatReply = { time: string; text: string };
export type ChatStep = { icon?: TablerIconName; label: string; time?: string; done?: boolean };
export type ChatAttachment = { name: string; meta: string; icon?: TablerIconName; tag?: string };

export type ChatMessageProps = {
  role: ChatRole;
  name: string;
  time: string;
  roleLabel?: string;
  children?: string;
  chat?: string;
  replies?: ChatReply[];
  workflow?: string;
  workflowTaskRef?: string;
  workflowStatus?: { label: string; tone?: StatusBadgeTone };
  steps?: ChatStep[];
  attachments?: ChatAttachment[];
  status?: StatusBadgeTone;
  avatarTone?: "brand" | "info" | "success";
  defaultChatOpen?: boolean;
  defaultWorkflowOpen?: boolean;
  className?: string;
};

export default function ChatMessage({
  role,
  name,
  time,
  roleLabel,
  children,
  chat,
  replies = [],
  workflow,
  workflowTaskRef,
  workflowStatus,
  steps = [],
  attachments = [],
  status = "pending",
  avatarTone = "brand",
  defaultChatOpen = false,
  defaultWorkflowOpen = false,
  className = "",
}: ChatMessageProps) {
  const [chatOpen, setChatOpen] = useState(defaultChatOpen);
  const [workflowOpen, setWorkflowOpen] = useState(defaultWorkflowOpen);
  const initials = name.trim().slice(0, 2).toUpperCase() || "AG";

  if (role === "human") {
    return (
      <article className={`h-message h-message--human${className ? ` ${className}` : ""}`}>
        <Avatar initials={initials} size="sm" className="h-message__avatar h-message__avatar--human" />
        <div className="h-message__content">
          <div className="h-message__head">
            <strong className="h-message__name">{name}</strong>
            <time className="h-message__time">{time}</time>
          </div>
          {children ? <p className="h-message__body">{children}</p> : null}
        </div>
      </article>
    );
  }

  const normalizedReplies: ChatReply[] = replies.length
    ? replies
    : chat
      ? [{ time, text: chat }]
      : [];
  const previewText =
    chat ?? (normalizedReplies.length ? normalizedReplies[normalizedReplies.length - 1].text : "");
  const workflowBadgeTone = workflowStatus?.tone ?? status;
  const isNeutralWorkflowBadge =
    workflowBadgeTone === "approved" || workflowBadgeTone === "pending";

  return (
    <article className={`h-agent-message${className ? ` ${className}` : ""}`}>
      <section className="h-agent-message__section">
        <button
          type="button"
          className={`h-agent-message__toggle${chatOpen ? " is-open" : ""}`}
          aria-expanded={chatOpen}
          onClick={() => setChatOpen((open) => !open)}
        >
          <Avatar
            initials={initials}
            size="sm"
            className={`h-agent-message__avatar h-agent-message__avatar--${avatarTone}`}
          />
          <span className="h-agent-message__summary">
            <span className="h-agent-message__identity">
              <strong>{name}</strong>
              {roleLabel ? <span>{roleLabel}</span> : null}
            </span>
            {!chatOpen && previewText ? (
              <span className="h-agent-message__preview">{previewText}</span>
            ) : null}
          </span>
          <span className="h-agent-message__meta">
            <span className="h-agent-message__meta-label">CHAT</span>
            <time>{time}</time>
          </span>
          <span className={`h-agent-message__chevron${chatOpen ? " is-open" : ""}`}>
            <TablerIcon name={chatOpen ? "chevron-up" : "chevron-down"} size={12} />
          </span>
        </button>
        {chatOpen ? (
          <div className="h-agent-message__replies">
            {normalizedReplies.length ? (
              normalizedReplies.map((reply, index) => (
                <p key={`${index}-${reply.time}`} className="h-agent-message__reply">
                  {reply.time ? <time>{reply.time}</time> : null}
                  <span>{reply.text}</span>
                </p>
              ))
            ) : (
              <p className="h-agent-message__reply">
                <span>No agent message is available.</span>
              </p>
            )}
          </div>
        ) : null}
      </section>
      <div className="h-agent-message__divider" />
      <section className="h-agent-message__section">
        <button
          type="button"
          className={`h-agent-message__toggle${workflowOpen ? " is-open" : ""}`}
          aria-expanded={workflowOpen}
          onClick={() => setWorkflowOpen((open) => !open)}
        >
          <span className="h-agent-message__workflow-icon">
            <TablerIcon name="list-details" size={14} />
          </span>
          <span className="h-agent-message__summary">
            <span className="h-agent-message__identity">
              <strong>Workflow</strong>
            </span>
            {workflow ? (
              <span className="h-agent-message__workflow-sub">{workflow}</span>
            ) : null}
          </span>
          {workflowStatus ? (
            <StatusBadge
              status={workflowBadgeTone}
              className={`h-agent-message__status${isNeutralWorkflowBadge ? " h-agent-message__status--subtle" : ""}`}
            >
              {workflowStatus.label}
            </StatusBadge>
          ) : null}
          <span className={`h-agent-message__chevron${workflowOpen ? " is-open" : ""}`}>
            <TablerIcon name={workflowOpen ? "chevron-up" : "chevron-down"} size={12} />
          </span>
        </button>
        {workflowOpen ? (
          <div className="h-agent-message__workflow">
            {steps.length ? (
              <div className="h-agent-message__steps">
                <div className="h-agent-message__steps-head">
                  <span>RECENT STEPS</span>
                  {workflowTaskRef ? <span>{workflowTaskRef}</span> : null}
                </div>
                {steps.map((step, index) => {
                  const isSuccessStep = step.done || step.icon === "circle-check";
                  return (
                    <div
                      key={`${index}-${step.label}`}
                      className={`h-agent-message__step${isSuccessStep ? " is-success" : ""}`}
                    >
                      <TablerIcon
                        name={step.icon ?? "circle-check"}
                        size={12}
                        className="h-agent-message__step-icon"
                      />
                      <span>{step.label}</span>
                      {step.time ? <time>{step.time}</time> : null}
                    </div>
                  );
                })}
              </div>
            ) : null}
            {attachments.length ? (
              <div className="h-agent-message__artifacts">
                <div className="h-agent-message__steps-head">
                  <span>ARTIFACTS</span>
                  <span>
                    {attachments.length} {attachments.length === 1 ? "FILE" : "FILES"}
                  </span>
                </div>
                <div className="h-agent-message__files">
                  {attachments.map((attachment) => (
                    <Attachment key={attachment.name} {...attachment} />
                  ))}
                </div>
              </div>
            ) : null}
            {!steps.length && !attachments.length ? (
              <p className="h-agent-message__reply">No workflow records are available.</p>
            ) : null}
          </div>
        ) : null}
      </section>
    </article>
  );
}
