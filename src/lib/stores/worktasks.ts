// Local AI step 3: quick office actions. Each one shows up in the chat as a
// question + an answer that can be saved as Word / Excel (Documents/BIZZTALK).
import { get } from "svelte/store";
import { ollamaSummarizeRequest, workDiff, workExplainChanges, workExtractTable, workDraft } from "../bridge";
import { aiActive, aiModel } from "./settings";
import { activeSessionKind } from "./session";
import { startTask, loadTexts, condense, aiBusy } from "./chat";
import { FULL_BUDGET, noTextReason } from "./docread";
import { roleHint, changeCount, draftTitle, tableToMarkdown, DRAFT_TEMPLATES } from "./work";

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
