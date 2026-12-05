# Cross-platform justfile for dev-tools
# Install just: cargo install just

set dotenv-load := true
set export := true

# Default recipe - show available commands
default:
    @just --list

build:
    LEPTOS_TAILWIND_VERSION="v4.3.3" TAURI_SIGNING_PRIVATE_KEY=$(cat ~/.tauri/dev-tools.key) cargo tauri build

tauri-dev:
    LEPTOS_TAILWIND_VERSION="v4.3.3" TAURI_SIGNING_PRIVATE_KEY=$(cat ~/.tauri/dev-tools.key) cargo tauri dev

# Tag and push `v<version>`; the release workflow triggers on `v*`, so a bare version never builds.
github-release version:
    #!/usr/bin/env bash
    set -e
    TAG="v${version#v}"
    git tag -a "$TAG" -m "release $TAG"
    git push origin -f "$TAG"

github-release-fix version:
    #!/usr/bin/env bash
    set -e
    TAG="v${version#v}"
    git tag -f "$TAG" -m "release $TAG"
    git push origin -f "$TAG"   
