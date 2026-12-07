#!/usr/bin/env bash
set -euo pipefail

if ! command -v node >/dev/null 2>&1; then
    echo "Error: node is required to syntax-check JavaScript assets." >&2
    exit 1
fi

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

tmp_dir="$(mktemp -d)"
trap 'rm -rf "$tmp_dir"' EXIT

substitute_anti_fp_markers() {
    local src="$1"
    local dst="$2"
    python3 - "$src" "$dst" <<'PY'
import sys
with open(sys.argv[1], "r", encoding="utf-8") as f:
    text = f.read()
replacements = [
    ("/*__TAKE_SESSION_SECRET__*/", "0" * 64),
    ("/*__TAKE_BRIDGE_TOKEN__*/", "0" * 24),
    ("/*__TAKE_STRICT_FP_MODE__*/", "false"),
    ("/*__TAKE_ADBLOCK_ENABLED__*/", "true"),
    ("/*__TAKE_WEB_EXTENSION_ACTIVE__*/", "false"),
    ("/*__TAKE_NAV_LANG__*/", "en-US"),
    ("/*__TAKE_NAV_LANGS__*/", "['en-US', 'en']"),
    ("/*__TAKE_FP_DISABLED_DOMAINS__*/[]", "[]"),
    ("/*__TAKE_ADBLOCK_DISABLED_DOMAINS__*/[]", "[]"),
]
for old, new in replacements:
    text = text.replace(old, new)
with open(sys.argv[2], "w", encoding="utf-8") as f:
    f.write(text)
PY
}

checked=0
while IFS= read -r -d '' file; do
    node --check "$file"
    checked=$((checked + 1))
done < <(find resources -type f -name '*.js' -not -path 'resources/scripts/anti_fingerprint/*' -print0 | sort -z)

concat_file="$tmp_dir/anti_fingerprint_bundle.js"
: > "$concat_file"
while IFS= read -r -d '' file; do
    frag="$tmp_dir/$(basename "$file")"
    substitute_anti_fp_markers "$file" "$frag"
    cat "$frag" >> "$concat_file"
    printf '\n' >> "$concat_file"
    checked=$((checked + 1))
done < <(find resources/scripts/anti_fingerprint -maxdepth 1 -type f -name '*.js' -print0 | sort -z)

node --check "$concat_file"
echo "JS syntax check passed ($checked files, including bundled anti-fingerprint script)."
