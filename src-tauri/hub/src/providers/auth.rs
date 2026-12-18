//! Credential broker and auth flows: chunked Keychain storage, masked
//! previews, OAuth 2.1 PKCE, DPoP, Device Code, OpenRouter PKCE, explicit CLI
//! import and single-flight token refresh.
//!
//! Raw API keys and tokens never leave this module in plaintext: summaries
//! carry only a masked preview, and secrets are stored via
//! [`crate::security::chunked`] (<= 900 UTF-16 code units per entry).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::catalog::{OAuthConfig, OAuthFlow};
use super::dpop::DpopKey;
use crate::Hub;
use crate::audit::{self, ActorType, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::ids::WorkspaceId;
use crate::security::SecretStore;
use crate::security::chunked::{delete_chunked, get_chunked, put_chunked};

/// Seconds before expiry when an access token is refreshed proactively.
pub const REFRESH_BUFFER_MS: i64 = 60_000;

/// Keychain entry name for a provider credential.
pub fn credential_entry_name(provider_id: &str) -> String {
    format!("provider:{provider_id}:cred")
}

/// What is stored in the OS Keychain for one provider.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StoredCredential {
    /// `api_key`, `oauth`, or `cli_import`.
    pub kind: String,
    pub api_key: Option<String>,
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    /// Unix milliseconds.
    pub expires_at: Option<i64>,
    pub token_type: Option<String>,
    pub scope: Option<String>,
    pub account_label: Option<String>,
    pub imported_from: Option<String>,
    pub dpop_secret_b64: Option<String>,
    pub dpop_jwk: Option<Value>,
    pub updated_at: i64,
}

/// Secret-free credential view safe for the UI, events and logs.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CredentialSummary {
    pub kind: String,
    pub preview: Option<String>,
    pub account_label: Option<String>,
    pub expires_at: Option<i64>,
    pub has_refresh: bool,
}

/// Mask an API key for display: `sk-••••4f2a`.
pub fn mask_key(key: &str) -> String {
    let key = key.trim();
    let prefix = match key.find('-') {
        Some(index) if index <= 8 && index + 1 < key.len() => &key[..=index],
        _ => {
            let take = key
                .char_indices()
                .nth(2)
                .map(|(i, _)| i)
                .unwrap_or(key.len());
            &key[..take]
        }
    };
    let suffix: String = {
        let chars: Vec<char> = key.chars().collect();
        if chars.len() <= 8 {
            String::new()
        } else {
            chars[chars.len() - 4..].iter().collect()
        }
    };
    if suffix.is_empty() {
        "••••".to_string()
    } else {
        format!("{prefix}••••{suffix}")
    }
}

pub fn save_credential(
    secrets: &dyn SecretStore,
    provider_id: &str,
    credential: &StoredCredential,
) -> HubResult<()> {
    let bytes =
        serde_json::to_vec(credential).map_err(|err| HubError::internal(err.to_string()))?;
    put_chunked(secrets, &credential_entry_name(provider_id), &bytes)
}

pub fn load_credential(
    secrets: &dyn SecretStore,
    provider_id: &str,
) -> HubResult<Option<StoredCredential>> {
    let Some(secret) = get_chunked(secrets, &credential_entry_name(provider_id))? else {
        return Ok(None);
    };
    let credential =
        serde_json::from_slice(secret.expose_secret()).map_err(|_| HubError::KeychainCorrupt {
            message: format!("stored credential for '{provider_id}' is not valid JSON"),
        })?;
    Ok(Some(credential))
}

pub fn delete_credential(secrets: &dyn SecretStore, provider_id: &str) -> HubResult<()> {
    delete_chunked(secrets, &credential_entry_name(provider_id))
}

pub fn credential_summary(
    secrets: &dyn SecretStore,
    provider_id: &str,
) -> HubResult<Option<CredentialSummary>> {
    let Some(credential) = load_credential(secrets, provider_id)? else {
        return Ok(None);
    };
    let preview = credential
        .api_key
        .as_deref()
        .map(mask_key)
        .or_else(|| credential.access_token.as_deref().map(mask_key));
    Ok(Some(CredentialSummary {
        kind: credential.kind,
        preview,
        account_label: credential.account_label,
        expires_at: credential.expires_at,
        has_refresh: credential.refresh_token.is_some(),
    }))
}

/// Persist a credential and write the matching audit row + event.
pub fn store_credential(
    hub: &Hub,
    workspace_id: WorkspaceId,
    provider_id: &str,
    credential: &StoredCredential,
    audit_action: &str,
) -> HubResult<()> {
    save_credential(hub.secrets(), provider_id, credential)?;
    let now = hub.clock().now_ms();
    hub.db().write(|tx| {
        audit::append(
            tx,
            AuditEntry::new(now, ActorType::Human, audit_action, "provider")
                .entity_id(provider_id)
                .workspace(workspace_id)
                .payload(json!({
                    "provider_id": provider_id,
                    "kind": credential.kind,
                })),
        )?;
        Ok(())
    })?;
    hub.events().publish(
        HubEvent::new(
            now,
            "provider.connected",
            EntityRef::new("provider", provider_id),
            json!({
                "provider_id": provider_id,
                "kind": credential.kind,
            }),
        )
        .workspace(workspace_id.to_string()),
    );
    Ok(())
}

pub fn disconnect_credential(
    hub: &Hub,
    workspace_id: WorkspaceId,
    provider_id: &str,
) -> HubResult<()> {
    delete_credential(hub.secrets(), provider_id)?;
    let now = hub.clock().now_ms();
    hub.db().write(|tx| {
        audit::append(
            tx,
            AuditEntry::new(now, ActorType::Human, "provider.disconnected", "provider")
                .entity_id(provider_id)
                .workspace(workspace_id)
                .payload(json!({ "provider_id": provider_id })),
        )?;
        Ok(())
    })?;
    hub.events().publish(
        HubEvent::new(
            now,
            "provider.disconnected",
            EntityRef::new("provider", provider_id),
            json!({ "provider_id": provider_id }),
        )
        .workspace(workspace_id.to_string()),
    );
    Ok(())
}

