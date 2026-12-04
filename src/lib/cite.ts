// Local AI step 5: reference lists and in-text citations (pure; npm run test:cite).
//
// Styles:
//  - "apa"  APA 7 — Vietnamese authors as "Nguyễn, V. A." (family name first in
//           Vietnamese, so no reordering), in-text "(Nguyễn, 2020)"; "và cộng sự"
//           instead of "et al." when the citing document is Vietnamese.
//  - "ieee" IEEE — numbered in the order sources are added.
//  - "vn"   The convention most Vietnamese universities ask for in theses
//           (hướng dẫn trình bày luận văn): Vietnamese sources first, then
//           foreign ones; Vietnamese authors written in full and sorted by
//           given name (tên), foreign authors "Họ, Tên viết tắt" sorted by family name.

import type { PaperMeta, PaperSummary } from "./bridge";

export type Style = "apa" | "ieee" | "vn";
export const STYLES: { id: Style; label: string; hint: string }[] = [
  { id: "vn", label: "Chuẩn luận văn Việt Nam", hint: "Tài liệu tiếng Việt trước, xếp theo tên tác giả; số thứ tự [1], [2]…" },
  { id: "apa", label: "APA 7", hint: "Phổ biến ở kinh tế, quản trị, giáo dục, tâm lý — (Tác giả, năm)" },
  { id: "ieee", label: "IEEE", hint: "Kỹ thuật, công nghệ thông tin — [1], [2] theo thứ tự trích" },
];

const VI_CHARS = /[ăâđêôơưàáảãạằắẳẵặầấẩẫậèéẻẽẹềếểễệìíỉĩịòóỏõọồốổỗộờớởỡợùúủũụừứửữựỳýỷỹỵ]/i;
// Unmistakably Vietnamese family names (accent-free spellings too: "Nguyen Van An").
const VN_SURNAMES = new Set(
  "nguyen tran le pham hoang huynh phan vu vo dang bui do ho ngo duong ly dao dinh truong lam mai ha ta luong trinh doan cao chu kieu thai quach luu trieu chau giang hua ton khuc lai nghiem phung mac tong than tu vuong ong nong ninh khong thach".split(" "),
);
const STRONG = new Set("nguyen tran pham hoang huynh phan vu vo dang bui ngo duong dinh truong trinh doan quach luong".split(" "));

export function fold(s: string): string {
  return s.normalize("NFD").replace(/[̀-ͯ]/g, "").replace(/đ/g, "d").replace(/Đ/g, "D").toLowerCase();
}

export interface Name { family: string; given: string; vn: boolean }

/** "Nguyễn Văn An" → family Nguyễn, given "Văn An"; "John A. Smith" → Smith / "John A.";
 *  "Smith, John" kept as written. */
export function parseName(raw: string, docLang = ""): Name {
  const s = raw.replace(/\s+/g, " ").trim();
  if (s.includes(",")) {
    const [family, given] = s.split(",").map((x) => x.trim());
    return { family, given: given ?? "", vn: VN_SURNAMES.has(fold(family)) && (VI_CHARS.test(s) || docLang === "vi") };
  }
  const w = s.split(" ");
  if (w.length === 1) return { family: s, given: "", vn: VI_CHARS.test(s) };
  const first = fold(w[0]);
  const vn = VI_CHARS.test(s) || STRONG.has(first) || (docLang === "vi" && VN_SURNAMES.has(first));
  if (vn) return { family: w[0], given: w.slice(1).join(" "), vn };
  // Western: family name is the last word, with particles ("van der Berg").
  let k = w.length - 1;
  while (k > 1 && /^(van|von|der|de|da|di|del|la|le)$/i.test(w[k - 1])) k--;
  return { family: w.slice(k).join(" "), given: w.slice(0, k).join(" "), vn };
}

/** "Văn An" → "V. A."; "Jean-Paul" → "J.-P."; "John A." → "J. A." */
export function initials(given: string): string {
  return given
    .split(/\s+/)
    .filter(Boolean)
    .map((p) => p.split("-").map((q) => (q ? q[0].toUpperCase() + "." : "")).join("-"))
    .join(" ");
}

