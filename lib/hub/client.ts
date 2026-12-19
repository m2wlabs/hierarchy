// Typed wrappers over the Hub's Tauri commands.
//
// Every command returns `Result<T, HubError>`; failures are thrown as
// `HubError` with the stable `code` from the backend.

import { invoke } from "@tauri-apps/api/core";

import type { AdvanceReportDto } from "./bindings/AdvanceReportDto";
import type { AgentDto } from "./bindings/AgentDto";
import type { ArtifactContentDto } from "./bindings/ArtifactContentDto";
import type { ArtifactDto } from "./bindings/ArtifactDto";
import type { AuditFilterDto } from "./bindings/AuditFilterDto";
import type { AuditPageDto } from "./bindings/AuditPageDto";
import type { BrowserDiagnosticsDto } from "./bindings/BrowserDiagnosticsDto";
import type { BrowserHostFactsSummaryDto } from "./bindings/BrowserHostFactsSummaryDto";
import type { BrowserKeyframeDto } from "./bindings/BrowserKeyframeDto";
import type { BrowserNavigateDto } from "./bindings/BrowserNavigateDto";
import type { BrowserPermissionRequestDto } from "./bindings/BrowserPermissionRequestDto";
import type { BrowserRuleDto } from "./bindings/BrowserRuleDto";
import type { BrowserRuntimeDto } from "./bindings/BrowserRuntimeDto";
import type { BrowserScreenshotDto } from "./bindings/BrowserScreenshotDto";
import type { BrowserSessionDto } from "./bindings/BrowserSessionDto";
import type { BrowserSnapshotDto } from "./bindings/BrowserSnapshotDto";
import type { ImageSearchResponseDto } from "./bindings/ImageSearchResponseDto";
import type { ReadPageResponseDto } from "./bindings/ReadPageResponseDto";
import type { WebSearchResponseDto } from "./bindings/WebSearchResponseDto";
import type { BudgetDto } from "./bindings/BudgetDto";
import type { BudgetInputDto } from "./bindings/BudgetInputDto";
import type { BudgetUsageDto } from "./bindings/BudgetUsageDto";
import type { ChatSendDto } from "./bindings/ChatSendDto";
import type { GraphEdgeDto } from "./bindings/GraphEdgeDto";
import type { GraphNodeDto } from "./bindings/GraphNodeDto";
import type { GraphSceneDto } from "./bindings/GraphSceneDto";
import type { IconDto } from "./bindings/IconDto";
import type { PathTraceDto } from "./bindings/PathTraceDto";
import type { CliHintDto } from "./bindings/CliHintDto";
import type { ConversationDto } from "./bindings/ConversationDto";
import type { MemoryDto } from "./bindings/MemoryDto";
import type { MemoryInputDto } from "./bindings/MemoryInputDto";
import type { MessageDto } from "./bindings/MessageDto";
import type { TerminalRunDto } from "./bindings/TerminalRunDto";
import type { CustomProviderInputDto } from "./bindings/CustomProviderInputDto";
import type { OAuthStartDto } from "./bindings/OAuthStartDto";
import type { ProviderSummaryDto } from "./bindings/ProviderSummaryDto";
import type { RefreshModelsDto } from "./bindings/RefreshModelsDto";
import type { TestConnectionDto } from "./bindings/TestConnectionDto";
import type { TierRouteDto } from "./bindings/TierRouteDto";
import type { TierRouteEntryDto } from "./bindings/TierRouteEntryDto";
import type { EscalationDto } from "./bindings/EscalationDto";
import type { EvidenceDto } from "./bindings/EvidenceDto";
import type { HookDto } from "./bindings/HookDto";
import type { HookInputDto } from "./bindings/HookInputDto";
import type { HookRunDto } from "./bindings/HookRunDto";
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
import type { ReviewPolicyDto } from "./bindings/ReviewPolicyDto";
import type { ReviewRequestDto } from "./bindings/ReviewRequestDto";
import type { PolicyExceptionDto } from "./bindings/PolicyExceptionDto";
import type { TaskDiffDto } from "./bindings/TaskDiffDto";
import type { TaskDto } from "./bindings/TaskDto";
import type { TransitionDto } from "./bindings/TransitionDto";
import type { UsageInputDto } from "./bindings/UsageInputDto";
import type { UsageOutcomeDto } from "./bindings/UsageOutcomeDto";
import type { ValidationRunDto } from "./bindings/ValidationRunDto";
import type { VaultVerifyDto } from "./bindings/VaultVerifyDto";
import type { VerifyReportDto } from "./bindings/VerifyReportDto";
import type { WorkspaceDto } from "./bindings/WorkspaceDto";
import type { WorktreeStatusDto } from "./bindings/WorktreeStatusDto";

