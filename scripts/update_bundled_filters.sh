#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="$ROOT_DIR/resources/filters/bundled"
mkdir -p "$OUT_DIR"

echo "Refreshing bundled filter list snapshots in $OUT_DIR..."
curl -fsSL --max-time 45 "https://easylist.to/easylist/easylist.txt" | gzip -9 > "$OUT_DIR/easylist.txt.gz"
curl -fsSL --max-time 45 "https://easylist.to/easylist/easyprivacy.txt" | gzip -9 > "$OUT_DIR/easyprivacy.txt.gz"
curl -fsSL --max-time 45 "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=0&mimetype=plaintext" | gzip -9 > "$OUT_DIR/peterlowe.txt.gz"
{
  curl -fsSL --max-time 45 "https://ublockorigin.github.io/uAssets/filters/filters.txt"
  echo ""
  curl -fsSL --max-time 45 "https://ublockorigin.github.io/uAssets/filters/privacy.txt"
  echo ""
  curl -fsSL --max-time 45 "https://ublockorigin.github.io/uAssets/filters/badware.txt"
} | gzip -9 > "$OUT_DIR/ublock.txt.gz"
curl -fsSL --max-time 45 "https://easylist-downloads.adblockplus.org/advblock.txt" | gzip -9 > "$OUT_DIR/ruadlist.txt.gz"

ls -lh "$OUT_DIR"
