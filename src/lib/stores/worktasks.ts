// Local AI step 3: quick office actions. Each one shows up in the chat as a
// question + an answer that can be saved as Word / Excel (Documents/BIZZTALK).
import { get } from "svelte/store";
import { ollamaSummarizeRequest, workDiff, workExplainChanges, workExtractTable, workDraft, studyOutline, studyCards, studyQuiz, audioTranscribe, onTranscribeProgress, type Card, type QuizQ } from "../bridge";
import { aiActive, aiModel } from "./settings";
import { activeSessionKind, activeSessionId, addDroppedPaths } from "./session";
import { addDeck, newCards, cardsToRows, quizletText, quizToMarkdown } from "./study";
import { startTask, loadTexts, condense, aiBusy } from "./chat";
import { FULL_BUDGET, noTextReason, splitParts } from "./docread";
import { roleHint, changeCount, draftTitle, tableToMarkdown, DRAFT_TEMPLATES } from "./work";
import { metaFor, summaryFor, libStyle, library } from "./library";
import { matrixRows, summaryMarkdown } from "../cite";

export interface DocRef {
  path: string;
  name: string;
  kind: string;
}

const stem = (n: string) => n.replace(/\.[^.]{1,5}$/, "");

function errMsg(e: unknown): string {
  return e && typeof e === "object" && "message" in e ? String((e as { message: unknown }).message) : String(e);
}

async function busy<T>(f: () => Promise<T>): Promise<T> {
  aiBusy.set(true);
  try {
    return await f();
  } finally {
    aiBusy.set(false);
  }
}

/** Read the files; returns readable ones + a note listing the unreadable ones. */
async function read(docs: DocRef[]) {
  const texts = await loadTexts(docs);
  const ok = texts.filter((d) => d.text.trim());
  const bad = texts.filter((d) => !d.text.trim());
  return { ok, note: bad.map((d) => noTextReason(d, true)).join("\n") };
}

export function runSummary(docs: DocRef[]): Promise<void> {
  return busy(async () => {
    const patch = startTask(`📝 Tóm tắt: ${docs.map((d) => d.name).join(", ")}`);
    try {
      const { ok, note } = await read(docs);
      if (!ok.length) return patch({ loading: false, ai: false, text: note || "Không đọc được tài liệu." });
      const total = ok.reduce((n, d) => n + d.text.length, 0);
      const share = Math.floor(FULL_BUDGET / ok.length);
      const contexts = [];
      for (const d of ok) contexts.push({ text: total <= FULL_BUDGET ? d.text : await condense(d, share, () => {}), source: d.name });
      const ans = await ollamaSummarizeRequest("Tóm tắt nội dung tài liệu", get(aiModel), contexts, roleHint(get(activeSessionKind)));
      patch({ loading: false, text: ans + (note ? `\n\n— ${note}` : "") });
    } catch (e) {
      patch({ loading: false, error: errMsg(e) });
    }
  });
}

export function runTable(doc: DocRef, request: string): Promise<void> {
  return busy(async () => {
    const patch = startTask(`📊 Trích bảng từ “${doc.name}”${request.trim() ? `: ${request.trim()}` : ""}`);
    try {
      const { ok, note } = await read([doc]);
      if (!ok.length) return patch({ loading: false, ai: false, text: note });
      const t = await workExtractTable(ok[0].text, request, get(aiModel));
      const warn = t.dropped ? `\n\n⚠️ ${t.dropped} ô số đã được để trống vì không tìm thấy con số đó trong tài liệu (tránh số sai).` : "";
      patch({
        loading: false,
        text: `${t.title} — ${t.rows.length - 1} dòng. Kiểm tra lại rồi bấm “Lưu Excel”.${warn}`,
        doc: { type: "xlsx", name: t.title, rows: t.rows },
      });
    } catch (e) {
      patch({ loading: false, error: errMsg(e) });
    }
  });
}

