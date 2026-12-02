<script lang="ts">
  import {
    pickFolder,
    scanFilesDeep,
    findDuplicates,
    moveToTrash,
    revealInFileManager,
    osPlatform,
    type FileMeta,
  } from "../bridge";
  import { formatBytes } from "../format";
  import { t, tr } from "../i18n";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { convertFileSrc } from "@tauri-apps/api/core";
  import { onMount } from "svelte";

  let isMac = $state(true);
  onMount(async () => { isMac = (await osPlatform()) === "macos"; });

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
  let view = $state<"suggest" | "big" | "dupes" | "old" | "junk" | "types" | "empty">("suggest");
  let selected = $state<Record<string, boolean>>({});
  let dupeGroups = $state<{ key: string; files: FileMeta[] }[]>([]);
  let dupeError = $state("");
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

  async function chooseFolder() {
    const path = await pickFolder();
    if (!path) return;
    folder = path;
    scanning = true;
    selected = {};
    dupeGroups = [];
    dupeError = "";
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
    void analyzeDupes();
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
    return dupeGroups.filter((g) => g.files.every((f) => sel.has(f.path)));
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
    // Trashed empty folders may still hold .DS_Store-style junk listed in `files`.
    const movedDirs = result.moved.filter((d) => emptyDirs.includes(d));
    const isGone = (p: string) =>
      gone.has(p) || (movedDirs.length > 0 && movedDirs.some((d) => p.startsWith(d + "/") || p.startsWith(d + "\\")));
    files = files.filter((f) => !isGone(f.path));
    emptyDirs = emptyDirs.filter((d) => !gone.has(d));
    dupeGroups = dupeGroups.map((g) => ({ ...g, files: g.files.filter((f) => !gone.has(f.path)) })).filter((g) => g.files.length > 1);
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
  }
</script>

<div class="cleaner">
  <div class="inner">
    <div class="head">
      <div>
        <h1>{$t("cl.title")}</h1>
        <p class="sub">{$t("cl.sub")}</p>
      </div>
      <button class="pick" onclick={chooseFolder}>{folder ? $t("cl.changeFolder") : $t("cl.pickFolder")}</button>
    </div>

    {#if scanning}
      <p class="msg">{$t("cl.scanning")}</p>
    {:else if !folder}
      <div class="empty"><p>{$t("cl.pickToStart")}</p></div>
    {:else if view === "suggest"}
      <p class="summary" title={folder}>
        {$t("cl.summary", { count: files.length, size: formatBytes(files.reduce((s, f) => s + f.size, 0)), folder: folderName })}
      </p>
      {#if truncated}<p class="notice">{$t("cl.truncated", { n: files.length })}</p>{/if}
      {#if skippedProtected > 0}<p class="notice soft">{$t("cl.protected", { n: skippedProtected })}</p>{/if}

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
                  <img class="pv-img" src={convertFileSrc(f.path)} alt={f.name} />
                {:else}
                  <p class="pv-none">{$t("cl.noPreview")}</p>
                {/if}
                <button class="pv-open" onclick={() => revealInFileManager(f.path)}>{$t("pv.reveal")}</button>
              </div>
            {/if}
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
                        <img class="pv-img" src={convertFileSrc(f.path)} alt={f.name} />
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
                      <img class="pv-img" src={convertFileSrc(f.path)} alt={f.name} />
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
  .sc-ic.big { color: #b06a2c; background: #fbf1ec; }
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
</style>
