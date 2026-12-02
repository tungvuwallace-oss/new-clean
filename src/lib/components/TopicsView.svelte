<script lang="ts">
  import { t, tr } from "../i18n";
  import {
    pickFolder,
    proposeFolderSort,
    proposeRuleSort,
    applyFolderSort,
    undoFolderSort,
    hasSortUndo,
    indexProgress,
  } from "../bridge";
  import { onMount, onDestroy } from "svelte";
  import { sortBoxes, newBoxId, patchBox, type SortBox, type SortMode } from "../stores/topicsort";
  import { appMode } from "../stores/settings";
  import {
    rules,
    rulesRunning,
    initActivity,
    recordActivity,
    addRule,
    updateRule,
    removeRule,
    runRule,
    RULE_MIN_AGE_SECS,
    RULE_INTERVAL_MS,
    type SortRule,
  } from "../stores/activity";

  // Indexing progress banner — sorting is only complete once files are indexed.
  let pending = $state(0);
  let indexed = $state(0);
  let progTimer: ReturnType<typeof setInterval> | undefined;
  async function refreshProgress() {
    const p = await indexProgress();
    pending = p.pending;
    indexed = p.indexed;
  }
  onMount(() => {
    void initActivity().then(refreshRuleUndo);
    if ($appMode === "lite") return; // nothing is indexed in Lite
    void refreshProgress();
    progTimer = setInterval(refreshProgress, 5000);
  });
  onDestroy(() => {
    if (progTimer) clearInterval(progTimer);
  });

  // --- Add a folder box ---
  async function addFolder() {
    const folder = await pickFolder();
    if (!folder) return;
    // Skip if this folder already has a box.
    if ($sortBoxes.some((b) => b.folder === folder)) return;
    const startMode: SortMode = $appMode === "lite" ? "type" : "ai";
    const id = newBoxId();
    const undo = await hasSortUndo(folder);
    sortBoxes.update((boxes) => [
      ...boxes,
      { id, folder, mode: startMode, proposal: [], proposing: false, applying: false, canUndo: undo, msg: "" },
    ]);
    void analyze(id, folder, startMode);
  }

  function removeBox(id: number) {
    sortBoxes.update((boxes) => boxes.filter((b) => b.id !== id));
  }

  async function analyze(id: number, folder: string, mode: SortMode) {
    patchBox(id, { proposing: true, msg: "", proposal: [], mode });
    try {
      let items = mode === "ai" ? await proposeFolderSort(folder) : await proposeRuleSort(folder, mode);
      let msg = "";
      if (items.length === 0 && mode === "ai") {
        // No content-indexed docs here yet: fall back to the instant, AI-free
        // sort by file type so the folder can still be tidied right now.
        items = await proposeRuleSort(folder, "type");
        patchBox(id, { mode: "type" });
        msg = items.length ? tr("topics.aiFallback") : tr("topics.sortEmpty");
      } else if (items.length === 0) {
        msg = tr("topics.ruleEmpty");
      }
      patchBox(id, { proposal: items, msg });
    } catch (e) {
      patchBox(id, { msg: tr("topics.error", { err: String(e) }) });
    } finally {
      patchBox(id, { proposing: false });
    }
  }

  async function applySort(box: SortBox) {
    if (box.proposal.length === 0) return;
    patchBox(box.id, { applying: true, msg: "" });
    try {
      // Backend computes `<folder>/<topic>/<name>` itself and validates scope.
      const plan = box.proposal.map((it) => ({ from: it.path, topic: it.topic }));
      const rep = await applyFolderSort(box.folder, plan);
      recordActivity({ kind: "sort", folder: box.folder, count: rep.done.length });
      const msg = rep.skipped.length
        ? tr("topics.sortDonePartial", { n: rep.done.length, k: rep.skipped.length })
        : tr("topics.sortDone", { n: rep.done.length });
      patchBox(box.id, { msg, proposal: [], canUndo: await hasSortUndo(box.folder) });
    } catch (e) {
      patchBox(box.id, { msg: tr("topics.error", { err: String(e) }) });
    } finally {
      patchBox(box.id, { applying: false });
    }
  }

  async function undoSort(box: SortBox) {
    patchBox(box.id, { applying: true });
    try {
      const r = await undoFolderSort(box.folder);
      recordActivity({ kind: "undo", folder: box.folder, count: r.restored });
      const msg = r.remaining
        ? tr("topics.undoPartial", { n: r.restored, k: r.remaining })
        : tr("topics.undoDone", { n: r.restored });
      patchBox(box.id, { msg, canUndo: r.remaining > 0 });
    } catch (e) {
      patchBox(box.id, { msg: tr("topics.error", { err: String(e) }), canUndo: await hasSortUndo(box.folder) });
    } finally {
      patchBox(box.id, { applying: false });
    }
  }

  // ---- Automatic rules (e.g. keep Downloads sorted) ----
  let ruleMode = $state<"type" | "date">("type");
  let ruleMsg = $state("");
  let ruleUndo = $state<Record<string, boolean>>({});
  let ruleBusy = $state<number | null>(null);

  async function refreshRuleUndo() {
    const m: Record<string, boolean> = {};
    for (const r of $rules) m[r.folder] = await hasSortUndo(r.folder);
    ruleUndo = m;
  }

  async function addRuleFolder() {
    ruleMsg = "";
    const folder = await pickFolder();
    if (!folder) return;
    if (!addRule(folder, ruleMode)) {
      ruleMsg = tr("rules.exists");
      return;
    }
    const r = $rules.find((x) => x.folder === folder);
    if (r) await runRuleNow(r);
  }

  async function runRuleNow(r: SortRule) {
    ruleBusy = r.id;
    try {
      const n = await runRule(r);
      const err = $rules.find((x) => x.id === r.id)?.lastError;
      ruleMsg = err ? tr("topics.error", { err }) : tr("rules.ran", { n });
    } finally {
      ruleBusy = null;
      await refreshRuleUndo();
    }
  }

  async function undoRule(r: SortRule) {
    ruleBusy = r.id;
    try {
      const u = await undoFolderSort(r.folder);
      recordActivity({ kind: "undo", folder: r.folder, count: u.restored });
      // Pause the rule so the next run doesn't immediately re-sort what was undone.
      updateRule(r.id, { enabled: false });
      ruleMsg = tr("rules.undone", { n: u.restored });
    } catch (e) {
      ruleMsg = tr("topics.error", { err: String(e) });
    } finally {
      ruleBusy = null;
      await refreshRuleUndo();
    }
  }

  function lastRunText(r: SortRule): string {
    if (r.lastError) return tr("topics.error", { err: r.lastError });
    if (!r.lastRun) return tr("rules.never");
    return tr("rules.last", { time: new Date(r.lastRun).toLocaleString(), n: r.lastCount ?? 0 });
  }

  const MODES = $derived<SortMode[]>($appMode === "lite" ? ["type", "date"] : ["ai", "type", "date"]);

  // Group a box's proposal by topic for preview.
  function groupByTopic(items: SortBox["proposal"]) {
    const m = new Map<string, SortBox["proposal"]>();
    for (const it of items) {
      if (!m.has(it.topic)) m.set(it.topic, []);
      m.get(it.topic)!.push(it);
    }
    return [...m.entries()];
  }
