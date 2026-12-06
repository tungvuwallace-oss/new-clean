<script lang="ts">
  import { track, level as tLevel } from "../stores/telemetry";
  import { tick, onMount } from "svelte";
  import { get } from "svelte/store";
  import { selectedPath, previewFile, activeSessionId, sessionDocuments, session, totalFiles, activeSessionKind, setSessionKind } from "../stores/session";
  import { WS_KINDS } from "../stores/work";
  import { workExportDocx, workExportXlsx, openFilePath, revealInFileManager } from "../bridge";
  import type { ChatMessage } from "../stores/chat";
  import QuickActions from "./QuickActions.svelte";
  import StudyPanel from "./StudyPanel.svelte";
  import { studyOpen, loadDecks } from "../stores/study";
  import LibraryPanel from "./LibraryPanel.svelte";
  import ConsentDialog from "./ConsentDialog.svelte";
  import { cloudCfg, cloudMode, loadCloud } from "../stores/cloud";
  import { libraryOpen, loadLibrary } from "../stores/library";
  import { rec, pauseRec, stopRec, fmtClock } from "../stores/recording";
  import { messages, sendMessage, clearChat, loadSessionChat, runCompare, searchTarget } from "../stores/chat";
  import { ollama, aiEnabled, aiModel } from "../stores/settings";
  import { ollamaSuggest, type SearchHit } from "../bridge";
  import { addNote } from "../stores/notes";
  import { t, tr } from "../i18n";
  import KindIcon from "./KindIcon.svelte";

  let input = $state("");
  let scroller = $state<HTMLElement | null>(null);
  let comparing = $state(false);
  let showQA = $state(false);
  let qaStart = $state<"ghi_am" | null>(null);
  // Step 3: saved files / edited drafts, per message id.
  let saved = $state<Record<number, string>>({});
  let saveErr = $state<Record<number, string>>({});
  let edits = $state<Record<number, string>>({});
  let editing = $state<Record<number, boolean>>({});

  async function saveDoc(m: ChatMessage) {
    if (!m.doc) return;
    try {
      const p = m.doc.type === "xlsx"
        ? await workExportXlsx(m.doc.name, m.doc.rows ?? [])
        : await workExportDocx(m.doc.name, edits[m.id] ?? m.doc.text ?? m.text);
      saved = { ...saved, [m.id]: p };
      saveErr = { ...saveErr, [m.id]: "" };
    } catch (e) {
      saveErr = { ...saveErr, [m.id]: String(e) };
    }
  }
  void loadDecks();
  void loadLibrary();
  void loadCloud();
  let copied = $state<number | null>(null);
  function copyQuizlet(m: ChatMessage) {
    void navigator.clipboard?.writeText(m.doc?.text ?? "").then(() => (copied = m.id)).catch(() => {});
  }
  function copyText(m: ChatMessage) {
    void navigator.clipboard?.writeText(plainDraft(edits[m.id] ?? m.doc?.text ?? m.text)).catch(() => {});
  }
  /** Draft without Markdown marks, as it will look in Word. */
  const plainDraft = (x: string) => x.replace(/^#{1,3}\s+/gm, "").replace(/\*\*/g, "").replace(/\*([^*\n]+)\*/g, "$1");
  const KIND_LABEL: Record<string, string> = { sua: "Sửa", them: "Thêm", bo: "Bỏ" };
  let cmpSel = $state<string[]>([]);

  function toggleCmp(path: string) {
    cmpSel = cmpSel.includes(path) ? cmpSel.filter((p) => p !== path) : [...cmpSel, path];
  }
  function runComparison() {
    const docs = $sessionDocuments.filter((d) => cmpSel.includes(d.path)).map((d) => ({ path: d.path, name: d.name }));
    if (docs.length < 2) return;
    comparing = false;
    cmpSel = [];
    void runCompare(docs);
  }

  const hasMsgs = $derived($messages.length > 0);
  const aiOn = $derived($aiEnabled && $ollama.running);
  const hasSources = $derived(totalFiles($session) > 0);

  function submit() {
    const q = input.trim();
    if (!q) return;
    input = "";
    void sendMessage(q);
  }
  function useExample(q: string) {
    input = q;
    submit();
  }
  function openSource(hit: SearchHit) {
    selectedPath.set(hit.doc_path);
    previewFile.set({
      path: hit.doc_path,
      name: hit.doc_name,
      ext: hit.doc_name.includes(".") ? hit.doc_name.split(".").pop()!.toLowerCase() : "",
      kind: "document",
      size: 0,
      modified: null,
    });
    searchTarget.set({
      path: hit.doc_path,
      locator: hit.locator,
      text: hit.text,
      page: hit.page,
    });
  }

  // A grounded-generative answer that punts ("không tìm thấy") while sources
  // exist is confusing — treat it as low-confidence and foreground the sources.
  function weakAnswer(text: string, m?: ChatMessage): boolean {
    if (m && (m.doc || m.changes)) return false;
    return /kh[ôo]ng t[ìi]m th[ấa]y/i.test(text);
  }

  // Load this session's own chat when the active session changes (per-session
  // history — never shows another session's messages).
  let lastSession: string | null = null;
  $effect(() => {
    const id = $activeSessionId;
    if (id && id !== lastSession) {
      loadSessionChat(id);
      input = "";
    }
    lastSession = id;
  });

  // Autoscroll to newest message.
  $effect(() => {
    void $messages;
    if (scroller) tick().then(() => scroller && (scroller.scrollTop = scroller.scrollHeight));
  });

  const examples = $state([tr("ws.ex1"), tr("ws.ex2")]);

  // AI-suggested starter questions from THIS session's file names.
  let suggestFor = "";
  $effect(() => {
    const docs = $sessionDocuments;
    const on = $aiEnabled && $ollama.running;
    if (!on || docs.length < 1) return;
    const key = docs.map((d) => d.path).join("|");
    if (key === suggestFor) return; // already suggested for this set
    suggestFor = key;
    const names = [...new Set(docs.map((d) => d.name))].slice(0, 20).join("\n");
    ollamaSuggest(names, get(aiModel))
      .then((s) => {
        if (s.length) examples.splice(0, examples.length, ...s.slice(0, 3));
      })
      .catch(() => {});
  });

  // 👍/👎 on AI answers (only with "Chi tiết" statistics): which kind of answer helps.
  let voted = $state<Record<number, boolean>>({});
  function vote(m: { id: number; cloud?: string; doc?: unknown; hits: unknown[] }, good: boolean) {
    voted[m.id] = true;
    track("ai_feedback", { good, mode: m.cloud ? "cloud" : "local", kind: m.doc ? "draft" : "answer", sources: m.hits.length });
  }
</script>

<section class="chat">
  {#snippet sourceList(hits: SearchHit[], limit: number)}
    <div class="sources">
      {#each hits.slice(0, limit) as hit (hit.chunk_id)}
        <button
          class="src"
          class:active={$selectedPath === hit.doc_path}
          title={hit.text}
          onclick={() => openSource(hit)}
        >
          <span class="src-ic"><KindIcon kind="document" size={12} /></span>
          <span class="src-name">{hit.doc_name}</span>
          <span class="src-loc">{hit.locator}</span>
        </button>
      {/each}
    </div>
  {/snippet}

  {#snippet taskResult(m: ChatMessage)}
    {#if m.changes?.length}
      <details class="changes" open={m.changes.length <= 12}>
        <summary>Xem {m.changes.length} thay đổi chi tiết</summary>
        <ol>
          {#each m.changes.slice(0, 60) as c, i (i)}
            <li class="chg {c.kind}">
              <span class="chg-k">{KIND_LABEL[c.kind]}{c.clause ? ` · ${c.clause}` : ""}</span>
              {#if c.old}<span class="chg-old">{c.old}</span>{/if}
              {#if c.new}<span class="chg-new">{c.new}</span>{/if}
            </li>
          {/each}
        </ol>
        {#if m.changes.length > 60}<p class="thinking">… và {m.changes.length - 60} thay đổi nữa (có đủ trong file Word).</p>{/if}
      </details>
    {/if}
    {#if m.doc?.rows}
      <div class="tbl-wrap">
        <table class="tbl">
          <thead><tr>{#each m.doc.rows[0] as h, i (i)}<th>{h}</th>{/each}</tr></thead>
          <tbody>
            {#each m.doc.rows.slice(1, 41) as r, ri (ri)}<tr>{#each r as c, ci (ci)}<td>{c}</td>{/each}</tr>{/each}
          </tbody>
        </table>
      </div>
      {#if m.doc.rows.length > 41}<p class="thinking">Hiện 40 dòng đầu — file Excel có đủ {m.doc.rows.length - 1} dòng.</p>{/if}
    {/if}
    {#if m.refs && !m.loading}
      <div class="doc-actions">
        <button class="doc-btn" onclick={() => libraryOpen.set(true)}>📚 Sửa thông tin trích dẫn / đổi kiểu APA, IEEE…</button>
      </div>
    {/if}
    {#if m.deck && !m.loading}
      <div class="doc-actions">
        {#if m.deck.cards}<button class="doc-btn primary big" onclick={() => studyOpen.set({ deckId: m.deck!.id, mode: "cards" })}>🃏 Ôn ngay ({m.deck.cards} thẻ)</button>{/if}
        {#if m.deck.quiz}<button class="doc-btn primary big" onclick={() => studyOpen.set({ deckId: m.deck!.id, mode: "quiz" })}>✅ Làm bài ({m.deck.quiz} câu)</button>{/if}
      </div>
    {/if}
    {#if m.doc && !m.loading}
      {#if m.doc.type === "docx" && !m.changes && editing[m.id]}
        <p class="thinking">Dòng bắt đầu bằng “#” là tên văn bản (in đậm, căn giữa), “##” là đề mục, “- ” là gạch đầu dòng.</p>
        <textarea class="edit" rows="14" bind:value={edits[m.id]}></textarea>
      {/if}
      <div class="doc-actions">
        <button class="doc-btn primary" onclick={() => saveDoc(m)}>{m.doc.type === "xlsx" ? "💾 Lưu Excel" : "💾 Lưu Word"}</button>
        {#if m.doc.type === "xlsx" && m.doc.text}
          <button class="doc-btn" onclick={() => copyQuizlet(m)}>📋 {copied === m.id ? "Đã chép — dán vào Quizlet/Anki" : "Sao chép cho Quizlet"}</button>
        {/if}
        {#if m.doc.type === "docx" && !m.changes}
          <button class="doc-btn" onclick={() => { if (edits[m.id] === undefined) edits[m.id] = m.doc?.text ?? m.text; editing = { ...editing, [m.id]: !editing[m.id] }; }}>✏️ {editing[m.id] ? "Xong" : "Sửa trước khi lưu"}</button>
          <button class="doc-btn" onclick={() => copyText(m)}>📋 Sao chép</button>
        {/if}
      </div>
      {#if saved[m.id]}
        <div class="saved">
          <span>Đã lưu: <span class="mono">{saved[m.id]}</span></span>
          <button class="doc-btn" onclick={() => openFilePath(saved[m.id])}>Mở file</button>
          <button class="doc-btn" onclick={() => revealInFileManager(saved[m.id])}>Mở thư mục</button>
        </div>
      {/if}
      {#if saveErr[m.id]}<p class="err">Không lưu được: {saveErr[m.id]}</p>{/if}
    {/if}
  {/snippet}

  <div class="stream" bind:this={scroller}>
    {#if !hasSources}
      <div class="onboard">
        <span class="ob-glyph" aria-hidden="true">
          <svg viewBox="0 0 48 48" width="52" height="52"><path d="M13 5.5h14l8 8v29a1.5 1.5 0 0 1-1.5 1.5h-20A1.5 1.5 0 0 1 12 42.5v-35A1.5 1.5 0 0 1 13.5 6z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/><path d="M27 5.5V13a1 1 0 0 0 1 1h7" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/><path d="M18 27h12M18 33h8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" opacity="0.6"/></svg>
        </span>
        <h1>{$t("ws.onboard.title")}</h1>
        <p class="sub">
          {$t("ws.onboard.sub")}
        </p>
      </div>
    {:else if !hasMsgs}
      <div class="hero">
        <p class="eyebrow">{$t("ws.eyebrow")}</p>
        <h1>{$t("ws.title")}</h1>
        <p class="sub">
          {aiOn ? $t("ws.sub.ai") : $t("ws.sub.noai")}
        </p>
        <div class="kinds" role="radiogroup" aria-label="Không gian này dùng cho">
          <span class="kinds-lbl">Không gian này dùng cho:</span>
          {#each WS_KINDS as k (k.id)}
            <button class="kind" class:on={$activeSessionKind === k.id} role="radio" aria-checked={$activeSessionKind === k.id} title={k.hint} onclick={() => setSessionKind(k.id)}>
              <span aria-hidden="true">{k.icon}</span> {k.label}
            </button>
          {/each}
        </div>
        <button class="qa-open" onclick={() => (showQA = true)}>⚡ Việc nhanh: tóm tắt, trích bảng, so sánh, soạn văn bản…</button>
        <div class="examples">
          {#each examples as ex (ex)}
            <button class="ex" onclick={() => useExample(ex)}>{ex}</button>
          {/each}
        </div>
      </div>
    {:else}
      <div class="msgs">
        {#each $messages as m (m.id)}
          {#if m.role === "user"}
            <div class="turn user"><div class="bubble">{m.text}</div></div>
          {:else}
            <div class="turn bot">
              {#if m.loading}
                {#if m.changes}
                  <p class="answer plain">{m.text}</p>
                  {@render taskResult(m)}
                  <p class="thinking">AI đang giải thích các thay đổi…</p>
                {:else if m.progress}
                  <p class="thinking">{m.progress}</p>
                {:else if m.text === "__task__"}
                  <p class="thinking">Đang xử lý — máy đang đọc tài liệu và viết, có thể mất 1–2 phút…</p>
                {:else if m.text.startsWith("__overview_progress__")}
                  <p class="thinking">{$t("ws.thinking.reading", { done: m.text.split(":")[1] ?? "0", total: m.text.split(":")[2] ?? "0" })}</p>
                {:else}
                  <p class="thinking">{m.hits.length ? $t("ws.thinking.synth") : $t("ws.thinking.search")}</p>
                {/if}
              {:else if m.ai && m.text && !weakAnswer(m.text, m)}
                <!-- confident AI answer -->
                {#if m.doc?.type === "docx" && !m.changes}
                  <div class="ai-tag">Bản nháp do AI soạn — đọc lại và điền chỗ […] trước khi dùng</div>
                  {#if !editing[m.id]}<p class="answer">{plainDraft(edits[m.id] ?? m.text)}</p>{/if}
                {:else}
                  <div class="ai-tag" class:cloud={!!m.cloud}>{m.cloud ? `Trả lời bằng AI nâng cao (${m.cloud}) · đã gửi lên mạng theo đồng ý của bạn` : m.doc || m.changes ? "Kết quả do AI xử lý — kiểm tra lại trước khi dùng" : $t("ws.answerTag")}</div>
                  <p class="answer">{m.text}</p>
                {/if}
                {#if m.hits.length}
                  <div class="src-head">{$t("ws.sources")}</div>
                  {@render sourceList(m.hits, 4)}
                {/if}
                {#if $tLevel === "detailed"}
                  <div class="fb" aria-label="Câu trả lời này có giúp được bạn không?">
                    {#if voted[m.id]}
                      <span class="fb-thanks">Cảm ơn bạn đã đánh giá!</span>
                    {:else}
                      <span>Câu trả lời có đúng ý không?</span>
                      <button onclick={() => vote(m, true)} aria-label="Đúng ý">👍</button>
                      <button onclick={() => vote(m, false)} aria-label="Chưa đúng ý">👎</button>
                    {/if}
                  </div>
                {/if}
              {:else if m.ai && weakAnswer(m.text, m)}
                <!-- AI judged there is no answer in the sources: honor that -->
                <p class="answer plain">{$t("ws.noAnswer")}</p>
                {#if m.hits.length}
                  <details class="nearest">
                    <summary>{$t("ws.nearest", { n: Math.min(m.hits.length, 3) })}</summary>
                    {@render sourceList(m.hits, 3)}
                  </details>
                {/if}
              {:else if m.error}
                {#if m.error.startsWith("Bạn đã chọn không gửi")}
                  <p class="lead">Đã không gửi — câu hỏi và tài liệu vẫn ở trên máy. Các đoạn liên quan nhất trong nguồn:</p>
                {:else}
                  <p class="err">{$t("ws.aiError", { err: m.error ?? "" })}</p>
                {/if}
                {@render sourceList(m.hits, 5)}
              {:else if m.text}
                <p class="answer plain">{m.text}</p>
              {:else}
                <!-- search-only mode: the passages ARE the answer -->
                <p class="lead">{$t("ws.searchLead")}</p>
                {@render sourceList(m.hits, 5)}
              {/if}
              {#if !m.loading && (m.changes?.length || m.doc)}
                {@render taskResult(m)}
              {/if}
              {#if !m.loading && m.text && !weakAnswer(m.text, m) && !m.doc}
                <button class="savenote" title={$t("ws.saveNote")} onclick={() => addNote(m.text)}>
                  <svg viewBox="0 0 24 24" width="13" height="13" aria-hidden="true"><path d="M5 4h11l3 3v13a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/><path d="M8 10h8M8 14h6" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>
                  {$t("ws.saveNote")}
                </button>
              {/if}
            </div>
          {/if}
        {/each}
      </div>
    {/if}
  </div>

  {#if hasSources}
  <div class="composer">
    {#if $rec.on}
      <div class="recbar">
        <span class="recdot" class:paused={$rec.paused}></span>
        <span>{$rec.paused ? "Tạm dừng" : "Đang ghi âm"} “{$rec.name}” · <b>{fmtClock($rec.secs)}</b></span>
        <button class="doc-btn" onclick={() => pauseRec(!$rec.paused)}>{$rec.paused ? "▶ Ghi tiếp" : "⏸ Tạm dừng"}</button>
        <button class="doc-btn stop" onclick={async () => { await stopRec(); showQA = false; qaStart = "ghi_am"; setTimeout(() => (showQA = true)); }}>⏹ Dừng và lưu</button>
      </div>
    {/if}
    {#if showQA}
      <QuickActions {aiOn} start={qaStart} onClose={() => { showQA = false; qaStart = null; }} />
    {/if}
    {#if comparing}
      <div class="cmp">
        <div class="cmp-head">
          <span>{$t("ws.cmp.pick", { n: cmpSel.length })}</span>
          <button class="cmp-x" onclick={() => { comparing = false; cmpSel = []; }}>{$t("ws.cmp.cancel")}</button>
        </div>
        <div class="cmp-list">
          {#each $sessionDocuments as d (d.path)}
            <label class="cmp-item">
              <input type="checkbox" checked={cmpSel.includes(d.path)} onchange={() => toggleCmp(d.path)} disabled={!cmpSel.includes(d.path) && cmpSel.length >= 4} />
              <span class="cmp-name">{d.name}</span>
            </label>
          {/each}
          {#if $sessionDocuments.length === 0}
            <p class="cmp-empty">{$t("ws.cmp.empty")}</p>
          {/if}
        </div>
        <button class="cmp-run" onclick={runComparison} disabled={cmpSel.length < 2}>{$t("ws.cmp.run", { n: cmpSel.length })}</button>
      </div>
    {/if}
    <div class="field">
      <input
        class="input"
        type="text"
        placeholder={$t("ws.placeholder")}
        bind:value={input}
        onkeydown={(e) => e.key === "Enter" && submit()}
      />
      <button class="send" onclick={submit} disabled={!input.trim()} aria-label="Gửi">
        <svg viewBox="0 0 24 24" width="18" height="18"><path d="M5 12h12M12 6l6 6-6 6" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" /></svg>
      </button>
    </div>
    <div class="composer-actions">
      <button class="newchat qa-btn" onclick={() => (showQA = !showQA)}>{showQA ? "Đóng việc nhanh" : "⚡ Việc nhanh"}</button>
      {#if aiOn && $sessionDocuments.length >= 2}
        <button class="newchat" onclick={() => (comparing = !comparing)}>{comparing ? $t("ws.compareClose") : $t("ws.compareBtn")}</button>
      {/if}
      {#if hasMsgs}
        <button class="newchat" onclick={clearChat}>{$t("ws.newChat")}</button>
      {/if}
      {#if $cloudCfg.configured}
        <button class="newchat cloud-btn" class:on={$cloudMode} aria-pressed={$cloudMode} onclick={() => cloudMode.set(!$cloudMode)}
          title="Dùng AI qua mạng bằng API key của bạn — luôn hỏi trước khi gửi">☁️ AI nâng cao: {$cloudMode ? `Bật (${$cloudCfg.host})` : "Tắt"}</button>
      {/if}
    </div>
  </div>
  {/if}
</section>
<StudyPanel />
<LibraryPanel />
<ConsentDialog />

<style>
  .fb { display: flex; align-items: center; gap: 6px; margin-top: 8px; font-size: 12.5px; color: var(--ink-faint); }
  .fb button { border: 1px solid var(--line); background: transparent; border-radius: 8px; padding: 2px 8px; font-size: 14px; cursor: pointer; }
  .fb button:hover { border-color: var(--accent); }
  .fb-thanks { color: var(--accent); }
  .chat {
    display: flex;
    flex-direction: column;
    min-height: 0;
    height: 100%;
    background: var(--bg);
  }
  .stream { flex: 1; min-height: 0; overflow-y: auto; }
  .kinds { display: flex; flex-wrap: wrap; gap: 8px; justify-content: center; align-items: center; margin: 0 0 14px; }
  .kinds-lbl { width: 100%; font-size: 14px; color: var(--ink-soft); }
  .kind { min-height: 38px; padding: 0 14px; border-radius: 999px; border: 1px solid var(--line-strong); background: var(--panel); color: var(--ink-soft); font-size: 14px; }
  .kind.on { border-color: var(--accent); background: rgba(88, 101, 242, 0.16); color: var(--accent-ink); font-weight: 700; }
  .qa-open { min-height: 46px; padding: 0 18px; margin: 0 0 18px; border-radius: 14px; border: 1px solid var(--accent); background: rgba(88, 101, 242, 0.12); color: var(--accent-ink); font-size: 15px; font-weight: 700; }
  .qa-btn { font-weight: 700; color: var(--accent-ink); }
  .changes summary { cursor: pointer; font-size: 14px; color: var(--ink-soft); padding: 4px 0; }
  .changes ol { margin: 6px 0 0; padding-left: 22px; display: flex; flex-direction: column; gap: 8px; }
  .chg { display: flex; flex-direction: column; gap: 3px; font-size: 14px; line-height: 1.5; }
  .chg-k { font-weight: 700; font-size: 13px; }
  .chg.sua .chg-k { color: #e6a23c; }
  .chg.them .chg-k { color: #3fb27f; }
  .chg.bo .chg-k { color: #ff7b7b; }
  .chg-old { color: var(--ink-faint); text-decoration: line-through; text-decoration-color: rgba(255, 123, 123, 0.6); }
  .chg-new { color: var(--ink); background: rgba(63, 178, 127, 0.1); border-radius: 4px; padding: 0 4px; }
  .tbl-wrap { overflow-x: auto; border: 1px solid var(--line); border-radius: 10px; }
  .tbl { border-collapse: collapse; font-size: 13.5px; min-width: 100%; }
  .tbl th, .tbl td { border-bottom: 1px solid var(--line); padding: 6px 10px; text-align: left; white-space: nowrap; vertical-align: top; }
  /* Long cells (literature table) wrap instead of running off screen. */
  .tbl td { white-space: normal; min-width: 90px; max-width: 320px; line-height: 1.45; }
  .tbl th { background: var(--panel); font-weight: 700; }
  .edit { width: 100%; font: inherit; font-size: 14.5px; line-height: 1.6; padding: 10px 12px; border-radius: 10px; border: 1px solid var(--line-strong); background: var(--panel); color: var(--ink); user-select: text; resize: vertical; }
  .doc-actions, .saved { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
  .saved { font-size: 13.5px; color: var(--ink-soft); }
  .mono { font-family: ui-monospace, monospace; font-size: 12.5px; word-break: break-all; }
  .doc-btn { min-height: 38px; padding: 0 14px; border-radius: 10px; border: 1px solid var(--line-strong); background: var(--panel); color: var(--ink); font-size: 14px; }
  .recbar { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; padding: 10px 14px; margin-bottom: 10px; border-radius: 14px; background: rgba(229, 72, 77, 0.12); border: 1px solid rgba(229, 72, 77, 0.4); font-size: 14.5px; color: var(--ink); }
  .recbar > span:nth-child(2) { flex: 1; }
  .recdot { width: 12px; height: 12px; border-radius: 50%; background: #e5484d; animation: recblink 1.2s infinite; }
  .recdot.paused { animation: none; background: var(--ink-faint); }
  @keyframes recblink { 50% { opacity: 0.25; } }
  .doc-btn.stop { background: #e5484d; border-color: #e5484d; color: #fff; font-weight: 700; }
  .doc-btn.big { min-height: 46px; font-size: 15.5px; }
  .doc-btn.primary { background: var(--accent); border-color: var(--accent); color: #fff; font-weight: 700; }

  .hero {
    max-width: 480px;
    margin: 0 auto;
    padding: 72px 24px 24px;
    text-align: center;
  }
  h1 { margin: 8px 0 10px; font-size: 30px; font-weight: 680; letter-spacing: -0.03em; color: var(--ink); }
  .sub { margin: 0 0 22px; font-size: 15px; line-height: 1.55; color: var(--ink-soft); }
  .examples { display: flex; flex-direction: column; gap: 8px; align-items: center; }
  .ex {
    font-size: 13px; color: var(--ink-soft);
    background: var(--panel); border: 1px solid var(--line-strong);
    border-radius: 999px; padding: 8px 16px; box-shadow: var(--shadow-sm);
  }
  .ex:hover { border-color: var(--accent); color: var(--accent-ink); }

  .msgs { max-width: 720px; margin: 0 auto; padding: 24px; display: flex; flex-direction: column; gap: 20px; }
  .turn.user { display: flex; justify-content: flex-end; }
  .turn.user .bubble {
    max-width: 80%;
    background: var(--accent); color: #fff;
    padding: 9px 14px; border-radius: 16px 16px 4px 16px;
    font-size: 14px; line-height: 1.5;
  }
  .turn.bot { display: flex; flex-direction: column; gap: 8px; }
  .thinking { margin: 0; font-size: 13.5px; color: var(--ink-faint); }
  .ai-tag { font-size: 10.5px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.03em; color: var(--accent-ink); }
  .answer { margin: 0; font-size: 14.5px; line-height: 1.65; color: var(--ink); white-space: pre-wrap; }
  .answer.plain { color: var(--ink-soft); }
  .lead { margin: 0; font-size: 13px; color: var(--ink-soft); line-height: 1.55; }
  .err { margin: 0; font-size: 12.5px; color: var(--warn); }
  .src-head {
    font-size: 10.5px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.04em;
    color: var(--ink-faint); margin-top: 2px;
  }
  .nearest { margin-top: 2px; }
  .nearest summary {
    font-size: 12px; color: var(--ink-faint); cursor: pointer;
    list-style: none; padding: 4px 0;
  }
  .nearest summary::-webkit-details-marker { display: none; }
  .nearest summary::before { content: "▸ "; }
  .nearest[open] summary::before { content: "▾ "; }
  .nearest summary:hover { color: var(--ink-soft); }

  .sources { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 4px; }
  .src {
    display: inline-flex; align-items: center; gap: 6px; min-width: 0; max-width: 100%;
    text-align: left;
    background: var(--panel); border: 1px solid var(--line);
    border-radius: 999px; padding: 5px 11px;
  }
  .src:hover { border-color: var(--accent); }
  .src.active { border-color: var(--accent); box-shadow: 0 0 0 2px var(--accent-tint); }
  .src-ic { display: inline-flex; color: var(--ink-faint); flex-shrink: 0; }
  .src-name { font-size: 12px; font-weight: 600; color: var(--ink); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 240px; }
  .src-loc { font-family: var(--font-mono); font-size: 10px; color: var(--accent); flex-shrink: 0; }

  .savenote {
    display: inline-flex; align-items: center; gap: 6px; margin-top: 10px;
    height: 28px; padding: 0 12px; font-size: 12px; font-weight: 600;
    color: var(--ink-soft); background: var(--bg);
    border: 1px solid var(--line-strong); border-radius: 999px;
  }
  .savenote:hover { color: var(--accent-ink); border-color: var(--accent); }
  .savenote svg { color: var(--ink-faint); }
  .savenote:hover svg { color: var(--accent); }

  .composer {
    flex-shrink: 0;
    border-top: 1px solid var(--line);
    padding: 14px 24px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
  }
  .onboard {
    height: 100%;
    display: flex; flex-direction: column; align-items: center; justify-content: center;
    text-align: center; padding: 40px 24px; gap: 6px;
  }
  .ob-glyph { color: var(--ink-faint); opacity: 0.5; margin-bottom: 12px; }
  .onboard h1 { margin: 0; font-size: 21px; font-weight: 660; letter-spacing: -0.02em; color: var(--ink-soft); }
  .onboard .sub { margin: 8px 0 0; font-size: 13.5px; line-height: 1.6; color: var(--ink-faint); max-width: 400px; }
  .composer-actions { display: flex; gap: 14px; }
  .cmp {
    width: 100%; max-width: 640px;
    background: var(--panel); border: 1px solid var(--line); border-radius: var(--radius);
    padding: 12px 14px; margin-bottom: 4px;
  }
  .cmp-head { display: flex; align-items: center; justify-content: space-between; font-size: 12.5px; font-weight: 600; color: var(--ink); margin-bottom: 8px; }
  .cmp-x { background: none; border: none; color: var(--ink-faint); font-size: 12px; }
  .cmp-x:hover { color: var(--warn); }
  .cmp-list { display: flex; flex-direction: column; gap: 2px; max-height: 180px; overflow-y: auto; margin-bottom: 10px; }
  .cmp-item { display: flex; align-items: center; gap: 8px; padding: 5px 6px; border-radius: 6px; font-size: 13px; color: var(--ink); }
  .cmp-item:hover { background: var(--bg); }
  .cmp-item input { width: 15px; height: 15px; accent-color: var(--accent); }
  .cmp-name { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .cmp-empty { margin: 0; font-size: 12px; color: var(--ink-faint); padding: 4px 6px; }
  .cmp-run { width: 100%; height: 34px; background: var(--accent); color: #fff; border: none; border-radius: var(--radius-sm); font-size: 13px; font-weight: 600; }
  .cmp-run:disabled { opacity: 0.45; }
  .cmp-run:hover:not(:disabled) { background: var(--accent-ink); }
  .field {
    display: flex; align-items: center; gap: 8px;
    width: 100%; max-width: 640px;
    padding: 5px 5px 5px 16px;
    background: var(--panel); border: 1px solid var(--line-strong);
    border-radius: 24px; box-shadow: var(--shadow-sm);
  }
  .field:focus-within { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-tint); }
  .input { flex: 1; border: none; background: transparent; outline: none; font-size: 14.5px; color: var(--ink); }
  .input::placeholder { color: var(--ink-faint); }
  .send {
    width: 34px; height: 34px; flex-shrink: 0;
    display: inline-flex; align-items: center; justify-content: center;
    background: var(--accent); color: #fff; border: none; border-radius: 50%;
  }
  .send:disabled { opacity: 0.4; }
  .send:hover:not(:disabled) { background: var(--accent-ink); }
  .newchat { font-size: 12px; color: var(--ink-faint); background: none; border: none; }
  .newchat:hover { color: var(--ink); text-decoration: underline; }
  .cloud-btn.on { color: var(--warn); font-weight: 700; }
  .ai-tag.cloud { color: var(--warn); }
</style>
