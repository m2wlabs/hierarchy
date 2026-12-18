//! Hybrid architecture icon catalog: offline core pack, SQLite cache, strict
//! custom SVG sanitizer, and deterministic search ranking.

use regex::Regex;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::Hub;
use crate::actor::Actor;
use crate::audit::{self, AuditEntry};
use crate::error::{HubError, HubResult};

const MAX_SVG_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IconEntry {
    pub library: String,
    pub name: String,
    pub palette: bool,
    pub category: Option<String>,
    pub svg_body: Option<String>,
    pub view_box: Option<String>,
    pub source: Option<String>,
}

#[derive(Debug, Clone)]
struct CoreIcon {
    library: &'static str,
    name: &'static str,
    palette: bool,
    category: &'static str,
    glyph: &'static str,
    aliases: &'static [&'static str],
}

const GLYPH_GENERIC: &str = r#"<rect x="3" y="3" width="18" height="18" rx="3" fill="none" stroke="currentColor" stroke-width="2"/><path d="M8 12h8M12 8v8" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>"#;
const GLYPH_BOX: &str = r#"<path d="M12 2 21 7v10l-9 5-9-5V7l9-5Z" fill="none" stroke="currentColor" stroke-width="2"/>"#;
const GLYPH_DB: &str = r#"<ellipse cx="12" cy="6" rx="8" ry="3" fill="none" stroke="currentColor" stroke-width="2"/><path d="M4 6v12c0 1.7 3.6 3 8 3s8-1.3 8-3V6" fill="none" stroke="currentColor" stroke-width="2"/>"#;
const GLYPH_QUEUE: &str = r#"<rect x="2" y="7" width="6" height="10" rx="1" fill="none" stroke="currentColor" stroke-width="2"/><rect x="9" y="7" width="6" height="10" rx="1" fill="none" stroke="currentColor" stroke-width="2"/><rect x="16" y="7" width="6" height="10" rx="1" fill="none" stroke="currentColor" stroke-width="2"/>"#;
const GLYPH_SHIELD: &str = r#"<path d="M12 2 20 6v6c0 5-3.5 8.5-8 10-4.5-1.5-8-5-8-10V6l8-4Z" fill="none" stroke="currentColor" stroke-width="2"/>"#;
const GLYPH_CLOUD: &str = r#"<path d="M7 18a4 4 0 0 1-.5-8A5.5 5.5 0 0 1 17 9a4.5 4.5 0 0 1 0 9H7Z" fill="none" stroke="currentColor" stroke-width="2"/>"#;
const GLYPH_AGENT: &str = r#"<circle cx="12" cy="8" r="4" fill="none" stroke="currentColor" stroke-width="2"/><path d="M4 21c0-4 3.6-6 8-6s8 2 8 6" fill="none" stroke="currentColor" stroke-width="2"/>"#;
const GLYPH_TERMINAL: &str = r#"<rect x="2" y="4" width="20" height="16" rx="2" fill="none" stroke="currentColor" stroke-width="2"/><path d="m6 9 3 3-3 3M12 15h6" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>"#;
const GLYPH_LOCK: &str = r#"<rect x="4" y="10" width="16" height="11" rx="2" fill="none" stroke="currentColor" stroke-width="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3" fill="none" stroke="currentColor" stroke-width="2"/>"#;
const GLYPH_NET: &str = r#"<circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" stroke-width="2"/><path d="M3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18" fill="none" stroke="currentColor" stroke-width="2"/>"#;

macro_rules! icon {
    ($lib:expr, $name:expr, $pal:expr, $cat:expr, $glyph:expr, [$($alias:expr),*]) => {
        CoreIcon { library: $lib, name: $name, palette: $pal, category: $cat, glyph: $glyph, aliases: &[$($alias),*] }
    };
}