</script>

<div class="topics">
  <header class="thead">
    <div>
      <h1>{$t("topics.title")}</h1>
      <p class="tsub">{$t("topics.desc")}</p>
    </div>
    <button class="pick" onclick={addFolder}>{$t("topics.addFolder")}</button>
  </header>

  {#if pending > 0 && $appMode === "full"}
    <div class="idxbanner">
      <span class="idxspin"></span>
      <span>{tr("topics.indexing", { pending, indexed })}</span>
    </div>
  {/if}

  {#if $sortBoxes.length === 0}
    <div class="empty">
      <p>{$t("topics.emptyHint2")}</p>
      <button class="propose" onclick={addFolder}>{$t("topics.addFolder")}</button>
    </div>
  {/if}

  {#each $sortBoxes as box (box.id)}
    <section class="box">
      <div class="box-head">
        <span class="folder" title={box.folder}>📁 {box.folder}</span>
        <div class="box-actions">
          <button
            class="mini"
            onclick={() => analyze(box.id, box.folder, box.mode)}
            disabled={box.proposing || box.applying}
          >
            {box.proposing ? $t("topics.working") : $t("topics.reanalyze")}
          </button>
          <button class="mini-x" title={$t("topics.removeBox")} onclick={() => removeBox(box.id)}>✕</button>
        </div>
      </div>

      <div class="modes" role="radiogroup" aria-label={$t("topics.modeLabel")}>
        {#each MODES as m (m)}
          <button
            class="mode"
            class:on={box.mode === m}
            role="radio"
            aria-checked={box.mode === m}
            disabled={box.proposing || box.applying}
            onclick={() => analyze(box.id, box.folder, m)}
          >{$t("topics.mode_" + m)}</button>
        {/each}
      </div>

      {#if box.msg}<p class="sortmsg">{box.msg}</p>{/if}

      {#if box.proposing}
        <p class="hint">{$t("topics.analyzing")}</p>
      {:else if box.proposal.length > 0}
        <p class="preview-note">{$t("topics.previewNote")}</p>
        <div class="preview">
          {#each groupByTopic(box.proposal) as [topic, items] (topic)}
            <div class="pv-group">
              <div class="pv-head">📂 {topic} <span class="cnt">{items.length}</span></div>
              <ul class="files">
                {#each items as it (it.path)}
                  <li class="pv-file" title={it.path}>{it.name}</li>
                {/each}
              </ul>
            </div>
          {/each}
        </div>
        <div class="apply-row">
          <button class="apply" onclick={() => applySort(box)} disabled={box.applying}>
            {box.applying ? $t("topics.applying") : $t("topics.applyBtn")}
          </button>
          {#if box.canUndo}
            <button class="undo" onclick={() => undoSort(box)} disabled={box.applying}>
              {$t("topics.undoBtn")}
            </button>
          {/if}
          <span class="apply-warn">{$t("topics.applyWarn")}</span>
        </div>
      {:else if box.canUndo}
        <div class="apply-row">
          <button class="undo" onclick={() => undoSort(box)} disabled={box.applying}>
            {$t("topics.undoBtn")}
          </button>
        </div>
      {/if}
    </section>
  {/each}

  <section class="rules">
    <div class="rules-head">
      <div>
        <h2>{$t("rules.title")}</h2>
        <p class="tsub">{$t("rules.desc", { min: Math.round(RULE_MIN_AGE_SECS / 60), every: Math.round(RULE_INTERVAL_MS / 60000) })}</p>
      </div>
      <div class="rules-add">
        <select bind:value={ruleMode} aria-label={$t("topics.modeLabel")}>
          <option value="type">{$t("topics.mode_type")}</option>
          <option value="date">{$t("topics.mode_date")}</option>
        </select>
        <button class="mini" onclick={addRuleFolder}>{$t("rules.add")}</button>
      </div>
    </div>
    {#if ruleMsg}<p class="sortmsg">{ruleMsg}</p>{/if}
    {#if $rules.length === 0}
      <p class="hint">{$t("rules.empty")}</p>
    {/if}
    {#each $rules as r (r.id)}
      <div class="rule-row">
        <label class="rule-toggle" title={$t("rules.enabled")}>
          <input type="checkbox" checked={r.enabled} onchange={(e) => updateRule(r.id, { enabled: (e.target as HTMLInputElement).checked })} />
        </label>
        <div class="rule-info">
          <span class="folder" title={r.folder}>📁 {r.folder}</span>
          <span class="rule-sub">{$t("topics.mode_" + r.mode)} · {lastRunText(r)}</span>
        </div>
        <div class="box-actions">
          <button class="mini" onclick={() => runRuleNow(r)} disabled={ruleBusy !== null || $rulesRunning}>
            {ruleBusy === r.id ? $t("topics.applying") : $t("rules.runNow")}
          </button>
          {#if ruleUndo[r.folder]}
            <button class="mini" onclick={() => undoRule(r)} disabled={ruleBusy !== null}>{$t("rules.undo")}</button>
          {/if}
          <button class="mini-x" title={$t("rules.remove")} onclick={() => removeRule(r.id)}>✕</button>
        </div>
      </div>
    {/each}
  </section>
</div>

<style>
  .rules { margin-top: 28px; border-top: 1px solid var(--line); padding-top: 20px; }
  .rules-head { display: flex; justify-content: space-between; align-items: flex-start; gap: 16px; margin-bottom: 10px; flex-wrap: wrap; }
  .rules h2 { font-size: 16px; font-weight: 680; color: var(--ink); margin: 0 0 4px; }
  .rules-add { display: flex; gap: 6px; align-items: center; }
  .rules-add select { height: 30px; border: 1px solid var(--line); border-radius: 7px; background: var(--surface); color: var(--ink-soft); font-size: 12px; padding: 0 8px; }
  .rule-row { display: flex; align-items: center; gap: 12px; padding: 10px 12px; border: 1px solid var(--line); border-radius: 10px; background: var(--surface); margin-bottom: 8px; }
  .rule-toggle input { width: 16px; height: 16px; accent-color: var(--accent); }
  .rule-info { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .rule-sub { font-size: 11.5px; color: var(--ink-faint); }
  .idxbanner { display: flex; align-items: center; gap: 10px; background: color-mix(in srgb, var(--accent) 8%, transparent); border: 1px solid color-mix(in srgb, var(--accent) 25%, transparent); border-radius: 10px; padding: 10px 14px; margin-bottom: 18px; font-size: 12.5px; color: var(--ink-soft); }
  .idxspin { width: 14px; height: 14px; border: 2px solid color-mix(in srgb, var(--accent) 30%, transparent); border-top-color: var(--accent); border-radius: 50%; animation: idxspin 0.8s linear infinite; flex-shrink: 0; }
  @keyframes idxspin { to { transform: rotate(360deg); } }
  .topics { padding: 28px 32px; max-width: 1100px; margin: 0 auto; overflow-y: auto; height: 100%; }
  .thead { display: flex; align-items: flex-start; justify-content: space-between; gap: 16px; margin-bottom: 20px; }
  h1 { font-size: 22px; font-weight: 720; color: var(--ink); margin: 0 0 4px; }
  .tsub { font-size: 13px; color: var(--ink-faint); margin: 0; max-width: 560px; line-height: 1.5; }
  .pick { flex-shrink: 0; height: 34px; padding: 0 16px; background: var(--accent); color: #fff; border: none; border-radius: 8px; font-size: 13px; font-weight: 600; cursor: pointer; }
  .empty { text-align: center; padding: 50px 20px; display: flex; flex-direction: column; align-items: center; gap: 12px; color: var(--ink-faint); font-size: 13px; }
  .box { border: 1px solid var(--line); border-radius: 12px; background: var(--surface); padding: 16px 18px; margin-bottom: 16px; }
  .box-head { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-bottom: 10px; }
  .folder { font-size: 13px; font-weight: 620; color: var(--ink); font-family: ui-monospace, monospace; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .box-actions { display: flex; gap: 6px; flex-shrink: 0; }
  .mini { height: 30px; padding: 0 12px; background: var(--surface); border: 1px solid var(--line); border-radius: 7px; font-size: 12px; color: var(--ink-soft); cursor: pointer; }
  .mini:disabled { opacity: 0.5; cursor: default; }
  .mini-x { width: 30px; height: 30px; background: none; border: 1px solid var(--line); border-radius: 7px; color: var(--ink-faint); cursor: pointer; font-size: 13px; }
  .mini-x:hover { color: #c0392b; border-color: #c0392b; }
  .hint { font-size: 12.5px; color: var(--ink-faint); margin: 6px 0; }
  .cnt { font-size: 12px; font-weight: 650; color: var(--ink-faint); background: var(--bg); border-radius: 10px; padding: 1px 8px; }
  .files { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 2px; }
  .sortmsg { font-size: 12.5px; color: var(--accent); margin: 6px 0; font-weight: 600; }
  .preview-note { font-size: 12px; color: var(--ink-faint); margin: 8px 0; }
  .preview { display: grid; grid-template-columns: repeat(auto-fill, minmax(220px, 1fr)); gap: 12px; }
  .pv-group { border: 1px solid var(--line); border-radius: 8px; padding: 10px 12px; }
  .pv-head { font-size: 13px; font-weight: 620; color: var(--ink); margin-bottom: 6px; display: flex; align-items: center; gap: 6px; }
  .pv-file { list-style: none; font-size: 11.5px; color: var(--ink-soft); padding: 2px 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .apply-row { display: flex; align-items: center; gap: 12px; margin-top: 14px; flex-wrap: wrap; }
  .apply { height: 34px; padding: 0 18px; background: #c0392b; color: #fff; border: none; border-radius: 8px; font-size: 13px; font-weight: 600; cursor: pointer; }
  .apply:disabled { opacity: 0.55; cursor: default; }
  .undo { height: 34px; padding: 0 14px; background: none; border: 1px solid var(--line); border-radius: 8px; font-size: 12.5px; color: var(--ink-soft); cursor: pointer; }
  .modes { display: inline-flex; gap: 2px; padding: 2px; border: 1px solid var(--line); border-radius: 8px; margin-bottom: 8px; flex-wrap: wrap; }
  .mode { height: 26px; padding: 0 10px; border: none; background: none; border-radius: 6px; font-size: 12px; color: var(--ink-soft); cursor: pointer; }
  .mode.on { background: var(--accent); color: #fff; font-weight: 600; }
  .mode:disabled { opacity: 0.55; cursor: default; }
  .apply-warn { font-size: 11.5px; color: var(--ink-faint); }
</style>