export type HubErrorShape = {
  code: string;
  message: string;
  retryable: boolean;
  findings?: unknown[];
};

/** Error returned by the Hub. Match on `code`, never on the message. */
export class HubError extends Error {
  readonly code: string;
  readonly retryable: boolean;
  readonly findings: unknown[];

  constructor(shape: HubErrorShape) {
    super(shape.message);
    this.name = "HubError";
    this.code = shape.code;
    this.retryable = shape.retryable;
    this.findings = Array.isArray(shape.findings) ? shape.findings : [];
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
        findings: Array.isArray(shape.findings) ? shape.findings : [],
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

export type ProjectFileEntryDto = {
  rel_path: string;
  name: string;
  directory: string;
  size_bytes: number;
};

export type ProjectFileContentDto = {
  rel_path: string;
  size_bytes: number;
  line_count: number;
  is_binary: boolean;
  content: string;
};

export type SettingsScope = "computer" | "workspace" | "project";
export type AgentTier = "worker" | "specialist" | "reviewer" | "leader";
export type EscalationAction =
  | "reset_counter"
  | "reassign"
  | "amend_feedback"
  | "cancel_hold"
  | "send_back_with_guidance"
  | "request_human";
export type ReviewScope = "workspace" | "project" | "stage" | "phase" | "task";
export type RouteScope = "workspace" | "project";
export type ProviderTierRole =
  | "leader"
  | "reviewer"
  | "specialist"
  | "worker"
  | "browser_subagent"
  | "memory_extractor";
export type HookScope = "global" | "plan" | "project" | "stage" | "phase" | "task";
export type ConversationKind = "group_chat" | "side_question" | "direct";
export type MemoryScope = "project" | "workspace" | "global";
export type MemoryKind =
  | "lesson"
  | "fix"
  | "failure_pattern"
  | "verified_solution"
  | "risk"
  | "architectural_decision"
  | "compliance_note"
  | "policy_exception";
export type TerminalShell = "pwsh" | "powershell" | "cmd" | "bash" | "bun";
export type TerminalOutputEvent = {
  run_id: string;
  stream: "stdout" | "stderr" | string;
  text: string;
  done: boolean;
  exit_code: number | null;
  duration_ms: number | null;
  killed: boolean;
  timed_out: boolean;
};

export type RepoFileStatusDto = {
  path: string;
  file_name: string;
  directory: string;
  status: string;
  staged: boolean;
  unstaged: boolean;
  additions: number;
  deletions: number;
  is_binary: boolean;
};

export type RepoStatusDto = {
  branch: string;
  upstream: string | null;
  repo_path: string;
  scope: string;
  clean: boolean;
  total_additions: number;
  total_deletions: number;
  files: RepoFileStatusDto[];
};

export type RepoFileDiffDto = {
  path: string;
  status: string;
  diff: string;
  truncated: boolean;
  is_binary: boolean;
};

export type RepoBranchesDto = {
  current: string;
  branches: string[];
};

export type RepoCommitOutcomeDto = {
  commit_sha: string;
  branch: string;
  message: string;
};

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
  projectCurrentBranch: (repoPath: string) =>
    call<string>("project_current_branch", { repoPath }),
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
  projectDelete: (projectId: string) =>
    call<void>("project_delete", { projectId }),
  projectResume: (projectId: string) =>
    call<void>("project_resume", { projectId }),
  projectPause: (projectId: string, reason?: string) =>
    call<ProjectDto>("project_pause", {
      projectId,
      reason: reason ?? null,
    }),
  projectReveal: (projectId: string) =>
    call<void>("project_reveal", { projectId }),
  projectFilesList: (projectId: string) =>
    call<ProjectFileEntryDto[]>("project_files_list", { projectId }),
  projectFileRead: (projectId: string, relPath: string) =>
    call<ProjectFileContentDto>("project_file_read", { projectId, relPath }),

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
  gitRepoStatus: (projectId: string, scope: "uncommitted" | "branch" | "last-commit" | "staged" = "uncommitted") =>
    call<RepoStatusDto>("git_repo_status", { projectId, scope }),
  gitRepoFileDiff: (
    projectId: string,
    path: string,
    scope: "uncommitted" | "branch" | "last-commit" | "staged" = "uncommitted",
  ) => call<RepoFileDiffDto>("git_repo_file_diff", { projectId, path, scope }),
  gitRepoBranches: (projectId: string) =>
    call<RepoBranchesDto>("git_repo_branches", { projectId }),
  gitRepoCheckout: (projectId: string, branch: string) =>
    call<RepoBranchesDto>("git_repo_checkout", { projectId, branch }),
  gitRepoCommit: (projectId: string, message: string, paths?: string[]) =>
    call<RepoCommitOutcomeDto>("git_repo_commit", {
      projectId,
      message,
      paths: paths && paths.length > 0 ? paths : null,
    }),
  taskGuidance: (taskId: string) =>
    call<Record<string, unknown>[]>("task_guidance", { taskId }),

  // Phase 3: hooks, validation, review policy, vault ----------------------
  hooksList: () => call<HookDto[]>("hooks_list"),
  hookCreate: (input: HookInputDto) =>
    call<HookDto>("hook_create", { input }),
  hookUpdate: (id: string, input: HookInputDto) =>
    call<HookDto>("hook_update", { id, input }),
  hookToggle: (id: string, enabled: boolean) =>
    call<HookDto>("hook_toggle", { id, enabled }),
  hookRuleSchema: (ruleType: string) =>
    call<Record<string, unknown>>("hook_rule_schema", { ruleType }),
  hookWaive: (
    hookId: string,
    request: {
      taskId?: string;
      scope?: string;
      scopeRef?: string;
      reason: string;
    },
  ) =>
    call<PolicyExceptionDto>("hook_waive", {
      hookId,
      taskId: request.taskId ?? null,
      scope: request.scope ?? null,
      scopeRef: request.scopeRef ?? null,
      reason: request.reason,
    }),
  hookRuns: (taskId: string) =>
    call<HookRunDto[]>("hook_runs", { taskId }),
  validationRuns: (taskId: string) =>
    call<ValidationRunDto[]>("validation_runs", { taskId }),
  reviewPolicyGet: (scope: ReviewScope, scopeRef: string) =>
    call<ReviewPolicyDto>("review_policy_get", { scope, scopeRef }),
  reviewPolicySet: (
    scope: ReviewScope,
    scopeRef: string,
    policy: ReviewPolicyDto,
  ) =>
    call<ReviewPolicyDto>("review_policy_set", { scope, scopeRef, policy }),
  reviewPolicyEffective: (taskId: string) =>
    call<ReviewPolicyDto>("review_policy_effective", { taskId }),
  reviewReassign: (taskId: string, toAgentId?: string) =>
    call<ReviewPolicyDto>("review_reassign", {
      taskId,
      toAgentId: toAgentId ?? null,
    }),
  reviewPin: (taskId: string, agentId?: string) =>
    call<ReviewPolicyDto>("review_pin", {
      taskId,
      agentId: agentId ?? null,
    }),
  reviewHumanDecide: (
    taskId: string,
    approved: boolean,
    feedback: string | null,
    inspected: { id: string; checksum_sha256: string }[],
  ) =>
    call<TaskDto>("review_human_decide", {
      taskId,
      approved,
      feedback,
      inspected,
    }),
  reviewRequestsList: () =>
    call<ReviewRequestDto[]>("review_requests_list"),
  artifactsList: (taskId: string) =>
    call<ArtifactDto[]>("artifacts_list", { taskId }),
  evidenceArtifactRead: (artifactId: string) =>
    call<ArtifactContentDto>("evidence_artifact_read", { artifactId }),
  vaultVerify: () => call<VaultVerifyDto>("vault_verify"),
  evidenceExport: (artifactId: string, path: string) =>
    call<string>("evidence_export", { artifactId, path }),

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

  // Phase 4: providers, models & tier routing -----------------------------
  providerList: (workspaceId: string) =>
    call<ProviderSummaryDto[]>("provider_list", { workspaceId }),
  providerSetApiKey: (
    workspaceId: string,
    providerId: string,
    apiKey: string,
    label?: string,
  ) =>
    call<ProviderSummaryDto>("provider_set_api_key", {
      workspaceId,
      providerId,
      apiKey,
      label: label ?? null,
    }),
  providerOauthStart: (workspaceId: string, providerId: string) =>
    call<OAuthStartDto>("provider_oauth_start", { workspaceId, providerId }),
  providerOauthComplete: (sessionId: string, manualCode?: string) =>
    call<ProviderSummaryDto>("provider_oauth_complete", {
      sessionId,
      manualCode: manualCode ?? null,
    }),
  providerOauthCancel: (sessionId: string) =>
    call<void>("provider_oauth_cancel", { sessionId }),
  providerCliDetect: () => call<CliHintDto[]>("provider_cli_detect"),
  providerCliImport: (workspaceId: string, providerId: string) =>
    call<ProviderSummaryDto>("provider_cli_import", { workspaceId, providerId }),
  providerDisconnect: (workspaceId: string, providerId: string) =>
    call<ProviderSummaryDto>("provider_disconnect", { workspaceId, providerId }),
  providerCustomUpsert: (
    workspaceId: string,
    input: CustomProviderInputDto,
  ) =>
    call<ProviderSummaryDto>("provider_custom_upsert", { workspaceId, input }),
  providerCustomDelete: (workspaceId: string, providerId: string) =>
    call<void>("provider_custom_delete", { workspaceId, providerId }),
  providerTestConnection: (workspaceId: string, providerId: string) =>
    call<TestConnectionDto>("provider_test_connection", { workspaceId, providerId }),
  providerRefreshModels: (workspaceId: string, providerId: string) =>
    call<RefreshModelsDto>("provider_refresh_models", { workspaceId, providerId }),
  tierRouteList: (scope: RouteScope, scopeRef: string) =>
    call<TierRouteDto[]>("tier_route_list", { scope, scopeRef }),
  tierRouteSet: (
    scope: RouteScope,
    scopeRef: string,
    role: ProviderTierRole,
    chain: TierRouteEntryDto[],
  ) =>
    call<TierRouteDto[]>("tier_route_set", {
      scope,
      scopeRef,
      role,
      chain,
    }),

  // Phase 4 Track B: conversations, memory, terminal ----------------------
  conversationList: (projectId: string) =>
    call<ConversationDto[]>("conversation_list", { projectId }),
  conversationCreate: (
    projectId: string,
    kind: ConversationKind,
    title?: string,
    taskId?: string,
  ) =>
    call<ConversationDto>("conversation_create", {
      projectId,
      kind,
      title: title ?? null,
      taskId: taskId ?? null,
    }),
  conversationRename: (conversationId: string, title: string) =>
    call<ConversationDto>("conversation_rename", { conversationId, title }),
  conversationArchive: (conversationId: string) =>
    call<ConversationDto>("conversation_archive", { conversationId }),
  conversationFork: (conversationId: string, title?: string) =>
    call<ConversationDto>("conversation_fork", {
      conversationId,
      title: title ?? null,
    }),
  conversationDelete: (conversationId: string) =>
    call<void>("conversation_delete", { conversationId }),
  conversationMessages: (conversationId: string) =>
    call<MessageDto[]>("conversation_messages", { conversationId }),
  chatSend: (
    conversationId: string,
    body: string,
    options: {
      targetAgentId?: string;
      providerId?: string;
      modelId?: string;
    } = {},
  ) =>
    call<ChatSendDto>("chat_send", {
      conversationId,
      body,
      targetAgentId: options.targetAgentId ?? null,
      providerId: options.providerId ?? null,
      modelId: options.modelId ?? null,
    }),
  chatSideQuestionPromote: (conversationId: string, messageId: string) =>
    call<MessageDto>("chat_side_question_promote", {
      conversationId,
      messageId,
    }),
  memoryList: (
    filter: {
      workspaceId?: string;
      projectId?: string;
      scope?: MemoryScope;
      kind?: MemoryKind;
    } = {},
  ) =>
    call<MemoryDto[]>("memory_list", {
      workspaceId: filter.workspaceId ?? null,
      projectId: filter.projectId ?? null,
      scope: filter.scope ?? null,
      kind: filter.kind ?? null,
    }),
  memorySearch: (
    query: string,
    filter: {
      workspaceId?: string;
      projectId?: string;
      scope?: MemoryScope;
      kind?: MemoryKind;
      limit?: number;
    } = {},
  ) =>
    call<MemoryDto[]>("memory_search", {
      query,
      workspaceId: filter.workspaceId ?? null,
      projectId: filter.projectId ?? null,
      scope: filter.scope ?? null,
      kind: filter.kind ?? null,
      limit: filter.limit ?? null,
    }),
  memoryCreate: (input: MemoryInputDto) =>
    call<MemoryDto>("memory_create", { input }),
  memoryUpvote: (memoryId: string) =>
    call<MemoryDto>("memory_upvote", { memoryId }),
  memoryPromote: (memoryId: string) =>
    call<MemoryDto>("memory_promote", { memoryId }),
  memoryDelete: (memoryId: string) =>
    call<void>("memory_delete", { memoryId }),
  terminalRun: (projectId: string, shell: TerminalShell, command: string) =>
    call<TerminalRunDto>("terminal_run", { projectId, shell, command }),
  terminalKill: (runId: string) =>
    call<boolean>("terminal_kill", { runId }),

  // Phase 4 Track C: System Canvas ----------------------------------------
  canvasGraphLoad: (projectId: string, graphKind: "blueprint" | "live") =>
    call<GraphSceneDto>("canvas_graph_load", { projectId, graphKind }),
  canvasNodeUpsert: (
    projectId: string,
    graphKind: "blueprint" | "live",
    node: Record<string, unknown>,
  ) => call<GraphNodeDto>("canvas_node_upsert", { projectId, graphKind, node }),
  canvasNodeDelete: (projectId: string, graphKind: "blueprint" | "live", nodeId: string) =>
    call<void>("canvas_node_delete", { projectId, graphKind, nodeId }),
  canvasNodeMoveBatch: (
    projectId: string,
    graphKind: "blueprint" | "live",
    moves: Array<{ id: string; x: number; y: number; w?: number; h?: number; pinned?: boolean }>,
    pin = true,
  ) => call<GraphNodeDto[]>("canvas_node_move_batch", { projectId, graphKind, moves, pin }),
  canvasNodeUnpin: (projectId: string, graphKind: "blueprint" | "live", nodeId: string) =>
    call<GraphNodeDto>("canvas_node_unpin", { projectId, graphKind, nodeId }),
  canvasEdgeUpsert: (
    projectId: string,
    graphKind: "blueprint" | "live",
    edge: Record<string, unknown>,
  ) => call<GraphEdgeDto>("canvas_edge_upsert", { projectId, graphKind, edge }),
  canvasEdgeDelete: (projectId: string, graphKind: "blueprint" | "live", edgeId: string) =>
    call<void>("canvas_edge_delete", { projectId, graphKind, edgeId }),
  canvasEdgeSetWaypoints: (
    projectId: string,
    graphKind: "blueprint" | "live",
    edgeId: string,
    waypoints: Array<{ x: number; y: number }> | null,
  ) =>
    call<GraphEdgeDto>("canvas_edge_set_waypoints", {
      projectId,
      graphKind,
      edgeId,
      waypoints,
    }),
  canvasAutoLayout: (
    projectId: string,
    graphKind: "blueprint" | "live",
    respectPins: boolean,
  ) => call<GraphNodeDto[]>("canvas_auto_layout", { projectId, graphKind, respectPins }),
  canvasPathTrace: (
    projectId: string,
    graphKind: "blueprint" | "live",
    startNodeId: string,
    direction: "downstream" | "upstream" | "both",
  ) =>
    call<PathTraceDto>("canvas_path_trace", {
      projectId,
      graphKind,
      startNodeId,
      direction,
    }),
  canvasPlanLockSnapshot: (projectId: string) =>
    call<string>("canvas_plan_lock_snapshot", { projectId }),
  canvasChangeOrderPropose: (
    projectId: string,
    rationale: string,
    proposal: Record<string, unknown>,
  ) => call<unknown>("canvas_change_order_propose", { projectId, rationale, proposal }),
  canvasChangeOrderApply: (proposalId: string, approved: boolean, reason?: string) =>
    call<unknown>("canvas_change_order_apply", {
      proposalId,
      approved,
      reason: reason ?? null,
    }),
  canvasIconSearch: (query: string, category?: string, allowOnline = true) =>
    call<IconDto[]>("canvas_icon_search", {
      query,
      category: category ?? null,
      allowOnline,
    }),
  canvasIconFetch: (library: string, name: string) =>
    call<IconDto>("canvas_icon_fetch", { library, name }),
  canvasIconUpload: (name: string, svgText: string) =>
    call<IconDto>("canvas_icon_upload", { name, svgText }),

  // In-App Browser & Agentic Browser-Use (Track D) ------------------------
  browserRuntimeDetect: () => call<BrowserRuntimeDto[]>("browser_runtime_detect"),
  browserSessionList: (workspaceId?: string) =>
    call<BrowserSessionDto[]>("browser_session_list", {
      workspaceId: workspaceId ?? null,
    }),
  browserSessionOpen: (options: {
    workspaceId?: string;
    projectId?: string;
    taskId?: string;
    viewport?: "desktop" | "tablet" | "mobile";
    attachDebugPort?: number;
  } = {}) =>
    call<BrowserSessionDto>("browser_session_open", {
      workspaceId: options.workspaceId ?? null,
      projectId: options.projectId ?? null,
      taskId: options.taskId ?? null,
      viewport: options.viewport ?? "desktop",
      attachDebugPort: options.attachDebugPort ?? null,
    }),
  browserSessionNavigate: (sessionId: string, url: string) =>
    call<BrowserNavigateDto>("browser_session_navigate", { sessionId, url }),
  browserSessionSnapshot: (
    sessionId: string,
    options: { maxNodes?: number; scopeRef?: string; includeSomScreenshot?: boolean } = {},
  ) =>
    call<BrowserSnapshotDto>("browser_session_snapshot", {
      sessionId,
      maxNodes: options.maxNodes ?? null,
      scopeRef: options.scopeRef ?? null,
      includeSomScreenshot: options.includeSomScreenshot ?? false,
    }),
  browserSessionAct: (sessionId: string, action: Record<string, unknown>) =>
    call<Record<string, unknown>>("browser_session_act", { sessionId, action }),
  browserSessionScreenshot: (
    sessionId: string,
    options: {
      fullPage?: boolean;
      label?: string;
      includeSom?: boolean;
      attachToTaskId?: string;
      fencingToken?: number;
    } = {},
  ) =>
    call<BrowserScreenshotDto>("browser_session_screenshot", {
      sessionId,
      fullPage: options.fullPage ?? false,
      label: options.label ?? null,
      includeSom: options.includeSom ?? false,
      attachToTaskId: options.attachToTaskId ?? null,
      fencingToken: options.fencingToken ?? null,
    }),
  browserSessionDiagnostics: (
    sessionId: string,
    options: { consoleLevels?: string[]; failedNetworkOnly?: boolean; clear?: boolean } = {},
  ) =>
    call<BrowserDiagnosticsDto>("browser_session_diagnostics", {
      sessionId,
      consoleLevels: options.consoleLevels ?? null,
      failedNetworkOnly: options.failedNetworkOnly ?? false,
      clear: options.clear ?? false,
    }),
  browserSessionTakeover: (sessionId: string, active: boolean) =>
    call<BrowserSessionDto>("browser_session_takeover", { sessionId, active }),
  browserSessionHumanInput: (sessionId: string, event: Record<string, unknown>) =>
    call<void>("browser_session_human_input", { sessionId, event }),
  browserSessionPopout: (sessionId: string) =>
    call<string>("browser_session_popout", { sessionId }),
  browserSessionClose: (sessionId: string) =>
    call<void>("browser_session_close", { sessionId }),
  browserSessionStageUpload: (sessionId: string, filename: string, dataBase64: string) =>
    call<string>("browser_session_stage_upload", { sessionId, filename, dataBase64 }),
  browserKeyframesList: (sessionId: string) =>
    call<BrowserKeyframeDto[]>("browser_keyframes_list", { sessionId }),
  browserPermissionPending: () =>
    call<BrowserPermissionRequestDto[]>("browser_permission_pending"),
  browserPermissionRespond: (
    requestId: string,
    decision: "allow_once" | "allow_session" | "allow_always" | "deny",
    note?: string,
  ) =>
    call<BrowserPermissionRequestDto>("browser_permission_respond", {
      requestId,
      decision,
      note: note ?? null,
    }),
  browserRulesList: (scope?: "global" | "workspace" | "project", scopeRef?: string) =>
    call<BrowserRuleDto[]>("browser_rules_list", {
      scope: scope ?? null,
      scopeRef: scopeRef ?? null,
    }),
  browserRulesUpsert: (input: {
    scope: "global" | "workspace" | "project";
    scopeRef: string;
    actionKind: "read_url" | "execute_url" | "download_url";
    originGlob: string;
    effect: "allow" | "ask" | "deny";
  }) =>
    call<BrowserRuleDto>("browser_rules_upsert", {
      scope: input.scope,
      scopeRef: input.scopeRef,
      actionKind: input.actionKind,
      originGlob: input.originGlob,
      effect: input.effect,
    }),
  browserRulesDelete: (id: string) => call<void>("browser_rules_delete", { id }),
  browserHostFactsList: (options: { taskId?: string; sessionId?: string } = {}) =>
    call<BrowserHostFactsSummaryDto>("browser_host_facts_list", {
      taskId: options.taskId ?? null,
      sessionId: options.sessionId ?? null,
    }),
  projectDevPortsGet: (projectId: string) =>
    call<number[]>("project_dev_ports_get", { projectId }),
  projectDevPortsSet: (projectId: string, ports: number[]) =>
    call<number[]>("project_dev_ports_set", { projectId, ports }),
  browserAiWebSearch: (query: string, engine?: string, limit?: number) =>
    call<WebSearchResponseDto>("browser_ai_web_search", {
      query,
      engine: engine ?? null,
      limit: limit ?? null,
    }),
  browserAiReadPage: (url: string, maxChars?: number) =>
    call<ReadPageResponseDto>("browser_ai_read_page", {
      url,
      maxChars: maxChars ?? null,
    }),
  browserAiImageSearch: (query: string, source?: string, orientation?: string, limit?: number) =>
    call<ImageSearchResponseDto>("browser_ai_image_search", {
      query,
      source: source ?? null,
      orientation: orientation ?? null,
      limit: limit ?? null,
    }),
  browserAiCancel: () => call<void>("browser_ai_cancel"),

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
