# AGENTS.md

Leptos 0.8 (CSR only, no SSR) + Axum + Tauri v2 workspace, Rust edition 2024.

## Mandatory Agent Workflow (Quality Gate)

1. **Verify after every change:** Never finish a task with compiler errors or failing tests. Run the targeted checks for every crate you touched:
   - `model/`: `cargo check -p model && cargo test -p model`
   - `app/`: `cargo check -p app --target wasm32-unknown-unknown && cargo test -p app --lib`
   - `server/`: `cargo check -p server` (and `cargo check -p server --no-default-features` if touching `server/src/app_router/` or share-file routes)
   - `frontend/`: `cargo check -p frontend --target wasm32-unknown-unknown`
   - `src-tauri/`: `cargo check -p src-tauri` (only if Tauri files were modified)
2. **Format only touched files:** Never run `cargo fmt --all` (the repo is not fmt-clean and stable rustfmt ignores unstable options in `rustfmt.toml`). Run `rustfmt <changed_file.rs>` only on files you edited.
3. **Minimal diffs:** Change 1–2 files per step. Never run long-lived watch servers (`just watch`, `just tauri-dev`, `cargo leptos watch`) inside agent tool calls — they hang until timeout.
4. **Error handling:** Avoid `.unwrap()` / `.expect()` in new production code unless matching an existing invariant (like `DATABASE_URL` pool access); propagate errors with `?`.

## Workspace Layout

- `app/` — UI components, domain pages, i18n (`app/locales/{en,ru}.json`). Native Rust code editor lives in `app/src/components/ui/code_editor/`. Routes live in `app/src/app.rs`.
- `frontend/` — WASM entrypoint only (`hydrate()` mounts `app::app::App`).
- `server/` — Axum server, REST/file APIs, static shell (`server/src/app_router/index_router.rs`). Default feature `db` enables SQLx/Postgres/SQLite pool.
- `model/` — Shared DTOs, constants, template scanner (`model/src/global_vars.rs`), and `model/tests/route_parity.rs`.
- `src-tauri/` — Desktop wrapper; embeds `server` with `default-features = false`.

## Architecture & Coding Rules

- **No SSR / No `#[server]`:** `index_router.rs` serves a static loading shell; the client mounts via WASM. Never add `#[server]` functions or SSR-only assumptions.
- **Adding a new page requires 3 edits (enforced by `model/tests/route_parity.rs`):**
  1. Module under `app/src/domain/`
  2. Route in `app/src/app.rs`
  3. Path in `leptos_paths` inside `server/src/app_router/build_app_router.rs` (missing this breaks direct URL loads/refreshes with 404).
- **i18n:** Add every new UI string to **both** `app/locales/en.json` and `app/locales/ru.json` (`en` is default; `app/build.rs` generates code at compile time).
- **Styling (Tailwind v4 in `style/tailwind.css`):**
  - Use semantic theme tokens (`bg-surface`, `text-ink`, `border-line`, `bg-surface-alt`) defined via `@theme inline` (`:root` for light, `html.dark`/`html[data-theme="dark"]` for dark).
  - Never hardcode Tailwind palette colours with `dark:` variants.
  - Global element styles belong in `@layer base` inside `style/tailwind.css`.
- **REST Client & HTML Previews:** All external requests must go through `/rest_client_send` and the proxy middleware. Never replace this with direct browser `fetch`.
- **Database Migrations (`server/migrations/`):** Embedded at compile time via `sqlx::migrate!("./migrations")` in `server/src/db/mod.rs`. Every migration **must** be idempotent (`IF NOT EXISTS`) because legacy DBs lack `_sqlx_migrations` entries and re-run all files. Adding a `.sql` file requires rebuilding `server`.
- **Feature parity (`db` vs `--no-default-features`):** With `db` enabled, missing `DATABASE_URL` panics on share-file routes (`.expect("No db pool")`). Without `db` (used by `src-tauri`), share-file routes proxy to `DEVTOOLS_REMOTE_SERVER_URL` (default `https://dev-tools-rust.vercel.app`). Keep both feature configurations compiling.

## Dev, Build & CI Reference

- **Prerequisites:** `wasm32-unknown-unknown` target, `cargo-leptos` `0.3.11` (CI-pinned), `just`, `tauri-cli` (plus Linux WebKit deps from `.github/workflows/release.yml` for desktop).
- **Dev commands (for human terminal, not agent):**
  - Web dev: `just watch` (`LEPTOS_TAILWIND_VERSION=v4.3.3` → `http://127.0.0.1:3000`, live reload `3001`). Prefer `just watch` over bare `cargo leptos watch` because `cargo-leptos` `0.3.10–0.3.13` hangs on `Ctrl+C` holding the reload port; `just watch` SIGKILLs stragglers.
  - Desktop dev: `just tauri-dev`.
  - Frontend-only build check: `cargo leptos build --frontend-only --release`.
  - Desktop release bundle: `just build` (reads `~/.tauri/dev-tools.key`).
- **Environment & CLI:**
  - `server` loads `.env` then `.env.{APP_ENV}` (default `dev`, gitignored).
  - Env vars: `DATABASE_URL`, `DEVTOOLS_REMOTE_SERVER_URL`, `RUST_LOG`, `RC_MAX_CONTENT_LENGTH`, `REST_CLIENT_PROXY_ALLOW_IPS`.
  - Server CLI: `--addr`, `--database-url`, `--remote-server-url`, `--rc-preview-proxy-local`. Desktop CLI: `--port` (default `3005`), `--remote-server-url`, `--no-start-server`.
  - `index_router` caches the HTML shell in a process-wide `RwLock` (requires server restart after edits).
- **CI & Releases (`.github/workflows/ci.yml`, `.github/workflows/release.yml`):**
  - CI runs checks, `cargo test -p model`, `cargo test -p app --lib`, `actionlint`, and a scheduled updater check.
  - Releases trigger on `v*` tags (`just github-release <version>` — version must match `[workspace.package] version` in root `Cargo.toml`).
  - Always set `shell: bash` on workflow steps using bash syntax (Windows runners default to `pwsh`).
  - macOS builds require `--bundles app,dmg` so `*.app.tar.gz` updater artifacts are preserved.
  - Draft release assets are invisible to `releases/tags/<tag>`; query them via `gh release view --json assets`.
  - Add localized release notes to root `release-notes.json` (`{"<version>": {"en": "...", "ru": "..."}}`).
