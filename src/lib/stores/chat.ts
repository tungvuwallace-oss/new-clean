import { writable, get } from "svelte/store";
import { track } from "./telemetry";
import { countBucket, msBucket } from "../telemetry-core";
import { load, type Store } from "@tauri-apps/plugin-store";
import { visionRead } from "../bridge";
import { search, ollamaAnswer, ollamaRewrite, compareFiles, summarySearch, queryFacts, extractText, ollamaSummarize, ollamaSummarizeRequest, ocrStatus, type SearchHit, type FactHit, type Change } from "../bridge";
import { aiActive, aiModel, visionModel } from "./settings";
import { sessionDocuments, sessionSources, activeSessionKind } from "./session";
import { roleHint } from "./work";
import { blocksToText, splitParts, isSummaryRequest, isFollowUp, historyText, noTextReason, FULL_BUDGET, profileContext, type DocText } from "./docread";
import { summarizeDocuments, profilesFor } from "./summaries";
import { citeHints, ensureMetas } from "./library";
import { cloudOn, cloudAsk, cloudCfg, ConsentDeclined } from "./cloud";

/** Step 6: local model, or — when the user turned on advanced mode — their own
 *  cloud model after a consent dialog. */
async function answerAI(query: string, contexts: { text: string; source: string }[], history: string, summarize = false): Promise<string> {
  if (cloudOn()) return await cloudAsk(query, contexts, history, summarize);
  return summarize ? await ollamaSummarizeRequest(query, get(aiModel), contexts, history) : await ollamaAnswer(query, get(aiModel), contexts, history);
}
const aiOrCloud = () => aiActive() || cloudOn();
/** Label for answers made by the cloud model ("" = local). */
const cloudTag = () => (cloudOn() ? get(cloudCfg).host : "");

export interface ChatMessage {
  id: number;
  role: "user" | "assistant";
  text: string;
  hits: SearchHit[];
  ai: boolean; // answer was AI-synthesized
  loading: boolean;
  error: string | null;
  /** Step 3: a result that can be saved as Word / Excel. */
  doc?: { type: "docx" | "xlsx"; name: string; rows?: string[][]; text?: string };
  /** Step 3: exact differences between two versions. */
  changes?: Change[];
  /** Step 4: a flashcard deck / quiz saved for this workspace. */
  deck?: { id: string; cards: number; quiz: number };
  /** Step 4: live progress text for long jobs (transcription). */
  progress?: string;
  /** Step 6: answered by the user's own cloud model (its host). */
  cloud?: string;
  /** Step 5: result of a library task — show "Sửa thông tin trích dẫn". */
  refs?: boolean;
}

export const messages = writable<ChatMessage[]>([]);

/** True while a chat/LLM request is in flight. The background indexer pauses
 *  while this is set so it never competes with an active answer for RAM. */
export const aiBusy = writable<boolean>(false);

// Chat is per-session: each session keeps its own conversation so switching
// sessions never shows another session's messages.
// Saved to chats.json so a conversation is still there after the app restarts.
const chatBySession = new Map<string, ChatMessage[]>();
let mid = 0;
let currentChatSession: string | null = null;
let chatStore: Store | null = null;
/** Keep the newest messages per conversation (older ones are dropped from the file). */
export const MAX_SAVED_MESSAGES = 200;

/** What is written to disk: finished messages only, without the big parent passages. */
export function savable(list: ChatMessage[]): ChatMessage[] {
  return list
    .filter((m) => !m.loading && !m.text.startsWith("__"))
    .slice(-MAX_SAVED_MESSAGES)
    .map((m) => ({ ...m, progress: undefined, hits: m.hits.map((h) => ({ ...h, parent_text: "" })) }));
}