const CORE_ICONS: &[CoreIcon] = &[
    // Compute & Clients
    icon!(
        "core",
        "browser",
        false,
        "compute",
        GLYPH_BOX,
        ["web", "webapp", "frontend", "chrome"]
    ),
    icon!(
        "core",
        "desktop",
        false,
        "compute",
        GLYPH_BOX,
        ["app", "client"]
    ),
    icon!(
        "core",
        "mobile",
        false,
        "compute",
        GLYPH_BOX,
        ["ios", "android", "phone"]
    ),
    icon!(
        "core",
        "cli",
        false,
        "compute",
        GLYPH_TERMINAL,
        ["terminal", "shell", "command"]
    ),
    icon!(
        "core",
        "server",
        false,
        "compute",
        GLYPH_BOX,
        ["host", "backend"]
    ),
    icon!(
        "core",
        "container",
        false,
        "compute",
        GLYPH_BOX,
        ["docker", "pod"]
    ),
    icon!(
        "core",
        "vm",
        false,
        "compute",
        GLYPH_BOX,
        ["virtual-machine", "instance"]
    ),
    icon!(
        "core",
        "lambda",
        false,
        "compute",
        GLYPH_BOX,
        ["serverless", "function"]
    ),
    icon!(
        "core",
        "worker",
        false,
        "compute",
        GLYPH_AGENT,
        ["job", "background"]
    ),
    icon!(
        "core",
        "cron",
        false,
        "compute",
        GLYPH_GENERIC,
        ["schedule", "timer"]
    ),
    icon!(
        "core",
        "microservice",
        false,
        "compute",
        GLYPH_BOX,
        ["service"]
    ),
    icon!(
        "core",
        "load-balancer",
        false,
        "compute",
        GLYPH_NET,
        ["lb", "balancer"]
    ),
    icon!(
        "core",
        "proxy",
        false,
        "compute",
        GLYPH_NET,
        ["gateway", "reverse-proxy"]
    ),
    // Data & Storage
    icon!(
        "core",
        "postgresql",
        false,
        "data",
        GLYPH_DB,
        ["postgres", "psql", "sql"]
    ),
    icon!("core", "mysql", false, "data", GLYPH_DB, ["maria", "sql"]),
    icon!(
        "core",
        "sqlite",
        false,
        "data",
        GLYPH_DB,
        ["db", "local-db"]
    ),
    icon!(
        "core",
        "mongodb",
        false,
        "data",
        GLYPH_DB,
        ["mongo", "document-db"]
    ),
    icon!("core", "redis", false, "data", GLYPH_DB, ["cache", "kv"]),
    icon!(
        "core",
        "elasticsearch",
        false,
        "data",
        GLYPH_DB,
        ["search", "elastic"]
    ),
    icon!(
        "core",
        "clickhouse",
        false,
        "data",
        GLYPH_DB,
        ["olap", "analytics"]
    ),
    icon!(
        "core",
        "s3",
        false,
        "data",
        GLYPH_CLOUD,
        ["object-storage", "bucket", "blob"]
    ),
    icon!("core", "blob", false, "data", GLYPH_BOX, ["file", "object"]),
    icon!(
        "core",
        "file-system",
        false,
        "data",
        GLYPH_BOX,
        ["disk", "files"]
    ),
    icon!("core", "cache", false, "data", GLYPH_DB, ["memo", "fast"]),
    icon!(
        "core",
        "vector-db",
        false,
        "data",
        GLYPH_DB,
        ["embedding", "pinecone", "qdrant"]
    ),
    icon!(
        "core",
        "data-warehouse",
        false,
        "data",
        GLYPH_DB,
        ["snowflake", "warehouse", "bi"]
    ),
    // Messaging & APIs
    icon!(
        "core",
        "rest-api",
        false,
        "messaging",
        GLYPH_NET,
        ["api", "http", "rest"]
    ),
    icon!(
        "core",
        "graphql",
        false,
        "messaging",
        GLYPH_NET,
        ["gql", "api"]
    ),
    icon!(
        "core",
        "grpc",
        false,
        "messaging",
        GLYPH_NET,
        ["rpc", "protobuf"]
    ),
    icon!(
        "core",
        "websocket",
        false,
        "messaging",
        GLYPH_NET,
        ["ws", "realtime"]
    ),
    icon!(
        "core",
        "webhook",
        false,
        "messaging",
        GLYPH_NET,
        ["hook", "callback"]
    ),
    icon!(
        "core",
        "mcp",
        false,
        "messaging",
        GLYPH_NET,
        ["model-context-protocol", "tools"]
    ),
    icon!(
        "core",
        "kafka",
        false,
        "messaging",
        GLYPH_QUEUE,
        ["apache-kafka", "stream", "event-bus"]
    ),
    icon!(
        "core",
        "rabbitmq",
        false,
        "messaging",
        GLYPH_QUEUE,
        ["rabbit", "queue", "amqp"]
    ),
    icon!(
        "core",
        "sqs",
        false,
        "messaging",
        GLYPH_QUEUE,
        ["queue", "aws-sqs"]
    ),
    icon!(
        "core",
        "event-bus",
        false,
        "messaging",
        GLYPH_QUEUE,
        ["events", "bus", "pubsub"]
    ),
    icon!(
        "core",
        "pubsub",
        false,
        "messaging",
        GLYPH_QUEUE,
        ["publish", "subscribe", "topic"]
    ),
    icon!(
        "core",
        "stream",
        false,
        "messaging",
        GLYPH_QUEUE,
        ["streaming", "kinesis"]
    ),
    // Cloud & Infra
    icon!(
        "core",
        "aws",
        false,
        "cloud",
        GLYPH_CLOUD,
        ["amazon", "cloud"]
    ),
    icon!("core", "gcp", false, "cloud", GLYPH_CLOUD, ["google-cloud"]),
    icon!(
        "core",
        "azure",
        false,
        "cloud",
        GLYPH_CLOUD,
        ["microsoft-cloud"]
    ),
    icon!(
        "core",
        "cloudflare",
        false,
        "cloud",
        GLYPH_CLOUD,
        ["cdn", "waf"]
    ),
    icon!(
        "core",
        "vercel",
        false,
        "cloud",
        GLYPH_CLOUD,
        ["hosting", "deploy"]
    ),
    icon!(
        "core",
        "docker",
        false,
        "cloud",
        GLYPH_BOX,
        ["container", "compose"]
    ),
    icon!(
        "core",
        "kubernetes",
        false,
        "cloud",
        GLYPH_NET,
        ["k8s", "helm", "cluster"]
    ),
    icon!(
        "core",
        "terraform",
        false,
        "cloud",
        GLYPH_BOX,
        ["iac", "infra"]
    ),
    icon!(
        "core",
        "nginx",
        false,
        "cloud",
        GLYPH_NET,
        ["web-server", "reverse-proxy"]
    ),
    icon!(
        "core",
        "envoy",
        false,
        "cloud",
        GLYPH_NET,
        ["service-mesh", "sidecar"]
    ),
    icon!("core", "caddy", false, "cloud", GLYPH_NET, ["web-server"]),
    icon!(
        "core",
        "github-actions",
        false,
        "cloud",
        GLYPH_BOX,
        ["ci", "cd", "pipeline"]
    ),
    icon!(
        "core",
        "prometheus",
        false,
        "cloud",
        GLYPH_GENERIC,
        ["metrics", "monitoring"]
    ),
    icon!(
        "core",
        "grafana",
        false,
        "cloud",
        GLYPH_GENERIC,
        ["dashboard", "observability"]
    ),
    icon!(
        "core",
        "sentry",
        false,
        "cloud",
        GLYPH_GENERIC,
        ["errors", "monitoring"]
    ),
    // Security & Identity
    icon!(
        "core",
        "auth",
        false,
        "security",
        GLYPH_SHIELD,
        ["authentication", "login", "identity"]
    ),
    icon!(
        "core",
        "oauth",
        false,
        "security",
        GLYPH_SHIELD,
        ["oidc", "sso", "login"]
    ),
    icon!(
        "core",
        "jwt",
        false,
        "security",
        GLYPH_SHIELD,
        ["token", "bearer"]
    ),
    icon!(
        "core",
        "keychain",
        false,
        "security",
        GLYPH_LOCK,
        ["secrets", "keys"]
    ),
    icon!(
        "core",
        "vault",
        false,
        "security",
        GLYPH_LOCK,
        ["secret-store", "encryption"]
    ),
    icon!(
        "core",
        "firewall",
        false,
        "security",
        GLYPH_SHIELD,
        ["network-security"]
    ),
    icon!(
        "core",
        "waf",
        false,
        "security",
        GLYPH_SHIELD,
        ["web-application-firewall"]
    ),
    icon!(
        "core",
        "vpn",
        false,
        "security",
        GLYPH_SHIELD,
        ["tunnel", "private-network"]
    ),
    icon!(
        "core",
        "tls-lock",
        false,
        "security",
        GLYPH_LOCK,
        ["tls", "ssl", "https", "certificate"]
    ),
    icon!(
        "core",
        "rbac",
        false,
        "security",
        GLYPH_SHIELD,
        ["permissions", "roles", "authorization"]
    ),
    icon!(
        "core",
        "audit-log",
        false,
        "security",
        GLYPH_GENERIC,
        ["audit", "compliance", "ledger"]
    ),
    icon!(
        "core",
        "sandbox",
        false,
        "security",
        GLYPH_BOX,
        ["isolated", "jail"]
    ),
    // AI & Governance
    icon!(
        "core",
        "leader",
        false,
        "ai",
        GLYPH_AGENT,
        ["architect", "lead", "manager"]
    ),
    icon!(
        "core",
        "reviewer",
        false,
        "ai",
        GLYPH_AGENT,
        ["review", "approver"]
    ),
    icon!("core", "specialist", false, "ai", GLYPH_AGENT, ["expert"]),
    icon!(
        "core",
        "worker-agent",
        false,
        "ai",
        GLYPH_AGENT,
        ["worker", "agent"]
    ),
    icon!(
        "core",
        "browser-agent",
        false,
        "ai",
        GLYPH_AGENT,
        ["browser", "automation"]
    ),
    icon!(
        "core",
        "llm-provider",
        false,
        "ai",
        GLYPH_NET,
        ["ai", "llm", "model", "openai"]
    ),
    icon!(
        "core",
        "shared-memory",
        false,
        "ai",
        GLYPH_DB,
        ["memory", "knowledge"]
    ),
    icon!(
        "core",
        "hook-gate",
        false,
        "ai",
        GLYPH_SHIELD,
        ["hook", "gate", "policy"]
    ),
    icon!(
        "core",
        "evidence-vault",
        false,
        "ai",
        GLYPH_LOCK,
        ["evidence", "vault"]
    ),
    // Tech & Languages (multicolour)
    icon!(
        "logos",
        "rust",
        true,
        "tech",
        GLYPH_GENERIC,
        ["cargo", "rs"]
    ),
    icon!("logos", "typescript", true, "tech", GLYPH_GENERIC, ["ts"]),
    icon!(
        "logos",
        "nextjs",
        true,
        "tech",
        GLYPH_BOX,
        ["next", "react"]
    ),
    icon!("logos", "react", true, "tech", GLYPH_NET, ["reactjs", "ui"]),
    icon!(
        "logos",
        "python",
        true,
        "tech",
        GLYPH_GENERIC,
        ["py", "django", "fastapi"]
    ),
    icon!("logos", "go", true, "tech", GLYPH_GENERIC, ["golang"]),
    icon!("logos", "php", true, "tech", GLYPH_GENERIC, ["laravel"]),
    icon!("logos", "laravel", true, "tech", GLYPH_GENERIC, ["php"]),
    icon!("logos", "nodejs", true, "tech", GLYPH_NET, ["node", "npm"]),
    icon!(
        "logos",
        "bun",
        true,
        "tech",
        GLYPH_GENERIC,
        ["javascript-runtime"]
    ),
    icon!("logos", "tauri", true, "tech", GLYPH_BOX, ["desktop"]),
    icon!("logos", "java", true, "tech", GLYPH_GENERIC, ["jvm"]),
    icon!(
        "logos",
        "dotnet",
        true,
        "tech",
        GLYPH_GENERIC,
        ["csharp", "c#"]
    ),
    icon!("logos", "swift", true, "tech", GLYPH_GENERIC, ["ios"]),
    icon!("logos", "kotlin", true, "tech", GLYPH_GENERIC, ["android"]),
    icon!("logos", "zig", true, "tech", GLYPH_GENERIC, ["systems"]),
    icon!(
        "logos",
        "elixir",
        true,
        "tech",
        GLYPH_GENERIC,
        ["beam", "phoenix"]
    ),
    icon!(
        "logos",
        "stripe",
        true,
        "tech",
        GLYPH_GENERIC,
        ["payments", "billing"]
    ),
    icon!(
        "logos",
        "supabase",
        true,
        "tech",
        GLYPH_DB,
        ["postgres", "baas"]
    ),
    icon!("logos", "sqlite", true, "tech", GLYPH_DB, ["database"]),
    icon!("logos", "postgresql", true, "tech", GLYPH_DB, ["postgres"]),
    icon!(
        "tabler",
        "database",
        false,
        "data",
        GLYPH_DB,
        ["store", "persistence"]
    ),
    icon!(
        "tabler",
        "api",
        false,
        "messaging",
        GLYPH_NET,
        ["rest", "endpoint"]
    ),
    icon!(
        "lucide",
        "boxes",
        false,
        "compute",
        GLYPH_BOX,
        ["modules", "packages"]
    ),
    icon!(
        "carbon",
        "message-queue",
        false,
        "messaging",
        GLYPH_QUEUE,
        ["queue", "mq"]
    ),
];

