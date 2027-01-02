pub use crate::apple::AppleConfig;
use axum::http::HeaderValue;
use std::env;

/// Credentials for deleting accounts (`POST /v1/account/delete`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdminConfig {
    /// Standalone GoTrue: mints a short-lived HS256 `service_role` JWT per call.
    Jwt { url: String, secret: String },
    /// Hosted Supabase: sends a static key in `apikey` and `Authorization: Bearer`.
    StaticKey { url: String, key: String },
}

/// The process's settings, all from the environment.
#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub port: u16,
    /// Auth base URLs whose access tokens are accepted (e.g.
    /// `https://auth.example.com`, `https://<ref>.supabase.co`).
    /// From `AUTH_URLS` (comma-separated), falling back to `SUPABASE_URL`.
    pub auth_urls: Vec<String>,
    /// Optional HS256 JWT secret for auth servers signing with a shared secret.
    /// From `AUTH_JWT_SECRET`, falling back to `SUPABASE_JWT_SECRET`.
    pub auth_jwt_secret: Option<String>,
    /// Admin credentials for deleting accounts, or `None` when account deletion
    /// is not configured.
    pub admin: Option<AdminConfig>,
    /// Credentials for revoking Sign in with Apple grants on account deletion,
    /// or `None` when Apple revocation is not configured.
    pub apple: Option<AppleConfig>,
    /// The origins the web app (`web/`) is served from, which a browser may
    /// call the sync and account routes from. From `WEB_APP_ORIGINS`
    /// (comma-separated); none, and no browser may, when unset.
    pub web_origins: Vec<HeaderValue>,
}

/// `https://app.example.com` and nothing looser: a path, a wildcard or
/// `null` is a mistake in the settings, which should stop the server rather
/// than leave the web app refused, or anyone let in.
fn parse_origins(raw: &str) -> Result<Vec<HeaderValue>, ConfigError> {
    raw.split(',')
        .map(|entry| entry.trim().trim_end_matches('/'))
        .filter(|entry| !entry.is_empty())
        .map(|origin| {
            let host = origin
                .strip_prefix("https://")
                .or_else(|| origin.strip_prefix("http://"));
            host.filter(|host| !host.is_empty() && !host.contains(['/', '*', '@', '?', '#']))
                .and_then(|_| HeaderValue::from_str(origin).ok())
                .ok_or_else(|| ConfigError::BadOrigin(origin.to_owned()))
        })
        .collect()
}

fn normalise_base_url(raw: &str) -> &str {
    let trimmed = raw.trim().trim_end_matches('/');
    trimmed
        .strip_suffix("/auth/v1")
        .map(|base| base.trim_end_matches('/'))
        .unwrap_or(trimmed)
}

