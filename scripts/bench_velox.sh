#!/usr/bin/env bash
set -euo pipefail

BIN="${1:-target/release/veloxc}"
if [ ! -x "$BIN" ]; then
  cargo build --release --bin veloxc
fi

TMP_VX="/tmp/velox_bench.vx"
TMP_BIN="/tmp/velox_bench_bin"

cat > "$TMP_VX" <<'EOF'
fn fib(n: i64) -> i64 {
    if n <= 1 {
        return n;
    }
    return fib(n - 1) + fib(n - 2);
}

fn main() -> void {
    println(fib(30));
}
EOF

echo "=== Compile Benchmark ==="
time "$BIN" "$TMP_VX" -o "$TMP_BIN"

echo "=== Runtime Benchmark ==="
time "$TMP_BIN"

rm -f "$TMP_VX" "$TMP_BIN" "${TMP_BIN}.c"
