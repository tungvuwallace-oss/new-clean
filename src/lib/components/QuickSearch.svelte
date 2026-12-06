<script lang="ts">
  import { track } from "../stores/telemetry";
  import { countBucket } from "../telemetry-core";
  // Quick file search (Spotlight-style): ⌘⇧Space / Ctrl+Shift+Space from
  // anywhere, ⌘K / Ctrl+K inside the app, or "tìm file …" in the command box.
  // Name-only, accent-insensitive, results as you type. Enter opens,
  // ⌘/Ctrl+Enter shows the file in Finder/Explorer.
  import { onMount, onDestroy, tick } from "svelte";
  import { quickSearch } from "../stores/ui";
  import { quickSearchFiles, openFilePath, revealInFileManager, onQuickSearchShortcut, type FileHit } from "../bridge";
  import { formatBytes } from "../format";
  import { t, tr } from "../i18n";

  let q = $state("");
  let hits = $state<FileHit[]>([]);
  let indexing = $state(false);
  let indexed = $state(0);
  let sel = $state(0);
  let err = $state("");
  let input = $state<HTMLInputElement | null>(null);
  let seq = 0;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let poll: ReturnType<typeof setTimeout> | null = null;
  let unlisten: (() => void) | null = null;

  const open = $derived($quickSearch !== null);

  // Opening (with an optional starting query) focuses the box.
  $effect(() => {
    const v = $quickSearch;
    if (v !== null) {
      q = v;
      sel = 0;
      err = "";
      void tick().then(() => {
        input?.focus();
        input?.select();
      });
      run();
    }
  });

  function close() {
    quickSearch.set(null);
    if (poll) clearTimeout(poll);
  }

  function run() {
    if (timer) clearTimeout(timer);
    timer = setTimeout(go, 120);
  }

  async function go() {
    const my = ++seq;
    if (poll) clearTimeout(poll);
    try {
      const r = await quickSearchFiles(q.trim() || "");
      if (my !== seq) return;
      hits = q.trim() ? r.hits : [];
      indexing = r.indexing;
      indexed = r.indexed;
      sel = 0;
      // The first index is still being built: ask again shortly.
      if (r.indexing && open) poll = setTimeout(go, 1200);
    } catch (e) {
      if (my === seq) err = String(e);
    }
  }

  async function openHit(h: FileHit, reveal = false) {
    track("search", { kind: "quick", results: countBucket(hits.length), opened: true, reveal });
    try {
      if (reveal) await revealInFileManager(h.path);
      else await openFilePath(h.path);
      close();
    } catch (e) {
      err = tr("qs.openFail", { err: String(e) });
    }
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") return close();
    if (e.key === "ArrowDown") {
      e.preventDefault();
      sel = Math.min(sel + 1, hits.length - 1);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      sel = Math.max(sel - 1, 0);
    } else if (e.key === "Enter" && hits[sel]) {
      e.preventDefault();
      void openHit(hits[sel], e.metaKey || e.ctrlKey);
    }
  }

  function globalKey(e: KeyboardEvent) {
    if ((e.metaKey || e.ctrlKey) && !e.shiftKey && e.key.toLowerCase() === "k") {
      e.preventDefault();
      quickSearch.set(open ? null : "");
    }
  }

  onMount(async () => {
    window.addEventListener("keydown", globalKey);
    unlisten = await onQuickSearchShortcut(() => quickSearch.set(""));
  });
  onDestroy(() => {
    window.removeEventListener("keydown", globalKey);
    unlisten?.();
    if (timer) clearTimeout(timer);
    if (poll) clearTimeout(poll);
  });

  const folderOf = (p: string) => {
    const parts = p.split(/[\\/]/);
    parts.pop();
    return parts.join(p.includes("\\") ? "\\" : "/");
  };
  const ext = (n: string) => (n.includes(".") ? n.split(".").pop()!.toUpperCase().slice(0, 4) : "");
  const dateOf = (s: number) => (s ? new Date(s * 1000).toLocaleDateString("vi-VN") : "");
</script>

