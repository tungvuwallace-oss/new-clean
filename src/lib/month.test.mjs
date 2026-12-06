import { monthSummary } from "./month.ts";
let fail = 0, n = 0;
const ok = (c, m) => { n++; if (!c) { fail++; console.log("FAIL", m); } };
const now = new Date(2026, 11, 6, 10);
const d = (day, m = 11) => new Date(2026, m, day).getTime();
const s = monthSummary([
  { ts: d(2), kind: "trash", folder: "", count: 40, bytes: 3e9 },
  { ts: d(3), kind: "trash", folder: "", count: 5, bytes: 2e8 },
  { ts: d(4), kind: "sort", folder: "", count: 100 },
  { ts: d(5), kind: "auto", folder: "", count: 20 },
  { ts: d(5), kind: "tool", folder: "", count: 3 },
  { ts: d(5), kind: "undo", folder: "", count: 7 },
  { ts: d(28, 10), kind: "trash", folder: "", count: 999, bytes: 9e9 },
], now);
ok(s.month === 12 && s.trashFiles === 45 && s.trashBytes === 3.2e9 && s.sorted === 120 && s.tools === 1, JSON.stringify(s));
console.log(`${n - fail}/${n} pass`);
process.exit(fail ? 1 : 0);
