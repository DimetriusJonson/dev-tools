# Cross-platform justfile for dev-tools
# Install just: cargo install just

set dotenv-load := true
set export := true

# Default recipe - show available commands
default:
    @just --list

set-env: 
    npx cross-env LEPTOS_TAILWIND_VERSION=\"v4.3.3\"

build: (set-env)
    TAURI_SIGNING_PRIVATE_KEY=$(cat ~/.tauri/dev-tools.key) cargo tauri build

tauri-dev: (set-env)
    cargo tauri dev

tauri-dev-linux: (clean-linux)
    cargo tauri dev

# Kill stale dev instances (Linux only; no-op elsewhere) so a new dev run doesn't exit early.
clean-linux:
    #!/usr/bin/env bash
    set -e
    # The single-instance plugin keeps a DBus lock (Linux), so an orphaned
    # process makes a new `cargo tauri dev` exit right after the build; the
    # scan below reads /proc and is Linux-only.
    if [ "$(uname -s 2>/dev/null || echo unknown)" != "Linux" ]; then
        echo "clean-linux: not Linux — nothing to clean"
        exit 0
    fi
    # Match on the executable itself, not the command line: `pgrep -f` alone would also
    # catch shells that merely mention the path (this script included). The app binary is
    # named after the src-tauri package (`webdev_useful_tools`); `audify` stays in the
    # pattern in case the package is renamed.
    pids=""
    for link in /proc/[0-9]*/exe; do
        pid=${link#/proc/}; pid=${pid%%/*}
        target=$(readlink "$link" 2>/dev/null) || continue
        case "$target" in
            */target/debug/webdev_useful_tools*|*/target/debug/audify*)
                pids="$pids $pid" ;;
        esac
    done
    # Stale `cargo leptos watch` processes keep the Leptos dev server (3000) and the
    # reload server (3001) bound; cargo-leptos 0.3.10–0.3.13 hang on Ctrl+C while probing
    # the reload port, then hold the reload port forever, so the next run fails with
    # "Reload TCP port ... already in use".
    for pid in $(pgrep -f 'leptos watch' || true); do
        exe=$(readlink "/proc/$pid/exe" 2>/dev/null || true)
        case "$exe" in
            */cargo-leptos*|*/cargo) pids="$pids $pid" ;;
        esac
    done
    if [ -n "${pids// /}" ]; then
        echo "Killing stale processes:${pids}"
        kill $pids 2>/dev/null || true
        sleep 1
        for pid in $pids; do
            if kill -0 "$pid" 2>/dev/null; then
                kill -9 "$pid" 2>/dev/null || true
            fi
        done
    else
        echo "No stale dev processes."
    fi
    # A surviving grandchild holds the dev ports anyway: cargo-leptos spawns the dev
    # server itself, and a killed watcher can leave it (and its listeners on 3000/3001)
    # running. Kill whoever still listens on those ports — but only when the executable
    # is one of the dev binaries, so an unrelated listener is left alone.
    inodes=$(awk '$4 == "0A" { split($2, a, ":"); if (a[2] == "0BB8" || a[2] == "0BB9") print $10 }' /proc/net/tcp /proc/net/tcp6 2>/dev/null | sort -u || true)
    [ -n "$inodes" ] || exit 0
    for fd in /proc/[0-9]*/fd/*; do
        link=$(readlink "$fd" 2>/dev/null) || continue
        case "$link" in socket:\[*\]) ;; *) continue ;; esac
        inode=${link#socket:\[}; inode=${inode%%]*}
        case " $inodes " in *" $inode "*) ;; *) continue ;; esac
        pid=${fd#/proc/}; pid=${pid%%/*}
        [ "$pid" = "$$" ] && continue
        exe=$(readlink "/proc/$pid/exe" 2>/dev/null) || continue
        case "$exe" in
            */target/debug/server*|*/target/release/server*|*/cargo-leptos*|*/target/debug/webdev_useful_tools*|*/target/debug/audify*)
                kill "$pid" 2>/dev/null || true ;;
        esac
    done

# The watch recipe shared by `watch` and `watch-linux`: run `cargo leptos watch`, and
# SIGKILL the whole tree whatever survives. cargo-leptos 0.3.10–0.3.13 hang on Ctrl+C
# while its reload task probes the reload port (a timeout-less probe that stalls ~2 min
# here), then subscribe to the shutdown broadcast too late and hold the reload port
# forever, so the next run fails with "Reload TCP port ... already in use". The tree is
# killed recursively, not just the direct children: cargo-leptos spawns the dev server as
# a grandchild, and an orphaned server keeps the dev ports bound.
[private]
_watch:
    #!/usr/bin/env bash
    set -e
    LEPTOS_TAILWIND_VERSION="${LEPTOS_TAILWIND_VERSION:-v4.3.3}" cargo leptos watch &
    watch_pid=$!
    kill_tree() {
        local pid=$1 child
        for child in $(pgrep -P "$pid" 2>/dev/null || true); do
            kill_tree "$child"
        done
        kill -9 "$pid" 2>/dev/null || true
    }
    cleanup() {
        trap - INT TERM
        kill -INT "$watch_pid" 2>/dev/null || true
        for _ in $(seq 1 10); do
            kill -0 "$watch_pid" 2>/dev/null || break
            sleep 1
        done
        if kill -0 "$watch_pid" 2>/dev/null; then
            kill_tree "$watch_pid"
        fi
        exit 130
    }
    trap cleanup INT TERM
    wait "$watch_pid"

watch: _watch

watch-linux: (clean-linux) _watch

# Tag and push `v<version>`; the release workflow triggers on `v*`, so a bare version tag never triggers the workflow.
github-release version:
    #!/usr/bin/env bash
    set -e
    TAG="v${version#v}"
    git tag -a "$TAG" -m "release $TAG"
    git push origin "$TAG"
