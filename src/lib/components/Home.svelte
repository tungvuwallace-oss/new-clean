<script lang="ts">
  import { get } from "svelte/store";
  import { tick, onMount } from "svelte";
  import { route } from "../stores/ui";
  import {
    sessionList,
    switchSession,
    createSession,
    renameSession,
    deleteSession,
    sessionStats,
    totalFiles,
    type WorkSession,
  } from "../stores/session";
  import {
    spotlightSearch,
    machineAnswer,
    filenameIndexSearch,
    searchAll,
    ollamaSuggest,
    ollamaAnswer,
    revealInFileManager,
    type FileMeta,
    type MachineSource,
  } from "../bridge";
  import { summarizeDocuments } from "../stores/summaries";
  import { isOverviewQuestion, aiBusy, forgetSessionChat } from "../stores/chat";
  import { homeTurns, homeInput, lastEvidence, type Turn, type ClarifyOption } from "../stores/homechat";

  // --- Conversation router (heuristic, light for 8GB) -------------------------
  // Classifies each question so the router — not the LLM — decides where evidence
  // comes from. CONTINUATION reuses the previous turn's evidence; everything else
  // searches the Global Index. This keeps grounding under our control.
  const CONT_START = /^(giải thích|nói rõ|rõ hơn|cụ thể|chi tiết hơn|chi tiết|tại sao|vì sao|thế còn|vậy còn|còn gì|còn nữa|liệt kê thêm|kể thêm|ví dụ|tóm lại|nghĩa là|ý (là|bạn)|tiếp|thêm|và|so với|khác)/i;
  const CONT_REF = /(cái (đó|này|kia|ấy|trên)|điều (đó|này|trên)|nó\b|vậy\b|phần (đó|trên|này)|ý (đó|trên|vừa (rồi|nói)))/i;
  function classify(q: string): "continuation" | "search" {
    // Need a prior answer WITH evidence to continue from.
    if (!get(lastEvidence)) return "search";
    const ql = q.toLowerCase().trim();
    const words = ql.split(/\s+/).length;
    if (CONT_START.test(ql) || CONT_REF.test(ql)) return "continuation";
    // Very short follow-ups with no clear new subject → treat as continuation.
    if (words <= 3) return "continuation";
    return "search";
  }

  // Build a compact history string from the last few turns for the LLM.
  function buildHistory(): string {
    const turns = get(homeTurns).filter((t) => t.text && !t.loading && !t.clarify);
    const recent = turns.slice(-6); // ~3 exchanges
    return recent
      .map((t) => (t.role === "user" ? `Người dùng: ${t.text}` : `Trợ lý: ${t.text}`))
      .join("\n");
  }

  let micMsg = $state("");

  function toggleMic() {
    // Web Speech in WKWebView can hard-crash the app on some macOS versions
    // (native, not catchable in JS). Instead of risking that, guide the user to
    // macOS Dictation, which works in any text field without special support.
    micMsg = micMsg ? "" : tr("home.voiceUnsupported");
  }
  import { aiEnabled, ollama, aiModel } from "../stores/settings";
  
  import KindIcon from "./KindIcon.svelte";
  import PermissionBanner from "./PermissionBanner.svelte";
  import { t, tr, locale } from "../i18n";

  let editingId = $state<string | null>(null);
  let editName = $state("");

  const canAI = $derived($aiEnabled && $ollama.running);

  // --- whole-machine chat ---
  let scroller = $state<HTMLElement | null>(null);
  let tid = 0;

  // Decide per query: a QUESTION or a REQUEST (summarize/compare/explain…) →
  // answer with AI. A bare keyword / filename (Spotlight-style lookup) → just
  // find files, even if it's a few words. Instant, no model call.
  // A query is a "plain lookup" (filename/keyword search, no AI) only when it's
  // clearly not a question: a bare keyword, or it names a file by extension.
  // Everything else — phrases, questions, requests — goes to AI when available.
  function looksLikeLookup(q: string): boolean {
    const s = q.trim().toLowerCase();
    const words = s.split(/\s+/).filter(Boolean);
    if (/\.(pdf|docx?|xlsx?|txt|md|csv|png|jpe?g|gif|webp|pptx?)\b/.test(s)) return true; // names a file
    if (words.length <= 1 && !/[?？]/.test(s) && !/(gì|nào|đâu|sao)/.test(s)) return true; // one keyword
    // "find me files about X" / "tìm (giúp/tôi) file/tài liệu về X" → the user
    // wants a LIST OF FILES, not a generated answer. Show files, don't ask the LLM.
    if (
      /\b(tìm|kiếm|find|search|locate)\b/.test(s) &&
      /\b(file|files|tệp|tài liệu|document|documents|văn bản)\b/.test(s)
    )
      return true;
    return false;
  }

  function wantsAI(q: string): boolean {
    const s = q.trim().toLowerCase();
    if (s.endsWith("?")) return true;
    // question words
    if (/(^|\s)(ai|gì|nào|đâu|sao|bao nhiêu|mấy|thế nào|làm sao|tại sao|vì sao|khi nào|what|where|when|how|why|who|which)(\s|\?|$)/.test(s))
      return true;
    // yes/no endings ("… không", "… phải không", "… đúng chưa")
    if (/(không|chưa|phải không|đúng không|đúng chưa)$/.test(s)) return true;
    // request / content verbs (synthesis — not plain file lookup)
    if (/(^|\s)(tóm tắt|liệt kê|so sánh|giải thích|phân tích|tổng hợp|cho biết|cho tôi biết|cho mình biết|nói về|kể về|nêu|đối chiếu|thống kê|đề xuất|gợi ý|hãy|giúp tôi|giúp mình)(\s|$)/.test(s))
      return true;
    // Default: anything that isn't a bare filename/keyword lookup is a question.
    return !looksLikeLookup(s);
  }

  // A question is "too general" to answer well: a bare request verb with no real
  // target, or a single vague word. In those cases the assistant asks the user
  // to clarify (file search vs. content question) instead of guessing.
  function needsClarify(q: string): boolean {
    const s = q.trim().toLowerCase();
    const words = s.split(/\s+/).filter(Boolean);
    if (/^(tóm tắt|phân tích|liệt kê|tổng hợp|giải thích|so sánh|đối chiếu)(\s+(nó|cái này|này|đó|dữ liệu|thông tin|tài liệu|file|các file|mọi thứ))?$/.test(s))
      return true;
    if (words.length === 1 && !s.includes(".") && !/[?]/.test(s) && !/(gì|nào|đâu|sao)/.test(s))
      return true;
    return false;
  }

  // If the AI answer indicates nothing relevant was found on the machine, offer
  // to search by filename instead — the topic may simply not exist as a file.
  function notFoundClarify(q: string, answer: string): { question: string; options: ClarifyOption[] } | null {
    const a = answer.toLowerCase();
    if (/(không tìm thấy|không thấy|not found|no (relevant )?information)/.test(a)) {
      return {
        question: tr("home.notFoundClarify", { q }),
        options: [{ label: tr("home.clarifyFiles"), force: "files" }],
      };
    }
    return null;
  }

  function askClarify(q: string, question: string, options: ClarifyOption[]) {
    homeTurns.set([
      ...$homeTurns,
      { id: ++tid, role: "user", text: q, query: q, files: [], sources: [], usedAI: false, loading: false, error: null, clarify: null },
      { id: ++tid, role: "assistant", text: "", query: q, files: [], sources: [], usedAI: false, loading: false, error: null, clarify: { question, options } },
    ]);
  }

  async function ask(opts?: { query?: string; force?: "ai" | "files" }) {
    const q = (opts?.query ?? $homeInput).trim();
    if (!q) return;
    if (opts?.query === undefined) homeInput.set("");
    aiBusy.set(true);

    // Too-general question (and the user hasn't already picked a mode) → ask back.
    if (opts?.force === undefined && needsClarify(q)) {
      askClarify(q, tr("home.clarifyVague", { q }), [
        { label: tr("home.clarifyFiles"), force: "files" },
        { label: tr("home.clarifyAI"), force: "ai" },
      ]);
      return;
    }

    const useAI = canAI && opts?.force !== "files" && (opts?.force === "ai" || wantsAI(q));

    const botId = ++tid;
    homeTurns.set([
      ...$homeTurns,
      { id: ++tid, role: "user", text: q, query: q, files: [], sources: [], usedAI: false, loading: false, error: null, clarify: null },
      { id: botId, role: "assistant", text: "", query: q, files: [], sources: [], usedAI: useAI, loading: true, error: null, clarify: null },
    ]);
    const patch = (p: Partial<Turn>) =>
      homeTurns.set($homeTurns.map((t) => (t.id === botId ? { ...t, ...p } : t)));

    try {
      if (useAI && isOverviewQuestion(q)) {
        // Overview over the machine: find files, summarize each, then synthesize.
        const files = await spotlightSearch(q);
        const docs = files
          .filter((f) => kindOf(f.name) === "document")
          .slice(0, 6)
          .map((f) => ({ path: f.path, name: f.name }));
        if (docs.length >= 2) {
          const summaries = await summarizeDocuments(docs, (done, total) =>
            patch({ text: `__overview_progress__:${done}:${total}` }),
          );
          if (summaries.length) {
            const contexts = summaries.map((s) => ({ text: s.summary, source: s.name }));
            const answer = await ollamaAnswer(q, get(aiModel), contexts);
            patch({
              loading: false,
              text: answer,
              sources: summaries.map((s) => ({ path: s.path, name: s.name, locator: "Tóm tắt", text: s.summary })),
            });
            return;
          }
        }
        // Fall back to normal machine answer if not enough docs.
        const r = await machineAnswer(q, get(aiModel));
        patch({ loading: false, text: r.answer, sources: r.sources, clarify: notFoundClarify(q, r.answer) });
      } else if (useAI) {
        const history = buildHistory();
        const mode = classify(q);

        if (mode === "continuation") {
          // CONTINUATION: reuse the most recent evidence (no new search). The
          // model still answers ONLY from that evidence + the conversation.
          const ev = get(lastEvidence)!;
          const answer = await ollamaAnswer(q, get(aiModel), ev.contexts, history);
          patch({ loading: false, text: answer, sources: ev.sources, clarify: notFoundClarify(q, answer) });
        } else {
          // NEW_QUERY / NEW_TOPIC → GLOBAL SEARCH: find evidence by CONTENT across
          // every indexed document, then answer grounded with citations.
          const hits = await searchAll(q, 30);
          if (hits.length) {
            const seen = new Set<string>();
            const contexts: { text: string; source: string }[] = [];
            const sources: MachineSource[] = [];
            for (const h of hits) {
              const body = h.parent_text && h.parent_text.length > 0 ? h.parent_text : h.text;
              const key = `${h.doc_path}|${body.slice(0, 80)}`;
              if (seen.has(key)) continue;
              seen.add(key);
              if (contexts.length < 8) contexts.push({ text: body, source: `${h.doc_name} · ${h.locator}` });
              if (sources.length < 8) sources.push({ path: h.doc_path, name: h.doc_name, locator: h.locator, text: h.text });
            }
            // Remember this evidence so a follow-up ("giải thích rõ hơn") can reuse it.
            lastEvidence.set({ contexts, sources });
            const answer = await ollamaAnswer(q, get(aiModel), contexts, history);
            patch({ loading: false, text: answer, sources, clarify: notFoundClarify(q, answer) });
          } else {
          // No INDEXED content matches. Do NOT let the model answer freely (it
          // would hallucinate). Be honest: show files that match by name — noting
          // any still awaiting content indexing — instead of a made-up answer.
          const named = await filenameIndexSearch(q, 12);
          if (named.length) {
            const pending = named.filter((f) => f.status !== "indexed").length;
            const note =
              pending > 0
                ? `Chưa có nội dung đã lập chỉ mục để trả lời. ${pending} file khớp tên đang chờ lập chỉ mục nội dung — mở chúng trong một phiên để lập chỉ mục, rồi hỏi lại.`
                : `Chưa tìm thấy nội dung liên quan trong các tài liệu đã lập chỉ mục.`;
            const files: FileMeta[] = named.map((f) => ({ path: f.path, name: f.name, size: 0 }));
            patch({ loading: false, text: note, files, sources: [] });
          } else {
            patch({
              loading: false,
              text: "Không tìm thấy nội dung liên quan trong các tài liệu đã lập chỉ mục.",
              sources: [],
            });
          }
          }
        }
      } else {
        // No AI (or user chose file search). Try CONTENT search across the index
        // first (works with Ollama OFF) so files match by content, not just name;
        // fall back to filename search if nothing is indexed for this query.
        const hits = await searchAll(q, 30);
        const seenDoc = new Set<string>();
        const contentFiles: FileMeta[] = [];
        for (const h of hits) {
          if (seenDoc.has(h.doc_path)) continue;
          seenDoc.add(h.doc_path);
          contentFiles.push({ path: h.doc_path, name: h.doc_name, size: 0 });
          if (contentFiles.length >= 10) break; // show only the strongest matches
        }
        if (contentFiles.length) {
          patch({ loading: false, files: contentFiles });
        } else {
          const files = await spotlightSearch(q);
          patch({ loading: false, files });
        }
      }
    } catch (e) {
      patch({
        loading: false,
        error: e && typeof e === "object" && "message" in e ? String((e as { message: unknown }).message) : String(e),
      });
    } finally {
      aiBusy.set(false);
    }
  }
  function useExample(q: string) {
    void ask({ query: q });
  }
  function openFile(path: string) {
    void revealInFileManager(path);
  }
  function kindOf(name: string): "document" | "image" | "audio" | "video" {
    const e = name.split(".").pop()?.toLowerCase() ?? "";
    if (["png", "jpg", "jpeg", "gif", "webp", "heic", "bmp", "svg"].includes(e)) return "image";
    if (["mp3", "wav", "m4a", "aac", "flac", "ogg"].includes(e)) return "audio";
    if (["mp4", "mov", "avi", "mkv", "webm"].includes(e)) return "video";
    return "document";
  }

  $effect(() => {
    void $homeTurns;
    if (scroller) tick().then(() => scroller && (scroller.scrollTop = scroller.scrollHeight));
  });

  // --- sessions grid ---
  function open(id: string) { void switchSession(id); route.set("session"); }
  function onNew() { void createSession(); route.set("session"); }
  function startRename(id: string, name: string) { editingId = id; editName = name; }
  function saveRename() { if (editingId) renameSession(editingId, editName); editingId = null; }
  function onDelete(id: string, name: string) {
    if (confirm(tr("home.deleteConfirm", { name }))) {
      forgetSessionChat(id);
      void deleteSession(id);
    }
  }
  function meta(s: WorkSession): string {
    const state = { folders: s.folders, looseFiles: s.looseFiles };
    if (totalFiles(state) === 0) return tr("home.noSources");
    const st = sessionStats(state);
    const parts: string[] = [];
    (["document", "image", "audio", "video"] as const).forEach((k) => {
      if (st.countByKind[k] > 0) parts.push(`${st.countByKind[k]} ${tr("kind." + k).toLowerCase()}`);
    });
    return parts.join(" · ");
  }
  function dateOf(ms: number): string {
    return new Date(ms).toLocaleDateString($locale === "en" ? "en-US" : "vi-VN", { day: "2-digit", month: "2-digit", year: "numeric" });
  }

  const examples = $state([tr("home.ex1"), tr("home.ex2")]);

  // Cycling loading label so the loading state feels alive, not frozen.
  const phasesAI = $derived([$t("home.thinking.ai1"), $t("home.thinking.ai2"), $t("home.thinking.ai3")]);
  const phasesPlain = $derived([$t("home.thinking.plain1"), $t("home.thinking.plain2")]);
  let loadingPhase = $state(0);
  let phaseTimer: ReturnType<typeof setInterval> | undefined;
  $effect(() => {
    const anyLoading = $homeTurns.some((tn) => tn.loading);
    if (anyLoading && !phaseTimer) {
      loadingPhase = 0;
      phaseTimer = setInterval(() => (loadingPhase += 1), 1800);
    } else if (!anyLoading && phaseTimer) {
      clearInterval(phaseTimer);
      phaseTimer = undefined;
    }
  });

  // Ask the model to suggest starter questions from the user's own file names.
  onMount(async () => {
    // Resume: continue id numbering above any turns already in the store so
    // returning to this tab doesn't collide ids with the existing conversation.
    const existing = get(homeTurns);
    if (existing.length) tid = Math.max(...existing.map((t) => t.id));
    if (!canAI) return;
    const names: string[] = [];
    for (const s of get(sessionList)) {
      for (const f of s.looseFiles) names.push(f.name);
      for (const fo of s.folders) for (const f of fo.files) names.push(f.name);
    }
    if (names.length < 2) return; // not enough signal → keep fallbacks
    const sample = [...new Set(names)].slice(0, 20).join("\n");
    try {
      const s = await ollamaSuggest(sample, get(aiModel));
      if (s.length) examples.splice(0, examples.length, ...s.slice(0, 3));
    } catch {
      /* keep fallbacks */
    }
  });
