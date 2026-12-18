import { act, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();
const listenMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: (...args: unknown[]) => listenMock(...args),
}));

import AppShell from "@/components/shell/AppShell";
import { HubError } from "@/lib/hub/client";
import { hubErrorCopy, isBlockingHubError } from "@/lib/hub/react/errors";
import {
  HubProvider,
  detectTauri,
  errorShape,
  eventInvalidationPrefixes,
  useHubQuery,
} from "@/lib/hub/react";

type EventHandler = (event: { payload: Record<string, unknown> }) => void;
let eventHandler: EventHandler | null = null;

beforeEach(() => {
  eventHandler = null;
  invokeMock.mockReset();
  invokeMock.mockResolvedValue(null);
  listenMock.mockReset();
  listenMock.mockImplementation(async (_channel: string, handler: EventHandler) => {
    eventHandler = handler;
    return () => {};
  });
  delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
  delete (window as unknown as Record<string, unknown>).__TAURI__;
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe("event invalidations", () => {
  it("maps event kinds to query prefixes", () => {
    expect(eventInvalidationPrefixes("task.transition")).toContain("tasks");
    expect(eventInvalidationPrefixes("evidence.posted")).toContain("validationRuns");
    expect(eventInvalidationPrefixes("review.claimed")).toContain("reviewRequests");
    expect(eventInvalidationPrefixes("hook.blocked")).toContain("hookRuns");
    expect(eventInvalidationPrefixes("escalation.level_changed")).toContain("escalations");
    expect(eventInvalidationPrefixes("vault.integrity_failed")).toContain("vault");
    expect(eventInvalidationPrefixes("some.future.event")).toBe("*");
  });
});

describe("error mapping", () => {
  it("maps HubError shapes with findings and retryable flag", () => {
    const error = HubError.from({
      code: "evidence.invalid",
      message: "bad evidence",
      retryable: false,
      findings: [{ code: "test.claim_without_output", message: "no output" }],
    });
    expect(error).toBeInstanceOf(HubError);
    expect(error.code).toBe("evidence.invalid");
    expect(error.retryable).toBe(false);
    expect(error.findings).toHaveLength(1);
    expect(errorShape(error)).toEqual({
      code: "evidence.invalid",
      message: "bad evidence",
      retryable: false,
      findings: [{ code: "test.claim_without_output", message: "no output" }],
    });
  });

  it("handles unknown errors and code-based copy", () => {
    const error = HubError.from("boom");
    expect(error.code).toBe("internal");
    expect(error.retryable).toBe(false);

    expect(hubErrorCopy("review.lease_held", { retryable: true }).title).toContain("another reviewer");
    expect(hubErrorCopy("review.lease_held", { retryable: true }).retryable).toBe(true);
    expect(hubErrorCopy("vault.corrupt").title).toContain("integrity");
    expect(isBlockingHubError("db.wrong_key")).toBe(true);
    expect(isBlockingHubError("keychain.unavailable")).toBe(true);
    expect(isBlockingHubError("db.corrupt")).toBe(true);
    expect(isBlockingHubError("review.lease_held")).toBe(false);
    const blocking = hubErrorCopy("db.wrong_key");
    expect(blocking.blocking).toBe(true);
    expect(blocking.text).toContain("different key");
  });
});

describe("non-Tauri fallback", () => {
  it("detects a plain browser and renders the desktop-app empty state", () => {
    expect(detectTauri()).toBe(false);
    render(
      <AppShell>
        <div>real app content</div>
      </AppShell>,
    );
    expect(screen.getByText("Open in the Hierarchy desktop app")).toBeInTheDocument();
    expect(screen.queryByText("real app content")).not.toBeInTheDocument();
    expect(invokeMock).not.toHaveBeenCalled();
  });
});

function Probe() {
  useHubQuery("tasks:demo", async () => ({ count: 1 }));
  return <div>probe</div>;
}

describe("query store event handling", () => {
  it("invalidates by kind, refetches on seq gap, and ignores stale seq", async () => {
    let fetches = 0;
    function CountingProbe() {
      useHubQuery("tasks:demo", async () => {
        fetches += 1;
        return { count: fetches };
      });
      return <div>tasks:{fetches}</div>;
    }

    render(
      <HubProvider available>
        <CountingProbe />
      </HubProvider>,
    );

    await waitFor(() => expect(fetches).toBe(1));
    await waitFor(() => expect(eventHandler).not.toBeNull());

    // Matching kind invalidates the query.
    await act(async () => {
      eventHandler?.({ payload: { seq: 1, ts: 1, kind: "task.transition", workspace_id: null, project_id: null, entity: { type: "task", id: "t1" }, data: {} } });
    });
    await waitFor(() => expect(fetches).toBe(2));

    // Unrelated kind does not refetch this query.
    await act(async () => {
      eventHandler?.({ payload: { seq: 2, ts: 2, kind: "mcp.status", workspace_id: null, project_id: null, entity: { type: "mcp", id: "m" }, data: {} } });
    });
    expect(fetches).toBe(2);

    // Seq gap refetches everything visible.
    await act(async () => {
      eventHandler?.({ payload: { seq: 5, ts: 3, kind: "mcp.status", workspace_id: null, project_id: null, entity: { type: "mcp", id: "m" }, data: {} } });
    });
    await waitFor(() => expect(fetches).toBe(3));

    // Older sequence numbers are ignored.
    await act(async () => {
      eventHandler?.({ payload: { seq: 4, ts: 4, kind: "task.transition", workspace_id: null, project_id: null, entity: { type: "task", id: "t1" }, data: {} } });
    });
    expect(fetches).toBe(3);
  });

  it("exposes query errors through HubError", async () => {
    function ErrorProbe() {
      const query = useHubQuery("settings:bad", async () => {
        throw { code: "review.lease_held", message: "held", retryable: true, findings: [] };
      });
      return <div>{query.error ? query.error.code : "loading"}</div>;
    }
    render(
      <HubProvider available>
        <ErrorProbe />
      </HubProvider>,
    );
    await waitFor(() => expect(screen.getByText("review.lease_held")).toBeInTheDocument());
  });
});

// Keep an explicit reference so the helper is exercised in this suite too.
void Probe;
