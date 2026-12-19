//! Regenerate the checked-in TypeScript bindings:
//!   bun run hub:bindings
//! (or: cargo test -p hierarchy --test export_bindings)

use hierarchy_lib::commands::WorkspaceDto;
use hierarchy_lib::commands::agents::{AgentDto, IssuedTokenDto};
use hierarchy_lib::commands::audit::{
    AuditFilterDto, AuditPageDto, AuditRecordDto, VerifyReportDto,
};
use hierarchy_lib::commands::browser::{
    AxElementRefDto, BrowserConsoleEntryDto, BrowserDiagnosticsDto, BrowserHostFactDto,
    BrowserHostFactsSummaryDto, BrowserKeyframeDto, BrowserNavigateDto, BrowserNetworkEntryDto,
    BrowserPermissionRequestDto, BrowserRuleDto, BrowserRuntimeDto, BrowserScreenshotDto,
    BrowserSessionDto, BrowserSnapshotDto, ElementRectDto, ImageSearchHitDto,
    ImageSearchResponseDto, ReadPageResponseDto, ScreencastFrameDto, WebSearchHitDto,
    WebSearchResponseDto,
};
use hierarchy_lib::commands::canvas::{
    GraphEdgeDto, GraphNodeDto, GraphSceneDto, GraphViolationDto, IconDto, PathTraceDto,
    TraceDiagnosticDto,
};
use hierarchy_lib::commands::chat::{
    ChatSendDto, ConversationDto, MemoryDto, MemoryInputDto, MessageDto, TerminalRunDto,
};
use hierarchy_lib::commands::cost::{
    BudgetAlertDto, BudgetDto, BudgetEnforcementErrorDto, BudgetInputDto, BudgetUsageDto,
    PriceRowDto, UsageInputDto, UsageOutcomeDto,
};
use hierarchy_lib::commands::mcp::McpStatusDto;
use hierarchy_lib::commands::phase3::{
    ArtifactContentDto, ArtifactDto, HookDto, HookInputDto, HookRunDto, InspectedEvidenceDto,
    PolicyExceptionDto, ReviewPolicyDto, ReviewRequestDto, ValidationRunDto, VaultVerifyDto,
};
use hierarchy_lib::commands::plan::{
    AdvanceReportDto, ImportedPlanDto, PhaseTreeDto, PlanTreeDto, PlanVersionDto, StageTreeDto,
};
use hierarchy_lib::commands::project::ProjectDto;
use hierarchy_lib::commands::providers::{
    CliHintDto, CustomProviderInputDto, ManualModelInputDto, OAuthStartDto, ProviderModelDto,
    ProviderPresetDto, ProviderSummaryDto, RefreshModelsDto, TestConnectionDto, TierRouteDto,
    TierRouteEntryDto,
};
use hierarchy_lib::commands::system::{IntegrityReportDto, RecoveryReportDto};
use hierarchy_lib::commands::task::{
    EscalationDto, EvidenceDto, LeaseDto, MergeOutcomeDto, TaskDiffDto, TaskDto, TransitionDto,
    WorktreeStatusDto,
};
use ts_rs::{Config, TS};