pub fn record_auth_expired(hub: &Hub, provider_id: &str) {
    let now = hub.clock().now_ms();
    let _ = hub.db().write(|tx| {
        audit::append(
            tx,
            AuditEntry::new(now, ActorType::System, "provider.auth_expired", "provider")
                .entity_id(provider_id)
                .payload(json!({ "provider_id": provider_id })),
        )?;
        Ok(())
    });
    hub.events().publish(HubEvent::new(
        now,
        "provider.auth_expired",
        EntityRef::new("provider", provider_id),
        json!({ "provider_id": provider_id }),
    ));
}

/// Random URL-safe base64 token.
pub fn random_token(bytes: usize) -> HubResult<String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).map_err(|err| HubError::internal(err.to_string()))?;
    Ok(URL_SAFE_NO_PAD.encode(buf))
}

#[derive(Debug, Clone)]
pub struct PkcePair {
    pub verifier: String,
    pub challenge: String,
}

/// RFC 7636 S256 challenge for a verifier.
pub fn pkce_s256(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

pub fn generate_pkce() -> HubResult<PkcePair> {
    let verifier = random_token(64)?;
    let challenge = pkce_s256(&verifier);
    Ok(PkcePair {
        verifier,
        challenge,
    })
}

/// Build the authorize URL for the loopback PKCE flows.
pub fn build_authorize_url(
    provider_id: &str,
    config: &OAuthConfig,
    redirect_uri: &str,
    state: &str,
    challenge: &str,
) -> HubResult<String> {
    let mut url =
        url::Url::parse(&config.authorize_url).map_err(|_| HubError::ProviderOAuthFailed {
            message: "provider authorize URL is invalid".into(),
        })?;
    {
        let mut pairs = url.query_pairs_mut();
        match config.flow {
            OAuthFlow::OpenRouterPkce => {
                pairs.append_pair("callback_url", redirect_uri);
                pairs.append_pair("code_challenge", challenge);
                pairs.append_pair("code_challenge_method", "S256");
            }
            _ => {
                pairs.append_pair("response_type", "code");
                pairs.append_pair("client_id", &config.client_id);
                pairs.append_pair("redirect_uri", redirect_uri);
                if !config.scopes.is_empty() {
                    pairs.append_pair("scope", &config.scopes.join(" "));
                }
                pairs.append_pair("state", state);
                pairs.append_pair("code_challenge", challenge);
                pairs.append_pair("code_challenge_method", "S256");
                if provider_id == "google" {
                    pairs.append_pair("access_type", "offline");
                    pairs.append_pair("prompt", "consent");
                }
            }
        }
    }
    Ok(url.to_string())
}

/// Parse a callback request target (`/callback?code=...&state=...`).
pub fn parse_callback_target(target: &str, expected_state: Option<&str>) -> Result<String, String> {
    let url = url::Url::parse(&format!("http://127.0.0.1{target}"))
        .map_err(|_| "malformed callback URL".to_string())?;
    let mut code = None;
    let mut state = None;
    let mut error = None;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "code" => code = Some(value.into_owned()),
            "state" => state = Some(value.into_owned()),
            "error" => error = Some(value.into_owned()),
            _ => {}
        }
    }
    if let Some(error) = error {
        return Err(format!("authorization was denied ({error})"));
    }
    if let Some(expected) = expected_state {
        match state.as_deref() {
            Some(actual) if actual == expected => {}
            _ => return Err("state mismatch".to_string()),
        }
    }
    code.filter(|value| !value.is_empty())
        .ok_or_else(|| "callback did not include an authorization code".to_string())
}

/// Extract a code from manual paste: either a full callback URL or bare code.
pub fn parse_manual_code(input: &str, expected_state: Option<&str>) -> Result<String, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("authorization code is empty".to_string());
    }
    if (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
        && let Ok(url) = url::Url::parse(trimmed)
    {
        let path_and_query = match url.query() {
            Some(query) => format!("{}?{}", url.path(), query),
            None => url.path().to_string(),
        };
        return parse_callback_target(&path_and_query, expected_state);
    }
    Ok(trimmed.to_string())
}

/// A pending OAuth sign-in session kept in [`super::ProviderRuntime`].
pub struct OAuthSession {
    pub session_id: String,
    pub workspace_id: WorkspaceId,
    pub provider_id: String,
    pub config: OAuthConfig,
    pub verifier: Option<String>,
    pub state: String,
    pub redirect_uri: Option<String>,
    pub callback_rx: Option<tokio::sync::oneshot::Receiver<Result<String, String>>>,
    pub abort: Option<tokio::task::AbortHandle>,
    pub device: Option<DeviceSession>,
    pub dpop: Option<DpopKey>,
}