fn parse_auth_urls(raw: &str) -> Vec<String> {
    let mut urls = Vec::new();
    for entry in raw.split(',') {
        let base = normalise_base_url(entry);
        if !base.is_empty() && !urls.iter().any(|existing| existing == base) {
            urls.push(base.to_owned());
        }
    }
    urls
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{0} is not set")]
    Missing(&'static str),
    #[error("PORT is not a port number: {0}")]
    BadPort(String),
    #[error("WEB_APP_ORIGINS has something that isn't an origin: {0}")]
    BadOrigin(String),
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| env::var(name).ok())
    }

    pub(crate) fn from_lookup<F>(lookup: F) -> Result<Self, ConfigError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let non_empty = |name: &str| {
            lookup(name)
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        let database_url = non_empty("DATABASE_URL").ok_or(ConfigError::Missing("DATABASE_URL"))?;
        let supabase_url = non_empty("SUPABASE_URL").map(|url| normalise_base_url(&url).to_owned());
        let auth_urls = match non_empty("AUTH_URLS") {
            Some(raw) => parse_auth_urls(&raw),
            None => supabase_url
                .as_deref()
                .map(parse_auth_urls)
                .unwrap_or_default(),
        };
        if auth_urls.is_empty() {
            return Err(ConfigError::Missing("AUTH_URLS or SUPABASE_URL"));
        }
        let port = match lookup("PORT") {
            Some(value) => value
                .trim()
                .parse()
                .map_err(|_| ConfigError::BadPort(value))?,
            None => 8080,
        };
        let auth_admin_url =
            non_empty("AUTH_ADMIN_URL").map(|url| normalise_base_url(&url).to_owned());
        let admin = if let Some(secret) = non_empty("AUTH_ADMIN_JWT_SECRET") {
            let url = auth_admin_url.unwrap_or_else(|| auth_urls[0].clone());
            Some(AdminConfig::Jwt { url, secret })
        } else if let Some(key) = non_empty("SUPABASE_SECRET_KEY") {
            let url = auth_admin_url
                .or(supabase_url)
                .unwrap_or_else(|| auth_urls[0].clone());
            Some(AdminConfig::StaticKey { url, key })
        } else {
            None
        };
        let apple_private_key = non_empty("APPLE_SIGNIN_PRIVATE_KEY")
            .map(|pem| pem.replace("\\n", "\n"))
            .or_else(|| {
                let path = non_empty("APPLE_SIGNIN_PRIVATE_KEY_FILE")?;
                match std::fs::read_to_string(&path) {
                    Ok(contents) => {
                        let trimmed = contents.trim();
                        (!trimmed.is_empty()).then(|| trimmed.to_owned())
                    }
                    Err(error) => {
                        tracing::warn!(
                            path = %path,
                            %error,
                            "could not read APPLE_SIGNIN_PRIVATE_KEY_FILE"
                        );
                        None
                    }
                }
            });
        let apple = match (
            non_empty("APPLE_TEAM_ID"),
            non_empty("APPLE_SIGNIN_KEY_ID"),
            apple_private_key,
        ) {
            (Some(team_id), Some(key_id), Some(private_key)) => Some(AppleConfig {
                team_id,
                key_id,
                private_key,
                app_id: non_empty("APPLE_APP_ID")
                    .unwrap_or_else(|| crate::apple::DEFAULT_APP_ID.to_owned()),
                services_id: non_empty("APPLE_SERVICES_ID")
                    .unwrap_or_else(|| crate::apple::DEFAULT_SERVICES_ID.to_owned()),
            }),
            _ => None,
        };
        Ok(Config {
            database_url,
            port,
            auth_urls,
            auth_jwt_secret: non_empty("AUTH_JWT_SECRET")
                .or_else(|| non_empty("SUPABASE_JWT_SECRET")),
            admin,
            apple,
            web_origins: parse_origins(&non_empty("WEB_APP_ORIGINS").unwrap_or_default())?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn from_pairs(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let map: HashMap<&str, String> = pairs.iter().map(|(k, v)| (*k, (*v).to_owned())).collect();
        Config::from_lookup(|name| map.get(name).cloned())
    }

    #[test]
    fn web_origins_are_whole_origins_or_an_error() {
        let with = |origins: &str| {
            from_pairs(&[
                ("DATABASE_URL", "postgres://localhost/takt"),
                ("AUTH_URLS", "https://auth.example.com"),
                ("WEB_APP_ORIGINS", origins),
            ])
            .map(|config| config.web_origins)
        };
        assert!(with("").expect("none").is_empty());
        assert_eq!(
            with("https://app.example.com/, http://localhost:5173").expect("two"),
            ["https://app.example.com", "http://localhost:5173"]
        );
        for bad in [
            "*",
            "app.example.com",
            "https://*.example.com",
            "https://a.com/app",
        ] {
            assert!(matches!(with(bad), Err(ConfigError::BadOrigin(_))), "{bad}");
        }
    }

    #[test]
    fn supabase_env_behaves_as_before() {
        let cfg = from_pairs(&[
            ("DATABASE_URL", "postgres://localhost/takt"),
            ("SUPABASE_URL", "https://ref.supabase.co/"),
            ("SUPABASE_JWT_SECRET", "legacy-secret"),
            ("SUPABASE_SECRET_KEY", "sb_secret_123"),
        ])
        .expect("config");
        assert_eq!(cfg.auth_urls, vec!["https://ref.supabase.co"]);
        assert_eq!(cfg.auth_jwt_secret.as_deref(), Some("legacy-secret"));
        assert_eq!(
            cfg.admin,
            Some(AdminConfig::StaticKey {
                url: "https://ref.supabase.co".into(),
                key: "sb_secret_123".into(),
            })
        );
        assert_eq!(cfg.port, 8080);
    }

    #[test]
    fn auth_admin_jwt_secret_selects_minted_jwt_mode() {
        let cfg = from_pairs(&[
            ("DATABASE_URL", "postgres://localhost/takt"),
            (
                "AUTH_URLS",
                "https://auth.takt.example,https://ref.supabase.co",
            ),
            ("AUTH_ADMIN_URL", "https://auth.takt.example/auth/v1/"),
            ("AUTH_ADMIN_JWT_SECRET", "gotrue-secret"),
            ("SUPABASE_SECRET_KEY", "sb_secret_ignored"),
        ])
        .expect("config");
        assert_eq!(
            cfg.admin,
            Some(AdminConfig::Jwt {
                url: "https://auth.takt.example".into(),
                secret: "gotrue-secret".into(),
            })
        );

        // Without AUTH_ADMIN_URL, falls back to the first URL in AUTH_URLS.
        let cfg = from_pairs(&[
            ("DATABASE_URL", "postgres://localhost/takt"),
            (
                "AUTH_URLS",
                "https://auth.takt.example,https://ref.supabase.co",
            ),
            ("AUTH_ADMIN_JWT_SECRET", "gotrue-secret"),
        ])
        .expect("config");
        assert_eq!(
            cfg.admin,
            Some(AdminConfig::Jwt {
                url: "https://auth.takt.example".into(),
                secret: "gotrue-secret".into(),
            })
        );
    }

    #[test]
    fn no_admin_secret_disables_account_deletion() {
        let cfg = from_pairs(&[
            ("DATABASE_URL", "postgres://localhost/takt"),
            ("AUTH_URLS", "https://auth.takt.example"),
            ("AUTH_ADMIN_URL", "https://auth.takt.example"),
        ])
        .expect("config");
        assert_eq!(cfg.admin, None);
    }

    #[test]
    fn auth_urls_splits_normalises_and_overrides_supabase_url() {
        let cfg = from_pairs(&[
            ("DATABASE_URL", "postgres://localhost/takt"),
            (
                "AUTH_URLS",
                " https://auth.takt.example/ , https://ref.supabase.co/auth/v1/ , https://auth.takt.example ",
            ),
            ("SUPABASE_URL", "https://ignored.supabase.co"),
            ("AUTH_JWT_SECRET", "new-secret"),
            ("SUPABASE_JWT_SECRET", "old-secret"),
        ])
        .expect("config");
        assert_eq!(
            cfg.auth_urls,
            vec!["https://auth.takt.example", "https://ref.supabase.co"]
        );
        assert_eq!(cfg.auth_jwt_secret.as_deref(), Some("new-secret"));
    }

    #[test]
    fn blank_auth_urls_falls_back_to_supabase_url() {
        let cfg = from_pairs(&[
            ("DATABASE_URL", "postgres://localhost/takt"),
            ("AUTH_URLS", "   "),
            ("SUPABASE_URL", "https://ref.supabase.co"),
        ])
        .expect("config");
        assert_eq!(cfg.auth_urls, vec!["https://ref.supabase.co"]);
    }

    #[test]
    fn missing_both_auth_urls_and_supabase_url_fails() {
        let err = from_pairs(&[("DATABASE_URL", "postgres://localhost/takt")]).unwrap_err();
        assert!(matches!(
            err,
            ConfigError::Missing("AUTH_URLS or SUPABASE_URL")
        ));

        let err = from_pairs(&[
            ("DATABASE_URL", "postgres://localhost/takt"),
            ("AUTH_URLS", " , , "),
        ])
        .unwrap_err();
        assert!(matches!(
            err,
            ConfigError::Missing("AUTH_URLS or SUPABASE_URL")
        ));
    }

    #[test]
    fn apple_config_reads_inline_key_unescapes_newlines_and_applies_defaults() {
        let cfg = from_pairs(&[
            ("DATABASE_URL", "postgres://localhost/takt"),
            ("AUTH_URLS", "https://auth.takt.example"),
            ("APPLE_TEAM_ID", "TEAM123456"),
            ("APPLE_SIGNIN_KEY_ID", "KEY9876543"),
            (
                "APPLE_SIGNIN_PRIVATE_KEY",
                "-----BEGIN PRIVATE KEY-----\\nbody\\n-----END PRIVATE KEY-----",
            ),
        ])
        .expect("config");
        let apple = cfg.apple.expect("apple configured");
        assert_eq!(apple.team_id, "TEAM123456");
        assert_eq!(apple.key_id, "KEY9876543");
        assert_eq!(
            apple.private_key,
            "-----BEGIN PRIVATE KEY-----\nbody\n-----END PRIVATE KEY-----"
        );
        assert_eq!(apple.app_id, "uk.co.maybeitssoftware.takt");
        assert_eq!(apple.services_id, "uk.co.maybeitssoftware.takt.signin");

        let custom = from_pairs(&[
            ("DATABASE_URL", "postgres://localhost/takt"),
            ("AUTH_URLS", "https://auth.takt.example"),
            ("APPLE_TEAM_ID", "TEAM123456"),
            ("APPLE_SIGNIN_KEY_ID", "KEY9876543"),
            ("APPLE_SIGNIN_PRIVATE_KEY", "pem-data"),
            ("APPLE_APP_ID", "com.example.app"),
            ("APPLE_SERVICES_ID", "com.example.web"),
        ])
        .expect("config")
        .apple
        .expect("apple configured");
        assert_eq!(custom.app_id, "com.example.app");
        assert_eq!(custom.services_id, "com.example.web");
    }

    #[test]
    fn apple_config_reads_key_file_and_returns_none_when_incomplete_or_unreadable() {
        let cfg = from_pairs(&[
            ("DATABASE_URL", "postgres://localhost/takt"),
            ("AUTH_URLS", "https://auth.takt.example"),
            ("APPLE_TEAM_ID", "TEAM123456"),
            ("APPLE_SIGNIN_KEY_ID", "KEY9876543"),
            (
                "APPLE_SIGNIN_PRIVATE_KEY_FILE",
                concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tests/fixtures/apple_test_key.p8"
                ),
            ),
        ])
        .expect("config");
        assert!(cfg.apple.is_some());

        // Missing any of team id, key id, or key (including an unreadable path) => None, not Err.
        for extra in [
            vec![
                ("APPLE_TEAM_ID", "TEAM123456"),
                ("APPLE_SIGNIN_KEY_ID", "KEY1"),
            ],
            vec![
                ("APPLE_TEAM_ID", "TEAM123456"),
                ("APPLE_SIGNIN_PRIVATE_KEY", "pem"),
            ],
            vec![
                ("APPLE_SIGNIN_KEY_ID", "KEY1"),
                ("APPLE_SIGNIN_PRIVATE_KEY", "pem"),
            ],
            vec![
                ("APPLE_TEAM_ID", "TEAM123456"),
                ("APPLE_SIGNIN_KEY_ID", "KEY1"),
                (
                    "APPLE_SIGNIN_PRIVATE_KEY_FILE",
                    "/nonexistent/takt-apple-key-does-not-exist.p8",
                ),
            ],
        ] {
            let mut pairs = vec![
                ("DATABASE_URL", "postgres://localhost/takt"),
                ("AUTH_URLS", "https://auth.takt.example"),
            ];
            pairs.extend(extra);
            let cfg = from_pairs(&pairs).expect("boot never fails on missing apple config");
            assert_eq!(cfg.apple, None);
        }
    }
}
