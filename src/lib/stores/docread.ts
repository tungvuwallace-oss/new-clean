// Whole-document reading for "Hỏi tài liệu" (roadmap: Local AI step 1).
//
// Small models answer far better when they see the WHOLE document instead of
// a handful of retrieved snippets. So:
//  - session sources whose text fits the budget are passed in full;
//  - long documents are summarised part by part (map), then answered from the
//    part summaries (reduce);
//  - sources with no readable text (photos without OCR, scans) are reported
//    clearly instead of a vague "nothing found".
// Pure helpers are exported for tests (npm run test:docread).

export interface DocText {
  path: string;
  name: string;
  kind: string;
  text: string;
  /** Why there is no text (unreadable / needs OCR), when text is empty. */
  error: string | null;
}

/** ~4.8k tokens of Vietnamese: fits an 8k context with room for the answer. */
export const FULL_BUDGET = 12_000;
/** One map step stays well inside a 4k context. */
export const PART_SIZE = 6_000;
/** Bound the map phase on huge documents (sampled evenly). */
export const MAX_PARTS = 8;

/** Join extracted blocks into one text, keeping page markers for grounding. */
export function blocksToText(blocks: { text: string; page: number | null }[]): string {
  let out = "";
  let lastPage: number | null = null;
  for (const b of blocks) {
    if (b.page != null && b.page !== lastPage) {
      out += `\n[Trang ${b.page}]\n`;
      lastPage = b.page;
    }
    out += b.text.trim() + "\n";
  }
  return out.replace(/\n{3,}/g, "\n\n").trim();
}

/** Split long text into ≤ size parts on paragraph boundaries, then sample at most `max` evenly. */
export function splitParts(text: string, size = PART_SIZE, max = MAX_PARTS): string[] {
  const paras = text.split(/\n{2,}|\n(?=\[Trang )/);
  const parts: string[] = [];
  let cur = "";
  for (const p of paras) {
    if (cur && cur.length + p.length + 2 > size) {
      parts.push(cur);
      cur = "";
    }
    if (p.length > size) {
      for (let i = 0; i < p.length; i += size) parts.push(p.slice(i, i + size));
    } else cur += (cur ? "\n\n" : "") + p;
  }
  if (cur) parts.push(cur);
  if (parts.length <= max) return parts;
  const out: string[] = [];
  for (let i = 0; i < max; i++) out.push(parts[Math.round((i * (parts.length - 1)) / (max - 1))]);
  return out;
}

/** "tóm tắt", "nội dung chính", "tấm hình nói về việc gì", "file này là gì"… */
export function isSummaryRequest(q: string): boolean {
  const s = q.trim().toLowerCase();
  return /(tóm tắt|tóm lược|tom tat|tổng kết|nội dung chính|ý chính|điểm chính|nội dung (của|là)|nói về (gì|việc gì|cái gì|điều gì|chuyện gì|vấn đề gì)|nói (gì|những gì)|đề cập (gì|đến gì|những gì)|là (gì|cái gì|giấy tờ gì|văn bản gì|tài liệu gì)\s*\??$|có gì (trong|ở)|summari[sz]e|summary|what is (this|it) about|tl;?dr)/.test(
    s,
  );
}

/** Short follow-ups ("còn điều 5?", "giải thích rõ hơn") need the previous question to be searchable. */
export function isFollowUp(q: string): boolean {
  const s = q.trim().toLowerCase();
  return (
    s.length < 40 &&
    /^(còn|vậy|thế|nó|cái đó|điều đó|ý đó|phần đó|giải thích|nói rõ|chi tiết|cụ thể|tại sao|vì sao|ví dụ|tiếp|thêm)|((^|\s)(đó|này|kia|trên)\s*\??$)|^(and|what about|why|explain|more)/.test(s)
  );
}

/** Recent turns as plain text for the model (context only, never evidence). */
export function historyText(turns: { role: string; text: string }[], max = 4, clip = 500): string {
  return turns
    .filter((t) => t.text && !t.text.startsWith("__"))
    .slice(-max * 2)
    .map((t) => `${t.role === "user" ? "Người dùng" : "Trợ lý"}: ${t.text.replace(/\s+/g, " ").slice(0, clip)}`)
    .join("\n");
}

/** Plain-language explanation when a source has no readable text. */
export function noTextReason(d: DocText, ocrReady: boolean): string {
  if (d.kind === "image") {
    return ocrReady
      ? `“${d.name}”: không đọc được chữ nào trong ảnh. Ảnh có thể không có chữ (ảnh chụp, sơ đồ) hoặc chữ viết tay — tải “mô hình đọc ảnh” trong Cài đặt → AI để AI đọc cả loại ảnh này.`
      : `“${d.name}”: máy này chưa có bộ đọc chữ trong ảnh (OCR). Bản macOS và Windows đọc được sẵn; trên máy khác cần cài Tesseract (Cài đặt → OCR).`;
  }
  if (/scan|ocr|ảnh/i.test(d.error ?? "")) {
    return ocrReady
      ? `“${d.name}”: là bản scan nhưng không đọc được chữ.`
      : `“${d.name}”: là bản scan (không có lớp chữ) — máy này chưa có bộ đọc chữ (OCR) để đọc.`;
  }
  return `“${d.name}”: không đọc được nội dung${d.error ? ` (${d.error})` : ""}.`;
}

// ---- Document profiles (Local AI step 2) ------------------------------------

export interface ProfileLike {
  doc_type: string;
  title: string;
  summary: string;
  date: string | null;
  parties: string[];
  amounts: string[];
  ids: string[];
  deadlines: string[];
  keywords: string[];
}

export const DOC_TYPE_LABELS: Record<string, string> = {
  hop_dong: "Hợp đồng",
  hoa_don: "Hoá đơn",
  giay_to_tuy_than: "Giấy tờ tuỳ thân",
  van_ban_hanh_chinh: "Văn bản hành chính",
  bao_cao: "Báo cáo",
  bai_bao_khoa_hoc: "Bài báo khoa học",
  luan_van: "Luận văn / luận án",
  giao_trinh: "Giáo trình / sách",
  bai_giang: "Bài giảng",
  de_thi: "Đề thi / bài tập",
  cv: "CV / hồ sơ xin việc",
  thu_tu: "Thư / email",
  bien_ban: "Biên bản",
  bang_tinh: "Bảng tính / số liệu",
  khac: "Tài liệu khác",
};

export function docTypeLabel(t: string): string {
  return DOC_TYPE_LABELS[t] ?? DOC_TYPE_LABELS.khac;
}

/** The profile as a compact context card for the model (a map of the file). */
export function profileContext(name: string, p: ProfileLike): string {
  const lines = [`Hồ sơ “${name}”: ${docTypeLabel(p.doc_type)}${p.title ? ` — ${p.title}` : ""}${p.date ? ` (ngày ${p.date})` : ""}.`, p.summary];
  const add = (label: string, xs: string[]) => {
    if (xs.length) lines.push(`${label}: ${xs.join("; ")}`);
  };
  add("Các bên", p.parties);
  add("Số tiền", p.amounts);
  add("Số hiệu", p.ids);
  add("Thời hạn", p.deadlines);
  return lines.join("\n");
}