pub struct DeviceSession {
    pub device_code: String,
    pub interval_ms: u64,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthStartResult {
    pub session_id: String,
    pub authorize_url: String,
    pub user_code: Option<String>,
    pub verification_uri: Option<String>,
    pub flow_kind: String,
}

pub struct OAuthCompletion {
    pub workspace_id: WorkspaceId,
    pub provider_id: String,
    pub credential: StoredCredential,
    pub flow_kind: String,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
    token_type: Option<String>,
    scope: Option<String>,
    key: Option<String>,
    error: Option<String>,
    account: Option<Value>,
}

/// Start an OAuth / Device Code sign-in session.
pub async fn oauth_start(
    hub: &Hub,
    workspace_id: WorkspaceId,
    provider_id: &str,
    config: OAuthConfig,
    client: &reqwest::Client,
) -> HubResult<OAuthStartResult> {
    let session_id = format!("oauth-{}", uuid::Uuid::now_v7());
    let dpop = if config.use_dpop {
        Some(DpopKey::generate()?)
    } else {
        None
    };

    match config.flow {
        OAuthFlow::PkceLoopback | OAuthFlow::OpenRouterPkce => {
            let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                .await
                .map_err(|err| HubError::ProviderOAuthFailed {
                    message: format!("failed to bind loopback callback listener: {err}"),
                })?;
            let port = listener
                .local_addr()
                .map_err(|err| HubError::ProviderOAuthFailed {
                    message: format!("failed to read callback listener address: {err}"),
                })?
                .port();
            let redirect_uri = format!("http://127.0.0.1:{port}/callback");
            let state = random_token(32)?;
            let pkce = generate_pkce()?;
            let authorize_url =
                build_authorize_url(provider_id, &config, &redirect_uri, &state, &pkce.challenge)?;

            let (tx, rx) = tokio::sync::oneshot::channel();
            let expected_state = if config.flow == OAuthFlow::OpenRouterPkce {
                None
            } else {
                Some(state.clone())
            };
            let task = tokio::spawn(async move {
                let accepted =
                    tokio::time::timeout(Duration::from_secs(300), listener.accept()).await;
                let Ok(Ok((mut stream, _))) = accepted else {
                    return;
                };
                let mut buf = vec![0u8; 8192];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]);
                let target = request
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");
                let result = parse_callback_target(target, expected_state.as_deref());
                let body = match &result {
                    Ok(_) => {
                        "<html><body><h3>Signed in to Hierarchy</h3><p>You can close this window and return to the app.</p></body></html>"
                    }
                    Err(_) => {
                        "<html><body><h3>Sign-in failed</h3><p>Return to Hierarchy and try again.</p></body></html>"
                    }
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = tx.send(result);
            });

            let flow_kind = config.flow.flow_kind().to_string();
            hub.providers().insert_oauth_session(OAuthSession {
                session_id: session_id.clone(),
                workspace_id,
                provider_id: provider_id.to_string(),
                verifier: Some(pkce.verifier),
                state,
                redirect_uri: Some(redirect_uri),
                callback_rx: Some(rx),
                abort: Some(task.abort_handle()),
                config,
                device: None,
                dpop,
            });
            Ok(OAuthStartResult {
                session_id,
                authorize_url,
                user_code: None,
                verification_uri: None,
                flow_kind,
            })
        }
        OAuthFlow::DeviceCodeOpenAi | OAuthFlow::DeviceCodeMinimax => {
            let device_url =
                config
                    .device_url
                    .clone()
                    .ok_or_else(|| HubError::ProviderOAuthFailed {
                        message: "provider has no device authorization endpoint".into(),
                    })?;
            let pkce = generate_pkce()?;
            let scope = config.scopes.join(" ");
            let request = match config.flow {
                OAuthFlow::DeviceCodeOpenAi => client
                    .post(&device_url)
                    .header("Accept", "application/json")
                    .json(&json!({ "client_id": config.client_id, "scope": scope })),
                _ => client
                    .post(&device_url)
                    .header("Accept", "application/json")
                    .form(&[
                        ("client_id", config.client_id.as_str()),
                        ("scope", scope.as_str()),
                        ("code_challenge", pkce.challenge.as_str()),
                        ("code_challenge_method", "S256"),
                    ]),
            };
            let response = request
                .send()
                .await
                .map_err(|_| HubError::ProviderOAuthFailed {
                    message: "device authorization request failed".into(),
                })?;
            if !response.status().is_success() {
                return Err(HubError::ProviderOAuthFailed {
                    message: format!(
                        "device authorization endpoint returned HTTP {}",
                        response.status().as_u16()
                    ),
                });
            }
            let body: Value = response
                .json()
                .await
                .map_err(|_| HubError::ProviderOAuthFailed {
                    message: "device authorization response was not JSON".into(),
                })?;
            let device_code = body["device_code"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| HubError::ProviderOAuthFailed {
                    message: "device authorization response is missing device_code".into(),
                })?
                .to_string();
            let user_code = body["user_code"].as_str().unwrap_or_default().to_string();
            let verification_uri = body["verification_uri"]
                .as_str()
                .or_else(|| body["verification_url"].as_str())
                .or_else(|| body["verificationUri"].as_str())
                .map(str::to_string)
                .unwrap_or_else(|| config.authorize_url.clone());
            let expires_in = body["expires_in"].as_i64().unwrap_or(600).clamp(30, 3600);
            let interval_ms = body["interval"].as_i64().unwrap_or(5).clamp(1, 60) as u64 * 1000;
            let now = hub.clock().now_ms();
            let flow_kind = "device_code".to_string();
            hub.providers().insert_oauth_session(OAuthSession {
                session_id: session_id.clone(),
                workspace_id,
                provider_id: provider_id.to_string(),
                verifier: Some(pkce.verifier),
                state: random_token(32)?,
                redirect_uri: None,
                callback_rx: None,
                abort: None,
                config,
                device: Some(DeviceSession {
                    device_code,
                    interval_ms,
                    expires_at: now + expires_in * 1000,
                }),
                dpop,
            });
            Ok(OAuthStartResult {
                session_id,
                authorize_url: verification_uri.clone(),
                user_code: Some(user_code),
                verification_uri: Some(verification_uri),
                flow_kind,
            })
        }
    }
}

fn auth_headers(
    builder: reqwest::RequestBuilder,
    session: &OAuthSession,
    hub: &Hub,
    method: &str,
    url: &str,
) -> HubResult<reqwest::RequestBuilder> {
    if let Some(dpop) = &session.dpop {
        let proof = dpop.proof(method, url, hub.clock().now_ms(), None)?;
        return Ok(builder.header("DPoP", proof));
    }
    Ok(builder)
}

