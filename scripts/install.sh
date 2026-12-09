#!/usr/bin/env bash
set -euo pipefail

PREFIX="${PREFIX:-/usr/local/bin}"
cargo build --release --bin veloxc --bin velox-lsp

mkdir -p "$PREFIX"
cp target/release/veloxc "$PREFIX/veloxc"
cp target/release/velox-lsp "$PREFIX/velox-lsp"
echo "Installed veloxc and velox-lsp to $PREFIX"