/// Search the offline core catalog and the local SQLite cache.
pub fn search_icons(
    hub: &Hub,
    query: &str,
    category: Option<&str>,
    limit: usize,
) -> HubResult<Vec<IconEntry>> {
    let query = query.trim().to_lowercase();
    let category = category.map(str::trim).filter(|v| !v.is_empty());
    let mut entries: Vec<(i32, IconEntry)> = Vec::new();
    for icon in CORE_ICONS {
        if let Some(cat) = category
            && icon.category != cat
        {
            continue;
        }
        let score = score_icon(&query, icon.name, icon.aliases, Some(icon.category));
        if score > 0 {
            entries.push((
                score,
                IconEntry {
                    library: icon.library.into(),
                    name: icon.name.into(),
                    palette: icon.palette,
                    category: Some(icon.category.into()),
                    svg_body: None,
                    view_box: None,
                    source: Some("core".into()),
                },
            ));
        }
    }
    let cached = hub.db().read(list_cached_icons)?;
    for row in cached {
        if let Some(cat) = category
            && row.category.as_deref() != Some(cat)
        {
            continue;
        }
        let score = score_icon(&query, &row.name, &[], row.category.as_deref());
        if score > 0 {
            entries.push((score, row));
        }
    }
    entries.sort_by(|(sa, a), (sb, b)| {
        sb.cmp(sa)
            .then_with(|| a.library.cmp(&b.library))
            .then_with(|| a.name.cmp(&b.name))
    });
    entries.dedup_by(|(_, a), (_, b)| a.library == b.library && a.name == b.name);
    Ok(entries
        .into_iter()
        .take(limit.clamp(1, 100))
        .map(|(_, entry)| entry)
        .collect())
}