async fn exchange_code(
    hub: &Hub,
    client: &reqwest::Client,
    session: &OAuthSession,
    code: &str,
) -> HubResult<StoredCredential> {
    let now = hub.clock().now_ms();
    let token_url = &session.config.token_url;
    match session.config.flow {
        OAuthFlow::OpenRouterPkce => {
            let response = client
                .post(token_url)
                .header("Accept", "application/json")
                .json(&json!({
                    "code": code,
                    "code_verifier": session.verifier.as_deref().unwrap_or_default(),
                }))
                .send()
                .await
                .map_err(|_| HubError::ProviderOAuthFailed {
                    message: "OpenRouter key exchange request failed".into(),
                })?;
            if !response.status().is_success() {
                return Err(HubError::ProviderOAuthFailed {
                    message: format!(
                        "OpenRouter key exchange returned HTTP {}",
                        response.status().as_u16()
                    ),
                });
            }
            let token: TokenResponse =
                response
                    .json()
                    .await
                    .map_err(|_| HubError::ProviderOAuthFailed {
                        message: "OpenRouter key exchange response was not JSON".into(),
                    })?;
            let key = token.key.filter(|key| !key.is_empty()).ok_or_else(|| {
                HubError::ProviderOAuthFailed {
                    message: "OpenRouter key exchange did not return a key".into(),
                }
            })?;
            Ok(StoredCredential {
                kind: "api_key".into(),
                api_key: Some(key),
                updated_at: now,
                ..Default::default()
            })
        }
        _ => {
            let mut form: Vec<(&str, &str)> = vec![
                ("grant_type", "authorization_code"),
                ("code", code),
                ("client_id", session.config.client_id.as_str()),
                (
                    "code_verifier",
                    session.verifier.as_deref().unwrap_or_default(),
                ),
            ];
            if let Some(redirect) = session.redirect_uri.as_deref() {
                form.push(("redirect_uri", redirect));
            }
            let builder = client
                .post(token_url)
                .header("Accept", "application/json")
                .form(&form);
            let response = auth_headers(builder, session, hub, "POST", token_url)?
                .send()
                .await
                .map_err(|_| HubError::ProviderOAuthFailed {
                    message: "token exchange request failed".into(),
                })?;
            if !response.status().is_success() {
                return Err(HubError::ProviderOAuthFailed {
                    message: format!(
                        "token endpoint returned HTTP {}",
                        response.status().as_u16()
                    ),
                });
            }
            let token: TokenResponse =
                response
                    .json()
                    .await
                    .map_err(|_| HubError::ProviderOAuthFailed {
                        message: "token response was not JSON".into(),
                    })?;
            if let Some(error) = token.error {
                return Err(HubError::ProviderOAuthFailed {
                    message: format!("token endpoint rejected the code ({error})"),
                });
            }
            let access_token = token
                .access_token
                .filter(|value| !value.is_empty())
                .ok_or_else(|| HubError::ProviderOAuthFailed {
                    message: "token response is missing access_token".into(),
                })?;
            let account_label = token.account.as_ref().and_then(|account| {
                account["label"]
                    .as_str()
                    .or_else(|| account["email"].as_str())
                    .map(str::to_string)
            });
            Ok(StoredCredential {
                kind: "oauth".into(),
                access_token: Some(access_token),
                refresh_token: token.refresh_token.filter(|value| !value.is_empty()),
                expires_at: token.expires_in.map(|seconds| now + seconds * 1000),
                token_type: Some(token.token_type.unwrap_or_else(|| "Bearer".into())),
                scope: token.scope,
                account_label,
                dpop_secret_b64: session.dpop.as_ref().map(|key| key.secret_b64.clone()),
                dpop_jwk: session.dpop.as_ref().map(|key| key.jwk.clone()),
                updated_at: now,
                ..Default::default()
            })
        }
    }
}

async fn poll_device_token(
    hub: &Hub,
    client: &reqwest::Client,
    session: OAuthSession,
    device: DeviceSession,
) -> HubResult<StoredCredential> {
    let now = hub.clock().now_ms();
    let token_url = session.config.token_url.clone();
    let scope = session.config.scopes.join(" ");
    loop {
        if hub.clock().now_ms() >= device.expires_at {
            return Err(HubError::ProviderOAuthFailed {
                message: "device code expired before sign-in completed".into(),
            });
        }
        let request = match session.config.flow {
            OAuthFlow::DeviceCodeOpenAi => client
                .post(&token_url)
                .header("Accept", "application/json")
                .json(&json!({
                    "client_id": session.config.client_id,
                    "device_code": device.device_code,
                    "grant_type": "urn:ietf:params:oauth:grant-type:device_code",
                })),
            _ => {
                let mut form: Vec<(&str, &str)> = vec![
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                    ("device_code", device.device_code.as_str()),
                    ("client_id", session.config.client_id.as_str()),
                    (
                        "code_verifier",
                        session.verifier.as_deref().unwrap_or_default(),
                    ),
                ];
                if !scope.is_empty() {
                    form.push(("scope", scope.as_str()));
                }
                client
                    .post(&token_url)
                    .header("Accept", "application/json")
                    .form(&form)
            }
        };
        let response = auth_headers(request, &session, hub, "POST", &token_url)?
            .send()
            .await
            .map_err(|_| HubError::ProviderOAuthFailed {
                message: "device token request failed".into(),
            })?;
        let status = response.status();
        let body: Value = response.json().await.unwrap_or_else(|_| json!({}));
        if status.is_success() {
            let token: TokenResponse = serde_json::from_value(body).unwrap_or(TokenResponse {
                access_token: None,
                refresh_token: None,
                expires_in: None,
                token_type: None,
                scope: None,
                key: None,
                error: None,
                account: None,
            });
            if let Some(error) = token.error {
                match error.as_str() {
                    "authorization_pending" => {
                        tokio::time::sleep(Duration::from_millis(device.interval_ms)).await;
                        continue;
                    }
                    "slow_down" => {
                        tokio::time::sleep(Duration::from_millis(device.interval_ms + 5_000)).await;
                        continue;
                    }
                    other => {
                        return Err(HubError::ProviderOAuthFailed {
                            message: format!("device sign-in was rejected ({other})"),
                        });
                    }
                }
            }
            let access_token = token
                .access_token
                .filter(|value| !value.is_empty())
                .ok_or_else(|| HubError::ProviderOAuthFailed {
                    message: "device token response is missing access_token".into(),
                })?;
            return Ok(StoredCredential {
                kind: "oauth".into(),
                access_token: Some(access_token),
                refresh_token: token.refresh_token.filter(|value| !value.is_empty()),
                expires_at: token.expires_in.map(|seconds| now + seconds * 1000),
                token_type: Some(token.token_type.unwrap_or_else(|| "Bearer".into())),
                scope: token.scope,
                dpop_secret_b64: session.dpop.as_ref().map(|key| key.secret_b64.clone()),
                dpop_jwk: session.dpop.as_ref().map(|key| key.jwk.clone()),
                updated_at: now,
                ..Default::default()
            });
        }
        let error_code = body["error"].as_str().unwrap_or_default();
        match error_code {
            "authorization_pending" => {}
            "slow_down" => {
                tokio::time::sleep(Duration::from_millis(device.interval_ms + 5_000)).await;
                continue;
            }
            "expired_token" => {
                return Err(HubError::ProviderOAuthFailed {
                    message: "device code expired before sign-in completed".into(),
                });
            }
            "access_denied" => {
                return Err(HubError::ProviderOAuthFailed {
                    message: "device sign-in was denied".into(),
                });
            }
            _ => {
                return Err(HubError::ProviderOAuthFailed {
                    message: format!("device token endpoint returned HTTP {}", status.as_u16()),
                });
            }
        }
        tokio::time::sleep(Duration::from_millis(device.interval_ms)).await;
    }
}

