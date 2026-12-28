//! An account's devices, signing one out, and deleting the account.
//!
//! Signing in and up happen in Supabase, between the app and Supabase; the
//! server only learns of a device when it registers itself after signing in.

use crate::AppState;
use crate::apple::AppleGrant;
use crate::auth::{Caller, DEVICE_HEADER};
use crate::config::AdminConfig;
use crate::error::{AppError, Result};
use axum::body::Bytes;
use axum::extract::State;
use axum::{Extension, Json};
use chrono::{DateTime, Utc};
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub struct RegisterRequest {
    pub id: Uuid,
    pub name: Option<String>,
    pub platform: Option<String>,
}

/// `POST /v1/devices`: records the calling device on the account, after each
/// sign-in. A device that was on another account moves to this one.
///
/// The body's `id` must be the device the request comes from — the
/// `X-Priority-Device` header, which every client already sends with the same
/// value. Otherwise any signed-in user could name an arbitrary id here and
/// move that device off whichever account it was on.
pub async fn register(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Json(request): Json<RegisterRequest>,
) -> Result<Json<Value>> {
    match caller.device {
        Some(device) if device == request.id => {}
        Some(_) => {
            return Err(AppError::BadRequest(format!(
                "id does not match the {DEVICE_HEADER} header"
            )));
        }
        None => {
            return Err(AppError::BadRequest(format!(
                "registering a device needs the {DEVICE_HEADER} header"
            )));
        }
    }
    sqlx::query(
        "INSERT INTO devices (id, account_id, name, platform, created_at, last_seen_at) \
         VALUES ($1, $2, $3, $4, now(), now()) \
         ON CONFLICT (id) DO UPDATE SET account_id = EXCLUDED.account_id, \
           name = EXCLUDED.name, platform = EXCLUDED.platform, last_seen_at = now()",
    )
    .bind(request.id)
    .bind(caller.account)
    .bind(request.name)
    .bind(request.platform)
    .execute(&state.pool)
    .await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountInfo {
    pub account_id: Uuid,
    pub email: Option<String>,
    pub devices: Vec<DeviceInfo>,
    /// Whether this server charges, and whether this account has paid.
    pub subscription: crate::billing::Subscription,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub id: Uuid,
    pub name: Option<String>,
    pub platform: Option<String>,
    pub created_at: DateTime<Utc>,
    pub last_seen_at: Option<DateTime<Utc>>,
    /// The device asking.
    pub current: bool,
}

/// `GET /v1/account`: the signed-in email and the account's devices.
pub async fn account(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<AccountInfo>> {
    type DeviceTuple = (
        Uuid,
        Option<String>,
        Option<String>,
        DateTime<Utc>,
        Option<DateTime<Utc>>,
    );
    let devices = sqlx::query_as::<_, DeviceTuple>(
        "SELECT id, name, platform, created_at, last_seen_at FROM devices \
         WHERE account_id = $1 ORDER BY created_at",
    )
    .bind(caller.account)
    .fetch_all(&state.pool)
    .await?
    .into_iter()
    .map(
        |(id, name, platform, created_at, last_seen_at)| DeviceInfo {
            current: Some(id) == caller.device,
            id,
            name,
            platform,
            created_at,
            last_seen_at,
        },
    )
    .collect();
    let subscription = crate::billing::subscription(&state, caller.account).await?;
    Ok(Json(AccountInfo {
        account_id: caller.account,
        email: caller.email,
        devices,
        subscription,
    }))
}

/// `POST /v1/sign-out`: takes the calling device off the device list. The app
/// signs out of Supabase itself; this only tidies the list.
pub async fn sign_out(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<Value>> {
    if let Some(device) = caller.device {
        sqlx::query("DELETE FROM devices WHERE id = $1 AND account_id = $2")
            .bind(device)
            .bind(caller.account)
            .execute(&state.pool)
            .await?;
    }
    Ok(Json(json!({ "ok": true })))
}

#[derive(Default, Deserialize)]
struct DeleteAccountRequest {
    apple: Option<AppleGrant>,
}

fn parse_delete_request(body: &[u8]) -> Result<DeleteAccountRequest> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(DeleteAccountRequest::default());
    }
    serde_json::from_slice(body)
        .map_err(|_| AppError::BadRequest("malformed account deletion request".into()))
}

/// `POST /v1/account/delete`: deletes every row in the account's own space,
/// its devices, and then the Supabase user, after handing each list it
/// shares to the member longest in it, so the email is free and no token
/// can be refreshed. Each device keeps its own local copy.
///
/// When the body carries `{ "apple": AppleGrant }`, the grant is revoked at
/// Apple only after the database transaction commits, inside a spawned task so
/// a client that disconnects early does not cancel the revocation.
pub async fn delete_account(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    body: Bytes,
) -> Result<Json<Value>> {
    let request = parse_delete_request(&body)?;
    let Some(admin) = state.admin.as_deref() else {
        return Err(AppError::Unavailable(
            "deleting accounts isn't set up on this server".into(),
        ));
    };
    let mut tx = state.pool.begin().await?;
    // Its shared lists pass to someone still in them, before its own rows go.
    crate::spaces::leave_all(&mut tx, state.realtime, caller.account).await?;
    sqlx::query("DELETE FROM rows WHERE space_id = $1")
        .bind(caller.account)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM entitlements WHERE account_id = $1")
        .bind(caller.account)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM devices WHERE account_id = $1")
        .bind(caller.account)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM agent_tokens WHERE account_id = $1")
        .bind(caller.account)
        .execute(&mut *tx)
        .await?;
    // The user goes before the commit: if Supabase refuses, nothing is lost
    // and the app can try again.
    admin
        .delete_user(caller.account)
        .await
        .map_err(AppError::Internal)?;
    tx.commit().await?;
    tracing::info!(account = %caller.account, "deleted an account");

    let Some(grant) = request.apple else {
        return Ok(Json(json!({ "ok": true })));
    };
    let Some(revoker) = state.apple.as_ref() else {
        tracing::warn!(
            account = %caller.account,
            "deleted account without revoking Sign in with Apple: revocation is not configured"
        );
        return Ok(Json(json!({ "ok": true, "appleRevoked": false })));
    };
    let account = caller.account;
    let revoker = Arc::clone(revoker);
    let apple_revoked = match tokio::spawn(async move {
        match revoker.revoke(grant).await {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(
                    %account,
                    %error,
                    "deleted account, but Sign in with Apple revocation failed"
                );
                false
            }
        }
    })
    .await
    {
        Ok(revoked) => revoked,
        Err(error) => {
            tracing::warn!(
                %account,
                %error,
                "deleted account, but Sign in with Apple revocation task failed"
            );
            false
        }
    };
    Ok(Json(json!({ "ok": true, "appleRevoked": apple_revoked })))
}

