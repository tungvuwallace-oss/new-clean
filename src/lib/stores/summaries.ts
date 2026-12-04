import { get } from "svelte/store";
import {
  extractText,
  ollamaSummarize,
  docsNeedingSummary,
  saveDocSummary,
  ollamaProfile,
  saveDocProfile,
  docProfiles,
  type DocProfile,
} from "../bridge";
import { aiModel, aiActive } from "./settings";

/** Cache of per-document summaries, keyed by absolute path.
 *  In-memory (like chat) — cleared when the app restarts. */
const cache = new Map<string, string>();

/** Build a representative text sample from a document's blocks: first + last +
 *  spread in between, capped so a summary call stays fast on a small model. */
function sampleBlocks(blocks: { text: string }[], cap = 4000): string {
  if (!blocks.length) return "";
  const idxs = new Set<number>([0, blocks.length - 1]);
  const step = Math.max(1, Math.floor(blocks.length / 10));
  for (let i = 0; i < blocks.length; i += step) idxs.add(i);
  const pick: string[] = [];
  for (const i of [...idxs].sort((a, b) => a - b)) {
    pick.push(blocks[i].text);
    if (pick.join("\n\n").length > cap) break;
  }
  return pick.join("\n\n").slice(0, cap);
}

/** Get a one-paragraph summary for a document, generating + caching on first use.
 *  Returns null if the file has no readable text or summarization fails. */
export async function documentSummary(path: string): Promise<string | null> {
  const cached = cache.get(path);
  if (cached !== undefined) return cached || null;
  try {
    const ex = await extractText(path);
    if (!ex.ok || ex.blocks.length === 0) {
      cache.set(path, "");
      return null;
    }
    const sample = sampleBlocks(ex.blocks);
    const summary = (await ollamaSummarize(sample, get(aiModel))).trim();
    cache.set(path, summary);
    return summary || null;
  } catch {
    return null;
  }
}

export interface DocSummary {
  path: string;
  name: string;
  summary: string;
}

/** Summarize a set of documents, reporting progress. Skips unreadable ones. */
export async function summarizeDocuments(
  docs: { path: string; name: string }[],
  onProgress?: (done: number, total: number, name: string) => void,
): Promise<DocSummary[]> {
  const out: DocSummary[] = [];
  for (let i = 0; i < docs.length; i++) {
    onProgress?.(i, docs.length, docs[i].name);
    const s = await documentSummary(docs[i].path);
    if (s) out.push({ path: docs[i].path, name: docs[i].name, summary: s });
  }
  onProgress?.(docs.length, docs.length, "");
  return out;
}

export function clearSummaryCache(): void {
  cache.clear();
}

// ---- Auto-Summary Index: persist one summary per document, embedded ---------

let building = false;

/** Generate + persist document-level summaries for any docs that lack a fresh
 *  one, embedding each into the Summary Index. Runs in the background after
 *  indexing; sequential + low-priority so it never blocks import or search.
 *  No-op when AI is off. */
export async function buildSummaryIndex(): Promise<void> {
  if (building || !aiActive()) return;
  building = true;
  try {
    const docs = await docsNeedingSummary();
    for (const d of docs) {
      if (!aiActive()) break;
      try {
        const ex = await extractText(d.path);
        if (!ex.ok || ex.blocks.length === 0) continue;
        // Step 2: a full "hồ sơ tài liệu" (type + summary + key facts);
        // a plain summary is the fallback when the model can't produce JSON.
        const sample = sampleBlocks(ex.blocks, 8000);
        let summary = "";
        try {
          const prof = await ollamaProfile(sample, d.name, get(aiModel));
          await saveDocProfile(d.doc_id, prof);
          profileCache.set(d.path, prof);
          summary = prof.summary;
        } catch {
          summary = (await ollamaSummarize(sample.slice(0, 4000), get(aiModel))).trim();
          if (summary) await saveDocSummary(d.doc_id, summary);
        }
        if (summary) cache.set(d.path, summary); // reuse for on-demand overview too
      } catch {
        /* skip this doc, keep going */
      }
      // Yield between docs so the UI/search stay responsive.
      await new Promise((r) => setTimeout(r, 30));
    }
  } finally {
    building = false;
  }
}

// ---- Document profiles (Local AI step 2) ------------------------------------

const profileCache = new Map<string, DocProfile>();

/** Stored profiles for these files, cached; files without one are skipped. */
export async function profilesFor(paths: string[]): Promise<Map<string, DocProfile>> {
  const out = new Map<string, DocProfile>();
  const missing: string[] = [];
  for (const p of paths) {
    const c = profileCache.get(p);
    if (c) out.set(p, c);
    else missing.push(p);
  }
  for (const r of await docProfiles(missing)) {
    profileCache.set(r.path, r.profile);
    out.set(r.path, r.profile);
  }
  return out;
}

/** Make (and store, when the file is indexed) a profile right now — used by
 *  the preview's "Lập hồ sơ" button. */
export async function makeProfile(path: string, name: string, text: string, docId?: number): Promise<DocProfile> {
  const prof = await ollamaProfile(text, name, get(aiModel));
  profileCache.set(path, prof);
  if (docId != null) await saveDocProfile(docId, prof).catch(() => {});
  return prof;
}
