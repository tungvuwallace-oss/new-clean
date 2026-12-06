// "Sao chép thông tin để báo lỗi": the last errors plus basic facts about the
// computer, ready to paste into Zalo / email. Nothing is sent anywhere by the app,
// and personal folder names are replaced with "~".

export interface DiagEntry {
  at: string;
  text: string;
}

const MAX = 40;
const log: DiagEntry[] = [];

/** Hide the user's account name in paths: /Users/lan/…, C:\Users\lan\… → ~/… */
export function scrub(s: string): string {
  return s
    .replace(/\/Users\/[^/\s"']+/g, "~")
    .replace(/\/home\/[^/\s"']+/g, "~")
    .replace(/[A-Za-z]:\\Users\\[^\\"'\n]+/g, "~")
    .replace(/\b(sk|key)-[A-Za-z0-9_-]{8,}/g, "$1-***");
}

function hhmm(d = new Date()): string {
  const p = (n: number) => String(n).padStart(2, "0");
  return `${p(d.getDate())}/${p(d.getMonth() + 1)} ${p(d.getHours())}:${p(d.getMinutes())}`;
}

const listeners: ((text: string) => void)[] = [];
/** Someone else wants to know about new errors (opt-in statistics count them). */
export function onRecord(cb: (text: string) => void): void {
  listeners.push(cb);
}

export function record(text: string): void {
  const t = scrub(text).slice(0, 400);
  if (!t.trim()) return;
  const last = log[log.length - 1];
  if (last && last.text === t) return; // same error repeating
  log.push({ at: hhmm(), text: t });
  if (log.length > MAX) log.shift();
  for (const l of listeners) l(t);
}

export function entries(): DiagEntry[] {
  return [...log];
}

/** Start collecting: console errors, uncaught errors and failed promises. */
export function startDiag(): void {
  if (typeof window === "undefined") return;
  const orig = console.error.bind(console);
  console.error = (...args: unknown[]) => {
    record(args.map((a) => (a instanceof Error ? a.message : typeof a === "string" ? a : JSON.stringify(a))).join(" "));
    orig(...args);
  };
  window.addEventListener("error", (e) => record(`Lỗi: ${e.message}`));
  window.addEventListener("unhandledrejection", (e) => record(`Lỗi: ${String((e.reason as Error)?.message ?? e.reason)}`));
}

export interface DiagFacts {
  version: string;
  flavor: string;
  mode: string;
  os: string;
  ram?: number;
  ai?: string;
  textSize?: string;
}

export function report(f: DiagFacts, list: DiagEntry[] = entries()): string {
  const lines = [
    "— Thông tin báo lỗi BIZZTALK —",
    `Phiên bản: ${f.version || "?"} (${f.flavor === "lite" ? "Gọn nhẹ" : "Đầy đủ"}, chế độ ${f.mode === "lite" ? "Gọn nhẹ" : "Đầy đủ"})`,
    `Máy: ${scrub(f.os)}${f.ram ? ` · RAM ${f.ram} GB` : ""}`,
  ];
  if (f.ai) lines.push(`AI: ${f.ai}`);
  if (f.textSize && f.textSize !== "normal") lines.push(`Cỡ chữ: ${f.textSize}`);
  lines.push("", list.length ? `Lỗi gần đây (${list.length}):` : "Chưa ghi nhận lỗi nào trong lần mở app này.");
  for (const e of list) lines.push(`[${e.at}] ${e.text}`);
  lines.push("", "Bạn mô tả thêm: lúc đó bạn đang làm gì? …");
  return lines.join("\n");
}