const chatsReady: Promise<void> = (async () => {
  try {
    chatStore = await load("chats.json", { autoSave: false });
    const saved = (await chatStore.get<Record<string, ChatMessage[]>>("bySession")) ?? {};
    for (const [k, v] of Object.entries(saved)) if (!chatBySession.has(k)) chatBySession.set(k, v);
    mid = Math.max(mid, ...Object.values(saved).flat().map((m) => m.id));
    // The visible conversation may have been opened before the file finished loading.
    if (currentChatSession && get(messages).length === 0) messages.set(chatBySession.get(currentChatSession) ?? []);
  } catch {
    chatStore = null; // dev / no store: memory only
  }
})();

let saveTimer: ReturnType<typeof setTimeout> | null = null;
function scheduleSave(): void {
  if (saveTimer) clearTimeout(saveTimer);
  saveTimer = setTimeout(() => void saveChats(), 800);
}
async function saveChats(): Promise<void> {
  await chatsReady;
  if (!chatStore) return;
  if (currentChatSession !== null) chatBySession.set(currentChatSession, get(messages));
  const out: Record<string, ChatMessage[]> = {};
  for (const [k, v] of chatBySession) {
    const keep = savable(v);
    if (keep.length) out[k] = keep;
  }
  try {
    await chatStore.set("bySession", out);
    await chatStore.save();
  } catch {
    /* ignore */
  }
}
// Save after every finished change (not while an answer is still being written).
messages.subscribe((list) => {
  if (currentChatSession !== null && !list.some((m) => m.loading)) scheduleSave();
});

/** Switch the visible chat to a session's own history (saving the previous one).
 *  Called when the active session changes. */
export function loadSessionChat(sessionId: string): void {
  if (currentChatSession !== null && currentChatSession !== sessionId) {
    chatBySession.set(currentChatSession, get(messages));
  }
  currentChatSession = sessionId;
  messages.set(chatBySession.get(sessionId) ?? []);
}

/** A deleted conversation also loses its saved messages. */
export function forgetSessionChat(sessionId: string): void {
  chatBySession.delete(sessionId);
  if (currentChatSession === sessionId) {
    currentChatSession = null;
    messages.set([]);
  }
  void saveChats();
}

/** Where the preview pane should jump when a source is clicked. */
export const searchTarget = writable<{
  path: string;
  locator: string;
  text: string;
  page: number | null;
} | null>(null);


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

/** Step 3: add a user line + a pending answer; returns a patcher for the answer. */
export function startTask(userText: string): (p: Partial<ChatMessage>) => void {
  const botId = ++mid;
  messages.update((m) => [
    ...m,
    { id: ++mid, role: "user", text: userText, hits: [], ai: false, loading: false, error: null },
    { id: botId, role: "assistant", text: "__task__", hits: [], ai: true, loading: true, error: null },
  ]);
  return (p) =>
    messages.update((m) =>
      m.map((x) => {
        if (x.id !== botId) return x;
        const y = { ...x, ...p };
        // A finished task never shows its placeholder (an error must show as an error).
        if (!y.loading && y.text === "__task__") y.text = "";
        if (p.error) y.ai = false;
        return y;
      }),
    );
}

// Extracted text per source, for whole-document answers (cleared on restart).
const textCache = new Map<string, DocText>();

export async function loadTexts(sources: { path: string; name: string; kind: string }[], onEach?: (i: number) => void): Promise<DocText[]> {
  const out: DocText[] = [];
  for (const [i, s] of sources.entries()) {
    let d = textCache.get(s.path);
    if (!d) {
      try {
        const ex = await extractText(s.path);
        d = { path: s.path, name: s.name, kind: s.kind, text: ex.ok ? blocksToText(ex.blocks) : "", error: ex.ok ? null : ex.error };
      } catch (e) {
        d = { path: s.path, name: s.name, kind: s.kind, text: "", error: errMsg(e) };
      }
      // Step 6: photo / scan that OCR could not read → let a vision model read it.
      const scanLike = s.kind === "image" || /\.(pdf|heic|heif|jpe?g|png|webp)$/i.test(s.path);
      const vm = visionModel();
      if (scanLike && d.text.trim().length < 20 && vm && aiActive()) {
        try {
          const blocks = await visionRead(s.path, vm);
          d = { ...d, text: blocksToText(blocks), error: null };
        } catch (e) {
          d = { ...d, error: d.error ?? errMsg(e) };
        }
      }
      // Only cache successes: an image may become readable once OCR is installed.
      if (d.text) textCache.set(s.path, d);
    }
    out.push(d);
    onEach?.(i + 1);
  }
  return out;
}

