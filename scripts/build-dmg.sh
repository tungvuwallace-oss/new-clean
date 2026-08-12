#!/usr/bin/env bash
# Build a release .dmg (unsigned) for hand-off to testers.
# Run on the real Mac. Requires: model already present (prepare-bundle),
# Node deps installed, Rust toolchain.
#
# Builds a UNIVERSAL binary (Apple Silicon + Intel) so the same .dmg opens on
# both M1/M2/M3 Macs and older Intel Macs — a plain `tauri build` only
# produces a binary for the machine's own chip, which then fails to even
# LAUNCH on the other architecture (not a permissions issue — wrong CPU type).
set -euo pipefail

cd "$(dirname "$0")/.."

echo "==> 0/4  Đảm bảo có cả 2 kiến trúc Rust (Apple Silicon + Intel)…"
rustup target add aarch64-apple-darwin x86_64-apple-darwin >/dev/null 2>&1 || true

echo "==> 1/4  Chép model embedding vào app (bắt buộc)…"
bash scripts/prepare-bundle.sh

echo "==> 2/4  Cài phụ thuộc frontend…"
npm install

echo "==> 3/4  Build bản phát hành UNIVERSAL (.dmg)… (lâu hơn bình thường vì build 2 kiến trúc)"
npm run tauri build -- --target universal-apple-darwin

echo "==> 4/4  Xong. Tìm file .dmg ở:"
DMG_DIR="src-tauri/target/universal-apple-darwin/release/bundle/dmg"
ls -lh "$DMG_DIR"/*.dmg 2>/dev/null || {
  echo "  Không thấy .dmg — kiểm lại log build phía trên."
  exit 1
}
echo
echo "File .dmg này chạy được trên CẢ Mac Apple Silicon (M1/M2/M3) VÀ Mac Intel."
echo "Gửi kèm file HUONG-DAN-CAI-DAT.md cho người nhận."
echo "Nhắc họ: lần đầu mở bằng CHUỘT PHẢI → Mở (vì app chưa ký)."