/// Finish a pending sign-in session and exchange the code for tokens. No DB or
/// keychain writes happen here; call [`store_credential`] afterwards.
pub async fn oauth_complete_exchange(
    hub: &Hub,
    client: &reqwest::Client,
    session_id: &str,
    manual_code: Option<&str>,
) -> HubResult<OAuthCompletion> {
    let mut session = hub
        .providers()
        .take_oauth_session(session_id)
        .ok_or_else(|| HubError::ProviderOAuthSessionNotFound {
            session_id: session_id.to_string(),
        })?;
    let flow_kind = session.config.flow.flow_kind().to_string();

    if let Some(device) = session.device.as_ref().map(|d| DeviceSession {
        device_code: d.device_code.clone(),
        interval_ms: d.interval_ms,
        expires_at: d.expires_at,
    }) {
        let workspace_id = session.workspace_id;
        let provider_id = session.provider_id.clone();
        let credential = poll_device_token(hub, client, session, device).await?;
        return Ok(OAuthCompletion {
            workspace_id,
            provider_id,
            credential,
            flow_kind,
        });
    }

    let workspace_id = session.workspace_id;
    let provider_id = session.provider_id.clone();
    let expected_state = if session.config.flow == OAuthFlow::OpenRouterPkce {
        None
    } else {
        Some(session.state.as_str())
    };

    let code = match manual_code.filter(|value| !value.trim().is_empty()) {
        Some(manual) => {
            if let Some(abort) = &session.abort {
                abort.abort();
            }
            parse_manual_code(manual, expected_state).map_err(|message| {
                HubError::ProviderOAuthFailed {
                    message: format!("manual code rejected: {message}"),
                }
            })?
        }
        None => {
            let rx = session
                .callback_rx
                .take()
                .ok_or_else(|| HubError::ProviderOAuthFailed {
                    message: "sign-in session has no callback listener".into(),
                })?;
            let outcome = tokio::time::timeout(Duration::from_secs(300), rx)
                .await
                .map_err(|_| HubError::ProviderOAuthFailed {
                    message: "timed out waiting for the browser callback".into(),
                })?
                .map_err(|_| HubError::ProviderOAuthFailed {
                    message: "sign-in session was cancelled".into(),
                })?;
            outcome.map_err(|message| HubError::ProviderOAuthFailed {
                message: format!("sign-in callback failed: {message}"),
            })?
        }
    };

    let credential = exchange_code(hub, client, &session, &code).await?;
    Ok(OAuthCompletion {
        workspace_id,
        provider_id,
        credential,
        flow_kind,
    })
}

/// Cancel a pending sign-in session and stop its loopback listener.
pub fn oauth_cancel(hub: &Hub, session_id: &str) -> HubResult<()> {
    if hub.providers().cancel_oauth_session(session_id) {
        Ok(())
    } else {
        Err(HubError::ProviderOAuthSessionNotFound {
            session_id: session_id.to_string(),
        })
    }
}

// ---------------------------------------------------------------------------
// Local CLI import (explicit human action only)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliHint {
    pub provider_id: String,
    pub kind: String,
    pub path: String,
    pub available: bool,
}

