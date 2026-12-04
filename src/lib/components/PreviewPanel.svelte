<script lang="ts">
  import { get } from "svelte/store";
  import { tick } from "svelte";
  import {
    session,
    selectedPath,
    findFile,
    sessionStats,
    totalFiles,
  } from "../stores/session";
  import { getExtraction } from "../stores/extraction";
  import { profilesFor, makeProfile } from "../stores/summaries";
  import { docTypeLabel } from "../stores/docread";
  import type { DocProfile } from "../bridge";
  import { searchTarget } from "../stores/chat";
  import { previewFile } from "../stores/session";
  import { aiEnabled, ollama, aiModel } from "../stores/settings";
  import { formatBytes, formatDate } from "../format";
  import { t } from "../i18n";
  import {
    previewSrc,
    revealInFileManager,
    copyPath,
    ollamaSummarize,
    avStatus,
    type Extraction,
  } from "../bridge";
  import { onMount } from "svelte";
  import KindIcon from "./KindIcon.svelte";

  const file = $derived(
    $previewFile ??
      ($selectedPath ? findFile($session, $selectedPath) : null),
  );
  const stats = $derived(sessionStats($session));
  const hasSession = $derived(totalFiles($session) > 0);
  const src = $derived(file ? previewSrc(file.path) : "");
  const isPdf = $derived(file?.kind === "document" && file.ext === "pdf");
  const isMedia = $derived(
    file?.kind === "image" || file?.kind === "audio" || file?.kind === "video",
  );
  const isDoc = $derived(file?.kind === "document");
  const isImage = $derived(file?.kind === "image");
  const isTextual = $derived(isDoc || isImage);
  const isAV = $derived(file?.kind === "audio" || file?.kind === "video");
  let avReady = $state(false);
  onMount(async () => {
    avReady = await avStatus();
  });
  const canAI = $derived($aiEnabled && $ollama.running);

  // The cited passage (when arriving from a source click on this file).
  const cited = $derived(
    $searchTarget && file && $searchTarget.path === file.path ? $searchTarget : null,
  );
  // Jump the embedded PDF viewer to the cited page.
  const pdfSrc = $derived.by(() => {
    if (!isPdf || !src) return src;
    return cited && cited.page ? `${src}#page=${cited.page}` : src;
  });

  // --- jump-to-block on search result click ---
  let blockEls = $state<Record<string, HTMLElement>>({});
  let highlightLocator = $state<string | null>(null);
  let hlTimer: ReturnType<typeof setTimeout> | undefined;

  $effect(() => {
    const t = $searchTarget;
    const f = file;
    const ex = extraction;
    if (t && f && t.path === f.path && ex && ex.ok) {
      tick().then(() => {
        const el = blockEls[t.locator];
        if (el) {
          el.scrollIntoView({ behavior: "smooth", block: "center" });
          highlightLocator = t.locator;
          clearTimeout(hlTimer);
          hlTimer = setTimeout(() => (highlightLocator = null), 2600);
        }
      });
    }
  });

  // --- extraction (T2) ---
  let extraction = $state<Extraction | null>(null);
  let exLoading = $state(false);
  let exError = $state<string | null>(null);

  // --- AI summary (T5, per-file) ---
  let summary = $state<string | null>(null);
  let summaryLoading = $state(false);
  let summaryError = $state<string | null>(null);
  let profile = $state<DocProfile | null>(null);

  const MAX_BLOCKS_SHOWN = 300;

  $effect(() => {
    const f = file; // track selection
    extraction = null;
    exError = null;
    summary = null;
    summaryError = null;
    profile = null;
    if (f && (f.kind === "document" || f.kind === "image")) {
      exLoading = true;
      const target = f.path;
      // A profile made in the background (step 2) shows up straight away.
      profilesFor([target]).then((m) => {
        if (get(selectedPath) === target) profile = m.get(target) ?? null;
      });
      getExtraction(target)
        .then((ex) => {
          if (get(selectedPath) === target) extraction = ex;
        })
        .catch((e) => {
          if (get(selectedPath) === target)
            exError = e?.message ? String(e.message) : String(e);
        })
        .finally(() => {
          if (get(selectedPath) === target) exLoading = false;
        });
    } else {
      exLoading = false;
    }
  });

  // Build a representative sample of the document (spread across it, capped).
  function buildSample(ex: Extraction): string {
    const blocks = ex.blocks;
    if (!blocks.length) return "";
    // Representative sample: always include the first and last blocks, plus
    // evenly-spread ones in between, capped at ~6000 chars.
    const idxs = new Set<number>([0, blocks.length - 1]);
    const step = Math.max(1, Math.floor(blocks.length / 12));
    for (let i = 0; i < blocks.length; i += step) idxs.add(i);
    const ordered = [...idxs].sort((a, b) => a - b);
    const pick: string[] = [];
    for (const i of ordered) {
      pick.push(blocks[i].text);
      if (pick.join("\n\n").length > 6000) break;
    }
    return pick.join("\n\n").slice(0, 6000);
  }

  async function generateSummary() {
    if (!extraction || !extraction.ok) return;
    const sample = buildSample(extraction);
    if (!sample) return;
    summaryLoading = true;
    summaryError = null;
    const target = file?.path ?? "";
    try {
      try {
        const p = await makeProfile(target, file?.name ?? "", sample);
        if (get(selectedPath) === target) profile = p;
      } catch {
        // Model couldn't fill the profile form → plain summary.
        const s2 = await ollamaSummarize(sample, get(aiModel));
        if (get(selectedPath) === target) summary = s2;
      }
    } catch (e) {
      summaryError = e && typeof e === "object" && "message" in e ? String((e as { message: unknown }).message) : String(e);
    } finally {
      summaryLoading = false;
    }
  }

  let copied = $state(false);
  let copyTimer: ReturnType<typeof setTimeout> | undefined;

  async function onCopyPath() {
    if (!file) return;
    try {
      await copyPath(file.path);
      copied = true;
      clearTimeout(copyTimer);
      copyTimer = setTimeout(() => (copied = false), 1600);
    } catch (e) {
      console.error("Không sao chép được đường dẫn:", e);
    }
  }

  async function onReveal() {
    if (!file) return;
    try {
      await revealInFileManager(file.path);
    } catch (e) {
      console.error("Không mở được trình quản lý file:", e);
    }
  }

  const kindOrder: Array<"document" | "image" | "audio" | "video"> = [
    "document",
    "image",
    "audio",
    "video",
  ];
