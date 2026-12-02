<script lang="ts">
  import { onMount } from "svelte";
  import { get } from "svelte/store";
  import { onIndexProgress, pickFiles, pickFolder } from "../bridge";
  import { t } from "../i18n";
  import {
    session,
    selectedPath,
    previewFile,
    totalFiles,
    activeSessionName,
    indexStatus,
    indexing,
    indexElapsedSec,
    stopIndexing,
    removeFolder,
    removeLooseFile,
    runIndex,
    addDroppedPaths,
    type FolderEntry,
  } from "../stores/session";
  import type { FileEntry } from "../bridge";
  import KindIcon from "./KindIcon.svelte";

  const count = $derived(totalFiles($session));
  const folders = $derived($session.folders);
  const looseFiles = $derived($session.looseFiles);
  const hasScope = $derived(folders.length > 0 || looseFiles.length > 0);

  let dragOver = $state(false);
  let expanded = $state<Set<string>>(new Set());

  function toggleExpand(path: string) {
    const next = new Set(expanded);
    if (next.has(path)) next.delete(path);
    else next.add(path);
    expanded = next;
  }

  function previewLoose(f: FileEntry) {
    selectedPath.set(f.path);
    previewFile.set(f);
  }
  function removeFolderScope(fo: FolderEntry) {
    removeFolder(fo.path);
    void runIndex();
  }
  function removeFileScope(f: FileEntry) {
    removeLooseFile(f.path);
    void runIndex();
  }
  async function addFiles() {
    try {
      const paths = await pickFiles();
      if (paths.length) await addDroppedPaths(paths);
    } catch (e) {
      console.error(e);
    }
  }
  async function addFolderPick() {
    try {
      const p = await pickFolder();
      if (p) await addDroppedPaths([p]);
    } catch (e) {
      console.error(e);
    }
  }

  onMount(() => {
    let unProgress: (() => void) | undefined;
    onIndexProgress((done, total) => {
      if (get(indexing) && done < total)
        indexStatus.set(`Đang lập chỉ mục ${done}/${total}…`);
    })
      .then((u) => (unProgress = u))
      .catch(() => {});

    // Native drag & drop of files/folders from Finder (Tauri).
    let unDrop: (() => void) | undefined;
    (async () => {
      try {
        const { getCurrentWebview } = await import("@tauri-apps/api/webview");
        unDrop = await getCurrentWebview().onDragDropEvent((event) => {
          const t = event.payload.type;
          if (t === "over" || t === "enter") dragOver = true;
          else if (t === "drop") {
            dragOver = false;
            const paths = (event.payload as { paths?: string[] }).paths ?? [];
            if (paths.length) void addDroppedPaths(paths);
          } else dragOver = false;
        });
      } catch {
        /* not in Tauri (dev) */
      }
    })();

    return () => {
      unProgress?.();
      unDrop?.();
    };
  });
</script>