export function runDiff(oldDoc: DocRef, newDoc: DocRef): Promise<void> {
  return busy(async () => {
    const patch = startTask(`🔍 So sánh bản cũ “${oldDoc.name}” với bản mới “${newDoc.name}”`);
    try {
      const { ok, note } = await read([oldDoc, newDoc]);
      if (ok.length < 2) return patch({ loading: false, ai: false, text: note || "Không đọc được một trong hai tài liệu." });
      const changes = await workDiff(ok[0].text, ok[1].text);
      const head = changeCount(changes);
      patch({ loading: !!changes.length && aiActive(), ai: false, text: head, changes });
      let explain = "";
      if (changes.length && aiActive()) {
        try {
          explain = await workExplainChanges(changes.slice(0, 80), oldDoc.name, newDoc.name, get(aiModel));
        } catch {
          /* the exact list is still useful without the explanation */
        }
      }
      const rows = [["STT", "Vị trí", "Loại", "Bản cũ", "Bản mới"], ...changes.map((c, i) => [String(i + 1), c.clause || "—", c.kind === "them" ? "Thêm" : c.kind === "bo" ? "Bỏ" : "Sửa", c.old, c.new])];
      const report = [
        "# SO SÁNH HAI BẢN TÀI LIỆU",
        `Bản cũ: ${oldDoc.name}`,
        `Bản mới: ${newDoc.name}`,
        head,
        explain && "## Nhận xét",
        explain,
        "## Chi tiết thay đổi",
        tableToMarkdown(rows),
      ].filter(Boolean).join("\n\n");
      patch({ loading: false, ai: !!explain, text: explain ? `${head}\n\n${explain}` : head, changes, doc: changes.length ? { type: "docx", name: `So sánh ${stem(oldDoc.name)} và ${stem(newDoc.name)}`, text: report } : undefined });
    } catch (e) {
      patch({ loading: false, error: errMsg(e) });
    }
  });
}

export function runDraft(kind: string, notes: string, docs: DocRef[]): Promise<void> {
  return busy(async () => {
    const label = DRAFT_TEMPLATES.find((t) => t.id === kind)?.label ?? "Văn bản";
    const patch = startTask(`✉️ Soạn ${label.toLowerCase()}${notes.trim() ? `: ${notes.trim().slice(0, 140)}` : ""}`);
    try {
      let context = "";
      let note = "";
      if (docs.length) {
        const r = await read(docs);
        note = r.note;
        const each = Math.floor(10_000 / Math.max(1, r.ok.length));
        context = r.ok.map((d) => `=== ${d.name} ===\n${d.text.slice(0, each)}`).join("\n\n");
      }
      const draft = await workDraft(kind, notes, context, get(aiModel));
      patch({
        loading: false,
        text: draft + (note ? `\n\n— ${note}` : ""),
        doc: { type: "docx", name: draftTitle(draft, label), text: draft },
      });
    } catch (e) {
      patch({ loading: false, error: errMsg(e) });
    }
  });
}

// ---- Step 4: study pack ------------------------------------------------------

/** Material for study tools: all chosen files, split into ≤ 3 parts of ~11k
 *  characters (each part is processed on its own so nothing is skipped). */
async function material(docs: DocRef[]) {
  const { ok, note } = await read(docs);
  const all = ok.map((d) => (ok.length > 1 ? `=== ${d.name} ===\n${d.text}` : d.text)).join("\n\n");
  return { parts: all ? splitParts(all, 11_000, 3) : [], note, title: docs.map((d) => stem(d.name)).join(", ") };
}

