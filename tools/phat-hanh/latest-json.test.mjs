import { buildManifests } from "./latest-json.mjs";
import assert from "node:assert/strict";
const parts = [
  { platform: "darwin-aarch64", flavor: "full", file: "BIZZTALK-v1.1.0-Mac-AppleSilicon-DayDu.app.tar.gz", signature: "sigA\n" },
  { platform: "windows-x86_64", flavor: "full", file: "BIZZTALK-v1.1.0-Windows-DayDu.exe", signature: "sigB" },
  { platform: "windows-x86_64", flavor: "lite", file: "BIZZTALK-v1.1.0-Windows-GonNhe.exe", signature: "sigC" },
];
const m = buildManifests(parts, "ban/bizztalk", "v1.1.0", new Date("2026-12-06T08:00:00.123Z"));
assert.equal(m.full.version, "1.1.0");
assert.equal(m.full.pub_date, "2026-12-06T08:00:00Z");
assert.deepEqual(Object.keys(m.full.platforms).sort(), ["darwin-aarch64", "windows-x86_64"]);
assert.equal(m.full.platforms["darwin-aarch64"].signature, "sigA");
assert.equal(m.lite.platforms["windows-x86_64"].url, "https://github.com/ban/bizztalk/releases/download/v1.1.0/BIZZTALK-v1.1.0-Windows-GonNhe.exe");
assert.throws(() => buildManifests([{ ...parts[0], platform: "darwin-arm" }], "a/b", "v1"));
assert.throws(() => buildManifests([{ ...parts[0], signature: "" }], "a/b", "v1"));
assert.throws(() => buildManifests([parts[1], parts[1]], "a/b", "v1"));
assert.throws(() => buildManifests([{ ...parts[0], file: "../x" }], "a/b", "v1"));
console.log("latest-json: ok");
import { versionFromTag, setCargoVersion } from "./dat-phien-ban.mjs";
assert.equal(versionFromTag("v1.2.3"), "1.2.3");
assert.throws(() => versionFromTag("main"));
assert.throws(() => versionFromTag("v1.2"));
const toml = '[package]\nname = "x"\nversion = "1.0.0"\nedition = "2021"\n\n[dependencies]\nfoo = { version = "1.0.0" }\n';
const out = setCargoVersion(toml, "1.4.0");
assert.ok(out.includes('version = "1.4.0"\nedition'));
assert.ok(out.includes('foo = { version = "1.0.0" }'));
console.log("dat-phien-ban: ok");
