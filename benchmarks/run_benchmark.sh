#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(dirname "$SCRIPT_DIR")"

echo "Building TakeWeb in release mode..."
cargo build --release --manifest-path "$ROOT_DIR/Cargo.toml"

echo "Running memory benchmarks..."
python3 "$SCRIPT_DIR/benchmark.py" "$@"
