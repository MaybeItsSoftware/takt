# Plan: Moving Takt Sync Off Supabase

**Status:** Design only (no code changes yet)  
**Date:** 2026-12-21  
**Branch:** `ezra/off-supabase` (based on `704529d9`)

## Context & Goals

Takt currently relies on **Supabase Cloud** (`rsckzmldfpfjdrvulwke`, Postgres 17.11, `eu-west-2`) for its database, Auth (including the OAuth 2.1 server for remote MCP), and Realtime broadcasts, plus **Google Cloud Run** (`takt-511416`, `europe-west1`) for `takt-sync` and `takt-mcp`.

Verified footprint on 2026-12-21:
- **Database:** 19 MB total. `auth.users`: 2 rows (`auth.identities`: 1 email, 1 Google). `sync` schema: `rows` 2,218, `devices` 4, `entitlements` 2, `spaces` / `space_members` / `space_invites` / `entitlement_events` 0. `storage.objects`: 0 (unused).
- **Available server:** Hetzner `cx23` (2 vCPU, 3.7 GB RAM, ~1.6 GB free, 25 GB disk free), Ubuntu, Docker, Coolify + Traefik (`/data/coolify/proxy/dynamic/`, Let's Encrypt HTTP challenge), already paid (~€6/mo) for Campus Toolbox (Next.js + Postgres 17 + PostgREST). Resizable to 4 vCPU / 8 GB for ~+€3/mo if ever needed.
- **Email & static site:** Resend (free tier: 3,000/mo, 100/day, domain already verified) and GitHub Pages (`takt.maybeitssoftware.co.uk`).

**Goal:** Eliminate all dependency on Supabase Cloud (database, auth, realtime) and Cloud Run request-time billing, with the lowest long-term monthly cost and ops burden for a solo student, while preserving existing accounts (and their UUIDs / RevenueCat entitlements).

---

## 1. Inventory of Supabase Usage

### 1.1 Auth Sign-In, Session & Account Flows

Every client currently hardcodes `https://rsckzmldfpfjdrvulwke.supabase.co` and its publishable key (`sb_publishable_…`), and receives deep-link callbacks at `takt://auth-callback`.

| Platform / Component | File(s) | What it does |
|---|---|---|
| **macOS desktop (Rust/GPUI)** | `desktop/src/sync/mod.rs` | Hardcodes `HOSTED_SERVER`, `SUPABASE_URL`, `SUPABASE_KEY`. Drives email/password sign-in/up, password reset, browser PKCE OAuth (`google`, `apple`), refresh, sign-out, account deletion. Calls `adopt_swift_session()` to read legacy Swift Keychain refresh token. No custom Supabase URL UI (server URL only). |
| **macOS desktop (Rust/GPUI)** | `desktop/src/sync/auth.rs` | Hand-rolled HTTP (`ureq`) client for GoTrue REST API (no Supabase SDK): `POST /auth/v1/token?grant_type={password,refresh_token,pkce}`, `POST /auth/v1/signup`, `POST /auth/v1/recover`, `GET /auth/v1/authorize` (PKCE S256), `PUT /auth/v1/user`, `POST /auth/v1/logout`. |
| **macOS desktop (Rust/GPUI)** | `desktop/src/sync/keychain.rs`, `desktop/src/main.rs`, `desktop/src/state/ask.rs` | Stores `Session` in Keychain (`uk.co.maybeitssoftware.takt.desktop.sync`); one-time read of legacy `uk.co.maybeitsadam.priority.supabase` / `supabase.auth.token`; handles `takt://auth-callback` in `main.rs`; help text in `ask.rs` mentions Supabase. |
| **iOS & shared Swift package** | `Package.swift`, `Package.resolved` | Links `supabase-swift` (`from: "2.55.0"`, **`Auth` product only** — does not link Realtime/PostgREST/Storage). |
| **iOS & shared Swift package** | `Sources/TaktSync/SyncTransport.swift` | Hardcodes `SyncServer.defaultURL`, `SyncServer.supabaseURL`, `SyncServer.supabasePublishableKey`, `authCallbackURL = takt://auth-callback`. Transport attaches `Authorization: Bearer <token>` and refreshes once on `401`. |
| **iOS & shared Swift package** | `Sources/TaktSync/SyncAuth.swift` | `SupabaseSyncAuth` wraps `supabase-swift`'s `AuthClient` (`<url>/auth/v1`, `apikey` header, PKCE, `KeychainLocalStorage(service: "uk.co.maybeitsadam.priority.supabase")`). Flows: **native Sign in with Apple** (`signInWithIdToken` + raw `SyncAppleNonce`), **web Google/Apple OAuth** (`ASWebAuthenticationSession` + PKCE), email/password sign-in/up/recovery/update, `signOut(scope: .local)`. |
| **iOS & shared Swift package** | `Sources/TaktSync/SyncSession.swift`, `Sources/TaktSync/SyncEndpoints.swift`, `Sources/TaktSync/SyncCredentialStore.swift` | Session lifecycle, `SyncEndpoints` (server + supabaseURL + supabaseKey), `SyncEndpointCheck` (`GET /health` + `GET /auth/v1/settings` with `apikey` header). |
| **iOS app** | `mobile/ios/project.yml`, `mobile/ios/TaktMobile/App/TaktApp.swift`, `mobile/ios/TaktMobile/Features/Settings/SyncController.swift`, `SyncSettingsView.swift`, `SettingsScreen.swift`, `Model/AppNavigation.swift` | `com.apple.developer.applesignin` entitlement, `takt://` URL scheme, `SignInWithAppleButton` + `SyncAppleNonce`, Google web button, email/password form, `openAuthLink` for `takt://auth-callback`. (iOS Settings currently exposes custom sync server URL only, not custom Supabase URL/key.) |
| **Android** | `mobile/android/gradle/libs.versions.toml`, `mobile/android/app/build.gradle.kts` | Links `io.github.jan-tennert.supabase:auth-kt:3.8.0` + `ktor-client-okhttp:3.5.1` (**Auth only**). `BuildConfig` defaults for `SYNC_SERVER`, `SUPABASE_URL`, `SUPABASE_PUBLISHABLE_KEY`, plus `GOOGLE_WEB_CLIENT_ID` (from Gradle/CI/`local.properties`). |
| **Android** | `mobile/android/app/src/main/kotlin/uk/co/maybeitsadam/takt/settings/SupabaseAccounts.kt`, `GoogleSignIn.kt`, `SyncCredentialStore.kt` | Wraps `supabase-kt` `Auth` plugin (`FlowType.PKCE`, `CustomTabs`, `SealedSessionManager` using AES-256-GCM in `AndroidKeyStore`). Flows: **native Google via Credential Manager** (`IDToken` + raw nonce against `GOOGLE_WEB_CLIENT_ID`), **web Apple in Custom Tab** (`takt://auth-callback`), email/password sign-in/up/reset/update. Maps Supabase error codes (`invalid_credentials`, `email_not_confirmed`, etc.). |
| **Android** | `mobile/android/app/src/main/kotlin/uk/co/maybeitsadam/takt/settings/SyncController.kt`, `ui/settings/SettingsScreen.kt`, `ui/AppShell.kt`, `app/src/main/AndroidManifest.xml` | Intent filter for `takt://auth-callback`, full 3-field "Use a different server" UI (`server`, `supabaseUrl`, `supabaseKey`), hides Google button when pointed at a non-hosted Supabase project. |
| **Android** | `mobile/android/core/.../SyncEndpoints.kt`, `mobile/android/data/.../SyncEndpointCheck.kt`, `SyncAccessTokens.kt`, `SyncTransport.kt` | Kotlin wrapper over Rust `sync_resolve_endpoints`, `/auth/v1/settings` check, token refresh mutex. |
| **Shared Rust core** | `core/src/sync/endpoints.rs`, `core/src/sync/wire.rs`, generated `Sources/TaktRustCore/TaktRustCore.swift`, `mobile/android/core/src/main/java/uniffi/takt_core/takt_core.kt` | `SyncEndpointsRecord { server_url, supabase_url, supabase_key }`, `sync_resolve_endpoints` (normalises `/auth/v1` & `/rest/v1`, rejects `sb_secret_` keys), `sync_body_is_json_object` (for `/auth/v1/settings`). |
| **Billing (RevenueCat)** | `sync-server/src/billing.rs`, `mobile/ios/.../TaktSyncPurchase.swift`, `mobile/android/.../TaktSyncPurchase.kt` | Does **not** call Supabase directly, but keys RevenueCat `app_user_id` and `sync.entitlements.account_id` / `COMP_ACCOUNTS` on the user's **UUID** (`sub` claim). Preserving user UUIDs keeps entitlements and RevenueCat history intact. |

### 1.2 Token Verification (JWKS / HS256)

| Component | File(s) | What it does |
|---|---|---|
| **Sync server** | `sync-server/src/auth.rs`, `sync-server/src/config.rs`, `sync-server/src/main.rs` | `Verifier::for_project(SUPABASE_URL, SUPABASE_JWT_SECRET)`: fetches `<SUPABASE_URL>/auth/v1/.well-known/jwks.json` (30 s refetch cooldown on unknown `kid`) for asymmetric JWTs (ES256/RS256), with optional HS256 fallback via `SUPABASE_JWT_SECRET`. Enforces `iss == <SUPABASE_URL>/auth/v1`, `aud == "authenticated"`, `role == "authenticated"`, `sub` parseable as UUID; reads `email` claim. |
| **Hosted MCP server** | `cli/src/remote/auth.rs`, `cli/src/remote/mod.rs` | Blocking (`ureq`) twin of `sync-server/src/auth.rs`: verifies the same `<SUPABASE_URL>/auth/v1/.well-known/jwks.json` (and optional `SUPABASE_JWT_SECRET`), enforces `iss`, `aud == "authenticated"`, `role == "authenticated"`, UUID `sub`, and reads optional `client_id`. Forwards the caller's bearer token directly to `takt-sync`. |

### 1.3 OAuth 2.1 Authorization Server (Hosted MCP)

| Component | File(s) | What it does |
|---|---|---|
| **Hosted MCP server** | `cli/src/remote/mod.rs` | Serves RFC 9728 `GET /.well-known/oauth-protected-resource` (and `/mcp` suffix) advertising `authorization_servers: ["<SUPABASE_URL>/auth/v1"]` and scopes `["openid", "email", "profile", "offline_access"]`. Relies on Supabase Auth's OAuth 2.1 server (`/.well-known/oauth-authorization-server/auth/v1`, static public client `Claude` ID `26b3e190-a85d-400f-adf6-1035031799cc`, dynamic registration off). |
| **Consent page (GitHub Pages)** | `site/oauth/consent/index.html` | Static page at `https://takt.maybeitssoftware.co.uk/oauth/consent/`. Imports `@supabase/supabase-js@2.119.2` from `esm.sh`, hardcodes `SUPABASE_URL` and `SUPABASE_KEY`, signs the user in (Google/Apple OAuth or email/password), and calls `supabase.auth.oauth.getAuthorizationDetails(id)`, `approveAuthorization(id)`, `denyAuthorization(id)`. |

### 1.4 Admin API Usage

| Component | File(s) | What it does |
|---|---|---|
| **Sync server — account deletion** | `sync-server/src/devices.rs`, `sync-server/src/main.rs`, `sync-server/src/config.rs` | `POST /v1/account/delete` calls `SupabaseAdmin::delete_user(uuid)` → `DELETE <SUPABASE_URL>/auth/v1/admin/users/{user}` with both `apikey: <SUPABASE_SECRET_KEY>` and `Authorization: Bearer <SUPABASE_SECRET_KEY>`. Runs inside the deletion transaction before commit; returns `503` if `SUPABASE_SECRET_KEY` is unset. |
| **Sync server — billing** | `sync-server/src/billing.rs` | **No Supabase API calls.** Reads/writes `sync.entitlements` and `sync.entitlement_events` in Postgres only; matches RevenueCat `app_user_id` to the account UUID. |
| **App Review helper script** | `scripts/review_account.sh` | Uses `supabase projects api-keys` CLI to fetch `service_role` key, then calls `GET/POST/PUT <SUPABASE_URL>/auth/v1/admin/users` to create/reset `appreview@maybeitssoftware.co.uk`. |

### 1.5 Realtime

Supabase Realtime was added solely to avoid Cloud Run request-time billing on idle long-polls. **None of the clients link a Supabase Realtime SDK** — all three implement a small hand-rolled Phoenix channel WebSocket client that automatically disables itself and falls back to `GET /v1/changes?wait=25` long-polling whenever `GET <server>/health` returns `"realtime": false`.

| Component | File(s) | What it does |
|---|---|---|
| **Sync server** | `sync-server/src/realtime.rs`, `sync-server/src/lib.rs`, `sync-server/src/main.rs`, `sync-server/src/push.rs`, `sync-server/src/spaces.rs` | At boot, `realtime::prepare` checks if `realtime.send(jsonb,text,text,boolean)` exists and creates/checks an RLS policy on `realtime.messages`. On plain Postgres, returns `false` and `/health` reports `{"ok":true,"realtime":false}`. On every push/space change, `realtime::nudge` always calls `pg_notify('rows_changed', '')` (for `LISTEN/NOTIFY` long-polls) and conditionally calls `realtime.send(...)` on `sync:<account>`. |
| **macOS desktop** | `desktop/src/sync/realtime.rs`, `desktop/src/sync/mod.rs`, `desktop/Cargo.toml` | `tungstenite` WebSocket to `wss://<supabase>/realtime/v1/websocket?apikey=…&vsn=1.0.0`, topic `realtime:sync:<account>`. Checks `/health`; when `realtime != true`, runs `GET /v1/changes?since=…&limit=1&wait=25` in a loop while foregrounded and rechecks `/health` every 10 min. |
| **iOS (`TaktSync`)** | `Sources/TaktSync/SyncRealtime.swift`, `Sources/TaktSync/SyncScheduler.swift`, `Sources/TaktSync/SyncSession.swift` | `URLSession.webSocketTask` Phoenix client. When `/health` says `realtime != true`, `SyncScheduler` holds `/v1/changes?wait=25` while foregrounded (120 s quick poll when backgrounded on Mac, `BGAppRefreshTask` on iOS). |
| **Android** | `mobile/android/data/.../SyncRealtime.kt`, `SyncScheduler.kt`, `SyncController.kt` | OkHttp WebSocket Phoenix client. When `/health` says `realtime != true`, `SyncScheduler` holds `/v1/changes?wait=25` while foregrounded + 15-min `WorkManager` periodic sync. |

### 1.6 Database, RLS, Policies, Functions & Triggers

| Location | Details |
|---|---|
| `sync-server/src/main.rs` | Connects with `DATABASE_URL` (session pooler on Supabase because `LISTEN` requires session mode), runs `SET search_path TO sync` on every connection, `CREATE SCHEMA IF NOT EXISTS sync`, and embedded `sqlx::migrate!("./migrations")`. |
| `sync-server/migrations/20261003200000_initial.sql`, `20261108120000_spaces.sql`, `20261108150000_entitlements.sql` | 7 tables (`devices`, `rows`, `spaces`, `space_members`, `space_invites`, `entitlements`, `entitlement_events`) + 1 sequence (`row_seq`). **Zero foreign keys to `auth.users`, zero triggers, zero custom SQL functions, zero Supabase extensions.** Uses standard Postgres `pg_advisory_xact_lock`, `LISTEN`/`NOTIFY`, `JSONB`, `UUID`, `TIMESTAMPTZ`. All 7 tables enable RLS (`ALTER TABLE … ENABLE ROW LEVEL SECURITY`) with **no policies** (deny-by-default for non-owners; `takt-sync` connects as table owner). |
| `sync-server/src/realtime.rs` | The **only** Supabase-specific DB dependencies in the entire repo: function `realtime.send(jsonb,text,text,boolean)` and RLS policy `"takt sync: an account hears its own nudges"` on `realtime.messages` calling `realtime.topic()` and `auth.uid()`. Both are optional and skipped cleanly on plain Postgres. |

### 1.7 Deployment, Scripts, CI, Legal & Docs

- **Docker / local stack:** `sync-server/docker-compose.yml`, `sync-server/.env.example`, `sync-server/Dockerfile`, `sync-server/Caddyfile`, `sync-server/.gcloudignore`, `cli/remote/Dockerfile`.
- **Scripts:** `scripts/deploy_sync_server.sh` (Cloud Run `takt-sync`; note comment lists legacy `RESEND_API_KEY`/`MAIL_FROM` kept in Cloud Run env), `scripts/deploy_mcp_server.sh` (Cloud Run `takt-mcp` with hardcoded `TAKT_SUPABASE_URL` default), `scripts/configure_billing.sh` (updates Cloud Run `takt-sync` env), `scripts/review_account.sh` (Supabase CLI + admin API).
- **CI (`.github/workflows/`):** `android-internal.yml` and `tramline-android.yml` pass `secrets.TAKT_GOOGLE_WEB_CLIENT_ID` (unchanged by leaving Supabase; Google Web client stays in GCP). No workflow deploys `takt-sync` or touches Supabase secrets. `pages.yml` warns if `site/privacy/index.html` diverges from the Google OAuth verification copy on `mis-website`.
- **Privacy policies (sub-processor disclosures):** `site/privacy/index.html` and `sync-server/static/privacy.html` explicitly name Supabase (London, UK) and Google Cloud (Belgium). Must be updated to Hetzner (and synced to `mis-website`).
- **Tests referencing Supabase/Realtime:** `sync-server/tests/api.rs`, `sync-tests/{SyncEndpointsTests,SyncRealtimeTests,SyncTransportTests}.swift`, `mobile/android/core/src/test/.../SyncEndpointsTest.kt`, `mobile/android/data/src/test/.../{SyncEndpointCheckTest,SyncRealtimeTest,SyncEngineTest,OkHttpSyncTransportTest}.kt`, `mobile/android/app/src/test/.../SyncSettingsTest.kt`.
- **Docs:** `docs/sync.md`, `docs/self-hosting.md`, `docs/remote-mcp.md`, `docs/android-google-sign-in.md`, `docs/google-verification.md`, `docs/store-listing.md`, `docs/e2e-sync-plan.md`, `docs/shared-lists-plan.md`, `sync-server/README.md`, `CLAUDE.md`.

---

## 2. Options Compared

| Criterion | **Option A: Self-host GoTrue + Postgres + `takt-sync` + `takt-mcp` on Hetzner** | **Option B: Built-in auth in `takt-sync` (Apple/Google + Resend OTP + OAuth 2.1) on Hetzner** | **Option C: Cloud Run + Neon Postgres + managed Auth (Firebase / Clerk / Auth0)** |
|---|---|---|---|
| **Monthly incremental cost** | **€0/mo** (runs on existing ~€6/mo Hetzner `cx23`; Resend free; R2/B2 free backups) | **€0/mo** (same) | **$10–$35+/mo** (Cloud Run long-poll billing blows past free tier; Neon compute hours burned by `LISTEN`) |
| **RAM on Hetzner `cx23`** (~1.6 GB free) | **~180–320 MB** (Postgres 17 ~100 MB, GoTrue ~60 MB, `takt-sync` ~25 MB, `takt-mcp` ~40 MB) | **~130–220 MB** (no GoTrue) | N/A |
| **Engineering effort** | **Low** (1–2 weekends: Compose + Traefik + small multi-issuer & admin JWT PR + URL swap in clients) | **High** (3–5 weeks: custom auth, Apple/Google OIDC + web OAuth + Apple `.p8` secret gen, Resend OTP/reset, OAuth 2.1 server, rewrite 3 native clients + consent UI) | **Medium–High** (rewrite 3 clients + consent UI for new auth vendor, plus replace Realtime or pay Cloud Run) |
| **Security & ops risk** | **Low** — GoTrue handles PKCE, OAuth 2.1, Apple/Google OIDC, bcrypt, refresh rotation, rate limits. Must track `supabase/auth` image updates & 180-day Apple web secret rotation. | **Medium–High** — bespoke auth + OAuth 2.1 code owned and audited by one student. Lowest container count once built. | **High** — double cold starts (Cloud Run + Neon), broken `LISTEN/NOTIFY` with scale-to-zero, vendor lock-in repeats the Supabase problem. |
| **Client-update impact** | **Minimal:** change default auth URL constant (+ optional Realtime removal later). Existing SDKs (`supabase-swift`, `supabase-kt`, `supabase-js`) and all auth flows stay intact. | **Major:** remove `supabase-swift`, `supabase-kt`, `ktor`, `supabase-js`; rewrite auth & settings UI on macOS, iOS, Android, and consent page. | **Major:** swap SDKs across all 3 platforms + consent page; still need a Realtime replacement to avoid Cloud Run billing. |
| **Existing accounts (UUIDs)** | **Seamless:** copy 2 `auth.users` + `auth.identities` rows verbatim (UUIDs, password hashes, Google link preserved). | **Preserved with work:** import UUIDs + emails + Google `sub` (and bcrypt hash if keeping passwords; if OTP-only, App Review needs a static bypass). | **Harder:** Firebase/Clerk generally cannot import arbitrary external UUIDs as primary `sub` (breaks RevenueCat + `sync.rows` mapping without a lookup table). |
| **MCP OAuth 2.1 (`takt-mcp`)** | **Works out of the box** (OSS `supabase/auth` includes the OAuth 2.1 server + existing consent page works with a 1-line URL change). | Must build OAuth 2.1 authorization/consent/token endpoints (~300–400 LOC) + rewrite `site/oauth/consent/index.html`. | Firebase has no OAuth 2.1 IdP; Auth0/Clerk OAuth 2.1 / custom consent hits paid tiers or complexity. |
| **Self-hosting story** | Good: `docker compose up` includes GoTrue + Postgres + `takt-sync` (no Supabase Cloud account needed). | Best: 2 containers (`postgres` + `takt-sync`) and 1 server URL in Settings. | Worse: still requires external cloud auth. |

### Why Option C (Cloud Run + Neon + Managed Auth) Fails on the Math

1. **Long-poll billing on Cloud Run is a deal-breaker without Supabase Realtime.** `sync-server/src/changes.rs` holds `GET /v1/changes?wait=25` for up to 25 s, and every foregrounded client (`desktop/src/sync/mod.rs`, `SyncScheduler.swift`, `SyncScheduler.kt`) chains those 25 s requests back-to-back continuously while the app is open. Cloud Run's free tier is 180,000 vCPU-seconds/month (50 vCPU-hours). **One user leaving Takt open on a Mac for 8 hours/day = 240 hours/month (864,000 request-seconds)** — 4.8× the free tier at 1 vCPU (~$15–$30/mo just for idle long-polling). Avoiding that requires adding *another* managed WebSocket vendor (Ably/Pusher/Cloudflare Durable Objects), multiplying ops and rewrite cost.
2. **Stacked cold starts + `LISTEN/NOTIFY` vs Neon scale-to-zero.** `sync-server/src/notify.rs` holds a persistent `PgListener` (`LISTEN rows_changed`). That either keeps Neon compute awake continuously (burning Neon's 190 free compute-hours/month in 8 days) or drops when Cloud Run scales to zero — in which case every wake-up pays Cloud Run cold start + `MIGRATOR.run()` + Neon compute wake-up (1.5–3.5 s latency on first sync or MCP tool call).
3. **Other self-hosted IdPs on Hetzner?** Keycloak and Authentik need 500 MB–1.5 GB RAM (too heavy for `cx23`). PocketBase (~25 MB) uses its own SQLite DB and lacks an OAuth 2.1 server for `takt-mcp`, while still forcing a full 3-platform client rewrite.

---

## 3. Recommendation & Migration Plan

### Recommendation: **Option A** (Self-Host GoTrue + Postgres 17 + `takt-sync` + `takt-mcp` on Hetzner `cx23`)

Option A is the optimal long-term choice for a solo student:
1. **€0/month incremental cost** — consolidates Postgres, Auth, `takt-sync`, and `takt-mcp` onto the Hetzner `cx23` Adam already pays for, decommissioning both Supabase Cloud and GCP Cloud Run.
2. **Drops Supabase Realtime for free** — on an always-on VPS, holding 25 s long-polls costs nothing, and `takt-sync` + all three clients *already* fall back to `LISTEN/NOTIFY` long-polling automatically when `/health` returns `realtime: false`.
3. **Low ops & security burden** — no hand-rolled OAuth 2.1, Apple/Google OIDC, password hashing, or brute-force limiting to maintain alongside university work; OSS `supabase/auth` (`ghcr.io/supabase/auth`) is MIT-licensed, ~60 MB RAM, and keeps Apple native, Google native/web, email/password (including App Review), and Claude MCP OAuth 2.1 working identically.
4. **Zero lock-in, clean future off-ramp** — `takt-sync` and `takt-mcp` only ever verify standard JWKS JWTs (`sub`, `email`, `aud`, `role`). If Adam ever wants Option B's ultra-minimal 2-container / 1-URL self-hosting story later, he can replace GoTrue on his own timetable without any cloud-billing pressure.

### Target Architecture on Hetzner `cx23`

Run a dedicated Docker Compose stack (e.g. `/opt/takt/` or managed via Coolify) on an internal Docker network `takt-net`, attached to Coolify's Traefik proxy network:

| Service | Image | RAM (typical) | Public Hostname (Traefik) | Notes |
|---|---|---|---|---|
| `takt-db` | `postgres:17-alpine` | ~80–120 MB | *(internal only)* | Dedicated Postgres 17 keeps Takt decoupled from Campus Toolbox upgrades/backups. (Sharing Campus Toolbox's PG17 with a separate `takt` DB/role saves ~80 MB if ever needed, but dedicated is cleaner and well within 1.6 GB free RAM.) |
| `takt-auth` | `ghcr.io/supabase/auth:v2.x` (pin exact tag) | ~50–80 MB | `auth.takt.maybeitssoftware.co.uk` | Standalone GoTrue (no Kong/PostgREST/Studio/Realtime). Uses `auth` schema via role `supabase_auth_admin`. ES256 signing via `GOTRUE_JWT_KEYS` + Resend SMTP + OAuth 2.1 server enabled. |
| `takt-sync` | Built from `sync-server/Dockerfile` | ~20–30 MB | `api.takt.maybeitssoftware.co.uk` | Connects directly to `takt-db:5432` (no pooler needed). `LISTEN/NOTIFY` long-poll active; `/health` reports `{"ok":true,"realtime":false}`. |
| `takt-mcp` | Built from `cli/remote/Dockerfile` | ~30–60 MB | `mcp.takt.maybeitssoftware.co.uk` | Single container (satisfies `--max-instances 1`). Talks to `http://takt-sync:8080` over `takt-net` (zero TLS hop, zero cold starts). `/data` mounted on disk volume instead of RAM. |

#### Critical Standalone-GoTrue + Traefik Details

1. **Path prefix (`/auth/v1`)**: Every Takt client and verifier appends `/auth/v1/...` to `SUPABASE_URL`, whereas standalone GoTrue listens at `/` on port `9999`.
   - Set `GOTRUE_API_EXTERNAL_URL=https://auth.takt.maybeitssoftware.co.uk/auth/v1` so GoTrue emits `iss = "https://auth.takt.maybeitssoftware.co.uk/auth/v1"` and OAuth callbacks at `https://auth.takt.maybeitssoftware.co.uk/auth/v1/callback`.
   - In `/data/coolify/proxy/dynamic/takt.yaml`, route `Host(auth.takt.maybeitssoftware.co.uk) && PathPrefix(/auth/v1)` through a `stripPrefix: ["/auth/v1"]` middleware to `takt-auth:9999`.
   - **RFC 8414 MCP discovery rewrite:** `takt-mcp` advertises `authorization_servers: ["https://auth.takt.maybeitssoftware.co.uk/auth/v1"]`. MCP clients fetch `https://auth.takt.maybeitssoftware.co.uk/.well-known/oauth-authorization-server/auth/v1` (or `/.well-known/openid-configuration/auth/v1`). Add a Traefik `replacePathRegex` rule rewriting `^/\.well-known/(oauth-authorization-server|openid-configuration)/auth/v1$` → `/.well-known/$1` and forwarding to `takt-auth:9999`.
   - **CORS for GitHub Pages consent UI:** Allow origin `https://takt.maybeitssoftware.co.uk`, headers `apikey, authorization, content-type, x-client-info, x-supabase-api-version`, methods `GET, POST, PUT, DELETE, OPTIONS` on `auth.takt.maybeitssoftware.co.uk`.
2. **No Kong / `apikey` header:** Standalone GoTrue ignores `apikey` on public routes (`/settings`, `/token`, `/signup`, `/authorize`, `/logout`, `/.well-known/jwks.json`). Clients (`supabase-swift`, `supabase-kt`, `supabase-js`, `desktop`) keep sending a non-empty public placeholder string (e.g. `"takt-public"`). `SyncEndpointCheck` hits `/auth/v1/settings` and gets `200 OK` JSON as expected.
3. **Admin API auth (`devices.rs` & `review_account.sh`):** Hosted Supabase's `sb_secret_…` key is translated by Supabase's API gateway; standalone GoTrue has no gateway and requires `Authorization: Bearer <JWT>` signed with GoTrue's JWT key with `{"role": "service_role", "aud": "authenticated", "iss": "…", "exp": …}`. Rather than a static never-expiring token, `sync-server` should mint a 60-second `service_role` JWT per `delete_user` call using `AUTH_ADMIN_JWT_SECRET` (GoTrue's `GOTRUE_JWT_SECRET`), or accept an HS256 `service_role` token in `SUPABASE_SECRET_KEY`.
4. **Asymmetric ES256 signing:** Generate a P-256 JWK keypair and pass it to GoTrue via `GOTRUE_JWT_KEYS` (alongside a 32+ byte `GOTRUE_JWT_SECRET`). GoTrue publishes the public half at `/auth/v1/.well-known/jwks.json`, so `takt-sync` and `takt-mcp` keep using JWKS verification unchanged.
5. **Traefik timeouts for long-poll:** Verify `api.takt.maybeitssoftware.co.uk` has no read timeout under 60 s (`sync-server` caps `wait` at 25 s; Traefik's default `respondingTimeouts.readTimeout` is `0` / unlimited).

---

### Step-by-Step Migration (Zero-Downtime, 3 Phases)

#### Phase 0 — Prepare Secrets, Backups & Multi-Issuer Support
1. Merge **PR 1** (`sync-server` supports multiple JWT issuers via `AUTH_URLS`, comma-separated, plus GoTrue `service_role` JWT minting for account deletion).
2. Generate fresh secrets on Hetzner (stored in `/opt/takt/.env`, mode `0600`, never committed):
   - `POSTGRES_PASSWORD` (for `takt` owner role) and `GOTRUE_DB_PASSWORD` (for `supabase_auth_admin` role).
   - `GOTRUE_JWT_SECRET` (`openssl rand -base64 48`) and a P-256 JWK (`GOTRUE_JWT_KEYS`, `alg: "ES256"`, `kid: "takt-2026-1"`).
   - Carry over existing `RESEND_API_KEY`, `MAIL_FROM`, `REVENUECAT_WEBHOOK_SECRET`, `COMP_ACCOUNTS`, Google Web OAuth Client ID/Secret, and Apple Sign In credentials.
3. Set up off-box nightly backups (see *Backups* below) before putting live data on `takt-db`.

#### Phase 1 — Move Postgres (`sync` Schema) + `takt-sync` + `takt-mcp` to Hetzner (Zero Client Changes)
This immediately stops Cloud Run billing and drops Supabase Realtime while every installed app keeps working untouched.

1. Lower DNS TTL on `api.takt.maybeitssoftware.co.uk` and `mcp.takt.maybeitssoftware.co.uk` to 60 s (at Spaceship).
2. Start `takt-db` on Hetzner. Create database `takt` and role `takt`.
3. Brief write freeze (~1 minute: set Cloud Run `takt-sync` to maintenance or pause syncing on your 4 devices — with 2 users, just close Takt briefly).
4. **Copy the `sync` schema** from Supabase session pooler to Hetzner `takt-db`:
   ```bash
   pg_dump "$SUPABASE_SESSION_DATABASE_URL" \
     --schema=sync --no-owner --no-privileges --format=custom -f /tmp/takt-sync.dump
   pg_restore --dbname="$HETZNER_DATABASE_URL" --no-owner --no-privileges /tmp/takt-sync.dump
   ```
   Verify counts and **sequence value** (critical — if `row_seq` resets below `MAX(seq)`, existing devices' cursors will skip new writes!):
   ```sql
   SELECT count(*) FROM sync.rows;          -- expect 2218
   SELECT count(*) FROM sync.devices;       -- expect 4
   SELECT count(*) FROM sync.entitlements;  -- expect 2
   SELECT last_value, (SELECT COALESCE(MAX(seq), 0) FROM sync.rows) AS max_seq FROM sync.row_seq;
   -- Ensure last_value >= max_seq; if not:
   SELECT setval('sync.row_seq', GREATEST(1, (SELECT COALESCE(MAX(seq), 0) FROM sync.rows)));
   ```
   (Verify `_sqlx_migrations` is in `sync` schema so `takt-sync` does not re-run `20261003200000_initial.sql`; if `sqlx` placed `_sqlx_migrations` in `sync` via `search_path`, `pg_dump --schema=sync` includes it automatically.)
5. Start `takt-sync` and `takt-mcp` on Hetzner with `AUTH_URLS=https://rsckzmldfpfjdrvulwke.supabase.co` (still trusting Supabase Auth for now!) and `SYNC_SERVER_URL=http://takt-sync:8080` on `takt-mcp`.
6. Add Traefik dynamic routes in `/data/coolify/proxy/dynamic/takt.yaml` for `api.takt.maybeitssoftware.co.uk` and `mcp.takt.maybeitssoftware.co.uk`.
7. Flip DNS for `api.takt.maybeitssoftware.co.uk` and `mcp.takt.maybeitssoftware.co.uk` from `ghs.googlehosted.com` to Hetzner IP.
8. Verify:
   - `curl https://api.takt.maybeitssoftware.co.uk/health` → `{"ok":true,"realtime":false}`
   - `curl https://mcp.takt.maybeitssoftware.co.uk/health` → `{"ok":true,"accounts":0}`
   - Edit a task on Mac and confirm it appears on iPhone/Android via long-poll within 1–2 s.
   - Confirm RevenueCat webhook still hits `https://api.takt.maybeitssoftware.co.uk/v1/webhooks/revenuecat` (same URL, no RevenueCat dashboard change needed!).

#### Phase 2 — Stand Up Self-Hosted GoTrue, Migrate Accounts, Dual-Run & Ship Clients
1. Create DNS record `auth.takt.maybeitssoftware.co.uk` → Hetzner IP, add Traefik route (with `/auth/v1` stripPrefix, RFC 8414 rewrite, and CORS).
2. In `takt-db`, create role `supabase_auth_admin` (`NOINHERIT LOGIN CREATEROLE`) owning schema `auth` with `search_path = auth`.
3. Boot `takt-auth` (`ghcr.io/supabase/auth`) once against empty `auth` schema so GoTrue runs **its own** schema migrations cleanly.
   - Configure: `GOTRUE_API_EXTERNAL_URL=https://auth.takt.maybeitssoftware.co.uk/auth/v1`, `GOTRUE_SITE_URL=https://takt.maybeitssoftware.co.uk`, `GOTRUE_URI_ALLOW_LIST=takt://auth-callback,https://takt.maybeitssoftware.co.uk/oauth/consent/`, Resend SMTP (`smtp.resend.com`), Google & Apple providers, `GOTRUE_OAUTH_SERVER_ENABLED=true`, `GOTRUE_OAUTH_SERVER_AUTHORIZATION_PATH=/oauth/consent/`, `GOTRUE_OAUTH_SERVER_ALLOW_DYNAMIC_REGISTRATION=false`, `GOTRUE_JWT_KEYS` (ES256).
4. **Migrate existing accounts keeping UUIDs stable:**
   - **Do NOT** run raw `pg_dump --schema=auth` (Supabase Cloud's `auth` schema contains cloud-specific roles, grants, and version deltas that fail on vanilla Postgres).
   - Instead, export only the 2 rows from `auth.users` and 2 rows from `auth.identities` (plus the `Claude` row from `auth.oauth_clients` so Claude's client ID `26b3e190-a85d-400f-adf6-1035031799cc` stays unchanged!) using explicit column-list `COPY` / `INSERT`:
     - `auth.users`: `id`, `instance_id`, `aud`, `role`, `email`, `encrypted_password`, `email_confirmed_at`, `raw_app_meta_data`, `raw_user_meta_data`, `created_at`, `updated_at`, `is_sso_user`, `is_anonymous`.
     - `auth.identities`: `id`, `provider_id`, `user_id`, `identity_data`, `provider`, `last_sign_in_at`, `created_at`, `updated_at`.
     - `auth.oauth_clients`: re-insert the public `Claude` client with its exact `id` (`26b3e190-a85d-400f-adf6-1035031799cc`) and redirect URIs (`https://claude.ai/api/mcp/auth_callback`, `https://claude.com/api/mcp/auth_callback`).
   - Verify: `SELECT id, email FROM auth.users;` matches the exact 2 UUIDs in `sync.devices` and `sync.entitlements`.
5. **Update Google & Apple OAuth consoles** to add `https://auth.takt.maybeitssoftware.co.uk/auth/v1/callback` alongside the old Supabase callback URI (keeping the old URI during dual-running!).
6. **Enable dual-issuer verification** on `takt-sync`:
   - Set `AUTH_URLS=https://auth.takt.maybeitssoftware.co.uk,https://rsckzmldfpfjdrvulwke.supabase.co`.
   - Because both issuers emit the **same `sub` UUID** for Adam's account, old builds (Supabase tokens) and new builds (Hetzner GoTrue tokens) read and write the **exact same `sync.rows` and `sync.devices` concurrently**.
7. Test signing in against `auth.takt.maybeitssoftware.co.uk` on a local build (email/password, Google, Apple, password reset email via Resend, account delete on a throwaway test user).
8. Cut over MCP & consent page together:
   - Deploy **PR 3** (`site/oauth/consent/index.html` → `https://auth.takt.maybeitssoftware.co.uk`, plus updated privacy policies).
   - Point `takt-mcp` `AUTH_URL=https://auth.takt.maybeitssoftware.co.uk` (single cutover; reconnect Takt connector once in Claude).
9. Ship updated clients (**PRs 4, 5, 6**):
   - macOS desktop (local install + GitHub Release DMG)
   - iOS (App Store release)
   - Android (Play Store internal → production release)
   - On first launch after updating, each updated device sees the new auth host, signs in once with the existing email+password or Google/Apple account, keeps its existing `device_id` and local SQLite workspace, and resumes syncing immediately.

#### Phase 3 — Decommission Supabase & Cloud Run
1. Wait until all personal devices (and any store users, verified by checking `takt-sync` logs for `issuer` showing 0 requests from `rsckzmldfpfjdrvulwke.supabase.co` over 14+ days).
2. Remove `https://rsckzmldfpfjdrvulwke.supabase.co` from `AUTH_URLS` on `takt-sync`, and remove the old Supabase redirect URI from Google/Apple OAuth consoles.
3. Take one final archived `pg_dump` of Supabase (encrypted off-box), then pause/delete the Supabase project `rsckzmldfpfjdrvulwke`.
4. Delete GCP Cloud Run services `takt-sync` and `takt-mcp` (and remove their Cloud Run domain mappings) in project `takt-511416`. (Keep GCP project `takt-511416` for the Google OAuth Web/iOS/Android clients and Google Calendar/Tasks APIs!)
5. Merge **PR 7** (remove `sync-server/src/realtime.rs` and client `SyncRealtime` / `tungstenite` dead code, update scripts & docs).

### Backwards Compatibility Matrix (Old Installed Apps)

| Stage | Old app (points at `rsckzmldfpfjdrvulwke.supabase.co`) | Updated app (points at `auth.takt.maybeitssoftware.co.uk`) |
|---|---|---|
| **Phase 1** (DB + servers on Hetzner, auth still Supabase) | **Works 100%** (auto-switches to long-poll; zero sign-in prompt). | N/A |
| **Phase 2** (Dual-issuer on `takt-sync`, Supabase project still alive) | **Keeps syncing** seamlessly with updated devices on the same account UUID. Caveat: new signups or password changes on an old build only hit Supabase Auth, not Hetzner GoTrue. | **Works 100%** against Hetzner GoTrue + Hetzner `takt-sync`. |
| **Phase 3** (Supabase project deleted) | **Sync stops** on next token refresh (~1 hr) and app shows *"Signed out — sign in again"* (or network error). **Zero data loss:** Takt is local-first SQLite; local tasks remain fully usable offline and resume syncing after updating + signing in. (On Android, an un-updated build can even enter `auth.takt.maybeitssoftware.co.uk` + `"takt-public"` under *Use a different server*.) | **Works 100%**. |

### Rollback Plan

- **Phase 1 rollback (seconds):** Flip `api.takt` and `mcp.takt` DNS back to `ghs.googlehosted.com` (Cloud Run services stay intact until Phase 3). Because Takt is CRDT/HLC-based, any writes made on Hetzner during a failed cutover remain in every client's local SQLite and can be re-pushed after a re-snapshot if needed (or `pg_dump` `sync` back to Supabase).
- **Phase 2 rollback:** Keep `https://rsckzmldfpfjdrvulwke.supabase.co` in `AUTH_URLS` and revert `site/oauth/consent/index.html` + `takt-mcp` env to Supabase. Zero DB rollback required since `sync` schema is untouched.
- **Phase 3 rollback:** Keep an encrypted final Supabase `pg_dump` for 90 days; pause the Supabase project for 2 weeks before permanent deletion.

### Off-Box Backups

A single VPS is a single point of failure for the server copy (though every synced client also holds a full SQLite copy of its own workspace, **Postgres is the sole source of truth for `auth.users`, `entitlements`, and shared `spaces`**).

- **Mechanism:** Nightly `systemd` timer (03:15 UTC) running `pg_dump --format=custom` of the entire `takt` database (both `sync` and `auth` schemas), encrypted with `age` (public key on server, private key in Adam's password manager), uploaded via `rclone` to **Cloudflare R2** or **Backblaze B2** (10 GB free tier; 19 MB DB compresses to ~2–3 MB, so 30 daily + 12 monthly backups = **<120 MB**, **€0/mo**).
- **Alerting & drill:** Send failure notification on non-zero exit (via Resend or Uptime Kuma / Healthchecks.io free tier). Quarterly restore test into a throwaway `postgres:17-alpine` container (`pg_restore` + row-count check).
- **Optional:** Hetzner automated server backups (+20% ≈ €1.20/mo) cover the whole box (Campus Toolbox + Takt), though off-box R2/B2 encrypted dumps are still required for true provider independence.

### What Adam Must Do By Hand

1. **Spaceship DNS:** Lower TTL before cutover; create `A` (+ `AAAA` if IPv6) for `auth.takt.maybeitssoftware.co.uk`, and switch `api.takt.maybeitssoftware.co.uk` & `mcp.takt.maybeitssoftware.co.uk` from `CNAME ghs.googlehosted.com` to the Hetzner box.
2. **Hetzner / Coolify / Traefik:** Deploy `/opt/takt/docker-compose.yml`, populate `/opt/takt/.env`, add `/data/coolify/proxy/dynamic/takt.yaml`, configure nightly R2/B2 `pg_dump` timer.
3. **Google Cloud Console (project `takt-511416`):**
   - Under `Takt web (Supabase)` Web OAuth client → **Authorized redirect URIs**: add `https://auth.takt.maybeitssoftware.co.uk/auth/v1/callback` (keep old Supabase URI during Phase 2, remove in Phase 3).
   - Keep the existing Android OAuth clients (`Play`, `upload`, `debug`), iOS client, and `TAKT_GOOGLE_WEB_CLIENT_ID` GitHub secret as-is — Android native Google sign-in needs **zero** console changes!
4. **Apple Developer Portal:**
   - Under the Sign in with Apple **Services ID** (used by web flow on Mac/Android/consent page) → **Return URLs**: add `https://auth.takt.maybeitssoftware.co.uk/auth/v1/callback`.
   - Generate the ES256 client secret JWT from the `.p8` key for `GOTRUE_EXTERNAL_APPLE_SECRET` and set a 160-day calendar reminder (or a small Hetzner cron script to regenerate it automatically before Apple's 180-day expiry).
   - Native iOS Sign in with Apple only needs `uk.co.maybeitssoftware.takt` in `GOTRUE_EXTERNAL_APPLE_CLIENT_ID`.
5. **Resend:** Confirm `MAIL_FROM` domain is verified and reuse `RESEND_API_KEY` as GoTrue SMTP password (`smtp.resend.com`, user `resend`).
6. **App releases & App Review:**
   - Release updated macOS DMG, iOS App Store build, and Android Play Store build.
   - Run updated `scripts/review_account.sh` against `auth.takt.maybeitssoftware.co.uk` to verify `appreview@maybeitssoftware.co.uk` works before submitting store builds.
7. **Privacy policy sync:** Copy the updated `site/privacy/index.html` into `mis-website` (`app/takt/privacy/page.tsx`) so Google OAuth verification stays in sync (`.github/workflows/pages.yml` checks this).
8. **Claude / ChatGPT connector:** After Phase 2 MCP cutover, reconnect Takt once in Claude (same client ID `26b3e190-a85d-400f-adf6-1035031799cc`).
9. **Decommission (Phase 3):** Delete Cloud Run services `takt-sync` and `takt-mcp` (keep GCP project `takt-511416` for Google OAuth + Calendar/Tasks APIs!) and delete Supabase project `rsckzmldfpfjdrvulwke`.

---

## 4. Required Code Changes (Follow-Up PRs)

Each PR is small, self-contained, and builds/tests green independently.

### PR 1 — `sync-server`: Multi-issuer auth + standalone GoTrue admin JWT + Hetzner Compose
- `sync-server/src/config.rs`: Support `AUTH_URLS` (comma-separated list, falling back to `SUPABASE_URL` for backwards compatibility) and `AUTH_ADMIN_JWT_SECRET` (optional, for minting short-lived `service_role` JWTs against standalone GoTrue, falling back to `SUPABASE_SECRET_KEY`).
- `sync-server/src/auth.rs`: Add `MultiVerifier` (routes incoming JWT to the `Verifier` matching its unverified `iss` claim, then verifies signature/aud/role/exp; prevents unknown-issuer tokens from triggering spurious JWKS fetches).
- `sync-server/src/devices.rs`: Allow `SupabaseAdmin` (or `GoTrueAdmin`) to mint a 60 s HS256 `service_role` JWT when `AUTH_ADMIN_JWT_SECRET` is configured, while keeping static bearer support for `SUPABASE_SECRET_KEY`.
- `sync-server/docker-compose.yml` & `sync-server/.env.example`: Upgrade bundled Postgres to `postgres:17-alpine`, add optional self-hosted `auth` (`ghcr.io/supabase/auth`) service profile so self-hosters also need no Supabase Cloud account.
- `sync-server/tests/api.rs`: Add tests for multi-issuer acceptance/rejection and minted `service_role` admin token.

### PR 2 — `cli` (`takt-mcp`): Auth URL alias & Hetzner deploy config
- `cli/src/remote/mod.rs`, `cli/src/remote/auth.rs`: Accept `AUTH_URL` (falling back to `SUPABASE_URL`) so config isn't Supabase-branded; no protocol change needed.
- Add Hetzner compose snippet / deploy script alongside (and later replacing) `scripts/deploy_mcp_server.sh`.

### PR 3 — `site` & `sync-server/static`: Consent page + Privacy policy
- `site/oauth/consent/index.html`: Change `SUPABASE_URL` to `https://auth.takt.maybeitssoftware.co.uk` and `SUPABASE_KEY` to `"takt-public"`.
- `site/privacy/index.html` & `sync-server/static/privacy.html`: Update infrastructure sub-processors from Supabase (London, UK) and Google Cloud (Belgium) to Hetzner (specify actual datacentre location, e.g. Falkenstein/Nuremberg, Germany or Helsinki, Finland) + Cloudflare R2/Backblaze B2 for encrypted backups.

### PR 4 — `desktop/`: Point macOS app at `auth.takt.maybeitssoftware.co.uk`
- `desktop/src/sync/mod.rs`: Update `SUPABASE_URL` → `https://auth.takt.maybeitssoftware.co.uk`, `SUPABASE_KEY` → `"takt-public"`. Treat saved credentials from the old Supabase host cleanly (existing `401` / refused refresh handling already transitions to `Phase::NeedsSignIn` while preserving email and local workspace).
- `desktop/src/state/ask.rs`: Update self-hosting help string.

### PR 5 — `Sources/TaktSync/` & `mobile/ios/`: Point iOS app at `auth.takt.maybeitssoftware.co.uk`
- `Sources/TaktSync/SyncTransport.swift`: Update `SyncServer.supabaseURL` → `https://auth.takt.maybeitssoftware.co.uk` and `supabasePublishableKey` → `"takt-public"`.
- `Sources/TaktSync/SyncEndpoints.swift` & `sync-tests/SyncEndpointsTests.swift`: Update hosted defaults and endpoint-check wording (accept self-hosted GoTrue without requiring a Supabase-branded key).

### PR 6 — `mobile/android/`: Point Android app at `auth.takt.maybeitssoftware.co.uk`
- `mobile/android/app/build.gradle.kts`: Update default `prioritySupabaseUrl` → `https://auth.takt.maybeitssoftware.co.uk` and `prioritySupabaseKey` → `"takt-public"`.
- `mobile/android/app/src/main/kotlin/uk/co/maybeitsadam/takt/ui/settings/SettingsScreen.kt` & `core/src/sync/endpoints.rs` (+ regenerated UniFFI bindings): Relax wording from "Supabase URL / publishable key" to "Auth server URL" (keeping backwards-compatible field handling for existing saved `SyncEndpoints` JSON).

### PR 7 — Post-Phase-3 Cleanup: Drop Realtime dead code, update scripts & docs
Once Supabase Cloud and Cloud Run are decommissioned:
- **Server:** Remove `sync-server/src/realtime.rs` (keep `notify.rs` `LISTEN/NOTIFY` and `"realtime": false` in `/health` for any older client that still parses the field), remove `realtime` stub test in `sync-server/tests/api.rs`.
- **Clients:** Remove `desktop/src/sync/realtime.rs` + `tungstenite` from `desktop/Cargo.toml`; remove `Sources/TaktSync/SyncRealtime.swift` + `sync-tests/SyncRealtimeTests.swift`; remove `mobile/android/data/.../SyncRealtime.kt` + `SyncRealtimeTest.kt`. Simplify schedulers to always long-poll in foreground.
- **Scripts:** Rewrite `scripts/review_account.sh` to sign/use a GoTrue `service_role` JWT against `auth.takt.maybeitssoftware.co.uk` (dropping the `supabase` CLI dependency); replace `scripts/deploy_sync_server.sh`, `scripts/deploy_mcp_server.sh`, and `scripts/configure_billing.sh` with Hetzner SSH/Docker deploy scripts.
- **Docs:** Update `docs/sync.md`, `docs/self-hosting.md`, `docs/remote-mcp.md`, `docs/android-google-sign-in.md`, `sync-server/README.md`, and `CLAUDE.md` to reflect Hetzner + self-hosted GoTrue and archive `docs/e2e-sync-plan.md` as superseded.

*(Optional future phase — Option B: if Adam later wants to drop GoTrue and `supabase-swift`/`supabase-kt`/`supabase-js` altogether, PRs 1–7 leave every server and client cleanly decoupled so auth can be absorbed into `takt-sync` one endpoint at a time without any cloud migration pressure.)*