fn home_dir(home: Option<&Path>) -> Option<PathBuf> {
    if let Some(home) = home {
        return Some(home.to_path_buf());
    }
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn cli_paths(home: &Path) -> [(&'static str, &'static str, PathBuf); 3] {
    [
        ("openai", "codex", home.join(".codex").join("auth.json")),
        (
            "anthropic",
            "claude",
            home.join(".claude").join(".credentials.json"),
        ),
        (
            "google",
            "gemini",
            home.join(".gemini").join("oauth_creds.json"),
        ),
    ]
}

/// Detect local CLI auth files by metadata only. Never reads file contents.
pub fn cli_hints(home: Option<&Path>) -> Vec<CliHint> {
    let Some(home) = home_dir(home) else {
        return Vec::new();
    };
    cli_paths(&home)
        .into_iter()
        .map(|(provider_id, kind, path)| {
            let available = std::fs::metadata(&path)
                .map(|meta| meta.is_file())
                .unwrap_or(false);
            CliHint {
                provider_id: provider_id.to_string(),
                kind: kind.to_string(),
                path: path.to_string_lossy().into_owned(),
                available,
            }
        })
        .collect()
}

fn read_json_file(path: &Path) -> HubResult<Value> {
    let text = std::fs::read_to_string(path).map_err(|_| HubError::ProviderOAuthFailed {
        message: "CLI session file is missing or unreadable".into(),
    })?;
    serde_json::from_str(&text).map_err(|_| HubError::ProviderOAuthFailed {
        message: "CLI session file is not valid JSON".into(),
    })
}

/// Explicit one-click local CLI import into the Keychain.
pub fn cli_import(
    hub: &Hub,
    workspace_id: WorkspaceId,
    provider_id: &str,
    home: Option<&Path>,
) -> HubResult<StoredCredential> {
    let home = home_dir(home).ok_or_else(|| HubError::ProviderOAuthFailed {
        message: "home directory could not be resolved".into(),
    })?;
    let paths = cli_paths(&home);
    let (_, kind, path) = paths
        .iter()
        .find(|(id, _, _)| *id == provider_id)
        .ok_or_else(|| HubError::ProviderOAuthFailed {
            message: "this provider has no local CLI session to import".into(),
        })?;
    let now = hub.clock().now_ms();
    let imported_from = path.to_string_lossy().into_owned();

    let credential = match *kind {
        "codex" => {
            let value = read_json_file(path)?;
            let api_key = value["OPENAI_API_KEY"]
                .as_str()
                .filter(|key| !key.trim().is_empty())
                .map(str::to_string);
            if let Some(api_key) = api_key {
                StoredCredential {
                    kind: "api_key".into(),
                    api_key: Some(api_key),
                    account_label: value["tokens"]["account_id"].as_str().map(str::to_string),
                    imported_from: Some(imported_from),
                    updated_at: now,
                    ..Default::default()
                }
            } else {
                let access_token = value["tokens"]["access_token"]
                    .as_str()
                    .filter(|token| !token.is_empty())
                    .ok_or_else(|| HubError::ProviderOAuthFailed {
                        message: "Codex session has no access token".into(),
                    })?;
                StoredCredential {
                    kind: "cli_import".into(),
                    access_token: Some(access_token.to_string()),
                    refresh_token: value["tokens"]["refresh_token"]
                        .as_str()
                        .filter(|token| !token.is_empty())
                        .map(str::to_string),
                    account_label: value["tokens"]["account_id"].as_str().map(str::to_string),
                    imported_from: Some(imported_from),
                    updated_at: now,
                    ..Default::default()
                }
            }
        }
        "claude" => {
            let value = read_json_file(path)?;
            let oauth = &value["claudeAiOauth"];
            let access_token = oauth["accessToken"]
                .as_str()
                .filter(|token| !token.is_empty())
                .ok_or_else(|| HubError::ProviderOAuthFailed {
                    message: "Claude session has no access token".into(),
                })?;
            StoredCredential {
                kind: "cli_import".into(),
                access_token: Some(access_token.to_string()),
                refresh_token: oauth["refreshToken"]
                    .as_str()
                    .filter(|token| !token.is_empty())
                    .map(str::to_string),
                expires_at: oauth["expiresAt"].as_i64(),
                scope: oauth["scopes"].as_array().map(|values| {
                    values
                        .iter()
                        .filter_map(|value| value.as_str())
                        .collect::<Vec<_>>()
                        .join(" ")
                }),
                imported_from: Some(imported_from),
                updated_at: now,
                ..Default::default()
            }
        }
        _ => {
            let value = read_json_file(path)?;
            let access_token = value["access_token"]
                .as_str()
                .filter(|token| !token.is_empty())
                .ok_or_else(|| HubError::ProviderOAuthFailed {
                    message: "Gemini session has no access token".into(),
                })?;
            StoredCredential {
                kind: "cli_import".into(),
                access_token: Some(access_token.to_string()),
                refresh_token: value["refresh_token"]
                    .as_str()
                    .filter(|token| !token.is_empty())
                    .map(str::to_string),
                expires_at: value["expiry_date"].as_i64(),
                token_type: value["token_type"].as_str().map(str::to_string),
                scope: value["scope"].as_str().map(str::to_string),
                imported_from: Some(imported_from),
                updated_at: now,
                ..Default::default()
            }
        }
    };
    store_credential(
        hub,
        workspace_id,
        provider_id,
        &credential,
        "provider.cli_imported",
    )?;
    Ok(credential)
}

// ---------------------------------------------------------------------------
// Token refresh (single-flight, 60 s pre-expiry buffer)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshStyle {
    Form,
    Json,
}

#[derive(Debug, Clone)]
pub struct RefreshConfig {
    pub token_url: String,
    pub client_id: String,
    pub scopes: Vec<String>,
    pub style: RefreshStyle,
    pub use_dpop: bool,
}

pub fn refresh_config_for(provider_id: &str) -> Option<RefreshConfig> {
    match provider_id {
        "anthropic" => Some(RefreshConfig {
            token_url: "https://console.anthropic.com/v1/oauth/token".into(),
            client_id: "9d1c250a-e61b-44d9-88ed-5944d1962f5e".into(),
            scopes: vec![],
            style: RefreshStyle::Form,
            use_dpop: false,
        }),
        "google" => Some(RefreshConfig {
            token_url: "https://oauth2.googleapis.com/token".into(),
            client_id: "681255809395-oo8ft2oprdrnp9e3aqf6av3hmdib135j.apps.googleusercontent.com"
                .into(),
            scopes: vec![],
            style: RefreshStyle::Form,
            use_dpop: true,
        }),
        "openai" => Some(RefreshConfig {
            token_url: "https://auth.openai.com/oauth/token".into(),
            client_id: "app_EMoamEEZ73f0CkXaXp7hrann".into(),
            scopes: vec!["openid".into(), "profile".into(), "email".into()],
            style: RefreshStyle::Json,
            use_dpop: false,
        }),
        "minimax" => Some(RefreshConfig {
            token_url: "https://api.minimax.io/v1/oauth/token".into(),
            client_id: "minimax-desktop".into(),
            scopes: vec![],
            style: RefreshStyle::Form,
            use_dpop: false,
        }),
        _ => None,
    }
}

