<script lang="ts">
  import { track } from "../stores/telemetry";
  // "Mở bằng BIZZTALK": files opened from Finder / File Explorer land here with
  // one big button per thing BIZZTALK can do with them.
  import { onMount } from "svelte";
  import { takeOpenedFiles, onOpenFiles, revealInFileManager } from "../bridge";
  import { openTool, section, route, type ToolId, type ToolMode } from "../stores/ui";
  import { appMode } from "../stores/settings";
  import { createSession, addDroppedPaths } from "../stores/session";
  import { openWithActions, type OpenAction } from "../openwith";

  let files = $state<string[]>([]);

  async function pull() {
    const got = await takeOpenedFiles();
    if (got.length) files = [...files, ...got.filter((f) => !files.includes(f))];
  }
  onMount(() => {
    void pull();
    const off = onOpenFiles(() => void pull());
    return () => void off.then((f) => f());
  });

  const name = (p: string) => p.split(/[\\/]/).filter(Boolean).pop() ?? p;
  const actions = $derived(openWithActions(files, $appMode === "full"));

  function close() {
    files = [];
  }
  async function run(a: OpenAction) {
    const picked = [...files];
    close();
    track("feature", { name: "open_with", action: a.kind === "tool" ? a.tool : a.kind, n: picked.length });
    if (a.kind === "ask") {
      await createSession(picked.length === 1 ? name(picked[0]) : `${picked.length} file đã mở`);
      await addDroppedPaths(picked);
      section.set("notebooks");
      route.set("session");
    } else if (a.kind === "reveal") {
      await revealInFileManager(picked[0]);
    } else {
      openTool(a.tool as ToolId, a.mode as ToolMode, { files: picked });
    }
  }
  function onKey(e: KeyboardEvent) {
    if (files.length && e.key === "Escape") close();
  }
</script>

<svelte:window onkeydown={onKey} />

{#if files.length}
  <div class="back">
    <div class="panel" role="dialog" aria-modal="true" aria-labelledby="ow-t">
      <h2 id="ow-t">Bạn muốn làm gì với {files.length === 1 ? "file này" : `${files.length} file này`}?</h2>
      <ul class="names">
        {#each files.slice(0, 4) as f (f)}<li title={f}>{name(f)}</li>{/each}
        {#if files.length > 4}<li class="more">và {files.length - 4} file khác</li>{/if}
      </ul>
      <div class="acts">
        {#each actions as a (a.label)}
          <button class="act" onclick={() => run(a)}>
            <span class="ic" aria-hidden="true">{a.icon}</span>
            <span><b>{a.label}</b><small>{a.hint}</small></span>
          </button>
        {/each}
      </div>
      <button class="close" onclick={close}>Để sau</button>
    </div>
  </div>
{/if}

<style>
  .back { position: fixed; inset: 0; z-index: 940; background: rgba(5, 8, 18, 0.6); display: flex; align-items: center; justify-content: center; padding: 16px; }
  .panel { width: min(560px, 100%); max-height: 90vh; overflow: auto; background: var(--panel); border: 1px solid var(--line-strong); border-radius: 18px; padding: 22px 24px; display: flex; flex-direction: column; gap: 14px; box-shadow: 0 24px 60px rgba(0, 0, 0, 0.5); }
  h2 { margin: 0; font-size: 19px; color: var(--ink); line-height: 1.4; }
  .names { margin: 0; padding: 0; list-style: none; display: flex; flex-direction: column; gap: 4px; }
  .names li { font-size: 13.5px; color: var(--ink-soft); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .names li::before { content: "📄 "; }
  .names .more::before { content: ""; }
  .acts { display: grid; grid-template-columns: repeat(auto-fill, minmax(220px, 1fr)); gap: 10px; }
  .act { display: flex; gap: 12px; align-items: center; text-align: left; padding: 14px; min-height: 64px; border: 1px solid var(--line); border-radius: 12px; background: var(--bg); color: var(--ink); cursor: pointer; }
  .act:hover, .act:focus-visible { border-color: var(--accent); background: var(--accent-tint); }
  .ic { font-size: 22px; }
  .act b { display: block; font-size: 14.5px; font-weight: 640; }
  .act small { display: block; font-size: 12.5px; color: var(--ink-soft); margin-top: 2px; line-height: 1.4; }
  .close { align-self: flex-end; height: 36px; padding: 0 18px; border: 1px solid var(--line-strong); border-radius: 8px; background: transparent; color: var(--ink-soft); font-size: 13.5px; cursor: pointer; }
</style>
