import assert from "node:assert/strict";
import { allowed, sanitize, scrubError, enqueue, prune, countBucket, bytesBucket, msBucket, extKind, fileMix, envelope, minute, randomId, MAX_QUEUE } from "./telemetry-core.ts";

// Consent levels: off records nothing, basic only basic events, unknown events never.
assert.equal(allowed("tool_open", "off"), false);
assert.equal(allowed("tool_open", "basic"), true);
assert.equal(allowed("timing", "basic"), false);
assert.equal(allowed("timing", "detailed"), true);
assert.equal(allowed("doc_text", "detailed"), false, "not in the list → never");

// Only numbers, yes/no and short code words survive.
const p = sanitize({
  tool: "pdfsmall", ok: true, n: 3.14159, version: "1.0.0", model: "qwen2.5:3b",
  file: "Hop dong thue nha.pdf", path: "/Users/lan/Desktop", name: "CCCD.jpg", q: "giá thuê nhà bao nhiêu",
  phone: "0912345678", cccd: "079203001234", email: "lan@gmail.com", obj: { a: 1 }, nan: NaN, "bad key": "x",
});
assert.deepEqual(p, { tool: "pdfsmall", ok: true, n: 3.14, version: "1.0.0", model: "qwen2.5:3b" });

// Error messages lose names, paths, numbers.
const m = scrubError('Không đọc được file “Sao kê VCB 11-2026.pdf” ở /Users/lan/Downloads/a.pdf, mã 079203001234, gửi lan@gmail.com');
assert.ok(!/Sao kê|lan|079203|VCB/.test(m), m);
assert.match(m, /^Không đọc được file/);
assert.ok(m.length <= 120);

// Queue: level-gated, minute-rounded, capped; error_detail is scrubbed.
let q = [];
q = enqueue(q, "off", "tool_open", { tool: "pdf" });
assert.equal(q.length, 0);
q = enqueue(q, "basic", "tool_open", { tool: "pdf", file: "a.pdf" }, 1796500123456);
assert.deepEqual(q, [{ e: "tool_open", t: minute(1796500123456), p: { tool: "pdf" } }]);
assert.equal(q[0].t % 60, 0);
q = enqueue(q, "basic", "timing", { what: "ask", ms: "2-10s" });
assert.equal(q.length, 1, "detailed event dropped at basic");
q = enqueue(q, "detailed", "error_detail", { where: "tools", msg: "Lỗi “Hồ sơ Lan.pdf”" });
assert.equal(q[1].p.where, "tools");
assert.ok(!q[1].p.msg.includes("Lan"));
assert.equal(prune(q, "basic").length, 1, "turning detail off drops detail already queued");
assert.equal(prune(q, "off").length, 0);
let big = [];
for (let i = 0; i < MAX_QUEUE + 50; i++) big = enqueue(big, "basic", "screen", { name: "home" });
assert.equal(big.length, MAX_QUEUE);

// Buckets: never exact.
assert.deepEqual([0, 1, 3, 15, 80, 500, 5000].map(countBucket), ["0", "1", "2-5", "6-20", "21-100", "101-1000", "1000+"]);
assert.equal(bytesBucket(5 * 1048576), "1-10MB");
assert.equal(msBucket(1500), "0.5-2s");
assert.equal(extKind("/a/b/Hợp đồng.PDF"), "pdf");
assert.equal(extKind("/a/b/x.secretproj"), "other");
assert.deepEqual(fileMix([{ path: "a.pdf", size: 2e6 }, { path: "b.pdf", size: 4e6 }, { path: "c.jpg", size: 1e5 }]), [
  { ext: "pdf", n: "2-5", size: "1-10MB" },
  { ext: "jpg", n: "1", size: "<1MB" },
]);

// Envelope shape matches what the Rust side checks; ids are random hex.
const env = envelope(q, { id: randomId(), sess: randomId(), app: "1.0.0", flavor: "full", os: "macos", level: "detailed" });
assert.equal(env.v, 1);
assert.equal(env.kind, "events");
assert.match(env.id, /^[0-9a-f]{16}$/);
assert.notEqual(randomId(), randomId());
const json = JSON.stringify(env);
assert.ok(!/\d{11,}/.test(json.replace(/"t":\d+|"sent":\d+/g, "")), "no long numbers besides times");
console.log("telemetry ok");
