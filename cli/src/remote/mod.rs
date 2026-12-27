//! The hosted MCP server: Takt's tools over the web, for assistants that
//! can't run a local process (Claude and ChatGPT on the web and on phones),
//! signed in to the user's own Takt account. `docs/remote-mcp.md` is the
//! whole picture; in short:
//!
//! - **Transport**: MCP's Streamable HTTP, `POST /mcp`, answered with plain
//!   JSON. No server-sent stream (`GET /mcp` is 405, which the spec allows):
//!   the tools only answer, and Cloud Run bills while a request is open.
//!   Stateless: no `Mcp-Session-Id`, so any instance can take any request.
//! - **Sign-in**: OAuth 2.1, with the Supabase project the apps sign in
//!   with as the authorization server. `/mcp` without a valid token answers
//!   401 with `WWW-Authenticate` naming this server's protected-resource
//!   metadata (RFC 9728), which names Supabase; the client registers itself
//!   there, sends the user through Google, Apple or email sign-in and the
//!   consent page (`site/oauth/consent/`), and comes back with a token.
//! - **Payment**: Takt Sync. The workspace is the account's synced one, and
//!   the sync server answers `402` to an account without the subscription,
//!   which a tool call passes on as its error. No second check to keep in
//!   step with the first.
//! - **The work**: `accounts.rs` keeps each account's workspace as a device
//!   of the account and syncs around every call; `host.rs` says which tools
//!   are offered. The JSON-RPC itself is the stdio server's (`mcp::respond`).

mod accounts;
mod auth;
mod host;

pub use accounts::{Accounts, SyncServer};
pub use auth::{MultiVerifier, Verifier};

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// The most a request body may be: tool arguments are small.
const MAX_BODY: usize = 4 * 1024 * 1024;

/// The server's settings, from the environment (`docs/remote-mcp.md`).
#[derive(Debug, Clone)]
pub struct Config {
    pub port: u16,
    /// Auth base URLs whose access tokens are accepted (e.g.
    /// `https://auth.example.com`, `https://<ref>.supabase.co`), from
    /// `AUTH_URLS` (comma-separated), falling back to `AUTH_URL`, then
    /// `SUPABASE_URL`. The first entry is the primary issuer advertised in
    /// the protected-resource metadata.
    pub auth_urls: Vec<String>,
    /// Optional HS256 JWT secret (e.g. `GOTRUE_JWT_SECRET` or legacy Supabase
    /// secret), from `AUTH_JWT_SECRET` falling back to `SUPABASE_JWT_SECRET`.
    pub jwt_secret: Option<String>,
    /// The sync server, e.g. `https://api.takt.maybeitssoftware.co.uk`.
    pub sync_url: String,
    /// This server's public address, e.g. `https://mcp.takt…`; without it,
    /// taken from each request's `Host`, as `https`.
    pub public_url: Option<String>,
    /// Where the accounts' workspaces are kept.
    pub data_dir: PathBuf,
    /// How long an account's workspace is kept after its last call.
    pub idle: Duration,
    /// `REQUIRE_SUBSCRIPTION`: serve only accounts with Takt Sync. Off
    /// unless set, as on the sync server, so a self-hosted one is free.
    pub require_subscription: bool,
}

fn parse_auth_urls(raw: &str) -> Vec<String> {
    let mut urls = Vec::new();
    for entry in raw.split(',') {
        let base = auth::normalise_base(entry);
        if !base.is_empty() && !urls.iter().any(|existing| existing == base) {
            urls.push(base.to_owned());
        }
    }
    urls
}

impl Config {
    pub fn from_env() -> Result<Config, String> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// The first configured auth base URL, advertised in the
    /// protected-resource metadata as the sole authorization server.
    pub fn primary_auth_url(&self) -> &str {
        self.auth_urls.first().map(String::as_str).unwrap_or("")
    }

