#!/usr/bin/env bash
# The local stack the web app and its browser tests run against, with the sync
# server in the foreground. Needs Docker and Rust.
set -euo pipefail
cd "$(dirname "$0")/.."

docker compose -f dev/compose.yml up -d --wait
trap 'docker compose -f dev/compose.yml down' EXIT

DATABASE_URL=postgres://postgres:takt@localhost:55432/postgres \
AUTH_URLS=http://localhost:59999 \
AUTH_JWT_SECRET=a-secret-for-this-machine-and-nothing-else \
AUTH_ADMIN_JWT_SECRET=a-secret-for-this-machine-and-nothing-else \
WEB_APP_ORIGINS=http://localhost:5173,http://localhost:5174,http://localhost:5175,http://localhost:5176,http://localhost:5177,http://localhost:5178 \
PORT=58080 \
  cargo run --locked --manifest-path ../sync-server/Cargo.toml
