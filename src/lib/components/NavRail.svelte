<script lang="ts">
  // BIZZTALK sidebar: brand on top, big labelled items. "Hỏi tài liệu" (AI
  // notebooks) only exists in Full mode.
  import { section, type Section } from "../stores/ui";
  import { t } from "../i18n";
  import { appMode } from "../stores/settings";

  type Icon = "home" | "tools" | "clean" | "sort" | "ask" | "gear";
  const items: { id: Section; key: string; icon: Icon; fullOnly?: boolean }[] = [
    { id: "home", key: "nav.home", icon: "home" },
    { id: "tools", key: "nav.tools", icon: "tools" },
    { id: "cleaner", key: "nav.cleaner", icon: "clean" },
    { id: "topics", key: "nav.topics", icon: "sort" },
    { id: "notebooks", key: "nav.sessions", icon: "ask", fullOnly: true },
    { id: "settings", key: "nav.settings", icon: "gear" },
  ];
  const visible = $derived(items.filter((it) => !it.fullOnly || $appMode === "full"));
</script>

<nav class="side" aria-label="Menu">
  <button class="brand" onclick={() => section.set("home")} aria-label="BIZZTALK — Trang chủ">
    <span class="logo" aria-hidden="true">
      <svg viewBox="0 0 24 24" width="28" height="28"><path d="M6 3h7.5a4 4 0 0 1 2.6 7A4.5 4.5 0 0 1 14 21H6z" fill="#fff" /><path d="M13.6 6.5 10 12.5h3.2l-1.4 5 4.6-7h-3.3z" fill="#FFC93C" /></svg>
    </span>
    <span class="name">BIZZTALK</span>
  </button>

  <div class="items">
    {#each visible as it (it.id)}
      <button class="item" class:on={$section === it.id} aria-current={$section === it.id ? "page" : undefined} onclick={() => section.set(it.id)}>
        <span class="ic" aria-hidden="true">
          {#if it.icon === "home"}
            <svg viewBox="0 0 24 24" width="22" height="22" fill="currentColor"><path d="M12 3 2.5 11h2.5v9h5v-6h4v6h5v-9h2.5z" /></svg>
          {:else if it.icon === "tools"}
            <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="7" width="18" height="13" rx="2.5" /><path d="M9 7V5.5A1.5 1.5 0 0 1 10.5 4h3A1.5 1.5 0 0 1 15 5.5V7M3 12h18" /></svg>
          {:else if it.icon === "clean"}
            <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="m14 4 6 6-7 7-6-6z" /><path d="M7 11 3 20l9-4" /></svg>
          {:else if it.icon === "sort"}
            <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" /><path d="M8 13h8M8 16h5" /></svg>
          {:else if it.icon === "ask"}
            <svg viewBox="0 0 24 24" width="22" height="22" fill="currentColor"><path d="M12 2l1.8 6.2L20 10l-6.2 1.8L12 18l-1.8-6.2L4 10l6.2-1.8z" /><path d="M19 15l.8 2.2L22 18l-2.2.8L19 21l-.8-2.2L16 18l2.2-.8z" /></svg>
          {:else}
            <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><circle cx="12" cy="12" r="3" /><path d="M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M19.1 4.9 17 7M7 17l-2.1 2.1" /></svg>
          {/if}
        </span>
        <span class="lbl">{$t(it.key)}</span>
      </button>
    {/each}
  </div>
</nav>

<style>
  .side {
    width: 184px;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    gap: 28px;
    padding: 26px 14px;
    background: var(--sidebar);
    border-right: 1px solid #1c2640;
  }
  .brand {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    border: none;
    background: none;
    color: var(--ink);
    padding: 0;
  }
  .logo {
    width: 52px;
    height: 52px;
    border-radius: 15px;
    background: linear-gradient(135deg, #7b86ff, var(--accent));
    display: flex;
    align-items: center;
    justify-content: center;
    box-shadow: 0 0 20px var(--accent-glow);
  }
  .name {
    font-family: var(--font-display);
    font-size: 22px;
    font-weight: 700;
    letter-spacing: 0.06em;
  }
  .items {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .item {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 50px;
    padding: 0 14px;
    border: none;
    border-radius: 14px;
    background: none;
    color: #c9d3ea;
    font-size: 16px;
    font-weight: 600;
    text-align: left;
  }
  .item:hover {
    background: rgba(255, 255, 255, 0.05);
    color: #fff;
  }
  .item.on {
    background: var(--accent);
    color: #fff;
    font-weight: 700;
    box-shadow: 0 0 16px var(--accent-glow);
  }
  .ic {
    display: inline-flex;
    flex-shrink: 0;
  }
</style>