    pub(crate) fn from_lookup<F>(lookup: F) -> Result<Config, String>
    where
        F: Fn(&str) -> Option<String>,
    {
        let var = |key: &str| {
            lookup(key)
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        let required = |key: &str| var(key).ok_or_else(|| format!("{key} is required"));
        let auth_urls = match var("AUTH_URLS") {
            Some(raw) => parse_auth_urls(&raw),
            None => var("AUTH_URL")
                .or_else(|| var("SUPABASE_URL"))
                .as_deref()
                .map(parse_auth_urls)
                .unwrap_or_default(),
        };
        if auth_urls.is_empty() {
            return Err("AUTH_URLS, AUTH_URL, or SUPABASE_URL is required".to_owned());
        }
        Ok(Config {
            port: var("PORT")
                .map(|port| port.parse().map_err(|_| "PORT is not a port".to_owned()))
                .transpose()?
                .unwrap_or(8080),
            auth_urls,
            jwt_secret: var("AUTH_JWT_SECRET").or_else(|| var("SUPABASE_JWT_SECRET")),
            sync_url: required("SYNC_SERVER_URL")?,
            public_url: var("PUBLIC_URL").map(|url| url.trim_end_matches('/').to_owned()),
            data_dir: var("DATA_DIR")
                .map_or_else(|| std::env::temp_dir().join("takt-mcp"), PathBuf::from),
            idle: Duration::from_secs(
                var("IDLE_SECONDS")
                    .and_then(|seconds| seconds.parse().ok())
                    .unwrap_or(30 * 60),
            ),
            require_subscription: var("REQUIRE_SUBSCRIPTION").is_some_and(|flag| {
                matches!(
                    flag.to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                )
            }),
        })
    }
}

pub struct AppState {
    pub config: Config,
    pub verifier: MultiVerifier,
    /// Whose each agent token is, as the sync server said lately.
    pub agent_tokens: auth::AgentTokens,
    /// The sync server, asked whose an agent token is.
    pub sync: SyncServer,
    pub accounts: Accounts,
}

/// One log line, as JSON, which Cloud Run reads as structured.
pub fn log(severity: &str, message: &str) {
    eprintln!(
        "{}",
        json!({ "severity": severity.to_ascii_uppercase(), "message": message })
    );
}

pub fn state(config: Config) -> Arc<AppState> {
    let verifier = MultiVerifier::for_projects(&config.auth_urls, config.jwt_secret.as_deref());
    let accounts = Accounts::new(
        config.data_dir.clone(),
        SyncServer {
            url: config.sync_url.clone(),
        },
        config.idle,
        config.require_subscription,
    );
    let sync = SyncServer {
        url: config.sync_url.clone(),
    };
    Arc::new(AppState {
        config,
        verifier,
        agent_tokens: auth::AgentTokens::default(),
        sync,
        accounts,
    })
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(home))
        .route("/health", get(health))
        .route(
            "/.well-known/oauth-protected-resource",
            get(protected_resource),
        )
        // RFC 9728's path-suffixed form, which some clients ask for first.
        .route(
            "/.well-known/oauth-protected-resource/mcp",
            get(protected_resource),
        )
        .route("/mcp", get(no_stream).post(mcp).delete(no_stream))
        .layer(axum::extract::DefaultBodyLimit::max(MAX_BODY))
        .with_state(state)
}

/// This server's address as the client reached it.
fn base_url(state: &AppState, headers: &HeaderMap) -> String {
    if let Some(url) = &state.config.public_url {
        return url.clone();
    }
    let host = headers
        .get(header::HOST)
        .and_then(|host| host.to_str().ok())
        .unwrap_or("localhost");
    let scheme = if host.starts_with("localhost") || host.starts_with("127.0.0.1") {
        "http"
    } else {
        "https"
    };
    format!("{scheme}://{host}")
}

/// RFC 9728: what this resource is and who issues its tokens.
pub fn resource_metadata(base: &str, auth_url: &str) -> Value {
    json!({
        "resource": format!("{base}/mcp"),
        "resource_name": "Takt",
        "authorization_servers": [format!("{}/auth/v1", auth::normalise_base(auth_url))],
        "bearer_methods_supported": ["header"],
        "scopes_supported": ["openid", "email", "profile", "offline_access"],
        "resource_documentation": "https://takt.maybeitssoftware.co.uk/",
    })
}

