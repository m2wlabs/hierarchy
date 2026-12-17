// Typed wrappers over the Hub's Tauri commands.
//
// Every command returns `Result<T, HubError>`; failures are thrown as
// `HubError` with the stable `code` from the backend.

import { invoke } from "@tauri-apps/api/core";

import type { AuditFilterDto } from "./bindings/AuditFilterDto";
import type { AuditPageDto } from "./bindings/AuditPageDto";
import type { IntegrityReportDto } from "./bindings/IntegrityReportDto";
import type { VerifyReportDto } from "./bindings/VerifyReportDto";
import type { WorkspaceDto } from "./bindings/WorkspaceDto";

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

  // Audit & diagnostics ---------------------------------------------------
  auditList: (filter: Partial<AuditFilterDto> = {}, limit = 100, offset = 0) =>
    call<AuditPageDto>("audit_list", { filter, limit, offset }),
  auditVerify: (fromSeq?: number, toSeq?: number) =>
    call<VerifyReportDto>("audit_verify", {
      fromSeq: fromSeq ?? null,
      toSeq: toSeq ?? null,
    }),
  dbIntegrityCheck: () => call<IntegrityReportDto>("db_integrity_check"),
};
