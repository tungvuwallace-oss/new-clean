<script lang="ts">
  // Office tools (Group 1). Big cards → one tool → 3 steps: pick files,
  // options, run. Every tool writes NEW files next to the inputs; originals
  // are only removed when the user ticks an explicit "replace/trash" option.
  import {
    pickFilesOf,
    pickFolder,
    revealInFileManager,
    toolZip,
    toolExtract,
    toolImagesToPdf,
    toolPdfMerge,
    toolPdfExtract,
    toolPdfSplit,
    toolPdfRotate,
    toolShrinkImages,
    toolOfficeToPdf,
    toolPdfCompress,
    toolWatermark,
    toolCompressTarget,
    toolDossier,
    toolInvoices,
    officeStatus,
    onToolProgress,
    type OfficeStatus,
    type ToolResult,
    type ShrinkResult,
  } from "../bridge";
  import { formatBytes } from "../format";
  import { t, tr } from "../i18n";
  import { recordActivity } from "../stores/activity";
  import { toolRequest } from "../stores/ui";
  import { appMode, aiEnabled, aiModel, ollama } from "../stores/settings";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import TransferPanel from "./TransferPanel.svelte";
  import VaultPanel from "./VaultPanel.svelte";

  type ToolId = "archive" | "img2pdf" | "pdf" | "shrink" | "office" | "pdfsmall" | "dossier" | "watermark" | "transfer" | "vault" | "invoice";
  type Mode =
    | "zip" | "unzip" | "img2pdf" | "merge" | "extract" | "split" | "rotate" | "shrink" | "office" | "pdfsmall"
    | "dossier" | "watermark" | "transfer" | "vault" | "invoice";

  const IMG_EXT = ["jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff", "heic", "heif"];
  const IMG = [{ name: "Ảnh", extensions: IMG_EXT }];
  const IMG_PDF = [{ name: "Ảnh & PDF", extensions: [...IMG_EXT, "pdf"] }];
  const PDF = [{ name: "PDF", extensions: ["pdf"] }];
  const ARCHIVE = [{ name: "File nén", extensions: ["zip", "gz", "tgz", "7z"] }];
  const OFFICE = [{ name: "Word, Excel, PowerPoint", extensions: ["doc", "docx", "odt", "rtf", "txt", "xls", "xlsx", "ods", "csv", "ppt", "pptx", "odp"] }];
  const LO_URL = "https://www.libreoffice.org/download/download-libreoffice/";
  const GS_URL = "https://ghostscript.com/releases/gsdnld.html";

  const CARDS: { id: ToolId; mode: Mode; fg: string; color: string; tint: string }[] = [
    { id: "dossier", mode: "dossier", fg: "#FFD983", color: "#A16207", tint: "rgba(245, 184, 61, 0.18)" },
    { id: "watermark", mode: "watermark", fg: "#FF9EC4", color: "#BE185D", tint: "rgba(236, 72, 153, 0.16)" },
    { id: "transfer", mode: "transfer", fg: "#7DD3FC", color: "#0369A1", tint: "rgba(56, 189, 248, 0.16)" },
    { id: "invoice", mode: "invoice", fg: "#86EFAC", color: "#15803D", tint: "rgba(74, 222, 128, 0.14)" },
    { id: "vault", mode: "vault", fg: "#FDE68A", color: "#3F3F46", tint: "rgba(253, 230, 138, 0.14)" },
    { id: "archive", mode: "zip", fg: "#6EE7A0", color: "#2F6F4F", tint: "rgba(59, 165, 92, 0.16)" },
    { id: "img2pdf", mode: "img2pdf", fg: "#8EC0FF", color: "#2B5FAD", tint: "rgba(92, 162, 247, 0.16)" },
    { id: "pdf", mode: "merge", fg: "#FF8A8A", color: "#B03A2E", tint: "rgba(229, 72, 77, 0.16)" },
    { id: "shrink", mode: "shrink", fg: "#F7B57A", color: "#9A5A1C", tint: "rgba(240, 163, 94, 0.16)" },
    { id: "office", mode: "office", fg: "#8EC0FF", color: "#1F5FA8", tint: "rgba(92, 162, 247, 0.16)" },
    { id: "pdfsmall", mode: "pdfsmall", fg: "#C9B2FF", color: "#6D3FB3", tint: "rgba(167, 139, 250, 0.18)" },
  ];
  const MODES: Record<ToolId, Mode[]> = {
    archive: ["zip", "unzip"],
    img2pdf: ["img2pdf"],
    pdf: ["merge", "extract", "split", "rotate"],
    shrink: ["shrink"],
    office: ["office"],
    pdfsmall: ["pdfsmall"],
    dossier: ["dossier"],
    watermark: ["watermark"],
    transfer: ["transfer"],
    vault: ["vault"],
    invoice: ["invoice"],
  };

  let tool = $state<ToolId | null>(null);
  let mode = $state<Mode>("zip");
  let files = $state<string[]>([]);
  let running = $state(false);
  let prog = $state({ done: 0, total: 0 });
  let result = $state<ToolResult | null>(null);
  let shrinkRes = $state<ShrinkResult | null>(null);
  let error = $state("");

  // options
  let trashOriginals = $state(false);
  let pages = $state("");
  let degrees = $state(90);
  let shrinkSize = $state(1920);
  let quality = $state(82);
  let toJpeg = $state(true);
  let replace = $state(false);
  let pdfLevel = $state<"strong" | "medium" | "light">("medium");
  /** 0 = by level; otherwise maximum bytes. */
  let pdfTarget = $state(0);

  // Watermark / dossier
  const WM_SAMPLES = ["tools.wmSample1", "tools.wmSample2", "tools.wmSample3"];
  let wmText = $state("");
  let wmDate = $state(true);
  let wmColor = $state<"gray" | "red" | "blue">("gray");
  let dosEnhance = $state(true);
  let dosGray = $state(false);
  let dosWm = $state(false);
  let dosTarget = $state(2 * 1024 * 1024);
  let dosName = $state("");
  // Full: read papers by content (OCR on this machine; local AI fills gaps).
  const contentAI = $derived($appMode === "full");
  const aiModelOrNull = $derived($aiEnabled && $ollama.running && $aiModel ? $aiModel : null);
  let dosAutoName = $state(true);
  let invOcr = $state(true);
  const MB = 1024 * 1024;
  const BASE_TARGETS = [500 * 1024, MB, 2 * MB, 5 * MB];
  // A size asked for in the command box ("dưới 3MB") joins the choices.
  let extraTarget = $state(0);
  const TARGETS = $derived(
    extraTarget && !BASE_TARGETS.includes(extraTarget) ? [...BASE_TARGETS, extraTarget].sort((a, b) => a - b) : BASE_TARGETS,
  );
  function sizeLabel(b: number): string {
    return b >= MB ? `${Math.round((b / MB) * 10) / 10} MB` : `${Math.round(b / 1024)} KB`;
  }
  function today(): string {
    const d = new Date();
    return `${String(d.getDate()).padStart(2, "0")}/${String(d.getMonth() + 1).padStart(2, "0")}/${d.getFullYear()}`;
  }
  const wmFinal = $derived(
    (wmText.trim() + (wmText.trim() && wmDate ? ` — ${today()}` : "")).normalize("NFC"),
  );

  // Helper programs for Word→PDF (LibreOffice / MS Office) and strong PDF compression (Ghostscript).
  let helpers = $state<OfficeStatus | null>(null);
  let checking = $state(false);
  async function checkHelpers() {
    checking = true;
    try {
      helpers = await officeStatus();
    } catch {
      helpers = { soffice: null, ms_office: [], gs: null };
    } finally {
      checking = false;
    }
  }
  const canConvert = $derived(!!helpers && (!!helpers.soffice || helpers.ms_office.length > 0));

  const single = $derived(mode === "extract" || mode === "split" || mode === "rotate");
  const ordered = $derived(mode === "merge" || mode === "img2pdf" || mode === "dossier");
  const filters = $derived(
    mode === "unzip" ? ARCHIVE
    : mode === "img2pdf" || mode === "shrink" ? IMG
    : mode === "dossier" || mode === "watermark" ? IMG_PDF
    : mode === "invoice"
      ? contentAI && invOcr
        ? [{ name: "Hoá đơn (XML, PDF, ảnh)", extensions: ["xml", "pdf", "jpg", "jpeg", "png", "heic", "webp"] }]
        : [{ name: "Hoá đơn XML", extensions: ["xml"] }]
    : mode === "office" ? OFFICE
    : mode === "zip" ? undefined
    : PDF,
  );
  const canRun = $derived(
    !running &&
      (mode !== "office" || canConvert) &&
      files.length > 0 &&
      (mode !== "merge" || files.length >= 2) &&
      (mode !== "extract" || pages.trim().length > 0) &&
      (mode !== "watermark" || wmText.trim().length > 0) &&
      (mode !== "dossier" || !dosWm || wmText.trim().length > 0),
  );

  function baseName(p: string): string {
    return p.split(/[\\/]/).filter(Boolean).pop() ?? p;
  }
  function dirName(p: string): string {
    const parts = p.split(/[\\/]/);
    parts.pop();
    return parts.join("/") || p;
  }

  function openTool(id: ToolId, m: Mode) {
    tool = id;
    setMode(m);
    if (id === "office" || id === "pdfsmall") void checkHelpers();
  }
  // Opened from the home screen / command box with a specific tool.
  $effect(() => {
    const r = $toolRequest;
    if (r) {
      toolRequest.set(null);
      openTool(r.tool as ToolId, r.mode as Mode);
      if (r.opts?.target) {
        extraTarget = r.opts.target;
        if (r.mode === "dossier") dosTarget = r.opts.target;
        else pdfTarget = r.opts.target;
      }
      if (r.opts?.text) wmText = r.opts.text;
    }
  });

  function setMode(m: Mode) {
    mode = m;
    files = [];
    resetResult();
  }
  function resetResult() {
    result = null;
    shrinkRes = null;
    error = "";
  }
  function back() {
    tool = null;
    files = [];
    resetResult();
  }

  async function addFiles() {
    const picked = await pickFilesOf(filters, !single);
    if (!picked.length) return;
    resetResult();
    files = single ? picked.slice(0, 1) : [...files, ...picked.filter((p) => !files.includes(p))];
  }
  async function addFolder() {
    const p = await pickFolder();
    if (!p || files.includes(p)) return;
    resetResult();
    files = [...files, p];
  }
  function move(i: number, d: -1 | 1) {
    const j = i + d;
    if (j < 0 || j >= files.length) return;
    const next = [...files];
    [next[i], next[j]] = [next[j], next[i]];
    files = next;
  }
  function removeAt(i: number) {
    files = files.filter((_, k) => k !== i);
  }

  async function run() {
    if (!canRun) return;
    running = true;
    resetResult();
    prog = { done: 0, total: files.length };
    const unlisten = await onToolProgress((p) => (prog = p));
    try {
      if (mode === "shrink") {
        const r = await toolShrinkImages(files, { max_side: shrinkSize, quality, to_jpeg: toJpeg }, replace);
        shrinkRes = r;
        const before = r.files.reduce((s, f) => s + f.before, 0);
        const after = r.files.reduce((s, f) => s + f.after, 0);
        if (r.files.length)
          record(r.files[0].output, r.files.length, tr("tools.hist_shrink", { n: r.files.length, saved: formatBytes(before - after) }));
      } else {
        const r =
          mode === "zip" ? await toolZip(files, trashOriginals)
          : mode === "unzip" ? await toolExtract(files)
          : mode === "img2pdf" ? await toolImagesToPdf(files)
          : mode === "merge" ? await toolPdfMerge(files)
          : mode === "extract" ? await toolPdfExtract(files[0], pages)
          : mode === "split" ? await toolPdfSplit(files[0])
          : mode === "office" ? await toolOfficeToPdf(files)
          : mode === "pdfsmall" ? (pdfTarget > 0 ? await toolCompressTarget(files, pdfTarget) : await toolPdfCompress(files, pdfLevel))
          : mode === "watermark" ? await toolWatermark(files, { text: wmFinal, color: wmColor })
          : mode === "invoice" ? await toolInvoices(files, { ocr: contentAI && invOcr, model: aiModelOrNull })
          : mode === "dossier"
            ? await toolDossier(files, {
                enhance: dosEnhance,
                grayscale: dosGray,
                watermark: dosWm ? { text: wmFinal, color: wmColor } : null,
                target_bytes: dosTarget > 0 ? dosTarget : null,
                name: dosName.trim() || undefined,
                auto_name: contentAI && dosAutoName,
                model: aiModelOrNull,
              })
          : await toolPdfRotate(files[0], degrees, pages);
        result = r;
        if (r.outputs.length) record(r.outputs[0], r.count, `${$t("tools.m_" + mode)} → ${baseName(r.outputs[0])}`);
      }
    } catch (e) {
      error = tr("tools.error", { err: String(e) });
    } finally {
      unlisten();
      running = false;
    }
  }

  function record(output: string, count: number, note: string) {
    recordActivity({ kind: "tool", folder: dirName(output), count, note });
  }

  const resultLine = $derived.by(() => {
    if (!result) return "";
    const p = { n: result.count, in: formatBytes(result.bytes_in), out: formatBytes(result.bytes_out) };
    if (mode === "invoice") {
      const r = result as ToolResult & { duplicates?: number; total_text?: string; ocr_count?: number };
      const line = tr("tools.res_invoice", { n: r.count, dup: r.duplicates ?? 0, total: r.total_text ?? "0" });
      return r.ocr_count ? `${line} ${tr("tools.res_invoiceOcr", { n: r.ocr_count })}` : line;
    }
    if (mode === "pdfsmall" && pdfTarget > 0) return tr("tools.res_target", { ...p, target: sizeLabel(pdfTarget) });
    return tr("tools.res_" + mode, p);
  });
  const shrinkLine = $derived.by(() => {
    if (!shrinkRes || !shrinkRes.files.length) return "";
    const before = shrinkRes.files.reduce((s, f) => s + f.before, 0);
    const after = shrinkRes.files.reduce((s, f) => s + f.after, 0);
    return tr("tools.res_shrink", {
      n: shrinkRes.files.length,
      in: formatBytes(before),
      out: formatBytes(after),
      saved: formatBytes(before - after),
    });
  });
  const skippedList = $derived(result?.skipped ?? shrinkRes?.skipped ?? []);
  const outputs = $derived(result?.outputs ?? shrinkRes?.files.map((f) => f.output) ?? []);
  const done = $derived(!!result || (!!shrinkRes && shrinkRes.files.length > 0));
  const card = $derived(CARDS.find((c) => c.id === tool));