/** Long document → part summaries (map step), so the final answer sees all of it. */
export async function condense(d: DocText, budget: number, onPart: () => void): Promise<string> {
  if (d.text.length <= budget) return d.text;
  // No local model (advanced mode only): send the beginning rather than nothing.
  if (!aiActive()) return d.text.slice(0, budget);
  const parts = splitParts(d.text);
  const sums: string[] = [];
  for (const p of parts) {
    try {
      sums.push((await ollamaSummarize(p, get(aiModel))).trim());
    } catch {
      /* skip a failed part */
    }
    onPart();
  }
  return sums.filter(Boolean).map((s, i) => `(Phần ${i + 1}/${parts.length}) ${s}`).join("\n\n");
}

export async function sendMessage(q: string): Promise<void> {
  const query = q.trim();
  if (!query) return;
  aiBusy.set(true);
  const t0 = Date.now();
  try {
    await sendMessageInner(query);
  } finally {
    aiBusy.set(false);
    // Opt-in statistics: how asking went — never the question or the answer.
    const last = get(messages).at(-1);
    track("ask", { mode: last?.cloud ? "cloud" : last?.ai ? "local_ai" : "search", ok: !last?.error, sources: countBucket(last?.hits.length ?? 0) });
    track("timing", { what: "ask", ms: msBucket(Date.now() - t0) });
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
  // Recent conversation (excluding this question and its pending answer).
  const prior = get(messages).filter((m) => m.id !== botId && !m.loading);
  const role = roleHint(get(activeSessionKind));
  const history = [role, historyText(prior.slice(0, -1))].filter(Boolean).join("\n");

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

  // WHOLE-DOCUMENT path (AI on): small sources are read in full; "tóm tắt"
  // requests read everything (long docs via part summaries). Images without
  // readable text are explained instead of "nothing found".
  const sources = get(sessionSources);
  if (aiOrCloud() && sources.length && intent !== "fact" && !(intent === "compare" && get(sessionDocuments).length >= 2)) {
    patch({ text: `__overview_progress__:0:${sources.length}` });
    const texts = await loadTexts(sources, (i) => patch({ text: `__overview_progress__:${i}:${sources.length}` }));
    const readable = texts.filter((d) => d.text.trim().length > 0);
    const unreadable = texts.filter((d) => !d.text.trim());
    const ocrReady = unreadable.some((d) => d.kind === "image") ? (await ocrStatus())[2] : true;
    const note = unreadable.length ? "\n\n— " + unreadable.map((d) => noTextReason(d, ocrReady)).join("\n— ") : "";
    if (!readable.length) {
      patch({ loading: false, ai: false, text: unreadable.map((d) => noTextReason(d, ocrReady)).join("\n\n") });
      return;
    }
    const total = readable.reduce((n, d) => n + d.text.length, 0);
    const wantsSummary = isSummaryRequest(query) || (intent === "overview" && total <= FULL_BUDGET);
    if (wantsSummary || total <= FULL_BUDGET) {
      try {
        let contexts: { text: string; source: string }[];
        if (total <= FULL_BUDGET) {
          contexts = readable.map((d) => ({ text: d.text, source: d.name }));
        } else {
          const share = Math.floor(FULL_BUDGET / readable.length);
          let done = 0;
          const steps = readable.reduce((n, d) => n + (d.text.length > share ? Math.min(8, Math.ceil(d.text.length / 6000)) : 0), 0);
          contexts = [];
          const profs = await profilesFor(readable.map((d) => d.path)).catch(() => new Map());
          for (const d of readable) {
            const pf = profs.get(d.path);
            if (pf) contexts.push({ text: profileContext(d.name, pf), source: `${d.name} · hồ sơ` });
          }
          for (const d of readable) {
            const body = await condense(d, share, () => patch({ text: `__overview_progress__:${++done}:${Math.max(steps, done)}` }));
            contexts.push({ text: body, source: d.name });
          }
        }
        if (get(activeSessionKind) === "luan_an") await ensureMetas(readable);
        const cite = get(activeSessionKind) === "luan_an" ? citeHints(readable) : "";
        if (cite) contexts.unshift({ text: cite, source: "cách trích dẫn" });
        const ans = await answerAI(query, contexts, history, wantsSummary);
        patch({ loading: false, ai: true, text: ans + note, hits: [], cloud: cloudTag() });
        return;
      } catch (e) {
        patch({ loading: false, ai: false, text: "", error: errMsg(e) });
        return;
      }
    }
    // Too long to read whole and not a summary → retrieval below.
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
          const ans = await answerAI(query, contexts, history);
          patch({ loading: false, ai: true, text: ans, hits: [], cloud: cloudTag() });
          return;
        }
      } catch (e) {
        // Declined → stop here; retrieval would only ask the same question again.
        if (e instanceof ConsentDeclined) {
          patch({ loading: false, ai: false, text: "", error: errMsg(e) });
          return;
        }
        /* otherwise fall through to normal retrieval */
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
    // Follow-ups ("còn điều 5?") are searched together with the previous question.
    const lastUser = [...prior].reverse().find((m) => m.role === "user" && m.text !== query);
    let queries = isFollowUp(query) && lastUser ? [`${lastUser.text} ${query}`, query] : [query];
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
      text:
        "Không tìm thấy đoạn nào liên quan trong nguồn của phiên này." +
        (get(sessionSources).some((f) => f.kind === "image")
          ? " Ảnh trong phiên chỉ đọc được qua chữ có trong ảnh (cần OCR) — bật AI để app đọc trực tiếp và báo rõ ảnh nào chưa đọc được."
          : ""),
    });
    return;
  }

  // 2) If AI is active, synthesize a grounded answer; else just show the chunks.
  if (aiOrCloud()) {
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
      // Step 2: each source file's profile goes first, as a map of the file
      // (what it is, parties, amounts) so snippets are read in context.
      const docPaths = [...new Set(hits.slice(0, topN).map((h) => h.doc_path))];
      const profs = await profilesFor(docPaths).catch(() => new Map());
      for (const pth of docPaths.reverse()) {
        const pf = profs.get(pth);
        const nm = hits.find((h) => h.doc_path === pth)?.doc_name ?? pth;
        if (pf) contexts.unshift({ text: profileContext(nm, pf), source: `${nm} · hồ sơ` });
      }
      // Step 5: research workspaces cite each source as (Tác giả, năm, tr. n).
      if (get(activeSessionKind) === "luan_an") {
        await ensureMetas(docPaths.map((pth) => ({ path: pth, name: hits.find((h) => h.doc_path === pth)?.doc_name ?? pth, kind: "document" })));
        const cite = citeHints(docPaths.map((pth) => ({ path: pth, name: hits.find((h) => h.doc_path === pth)?.doc_name ?? pth })));
        if (cite) contexts.unshift({ text: cite, source: "cách trích dẫn" });
      }
      // For "list" questions, nudge the model to enumerate completely.
      const framedQuery =
        intent === "list"
          ? `${query}\n\n(Liệt kê đầy đủ tất cả các mục tìm được trong nguồn, mỗi mục một dòng. Chỉ dùng thông tin có trong nguồn.)`
          : query;
      const ans = await answerAI(framedQuery, contexts, history);
      patch({ loading: false, ai: true, text: ans, cloud: cloudTag() });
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
