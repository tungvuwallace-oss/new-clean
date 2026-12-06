<script lang="ts">
  import { track } from "../stores/telemetry";
  import {
    ollama,
    aiEnabled,
    appMode,
    setAppMode,
    flavor,
    aiModel,
    refreshOllama,
    setAiEnabled,
    setAiModel,
    searchShortcut,
    searchShortcutError,
    setSearchShortcutOn,
    textSize,
    setTextSize,
    type TextSize,
  } from "../stores/settings";
  import { ocrStatus, ping, openExternal, alwaysReadyGet, alwaysReadySet, backupCreate, backupInspect, backupRestore, BACKUP_NEEDS_PASSWORD, pickFolder, pickFilesOf, revealInFileManager, type BackupInfo, type BackupManifest } from "../bridge";
  import { formatBytes } from "../format";
  import { report as diagReport } from "../diag";
  import { copyPath } from "../bridge";
  import { RELEASES_REPO } from "../release";
  import { papers, initPapers } from "../stores/papers";
  import { statusOf, todayVN } from "../papers";
  import { updateState, autoUpdateCheck, checkNow, installNow, restartNow, setAutoUpdateCheck } from "../stores/update";
  import { securityItems, securityScore, diskSettingsUrl, type SecurityReport, type SecItem } from "../security";
  import { securityCheck, osPlatform, openSettingsUrl } from "../bridge";
  import { openTool } from "../stores/ui";
  import { onMount } from "svelte";
  import { t, locale, setLocale, type Locale } from "../i18n";
  import { cap } from "../stores/capability";
  import {
    watchRoots,
    suggestedRoots,
    refreshWatchRoots,
    addWatchedFolder,
    toggleSuggested,
    removeWatched,
    pendingCount,
    workerPaused,
    workerState,
  } from "../stores/watch";
  import { cleanupCounts, cleanupPurge, watchRootProgress, type CleanupCounts, type RootProgress } from "../bridge";
  import { getProfile, setProfile, type UserProfile } from "../bridge";
  import { showOnboarding } from "../stores/onboarding";

  // Per-folder indexing progress (polled) → keyed by path for quick lookup.
  let rootProg = $state<Record<string, RootProgress>>({});
  async function refreshRootProg() {
    const rows = await watchRootProgress();
    const m: Record<string, RootProgress> = {};
    for (const r of rows) m[r.path] = r;
    rootProg = m;
  }
  let progTimer: ReturnType<typeof setInterval> | null = null;
  onMount(() => {
    void refreshRootProg();
    progTimer = setInterval(refreshRootProg, 3000);
    return () => { if (progTimer) clearInterval(progTimer); };
  });

  let profile = $state<UserProfile>({ display_name: "", occupation: "", purpose: "", language: "", answer_style: "" });
  let profileSaved = $state(false);
  async function loadProfile() {
    profile = await getProfile();
  }
  async function saveProfile() {
    await setProfile(profile);
    profileSaved = true;
    setTimeout(() => (profileSaved = false), 2000);
  }
  onMount(loadProfile);

  let cleanup = $state<CleanupCounts>({ orphan: 0, failed: 0, missing: 0 });
  let cleanupBusy = $state<string | null>(null);
  let confirmKind = $state<string | null>(null);

  async function refreshCleanup() {
    cleanup = await cleanupCounts();
  }
  async function doPurge(kind: "orphan" | "failed" | "missing") {
    cleanupBusy = kind;
    confirmKind = null;
    try {
      await cleanupPurge(kind);
      await refreshCleanup();
    } finally {
      cleanupBusy = null;
    }
  }
  onMount(refreshCleanup);

  onMount(refreshWatchRoots);
  import PermissionBanner from "./PermissionBanner.svelte";
  import OllamaSetup from "./OllamaSetup.svelte";
  import AiExtras from "./AiExtras.svelte";
  import TelemetrySettings from "./TelemetrySettings.svelte";

  let refreshing = $state(false);
  let ocrLabel = $state("Tesseract OCR (vie+eng)");
  let ocrReady = $state(false);
  onMount(async () => {
    const [, label, ok] = await ocrStatus();
    ocrLabel = label;
    ocrReady = ok;
  });
  const isMac = typeof navigator !== "undefined" && navigator.userAgent.includes("Mac");

  // "Luôn sẵn sàng": start with the computer in the tray, closing only hides.
  let alwaysReady = $state(false);
  let alwaysReadyErr = $state("");
  onMount(async () => {
    alwaysReady = await alwaysReadyGet();
  });
  async function toggleAlwaysReady(on: boolean) {
    alwaysReadyErr = "";
    try {
      alwaysReady = await alwaysReadySet(on);
    } catch (e) {
      alwaysReady = !on;
      alwaysReadyErr = String(e);
    }
  }

  // Backup & restore.
  let bkIndex = $state(false);
  let bkBusy = $state(false);
  let bkDone = $state<BackupInfo | null>(null);
  let bkErr = $state("");
  let rsPath = $state("");
  let rsInfo = $state<BackupManifest | null>(null);
  // Optional password on the backup file (.bizztalk) — and asked for when restoring one.
  let bkLock = $state(false);
  let bkPw = $state("");
  let bkPw2 = $state("");
  let rsNeedPw = $state(false);
  let rsPw = $state("");
  async function doBackup(choose: boolean) {
    bkErr = "";
    bkDone = null;
    if (bkLock) {
      if (bkPw.length < 8) return void (bkErr = $t("vault.pwShort"));
      if (bkPw !== bkPw2) return void (bkErr = $t("vault.pwMismatch"));
    }
    const dir = choose ? await pickFolder() : undefined;
    if (choose && !dir) return;
    bkBusy = true;
    try {
      bkDone = await backupCreate(bkIndex, dir ?? undefined, bkLock ? bkPw : undefined);
      track("feature", { name: "backup", index: bkIndex, locked: bkLock });
      bkPw = bkPw2 = "";
    } catch (e) {
      bkErr = String(e);
    }
    bkBusy = false;
  }
  async function pickRestore() {
    bkErr = "";
    rsNeedPw = false;
    rsPw = "";
    const [p] = await pickFilesOf([{ name: "Bản sao lưu BIZZTALK", extensions: ["zip", "bizztalk"] }], false);
    if (!p) return;
    rsPath = p;
    await inspectRestore();
  }
  async function inspectRestore() {
    bkErr = "";
    try {
      rsInfo = await backupInspect(rsPath, rsPw || undefined);
      rsNeedPw = false;
    } catch (e) {
      const m = String(e);
      if (m.includes(BACKUP_NEEDS_PASSWORD)) rsNeedPw = true;
      else {
        bkErr = m;
        if (!rsNeedPw) rsPath = "";
      }
    }
  }
  async function doRestore() {
    bkBusy = true;
    try {
      await backupRestore(rsPath, rsPw || undefined);
      track("feature", { name: "restore" });
      location.reload();
    } catch (e) {
      bkErr = String(e);
      bkBusy = false;
    }
  }

  // "Sao chép thông tin để báo lỗi" — pasted into Zalo/email by the user.
  let diagCopied = $state(false);
  async function copyDiag() {
    const text = diagReport({
      version: appVersion,
      flavor: $flavor,
      mode: $appMode,
      os: navigator.userAgent.includes("Mac") ? "macOS" : navigator.userAgent.includes("Windows") ? "Windows" : navigator.platform,
      ram: $cap?.ram_gb,
      ai: $appMode === "full" ? ($ollama.running ? `Ollama đang chạy · ${$aiModel || "chưa chọn mô hình"}` : "Ollama chưa chạy") : undefined,
      textSize: $textSize,
    });
    try {
      await copyPath(text);
    } catch {
      await navigator.clipboard?.writeText(text).catch(() => {});
    }
    diagCopied = true;
    setTimeout(() => (diagCopied = false), 4000);
  }

  // About & updates.
  let appVersion = $state("");
  onMount(async () => {
    try {
      appVersion = (await ping()).version;
    } catch {
      /* dev without the core */
    }
  });

  // "Kiểm tra bảo mật".
  let secBusy = $state(false);
  let secItems = $state<SecItem[] | null>(null);
  let secOs = $state<"macos" | "windows" | "other">("other");
  const secScore = $derived(secItems ? securityScore(secItems) : null);
  async function runSecurity() {
    secBusy = true;
    try {
      const p = await osPlatform();
      secOs = p === "macos" || p === "windows" ? p : "other";
      const [r, up] = await Promise.all([securityCheck(), RELEASES_REPO ? checkNow() : Promise.resolve(null)]);
      await initPapers();
      const today = todayVN();
      const st = $papers.map((p) => statusOf(p, today));
      secItems = securityItems(r as SecurityReport, secOs, up?.kind === "newer" ? up.version : null, { expired: st.filter((x) => x === "expired").length, soon: st.filter((x) => x === "soon").length });
      const sc = securityScore(secItems);
      track("feature", { name: "security_check", ok: sc.ok, total: sc.total, disk: (r as SecurityReport).disk_encryption });
    } catch (e) {
      secItems = [{ level: "info", title: "Chưa kiểm tra được", detail: String(e), action: null }];
    }
    secBusy = false;
  }
  async function secAct(i: SecItem) {
    if (i.action === "disk" && secOs !== "other") await openSettingsUrl(diskSettingsUrl(secOs));
    else if (i.action === "vault") openTool("vault", "vault");
    else if (i.action === "transfer") openTool("transfer", "transfer");
    else if (i.action === "papers") openTool("papers", "papers");
    else if (i.action === "update") {
      const u = $updateState;
      if (u.kind === "newer" && u.inApp) await installNow();
      else if (u.kind === "newer") await openExternal(u.url);
    }
    else if (i.action === "backup") {
      if (i.actionLabel?.includes("mật khẩu")) bkLock = true;
      document.getElementById("bk-section")?.scrollIntoView({ behavior: "smooth", block: "start" });
    }
  }

  async function refresh() {
    refreshing = true;
    await refreshOllama();
    refreshing = false;
  }