/// What the server needs of Supabase's admin API. A trait so the tests can
/// stand in for it.
pub trait AccountAdmin: Send + Sync {
    fn delete_user(
        &self,
        user: Uuid,
    ) -> Pin<Box<dyn Future<Output = std::result::Result<(), String>> + Send + '_>>;
}

/// Lifetime of a minted GoTrue `service_role` admin token.
const ADMIN_JWT_TTL_SECS: i64 = 60;

#[derive(Debug, Serialize)]
struct AdminClaims<'a> {
    role: &'static str,
    aud: &'static str,
    iss: &'a str,
    iat: i64,
    exp: i64,
}

/// Mints a short-lived HS256 `service_role` JWT for standalone GoTrue's admin
/// API (`/auth/v1/admin/users/:id`).
pub fn mint_admin_jwt(issuer: &str, secret: &str) -> std::result::Result<String, String> {
    let now = Utc::now().timestamp();
    let claims = AdminClaims {
        role: "service_role",
        aud: "authenticated",
        iss: issuer,
        iat: now,
        exp: now + ADMIN_JWT_TTL_SECS,
    };
    encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .map_err(|e| format!("signing admin token: {e}"))
}

fn normalise_base(url: &str) -> String {
    let trimmed = url.trim().trim_end_matches('/');
    trimmed
        .strip_suffix("/auth/v1")
        .map(|base| base.trim_end_matches('/'))
        .unwrap_or(trimmed)
        .to_owned()
}

