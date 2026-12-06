<script lang="ts">
  import { track } from "../stores/telemetry";
  import { onMount } from "svelte";
  import { get } from "svelte/store";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import {
    ollamaBinaryStatus,
    systemRamGb,
    ollamaPull,
    onOllamaPullProgress,
    type PullProgress,
  } from "../bridge";
  import { refreshOllama, ollama } from "../stores/settings";
  import { t } from "../i18n";

  interface ModelOption {
    id: string;
    label: string;
    sizeGb: number;
    descKey: string;
    minRam: number; // RAM (GB) at/above which this runs comfortably
  }
  const MODELS: ModelOption[] = [
    // Step 6: Qwen 3 family (better Vietnamese); same thresholds as models.ts.
    { id: "qwen3:1.7b", label: "qwen3:1.7b", sizeGb: 1.4, descKey: "ob.model15bDesc", minRam: 0 },
    { id: "qwen3:4b", label: "qwen3:4b", sizeGb: 2.5, descKey: "ob.model3bDesc", minRam: 8 },
    { id: "qwen3:8b", label: "qwen3:8b", sizeGb: 5.2, descKey: "ob.model7bDesc", minRam: 16 },
  ];

  let ram = $state(0);
  let pullingId = $state<string | null>(null);

  // Recommend the largest model whose comfort threshold fits the machine's RAM.
  const recommendedId = $derived.by(() => {
    if (!ram) return "qwen3:4b";
    const fit = MODELS.filter((m) => ram >= m.minRam);
    return (fit[fit.length - 1] ?? MODELS[0]).id;
  });

  type Stage = "checking" | "not-installed" | "installed-not-running" | "no-model" | "ready";
  let stage = $state<Stage>("checking");
  $effect(() => track("funnel", { flow: "ollama", step: stage }));
  let checking = $state(false);
  let progress = $state<PullProgress | null>(null);
  let pullError = $state<string | null>(null);

  async function check() {
    checking = true;
    await refreshOllama();
    const s = get(ollama);
    if (s.running) {
      stage = s.models.length > 0 ? "ready" : "no-model";
    } else {
      const hasBinary = await ollamaBinaryStatus();
      stage = hasBinary ? "installed-not-running" : "not-installed";
    }
    checking = false;
  }

  onMount(() => {
    void check();
    void systemRamGb().then((r) => (ram = r));
  });

  async function onDownloadOllama() {
    try {
      await openUrl("https://ollama.com/download");
    } catch {
      /* ignore */
    }
  }

  async function onPullModel(modelId: string) {
    pullingId = modelId;
    pullError = null;
    progress = null;
    const unlisten = await onOllamaPullProgress((p) => {
      progress = p;
      if (p.error) pullError = p.error;
    });
    try {
      await ollamaPull(modelId);
      await check();
    } catch (e) {
      pullError = e && typeof e === "object" && "message" in e ? String((e as { message: unknown }).message) : String(e);
    } finally {
      pullingId = null;
      unlisten();
    }
  }

  const pct = $derived(
    progress && progress.total > 0 ? Math.round((progress.completed / progress.total) * 100) : 0,
  );
</script>

