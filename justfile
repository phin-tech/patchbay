set shell := ["bash", "-euo", "pipefail", "-c"]

default:
    @just --list

# Run the built Patchbay.app
[positional-arguments]
run *args:
    "$(scripts/build)" "$@"

# Run the app in a forced appearance: `just run-as dark`
run-as appearance:
    PATCHBAY_APPEARANCE={{appearance}} "$(scripts/build)"

# Run all tests, with cargo-nextest if it's installed (each test in a process of its own, and faster)
test:
    if command -v cargo-nextest >/dev/null; then cargo nextest run --workspace; else cargo test --workspace; fi

# Accept or reject changed snapshots (`insta::assert_snapshot!`), with cargo-insta
review:
    cargo insta review

# Licences, advisories and sources of every dependency (cargo-deny), and spelling (typos), each if it's installed
lint:
    if command -v cargo-deny >/dev/null; then cargo deny check; else echo "cargo-deny isn't installed: brew install cargo-deny"; fi
    if command -v typos >/dev/null; then typos; else echo "typos isn't installed: brew install typos-cli"; fi

# Save a rendered frame using the hidden Driver (`scripts/drive <appearance> "<steps>"`).
shot name="app" appearance="light":
    @mkdir -p build/shots
    scripts/drive {{appearance}} "place servers; shot build/shots/{{name}}.png"

# Build Patchbay.app and put it in /Applications, signed only for this Mac
install-local:
    scripts/install-local.sh

# Remove the copy in /Applications
uninstall-local:
    rm -rf "/Applications/Patchbay.app"

# Record a Time Profiler trace of Patchbay.app, to target/profile.trace, and open it in Instruments
profile:
    rm -rf "${CARGO_TARGET_DIR:-target}/profile.trace"
    xcrun xctrace record --template 'Time Profiler' --output "${CARGO_TARGET_DIR:-target}/profile.trace" \
        --launch -- "$(scripts/build)"
    open "${CARGO_TARGET_DIR:-target}/profile.trace"

# Rebuild packaging/AppIcon.icns from packaging/logo.png
icon:
    uv run --quiet --with pillow packaging/make_icon.py

fmt:
    cargo fmt --all

# Formatting, clippy, every workspace test, and the native macOS SwiftUI build + off-screen drives
check:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
    scripts/check

# The LiteLLM sync against a real LiteLLM in Docker (crates/gateway/tests/litellm), which `just check` and CI leave out
litellm-test:
    docker compose -f crates/gateway/tests/litellm/compose.yaml up -d --wait
    trap 'docker compose -f crates/gateway/tests/litellm/compose.yaml down -v' EXIT; cargo test -p patchbay-gateway --test litellm -- --ignored

# Run the CI in .ci.star on this machine, against what's committed (needs starci)
ci:
    starci run . --bare

# Draw the pictures for the app's page on apps.phin.tech into docs/media (scripts/media.sh)
media:
    scripts/media.sh

# Remove build output. The installed copy stays
clean:
    cargo clean

# Bump, commit and tag v<version> and push, for GitHub to release it (.github/workflows/release.yml; ship: on this Mac)
[positional-arguments]
cut part *args:
    test "$(git branch --show-current)" = main || { echo "cut from main"; exit 1; }
    git fetch --quiet origin main && test "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" || { echo "main is not origin/main; push or pull first"; exit 1; }
    {{release_tool}} bump "$@"
    version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1) && \
      git add -A && git commit --quiet -m "Patchbay $version" && git tag "v$version" && \
      git push --quiet --atomic origin main "v$version" && \
      echo "Pushed v$version; the build: https://github.com/phin-tech/patchbay/actions/workflows/release.yml"

# The release recipes: app-release, in release.just, which gpui-template keeps up to date
import 'release.just'
