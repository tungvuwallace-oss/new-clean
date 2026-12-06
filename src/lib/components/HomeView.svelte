<script lang="ts">
  // BIZZTALK start screen (design "BIZZTALK · Trang chủ (gọn)"): greeting on a
  // night-mountain scene, one command box, six tool tiles, disk bar + "Dọn nhanh".
  import { onMount, onDestroy } from "svelte";
  import { history, initActivity } from "../stores/activity";
  import { monthSummary } from "../month";
  import { getProfile, diskUsage, downloadsFolder, zaloFolders, knownFolder, aiParseCommand, voiceStatus, voiceDownload, voiceTranscribe, onVoiceProgress } from "../bridge";
  import { micSupported, startRecording, type Recording } from "../mic";
  import { t, tr } from "../i18n";
  import { section, route, openTool, openCleaner, quickSearch } from "../stores/ui";
  import { appMode, ollama, aiModel } from "../stores/settings";
  import { homeInput } from "../stores/homechat";
  import { parseIntent, intentFromAi, type Intent } from "../intent";
  import { formatBytes } from "../format";
  import { urgentPapers } from "../stores/papers";
  import { updateState, updateBannerHidden, installNow } from "../stores/update";
  import { KIND_ICON, KIND_LABEL, leftText, todayVN } from "../papers";

  let name = $state("");
  let disk = $state<{ total: number; free: number } | null>(null);
  let ask = $state("");
  let hint = $state("");

  onMount(async () => {
    try {
      name = (await getProfile()).display_name?.trim() ?? "";
    } catch {
      name = "";
    }
    try {
      disk = await diskUsage();
    } catch {
      disk = null;
    }
  });

  const usedPct = $derived(disk && disk.total > 0 ? Math.round(((disk.total - disk.free) / disk.total) * 100) : 0);
  // Disk nearly full: under 10% or under 10 GB free.
  const lowDisk = $derived(!!disk && disk.total > 0 && (disk.free / disk.total < 0.1 || disk.free < 10 * 1024 ** 3));
  // "Tháng này BIZZTALK đã giúp bạn…"
  onMount(() => void initActivity());
  const month = $derived(monthSummary($history));
  const monthParts = $derived(
    [
      month.trashFiles ? tr("bz.mTrash", { size: formatBytes(month.trashBytes), n: month.trashFiles }) : "",
      month.sorted ? tr("bz.mSorted", { n: month.sorted }) : "",
      month.tools ? tr("bz.mTools", { n: month.tools }) : "",
    ].filter(Boolean),
  );
  const segColor = $derived(usedPct >= 85 ? "#ED4245" : usedPct >= 70 ? "#F5B83D" : "#3BA55C");
  const lit = $derived(Math.round(usedPct / 5));

  async function quickClean() {
    openCleaner(await downloadsFolder());
  }

  let thinking = $state(false);

  // ---- Voice (Full): press the mic, speak, press again (auto-stops at 15 s).
  let mic = $state<"idle" | "download" | "rec" | "stt">("idle");
  let dlPct = $state(0);
  let recSec = $state(0);
  let rec: Recording | null = null;
  let recTimer: ReturnType<typeof setInterval> | null = null;
  const showMic = $derived($appMode === "full" && micSupported());

  async function micClick() {
    if (mic === "rec") return void finishRec();
    if (mic !== "idle") return;
    hint = "";
    try {
      const st = await voiceStatus();
      if (!st.available) return void (hint = $t("bz.needFull"));
      if (!st.model_ready) {
        if (!confirm(tr("bz.voiceGet", { mb: st.download_mb }))) return;
        mic = "download";
        dlPct = 0;
        const un = await onVoiceProgress((p) => (dlPct = p.total ? Math.min(100, Math.round((p.done / p.total) * 100)) : 0));
        try {
          await voiceDownload();
        } finally {
          un();
        }
      }
      rec = await startRecording();
      mic = "rec";
      recSec = 0;
      recTimer = setInterval(() => {
        recSec = Math.floor(rec?.seconds() ?? 0);
        if (recSec >= 15) void finishRec();
      }, 250);
    } catch (e) {
      mic = "idle";
      const m = String(e);
      hint = /NotAllowed|Permission|denied/i.test(m) ? $t("bz.micDenied") : tr("tools.error", { err: m.replace(/^Error:\s*/, "") });
    }
  }

  async function finishRec() {
    if (!rec) return;
    if (recTimer) clearInterval(recTimer);
    recTimer = null;
    const r = rec;
    rec = null;
    mic = "stt";
    try {
      const text = (await voiceTranscribe(await r.stop())).trim();
      mic = "idle";
      if (!text) return void (hint = $t("bz.voiceEmpty"));
      ask = text;
      await submit();
    } catch (e) {
      mic = "idle";
      hint = tr("tools.error", { err: String(e).replace(/^Error:\s*/, "") });
    }
  }

  onDestroy(() => {
    if (recTimer) clearInterval(recTimer);
    rec?.cancel();
  });

  async function submit(e?: Event) {
    e?.preventDefault();
    const q = ask.trim();
    if (!q || thinking) return;
    hint = "";
    let it: Intent = parseIntent(q);
    // Full: the rules did not understand → ask the local AI to pick an action.
    if (it.kind === "unknown" && $appMode === "full" && $ollama.running && $aiModel) {
      thinking = true;
      try {
        it = intentFromAi(await aiParseCommand(q, $aiModel));
      } catch {
        it = { kind: "unknown" };
      } finally {
        thinking = false;
      }
    }
    if (it.kind === "tool") openTool(it.tool, it.mode, it.opts);
    else if (it.kind === "section") section.set(it.section);
    else if (it.kind === "search") quickSearch.set(it.q);
    else if (it.kind === "clean") openCleaner(await knownFolder(it.place ?? "downloads"), it.view);
    else if (it.kind === "zalo") {
      const z = await zaloFolders();
      if (z.length) openCleaner(z[0].path, it.view);
      else {
        hint = $t("bz.noZalo");
        return;
      }
    }
    else if ($appMode === "full") {
      // Free-form question → the AI chat, prefilled.
      homeInput.set(q);
      route.set("home");
      section.set("notebooks");
    } else {
      hint = $t("bz.notUnderstood");
      return;
    }
    ask = "";
  }

  function study() {
    if ($appMode === "full") {
      route.set("home");
      section.set("notebooks");
    } else {
      hint = $t("bz.needFull");
    }
  }