</script>

<div class="settings">
  <div class="inner">
    <h1>{$t("set.title")}</h1>

    <PermissionBanner />

    <section class="block">
      <div class="block-head"><h2>{$t("mode.title")}</h2></div>
      {#if $flavor === "lite"}
        <p class="wsub">{$t("mode.liteBuild")}</p>
      {:else}
      <div class="modes">
        {#each ["lite", "full"] as m (m)}
          <label class="mode-opt" class:on={$appMode === m}>
            <input type="radio" name="appmode" checked={$appMode === m} onchange={() => void setAppMode(m as "lite" | "full")} />
            <span>
              <span class="label">{$t("mode." + m)}</span>
              <span class="sub">{$t("mode." + m + "Desc")}</span>
            </span>
          </label>
        {/each}
      </div>
      {/if}
    </section>

    {#if $appMode === "full"}
    <section class="block">
      <div class="block-head"><h2>{$t("profile.title")}</h2></div>
      <p class="wsub">{$t("profile.desc")}</p>

      <div class="pfield">
        <label for="pf-name">{$t("profile.name")}</label>
        <input id="pf-name" class="pinput" bind:value={profile.display_name} placeholder={$t("profile.namePh")} />
      </div>
      <div class="pfield">
        <label for="pf-occ">{$t("profile.occupation")}</label>
        <input id="pf-occ" class="pinput" bind:value={profile.occupation} placeholder={$t("profile.occupationPh")} />
      </div>
      <div class="pfield">
        <label for="pf-purpose">{$t("profile.purpose")}</label>
        <input id="pf-purpose" class="pinput" bind:value={profile.purpose} placeholder={$t("profile.purposePh")} />
      </div>
      <div class="pfield">
        <label for="pf-lang">{$t("profile.language")}</label>
        <select id="pf-lang" class="pinput" bind:value={profile.language}>
          <option value="">{$t("profile.langAuto")}</option>
          <option value="vi">Tiếng Việt</option>
          <option value="en">English</option>
          <option value="ja">日本語</option>
        </select>
      </div>
      <div class="pfield">
        <label for="pf-style">{$t("profile.style")}</label>
        <select id="pf-style" class="pinput" bind:value={profile.answer_style}>
          <option value="">{$t("profile.styleAuto")}</option>
          <option value="concise">{$t("profile.styleConcise")}</option>
          <option value="detailed">{$t("profile.styleDetailed")}</option>
          <option value="steps">{$t("profile.styleSteps")}</option>
          <option value="tables">{$t("profile.styleTables")}</option>
        </select>
      </div>

      <div class="psave-row">
        <button class="psave" onclick={saveProfile}>{$t("profile.save")}</button>
        {#if profileSaved}<span class="psaved">{$t("profile.saved")}</span>{/if}
        <button class="rerun" onclick={() => showOnboarding.set(true)}>{$t("ob.rerun")}</button>
      </div>
      <p class="disclaimer">{$t("profile.note")}</p>
    </section>

    <section class="block">
      <div class="block-head">
        <h2>{$t("set.ai")}</h2>
        <button class="refresh" onclick={refresh} disabled={refreshing}>
          {refreshing ? $t("perm.rechecking") : $t("set.recheck")}
        </button>
      </div>

      <OllamaSetup />

      {#if $ollama.running && $ollama.models.length > 0}
        <div class="status on">
          <span class="dot"></span>
          {$t("set.ollamaRunning", { n: $ollama.models.length })}
        </div>

        <label class="row toggle">
          <span>
            <span class="label">{$t("set.enableAI")}</span>
            <span class="sub">{$t("set.enableAIDesc")}</span>
          </span>
          <input type="checkbox" checked={$aiEnabled} onchange={(e) => setAiEnabled((e.target as HTMLInputElement).checked)} />
        </label>

        <label class="row">
          <span class="label">{$t("set.model")}</span>
          <select value={$aiModel} onchange={(e) => setAiModel((e.target as HTMLSelectElement).value)}>
            {#each $ollama.models as m (m)}
              <option value={m}>{m}</option>
            {/each}
          </select>
        </label>
      {/if}

      <AiExtras />

      <p class="disclaimer">{$t("set.aiDisclaimer")}</p>
    </section>

    {/if}

    <section class="block">
      <div class="block-head"><h2>{$t("qs.setTitle")}</h2></div>
      <label class="row toggle">
        <span>
          <span class="label">{$t("qs.setLabel")}</span>
          <span class="sub">{$t("qs.setDesc")}</span>
        </span>
        <input type="checkbox" checked={$searchShortcut} onchange={(e) => setSearchShortcutOn((e.target as HTMLInputElement).checked)} />
      </label>
      {#if $searchShortcutError}<p class="disclaimer">{$searchShortcutError}</p>{/if}
      <label class="row toggle">
        <span>
          <span class="label">{$t("ready.label")}</span>
          <span class="sub">{$t("ready.desc")}</span>
        </span>
        <input type="checkbox" checked={alwaysReady} onchange={(e) => toggleAlwaysReady((e.target as HTMLInputElement).checked)} />
      </label>
      {#if alwaysReadyErr}<p class="disclaimer">{alwaysReadyErr}</p>{/if}
      <p class="disclaimer">{isMac ? $t("ready.openWithMac") : $t("ready.openWithWin")}</p>
    </section>

    <section class="block">
      <div class="block-head">
        <h2>{$t("set.display")}</h2>
      </div>
      <label class="row">
        <span class="label">{$t("set.languageDesc")}</span>
        <select value={$locale} onchange={(e) => setLocale((e.target as HTMLSelectElement).value as Locale)}>
          <option value="vi">Tiếng Việt</option>
          <option value="en">English</option>
        </select>
      </label>
      <div class="row">
        <span class="label">{$t("set.textSize")}</span>
        <div class="sizes" role="radiogroup" aria-label={$t("set.textSize")}>
          {#each [["normal", "set.sizeNormal", 14], ["large", "set.sizeLarge", 16], ["xlarge", "set.sizeXLarge", 18]] as [v, k, px] (v)}
            <button role="radio" aria-checked={$textSize === v} class="size" class:on={$textSize === v} style:font-size="{px}px" onclick={() => setTextSize(v as TextSize)}>{$t(k as string)}</button>
          {/each}
        </div>
      </div>
      <p class="disclaimer">{$t("set.textSizeHint")}</p>
    </section>

    {#if $appMode === "full"}
    {#if $cap}
      <section class="block">
        <div class="block-head">
          <h2>{$t("watch.title")}</h2>
        </div>
        <p class="wsub">{$t("watch.desc")}</p>

        <div class="wgroup-title">{$t("watch.suggested")}</div>
        <div class="wchips">
          {#each $suggestedRoots as r (r.path)}
            <button class="wchip" class:on={r.enabled} onclick={() => toggleSuggested(r)}>
              <span class="wdot" class:on={r.enabled}></span>{r.name}
            </button>
          {/each}
        </div>

        <div class="wgroup-title">{$t("watch.added")}</div>
        {#if $watchRoots.length === 0}
          <p class="wempty">{$t("watch.empty")}</p>
        {:else}
          <ul class="wlist">
            {#each $watchRoots as r (r.path)}
              {@const pr = rootProg[r.path]}
              {@const total = pr?.total ?? 0}
              {@const done = pr?.done ?? 0}
              {@const pctv = total > 0 ? Math.round((done / total) * 100) : 100}
              <li class="writem">
                <div class="wtop">
                  <span class="wname" title={r.path}>{r.name}</span>
                  <button class="wremove" onclick={() => removeWatched(r.path)}>{$t("watch.remove")}</button>
                </div>
                <span class="wpath">{r.path}</span>
                <div class="wbar-wrap">
                  <div class="wbar"><div class="wbar-fill" class:done={pctv >= 100} style="width:{pctv}%"></div></div>
                  <span class="wbar-txt">
                    {#if total === 0}
                      {$t("watch.scanning")}
                    {:else if pctv >= 100}
                      {$t("watch.rootDone", { n: total })}
                    {:else}
                      {$t("watch.rootProg", { done, total, pct: pctv })}
                    {/if}
                  </span>
                </div>
              </li>
            {/each}
          </ul>
        {/if}

        <button class="waddbtn" onclick={addWatchedFolder}>{$t("watch.add")}</button>
        {#if $pendingCount > 0 || $workerState}
          <div class="wworker">
            <span class="wprog">{$workerState || $t("watch.pending", { n: $pendingCount })}</span>
            <button class="wpause" onclick={() => workerPaused.update((v) => !v)}>
              {$workerPaused ? $t("watch.resume") : $t("watch.pause")}
            </button>
          </div>
        {/if}
        <p class="disclaimer">{$t("watch.note")}</p>
      </section>
    {/if}

    <section class="block">
      <div class="block-head"><h2>{$t("clean.title")}</h2></div>
      <p class="wsub">{$t("clean.desc")}</p>

      {#each [ ["orphan", cleanup.orphan], ["failed", cleanup.failed], ["missing", cleanup.missing] ] as [kind, count] (kind)}
        <div class="crow">
          <div class="cinfo">
            <span class="cname">{$t(`clean.${kind}`)}</span>
            <span class="cdesc">{$t(`clean.${kind}Desc`)}</span>
          </div>
          <span class="ccount">{count}</span>
          {#if confirmKind === kind}
            <span class="cconfirm">
              <button class="cyes" onclick={() => doPurge(kind as "orphan" | "failed" | "missing")}>{$t("clean.confirmYes")}</button>
              <button class="cno" onclick={() => (confirmKind = null)}>{$t("clean.confirmNo")}</button>
            </span>
          {:else}
            <button
              class="cpurge"
              disabled={Number(count) === 0 || cleanupBusy !== null}
              onclick={() => (confirmKind = kind as string)}
            >
              {cleanupBusy === kind ? $t("clean.purging") : $t("clean.purge")}
            </button>
          {/if}
        </div>
      {/each}
      <p class="disclaimer">{$t("clean.note")}</p>
    </section>

    {#if $cap}
      <section class="block">
        <div class="block-head">
          <h2>{$t("cap.title")}</h2>
        </div>
        <div class="cap-grid">
          <div class="cap-row"><span class="cap-k">{$t("cap.ram")}</span><span class="cap-v">{$cap.ram_gb || "?"} GB</span></div>
          <div class="cap-row"><span class="cap-k">{$t("cap.cpu")}</span><span class="cap-v">{$cap.cpu_cores}</span></div>
          <div class="cap-row"><span class="cap-k">{$t("cap.class")}</span><span class="cap-v">{$cap.class === "low" ? $t("cap.classLow") : $cap.class === "mid" ? $t("cap.classMid") : $t("cap.classHigh")}</span></div>
          <div class="cap-row"><span class="cap-k">{$t("cap.tier")}</span><span class="cap-v">{$t("cap.tier" + $cap.tier)}</span></div>
        </div>

        <div class="cap-feats">
          <span class="cap-feats-title">{$t("cap.features")}</span>
          {#each [["cap.featAI", $cap.can_ai], ["cap.featOverview", $cap.can_overview], ["cap.featTopic", $cap.can_topic_sort]] as f (f[0])}
            <div class="cap-feat">
              <span class="feat-dot" class:on={f[1]}></span>
              <span class="feat-name">{$t(f[0] as string)}</span>
              <span class="feat-state">{f[1] ? $t("cap.on") : $t("cap.off")}</span>
            </div>
          {/each}
        </div>
        <p class="disclaimer">{$t("cap.note")}</p>
      </section>
    {/if}

    <section class="block">
      <div class="block-head">
        <h2>{$t("set.ocr")}</h2>
      </div>
      <div class="status" class:on={ocrReady}>
        <span class="dot"></span>
        {#if ocrReady}
          {$t("set.ocrReady", { label: ocrLabel })}
        {:else}
          {$t("set.ocrMissing", { label: ocrLabel })}
          {#if isMac}<span class="mono">brew install tesseract tesseract-lang</span>{:else}{$t("set.ocrMissingWin")}{/if}
        {/if}
      </div>
      <p class="disclaimer">{$t("set.ocrDesc")}</p>
    </section>
    {/if}

    <section class="block sec">
      <div class="block-head"><h2>Kiểm tra bảo mật</h2>{#if secScore}<span class="sec-score" class:good={secScore.ok === secScore.total}>{secScore.ok}/{secScore.total} mục an toàn</span>{/if}</div>
      <p class="disclaimer">Xem nhanh giấy tờ của bạn đã được bảo vệ chưa: mã hoá ổ đĩa, giấy tờ nhạy cảm nằm lung tung, két sắt, sao lưu. Chỉ xem, không thay đổi gì trên máy.</p>
      <div class="about-row">
        <button class="psave" onclick={runSecurity} disabled={secBusy}>{secBusy ? "Đang kiểm tra…" : secItems ? "Kiểm tra lại" : "Kiểm tra ngay"}</button>
      </div>
      {#if secItems}
        <ul class="sec-list">
          {#each secItems as i (i.title)}
            <li class={i.level}>
              <span class="sec-ic" aria-hidden="true">{i.level === "ok" ? "✅" : i.level === "warn" ? "⚠️" : "ℹ️"}</span>
              <span class="sec-body"><b>{i.title}</b><small>{i.detail}</small></span>
              {#if i.action && i.actionLabel}<button class="refresh big" onclick={() => secAct(i)}>{i.actionLabel}</button>{/if}
            </li>
          {/each}
        </ul>
      {/if}
    </section>

    <TelemetrySettings />

    <section class="block" id="bk-section">
      <div class="block-head"><h2>{$t("bk.title")}</h2></div>
      <p class="disclaimer">{$t("bk.desc")}</p>
      {#if $appMode === "full"}
        <label class="row toggle">
          <span>
            <span class="label">{$t("bk.withIndex")}</span>
            <span class="sub">{$t("bk.withIndexDesc")}</span>
          </span>
          <input type="checkbox" bind:checked={bkIndex} />
        </label>
      {/if}
      <label class="row toggle">
        <span>
          <span class="label">{$t("bk.lock")}</span>
          <span class="sub">{$t("bk.lockDesc")}</span>
        </span>
        <input type="checkbox" bind:checked={bkLock} />
      </label>
      {#if bkLock}
        <div class="bk-pw">
          <input type="password" placeholder={$t("vault.pw")} bind:value={bkPw} autocomplete="new-password" aria-label={$t("vault.pw")} />
          <input type="password" placeholder={$t("vault.pw2")} bind:value={bkPw2} autocomplete="new-password" aria-label={$t("vault.pw2")} />
          <p class="sub">{$t("bk.lockWarn")}</p>
        </div>
      {/if}
      <div class="about-row">
        <button class="psave" onclick={() => doBackup(false)} disabled={bkBusy}>{bkBusy ? $t("bk.busy") : $t("bk.save")}</button>
        <button class="refresh big" onclick={() => doBackup(true)} disabled={bkBusy}>{$t("bk.saveTo")}</button>
        <button class="refresh big" onclick={pickRestore} disabled={bkBusy}>{$t("bk.restore")}</button>
      </div>
      {#if bkDone}
        {@const d = bkDone}
        <p class="bk-ok">{$t("bk.done", { size: formatBytes(d.size) })} <button class="linkish" onclick={() => revealInFileManager(d.path)}>{$t("bk.show")}</button></p>
      {/if}
      {#if rsNeedPw && !rsInfo}
        <form class="bk-confirm" onsubmit={(e) => { e.preventDefault(); void inspectRestore(); }}>
          <b>{$t("bk.needPw")}</b>
          <div class="bk-pw">
            <input type="password" placeholder={$t("vault.pw")} bind:value={rsPw} autocomplete="current-password" aria-label={$t("vault.pw")} />
          </div>
          <div class="about-row">
            <button type="button" class="refresh big" onclick={() => { rsNeedPw = false; rsPath = ""; rsPw = ""; bkErr = ""; }}>{$t("bk.cancel")}</button>
            <button type="submit" class="psave" disabled={!rsPw}>{$t("bk.openPw")}</button>
          </div>
        </form>
      {/if}
      {#if rsInfo}
        <div class="bk-confirm" role="alertdialog" aria-label={$t("bk.confirmTitle")}>
          <b>{$t("bk.confirmTitle")}</b>
          <p>{$t("bk.confirmBody", { date: rsInfo.created.split("-").reverse().join("/"), v: rsInfo.version })}{rsInfo.with_index ? " " + $t("bk.confirmIndex") : ""}</p>
          <p class="sub">{$t("bk.confirmSafe")}</p>
          <div class="about-row">
            <button class="refresh big" onclick={() => { rsInfo = null; rsPath = ""; rsPw = ""; }} disabled={bkBusy}>{$t("bk.cancel")}</button>
            <button class="psave" onclick={doRestore} disabled={bkBusy}>{bkBusy ? $t("bk.busy") : $t("bk.confirmGo")}</button>
          </div>
        </div>
      {/if}
      {#if bkErr}<p class="bk-err">{bkErr}</p>{/if}
    </section>

    <section class="block about">
      <div class="block-head"><h2>{$t("about.title")}</h2></div>
      <p class="about-line">
        <b>BIZZTALK</b>{appVersion ? ` · ${$t("about.version", { v: appVersion })}` : ""} ·
        {$flavor === "lite" ? $t("about.lite") : $t("about.full")} · {$t("about.free")}
      </p>
      <p class="disclaimer">{$t("about.privacy")}</p>
      {#if RELEASES_REPO}
        {@const u = $updateState}
        <div class="about-row">
          <button class="refresh big" onclick={() => checkNow()} disabled={u.kind === "checking" || u.kind === "downloading"}>{u.kind === "checking" ? $t("about.checking") : $t("about.check")}</button>
          {#if u.kind === "latest"}
            <span class="ok">{$t("about.latest")}</span>
          {:else if u.kind === "newer"}
            <span class="new">{$t("about.newer", { v: u.version })}{u.date ? ` (${u.date})` : ""}</span>
            {#if u.inApp}
              <button class="psave" onclick={installNow}>Cập nhật ngay</button>
            {:else}
              <button class="psave" onclick={() => openExternal(u.url)}>{$t("about.download")}</button>
            {/if}
          {:else if u.kind === "failed"}
            <span class="muted">{$t("about.failed")}</span>
          {/if}
        </div>
        {#if u.kind === "downloading"}
          <div class="upd" role="status">
            <span>Đang tải bản {u.version}… {u.text}</span>
            <div class="upd-bar"><div class="upd-fill" class:indet={u.pct === null} style:width={u.pct === null ? "35%" : `${u.pct}%`}></div></div>
            <span class="muted">App kiểm tra chữ ký của file trước khi cài. Đừng tắt máy.</span>
          </div>
        {:else if u.kind === "ready"}
          <div class="about-row">
            <span class="ok">✓ Đã cài xong bản {u.version}.</span>
            <button class="psave" onclick={restartNow}>Khởi động lại để dùng bản mới</button>
          </div>
        {:else if u.kind === "error"}
          <p class="bk-err">{u.message}</p>
          <div class="about-row"><button class="refresh" onclick={() => openExternal(u.url)}>{$t("about.download")}</button></div>
        {/if}
        {#if u.kind === "newer"}
          {#if u.notes}<p class="disclaimer">{u.notes.slice(0, 300)}</p>{/if}
          <p class="disclaimer">{u.inApp ? "App tự tải, kiểm tra chữ ký rồi cài — tài liệu, cài đặt và lịch sử được giữ nguyên." : $t("about.keep")}</p>
        {/if}
        <label class="upd-auto"><input type="checkbox" checked={$autoUpdateCheck} onchange={(e) => setAutoUpdateCheck(e.currentTarget.checked)} /> Tự kiểm tra bản mới mỗi ngày (chỉ hỏi GitHub số phiên bản mới nhất, không gửi gì về bạn)</label>
      {/if}
      <div class="about-row">
        <button class="refresh big" onclick={copyDiag}>{$t("about.diag")}</button>
        {#if diagCopied}<span class="ok">{$t("about.diagDone")}</span>{/if}
      </div>
      <p class="disclaimer">{$t("about.diagHint")}</p>
    </section>
  </div>
</div>

<style>
  .settings { height: 100%; overflow: auto; background: var(--bg); }
  .inner { max-width: 620px; margin: 0 auto; padding: 40px 32px 64px; }
  h1 { margin: 0 0 24px; font-size: 26px; font-weight: 680; letter-spacing: -0.02em; color: var(--ink); }

  .block {
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: var(--radius-lg);
    padding: 20px;
    margin-bottom: 16px;
  }
  .modes { display: flex; flex-direction: column; gap: 8px; }
  .mode-opt { display: flex; gap: 12px; align-items: flex-start; padding: 12px 14px; border: 1px solid var(--line); border-radius: var(--radius); cursor: pointer; }
  .mode-opt.on { border-color: var(--accent); background: var(--accent-tint); }
  .mode-opt input { margin-top: 3px; accent-color: var(--accent); }
  .mode-opt .label { display: block; font-size: 13.5px; font-weight: 620; color: var(--ink); }
  .mode-opt .sub { display: block; font-size: 12px; color: var(--ink-soft); margin-top: 2px; line-height: 1.45; }
  .bk-ok { margin: 10px 0 0; font-size: 13px; color: var(--ok, #34c759); }
  .bk-err { margin: 10px 0 0; font-size: 13px; color: var(--warn); }
  .bk-pw { display: flex; flex-wrap: wrap; gap: 8px; margin: 8px 0; }
  .bk-pw input { flex: 1 1 200px; height: 38px; padding: 0 12px; border: 1px solid var(--line-strong); border-radius: 8px; background: var(--bg); color: var(--ink); font-size: 14px; }
  .bk-pw .sub { flex-basis: 100%; margin: 0; font-size: 12.5px; color: var(--warn); line-height: 1.5; }
  .linkish { background: none; border: none; padding: 0; color: var(--accent); font-size: 13px; cursor: pointer; text-decoration: underline; }
  .bk-confirm { margin-top: 12px; padding: 14px 16px; border: 1px solid var(--warn); border-radius: 12px; background: var(--bg); font-size: 13.5px; color: var(--ink); }
  .bk-confirm p { margin: 6px 0; line-height: 1.5; }
  .bk-confirm .sub { color: var(--ink-soft); font-size: 12.5px; }
  .sizes { display: flex; gap: 6px; flex-wrap: wrap; }
  .size { min-height: 36px; padding: 0 14px; border: 1px solid var(--line-strong); border-radius: 8px; background: var(--bg); color: var(--ink-soft); cursor: pointer; }
  .size.on { border-color: var(--accent); background: var(--accent-tint); color: var(--ink); font-weight: 640; }
  .about-line { margin: 0 0 6px; font-size: 13.5px; color: var(--ink); }
  .refresh.big { height: 34px; padding: 0 16px; font-size: 13px; }
  .sec-score { margin-left: auto; font-size: 13px; font-weight: 640; color: var(--warn); }
  .sec-score.good { color: var(--ok, #34c759); }
  .sec-list { list-style: none; margin: 12px 0 0; padding: 0; display: flex; flex-direction: column; gap: 8px; }
  .sec-list li { display: flex; gap: 12px; align-items: center; padding: 12px 14px; border: 1px solid var(--line); border-radius: 12px; background: var(--bg); }
  .sec-list li.warn { border-color: var(--warn); }
  .sec-ic { font-size: 18px; }
  .sec-body { flex: 1; min-width: 0; }
  .sec-body b { display: block; font-size: 14px; color: var(--ink); font-weight: 620; }
  .sec-body small { display: block; font-size: 12.5px; color: var(--ink-soft); line-height: 1.5; margin-top: 2px; }
  .upd { display: flex; flex-direction: column; gap: 8px; margin: 4px 0 10px; font-size: 15px; }
  .upd-bar { height: 10px; border-radius: 6px; background: var(--line); overflow: hidden; max-width: 480px; }
  .upd-fill { height: 100%; background: var(--accent); border-radius: 6px; transition: width 0.3s; }
  .upd-fill.indet { animation: upd-move 1.4s ease-in-out infinite; }
  @keyframes upd-move { 0% { margin-left: -35%; } 100% { margin-left: 100%; } }
  .upd-auto { display: flex; gap: 10px; align-items: flex-start; font-size: 14.5px; line-height: 1.45; color: var(--ink-soft); margin: 6px 0 12px; }
  .upd-auto input { width: 18px; height: 18px; accent-color: var(--accent); flex-shrink: 0; margin-top: 2px; }
  .about-row { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; margin-top: 10px; }
  .about-row .ok { color: var(--ok, #34c759); font-size: 13px; }
  .about-row .new { color: var(--accent); font-size: 13px; font-weight: 600; }
  .about-row .muted { color: var(--ink-faint); font-size: 12.5px; }
  .block-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 14px; }
  h2 { margin: 0; font-size: 15px; font-weight: 640; color: var(--ink); }
  .refresh {
    height: 28px; padding: 0 12px; font-size: 12px; font-weight: 600;
    background: var(--bg); border: 1px solid var(--line-strong); border-radius: var(--radius-sm); color: var(--ink-soft);
  }
  .refresh:hover:not(:disabled) { color: var(--ink); }
  .refresh:disabled { opacity: 0.6; }

  .status {
    display: inline-flex; align-items: center; gap: 8px;
    font-size: 13px; color: var(--ink-soft);
    padding: 8px 12px; background: var(--bg); border-radius: var(--radius-sm);
    margin-bottom: 14px;
  }
  .status .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--ink-faint); }
  .status.on { color: var(--ink); }
  .status.on .dot { background: #34c759; box-shadow: 0 0 0 2.5px rgba(52,199,89,0.18); }
  .mono { font-family: var(--font-mono); font-size: 11.5px; color: var(--ink-soft); background: var(--bg); padding: 1px 5px; border-radius: 4px; }

  .row {
    display: flex; align-items: center; justify-content: space-between; gap: 16px;
    padding: 12px 0; border-top: 1px solid var(--line);
  }
  .row.toggle { align-items: flex-start; }
  .label { font-size: 13.5px; font-weight: 550; color: var(--ink); display: block; }
  .sub { font-size: 12px; color: var(--ink-faint); display: block; margin-top: 2px; }
  select {
    height: 32px; padding: 0 8px; border: 1px solid var(--line-strong); border-radius: var(--radius-sm);
    background: var(--bg); font-size: 13px; color: var(--ink); font-family: inherit;
  }
  input[type="checkbox"] { width: 18px; height: 18px; accent-color: var(--accent); }

  .disclaimer {
    margin: 14px 0 0; padding-top: 14px; border-top: 1px solid var(--line);
    font-size: 11.5px; line-height: 1.55; color: var(--ink-faint);
  }

  .cap-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 8px 20px; }

  .wsub { font-size: 12.5px; line-height: 1.55; color: var(--ink-soft); margin: 0 0 14px; }
  .wgroup-title { font-size: 11px; text-transform: uppercase; letter-spacing: 0.03em; color: var(--ink-faint); font-weight: 640; margin: 12px 0 8px; }
  .wchips { display: flex; flex-wrap: wrap; gap: 8px; }
  .wchip { display: inline-flex; align-items: center; gap: 7px; padding: 6px 12px; border: 1px solid var(--line); border-radius: 999px; background: var(--surface); font-size: 13px; color: var(--ink); cursor: pointer; }
  .wchip.on { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 8%, transparent); }
  .wdot { width: 7px; height: 7px; border-radius: 50%; background: var(--ink-faint); opacity: 0.4; }
  .wdot.on { background: var(--accent); opacity: 1; }
  .wempty { font-size: 12.5px; color: var(--ink-faint); line-height: 1.5; margin: 0; }
  .wlist { list-style: none; padding: 0; margin: 0; display: flex; flex-direction: column; gap: 6px; }
  .writem { display: flex; flex-direction: column; gap: 6px; padding: 12px 0; border-bottom: 1px solid var(--line); }
  .wtop { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  .wbar-wrap { display: flex; align-items: center; gap: 10px; margin-top: 2px; }
  .wbar { flex: 1; height: 7px; background: var(--bg); border-radius: 20px; overflow: hidden; }
  .wbar-fill { height: 100%; background: var(--accent); border-radius: 20px; transition: width 0.4s ease; }
  .wbar-fill.done { background: color-mix(in srgb, var(--accent) 55%, #7bbf8a); }
  .wbar-txt { font-size: 11.5px; color: var(--ink-soft); white-space: nowrap; min-width: 120px; text-align: right; }
  .wname { font-size: 13px; font-weight: 620; color: var(--ink); }
  .wpath { font-size: 11px; color: var(--ink-faint); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .wremove { font-size: 12px; color: var(--ink-soft); background: none; border: none; cursor: pointer; text-decoration: underline; }
  .waddbtn { margin-top: 12px; padding: 8px 14px; border: 1px solid var(--line); border-radius: 8px; background: var(--surface); font-size: 13px; color: var(--ink); cursor: pointer; }
  .wworker { margin-top: 12px; display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 10px 12px; border: 1px solid var(--line); border-radius: 8px; background: color-mix(in srgb, var(--accent) 5%, transparent); }
  .wprog { font-size: 12.5px; color: var(--accent); font-weight: 560; }
  .pfield { display: flex; flex-direction: column; gap: 5px; margin-bottom: 12px; }
  .pfield label { font-size: 12.5px; font-weight: 600; color: var(--ink-soft); }
  .pinput { height: 36px; padding: 0 12px; border: 1px solid var(--line); border-radius: 8px; background: var(--panel); color: var(--ink); font-size: 13px; outline: none; }
  .pinput:focus { border-color: var(--accent); }
  .psave-row { display: flex; align-items: center; gap: 12px; margin-top: 6px; }
  .psave { height: 36px; padding: 0 18px; background: var(--accent); color: #fff; border: none; border-radius: 8px; font-size: 13px; font-weight: 600; cursor: pointer; }
  .psaved { font-size: 12.5px; color: var(--accent); font-weight: 600; }
  .rerun { margin-left: auto; height: 36px; padding: 0 14px; background: none; border: 1px solid var(--line); border-radius: 8px; font-size: 12.5px; color: var(--ink-soft); cursor: pointer; }
  .crow { display: grid; grid-template-columns: 1fr auto auto; align-items: center; gap: 14px; padding: 10px 0; border-bottom: 1px solid var(--line); }
  .cinfo { display: flex; flex-direction: column; gap: 2px; }
  .cname { font-size: 13.5px; font-weight: 620; color: var(--ink); }
  .cdesc { font-size: 11.5px; color: var(--ink-faint); }
  .ccount { font-size: 15px; font-weight: 680; color: var(--ink); min-width: 32px; text-align: right; }
  .cpurge { font-size: 12px; color: var(--ink-soft); background: none; border: 1px solid var(--line); border-radius: 6px; padding: 5px 12px; cursor: pointer; }
  .cpurge:disabled { opacity: 0.4; cursor: default; }
  .cconfirm { display: flex; gap: 6px; }
  .cyes { font-size: 12px; color: #fff; background: #c0392b; border: none; border-radius: 6px; padding: 5px 12px; cursor: pointer; }
  .cno { font-size: 12px; color: var(--ink-soft); background: none; border: 1px solid var(--line); border-radius: 6px; padding: 5px 10px; cursor: pointer; }
  .wpause { font-size: 12px; color: var(--ink-soft); background: none; border: 1px solid var(--line); border-radius: 6px; padding: 4px 10px; cursor: pointer; }
  .cap-row { display: flex; justify-content: space-between; align-items: baseline; padding: 6px 0; border-bottom: 1px solid var(--line); }
  .cap-k { font-size: 12.5px; color: var(--ink-soft); }
  .cap-v { font-size: 13px; font-weight: 640; color: var(--ink); }
  .cap-feats { margin-top: 16px; display: flex; flex-direction: column; gap: 8px; }
  .cap-feats-title { font-size: 11px; text-transform: uppercase; letter-spacing: 0.03em; color: var(--ink-faint); font-weight: 640; }
  .cap-feat { display: flex; align-items: center; gap: 9px; }
  .feat-dot { width: 8px; height: 8px; border-radius: 50%; background: var(--ink-faint); opacity: 0.4; flex-shrink: 0; }
  .feat-dot.on { background: var(--accent); opacity: 1; }
  .feat-name { flex: 1; font-size: 13px; color: var(--ink); }
  .feat-state { font-size: 12px; font-weight: 600; color: var(--ink-soft); }
</style>