enum AdminAuth {
    /// Hosted Supabase: static `sb_secret_…` key in both `apikey` and Bearer.
    StaticKey(String),
    /// Standalone GoTrue: mint a fresh HS256 `service_role` JWT per request.
    JwtSecret(String),
}

/// GoTrue / Supabase Auth's admin API for deleting users.
pub struct SupabaseAdmin {
    client: reqwest::Client,
    base: String,
    auth: AdminAuth,
}

impl SupabaseAdmin {
    /// Hosted Supabase mode: sends `secret_key` as `apikey` and Bearer token.
    pub fn new(supabase_url: &str, secret_key: String) -> Self {
        Self::build(supabase_url, AdminAuth::StaticKey(secret_key))
    }

    /// Standalone GoTrue mode: mints a 60-second HS256 `service_role` JWT per call.
    pub fn with_jwt_secret(auth_url: &str, jwt_secret: String) -> Self {
        Self::build(auth_url, AdminAuth::JwtSecret(jwt_secret))
    }

    pub fn from_config(config: &AdminConfig) -> Self {
        match config {
            AdminConfig::Jwt { url, secret } => Self::with_jwt_secret(url, secret.clone()),
            AdminConfig::StaticKey { url, key } => Self::new(url, key.clone()),
        }
    }

    fn build(url: &str, auth: AdminAuth) -> Self {
        SupabaseAdmin {
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(15))
                .build()
                .expect("a reqwest client with only a timeout builds"),
            base: normalise_base(url),
            auth,
        }
    }
}

