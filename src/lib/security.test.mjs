import assert from "node:assert/strict";
import { securityItems, securityScore, diskSettingsUrl } from "./security.ts";

const base = { disk_encryption: "on", api_key: "none", vault_exists: true, vault_unlocked: false, backup_days: 3, backup_locked: true, loose_sensitive: 0, transfer_running: false };

// All good.
let it = securityItems(base, "macos");
assert.ok(it.every((i) => i.level === "ok"), JSON.stringify(it));
assert.deepEqual(securityScore(it), { ok: 3, total: 3 });
assert.match(it[0].title, /FileVault/);

// Problems first, each with something to do.
it = securityItems({ ...base, disk_encryption: "off", loose_sensitive: 4, backup_days: null }, "windows", "1.1.0");
assert.equal(it[0].level, "warn");
assert.match(it[0].title, /CHƯA mã hoá.*BitLocker/);
assert.equal(it[0].action, "disk");
assert.ok(it.some((i) => i.title.startsWith("4 giấy tờ") && i.action === "vault"));
assert.ok(it.some((i) => i.action === "backup" && /Chưa có bản sao lưu/.test(i.title)));
assert.ok(it.some((i) => i.action === "update" && i.title.includes("1.1.0")));
assert.deepEqual(securityScore(it), { ok: 0, total: 4 });

// Old backup, plain backup, open vault, key in file, transfer on.
it = securityItems({ ...base, backup_days: 45 }, "macos");
assert.match(it[0].title, /45 ngày/);
it = securityItems({ ...base, backup_locked: false, vault_unlocked: true, api_key: "file", transfer_running: true }, "macos");
assert.ok(it.some((i) => /chưa đặt mật khẩu/.test(i.title)));
assert.ok(it.some((i) => /Két sắt đang mở/.test(i.title)));
assert.ok(it.some((i) => /API key đang nằm trong file/.test(i.title)));
assert.ok(it.some((i) => i.action === "transfer"));
it = securityItems({ ...base, vault_exists: false, disk_encryption: "unknown" }, "other");
assert.ok(it.some((i) => i.action === "vault" && /Chưa tạo két/.test(i.title)));
assert.equal(it.find((i) => /Chưa biết/.test(i.title)).action, null, "no settings page on other systems");

assert.match(diskSettingsUrl("macos"), /^x-apple\.systempreferences:/);
assert.match(diskSettingsUrl("windows"), /^ms-settings:/);
{
  const base = { disk_encryption: "on", api_key: "none", vault_exists: true, vault_unlocked: false, backup_days: 2, backup_locked: true, loose_sensitive: 0, transfer_running: false };
  const exp = securityItems(base, "macos", null, { expired: 2, soon: 1 });
  assert.ok(exp.some((i) => i.title === "2 giấy tờ đã hết hạn" && i.action === "papers"), "expired papers flagged");
  const soon = securityItems(base, "macos", null, { expired: 0, soon: 1 });
  assert.ok(soon.some((i) => i.title === "1 giấy tờ sắp hết hạn"));
  assert.ok(!securityItems(base, "macos", null, { expired: 0, soon: 0 }).some((i) => i.action === "papers"));
}
console.log("security ok");