async fn protected_resource(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let base = base_url(&state, &headers);
    (
        [(header::CACHE_CONTROL, "public, max-age=3600")],
        axum::Json(resource_metadata(&base, state.config.primary_auth_url())),
    )
        .into_response()
}

async fn health(State(state): State<Arc<AppState>>) -> Response {
    axum::Json(json!({ "ok": true, "accounts": state.accounts.held() })).into_response()
}

async fn home(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let base = base_url(&state, &headers);
    format!(
        "Takt's MCP server.\n\nAdd {base}/mcp to your assistant as a custom connector \
         (in Claude: Settings → Connectors → Add custom connector), then sign in with your \
         Takt account. It needs Takt Sync.\n"
    )
    .into_response()
}

async fn no_stream() -> Response {
    (
        StatusCode::METHOD_NOT_ALLOWED,
        [(header::ALLOW, "POST")],
        "This server answers POST /mcp with JSON and keeps no stream open.",
    )
        .into_response()
}

/// The 401 that starts a client's sign-in: RFC 9728's pointer to the
/// metadata, and `invalid_token` when a token was sent and refused.
fn unauthorized(base: &str, had_token: bool) -> Response {
    let mut challenge =
        format!("Bearer resource_metadata=\"{base}/.well-known/oauth-protected-resource\"");
    if had_token {
        challenge.push_str(", error=\"invalid_token\"");
    }
    let mut response = (
        StatusCode::UNAUTHORIZED,
        axum::Json(
            json!({ "error": "unauthorized", "message": "Sign in to Takt to use this server." }),
        ),
    )
        .into_response();
    if let Ok(value) = HeaderValue::from_str(&challenge) {
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, value);
    }
    response
}

async fn mcp(State(state): State<Arc<AppState>>, headers: HeaderMap, body: Bytes) -> Response {
    let base = base_url(&state, &headers);
    let authorization = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("-")
        .to_owned();
    let accept = headers
        .get(header::ACCEPT)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("-")
        .to_owned();
    // Everything from here blocks — the key fetch, the sync server, SQLite —
    // so it runs on the blocking pool, one thread per request.
    let worker = tokio::task::spawn_blocking(move || {
        let Some(token) = auth::bearer(authorization.as_deref()).map(str::to_owned) else {
            log("info", &format!("mcp 401 missing_token ua={user_agent}"));
            return unauthorized(&base, false);
        };
        // An agent token (`docs/agent-auth.md`) is the sync server's to
        // check; anything else must be a Supabase token for this project.
        let caller = if auth::is_agent_token(&token) {
            match state
                .agent_tokens
                .caller(&token, |token| state.sync.account_of(token))
            {
                Ok(caller) => caller,
                Err(accounts::SyncFail::Unauthorized) => {
                    log(
                        "warn",
                        &format!("mcp 401 invalid_agent_token ua={user_agent}"),
                    );
                    return unauthorized(&base, true);
                }
                Err(error) => {
                    log(
                        "warn",
                        &format!("checking an agent token: {}", error.message()),
                    );
                    return (
                        StatusCode::BAD_GATEWAY,
                        axum::Json(json!({
                            "error": "unavailable",
                            "message": "Takt couldn't check this token just now. Try again shortly.",
                        })),
                    )
                        .into_response();
                }
            }
        } else {
            let Some(caller) = state.verifier.verify(&token) else {
                log("warn", &format!("mcp 401 invalid_token ua={user_agent}"));
                return unauthorized(&base, true);
            };
            caller
        };
        let Ok(message) = serde_json::from_slice::<Value>(&body) else {
            log("warn", &format!("mcp 400 invalid_json ua={user_agent}"));
            return (
                StatusCode::BAD_REQUEST,
                axum::Json(json!({
                    "jsonrpc": "2.0", "id": null,
                    "error": { "code": -32700, "message": "Invalid JSON payload." },
                })),
            )
                .into_response();
        };
        let summary = request_summary(&message);
        let host = host::AccountHost {
            accounts: &state.accounts,
            account: caller.account,
            token: &token,
        };
        let replies = answer_all(&host, &message);
        state.accounts.evict_idle();
        match replies {
            None => {
                log(
                    "info",
                    &format!("mcp 202 {summary} ua={user_agent} accept={accept}"),
                );
                StatusCode::ACCEPTED.into_response()
            }
            Some(reply) => {
                let bytes = serde_json::to_vec(&reply).map_or(0, |v| v.len());
                log(
                    "info",
                    &format!("mcp 200 {summary} bytes={bytes} ua={user_agent} accept={accept}"),
                );
                axum::Json(reply).into_response()
            }
        }
    });
    worker.await.unwrap_or_else(|error| {
        log("error", &format!("a request failed: {error}"));
        StatusCode::INTERNAL_SERVER_ERROR.into_response()
    })
}

