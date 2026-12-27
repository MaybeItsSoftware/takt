//! Who a request is from: a Supabase Auth user, on one of their devices.
//!
//! The apps sign in with Supabase (email and password, Google, Apple) and
//! send the access token it issues as `Authorization: Bearer <jwt>`. The
//! server checks the signature against the project's published keys and takes
//! the account from the token's `sub`. It never sees a password.
//!
//! Requests also carry `X-Priority-Device: <uuid>`, the device's own id, so
//! the server can list an account's devices and record who wrote a row.

use crate::AppState;
use crate::error::{AppError, Result};
use axum::extract::{Request, State};
use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, Method};
use axum::middleware::Next;
use axum::response::Response;
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::RwLock;
use std::time::{Duration, Instant};
use uuid::Uuid;

pub const DEVICE_HEADER: &str = "x-priority-device";

/// The signed-in user a request came from, put in the request's extensions by
/// [`require_user`].
#[derive(Debug, Clone)]
pub struct Caller {
    pub account: Uuid,
    pub email: Option<String>,
    /// The device's id, when it sent one.
    pub device: Option<Uuid>,
    /// The agent token the request came with (`tokens.rs`), when it came
    /// with one rather than a Supabase sign-in.
    pub agent_token: Option<Uuid>,
    /// The OAuth client the access token was issued to, when it is a
    /// connected assistant's (Claude.ai, ChatGPT) and not an app's or the
    /// site's own sign-in.
    pub oauth_client: Option<String>,
}