fn dpop_from_credential(credential: &StoredCredential) -> HubResult<Option<DpopKey>> {
    match (
        credential.dpop_secret_b64.as_deref(),
        credential.dpop_jwk.as_ref(),
    ) {
        (Some(secret), Some(jwk)) => Ok(Some(DpopKey::from_secret(secret, jwk.clone())?)),
        _ => Ok(None),
    }
}

/// Return a valid access token, refreshing it once across concurrent callers
/// when it is within [`REFRESH_BUFFER_MS`] of expiry.
pub async fn ensure_fresh_access_token(
    hub: Arc<Hub>,
    client: &reqwest::Client,
    provider_id: &str,
    config: &RefreshConfig,
) -> HubResult<String> {
    let lock = hub.providers().refresh_lock(provider_id);
    let _guard = lock.lock().await;

    let provider_id_owned = provider_id.to_string();
    let credential = crate::blocking(hub.clone(), move |hub| {
        load_credential(hub.secrets(), &provider_id_owned)
    })
    .await?
    .ok_or_else(|| HubError::ProviderNotConnected {
        provider_id: provider_id.to_string(),
    })?;

    let now = hub.clock().now_ms();
    if let Some(access) = credential.access_token.as_deref() {
        let still_fresh = match credential.expires_at {
            None => true,
            Some(expires_at) => expires_at > now + REFRESH_BUFFER_MS,
        };
        if still_fresh {
            return Ok(access.to_string());
        }
    }

    let refresh_token = credential
        .refresh_token
        .clone()
        .filter(|token| !token.is_empty())
        .ok_or_else(|| HubError::ProviderAuthExpired {
            provider_id: provider_id.to_string(),
        })?;

    let mut dpop = if config.use_dpop {
        match dpop_from_credential(&credential)? {
            Some(key) => Some(key),
            None => Some(DpopKey::generate()?),
        }
    } else {
        None
    };

    let token_url = config.token_url.clone();
    let builder = match config.style {
        RefreshStyle::Json => client
            .post(&token_url)
            .header("Accept", "application/json")
            .json(&json!({
                "client_id": config.client_id,
                "grant_type": "refresh_token",
                "refresh_token": refresh_token,
                "scope": config.scopes.join(" "),
            })),
        RefreshStyle::Form => client
            .post(&token_url)
            .header("Accept", "application/json")
            .form(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token.as_str()),
                ("client_id", config.client_id.as_str()),
            ]),
    };
    let builder = if let Some(key) = &dpop {
        builder.header("DPoP", key.proof("POST", &token_url, now, None)?)
    } else {
        builder
    };
    let response = builder
        .send()
        .await
        .map_err(|_| HubError::ProviderUpstreamFailed {
            message: "token refresh request failed".into(),
        })?;
    let status = response.status();
    if status.as_u16() == 401 || status.as_u16() == 403 {
        record_auth_expired(&hub, provider_id);
        return Err(HubError::ProviderAuthExpired {
            provider_id: provider_id.to_string(),
        });
    }
    if !status.is_success() {
        return Err(HubError::ProviderUpstreamFailed {
            message: format!("token refresh returned HTTP {}", status.as_u16()),
        });
    }
    let token: TokenResponse =
        response
            .json()
            .await
            .map_err(|_| HubError::ProviderUpstreamFailed {
                message: "token refresh response was not JSON".into(),
            })?;
    let access_token = token
        .access_token
        .filter(|value| !value.is_empty())
        .ok_or_else(|| HubError::ProviderAuthExpired {
            provider_id: provider_id.to_string(),
        })?;
    let mut updated = credential.clone();
    updated.access_token = Some(access_token.clone());
    if let Some(new_refresh) = token.refresh_token.filter(|value| !value.is_empty()) {
        updated.refresh_token = Some(new_refresh);
    }
    updated.expires_at = token.expires_in.map(|seconds| now + seconds * 1000);
    if let Some(key) = dpop.take() {
        updated.dpop_secret_b64 = Some(key.secret_b64);
        updated.dpop_jwk = Some(key.jwk);
    }
    updated.updated_at = now;

    let provider_id_owned = provider_id.to_string();
    crate::blocking(hub.clone(), move |hub| {
        save_credential(hub.secrets(), &provider_id_owned, &updated)?;
        hub.db().write(|tx| {
            audit::append(
                tx,
                AuditEntry::new(
                    now,
                    ActorType::System,
                    "provider.token_refreshed",
                    "provider",
                )
                .entity_id(&provider_id_owned)
                .payload(json!({ "provider_id": provider_id_owned })),
            )?;
            Ok(())
        })
    })
    .await?;

    Ok(access_token)
}

/// Auth material passed to the transport layer.
#[derive(Debug, Clone, Default)]
pub struct RequestAuth {
    pub api_key: Option<String>,
    pub bearer: Option<String>,
}

impl RequestAuth {
    pub fn is_empty(&self) -> bool {
        self.api_key.is_none() && self.bearer.is_none()
    }
}

