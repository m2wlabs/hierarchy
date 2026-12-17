// Typed wrappers over the Hub's Tauri commands.
//
// Every command returns `Result<T, HubError>`; failures are thrown as
// `HubError` with the stable `code` from the backend.

import { invoke } from "@tauri-apps/api/core";

import type { AdvanceReportDto } from "./bindings/AdvanceReportDto";
import type { AgentDto } from "./bindings/AgentDto";
import type { AuditFilterDto } from "./bindings/AuditFilterDto";
import type { AuditPageDto } from "./bindings/AuditPageDto";
import type { BudgetDto } from "./bindings/BudgetDto";
import type { BudgetInputDto } from "./bindings/BudgetInputDto";
import type { BudgetUsageDto } from "./bindings/BudgetUsageDto";
import type { EscalationDto } from "./bindings/EscalationDto";
import type { EvidenceDto } from "./bindings/EvidenceDto";
import type { ImportedPlanDto } from "./bindings/ImportedPlanDto";
import type { IntegrityReportDto } from "./bindings/IntegrityReportDto";
import type { IssuedTokenDto } from "./bindings/IssuedTokenDto";
import type { LeaseDto } from "./bindings/LeaseDto";
import type { McpStatusDto } from "./bindings/McpStatusDto";
import type { MergeOutcomeDto } from "./bindings/MergeOutcomeDto";
import type { PlanTreeDto } from "./bindings/PlanTreeDto";
import type { PlanVersionDto } from "./bindings/PlanVersionDto";
import type { PriceRowDto } from "./bindings/PriceRowDto";
import type { ProjectDto } from "./bindings/ProjectDto";
import type { RecoveryReportDto } from "./bindings/RecoveryReportDto";
import type { TaskDiffDto } from "./bindings/TaskDiffDto";
import type { TaskDto } from "./bindings/TaskDto";
import type { TransitionDto } from "./bindings/TransitionDto";
import type { UsageInputDto } from "./bindings/UsageInputDto";
import type { UsageOutcomeDto } from "./bindings/UsageOutcomeDto";
import type { VerifyReportDto } from "./bindings/VerifyReportDto";
import type { WorkspaceDto } from "./bindings/WorkspaceDto";
import type { WorktreeStatusDto } from "./bindings/WorktreeStatusDto";

export type HubErrorShape = {
  code: string;
  message: string;
  retryable: boolean;
};

/** Error returned by the Hub. Match on `code`, never on the message. */
export class HubError extends Error {
  readonly code: string;
  readonly retryable: boolean;

  constructor(shape: HubErrorShape) {
    super(shape.message);
    this.name = "HubError";
    this.code = shape.code;
    this.retryable = shape.retryable;
  }

  static from(value: unknown): HubError {
    if (value instanceof HubError) return value;
    if (
      typeof value === "object" &&
      value !== null &&
      "code" in value &&
      "message" in value
    ) {
      const shape = value as Partial<HubErrorShape>;
      return new HubError({
        code: String(shape.code),
        message: String(shape.message),
        retryable: Boolean(shape.retryable),
      });
    }
    return new HubError({
      code: "internal",
      message: String(value),
      retryable: false,
    });
  }
}

async function call<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw HubError.from(error);
  }
}

export type SettingsScope = "computer" | "workspace" | "project";
export type AgentTier = "worker" | "specialist" | "reviewer" | "leader";
export type EscalationAction =
  | "reset_counter"
  | "reassign"
  | "amend_feedback"
  | "cancel_hold";

