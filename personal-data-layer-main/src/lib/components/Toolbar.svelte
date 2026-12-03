<script lang="ts">
  import { onMount } from "svelte";
  import { ping } from "../bridge";
  import { route, section } from "../stores/ui";
  import { t } from "../i18n";

  type CoreStatus = "connecting" | "online" | "offline";
  let status = $state<CoreStatus>("connecting");
  let version = $state<string>("");

  onMount(async () => {
    try {
      const info = await ping();
      version = info.version;
      status = "online";
    } catch {
      status = "offline";
    }
  });

  const coreLabel = $derived(
    status === "online"
      ? `v${version}`
      : status === "connecting"
        ? $t("status.connecting")
        : $t("status.offline"),
  );
</script>

<header class="toolbar" data-tauri-drag-region>
  <div class="left" data-tauri-drag-region>
    {#if $section === "notebooks" && $route === "session"}
      <button class="home-btn" onclick={() => route.set("home")} title={$t("toolbar.home")}>
        <svg viewBox="0 0 24 24" width="17" height="17" aria-hidden="true">
          <path d="M4 11.5 12 5l8 6.5" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" />
          <path d="M6 10.5V19h12v-8.5" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" />
        </svg>
      </button>
    {/if}
    <div class="brand">
      <span class="glyph" aria-hidden="true">
        <svg viewBox="0 0 24 24" width="20" height="20">
          <rect x="4" y="6" width="16" height="3.4" rx="1.4" fill="currentColor" opacity="0.4" />
          <rect x="4" y="10.3" width="16" height="3.4" rx="1.4" fill="currentColor" opacity="0.7" />
          <rect x="4" y="14.6" width="16" height="3.4" rx="1.4" fill="currentColor" />
        </svg>
      </span>
      <span class="name">Personal Data Layer</span>
    </div>
  </div>

  <div class="status" class:offline={status === "offline"} title={$t("status.privacy")}>
    <span class="dot" aria-hidden="true"></span>
    <span class="status-text">{$t("status.local")}</span>
    <span class="status-core">{coreLabel}</span>
  </div>
</header>

<style>
  .toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 52px;
    padding: 0 16px;
    background: var(--panel);
    border-bottom: 1px solid var(--line);
  }
  .left { display: flex; align-items: center; gap: 10px; min-width: 0; }
  .home-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 30px;
    height: 30px;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--bg);
    color: var(--ink-soft);
  }
  .home-btn:hover { color: var(--ink); border-color: var(--line-strong); }
  .brand { display: flex; align-items: center; gap: 9px; min-width: 0; }
  .glyph { display: inline-flex; color: var(--accent); }
  .name { font-size: 13.5px; font-weight: 620; letter-spacing: -0.015em; white-space: nowrap; }

  .status {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 4px 11px;
    background: var(--bg);
    border: 1px solid var(--line);
    border-radius: 999px;
    font-size: 12px;
    white-space: nowrap;
  }
  .dot { width: 7px; height: 7px; border-radius: 50%; background: #34c759; box-shadow: 0 0 0 2.5px rgba(52,199,89,0.18); }
  .status-text { font-weight: 600; color: var(--ink); }
  .status-core { font-size: 11px; color: var(--ink-faint); padding-left: 7px; border-left: 1px solid var(--line-strong); }
  .status.offline .dot { background: #ff9f0a; box-shadow: 0 0 0 2.5px rgba(255,159,10,0.18); }
  .status.offline .status-text { color: var(--warn); }
</style>
