// Command box on the home screen: understands short requests by keywords —
// no AI needed, so it works in the Lite build too. Anything it does not
// recognise is handed to the AI chat (Full) or answered with suggestions.
import type { ToolId, ToolMode, Section, ToolOpts, CleanView, Place } from "./stores/ui";

export type Intent =
  | { kind: "tool"; tool: ToolId; mode: ToolMode; opts?: ToolOpts }
  | { kind: "section"; section: Section }
  | { kind: "clean"; place?: Place; view?: CleanView }
  | { kind: "zalo"; view?: CleanView }
  | { kind: "search"; q: string }
  | { kind: "unknown" };

/** Lowercase, strip Vietnamese accents, collapse spaces. */
export function normalize(s: string): string {
  return s
    .toLowerCase()
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .replace(/đ/g, "d")
    .replace(/\s+/g, " ")
    .trim();
}

/** "dưới 1,5MB", "500 kb", "2 mega" → bytes (0 if none). */
export function parseSize(t: string): number {
  const m = /(\d+(?:[.,]\d+)?)\s*(gb|g|mb|mega|m|kb|k)(?![a-z])/.exec(t);
  if (!m) return 0;
  const v = parseFloat(m[1].replace(",", "."));
  const u = m[2];
  const mul = u.startsWith("g") ? 1024 ** 3 : u.startsWith("k") ? 1024 : 1024 ** 2;
  return v > 0 ? Math.round(v * mul) : 0;
}

/** Quoted text from the ORIGINAL input ("…", “…”, «…», '…'), or after "chữ"/":" for watermarks. */
export function parseQuoted(raw: string): string {
  const q = /["“”«»]([^"“”«»]{1,80})["“”«»]/.exec(raw) ?? /'([^']{1,80})'/.exec(raw);
  if (q) return q[1].trim();
  const c = /(?:chữ|nội dung|text)\s*[:：]?\s*(.{1,80})$/i.exec(raw) ?? /[:：]\s*(.{1,80})$/.exec(raw);
  return c ? c[1].trim() : "";
}

function cleanView(t: string): CleanView | undefined {
  if (has(t, "anh mo", "hinh mo", "bi mo", "mo nhoe", "nhoe", "bi rung", "blur", "blurry")) return "blurry";
  if (has(t, "anh toi", "hinh toi", "qua toi", "thieu sang", "dark")) return "dark";
  if (has(t, "chup man hinh", "screenshot", "screen shot")) return "shots";
  if (has(t, "gan giong", "giong nhau", "tuong tu", "similar", "anh giong")) return "similar";
  if (has(t, "trung", "giong het", "duplicate", "ban sao")) return "dupes";
  if (has(t, "thu muc rong", "folder rong", "empty")) return "empty";
  if (has(t, "rac", "file tam", "junk", "tam thoi")) return "junk";
  if (has(t, "file lon", "nang nhat", "chiem cho", "to nhat", "large")) return "big";
  if (has(t, "file cu", "lau khong dung", "khong dung", "old")) return "old";
  return undefined;
}

function cleanPlace(t: string): Place | undefined {
  if (has(t, "tai ve", "download", "downloads")) return "downloads";
  if (has(t, "man hinh nen", "desktop")) return "desktop";
  if (has(t, "thu vien anh", "pictures", "thu muc anh")) return "pictures";
  if (has(t, "documents", "thu muc tai lieu")) return "documents";
  return undefined;
}

const has = (t: string, ...words: string[]) => words.some((w) => new RegExp(`(^|[^a-z0-9])${w}([^a-z0-9]|$)`).test(t));

const AI_TOOLS: Record<string, [ToolId, ToolMode]> = {
  pdf_compress: ["pdfsmall", "pdfsmall"], pdf_merge: ["pdf", "merge"], pdf_split: ["pdf", "split"],
  pdf_rotate: ["pdf", "rotate"], pdf_extract: ["pdf", "extract"], images_to_pdf: ["img2pdf", "img2pdf"],
  office_to_pdf: ["office", "office"], shrink_images: ["shrink", "shrink"], zip: ["archive", "zip"],
  unzip: ["archive", "unzip"], dossier: ["dossier", "dossier"], watermark: ["watermark", "watermark"],
  transfer: ["transfer", "transfer"], vault: ["vault", "vault"], invoice: ["invoice", "invoice"], papers: ["papers", "papers"],
};
const VIEWS: CleanView[] = ["big", "dupes", "old", "junk", "empty", "similar", "blurry", "dark", "shots"];
const PLACES: Place[] = ["downloads", "desktop", "documents", "pictures"];

/** Full build: map the local AI's JSON answer onto an Intent — every field is validated, unknown → "unknown". */
export function intentFromAi(v: unknown): Intent {
  if (!v || typeof v !== "object") return { kind: "unknown" };
  const o = v as Record<string, unknown>;
  const action = typeof o.action === "string" ? o.action : "";
  const mb = typeof o.size_mb === "number" && isFinite(o.size_mb) && o.size_mb > 0 && o.size_mb <= 2048 ? o.size_mb : 0;
  const text = typeof o.text === "string" ? o.text.trim().slice(0, 80) : "";
  const view = VIEWS.find((x) => x === o.view);
  const place = PLACES.find((x) => x === o.place);
  const tool = AI_TOOLS[action];
  if (tool) {
    const opts: ToolOpts = {};
    if (mb && (action === "pdf_compress" || action === "dossier")) opts.target = Math.round(mb * 1024 * 1024);
    if (text && action === "watermark") opts.text = text;
    return Object.keys(opts).length ? { kind: "tool", tool: tool[0], mode: tool[1], opts } : { kind: "tool", tool: tool[0], mode: tool[1] };
  }
  if (action === "clean") return { kind: "clean", ...(place ? { place } : {}), ...(view ? { view } : {}) };
  if (action === "zalo") return view ? { kind: "zalo", view } : { kind: "zalo" };
  if (action === "sort") return { kind: "section", section: "topics" };
  if (action === "settings") return { kind: "section", section: "settings" };
  return { kind: "unknown" };
}

