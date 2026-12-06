<script lang="ts">
  import { track } from "../stores/telemetry";
  // Private vault: create / unlock with a password, put files in (originals go
  // to the Trash only after the encrypted copy was verified), take files out,
  // find sensitive files lying around. Locks itself when you leave this screen.
  import { onMount, onDestroy } from "svelte";
  import {
    vaultStatus,
    vaultCreate,
    vaultUnlock,
    vaultLock,
    vaultList,
    vaultAdd,
    vaultExtract,
    vaultDelete,
    findSensitiveFiles,
    findSensitiveContent,
    onToolProgress,
    onVaultLocked,
    pickFilesOf,
    pickFolder,
    revealInFileManager,
    type VaultStatus,
    type VaultEntry,
    type SensitiveFile,
  } from "../bridge";
  import { formatBytes } from "../format";
  import { t, tr } from "../i18n";
  import { recordActivity } from "../stores/activity";

  let st = $state<VaultStatus | null>(null);
  let pw = $state("");
  let pw2 = $state("");
  let understood = $state(false);
  let busy = $state(false);
  let msg = $state("");
  let err = $state("");
  let entries = $state<VaultEntry[]>([]);
  let sel = $state<Record<string, boolean>>({});
  let trashOriginals = $state(true);
  let sensitive = $state<SensitiveFile[] | null>(null);
  let sensSel = $state<Record<string, boolean>>({});
  let deep = $state<{ done: number; total: number } | null>(null);
  let deepNote = $state("");
  let withOcr = $state(true);

  const selectedIds = $derived(Object.keys(sel).filter((k) => sel[k]));
  const sensPaths = $derived(Object.keys(sensSel).filter((k) => sensSel[k]));

  async function refresh() {
    st = await vaultStatus().catch(() => null);
    if (st?.unlocked) entries = await vaultList().catch(() => []);
  }
  onMount(() => {
    void refresh();
    // Locked by itself (5 minutes unused, or the window went to the tray): close the list.
    const off = onVaultLocked((why) => {
      entries = [];
      sel = {};
      err = "";
      msg = $t(why === "idle" ? "vault.autoLocked" : "vault.hiddenLocked");
      void refresh();
    });
    return () => void off.then((f) => f());
  });
  // Never leave the vault open behind the user's back.
  onDestroy(() => void vaultLock().catch(() => {}));

  async function act(fn: () => Promise<void>) {
    busy = true;
    err = "";
    msg = "";
    try {
      await fn();
    } catch (e) {
      err = String(e).replace(/^Error:\s*/, "");
    } finally {
      busy = false;
    }
  }

  const create = () =>
    act(async () => {
      if (pw.length < 8) throw new Error($t("vault.pwShort"));
      // The computer double-checks (common / repeated / sequential passwords are refused there).
      if (pw !== pw2) throw new Error($t("vault.pwMismatch"));
      await vaultCreate(pw);
      pw = pw2 = "";
      await refresh();
    });
  const unlock = () =>
    act(async () => {
      await vaultUnlock(pw);
      pw = "";
      await refresh();
    });
  const lock = () =>
    act(async () => {
      await vaultLock();
      entries = [];
      sel = {};
      await refresh();
    });

  async function addPaths(paths: string[]) {
    if (!paths.length) return;
    await act(async () => {
      const r = await vaultAdd(paths, trashOriginals);
      track("feature", { name: "vault_add", n: r.verified.length, trash: trashOriginals });
      entries = await vaultList();
      msg = tr(trashOriginals ? "vault.addedMoved" : "vault.added", { n: r.verified.length });
      if (r.skipped.length) err = r.skipped.map((s) => `${s.path.split(/[\\/]/).pop()}: ${s.reason}`).join("\n");
      if (r.verified.length) recordActivity({ kind: "tool", folder: st?.dir ?? "", count: r.verified.length, note: tr("vault.hist", { n: r.verified.length }) });
      if (sensitive) sensitive = sensitive.filter((f) => !r.verified.includes(f.path));
      sensSel = {};
    });
  }
  const addFiles = async () => addPaths(await pickFilesOf(undefined, true));
  const extract = () =>
    act(async () => {
      const dest = await pickFolder();
      if (!dest) return;
      const out = await vaultExtract(selectedIds, dest);
      msg = tr("vault.extracted", { n: out.length });
      if (out[0]) void revealInFileManager(out[0]);
      sel = {};
    });
  const remove = () =>
    act(async () => {
      if (!confirm(tr("vault.delConfirm", { n: selectedIds.length }))) return;
      const n = await vaultDelete(selectedIds);
      entries = await vaultList();
      msg = tr("vault.deleted", { n });
      sel = {};
    });
  const scan = () =>
    act(async () => {
      sensitive = await findSensitiveFiles();
      const pre: Record<string, boolean> = {};
      sensitive.forEach((f) => (pre[f.path] = true));
      sensSel = pre;
    });
  // Read what is INSIDE files (and photos, with OCR) — finds “Scan_0012.jpg” that is really an ID card.
  const deepScan = () =>
    act(async () => {
      deep = { done: 0, total: 0 };
      deepNote = "";
      const un = await onToolProgress((p) => (deep = p)).catch(() => undefined);
      try {
        const have = sensitive ?? (await findSensitiveFiles());
        const r = await findSensitiveContent(withOcr, have.map((f) => f.path));
        const known = new Set(have.map((f) => f.path));
        const extra = r.files.filter((f) => !known.has(f.path));
        sensitive = [...have, ...extra];
        const pre = { ...sensSel };
        extra.forEach((f) => (pre[f.path] = true));
        sensSel = pre;
        deepNote = extra.length
          ? `Đọc nội dung tìm thêm ${extra.length} file nhạy cảm.`
          : "Đọc nội dung không thấy thêm file nhạy cảm nào.";
        if (!r.complete) deepNote += " Đã dừng sau 3 phút — bấm lại để quét tiếp phần còn lại.";
      } finally {
        un?.();
        deep = null;
      }
    });