</script>

<div class="home">
  <div class="inner">
    <p class="eyebrow">{$t("home.eyebrow")}</p>
    <h1>{$t("home.title")}</h1>

    <PermissionBanner />

    <div class="chatbox">
      {#if $homeTurns.length === 0}
        <div class="hero">
          <p class="hero-text">{canAI ? $t("home.hero.ai") : $t("home.hero.noai")}</p>
          <div class="examples">
            {#each examples as ex (ex)}
              <button class="ex" onclick={() => useExample(ex)}>{ex}</button>
            {/each}
          </div>
        </div>
      {:else}
        <div class="turns" bind:this={scroller}>
          {#each $homeTurns as turn (turn.id)}
            {#if turn.role === "user"}
              <div class="turn user"><div class="bubble">{turn.text}</div></div>
            {:else}
              <div class="turn bot">
                {#if turn.clarify}
                  <p class="answer">{turn.clarify.question}</p>
                  <div class="clarify-opts">
                    {#each turn.clarify.options as opt (opt.label)}
                      <button class="clarify-btn" onclick={() => ask({ query: turn.query, force: opt.force })}>{opt.label}</button>
                    {/each}
                  </div>
                {:else if turn.loading}
                  <div class="thinking">
                    <span class="dots" aria-hidden="true"><i></i><i></i><i></i></span>
                    <span class="think-label">
                      {#if turn.text.startsWith("__overview_progress__")}{$t("ws.thinking.reading", { done: turn.text.split(":")[1] ?? "0", total: turn.text.split(":")[2] ?? "0" })}
                      {:else}{(canAI ? phasesAI : phasesPlain)[loadingPhase % (canAI ? phasesAI.length : phasesPlain.length)]}{/if}
                    </span>
                  </div>
                {:else if turn.error}
                  <p class="err">{$t("home.error")} {turn.error}</p>
                {:else if turn.usedAI}
                  {#if turn.text}
                    <p class="answer">{turn.text}</p>
                  {/if}
                  {#if turn.sources.length}
                    <div class="chips">
                      {#each turn.sources.slice(0, 5) as s (s.path + s.locator)}
                        <button class="chip" onclick={() => openFile(s.path)} title={$t("pv.reveal")}>
                          <span class="chip-name">{s.name}</span><span class="chip-loc">{s.locator}</span>
                        </button>
                      {/each}
                    </div>
                  {/if}
                {:else if turn.files.length}
                  <p class="lead">{turn.files.length} {$t("home.filesMatched")}</p>
                  <div class="filelist">
                    {#each turn.files.slice(0, 8) as f (f.path)}
                      <button class="fitem" onclick={() => openFile(f.path)} title={$t("pv.reveal")}>
                        <span class="fi-ic"><KindIcon kind={kindOf(f.name)} size={14} /></span>
                        <span class="fi-name">{f.name}</span>
                      </button>
                    {/each}
                  </div>
                  {#if canAI}
                    <button class="escalate" onclick={() => ask({ query: turn.query, force: "ai" })}>{$t("home.escalate")}</button>
                  {/if}
                {:else}
                  <p class="lead">{$t("home.noFiles")}</p>
                {/if}
              </div>
            {/if}
          {/each}
        </div>
      {/if}

      <div class="composer">
        <input
          class="c-input"
          type="text"
          placeholder={$t("home.placeholder")}
          bind:value={$homeInput}
          onkeydown={(e) => e.key === "Enter" && ask()}
        />
        <button
          class="c-mic"
          
          onclick={toggleMic}
          aria-label={$t("home.voice")}
          title={$t("home.voice")}
        >
          <svg viewBox="0 0 24 24" width="17" height="17"><path d="M12 15a3 3 0 0 0 3-3V6a3 3 0 0 0-6 0v6a3 3 0 0 0 3 3Zm5-3a5 5 0 0 1-10 0M12 19v3" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" /></svg>
        </button>
        <button class="c-send" onclick={() => ask()} disabled={!$homeInput.trim()} aria-label="Send">
          <svg viewBox="0 0 24 24" width="17" height="17"><path d="M5 12h12M12 6l6 6-6 6" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" /></svg>
        </button>
      </div>
      {#if micMsg}
        <p class="mic-msg">{micMsg}</p>
      {/if}
    </div>

    <p class="grid-label">{$t("home.sessionsLabel")}</p>
    <div class="grid">
      {#each $sessionList as s (s.id)}
        <div class="card" role="button" tabindex="0" onclick={() => open(s.id)} onkeydown={(e) => e.key === "Enter" && open(s.id)}>
          <div class="card-top">
            <span class="icon" aria-hidden="true"><svg viewBox="0 0 24 24" width="18" height="18"><path d="M5 4h9l3 3v13a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" /></svg></span>
            <div class="acts">
              <button class="act" title={$t("home.rename")} onclick={(e) => { e.stopPropagation(); startRename(s.id, s.name); }}>✎</button>
              {#if $sessionList.length > 1}<button class="act" title={$t("home.delete")} onclick={(e) => { e.stopPropagation(); onDelete(s.id, s.name); }}>×</button>{/if}
            </div>
          </div>
          {#if editingId === s.id}
            <!-- svelte-ignore a11y_autofocus -->
            <input class="edit" bind:value={editName} autofocus onclick={(e) => e.stopPropagation()} onkeydown={(e) => { e.stopPropagation(); if (e.key === "Enter") saveRename(); if (e.key === "Escape") (editingId = null); }} onblur={saveRename} />
          {:else}
            <p class="name">{s.name}</p>
          {/if}
          <p class="cmeta">{meta(s)}</p>
          <p class="date">{dateOf(s.createdAt)}</p>
        </div>
      {/each}
      <button class="card new" onclick={onNew}><span class="plus" aria-hidden="true">+</span><span class="new-label">{$t("home.newSession")}</span></button>
    </div>
  </div>
</div>

<style>
  .home { height: 100%; overflow: auto; background: var(--bg); }
  .inner { max-width: 760px; margin: 0 auto; padding: 52px 32px 64px; }
  h1 { margin: 6px 0 24px; font-size: 30px; font-weight: 690; letter-spacing: -0.03em; color: var(--ink); }

  .chatbox {
    margin-bottom: 40px;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 18px;
    box-shadow: var(--shadow-sm);
    overflow: hidden;
  }

  .hero { padding: 30px 26px; text-align: center; }
  .hero-text { margin: 0 0 16px; font-size: 13.5px; line-height: 1.6; color: var(--ink-soft); max-width: 460px; margin-left: auto; margin-right: auto; }
  .examples { display: flex; flex-direction: column; gap: 8px; align-items: center; }
  .ex { font-size: 12.5px; color: var(--ink-soft); background: var(--bg); border: 1px solid var(--line-strong); border-radius: 999px; padding: 7px 15px; }
  .ex:hover { border-color: var(--accent); color: var(--accent-ink); }

  .turns { max-height: 420px; overflow-y: auto; padding: 20px 22px; display: flex; flex-direction: column; gap: 16px; }
  .turn.user { display: flex; justify-content: flex-end; }
  .turn.user .bubble { max-width: 80%; background: var(--accent); color: #fff; padding: 8px 13px; border-radius: 15px 15px 4px 15px; font-size: 13.5px; line-height: 1.5; }
  .turn.bot { display: flex; flex-direction: column; gap: 8px; }
  .thinking { display: flex; align-items: center; gap: 9px; }
  .think-label { font-size: 13px; color: var(--ink-faint); }
  .dots { display: inline-flex; gap: 4px; }
  .dots i {
    width: 6px; height: 6px; border-radius: 50%;
    background: var(--accent);
    animation: bounce 1.2s infinite ease-in-out both;
  }
  .dots i:nth-child(1) { animation-delay: -0.24s; }
  .dots i:nth-child(2) { animation-delay: -0.12s; }
  @keyframes bounce {
    0%, 80%, 100% { transform: scale(0.5); opacity: 0.4; }
    40% { transform: scale(1); opacity: 1; }
  }
  @media (prefers-reduced-motion: reduce) {
    .dots i { animation: none; opacity: 0.7; }
  }
  .err { margin: 0; font-size: 12.5px; color: var(--warn); }
  .answer { margin: 0; font-size: 13.5px; line-height: 1.6; color: var(--ink); white-space: pre-wrap; }
  .lead { margin: 0; font-size: 12.5px; color: var(--ink-soft); }

  .chips { display: flex; flex-wrap: wrap; gap: 6px; }
  .chip { display: inline-flex; align-items: baseline; gap: 6px; padding: 4px 10px; background: var(--accent-tint); border: 1px solid #cadcd4; border-radius: 999px; }
  .chip:hover { border-color: var(--accent); }
  .chip-name { font-size: 11.5px; font-weight: 600; color: var(--ink); max-width: 180px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .chip-loc { font-family: var(--font-mono); font-size: 10px; color: var(--accent-ink); }

  .filelist { display: flex; flex-direction: column; gap: 2px; }
  .clarify-opts { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 10px; }
  .clarify-btn { font-size: 12.5px; font-weight: 600; color: var(--accent-ink); background: var(--accent-tint); border: 1px solid #cadcd4; border-radius: 999px; padding: 7px 14px; }
  .clarify-btn:hover { background: var(--accent); color: #fff; border-color: var(--accent); }
  .escalate { margin-top: 4px; align-self: flex-start; font-size: 12px; font-weight: 600; color: var(--accent-ink); background: var(--accent-tint); border: 1px solid #cadcd4; border-radius: 999px; padding: 5px 12px; }
  .escalate:hover { border-color: var(--accent); }
  .fitem { display: flex; align-items: center; gap: 8px; padding: 5px 8px; background: none; border: none; text-align: left; border-radius: 6px; }
  .fitem:hover { background: var(--bg); }
  .fi-ic { color: var(--accent); display: inline-flex; flex-shrink: 0; }
  .fi-name { font-size: 12.5px; color: var(--ink); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .composer { display: flex; align-items: center; gap: 8px; padding: 12px 14px; border-top: 1px solid var(--line); background: var(--bg); }
  .c-input { flex: 1; height: 38px; padding: 0 14px; border: 1px solid var(--line-strong); border-radius: 20px; background: var(--panel); outline: none; font-size: 13.5px; color: var(--ink); }
  .c-input:focus { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-tint); }
  .c-input::placeholder { color: var(--ink-faint); }
  .c-mic { flex-shrink: 0; width: 38px; height: 38px; border-radius: 50%; border: 1px solid var(--line); background: var(--surface); color: var(--ink-soft); display: grid; place-items: center; cursor: pointer; margin-right: 6px; }
  .c-mic:hover { color: var(--ink); }
  .mic-msg { margin: 8px 4px 0; font-size: 12px; color: var(--ink-faint); line-height: 1.5; }
  .c-send { width: 34px; height: 34px; flex-shrink: 0; display: inline-flex; align-items: center; justify-content: center; background: var(--accent); color: #fff; border: none; border-radius: 50%; }
  .c-send:disabled { opacity: 0.4; }
  .c-send:hover:not(:disabled) { background: var(--accent-ink); }

  .grid-label { margin: 0 0 12px; font-size: 11px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.05em; color: var(--ink-faint); }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(210px, 1fr)); gap: 12px; }
  .card { display: flex; flex-direction: column; text-align: left; min-height: 140px; padding: 15px; background: var(--panel); border: 1px solid var(--line); border-radius: var(--radius-lg); box-shadow: var(--shadow-sm); cursor: pointer; transition: border-color 0.14s, box-shadow 0.14s, transform 0.14s; }
  .card:hover { border-color: var(--line-strong); box-shadow: var(--shadow-pop); transform: translateY(-1px); }
  .card-top { display: flex; align-items: center; justify-content: space-between; margin-bottom: 12px; }
  .icon { display: inline-flex; color: var(--accent); background: var(--accent-tint); padding: 7px; border-radius: 9px; }
  .acts { display: flex; gap: 2px; opacity: 0; transition: opacity 0.12s; }
  .card:hover .acts { opacity: 1; }
  .act { width: 26px; height: 26px; display: inline-flex; align-items: center; justify-content: center; background: none; border: none; border-radius: 6px; color: var(--ink-faint); font-size: 15px; }
  .act:hover { background: rgba(0,0,0,0.07); color: var(--ink); }
  .name { margin: 0 0 auto; font-size: 14.5px; font-weight: 640; color: var(--ink); word-break: break-word; }
  .edit { margin: 0 0 auto; font-size: 14.5px; font-weight: 600; font-family: inherit; color: var(--ink); border: 1px solid var(--accent); border-radius: 6px; padding: 4px 8px; outline: none; width: 100%; }
  .cmeta { margin: 12px 0 3px; font-size: 12px; color: var(--ink-soft); }
  .date { margin: 0; font-size: 11px; color: var(--ink-faint); }
  .new { align-items: center; justify-content: center; gap: 8px; color: var(--ink-faint); background: transparent; border: 1px dashed var(--line-strong); box-shadow: none; }
  .new:hover { color: var(--accent-ink); border-color: var(--accent); background: var(--accent-tint); transform: translateY(-1px); }
  .plus { font-size: 24px; line-height: 1; }
  .new-label { font-size: 13px; font-weight: 600; }
</style>