const full = (n: Name) => (n.vn ? `${n.family} ${n.given}`.trim() : `${n.given} ${n.family}`.trim());
const apaName = (n: Name) => (n.given ? `${n.family}, ${initials(n.given)}` : n.family);
const ieeeName = (n: Name) => (n.given ? `${initials(n.given)} ${n.family}` : n.family);

function joinList(xs: string[], and: string, oxford = true): string {
  if (xs.length <= 1) return xs[0] ?? "";
  if (xs.length === 2) return `${xs[0]}${oxford && and === "&" ? "," : ""} ${and} ${xs[1]}`;
  return `${xs.slice(0, -1).join(", ")}, ${and} ${xs[xs.length - 1]}`;
}

const isVi = (m: PaperMeta) => m.lang === "vi" || VI_CHARS.test(m.title);
const pagesDash = (p: string) => p.replace(/\s*[-–—]\s*/, "–");
const end = (s: string) => (/[.?!]$/.test(s.trim()) ? s.trim() : `${s.trim()}.`);
const doiUrl = (m: PaperMeta) => (m.doi ? `https://doi.org/${m.doi}` : m.url);
const thesisWord = (m: PaperMeta) => (isVi(m) ? "Luận văn" : "Thesis");

/** One reference entry in Markdown (*italic* for journal/book titles). */
export function formatRef(m: PaperMeta, style: Style, n = 1): string {
  const names = m.authors.map((a) => parseName(a, m.lang));
  const title = m.title.trim() || "[Chưa có tên tài liệu]";
  const vi = isVi(m);
  if (style === "apa") {
    const au = names.length > 20 ? [...names.slice(0, 19).map(apaName), "…", apaName(names[names.length - 1])].join(", ") : joinList(names.map(apaName), "&");
    const year = `(${m.year || "n.d."})`;
    const head = au ? `${end(au)} ${year}.` : "";
    let body: string;
    if (m.kind === "sach") {
      body = `*${end(title).replace(/\.$/, "")}*. ${m.publisher ? end(m.publisher) : ""}`;
    } else if (m.kind === "luan_van") {
      body = `*${title.replace(/\.$/, "")}* [${thesisWord(m)}${m.publisher ? `, ${m.publisher}` : ""}].`;
    } else {
      const src = m.journal
        ? ` *${m.journal}*${m.volume ? `, *${m.volume}*` : ""}${m.issue ? `(${m.issue})` : ""}${m.pages ? `, ${pagesDash(m.pages)}` : ""}.`
        : m.publisher ? ` ${end(m.publisher)}` : "";
      body = `${end(title)}${src}`;
    }
    const s = head ? `${head} ${body}` : `${body.replace(/\.$/, "")} ${year}.`;
    return `${s}${doiUrl(m) ? ` ${doiUrl(m)}` : ""}`.replace(/\s+/g, " ").trim();
  }
  if (style === "ieee") {
    const list = names.length > 6 ? `${ieeeName(names[0])} *et al.*` : joinList(names.map(ieeeName), "and", false);
    const au = list ? `${list}, ` : "";
    let body: string;
    if (m.kind === "sach") {
      body = `${au}*${title}*. ${m.place ? `${m.place}: ` : ""}${m.publisher ? `${m.publisher}, ` : ""}${m.year || "n.d."}.`;
    } else if (m.kind === "luan_van") {
      body = `${au}“${title},” ${thesisWord(m)}${m.publisher ? `, ${m.publisher}` : ""}${m.place ? `, ${m.place}` : ""}, ${m.year || "n.d."}.`;
    } else {
      const bits = [m.journal && `*${m.journal}*`, m.volume && `vol. ${m.volume}`, m.issue && `no. ${m.issue}`, m.pages && `pp. ${pagesDash(m.pages)}`, m.year].filter(Boolean);
      body = `${au}“${title},” ${bits.join(", ")}.`;
    }
    return `[${n}] ${body}${m.doi ? ` doi: ${m.doi}.` : ""}`.replace(/\s+/g, " ").replace(/,”\s*\./, ".”");
  }
  // "vn"
  const vnAu = names.map((x) => (x.vn ? full(x) : apaName(x)));
  const au = vnAu.length ? joinList(vnAu, vi ? "và" : "and", false) : "";
  const year = `(${m.year || (vi ? "không rõ năm" : "n.d.")})`;
  let body: string;
  if (m.kind === "sach") {
    body = `*${title}*${m.publisher ? `, ${m.publisher}` : ""}${m.place ? `, ${m.place}` : ""}.`;
  } else if (m.kind === "luan_van") {
    body = `*${title}*, ${vi ? "Luận văn" : "Thesis"}${m.publisher ? `, ${m.publisher}` : ""}${m.place ? `, ${m.place}` : ""}.`;
  } else {
    const vol = m.volume ? `${m.volume}${m.issue ? `(${m.issue})` : ""}` : m.issue ? `${vi ? "số" : "no."} ${m.issue}` : "";
    const pg = m.pages ? `${vi ? "tr." : "pp."} ${m.pages.replace(/\s*[–—]\s*/, "-")}` : "";
    body = `“${title}”${m.journal ? `, *${m.journal}*` : m.publisher ? `, ${m.publisher}` : ""}${vol ? `, ${vol}` : ""}${pg ? `, ${pg}` : ""}.`;
  }
  // No author: the title leads, the year follows it.
  const lead = au ? `${au} ${year}, ${body}` : `${body.replace(/^(“[^”]*”|\*[^*]*\*)/, `$1 ${year}`)}`;
  return `[${n}] ${lead}${m.doi ? ` DOI: ${m.doi}.` : ""}`.replace(/\s+/g, " ");
}

