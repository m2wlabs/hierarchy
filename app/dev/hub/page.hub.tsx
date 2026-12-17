"use client";

// Minimal manual-verification page for the Hub. Not product UI.
// Only routed when NEXT_PUBLIC_HUB_DEV=1 (see next.config.ts pageExtensions).

import { useCallback, useEffect, useState } from "react";

import type { AuditRecordDto } from "@/lib/hub/bindings/AuditRecordDto";
import type { IntegrityReportDto } from "@/lib/hub/bindings/IntegrityReportDto";
import type { VerifyReportDto } from "@/lib/hub/bindings/VerifyReportDto";
import type { WorkspaceDto } from "@/lib/hub/bindings/WorkspaceDto";
import { hub, HubError } from "@/lib/hub/client";
import { subscribe } from "@/lib/hub/events";

export default function HubDevPage() {
  return <HubDevPanel />;
}

function HubDevPanel() {
  const [workspaces, setWorkspaces] = useState<WorkspaceDto[]>([]);
  const [audit, setAudit] = useState<AuditRecordDto[]>([]);
  const [name, setName] = useState("");
  const [rootPath, setRootPath] = useState("");
  const [message, setMessage] = useState<string | null>(null);
  const [verify, setVerify] = useState<VerifyReportDto | null>(null);
  const [integrity, setIntegrity] = useState<IntegrityReportDto | null>(null);

  const refresh = useCallback(async () => {
    try {
      const [list, page] = await Promise.all([
        hub.workspaceList(true),
        hub.auditList({}, 50, 0),
      ]);
      setWorkspaces(list);
      setAudit(page.records);
    } catch (error) {
      setMessage(describe(error));
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;

    const load = () => {
      Promise.all([hub.workspaceList(true), hub.auditList({}, 50, 0)])
        .then(([list, page]) => {
          if (cancelled) return;
          setWorkspaces(list);
          setAudit(page.records);
        })
        .catch((error) => {
          if (!cancelled) setMessage(describe(error));
        });
    };

    load();
    subscribe(null, load).then((stop) => {
      if (cancelled) stop();
      else unlisten = stop;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  async function run(action: () => Promise<unknown>) {
    setMessage(null);
    try {
      await action();
      await refresh();
    } catch (error) {
      setMessage(describe(error));
    }
  }

  return (
    <main className="flex flex-col gap-6 p-6 text-sm">
      <h1 className="text-lg font-semibold">Hub dev console</h1>

      {message ? (
        <p className="rounded border border-red-300 bg-red-50 p-2 text-red-800">
          {message}
        </p>
      ) : null}

      <section className="flex flex-col gap-3">
        <h2 className="font-semibold">Workspaces</h2>
        <div className="flex flex-wrap items-center gap-2">
          <input
            className="rounded border px-2 py-1"
            placeholder="workspace name"
            value={name}
            onChange={(event) => setName(event.target.value)}
          />
          <input
            className="min-w-64 rounded border px-2 py-1"
            placeholder="root folder (optional)"
            value={rootPath}
            onChange={(event) => setRootPath(event.target.value)}
          />
          <button
            className="rounded border px-2 py-1"
            onClick={() =>
              run(async () => {
                await hub.workspacePickFolder().then((picked) => {
                  if (picked) setRootPath(picked);
                });
              })
            }
          >
            Pick folder
          </button>
          <button
            className="rounded border px-2 py-1"
            disabled={!name.trim()}
            onClick={() =>
              run(async () => {
                await hub.workspaceCreate(name, {
                  rootPath: rootPath || undefined,
                });
                setName("");
                setRootPath("");
              })
            }
          >
            Create
          </button>
        </div>

        <table className="w-full border-collapse text-left">
          <thead>
            <tr className="border-b">
              <th className="py-1 pr-3">Name</th>
              <th className="py-1 pr-3">Status</th>
              <th className="py-1 pr-3">Root</th>
              <th className="py-1 pr-3">Last opened</th>
              <th className="py-1">Actions</th>
            </tr>
          </thead>
          <tbody>
            {workspaces.length === 0 ? (
              <tr>
                <td className="py-2 text-neutral-500" colSpan={5}>
                  No workspaces yet.
                </td>
              </tr>
            ) : (
              workspaces.map((workspace) => (
                <tr key={workspace.id} className="border-b">
                  <td className="py-1 pr-3">{workspace.name}</td>
                  <td className="py-1 pr-3">{workspace.status}</td>
                  <td className="max-w-64 truncate py-1 pr-3">
                    {workspace.root_path ?? "—"}
                  </td>
                  <td className="py-1 pr-3">
                    {workspace.last_opened_at
                      ? new Date(workspace.last_opened_at).toLocaleString()
                      : "never"}
                  </td>
                  <td className="flex gap-2 py-1">
                    <button
                      className="rounded border px-2 py-0.5"
                      onClick={() => run(() => hub.workspaceOpen(workspace.id))}
                    >
                      Open
                    </button>
                    <button
                      className="rounded border px-2 py-0.5"
                      onClick={() =>
                        run(() => hub.workspaceArchive(workspace.id))
                      }
                    >
                      Archive
                    </button>
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </section>

      <section className="flex flex-col gap-3">
        <div className="flex items-center gap-3">
          <h2 className="font-semibold">Audit log</h2>
          <button
            className="rounded border px-2 py-0.5"
            onClick={() =>
              run(async () => {
                setVerify(await hub.auditVerify());
              })
            }
          >
            Verify chain
          </button>
          <button
            className="rounded border px-2 py-0.5"
            onClick={() =>
              run(async () => {
                setIntegrity(await hub.dbIntegrityCheck());
              })
            }
          >
            DB integrity check
          </button>
        </div>

        {verify ? (
          <p
            className={
              verify.ok
                ? "rounded border border-green-300 bg-green-50 p-2"
                : "rounded border border-red-300 bg-red-50 p-2"
            }
          >
            Chain {verify.ok ? "OK" : "BROKEN"}
            {verify.first_bad_seq !== null
              ? ` at seq ${verify.first_bad_seq}`
              : ""}{" "}
            ({verify.checked} rows checked)
          </p>
        ) : null}

        {integrity ? (
          <p
            className={
              integrity.ok
                ? "rounded border border-green-300 bg-green-50 p-2"
                : "rounded border border-red-300 bg-red-50 p-2"
            }
          >
            {integrity.ok
              ? "Database integrity OK."
              : `Integrity: ${integrity.integrity.join("; ")} | FKs: ${integrity.foreign_keys.join("; ")}`}
          </p>
        ) : null}

        <table className="w-full border-collapse text-left text-xs">
          <thead>
            <tr className="border-b">
              <th className="py-1 pr-3">Seq</th>
              <th className="py-1 pr-3">Time</th>
              <th className="py-1 pr-3">Actor</th>
              <th className="py-1 pr-3">Action</th>
              <th className="py-1 pr-3">Entity</th>
              <th className="py-1">Hash</th>
            </tr>
          </thead>
          <tbody>
            {audit.map((record) => (
              <tr key={record.seq} className="border-b align-top">
                <td className="py-1 pr-3">{record.seq}</td>
                <td className="py-1 pr-3">
                  {new Date(record.ts).toLocaleString()}
                </td>
                <td className="py-1 pr-3">
                  {record.actor_type}
                  {record.actor_id ? `:${record.actor_id}` : ""}
                </td>
                <td className="py-1 pr-3 font-mono">{record.action}</td>
                <td className="py-1 pr-3">
                  {record.entity_type}
                  {record.entity_id ? `:${record.entity_id.slice(0, 8)}` : ""}
                </td>
                <td className="py-1 font-mono">{record.hash.slice(0, 12)}…</td>
              </tr>
            ))}
          </tbody>
        </table>
      </section>
    </main>
  );
}

function describe(error: unknown): string {
  if (error instanceof HubError) return `${error.code}: ${error.message}`;
  return String(error);
}
