// "Giúp cải thiện BIZZTALK" — the rules for opt-in usage statistics.
//
// What may be collected is a fixed list of events (EVENTS). Every value is a
// number, a yes/no, or a short code word (a-z, 0-9, _ . : -). Anything else —
// file names, paths, text from documents, questions, e-mails, long numbers — is
// dropped here, before it is even queued. The only free text that can leave the
// computer is feedback the user types themselves and presses "Gửi" on.

export type Level = "off" | "basic" | "detailed";

/** Which consent level an event needs. Events not listed are never recorded. */
export const EVENTS = {
  // Cơ bản: which features are used, how often, whether they work.
  app_open: "basic", // flavor, mode, os, ram, version, lang, text_size, launches
  screen: "basic", // name
  tool_open: "basic", // tool, mode, from
  tool_done: "basic", // tool, n, ok
  clean_done: "basic", // n, bytes
  sort_done: "basic", // mode, n, auto
  search: "basic", // kind, results, opened
  ask: "basic", // mode, ok, ms, sources
  feature: "basic", // name (backup, vault_add, transfer_start, open_with, security_check…)
  error: "basic", // where
  consent: "basic", // level
  // Chi tiết: the extra detail that shows WHERE people get stuck.
  timing: "detailed", // what, ms
  funnel: "detailed", // flow, step
  file_mix: "detailed", // ext, size, n
  setting: "detailed", // key, value
  ai_feedback: "detailed", // good, mode
  error_detail: "detailed", // where, msg (scrubbed)
  survey: "detailed", // q, a
} as const satisfies Record<string, Exclude<Level, "off">>;

export type EventName = keyof typeof EVENTS;
export type Props = Record<string, string | number | boolean>;
export interface QueuedEvent {
  e: EventName;
  /** Unix seconds, rounded down to the minute (no exact times). */
  t: number;
  p: Props;
}

export const MAX_QUEUE = 1000;

export function allowed(e: string, level: Level): e is EventName {
  const need = (EVENTS as Record<string, string>)[e];
  if (!need || level === "off") return false;
  return need === "basic" || level === "detailed";
}

const CODE = /^[A-Za-z0-9_.:-]{1,40}$/;

/** A long run of digits: CCCD (12), phone (10–11), account numbers. */
const LONG_NUMBER = /\d{7,}/;

/** Keep only safe values: finite numbers, booleans, short code words. */
export function sanitize(p: Record<string, unknown> = {}): Props {
  const out: Props = {};
  for (const [k, v] of Object.entries(p)) {
    if (!CODE.test(k) || Object.keys(out).length >= 12) continue;
    if (typeof v === "boolean") out[k] = v;
    else if (typeof v === "number" && Number.isFinite(v)) out[k] = Math.round(v * 100) / 100;
    else if (typeof v === "string" && CODE.test(v) && !LONG_NUMBER.test(v) && !/\.[a-z0-9]{2,4}$/i.test(v.replace(/^v?\d+(\.\d+)*$/, ""))) out[k] = v;
  }
  return out;
}

/** An error message with anything personal taken out (detailed level only). */
export function scrubError(msg: string): string {
  return msg
    .replace(/[“"'‘«][^”"'’»]*[”"'’»]/g, "…") // quoted names
    .replace(/(?:[A-Za-z]:)?[\\/][^\s:;,]+/g, "~") // paths
    .replace(/\S+\.[A-Za-z0-9]{2,5}\b/g, "<file>") // file names
    .replace(/\S+@\S+/g, "<email>")
    .replace(/\d{3,}/g, "#")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 120);
}

/** 0 · 1 · 2-5 · 6-20 · 21-100 · 101-1000 · 1000+ — counts are never exact. */
export function countBucket(n: number): string {
  if (n <= 0) return "0";
  if (n === 1) return "1";
  if (n <= 5) return "2-5";
  if (n <= 20) return "6-20";
  if (n <= 100) return "21-100";
  if (n <= 1000) return "101-1000";
  return "1000+";
}

export function bytesBucket(b: number): string {
  const mb = b / 1048576;
  if (mb < 1) return "<1MB";
  if (mb < 10) return "1-10MB";
  if (mb < 100) return "10-100MB";
  if (mb < 1024) return "100MB-1GB";
  return ">1GB";
}

export function msBucket(ms: number): string {
  if (ms < 500) return "<0.5s";
  if (ms < 2000) return "0.5-2s";
  if (ms < 10000) return "2-10s";
  if (ms < 60000) return "10-60s";
  return ">60s";
}