<aside class="sidebar">
  <div class="session-head">
    <span class="session-name" title={$activeSessionName}>{$activeSessionName || $t("sidebar.session")}</span>
    <span class="count" title={$t("sidebar.countTitle")}>{count}</span>
  </div>

  <div class="scroll">
    <div class="sec-head"><span class="sec-title">{$t("sidebar.inSession")}</span></div>
    {#if !hasScope}
      <p class="sec-empty">{$t("sidebar.empty")}</p>
    {:else}
      <div class="scope">
        {#each folders as fo (fo.path)}
          <div class="chip-row">
            <button class="disc" onclick={() => toggleExpand(fo.path)} aria-label="Toggle folder">
              <svg class="chev" class:open={expanded.has(fo.path)} viewBox="0 0 24 24" width="12" height="12"><path d="M9 6l6 6-6 6" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" /></svg>
            </button>
            <span class="ic folder"><svg viewBox="0 0 24 24" width="14" height="14"><path d="M3 7.5a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" /></svg></span>
            <button class="nm-btn" onclick={() => toggleExpand(fo.path)}>
              <span class="nm" title={fo.path}>{fo.name}</span>
            </button>
            <span class="fc">{fo.files.length}</span>
            <button class="rm" title={$t("sidebar.remove")} onclick={() => removeFolderScope(fo)}>×</button>
          </div>
          {#if expanded.has(fo.path)}
            <div class="children">
              {#each fo.files as cf (cf.path)}
                <div class="chip-row child" class:sel={$selectedPath === cf.path}>
                  <button class="nm-btn" onclick={() => previewLoose(cf)}>
                    <span class="ic"><KindIcon kind={cf.kind} size={12} /></span>
                    <span class="nm" title={cf.path}>{cf.name}</span>
                  </button>
                </div>
              {/each}
            </div>
          {/if}
        {/each}
        {#each looseFiles as f (f.path)}
          <div class="chip-row" class:sel={$selectedPath === f.path}>
            <button class="nm-btn" onclick={() => previewLoose(f)}>
              <span class="ic"><KindIcon kind={f.kind} size={13} /></span>
              <span class="nm" title={f.path}>{f.name}</span>
            </button>
            <button class="rm" title={$t("sidebar.remove")} onclick={() => removeFileScope(f)}>×</button>
          </div>
        {/each}
      </div>
    {/if}
  </div>

  <div class="add" class:drag={dragOver}>
    <div class="dropzone">
      <svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true"><path d="M12 15V4M8 8l4-4 4 4M5 15v3a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-3" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" /></svg>
      <p class="dz-text">{dragOver ? $t("sidebar.dropActive") : $t("sidebar.dropHint")}</p>
      <div class="dz-btns">
        <button class="dz-btn" onclick={addFiles}>{$t("sidebar.addFile")}</button>
        <button class="dz-btn" onclick={addFolderPick}>{$t("sidebar.addFolder")}</button>
      </div>
    </div>
  </div>

  <div class="foot">
    {#if $indexing}
      <div class="idx-row">
        <span class="index-status">{$indexStatus} · {$indexElapsedSec}s</span>
        <button class="cancel" onclick={() => void stopIndexing()}>{$t("sidebar.cancel")}</button>
      </div>
    {:else if $indexStatus}
      <span class="index-status">{$indexStatus}</span>
    {:else}
      <span class="index-status muted">{$t("sidebar.idxEmpty")}</span>
    {/if}
  </div>
</aside>

<style>
  .sidebar { display: flex; flex-direction: column; min-height: 0; background: var(--panel); border-right: 1px solid var(--line); }
  .session-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 14px 12px 10px; border-bottom: 1px solid var(--line); }
  .session-name { font-size: 13.5px; font-weight: 660; color: var(--ink); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .count { font-size: 11px; font-weight: 600; color: var(--ink-faint); background: rgba(0,0,0,0.05); border-radius: 999px; padding: 1px 7px; flex-shrink: 0; }

  .scroll { flex: 1; min-height: 0; overflow: auto; padding: 4px 0 8px; }
  .sec-head { padding: 10px 12px 4px; }
  .sec-title { font-size: 10.5px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.05em; color: var(--ink-faint); }
  .sec-empty { margin: 0; padding: 4px 12px 8px; font-size: 11.5px; line-height: 1.45; color: var(--ink-faint); }

  .scope { display: flex; flex-direction: column; gap: 1px; padding: 0 6px; }
  .chip-row { display: flex; align-items: center; gap: 6px; height: 30px; padding: 0 6px; border-radius: var(--radius-sm); }
  .chip-row:hover { background: rgba(0,0,0,0.035); }
  .chip-row.sel { background: var(--accent-tint); }
  .disc { flex-shrink: 0; width: 16px; height: 16px; display: inline-flex; align-items: center; justify-content: center; background: none; border: none; color: var(--ink-faint); padding: 0; }
  .disc:hover { color: var(--ink); }
  .chev { transition: transform 0.15s ease; }
  .chev.open { transform: rotate(90deg); }
  .children { display: flex; flex-direction: column; gap: 1px; margin: 1px 0 3px; padding-left: 20px; border-left: 1px solid var(--line); margin-left: 13px; }
  .chip-row.child { height: 27px; }
  .chip-row.child .nm { font-size: 12px; color: var(--ink-soft); }
  .ic { display: inline-flex; flex-shrink: 0; color: var(--ink-faint); }
  .ic.folder { color: var(--accent); }
  .nm-btn { flex: 1; min-width: 0; display: inline-flex; align-items: center; gap: 7px; background: none; border: none; text-align: left; color: var(--ink); height: 100%; }
  .nm { flex: 1; min-width: 0; font-size: 12.5px; color: var(--ink); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .fc { font-size: 10.5px; color: var(--ink-faint); flex-shrink: 0; }
  .rm { flex-shrink: 0; width: 20px; height: 20px; display: inline-flex; align-items: center; justify-content: center; border: none; background: none; color: var(--ink-faint); font-size: 15px; border-radius: 5px; }
  .rm:hover { background: rgba(0,0,0,0.08); color: var(--warn); }

  .add { padding: 10px 12px; border-top: 1px solid var(--line); }
  .add.drag .dropzone { border-color: var(--accent); background: var(--accent-tint); color: var(--accent-ink); }
  .dropzone {
    display: flex; flex-direction: column; align-items: center; gap: 8px;
    padding: 16px 12px; text-align: center;
    border: 1.5px dashed var(--line-strong); border-radius: var(--radius);
    color: var(--ink-faint); transition: border-color 0.15s, background 0.15s;
  }
  .dz-text { margin: 0; font-size: 12px; line-height: 1.4; }
  .dz-btns { display: flex; gap: 6px; }
  .dz-btn { height: 28px; padding: 0 12px; font-size: 12px; font-weight: 600; color: var(--ink-soft); background: var(--panel); border: 1px solid var(--line-strong); border-radius: var(--radius-sm); }
  .dz-btn:hover { color: var(--accent-ink); border-color: var(--accent); }

  .foot { padding: 10px 12px 12px; border-top: 1px solid var(--line); }
  .index-status { font-size: 11px; line-height: 1.4; color: var(--ink-soft); }
  .index-status.muted { color: var(--ink-faint); }
  .idx-row { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .idx-row .index-status { flex: 1; min-width: 0; }
  .cancel { flex-shrink: 0; height: 22px; padding: 0 9px; font-size: 11px; font-weight: 600; color: #f7b08a; background: rgba(232, 116, 59, 0.12); border: 1px solid #f0dccf; border-radius: 999px; }
  .cancel:hover { background: rgba(232, 116, 59, 0.22); }
</style>
