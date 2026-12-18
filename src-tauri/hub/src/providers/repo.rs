//! Persistence for provider configs, model cache and tier routes.

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::error::HubResult;

#[derive(Debug, Clone)]
pub struct ProviderConfigRow {
    pub id: String,
    pub workspace_id: String,
    pub kind: String,
    pub display_name: String,
    pub protocol: String,
    pub base_url: String,
    pub preset_id: Option<String>,
    pub headers_json: String,
    pub enabled: bool,
    pub local_only_safe: bool,
    pub last_health_at: Option<i64>,
    pub last_health_ok: Option<bool>,
    pub last_health_msg: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct ProviderModelRow {
    pub provider_id: String,
    pub model_id: String,
    pub label: String,
    pub protocol_override: Option<String>,
    pub api_base_url_override: Option<String>,
    pub context_window: i64,
    pub max_output_tokens: i64,
    pub supports_vision: bool,
    pub supports_reasoning: bool,
    pub reasoning_efforts_json: String,
    pub supports_prompt_cache: bool,
    pub source: String,
    pub discovered_at: i64,
}

#[derive(Debug, Clone)]
pub struct TierRouteRow {
    pub id: String,
    pub scope: String,
    pub scope_ref: String,
    pub role: String,
    pub priority: i64,
    pub provider_id: String,
    pub model_id: String,
    pub reasoning_effort: Option<String>,
    pub context_override: Option<i64>,
    pub allow_cross_provider: bool,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct NewTierRoute<'a> {
    pub provider_id: &'a str,
    pub model_id: &'a str,
    pub reasoning_effort: Option<&'a str>,
    pub context_override: Option<i64>,
    pub allow_cross_provider: bool,
}

const CONFIG_COLUMNS: &str = "id, workspace_id, kind, display_name, protocol, base_url, preset_id, \
     headers_json, enabled, local_only_safe, last_health_at, last_health_ok, last_health_msg, \
     created_at, updated_at";

const MODEL_COLUMNS: &str = "provider_id, model_id, label, protocol_override, api_base_url_override, \
     context_window, max_output_tokens, supports_vision, supports_reasoning, reasoning_efforts_json, \
     supports_prompt_cache, source, discovered_at";

const ROUTE_COLUMNS: &str = "id, scope, scope_ref, role, priority, provider_id, model_id, \
     reasoning_effort, context_override, allow_cross_provider, updated_at";

fn config_from_row(row: &Row<'_>) -> rusqlite::Result<ProviderConfigRow> {
    Ok(ProviderConfigRow {
        id: row.get(0)?,
        workspace_id: row.get(1)?,
        kind: row.get(2)?,
        display_name: row.get(3)?,
        protocol: row.get(4)?,
        base_url: row.get(5)?,
        preset_id: row.get(6)?,
        headers_json: row.get(7)?,
        enabled: row.get::<_, i64>(8)? != 0,
        local_only_safe: row.get::<_, i64>(9)? != 0,
        last_health_at: row.get(10)?,
        last_health_ok: row.get::<_, Option<i64>>(11)?.map(|v| v != 0),
        last_health_msg: row.get(12)?,
        created_at: row.get(13)?,
        updated_at: row.get(14)?,
    })
}

fn model_from_row(row: &Row<'_>) -> rusqlite::Result<ProviderModelRow> {
    Ok(ProviderModelRow {
        provider_id: row.get(0)?,
        model_id: row.get(1)?,
        label: row.get(2)?,
        protocol_override: row.get(3)?,
        api_base_url_override: row.get(4)?,
        context_window: row.get(5)?,
        max_output_tokens: row.get(6)?,
        supports_vision: row.get::<_, i64>(7)? != 0,
        supports_reasoning: row.get::<_, i64>(8)? != 0,
        reasoning_efforts_json: row.get(9)?,
        supports_prompt_cache: row.get::<_, i64>(10)? != 0,
        source: row.get(11)?,
        discovered_at: row.get(12)?,
    })
}

fn route_from_row(row: &Row<'_>) -> rusqlite::Result<TierRouteRow> {
    Ok(TierRouteRow {
        id: row.get(0)?,
        scope: row.get(1)?,
        scope_ref: row.get(2)?,
        role: row.get(3)?,
        priority: row.get(4)?,
        provider_id: row.get(5)?,
        model_id: row.get(6)?,
        reasoning_effort: row.get(7)?,
        context_override: row.get(8)?,
        allow_cross_provider: row.get::<_, i64>(9)? != 0,
        updated_at: row.get(10)?,
    })
}

pub fn get_config(conn: &Connection, provider_id: &str) -> HubResult<Option<ProviderConfigRow>> {
    let sql = format!("SELECT {CONFIG_COLUMNS} FROM provider_configs WHERE id = ?1");
    Ok(conn
        .query_row(&sql, [provider_id], config_from_row)
        .optional()?)
}

pub fn list_configs_for_workspace(
    conn: &Connection,
    workspace_id: &str,
) -> HubResult<Vec<ProviderConfigRow>> {
    let sql = format!(
        "SELECT {CONFIG_COLUMNS} FROM provider_configs WHERE workspace_id = ?1 ORDER BY id"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map([workspace_id], config_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn upsert_config(conn: &Connection, row: &ProviderConfigRow) -> HubResult<()> {
    conn.execute(
        "INSERT INTO provider_configs
            (id, workspace_id, kind, display_name, protocol, base_url, preset_id,
             headers_json, enabled, local_only_safe, last_health_at, last_health_ok,
             last_health_msg, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
         ON CONFLICT(id) DO UPDATE SET
            display_name = excluded.display_name,
            protocol = excluded.protocol,
            base_url = excluded.base_url,
            preset_id = excluded.preset_id,
            headers_json = excluded.headers_json,
            enabled = excluded.enabled,
            local_only_safe = excluded.local_only_safe,
            updated_at = excluded.updated_at",
        params![
            row.id,
            row.workspace_id,
            row.kind,
            row.display_name,
            row.protocol,
            row.base_url,
            row.preset_id,
            row.headers_json,
            i64::from(row.enabled),
            i64::from(row.local_only_safe),
            row.last_health_at,
            row.last_health_ok.map(i64::from),
            row.last_health_msg,
            row.created_at,
            row.updated_at,
        ],
    )?;
    Ok(())
}

/// Ensure a config row exists for a built-in or local provider (used to store
/// health/history). Returns the existing row untouched when present.
pub fn ensure_builtin_row(
    conn: &Connection,
    workspace_id: &str,
    provider_id: &str,
    now: i64,
) -> HubResult<Option<ProviderConfigRow>> {
    if let Some(row) = get_config(conn, provider_id)? {
        return Ok(Some(row));
    }
    let Some(provider) = super::catalog::lookup_builtin(provider_id) else {
        return Ok(None);
    };
    let row = ProviderConfigRow {
        id: provider.id.to_string(),
        workspace_id: workspace_id.to_string(),
        kind: if provider.local_only_safe {
            "local".into()
        } else {
            "builtin_override".into()
        },
        display_name: provider.display_name.to_string(),
        protocol: provider.protocol.as_str().to_string(),
        base_url: provider.base_url.to_string(),
        preset_id: None,
        headers_json: "{}".into(),
        enabled: true,
        local_only_safe: provider.local_only_safe,
        last_health_at: None,
        last_health_ok: None,
        last_health_msg: None,
        created_at: now,
        updated_at: now,
    };
    upsert_config(conn, &row)?;
    Ok(Some(row))
}

pub fn update_health(
    conn: &Connection,
    workspace_id: &str,
    provider_id: &str,
    ok: bool,
    message: Option<&str>,
    now: i64,
) -> HubResult<()> {
    ensure_builtin_row(conn, workspace_id, provider_id, now)?;
    conn.execute(
        "UPDATE provider_configs
         SET last_health_at = ?2, last_health_ok = ?3, last_health_msg = ?4, updated_at = ?2
         WHERE id = ?1",
        params![provider_id, now, i64::from(ok), message],
    )?;
    Ok(())
}

pub fn delete_config(conn: &Connection, provider_id: &str) -> HubResult<()> {
    conn.execute("DELETE FROM provider_configs WHERE id = ?1", [provider_id])?;
    Ok(())
}

pub fn list_models(conn: &Connection, provider_id: &str) -> HubResult<Vec<ProviderModelRow>> {
    let sql = format!(
        "SELECT {MODEL_COLUMNS} FROM provider_models WHERE provider_id = ?1 ORDER BY model_id"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map([provider_id], model_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn get_model(
    conn: &Connection,
    provider_id: &str,
    model_id: &str,
) -> HubResult<Option<ProviderModelRow>> {
    let sql = format!(
        "SELECT {MODEL_COLUMNS} FROM provider_models WHERE provider_id = ?1 AND model_id = ?2"
    );
    Ok(conn
        .query_row(&sql, params![provider_id, model_id], model_from_row)
        .optional()?)
}

pub fn upsert_model(conn: &Connection, row: &ProviderModelRow) -> HubResult<()> {
    conn.execute(
        "INSERT INTO provider_models
            (provider_id, model_id, label, protocol_override, api_base_url_override,
             context_window, max_output_tokens, supports_vision, supports_reasoning,
             reasoning_efforts_json, supports_prompt_cache, source, discovered_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
         ON CONFLICT(provider_id, model_id) DO UPDATE SET
            label = excluded.label,
            protocol_override = excluded.protocol_override,
            api_base_url_override = excluded.api_base_url_override,
            context_window = excluded.context_window,
            max_output_tokens = excluded.max_output_tokens,
            supports_vision = excluded.supports_vision,
            supports_reasoning = excluded.supports_reasoning,
            reasoning_efforts_json = excluded.reasoning_efforts_json,
            supports_prompt_cache = excluded.supports_prompt_cache,
            source = excluded.source,
            discovered_at = excluded.discovered_at",
        params![
            row.provider_id,
            row.model_id,
            row.label,
            row.protocol_override,
            row.api_base_url_override,
            row.context_window,
            row.max_output_tokens,
            i64::from(row.supports_vision),
            i64::from(row.supports_reasoning),
            row.reasoning_efforts_json,
            i64::from(row.supports_prompt_cache),
            row.source,
            row.discovered_at,
        ],
    )?;
    Ok(())
}

/// Replace every model row of `source` for a provider. Returns
/// `(added, updated, total)`.
pub fn replace_models_by_source(
    conn: &Connection,
    provider_id: &str,
    source: &str,
    rows: &[ProviderModelRow],
) -> HubResult<(usize, usize, usize)> {
    let existing: Vec<String> = {
        let mut stmt =
            conn.prepare("SELECT model_id FROM provider_models WHERE provider_id = ?1")?;
        stmt.query_map([provider_id], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()?
    };
    conn.execute(
        "DELETE FROM provider_models WHERE provider_id = ?1 AND source = ?2",
        params![provider_id, source],
    )?;
    let mut added = 0usize;
    let mut updated = 0usize;
    for row in rows {
        if existing.iter().any(|id| id == &row.model_id) {
            updated += 1;
        } else {
            added += 1;
        }
        upsert_model(conn, row)?;
    }
    let total: i64 = conn.query_row(
        "SELECT count(*) FROM provider_models WHERE provider_id = ?1",
        [provider_id],
        |row| row.get(0),
    )?;
    Ok((added, updated, total as usize))
}

pub fn delete_models(conn: &Connection, provider_id: &str) -> HubResult<()> {
    conn.execute(
        "DELETE FROM provider_models WHERE provider_id = ?1",
        [provider_id],
    )?;
    Ok(())
}

pub fn delete_routes_for_provider(conn: &Connection, provider_id: &str) -> HubResult<()> {
    conn.execute(
        "DELETE FROM tier_routes WHERE provider_id = ?1",
        [provider_id],
    )?;
    Ok(())
}

pub fn list_routes(
    conn: &Connection,
    scope: &str,
    scope_ref: &str,
) -> HubResult<Vec<TierRouteRow>> {
    let sql = format!(
        "SELECT {ROUTE_COLUMNS} FROM tier_routes
         WHERE scope = ?1 AND scope_ref = ?2 ORDER BY role, priority"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map(params![scope, scope_ref], route_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn list_role_routes(
    conn: &Connection,
    scope: &str,
    scope_ref: &str,
    role: &str,
) -> HubResult<Vec<TierRouteRow>> {
    let sql = format!(
        "SELECT {ROUTE_COLUMNS} FROM tier_routes
         WHERE scope = ?1 AND scope_ref = ?2 AND role = ?3 ORDER BY priority"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map(params![scope, scope_ref, role], route_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Replace the full ordered chain for `(scope, scope_ref, role)`.
pub fn replace_role_routes(
    conn: &Connection,
    scope: &str,
    scope_ref: &str,
    role: &str,
    chain: &[NewTierRoute<'_>],
    now: i64,
) -> HubResult<Vec<TierRouteRow>> {
    conn.execute(
        "DELETE FROM tier_routes WHERE scope = ?1 AND scope_ref = ?2 AND role = ?3",
        params![scope, scope_ref, role],
    )?;
    for (priority, entry) in chain.iter().enumerate() {
        conn.execute(
            "INSERT INTO tier_routes
                (id, scope, scope_ref, role, priority, provider_id, model_id,
                 reasoning_effort, context_override, allow_cross_provider, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                format!("tr-{}", uuid::Uuid::now_v7()),
                scope,
                scope_ref,
                role,
                priority as i64,
                entry.provider_id,
                entry.model_id,
                entry.reasoning_effort,
                entry.context_override,
                i64::from(entry.allow_cross_provider),
                now,
            ],
        )?;
    }
    list_role_routes(conn, scope, scope_ref, role)
}