/// Resolve request auth for a provider, refreshing OAuth tokens when needed.
pub async fn resolve_auth(
    hub: Arc<Hub>,
    client: &reqwest::Client,
    provider_id: &str,
    requires_key: bool,
) -> HubResult<RequestAuth> {
    let provider_id_owned = provider_id.to_string();
    let credential = crate::blocking(hub.clone(), move |hub| {
        load_credential(hub.secrets(), &provider_id_owned)
    })
    .await?;
    let Some(credential) = credential else {
        if requires_key {
            return Err(HubError::ProviderNotConnected {
                provider_id: provider_id.to_string(),
            });
        }
        return Ok(RequestAuth::default());
    };

    if credential.kind == "api_key" {
        let api_key = credential
            .api_key
            .ok_or_else(|| HubError::ProviderAuthExpired {
                provider_id: provider_id.to_string(),
            })?;
        return Ok(RequestAuth {
            api_key: Some(api_key),
            bearer: None,
        });
    }

    if let Some(access) = credential.access_token.as_deref() {
        let now = hub.clock().now_ms();
        let expiring = credential
            .expires_at
            .is_some_and(|expires_at| expires_at <= now + REFRESH_BUFFER_MS);
        if expiring
            && credential.refresh_token.is_some()
            && let Some(config) = refresh_config_for(provider_id)
        {
            let fresh =
                ensure_fresh_access_token(hub.clone(), client, provider_id, &config).await?;
            return Ok(RequestAuth {
                api_key: None,
                bearer: Some(fresh),
            });
        }
        if expiring && credential.refresh_token.is_none() {
            return Err(HubError::ProviderAuthExpired {
                provider_id: provider_id.to_string(),
            });
        }
        return Ok(RequestAuth {
            api_key: None,
            bearer: Some(access.to_string()),
        });
    }

    Err(HubError::ProviderAuthExpired {
        provider_id: provider_id.to_string(),
    })
}

/// Build request auth as if an API key header/bearer pair were passed. Used by
/// tests and internal callers that already hold the token.
pub fn auth_from_key(key: &str) -> RequestAuth {
    RequestAuth {
        api_key: Some(key.to_string()),
        bearer: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn pkce_s256_matches_rfc7636_vector() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            pkce_s256(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        let pair = generate_pkce().unwrap();
        assert!(pair.verifier.len() >= 43);
        assert_ne!(pair.verifier, pair.challenge);
    }

    #[test]
    fn masks_api_keys_without_revealing_them() {
        assert_eq!(mask_key("sk-proj-abcdef01234567894f2a"), "sk-••••4f2a");
        assert_eq!(mask_key("sk-1234567890abcdef4f2a"), "sk-••••4f2a");
        assert_eq!(mask_key("short"), "••••");
        let masked = mask_key("AIzaSyD-EXAMPLEKEY-0123456789");
        assert!(!masked.contains("EXAMPLEKEY"));
        assert!(masked.ends_with("6789"));
    }

    #[test]
    fn parse_callback_validates_state_and_code() {
        let ok = parse_callback_target("/callback?code=abc123&state=s1", Some("s1")).unwrap();
        assert_eq!(ok, "abc123");
        assert!(parse_callback_target("/callback?code=abc&state=other", Some("s1")).is_err());
        assert!(
            parse_callback_target("/callback?error=access_denied&state=s1", Some("s1")).is_err()
        );
        assert!(parse_callback_target("/callback?state=s1", Some("s1")).is_err());
        assert_eq!(
            parse_manual_code(
                "http://127.0.0.1:5555/callback?code=xyz&state=s1",
                Some("s1")
            )
            .unwrap(),
            "xyz"
        );
        assert_eq!(parse_manual_code("bare-code", None).unwrap(), "bare-code");
    }

    #[test]
    fn manual_code_url_state_mismatch_is_rejected() {
        assert!(
            parse_manual_code(
                "http://127.0.0.1:5555/callback?code=xyz&state=bad",
                Some("s1")
            )
            .is_err()
        );
    }

    #[test]
    fn authorize_url_contains_pkce_parameters() {
        let config = OAuthConfig {
            flow: OAuthFlow::PkceLoopback,
            client_id: "client-1".into(),
            authorize_url: "https://auth.example.com/authorize".into(),
            token_url: "https://auth.example.com/token".into(),
            device_url: None,
            scopes: vec!["openid".into(), "profile".into()],
            use_dpop: false,
        };
        let url = build_authorize_url(
            "anthropic",
            &config,
            "http://127.0.0.1:4321/callback",
            "state-1",
            "challenge-1",
        )
        .unwrap();
        let parsed = url::Url::parse(&url).unwrap();
        let params: BTreeMap<String, String> = parsed.query_pairs().into_owned().collect();
        assert_eq!(
            params.get("response_type").map(String::as_str),
            Some("code")
        );
        assert_eq!(
            params.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
        assert_eq!(
            params.get("code_challenge").map(String::as_str),
            Some("challenge-1")
        );
        assert_eq!(params.get("state").map(String::as_str), Some("state-1"));
        assert_eq!(
            params.get("client_id").map(String::as_str),
            Some("client-1")
        );
        assert_eq!(
            params.get("scope").map(String::as_str),
            Some("openid profile")
        );
        assert_eq!(
            params.get("redirect_uri").map(String::as_str),
            Some("http://127.0.0.1:4321/callback")
        );
    }

    #[test]
    fn openrouter_authorize_url_uses_callback_url() {
        let config = OAuthConfig {
            flow: OAuthFlow::OpenRouterPkce,
            client_id: String::new(),
            authorize_url: "https://openrouter.ai/auth".into(),
            token_url: "https://openrouter.ai/api/v1/auth/keys".into(),
            device_url: None,
            scopes: vec![],
            use_dpop: false,
        };
        let url = build_authorize_url(
            "openrouter",
            &config,
            "http://127.0.0.1:5555/callback",
            "state",
            "challenge",
        )
        .unwrap();
        assert!(url.contains("callback_url="));
        assert!(url.contains("code_challenge=challenge"));
        assert!(!url.contains("client_id="));
    }
}
