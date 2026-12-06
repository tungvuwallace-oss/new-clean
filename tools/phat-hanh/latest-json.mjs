// Gộp các mảnh "upd-*.json" (mỗi máy build một mảnh) thành latest-full.json và
// latest-lite.json cho tính năng tự cập nhật. Chạy trong workflow phát hành:
//   node tools/phat-hanh/latest-json.mjs <thư-mục> <owner/repo> <tag>
// Mảnh: { "platform": "darwin-aarch64", "flavor": "full", "file": "BIZZTALK-…", "signature": "…" }
import { readdirSync, readFileSync, writeFileSync, rmSync } from "node:fs";
import { join } from "node:path";

export function buildManifests(parts, repo, tag, now = new Date()) {
  const out = {};
  for (const p of parts) {
    if (!/^(darwin|windows|linux)-(aarch64|x86_64)$/.test(p.platform)) throw new Error(`platform lạ: ${p.platform}`);
    if (!["full", "lite"].includes(p.flavor)) throw new Error(`flavor lạ: ${p.flavor}`);
    if (!p.signature || !p.file || /[\\/]/.test(p.file)) throw new Error(`mảnh thiếu chữ ký / tên file: ${p.file}`);
    const m = (out[p.flavor] ??= {
      version: tag.replace(/^v/, ""),
      notes: `BIZZTALK ${tag}: sửa lỗi và cải thiện. Tài liệu, cài đặt và lịch sử được giữ nguyên.`,
      pub_date: now.toISOString().replace(/\.\d+Z$/, "Z"),
      platforms: {},
    });
    if (m.platforms[p.platform]) throw new Error(`trùng ${p.flavor} ${p.platform}`);
    m.platforms[p.platform] = {
      signature: p.signature.trim(),
      url: `https://github.com/${repo}/releases/download/${encodeURIComponent(tag)}/${encodeURIComponent(p.file)}`,
    };
  }
  return out;
}

if (process.argv[1] && import.meta.url.endsWith(process.argv[1].split(/[\\/]/).pop())) {
  const [dir, repo, tag] = process.argv.slice(2);
  const files = readdirSync(dir).filter((f) => /^upd-.*\.json$/.test(f));
  const parts = files.map((f) => JSON.parse(readFileSync(join(dir, f), "utf8")));
  const manifests = buildManifests(parts, repo, tag);
  for (const [flavor, m] of Object.entries(manifests)) {
    writeFileSync(join(dir, `latest-${flavor}.json`), JSON.stringify(m, null, 2) + "\n");
    console.log(`latest-${flavor}.json:`, Object.keys(m.platforms).join(", "));
  }
  for (const f of files) rmSync(join(dir, f));
  if (!files.length) console.log("Không có mảnh cập nhật (chưa đặt khoá ký) — bỏ qua tự cập nhật cho bản này.");
}
