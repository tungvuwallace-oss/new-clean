<script lang="ts">
  import { track } from "../stores/telemetry";
  // Phone ↔ computer over local Wi-Fi: big QR, three plain steps, live list.
  import { onMount, onDestroy } from "svelte";
  import {
    transferStart,
    transferStop,
    transferCurrent,
    transferAllowFirewall,
    onTransferEvent,
    pickFilesOf,
    pickFolder,
    revealInFileManager,
    type TransferInfo,
    type TransferEvent,
  } from "../bridge";
  import { formatBytes } from "../format";
  import { t, tr } from "../i18n";
  import { recordActivity } from "../stores/activity";

  let info = $state<TransferInfo | null>(null);
  let share = $state<string[]>([]);
  let dest = $state<string | null>(null);
  let busy = $state(false);
  let error = $state("");
  let note = $state("");
  let received = $state<{ name: string; path: string; size: number }[]>([]);
  let unlisten: (() => void) | null = null;

  // Which address the QR shows: 0 = best guess, 1.. = alternates.
  let pick = $state(0);
  const addrs = $derived(info ? [{ url: info.url, qr_svg: info.qr_svg, label: "" }, ...(info.alternates ?? [])] : []);
  const shown = $derived(addrs[Math.min(pick, Math.max(0, addrs.length - 1))]);
  let helpOpen = $state(false);
  let fwMsg = $state("");
  let fwBusy = $state(false);
  const isWindows = typeof navigator !== "undefined" && /Windows/i.test(navigator.userAgent);
  async function allowFirewall() {
    fwBusy = true;
    fwMsg = "";
    try {
      await transferAllowFirewall();
      fwMsg = $t("tr.fwOk");
    } catch (e) {
      fwMsg = String(e).replace(/^Error:\s*/, "");
    } finally {
      fwBusy = false;
    }
  }

  const baseName = (p: string) => p.split(/[\\/]/).filter(Boolean).pop() ?? p;

  onMount(async () => {
    info = await transferCurrent().catch(() => null);
    unlisten = await onTransferEvent((e: TransferEvent) => {
      if (e.kind === "received") {
        received = [{ name: e.name, path: e.path, size: e.size }, ...received];
        recordActivity({ kind: "tool", folder: info?.dest ?? "", count: 1, note: tr("tr.hist", { name: e.name }) });
      } else if (e.kind === "stopped" && e.reason !== "restart") {
        info = null;
        if (e.reason === "idle") note = $t("tr.idleStopped");
      }
    });
  });
  onDestroy(() => unlisten?.());

  async function start() {
    busy = true;
    error = "";
    note = "";
    try {
      info = await transferStart(share, dest ?? undefined);
      track("feature", { name: "transfer_start", share: share.length });
      pick = 0;
      helpOpen = false;
    } catch (e) {
      error = tr("tools.error", { err: String(e) });
    } finally {
      busy = false;
    }
  }
  async function stop() {
    await transferStop().catch(() => {});
    info = null;
  }
  async function addShare() {
    const p = await pickFilesOf(undefined, true);
    share = [...share, ...p.filter((x) => !share.includes(x))];
  }
  async function changeDest() {
    const p = await pickFolder();
    if (p) dest = p;
  }
</script>

