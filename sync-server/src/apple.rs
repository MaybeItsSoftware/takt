//! Revoking Sign in with Apple grants when an account is deleted.
//!
//! Native Sign in with Apple on the iPhone hands GoTrue an identity token, not
//! a refresh token, so at deletion time the iPhone asks Apple for a fresh
//! authorization code and sends it with `POST /v1/account/delete`. Here the
//! server exchanges that single-use code at Apple for a token and revokes it
//! (App Store Review Guideline 5.1.1(v)). Web sign-in clients that already
//! hold a refresh token can send it directly with `"client": "web"`.

use chrono::Utc;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

pub const DEFAULT_APP_ID: &str = "uk.co.maybeitssoftware.takt";
pub const DEFAULT_SERVICES_ID: &str = "uk.co.maybeitssoftware.takt.signin";

const APPLE_BASE_URL: &str = "https://appleid.apple.com";
const APPLE_AUDIENCE: &str = "https://appleid.apple.com";
const CLIENT_SECRET_TTL_SECS: i64 = 300;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// Apple developer credentials for minting Sign in with Apple client secrets.
#[derive(Clone, PartialEq, Eq)]
pub struct AppleConfig {
    pub team_id: String,
    pub key_id: String,
    pub private_key: String,
    pub app_id: String,
    pub services_id: String,
}

impl fmt::Debug for AppleConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppleConfig")
            .field("team_id", &self.team_id)
            .field("key_id", &self.key_id)
            .field("private_key", &"[redacted]")
            .field("app_id", &self.app_id)
            .field("services_id", &self.services_id)
            .finish()
    }
}

/// Which Sign in with Apple `client_id` issued the grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppleClient {
    /// Native Sign in with Apple on iOS (`app_id`).
    #[default]
    App,
    /// Web OAuth Sign in with Apple (`services_id`).
    Web,
}

/// The credential sent by the client for revocation.
#[derive(Clone, PartialEq, Eq)]
pub enum AppleCredential {
    /// A fresh single-use authorization code to exchange first.
    Code(String),
    /// An already-exchanged Apple refresh token.
    RefreshToken(String),
}

impl fmt::Debug for AppleCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppleCredential::Code(_) => f.write_str("Code([redacted])"),
            AppleCredential::RefreshToken(_) => f.write_str("RefreshToken([redacted])"),
        }
    }
}

/// Optional `"apple"` payload on `POST /v1/account/delete`.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "RawAppleGrant")]
pub struct AppleGrant {
    pub credential: AppleCredential,
    pub client: AppleClient,
}

impl fmt::Debug for AppleGrant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppleGrant")
            .field("credential", &self.credential)
            .field("client", &self.client)
            .finish()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAppleGrant {
    code: Option<String>,
    refresh_token: Option<String>,
    #[serde(default)]
    client: AppleClient,
}

impl TryFrom<RawAppleGrant> for AppleGrant {
    type Error = &'static str;

    fn try_from(raw: RawAppleGrant) -> Result<Self, Self::Error> {
        match (raw.code, raw.refresh_token) {
            (Some(code), None) if !code.trim().is_empty() => Ok(AppleGrant {
                credential: AppleCredential::Code(code),
                client: raw.client,
            }),
            (None, Some(token)) if !token.trim().is_empty() => Ok(AppleGrant {
                credential: AppleCredential::RefreshToken(token),
                client: raw.client,
            }),
            (Some(_), Some(_)) => Err("apple grant must carry either code or refreshToken"),
            _ => Err("apple grant needs a non-empty code or refreshToken"),
        }
    }
}

/// Revokes a Sign in with Apple grant. A trait so tests can stand in for Apple.
pub trait AppleRevoker: Send + Sync {
    fn revoke(
        &self,
        grant: AppleGrant,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>>;
}

/// Calls Apple's `/auth/token` and `/auth/revoke` endpoints with a freshly
/// minted ES256 client secret.
pub struct AppleSignIn {
    client: reqwest::Client,
    base: String,
    team_id: String,
    key_id: String,
    app_id: String,
    services_id: String,
    encoding_key: EncodingKey,
}

impl fmt::Debug for AppleSignIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppleSignIn")
            .field("base", &self.base)
            .field("team_id", &self.team_id)
            .field("key_id", &self.key_id)
            .field("app_id", &self.app_id)
            .field("services_id", &self.services_id)
            .finish()
    }
}