/// What a verified access token says of its bearer.
#[derive(Debug, Clone)]
pub struct Verified {
    pub account: Uuid,
    pub email: Option<String>,
    pub oauth_client: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Claims {
    sub: String,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    role: Option<String>,
    /// Only on tokens the auth server's OAuth 2.1 server issued.
    #[serde(default)]
    client_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct IssuerClaim {
    iss: String,
}

/// Checks access tokens from a single GoTrue / Supabase Auth issuer.
///
/// Asymmetric keys (ES256 or RS256) are fetched from
/// `/auth/v1/.well-known/jwks.json`; HS256 tokens are checked against an
/// optional shared secret. Both are accepted so an issuer can sign with
/// either or rotate between them without locking anyone out.
pub struct Verifier {
    issuer: String,
    jwks_url: Option<String>,
    secret: Option<DecodingKey>,
    keys: RwLock<HashMap<String, (DecodingKey, Algorithm)>>,
    /// When the key set was last fetched, so a flood of tokens naming an
    /// unknown key id can't turn into a flood of fetches.
    fetched: RwLock<Option<Instant>>,
    client: reqwest::Client,
}

/// How soon an unknown key id may trigger another fetch of the key set.
const REFETCH_AFTER: Duration = Duration::from_secs(30);

fn normalise_base(url: &str) -> &str {
    let trimmed = url.trim().trim_end_matches('/');
    trimmed
        .strip_suffix("/auth/v1")
        .map(|base| base.trim_end_matches('/'))
        .unwrap_or(trimmed)
}

impl Verifier {
    /// For an auth server at `base_url` (e.g. `https://<ref>.supabase.co` or
    /// `https://auth.example.com`).
    pub fn for_project(base_url: &str, hs256_secret: Option<&str>) -> Self {
        let base = normalise_base(base_url);
        let mut verifier = Self::new(format!("{base}/auth/v1"), hs256_secret);
        verifier.jwks_url = Some(format!("{base}/auth/v1/.well-known/jwks.json"));
        verifier
    }

    /// Accepts tokens from `issuer` signed with `secret` (HS256) only.
    pub fn with_secret(issuer: &str, secret: &str) -> Self {
        Self::new(issuer.to_owned(), Some(secret))
    }

    /// Accepts tokens from `issuer` signed by a key in `jwks`, never fetching.
    pub fn with_jwks(issuer: &str, jwks: &str) -> Result<Self> {
        let verifier = Self::new(issuer.to_owned(), None);
        verifier.load(jwks)?;
        Ok(verifier)
    }

    /// The `iss` claim this verifier trusts.
    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    fn new(issuer: String, secret: Option<&str>) -> Self {
        Verifier {
            issuer,
            jwks_url: None,
            secret: secret.map(|secret| DecodingKey::from_secret(secret.as_bytes())),
            keys: RwLock::default(),
            fetched: RwLock::default(),
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .build()
                .expect("a reqwest client with only a timeout builds"),
        }
    }

    fn load(&self, jwks: &str) -> Result<()> {
        let set: JwkSet = serde_json::from_str(jwks)
            .map_err(|e| AppError::Internal(format!("unreadable key set: {e}")))?;
        let mut keys = HashMap::new();
        for jwk in &set.keys {
            let (Some(kid), Some(alg)) = (jwk.common.key_id.clone(), jwk.common.key_algorithm)
            else {
                continue;
            };
            let Ok(alg) = alg.to_string().parse::<Algorithm>() else {
                continue;
            };
            if let Ok(key) = DecodingKey::from_jwk(jwk) {
                keys.insert(kid, (key, alg));
            }
        }
        *self.keys.write().expect("keys lock") = keys;
        Ok(())
    }

    async fn refresh(&self) -> Result<()> {
        let Some(url) = &self.jwks_url else {
            return Ok(());
        };
        {
            let fetched = self.fetched.read().expect("fetched lock");
            if fetched.is_some_and(|at| at.elapsed() < REFETCH_AFTER) {
                return Ok(());
            }
        }
        *self.fetched.write().expect("fetched lock") = Some(Instant::now());
        let body = self
            .client
            .get(url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| AppError::Internal(format!("fetching the key set: {e}")))?
            .text()
            .await
            .map_err(|e| AppError::Internal(format!("reading the key set: {e}")))?;
        self.load(&body)
    }

    /// The caller a token proves, or `Unauthorized` for anything short of a
    /// valid, unexpired user token from this project.
    pub async fn verify(&self, token: &str) -> Result<Verified> {
        let header = decode_header(token).map_err(|_| AppError::Unauthorized)?;
        let (key, alg) = if header.alg == Algorithm::HS256 {
            let secret = self.secret.clone().ok_or(AppError::Unauthorized)?;
            (secret, Algorithm::HS256)
        } else {
            let kid = header.kid.ok_or(AppError::Unauthorized)?;
            let known = self.keys.read().expect("keys lock").get(&kid).cloned();
            let found = match known {
                Some(found) => Some(found),
                None => {
                    // A key we haven't seen: the project may have rotated.
                    // A failed fetch is logged and answered 401, not 500: the
                    // token is unverifiable either way, and 401 is what sends
                    // a client to refresh it and try again, where a 5xx would
                    // leave it retrying the same token.
                    if let Err(error) = self.refresh().await {
                        tracing::warn!(%error, "could not refresh the signing keys");
                        return Err(AppError::Unauthorized);
                    }
                    self.keys.read().expect("keys lock").get(&kid).cloned()
                }
            };
            found.ok_or(AppError::Unauthorized)?
        };
        if alg != header.alg {
            return Err(AppError::Unauthorized);
        }

        let mut validation = Validation::new(alg);
        validation.set_audience(&["authenticated"]);
        validation.set_issuer(&[&self.issuer]);
        let claims = decode::<Claims>(token, &key, &validation)
            .map_err(|_| AppError::Unauthorized)?
            .claims;
        if claims.role.as_deref() != Some("authenticated") {
            return Err(AppError::Unauthorized);
        }
        let account = Uuid::parse_str(&claims.sub).map_err(|_| AppError::Unauthorized)?;
        Ok(Verified {
            account,
            email: claims.email,
            oauth_client: claims.client_id,
        })
    }
}

/// Checks access tokens across one or more trusted issuers.
///
/// Routes each incoming JWT by its unverified `iss` claim to the matching
/// [`Verifier`], which then checks the signature, audience, role and expiry.
/// Unknown or malformed issuers return `401` immediately without triggering
/// any JWKS fetch.
pub struct MultiVerifier {
    issuers: HashMap<String, Verifier>,
}

impl MultiVerifier {
    pub fn new(verifiers: impl IntoIterator<Item = Verifier>) -> Self {
        let issuers = verifiers
            .into_iter()
            .map(|verifier| (verifier.issuer().to_owned(), verifier))
            .collect();
        MultiVerifier { issuers }
    }

    /// For one or more auth base URLs (e.g. from `AUTH_URLS` or
    /// `SUPABASE_URL`), sharing an optional HS256 secret.
    pub fn for_projects(auth_urls: &[String], hs256_secret: Option<&str>) -> Self {
        Self::new(
            auth_urls
                .iter()
                .map(|url| Verifier::for_project(url, hs256_secret)),
        )
    }

    pub fn from_single(verifier: Verifier) -> Self {
        Self::new([verifier])
    }

    pub fn issuers(&self) -> Vec<&str> {
        let mut list: Vec<&str> = self.issuers.keys().map(String::as_str).collect();
        list.sort_unstable();
        list
    }

    pub async fn verify(&self, token: &str) -> Result<Verified> {
        let issuer = unverified_issuer(token).ok_or(AppError::Unauthorized)?;
        let verifier = self.issuers.get(&issuer).ok_or(AppError::Unauthorized)?;
        verifier.verify(token).await
    }
}

/// Reads the unverified `iss` claim from a compact JWS so [`MultiVerifier`]
/// can pick the right [`Verifier`] before touching any keys or network.
/// The selected verifier still checks the signature and `iss` cryptographically.
fn unverified_issuer(token: &str) -> Option<String> {
    let mut parts = token.split('.');
    let _header = parts.next()?;
    let payload = parts.next()?;
    let _sig = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let bytes = decode_base64url(payload)?;
    serde_json::from_slice::<IssuerClaim>(&bytes)
        .ok()
        .map(|claims| claims.iss)
}

fn decode_base64url(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for byte in input.bytes() {
        if byte == b'=' {
            break;
        }
        let val = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(str::trim)
        .filter(|token| !token.is_empty())
}

fn device_id(headers: &HeaderMap) -> Result<Option<Uuid>> {
    let Some(value) = headers.get(DEVICE_HEADER) else {
        return Ok(None);
    };
    value
        .to_str()
        .ok()
        .and_then(|text| Uuid::parse_str(text.trim()).ok())
        .map(Some)
        .ok_or_else(|| AppError::BadRequest(format!("{DEVICE_HEADER} is not a uuid")))
}

/// The requests a connected assistant may make: those `takt-mcp` makes as the
/// account's device (`cli/src/remote/accounts.rs`), and no others. The account
/// itself and who its lists are shared with are for the owner, signed in to
/// Takt. A list of what is allowed, so a new route is the owner's until it is
/// added here.
pub fn assistant_may(method: &Method, path: &str) -> bool {
    matches!(
        (method.as_str(), path),
        ("GET", "/v1/account")
            | ("POST", "/v1/devices")
            | ("POST", "/v1/push")
            | ("GET", "/v1/changes")
    )
}

/// Middleware for every route that needs a signed-in user. Touches the
/// device's `last_seen_at` on the way, so the device list shows which are
/// still syncing — at most every five minutes, since every long-poll passes
/// through here and the list only needs to be roughly right.
pub async fn require_user(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Result<Response> {
    let token = bearer(request.headers()).ok_or(AppError::Unauthorized)?;
    // An agent token (`tokens.rs`) works only as a device works, never on
    // the account itself.
    let (verified, agent_token) = if crate::tokens::is_agent_token(token) {
        let (id, account) = crate::tokens::resolve(&state.pool, token).await?;
        if !crate::tokens::agent_may(request.method(), request.uri().path()) {
            return Err(AppError::Forbidden(
                "an agent token can't do this; sign in to Takt".into(),
            ));
        }
        state.agent_budget.spend(id)?;
        let verified = Verified {
            account,
            email: None,
            oauth_client: None,
        };
        (verified, Some(id))
    } else {
        (state.verifier.verify(token).await?, None)
    };
    if verified.oauth_client.is_some() && !assistant_may(request.method(), request.uri().path()) {
        return Err(AppError::Forbidden(
            "a connected assistant can't do this; use the Takt app".into(),
        ));
    }
    let account = verified.account;
    let device = device_id(request.headers())?;
    if let Some(device) = device {
        sqlx::query(
            "UPDATE devices SET last_seen_at = now() WHERE id = $1 AND account_id = $2 \
             AND (last_seen_at IS NULL OR last_seen_at < now() - interval '5 minutes')",
        )
        .bind(device)
        .bind(account)
        .execute(&state.pool)
        .await?;
    }
    request.extensions_mut().insert(Caller {
        account,
        email: verified.email,
        device,
        agent_token,
        oauth_client: verified.oauth_client,
    });
    Ok(next.run(request).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jsonwebtoken::{EncodingKey, Header, encode};
    use serde_json::json;

    const ISSUER: &str = "https://example.supabase.co/auth/v1";
    const USER: &str = "6f1c1f9e-2a4b-4c55-9d0e-1a2b3c4d5e6f";

    /// A throwaway P-256 key, made for these tests and used nowhere else.
    const EC_PRIVATE: &str = "-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgypKY4u7/jCnQWKup
H3zFf/VgL3GwhAj9zYO04s+AdDyhRANCAAS3aR0qiG9wmU00685wwCMw7KKzUtmc
Y0n5D5E5J6BugCwN/1kNn5nOxyExZhNLvA8XCzu2nnaT3ntsZXmuMzvf
-----END PRIVATE KEY-----";

    fn jwks() -> String {
        json!({"keys": [{"kty": "EC", "crv": "P-256", "alg": "ES256", "kid": "k1", "use": "sig",
            "x": "t2kdKohvcJlNNOvOcMAjMOyis1LZnGNJ-Q-ROSegboA",
            "y": "LA3_WQ2fmc7HITFmE0u8DxcLO7aedpPee2xlea4zO98"}]})
        .to_string()
    }

    fn claims(issuer: &str, role: &str, exp_from_now: i64) -> serde_json::Value {
        json!({"sub": USER, "email": "me@example.com", "role": role, "aud": "authenticated",
               "iss": issuer, "exp": chrono::Utc::now().timestamp() + exp_from_now})
    }

    fn es256(kid: &str, claims: &serde_json::Value) -> String {
        let mut header = Header::new(Algorithm::ES256);
        header.kid = Some(kid.into());
        let key = EncodingKey::from_ec_pem(EC_PRIVATE.as_bytes()).expect("key");
        encode(&header, claims, &key).expect("token")
    }

    #[tokio::test]
    async fn a_token_signed_by_the_published_key_is_the_user() {
        let verifier = Verifier::with_jwks(ISSUER, &jwks()).expect("jwks");
        let token = es256("k1", &claims(ISSUER, "authenticated", 600));
        let verified = verifier.verify(&token).await.expect("valid");
        assert_eq!(verified.account.to_string(), USER);
        assert_eq!(verified.email.as_deref(), Some("me@example.com"));
        assert_eq!(verified.oauth_client, None);

        let mut connector = claims(ISSUER, "authenticated", 600);
        connector["client_id"] = json!("claude");
        let verified = verifier
            .verify(&es256("k1", &connector))
            .await
            .expect("valid");
        assert_eq!(verified.oauth_client.as_deref(), Some("claude"));
    }

    #[test]
    fn an_assistant_may_only_work_as_a_device() {
        for (method, path) in [
            (Method::GET, "/v1/account"),
            (Method::POST, "/v1/devices"),
            (Method::POST, "/v1/push"),
            (Method::GET, "/v1/changes"),
        ] {
            assert!(assistant_may(&method, path), "{method} {path}");
        }
        for (method, path) in [
            (Method::POST, "/v1/account"),
            (Method::POST, "/v1/account/delete"),
            (Method::POST, "/v1/account/delete/"),
            (Method::POST, "/v1/sign-out"),
            (Method::GET, "/v1/spaces"),
            (Method::POST, "/v1/spaces"),
            (Method::POST, "/v1/a-route-added-later"),
        ] {
            assert!(!assistant_may(&method, path), "{method} {path}");
        }
    }

    #[tokio::test]
    async fn anything_else_is_refused() {
        let verifier = Verifier::with_jwks(ISSUER, &jwks()).expect("jwks");
        for token in [
            es256("k1", &claims(ISSUER, "authenticated", -600)),
            es256(
                "k1",
                &claims("https://other.supabase.co/auth/v1", "authenticated", 600),
            ),
            es256("k1", &claims(ISSUER, "anon", 600)),
            es256("unknown", &claims(ISSUER, "authenticated", 600)),
            "not a token".to_owned(),
        ] {
            assert!(verifier.verify(&token).await.is_err());
        }
        // HS256 with no secret configured: refused, not trusted.
        let hs = encode(
            &Header::new(Algorithm::HS256),
            &claims(ISSUER, "authenticated", 600),
            &EncodingKey::from_secret(b"guess"),
        )
        .expect("token");
        assert!(verifier.verify(&hs).await.is_err());
    }

    #[tokio::test]
    async fn a_legacy_secret_signs_hs256_tokens() {
        let verifier = Verifier::with_secret(ISSUER, "s3cret");
        let sign = |secret: &[u8]| {
            encode(
                &Header::new(Algorithm::HS256),
                &claims(ISSUER, "authenticated", 600),
                &EncodingKey::from_secret(secret),
            )
            .expect("token")
        };
        assert!(verifier.verify(&sign(b"s3cret")).await.is_ok());
        assert!(verifier.verify(&sign(b"wrong")).await.is_err());
    }

    #[tokio::test]
    async fn multi_verifier_routes_by_issuer_and_refuses_cross_issuer_tokens() {
        const GOTRUE_ISSUER: &str = "https://auth.takt.maybeitssoftware.co.uk/auth/v1";
        const UNKNOWN_ISSUER: &str = "https://evil.example/auth/v1";
        let multi = MultiVerifier::new([
            Verifier::with_jwks(ISSUER, &jwks()).expect("jwks"),
            Verifier::with_secret(GOTRUE_ISSUER, "gotrue-secret"),
        ]);

        let hs256 = |issuer: &str, secret: &[u8]| {
            encode(
                &Header::new(Algorithm::HS256),
                &claims(issuer, "authenticated", 600),
                &EncodingKey::from_secret(secret),
            )
            .expect("token")
        };

        // Both issuers are accepted concurrently for the same user UUID.
        let a = multi
            .verify(&es256("k1", &claims(ISSUER, "authenticated", 600)))
            .await
            .expect("supabase es256 accepted");
        let b = multi
            .verify(&hs256(GOTRUE_ISSUER, b"gotrue-secret"))
            .await
            .expect("gotrue hs256 accepted");
        assert_eq!(a.account.to_string(), USER);
        assert_eq!(a.account, b.account);
        assert_eq!(a.email, b.email);
        assert_eq!((a.oauth_client, b.oauth_client), (None, None));

        // A connected assistant's token is known for one from either issuer.
        let connector = |issuer: &str| {
            let mut claims = claims(issuer, "authenticated", 600);
            claims["client_id"] = json!("claude");
            claims
        };
        let from_gotrue = encode(
            &Header::new(Algorithm::HS256),
            &connector(GOTRUE_ISSUER),
            &EncodingKey::from_secret(b"gotrue-secret"),
        )
        .expect("token");
        for token in [es256("k1", &connector(ISSUER)), from_gotrue] {
            let verified = multi.verify(&token).await.expect("accepted");
            assert_eq!(verified.oauth_client.as_deref(), Some("claude"));
        }

        // Cross-issuer keys, unknown issuers, missing iss, and garbage are refused.
        let no_iss = encode(
            &Header::new(Algorithm::HS256),
            &json!({"sub": USER, "role": "authenticated", "aud": "authenticated",
                    "exp": chrono::Utc::now().timestamp() + 600}),
            &EncodingKey::from_secret(b"gotrue-secret"),
        )
        .expect("token");
        for bad in [
            hs256(ISSUER, b"gotrue-secret"),
            es256("k1", &claims(GOTRUE_ISSUER, "authenticated", 600)),
            hs256(UNKNOWN_ISSUER, b"gotrue-secret"),
            es256("k1", &claims(UNKNOWN_ISSUER, "authenticated", 600)),
            no_iss,
            "not.a.jwt".to_owned(),
        ] {
            assert!(
                matches!(multi.verify(&bad).await, Err(AppError::Unauthorized)),
                "expected 401 for {bad}"
            );
        }
    }

    #[tokio::test]
    async fn unknown_issuer_is_refused_without_fetching_jwks() {
        use axum::Router;
        use axum::routing::get;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let fetches = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&fetches);
        let app = Router::new().route(
            "/auth/v1/.well-known/jwks.json",
            get(move || {
                let counter = Arc::clone(&counter);
                async move {
                    counter.fetch_add(1, Ordering::SeqCst);
                    jwks()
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

        let base = format!("http://{addr}");
        let known_issuer = format!("{base}/auth/v1");
        let multi = MultiVerifier::for_projects(&[base], None);

        // Unknown issuer with an unseen kid: refused immediately, zero HTTP requests.
        let foreign = es256(
            "unseen-kid",
            &claims("https://stranger.example/auth/v1", "authenticated", 600),
        );
        assert!(matches!(
            multi.verify(&foreign).await,
            Err(AppError::Unauthorized)
        ));
        assert!(matches!(
            multi.verify("garbage").await,
            Err(AppError::Unauthorized)
        ));
        assert_eq!(
            fetches.load(Ordering::SeqCst),
            0,
            "unknown issuers must never trigger a JWKS fetch"
        );

        // A valid token for the configured issuer does fetch and verify.
        let valid = es256("k1", &claims(&known_issuer, "authenticated", 600));
        let verified = multi.verify(&valid).await.expect("valid");
        assert_eq!(verified.account.to_string(), USER);
        assert_eq!(fetches.load(Ordering::SeqCst), 1);

        server.abort();
    }
}