{#if !info}
  <section class="step">
    <p class="lead">{$t("tr.lead")}</p>
    <div class="row">
      <span class="label">{$t("tr.dest")}</span>
      <span class="val">{dest ?? $t("tr.destDefault")}</span>
      <button class="ghost" onclick={changeDest}>{$t("tr.change")}</button>
    </div>
    <div class="row col">
      <span class="label">{$t("tr.shareTitle")}</span>
      {#if share.length}
        <ul class="files">
          {#each share as s, i (s)}
            <li><span>{baseName(s)}</span><button class="mini" aria-label={$t("tools.remove")} onclick={() => (share = share.filter((_, k) => k !== i))}>✕</button></li>
          {/each}
        </ul>
      {:else}
        <span class="hint">{$t("tr.shareNone")}</span>
      {/if}
      <button class="ghost" onclick={addShare}>{$t("tr.addShare")}</button>
    </div>
    <button class="big" onclick={start} disabled={busy}>{busy ? $t("tr.starting") : $t("tr.start")}</button>
    {#if note}<p class="hint warn">{note}</p>{/if}
    {#if error}<div class="err" role="alert">{error}</div>{/if}
    <p class="hint">{$t("tr.firewall")}</p>
  </section>
{:else}
  <section class="live">
    <div class="qr" aria-label={$t("tr.qrAria")}>{@html shown?.qr_svg ?? info.qr_svg}</div>
    <div class="how">
      <ol>
        <li>{$t("tr.step1")}</li>
        <li>{$t("tr.step2")}</li>
        <li>{$t("tr.step3")}</li>
      </ol>
      <p class="url">{$t("tr.orType")} <code>{shown?.url ?? info.url}</code></p>
      <p class="hint">{tr("tr.savingTo", { dest: info.dest })}</p>
      <div class="acts">
        <button class="ghost" onclick={() => revealInFileManager(info!.dest)}>{$t("tr.openDest")}</button>
        <button class="stop" onclick={stop}>{$t("tr.stop")}</button>
      </div>
      <p class="hint">{$t("tr.autoStop")}</p>
      <button class="helpbtn" onclick={() => (helpOpen = !helpOpen)} aria-expanded={helpOpen}>{$t("tr.cantOpen")}</button>
    </div>
  </section>
  {#if helpOpen}
    <section class="step help">
      <h3>{$t("tr.helpTitle")}</h3>
      <ol>
        <li>{$t("tr.h1")}</li>
        <li>{$t("tr.h2")}</li>
        <li>{$t("tr.h3")}</li>
        <li>{isWindows ? $t("tr.h4win") : $t("tr.h4mac")}</li>
        <li>{$t("tr.h5")}</li>
      </ol>
      {#if isWindows}
        <button class="ghost" onclick={allowFirewall} disabled={fwBusy}>{fwBusy ? $t("tr.fwBusy") : $t("tr.fwBtn")}</button>
        {#if fwMsg}<p class="hint warn">{fwMsg}</p>{/if}
      {/if}
      {#if addrs.length > 1}
        <p class="label">{$t("tr.altTitle")}</p>
        <div class="alts">
          {#each addrs as a, i (a.url)}
            <button class="ghost" class:on={i === pick} onclick={() => (pick = i)}>
              {i === 0 ? $t("tr.altMain") : tr("tr.altN", { n: i, label: a.label || "?" })} · {a.url.replace(/^http:\/\//, "").split("/")[0]}
            </button>
          {/each}
        </div>
      {/if}
    </section>
  {/if}
  <section class="step">
    <h3>{tr("tr.receivedTitle", { n: received.length })}</h3>
    {#if received.length === 0}
      <p class="hint">{$t("tr.waiting")}</p>
    {:else}
      <ul class="files">
        {#each received as r (r.path)}
          <li><span>{r.name}</span><span class="size">{formatBytes(r.size)}</span><button class="mini" onclick={() => revealInFileManager(r.path)}>{$t("tools.reveal")}</button></li>
        {/each}
      </ul>
    {/if}
  </section>
{/if}

<style>
  .step { background: var(--panel); border: 1px solid var(--line); border-radius: 18px; padding: 20px 22px; margin-bottom: 14px; display: flex; flex-direction: column; gap: 14px; }
  .step h3 { margin: 0; font-size: 17px; }
  .lead { margin: 0; font-size: 16px; line-height: 1.55; color: var(--ink-soft); }
  .row { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; font-size: 15.5px; }
  .row.col { flex-direction: column; align-items: flex-start; }
  .label { font-weight: 700; }
  .val { color: var(--ink-soft); word-break: break-all; }
  .hint { margin: 0; font-size: 14px; color: var(--ink-faint); line-height: 1.5; }
  .hint.warn { color: #ffd983; }
  .files { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 6px; width: 100%; }
  .files li { display: flex; align-items: center; gap: 10px; font-size: 15px; }
  .files li span:first-child { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .size { color: var(--ink-faint); font-size: 13.5px; }
  .ghost { align-self: flex-start; }
  .ghost, .mini { min-height: 40px; padding: 0 14px; border-radius: 10px; border: 1px solid var(--line-strong); background: var(--bg); color: var(--ink); font-size: 14.5px; }
  .mini { min-height: 34px; padding: 0 10px; }
  .big { align-self: flex-start; min-width: 240px; min-height: 58px; border: none; border-radius: 14px; background: var(--accent); color: #fff; font-size: 18px; font-weight: 700; box-shadow: 0 0 16px var(--accent-glow); }
  .big:disabled { opacity: 0.5; }
  .err { padding: 12px 14px; border-radius: 12px; background: rgba(229, 72, 77, 0.12); border: 1px solid rgba(229, 72, 77, 0.4); color: #ff9c9c; font-size: 15px; }
  .live { display: flex; gap: 26px; flex-wrap: wrap; align-items: flex-start; background: var(--panel); border: 1px solid var(--accent); border-radius: 18px; padding: 22px; margin-bottom: 14px; box-shadow: 0 0 18px var(--accent-glow); }
  .qr { width: 260px; height: 260px; padding: 10px; background: #fff; border-radius: 14px; flex-shrink: 0; }
  .qr :global(svg) { width: 100%; height: 100%; }
  .how { flex: 1; min-width: 260px; display: flex; flex-direction: column; gap: 10px; }
  .how ol { margin: 0; padding-left: 22px; display: flex; flex-direction: column; gap: 10px; font-size: 17px; line-height: 1.45; }
  .url { margin: 0; font-size: 14px; color: var(--ink-soft); }
  .url code { user-select: text; word-break: break-all; color: var(--accent-ink); }
  .acts { display: flex; gap: 10px; flex-wrap: wrap; }
  .helpbtn { align-self: flex-start; background: none; border: none; padding: 4px 0; color: var(--accent-ink); font-size: 15px; font-weight: 600; text-decoration: underline; }
  .help ol { margin: 0; padding-left: 22px; display: flex; flex-direction: column; gap: 8px; font-size: 15.5px; line-height: 1.5; color: var(--ink-soft); }
  .alts { display: flex; flex-wrap: wrap; gap: 8px; }
  .alts .on { border-color: var(--accent); box-shadow: 0 0 0 2px var(--accent-glow); }
  .stop { min-height: 44px; padding: 0 18px; border-radius: 12px; border: none; background: #b42318; color: #fff; font-weight: 700; font-size: 15px; }
</style>
