"use client";

import { useState } from "react";
import Attachment from "./Attachment";
import Avatar from "./Avatar";
import StatusBadge, { type StatusBadgeTone } from "./StatusBadge";
import { TablerIcon, type TablerIconName } from "./Icon";

export type ChatRole = "human" | "agent";
export type ChatReply = { time: string; text: string };
export type ChatStep = { icon?: TablerIconName; label: string; time?: string };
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
  const initials = name.slice(0, 2).toUpperCase();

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

  return (
    <article className={`h-agent-message${className ? ` ${className}` : ""}`}>
      <section className="h-agent-message__section">
        <button
          type="button"
          className={`h-agent-message__toggle${chatOpen ? " is-open" : ""}`}
          aria-expanded={chatOpen}
          onClick={() => setChatOpen((open) => !open)}
        >
          <Avatar initials={initials} size="sm" className={`h-agent-message__avatar h-agent-message__avatar--${avatarTone}`} />
          <span className="h-agent-message__summary">
            <span className="h-agent-message__identity">
              <strong>{name}</strong>
              {roleLabel ? <span>{roleLabel}</span> : null}
            </span>
            {!chatOpen && chat ? <span className="h-agent-message__preview">{chat}</span> : null}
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
            {replies.length ? replies.map((reply, index) => (
              <p key={`${index}-${reply.time}`} className="h-agent-message__reply">
                <time>{reply.time}</time>
                <span>{reply.text}</span>
              </p>
            )) : <p className="h-agent-message__reply"><span>{chat ?? "No agent message is available."}</span></p>}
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
          <span className="h-agent-message__workflow-icon"><TablerIcon name="list-details" size={14} /></span>
          <span className="h-agent-message__summary">
            <span className="h-agent-message__identity"><strong>Workflow</strong></span>
            {workflow ? <span className="h-agent-message__preview">{workflow}</span> : null}
          </span>
          {workflowStatus ? <StatusBadge status={workflowStatus.tone ?? status} className="h-agent-message__status">{workflowStatus.label}</StatusBadge> : null}
          <span className={`h-agent-message__chevron${workflowOpen ? " is-open" : ""}`}>
            <TablerIcon name={workflowOpen ? "chevron-up" : "chevron-down"} size={12} />
          </span>
        </button>
        {workflowOpen ? (
          <div className="h-agent-message__workflow">
            {steps.length ? (
              <div className="h-agent-message__steps">
                <div className="h-agent-message__steps-head"><span>RECENT STEPS</span></div>
                {steps.map((step, index) => (
                  <div key={`${index}-${step.label}`} className="h-agent-message__step">
                    <TablerIcon name={step.icon ?? "circle-check"} size={12} />
                    <span>{step.label}</span>
                    {step.time ? <time>{step.time}</time> : null}
                  </div>
                ))}
              </div>
            ) : null}
            {attachments.length ? (
              <div className="h-agent-message__artifacts">
                <div className="h-agent-message__steps-head"><span>ARTIFACTS</span><span>{attachments.length} FILES</span></div>
                <div className="h-agent-message__files">
                  {attachments.map((attachment) => (
                    <Attachment key={attachment.name} {...attachment} />
                  ))}
                </div>
              </div>
            ) : null}
            {!steps.length && !attachments.length ? <p className="h-agent-message__reply">No workflow records are available.</p> : null}
          </div>
        ) : null}
      </section>
    </article>
  );
}
