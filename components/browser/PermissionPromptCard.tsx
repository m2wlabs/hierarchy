"use client";

import { useState } from "react";
import Button from "@/components/ui/Button";
import StatusBadge from "@/components/ui/StatusBadge";
import type { BrowserPermissionRequestDto } from "@/lib/hub/bindings/BrowserPermissionRequestDto";

export type PermissionDecisionValue =
  | "allow_once"
  | "allow_session"
  | "allow_always"
  | "deny";

export default function PermissionPromptCard({
  request,
  busy,
  onRespond,
}: {
  request: BrowserPermissionRequestDto;
  busy?: boolean;
  onRespond: (requestId: string, decision: PermissionDecisionValue, note?: string) => void;
}) {
  const [note, setNote] = useState("");

  const submit = (decision: PermissionDecisionValue) => {
    onRespond(request.request_id, decision, note.trim() || undefined);
    setNote("");
  };

  return (
    <div
      className="browser-perm-overlay"
      role="dialog"
      aria-modal="true"
      aria-label="Browser origin permission request"
    >
      <div className="browser-perm-card">
        <header className="browser-perm-card__head">
          <h3 className="browser-perm-card__title">Allow browser actuation?</h3>
          <StatusBadge status="pending">{request.action}</StatusBadge>
        </header>
        <p className="browser-perm-card__url">{request.url}</p>
        <p className="browser-perm-card__reason">
          Origin <strong>{request.origin}</strong>
          {request.reason ? ` — ${request.reason}` : ""}
          {request.agent_id ? ` · Agent ${request.agent_id}` : ""}
        </p>
        <input
          type="text"
          className="browser-perm-card__note"
          placeholder="Optional note for audit log…"
          value={note}
          onChange={(ev) => setNote(ev.target.value)}
          disabled={busy}
        />
        <div className="browser-perm-card__actions">
          <Button tone="danger" size="compact" disabled={busy} onClick={() => submit("deny")}>
            Deny
          </Button>
          <Button tone="secondary" size="compact" disabled={busy} onClick={() => submit("allow_once")}>
            Allow once
          </Button>
          <Button tone="secondary" size="compact" disabled={busy} onClick={() => submit("allow_session")}>
            Allow session
          </Button>
          <Button tone="primary" size="compact" disabled={busy} onClick={() => submit("allow_always")}>
            Always allow
          </Button>
        </div>
      </div>
    </div>
  );
}