</script>

{#if !st}
  <p class="hint">{$t("tools.checking")}</p>
{:else if !st.exists}
  <section class="step">
    <h3>{$t("vault.createTitle")}</h3>
    <p class="lead">{$t("vault.createLead")}</p>
    <label class="field"><span>{$t("vault.pw")}</span><input type="password" bind:value={pw} autocomplete="new-password" disabled={busy} /></label>
    <label class="field"><span>{$t("vault.pw2")}</span><input type="password" bind:value={pw2} autocomplete="new-password" disabled={busy} /></label>
    <p class="pwtip">{$t("vault.pwTip")}</p>
    <div class="danger">{$t("vault.noRecovery")}</div>
    <label class="check"><input type="checkbox" bind:checked={understood} /> {$t("vault.understood")}</label>
    <button class="big" onclick={create} disabled={busy || !understood || !pw}>{$t("vault.create")}</button>
    <p class="hint">{tr("vault.where", { dir: st.dir })}</p>
  </section>
{:else if !st.unlocked}
  <section class="step">
    <h3>{$t("vault.lockedTitle")}</h3>
    <form class="unlock" onsubmit={(e) => { e.preventDefault(); void unlock(); }}>
      <label class="field grow"><span>{$t("vault.pw")}</span><input type="password" bind:value={pw} autocomplete="current-password" disabled={busy} /></label>
      <button class="big" type="submit" disabled={busy || !pw}>{busy ? $t("vault.opening") : $t("vault.unlock")}</button>
    </form>
  </section>
{:else}
  <section class="step">
    <div class="bar">
      <h3>{tr("vault.openTitle", { n: entries.length })}</h3>
      <button class="ghost" onclick={lock} disabled={busy}>🔒 {$t("vault.lock")}</button>
    </div>
    <div class="acts">
      <button class="big" onclick={addFiles} disabled={busy}>{$t("vault.addFiles")}</button>
      <label class="check"><input type="checkbox" bind:checked={trashOriginals} disabled={busy} /> {$t("vault.trashOriginals")}</label>
    </div>
    {#if entries.length === 0}
      <p class="hint">{$t("vault.empty")}</p>
    {:else}
      <ul class="files">
        {#each entries as e (e.id)}
          <li>
            <input type="checkbox" aria-label={e.name} checked={!!sel[e.id]} onchange={() => (sel = { ...sel, [e.id]: !sel[e.id] })} />
            <span class="nm">{e.name}</span>
            <span class="size">{formatBytes(e.size)}</span>
          </li>
        {/each}
      </ul>
      <div class="acts">
        <button class="ghost" onclick={extract} disabled={busy || !selectedIds.length}>{tr("vault.extract", { n: selectedIds.length })}</button>
        <button class="ghost danger-btn" onclick={remove} disabled={busy || !selectedIds.length}>{$t("vault.remove")}</button>
      </div>
    {/if}
  </section>

  <section class="step">
    <h3>{$t("vault.findTitle")}</h3>
    <p class="lead">{$t("vault.findLead")}</p>
    <div class="acts">
      <button class="ghost" onclick={scan} disabled={busy}>{$t("vault.find")}</button>
      <button class="ghost" onclick={deepScan} disabled={busy}>🔎 Đọc cả nội dung file (chậm hơn)</button>
    </div>
    <label class="check"><input type="checkbox" bind:checked={withOcr} disabled={busy} /> Đọc cả chữ trong ảnh chụp (CCCD, sổ đỏ chụp bằng điện thoại…) — chậm hơn nữa</label>
    <p class="hint">Mọi việc đọc đều diễn ra trên máy này, không gửi đi đâu. Số giấy tờ không bao giờ hiện đầy đủ.</p>
    {#if deep}<p class="hint" role="status">Đang đọc nội dung… {deep.total ? `${deep.done}/${deep.total} file` : ""}</p>{/if}
    {#if deepNote}<p class="hint" role="status">{deepNote}</p>{/if}
    {#if sensitive}
      {#if sensitive.length === 0}
        <p class="hint">{$t("vault.findNone")}</p>
      {:else}
        <ul class="files">
          {#each sensitive as f (f.path)}
            <li>
              <input type="checkbox" aria-label={f.name} checked={!!sensSel[f.path]} onchange={() => (sensSel = { ...sensSel, [f.path]: !sensSel[f.path] })} />
              <span class="nm" title={f.path}>{f.name}{#if f.why}<small class="why">{f.why}</small>{/if}</span>
              <span class="kind" title={f.why ?? ""}>{f.kind}</span>
              <span class="size">{formatBytes(f.size)}</span>
            </li>
          {/each}
        </ul>
        <button class="big" onclick={() => addPaths(sensPaths)} disabled={busy || !sensPaths.length}>{tr("vault.addSelected", { n: sensPaths.length })}</button>
      {/if}
    {/if}
  </section>
{/if}

{#if msg}<div class="ok" role="status">{msg}</div>{/if}
{#if err}<div class="err" role="alert">{err}</div>{/if}

<style>
  .pwtip { margin: 0; font-size: 13px; color: var(--ink-soft); line-height: 1.5; }
  .step { background: var(--panel); border: 1px solid var(--line); border-radius: 18px; padding: 20px 22px; margin-bottom: 14px; display: flex; flex-direction: column; gap: 14px; }
  .step h3 { margin: 0; font-size: 17px; }
  .why { display: block; font-size: 13px; color: var(--ink-faint); margin-top: 2px; }
  .lead { margin: 0; font-size: 15.5px; line-height: 1.55; color: var(--ink-soft); }
  .hint { margin: 0; font-size: 14px; color: var(--ink-faint); }
  .field { display: flex; flex-direction: column; gap: 6px; font-size: 15.5px; }
  .field input { height: 48px; padding: 0 14px; border: 1.5px solid var(--line-strong); border-radius: 12px; background: var(--bg); color: var(--ink); font-size: 17px; max-width: 360px; user-select: text; }
  .grow { flex: 1; }
  .unlock { display: flex; align-items: flex-end; gap: 12px; flex-wrap: wrap; }
  .check { display: flex; gap: 10px; align-items: flex-start; font-size: 15px; line-height: 1.45; }
  .check input { width: 20px; height: 20px; accent-color: var(--accent); flex-shrink: 0; margin-top: 2px; }
  .danger { padding: 12px 14px; border-radius: 12px; background: rgba(229, 72, 77, 0.12); border: 1px solid rgba(229, 72, 77, 0.45); color: #ffb3b3; font-size: 15px; font-weight: 600; line-height: 1.5; }
  .big { align-self: flex-start; min-width: 200px; min-height: 52px; padding: 0 20px; border: none; border-radius: 14px; background: var(--accent); color: #fff; font-size: 17px; font-weight: 700; box-shadow: 0 0 14px var(--accent-glow); }
  .big:disabled { opacity: 0.5; box-shadow: none; }
  .ghost { align-self: flex-start; min-height: 42px; padding: 0 14px; border-radius: 10px; border: 1px solid var(--line-strong); background: var(--bg); color: var(--ink); font-size: 15px; }
  .ghost:disabled { opacity: 0.5; }
  .danger-btn { border-color: rgba(229, 72, 77, 0.6); color: #ff9c9c; }
  .bar { display: flex; justify-content: space-between; align-items: center; }
  .acts { display: flex; gap: 12px; align-items: center; flex-wrap: wrap; }
  .files { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 4px; }
  .files li { display: flex; align-items: center; gap: 10px; padding: 8px 6px; border-bottom: 1px solid var(--line); font-size: 15px; }
  .files input { width: 18px; height: 18px; accent-color: var(--accent); }
  .nm { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .kind { font-size: 12.5px; font-weight: 700; padding: 2px 8px; border-radius: 8px; background: rgba(245, 184, 61, 0.16); color: #ffd983; }
  .size { color: var(--ink-faint); font-size: 13.5px; }
  .ok, .err { padding: 12px 14px; border-radius: 12px; font-size: 15px; margin-bottom: 12px; white-space: pre-line; }
  .ok { background: rgba(59, 165, 92, 0.12); border: 1px solid rgba(59, 165, 92, 0.4); color: #9fe6b8; }
  .err { background: rgba(229, 72, 77, 0.12); border: 1px solid rgba(229, 72, 77, 0.4); color: #ff9c9c; }
</style>
