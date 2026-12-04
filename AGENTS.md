# AGENTS.md

Leptos 0.8 + Axum + Tauri workspace, Rust edition 2024.

## Layout

- `app/` — all Leptos UI, components, domain pages, i18n. Routes live in `app/src/app.rs`.
- `frontend/` — WASM entrypoint only: `hydrate()` mounts `app::app::App`.
- `server/` — Axum server, REST/file APIs, static shell. `db` feature is on by default.
- `model/` — DTOs/constants shared by `app` and `server`.
- `src-tauri/` — desktop shell; embeds `server` with `default-features = false`.
- `codemirror/` — JS source; bundles to committed `public/codemirror.min.js`.

No SSR: `server/src/app_router/index_router.rs` returns a static loading shell and the client mounts the app. Do not add `#[server]` code expecting SSR/hydration.

## Setup

- `rustup target add wasm32-unknown-unknown`
- `cargo install cargo-leptos --version 0.3.11` (version pinned by CI)
- `cargo install just`
- Desktop: `cargo install tauri-cli`, plus the Linux webkit deps listed in `.github/workflows/release.yml`; `just` recipes read `~/.tauri/dev-tools.key`.
- There is no test suite; verify with `cargo check`.

## Commands

- Web dev: `LEPTOS_TAILWIND_VERSION=v4.3.3 cargo leptos watch` → `http://127.0.0.1:3000` (live reload on `3001`).
- Desktop dev: `just tauri-dev` (Tauri runs `cargo leptos watch`).
- Desktop release bundle: `just build`.
- Frontend-only release: `cargo leptos build --frontend-only --release`.
- Focused checks: `cargo check -p server`, `cargo check -p app --target wasm32-unknown-unknown`, `cargo check -p model`.
- `cargo test -p model` covers the template scanner in `model/src/global_vars.rs`; the app has no test suite.
- Rebuild editor bundle after editing `codemirror/index.js`: `cd codemirror && npm install && npm run build` (writes the committed `public/codemirror.min.js`).

## Server / environment

- `server` loads `.env` then `.env.{APP_ENV}` (default `dev`); both are gitignored. `.env.{APP_ENV}` overrides.
- `DATABASE_URL` is optional at startup, but with the default `db` feature the share-file handlers call `.expect("No db pool")` and panic without it.
- Apply `server/migrations/01_share_files_create.sql` manually; migrations are not run by the server.
- Without a DB, build `server` with `--no-default-features` (as `src-tauri` does); share-file routes then proxy to `DEVTOOLS_REMOTE_SERVER_URL` (default `https://dev-tools-rust.vercel.app`).
- Other env: `RUST_LOG`, `RC_MAX_CONTENT_LENGTH`, `REST_CLIENT_PROXY_ALLOW_IPS` (comma-separated IPs; `--rc-preview-proxy-local` adds `127.0.0.1`).
- CLI: `--addr`, `--database-url`, `--remote-server-url`, `--rc-preview-proxy-local`. Desktop CLI: `--port` (default `3005`), `--remote-server-url`, `--no-start-server`.

## Gotchas

- Adding a page requires three edits: module under `app/src/domain/`, route in `app/src/app.rs`, and the path in `leptos_paths` in `server/src/app_router/build_app_router.rs` (otherwise direct navigation/refresh 404s).
- Add strings to both `app/locales/en.json` and `app/locales/ru.json`; `app/build.rs` generates i18n code at build time (`en` is default).
- REST client requests are proxied through `/rest_client_send`; HTML previews go through the proxy middleware. Do not switch to direct browser fetch.
- `index_router` caches the rendered shell in a process-wide `RwLock`; restart the server after editing it.
- Tailwind v4 input is `style/tailwind.css`; `cargo leptos` needs `LEPTOS_TAILWIND_VERSION` to fetch the pinned CLI.
- Theme colours are CSS variables in `style/tailwind.css`: `:root` is the light palette, `html.dark`/`html[data-theme="dark"]` the dark one, mapped to utilities through `@theme inline`. Components ask for semantic names (`bg-surface`, `text-ink`, `border-line`, `bg-surface-alt`), never for a Tailwind colour plus a `dark:` twin; global element styling (body, form controls, placeholder, scrollbar, selection) lives in the `@layer base` block there too.
- `cargo fmt --all` rewrites many untouched files (the repo is not fmt-clean) and stable rustfmt ignores the unstable options in `rustfmt.toml`. Format only files you changed.
- Release is triggered by pushing a `v*` tag; CI builds Tauri bundles. App version is `[workspace.package] version` in root `Cargo.toml`; `just github-release <version>` tags and force-pushes.
