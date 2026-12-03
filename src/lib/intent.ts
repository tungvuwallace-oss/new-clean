// Command box on the home screen: understands short requests by keywords —
// no AI needed, so it works in the Lite build too. Anything it does not
// recognise is handed to the AI chat (Full) or answered with suggestions.
import type { ToolId, ToolMode, Section } from "./stores/ui";

export type Intent =
  | { kind: "tool"; tool: ToolId; mode: ToolMode }
  | { kind: "section"; section: Section }
  | { kind: "clean" }
  | { kind: "zalo" }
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

const has = (t: string, ...words: string[]) => words.some((w) => new RegExp(`(^|[^a-z0-9])${w}([^a-z0-9]|$)`).test(t));

export function parseIntent(input: string): Intent {
  const t = normalize(input);
  if (!t) return { kind: "unknown" };
  const pdf = has(t, "pdf");
  const img = has(t, "anh", "hinh", "photo", "image", "jpg", "png");
  const doc = has(t, "word", "doc", "docx", "excel", "xls", "xlsx", "powerpoint", "ppt", "pptx", "van ban", "tai lieu");

  if (has(t, "zalo")) return { kind: "zalo" };
  if (has(t, "hoa don", "invoice", "e invoice", "hddt")) return { kind: "tool", tool: "invoice", mode: "invoice" };
  if (has(t, "ket sat", "ma hoa", "giau file", "cat giay to", "bao mat file")) return { kind: "tool", tool: "vault", mode: "vault" };
  if (has(t, "dien thoai", "qr", "wifi", "wi fi", "gui file sang", "chuyen file sang", "nhan file")) return { kind: "tool", tool: "transfer", mode: "transfer" };
  if (has(t, "dong dau", "watermark", "chen chu", "danh dau ban sao")) return { kind: "tool", tool: "watermark", mode: "watermark" };
  if (has(t, "giai nen", "unzip", "extract", "mo file nen")) return { kind: "tool", tool: "archive", mode: "unzip" };
  if (!pdf && !img && has(t, "nen thu muc", "nen file", "zip", "7z")) return { kind: "tool", tool: "archive", mode: "zip" };
  if (has(t, "ho so", "nop online", "nop truc tuyen", "dich vu cong", "chup giay to", "scan", "quet giay")) return { kind: "tool", tool: "dossier", mode: "dossier" };
  if (pdf && !img && has(t, "gop", "merge", "ghep")) return { kind: "tool", tool: "pdf", mode: "merge" };
  if (pdf && has(t, "tach", "split")) return { kind: "tool", tool: "pdf", mode: "split" };
  if (pdf && has(t, "xoay", "rotate")) return { kind: "tool", tool: "pdf", mode: "rotate" };
  if (pdf && has(t, "lay trang", "trich", "cat trang")) return { kind: "tool", tool: "pdf", mode: "extract" };
  if (pdf && has(t, "nen", "giam", "nho", "compress", "nhe")) return { kind: "tool", tool: "pdfsmall", mode: "pdfsmall" };
  if (img && pdf) return { kind: "tool", tool: "img2pdf", mode: "img2pdf" };
  if (doc && (pdf || has(t, "chuyen", "convert", "doi"))) return { kind: "tool", tool: "office", mode: "office" };
  if (img && has(t, "giam", "nho", "nen", "thu nho", "resize", "dung luong")) return { kind: "tool", tool: "shrink", mode: "shrink" };
  if (has(t, "nen", "zip", "7z", "rar")) return { kind: "tool", tool: "archive", mode: "zip" };
  if (has(t, "don", "trung", "rac", "file lon", "giai phong", "clean", "duplicate")) return { kind: "clean" };
  if (has(t, "sap xep", "phan loai", "gom", "sort", "xep")) return { kind: "section", section: "topics" };
  if (has(t, "cai dat", "setting")) return { kind: "section", section: "settings" };
  if (has(t, "cong cu", "tool")) return { kind: "section", section: "tools" };
  return { kind: "unknown" };
}
