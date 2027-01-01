# Takt on the web

- `npm run engine` builds the Rust core to WASM (needs cargo).
- `dev/up.sh` starts local accounts, mail, database and sync server (needs Docker).
- `npm run dev` serves the app on http://localhost:5173.
- `npm test` runs the engine tests; `npm run test:e2e` runs the two-browser round trips
  against the two above (`SHOTS=<folder>` saves screenshots).
- `npm run build` writes `dist/`.

## Putting it live (not done)

1. Serve `dist/` at https://takt.maybeitssoftware.co.uk, falling back to `index.html`
   for unknown paths. Sign-in redirects to that origin are already allowed.
2. Deploy the sync server from this branch with
   `WEB_APP_ORIGINS=https://takt.maybeitssoftware.co.uk`.
3. Check Google sign-in once against the live server.
