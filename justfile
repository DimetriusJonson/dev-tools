# Cross-platform justfile for dev-tools
# Install just: cargo install just

set dotenv-load := true
set export := true

# Default recipe - show available commands
default:
    @just --list

build:
    LEPTOS_TAILWIND_VERSION="v4.3.3" TAURI_SIGNING_PRIVATE_KEY=$(cat ~/.tauri/dev-tools.key) cargo tauri build

tauri-dev: (clean)
    LEPTOS_TAILWIND_VERSION="v4.3.3" TAURI_SIGNING_PRIVATE_KEY=$(cat ~/.tauri/dev-tools.key) cargo tauri dev

# Kill a stale desktop app instance: the single-instance plugin keeps a DBus lock, so an
# orphaned process makes every new `tauri-dev` exit right after the build.
clean:
    #!/usr/bin/env bash
    set -e
    # Match on the executable itself, not the command line: `pgrep -f` alone would also
    # catch shells that merely mention the path (this script included).
    pids=""
    for pid in $(pgrep -f 'webdev_useful_tools' || true); do
        exe=$(readlink "/proc/$pid/exe" 2>/dev/null || true)
        case "$exe" in
            */target/debug/webdev_useful_tools) pids="$pids $pid" ;;
        esac
    done
    if [ -z "${pids// /}" ]; then
        echo "No stale webdev_useful_tools processes."
        exit 0
    fi
    echo "Killing stale processes:${pids}"
    kill $pids 2>/dev/null || true
    sleep 1
    for pid in $pids; do
        if kill -0 "$pid" 2>/dev/null; then
            kill -9 "$pid" 2>/dev/null || true
        fi
    done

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
