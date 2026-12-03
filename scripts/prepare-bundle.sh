#!/usr/bin/env bash
set -euo pipefail

APP_ID="com.personaldatalayer.desktop"
SRC="$HOME/Library/Application Support/$APP_ID/models"
DEST_DIR="$(cd "$(dirname "$0")/../src-tauri" && pwd)/resources/models"

echo "Chuẩn bị gói model embedding vào app…"

if [ ! -d "$SRC" ] || [ -z "$(ls -A "$SRC" 2>/dev/null)" ]; then
  echo "Chưa thấy model đã tải ở:"
  echo "  $SRC"
  echo
  echo "Hãy mở app một lần và index thử một tài liệu (để app tự tải model),"
  echo "rồi chạy lại script này."
  exit 1
fi

rm -rf "$DEST_DIR"
mkdir -p "$DEST_DIR"
cp -R "$SRC/." "$DEST_DIR/"

SIZE="$(du -sh "$DEST_DIR" | cut -f1)"
echo "Đã copy model vào: $DEST_DIR ($SIZE)"
echo "Giờ chạy: npm run tauri build  → model sẽ nằm sẵn trong .dmg"
