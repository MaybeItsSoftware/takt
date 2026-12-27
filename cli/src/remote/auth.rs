//! Who a request is from: a Supabase Auth user, through an OAuth client.
//!
//! An assistant (Claude, ChatGPT, any MCP client) gets its token from the
//! Supabase project's OAuth 2.1 server, on the user's say-so at the consent
//! page (`site/oauth/consent/`). That token is an ordinary Supabase access
//! token for the user — `aud` and `role` both `authenticated` — with the
//! client's `client_id` beside them, so it is checked exactly as the sync
//! server checks an app's (`sync-server/src/auth.rs`, which this follows),
//! and the sync server accepts it as it stands when it is passed on.
//!
//! Blocking, like the rest of the remote server: every request runs on
//! tokio's blocking pool, and this fetches the key set with `ureq`.

use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::RwLock;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// How soon an unknown key id may trigger another fetch of the key set, so a
/// flood of tokens naming made-up keys can't become a flood of fetches.
const REFETCH_AFTER: Duration = Duration::from_secs(30);

/// The signed-in user a token proves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    pub account: Uuid,
    /// The OAuth client that holds the token, when it came through one.
    pub client_id: Option<String>,
}

/// Checks Supabase access tokens: asymmetric ones against the project's
/// published keys, and HS256 ones against the legacy shared secret when one
/// is configured (a project still on it, and the tests).
pub struct Verifier {
    issuer: String,
    jwks_url: Option<String>,
    secret: Option<DecodingKey>,
    keys: RwLock<HashMap<String, (DecodingKey, Algorithm)>>,
    fetched: RwLock<Option<Instant>>,
}

pub(crate) fn normalise_base(url: &str) -> &str {
    let trimmed = url.trim().trim_end_matches('/');
    trimmed
        .strip_suffix("/auth/v1")
        .map(|base| base.trim_end_matches('/'))
        .unwrap_or(trimmed)
}

impl Verifier {
    /// For an auth server at `auth_url` (e.g. `https://auth.example.com` or
    /// `https://<ref>.supabase.co`).
    pub fn for_project(auth_url: &str, hs256_secret: Option<&str>) -> Self {
        let base = normalise_base(auth_url);
        let mut verifier = Self::new(format!("{base}/auth/v1"), hs256_secret);
        verifier.jwks_url = Some(format!("{base}/auth/v1/.well-known/jwks.json"));
        verifier
    }

    /// Accepts tokens from `issuer` signed with `secret` (HS256) only.
    pub fn with_secret(issuer: &str, secret: &str) -> Self {
        Self::new(issuer.to_owned(), Some(secret))
    }

    /// Accepts tokens from `issuer` signed by a key in `jwks`, never fetching.
    pub fn with_jwks(issuer: &str, jwks: &str) -> Result<Self, String> {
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
        }
    }

    fn load(&self, jwks: &str) -> Result<(), String> {
        let set: JwkSet =
            serde_json::from_str(jwks).map_err(|e| format!("unreadable key set: {e}"))?;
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

    fn refresh(&self) -> Result<(), String> {
        let Some(url) = &self.jwks_url else {
            return Ok(());
        };
        if self
            .fetched
            .read()
            .expect("fetched lock")
            .is_some_and(|at| at.elapsed() < REFETCH_AFTER)
        {
            return Ok(());
        }
        *self.fetched.write().expect("fetched lock") = Some(Instant::now());
        let body = ureq::get(url)
            .timeout(Duration::from_secs(10))
            .call()
            .map_err(|e| format!("fetching the key set: {e}"))?
            .into_string()
            .map_err(|e| format!("reading the key set: {e}"))?;
        self.load(&body)
    }

    /// The caller a token proves, or nothing for anything short of a valid,
    /// unexpired user token from this project.
    pub fn verify(&self, token: &str) -> Option<Caller> {
        let header = decode_header(token).ok()?;
        let (key, alg) = if header.alg == Algorithm::HS256 {
            (self.secret.clone()?, Algorithm::HS256)
        } else {
            let kid = header.kid?;
            let known = self.keys.read().expect("keys lock").get(&kid).cloned();
            match known {
                Some(found) => found,
                None => {
                    // A key we haven't seen: the project may have rotated.
                    if let Err(error) = self.refresh() {
                        super::log(
                            "warn",
                            &format!("could not refresh the signing keys: {error}"),
                        );
                        return None;
                    }
                    self.keys.read().expect("keys lock").get(&kid).cloned()?
                }
            }
        };
        if alg != header.alg {
            return None;
        }
        let mut validation = Validation::new(alg);
        validation.set_audience(&["authenticated"]);
        validation.set_issuer(&[&self.issuer]);
        let claims = decode::<Value>(token, &key, &validation).ok()?.claims;
        if claims.get("role").and_then(Value::as_str) != Some("authenticated") {
            return None;
        }
        let account = Uuid::parse_str(claims.get("sub")?.as_str()?).ok()?;
        Some(Caller {
            account,
            client_id: claims
                .get("client_id")
                .and_then(Value::as_str)
                .map(str::to_owned),
        })
    }
}