</script>

<div class="home">
  <svg class="scene" aria-hidden="true" viewBox="0 0 1024 330" preserveAspectRatio="none">
    <defs>
      <linearGradient id="bzs" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#0B1330" /><stop offset="0.65" stop-color="#22305F" /><stop offset="1" stop-color="#0D1424" /></linearGradient>
      <radialGradient id="bzm" cx="0.5" cy="0.5" r="0.5"><stop offset="0" stop-color="#FFF6D8" /><stop offset="0.55" stop-color="#F7E6B5" /><stop offset="1" stop-color="#F7E6B5" stop-opacity="0" /></radialGradient>
    </defs>
    <rect width="1024" height="330" fill="url(#bzs)" />
    <circle cx="820" cy="150" r="120" fill="url(#bzm)" opacity="0.28" />
    <circle cx="820" cy="150" r="58" fill="#F9EDC7" />
    <g fill="#E9EEFB" opacity="0.7"><circle cx="120" cy="40" r="1.4" /><circle cx="300" cy="70" r="1.1" /><circle cx="470" cy="34" r="1.3" /><circle cx="610" cy="60" r="1" /><circle cx="930" cy="48" r="1.2" /></g>
    <path d="M690 92q8-6 16 0q8-6 16 0" stroke="#0E1730" stroke-width="2" fill="none" />
    <path d="M0 250 L120 170 L210 220 L330 140 L450 215 L560 165 L690 230 L800 175 L910 220 L1024 180 L1024 330 L0 330 Z" fill="#2A3A6E" opacity="0.85" />
    <path d="M0 280 L90 230 L190 265 L300 215 L420 270 L540 230 L650 275 L770 235 L880 272 L1024 240 L1024 330 L0 330 Z" fill="#17213F" />
    <path d="M0 330 L0 300 L40 288 L60 300 L80 284 L100 302 L160 296 L200 306 L260 292 L320 308 L1024 300 L1024 330 Z" fill="#0D1424" />
  </svg>

  <div class="inner">
    <div class="top">
      <span class="local"><span class="dot"></span>{$t("status.local")}</span>
      <button class="find" onclick={() => quickSearch.set("")}>
        <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"><circle cx="11" cy="11" r="7" /><path d="m20 20-3.5-3.5" /></svg>
        {$t("qs.button")} <kbd>{navigator.platform.includes("Mac") ? "⌘K" : "Ctrl K"}</kbd>
      </button>
    </div>

    <div class="greet">
      <h1>{name ? tr("bz.helloName", { name }) : $t("bz.hello")}</h1>
      <p>{$t("bz.sub")}</p>
    </div>

    <form class="ask" onsubmit={submit}>
      <svg aria-hidden="true" width="24" height="24" viewBox="0 0 24 24" fill="#9CC2FF"><path d="M12 2l1.8 6.2L20 10l-6.2 1.8L12 18l-1.8-6.2L4 10l6.2-1.8z" /><path d="M19 15l.8 2.2L22 18l-2.2.8L19 21l-.8-2.2L16 18l2.2-.8z" /></svg>
      <label for="bzask" class="sr">{$t("bz.askLabel")}</label>
      <input id="bzask" bind:value={ask} placeholder={$t("bz.askPh")} autocomplete="off" disabled={thinking} />
      {#if showMic}
        <button type="button" class="mic" class:on={mic === "rec"} onclick={micClick} disabled={thinking || mic === "download" || mic === "stt"}
          aria-label={mic === "rec" ? $t("bz.micStop") : $t("bz.micStart")} title={mic === "rec" ? $t("bz.micStop") : $t("bz.micStart")}>
          {#if mic === "rec"}
            <svg aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="currentColor"><rect x="6" y="6" width="12" height="12" rx="2" /></svg>
          {:else}
            <svg aria-hidden="true" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="3" width="6" height="11" rx="3" /><path d="M5 11a7 7 0 0 0 14 0M12 18v3" /></svg>
          {/if}
        </button>
      {/if}
      <button type="submit" class="send" aria-label={$t("bz.send")} disabled={!ask.trim() || thinking}>
        <svg aria-hidden="true" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 3 10 14" /><path d="m21 3-7 18-4-7-7-4z" /></svg>
      </button>
    </form>
    {#if mic === "download"}<p class="hint" role="status">{tr("bz.voiceDl", { pct: dlPct })}</p>
    {:else if mic === "rec"}<p class="hint rec" role="status">{tr("bz.listening", { s: recSec })}</p>
    {:else if mic === "stt"}<p class="hint" role="status">{$t("bz.transcribing")}</p>
    {:else if thinking}<p class="hint" role="status">{$t("bz.thinking")}</p>{:else if hint}<p class="hint" role="status">{hint}</p>{/if}

    <div class="tiles">
      <button class="tile" onclick={() => section.set("topics")}>
        <svg aria-hidden="true" width="40" height="40" viewBox="0 0 24 24"><path d="M3 6.5A1.5 1.5 0 0 1 4.5 5h4.6l2 2h8.4A1.5 1.5 0 0 1 21 8.5v9a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z" fill="#2F80ED" /><path d="M3 9.5h18v8a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z" fill="#5CA2F7" /></svg>
        <span class="tt">{$t("bz.t_files")}</span><span class="ts">{$t("bz.t_filesSub")}</span>
      </button>
      <button class="tile" onclick={() => openTool("office", "office")}>
        <svg aria-hidden="true" width="40" height="40" viewBox="0 0 24 24"><circle cx="12" cy="12" r="9.5" fill="#22B573" /><path d="M7.6 10.5a4.6 4.6 0 0 1 8.2-2" stroke="#fff" stroke-width="2" fill="none" stroke-linecap="round" /><path d="M16.4 13.5a4.6 4.6 0 0 1-8.2 2" stroke="#fff" stroke-width="2" fill="none" stroke-linecap="round" /><path d="M16.3 5.8v3h-3M7.7 18.2v-3h3" stroke="#fff" stroke-width="2" fill="none" stroke-linecap="round" stroke-linejoin="round" /></svg>
        <span class="tt">{$t("bz.t_convert")}</span><span class="ts">{$t("bz.t_convertSub")}</span>
      </button>
      <button class="tile" onclick={() => openTool("archive", "zip")}>
        <svg aria-hidden="true" width="40" height="40" viewBox="0 0 24 24"><rect x="5" y="2.5" width="14" height="19" rx="2.5" fill="#8B5CF6" /><path d="M12 2.5v2M12 6.5v2M12 10.5v2" stroke="#fff" stroke-width="1.6" /><rect x="10.3" y="14" width="3.4" height="3.8" rx="0.8" fill="#fff" /></svg>
        <span class="tt">{$t("bz.t_zip")}</span><span class="ts">{$t("bz.t_zipSub")}</span>
      </button>
      <button class="tile" onclick={() => openTool("pdf", "merge")}>
        <svg aria-hidden="true" width="40" height="40" viewBox="0 0 24 24"><path d="M6 2.5h8.2L19 7.3V20.5a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1v-17a1 1 0 0 1 1-1z" fill="#E5484D" /><path d="M14.2 2.5v4.8H19" fill="#F7A3A5" /><text x="12" y="16.8" font-size="5.2" font-weight="800" fill="#fff" text-anchor="middle" font-family="Arial, sans-serif">PDF</text></svg>
        <span class="tt">{$t("bz.t_pdf")}</span><span class="ts">{$t("bz.t_pdfSub")}</span>
      </button>
      <button class="tile" class:locked={$appMode !== "full"} onclick={study}>
        <svg aria-hidden="true" width="40" height="40" viewBox="0 0 24 24"><path d="M12 4 1.5 9.2 12 14.4l10.5-5.2z" fill="#F5B83D" /><path d="M6 11.8v4.4c0 1.6 2.7 3.1 6 3.1s6-1.5 6-3.1v-4.4L12 14.8z" fill="#E59A1C" /><path d="M21 9.6v5.2" stroke="#F5B83D" stroke-width="1.5" stroke-linecap="round" /></svg>
        <span class="tt">{$t("bz.t_study")}</span>
        <span class="ts">{$appMode === "full" ? $t("bz.t_studySub") : $t("bz.t_studyLite")}</span>
      </button>
      <button class="tile" onclick={() => openTool("dossier", "dossier")}>
        <svg aria-hidden="true" width="40" height="40" viewBox="0 0 24 24"><rect x="3" y="6" width="13" height="15" rx="2" fill="#F5B83D" /><path d="M7 3h10a2 2 0 0 1 2 2v13" stroke="#FFD983" stroke-width="1.8" fill="none" stroke-linecap="round" /><circle cx="9.5" cy="12" r="2" fill="#fff" /><path d="M6.3 18c.6-1.7 1.8-2.6 3.2-2.6s2.6.9 3.2 2.6z" fill="#fff" /></svg>
        <span class="tt">{$t("bz.t_dossier")}</span><span class="ts">{$t("bz.t_dossierSub")}</span>
      </button>
    </div>

    {#if $updateState.kind === "newer" && !$updateBannerHidden}
      {@const u = $updateState}
      <div class="updbar" role="status">
        <span>🎉 Đã có <b>BIZZTALK {u.version}</b> — bản mới, sửa lỗi và thêm tính năng.</span>
        {#if u.inApp}
          <button class="updgo" onclick={installNow}>Cập nhật ngay</button>
        {:else}
          <button class="updgo" onclick={() => section.set("settings")}>Xem</button>
        {/if}
        <button class="updlater" onclick={() => updateBannerHidden.set(true)}>Để sau</button>
      </div>
    {:else if $updateState.kind === "downloading"}
      <div class="updbar" role="status"><span>⬇️ Đang tải bản {$updateState.version}… {$updateState.pct ?? ""}{$updateState.pct !== null ? "%" : ""}</span></div>
    {:else if $updateState.kind === "ready"}
      <div class="updbar" role="status"><span>✓ Đã cài xong bản {$updateState.version}.</span><button class="updgo" onclick={() => section.set("settings")}>Khởi động lại</button></div>
    {:else if $updateState.kind === "error" && !$updateBannerHidden}
      <div class="updbar err" role="status"><span>{$updateState.message}</span><button class="updlater" onclick={() => updateBannerHidden.set(true)}>Đóng</button></div>
    {/if}
    {#if $urgentPapers.length}
      {@const p = $urgentPapers[0]}
      <button class="paperwarn" onclick={() => openTool("papers", "papers")}>
        <span>{KIND_ICON[p.kind]} <b>{p.label || KIND_LABEL[p.kind]}</b>: {leftText(p, todayVN()).toLowerCase()}{$urgentPapers.length > 1 ? ` · và ${$urgentPapers.length - 1} giấy tờ khác` : ""}</span>
        <span class="go">Xem cách gia hạn →</span>
      </button>
    {/if}
    {#if monthParts.length}
      <p class="month">✨ {$t("bz.month", { m: month.month })} {monthParts.join(" · ")}</p>
    {/if}
    {#if lowDisk && disk}
      <p class="lowdisk" role="status">⚠️ {$t("bz.lowDisk", { free: formatBytes(disk.free) })}</p>
    {/if}
    <div class="disk">
      <div class="dlabel">
        <span>{$t("bz.disk")}</span>
        <strong>{disk ? `${usedPct}%` : "—"}</strong>
      </div>
      <div class="segs" role="img" aria-label={tr("bz.diskAria", { n: usedPct })}>
        {#each Array.from({ length: 20 }, (_, i) => i) as i (i)}
          <span class="seg" style:background={i < lit ? segColor : "#232B45"} style:box-shadow={i < lit ? `0 0 6px ${segColor}` : "none"}></span>
        {/each}
      </div>
      <span class="dsize">{disk ? `${formatBytes(disk.total - disk.free)} / ${formatBytes(disk.total)}` : ""}</span>
      <button class="quick" onclick={quickClean}>
        <svg aria-hidden="true" width="22" height="22" viewBox="0 0 24 24" fill="#FFD983"><path d="M13 2 4 14h7l-1 8 9-12h-7z" /></svg>
        {$t("bz.quickClean")}
      </button>
    </div>
  </div>
</div>

<style>
  .home { position: relative; height: 100%; overflow: auto; background: var(--bg); }
  .scene { position: absolute; left: 0; top: 0; width: 100%; height: 330px; }
  .inner { position: relative; max-width: 1000px; margin: 0 auto; min-height: 100%; box-sizing: border-box; padding: 24px 44px 30px; display: flex; flex-direction: column; gap: 22px; }
  .top { display: flex; justify-content: flex-end; }
  .local { display: flex; align-items: center; gap: 8px; height: 36px; padding: 0 14px; border-radius: 999px; background: rgba(13, 20, 36, 0.55); border: 1px solid #2c3a62; font-size: 14px; font-weight: 600; color: var(--ink); }
  .dot { width: 9px; height: 9px; border-radius: 50%; background: #34d17a; box-shadow: 0 0 8px #34d17a; }
  .greet { display: flex; flex-direction: column; gap: 8px; margin-top: -6px; }
  h1 { margin: 0; font-family: var(--font-display); font-size: 46px; font-weight: 700; letter-spacing: 0.01em; color: #fff; }
  .greet p { margin: 0; font-size: 20px; font-weight: 600; color: #b9ccff; }
  .ask { display: flex; align-items: center; gap: 14px; height: 64px; padding: 0 10px 0 22px; border-radius: 20px; background: rgba(28, 38, 66, 0.88); border: 1px solid #3a4a7a; margin-top: 14px; }
  .ask input { flex: 1; min-width: 0; border: none; outline: none; background: transparent; font-size: 18px; color: var(--ink); user-select: text; }
  .ask input::placeholder { color: #9aa7c7; }
  .send { width: 48px; height: 48px; border-radius: 14px; border: none; background: var(--accent); color: #fff; display: flex; align-items: center; justify-content: center; box-shadow: 0 0 14px var(--accent-glow); }
  .send:disabled { opacity: 0.5; box-shadow: none; cursor: default; }
  .find { display: inline-flex; align-items: center; gap: 8px; min-height: 36px; padding: 0 12px; border-radius: 10px; border: 1px solid rgba(255, 255, 255, 0.18); background: rgba(13, 20, 36, 0.55); color: #dbe6ff; font-size: 14px; }
  .find kbd { font-family: inherit; font-size: 12px; padding: 1px 6px; border-radius: 6px; background: rgba(255, 255, 255, 0.1); color: #b9c7e8; }
  .mic { width: 48px; height: 48px; border-radius: 14px; border: 1px solid var(--line-strong); background: transparent; color: #cfe0ff; display: flex; align-items: center; justify-content: center; flex-shrink: 0; }
  .mic.on { background: #b42318; border-color: #b42318; color: #fff; animation: pulse 1.2s ease-in-out infinite; }
  .mic:disabled { opacity: 0.5; }
  @keyframes pulse { 50% { box-shadow: 0 0 0 6px rgba(237, 66, 69, 0.25); } }
  .hint.rec { color: #ff9c9c; }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); }
  .hint { margin: -8px 4px 0; font-size: 15px; color: #ffd983; }
  .tiles { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 16px; }
  .tile { display: flex; flex-direction: column; align-items: center; gap: 8px; padding: 20px 12px; border-radius: 18px; border: 1px solid #26335a; background: #161f36; color: var(--ink); transition: border-color 0.15s, box-shadow 0.15s; }
  .tile:hover { border-color: var(--accent); box-shadow: 0 0 14px var(--accent-glow); }
  .tile.locked { opacity: 0.7; }
  .tt { font-size: 17.5px; font-weight: 700; }
  .ts { font-size: 14.5px; color: #a9b5d3; }
  .updbar { margin: auto 0 -6px; display: flex; gap: 10px; align-items: center; flex-wrap: wrap; padding: 10px 14px; border-radius: 14px; border: 1px solid rgba(92, 162, 247, 0.5); background: rgba(92, 162, 247, 0.12); color: #cfe2ff; font-size: 15.5px; line-height: 1.4; }
  .updbar.err { border-color: rgba(229, 72, 77, 0.5); background: rgba(229, 72, 77, 0.1); color: #ffc4c4; }
  .updbar span { flex: 1; min-width: 220px; }
  .updgo { min-height: 40px; padding: 0 16px; border: none; border-radius: 10px; background: var(--accent); color: #fff; font-weight: 700; font-size: 15px; }
  .updlater { min-height: 40px; padding: 0 12px; border-radius: 10px; border: 1px solid var(--line-strong); background: transparent; color: var(--ink-soft); font-size: 14.5px; }
  .updbar + .paperwarn { margin-top: 0; }
  .paperwarn { margin: auto 0 -6px; align-self: stretch; text-align: left; display: flex; gap: 8px; align-items: center; flex-wrap: wrap; padding: 12px 16px; border-radius: 14px; border: 1px solid rgba(245, 184, 61, 0.55); background: rgba(245, 184, 61, 0.12); color: #ffe2a3; font-size: 16px; line-height: 1.4; cursor: pointer; }
  .paperwarn .go { margin-left: auto; font-weight: 700; color: #ffd983; }
  .paperwarn + .month, .updbar + .month { margin-top: 0; }
  .month { margin: auto 4px -8px; font-size: 15px; color: #b9ccff; }
  .lowdisk { margin: 0 4px -8px; font-size: 15px; font-weight: 600; color: #ffb4a8; }
  .month + .lowdisk { margin-top: 0; }
  .lowdisk:first-of-type { margin-top: auto; }
  .disk { margin-top: auto; display: flex; align-items: center; gap: 20px; padding: 16px 20px; border-radius: 20px; background: #131b30; border: 1px solid #26335a; }
  .dlabel { display: flex; flex-direction: column; gap: 2px; min-width: 120px; }
  .dlabel span { font-size: 15px; color: #a9b5d3; }
  .dlabel strong { font-family: var(--font-display); font-size: 30px; font-weight: 700; color: #fff; }
  .segs { flex: 1; display: grid; grid-template-columns: repeat(20, minmax(0, 1fr)); gap: 3px; }
  .seg { height: 14px; border-radius: 3px; }
  .dsize { font-size: 15px; color: #a9b5d3; white-space: nowrap; }
  .quick { height: 54px; padding: 0 22px; border-radius: 16px; border: none; background: var(--accent); font-size: 17px; font-weight: 700; color: #fff; display: flex; align-items: center; gap: 10px; box-shadow: 0 0 16px var(--accent-glow); white-space: nowrap; }
  @media (max-width: 980px) {
    .tiles { grid-template-columns: repeat(2, minmax(0, 1fr)); }
    .disk { flex-wrap: wrap; }
    .segs { flex-basis: 100%; order: 3; }
  }
</style>