{#if open}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={close}>
    <div class="box" role="dialog" aria-modal="true" aria-label={$t("qs.title")} tabindex="-1" onclick={(e) => e.stopPropagation()}>
      <div class="bar">
        <svg aria-hidden="true" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><circle cx="11" cy="11" r="7" /><path d="m20 20-3.5-3.5" /></svg>
        <input
          bind:this={input}
          bind:value={q}
          oninput={run}
          onkeydown={onKey}
          placeholder={$t("qs.ph")}
          aria-label={$t("qs.title")}
          autocomplete="off"
          spellcheck="false"
        />
        <button class="x" onclick={close} aria-label={$t("qs.close")}>Esc</button>
      </div>

      {#if err}<p class="msg err">{err}</p>{/if}
      {#if indexing}
        <p class="msg">{tr("qs.indexing", { n: indexed.toLocaleString("vi-VN") })}</p>
      {/if}

      {#if hits.length}
        <ul class="list" role="listbox" aria-label={$t("qs.results")}>
          {#each hits as h, i (h.path)}
            <li role="option" aria-selected={i === sel}>
              <button class="hit" class:on={i === sel} onmouseenter={() => (sel = i)} onclick={() => openHit(h)}>
                <span class="ic" class:dir={h.dir}>{h.dir ? "📁" : ext(h.name) || "•"}</span>
                <span class="txt">
                  <span class="nm">{h.name}</span>
                  <span class="path" title={h.path}>{folderOf(h.path)}</span>
                </span>
                <span class="meta">{h.dir ? "" : formatBytes(h.size)}<br />{dateOf(h.mtime)}</span>
              </button>
            </li>
          {/each}
        </ul>
        <p class="foot">{$t("qs.keys")}</p>
      {:else if q.trim() && !indexing}
        <p class="msg">{tr("qs.none", { q: q.trim() })}</p>
      {:else if !q.trim()}
        <p class="msg">{$t("qs.help")}</p>
      {/if}
    </div>
  </div>
{/if}

<style>
  .backdrop { position: fixed; inset: 0; z-index: 1000; background: rgba(5, 8, 18, 0.55); backdrop-filter: blur(3px); display: flex; justify-content: center; align-items: flex-start; padding: 10vh 16px 16px; }
  .box { width: min(720px, 100%); max-height: 76vh; display: flex; flex-direction: column; background: var(--panel); border: 1px solid var(--line-strong); border-radius: 18px; box-shadow: 0 24px 60px rgba(0, 0, 0, 0.5), 0 0 0 1px var(--accent-glow); overflow: hidden; }
  .bar { display: flex; align-items: center; gap: 12px; padding: 14px 16px; border-bottom: 1px solid var(--line); color: var(--ink-soft); }
  .bar input { flex: 1; min-width: 0; height: 44px; border: none; outline: none; background: transparent; color: var(--ink); font-size: 20px; user-select: text; }
  .x { min-height: 32px; padding: 0 10px; border-radius: 8px; border: 1px solid var(--line-strong); background: var(--bg); color: var(--ink-faint); font-size: 13px; }
  .msg { margin: 0; padding: 14px 18px; font-size: 15px; color: var(--ink-faint); line-height: 1.5; }
  .msg.err { color: #ff9c9c; }
  .list { list-style: none; margin: 0; padding: 6px; overflow-y: auto; }
  .hit { width: 100%; display: flex; align-items: center; gap: 12px; padding: 10px 12px; border: none; border-radius: 12px; background: transparent; color: var(--ink); text-align: left; }
  .hit.on { background: rgba(88, 101, 242, 0.22); }
  .ic { width: 40px; height: 40px; border-radius: 10px; background: var(--bg); border: 1px solid var(--line); display: flex; align-items: center; justify-content: center; font-size: 11px; font-weight: 800; color: var(--accent-ink); flex-shrink: 0; }
  .ic.dir { font-size: 20px; }
  .txt { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .nm { font-size: 16px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .path { font-size: 13px; color: var(--ink-faint); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .meta { font-size: 12.5px; color: var(--ink-faint); text-align: right; flex-shrink: 0; line-height: 1.5; }
  .foot { margin: 0; padding: 8px 18px 12px; font-size: 12.5px; color: var(--ink-faint); border-top: 1px solid var(--line); }
</style>
