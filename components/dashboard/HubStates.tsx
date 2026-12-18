"use client";

import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import EmptyState from "@/components/ui/EmptyState";
import { blockingRecoveryText, hubErrorCopy } from "@/lib/hub/react/errors";
import { HubError } from "@/lib/hub/client";

export function HubUnavailable() {
  return (
    <div className="app-screen" style={{ padding: 32 }}>
      <EmptyState icon="box" title="Open in the Hierarchy desktop app" text="Live Hub data is available only inside the Hierarchy desktop app." />
    </div>
  );
}

export function HubBlockingError({ error }: { error: HubError }) {
  const copy = hubErrorCopy(error.code);
  return (
    <div
      className="app-screen"
      role="alertdialog"
      aria-modal="true"
      aria-label="Hierarchy data error"
      style={{ padding: 32 }}
    >
      <Alert tone="danger" title={copy.title} text={blockingRecoveryText(error.code)} />
      <p className="h-alert__text" style={{ marginTop: 12 }}>
        Error code: <code>{error.code}</code>
      </p>
    </div>
  );
}

export function HubErrorAlert({
  error,
  onRetry,
}: {
  error: HubError;
  onRetry?: () => void;
}) {
  const copy = hubErrorCopy(error.code, { retryable: error.retryable });
  if (copy.blocking) return <HubBlockingError error={error} />;
  return (
    <div style={{ display: "grid", gap: 8 }}>
      <Alert tone="danger" title={copy.title}>
        {copy.text} <span style={{ opacity: 0.75 }}>({error.code})</span>
      </Alert>
      {error.findings.length > 0 ? (
        <ul aria-label="Findings" style={{ margin: 0, paddingLeft: 20, fontSize: 13 }}>
          {error.findings.map((finding, index) => (
            <li key={index}>{formatFinding(finding)}</li>
          ))}
        </ul>
      ) : null}
      {copy.retryable && onRetry ? (
        <div>
          <Button tone="secondary" size="sm" onClick={onRetry}>
            {copy.retryLabel}
          </Button>
        </div>
      ) : null}
    </div>
  );
}

export function formatFinding(finding: unknown): string {
  if (typeof finding === "string") return finding;
  if (typeof finding === "object" && finding !== null) {
    const record = finding as Record<string, unknown>;
    const code = typeof record.code === "string" ? record.code : "finding";
    const message =
      typeof record.message === "string"
        ? record.message
        : typeof record.detail === "string"
          ? record.detail
          : "";
    return message ? `${code}: ${message}` : code;
  }
  return String(finding);
}

export function LoadingLine({ label = "Loading…" }: { label?: string }) {
  return (
    <p className="h-empty__text" role="status" aria-live="polite">
      {label}
    </p>
  );
}
