<script lang="ts">
  // Local AI step 6: asked before EVERY request in advanced mode. Shows what
  // leaves the computer and where; Esc / "Không gửi" keeps everything local.
  import { consentAsk } from "../stores/cloud";

  const fmt = (n: number) => n.toLocaleString("vi-VN");
  function onKey(e: KeyboardEvent) {
    if ($consentAsk && e.key === "Escape") $consentAsk.resolve(false);
  }
</script>

<svelte:window onkeydown={onKey} />

{#if $consentAsk}
  {@const a = $consentAsk}
  <div class="back">
    <div class="panel" role="alertdialog" aria-modal="true" aria-labelledby="consent-t">
      <p class="eyebrow">Chế độ nâng cao · cần bạn đồng ý</p>
      <h2 id="consent-t">Gửi câu hỏi này lên dịch vụ AI bên ngoài?</h2>
      <dl>
        <dt>Gửi tới</dt><dd><b>{a.host}</b> · mô hình {a.model}</dd>
        <dt>Câu hỏi</dt><dd>“{a.question.length > 140 ? a.question.slice(0, 140) + "…" : a.question}”</dd>
        <dt>Kèm đoạn trích từ</dt>
        <dd>{#if a.sources.length}{a.sources.slice(0, 6).join(", ")}{a.sources.length > 6 ? ` và ${a.sources.length - 6} file khác` : ""}{:else}không có tài liệu{/if}</dd>
        {#if a.turns > 0}<dt>Kèm hội thoại</dt><dd>{a.turns} lượt hỏi đáp trước trong cuộc trò chuyện này</dd>{/if}
        <dt>Tổng cộng</dt><dd>khoảng {fmt(a.chars)} ký tự</dd>
      </dl>
      <p class="note">Nội dung sẽ rời khỏi máy và được xử lý theo chính sách của nhà cung cấp mà bạn đã đăng ký. Mỗi câu hỏi đều được hỏi lại như thế này. Đừng gửi giấy tờ có số CCCD, tài khoản ngân hàng nếu không cần.</p>
      <div class="row">
        <button class="btn" onclick={() => a.resolve(false)}>Không gửi</button>
        <button class="btn primary" onclick={() => a.resolve(true)}>Gửi lần này</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .back { position: fixed; inset: 0; z-index: 950; background: rgba(5, 8, 18, 0.65); display: flex; align-items: center; justify-content: center; padding: 16px; }
  .panel { width: min(560px, 100%); background: var(--panel); border: 1px solid var(--line-strong); border-radius: 18px; padding: 22px 24px; display: flex; flex-direction: column; gap: 12px; box-shadow: 0 24px 60px rgba(0, 0, 0, 0.5); }
  .eyebrow { margin: 0; font-size: 12.5px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.04em; color: var(--warn); }
  h2 { margin: 0; font-size: 19px; color: var(--ink); line-height: 1.4; }
  dl { margin: 0; display: grid; grid-template-columns: auto 1fr; gap: 6px 14px; font-size: 15px; color: var(--ink); }
  dt { color: var(--ink-faint); }
  dd { margin: 0; line-height: 1.45; word-break: break-word; }
  .note { margin: 0; font-size: 13.5px; color: var(--ink-soft); line-height: 1.55; }
  .row { display: flex; gap: 10px; justify-content: flex-end; }
  .btn { min-height: 46px; padding: 0 20px; border-radius: 12px; border: 1px solid var(--line-strong); background: var(--bg); color: var(--ink); font-size: 16px; font-weight: 700; }
  .btn.primary { background: var(--accent); border-color: var(--accent); color: #fff; }
</style>