{#if stage !== "ready"}
  <div class="setup">
    <div class="head">
      <span class="dot" class:mid={stage === "installed-not-running" || stage === "no-model"}></span>
      <span class="label">
        {#if stage === "checking"}…
        {:else if stage === "not-installed"}{$t("ob.notInstalled")}
        {:else if stage === "installed-not-running"}{$t("ob.installedNotRunning")}
        {:else if stage === "no-model"}{$t("ob.runningNoModel")}
        {/if}
      </span>
    </div>

    {#if stage === "not-installed" || stage === "installed-not-running"}
      <div class="step">
        <p class="step-title">{$t("ob.step1")}</p>
        <p class="step-desc">{$t("ob.step1desc")}</p>
        <div class="row-btns">
          <button class="btn primary" onclick={onDownloadOllama}>{$t("ob.downloadOllama")}</button>
          <button class="btn" onclick={check} disabled={checking}>{$t("ob.recheck")}</button>
        </div>
      </div>
    {:else if stage === "no-model"}
      <div class="step">
        <p class="step-title">{$t("ob.step2")}</p>
        <p class="step-desc">{$t("ob.step2desc")}</p>
        <p class="ram-note">{ram ? $t("ob.ramNote", { ram, model: recommendedId }) : $t("ob.ramUnknown")}</p>

        {#if pullingId}
          <div class="bar-wrap">
            <div class="bar"><div class="bar-fill" style="width:{pct}%"></div></div>
            <p class="bar-label">
              {#if progress?.done}{$t("ob.downloadDone")}
              {:else}{$t("ob.downloading", { pct, done: Math.round((progress?.completed ?? 0) / 1e6), total: Math.round((progress?.total ?? 0) / 1e6) })}
              {/if}
            </p>
          </div>
        {:else}
          {#if pullError}
            <p class="err">{$t("ob.downloadErr")} {pullError}</p>
          {/if}
          <div class="models">
            {#each MODELS as m (m.id)}
              {@const rec = m.id === recommendedId}
              {@const tooBig = ram > 0 && ram < m.minRam}
              <div class="model" class:rec>
                <div class="m-info">
                  <div class="m-head">
                    <span class="m-name">{m.label}</span>
                    <span class="m-size">~{m.sizeGb}GB</span>
                    {#if rec}<span class="m-badge">{$t("ob.recommended")}</span>{/if}
                  </div>
                  <p class="m-desc">
                    {$t(m.descKey)}
                    {#if tooBig}<span class="m-warn"> · {$t("ob.tooBig")}</span>{/if}
                  </p>
                </div>
                <button class="btn {rec ? 'primary' : ''}" onclick={() => onPullModel(m.id)}>{$t("ob.pull")}</button>
              </div>
            {/each}
          </div>
        {/if}
      </div>
    {/if}
  </div>
{/if}

<style>
  .setup {
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: var(--radius-lg);
    padding: 16px 18px;
    margin-bottom: 16px;
  }
  .head { display: flex; align-items: center; gap: 8px; margin-bottom: 4px; }
  .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--ink-faint); flex-shrink: 0; }
  .dot.mid { background: #d9a441; }
  .label { font-size: 13px; font-weight: 640; color: var(--ink); }

  .step { margin-top: 10px; padding-top: 10px; border-top: 1px solid var(--line); }
  .step-title { margin: 0 0 4px; font-size: 13px; font-weight: 640; color: var(--ink); }
  .step-desc { margin: 0 0 10px; font-size: 12.5px; line-height: 1.55; color: var(--ink-soft); }
  .row-btns { display: flex; gap: 8px; }
  .btn {
    height: 32px; padding: 0 14px; font-size: 12.5px; font-weight: 600;
    background: var(--bg); border: 1px solid var(--line-strong); border-radius: var(--radius-sm);
    color: var(--ink-soft);
  }
  .btn:hover { color: var(--ink); }
  .btn.primary { background: var(--accent); border-color: var(--accent); color: #fff; }
  .btn.primary:hover { background: var(--accent-ink); }
  .btn:disabled { opacity: 0.5; }

  .ram-note { margin: 0 0 10px; font-size: 12px; color: var(--accent-ink); font-weight: 600; }
  .models { display: flex; flex-direction: column; gap: 8px; }
  .model {
    display: flex; align-items: center; gap: 12px;
    padding: 11px 12px; background: var(--bg);
    border: 1px solid var(--line); border-radius: var(--radius-sm);
  }
  .model.rec { border-color: var(--accent); background: var(--accent-tint); }
  .m-info { flex: 1; min-width: 0; }
  .m-head { display: flex; align-items: center; gap: 8px; }
  .m-name { font-size: 13px; font-weight: 640; color: var(--ink); }
  .m-size { font-size: 11px; color: var(--ink-faint); font-variant-numeric: tabular-nums; }
  .m-badge { font-size: 10px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.03em; color: #fff; background: var(--accent); padding: 2px 7px; border-radius: 999px; }
  .m-desc { margin: 3px 0 0; font-size: 11.5px; line-height: 1.5; color: var(--ink-soft); }
  .m-warn { color: #b06a2c; }

  .bar-wrap { display: flex; flex-direction: column; gap: 6px; }
  .bar { height: 8px; border-radius: 999px; background: var(--bg); border: 1px solid var(--line); overflow: hidden; }
  .bar-fill { height: 100%; background: var(--accent); transition: width 0.3s ease; }
  .bar-label { margin: 0; font-size: 11.5px; color: var(--ink-faint); font-variant-numeric: tabular-nums; }
  .err { margin: 0 0 8px; font-size: 12px; color: var(--warn); }
</style>
