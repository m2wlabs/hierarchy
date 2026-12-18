import { describe, expect, it } from "vitest";
import {
  addAgentSlot,
  agentColorInk,
  applyNameSet,
  canRemoveOrDisableAgent,
  createPresetProfile,
  parseHierarchyProfile,
  removeAgentSlot,
  updateAgentSlot,
  validReportingParents,
} from "./profile";

describe("Hierarchy profile model", () => {
  it("builds starter presets and applies themed agent name sets", () => {
    const standard = createPresetProfile("standard");
    expect(standard.agents.length).toBeGreaterThanOrEqual(5);
    expect(standard.reviewerDefaultTier).toBe("leader");

    const philosophers = applyNameSet(standard, "philosophers");
    expect(philosophers.nameSet).toBe("philosophers");
    expect(philosophers.agents[0].name).toBe("Socrates");
    expect(philosophers.agents[0].handle).toBe("@socrates");
  });

  it("protects the sole active Leader from removal or disabling", () => {
    const solo = createPresetProfile("solo-fast");
    const leader = solo.agents.find((a) => a.tier === "leader")!;
    const worker = solo.agents.find((a) => a.tier === "worker")!;

    expect(canRemoveOrDisableAgent(solo, leader.id).allowed).toBe(false);
    expect(canRemoveOrDisableAgent(solo, worker.id).allowed).toBe(true);

    // Removing the sole leader is a no-op.
    expect(removeAgentSlot(solo, leader.id).agents).toHaveLength(solo.agents.length);

    // Adding a second leader unlocks removing the first, and reparents workers cleanly.
    const twoLeaders = addAgentSlot(solo, { name: "Ada", tier: "leader", roleTitle: "Co-Lead" });
    expect(canRemoveOrDisableAgent(twoLeaders, leader.id).allowed).toBe(true);
    const afterRemove = removeAgentSlot(twoLeaders, leader.id);
    expect(afterRemove.agents.some((a) => a.id === leader.id)).toBe(false);
    const remainingLeader = afterRemove.agents.find((a) => a.tier === "leader")!;
    expect(afterRemove.agents.find((a) => a.id === worker.id)?.reportsToId).toBe(remainingLeader.id);
  });

  it("enforces acyclic rank-ordered reporting parents", () => {
    const standard = createPresetProfile("standard");
    const leader = standard.agents.find((a) => a.tier === "leader")!;
    const worker = standard.agents.find((a) => a.tier === "worker")!;

    // Leaders can only report to Level 0 Human Sovereign.
    const leaderParents = validReportingParents(standard, leader.id, "leader");
    expect(leaderParents.map((p) => p.id)).toEqual(["human"]);

    // Workers can report to Human, Leaders, Reviewers, or Specialists, never to Workers.
    const workerParents = validReportingParents(standard, worker.id, "worker");
    expect(workerParents.some((p) => p.id === leader.id)).toBe(true);
    expect(workerParents.some((p) => p.id === worker.id)).toBe(false);

    // Promoting a worker to leader automatically resets reportsToId to human.
    const promoted = updateAgentSlot(standard, worker.id, { tier: "leader" });
    expect(promoted.agents.find((a) => a.id === worker.id)?.reportsToId).toBe("human");
  });

  it("parses corrupted inputs safely and picks high-contrast ink", () => {
    expect(parseHierarchyProfile(null).presetOrigin).toBe("standard");
    expect(parseHierarchyProfile({ name: "Broken", agents: [] }).presetOrigin).toBe("standard");
    expect(agentColorInk("#001010")).toBe("#FFFFFF");
    expect(agentColorInk("#FDFFA1")).toBe("#001010");
  });
});