impl AccountAdmin for SupabaseAdmin {
    fn delete_user(
        &self,
        user: Uuid,
    ) -> Pin<Box<dyn Future<Output = std::result::Result<(), String>> + Send + '_>> {
        Box::pin(async move {
            let mut request = self
                .client
                .delete(format!("{}/auth/v1/admin/users/{user}", self.base));
            request = match &self.auth {
                AdminAuth::StaticKey(key) => request.header("apikey", key).bearer_auth(key),
                AdminAuth::JwtSecret(secret) => {
                    let issuer = format!("{}/auth/v1", self.base);
                    let token = mint_admin_jwt(&issuer, secret)?;
                    request.bearer_auth(token)
                }
            };
            let response = request.send().await.map_err(|e| e.to_string())?;
            let status = response.status();
            // Already gone is as good as deleted.
            if status.is_success() || status == reqwest::StatusCode::NOT_FOUND {
                Ok(())
            } else {
                let body = response.text().await.unwrap_or_default();
                Err(format!("auth admin answered {status}: {body}"))
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::extract::Path;
    use axum::http::{HeaderMap, StatusCode};
    use axum::routing::delete;
    use jsonwebtoken::{DecodingKey, Validation, decode, decode_header};
    use std::sync::{Arc, Mutex};

    #[derive(Debug, Deserialize)]
    struct DecodedAdminClaims {
        role: String,
        aud: String,
        iss: String,
        iat: i64,
        exp: i64,
    }

    #[test]
    fn minted_admin_jwt_is_short_lived_service_role_token() {
        let issuer = "https://auth.takt.maybeitssoftware.co.uk/auth/v1";
        let secret = "gotrue-test-secret-with-plenty-of-entropy";
        let before = Utc::now().timestamp();
        let token = mint_admin_jwt(issuer, secret).expect("mint");
        let after = Utc::now().timestamp();

        let header = decode_header(&token).expect("header");
        assert_eq!(header.alg, Algorithm::HS256);

        let mut validation = Validation::new(Algorithm::HS256);
        validation.set_audience(&["authenticated"]);
        validation.set_issuer(&[issuer]);
        let claims = decode::<DecodedAdminClaims>(
            &token,
            &DecodingKey::from_secret(secret.as_bytes()),
            &validation,
        )
        .expect("valid admin jwt")
        .claims;

        assert_eq!(claims.role, "service_role");
        assert_eq!(claims.aud, "authenticated");
        assert_eq!(claims.iss, issuer);
        assert!(claims.iat >= before && claims.iat <= after);
        assert_eq!(claims.exp - claims.iat, ADMIN_JWT_TTL_SECS);
    }

    #[tokio::test]
    async fn jwt_admin_sends_signed_service_role_bearer_to_delete_user() {
        #[derive(Default)]
        struct Captured {
            user: Option<String>,
            auth: Option<String>,
            apikey: Option<String>,
        }
        let captured = Arc::new(Mutex::new(Captured::default()));
        let sink = Arc::clone(&captured);
        let next_status = Arc::new(Mutex::new(StatusCode::OK));
        let status_cell = Arc::clone(&next_status);

        let app = Router::new().route(
            "/auth/v1/admin/users/{id}",
            delete(move |Path(id): Path<String>, headers: HeaderMap| {
                let sink = Arc::clone(&sink);
                let status_cell = Arc::clone(&status_cell);
                async move {
                    let mut guard = sink.lock().expect("lock");
                    guard.user = Some(id);
                    guard.auth = headers
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_owned);
                    guard.apikey = headers
                        .get("apikey")
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_owned);
                    *status_cell.lock().expect("status")
                }
            }),
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let secret = "gotrue-admin-jwt-secret";
        let base = format!("http://{addr}");
        let admin = SupabaseAdmin::with_jwt_secret(&base, secret.to_owned());
        let user = Uuid::new_v4();

        admin.delete_user(user).await.expect("delete succeeds");

        let (seen_user, seen_auth, seen_apikey) = {
            let guard = captured.lock().expect("lock");
            (guard.user.clone(), guard.auth.clone(), guard.apikey.clone())
        };
        assert_eq!(seen_user.as_deref(), Some(user.to_string().as_str()));
        assert_eq!(seen_apikey, None);
        let token = seen_auth
            .as_deref()
            .and_then(|value| value.strip_prefix("Bearer "))
            .expect("bearer header");

        let expected_issuer = format!("{base}/auth/v1");
        let mut validation = Validation::new(Algorithm::HS256);
        validation.set_audience(&["authenticated"]);
        validation.set_issuer(&[&expected_issuer]);
        let claims = decode::<DecodedAdminClaims>(
            token,
            &DecodingKey::from_secret(secret.as_bytes()),
            &validation,
        )
        .expect("server received valid service_role JWT")
        .claims;
        assert_eq!(claims.role, "service_role");
        assert_eq!(claims.exp - claims.iat, ADMIN_JWT_TTL_SECS);

        // 404 is treated as already deleted; 401 surfaces an error.
        *next_status.lock().expect("status") = StatusCode::NOT_FOUND;
        admin.delete_user(user).await.expect("404 is ok");
        *next_status.lock().expect("status") = StatusCode::UNAUTHORIZED;
        assert!(admin.delete_user(user).await.is_err());

        server.abort();
    }

    #[tokio::test]
    async fn static_key_admin_keeps_supabase_headers() {
        let captured = Arc::new(Mutex::new((None::<String>, None::<String>)));
        let sink = Arc::clone(&captured);
        let app = Router::new().route(
            "/auth/v1/admin/users/{id}",
            delete(move |headers: HeaderMap| {
                let sink = Arc::clone(&sink);
                async move {
                    let auth = headers
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_owned);
                    let apikey = headers
                        .get("apikey")
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_owned);
                    *sink.lock().expect("lock") = (auth, apikey);
                    StatusCode::OK
                }
            }),
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let admin = SupabaseAdmin::new(&format!("http://{addr}"), "sb_secret_legacy".into());
        admin
            .delete_user(Uuid::new_v4())
            .await
            .expect("delete succeeds");

        let (auth, apikey) = captured.lock().expect("lock").clone();
        assert_eq!(auth.as_deref(), Some("Bearer sb_secret_legacy"));
        assert_eq!(apikey.as_deref(), Some("sb_secret_legacy"));

        server.abort();
    }
}
