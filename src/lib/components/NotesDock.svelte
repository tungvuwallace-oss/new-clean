<script lang="ts">
  import { notes, removeNote } from "../stores/notes";
  import { t } from "../i18n";

  let open = $state(false);
  const count = $derived($notes.length);
</script>

{#if count > 0}
  <div class="dock">
    {#if open}
      <div class="panel">
        <div class="panel-head">
          <span>{$t("notes.title")} · {count}</span>
          <button class="x" onclick={() => (open = false)} aria-label="Thu gọn">‹</button>
        </div>
        <div class="list">
          {#each $notes as n (n.id)}
            <div class="note">
              <p class="note-text">{n.text}</p>
              <button class="del" title={$t("notes.delete")} onclick={() => removeNote(n.id)}>×</button>
            </div>
          {/each}
        </div>
      </div>
    {:else}
      <button class="pill" onclick={() => (open = true)}>
        <svg viewBox="0 0 24 24" width="15" height="15" aria-hidden="true"><path d="M5 4h11l3 3v13a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/><path d="M8 10h8M8 14h6" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>
        {$t("notes.title")} · {count}
      </button>
    {/if}
  </div>
{/if}

<style>
  .dock { position: fixed; right: 20px; bottom: 20px; z-index: 50; }
  .pill {
    display: inline-flex; align-items: center; gap: 8px;
    height: 40px; padding: 0 16px;
    background: var(--accent); color: #fff; border: none;
    border-radius: 999px; box-shadow: var(--shadow-pop);
    font-size: 13px; font-weight: 600;
  }
  .pill:hover { background: var(--accent-ink); }

  .panel {
    width: 300px; max-height: 60vh; display: flex; flex-direction: column;
    background: var(--panel); border: 1px solid var(--line);
    border-radius: var(--radius-lg); box-shadow: var(--shadow-pop); overflow: hidden;
  }
  .panel-head {
    display: flex; align-items: center; justify-content: space-between;
    padding: 11px 14px; border-bottom: 1px solid var(--line);
    font-size: 12.5px; font-weight: 660; color: var(--ink);
  }
  .x { background: none; border: none; color: var(--ink-faint); font-size: 18px; line-height: 1; }
  .x:hover { color: var(--ink); }
  .list { overflow-y: auto; padding: 8px; display: flex; flex-direction: column; gap: 6px; }
  .note {
    display: flex; gap: 8px; align-items: flex-start;
    background: var(--bg); border: 1px solid var(--line); border-radius: var(--radius-sm);
    padding: 9px 10px;
  }
  .note-text { margin: 0; flex: 1; min-width: 0; font-size: 12.5px; line-height: 1.55; color: var(--ink); white-space: pre-wrap; word-break: break-word; }
  .del { flex-shrink: 0; background: none; border: none; color: var(--ink-faint); font-size: 15px; line-height: 1; }
  .del:hover { color: var(--warn); }
</style>
