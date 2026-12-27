#!/bin/sh
# Looks up every dependency in the advisory databases of Rust and npm. Needs a network connection
# and cargo-audit: cargo install cargo-audit --locked
set -eu
cd "$(dirname "$0")/.."
cargo audit --deny warnings
for part in dashboard sdk/js examples; do
  npm --prefix "$part" audit
done