</script>

<div class="tools">
  <div class="inner">
    {#if !tool}
      <header class="head">
        <h1>{$t("tools.title")}</h1>
        <p class="sub">{$t("tools.sub")}</p>
      </header>
      <div class="grid">
        {#each CARDS as c (c.id)}
          <div class="card">
            <span class="ic" style:color={c.fg} style:background={c.tint} aria-hidden="true">
              {#if c.id === "invoice"}
                <svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M6 3h12v18l-3-2-3 2-3-2-3 2z"></path><path d="M9 8h6M9 12h6M9 16h3"></path></svg>
              {:else if c.id === "transfer"}
                <svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="5" width="12" height="9" rx="1.5"></rect><path d="M5 18h6"></path><rect x="16" y="6" width="6" height="12" rx="1.5"></rect><path d="M8 3c2.5-1.3 5.5-1.3 8 0"></path></svg>
              {:else if c.id === "vault"}
                <svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2"></rect><circle cx="12" cy="12" r="3.2"></circle><path d="M12 8.8V7M12 17v-1.8M15.2 12H17M7 12h1.8M7 20v1.5M17 20v1.5"></path></svg>
              {:else if c.id === "dossier"}
                <svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="6" width="13" height="15" rx="2"></rect><path d="M7 3h10a2 2 0 0 1 2 2v13"></path><circle cx="9.5" cy="12" r="2"></circle><path d="M6.5 17.5c.6-1.6 1.7-2.4 3-2.4s2.4.8 3 2.4"></path></svg>
              {:else if c.id === "watermark"}
                <svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2"></rect><path d="m6 16 12-8"></path><path d="m6 11 6-4M12 17l6-4"></path></svg>
              {:else if c.id === "archive"}
                <svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="3" width="16" height="18" rx="2"></rect><path d="M12 3v2M12 7v2M12 11v2"></path><rect x="10" y="14" width="4" height="4" rx="1"></rect></svg>
              {:else if c.id === "img2pdf"}
                <svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="5" width="11" height="9" rx="1.5"></rect><path d="m3 12 3-3 3 3"></path><path d="M14 9h2l4 4v7H10v-4"></path><path d="M16 9v4h4"></path></svg>
              {:else if c.id === "pdf"}
                <svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M6 3h8l4 4v14H6z"></path><path d="M14 3v4h4"></path><path d="M9 13h6M9 17h4"></path></svg>
              {:else if c.id === "office"}
                <svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 4h7v16H4z"></path><path d="M6.5 8l1 5 1-5"></path><path d="M14 12h6M17 9l3 3-3 3"></path></svg>
              {:else if c.id === "pdfsmall"}
                <svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M6 3h8l4 4v14H6z"></path><path d="M14 3v4h4"></path><path d="M12 10v7M9.5 14.5 12 17l2.5-2.5"></path></svg>
              {:else}
                <svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="2"></rect><path d="M9 9h6v6H9z"></path><path d="M3 9h3M18 9h3M3 15h3M18 15h3"></path></svg>
              {/if}
            </span>
            <h2>{$t("tools." + c.id)}</h2>
            <p>{$t("tools." + c.id + "Desc")}</p>
            <button class="big" style:background={c.color} onclick={() => openTool(c.id, c.mode)}>{$t("tools.open")}</button>
          </div>
        {/each}
      </div>
      <p class="safe">{$t("tools.safeNote")}</p>
    {:else}
      <button class="back" onclick={back}>{$t("tools.back")}</button>
      <h1>{$t("tools." + tool)}</h1>
      {#if tool === "transfer"}
        <TransferPanel />
      {:else if tool === "vault"}
        <VaultPanel />
      {:else}

      {#if MODES[tool].length > 1}
        <div class="modes" role="radiogroup" aria-label={$t("tools." + tool)}>
          {#each MODES[tool] as m (m)}
            <button class="mode" class:on={mode === m} role="radio" aria-checked={mode === m} disabled={running} onclick={() => setMode(m)}>
              {$t("tools.m_" + m)}
            </button>
          {/each}
        </div>
      {/if}

      {#if tool === "office" || tool === "pdfsmall"}
        {#if !helpers || checking}
          <p class="hint">{$t("tools.checking")}</p>
        {:else if tool === "office"}
          {#if helpers.soffice}
            <div class="box ok slim">{$t("tools.usingLO")}</div>
          {:else if helpers.ms_office.length}
            <div class="box ok slim">{$t("tools.usingMS")}</div>
          {:else}
            <div class="box warnbox">
              <p><strong>{$t("tools.needLO")}</strong></p>
              <p>{$t("tools.needLODesc")}</p>
              <div class="pick-row">
                <button class="pick" onclick={() => openUrl(LO_URL)}>{$t("tools.getLO")}</button>
                <button class="pick ghost" onclick={checkHelpers}>{$t("tools.recheck")}</button>
              </div>
            </div>
          {/if}
        {:else if helpers.gs}
          <div class="box ok slim">{$t("tools.usingGS")}</div>
        {:else}
          <div class="box warnbox">
            <p>{$t("tools.basicCompress")}</p>
            <div class="pick-row">
              <button class="pick ghost" onclick={() => openUrl(GS_URL)}>{$t("tools.getGS")}</button>
              <button class="pick ghost" onclick={checkHelpers}>{$t("tools.recheck")}</button>
            </div>
          </div>
        {/if}
      {/if}

      <section class="step">
        <h3>{$t("tools.step1")}</h3>
        <div class="pick-row">
          <button class="pick" onclick={addFiles} disabled={running}>{single && files.length ? $t("tools.change") : $t("tools.pickFiles")}</button>
          {#if mode === "zip" || mode === "invoice"}
            <button class="pick ghost" onclick={addFolder} disabled={running}>{$t("tools.pickFolder")}</button>
          {/if}
        </div>
        {#if files.length === 0}
          <p class="hint">{$t("tools.none")}</p>
        {:else}
          <ol class="files">
            {#each files as f, i (f)}
              <li>
                <span class="fname" title={f}>{baseName(f)}</span>
                {#if ordered && files.length > 1}
                  <button class="mini" aria-label={$t("tools.up")} disabled={i === 0 || running} onclick={() => move(i, -1)}>↑</button>
                  <button class="mini" aria-label={$t("tools.down")} disabled={i === files.length - 1 || running} onclick={() => move(i, 1)}>↓</button>
                {/if}
                <button class="mini" aria-label={$t("tools.remove")} disabled={running} onclick={() => removeAt(i)}>✕</button>
              </li>
            {/each}
          </ol>
          {#if ordered && files.length > 1}<p class="hint">{$t("tools.orderHint")}</p>{/if}
          {#if mode === "merge" && files.length < 2}<p class="hint warn">{$t("tools.needTwo")}</p>{/if}
        {/if}
      </section>

      <section class="step">
        <h3>{$t("tools.step2")}</h3>
        {#if mode === "zip"}
          <label class="check"><input type="checkbox" bind:checked={trashOriginals} disabled={running} /> {$t("tools.trashOriginals")}</label>
        {:else if mode === "extract"}
          <label class="field">
            <span>{$t("tools.pages")}</span>
            <input type="text" bind:value={pages} placeholder={$t("tools.pagesPh")} disabled={running} />
          </label>
        {:else if mode === "rotate"}
          <div class="choices" role="radiogroup" aria-label={$t("tools.m_rotate")}>
            {#each [90, 180, 270] as d (d)}
              <label class="choice" class:on={degrees === d}>
                <input type="radio" name="deg" value={d} bind:group={degrees} disabled={running} />
                {$t("tools.deg" + d)}
              </label>
            {/each}
          </div>
          <label class="field">
            <span>{$t("tools.rotPages")}</span>
            <input type="text" bind:value={pages} placeholder={$t("tools.pagesPh")} disabled={running} />
          </label>
        {:else if mode === "shrink"}
          <p class="opt-label">{$t("tools.size")}</p>
          <div class="choices" role="radiogroup" aria-label={$t("tools.size")}>
            {#each [1920, 1280, 0] as s (s)}
              <label class="choice" class:on={shrinkSize === s}>
                <input type="radio" name="size" value={s} bind:group={shrinkSize} disabled={running} />
                {$t("tools.size" + s)}
              </label>
            {/each}
          </div>
          <p class="opt-label">{$t("tools.quality")}</p>
          <div class="choices" role="radiogroup" aria-label={$t("tools.quality")}>
            <label class="choice" class:on={quality === 82}><input type="radio" name="q" value={82} bind:group={quality} disabled={running} />{$t("tools.qHigh")}</label>
            <label class="choice" class:on={quality === 70}><input type="radio" name="q" value={70} bind:group={quality} disabled={running} />{$t("tools.qMid")}</label>
          </div>
          <label class="check"><input type="checkbox" bind:checked={toJpeg} disabled={running} /> {$t("tools.toJpeg")}</label>
          <label class="check"><input type="checkbox" bind:checked={replace} disabled={running} /> {$t("tools.replace")}</label>
        {:else if mode === "watermark" || mode === "dossier"}
          {#if mode === "dossier"}
            <label class="check"><input type="checkbox" bind:checked={dosEnhance} disabled={running} /> {$t("tools.dosEnhance")}</label>
            <label class="check"><input type="checkbox" bind:checked={dosGray} disabled={running} /> {$t("tools.dosGray")}</label>
            <p class="opt-label">{$t("tools.dosTarget")}</p>
            <div class="choices" role="radiogroup" aria-label={$t("tools.dosTarget")}>
              {#each [...TARGETS, 0] as tb (tb)}
                <label class="choice" class:on={dosTarget === tb}>
                  <input type="radio" name="dtarget" value={tb} bind:group={dosTarget} disabled={running} />
                  {tb > 0 ? tr("tools.under", { size: sizeLabel(tb) }) : $t("tools.noLimit")}
                </label>
              {/each}
            </div>
            <label class="field wide">
              <span>{$t("tools.dosName")}</span>
              <input type="text" bind:value={dosName} placeholder={$t(contentAI && dosAutoName ? "tools.dosNamePhAuto" : "tools.dosNamePh")} disabled={running} />
            </label>
            {#if contentAI}
              <label class="check"><input type="checkbox" bind:checked={dosAutoName} disabled={running} /> {$t("tools.dosAutoName")}</label>
            {/if}
            <label class="check"><input type="checkbox" bind:checked={dosWm} disabled={running} /> {$t("tools.dosWm")}</label>
          {/if}
          {#if mode === "watermark" || dosWm}
            <label class="field wide">
              <span>{$t("tools.wmText")}</span>
              <input type="text" bind:value={wmText} placeholder={$t("tools.wmPh")} disabled={running} />
            </label>
            <div class="samples">
              {#each WM_SAMPLES as k (k)}
                <button type="button" class="sample" disabled={running} onclick={() => (wmText = $t(k))}>{$t(k)}</button>
              {/each}
            </div>
            <label class="check"><input type="checkbox" bind:checked={wmDate} disabled={running} /> {tr("tools.wmDate", { date: today() })}</label>
            <div class="choices" role="radiogroup" aria-label={$t("tools.wmColor")}>
              {#each ["gray", "red", "blue"] as c (c)}
                <label class="choice" class:on={wmColor === c}>
                  <input type="radio" name="wmc" value={c} bind:group={wmColor} disabled={running} />
                  <span class="swatch sw-{c}"></span>{$t("tools.wmc_" + c)}
                </label>
              {/each}
            </div>
            {#if wmFinal}<p class="wm-preview">“{wmFinal}”</p>{/if}
          {/if}
        {:else if mode === "invoice"}
          <p class="hint">{$t("tools.invoiceHow")}</p>
          {#if contentAI}
            <label class="check"><input type="checkbox" bind:checked={invOcr} disabled={running} /> {$t("tools.invoiceOcr")}</label>
            {#if invOcr}<p class="hint">{$t("tools.invoiceOcrHint")}</p>{/if}
          {/if}
        {:else if mode === "pdfsmall"}
          <p class="opt-label">{$t("tools.pdfGoal")}</p>
          <div class="choices" role="radiogroup" aria-label={$t("tools.pdfGoal")}>
            <label class="choice" class:on={pdfTarget === 0}><input type="radio" name="ptarget" value={0} bind:group={pdfTarget} disabled={running} />{$t("tools.byLevel")}</label>
            {#each TARGETS as tb (tb)}
              <label class="choice" class:on={pdfTarget === tb}>
                <input type="radio" name="ptarget" value={tb} bind:group={pdfTarget} disabled={running} />
                {tr("tools.under", { size: sizeLabel(tb) })}
              </label>
            {/each}
          </div>
          {#if pdfTarget === 0 && helpers?.gs}
          <div class="choices" role="radiogroup" aria-label={$t("tools.pdfLevel")}>
            {#each ["strong", "medium", "light"] as l (l)}
              <label class="choice" class:on={pdfLevel === l}>
                <input type="radio" name="lvl" value={l} bind:group={pdfLevel} disabled={running} />
                {$t("tools.lvl_" + l)}
              </label>
            {/each}
          </div>
          {/if}
        {:else}
          <p class="hint">{$t("tools.noOptions")}</p>
        {/if}
      </section>

      <section class="step">
        <h3>{$t("tools.step3")}</h3>
        <button class="big run" style:background={card?.color} onclick={run} disabled={!canRun}>
          {running ? $t("tools.running", { done: prog.done, total: prog.total }) : $t("tools.run_" + mode)}
        </button>
        {#if running && prog.total > 0}
          <div class="prog"><div class="bar" style:width={`${Math.round((prog.done / prog.total) * 100)}%`}></div></div>
        {/if}
        {#if !running && !done && !error}<p class="hint">{$t("tools.safeNote")}</p>{/if}
      </section>

      {#if error}
        <div class="box fail" role="alert">{error}</div>
      {/if}

      {#if done}
        <div class="box ok" role="status">
          <p class="ok-title">{$t("tools.done")}</p>
          <p>{mode === "shrink" ? shrinkLine : resultLine}</p>
          {#if (mode === "zip" && trashOriginals) || (mode === "shrink" && replace)}<p>{$t("tools.trashedNote")}</p>{/if}
          <ul class="outs">
            {#each outputs.slice(0, 20) as o (o)}
              <li>
                <span class="fname" title={o}>{baseName(o)}</span>
                <button class="reveal" onclick={() => revealInFileManager(o)}>{$t("tools.reveal")}</button>
              </li>
            {/each}
          </ul>
          {#if outputs.length > 20}<p class="hint">{$t("tools.moreOutputs", { n: outputs.length - 20 })}</p>{/if}
          <button class="pick ghost" onclick={() => { files = []; resetResult(); }}>{$t("tools.again")}</button>
        </div>
      {/if}

      {#if skippedList.length}
        <div class="box warnbox">
          <p>{$t("tools.skipped", { n: skippedList.length })}</p>
          <ul>
            {#each skippedList.slice(0, 20) as s (s.path)}
              <li><strong>{baseName(s.path)}</strong> — {s.reason}</li>
            {/each}
          </ul>
        </div>
      {/if}
      {/if}
    {/if}
  </div>
</div>

<style>
  .tools { height: 100%; overflow: auto; background: var(--bg); }
  .inner { max-width: 960px; margin: 0 auto; padding: 36px 32px 48px; }
  .head { margin-bottom: 24px; }
  h1 { margin: 0 0 8px; font-size: 30px; font-weight: 700; letter-spacing: -0.02em; color: var(--ink); }
  .sub { margin: 0; font-size: 16px; line-height: 1.5; color: var(--ink-soft); max-width: 640px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(260px, 1fr)); gap: 18px; }
  .card { display: flex; flex-direction: column; gap: 12px; padding: 24px; background: var(--panel); border: 1px solid var(--line); border-radius: 20px; }
  .ic { width: 60px; height: 60px; border-radius: 16px; display: inline-flex; align-items: center; justify-content: center; }
  .card h2 { margin: 0; font-size: 22px; font-weight: 700; color: var(--ink); }
  .card p { margin: 0; font-size: 15.5px; line-height: 1.5; color: var(--ink-soft); flex: 1; }
  .big { min-height: 52px; padding: 0 22px; border: none; border-radius: 14px; color: #fff; font-size: 17px; font-weight: 700; cursor: pointer; }
  .big:disabled { opacity: 0.5; cursor: default; }
  .safe { margin-top: 20px; font-size: 14px; color: var(--ink-soft); }
  .back { margin: 0 0 10px; background: none; border: none; font-size: 15px; font-weight: 600; color: var(--ink-soft); cursor: pointer; padding: 6px 0; }
  .back:hover { color: var(--accent-ink); }
  .modes { display: inline-flex; flex-wrap: wrap; gap: 4px; padding: 4px; border: 1px solid var(--line); border-radius: 14px; background: var(--panel); margin: 8px 0 18px; }
  .mode { min-height: 42px; padding: 0 16px; border: none; border-radius: 10px; background: none; font-size: 15.5px; font-weight: 600; color: var(--ink-soft); cursor: pointer; }
  .mode.on { background: var(--accent); color: #fff; }
  .step { background: var(--panel); border: 1px solid var(--line); border-radius: 18px; padding: 20px 22px; margin-bottom: 14px; display: flex; flex-direction: column; gap: 12px; }
  .step h3 { margin: 0; font-size: 17px; font-weight: 700; color: var(--ink); }
  .pick-row { display: flex; gap: 10px; flex-wrap: wrap; }
  .pick { min-height: 48px; padding: 0 20px; border-radius: 12px; border: none; background: var(--accent); color: #fff; font-size: 16px; font-weight: 600; cursor: pointer; }
  .pick.ghost { background: var(--panel); color: var(--ink); border: 1.5px solid var(--line-strong); }
  .pick:disabled { opacity: 0.5; }
  .hint { margin: 0; font-size: 14.5px; color: var(--ink-soft); }
  .hint.warn { color: #9A5A1C; }
  .files { margin: 0; padding: 0 0 0 22px; display: flex; flex-direction: column; gap: 6px; }
  .files li { font-size: 15.5px; color: var(--ink); }
  .files li { display: list-item; }
  .files li > * { vertical-align: middle; }
  .fname { display: inline-block; max-width: 560px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; margin-right: 8px; }
  .mini { min-width: 36px; height: 36px; border: 1px solid var(--line); border-radius: 9px; background: var(--bg); color: var(--ink-soft); font-size: 15px; cursor: pointer; margin-left: 4px; }
  .mini:disabled { opacity: 0.4; cursor: default; }
  .check { display: flex; gap: 10px; align-items: flex-start; font-size: 15.5px; line-height: 1.45; color: var(--ink); }
  .check input { width: 20px; height: 20px; margin-top: 2px; accent-color: var(--accent); flex-shrink: 0; }
  .field { display: flex; flex-direction: column; gap: 6px; font-size: 15.5px; color: var(--ink); }
  .field input { height: 46px; padding: 0 14px; border: 1.5px solid var(--line-strong); border-radius: 12px; font-size: 16px; background: var(--bg); color: var(--ink); max-width: 320px; }
  .opt-label { margin: 4px 0 0; font-size: 15px; font-weight: 600; color: var(--ink); }
  .choices { display: flex; flex-wrap: wrap; gap: 8px; }
  .choice { display: inline-flex; align-items: center; gap: 8px; min-height: 46px; padding: 0 16px; border: 1.5px solid var(--line-strong); border-radius: 12px; font-size: 15.5px; color: var(--ink); cursor: pointer; background: var(--bg); }
  .choice.on { border-color: var(--accent); background: var(--accent-tint); }
  .choice input { accent-color: var(--accent); width: 18px; height: 18px; margin: 0; }
  .run { align-self: flex-start; min-width: 240px; min-height: 58px; font-size: 18px; }
  .prog { height: 8px; border-radius: 4px; background: var(--line); overflow: hidden; }
  .bar { height: 100%; background: var(--accent); transition: width 0.2s; }
  .box { border-radius: 16px; padding: 18px 20px; margin-bottom: 14px; font-size: 15.5px; line-height: 1.5; }
  .box p { margin: 0 0 6px; }
  .box.slim { padding: 12px 16px; font-size: 15px; }
  .box.ok { background: color-mix(in srgb, #2F6F4F 10%, var(--panel)); border: 1.5px solid color-mix(in srgb, #2F6F4F 40%, transparent); color: var(--ink); }
  .ok-title { font-size: 20px; font-weight: 700; }
  .box.fail { background: color-mix(in srgb, #c0392b 10%, var(--panel)); border: 1.5px solid color-mix(in srgb, #c0392b 35%, transparent); color: #a5281b; }
  .box.warnbox { background: color-mix(in srgb, #D97706 10%, var(--panel)); border: 1.5px solid color-mix(in srgb, #D97706 35%, transparent); }
  .box ul { margin: 6px 0 0; padding-left: 20px; }
  .outs { list-style: none; padding: 0 !important; display: flex; flex-direction: column; gap: 6px; margin: 8px 0 12px !important; }
  .outs li { display: flex; align-items: center; gap: 10px; }
  .reveal { min-height: 36px; padding: 0 12px; border: 1px solid var(--line-strong); border-radius: 9px; background: var(--panel); font-size: 14px; color: var(--ink); cursor: pointer; }
  .field.wide input { max-width: 100%; width: 100%; }
  .samples { display: flex; flex-wrap: wrap; gap: 8px; }
  .sample { min-height: 38px; padding: 0 12px; border-radius: 10px; border: 1px dashed var(--line-strong); background: var(--bg); color: var(--ink-soft); font-size: 14px; cursor: pointer; text-align: left; }
  .sample:hover { color: var(--ink); border-color: var(--accent); }
  .swatch { width: 14px; height: 14px; border-radius: 4px; display: inline-block; }
  .sw-gray { background: #8a8a8a; }
  .sw-red { background: #e05252; }
  .sw-blue { background: #4a7bea; }
  .wm-preview { margin: 0; padding: 10px 14px; border-radius: 10px; background: var(--bg); font-size: 15px; font-weight: 600; color: #f0a6a6; transform: rotate(-2deg); align-self: flex-start; }
</style>
