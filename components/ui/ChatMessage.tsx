import type { ReactNode } from "react";

export type ChatRole = "human" | "leader" | "reviewer" | "worker";

export type ChatMessageProps = {
  role?: ChatRole;
  name?: string;
  initials?: string;
  tag?: string;
  time?: string;
  children?: ReactNode;
  className?: string;
};

const ROLE_DEFAULTS: Record<
  ChatRole,
  { name: string; initials: string; tag: string; time: string; body: string }
> = {
  human: {
    name: "You",
    initials: "TD",
    tag: "Human",
    time: "09:44",
    body: "@Opus hold the merge until Sonnet signs off. @Gemini re-run the lease test with the lock.",
  },
  leader: {
    name: "Opus",
    initials: "OP",
    tag: "Leader",
    time: "09:41",
    body: "Stage 2 exit criteria are met. Opening T-142 for review - the lease fix is attached.",
  },
  reviewer: {
    name: "Sonnet",
    initials: "SO",
    tag: "Reviewer",
    time: "09:42",
    body: "Reviewing now. One race in the claim lease: two workers can renew after expiry. Sending it back.",
  },
  worker: {
    name: "Gemini",
    initials: "G1",
    tag: "Worker",
    time: "09:45",
    body: "Lock re-run: 14/14 passing. Posting the updated diff and log.",
  },
};

export default function ChatMessage({
  role = "leader",
  name,
  initials,
  tag,
  time,
  children,
  className = "",
}: ChatMessageProps) {
  const defaults = ROLE_DEFAULTS[role];

  return (
    <div className={`h-message h-message--${role}${className ? ` ${className}` : ""}`}>
      <span className="h-message__avatar" aria-hidden="true">
        {initials ?? defaults.initials}
      </span>
      <div className="h-message__content">
        <div className="h-message__head">
          <span className="h-message__name">{name ?? defaults.name}</span>
          <span className="h-message__tag">{tag ?? defaults.tag}</span>
          <span className="h-message__time">{time ?? defaults.time}</span>
        </div>
        <p className="h-message__body">{children ?? defaults.body}</p>
      </div>
    </div>
  );
}
