<script lang="ts">
  import { track } from "../stores/telemetry";
  import { t } from "../i18n";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import {
    getProfile,
    setProfile,
    setOnboarded,
    ollamaStatus,
    ollamaBinaryStatus,
    ollamaPull,
    onOllamaPullProgress,
    setupOllamaRuntime,
    startOllamaRuntime,
    onOllamaInstallProgress,
    ocrStatus,
    indexProgress,
    suggestedWatchRoots,
    addWatchRoot,
    removeWatchRoot,
    pickFolder,
    capability,
    type UserProfile,
    type PullProgress,
    type InstallProgress,
    type WatchRoot,
    type Capability,
  } from "../bridge";
  import { showOnboarding } from "../stores/onboarding";
  import { refreshOllama, setAppMode, flavor, type AppMode } from "../stores/settings";
  import { section } from "../stores/ui";
  import { refreshWatchRoots, runScan, startWorker } from "../stores/watch";
  import { refreshCapability } from "../stores/capability";
  import { onMount } from "svelte";

  // 1 welcome · 2 profile + folders · 3 tools (Ollama+OCR) · 4 preparing
  let step = $state(1);
  $effect(() => track("funnel", { flow: "onboarding", step }));
  let profile = $state<UserProfile>({ display_name: "", occupation: "", purpose: "", language: "", answer_style: "" });

  // Folder setup (combined with profile on step 2)
  let roots = $state<WatchRoot[]>([]);
  let extra = $state<string[]>([]);
  let applyingFolders = $state(false);

  // Machine capability (for the suggested-config card on step 3)
  let capInfo = $state<Capability | null>(null);

  // Tool status
  let ollamaInstalled = $state(false);
  let ollamaRunning = $state(false);
  let models = $state<string[]>([]);
  let ocrReady = $state(false);
  let checking = $state(true);

  // Model pull
  const RECOMMENDED_MODEL = "qwen3:4b";


  onMount(async () => {
    profile = await getProfile();
    roots = await suggestedWatchRoots();
    void checkTools();
    void capability().then((c) => (capInfo = c));
  });

  function toggleRoot(i: number) {
    roots[i] = { ...roots[i], enabled: !roots[i].enabled };
  }
  async function addExtra() {
    const p = await pickFolder();
    if (p && !extra.includes(p)) extra = [...extra, p];
  }
  function removeExtra(p: string) {
    extra = extra.filter((x) => x !== p);
  }

  // Step 2 → 3: save profile + apply folders + START SCANNING NOW (so indexing
  // begins while the user reads step 3), then advance.
  async function continueFromProfile() {
    applyingFolders = true;
    try {
      await setProfile(profile);
      for (const r of roots) {
        if (r.enabled) await addWatchRoot(r.path);
        else await removeWatchRoot(r.path);
      }
      for (const p of extra) await addWatchRoot(p);
      await refreshWatchRoots();
      // Kick off scanning + worker immediately — don't wait for step 3.
      void runScan();
      startWorker();
    } finally {
      applyingFolders = false;
      step = 3;
    }
  }


  async function checkTools() {
    checking = true;
    try {
      ollamaInstalled = await ollamaBinaryStatus();
      const st = await ollamaStatus();
      ollamaRunning = st.running;
      models = st.models;
      const [, , ready] = await ocrStatus();
      ocrReady = ready;
    } finally {
      checking = false;
    }
  }

  const hasModel = $derived(models.length > 0);

  function pct(p: PullProgress): number {
    if (!p.total) return 0;
    return Math.min(100, Math.round((p.completed / p.total) * 100));
  }
  function mb(n: number): string {
    return (n / 1024 / 1024).toFixed(0);
  }

  // ---- Step 4: real configuration with live progress ----
  // Downloads the AI model (if Ollama is running without one) AND reads the
  // user's files, showing progress. This replaces the old fake 1.8s screen and
  // the separate (buggy) model button.
  let cfgModel = $state<"checking" | "present" | "pulling" | "done" | "skip" | "error">("checking");
  let cfgProg = $state<PullProgress | null>(null);
  let cfgErr = $state("");
  let cfgIdx = $state<{ indexed: number; pending: number }>({ indexed: 0, pending: 0 });
  let cfgTimer: ReturnType<typeof setInterval> | null = null;
  let cfgCanEnter = $state(false);

  // Ollama auto-install (macOS)
  let cfgInstall = $state<"none" | "installing" | "done" | "declined" | "error">("none");
  let cfgInstProg = $state<InstallProgress | null>(null);
  let lastInstStage = "";
  $effect(() => {
    const st = cfgInstProg?.stage ?? "";
    if (st && st !== lastInstStage) track("funnel", { flow: "ai_install", step: st });
    lastInstStage = st;
  });

  function enterApp() {
    if (cfgTimer) { clearInterval(cfgTimer); cfgTimer = null; }
    showOnboarding.set(false);
  }

  async function runConfig() {
    step = 4;
    await setProfile(profile).catch(() => {});
    await setOnboarded().catch(() => {});

    // Live indexing progress (files already scanning since step 2).
    const poll = async () => { try { cfgIdx = await indexProgress(); } catch {} };
    void poll();
    cfgTimer = setInterval(poll, 1500);

    // Ensure the AI engine is present AND running. Covers three cases:
    //  (a) already running → nothing to do
    //  (b) installed but not serving → START it (no download, no Terminal)
    //  (c) not installed → download the runtime (with the user's confirmation)
    let running = (await ollamaStatus().catch(() => ({ running: false, models: [] as string[] }))).running;
    if (!running) {
      const installed = await ollamaBinaryStatus().catch(() => false);
      let proceed = true;
      if (!installed) {
        // Case (c): a download will happen → confirm first.
        proceed = confirm($t("ob.installConfirm"));
      }
      if (proceed) {
        cfgInstall = "installing";
        cfgInstProg = null;
        const un = await onOllamaInstallProgress((p) => {
          cfgInstProg = p;
          if (p.error) cfgErr = p.error;
        });
        try {
          // setupOllamaRuntime downloads only if nothing is found; otherwise it
          // just starts the existing Ollama (managed runtime or system install).
          await setupOllamaRuntime();
          cfgInstall = "done";
          await refreshOllama().catch(() => {});
          running = (await ollamaStatus().catch(() => ({ running: false, models: [] as string[] }))).running;
          if (!running) running = await startOllamaRuntime();
        } catch (e) {
          cfgErr = String(e);
          cfgInstall = "error";
        } finally {
          un();
        }
      } else {
        cfgInstall = "declined";
      }
    }

    // Model: re-check after ensuring the server is up.
    const st = await ollamaStatus().catch(() => ({ running: false, models: [] as string[] }));
    if (st.running && st.models.length > 0) {
      cfgModel = "present"; cfgCanEnter = true;
      setTimeout(enterApp, 4000);
    } else if (st.running) {
      cfgModel = "pulling"; cfgProg = null; cfgCanEnter = true;
      const unlisten = await onOllamaPullProgress((p) => { cfgProg = p; if (p.error) cfgErr = p.error; });
      try {
        await ollamaPull(RECOMMENDED_MODEL);
        cfgModel = "done";
        await refreshOllama().catch(() => {});
        setTimeout(enterApp, 1600);
      } catch (e) {
        cfgErr = String(e); cfgModel = "error";
      } finally {
        unlisten();
      }
    } else {
      cfgModel = "skip"; cfgCanEnter = true;
      setTimeout(enterApp, 4000);
    }
  }

  // Step 1 choice: Full (AI) continues the wizard; Lite (Clean + Sort only)
  // needs no profile, folders, Ollama or model — straight into the app.
  let chosenMode = $state<AppMode>("full");
  // A Lite build has no AI inside: no choice to make.
  $effect(() => {
    if ($flavor === "lite") chosenMode = "lite";
  });
  async function startWithMode() {
    await setAppMode(chosenMode);
    if (chosenMode === "lite") {
      await setOnboarded().catch(() => {});
      section.set("home");
      showOnboarding.set(false);
      return;
    }
    step = 2;
  }

  function skipAll() {
    void setOnboarded();
    showOnboarding.set(false);
  }
