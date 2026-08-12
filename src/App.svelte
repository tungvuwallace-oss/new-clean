<script lang="ts">
  import { onMount } from "svelte";
  import { initSession } from "./lib/stores/session";
  import { initSettings } from "./lib/stores/settings";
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
  import SettingsView from "./lib/components/SettingsView.svelte";
  import CleanerView from "./lib/components/CleanerView.svelte";
  import TopicsView from "./lib/components/TopicsView.svelte";
  import Onboarding from "./lib/components/Onboarding.svelte";
  import { showOnboarding } from "./lib/stores/onboarding";
  import { isOnboarded, startOllamaRuntime } from "./lib/bridge";

  onMount(() => {
    void initSession();
    void initSettings();
    void initLocale();
    void refreshCapability();
    // If Asoka has already set up its managed Ollama runtime, make sure it's
    // running (starts it headless in the background). The user never sees this.
    void startOllamaRuntime().then((started) => {
      if (started) void import("./lib/stores/settings").then((m) => m.refreshOllama?.());
    });
    // First-run onboarding: show the wizard if it hasn't been completed. The
    // background worker still starts either way; onboarding just guides the
    // user to pick folders + fill their profile.
    void isOnboarded().then((done) => {
      if (!done) showOnboarding.set(true);
    });
    void import("./lib/stores/watch").then((m) => {
      m.startWorker(); // process any already-discovered files right away
      void m.runScan(); // scan for new files in parallel
      m.startReconcile(); // periodic re-scan: new files + deletions → missing
    });
  });
</script>

<div class="shell">
  <Toolbar />
  <div class="body">
    <NavRail />
    <main class="content">
      {#if $section === "notebooks"}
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
      {:else}
        <SettingsView />
      {/if}
    </main>
  </div>
</div>

{#if $showOnboarding}
  <Onboarding />
{/if}

<style>
  .shell {
    display: grid;
    grid-template-rows: auto 1fr;
    height: 100vh;
    background: var(--bg);
  }
  .body {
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