export function runOutline(docs: DocRef[]): Promise<void> {
  return busy(async () => {
    const patch = startTask(`🧭 Lập đề cương ôn tập: ${docs.map((d) => d.name).join(", ")}`);
    try {
      const { parts, note, title } = await material(docs);
      if (!parts.length) return patch({ loading: false, ai: false, text: note || "Không đọc được tài liệu." });
      const outs: string[] = [];
      for (const [i, p] of parts.entries()) {
        patch({ progress: parts.length > 1 ? `Đang đọc phần ${i + 1}/${parts.length}…` : undefined });
        const o = await studyOutline(p, title, get(aiModel));
        // Later parts continue the same outline: drop their own title line.
        outs.push(i === 0 ? o : o.replace(/^#\s.*$/m, "").trim());
      }
      const text = outs.join("\n\n");
      patch({ loading: false, progress: undefined, text: text + (note ? `\n\n— ${note}` : ""), doc: { type: "docx", name: `Đề cương ôn tập ${title}`, text } });
    } catch (e) {
      patch({ loading: false, progress: undefined, error: errMsg(e) });
    }
  });
}

/** Flashcards and/or quiz from the material, saved as a deck for review. */
export function runStudy(docs: DocRef[], what: "cards" | "quiz", n: number): Promise<void> {
  return busy(async () => {
    const label = what === "cards" ? `🃏 Tạo ${n} thẻ ghi nhớ` : `✅ Soạn ${n} câu trắc nghiệm`;
    const patch = startTask(`${label}: ${docs.map((d) => d.name).join(", ")}`);
    try {
      const { parts, note, title } = await material(docs);
      if (!parts.length) return patch({ loading: false, ai: false, text: note || "Không đọc được tài liệu." });
      const per = Math.max(3, Math.ceil(n / parts.length));
      const cards: Card[] = [];
      const quiz: QuizQ[] = [];
      for (const [i, p] of parts.entries()) {
        patch({ progress: parts.length > 1 ? `Đang soạn từ phần ${i + 1}/${parts.length}…` : undefined });
        try {
          if (what === "cards") cards.push(...(await studyCards(p, per, get(aiModel))));
          else quiz.push(...(await studyQuiz(p, per, get(aiModel))));
        } catch (e) {
          if (parts.length === 1) throw e;
        }
      }
      if (!cards.length && !quiz.length) throw new Error("Chưa tạo được nội dung ôn tập bám sát tài liệu.");
      const c = cards.slice(0, n);
      const q = quiz.slice(0, n);
      const id = await addDeck({ sessionId: get(activeSessionId) ?? "", title, cards: newCards(c, Date.now()), quiz: q });
      const text = what === "cards"
        ? `Đã tạo ${c.length} thẻ ghi nhớ từ “${title}”. Bấm “Ôn ngay” — thẻ nào nhớ rồi sẽ hẹn ôn lại sau 1, 3, 7, 16 ngày (học ngắt quãng).`
        : `Đã soạn ${q.length} câu trắc nghiệm từ “${title}”. Bấm “Làm bài” để tự kiểm tra, hoặc lưu Word để in (đáp án ở cuối).`;
      patch({
        loading: false,
        progress: undefined,
        text: text + (note ? `\n\n— ${note}` : ""),
        deck: { id, cards: c.length, quiz: q.length },
        doc: what === "cards"
          ? { type: "xlsx", name: `Thẻ ghi nhớ ${title}`, rows: cardsToRows(c), text: quizletText(c) }
          : { type: "docx", name: `Đề trắc nghiệm ${title}`, text: quizToMarkdown(q, title) },
      });
    } catch (e) {
      patch({ loading: false, progress: undefined, error: errMsg(e) });
    }
  });
}

/** Full: recording → timestamped text, saved and added to this workspace. */
export function runTranscribe(audio: { path: string; name: string }, then?: "outline" | "minutes"): Promise<void> {
  return busy(async () => {
    const patch = startTask(`🎙️ Chép lời ghi âm: ${audio.name}`);
    const fmt = (s: number) => `${Math.floor(s / 60)} phút ${Math.round(s % 60)} giây`;
    const t0 = Date.now();
    const un = await onTranscribeProgress(({ done, total }) => {
      const pct = total ? Math.min(99, Math.round((done / total) * 100)) : 0;
      const el = (Date.now() - t0) / 1000;
      const eta = done > 0 && total > done ? ((total - done) * el) / done : 0;
      patch({ progress: `Đang chép lời: ${pct}% (${fmt(done)} / ${fmt(total)})${eta > 20 ? ` — còn khoảng ${Math.ceil(eta / 60)} phút` : ""}` });
    });
    try {
      patch({ progress: "Đang mở mô hình giọng nói…" });
      const r = await audioTranscribe(audio.path);
      await addDroppedPaths([r.path]).catch(() => {});
      const head = `${r.cancelled ? "Đã dừng giữa chừng — " : ""}Chép lời xong ${fmt(r.seconds)} ghi âm. Bản ghi đã lưu và thêm vào không gian này (hỏi đáp, tóm tắt, biên bản dùng được ngay).`;
      patch({ loading: false, progress: undefined, ai: false, text: `${head}\n\n${r.text.slice(0, 3000)}${r.text.length > 3000 ? "\n…" : ""}` });
      const doc = { path: r.path, name: r.path.split(/[\\/]/).pop() ?? "bản ghi.txt", kind: "document" };
      if (then === "outline") await runOutlineInner(doc);
      if (then === "minutes") await runDraft("bien_ban_hop", "Lập biên bản từ bản ghi cuộc họp đính kèm.", [doc]);
    } catch (e) {
      patch({ loading: false, progress: undefined, error: errMsg(e) });
    } finally {
      un();
    }
  });
}

function runOutlineInner(doc: DocRef): Promise<void> {
  // busy() is re-entrant enough: aiBusy just stays true.
  return runOutline([doc]);
}

// ---- Local AI step 5: research pack -------------------------------------------

const todayVN = () => new Date().toLocaleDateString("vi-VN").replace(/\//g, "-");

/** Structured summary per paper (Full), each saved as Word. */
export function runPaperSummary(docs: DocRef[]): Promise<void> {
  return busy(async () => {
    for (const d of docs.slice(0, 6)) {
      const patch = startTask(`🔬 Tóm tắt có cấu trúc: ${d.name}`);
      try {
        patch({ progress: "Đang đọc thông tin bài (tác giả, năm, tạp chí)…" });
        await metaFor(d);
        patch({ progress: "Đang đọc toàn bài và tóm tắt theo mục…" });
        const { entry, note } = await summaryFor(d);
        const md = summaryMarkdown(entry.meta, entry.summary!, get(libStyle));
        patch({ loading: false, progress: undefined, text: md + (note ? `\n\n— ${note}` : ""), refs: true, doc: { type: "docx", name: `Tóm tắt ${stem(d.name)}`, text: md } });
      } catch (e) {
        patch({ loading: false, progress: undefined, error: errMsg(e) });
      }
    }
  });
}

/** Literature review table → Excel. Lite: details only; Full: + summary columns. */
export function runMatrix(docs: DocRef[]): Promise<void> {
  return busy(async () => {
    const patch = startTask(`📑 Bảng tổng quan tài liệu: ${docs.length} tài liệu`);
    try {
      const items = [];
      const notes: string[] = [];
      for (const [i, d] of docs.entries()) {
        patch({ progress: `Đang đọc tài liệu ${i + 1}/${docs.length}: ${d.name}…` });
        try {
          if (aiActive()) {
            const { entry } = await summaryFor(d);
            items.push({ meta: entry.meta, summary: entry.summary, name: d.name });
          } else {
            items.push({ meta: (await metaFor(d)).meta, summary: null, name: d.name });
          }
        } catch (e) {
          const m = get(library)[d.path]?.meta;
          if (m) items.push({ meta: m, summary: null, name: d.name });
          notes.push(`${d.name}: ${errMsg(e)}`);
        }
      }
      if (!items.length) throw new Error(notes.join("\n") || "Không đọc được tài liệu nào.");
      const rows = matrixRows(items);
      const text = `Bảng tổng quan ${items.length} tài liệu${aiActive() ? " (mục tiêu, phương pháp, dữ liệu, kết quả, hạn chế — mỗi ý đều đối chiếu với bài gốc, có số trang)" : " (tác giả, năm, tên, nơi công bố — bật AI để điền thêm mục tiêu, phương pháp, kết quả…)"}. Lưu Excel để lọc, sắp xếp khi viết phần tổng quan.`;
      patch({ loading: false, progress: undefined, ai: aiActive(), text: text + (notes.length ? `\n\n— Chưa đọc được: ${notes.join("; ")}` : ""), refs: true, doc: { type: "xlsx", name: `Bảng tổng quan tài liệu ${todayVN()}`, rows } });
    } catch (e) {
      patch({ loading: false, progress: undefined, error: errMsg(e) });
    }
  });
}
