<script lang="ts">
  import {
    pickFolder,
    scanFilesDeep,
    findDuplicates,
    findSimilarImages,
    zaloFolders,
    downloadsFolder,
    onSimilarProgress,
    moveToTrash,
    revealInFileManager,
    osPlatform,
    type FileMeta,
    type SimilarImage,
  } from "../bridge";
  import { history, initActivity, recordActivity, clearHistory, type Activity } from "../stores/activity";
  import { cleanRequest, type CleanView } from "../stores/ui";
  import { formatBytes } from "../format";
  import { t, tr } from "../i18n";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { convertFileSrc } from "@tauri-apps/api/core";
  import { onMount } from "svelte";

  let isMac = $state(true);
  onMount(async () => {
    void initActivity();
    void zaloFolders().then((z) => (zalo = z));
    isMac = (await osPlatform()) === "macos";
  });

  /** Thumbnail URL for a local file (empty outside Tauri, e.g. browser preview). */
  function thumbSrc(path: string): string {
    try {
      return convertFileSrc(path);
    } catch {
      return "";
    }
  }

  function openFDA() {
    // Deep-link to the Full Disk Access pane in System Settings (macOS).
    void openUrl("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles");
  }

  const BIG = 50 * 1024 * 1024; // 50 MB
  const OLD_DAYS = 365; // "old" = not modified in a year
  const nowSec = Math.floor(Date.now() / 1000);

  // Junk / temp files: safe-to-remove system + editor leftovers.
  const JUNK_RE = /(^\.DS_Store$)|(^~\$)|(\.tmp$)|(\.temp$)|(^Thumbs\.db$)|(^desktop\.ini$)|(\.crdownload$)|(\.part$)|(^\.localized$)/i;

  let folder = $state<string | null>(null);
  let files = $state<FileMeta[]>([]);
  let emptyDirs = $state<string[]>([]);
  let truncated = $state(false);
  let skippedProtected = $state(0);
  let scanning = $state(false);
  let analyzing = $state(false);
  let view = $state<"suggest" | "big" | "dupes" | "old" | "junk" | "types" | "empty" | "similar" | "history" | "blurry" | "dark" | "shots">("suggest");
  let blurryImgs = $state<SimilarImage[]>([]);
  let darkImgs = $state<SimilarImage[]>([]);
  // Screenshots: recognised by name/folder (macOS names are NFD → normalise).
  const SHOT_RE = /(screenshot|screen shot|screen_shot|screencapture|anh chup man hinh|chup man hinh|capture d.ecran|bildschirmfoto)|(^|[\\/])screenshots([\\/]|$)/i;
  const plain = (s: string) => s.normalize("NFD").replace(/[\u0300-\u036f]/g, "").replace(/đ/gi, "d").toLowerCase();
  const shots = $derived(files.filter((f) => IMG_ANY_RE.test(f.name) && SHOT_RE.test(plain(f.path))).sort((a, b) => b.size - a.size));
  const shotsTotal = $derived(shots.reduce((n, f) => n + f.size, 0));
  let zalo = $state<{ path: string; size: number; label: string }[]>([]);
  let selected = $state<Record<string, boolean>>({});
  let dupeGroups = $state<{ key: string; files: FileMeta[] }[]>([]);
  let dupeError = $state("");

  // Similar images (perceptual hash) — on demand, it decodes every photo.
  let simState = $state<"idle" | "running" | "done" | "error">("idle");
  let simProg = $state({ done: 0, total: 0 });
  let simInfo = $state({ scanned: 0, failed: 0, truncated: false });
  let simErr = $state("");
  let similarRaw = $state<{ files: SimilarImage[] }[]>([]);
  const IMG_ANY_RE = /\.(jpe?g|png|webp|gif|bmp|tiff?)$/i;
  const imageCount = $derived(files.reduce((n, f) => n + (IMG_ANY_RE.test(f.name) ? 1 : 0), 0));
  // Extra byte-identical copies are already offered under "Duplicates" — hide
  // them here so the same file is not suggested twice.
  const similarGroups = $derived.by(() => {
    const extraCopies = new Set(dupeGroups.flatMap((g) => g.files.slice(1).map((f) => f.path)));
    return similarRaw
      .map((g) => ({ files: g.files.filter((f) => !extraCopies.has(f.path)) }))
      .filter((g) => g.files.length > 1);
  });
  const similarReclaim = $derived(similarGroups.reduce((s, g) => s + g.files.slice(1).reduce((a, f) => a + f.size, 0), 0));
  const similarCount = $derived(similarGroups.reduce((s, g) => s + g.files.length - 1, 0));
  let previewPath = $state<string | null>(null);

  const bigFiles = $derived([...files].filter((f) => f.size >= BIG).sort((a, b) => b.size - a.size));
  const bigTotal = $derived(bigFiles.reduce((s, f) => s + f.size, 0));
  const junkFiles = $derived([...files].filter((f) => JUNK_RE.test(f.name)).sort((a, b) => b.size - a.size));
  const junkTotal = $derived(junkFiles.reduce((s, f) => s + f.size, 0));
  const oldFiles = $derived(
    [...files]
      .filter((f) => f.mtime && f.mtime > 0 && nowSec - f.mtime > OLD_DAYS * 86400)
      .sort((a, b) => (a.mtime ?? 0) - (b.mtime ?? 0)),
  );
  const oldTotal = $derived(oldFiles.reduce((s, f) => s + f.size, 0));
  const dupeReclaim = $derived(
    dupeGroups.reduce((s, g) => s + g.files.slice(1).reduce((a, f) => a + f.size, 0), 0),
  );
  const dupeCount = $derived(dupeGroups.reduce((s, g) => s + g.files.length - 1, 0));
  const selectedPaths = $derived(Object.keys(selected).filter((p) => selected[p]));
  // O(1) size lookup (files can be tens of thousands; find() per row was O(n·m)).
  const sizeByPath = $derived(new Map(files.map((f) => [f.path, f.size])));
  const selectedSize = $derived(selectedPaths.reduce((s, p) => s + (sizeByPath.get(p) ?? 0), 0));
  const folderName = $derived(folder ? folder.split(/[\\/]/).filter(Boolean).pop() ?? folder : "");

  // "Dọn nhanh" on the home screen asks us to scan a folder (Downloads) directly.
  $effect(() => {
    const req = $cleanRequest;
    if (req) {
      cleanRequest.set(null);
      void chooseFolder(req.folder, req.view);
    }
  });

  let cmdNote = $state("");
  async function chooseFolder(given?: string, want?: CleanView) {
    cmdNote = "";
    const path = given ?? (await pickFolder());
    if (!path) return;
    folder = path;
    scanning = true;
    selected = {};
    dupeGroups = [];
    dupeError = "";
    similarRaw = [];
    blurryImgs = [];
    darkImgs = [];
    simState = "idle";
    trashMsg = "";
    view = "suggest";
    try {
      const r = await scanFilesDeep(path);
      files = r.files;
      emptyDirs = r.empty_dirs;
      truncated = r.truncated;
      skippedProtected = r.skipped_protected;
    } catch (e) {
      files = [];
      emptyDirs = [];
      trashMsg = tr("cl.trashError", { err: String(e) });
      trashFail = true;
      return;
    } finally {
      scanning = false;
    }
    const dupes = analyzeDupes();
    if (want) await openView(want, dupes);
  }

  // Command box: "tìm ảnh mờ trong Tải về" → scan, then open that list directly.
  // Nothing found → stay on the suggestions with a plain note instead of an empty list.
  async function openView(v: CleanView, dupes: Promise<void>) {
    let found = true;
    if (v === "dupes") { await dupes; found = dupeGroups.length > 0; if (found) goDupes(); }
    else if (v === "big") goBig();
    else if (v === "old") goOld();
    else if (v === "junk") { found = junkFiles.length > 0; if (found) goJunk(); }
    else if (v === "empty") { found = emptyDirs.length > 0; if (found) goEmpty(); }
    else if (v === "shots") { found = shots.length > 0; if (found) goList("shots"); }
    else {
      await runSimilar();
      if (simState !== "done") return;
      if (v === "similar") { found = similarGroups.length > 0; if (found) goSimilar(); }
      else { found = (v === "blurry" ? blurryImgs : darkImgs).length > 0; if (found) goList(v); }
    }
    if (!found) {
      cmdNote = tr("cl.noneFound", { what: $t("cl.what_" + v), folder: folderName });
    }
  }

  // Duplicates are found in Rust: same size → partial fingerprint → full
  // byte-for-byte compare (no false positives), hard links excluded, all
  // candidates checked (the old JS loop stopped at 400 files). files[0] of
  // each group is the suggested keeper (original name, not in Downloads, oldest).
  async function analyzeDupes() {
    analyzing = true;
    try {
      const rep = await findDuplicates(files);
      dupeGroups = rep.groups.map((g) => ({ key: `${g.size}:${g.files[0].path}`, files: g.files }));
    } catch (e) {
      dupeGroups = [];
      dupeError = String(e);
    } finally {
      analyzing = false;
    }
  }

  function toggle(p: string) { selected = { ...selected, [p]: !selected[p] }; }
  function goDupes() {
    // pre-select all-but-first copy in each group
    const presel: Record<string, boolean> = {};
    for (const g of dupeGroups) g.files.slice(1).forEach((f) => (presel[f.path] = true));
    selected = presel;
    view = "dupes";
  }
  function goBig() { selected = {}; view = "big"; }
  function goOld() { selected = {}; view = "old"; }
  function goJunk() {
    // Junk is safe: pre-select everything.
    const presel: Record<string, boolean> = {};
    for (const f of junkFiles) presel[f.path] = true;
    selected = presel;
    view = "junk";
  }
  function goTypes() { selected = {}; view = "types"; }
  async function runSimilar() {
    if (simState === "running") return;
    simState = "running";
    simErr = "";
    simProg = { done: 0, total: imageCount };
    const unlisten = await onSimilarProgress((p) => (simProg = p));
    try {
      const rep = await findSimilarImages(files);
      similarRaw = rep.groups;
      blurryImgs = rep.blurry ?? [];
      darkImgs = rep.dark ?? [];
      simInfo = { scanned: rep.scanned, failed: rep.failed, truncated: rep.truncated };
      simState = "done";
    } catch (e) {
      simErr = String(e);
      simState = "error";
    } finally {
      unlisten();
    }
  }
  function goSimilar() { selected = {}; view = "similar"; } // nothing pre-selected: similar ≠ identical
  function goList(v: "blurry" | "dark" | "shots") { selected = {}; view = v; }
  async function startDownloads() {
    const d = await downloadsFolder();
    if (d) void chooseFolder(d);
  }
  const listRows = $derived<{ path: string; name: string; size: number }[]>(
    view === "blurry" ? blurryImgs : view === "dark" ? darkImgs : view === "shots" ? shots : [],
  );
  function goHistory() { selected = {}; previewPath = null; view = "history"; }
  function backFromHistory() { view = "suggest"; }

  function histText(a: Activity): string {
    const name = a.folder.split(/[\\/]/).filter(Boolean).pop() ?? a.folder;
    if (a.kind === "tool") return `${a.note ?? ""} — ${name}`;
    const base = tr("hist." + a.kind, { n: a.count, size: formatBytes(a.bytes ?? 0), folder: name });
    return a.note ? `${base} (${a.note})` : base;
  }

  function goEmpty() {
    const presel: Record<string, boolean> = {};
    for (const d of emptyDirs) presel[d] = true;
    selected = presel;
    view = "empty";
  }

  // Group files by kind for the "by type" view.
  function kindOf(name: string): string {
    const ext = name.split(".").pop()?.toLowerCase() ?? "";
    if (["pdf", "doc", "docx", "txt", "md", "rtf", "odt"].includes(ext)) return "docs";
    if (["xls", "xlsx", "csv", "numbers"].includes(ext)) return "sheets";
    if (["ppt", "pptx", "key"].includes(ext)) return "slides";
    if (["jpg", "jpeg", "png", "gif", "webp", "heic", "bmp", "tiff", "svg"].includes(ext)) return "images";
    if (["mp4", "mov", "avi", "mkv", "webm", "wmv"].includes(ext)) return "videos";
    if (["mp3", "wav", "flac", "m4a", "aac", "ogg"].includes(ext)) return "audio";
    if (["zip", "rar", "7z", "tar", "gz", "dmg", "pkg"].includes(ext)) return "archives";
    return "other";
  }
  const typeGroups = $derived.by(() => {
    const m = new Map<string, { files: FileMeta[]; total: number }>();
    for (const f of files) {
      const k = kindOf(f.name);
      const g = m.get(k) ?? { files: [], total: 0 };
      g.files.push(f);
      g.total += f.size;
      m.set(k, g);
    }
    return [...m.entries()].sort((a, b) => b[1].total - a[1].total);
  });

  const IMG_RE = /\.(jpg|jpeg|png|gif|webp|bmp)$/i;
  let expandedType = $state<Record<string, boolean>>({});
  function toggleType(kind: string) {
    expandedType = { ...expandedType, [kind]: !expandedType[kind] };
  }
  function togglePreview(p: string) { previewPath = previewPath === p ? null : p; }
  function fmtDate(sec?: number): string {
    if (!sec) return "";
    return new Date(sec * 1000).toLocaleDateString();
  }

  let trashMsg = $state("");
  let trashFail = $state(false);
  const fdaHint = $derived(isMac && trashFail && /Full Disk|Operation not permitted|denied/i.test(trashMsg));

  /** Duplicate groups where the user ticked EVERY copy — trashing would lose the file. */
  function groupsFullySelected(sel: Set<string>) {
    const groups: { files: { path: string; name: string }[] }[] = [...dupeGroups, ...similarGroups];
    return groups.filter((g) => g.files.every((f) => sel.has(f.path)));
  }

  async function trashSelected() {
    const paths = selectedPaths;
    if (!paths.length) return;
    const sel = new Set(paths);
    const lost = groupsFullySelected(sel);
    if (lost.length > 0) {
      trashFail = true;
      trashMsg = tr("cl.keepOneGuard", { n: lost.length, name: lost[0].files[0].name });
      return;
    }
    if (!confirm(tr("cl.trashConfirm", { n: paths.length, size: formatBytes(selectedSize) }))) return;
    trashMsg = "";
    trashFail = false;
    let result: { moved: string[]; failed: { path: string; error: string }[] };
    try {
      result = await moveToTrash(paths);
    } catch (e) {
      trashFail = true;
      trashMsg = tr("cl.trashError", { err: String(e) });
      return;
    }
    // Only remove items that ACTUALLY reached the trash.
    const gone = new Set(result.moved);
    const movedBytes = result.moved.reduce((s, p) => s + (sizeByPath.get(p) ?? 0), 0);
    recordActivity({
      kind: "trash",
      folder: folder ?? "",
      count: result.moved.length,
      bytes: movedBytes,
      note: result.failed.length ? tr("hist.failed", { n: result.failed.length }) : undefined,
    });
    // Trashed empty folders may still hold .DS_Store-style junk listed in `files`.
    const movedDirs = result.moved.filter((d) => emptyDirs.includes(d));
    const isGone = (p: string) =>
      gone.has(p) || (movedDirs.length > 0 && movedDirs.some((d) => p.startsWith(d + "/") || p.startsWith(d + "\\")));
    files = files.filter((f) => !isGone(f.path));
    emptyDirs = emptyDirs.filter((d) => !gone.has(d));
    dupeGroups = dupeGroups.map((g) => ({ ...g, files: g.files.filter((f) => !gone.has(f.path)) })).filter((g) => g.files.length > 1);
    similarRaw = similarRaw.map((g) => ({ files: g.files.filter((f) => !gone.has(f.path)) })).filter((g) => g.files.length > 1);
    blurryImgs = blurryImgs.filter((f) => !gone.has(f.path));
    darkImgs = darkImgs.filter((f) => !gone.has(f.path));
    selected = {};
    if (result.failed.length > 0) {
      // Surface why (commonly macOS Full Disk Access not granted).
      trashFail = true;
      trashMsg = tr("cl.trashFailed", { n: result.failed.length, err: result.failed[0].error });
    } else {
      trashFail = false;
      trashMsg = tr("cl.trashOk", { n: result.moved.length });
    }
    if (view === "dupes" && dupeGroups.length === 0) view = "suggest";
    if (view === "empty" && emptyDirs.length === 0) view = "suggest";
    if (view === "similar" && similarGroups.length === 0) view = "suggest";
  }
