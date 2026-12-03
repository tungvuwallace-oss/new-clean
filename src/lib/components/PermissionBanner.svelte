<script lang="ts">
  import { onMount } from "svelte";
  import { checkDiskAccess, openPrivacySettings } from "../bridge";
  import { t } from "../i18n";

  let hasAccess = $state(true);
  let dismissed = $state(false);
  let checking = $state(false);
  const isMac = typeof navigator !== "undefined" && navigator.userAgent.includes("Mac");

  async function check() {
    checking = true;
    try {
      hasAccess = await checkDiskAccess();
    } finally {
      checking = false;
    }
  }

  onMount(() => {
    void check();
  });

  async function onOpenSettings() {
    try {
      await openPrivacySettings();
    } catch {
      /* ignore */
    }
  }
</script>

{#if !hasAccess && !dismissed}
  <div class="banner">
    <span class="ic" aria-hidden="true">
      <svg viewBox="0 0 24 24" width="18" height="18"><path d="M12 9v4M12 16.5h.01" stroke="currentColor" stroke-width="2" stroke-linecap="round" /><path d="M10.3 3.9L2.6 17.5A1.5 1.5 0 0 0 4 20h16a1.5 1.5 0 0 0 1.3-2.5L13.7 3.9a1.5 1.5 0 0 0-2.6 0z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" /></svg>
    </span>
    <div class="text">
      <p class="title">{$t("perm.title")}</p>
      <p class="sub">
        {#if isMac}{$t("perm.mac")}{:else}{$t("perm.win")}{/if}
      </p>
    </div>
    <div class="acts">
      <button class="btn primary" onclick={onOpenSettings}>{$t("perm.open")}</button>
      <button class="btn" onclick={check} disabled={checking}>{checking ? $t("perm.rechecking") : $t("perm.recheck")}</button>
      <button class="btn ghost" onclick={() => (dismissed = true)} aria-label="Close">×</button>
    </div>
  </div>
{/if}

<style>
  .banner {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    padding: 12px 16px;
    margin: 0 0 20px;
    background: rgba(232, 116, 59, 0.12);
    border: 1px solid rgba(232, 116, 59, 0.35);
    border-radius: var(--radius);
  }
  .ic { color: #f0965e; flex-shrink: 0; margin-top: 1px; }
  .text { flex: 1; min-width: 0; }
  .title { margin: 0 0 3px; font-size: 13px; font-weight: 640; color: var(--ink); }
  .sub { margin: 0; font-size: 12px; line-height: 1.55; color: var(--ink-soft); }
  .acts { display: flex; align-items: center; gap: 6px; flex-shrink: 0; }
  .btn {
    height: 28px; padding: 0 12px; font-size: 12px; font-weight: 600;
    background: var(--panel); border: 1px solid var(--line-strong); border-radius: var(--radius-sm);
    color: var(--ink-soft); white-space: nowrap;
  }
  .btn:hover { color: var(--ink); }
  .btn.primary { background: var(--warn); border-color: var(--warn); color: #fff; }
  .btn.primary:hover { filter: brightness(0.94); }
  .btn.ghost { width: 28px; padding: 0; background: none; border: none; color: var(--ink-faint); font-size: 16px; }
  .btn.ghost:hover { color: var(--ink); }
</style>