#[derive(Serialize)]
struct ClientSecretClaims<'a> {
    iss: &'a str,
    iat: i64,
    exp: i64,
    aud: &'static str,
    sub: &'a str,
}

#[derive(Deserialize)]
struct TokenResponse {
    refresh_token: Option<String>,
    access_token: Option<String>,
}

#[derive(Deserialize)]
struct AppleErrorBody {
    error: Option<String>,
}

impl AppleSignIn {
    pub fn new(config: &AppleConfig) -> Result<Self, String> {
        Self::with_base_url(config, APPLE_BASE_URL)
    }

    pub fn with_base_url(config: &AppleConfig, base_url: &str) -> Result<Self, String> {
        let encoding_key = EncodingKey::from_ec_pem(config.private_key.as_bytes())
            .map_err(|e| format!("invalid Apple Sign in private key: {e}"))?;
        let client = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|e| format!("building Apple HTTP client: {e}"))?;
        let sign_in = AppleSignIn {
            client,
            base: base_url.trim().trim_end_matches('/').to_owned(),
            team_id: config.team_id.clone(),
            key_id: config.key_id.clone(),
            app_id: config.app_id.clone(),
            services_id: config.services_id.clone(),
            encoding_key,
        };
        // Trial-sign at construction so corrupt or non-ES256 DER inside a PEM
        // block fails at boot rather than on the first account deletion.
        sign_in.mint_client_secret(&sign_in.app_id)?;
        Ok(sign_in)
    }

    fn client_id(&self, client: AppleClient) -> &str {
        match client {
            AppleClient::App => &self.app_id,
            AppleClient::Web => &self.services_id,
        }
    }

    fn mint_client_secret(&self, client_id: &str) -> Result<String, String> {
        let now = Utc::now().timestamp();
        let mut header = Header::new(Algorithm::ES256);
        header.kid = Some(self.key_id.clone());
        let claims = ClientSecretClaims {
            iss: &self.team_id,
            iat: now,
            exp: now + CLIENT_SECRET_TTL_SECS,
            aud: APPLE_AUDIENCE,
            sub: client_id,
        };
        encode(&header, &claims, &self.encoding_key)
            .map_err(|e| format!("signing Apple client secret: {e}"))
    }

    async fn exchange_code(
        &self,
        client_id: &str,
        client_secret: &str,
        code: &str,
    ) -> Result<(String, &'static str), String> {
        let response = self
            .client
            .post(format!("{}/auth/token", self.base))
            .form(&[
                ("client_id", client_id),
                ("client_secret", client_secret),
                ("code", code),
                ("grant_type", "authorization_code"),
            ])
            .send()
            .await
            .map_err(|e| format!("apple token exchange: {}", transport_reason(&e)))?;
        let status = response.status();
        let bytes = response.bytes().await.unwrap_or_default();
        if status != reqwest::StatusCode::OK {
            return Err(format_http_error("apple token exchange", status, &bytes));
        }
        let parsed: TokenResponse = serde_json::from_slice(&bytes)
            .map_err(|_| format!("apple token exchange: {status} (malformed response)"))?;
        if let Some(token) = parsed.refresh_token.filter(|t| !t.is_empty()) {
            Ok((token, "refresh_token"))
        } else if let Some(token) = parsed.access_token.filter(|t| !t.is_empty()) {
            Ok((token, "access_token"))
        } else {
            Err(format!("apple token exchange: {status} (missing token)"))
        }
    }

    async fn revoke_token(
        &self,
        client_id: &str,
        client_secret: &str,
        token: &str,
        token_type_hint: &str,
    ) -> Result<(), String> {
        for attempt in 0..2 {
            let result = self
                .client
                .post(format!("{}/auth/revoke", self.base))
                .form(&[
                    ("client_id", client_id),
                    ("client_secret", client_secret),
                    ("token", token),
                    ("token_type_hint", token_type_hint),
                ])
                .send()
                .await;
            match result {
                Ok(response) => {
                    let status = response.status();
                    if status == reqwest::StatusCode::OK {
                        return Ok(());
                    }
                    if status.is_server_error() && attempt == 0 {
                        continue;
                    }
                    let bytes = response.bytes().await.unwrap_or_default();
                    return Err(format_http_error("apple token revoke", status, &bytes));
                }
                Err(error) => {
                    if attempt == 0 {
                        continue;
                    }
                    return Err(format!("apple token revoke: {}", transport_reason(&error)));
                }
            }
        }
        unreachable!("loop returns by second attempt")
    }
}