/** In-text citation: "(Nguyễn, 2022)", "(Smith & Lee, 2021, tr. 5)", "[3]". */
export function inText(m: PaperMeta, style: Style, n = 1, page = "", citingVi = true): string {
  if (style !== "apa") return page ? `[${n}, tr. ${page}]` : `[${n}]`;
  const names = m.authors.map((a) => parseName(a, m.lang));
  const fam = names.map((x) => x.family);
  const etal = citingVi ? "và cộng sự" : "et al.";
  const who = !fam.length ? (m.title.split(/\s+/).slice(0, 4).join(" ") || "Không rõ tác giả")
    : fam.length === 1 ? fam[0]
    : fam.length === 2 ? `${fam[0]} & ${fam[1]}`
    : `${fam[0]} ${etal}`;
  return `(${who}, ${m.year || "n.d."}${page ? `, ${citingVi ? "tr." : "p."} ${page}` : ""})`;
}

const collator = new Intl.Collator("vi", { sensitivity: "base", numeric: true });

/** Sort key per style: VN thesis rules sort Vietnamese authors by given name. */
function sortKey(m: PaperMeta, style: Style): string {
  const n = m.authors[0] ? parseName(m.authors[0], m.lang) : null;
  if (!n) return m.title;
  if (style === "vn" && n.vn) {
    const g = n.given.split(" ");
    return `${g[g.length - 1] ?? ""} ${n.family} ${g.slice(0, -1).join(" ")}`;
  }
  return `${n.family} ${n.given}`;
}

export interface RefItem { meta: PaperMeta; key: string }