export function parseIntent(input: string): Intent {
  // "màn hình nền" is a place, not "ảnh"/"nén".
  const t = normalize(input).replace(/man hinh nen/g, "desktop");
  if (!t) return { kind: "unknown" };
  const pdf = has(t, "pdf");
  const img = has(t.replace(/man hinh/g, " "), "anh", "hinh", "photo", "image", "jpg", "png"); // "màn hình nền" ≠ ảnh
  const doc = has(t, "word", "doc", "docx", "excel", "xls", "xlsx", "powerpoint", "ppt", "pptx", "van ban", "tai lieu");

  const view = cleanView(t);
  if (has(t, "zalo")) return view ? { kind: "zalo", view } : { kind: "zalo" };
  if (has(t, "hoa don", "invoice", "e invoice", "hddt")) return { kind: "tool", tool: "invoice", mode: "invoice" };
  if (has(t, "het han", "gia han", "nhac han", "han giay to", "ngay het han", "dang kiem", "bhyt")) return { kind: "tool", tool: "papers", mode: "papers" };
  if (has(t, "ket sat", "ma hoa", "giau file", "cat giay to", "bao mat file")) return { kind: "tool", tool: "vault", mode: "vault" };
  if (has(t, "dien thoai", "qr", "wifi", "wi fi", "gui file sang", "chuyen file sang", "nhan file")) return { kind: "tool", tool: "transfer", mode: "transfer" };
  if (has(t, "dong dau", "watermark", "chen chu", "danh dau ban sao")) {
    const text = parseQuoted(input);
    return text ? { kind: "tool", tool: "watermark", mode: "watermark", opts: { text } } : { kind: "tool", tool: "watermark", mode: "watermark" };
  }
  if (has(t, "giai nen", "unzip", "extract", "mo file nen")) return { kind: "tool", tool: "archive", mode: "unzip" };
  if (!pdf && !img && has(t, "nen thu muc", "nen file", "zip", "7z")) return { kind: "tool", tool: "archive", mode: "zip" };
  const size = parseSize(t);
  if (has(t, "ho so", "nop online", "nop truc tuyen", "dich vu cong", "chup giay to", "scan", "quet giay"))
    return size ? { kind: "tool", tool: "dossier", mode: "dossier", opts: { target: size } } : { kind: "tool", tool: "dossier", mode: "dossier" };
  if (pdf && !img && has(t, "gop", "merge", "ghep")) return { kind: "tool", tool: "pdf", mode: "merge" };
  if (pdf && has(t, "tach", "split")) return { kind: "tool", tool: "pdf", mode: "split" };
  if (pdf && has(t, "xoay", "rotate")) return { kind: "tool", tool: "pdf", mode: "rotate" };
  if (pdf && has(t, "lay trang", "trich", "cat trang")) return { kind: "tool", tool: "pdf", mode: "extract" };
  if (pdf && (size || has(t, "nen", "giam", "nho", "compress", "nhe")))
    return size ? { kind: "tool", tool: "pdfsmall", mode: "pdfsmall", opts: { target: size } } : { kind: "tool", tool: "pdfsmall", mode: "pdfsmall" };
  if (img && pdf) return { kind: "tool", tool: "img2pdf", mode: "img2pdf" };
  if (doc && (pdf || has(t, "chuyen", "convert", "doi"))) return { kind: "tool", tool: "office", mode: "office" };
  const place = cleanPlace(t);
  const cleanWord = has(t, "don", "xoa", "tim", "loc", "clean", "giai phong", "duplicate", "trung", "rac");
  if (view && (cleanWord || place || view === "blurry" || view === "dark" || view === "shots" || view === "similar" || view === "dupes"))
    return { kind: "clean", ...(place ? { place } : {}), view };
  if (img && has(t, "giam", "nho", "nen", "thu nho", "resize", "dung luong")) return { kind: "tool", tool: "shrink", mode: "shrink" };
  if (has(t, "nen", "zip", "7z", "rar")) return { kind: "tool", tool: "archive", mode: "zip" };
  if (has(t, "don", "trung", "rac", "file lon", "giai phong", "clean", "duplicate") || (place && cleanWord))
    return place ? { kind: "clean", place } : { kind: "clean" };
  // "tìm file hợp đồng thuê nhà", "file báo cáo quý 3 ở đâu" → quick search (not "tìm hiểu …").
  const find = /^(?:tim kiem|tim|kiem|search|find)\s+(?!hieu\b)(?:(?:cac |nhung )?(?:file|tep|thu muc|folder|tai lieu)\s+)?(?:ten\s+(?:la\s+)?)?(.+)$/.exec(t)
    ?? /^(?:file|tep|thu muc|folder)\s+(.+?)\s+(?:o|nam o|de o)\s+dau\b/.exec(t);
  if (find) {
    const q = find[1].replace(/\s+(?:o|nam o|de o)\s+dau.*$/, "").replace(/\s+(?:trong may|tren may)$/, "").trim();
    if (q) return { kind: "search", q };
  }
  if (has(t, "sap xep", "phan loai", "gom", "sort", "xep")) return { kind: "section", section: "topics" };
  if (has(t, "cai dat", "setting")) return { kind: "section", section: "settings" };
  if (has(t, "cong cu", "tool")) return { kind: "section", section: "tools" };
  return { kind: "unknown" };
}