impl AppleRevoker for AppleSignIn {
    fn revoke(
        &self,
        grant: AppleGrant,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>> {
        Box::pin(async move {
            let client_id = self.client_id(grant.client);
            let client_secret = self.mint_client_secret(client_id)?;
            let (token, hint) = match &grant.credential {
                AppleCredential::Code(code) => {
                    self.exchange_code(client_id, &client_secret, code).await?
                }
                AppleCredential::RefreshToken(token) => (token.clone(), "refresh_token"),
            };
            self.revoke_token(client_id, &client_secret, &token, hint)
                .await
        })
    }
}

fn transport_reason(error: &reqwest::Error) -> &'static str {
    if error.is_timeout() {
        "request timed out"
    } else {
        "transport error"
    }
}

fn format_http_error(step: &str, status: reqwest::StatusCode, body: &[u8]) -> String {
    let apple_error = serde_json::from_slice::<AppleErrorBody>(body)
        .ok()
        .and_then(|parsed| parsed.error)
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    match apple_error {
        Some(code) => format!("{step}: {status} ({code})"),
        None => format!("{step}: {status}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use axum::routing::post;
    use axum::{Form, Router};
    use jsonwebtoken::{DecodingKey, Validation, decode, decode_header};
    use serde_json::json;
    use std::collections::{HashMap, VecDeque};
    use std::sync::{Arc, Mutex};

    // Throwaway test-only P-256 keypair fixtures; never used for real accounts.
    const TEST_KEY_PEM: &str = include_str!("../tests/fixtures/apple_test_key.p8");
    const TEST_PUBLIC_PEM: &str = include_str!("../tests/fixtures/apple_test_key.pub.pem");

    fn test_config() -> AppleConfig {
        AppleConfig {
            team_id: "TEAM123456".into(),
            key_id: "KEY9876543".into(),
            private_key: TEST_KEY_PEM.to_owned(),
            app_id: DEFAULT_APP_ID.into(),
            services_id: DEFAULT_SERVICES_ID.into(),
        }
    }

    #[derive(Debug, Deserialize)]
    struct DecodedClaims {
        iss: String,
        iat: i64,
        exp: i64,
        aud: String,
        sub: String,
    }

    fn verify_client_secret(token: &str, expected_sub: &str, before: i64, after: i64) {
        let header = decode_header(token).expect("jwt header");
        assert_eq!(header.alg, Algorithm::ES256);
        assert_eq!(header.kid.as_deref(), Some("KEY9876543"));

        let mut validation = Validation::new(Algorithm::ES256);
        validation.set_audience(&["https://appleid.apple.com"]);
        validation.set_issuer(&["TEAM123456"]);
        let claims = decode::<DecodedClaims>(
            token,
            &DecodingKey::from_ec_pem(TEST_PUBLIC_PEM.as_bytes()).expect("public key"),
            &validation,
        )
        .expect("valid ES256 client secret")
        .claims;

        assert_eq!(claims.iss, "TEAM123456");
        assert_eq!(claims.aud, "https://appleid.apple.com");
        assert_eq!(claims.sub, expected_sub);
        assert!(claims.iat >= before && claims.iat <= after);
        assert_eq!(claims.exp - claims.iat, 300);
    }

    #[derive(Default)]
    struct MockApple {
        token_forms: Vec<HashMap<String, String>>,
        revoke_forms: Vec<HashMap<String, String>>,
        token_replies: VecDeque<(StatusCode, String)>,
        revoke_replies: VecDeque<(StatusCode, String)>,
    }

    async fn spawn_mock_apple(
        state: Arc<Mutex<MockApple>>,
    ) -> (String, tokio::task::JoinHandle<()>) {
        let token_state = Arc::clone(&state);
        let revoke_state = Arc::clone(&state);
        let app = Router::new()
            .route(
                "/auth/token",
                post(move |Form(form): Form<HashMap<String, String>>| {
                    let state = Arc::clone(&token_state);
                    async move {
                        let mut guard = state.lock().expect("lock");
                        guard.token_forms.push(form);
                        guard.token_replies.pop_front().unwrap_or_else(|| {
                            (
                                StatusCode::OK,
                                json!({
                                    "refresh_token": "apple-rt-1",
                                    "access_token": "apple-at-1"
                                })
                                .to_string(),
                            )
                        })
                    }
                }),
            )
            .route(
                "/auth/revoke",
                post(move |Form(form): Form<HashMap<String, String>>| {
                    let state = Arc::clone(&revoke_state);
                    async move {
                        let mut guard = state.lock().expect("lock");
                        guard.revoke_forms.push(form);
                        guard
                            .revoke_replies
                            .pop_front()
                            .unwrap_or_else(|| (StatusCode::OK, String::new()))
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}"), handle)
    }

    #[tokio::test]
    async fn exchanges_code_and_revokes_refresh_token_with_verified_es256_jwt() {
        let mock = Arc::new(Mutex::new(MockApple::default()));
        let (base, server) = spawn_mock_apple(Arc::clone(&mock)).await;
        let apple = AppleSignIn::with_base_url(&test_config(), &base).expect("apple client");

        let grant: AppleGrant =
            serde_json::from_value(json!({ "code": "fresh-code-1" })).expect("grant");
        assert_eq!(grant.client, AppleClient::App);

        let before = Utc::now().timestamp();
        apple.revoke(grant).await.expect("revoke succeeds");
        let after = Utc::now().timestamp();

        let (token_forms, revoke_forms) = {
            let guard = mock.lock().expect("lock");
            (guard.token_forms.clone(), guard.revoke_forms.clone())
        };
        assert_eq!(token_forms.len(), 1);
        assert_eq!(revoke_forms.len(), 1);

        let exchange = &token_forms[0];
        assert_eq!(
            exchange.get("client_id").map(String::as_str),
            Some(DEFAULT_APP_ID)
        );
        assert_eq!(
            exchange.get("code").map(String::as_str),
            Some("fresh-code-1")
        );
        assert_eq!(
            exchange.get("grant_type").map(String::as_str),
            Some("authorization_code")
        );
        let secret = exchange.get("client_secret").expect("client_secret");
        verify_client_secret(secret, DEFAULT_APP_ID, before, after);

        let revoke = &revoke_forms[0];
        assert_eq!(
            revoke.get("client_id").map(String::as_str),
            Some(DEFAULT_APP_ID)
        );
        assert_eq!(revoke.get("token").map(String::as_str), Some("apple-rt-1"));
        assert_eq!(
            revoke.get("token_type_hint").map(String::as_str),
            Some("refresh_token")
        );
        verify_client_secret(
            revoke.get("client_secret").expect("client_secret"),
            DEFAULT_APP_ID,
            before,
            after,
        );

        server.abort();
    }

    #[tokio::test]
    async fn falls_back_to_access_token_and_distinguishes_app_from_web_client() {
        let mock = Arc::new(Mutex::new(MockApple::default()));
        mock.lock().expect("lock").token_replies.push_back((
            StatusCode::OK,
            json!({ "access_token": "only-access-token" }).to_string(),
        ));
        let (base, server) = spawn_mock_apple(Arc::clone(&mock)).await;
        let apple = AppleSignIn::with_base_url(&test_config(), &base).expect("apple client");

        let grant: AppleGrant =
            serde_json::from_value(json!({ "code": "web-code", "client": "web" })).expect("grant");
        let before = Utc::now().timestamp();
        apple.revoke(grant).await.expect("revoke succeeds");
        let after = Utc::now().timestamp();

        let guard = mock.lock().expect("lock");
        assert_eq!(
            guard.token_forms[0].get("client_id").map(String::as_str),
            Some(DEFAULT_SERVICES_ID)
        );
        verify_client_secret(
            guard.token_forms[0].get("client_secret").expect("secret"),
            DEFAULT_SERVICES_ID,
            before,
            after,
        );
        assert_eq!(
            guard.revoke_forms[0].get("client_id").map(String::as_str),
            Some(DEFAULT_SERVICES_ID)
        );
        assert_eq!(
            guard.revoke_forms[0].get("token").map(String::as_str),
            Some("only-access-token")
        );
        assert_eq!(
            guard.revoke_forms[0]
                .get("token_type_hint")
                .map(String::as_str),
            Some("access_token")
        );

        server.abort();
    }

    #[tokio::test]
    async fn refresh_token_skips_code_exchange() {
        let mock = Arc::new(Mutex::new(MockApple::default()));
        let (base, server) = spawn_mock_apple(Arc::clone(&mock)).await;
        let apple = AppleSignIn::with_base_url(&test_config(), &base).expect("apple client");

        let grant: AppleGrant = serde_json::from_value(json!({
            "refreshToken": "stored-provider-rt",
            "client": "web"
        }))
        .expect("grant");
        let before = Utc::now().timestamp();
        apple.revoke(grant).await.expect("revoke succeeds");
        let after = Utc::now().timestamp();

        let guard = mock.lock().expect("lock");
        assert!(guard.token_forms.is_empty(), "exchange must not run");
        assert_eq!(guard.revoke_forms.len(), 1);
        let revoke = &guard.revoke_forms[0];
        assert_eq!(
            revoke.get("client_id").map(String::as_str),
            Some(DEFAULT_SERVICES_ID)
        );
        assert_eq!(
            revoke.get("token").map(String::as_str),
            Some("stored-provider-rt")
        );
        assert_eq!(
            revoke.get("token_type_hint").map(String::as_str),
            Some("refresh_token")
        );
        verify_client_secret(
            revoke.get("client_secret").expect("secret"),
            DEFAULT_SERVICES_ID,
            before,
            after,
        );

        server.abort();
    }

    #[tokio::test]
    async fn refused_exchange_returns_err_without_calling_revoke_or_retrying() {
        let mock = Arc::new(Mutex::new(MockApple::default()));
        mock.lock().expect("lock").token_replies.push_back((
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid_grant" }).to_string(),
        ));
        let (base, server) = spawn_mock_apple(Arc::clone(&mock)).await;
        let apple = AppleSignIn::with_base_url(&test_config(), &base).expect("apple client");

        let grant: AppleGrant =
            serde_json::from_value(json!({ "code": "expired-code" })).expect("grant");
        let err = apple.revoke(grant).await.expect_err("exchange refused");
        assert!(err.contains("token exchange"), "{err}");
        assert!(err.contains("400"), "{err}");
        assert!(err.contains("invalid_grant"), "{err}");

        {
            let guard = mock.lock().expect("lock");
            assert_eq!(guard.token_forms.len(), 1);
            assert!(guard.revoke_forms.is_empty());
        }

        // Even a 5xx on /auth/token is never retried because codes are single-use.
        mock.lock().expect("lock").token_replies.push_back((
            StatusCode::SERVICE_UNAVAILABLE,
            "upstream unavailable".into(),
        ));
        let grant: AppleGrant =
            serde_json::from_value(json!({ "code": "single-use-code" })).expect("grant");
        assert!(apple.revoke(grant).await.is_err());
        assert_eq!(mock.lock().expect("lock").token_forms.len(), 2);

        server.abort();
    }

    #[tokio::test]
    async fn revoke_retries_once_on_5xx() {
        let mock = Arc::new(Mutex::new(MockApple::default()));
        {
            let mut guard = mock.lock().expect("lock");
            guard
                .revoke_replies
                .push_back((StatusCode::BAD_GATEWAY, "<html>502</html>".into()));
            guard
                .revoke_replies
                .push_back((StatusCode::OK, String::new()));
        }
        let (base, server) = spawn_mock_apple(Arc::clone(&mock)).await;
        let apple = AppleSignIn::with_base_url(&test_config(), &base).expect("apple client");

        let grant: AppleGrant =
            serde_json::from_value(json!({ "code": "code-retry-ok" })).expect("grant");
        apple.revoke(grant).await.expect("second revoke succeeds");
        {
            let guard = mock.lock().expect("lock");
            assert_eq!(guard.token_forms.len(), 1, "code exchanged once");
            assert_eq!(guard.revoke_forms.len(), 2, "revoke retried once");
        }

        // Two consecutive 5xx answers stop after the single retry.
        {
            let mut guard = mock.lock().expect("lock");
            guard.revoke_replies.push_back((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "server_error" }).to_string(),
            ));
            guard.revoke_replies.push_back((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "server_error" }).to_string(),
            ));
        }
        let grant: AppleGrant =
            serde_json::from_value(json!({ "refreshToken": "rt-retry-fail" })).expect("grant");
        let err = apple.revoke(grant).await.expect_err("second 5xx fails");
        assert!(err.contains("500"), "{err}");
        assert_eq!(mock.lock().expect("lock").revoke_forms.len(), 4);

        server.abort();
    }

    #[tokio::test]
    async fn errors_and_debug_output_never_contain_secrets_or_raw_bodies() {
        let secret_code = "SUPER_SECRET_AUTH_CODE_42";
        let secret_rt = "SUPER_SECRET_REFRESH_TOKEN_99";
        let raw_leak = "RAW_BODY_ECHO_DO_NOT_LOG";

        let cfg = test_config();
        let cfg_debug = format!("{cfg:?}");
        assert!(!cfg_debug.contains("PRIVATE KEY"), "{cfg_debug}");
        assert!(cfg_debug.contains("[redacted]"), "{cfg_debug}");

        let code_grant: AppleGrant =
            serde_json::from_value(json!({ "code": secret_code })).expect("grant");
        let rt_grant: AppleGrant =
            serde_json::from_value(json!({ "refreshToken": secret_rt })).expect("grant");
        assert!(!format!("{code_grant:?}").contains(secret_code));
        assert!(!format!("{rt_grant:?}").contains(secret_rt));

        let mock = Arc::new(Mutex::new(MockApple::default()));
        {
            let mut guard = mock.lock().expect("lock");
            guard.token_replies.push_back((
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_grant",
                    "error_description": format!("rejected {secret_code} {raw_leak}")
                })
                .to_string(),
            ));
            guard.revoke_replies.push_back((
                StatusCode::BAD_REQUEST,
                format!("bad request for {secret_rt} {raw_leak}"),
            ));
        }
        let (base, server) = spawn_mock_apple(Arc::clone(&mock)).await;
        let apple = AppleSignIn::with_base_url(&cfg, &base).expect("apple client");

        let exchange_err = apple.revoke(code_grant).await.expect_err("exchange err");
        assert!(!exchange_err.contains(secret_code), "{exchange_err}");
        assert!(!exchange_err.contains(raw_leak), "{exchange_err}");
        assert!(exchange_err.contains("invalid_grant"), "{exchange_err}");

        let revoke_err = apple.revoke(rt_grant).await.expect_err("revoke err");
        assert!(!revoke_err.contains(secret_rt), "{revoke_err}");
        assert!(!revoke_err.contains(raw_leak), "{revoke_err}");
        assert!(revoke_err.contains("400"), "{revoke_err}");

        server.abort();
    }

    #[test]
    fn bad_pem_is_rejected_at_construction() {
        let mut bad = test_config();
        bad.private_key = "not-a-pem-at-all".into();
        let err = AppleSignIn::new(&bad).expect_err("not a pem");
        assert!(!err.contains("not-a-pem-at-all"), "{err}");

        bad.private_key = "-----BEGIN PRIVATE KEY-----\naGVsbG8=\n-----END PRIVATE KEY-----".into();
        let err = AppleSignIn::new(&bad).expect_err("corrupt der");
        assert!(!err.contains("aGVsbG8="), "{err}");
    }
}