</script>

<aside class="preview">
  <div class="head">
    <span class="eyebrow">{$t("pv.eyebrow")}</span>
  </div>

  <div class="body">
    {#if file}
      <div class="file-view">
        {#if isMedia || isPdf}
          <div class="stage" class:has-media={src}>
            {#if !src}
              <div class="placeholder">
                <span class="glyph" aria-hidden="true"><KindIcon kind={file.kind} size={34} /></span>
                <p class="ph-text">{$t("pv.noPreview")}</p>
              </div>
            {:else if file.kind === "image"}
              <img class="media img" src={src} alt={file.name} />
            {:else if file.kind === "audio"}
              <div class="audio-wrap">
                <span class="audio-glyph" aria-hidden="true"><KindIcon kind="audio" size={30} /></span>
                <!-- svelte-ignore a11y_media_has_caption -->
                <audio class="media audio" controls src={src}></audio>
              </div>
            {:else if file.kind === "video"}
              <!-- svelte-ignore a11y_media_has_caption -->
              <video class="media video" controls src={src}></video>
            {:else if isPdf}
              {#key pdfSrc}
                <embed class="media pdf" src={pdfSrc} type="application/pdf" title={file.name} />
              {/key}
            {/if}
          </div>
        {/if}

        <div class="meta">
          <div class="filehead">
            <span class="smallicon"><KindIcon kind={file.kind} size={17} /></span>
            <p class="fname" title={file.name}>{file.name}</p>
          </div>

          <dl class="props">
            <div class="prow"><dt>{$t("pv.type")}</dt><dd>{$t("kind." + file.kind)} · {file.ext.toUpperCase()}</dd></div>
            <div class="prow"><dt>{$t("pv.size")}</dt><dd>{formatBytes(file.size)}</dd></div>
            <div class="prow"><dt>{$t("pv.modified")}</dt><dd>{formatDate(file.modified)}</dd></div>
            <div class="prow path"><dt>{$t("pv.path")}</dt><dd class="mono">{file.path}</dd></div>
          </dl>

          <div class="actions">
            <button class="act" onclick={onReveal}>
              <svg viewBox="0 0 24 24" width="14" height="14" aria-hidden="true"><path d="M3 7.5a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round" /></svg>
              {$t("pv.reveal")}
            </button>
            <button class="act" onclick={onCopyPath}>
              {#if copied}
                <svg viewBox="0 0 24 24" width="14" height="14" aria-hidden="true"><path d="M5 13l4 4L19 7" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" /></svg>
                {$t("pv.copied")}
              {:else}
                <svg viewBox="0 0 24 24" width="14" height="14" aria-hidden="true"><rect x="8" y="8" width="12" height="12" rx="2" fill="none" stroke="currentColor" stroke-width="1.6" /><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2" fill="none" stroke="currentColor" stroke-width="1.6" /></svg>
                {$t("pv.copyPath")}
              {/if}
            </button>
          </div>
        </div>

        {#if isAV}
          <div class="av-note">
            <span class="av-eyebrow">{$t("pv.avStatus")}</span>
            {#if avReady}
              <p class="av-text">{$t("pv.avReady")}</p>
            {:else}
              <p class="av-text">{$t("pv.avUnprocessed")}</p>
            {/if}
          </div>
        {/if}

        {#if isTextual}
          <div class="doc-extra">
            <div class="summary-sec">
              <span class="eyebrow">{isImage ? $t("pv.summaryOcr") : $t("pv.summary")}</span>
              {#if !canAI}
                <p class="ex-status">{$t("pv.summaryEnableAI")}</p>
              {:else if summaryLoading}
                <div class="think"><span class="dots" aria-hidden="true"><i></i><i></i><i></i></span><span>{$t("pv.summarizing")}</span></div>
              {:else if summaryError}
                <div class="ex-error">{$t("pv.summaryErr")} {summaryError}</div>
              {:else if profile}
                <div class="profile">
                  <div class="pf-head"><span class="pf-type">{docTypeLabel(profile.doc_type)}</span>{#if profile.date}<span class="pf-date">{profile.date}</span>{/if}</div>
                  {#if profile.title}<p class="pf-title">{profile.title}</p>{/if}
                  <p class="summary-text">{profile.summary}</p>
                  {#each [["pv.pfParties", profile.parties], ["pv.pfAmounts", profile.amounts], ["pv.pfIds", profile.ids], ["pv.pfDeadlines", profile.deadlines]] as [k, xs] (k)}
                    {#if (xs as string[]).length}
                      <div class="pf-row"><span class="pf-k">{$t(k as string)}</span><span class="pf-v">{(xs as string[]).join(" · ")}</span></div>
                    {/if}
                  {/each}
                </div>
                <button class="mini" onclick={generateSummary}>{$t("pv.summarizeAgain")}</button>
              {:else if summary}
                <p class="summary-text">{summary}</p>
                <button class="mini" onclick={generateSummary}>{$t("pv.summarizeAgain")}</button>
              {:else if exLoading}
                <p class="ex-status">{$t("pv.reading")}</p>
              {:else if extraction && extraction.ok && extraction.blocks.length}
                <button class="mini primary" onclick={generateSummary}>{$t("pv.summarizeBtn")}</button>
              {:else}
                <p class="ex-status">{$t("pv.noContent")}</p>
              {/if}
            </div>

            {#if extraction && extraction.ok && extraction.blocks.length}
              <details class="fulltext">
                <summary class="ft-summary">{isImage ? $t("pv.viewOcr") : $t("pv.viewExtract")} ({extraction.blocks.length} {$t("pv.blocks")})</summary>
                <div class="blocks">
                  {#each extraction.blocks.slice(0, MAX_BLOCKS_SHOWN) as block (block.index)}
                    <div
                      class="block"
                      class:highlight={highlightLocator === block.locator}
                      bind:this={blockEls[block.locator]}
                    >
                      <span class="loc">{block.locator}</span>
                      <p class="btext">{block.text}</p>
                    </div>
                  {/each}
                  {#if extraction.blocks.length > MAX_BLOCKS_SHOWN}
                    <p class="ex-status">… +{extraction.blocks.length - MAX_BLOCKS_SHOWN} {$t("pv.blocks")}.</p>
                  {/if}
                </div>
              </details>
            {:else if exLoading}
              <p class="ex-status">{$t("pv.extracting")}</p>
            {:else if exError}
              <div class="ex-error">{$t("pv.extractErr")} {exError}</div>
            {:else if extraction && !extraction.ok}
              <div class="ex-error">{$t("pv.extractErr")} {extraction.error}</div>
            {:else if extraction && extraction.blocks.length === 0}
              <p class="ex-status">{isImage ? $t("pv.imgNoText") : $t("pv.noText")}</p>
            {/if}
          </div>
        {/if}
      </div>
    {:else if hasSession}
      <div class="overview">
        <p class="ov-title">{$t("pv.overview")}</p>
        <p class="ov-sub">
          {stats.totalCount} {$t("pv.sources")}{#if stats.folderCount} · {stats.folderCount} {$t("pv.folders")}{/if} · {formatBytes(stats.totalBytes)}
        </p>
        <div class="kinds">
          {#each kindOrder as k (k)}
            {#if stats.countByKind[k] > 0}
              <div class="kind-row">
                <span class="ki"><KindIcon kind={k} size={16} /></span>
                <span class="kn">{$t("kind." + k)}</span>
                <span class="kc">{stats.countByKind[k]}</span>
              </div>
            {/if}
          {/each}
        </div>
        <p class="ov-hint">{$t("pv.overviewHint")}</p>
      </div>
    {:else}
      <div class="empty">
        <span class="glyph" aria-hidden="true">
          <svg viewBox="0 0 48 48" width="46" height="46">
            <path d="M13 5.5h14l8 8v29a1.5 1.5 0 0 1-1.5 1.5h-20A1.5 1.5 0 0 1 12 42.5v-35A1.5 1.5 0 0 1 13.5 6z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round" />
            <path d="M27 5.5V13a1 1 0 0 0 1 1h7" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round" />
            <line x1="18" y1="23" x2="30" y2="23" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" opacity="0.6" />
            <line x1="18" y1="28" x2="30" y2="28" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" opacity="0.6" />
            <line x1="18" y1="33" x2="25" y2="33" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" opacity="0.6" />
          </svg>
        </span>
        <p class="title">{$t("pv.empty.title")}</p>
        <p class="note">{$t("pv.empty.note")}</p>
      </div>
    {/if}
  </div>
</aside>

<style>
  .preview {
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--panel);
    border-left: 1px solid var(--line);
  }
  .head {
    padding: 15px 18px 12px;
    border-bottom: 1px solid var(--line);
    flex-shrink: 0;
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .file-view {
    display: flex;
    flex-direction: column;
    min-height: 100%;
  }

  .stage {
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    min-height: 160px;
    background: var(--bg);
    border-bottom: 1px solid var(--line);
    padding: 14px;
  }
  .media.img { max-width: 100%; max-height: 260px; border-radius: var(--radius-sm); box-shadow: var(--shadow-sm); object-fit: contain; }
  .media.video { width: 100%; max-height: 260px; border-radius: var(--radius-sm); background: #000; }
  .media.pdf { width: 100%; height: 300px; border: none; border-radius: var(--radius-sm); background: white; }
  .audio-wrap { display: flex; flex-direction: column; align-items: center; gap: 14px; width: 100%; padding: 10px 4px; }
  .audio-glyph { color: var(--accent); }
  .media.audio { width: 100%; max-width: 260px; height: 32px; }
  .placeholder { display: flex; flex-direction: column; align-items: center; text-align: center; gap: 8px; padding: 16px; max-width: 220px; }
  .placeholder .glyph { color: var(--ink-faint); opacity: 0.55; }
  .ph-text { margin: 0; font-size: 12px; line-height: 1.55; color: var(--ink-faint); }

  .meta {
    padding: 16px 18px;
    flex-shrink: 0;
  }
  .filehead { display: flex; align-items: center; gap: 8px; margin-bottom: 14px; }
  .smallicon { color: var(--accent); display: inline-flex; flex-shrink: 0; }
  .fname { margin: 0; font-size: 14px; font-weight: 620; color: var(--ink); word-break: break-word; }

  .props { margin: 0 0 16px; display: grid; gap: 11px; }
  .prow { display: grid; grid-template-columns: 78px 1fr; gap: 10px; align-items: baseline; }
  .prow.path { grid-template-columns: 1fr; gap: 4px; }
  dt { font-size: 11px; text-transform: uppercase; letter-spacing: 0.02em; color: var(--ink-faint); }
  dd { margin: 0; font-size: 13px; color: var(--ink); }
  .mono { font-family: var(--font-mono); font-size: 11.5px; color: var(--ink-soft); word-break: break-all; line-height: 1.5; }

  .actions { display: flex; flex-direction: column; gap: 6px; }
  .act { display: inline-flex; align-items: center; gap: 8px; height: 30px; padding: 0 11px; background: var(--bg); border: 1px solid var(--line); border-radius: var(--radius-sm); font-size: 12.5px; color: var(--ink-soft); }
  .act:hover { color: var(--ink); border-color: var(--line-strong); }
  .act svg { flex-shrink: 0; color: var(--ink-faint); }

  /* --- audio/video content status (T8) --- */
  .av-note { border-top: 1px solid var(--line); padding: 16px 18px; }
  .av-eyebrow { font-size: 11px; text-transform: uppercase; letter-spacing: 0.02em; color: var(--ink-faint); font-weight: 600; }
  .av-text { margin: 8px 0 0; font-size: 12.5px; line-height: 1.6; color: var(--ink-soft); }

  /* --- doc extras: cited passage, summary, full text --- */
  .doc-extra {
    border-top: 1px solid var(--line);
    padding: 16px 18px 22px;
    display: flex;
    flex-direction: column;
    gap: 18px;
  }

  .summary-sec { display: flex; flex-direction: column; gap: 8px; align-items: flex-start; }
  .think { display: flex; align-items: center; gap: 9px; font-size: 12.5px; color: var(--ink-faint); }
  .think .dots { display: inline-flex; gap: 4px; }
  .think .dots i { width: 5px; height: 5px; border-radius: 50%; background: var(--accent); animation: bounce 1.2s infinite ease-in-out both; }
  .think .dots i:nth-child(1) { animation-delay: -0.24s; }
  .think .dots i:nth-child(2) { animation-delay: -0.12s; }
  @keyframes bounce { 0%,80%,100% { transform: scale(0.5); opacity: 0.4; } 40% { transform: scale(1); opacity: 1; } }
  @media (prefers-reduced-motion: reduce) { .think .dots i { animation: none; opacity: 0.7; } }
  .profile { display: flex; flex-direction: column; gap: 6px; width: 100%; padding: 12px 14px; border: 1px solid var(--line); border-radius: 12px; background: var(--bg); }
  .pf-head { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .pf-type { font-size: 12.5px; font-weight: 700; padding: 3px 10px; border-radius: 999px; background: rgba(88, 101, 242, 0.18); color: var(--accent-ink); }
  .pf-date { font-size: 12.5px; color: var(--ink-faint); }
  .pf-title { margin: 0; font-size: 15px; font-weight: 700; color: var(--ink); }
  .pf-row { display: flex; gap: 8px; font-size: 13px; line-height: 1.5; }
  .pf-k { flex-shrink: 0; min-width: 76px; color: var(--ink-faint); }
  .pf-v { color: var(--ink); }
  .summary-text { margin: 0; font-size: 13.5px; line-height: 1.65; color: var(--ink); white-space: pre-wrap; }
  .mini { height: 30px; padding: 0 13px; font-size: 12.5px; font-weight: 600; border-radius: var(--radius-sm); border: 1px solid var(--line-strong); background: var(--bg); color: var(--ink-soft); }
  .mini:hover { color: var(--ink); border-color: var(--accent); }
  .mini.primary { background: var(--accent); color: #fff; border-color: var(--accent); }
  .mini.primary:hover { background: var(--accent-ink); }

  .fulltext { border-top: 1px solid var(--line); padding-top: 12px; }
  .ft-summary { font-size: 12px; color: var(--ink-faint); cursor: pointer; list-style: none; }
  .ft-summary::-webkit-details-marker { display: none; }
  .ft-summary::before { content: "▸ "; }
  .fulltext[open] .ft-summary::before { content: "▾ "; }
  .ft-summary:hover { color: var(--ink-soft); }

  .ex-status { margin: 0; font-size: 12.5px; color: var(--ink-faint); }
  .ex-error {
    font-size: 12.5px;
    color: #f7b08a;
    background: rgba(232, 116, 59, 0.12);
    border: 1px solid rgba(232, 116, 59, 0.35);
    border-radius: var(--radius-sm);
    padding: 10px 12px;
    line-height: 1.5;
  }

  .blocks { display: flex; flex-direction: column; gap: 12px; margin-top: 12px; }
  .block { display: flex; flex-direction: column; gap: 3px; scroll-margin: 20px; border-radius: var(--radius-sm); }
  .block.highlight {
    background: var(--accent-tint);
    box-shadow: 0 0 0 8px var(--accent-tint);
    transition: background 0.3s ease, box-shadow 0.3s ease;
  }
  .loc {
    font-family: var(--font-mono);
    font-size: 10.5px;
    color: var(--accent);
    letter-spacing: 0.01em;
  }
  .btext {
    margin: 0;
    font-size: 13px;
    line-height: 1.6;
    color: var(--ink);
    white-space: pre-wrap;
    word-break: break-word;
    user-select: text;
  }

  /* --- overview --- */
  .overview { padding: 20px 18px; }
  .ov-title { margin: 0 0 3px; font-size: 14px; font-weight: 620; color: var(--ink); }
  .ov-sub { margin: 0 0 18px; font-size: 12px; color: var(--ink-faint); }
  .kinds { display: grid; gap: 2px; margin-bottom: 18px; }
  .kind-row { display: flex; align-items: center; gap: 9px; padding: 8px 10px; background: var(--bg); border-radius: var(--radius-sm); }
  .ki { color: var(--accent); display: inline-flex; flex-shrink: 0; }
  .kn { flex: 1; font-size: 12.5px; color: var(--ink); }
  .kc { font-size: 12px; font-weight: 600; color: var(--ink-faint); }
  .ov-hint { margin: 0; font-size: 12px; line-height: 1.55; color: var(--ink-faint); }

  /* --- empty --- */
  .empty { height: 100%; display: flex; flex-direction: column; align-items: center; justify-content: center; text-align: center; gap: 4px; padding: 24px; }
  .glyph { color: var(--ink-faint); opacity: 0.5; margin-bottom: 10px; }
  .title { margin: 0; font-size: 14px; font-weight: 600; color: var(--ink-soft); }
  .note { margin: 0; font-size: 12.5px; line-height: 1.55; color: var(--ink-faint); max-width: 220px; }
</style>
