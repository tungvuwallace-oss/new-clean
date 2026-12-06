// `tauri build` dừng ngay nếu gói npm @tauri-apps/* và crate Rust tauri-* lệch
// major.minor. Kiểm tra trước để không mất một lượt build trên GitHub.
//   node tools/phat-hanh/kiem-tra-tauri.mjs
import { readFileSync } from "node:fs";
const lock = readFileSync("src-tauri/Cargo.lock", "utf8");
const crates = {};
for (const m of lock.matchAll(/name = "(tauri(?:-plugin-[a-z-]+)?)"\nversion = "([^"]+)"/g)) crates[m[1]] = m[2];
const pkgs = JSON.parse(readFileSync("package-lock.json", "utf8")).packages;
const mm = (v) => v.split(".").slice(0, 2).join(".");
let bad = 0;
for (const [k, v] of Object.entries(pkgs)) {
  const m = /^node_modules\/@tauri-apps\/(api|plugin-[a-z-]+)$/.exec(k);
  if (!m) continue;
  const crate = m[1] === "api" ? "tauri" : `tauri-${m[1]}`;
  if (crates[crate] && mm(crates[crate]) !== mm(v.version)) {
    bad++;
    console.log(`LỆCH: ${crate} ${crates[crate]} ↔ @tauri-apps/${m[1]} ${v.version}`);
  }
}
if (bad) process.exit(1);
console.log("tauri: các gói khớp phiên bản");
