import { writable, get } from "svelte/store";
import { search, ollamaAnswer, ollamaRewrite, compareFiles, summarySearch, queryFacts, type SearchHit, type FactHit } from "../bridge";
import { aiActive, aiModel } from "./settings";
import { sessionDocuments } from "./session";
import { summarizeDocuments } from "./summaries";

export interface ChatMessage {
  id: number;
  role: "user" | "assistant";
  text: string;
  hits: SearchHit[];
  ai: boolean; // answer was AI-synthesized
  loading: boolean;
  error: string | null;
}

export const messages = writable<ChatMessage[]>([]);

/** True while a chat/LLM request is in flight. The background indexer pauses
 *  while this is set so it never competes with an active answer for RAM. */
export const aiBusy = writable<boolean>(false);

// Chat is per-session: each session keeps its own conversation so switching
// sessions never shows another session's messages.
const chatBySession = new Map<string, ChatMessage[]>();
let currentChatSession: string | null = null;

/** Switch the visible chat to a session's own history (saving the previous one).
 *  Called when the active session changes. */
export function loadSessionChat(sessionId: string): void {
  if (currentChatSession !== null && currentChatSession !== sessionId) {
    chatBySession.set(currentChatSession, get(messages));
  }
  currentChatSession = sessionId;
  messages.set(chatBySession.get(sessionId) ?? []);
}

/** Where the preview pane should jump when a source is clicked. */
export const searchTarget = writable<{
  path: string;
  locator: string;
  text: string;
  page: number | null;
} | null>(null);

let mid = 0;

function errMsg(e: unknown): string {
  if (e && typeof e === "object" && "message" in e)
    return String((e as { message: unknown }).message);
  return String(e);
}

/** Detect a corpus-level "overview" question — one about ALL/most sources
 *  rather than a specific fact. These are answered from per-document summaries
 *  (like NotebookLM) instead of a handful of retrieved chunks. */
export function isOverviewQuestion(q: string): boolean {
  const s = q.trim().toLowerCase();
  return /(tổng hợp|tổng quan|tất cả|toàn bộ|các (tài liệu|nguồn|file)|những (tài liệu|nguồn|file)|nói về (gì|cái gì)|chủ đề|mục đích|khái quát|overview|summar(y|ize)|all (the )?(documents|sources|files)|what are (these|the)|main (topics|points|themes))/.test(
    s,
  );
}

/** Format a money amount with thousands separators + currency. */
function fmtAmount(num: number | null, text: string, currency: string | null): string {
  if (num == null) return text;
  const grouped = Math.round(num).toLocaleString("vi-VN");
  return `${grouped}${currency === "USD" ? " USD" : currency === "VND" ? " VNĐ" : ""}`;
}

/** Build a deterministic answer from money facts: a cited list + a total when
 *  the question asks for one. No LLM — values come straight from evidence. */
function formatFacts(query: string, facts: FactHit[]): string {
  // Dedup by value + document (same amount cited once per doc).
  const seen = new Set<string>();
  const rows: FactHit[] = [];
  for (const f of facts) {
    const key = `${f.value_num ?? f.value_text}|${f.doc_path}`;
    if (seen.has(key)) continue;
    seen.add(key);
    rows.push(f);
  }
  const lines = rows.slice(0, 20).map((f) => {
    const cite = f.page != null ? `${f.doc_name} · Trang ${f.page}` : f.doc_name;
    return `• ${fmtAmount(f.value_num, f.value_text, f.currency)} — [${cite}]`;
  });

  let out = `Tìm thấy ${rows.length} số tiền trong các tài liệu liên quan:\n\n${lines.join("\n")}`;

  // Total only when asked, and only over a single currency (avoid mixing VND+USD).
  const wantsTotal = /(tổng|cộng|total|sum)/i.test(query);
  if (wantsTotal) {
    const vnd = rows.filter((f) => f.value_num != null && f.currency !== "USD");
    if (vnd.length >= 2) {
      const sum = vnd.reduce((a, f) => a + (f.value_num ?? 0), 0);
      out += `\n\nTổng (${vnd.length} khoản VNĐ): ${sum.toLocaleString("vi-VN")} VNĐ`;
    }
  }
  out += `\n\n(Các số trên trích trực tiếp từ nội dung tài liệu, kèm nguồn — không phải AI suy đoán.)`;
  return out;
}

export type Intent = "fact" | "overview" | "compare" | "list" | "detail";

/** Classify the question so we can pick the right retrieval strategy.
 *  Runs instantly (no model call). Order matters: fact/compare/list are checked
 *  before overview since they're more specific. */