#[test]
fn export_bindings() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../lib/hub/bindings");
    std::fs::create_dir_all(&out).unwrap();
    // i64 fields are timestamps and micro-USD, both far below 2^53: emit
    // JS numbers instead of bigint.
    let cfg = Config::new().with_out_dir(&out).with_large_int("number");

    WorkspaceDto::export_all(&cfg).unwrap();
    AuditRecordDto::export_all(&cfg).unwrap();
    AuditFilterDto::export_all(&cfg).unwrap();
    AuditPageDto::export_all(&cfg).unwrap();
    VerifyReportDto::export_all(&cfg).unwrap();
    IntegrityReportDto::export_all(&cfg).unwrap();
    RecoveryReportDto::export_all(&cfg).unwrap();
    ProjectDto::export_all(&cfg).unwrap();
    PlanVersionDto::export_all(&cfg).unwrap();
    ImportedPlanDto::export_all(&cfg).unwrap();
    PlanTreeDto::export_all(&cfg).unwrap();
    StageTreeDto::export_all(&cfg).unwrap();
    PhaseTreeDto::export_all(&cfg).unwrap();
    AdvanceReportDto::export_all(&cfg).unwrap();
    TaskDto::export_all(&cfg).unwrap();
    TransitionDto::export_all(&cfg).unwrap();
    LeaseDto::export_all(&cfg).unwrap();
    EvidenceDto::export_all(&cfg).unwrap();
    EscalationDto::export_all(&cfg).unwrap();
    TaskDiffDto::export_all(&cfg).unwrap();
    WorktreeStatusDto::export_all(&cfg).unwrap();
    MergeOutcomeDto::export_all(&cfg).unwrap();
    BudgetDto::export_all(&cfg).unwrap();
    BudgetInputDto::export_all(&cfg).unwrap();
    BudgetAlertDto::export_all(&cfg).unwrap();
    BudgetEnforcementErrorDto::export_all(&cfg).unwrap();
    BudgetUsageDto::export_all(&cfg).unwrap();
    PriceRowDto::export_all(&cfg).unwrap();
    UsageInputDto::export_all(&cfg).unwrap();
    UsageOutcomeDto::export_all(&cfg).unwrap();
    AgentDto::export_all(&cfg).unwrap();
    IssuedTokenDto::export_all(&cfg).unwrap();
    McpStatusDto::export_all(&cfg).unwrap();
    HookDto::export_all(&cfg).unwrap();
    HookInputDto::export_all(&cfg).unwrap();
    HookRunDto::export_all(&cfg).unwrap();
    PolicyExceptionDto::export_all(&cfg).unwrap();
    ValidationRunDto::export_all(&cfg).unwrap();
    ArtifactDto::export_all(&cfg).unwrap();
    ArtifactContentDto::export_all(&cfg).unwrap();
    VaultVerifyDto::export_all(&cfg).unwrap();
    ReviewPolicyDto::export_all(&cfg).unwrap();
    ReviewRequestDto::export_all(&cfg).unwrap();
    InspectedEvidenceDto::export_all(&cfg).unwrap();
    ProviderPresetDto::export_all(&cfg).unwrap();
    ProviderModelDto::export_all(&cfg).unwrap();
    ProviderSummaryDto::export_all(&cfg).unwrap();
    OAuthStartDto::export_all(&cfg).unwrap();
    CliHintDto::export_all(&cfg).unwrap();
    ManualModelInputDto::export_all(&cfg).unwrap();
    CustomProviderInputDto::export_all(&cfg).unwrap();
    TestConnectionDto::export_all(&cfg).unwrap();
    RefreshModelsDto::export_all(&cfg).unwrap();
    TierRouteDto::export_all(&cfg).unwrap();
    TierRouteEntryDto::export_all(&cfg).unwrap();
    ConversationDto::export_all(&cfg).unwrap();
    MessageDto::export_all(&cfg).unwrap();
    ChatSendDto::export_all(&cfg).unwrap();
    MemoryDto::export_all(&cfg).unwrap();
    MemoryInputDto::export_all(&cfg).unwrap();
    TerminalRunDto::export_all(&cfg).unwrap();
    GraphNodeDto::export_all(&cfg).unwrap();
    GraphEdgeDto::export_all(&cfg).unwrap();
    GraphViolationDto::export_all(&cfg).unwrap();
    GraphSceneDto::export_all(&cfg).unwrap();
    TraceDiagnosticDto::export_all(&cfg).unwrap();
    PathTraceDto::export_all(&cfg).unwrap();
    IconDto::export_all(&cfg).unwrap();
    BrowserRuntimeDto::export_all(&cfg).unwrap();
    BrowserSessionDto::export_all(&cfg).unwrap();
    BrowserNavigateDto::export_all(&cfg).unwrap();
    ElementRectDto::export_all(&cfg).unwrap();
    AxElementRefDto::export_all(&cfg).unwrap();
    BrowserSnapshotDto::export_all(&cfg).unwrap();
    BrowserScreenshotDto::export_all(&cfg).unwrap();
    BrowserConsoleEntryDto::export_all(&cfg).unwrap();
    BrowserNetworkEntryDto::export_all(&cfg).unwrap();
    BrowserDiagnosticsDto::export_all(&cfg).unwrap();
    ScreencastFrameDto::export_all(&cfg).unwrap();
    BrowserKeyframeDto::export_all(&cfg).unwrap();
    BrowserRuleDto::export_all(&cfg).unwrap();
    BrowserPermissionRequestDto::export_all(&cfg).unwrap();
    BrowserHostFactDto::export_all(&cfg).unwrap();
    BrowserHostFactsSummaryDto::export_all(&cfg).unwrap();
    WebSearchHitDto::export_all(&cfg).unwrap();
    WebSearchResponseDto::export_all(&cfg).unwrap();
    ReadPageResponseDto::export_all(&cfg).unwrap();
    ImageSearchHitDto::export_all(&cfg).unwrap();
    ImageSearchResponseDto::export_all(&cfg).unwrap();
}
