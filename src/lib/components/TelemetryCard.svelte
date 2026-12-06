<script lang="ts">
  // One polite question, from the 3rd launch on, only in builds that can send:
  // "Giúp BIZZTALK tốt hơn?" — the app works exactly the same whatever the answer,
  // and it is never asked again. Not a modal: it never blocks work.
  import { shouldAsk, hasEndpoint, setLevel, decline } from "../stores/telemetry";
  import { showOnboarding } from "../stores/onboarding";
  import { WHAT_WE_COLLECT, NEVER_COLLECT } from "../telemetry-core";

  let more = $state(false);
  let gone = $state(false);
  async function pick(l: "basic" | "detailed" | "off") {
    gone = true;
    if (l === "off") await decline();
    else await setLevel(l);
  }
</script>

{#if $shouldAsk && $hasEndpoint && !$showOnboarding && !gone}
  <aside class="tcard" aria-labelledby="tc-t">
    <h3 id="tc-t">Giúp BIZZTALK tốt hơn cho người Việt?</h3>
    <p>Cho phép app gửi <b>thống kê ẩn danh</b> về cách dùng: tính năng nào hay dùng, chỗ nào hay lỗi, bước nào khó. <b>Không</b> gửi tài liệu, tên file, câu hỏi hay thông tin cá nhân. Tắt được bất cứ lúc nào trong Cài đặt.</p>
    <button class="linkish" onclick={() => (more = !more)} aria-expanded={more}>{more ? "Ẩn bớt" : "Xem sẽ gửi gì"}</button>
    {#if more}
      <div class="lists">
        <b>Mức cơ bản:</b>
        <ul>{#each WHAT_WE_COLLECT.basic as x (x)}<li>{x}</li>{/each}</ul>
        <b>Mức chi tiết (tuỳ chọn):</b>
        <ul>{#each WHAT_WE_COLLECT.detailed as x (x)}<li>{x}</li>{/each}</ul>
        <b>Không bao giờ gửi:</b>
        <ul class="never">{#each NEVER_COLLECT as x (x)}<li>{x}</li>{/each}</ul>
      </div>
    {/if}
    <div class="acts">
      <button class="yes" onclick={() => pick("basic")}>Đồng ý</button>
      <button class="more" onclick={() => pick("detailed")}>Đồng ý, gửi cả chi tiết</button>
      <button class="no" onclick={() => pick("off")}>Không, cảm ơn</button>
    </div>
  </aside>
{/if}

<style>
  .tcard { position: fixed; right: 18px; bottom: 18px; z-index: 900; width: min(400px, calc(100vw - 36px)); max-height: 80vh; overflow: auto; background: var(--panel); border: 1px solid var(--line-strong); border-radius: 16px; padding: 18px 20px; box-shadow: 0 18px 50px rgba(0, 0, 0, 0.45); color: var(--ink); }
  h3 { margin: 0 0 8px; font-size: 16px; }
  p { margin: 0 0 6px; font-size: 13.5px; line-height: 1.55; color: var(--ink-soft); }
  .linkish { background: none; border: none; padding: 0; color: var(--accent); font-size: 13px; cursor: pointer; text-decoration: underline; }
  .lists { margin-top: 8px; font-size: 12.5px; color: var(--ink-soft); }
  .lists ul { margin: 4px 0 8px; padding-left: 18px; line-height: 1.5; }
  .never li::marker { content: "✕ "; color: var(--warn); }
  .acts { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 12px; }
  .acts button { height: 36px; padding: 0 14px; border-radius: 8px; font-size: 13px; cursor: pointer; border: 1px solid var(--line-strong); background: transparent; color: var(--ink); }
  .acts .yes { background: var(--accent); border-color: var(--accent); color: #fff; font-weight: 600; }
  .acts .no { color: var(--ink-soft); }
</style>