export const hub = {
  // Workspaces ------------------------------------------------------------
  workspaceCreate: (
    name: string,
    options: { description?: string; rootPath?: string } = {},
  ) =>
    call<WorkspaceDto>("workspace_create", {
      name,
      description: options.description ?? null,
      rootPath: options.rootPath ?? null,
    }),
  workspaceList: (includeArchived = false) =>
    call<WorkspaceDto[]>("workspace_list", { includeArchived }),
  workspaceGet: (id: string) => call<WorkspaceDto>("workspace_get", { id }),
  workspaceRename: (id: string, name: string) =>
    call<WorkspaceDto>("workspace_rename", { id, name }),
  workspaceArchive: (id: string) =>
    call<WorkspaceDto>("workspace_archive", { id }),
  workspaceOpen: (id: string) => call<WorkspaceDto>("workspace_open", { id }),
  workspaceRecent: (limit?: number) =>
    call<WorkspaceDto[]>("workspace_recent", { limit: limit ?? null }),
  workspacePickFolder: () => call<string | null>("workspace_pick_folder"),

  // Settings --------------------------------------------------------------
  settingsGet: (scope: SettingsScope, scopeId: string | null, key: string) =>
    call<unknown>("settings_get", { scope, scopeId, key }),
  settingsSet: (
    scope: SettingsScope,
    scopeId: string | null,
    key: string,
    value: unknown,
  ) => call<void>("settings_set", { scope, scopeId, key, value }),

  // Projects --------------------------------------------------------------
  projectCreate: (
    workspaceId: string,
    name: string,
    repoPath: string,
    baseBranch?: string,
  ) =>
    call<ProjectDto>("project_create", {
      workspaceId,
      name,
      repoPath,
      baseBranch: baseBranch ?? null,
    }),
  projectList: (workspaceId: string) =>
    call<ProjectDto[]>("project_list", { workspaceId }),
  projectGet: (id: string) => call<ProjectDto>("project_get", { id }),
  projectResume: (projectId: string) =>
    call<void>("project_resume", { projectId }),

  // Plans & stages --------------------------------------------------------
  planImport: (projectId: string, draft: unknown) =>
    call<ImportedPlanDto>("plan_import", { projectId, draft }),
  planGet: (id: string) => call<PlanVersionDto>("plan_get", { id }),
  planLock: (id: string) => call<PlanVersionDto>("plan_lock", { id }),
  planTree: (id: string) => call<PlanTreeDto>("plan_tree", { id }),
  stageSignOff: (stageId: string, signedBy?: string) =>
    call<AdvanceReportDto>("stage_sign_off", {
      stageId,
      signedBy: signedBy ?? null,
    }),

  // Tasks, leases, reviews, escalations -----------------------------------
  taskList: (by: { planId?: string; projectId?: string }) =>
    call<TaskDto[]>("task_list", {
      planId: by.planId ?? null,
      projectId: by.projectId ?? null,
    }),
  taskGet: (id: string) => call<TaskDto>("task_get", { id }),
  taskHistory: (taskId: string) =>
    call<TransitionDto[]>("task_history", { taskId }),
  taskForceRelease: (taskId: string) =>
    call<TaskDto>("task_force_release", { taskId }),
  taskResume: (taskId: string) => call<TaskDto>("task_resume", { taskId }),
  leaseActive: (taskId: string) =>
    call<LeaseDto | null>("lease_active", { taskId }),
  evidenceList: (taskId: string) =>
    call<EvidenceDto[]>("evidence_list", { taskId }),
  reviewQueue: (planId?: string) =>
    call<TaskDto[]>("review_queue", { planId: planId ?? null }),
  escalationList: () => call<EscalationDto[]>("escalation_list"),
  escalationResolve: (
    escalationId: string,
    action: EscalationAction,
    note?: string,
  ) =>
    call<TaskDto>("escalation_resolve", {
      escalationId,
      action,
      note: note ?? null,
    }),
  mergeRetry: (taskId: string) =>
    call<MergeOutcomeDto>("merge_retry", { taskId }),
  gitTaskDiff: (taskId: string) =>
    call<TaskDiffDto>("git_task_diff", { taskId }),
  gitWorktreeStatus: (taskId: string) =>
    call<WorktreeStatusDto>("git_worktree_status", { taskId }),

  // Cost guard ------------------------------------------------------------
  budgetList: () => call<BudgetDto[]>("budget_list"),
  budgetSet: (input: BudgetInputDto) => call<BudgetDto>("budget_set", { input }),
  priceTableList: () => call<PriceRowDto[]>("price_table_list"),
  priceTableSet: (row: PriceRowDto) =>
    call<void>("price_table_set", { row }),
  reportUsage: (input: UsageInputDto) =>
    call<UsageOutcomeDto>("report_usage", { input }),
  costMeters: () => call<BudgetUsageDto[]>("cost_meters"),

  // Agents ----------------------------------------------------------------
  agentTokenIssue: (input: {
    name: string;
    provider: string;
    model: string;
    tier: AgentTier;
    declaredCapabilities?: string[];
  }) =>
    call<IssuedTokenDto>("agent_token_issue", {
      name: input.name,
      provider: input.provider,
      model: input.model,
      tier: input.tier,
      declaredCapabilities: input.declaredCapabilities ?? [],
    }),
  agentTokenRevoke: (id: string) =>
    call<AgentDto>("agent_token_revoke", { id }),
  agentList: () => call<AgentDto[]>("agent_list"),

  // MCP server ------------------------------------------------------------
  mcpStatus: () => call<McpStatusDto>("mcp_status"),
  mcpStart: () => call<McpStatusDto>("mcp_start"),
  mcpStop: () => call<McpStatusDto>("mcp_stop"),

  // Audit & diagnostics ---------------------------------------------------
  auditList: (filter: Partial<AuditFilterDto> = {}, limit = 100, offset = 0) =>
    call<AuditPageDto>("audit_list", { filter, limit, offset }),
  auditVerify: (fromSeq?: number, toSeq?: number) =>
    call<VerifyReportDto>("audit_verify", {
      fromSeq: fromSeq ?? null,
      toSeq: toSeq ?? null,
    }),
  dbIntegrityCheck: () => call<IntegrityReportDto>("db_integrity_check"),
  recoveryRun: () => call<RecoveryReportDto>("recovery_run"),
};
