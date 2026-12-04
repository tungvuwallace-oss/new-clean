// Local AI step 5: the research library — bibliographic details and
// structured summaries per file, kept on this computer (plugin-store
// "library.json"). Details are read offline first; with AI on, the model
// fills only what is still empty; what the user typed is never overwritten.
import { writable, get } from "svelte/store";
import { load, type Store } from "@tauri-apps/plugin-store";
import { researchMeta, researchMetaAi, researchSummary, type PaperMeta, type PaperSummary } from "../bridge";
import { aiActive, aiModel } from "./settings";
import { loadTexts } from "./chat";
import { inText, type Style } from "../cite";

export interface LibEntry {
  meta: PaperMeta;
  summary: PaperSummary | null;
  /** The user corrected the details by hand: never replace them. */
  edited: boolean;
  /** Order of adding (IEEE numbering). */
  added: number;
}

export const library = writable<Record<string, LibEntry>>({});
export const libStyle = writable<Style>("vn");
/** Library panel open (with the paths it lists). */
export const libraryOpen = writable<boolean>(false);

let store: Store | null = null;
let loaded = false;

async function ensure(): Promise<void> {
  if (loaded) return;
  loaded = true;
  try {
    store = await load("library.json", { autoSave: false });
    library.set(((await store.get<Record<string, LibEntry>>("papers")) ?? {}) as Record<string, LibEntry>);
    const st = await store.get<Style>("style");
    if (st) libStyle.set(st);
  } catch {
    store = null;
  }
}

async function save(): Promise<void> {
  if (!store) return;
  try {
    await store.set("papers", get(library));
    await store.set("style", get(libStyle));
    await store.save();
  } catch {
    /* in-memory only */
  }
}

export async function loadLibrary(): Promise<void> {
  await ensure();
}

export async function setStyle(s: Style): Promise<void> {
  libStyle.set(s);
  await save();
}

const stem = (n: string) => n.replace(/\.[^.]{1,5}$/, "");

export function emptyMeta(): PaperMeta {
  return { title: "", authors: [], year: "", journal: "", volume: "", issue: "", pages: "", publisher: "", place: "", doi: "", url: "", kind: "", lang: "" };
}

/** Fill the empty fields of `a` from `b`. */
export function fillEmpty(a: PaperMeta, b: PaperMeta): PaperMeta {
  const out = { ...a };
  for (const k of Object.keys(b) as (keyof PaperMeta)[]) {
    if (k === "authors") {
      if (!out.authors.length && b.authors.length) out.authors = b.authors;
    } else if (!out[k] && b[k]) {
      (out as Record<string, unknown>)[k] = b[k];
    }
  }
  return out;
}

const needsAi = (m: PaperMeta) => !m.title || !m.authors.length || !m.year || (!m.journal && !m.publisher);

/** Details for one file: cached, else read offline (+ AI for the gaps). */
export async function metaFor(doc: { path: string; name: string; kind: string }, opts: { refresh?: boolean; offline?: boolean } = {}): Promise<LibEntry> {
  await ensure();
  const have = get(library)[doc.path];
  if (have && (have.edited || !opts.refresh)) return have;
  const [t] = await loadTexts([doc]);
  const head = (t?.text ?? "").slice(0, 6000);
  let meta = emptyMeta();
  if (head.trim()) {
    meta = await researchMeta(doc.path, head).catch(() => emptyMeta());
    if (aiActive() && !opts.offline && needsAi(meta)) {
      const ai = await researchMetaAi(head, get(aiModel)).catch(() => null);
      if (ai) meta = fillEmpty(meta, ai);
    }
  }
  if (!meta.title) meta.title = stem(doc.name);
  if (!meta.kind) meta.kind = "khac";
  const entry: LibEntry = { meta, summary: have?.summary ?? null, edited: false, added: have?.added ?? Date.now() };
  library.update((l) => ({ ...l, [doc.path]: entry }));
  await save();
  return entry;
}

export async function saveMeta(path: string, meta: PaperMeta): Promise<void> {
  await ensure();
  library.update((l) => ({ ...l, [path]: { ...(l[path] ?? { summary: null, added: Date.now() }), meta, edited: true } as LibEntry }));
  await save();
}

/** Structured summary (Full): cached per file. */
export async function summaryFor(doc: { path: string; name: string; kind: string }): Promise<{ entry: LibEntry; note: string }> {
  const entry = await metaFor(doc);
  if (entry.summary) return { entry, note: "" };
  const [t] = await loadTexts([doc]);
  if (!t?.text.trim()) throw new Error(`Không đọc được chữ trong “${doc.name}” (có thể là bản scan — bật OCR trong Cài đặt).`);
  const summary = await researchSummary(t.text, entry.meta.title || stem(doc.name), get(aiModel));
  const next = { ...get(library)[doc.path], summary };
  library.update((l) => ({ ...l, [doc.path]: next }));
  await save();
  return { entry: next, note: summary.dropped ? `Đã bỏ ${summary.dropped} ý không khớp với nội dung bài.` : "" };
}

/** Research workspaces: make sure every source has (offline) details before answering. */
export async function ensureMetas(docs: { path: string; name: string; kind: string }[]): Promise<void> {
  await ensure();
  for (const d of docs.slice(0, 40)) {
    if (!get(library)[d.path]) await metaFor(d, { offline: true }).catch(() => {});
  }
}

/** Context lines that tell the model how to cite each file in answers:
 *  “Nguyen2022.pdf” = (Nguyễn & Trần, 2022). */
export function citeHints(paths: { path: string; name: string }[]): string {
  const lib = get(library);
  const style = get(libStyle);
  const ordered = Object.entries(lib).sort((a, b) => a[1].added - b[1].added).map(([p]) => p);
  const lines = paths
    .map((d) => {
      const e = lib[d.path];
      if (!e || !e.meta.title) return "";
      const n = ordered.indexOf(d.path) + 1;
      const c = style === "apa" ? inText(e.meta, "apa") : `[${n}]`;
      return `- Nguồn “${d.name}” là: ${e.meta.authors.join(", ") || "không rõ tác giả"}${e.meta.year ? ` (${e.meta.year})` : ""}, “${e.meta.title}”. Khi dùng ý của nguồn này, ghi trích dẫn ${c.replace(/\)$/, ", tr. n)").replace(/\]$/, ", tr. n]")} (n = số trang trong nguồn).`;
    })
    .filter(Boolean);
  return lines.length ? `Cách trích dẫn các nguồn (kiểu ${style === "apa" ? "APA" : "số thứ tự"}):\n${lines.join("\n")}` : "";
}
