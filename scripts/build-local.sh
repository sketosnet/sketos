#!/bin/bash
# Build checked-out source without fetching Actions artifacts or installing services.
set -euo pipefail
cd "$(dirname "$0")/.."
usage() {
    echo "Usage: bash scripts/build-local.sh [--check] [--package | --universal]"
    echo "  --check      Run release tests, formatting and Clippy checks"
    echo "  --package    Build a Mac installer for this Mac's architecture"
    echo "  --universal  Build a Mac installer for Apple silicon and Intel (requires rustup)"
}
check=false
package=none
for arg in "$@"; do
    case "$arg" in
        --check) check=true ;;
        --package|--universal)
            [[ $package == none ]] || { usage >&2; exit 2; }
            package=$arg ;;
        --help|-h) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
done
for tool in cargo rustc cc; do
    command -v "$tool" >/dev/null || { echo "Missing $tool. Install Rust 1.95+ and a C compiler." >&2; exit 1; }
done
if [[ $package != none ]]; then
    [[ $(uname -s) == Darwin ]] || { echo "Mac packaging requires macOS." >&2; exit 1; }
    xcrun --find swiftc >/dev/null
fi
if [[ $package == --universal ]]; then
    command -v rustup >/dev/null || { echo "Universal builds require rustup and both Apple Rust targets. Use --package with Homebrew Rust." >&2; exit 1; }
fi
export HEARTH_BUILD_COMMIT="${HEARTH_BUILD_COMMIT:-$(git rev-parse HEAD)}"
if [[ $(uname -s) == Darwin ]]; then
    export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-12.3}"
fi
cargo build --locked --release --bins
if $check; then
    cargo fmt --all -- --check
    cargo clippy --locked --all-targets -- -D warnings
    cargo test --locked --release
fi
case "$package" in
    --package) bash packaging/macos/build.sh native target/packages ;;
    --universal)
        for pair in arm64:aarch64 x86_64:x86_64; do
            arch=${pair%:*}
            triple=${pair#*:}-apple-darwin
            rustup target add "$triple"
            cargo build --locked --release --target "$triple" --bin hearth-server
            mkdir -p "target/mac/$arch"
            cp "target/$triple/release/hearth-server" "target/mac/$arch/"
        done
        bash packaging/macos/build.sh target/mac target/packages ;;
esac
