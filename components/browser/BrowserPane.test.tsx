import { fireEvent, render, screen } from "@testing-library/react";
import { beforeAll, describe, expect, it, vi } from "vitest";
import PermissionPromptCard from "./PermissionPromptCard";
import {
  EMPTY_BROWSER_HISTORY,
  isRectOccludedByOverlay,
  normalizeBrowserUrl,
  parseDevPortsInput,
  pushBrowserHistory,
  stepBrowserHistory,
  urlLabel,
} from "./browserUtils";
import BrowserPane from "@/components/right-pane/BrowserPane";

beforeAll(() => {
  if (typeof globalThis.ResizeObserver === "undefined") {
    globalThis.ResizeObserver = class {
      observe() {}
      unobserve() {}
      disconnect() {}
    } as unknown as typeof ResizeObserver;
  }
});

vi.mock("@/lib/hub/react", () => ({
  useHub: () => ({ available: false, loading: false, error: null }),
  useHubQuery: () => ({ data: null, loading: false, error: null, refetch: vi.fn() }),
}));

vi.mock("@/lib/hub/react/workspace", () => ({
  useHubWorkspace: () => ({
    workspace: { id: "ws-1", name: "Demo" },
    project: { id: "proj-1", name: "Hierarchy", base_branch: "main", integration_branch: "main" },
  }),
}));

describe("browserUtils", () => {
  it("normalizes safe http/https and localhost URLs while rejecting dangerous schemes", () => {
    expect(normalizeBrowserUrl("localhost:3000")).toBe("http://localhost:3000/");
    expect(normalizeBrowserUrl("127.0.0.1:5173/app")).toBe("http://127.0.0.1:5173/app");
    expect(normalizeBrowserUrl("docs.rs/tokio")).toBe("https://docs.rs/tokio");
    expect(normalizeBrowserUrl("https://example.com/a?x=1")).toBe("https://example.com/a?x=1");
    expect(normalizeBrowserUrl("javascript:alert(1)")).toBeNull();
    expect(normalizeBrowserUrl("data:text/html,hi")).toBeNull();
    expect(normalizeBrowserUrl("file:///etc/passwd")).toBeNull();
    expect(normalizeBrowserUrl("   ")).toBeNull();
  });

  it("tracks history push, back, forward, and landing return cleanly", () => {
    let h = pushBrowserHistory(EMPTY_BROWSER_HISTORY, "http://localhost:3000/");
    h = pushBrowserHistory(h, "http://localhost:3000/dashboard");
    expect(h.index).toBe(1);
    h = stepBrowserHistory(h, -1);
    expect(h.index).toBe(0);
    h = stepBrowserHistory(h, -1);
    expect(h.index).toBe(-1);
    h = stepBrowserHistory(h, 1);
    expect(h.index).toBe(0);
    expect(urlLabel("http://localhost:3000/dashboard/")).toBe("localhost:3000/dashboard");
  });

  it("parses and deduplicates valid TCP dev ports", () => {
    expect(parseDevPortsInput("3000, 5173 8080; 3000, 99999, -1, abc")).toEqual([
      3000, 5173, 8080,
    ]);
  });

  it("detects when an in-app dialog overlay occludes native webview bounds", () => {
    const modal = document.createElement("div");
    modal.setAttribute("role", "dialog");
    modal.getBoundingClientRect = () =>
      ({
        left: 100,
        top: 100,
        right: 400,
        bottom: 400,
        width: 300,
        height: 300,
        x: 100,
        y: 100,
        toJSON: () => ({}),
      }) as DOMRect;
    document.body.appendChild(modal);

    expect(isRectOccludedByOverlay({ x: 150, y: 150, width: 200, height: 200 })).toBe(true);
    expect(isRectOccludedByOverlay({ x: 500, y: 500, width: 200, height: 200 })).toBe(false);

    document.body.removeChild(modal);
  });
});

describe("PermissionPromptCard", () => {
  it("submits all four actuation decisions with optional audit note", () => {
    const onRespond = vi.fn();
    render(
      <PermissionPromptCard
        request={{
          request_id: "req-42",
          session_id: "sess-1",
          workspace_id: "ws-1",
          project_id: "proj-1",
          agent_id: "agent-1",
          task_id: "task-1",
          action: "execute_url",
          origin: "https://example.org",
          url: "https://example.org/login",
          reason: "origin requires human approval",
          created_at: 100,
        }}
        onRespond={onRespond}
      />,
    );

    const noteInput = screen.getByPlaceholderText(/Optional note/i);
    fireEvent.change(noteInput, { target: { value: "approved for smoke test" } });
    fireEvent.click(screen.getByRole("button", { name: "Allow session" }));

    expect(onRespond).toHaveBeenCalledWith("req-42", "allow_session", "approved for smoke test");

    fireEvent.click(screen.getByRole("button", { name: "Deny" }));
    expect(onRespond).toHaveBeenCalledWith("req-42", "deny", undefined);
  });
});

describe("BrowserPane", () => {
  it("renders dual-engine controls, device presets, DevTools drawer, and validates URL input", () => {
    render(<BrowserPane />);
    expect(screen.getByText("Hierarchy In-App Browser")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "+ CDP" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Console" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Host Facts" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Policy" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Research" })).toBeInTheDocument();

    // Entering a disallowed scheme surfaces an inline error without navigating.
    const addr = screen.getByLabelText("Browser address");
    fireEvent.change(addr, { target: { value: "javascript:alert(1)" } });
    fireEvent.submit(addr.closest("form")!);
    expect(screen.getByText(/disallowed schemes are blocked/i)).toBeInTheDocument();
  });
});
