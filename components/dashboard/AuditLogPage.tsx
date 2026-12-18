"use client";

import { useState } from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import EmptyState from "@/components/ui/EmptyState";
import { ActivityRunRow, ListToolbar, SessionPageHeading } from "@/components/session/SessionPrimitives";
import { HubErrorAlert, LoadingLine } from "@/components/dashboard/HubStates";
import { hub } from "@/lib/hub/client";
import { useHub, useHubMutation, useHubQuery } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";

export default function AuditLogPage() {
  const { available } = useHub();
  const { project } = useHubWorkspace();
  const [search, setSearch] = useState("");
  const auditQuery = useHubQuery(`audit:${project?.id ?? "all"}`, () => hub.auditList({ project_id: project?.id ?? undefined }, 100, 0), { enabled: available });
  const verify = useHubMutation(() => hub.auditVerify());
  const [verifyResult, setVerifyResult] = useState<Awaited<ReturnType<typeof hub.auditVerify>> | null>(null);
  const records = (auditQuery.data?.records ?? []).filter((record) => JSON.stringify(record).toLowerCase().includes(search.toLowerCase()));

  return (
    <section className="audit-page">
      <SessionPageHeading
        eyebrow="WORKSPACE"
        icon="history"
        title="Audit Log"
        description="Recent Hub audit records."
        action={<Button tone="secondary" size="sm" disabled={verify.pending} onClick={() => void verify.run().then((result) => { if (result) setVerifyResult(result); })}>{verify.pending ? "Verifying…" : "Verify chain"}</Button>}
      />
      {verifyResult ? (
        <Alert
          tone={verifyResult.ok ? "success" : "danger"}
          title={verifyResult.ok ? "Chain OK" : `Broken at seq ${verifyResult.first_bad_seq ?? "—"}`}
          text={`${verifyResult.checked} records checked.`}
        />
      ) : null}
      {verify.error ? <HubErrorAlert error={verify.error} /> : null}
      <ListToolbar placeholder="Search audit records" value={search} onChange={setSearch} filterLabel="All records" />
      {auditQuery.error ? <HubErrorAlert error={auditQuery.error} onRetry={auditQuery.refresh} /> : null}
      {auditQuery.loading && !auditQuery.data ? <LoadingLine /> : null}
      <div className="audit-list">
        {records.map((record) => (
          <ActivityRunRow
            key={record.id}
            icon="history"
            title={record.action}
            detail={`${record.entity_type} · ${record.entity_id}`}
            time={new Date(record.ts).toLocaleString()}
          />
        ))}
      </div>
      {!auditQuery.loading && records.length === 0 ? <EmptyState icon="history" title="No audit records yet" text="Hub audit records will appear here." /> : null}
    </section>
  );
}