export function classifyIntent(q: string): Intent {
  const s = q.trim().toLowerCase();
  // Fact / structured: asking about an amount, total, count of money, etc.
  if (/(bao nhiêu tiền|số tiền|tổng (giá trị|tiền|cộng)|trị giá|giá trị (là|bao nhiêu|của)|thành tiền|đơn giá|trên \d|dưới \d|how much|what.*(amount|total|value)|total (amount|value)|sum of)/.test(s)) {
    return "fact";
  }
  // Compare: explicitly weighing 2+ things against each other.
  if (/(so sánh|đối chiếu|khác (nhau|biệt)|giống nhau|so với|khác gì|compare|difference|versus|\bvs\b)/.test(s)) {
    return "compare";
  }
  // List / extract: enumerate items across the sources.
  if (/(liệt kê|danh sách|tất cả (các )?(khoản|mục|loại|ngày|tên|điều)|có bao nhiêu|những (khoản|mục|loại|ngày|tên|điều)|kể tên|list( all| out)?|enumerate|how many)/.test(s)) {
    return "list";
  }
  if (isOverviewQuestion(s)) return "overview";
  return "detail";
}

export function clearChat(): void {
  messages.set([]);
  if (currentChatSession !== null) chatBySession.set(currentChatSession, []);
}

/** T6: compare 2–4 chosen documents; result appears as an assistant message. */
export async function runCompare(files: { path: string; name: string }[]): Promise<void> {
  if (files.length < 2) return;
  const names = files.map((f) => f.name).join(", ");
  const botId = ++mid;
  messages.update((m) => [
    ...m,
    { id: ++mid, role: "user", text: `So sánh: ${names}`, hits: [], ai: false, loading: false, error: null },
    { id: botId, role: "assistant", text: "", hits: [], ai: true, loading: true, error: null },
  ]);
  const patch = (p: Partial<ChatMessage>) =>
    messages.update((m) => m.map((x) => (x.id === botId ? { ...x, ...p } : x)));
  try {
    const text = await compareFiles(files.map((f) => f.path), get(aiModel));
    patch({ loading: false, text });
  } catch (e) {
    patch({ loading: false, error: errMsg(e) });
  }
}

export async function sendMessage(q: string): Promise<void> {
  const query = q.trim();
  if (!query) return;
  aiBusy.set(true);
  try {
    await sendMessageInner(query);
  } finally {
    aiBusy.set(false);
  }
}

