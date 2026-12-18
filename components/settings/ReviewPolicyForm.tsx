"use client";

import { useState } from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import Input from "@/components/ui/Input";
import Select from "@/components/ui/Select";
import Switch from "@/components/ui/Switch";
import { HubErrorAlert, LoadingLine } from "@/components/dashboard/HubStates";
import { hub, type ReviewScope } from "@/lib/hub/client";
import type { ReviewPolicyDto } from "@/lib/hub/bindings/ReviewPolicyDto";
import { hubErrorCopy } from "@/lib/hub/react/errors";
import { useHubMutation, useHubQuery } from "@/lib/hub/react";

const TIERS = ["worker", "specialist", "reviewer", "leader"] as const;
const TIER_LABELS: Record<string, string> = {
  worker: "Worker",
  specialist: "Specialist",
  reviewer: "Reviewer",
  leader: "Leader",
};

const DEFAULT_POLICY: ReviewPolicyDto = {
  min_tier: "leader",
  allowed_agent_ids: null,
  pinned_agent_id: null,
  required_capabilities: [],
  require_human_approval: false,
  approvals_required: 1,
};

function splitList(raw: string): string[] {
  return raw
    .split(",")
    .map((item) => item.trim())
    .filter((item) => item.length > 0);
}

export type ReviewPolicyFormProps = {
  scope: ReviewScope;
  scopeRef: string;
  onSaved?: (policy: ReviewPolicyDto) => void;
};

function ReviewPolicyEditor({
  initial,
  scope,
  scopeRef,
  onSaved,
}: {
  initial: ReviewPolicyDto;
  scope: ReviewScope;
  scopeRef: string;
  onSaved?: (policy: ReviewPolicyDto) => void;
}) {
  const save = useHubMutation((policy: ReviewPolicyDto) =>
    hub.reviewPolicySet(scope, scopeRef, policy),
  );

  const [draft, setDraft] = useState<ReviewPolicyDto>(initial);
  const [allowlistText, setAllowlistText] = useState(
    (initial.allowed_agent_ids ?? []).join(", "),
  );
  const [pinnedText, setPinnedText] = useState(initial.pinned_agent_id ?? "");
  const [capabilitiesText, setCapabilitiesText] = useState(
    initial.required_capabilities.join(", "),
  );
  const [saved, setSaved] = useState(false);
  const [localError, setLocalError] = useState<string | null>(null);

  const submit = async () => {
    setLocalError(null);
    setSaved(false);
    if (
      !Number.isInteger(draft.approvals_required) ||
      draft.approvals_required < 1 ||
      draft.approvals_required > 5
    ) {
      setLocalError("Approvals required must be a whole number between 1 and 5.");
      return;
    }
    const policy: ReviewPolicyDto = {
      min_tier: draft.min_tier,
      allowed_agent_ids: allowlistText.trim() ? splitList(allowlistText) : null,
      pinned_agent_id: pinnedText.trim() ? pinnedText.trim() : null,
      required_capabilities: splitList(capabilitiesText),
      require_human_approval: draft.require_human_approval,
      approvals_required: draft.approvals_required,
    };
    const result = await save.run(policy);
    if (result) {
      setSaved(true);
      onSaved?.(result);
    }
  };

  return (
    <section aria-label="Review policy" style={{ display: "grid", gap: 12 }}>
      <h3 className="settings-section-label">Review policy · {scope}</h3>
      <Select
        label="Minimum tier"
        options={TIERS.map((tier) => TIER_LABELS[tier])}
        value={TIER_LABELS[draft.min_tier] ?? draft.min_tier}
        onChange={(label) => {
          const tier = TIERS.find((item) => TIER_LABELS[item] === label) ?? "leader";
          setDraft((prev) => ({ ...prev, min_tier: tier }));
        }}
      />
      <Input
        label="Approvals required"
        hint="Whole number from 1 to 5"
        type="number"
        min={1}
        max={5}
        value={String(draft.approvals_required)}
        onChange={(event) =>
          setDraft((prev) => ({ ...prev, approvals_required: Number(event.target.value) }))
        }
      />
      <Input
        label="Allowlisted agent IDs"
        hint="Optional, comma separated"
        placeholder="agent-id-1, agent-id-2"
        value={allowlistText}
        onChange={(event) => setAllowlistText(event.target.value)}
      />
      <Input
        label="Pinned reviewer agent ID"
        hint="Optional; clears when empty"
        placeholder="agent-id"
        value={pinnedText}
        onChange={(event) => setPinnedText(event.target.value)}
      />
      <Input
        label="Required capabilities"
        hint="Optional, comma separated"
        placeholder="rust, testing"
        value={capabilitiesText}
        onChange={(event) => setCapabilitiesText(event.target.value)}
      />
      <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
        <Switch
          aria-label="Require human approval"
          checked={draft.require_human_approval}
          onChange={(checked) =>
            setDraft((prev) => ({ ...prev, require_human_approval: checked }))
          }
        />
        <span className="s-row__title">Require human approval</span>
      </div>
      {localError ? <Alert tone="warning" title="Check the form" text={localError} /> : null}
      {save.error ? (
        <Alert
          tone="danger"
          title={hubErrorCopy(save.error.code, { retryable: save.error.retryable }).title}
          text={`${hubErrorCopy(save.error.code).text} (${save.error.code})`}
        />
      ) : null}
      {saved ? (
        <Alert tone="success" title="Review policy saved" text="Future review requests use this policy." />
      ) : null}
      <div style={{ display: "flex", gap: 8 }}>
        <Button tone="primary" onClick={() => void submit()} disabled={save.pending}>
          {save.pending ? "Saving…" : "Save policy"}
        </Button>
        <Button
          tone="ghost"
          onClick={() => {
            setDraft(initial);
            setAllowlistText((initial.allowed_agent_ids ?? []).join(", "));
            setPinnedText(initial.pinned_agent_id ?? "");
            setCapabilitiesText(initial.required_capabilities.join(", "));
            setLocalError(null);
            setSaved(false);
            save.reset();
          }}
        >
          Reset
        </Button>
      </div>
    </section>
  );
}

export default function ReviewPolicyForm({
  scope,
  scopeRef,
  onSaved,
}: ReviewPolicyFormProps) {
  const key = `reviewPolicy:${scope}:${scopeRef}`;
  const query = useHubQuery(key, () => hub.reviewPolicyGet(scope, scopeRef), {
    enabled: scopeRef.length > 0,
  });

  if (scopeRef.length === 0) {
    return (
      <Alert
        tone="info"
        title="Select a scope first"
        text="Choose a project, task or scope reference to edit its review policy."
      />
    );
  }

  if (!query.data && query.loading) return <LoadingLine label="Loading review policy…" />;
  if (query.error) return <HubErrorAlert error={query.error} onRetry={query.refresh} />;

  const initial = query.data ?? DEFAULT_POLICY;
  return (
    <ReviewPolicyEditor
      key={`${scope}:${scopeRef}`}
      initial={initial}
      scope={scope}
      scopeRef={scopeRef}
      onSaved={onSaved}
    />
  );
}
