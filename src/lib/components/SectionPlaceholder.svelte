<script lang="ts">
  import { t } from "../i18n";
  let { title, desc }: { title: string; desc: string } = $props();
</script>

<div class="ph">
  <div class="inner">
    <span class="badge">{$t("common.comingSoon")}</span>
    <h1>{title}</h1>
    <p>{desc}</p>
  </div>
</div>

<style>
  .ph {
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    background: var(--bg);
    padding: 32px;
  }
  .inner { max-width: 420px; text-align: center; }
  .badge {
    display: inline-block;
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--accent-ink);
    background: var(--accent-tint);
    padding: 3px 10px;
    border-radius: 999px;
    margin-bottom: 14px;
  }
  h1 { margin: 0 0 10px; font-size: 24px; font-weight: 680; letter-spacing: -0.02em; color: var(--ink); }
  p { margin: 0; font-size: 14px; line-height: 1.6; color: var(--ink-soft); }
</style>
