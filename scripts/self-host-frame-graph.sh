#!/usr/bin/env bash
# Compare the new Fastc dependency closure primitive against the Rust
# compiler's actual implementation; not a claim of full SH4 completion.
set -euo pipefail
cd "$(dirname "$0")/.."
out=target/self-host/frame-graph
mkdir -p "$out"
cargo test --locked -p fastc_emit_c frame_reservation::tests --quiet
cargo build --locked --release -p fastc -p fastc_emit_c --quiet
cargo build --locked --release -p fastc_emit_c --example frame_graph_dump --quiet
target/release/fastc build compiler/drivers/frame_graph_dump.fc -o "$out/fastc"
timeout 60s target/release/examples/frame_graph_dump > "$out/rust.txt"
timeout 60s "$out/fastc" > "$out/fastc.txt"
diff -u "$out/rust.txt" "$out/fastc.txt"
test "$(wc -l < "$out/rust.txt")" -eq 4099
printf 'self-hosted frame graph: 4096 exhaustive graphs/masks, weighted bounds, malformed/duplicate edges, overflow and 50000-node chain match Rust\n'