</script>

<div class="cleaner">
  <div class="inner">
    <div class="head">
      <div>
        <h1>{$t("cl.title")}</h1>
        <p class="sub">{$t("cl.sub")}</p>
      </div>
      <div class="head-actions">
        <button class="hist-btn" onclick={goHistory}>{$t("hist.title")}{#if $history.length}<span class="hist-n">{$history.length}</span>{/if}</button>
        <button class="pick" onclick={() => chooseFolder()}>{folder ? $t("cl.changeFolder") : $t("cl.pickFolder")}</button>
      </div>
    </div>

    {#if view === "history"}
      <div class="hist-head">
        <button class="back" onclick={backFromHistory}>{$t("cl.back")}</button>
        {#if $history.length}<button class="hist-clear" onclick={() => { if (confirm($t("hist.clearConfirm"))) clearHistory(); }}>{$t("hist.clear")}</button>{/if}
      </div>
      {#if $history.length === 0}
        <p class="msg">{$t("hist.empty")}</p>
      {:else}
        <div class="list">
          {#each $history as a, i (a.ts + "-" + i)}
            <div class="hrow">
              <span class="hkind k-{a.kind}">{$t("hist.k_" + a.kind)}</span>
              <span class="htext" title={a.folder}>{histText(a)}</span>
              <span class="htime">{new Date(a.ts).toLocaleString()}</span>
            </div>
          {/each}
        </div>
        <p class="hnote">{$t("hist.note")}</p>
      {/if}
    {:else if scanning}
      <p class="msg">{$t("cl.scanning")}</p>
    {:else if !folder}
      <div class="empty">
        <p>{$t("cl.pickToStart")}</p>
        <div class="quick-row">
          <button class="qbtn" onclick={startDownloads}>{$t("cl.qDownloads")}</button>
          {#each zalo as z (z.path)}
            <button class="qbtn zalo" onclick={() => chooseFolder(z.path)} title={z.path}>{tr("cl.qZalo", { size: formatBytes(z.size), label: zalo.length > 1 ? z.label : "Zalo" })}</button>
          {/each}
        </div>
        {#if zalo.length}<p class="znote">{$t("cl.zaloNote")}</p>{/if}
      </div>
    {:else if view === "suggest"}
      <p class="summary" title={folder}>
        {$t("cl.summary", { count: files.length, size: formatBytes(files.reduce((s, f) => s + f.size, 0)), folder: folderName })}
      </p>
      {#if truncated}<p class="notice">{$t("cl.truncated", { n: files.length })}</p>{/if}
      {#if skippedProtected > 0}<p class="notice soft">{$t("cl.protected", { n: skippedProtected })}</p>{/if}
      {#if cmdNote}<p class="notice" role="status">{cmdNote}</p>{/if}

      <div class="cards">
        <div class="scard">
          <div class="sc-ic dup"><svg viewBox="0 0 24 24" width="20" height="20"><rect x="4" y="4" width="12" height="12" rx="2" fill="none" stroke="currentColor" stroke-width="1.6"/><rect x="8" y="8" width="12" height="12" rx="2" fill="none" stroke="currentColor" stroke-width="1.6"/></svg></div>
          <div class="sc-body">
            <p class="sc-title">{$t("cl.dupTitle")}</p>
            {#if analyzing}
              <p class="sc-meta">{$t("cl.analyzing")}</p>
            {:else if dupeError}
              <p class="sc-meta">{$t("cl.trashError", { err: dupeError })}</p>
            {:else if dupeGroups.length}
              <p class="sc-meta">{$t("cl.dupMeta", { n: dupeCount, size: formatBytes(dupeReclaim) })} · {$t("cl.dupVerified")}</p>
            {:else}
              <p class="sc-meta">{$t("cl.noDup")}</p>
            {/if}
          </div>
          <button class="sc-btn" onclick={goDupes} disabled={analyzing || dupeGroups.length === 0}>{$t("cl.review")}</button>
        </div>

        <div class="scard">
          <div class="sc-ic sim"><svg viewBox="0 0 24 24" width="20" height="20"><rect x="3" y="5" width="12" height="10" rx="2" fill="none" stroke="currentColor" stroke-width="1.6"/><rect x="9" y="9" width="12" height="10" rx="2" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M11 17l3-3 3 3" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/></svg></div>
          <div class="sc-body">
            <p class="sc-title">{$t("cl.simTitle")}</p>
            {#if simState === "running"}
              <p class="sc-meta">{$t("cl.simRunning", { done: simProg.done, total: simProg.total })}</p>
              <div class="prog"><div class="prog-bar" style:width={`${simProg.total ? Math.round((simProg.done / simProg.total) * 100) : 0}%`}></div></div>
            {:else if simState === "error"}
              <p class="sc-meta">{$t("cl.trashError", { err: simErr })}</p>
            {:else if simState === "done"}
              <p class="sc-meta">
                {similarGroups.length ? $t("cl.simMeta", { n: similarCount, g: similarGroups.length, size: formatBytes(similarReclaim) }) : $t("cl.noSim")}
                {#if simInfo.failed} · {$t("cl.simFailed", { n: simInfo.failed })}{/if}
                {#if simInfo.truncated} · {$t("cl.simTruncated")}{/if}
              </p>
            {:else}
              <p class="sc-meta">{imageCount ? $t("cl.simIdle", { n: imageCount }) : $t("cl.simNoImages")}</p>
            {/if}
          </div>
          {#if simState === "done" && similarGroups.length}
            <button class="sc-btn" onclick={goSimilar}>{$t("cl.review")}</button>
          {:else}
            <button class="sc-btn" onclick={runSimilar} disabled={simState === "running" || imageCount === 0}>{simState === "done" ? $t("cl.simRescan") : $t("cl.simFind")}</button>
          {/if}
        </div>

        {#if simState === "done" && blurryImgs.length}
          <div class="scard">
            <div class="sc-ic sim"><svg viewBox="0 0 24 24" width="20" height="20"><circle cx="12" cy="12" r="8" fill="none" stroke="currentColor" stroke-width="1.6" stroke-dasharray="2 2.5"/><circle cx="12" cy="12" r="3" fill="none" stroke="currentColor" stroke-width="1.6"/></svg></div>
            <div class="sc-body">
              <p class="sc-title">{$t("cl.blurTitle")}</p>
              <p class="sc-meta">{tr("cl.blurMeta", { n: blurryImgs.length, size: formatBytes(blurryImgs.reduce((n, f) => n + f.size, 0)) })}</p>
            </div>
            <button class="sc-btn" onclick={() => goList("blurry")}>{$t("cl.review")}</button>
          </div>
        {/if}
        {#if simState === "done" && darkImgs.length}
          <div class="scard">
            <div class="sc-ic sim"><svg viewBox="0 0 24 24" width="20" height="20"><path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/></svg></div>
            <div class="sc-body">
              <p class="sc-title">{$t("cl.darkTitle")}</p>
              <p class="sc-meta">{tr("cl.darkMeta", { n: darkImgs.length, size: formatBytes(darkImgs.reduce((n, f) => n + f.size, 0)) })}</p>
            </div>
            <button class="sc-btn" onclick={() => goList("dark")}>{$t("cl.review")}</button>
          </div>
        {/if}
        {#if shots.length}
          <div class="scard">
            <div class="sc-ic sim"><svg viewBox="0 0 24 24" width="20" height="20"><rect x="3" y="5" width="18" height="13" rx="2" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M8 21h8M7 9h3M7 9v3M17 14h-3M17 14v-3" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg></div>
            <div class="sc-body">
              <p class="sc-title">{$t("cl.shotsTitle")}</p>
              <p class="sc-meta">{tr("cl.shotsMeta", { n: shots.length, size: formatBytes(shotsTotal) })}</p>
            </div>
            <button class="sc-btn" onclick={() => goList("shots")}>{$t("cl.review")}</button>
          </div>
        {/if}

        <div class="scard">
          <div class="sc-ic big"><svg viewBox="0 0 24 24" width="20" height="20"><path d="M4 20V6a2 2 0 0 1 2-2h8l6 6v10a2 2 0 0 1-2 2z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/><path d="M9 13h6M9 16h6" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg></div>
          <div class="sc-body">
            <p class="sc-title">{$t("cl.bigTitle")}</p>
            {#if bigFiles.length}
              <p class="sc-meta">{$t("cl.bigMeta", { n: bigFiles.length, size: formatBytes(bigTotal) })}</p>
            {:else}
              <p class="sc-meta">{$t("cl.noBig")}</p>
            {/if}
          </div>
          <button class="sc-btn" onclick={goBig} disabled={bigFiles.length === 0}>{$t("cl.view")}</button>
        </div>

        <div class="scard">
          <div class="sc-ic junk"><svg viewBox="0 0 24 24" width="20" height="20"><path d="M5 7h14M9 7V5a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2M7 7l1 12a1 1 0 0 0 1 1h6a1 1 0 0 0 1-1l1-12" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg></div>
          <div class="sc-body">
            <p class="sc-title">{$t("cl.junkTitle")}</p>
            {#if junkFiles.length}
              <p class="sc-meta">{$t("cl.junkMeta", { n: junkFiles.length, size: formatBytes(junkTotal) })}</p>
            {:else}
              <p class="sc-meta">{$t("cl.noJunk")}</p>
            {/if}
          </div>
          <button class="sc-btn" onclick={goJunk} disabled={junkFiles.length === 0}>{$t("cl.review")}</button>
        </div>

        <div class="scard">
          <div class="sc-ic old"><svg viewBox="0 0 24 24" width="20" height="20"><circle cx="12" cy="12" r="8" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M12 8v4l3 2" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg></div>
          <div class="sc-body">
            <p class="sc-title">{$t("cl.oldTitle")}</p>
            {#if oldFiles.length}
              <p class="sc-meta">{$t("cl.oldMeta", { n: oldFiles.length, size: formatBytes(oldTotal) })}</p>
            {:else}
              <p class="sc-meta">{$t("cl.noOld")}</p>
            {/if}
          </div>
          <button class="sc-btn" onclick={goOld} disabled={oldFiles.length === 0}>{$t("cl.view")}</button>
        </div>

        <div class="scard">
          <div class="sc-ic types"><svg viewBox="0 0 24 24" width="20" height="20"><rect x="4" y="4" width="7" height="7" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.6"/><rect x="13" y="4" width="7" height="7" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.6"/><rect x="4" y="13" width="7" height="7" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.6"/><rect x="13" y="13" width="7" height="7" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.6"/></svg></div>
          <div class="sc-body">
            <p class="sc-title">{$t("cl.typesTitle")}</p>
            <p class="sc-meta">{$t("cl.typesMeta", { n: typeGroups.length })}</p>
          </div>
          <button class="sc-btn" onclick={goTypes} disabled={files.length === 0}>{$t("cl.view")}</button>
        </div>

        <div class="scard">
          <div class="sc-ic empty"><svg viewBox="0 0 24 24" width="20" height="20"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/></svg></div>
          <div class="sc-body">
            <p class="sc-title">{$t("cl.emptyTitle")}</p>
            {#if emptyDirs.length}
              <p class="sc-meta">{$t("cl.emptyMeta", { n: emptyDirs.length })}</p>
            {:else}
              <p class="sc-meta">{$t("cl.noEmpty")}</p>
            {/if}
          </div>
          <button class="sc-btn" onclick={goEmpty} disabled={emptyDirs.length === 0}>{$t("cl.review")}</button>
        </div>
      </div>
    {:else}
      <button class="back" onclick={() => { view = "suggest"; selected = {}; previewPath = null; }}>{$t("cl.back")}</button>
      <div class="list">
        {#if view === "big" || view === "junk" || view === "old"}
          {@const rows = view === "big" ? bigFiles : view === "junk" ? junkFiles : oldFiles}
          {#each rows as f (f.path)}
            <div class="row" class:sel={selected[f.path]}>
              <input type="checkbox" checked={!!selected[f.path]} onchange={() => toggle(f.path)} />
              <button class="rowname" onclick={() => togglePreview(f.path)} title={$t("cl.preview")}>
                <span class="nm">{f.name}</span>
                <span class="pth">{view === "old" && f.mtime ? fmtDate(f.mtime) + " · " : ""}{f.path}</span>
              </button>
              <span class="sz">{formatBytes(f.size)}</span>
            </div>
            {#if previewPath === f.path}
              <div class="preview">
                {#if IMG_RE.test(f.name)}
                  <img class="pv-img" src={thumbSrc(f.path)} alt={f.name} />
                {:else}
                  <p class="pv-none">{$t("cl.noPreview")}</p>
                {/if}
                <button class="pv-open" onclick={() => revealInFileManager(f.path)}>{$t("pv.reveal")}</button>
              </div>
            {/if}
          {/each}
        {:else if view === "blurry" || view === "dark" || view === "shots"}
          <p class="sim-note">{$t("cl.listNote_" + view)}</p>
          <div class="sim-grid">
            {#each listRows.slice(0, 300) as f (f.path)}
              <label class="sim-card" class:sel={selected[f.path]}>
                <img src={thumbSrc(f.path)} alt={f.name} loading="lazy" decoding="async" />
                <span class="sim-meta">
                  <input type="checkbox" checked={!!selected[f.path]} onchange={() => toggle(f.path)} />
                  <span class="sim-name" title={f.path}>{f.name}</span>
                </span>
                <span class="sim-sub">{formatBytes(f.size)}</span>
              </label>
            {/each}
          </div>
          {#if listRows.length > 300}<p class="type-more">{$t("cl.typeMore", { n: listRows.length - 300 })}</p>{/if}
        {:else if view === "similar"}
          <p class="sim-note">{$t("cl.simNote")}</p>
          {#each similarGroups as g (g.files[0].path)}
            <div class="sim-group">
              <div class="group-head">{$t("cl.simGroup", { n: g.files.length })}</div>
              <div class="sim-grid">
                {#each g.files as f, i (f.path)}
                  <label class="sim-card" class:sel={selected[f.path]}>
                    <img src={thumbSrc(f.path)} alt={f.name} loading="lazy" decoding="async" />
                    <span class="sim-meta">
                      <input type="checkbox" checked={!!selected[f.path]} onchange={() => toggle(f.path)} />
                      <span class="sim-name" title={f.path}>{f.name}</span>
                    </span>
                    <span class="sim-sub">
                      {f.width}×{f.height} · {formatBytes(f.size)}{#if i === 0}<span class="keep">{$t("cl.simBest")}</span>{/if}
                    </span>
                    <button class="sim-open" onclick={(e) => { e.preventDefault(); void revealInFileManager(f.path); }}>{$t("pv.reveal")}</button>
                  </label>
                {/each}
              </div>
            </div>
          {/each}
        {:else if view === "empty"}
          {#each emptyDirs as d (d)}
            <div class="row" class:sel={selected[d]}>
              <input type="checkbox" checked={!!selected[d]} onchange={() => toggle(d)} />
              <button class="rowname" onclick={() => revealInFileManager(d)} title={$t("pv.reveal")}>
                <span class="nm">📁 {d.split(/[\\/]/).filter(Boolean).pop()}</span>
                <span class="pth">{d}</span>
              </button>
            </div>
          {/each}
        {:else if view === "types"}
          {#each typeGroups as [kind, g] (kind)}
            <div class="group">
              <button class="type-head" onclick={() => toggleType(kind)}>
                <span class="chev" class:open={expandedType[kind]}>▸</span>
                <span class="type-name">{$t("cl.type_" + kind)}</span>
                <span class="type-meta">{g.files.length} file · {formatBytes(g.total)}</span>
              </button>
              {#if expandedType[kind]}
                {#each g.files.slice(0, 200) as f (f.path)}
                  <div class="row" class:sel={selected[f.path]}>
                    <input type="checkbox" checked={!!selected[f.path]} onchange={() => toggle(f.path)} />
                    <button class="rowname" onclick={() => togglePreview(f.path)} title={$t("cl.preview")}>
                      <span class="nm">{f.name}</span><span class="pth">{f.path}</span>
                    </button>
                    <span class="sz">{formatBytes(f.size)}</span>
                  </div>
                  {#if previewPath === f.path}
                    <div class="preview">
                      {#if IMG_RE.test(f.name)}
                        <img class="pv-img" src={thumbSrc(f.path)} alt={f.name} />
                      {:else}
                        <p class="pv-none">{$t("cl.noPreview")}</p>
                      {/if}
                      <button class="pv-open" onclick={() => revealInFileManager(f.path)}>{$t("pv.reveal")}</button>
                    </div>
                  {/if}
                {/each}
                {#if g.files.length > 200}
                  <p class="type-more">{$t("cl.typeMore", { n: g.files.length - 200 })}</p>
                {/if}
              {/if}
            </div>
          {/each}
        {:else}
          {#each dupeGroups as g (g.key)}
            <div class="group">
              <div class="group-head">{$t("cl.group", { n: g.files.length, size: formatBytes(g.files[0].size) })}</div>
              {#each g.files as f, i (f.path)}
                <div class="row" class:sel={selected[f.path]}>
                  <input type="checkbox" checked={!!selected[f.path]} onchange={() => toggle(f.path)} />
                  <button class="rowname" onclick={() => togglePreview(f.path)} title={$t("cl.preview")}>
                    <span class="nm">{f.name}{#if i === 0}<span class="keep">{$t("cl.keep")}</span>{/if}</span><span class="pth">{f.path}</span>
                  </button>
                  <span class="sz">{formatBytes(f.size)}</span>
                </div>
                {#if previewPath === f.path}
                  <div class="preview">
                    {#if IMG_RE.test(f.name)}
                      <img class="pv-img" src={thumbSrc(f.path)} alt={f.name} />
                    {:else}
                      <p class="pv-none">{$t("cl.noPreview")}</p>
                    {/if}
                    <button class="pv-open" onclick={() => revealInFileManager(f.path)}>{$t("pv.reveal")}</button>
                  </div>
                {/if}
              {/each}
            </div>
          {/each}
        {/if}
      </div>
    {/if}

    {#if trashMsg}
      <div class="trashmsg" class:fail={trashFail}>
        {trashMsg}
        {#if fdaHint}
          <button class="fda-link" onclick={openFDA}>{$t("cl.openFDA")}</button>
        {/if}
      </div>
    {/if}
  </div>

  {#if selectedPaths.length}
    <div class="bar">
      <span>{$t("cl.selected", { n: selectedPaths.length, size: formatBytes(selectedSize) })}</span>
      <button class="trash" onclick={trashSelected}>{$t("cl.trash")}</button>
    </div>
  {/if}
</div>

<style>
  .sc-ic.junk { color: #b8863b; }
  .sc-ic.old { color: #7c6fb0; }
  .sc-ic.types { color: #4a90a4; }
  .sc-ic.empty { color: #8a8f98; }
  .sc-ic.sim { color: #3b8a6e; background: color-mix(in srgb, #3b8a6e 12%, transparent); }
  .prog { height: 4px; border-radius: 2px; background: var(--line); margin-top: 6px; overflow: hidden; }
  .prog-bar { height: 100%; background: var(--accent); transition: width 0.2s; }
  .head-actions { display: flex; gap: 8px; flex-shrink: 0; }
  .hist-btn { height: 34px; padding: 0 14px; background: var(--panel); border: 1px solid var(--line-strong); border-radius: var(--radius-sm); font-size: 13px; color: var(--ink-soft); }
  .hist-n { margin-left: 6px; font-size: 11px; font-weight: 650; padding: 1px 7px; border-radius: 10px; background: var(--accent-tint); color: var(--accent-ink); }
  .hist-btn:hover { color: var(--accent-ink); border-color: var(--accent); }
  .hist-head { display: flex; justify-content: space-between; align-items: center; }
  .hist-clear { background: none; border: none; font-size: 12.5px; color: var(--ink-faint); text-decoration: underline; }
  .hrow { display: grid; grid-template-columns: auto 1fr auto; gap: 10px; align-items: center; padding: 8px; border-bottom: 1px solid var(--line); font-size: 12.5px; }
  .hkind { font-size: 11px; font-weight: 650; padding: 2px 8px; border-radius: 10px; background: var(--accent-tint); color: var(--accent-ink); white-space: nowrap; }
  .hkind.k-trash { background: color-mix(in srgb, #c0392b 12%, transparent); color: #b03a2e; }
  .hkind.k-undo { background: var(--bg); color: var(--ink-soft); }
  .htext { color: var(--ink); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .htime { color: var(--ink-faint); font-size: 11.5px; white-space: nowrap; }
  .hnote { font-size: 11.5px; color: var(--ink-faint); margin-top: 10px; }
  .sim-note { font-size: 12px; color: var(--ink-soft); margin: 0 0 12px; }
  .sim-group { margin-bottom: 18px; }
  .sim-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(150px, 1fr)); gap: 10px; }
  .sim-card { display: flex; flex-direction: column; gap: 4px; padding: 6px; border: 1px solid var(--line); border-radius: 10px; background: var(--panel); cursor: pointer; min-width: 0; }
  .sim-card.sel { border-color: var(--warn); background: color-mix(in srgb, var(--warn) 8%, var(--panel)); }
  .sim-card img { width: 100%; aspect-ratio: 4 / 3; object-fit: cover; border-radius: 6px; background: var(--bg); }
  .sim-meta { display: flex; align-items: center; gap: 6px; min-width: 0; }
  .sim-name { font-size: 12px; color: var(--ink); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sim-sub { font-size: 11px; color: var(--ink-faint); }
  .sim-open { align-self: flex-start; height: 24px; padding: 0 8px; font-size: 11px; background: none; border: 1px solid var(--line); border-radius: 6px; color: var(--ink-soft); }
  .notice { margin: -8px 0 12px; font-size: 12px; color: #b06a2c; }
  .notice.soft { color: var(--ink-faint); }
  .type-head { width: 100%; display: flex; align-items: center; gap: 10px; padding: 12px 14px; background: var(--surface); border: none; border-bottom: 1px solid var(--line); cursor: pointer; text-align: left; }
  .type-head:hover { background: var(--panel); }
  .chev { font-size: 11px; color: var(--ink-faint); transition: transform 0.15s; display: inline-block; }
  .chev.open { transform: rotate(90deg); }
  .type-name { font-size: 13.5px; font-weight: 620; color: var(--ink); flex: 1; }
  .type-meta { font-size: 12px; color: var(--ink-faint); }
  .type-more { font-size: 11.5px; color: var(--ink-faint); padding: 8px 14px; margin: 0; }
  .preview { padding: 8px 12px 12px 40px; display: flex; flex-direction: column; gap: 8px; align-items: flex-start; }
  .pv-img { max-width: 240px; max-height: 180px; border-radius: 8px; border: 1px solid var(--line); }
  .pv-none { font-size: 12px; color: var(--ink-faint); margin: 0; }
  .pv-open { height: 28px; padding: 0 12px; background: var(--surface); border: 1px solid var(--line); border-radius: 7px; font-size: 12px; color: var(--ink-soft); cursor: pointer; }
  .trashmsg { margin-top: 16px; padding: 12px 14px; border-radius: 10px; font-size: 12.5px; background: color-mix(in srgb, var(--accent) 10%, transparent); color: var(--ink-soft); border: 1px solid color-mix(in srgb, var(--accent) 25%, transparent); }
  .trashmsg.fail { background: color-mix(in srgb, #e74c3c 10%, transparent); border-color: color-mix(in srgb, #e74c3c 30%, transparent); color: #c0392b; }
  .fda-link { display: inline-block; margin-left: 8px; background: none; border: none; color: var(--accent); font-size: 12.5px; font-weight: 600; text-decoration: underline; cursor: pointer; padding: 0; }
  .cleaner { height: 100%; display: flex; flex-direction: column; background: var(--bg); min-height: 0; }
  .inner { flex: 1; min-height: 0; overflow: auto; max-width: 720px; width: 100%; margin: 0 auto; padding: 36px 32px 24px; }
  .head { display: flex; align-items: flex-start; justify-content: space-between; gap: 16px; margin-bottom: 20px; }
  h1 { margin: 0 0 6px; font-size: 26px; font-weight: 680; letter-spacing: -0.02em; color: var(--ink); }
  .sub { margin: 0; font-size: 13px; color: var(--ink-soft); max-width: 460px; line-height: 1.5; }
  .pick { flex-shrink: 0; height: 34px; padding: 0 16px; background: var(--accent); color: #fff; border: none; border-radius: var(--radius-sm); font-size: 13px; font-weight: 600; }
  .pick:hover { background: var(--accent-ink); }
  .msg, .empty { padding: 24px 4px; font-size: 13px; color: var(--ink-faint); }
  .summary { font-size: 12.5px; color: var(--ink-soft); margin: 0 0 16px; }

  .cards { display: flex; flex-direction: column; gap: 10px; }
  .scard { display: flex; align-items: center; gap: 14px; padding: 16px; background: var(--panel); border: 1px solid var(--line); border-radius: var(--radius-lg); box-shadow: var(--shadow-sm); }
  .sc-ic { width: 42px; height: 42px; flex-shrink: 0; display: inline-flex; align-items: center; justify-content: center; border-radius: 11px; }
  .sc-ic.dup { color: var(--accent); background: var(--accent-tint); }
  .sc-ic.big { color: #f0a35e; background: rgba(240, 163, 94, 0.15); }
  .sc-body { flex: 1; min-width: 0; }
  .sc-title { margin: 0 0 3px; font-size: 14px; font-weight: 640; color: var(--ink); }
  .sc-meta { margin: 0; font-size: 12.5px; color: var(--ink-soft); }
  .sc-btn { flex-shrink: 0; height: 32px; padding: 0 14px; font-size: 12.5px; font-weight: 600; background: var(--bg); border: 1px solid var(--line-strong); border-radius: var(--radius-sm); color: var(--ink-soft); }
  .sc-btn:hover:not(:disabled) { color: var(--accent-ink); border-color: var(--accent); }
  .sc-btn:disabled { opacity: 0.45; }

  .back { margin: 0 0 12px; background: none; border: none; font-size: 13px; font-weight: 600; color: var(--ink-soft); }
  .back:hover { color: var(--accent-ink); }
  .list { display: flex; flex-direction: column; gap: 2px; }
  .group { margin-bottom: 12px; }
  .group-head { font-size: 11px; font-weight: 600; color: var(--ink-faint); padding: 6px 8px 3px; }
  .row { display: flex; align-items: center; gap: 10px; padding: 6px 8px; border-radius: var(--radius-sm); }
  .row:hover { background: rgba(0,0,0,0.03); }
  .row.sel { background: var(--accent-tint); }
  input[type="checkbox"] { width: 16px; height: 16px; accent-color: var(--accent); flex-shrink: 0; }
  .rowname { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 1px; background: none; border: none; text-align: left; }
  .nm { font-size: 13px; color: var(--ink); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .keep { color: var(--accent-ink); font-weight: 600; }
  .pth { font-size: 11px; color: var(--ink-faint); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sz { font-size: 12px; color: var(--ink-soft); flex-shrink: 0; font-variant-numeric: tabular-nums; }

  .bar { flex-shrink: 0; display: flex; align-items: center; justify-content: space-between; gap: 16px; padding: 12px 32px; border-top: 1px solid var(--line); background: var(--panel); font-size: 13px; color: var(--ink-soft); }
  .trash { height: 34px; padding: 0 16px; background: var(--warn); color: #fff; border: none; border-radius: var(--radius-sm); font-size: 13px; font-weight: 600; }
  .trash:hover { filter: brightness(0.94); }
  .quick-row { display: flex; flex-wrap: wrap; gap: 10px; justify-content: center; margin-top: 14px; }
  .qbtn { min-height: 48px; padding: 0 18px; border-radius: 12px; border: 1px solid var(--line-strong); background: var(--panel); color: var(--ink); font-size: 15px; font-weight: 600; }
  .qbtn:hover { border-color: var(--accent); }
  .qbtn.zalo { border-color: rgba(0, 104, 255, 0.6); }
  .znote { font-size: 13px; color: var(--ink-faint); margin-top: 10px; }
</style>
