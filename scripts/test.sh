#!/bin/sh
# Builds everything and runs every check. Needs Rust, Node 22 or newer and npm.
# The dashboard test also needs a browser: cd dashboard && npx playwright-core install chromium
set -eu
cd "$(dirname "$0")/.."
scripts/check-files.sh
node scripts/diagrams.mjs --check
node scripts/check-links.mjs
npm --prefix dashboard ci --no-fund --no-audit
npm --prefix sdk/js ci --no-fund --no-audit
npm --prefix examples ci --no-fund --no-audit
npm --prefix dashboard run build
npm --prefix dashboard run typecheck
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --release
export EASYDB_BIN="$PWD/target/release/easydb"
npm --prefix sdk/js test
npm --prefix examples test
npm --prefix dashboard test