fn score_icon(query: &str, name: &str, aliases: &[&str], category: Option<&str>) -> i32 {
    if query.is_empty() {
        return 1;
    }
    let hay = name.to_lowercase();
    let hay_norm = hay.replace(['-', '_'], " ");
    if hay == query {
        return 100;
    }
    if hay.starts_with(query) || hay_norm.starts_with(query) {
        return 70;
    }
    if hay_norm.split(' ').any(|word| word == query) {
        return 50;
    }
    if hay.contains(query) || hay_norm.contains(query) {
        return 35;
    }
    for alias in aliases {
        let alias = alias.to_lowercase();
        if alias == query {
            return 80;
        }
        if alias.starts_with(query) {
            return 55;
        }
        if alias.contains(query) {
            return 30;
        }
    }
    if category.is_some_and(|cat| cat.to_lowercase().contains(query)) {
        return 10;
    }
    0
}

fn list_cached_icons(conn: &Connection) -> HubResult<Vec<IconEntry>> {
    let mut stmt = conn.prepare(
        "SELECT library, name, palette, category, svg_body, view_box, source
         FROM icon_cache ORDER BY library, name",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok(IconEntry {
                library: row.get(0)?,
                name: row.get(1)?,
                palette: row.get::<_, i64>(2)? != 0,
                category: row.get(3)?,
                svg_body: Some(row.get(4)?),
                view_box: Some(row.get(5)?),
                source: Some(row.get(6)?),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn core_icon(library: &str, name: &str) -> Option<IconEntry> {
    CORE_ICONS
        .iter()
        .find(|icon| icon.library == library && icon.name == name)
        .map(|icon| IconEntry {
            library: icon.library.into(),
            name: icon.name.into(),
            palette: icon.palette,
            category: Some(icon.category.into()),
            svg_body: Some(icon.glyph.into()),
            view_box: Some("0 0 24 24".into()),
            source: Some("core".into()),
        })
}

/// Resolve an icon from the offline core pack or local cache.
pub fn fetch_icon(hub: &Hub, library: &str, name: &str) -> HubResult<IconEntry> {
    if let Some(entry) = core_icon(library, name) {
        return Ok(entry);
    }
    let cached = hub.db().read(|conn| {
        Ok(conn
            .query_row(
                "SELECT library, name, palette, category, svg_body, view_box, source
                 FROM icon_cache WHERE library = ?1 AND name = ?2",
                params![library, name],
                |row| {
                    Ok(IconEntry {
                        library: row.get(0)?,
                        name: row.get(1)?,
                        palette: row.get::<_, i64>(2)? != 0,
                        category: row.get(3)?,
                        svg_body: Some(row.get(4)?),
                        view_box: Some(row.get(5)?),
                        source: Some(row.get(6)?),
                    })
                },
            )
            .optional()?)
    })?;
    cached.ok_or_else(|| HubError::CanvasIconNotFound {
        library: library.to_string(),
        name: name.to_string(),
    })
}

/// Cache a fetched Iconify icon so offline reads work afterwards.
#[allow(clippy::too_many_arguments)]
pub fn cache_iconify_icon(
    conn: &Connection,
    library: &str,
    name: &str,
    svg_body: &str,
    view_box: &str,
    palette: bool,
    category: Option<&str>,
    now_ms: i64,
) -> HubResult<()> {
    let (clean, clean_view_box) = sanitize_svg(svg_body)?;
    conn.execute(
        "INSERT INTO icon_cache (library, name, svg_body, view_box, palette, category, source, cached_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'iconify', ?7)
         ON CONFLICT(library, name) DO UPDATE SET
           svg_body = excluded.svg_body, view_box = excluded.view_box,
           palette = excluded.palette, category = excluded.category,
           source = excluded.source, cached_at = excluded.cached_at",
        params![
            library,
            name,
            clean,
            if clean_view_box.is_empty() { view_box } else { &clean_view_box },
            palette as i64,
            category,
            now_ms
        ],
    )?;
    Ok(())
}

/// Sanitize and cache a custom uploaded SVG. Returns the stored icon entry.
pub fn upload_custom_icon(
    hub: &Hub,
    name: &str,
    svg_text: &str,
    actor: &Actor,
) -> HubResult<IconEntry> {
    let name = name.trim();
    if name.is_empty() || name.len() > 64 {
        return Err(HubError::invalid_input("icon name must be 1-64 characters"));
    }
    let (clean, view_box) = sanitize_svg(svg_text)?;
    let view_box = if view_box.is_empty() {
        "0 0 24 24".to_string()
    } else {
        view_box
    };
    let now = hub.clock().now_ms();
    let palette = svg_text.contains("#") || svg_text.to_lowercase().contains("rgb(");
    hub.db().write(|tx| {
        tx.execute(
            "INSERT INTO icon_cache (library, name, svg_body, view_box, palette, category, source, cached_at)
             VALUES ('custom', ?1, ?2, ?3, ?4, 'custom', 'custom', ?5)
             ON CONFLICT(library, name) DO UPDATE SET
               svg_body = excluded.svg_body, view_box = excluded.view_box,
               palette = excluded.palette, cached_at = excluded.cached_at",
            params![name, clean, view_box, palette as i64, now],
        )?;
        audit::append(
            tx,
            AuditEntry {
                actor_type: actor.kind.audit_type(),
                actor_id: actor.id_str().map(str::to_string),
                ..AuditEntry::new(now, actor.kind.audit_type(), "canvas.icon_uploaded", "icon")
                    .entity_id(format!("custom:{name}"))
                    .payload(json!({ "name": name, "bytes": svg_text.len() }))
            },
        )?;
        Ok(())
    })?;
    Ok(IconEntry {
        library: "custom".into(),
        name: name.into(),
        palette,
        category: Some("custom".into()),
        svg_body: Some(clean),
        view_box: Some(view_box),
        source: Some("custom".into()),
    })
}

/// Strict SVG sanitizer: allow only safe geometry/presentation tags and
/// attributes; strip scripts, foreignObject, event handlers, and external URLs.
pub fn sanitize_svg(input: &str) -> HubResult<(String, String)> {
    if input.len() > MAX_SVG_BYTES {
        return Err(HubError::CanvasInvalidSvg {
            message: format!("SVG exceeds {} bytes", MAX_SVG_BYTES),
        });
    }
    if input.trim().is_empty() {
        return Err(HubError::CanvasInvalidSvg {
            message: "SVG is empty".into(),
        });
    }
    let mut text = input.to_string();
    // Drop comments and CDATA blocks.
    for pattern in [r"(?is)<!--.*?-->", r"(?is)<!\[CDATA\[.*?\]\]>"] {
        let re = Regex::new(pattern).map_err(|e| HubError::internal(e.to_string()))?;
        text = re.replace_all(&text, "").into_owned();
    }
    let mut view_box = String::new();
    let svg_open = Regex::new(r"(?is)<svg\b([^>]*)>")
        .map_err(|e| HubError::internal(e.to_string()))?
        .find(&text)
        .map(|m| m.as_str().to_string());
    if let Some(open) = &svg_open {
        let vb = Regex::new(r#"(?i)viewBox\s*=\s*["']([^"']+)["']"#).unwrap();
        if let Some(caps) = vb.captures(open) {
            view_box = caps[1].trim().to_string();
        }
    }
    // Strip dangerous elements including their contents, then any disallowed tags.
    let blocked_elements = [
        "script",
        "foreignObject",
        "iframe",
        "object",
        "embed",
        "audio",
        "video",
        "style",
        "image",
        "use",
    ];
    for tag in blocked_elements {
        let pattern =
            format!(r"(?is)<{tag}\b[^>]*>.*?</{tag}\s*>|<{tag}\b[^>]*/\s*>|<{tag}\b[^>]*>");
        let re = Regex::new(&pattern).map_err(|e| HubError::internal(e.to_string()))?;
        text = re.replace_all(&text, "").into_owned();
    }
    let allowed_tags = [
        "svg",
        "g",
        "path",
        "rect",
        "circle",
        "ellipse",
        "line",
        "polyline",
        "polygon",
        "defs",
        "linearGradient",
        "radialGradient",
        "stop",
        "clipPath",
    ];
    let tag_re = Regex::new(r"(?is)<\s*(/?)\s*([a-zA-Z][a-zA-Z0-9:_-]*)([^>]*)>")
        .map_err(|e| HubError::internal(e.to_string()))?;
    let view_box_re = Regex::new(r#"(?i)viewBox\s*=\s*["']([^"']+)["']"#)
        .map_err(|e| HubError::internal(e.to_string()))?;
    let attr_re = Regex::new(r#"(?is)([a-zA-Z_:][a-zA-Z0-9:._-]*)\s*=\s*(?:"([^"]*)"|'([^']*)')"#)
        .map_err(|e| HubError::internal(e.to_string()))?;
    let mut out = String::new();
    let mut last = 0usize;
    for caps in tag_re.captures_iter(&text) {
        let m = caps.get(0).unwrap();
        out.push_str(&text[last..m.start()]);
        last = m.end();
        let closing = !caps[1].is_empty();
        let tag = &caps[2];
        if !allowed_tags.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
            continue;
        }
        if closing {
            out.push_str(&format!("</{tag}>"));
            continue;
        }
        let attrs_raw = &caps[3];
        let mut clean_attrs = String::new();
        for attr in attr_re.captures_iter(attrs_raw) {
            let key = attr.get(1).unwrap().as_str();
            let value = attr
                .get(2)
                .or_else(|| attr.get(3))
                .map(|v| v.as_str())
                .unwrap_or("");
            let key_lower = key.to_lowercase();
            if key_lower.starts_with("on")
                || key_lower.contains("href")
                || key_lower == "style"
                || key_lower.starts_with("xlink:")
            {
                continue;
            }
            let allowed_attr = matches!(
                key_lower.as_str(),
                "d" | "fill"
                    | "fill-rule"
                    | "fill-opacity"
                    | "stroke"
                    | "stroke-width"
                    | "stroke-linecap"
                    | "stroke-linejoin"
                    | "stroke-opacity"
                    | "stroke-dasharray"
                    | "opacity"
                    | "transform"
                    | "cx"
                    | "cy"
                    | "r"
                    | "rx"
                    | "ry"
                    | "x"
                    | "y"
                    | "x1"
                    | "y1"
                    | "x2"
                    | "y2"
                    | "width"
                    | "height"
                    | "points"
                    | "offset"
                    | "stop-color"
                    | "stop-opacity"
                    | "viewbox"
                    | "preserveaspectratio"
                    | "gradientunits"
                    | "gradienttransform"
                    | "clip-path"
                    | "clippathunits"
                    | "id"
                    | "class"
            );
            if !allowed_attr {
                continue;
            }
            let value_lower = value.to_lowercase();
            if value_lower.contains("javascript:")
                || value_lower.contains("data:")
                || value_lower.contains("http://")
                || value_lower.contains("https://")
                || value_lower.contains("//")
                || value_lower.contains("url(")
            {
                continue;
            }
            let escaped = value
                .replace('"', "&quot;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            clean_attrs.push_str(&format!(" {key}=\"{escaped}\""));
        }
        if tag.eq_ignore_ascii_case("svg")
            && let Some(vb_caps) = view_box_re.captures(attrs_raw)
        {
            // Keep a safe viewBox on the wrapper; the body is returned separately.
            view_box = vb_caps[1].trim().to_string();
        }
        out.push_str(&format!("<{tag}{clean_attrs}>"));
    }
    out.push_str(&text[last..]);
    // Remove any wrapped <svg> tag from the stored body.
    let strip_svg =
        Regex::new(r"(?is)</?svg\b[^>]*>").map_err(|e| HubError::internal(e.to_string()))?;
    let body = strip_svg.replace_all(&out, "").trim().to_string();
    if body.is_empty() {
        return Err(HubError::CanvasInvalidSvg {
            message: "SVG has no allowed geometry elements".into(),
        });
    }
    if body.to_lowercase().contains("<script")
        || body.to_lowercase().contains("foreignobject")
        || body.to_lowercase().contains("onload")
        || body.to_lowercase().contains("javascript:")
    {
        return Err(HubError::CanvasInvalidSvg {
            message: "SVG contains blocked content".into(),
        });
    }
    Ok((body, view_box))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_search_finds_core_architecture_icons() {
        let data = tempfile::tempdir().unwrap();
        let db = crate::db::Db::open_in_memory(&crate::security::Secret::new([3u8; 32])).unwrap();
        db.migrate(0).unwrap();
        let hub = Hub::new(
            db,
            std::sync::Arc::new(crate::clock::FakeClock::new(0)),
            Box::new(crate::security::MemoryStore::new()),
            data.path().to_path_buf(),
        );
        for query in ["aws", "kubernetes", "postgres", "kafka", "auth"] {
            let results = search_icons(&hub, query, None, 10).unwrap();
            assert!(!results.is_empty(), "expected offline result for {query}");
        }
    }

    #[test]
    fn sanitizer_strips_scripts_handlers_and_external_links() {
        let dirty = r##"<svg viewBox="0 0 24 24" onload="alert(1)"><script>alert(1)</script><foreignObject><div>x</div></foreignObject><a href="javascript:alert(1)"><path d="M0 0h10v10z" onclick="bad()" fill="#ff0000"/></a><image href="https://evil.example/x.png"/></svg>"##;
        let (clean, vb) = sanitize_svg(dirty).unwrap();
        assert_eq!(vb, "0 0 24 24");
        assert!(!clean.contains("script"));
        assert!(!clean.contains("onload"));
        assert!(!clean.contains("onclick"));
        assert!(!clean.contains("javascript:"));
        assert!(!clean.contains("foreignObject"));
        assert!(!clean.contains("https://"));
        assert!(clean.contains("<path"));
    }

    #[test]
    fn cached_iconify_icon_is_available_offline_on_second_read() {
        let data = tempfile::tempdir().unwrap();
        let db = crate::db::Db::open_in_memory(&crate::security::Secret::new([4u8; 32])).unwrap();
        db.migrate(0).unwrap();
        db.write(|tx| {
            cache_iconify_icon(
                tx,
                "logos",
                "custom-test",
                r#"<path d="M0 0h24v24z"/>"#,
                "0 0 24 24",
                false,
                Some("tech"),
                10,
            )
        })
        .unwrap();
        let hub = Hub::new(
            db,
            std::sync::Arc::new(crate::clock::FakeClock::new(0)),
            Box::new(crate::security::MemoryStore::new()),
            data.path().to_path_buf(),
        );
        let first = fetch_icon(&hub, "logos", "custom-test").unwrap();
        let second = fetch_icon(&hub, "logos", "custom-test").unwrap();
        assert_eq!(first.svg_body, second.svg_body);
        assert_eq!(second.source.as_deref(), Some("iconify"));
    }
}