/// Concise non-sensitive summary of an MCP JSON-RPC message for Cloud Run logs.
fn request_summary(message: &Value) -> String {
    if let Some(batch) = message.as_array() {
        let methods: Vec<&str> = batch
            .iter()
            .filter_map(|m| m.get("method").and_then(Value::as_str))
            .collect();
        return format!("batch({})=[{}]", batch.len(), methods.join(","));
    }
    let method = message
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    match method {
        "initialize" => {
            let proto = message
                .pointer("/params/protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("-");
            let client = message
                .pointer("/params/clientInfo/name")
                .and_then(Value::as_str)
                .unwrap_or("-");
            format!("method=initialize proto={proto} client={client}")
        }
        "tools/call" => {
            let tool = message
                .pointer("/params/name")
                .and_then(Value::as_str)
                .unwrap_or("-");
            format!("method=tools/call tool={tool}")
        }
        other => format!("method={other}"),
    }
}

/// The reply to a message or a batch of them; none when nothing in it
/// wants one (notifications and responses), which is answered `202`.
fn answer_all(host: &impl crate::mcp::ToolHost, message: &Value) -> Option<Value> {
    // Stateless: whatever version `initialize` asks for is echoed, and
    // nothing later depends on it.
    let mut version = "2025-06-18".to_owned();
    match message {
        Value::Array(batch) => {
            let replies: Vec<Value> = batch
                .iter()
                .filter_map(|message| crate::mcp::respond(host, message, &mut version))
                .collect();
            (!replies.is_empty()).then_some(Value::Array(replies))
        }
        message => crate::mcp::respond(host, message, &mut version),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn config_from(pairs: &[(&str, &str)]) -> Result<Config, String> {
        let map: HashMap<&str, String> = pairs.iter().map(|(k, v)| (*k, (*v).to_owned())).collect();
        Config::from_lookup(|key| map.get(key).cloned())
    }

    #[test]
    fn auth_urls_splits_normalises_and_takes_precedence() {
        let cfg = config_from(&[
            (
                "AUTH_URLS",
                " https://auth.takt.example/ , https://ref.supabase.co/auth/v1/ , https://auth.takt.example ",
            ),
            ("AUTH_URL", "https://ignored-auth.example"),
            ("SUPABASE_URL", "https://ignored.supabase.co"),
            ("AUTH_JWT_SECRET", "new-secret"),
            ("SUPABASE_JWT_SECRET", "old-secret"),
            ("SYNC_SERVER_URL", "http://takt-sync:8080"),
        ])
        .expect("config");
        assert_eq!(
            cfg.auth_urls,
            vec!["https://auth.takt.example", "https://ref.supabase.co"]
        );
        assert_eq!(cfg.primary_auth_url(), "https://auth.takt.example");
        assert_eq!(cfg.jwt_secret.as_deref(), Some("new-secret"));
    }

    #[test]
    fn auth_url_works_and_takes_precedence_over_supabase_url() {
        let cfg = config_from(&[
            ("AUTH_URLS", "   "),
            ("AUTH_URL", "https://auth.takt.example"),
            ("SUPABASE_URL", "https://ref.supabase.co"),
            ("AUTH_JWT_SECRET", "new-secret"),
            ("SUPABASE_JWT_SECRET", "old-secret"),
            ("SYNC_SERVER_URL", "http://takt-sync:8080"),
        ])
        .expect("config");
        assert_eq!(cfg.auth_urls, vec!["https://auth.takt.example"]);
        assert_eq!(cfg.primary_auth_url(), "https://auth.takt.example");
        assert_eq!(cfg.jwt_secret.as_deref(), Some("new-secret"));
    }

    #[test]
    fn supabase_url_and_secret_remain_fallbacks() {
        let cfg = config_from(&[
            ("AUTH_URLS", "  "),
            ("AUTH_URL", "   "),
            ("SUPABASE_URL", "https://ref.supabase.co"),
            ("SUPABASE_JWT_SECRET", "legacy-secret"),
            ("SYNC_SERVER_URL", "http://takt-sync:8080"),
        ])
        .expect("config");
        assert_eq!(cfg.auth_urls, vec!["https://ref.supabase.co"]);
        assert_eq!(cfg.primary_auth_url(), "https://ref.supabase.co");
        assert_eq!(cfg.jwt_secret.as_deref(), Some("legacy-secret"));
    }

    #[test]
    fn missing_auth_urls_fails() {
        let err = config_from(&[("SYNC_SERVER_URL", "http://takt-sync:8080")]).unwrap_err();
        assert!(err.contains("AUTH_URLS"));
        assert!(err.contains("AUTH_URL"));
        assert!(err.contains("SUPABASE_URL"));

        let err = config_from(&[
            ("AUTH_URLS", " , , "),
            ("SYNC_SERVER_URL", "http://takt-sync:8080"),
        ])
        .unwrap_err();
        assert!(err.contains("AUTH_URLS"));
    }

    #[test]
    fn the_metadata_names_the_projects_auth_server_and_this_resource() {
        let metadata = resource_metadata("https://mcp.example", "https://ref.supabase.co/");
        assert_eq!(metadata["resource"], json!("https://mcp.example/mcp"));
        assert_eq!(
            metadata["authorization_servers"],
            json!(["https://ref.supabase.co/auth/v1"])
        );
        let gotrue = resource_metadata(
            "https://mcp.example",
            "https://auth.takt.maybeitssoftware.co.uk/auth/v1/",
        );
        assert_eq!(
            gotrue["authorization_servers"],
            json!(["https://auth.takt.maybeitssoftware.co.uk/auth/v1"])
        );
    }

    #[tokio::test]
    async fn protected_resource_metadata_lists_only_the_primary_issuer() {
        let cfg = config_from(&[
            (
                "AUTH_URLS",
                "https://z-primary.example/, https://a-secondary.example/auth/v1/",
            ),
            ("PUBLIC_URL", "https://mcp.example"),
            ("SYNC_SERVER_URL", "http://takt-sync:8080"),
        ])
        .expect("config");
        let app_state = state(cfg);
        assert_eq!(
            app_state.verifier.issuers(),
            vec![
                "https://a-secondary.example/auth/v1",
                "https://z-primary.example/auth/v1",
            ]
        );
        let response = protected_resource(State(app_state), HeaderMap::new()).await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), MAX_BODY)
            .await
            .expect("body");
        let metadata: Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(metadata["resource"], json!("https://mcp.example/mcp"));
        assert_eq!(
            metadata["authorization_servers"],
            json!(["https://z-primary.example/auth/v1"])
        );
    }

    #[test]
    fn a_refusal_points_the_client_at_the_metadata() {
        let response = unauthorized("https://mcp.example", true);
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let challenge = response.headers()[header::WWW_AUTHENTICATE]
            .to_str()
            .expect("ascii");
        assert!(challenge.contains(
            "resource_metadata=\"https://mcp.example/.well-known/oauth-protected-resource\""
        ));
        assert!(challenge.contains("invalid_token"));
    }
}
