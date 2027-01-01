#!/usr/bin/env bash
# Builds the live editor that z27.dev shows, and its examples, into
# target/site/. Needs Rust with the wasm32-unknown-unknown target, and Node.
set -euo pipefail
cd "$(dirname "$0")"
cargo build --quiet --locked --profile web --lib --target wasm32-unknown-unknown
cargo build --quiet --locked --release --bin play
mkdir -p ../target/site
cp "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/web/fastc_play.wasm" ../target/site/fastc-play.wasm
# The memory limit comes from .cargo/config.toml, which cargo drops when
# RUSTFLAGS is set.
node check-memory.js ../target/site/fastc-play.wasm
python3 data.py
