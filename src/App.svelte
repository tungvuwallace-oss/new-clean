<script lang="ts">
  import { onMount } from "svelte";
  import { initSession } from "./lib/stores/session";
  import { initSettings, appMode, applyAppMode, textSizeKey } from "./lib/stores/settings";
  import { get } from "svelte/store";
  import { initLocale } from "./lib/i18n";
  import { refreshCapability } from "./lib/stores/capability";
  import { section, route } from "./lib/stores/ui";
  import Toolbar from "./lib/components/Toolbar.svelte";
  import NavRail from "./lib/components/NavRail.svelte";
  import Home from "./lib/components/Home.svelte";
  import Sidebar from "./lib/components/Sidebar.svelte";
  import Workspace from "./lib/components/Workspace.svelte";
  import PreviewPanel from "./lib/components/PreviewPanel.svelte";
  import NotesDock from "./lib/components/NotesDock.svelte";
  import SectionPlaceholder from "./lib/components/SectionPlaceholder.svelte";
  import OpenWith from "./lib/components/OpenWith.svelte";
  import SettingsView from "./lib/components/SettingsView.svelte";
  import CleanerView from "./lib/components/CleanerView.svelte";
  import TopicsView from "./lib/components/TopicsView.svelte";
  import ToolsView from "./lib/components/ToolsView.svelte";
  import HomeView from "./lib/components/HomeView.svelte";
  import Onboarding from "./lib/components/Onboarding.svelte";
  import TelemetryCard from "./lib/components/TelemetryCard.svelte";
  import QuickSearch from "./lib/components/QuickSearch.svelte";
  import { showOnboarding } from "./lib/stores/onboarding";
  import { isOnboarded } from "./lib/bridge";

  onMount(() => {
    void initSession();
    void initLocale();
    void refreshCapability();
    // First-run onboarding: show the wizard if it hasn't been completed
    // (the user picks Full vs Lite there).
    void isOnboarded().then((done) => {
      if (!done) showOnboarding.set(true);
    });
    // Mode decides what runs in the background: Full starts the indexer,
    // reconcile loop and the managed Ollama runtime; Lite starts nothing.
    // Automatic sort rules + activity history (no AI — both modes).
    void import("./lib/stores/activity").then((m) => m.startRuleRunner());
    // Paper expiry reminders (both modes, no AI).
    void import("./lib/stores/papers").then((m) => m.initPapers());
    // Daily "is there a new version?" check (only the version number from GitHub).
    void import("./lib/stores/update").then((m) => m.initUpdate());
    void initSettings().then(() => {
      void import("./lib/stores/settings").then((m) => m.applySearchShortcut());
      // Opt-in statistics (off until the user agrees on the card / in Settings).
      void import("./lib/instrument").then((m) => m.startInstrument());
      const mode = get(appMode);
      if (mode === "lite") {
        section.set("home");
        return;
      }
      void applyAppMode(mode);
    });
  });
</script>

<svelte:window onkeydown={(e) => textSizeKey(e)} />

<QuickSearch />
<TelemetryCard />
<div class="shell">
  {#if $section === "notebooks" && $route === "session"}<Toolbar />{/if}
  <div class="body">
    <NavRail />
    <main class="content">
      {#if $section === "home"}
        <HomeView />
      {:else if $section === "notebooks"}
        {#if $route === "home"}
          <Home />
        {:else}
          <div class="panes">
            <Sidebar />
            <Workspace />
            <PreviewPanel />
          </div>
          <NotesDock />
        {/if}
      {:else if $section === "topics"}
        <TopicsView />
      {:else if $section === "cleaner"}
        <CleanerView />
      {:else if $section === "tools"}
        <ToolsView />
      {:else}
        <SettingsView />
      {/if}
    </main>
  </div>
</div>

<OpenWith />

{#if $showOnboarding}
  <Onboarding />
{/if}

<style>
  .shell {
    display: flex;
    flex-direction: column;
    height: 100vh;
    background: var(--bg);
  }
  .body {
    flex: 1;
    display: flex;
    min-height: 0;
  }
  .content {
    flex: 1;
    min-width: 0;
    min-height: 0;
  }
  .panes {
    display: grid;
    grid-template-columns: 288px minmax(0, 1fr) 320px;
    height: 100%;
    min-height: 0;
  }
</style>