</script>

<div class="ob-full">
  <div class="ob-inner">
    {#if step < 4}
      <div class="ob-steps">
        {#each [1, 2, 3] as s (s)}
          <span class="dot" class:on={step >= s}></span>
        {/each}
      </div>
    {/if}

    {#if step === 1}
      <div class="ob-body">
        <div class="ob-brand" aria-hidden="true">
          <span class="ob-mark"><svg viewBox="0 0 24 24" width="34" height="34"><path d="M6 3h7.5a4 4 0 0 1 2.6 7A4.5 4.5 0 0 1 14 21H6z" fill="#fff" /><path d="M13.6 6.5 10 12.5h3.2l-1.4 5 4.6-7h-3.3z" fill="#FFC93C" /></svg></span>
          <span class="ob-name">BIZZTALK</span>
        </div>
        <h1>{$t("ob.welcomeTitle")}</h1>
        <p class="ob-lead">{$t("ob.welcomeBody")}</p>
        {#if $flavor === "lite"}
          <p class="ob-lead">{$t("mode.liteBuild")}</p>
        {:else}
        <div class="ob-modes" role="radiogroup" aria-label={$t("mode.title")}>
          {#each ["lite", "full"] as m (m)}
            <button
              class="ob-mode"
              class:on={chosenMode === m}
              role="radio"
              aria-checked={chosenMode === m}
              onclick={() => (chosenMode = m as AppMode)}
            >
              <span class="ob-mode-t">{$t("mode." + m)}</span>
              <span class="ob-mode-d">{$t("mode." + m + "Desc")}</span>
            </button>
          {/each}
        </div>
        {/if}
      </div>
      <div class="ob-actions">
        <button class="ghost" onclick={skipAll}>{$t("ob.skip")}</button>
        <button class="primary" onclick={startWithMode}>{$t("ob.start")}</button>
      </div>

    {:else if step === 2}
      <div class="ob-body">
        <h1>{$t("ob.setupTitle")}</h1>

        <p class="ob-section">{$t("profile.title")}</p>
        <div class="pfield">
          <label for="ob-occ">{$t("profile.occupation")}</label>
          <input id="ob-occ" bind:value={profile.occupation} placeholder={$t("profile.occupationPh")} />
        </div>
        <div class="pfield">
          <label for="ob-purpose">{$t("profile.purpose")}</label>
          <input id="ob-purpose" bind:value={profile.purpose} placeholder={$t("profile.purposePh")} />
        </div>
        <div class="pfield">
          <label for="ob-style">{$t("profile.style")}</label>
          <select id="ob-style" bind:value={profile.answer_style}>
            <option value="">{$t("profile.styleAuto")}</option>
            <option value="concise">{$t("profile.styleConcise")}</option>
            <option value="detailed">{$t("profile.styleDetailed")}</option>
            <option value="steps">{$t("profile.styleSteps")}</option>
            <option value="tables">{$t("profile.styleTables")}</option>
          </select>
        </div>

        <p class="ob-section">{$t("ob.folderTitle")}</p>
        <p class="ob-sub">{$t("ob.folderBody")}</p>
        <div class="ob-roots">
          {#each roots as r, i (r.path)}
            <label class="ob-root">
              <input type="checkbox" checked={r.enabled} onchange={() => toggleRoot(i)} />
              <span class="rp">{r.path}</span>
            </label>
          {/each}
          {#each extra as p (p)}
            <label class="ob-root">
              <input type="checkbox" checked onchange={() => removeExtra(p)} />
              <span class="rp">{p}</span>
            </label>
          {/each}
        </div>
        <button class="add-more" onclick={addExtra}>{$t("topics.addFolder")}</button>
        <p class="ob-hint">{$t("ob.folderHint")}</p>
      </div>
      <div class="ob-actions">
        <button class="ghost" onclick={() => (step = 1)}>{$t("ob.back")}</button>
        <button class="primary" onclick={continueFromProfile} disabled={applyingFolders}>
          {applyingFolders ? $t("ob.finishing") : $t("ob.continue")}
        </button>
      </div>

    {:else if step === 3}
      <div class="ob-body">
        <h1>{$t("ob.toolsTitle")}</h1>
        <p class="ob-lead">{$t("ob.toolsBody")}</p>

        <div class="cfg">
          <div class="cfg-title">{$t("ob.cfgTitle")}</div>
          <div class="cfg-row"><span>{$t("ob.cfgRam")}</span><b>{capInfo && capInfo.ram_gb > 0 ? capInfo.ram_gb + " GB" : "…"}</b></div>
          <div class="cfg-row"><span>Ollama</span><b>{checking ? "…" : ollamaRunning ? "✓" : ollamaInstalled ? $t("ob.cfgInstalledOff") : "—"}</b></div>
          <div class="cfg-row"><span>{$t("ob.cfgModel")}</span><b>{capInfo?.suggested_model ?? RECOMMENDED_MODEL}</b></div>
          <div class="cfg-row"><span>{$t("ob.cfgOcr")}</span><b>{checking ? "…" : ocrReady ? "✓" : $t("ob.cfgOffDefault")}</b></div>
          <button class="cfg-btn" onclick={runConfig}>{$t("ob.cfgUse")}</button>
        </div>

        <!-- Ollama -->
        <div class="tool">
          <div class="tool-top">
            <div>
              <div class="tool-name">🤖 {$t("ob.ollamaName")}</div>
              <p class="tool-why">{$t("ob.ollamaWhy")}</p>
            </div>
            <span class="badge" class:ok={ollamaRunning} class:warn={!ollamaRunning}>
              {checking ? "…" : ollamaRunning ? $t("ob.toolReady") : $t("ob.notReady")}
            </span>
          </div>

          {#if !ollamaInstalled && !checking}
            <p class="tool-hint">{$t("ob.ollamaAutoInstallHint")}</p>
            <button class="link" onclick={() => openUrl("https://ollama.com/download")}>
              {$t("ob.ollamaGet")}
            </button>
            <button class="mini" onclick={checkTools}>{$t("ob.toolRecheck")}</button>
          {:else if ollamaRunning && !hasModel}
            <p class="tool-hint">{$t("ob.modelWillDownload", { model: RECOMMENDED_MODEL })}</p>
          {:else if ollamaRunning && hasModel}
            <p class="tool-ok">{$t("ob.ollamaAllSet", { n: models.length })}</p>
          {:else if ollamaInstalled && !ollamaRunning}
            <p class="tool-hint">{$t("ob.ollamaStartHint")}</p>
            <button class="mini" onclick={checkTools}>{$t("ob.toolRecheck")}</button>
          {/if}
        </div>

        <!-- OCR -->
        <div class="tool">
          <div class="tool-top">
            <div>
              <div class="tool-name">🔎 {$t("ob.ocrName")}</div>
              <p class="tool-why">{$t("ob.ocrWhy")}</p>
            </div>
            <span class="badge" class:ok={ocrReady} class:warn={!ocrReady}>
              {checking ? "…" : ocrReady ? $t("ob.toolReady") : $t("ob.notReady")}
            </span>
          </div>
          {#if !ocrReady && !checking}
            <p class="tool-hint">{$t("ob.ocrInstallHint")}</p>
            <button class="mini" onclick={checkTools}>{$t("ob.toolRecheck")}</button>
          {/if}
        </div>

        <p class="ob-hint">{$t("ob.toolsSkipNote")}</p>
      </div>
      <div class="ob-actions">
        <button class="ghost" onclick={() => (step = 2)}>{$t("ob.back")}</button>
      </div>

    {:else}
      <div class="ob-body cfgprep">
        <h1>{$t("ob.cfgRunTitle")}</h1>
        <p class="ob-lead">{$t("ob.cfgRunBody")}</p>

        <!-- Task 0: install Ollama (only when it was needed) -->
        {#if cfgInstall !== "none"}
          <div class="ctask">
            <div class="ctask-head">
              <span class="ctask-name">{$t("ob.cfgTaskInstall")}</span>
              <span class="ctask-state">
                {#if cfgInstall === "installing"}
                  {#if cfgInstProg}{$t("ob.inst_" + cfgInstProg.stage)}{:else}…{/if}
                {:else if cfgInstall === "done"}✓ {$t("ob.cfgInstallDone")}
                {:else if cfgInstall === "declined"}{$t("ob.cfgInstallDeclined")}
                {:else if cfgInstall === "error"}{$t("ob.cfgInstallErr")}
                {/if}
              </span>
            </div>
            {#if cfgInstall === "installing" && cfgInstProg}
              {#if cfgInstProg.stage === "downloading"}
                <div class="prog-bar"><div class="prog-fill" style="width:{cfgInstProg.total_mb > 0 ? Math.min(100, Math.round(cfgInstProg.completed_mb / cfgInstProg.total_mb * 100)) : 8}%"></div></div>
                <div class="prog-text">{cfgInstProg.completed_mb}{cfgInstProg.total_mb > 0 ? "/" + cfgInstProg.total_mb : ""} MB</div>
              {:else}
                <div class="prog-bar indet"><div class="prog-fill" style="width:60%"></div></div>
              {/if}
            {/if}
          </div>
        {/if}

        <!-- Task 1: AI model -->
        <div class="ctask">
          <div class="ctask-head">
            <span class="ctask-name">{$t("ob.cfgTaskModel")}</span>
            <span class="ctask-state">
              {#if cfgModel === "checking"}…
              {:else if cfgModel === "present"}✓ {$t("ob.cfgModelReady")}
              {:else if cfgModel === "done"}✓ {$t("ob.cfgModelDone")}
              {:else if cfgModel === "skip"}{$t("ob.cfgModelSkip")}
              {:else if cfgModel === "error"}{$t("ob.cfgModelErr")}
              {/if}
            </span>
          </div>
          {#if cfgModel === "pulling"}
            <div class="prog-bar"><div class="prog-fill" style="width:{cfgProg ? pct(cfgProg) : 0}%"></div></div>
            <div class="prog-text">
              {#if cfgProg && cfgProg.total}
                {cfgProg.status} · {mb(cfgProg.completed)}/{mb(cfgProg.total)} MB · {pct(cfgProg)}%
              {:else}
                {$t("ob.pullStarting")}
              {/if}
            </div>
          {/if}
          {#if cfgErr}<p class="tool-err">{cfgErr}</p>{/if}
        </div>

        <!-- Task 2: reading files -->
        <div class="ctask">
          <div class="ctask-head">
            <span class="ctask-name">{$t("ob.cfgTaskFiles")}</span>
            <span class="ctask-state">{$t("ob.cfgFilesRead", { n: cfgIdx.indexed })}</span>
          </div>
          <div class="prog-bar indet"><div class="prog-fill" style="width:{cfgIdx.indexed + cfgIdx.pending > 0 ? Math.round(cfgIdx.indexed / (cfgIdx.indexed + cfgIdx.pending) * 100) : 5}%"></div></div>
          <div class="prog-text">
            {#if cfgIdx.pending > 0}{$t("ob.cfgFilesRemain", { n: cfgIdx.pending })}{:else}{$t("ob.cfgFilesBg")}{/if}
          </div>
        </div>

        <p class="ob-hint">{$t("ob.cfgRunNote")}</p>

        {#if cfgModel === "pulling" || cfgModel === "error"}
          <button class="enter-link" onclick={enterApp}>{$t("ob.cfgEnterNow")}</button>
        {/if}
      </div>
    {/if}
  </div>
</div>

<style>
  .ob-full { position: fixed; inset: 0; background: var(--bg); z-index: 2000; display: grid; place-items: center; padding: 24px; overflow-y: auto; }
  .ob-inner { width: 100%; max-width: 560px; display: flex; flex-direction: column; gap: 22px; }
  .ob-steps { display: flex; gap: 8px; justify-content: center; }
  .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--line-strong); }
  .dot.on { background: var(--accent); }
  .ob-section { font-size: 13px; font-weight: 700; color: var(--ink); margin: 8px 0 2px; text-transform: uppercase; letter-spacing: 0.03em; }
  .ob-sub { font-size: 12.5px; color: var(--ink-soft); margin: 0 0 4px; line-height: 1.5; }
  .ob-roots { display: flex; flex-direction: column; gap: 8px; margin: 6px 0; }
  .ob-root { display: flex; align-items: center; gap: 10px; padding: 10px 12px; border: 1px solid var(--line); border-radius: 8px; cursor: pointer; }
  .ob-root .rp { font-size: 12.5px; color: var(--ink); font-family: ui-monospace, monospace; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .add-more { align-self: flex-start; height: 32px; padding: 0 14px; background: none; border: 1px dashed var(--line-strong); border-radius: 8px; font-size: 12.5px; color: var(--ink-soft); cursor: pointer; margin-bottom: 4px; }
  .cfg { border: 1px solid color-mix(in srgb, var(--accent) 30%, transparent); background: color-mix(in srgb, var(--accent) 7%, transparent); border-radius: 12px; padding: 14px 16px; display: flex; flex-direction: column; gap: 6px; }
  .cfg-title { font-size: 13.5px; font-weight: 680; color: var(--ink); margin-bottom: 4px; }
  .cfg-row { display: flex; justify-content: space-between; font-size: 12.5px; color: var(--ink-soft); }
  .cfg-row b { color: var(--ink); font-weight: 620; }
  .cfg-btn { margin-top: 8px; height: 36px; background: var(--accent); color: #fff; border: none; border-radius: 8px; font-size: 13px; font-weight: 620; cursor: pointer; }
  .ob-body { display: flex; flex-direction: column; gap: 14px; }
  .ob-body.cfgprep { padding: 20px 0; }
  .ctask { border: 1px solid var(--line); border-radius: 12px; padding: 14px 16px; background: var(--surface); margin-top: 6px; }
  .ctask-head { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
  .ctask-name { font-size: 13.5px; font-weight: 640; color: var(--ink); }
  .ctask-state { font-size: 12.5px; color: var(--accent); font-weight: 600; text-align: right; }
  .enter-link { align-self: center; margin-top: 8px; background: none; border: none; color: var(--ink-soft); font-size: 12.5px; text-decoration: underline; cursor: pointer; }
  h1 { font-size: 23px; font-weight: 730; color: var(--ink); margin: 0; }
  .ob-lead { font-size: 13.5px; color: var(--ink-soft); margin: 0; line-height: 1.55; }
  .pfield { display: flex; flex-direction: column; gap: 5px; }
  .pfield label { font-size: 12.5px; font-weight: 600; color: var(--ink-soft); }
  .pfield input, .pfield select { height: 38px; padding: 0 12px; border: 1px solid var(--line); border-radius: 8px; background: var(--panel); color: var(--ink); font-size: 13px; outline: none; }
  .pfield input:focus, .pfield select:focus { border-color: var(--accent); }
  .tool { border: 1px solid var(--line); border-radius: 12px; padding: 14px 16px; background: var(--surface); }
  .tool-top { display: flex; justify-content: space-between; align-items: flex-start; gap: 12px; }
  .tool-name { font-size: 14px; font-weight: 660; color: var(--ink); }
  .tool-why { font-size: 12px; color: var(--ink-soft); margin: 4px 0 0; line-height: 1.5; }
  .badge { flex-shrink: 0; font-size: 11px; font-weight: 650; padding: 3px 9px; border-radius: 20px; }
  .badge.ok { background: color-mix(in srgb, var(--accent) 15%, transparent); color: var(--accent); }
  .badge.warn { background: color-mix(in srgb, #e67e22 15%, transparent); color: #c46210; }
  .tool-hint { font-size: 12px; color: var(--ink-soft); margin: 10px 0 8px; line-height: 1.5; }
  .tool-ok, .tool-err { font-size: 12px; margin: 10px 0 0; }
  .tool-ok { color: var(--accent); font-weight: 600; }
  .tool-err { color: #c0392b; }
  .link { background: none; border: none; color: var(--accent); font-size: 12.5px; font-weight: 600; cursor: pointer; padding: 0; margin-right: 14px; text-decoration: underline; }
  .mini { height: 28px; padding: 0 12px; background: var(--surface); border: 1px solid var(--line); border-radius: 7px; font-size: 12px; color: var(--ink-soft); cursor: pointer; }
  .prog-bar { height: 8px; background: var(--bg); border-radius: 20px; overflow: hidden; margin-top: 8px; }
  .prog-bar.indet .prog-fill { animation: pulse 1.4s ease-in-out infinite; }
  @keyframes pulse { 0%,100% { opacity: 0.5; } 50% { opacity: 1; } }
  .prog-fill { height: 100%; background: var(--accent); transition: width 0.3s; }
  .prog-text { font-size: 11.5px; color: var(--ink-soft); margin-top: 6px; }
  .ob-hint { font-size: 11.5px; color: var(--ink-faint); margin: 0; line-height: 1.5; }
  .ob-actions { display: flex; justify-content: space-between; gap: 12px; }
  .primary { height: 40px; padding: 0 22px; background: var(--accent); color: #fff; border: none; border-radius: 9px; font-size: 13.5px; font-weight: 620; cursor: pointer; }
  .primary:disabled { opacity: 0.6; cursor: default; }
  .ghost { height: 40px; padding: 0 18px; background: none; border: 1px solid var(--line); border-radius: 9px; font-size: 13px; color: var(--ink-soft); cursor: pointer; }
  .ob-modes { display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 10px; margin-top: 18px; text-align: left; }
  .ob-mode { display: flex; flex-direction: column; gap: 4px; padding: 14px 16px; border: 1px solid var(--line); border-radius: 12px; background: var(--panel); cursor: pointer; text-align: left; }
  .ob-mode.on { border-color: var(--accent); background: var(--accent-tint); }
  .ob-mode-t { font-size: 14px; font-weight: 640; color: var(--ink); }
  .ob-mode-d { font-size: 12px; color: var(--ink-soft); line-height: 1.45; }
  .ob-brand { display: flex; align-items: center; gap: 14px; margin-bottom: 6px; }
  .ob-mark { width: 60px; height: 60px; border-radius: 17px; background: linear-gradient(135deg, #7b86ff, var(--accent)); display: flex; align-items: center; justify-content: center; box-shadow: 0 0 22px var(--accent-glow); }
  .ob-name { font-family: var(--font-display); font-size: 28px; font-weight: 700; letter-spacing: 0.06em; color: var(--ink); }
</style>
