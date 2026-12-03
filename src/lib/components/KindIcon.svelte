<script lang="ts">
  import type { SourceKind } from "../bridge";
  let { kind, size = 16 }: { kind: SourceKind; size?: number } = $props();
</script>

<svg viewBox="0 0 24 24" width={size} height={size} fill="none" aria-hidden="true">
  {#if kind === "document"}
    <path d="M7 3h7l4 4v13a1 1 0 0 1-1 1H7a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1z" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" />
    <path d="M14 3v4a1 1 0 0 0 1 1h3" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" />
  {:else if kind === "image"}
    <rect x="4" y="5" width="16" height="14" rx="2" stroke="currentColor" stroke-width="1.5" />
    <circle cx="9" cy="10" r="1.6" fill="currentColor" />
    <path d="M5 17l4.5-4 3 2.5L16 12l3 3.5" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" />
  {:else if kind === "audio"}
    <path d="M9 17V7l9-2v10" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" />
    <circle cx="7" cy="17" r="2" stroke="currentColor" stroke-width="1.5" />
    <circle cx="16" cy="15" r="2" stroke="currentColor" stroke-width="1.5" />
  {:else}
    <rect x="4" y="6" width="16" height="12" rx="2" stroke="currentColor" stroke-width="1.5" />
    <path d="M11 10l4 2-4 2z" fill="currentColor" />
  {/if}
</svg>