async function sendMessageInner(query: string): Promise<void> {
  const botId = ++mid;
  messages.update((m) => [
    ...m,
    { id: ++mid, role: "user", text: query, hits: [], ai: false, loading: false, error: null },
    { id: botId, role: "assistant", text: "", hits: [], ai: false, loading: true, error: null },
  ]);
  const patch = (p: Partial<ChatMessage>) =>
    messages.update((m) => m.map((x) => (x.id === botId ? { ...x, ...p } : x)));

  const intent: Intent = classifyIntent(query);

  // FACT → answer from regex-extracted evidence (money/…), with citation and a
  // computed total. Deterministic — runs even when Ollama is OFF, never guesses.
  if (intent === "fact") {
    try {
      const facts = await queryFacts(query, "money");
      if (facts.length) {
        patch({ loading: false, ai: false, text: formatFacts(query, facts), hits: [] });
        return;
      }
      // No money evidence → fall through to normal retrieval (don't fabricate).
    } catch {
      /* fall through */
    }
  }

  // Overview → answer from per-document summaries (whole corpus).
  if (aiActive() && intent === "overview") {
    const docs = get(sessionDocuments).map((d) => ({ path: d.path, name: d.name }));
    if (docs.length >= 2) {
      try {
        // Fast path: persisted Summary Index (instant, survives restart).
        let summaries: { path: string; name: string; summary: string }[] =
          await summarySearch(query, Math.max(docs.length, 6));
        // Not built yet → generate on demand (also persists in the background).
        if (summaries.length < Math.min(2, docs.length)) {
          summaries = await summarizeDocuments(docs, (done, total) =>
            patch({ text: `__overview_progress__:${done}:${total}` }),
          );
        }
        if (summaries.length) {
          const contexts = summaries.map((s) => ({ text: s.summary, source: s.name }));
          const ans = await ollamaAnswer(query, get(aiModel), contexts);
          patch({ loading: false, ai: true, text: ans, hits: [] });
          return;
        }
      } catch {
        /* fall through to normal retrieval */
      }
    }
  }

  // Compare → run the dedicated compare pipeline over the session's documents
  // (2–4 of them). Falls through to retrieval if the shape doesn't fit.
  if (aiActive() && intent === "compare") {
    const docs = get(sessionDocuments);
    if (docs.length >= 2 && docs.length <= 4) {
      try {
        patch({ text: "__overview_progress__:0:" + docs.length });
        const result = await compareFiles(docs.map((d) => d.path), get(aiModel));
        patch({ loading: false, ai: true, text: result, hits: [] });
        return;
      } catch {
        /* fall through */
      }
    }
  }

  // 1) Retrieve grounded chunks. When AI is on, expand the query (incl. an
  //    English variant) and merge results — helps cross-lingual / ambiguous
  //    terms (e.g. "mô hình kinh doanh" ↔ "business model").
  let hits: SearchHit[] = [];
  try {
    let queries = [query];
    if (aiActive()) {
      try {
        const variants = await ollamaRewrite(query, get(aiModel));
        const seen = new Set([query.toLowerCase()]);
        for (const v of variants) {
          const key = v.toLowerCase();
          if (!seen.has(key)) {
            seen.add(key);
            queries.push(v);
          }
        }
        queries = queries.slice(0, 3);
      } catch {
        /* rewrite unavailable → use original query only */
      }
    }

    // Merge: rank each chunk by its best position across all queries.
    const best = new Map<number, { hit: SearchHit; pos: number }>();
    for (const q of queries) {
      const hs = await search(q, 24);
      hs.forEach((h, i) => {
        const cur = best.get(h.chunk_id);
        if (!cur || i < cur.pos) best.set(h.chunk_id, { hit: h, pos: i });
      });
    }
    let candidates = [...best.values()].sort((a, b) => a.pos - b.pos).map((x) => x.hit);

    // Drop duplicate passages (same doc+locator, or same leading text).
    const seenKey = new Set<string>();
    candidates = candidates.filter((h) => {
      const tkey = h.text.replace(/\s+/g, " ").trim().slice(0, 120).toLowerCase();
      const key = `${h.doc_path}|${h.locator}|${tkey}`;
      if (seenKey.has(key)) return false;
      seenKey.add(key);
      return true;
    });

    // Diversify by document: pass 1 = best chunk from each distinct doc (so
    // "all documents" questions span many files), pass 2 = fill by rank.
    // "list" questions need broad coverage → keep more chunks.
    const LIMIT = intent === "list" ? 24 : 16;
    const chosen: SearchHit[] = [];
    const usedDoc = new Set<string>();
    for (const h of candidates) {
      if (chosen.length >= LIMIT) break;
      if (!usedDoc.has(h.doc_path)) {
        usedDoc.add(h.doc_path);
        chosen.push(h);
      }
    }
    if (chosen.length < LIMIT) {
      const inChosen = new Set(chosen.map((h) => h.chunk_id));
      for (const h of candidates) {
        if (chosen.length >= LIMIT) break;
        if (!inChosen.has(h.chunk_id)) chosen.push(h);
      }
    }
    hits = chosen;
    patch({ hits });
  } catch (e) {
    patch({ loading: false, error: errMsg(e) });
    return;
  }

  if (!hits.length) {
    patch({
      loading: false,
      ai: false,
      text: "Không tìm thấy đoạn nào liên quan trong nguồn của phiên này.",
    });
    return;
  }

  // 2) If AI is active, synthesize a grounded answer; else just show the chunks.
  if (aiActive()) {
    try {
      const topN = intent === "list" ? 14 : 8;
      // Small-to-big: search matched small children, but feed the LLM the larger
      // PARENT window for context. Dedup so the same parent isn't sent twice.
      const seenCtx = new Set<string>();
      const contexts: { text: string; source: string }[] = [];
      for (const h of hits.slice(0, topN)) {
        const body = h.parent_text && h.parent_text.length > 0 ? h.parent_text : h.text;
        const key = `${h.doc_path}|${body.slice(0, 80)}`;
        if (seenCtx.has(key)) continue;
        seenCtx.add(key);
        contexts.push({ text: body, source: `${h.doc_name} · ${h.locator}` });
      }
      // For "list" questions, nudge the model to enumerate completely.
      const framedQuery =
        intent === "list"
          ? `${query}\n\n(Liệt kê đầy đủ tất cả các mục tìm được trong nguồn, mỗi mục một dòng. Chỉ dùng thông tin có trong nguồn.)`
          : query;
      const ans = await ollamaAnswer(framedQuery, get(aiModel), contexts);
      patch({ loading: false, ai: true, text: ans });
    } catch (e) {
      // Ollama failed → fall back to grounded chunks only.
      patch({ loading: false, ai: false, text: "", error: errMsg(e) });
    }
  } else {
    patch({ loading: false, ai: false, text: "" });
  }
}

// DEV-only hook for exercising the chat UI without a Tauri backend.
if (import.meta.env.DEV && typeof window !== "undefined") {
  (window as unknown as { __pdlChat?: unknown }).__pdlChat = { messages, clearChat, searchTarget };
}