/** Ordered entries (with numbers for "ieee"/"vn") + a Markdown list ready for Word. */
export function referenceList(items: RefItem[], style: Style): { ordered: RefItem[]; markdown: string; plain: string } {
  let ordered = [...items];
  const groups: { title: string; items: RefItem[] }[] = [];
  if (style === "ieee") {
    groups.push({ title: "", items: ordered });
  } else if (style === "apa") {
    ordered.sort((a, b) => collator.compare(sortKey(a.meta, style), sortKey(b.meta, style)) || collator.compare(a.meta.year, b.meta.year));
    groups.push({ title: "", items: ordered });
  } else {
    const by = (xs: RefItem[]) => xs.sort((a, b) => collator.compare(sortKey(a.meta, style), sortKey(b.meta, style)) || collator.compare(a.meta.year, b.meta.year));
    const vi = by(ordered.filter((x) => isVi(x.meta)));
    const en = by(ordered.filter((x) => !isVi(x.meta)));
    if (vi.length) groups.push({ title: "Tài liệu tiếng Việt", items: vi });
    if (en.length) groups.push({ title: "Tài liệu tiếng nước ngoài", items: en });
    ordered = [...vi, ...en];
  }
  const lines = ["# TÀI LIỆU THAM KHẢO", ""];
  let k = 0;
  for (const g of groups) {
    if (g.title && groups.length > 1) lines.push(`## ${g.title}`, "");
    for (const it of g.items) {
      k++;
      lines.push(formatRef(it.meta, style, k), "");
    }
  }
  const markdown = lines.join("\n").trim();
  return { ordered, markdown, plain: markdown.replace(/^#+\s*/gm, "").replace(/\*/g, "") };
}

/** What is still missing for a complete citation (shown to the user to fill in). */
export function missing(m: PaperMeta): string[] {
  const out: string[] = [];
  if (!m.title.trim()) out.push("tên tài liệu");
  if (!m.authors.length) out.push("tác giả");
  if (!m.year) out.push("năm");
  if ((m.kind === "bai_bao" || !m.kind) && !m.journal) out.push("tên tạp chí");
  if (m.kind === "sach" && !m.publisher) out.push("nhà xuất bản");
  return out;
}

// ---- literature review table ------------------------------------------------

export const SUMMARY_LABELS: [keyof Omit<PaperSummary, "dropped">, string][] = [
  ["problem", "Vấn đề nghiên cứu"],
  ["objective", "Mục tiêu / câu hỏi"],
  ["method", "Phương pháp"],
  ["data", "Dữ liệu / mẫu"],
  ["findings", "Kết quả chính"],
  ["limits", "Hạn chế"],
  ["contribution", "Đóng góp / hàm ý"],
];

/** Author–year label used in tables: "Nguyễn & Trần (2022)". */
export function authorYear(m: PaperMeta): string {
  const c = inText(m, "apa", 1, "", true);
  return c.slice(1, -1).replace(/, ([^,]*)$/, " ($1)");
}

/** Rows for the Excel "bảng tổng quan tài liệu" (header first). */
export function matrixRows(items: { meta: PaperMeta; summary: PaperSummary | null; name: string }[]): string[][] {
  const head = ["STT", "Tác giả (năm)", "Tên tài liệu", "Nơi công bố", ...SUMMARY_LABELS.map(([, l]) => l), "DOI / File"];
  const rows = items.map((it, i) => [
    String(i + 1),
    authorYear(it.meta),
    it.meta.title || it.name,
    [it.meta.journal || it.meta.publisher, it.meta.volume && `tập ${it.meta.volume}`, it.meta.issue && `số ${it.meta.issue}`, it.meta.pages && `tr. ${it.meta.pages}`].filter(Boolean).join(", "),
    ...SUMMARY_LABELS.map(([k]) => {
      const p = it.summary?.[k];
      return p?.text ? `${p.text}${p.source ? ` (${p.source})` : ""}` : it.summary ? "Không nêu" : "";
    }),
    it.meta.doi || it.name,
  ]);
  return [head, ...rows];
}

/** Structured summary as Markdown (chat + Word). */
export function summaryMarkdown(m: PaperMeta, s: PaperSummary, style: Style = "apa"): string {
  const lines = [`# TÓM TẮT NGHIÊN CỨU`, "", `**${m.title || "Tài liệu"}**`, "", `Trích dẫn: ${formatRef(m, style).replace(/^\[\d+\]\s*/, "")}`, ""];
  for (const [k, label] of SUMMARY_LABELS) {
    const p = s[k];
    lines.push(`## ${label}`, p.text ? `${p.text}${p.source ? ` (${p.source})` : ""}` : "Bài không nêu rõ.", "");
  }
  return lines.join("\n").trim();
}
