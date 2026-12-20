#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

bash scripts/check_js.sh

if ! grep -q "function nativeDefineProperty" resources/scripts/anti_fingerprint/08_workers.js; then
    echo "error: 08_workers.js workerPrelude is missing nativeDefineProperty" >&2
    exit 1
fi

python3 benchmarks/privacy_stress_audit.py
