//! Settings commands (three scopes: computer / workspace / project).

use hierarchy_hub::Hub;
use hierarchy_hub::error::HubError;
use hierarchy_hub::settings::{self, Scope};
use serde_json::Value;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn settings_get(
    state: State<'_, Arc<Hub>>,
    scope: String,
    scope_id: Option<String>,
    key: String,
) -> Result<Option<Value>, HubError> {
    settings::get(&state, parse_scope(&scope)?, scope_id.as_deref(), &key)
}

#[tauri::command]
pub async fn settings_set(
    state: State<'_, Arc<Hub>>,
    scope: String,
    scope_id: Option<String>,
    key: String,
    value: Value,
) -> Result<(), HubError> {
    settings::set(
        &state,
        parse_scope(&scope)?,
        scope_id.as_deref(),
        &key,
        value,
    )
}

fn parse_scope(raw: &str) -> Result<Scope, HubError> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("scope".into()),
        message: format!("scope must be computer, workspace or project, got '{raw}'"),
    })
}
