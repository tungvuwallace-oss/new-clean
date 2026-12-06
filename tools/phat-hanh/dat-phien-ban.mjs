// Ghi số phiên bản của tag (v1.2.3 → 1.2.3) vào package.json, tauri.conf.json và
// Cargo.toml, để app, nút "Kiểm tra bản mới" và tự cập nhật cùng một con số.
//   node tools/phat-hanh/dat-phien-ban.mjs v1.2.3
import { readFileSync, writeFileSync } from "node:fs";

export function versionFromTag(tag) {
  const m = /^v?(\d+\.\d+\.\d+)$/.exec(tag ?? "");
  if (!m) throw new Error(`Tag phải có dạng v1.2.3 (đang là "${tag}")`);
  return m[1];
}

export function setCargoVersion(toml, v) {
  // Only the [package] version (the first `version = "…"` line before any other table).
  return toml.replace(/(\[package\][^[]*?\nversion\s*=\s*")[^"]+(")/, `$1${v}$2`);
}

if (process.argv[1]?.endsWith("dat-phien-ban.mjs")) {
  const v = versionFromTag(process.argv[2]);
  for (const f of ["package.json", "src-tauri/tauri.conf.json"]) {
    const j = JSON.parse(readFileSync(f, "utf8"));
    j.version = v;
    writeFileSync(f, JSON.stringify(j, null, 2) + "\n");
  }
  const c = "src-tauri/Cargo.toml";
  writeFileSync(c, setCargoVersion(readFileSync(c, "utf8"), v));
  console.log("Phiên bản:", v);
}
