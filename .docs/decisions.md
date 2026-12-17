# Decisions

Running log of minor implementation choices made while building Phases 1-2.
Each entry: date, decision, why. Security/data-integrity questions are escalated
to the owner instead of being decided here.

## P1-1 Workspace & crate scaffolding

- **Workspace root stays `src-tauri/`** with members `"."` and `"hub"`, resolver 3.
  The desktop shell crate keeps its name `hierarchy`; the Hub crate is
  `hierarchy-hub` (`src-tauri/hub`) and has no Tauri dependency so it can be
  tested headless.
- **Typed ids**: UUIDv7 newtypes (`WorkspaceId`, `ProjectId`, `TaskId`, ...) in
  `hub::ids`. UUIDv7 is time-sortable, which keeps audit/event ordering natural.
- **Time**: every component takes `hub::clock::Clock`. `SystemClock` is the only
  code that reads the OS clock; `FakeClock` drives tests deterministically.
- **Secrets**: sensitive values travel as `security::Secret<T>`, which formats
  and serializes as `***`. Nothing logs raw secrets.
- **Logging**: `tracing` with a daily-rolling file `hierarchy.log` under
  `<app_data_dir>/logs/` plus a console layer in debug builds. `RUST_LOG`
  overrides the default `info` filter.
- **Error surface**: `HubError` serializes as `{ code, message, retryable }` with
  stable `code` strings; codes are append-only and never renamed.
