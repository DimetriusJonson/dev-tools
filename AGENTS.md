# AGENTS.md

Leptos 0.8 + Axum + Tauri workspace, Rust edition 2024.

## Layout

- `app/` — native Rust UI (Leptos components, domain pages, i18n); the code editor is native Rust under `app/src/components/ui/code_editor/`. Routes live in `app/src/app.rs`.
- `frontend/` — WASM entrypoint only: `hydrate()` mounts `app::app::App`.
- `server/` — Axum server, REST/file APIs, static shell. `db` feature is on by default.
- `model/` — DTOs/constants shared by `app` and `server`.
- `src-tauri/` — desktop shell; embeds `server` with `default-features = false`.

No SSR: `server/src/app_router/index_router.rs` returns a static loading shell and the client mounts the app. Do not add `#[server]` code expecting SSR/hydration.

## Setup

- `rustup target add wasm32-unknown-unknown`
- `cargo install cargo-leptos --version 0.3.11` (version pinned by CI)
- `cargo install just`
- Desktop: `cargo install tauri-cli`, plus the Linux webkit deps listed in `.github/workflows/release.yml`; `just` recipes read `~/.tauri/dev-tools.key`.
- Tests: `cargo test -p model` and `cargo test -p app --lib` (the code editor's pure logic — folding, search, highlights, syntax — has unit tests there; the DOM side has none).

## Commands

- Web dev: `just watch` (wraps `cargo leptos watch` with `LEPTOS_TAILWIND_VERSION=v4.3.3`) → `http://127.0.0.1:3000` (live reload on `3001`).
- Desktop dev: `just tauri-dev` (Tauri runs `cargo leptos watch`).
- Desktop release bundle: `just build`.
- Frontend-only release: `cargo leptos build --frontend-only --release`.
- Focused checks: `cargo check -p server`, `cargo check -p app --target wasm32-unknown-unknown`, `cargo check -p model`.
- `cargo test -p model` covers the template scanner in `model/src/global_vars.rs`, the updater DTOs, and `model/tests/route_parity.rs` (app routes vs `leptos_paths`). The app itself has no browser/DOM test suite, but `cargo test -p app --lib` runs the code editor's pure-logic unit tests (folds, search, highlights, syntax).

## Server / environment

- `server` loads `.env` then `.env.{APP_ENV}` (default `dev`); both are gitignored. `.env.{APP_ENV}` overrides.
- `DATABASE_URL` is optional at startup, but with the default `db` feature the share-file handlers call `.expect("No db pool")` and panic without it.
- Migrations run automatically at startup via `sqlx::migrate!("./migrations")` in `server/src/db/mod.rs`; they are embedded at compile time, so a new `.sql` file needs a rebuild. They must be idempotent (`IF NOT EXISTS`), because databases where `01_share_files_create.sql` was applied manually have no `_sqlx_migrations` row and will run every file again.
- Without a DB, build `server` with `--no-default-features` (as `src-tauri` does); share-file routes then proxy to `DEVTOOLS_REMOTE_SERVER_URL` (default `https://dev-tools-rust.vercel.app`).
- Other env: `RUST_LOG`, `RC_MAX_CONTENT_LENGTH`, `REST_CLIENT_PROXY_ALLOW_IPS` (comma-separated IPs; `--rc-preview-proxy-local` adds `127.0.0.1`).
- CLI: `--addr`, `--database-url`, `--remote-server-url`, `--rc-preview-proxy-local`. Desktop CLI: `--port` (default `3005`), `--remote-server-url`, `--no-start-server`.

## Gotchas

- Adding a page requires three edits: module under `app/src/domain/`, route in `app/src/app.rs`, and the path in `leptos_paths` in `server/src/app_router/build_app_router.rs` (otherwise direct navigation/refresh 404s).
- Add strings to both `app/locales/en.json` and `app/locales/ru.json`; `app/build.rs` generates i18n code at build time (`en` is default).
- REST client requests are proxied through `/rest_client_send`; HTML previews go through the proxy middleware. Do not switch to direct browser fetch.
- `index_router` caches the rendered shell in a process-wide `RwLock`; restart the server after editing it.
- cargo-leptos 0.3.10–0.3.13 hangs on Ctrl+C while its reload task is probing the reload port (timeout-less `TcpStream::connect`, which stalls ~2 min here because SYNs to closed loopback ports are dropped); after the probe it subscribes to the shutdown broadcast too late and hangs forever holding the reload port, so the next run fails with `Reload TCP port ... already in use`. Use `just watch`, which SIGKILLs stragglers; for a bare `cargo leptos watch`, kill the leftover `cargo-leptos`/`target/debug/server` processes by hand.
- Tailwind v4 input is `style/tailwind.css`; `cargo leptos` needs `LEPTOS_TAILWIND_VERSION` to fetch the pinned CLI.
- Theme colours are CSS variables in `style/tailwind.css`: `:root` is the light palette, `html.dark`/`html[data-theme="dark"]` the dark one, mapped to utilities through `@theme inline`. Components ask for semantic names (`bg-surface`, `text-ink`, `border-line`, `bg-surface-alt`), never for a Tailwind colour plus a `dark:` twin; global element styling (body, form controls, placeholder, scrollbar, selection) lives in the `@layer base` block there too.
- `cargo fmt --all` rewrites many untouched files (the repo is not fmt-clean) and stable rustfmt ignores the unstable options in `rustfmt.toml`. Format only files you changed.
- Release is triggered by pushing a `v*` tag (or `workflow_dispatch`); `.github/workflows/release.yml` builds four draft releases, then a `publish` job assembles `latest.json` from the uploaded `.sig` assets and publishes. App version is `[workspace.package] version` in root `Cargo.toml` and must equal the tag; `just github-release <version>` tags `v<version>` and force-pushes (a bare version tag never triggers the workflow).
- Until the `publish` job runs the release is a draft, and GitHub's `releases/tags/<tag>` API hides drafts: list assets with `gh release view --json assets` and use each `apiUrl` in the manifest.
- Every `release.yml` step that uses bash syntax needs `shell: bash`; Windows runners default to pwsh, so `$VAR=$(...)` fails there.
- Localized update notes come from `release-notes.json` (root): `{"<version>": {"en": "...", "ru": "..."}}`. Without an entry the banner shows the English release body to every locale.
- macOS needs `--bundles app,dmg`: `targets: "all"` alone keeps only the dmg and deletes the `.app`, so no `*.app.tar.gz` updater artifact exists.
- `.github/workflows/ci.yml` runs the checks, `cargo test -p model`, `cargo test -p app --lib`, `actionlint`, and a scheduled verify of the live updater endpoint.
- CI signs the updater artifacts with the repo secret `TAURI_SIGNING_PRIVATE_KEY`, the same unencrypted key `just build` reads from `~/.tauri/dev-tools.key`; there is no password secret.
