# takt-sync-server

The row-sync server Takt's Mac, iPhone and Android apps replicate their
workspace through. `../docs/sync.md` is the protocol; this crate is its server
half. It stores rows and merges them by per-column last-write-wins, and knows
nothing about tasks.

To run it yourself (a Supabase project for accounts, this server and
Postgres under Docker Compose, Caddy for TLS, and pointing the apps at it),
see [`docs/self-hosting.md`](../docs/self-hosting.md).

## Layout

| File | What |
| --- | --- |
| `src/merge.rs` | The merge rule, pure and unit-tested without a database |
| `src/push.rs` | `POST /v1/push`: one transaction per push, serialised by an advisory lock |
| `src/changes.rs` | `GET /v1/changes`: the paged feed and its long-poll |
| `src/notify.rs` | `LISTEN rows_changed`, fanned out to waiting long-polls |
| `src/realtime.rs` | The Supabase Realtime broadcast a push sends, and the access policy that lets an account's devices hear it |
| `src/auth.rs` | Checking the Supabase access token each request carries |
| `src/devices.rs` | Registering a device, the account's devices, signing out, deleting an account |
| `src/spaces.rs` | Shared lists: spaces, members, invites |
| `src/billing.rs` | Takt Sync: the RevenueCat webhook, and the `402` for an unsubscribed account when `REQUIRE_SUBSCRIPTION` is on |
| `migrations/` | The Postgres schema, applied at boot |

## Configuration

| Variable | |
| --- | --- |
| `DATABASE_URL` | Required. On Supabase, the **session** pooler (port 5432): `LISTEN` needs a session, which the transaction pooler (6543) doesn't keep. The server keeps its tables in a `sync` schema, which the Data API doesn't expose. |
| `PORT` | Default 8080. |
| `AUTH_URLS` | Required (unless `SUPABASE_URL` is set). Comma-separated auth server base URLs (e.g. `https://auth.example.com,https://<ref>.supabase.co`). Incoming tokens are routed by unverified `iss` (`<base>/auth/v1`); unknown issuers get `401` without fetching any keys. |
| `WEB_APP_ORIGINS` | Optional. Comma-separated origins the web app (`web/`) is served from, e.g. `https://app.example.com`. Only these may call the sync and account routes from a browser; unset, none may. Anything that isn't a whole origin stops the server from starting. |
| `SUPABASE_URL` | Legacy single-issuer fallback for `AUTH_URLS`. |
| `AUTH_JWT_SECRET` | Optional. Shared HS256 secret for auth servers signing with HS256 (falls back to `SUPABASE_JWT_SECRET`). |
| `SUPABASE_JWT_SECRET` | Legacy fallback for `AUTH_JWT_SECRET`. |
| `AUTH_ADMIN_URL` | Optional. Base URL for account deletion (`DELETE <base>/auth/v1/admin/users/:id`). Defaults to the first URL in `AUTH_URLS` (or `SUPABASE_URL` for `SUPABASE_SECRET_KEY`). |
| `AUTH_ADMIN_JWT_SECRET` | Optional. Standalone GoTrue JWT secret; mints a 60-second HS256 `service_role` JWT per delete call. Takes precedence over `SUPABASE_SECRET_KEY`. |
| `SUPABASE_SECRET_KEY` | Optional. Hosted Supabase secret API key, used only to delete the user when `AUTH_ADMIN_JWT_SECRET` is unset. Without either secret, deleting answers 503. |
| `APPLE_TEAM_ID`, `APPLE_SIGNIN_KEY_ID` | Optional, with the key below. The Apple developer team, and the id of a key with Sign in with Apple enabled, for revoking it when an account is deleted. Without all three, deleting still works and answers `appleRevoked: false`. |
| `APPLE_SIGNIN_PRIVATE_KEY` | The `.p8` key's text; line breaks may be written `\n`. |
| `APPLE_SIGNIN_PRIVATE_KEY_FILE` | Or the path to the `.p8`, read at boot, when `APPLE_SIGNIN_PRIVATE_KEY` is unset. |
| `APPLE_APP_ID`, `APPLE_SERVICES_ID` | The iPhone app's id and the web Services ID. Default to Takt's, `uk.co.maybeitssoftware.takt` and `uk.co.maybeitssoftware.takt.signin`. |
| `RUST_LOG` | Log filter, default `info`. Logs are JSON lines. |
| `REQUIRE_SUBSCRIPTION` | Off unless set to `true`. Leave it off when you host your own: every feature is free. Takt's hosted server turns it on, and then pushing, pulling and the shared-list calls answer `402` to an account without Takt Sync. |
| `COMP_ACCOUNTS` | Optional, with `REQUIRE_SUBSCRIPTION`. Comma-separated account ids that sync free. |
| `REVENUECAT_WEBHOOK_SECRET` | Optional. The Authorization header RevenueCat sends to `POST /v1/webhooks/revenuecat`. Without it that route answers 404. |

## Running locally

```bash
DATABASE_URL=postgres://localhost/priority_sync cargo run
```

## Tests

The unit tests need nothing. The integration tests in `tests/api.rs` need a
Postgres server: `#[sqlx::test]` creates a fresh database per test from
`DATABASE_URL`, so the user in it must be able to `CREATE DATABASE`.

A throwaway server with Homebrew's Postgres:

```bash
PGDIR=$(mktemp -d)
initdb -D "$PGDIR/data" -U postgres --auth=trust >/dev/null
pg_ctl -D "$PGDIR/data" -o "-p 54329 -k $PGDIR" -l "$PGDIR/log" start

DATABASE_URL=postgres://postgres@localhost:54329/postgres cargo test

pg_ctl -D "$PGDIR/data" stop && rm -rf "$PGDIR"
```

Or with Docker:

```bash
docker run --rm -d --name sync-pg -e POSTGRES_HOST_AUTH_METHOD=trust -p 54329:5432 postgres:16
DATABASE_URL=postgres://postgres@localhost:54329/postgres cargo test
docker stop sync-pg
```

The gates:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
docker build .
```

## Deploying

Takt's own: Google Cloud Run, service `takt-sync` in project `takt-511416`
(europe-west1), with `api.takt.maybeitssoftware.co.uk` mapped to it, built from
this directory by `../scripts/deploy_sync_server.sh`. Its database is the
Supabase project's Postgres, through the session pooler.

Anyone else's: `docker-compose.yml` here runs the server with a Postgres of
its own, and Caddy for HTTPS behind the `tls` profile (`.env.example` lists
the settings). The walk-through is
[`docs/self-hosting.md`](../docs/self-hosting.md).