/** Known file kinds; anything else is just "other" (rare extensions can identify people). */
const KNOWN_EXT = new Set(["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "jpg", "jpeg", "png", "heic", "webp", "zip", "7z", "txt", "csv", "md", "mp3", "m4a", "wav", "mp4", "mov", "xml"]);
export function extKind(path: string): string {
  const ext = (path.split(/[\\/]/).pop()?.split(".").pop() ?? "").toLowerCase();
  return KNOWN_EXT.has(ext) ? ext : "other";
}

/** Files → one file_mix entry per kind (counts and size buckets only). */
export function fileMix(files: { path: string; size?: number }[]): Props[] {
  const by = new Map<string, { n: number; bytes: number }>();
  for (const f of files) {
    const k = extKind(f.path);
    const cur = by.get(k) ?? { n: 0, bytes: 0 };
    cur.n += 1;
    cur.bytes += f.size ?? 0;
    by.set(k, cur);
  }
  return [...by.entries()].map(([ext, v]): Props => (v.bytes > 0 ? { ext, n: countBucket(v.n), size: bytesBucket(v.bytes / v.n) } : { ext, n: countBucket(v.n) }));
}

export function minute(ms: number): number {
  return Math.floor(ms / 60000) * 60;
}

/** Add one event to the queue (or not, if the level does not allow it). */
export function enqueue(queue: QueuedEvent[], level: Level, e: string, p: Record<string, unknown> = {}, now = Date.now()): QueuedEvent[] {
  if (!allowed(e, level)) return queue;
  const props = e === "error_detail" ? { ...sanitize({ ...p, msg: undefined }), msg: scrubError(String(p.msg ?? "")) } : sanitize(p);
  const next = [...queue, { e, t: minute(now), p: props }];
  return next.length > MAX_QUEUE ? next.slice(next.length - MAX_QUEUE) : next;
}

/** Drop events the (new, lower) level no longer allows — used when the user turns detail off. */
export function prune(queue: QueuedEvent[], level: Level): QueuedEvent[] {
  return level === "off" ? [] : queue.filter((q) => allowed(q.e, level));
}

export interface Envelope {
  v: 1;
  kind: "events";
  /** Random, anonymous, can be reset by the user. Not linked to any account. */
  id: string;
  /** Random per launch: groups one sitting without saying who. */
  sess: string;
  app: string;
  flavor: string;
  os: string;
  level: Level;
  sent: number;
  events: QueuedEvent[];
}

export function envelope(events: QueuedEvent[], meta: Omit<Envelope, "v" | "kind" | "events" | "sent">, now = Date.now()): Envelope {
  return { v: 1, kind: "events", ...meta, sent: minute(now), events };
}

/** Random hex id (anonymous install / session id). */
export function randomId(bytes = 8): string {
  const a = new Uint8Array(bytes);
  globalThis.crypto.getRandomValues(a);
  return [...a].map((b) => b.toString(16).padStart(2, "0")).join("");
}

/** Plain-language lists for the consent card and Settings. */
export const WHAT_WE_COLLECT: Record<Exclude<Level, "off">, string[]> = {
  basic: [
    "Tính năng nào được dùng, bao nhiêu lần (ví dụ: “Nén PDF” 3 lần)",
    "Việc có thành công không, lỗi xảy ra ở màn hình nào",
    "Phiên bản app, Mac hay Windows, máy bao nhiêu GB RAM, bản Đầy đủ hay Gọn nhẹ",
  ],
  detailed: [
    "Thêm: mỗi việc mất bao lâu, bạn dừng ở bước nào khi cài đặt",
    "Loại file hay dùng (PDF, ảnh, Word…) và cỡ file — theo nhóm, không có tên file",
    "Cài đặt bạn chọn (cỡ chữ, ngôn ngữ, chế độ), 👍/👎 cho câu trả lời AI",
    "Lời nhắn lỗi đã xoá tên file, đường dẫn và các con số",
  ],
};

export const NEVER_COLLECT: string[] = [
  "Nội dung tài liệu, tên file, đường dẫn thư mục",
  "Câu bạn hỏi AI, câu trả lời, ghi chú, hội thoại",
  "Tên, email, số điện thoại, số CCCD, tài khoản ngân hàng",
  "Địa chỉ IP, vị trí, danh bạ (máy nhận không lưu IP)",
];
