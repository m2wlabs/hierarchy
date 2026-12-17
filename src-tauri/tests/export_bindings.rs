//! Regenerate the checked-in TypeScript bindings:
//!   bun run hub:bindings
//! (or: cargo test -p hierarchy --test export_bindings)

use hierarchy_lib::commands::WorkspaceDto;
use hierarchy_lib::commands::audit::{
    AuditFilterDto, AuditPageDto, AuditRecordDto, VerifyReportDto,
};
use hierarchy_lib::commands::system::IntegrityReportDto;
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
}