/// Checks access tokens across one or more trusted issuers.
///
/// Routes each incoming JWT by its unverified `iss` claim to the matching
/// [`Verifier`], which then checks the signature, issuer, audience, role and
/// expiry. Unknown or malformed issuers are refused immediately without
/// triggering any JWKS fetch.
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

    /// For one or more auth base URLs (e.g. from `AUTH_URLS`, `AUTH_URL`, or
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

    pub fn verify(&self, token: &str) -> Option<Caller> {
        let issuer = unverified_issuer(token)?;
        let verifier = self.issuers.get(&issuer)?;
        verifier.verify(token)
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
    let claims: Value = serde_json::from_slice(&bytes).ok()?;
    claims.get("iss")?.as_str().map(str::to_owned)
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

/// What every agent token starts with (`sync-server/src/tokens.rs`).
pub const AGENT_TOKEN_PREFIX: &str = "takt_pat_";
/// What a caller through an agent token is called in place of a client id.
pub const AGENT_TOKEN_CLIENT: &str = "agent-token";
/// How long a token's account is remembered. Revoking is still immediate in
/// effect: every call syncs with the token first, and the sync server
/// refuses a revoked one.
const AGENT_TOKEN_TTL: Duration = Duration::from_secs(60);
/// The most tokens remembered at once; past it the memory starts again.
const AGENT_TOKEN_CACHE: usize = 10_000;

/// Whether `token` is an agent token (a personal access token a user made
/// for a developer agent, `docs/agent-auth.md`) rather than a Supabase JWT.
/// The same shape the sync server checks: the prefix and 64 hex characters.
pub fn is_agent_token(token: &str) -> bool {
    token
        .strip_prefix(AGENT_TOKEN_PREFIX)
        .is_some_and(|secret| secret.len() == 64 && secret.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Agent tokens are kept by the sync server, which says whose one is
/// (`GET /v1/account`); this remembers the answer briefly, so a busy agent
/// doesn't ask before every call.
#[derive(Default)]
pub struct AgentTokens {
    known: RwLock<HashMap<String, (Uuid, Instant)>>,
}

impl AgentTokens {
    /// The caller `token` proves: remembered, or else `lookup`'s answer.
    pub fn caller<E>(
        &self,
        token: &str,
        lookup: impl FnOnce(&str) -> Result<Uuid, E>,
    ) -> Result<Caller, E> {
        let remembered = self
            .known
            .read()
            .expect("agent tokens lock")
            .get(token)
            .filter(|(_, at)| at.elapsed() < AGENT_TOKEN_TTL)
            .map(|(account, _)| *account);
        let account = match remembered {
            Some(account) => account,
            None => {
                let account = lookup(token)?;
                let mut known = self.known.write().expect("agent tokens lock");
                if known.len() >= AGENT_TOKEN_CACHE {
                    known.clear();
                }
                known.insert(token.to_owned(), (account, Instant::now()));
                account
            }
        };
        Ok(Caller {
            account,
            client_id: Some(AGENT_TOKEN_CLIENT.to_owned()),
        })
    }
}

/// The token in an `Authorization: Bearer …` header value.
pub fn bearer(header: Option<&str>) -> Option<&str> {
    header?
        .strip_prefix("Bearer ")
        .or_else(|| header?.strip_prefix("bearer "))
        .map(str::trim)
        .filter(|token| !token.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use jsonwebtoken::{EncodingKey, Header, encode};
    use serde_json::json;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const ISSUER: &str = "https://example.supabase.co/auth/v1";
    const SECOND_ISSUER: &str = "https://auth.takt.example/auth/v1";
    const USER: &str = "6f1c1f9e-2a4b-4c55-9d0e-1a2b3c4d5e6f";

    /// The sync server's throwaway P-256 test key, used nowhere else.
    const EC_PRIVATE: &str = "-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgypKY4u7/jCnQWKup
H3zFf/VgL3GwhAj9zYO04s+AdDyhRANCAAS3aR0qiG9wmU00685wwCMw7KKzUtmc
Y0n5D5E5J6BugCwN/1kNn5nOxyExZhNLvA8XCzu2nnaT3ntsZXmuMzvf
-----END PRIVATE KEY-----";

    /// A second throwaway P-256 test key, for cross-issuer tests only.
    const EC_PRIVATE_B: &str = "-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgPaENAbMv+GkKe0HL
fYK0c0Dai173xkZZ3Vl19OKM+iShRANCAASJI3DyFbpzOhNokzR+NyVA5ual8Cte
5tIOh8K+kNY4wETfhSZX4sSaW4rO5hIIfH2N7sw+on8r3ew85Tv9WOv3
-----END PRIVATE KEY-----";

    fn jwks() -> String {
        json!({"keys": [{"kty": "EC", "crv": "P-256", "alg": "ES256", "kid": "k1", "use": "sig",
            "x": "t2kdKohvcJlNNOvOcMAjMOyis1LZnGNJ-Q-ROSegboA",
            "y": "LA3_WQ2fmc7HITFmE0u8DxcLO7aedpPee2xlea4zO98"}]})
        .to_string()
    }

    fn jwks_b() -> String {
        json!({"keys": [{"kty": "EC", "crv": "P-256", "alg": "ES256", "kid": "k1", "use": "sig",
            "x": "iSNw8hW6czoTaJM0fjclQObmpfArXubSDofCvpDWOMA",
            "y": "RN-FJlfixJpbis7mEgh8fY3uzD6ifyvd7DzlO_1Y6_c"}]})
        .to_string()
    }

    fn claims(issuer: &str, role: &str, exp_from_now: i64) -> Value {
        json!({"sub": USER, "role": role, "aud": "authenticated", "iss": issuer,
               "client_id": "claude", "exp": chrono::Utc::now().timestamp() + exp_from_now})
    }

    fn es256_with_key(pem: &str, kid: &str, claims: &Value) -> String {
        let mut header = Header::new(Algorithm::ES256);
        header.kid = Some(kid.into());
        let key = EncodingKey::from_ec_pem(pem.as_bytes()).expect("key");
        encode(&header, claims, &key).expect("token")
    }

    fn es256(kid: &str, claims: &Value) -> String {
        es256_with_key(EC_PRIVATE, kid, claims)
    }

    fn hs256(secret: &[u8], claims: &Value) -> String {
        encode(
            &Header::new(Algorithm::HS256),
            claims,
            &EncodingKey::from_secret(secret),
        )
        .expect("token")
    }

    fn serve_once(
        status: &str,
        body: String,
    ) -> (String, Arc<AtomicUsize>, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&hits);
        let status = status.to_owned();
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                counter.fetch_add(1, Ordering::SeqCst);
                let mut req = Vec::new();
                let mut chunk = [0u8; 256];
                while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => req.extend_from_slice(&chunk[..n]),
                    }
                }
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://{addr}"), hits, handle)
    }

    #[test]
    fn an_oauth_clients_token_is_its_user() {
        let verifier = Verifier::with_jwks(ISSUER, &jwks()).expect("jwks");
        let caller = verifier
            .verify(&es256("k1", &claims(ISSUER, "authenticated", 600)))
            .expect("valid");
        assert_eq!(caller.account.to_string(), USER);
        assert_eq!(caller.client_id.as_deref(), Some("claude"));
    }

    #[test]
    fn anything_else_is_refused() {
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
            assert!(verifier.verify(&token).is_none());
        }
        // HS256 with no secret configured: refused, not trusted.
        let hs = hs256(b"guess", &claims(ISSUER, "authenticated", 600));
        assert!(verifier.verify(&hs).is_none());
    }

    #[test]
    fn multi_verifier_accepts_both_issuers_and_refuses_cross_issuer_and_unknown() {
        const UNKNOWN_ISSUER: &str = "https://evil.example/auth/v1";
        let multi = MultiVerifier::new([
            Verifier::with_jwks(ISSUER, &jwks()).expect("jwks a"),
            Verifier::with_jwks(SECOND_ISSUER, &jwks_b()).expect("jwks b"),
        ]);

        // Tokens from both issuers are accepted with their own keys.
        let caller_a = multi
            .verify(&es256_with_key(
                EC_PRIVATE,
                "k1",
                &claims(ISSUER, "authenticated", 600),
            ))
            .expect("issuer A accepted");
        let caller_b = multi
            .verify(&es256_with_key(
                EC_PRIVATE_B,
                "k1",
                &claims(SECOND_ISSUER, "authenticated", 600),
            ))
            .expect("issuer B accepted");
        assert_eq!(caller_a.account.to_string(), USER);
        assert_eq!(caller_a, caller_b);

        // Issuer A's key signing a token claiming issuer B (and vice versa),
        // unknown issuers, missing iss, and malformed tokens are all refused.
        let no_iss = es256(
            "k1",
            &json!({"sub": USER, "role": "authenticated", "aud": "authenticated",
                    "exp": chrono::Utc::now().timestamp() + 600}),
        );
        for bad in [
            es256_with_key(
                EC_PRIVATE,
                "k1",
                &claims(SECOND_ISSUER, "authenticated", 600),
            ),
            es256_with_key(EC_PRIVATE_B, "k1", &claims(ISSUER, "authenticated", 600)),
            es256_with_key(
                EC_PRIVATE,
                "k1",
                &claims(UNKNOWN_ISSUER, "authenticated", 600),
            ),
            es256_with_key(
                EC_PRIVATE_B,
                "k1",
                &claims(UNKNOWN_ISSUER, "authenticated", 600),
            ),
            no_iss,
            "not.a.jwt".to_owned(),
            "garbage".to_owned(),
        ] {
            assert!(multi.verify(&bad).is_none(), "expected refusal for {bad}");
        }
    }

    #[test]
    fn multi_verifier_routes_hs256_safely_by_issuer() {
        const UNKNOWN_ISSUER: &str = "https://evil.example/auth/v1";
        let multi = MultiVerifier::new([
            Verifier::with_jwks(ISSUER, &jwks()).expect("jwks"),
            Verifier::with_secret(SECOND_ISSUER, "gotrue-secret"),
        ]);

        let a = multi
            .verify(&es256("k1", &claims(ISSUER, "authenticated", 600)))
            .expect("jwks issuer accepted");
        let b = multi
            .verify(&hs256(
                b"gotrue-secret",
                &claims(SECOND_ISSUER, "authenticated", 600),
            ))
            .expect("hs256 issuer accepted");
        assert_eq!(a, b);

        // Cross-issuer secret, wrong secret, JWKS key on HS256 issuer, and
        // unknown issuer are all refused.
        for bad in [
            hs256(b"gotrue-secret", &claims(ISSUER, "authenticated", 600)),
            hs256(
                b"wrong-secret",
                &claims(SECOND_ISSUER, "authenticated", 600),
            ),
            es256("k1", &claims(SECOND_ISSUER, "authenticated", 600)),
            hs256(
                b"gotrue-secret",
                &claims(UNKNOWN_ISSUER, "authenticated", 600),
            ),
        ] {
            assert!(multi.verify(&bad).is_none(), "expected refusal for {bad}");
        }

        // `for_projects` shares an optional HS256 secret across configured issuers
        // and refuses unknown issuers or HS256 when unset.
        let bases = vec![
            "https://example.supabase.co".to_owned(),
            "https://auth.takt.example".to_owned(),
        ];
        let with_secret = MultiVerifier::for_projects(&bases, Some("shared-secret"));
        assert!(
            with_secret
                .verify(&hs256(
                    b"shared-secret",
                    &claims(ISSUER, "authenticated", 600)
                ))
                .is_some()
        );
        assert!(
            with_secret
                .verify(&hs256(
                    b"shared-secret",
                    &claims(SECOND_ISSUER, "authenticated", 600)
                ))
                .is_some()
        );
        assert!(
            with_secret
                .verify(&hs256(
                    b"shared-secret",
                    &claims(UNKNOWN_ISSUER, "authenticated", 600)
                ))
                .is_none()
        );

        let without_secret = MultiVerifier::for_projects(&bases, None);
        assert!(
            without_secret
                .verify(&hs256(
                    b"shared-secret",
                    &claims(ISSUER, "authenticated", 600)
                ))
                .is_none()
        );
    }

    #[test]
    fn unknown_issuer_and_jwks_failure_do_not_break_other_issuers() {
        let (broken_base, broken_hits, broken_server) =
            serve_once("500 Internal Server Error", String::new());
        let (working_base, working_hits, working_server) = serve_once("200 OK", jwks());

        let broken_issuer = format!("{broken_base}/auth/v1");
        let working_issuer = format!("{working_base}/auth/v1");
        let multi = MultiVerifier::for_projects(&[broken_base, working_base], None);

        // Constructing the verifier never fetches JWKS on startup.
        assert_eq!(broken_hits.load(Ordering::SeqCst), 0);
        assert_eq!(working_hits.load(Ordering::SeqCst), 0);

        // Unknown issuer with an unseen kid: refused immediately, zero HTTP requests.
        let foreign = es256(
            "unseen-kid",
            &claims("https://stranger.example/auth/v1", "authenticated", 600),
        );
        assert!(multi.verify(&foreign).is_none());
        assert_eq!(broken_hits.load(Ordering::SeqCst), 0);
        assert_eq!(working_hits.load(Ordering::SeqCst), 0);

        // Broken issuer fails its JWKS fetch and returns None.
        let broken_token = es256("k1", &claims(&broken_issuer, "authenticated", 600));
        assert!(multi.verify(&broken_token).is_none());
        assert_eq!(broken_hits.load(Ordering::SeqCst), 1);
        assert_eq!(working_hits.load(Ordering::SeqCst), 0);

        // The other issuer's tokens still fetch their own JWKS and verify.
        let working_token = es256("k1", &claims(&working_issuer, "authenticated", 600));
        let caller = multi
            .verify(&working_token)
            .expect("working issuer accepted");
        assert_eq!(caller.account.to_string(), USER);
        assert_eq!(working_hits.load(Ordering::SeqCst), 1);

        broken_server.join().expect("broken server thread");
        working_server.join().expect("working server thread");
    }

    #[test]
    fn an_agent_token_is_told_from_a_jwt() {
        let token = format!("takt_pat_{}", "0a".repeat(32));
        assert!(is_agent_token(&token));
        assert!(!is_agent_token("takt_pat_abc"));
        assert!(!is_agent_token(&format!("takt_pat_{}", "g".repeat(64))));
        assert!(!is_agent_token(&es256(
            "k1",
            &claims(ISSUER, "authenticated", 600)
        )));
    }

    #[test]
    fn an_agent_tokens_account_is_asked_once_then_remembered() {
        let tokens = AgentTokens::default();
        let account = Uuid::parse_str(USER).expect("uuid");
        let asked = std::cell::Cell::new(0);
        let lookup = |_: &str| -> Result<Uuid, ()> {
            asked.set(asked.get() + 1);
            Ok(account)
        };
        let caller = tokens.caller("t", lookup).expect("caller");
        assert_eq!(caller.account, account);
        assert_eq!(caller.client_id.as_deref(), Some(AGENT_TOKEN_CLIENT));
        tokens.caller("t", lookup).expect("caller");
        assert_eq!(asked.get(), 1);
        // A refusal isn't remembered: the next call asks again.
        assert!(tokens.caller("u", |_| Err::<Uuid, _>("refused")).is_err());
        tokens.caller("u", lookup).expect("caller");
        assert_eq!(asked.get(), 2);
    }

    #[test]
    fn a_bearer_header_gives_its_token() {
        assert_eq!(bearer(Some("Bearer abc ")), Some("abc"));
        assert_eq!(bearer(Some("Bearer ")), None);
        assert_eq!(bearer(Some("Basic abc")), None);
        assert_eq!(bearer(None), None);
    }
}
