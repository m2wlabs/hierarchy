import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();
const listenMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: (...args: unknown[]) => listenMock(...args),
}));

import ReviewPolicyForm from "@/components/settings/ReviewPolicyForm";
import { HubProvider } from "@/lib/hub/react";

const STORED_POLICY = {
  min_tier: "leader",
  allowed_agent_ids: ["agent-a"],
  pinned_agent_id: null,
  required_capabilities: ["rust"],
  require_human_approval: false,
  approvals_required: 1,
};

beforeEach(() => {
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args: Record<string, unknown>) => {
    if (command === "review_policy_get") return STORED_POLICY;
    if (command === "review_policy_set") return args.policy;
    if (command === "settings_get") return null;
    return null;
  });
  listenMock.mockReset();
  listenMock.mockImplementation(async () => () => {});
});

function renderForm() {
  return render(
    <HubProvider available>
      <ReviewPolicyForm scope="project" scopeRef="project-1" />
    </HubProvider>,
  );
}

describe("ReviewPolicyForm", () => {
  it("loads the stored policy and saves edited fields", async () => {
    renderForm();

    const approvals = await screen.findByLabelText("Approvals required");
    await waitFor(() => expect(approvals).toHaveValue(1));

    fireEvent.change(approvals, { target: { value: "2" } });

    const tierButton = screen.getByRole("button", { name: "Minimum tier" });
    expect(tierButton).toHaveTextContent("Leader");
    fireEvent.click(tierButton);
    fireEvent.click(screen.getByRole("option", { name: "Reviewer" }));

    fireEvent.click(screen.getByRole("switch", { name: "Require human approval" }));
    fireEvent.change(screen.getByLabelText("Allowlisted agent IDs"), {
      target: { value: "agent-a, agent-b" },
    });
    fireEvent.change(screen.getByLabelText("Pinned reviewer agent ID"), {
      target: { value: "agent-c" },
    });

    fireEvent.click(screen.getByRole("button", { name: "Save policy" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("review_policy_set", expect.anything()),
    );
    const call = invokeMock.mock.calls.find(([command]) => command === "review_policy_set");
    expect(call?.[1]).toEqual({
      scope: "project",
      scopeRef: "project-1",
      policy: {
        min_tier: "reviewer",
        allowed_agent_ids: ["agent-a", "agent-b"],
        pinned_agent_id: "agent-c",
        required_capabilities: ["rust"],
        require_human_approval: true,
        approvals_required: 2,
      },
    });
    expect(await screen.findByText("Review policy saved")).toBeInTheDocument();
  });

  it("blocks out-of-range approval counts before calling the Hub", async () => {
    renderForm();
    const approvals = await screen.findByLabelText("Approvals required");
    await waitFor(() => expect(approvals).toHaveValue(1));

    fireEvent.change(approvals, { target: { value: "9" } });
    fireEvent.click(screen.getByRole("button", { name: "Save policy" }));

    expect(
      await screen.findByText("Approvals required must be a whole number between 1 and 5."),
    ).toBeInTheDocument();
    expect(
      invokeMock.mock.calls.some(([command]) => command === "review_policy_set"),
    ).toBe(false);
  });
});
