<script lang="ts">
  import { section, type Section } from "../stores/ui";
  import { t } from "../i18n";
  import { appMode } from "../stores/settings";

  const items: { id: Section; key: string; icon: "grid" | "tree" | "clean" | "tools" | "gear" }[] = [
    { id: "notebooks", key: "nav.sessions", icon: "grid" },
    { id: "topics", key: "nav.topics", icon: "tree" },
    { id: "cleaner", key: "nav.cleaner", icon: "clean" },
    { id: "tools", key: "nav.tools", icon: "tools" },
    { id: "settings", key: "nav.settings", icon: "gear" },
  ];
</script>

<nav class="rail" aria-label="Menu">
  {#each items.filter((it) => $appMode === "full" || it.id !== "notebooks") as it (it.id)}
    <button class="item" class:on={$section === it.id} onclick={() => section.set(it.id)}>
      <span class="ic" aria-hidden="true">
        {#if it.icon === "grid"}
          <svg viewBox="0 0 24 24" width="20" height="20"><rect x="4" y="4" width="7" height="7" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.6" /><rect x="13" y="4" width="7" height="7" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.6" /><rect x="4" y="13" width="7" height="7" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.6" /><rect x="13" y="13" width="7" height="7" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.6" /></svg>
        {:else if it.icon === "tree"}
          <svg viewBox="0 0 24 24" width="20" height="20"><path d="M4 6h6M4 12h10M4 18h7" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" /><circle cx="18" cy="12" r="2" fill="none" stroke="currentColor" stroke-width="1.6" /><circle cx="15" cy="18" r="2" fill="none" stroke="currentColor" stroke-width="1.6" /></svg>
        {:else if it.icon === "clean"}
          <svg viewBox="0 0 24 24" width="20" height="20"><path d="M14 3l3 3-8 8-3-3z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round" /><path d="M6 11l-2 6 6-2" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round" /><path d="M17 6l2-2" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" /></svg>
        {:else if it.icon === "tools"}
          <svg viewBox="0 0 24 24" width="20" height="20"><rect x="4" y="7" width="16" height="12" rx="2" fill="none" stroke="currentColor" stroke-width="1.6" /><path d="M9 7V5a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2M4 12h16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" /></svg>
        {:else}
          <svg viewBox="0 0 24 24" width="20" height="20"><circle cx="12" cy="12" r="3" fill="none" stroke="currentColor" stroke-width="1.6" /><path d="M12 3v3M12 18v3M3 12h3M18 12h3M5.6 5.6l2.1 2.1M16.3 16.3l2.1 2.1M18.4 5.6l-2.1 2.1M7.7 16.3l-2.1 2.1" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" /></svg>
        {/if}
      </span>
      <span class="lbl">{$t(it.key)}</span>
    </button>
  {/each}
</nav>

<style>
  .rail {
    width: 72px;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 4px;
    padding: 10px 8px;
    background: var(--bg);
    border-right: 1px solid var(--line);
  }
  .item {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    padding: 9px 4px;
    border: none;
    background: none;
    border-radius: var(--radius);
    color: var(--ink-faint);
  }
  .item:hover { background: rgba(0, 0, 0, 0.04); color: var(--ink-soft); }
  .item.on { background: var(--accent-tint); color: var(--accent-ink); }
  .ic { display: inline-flex; }
  .lbl { font-size: 10.5px; font-weight: 550; letter-spacing: -0.01em; }
</style>
