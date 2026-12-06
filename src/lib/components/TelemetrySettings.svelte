<script lang="ts">
  // Cài đặt → "Giúp cải thiện BIZZTALK": choose the level, see and delete what is
  // queued, answer two optional questions, send feedback. Feedback is always
  // available, whatever the level (it is text the user writes and sends on purpose).
  import { level, queue, hasEndpoint, lastSent, survey, setLevel, clearQueue, resetId, flush, pendingJson, setSurvey, sendFeedback } from "../stores/telemetry";
  import { WHAT_WE_COLLECT, NEVER_COLLECT, type Level } from "../telemetry-core";
  import { copyPath } from "../bridge";

  const LEVELS: { id: Level; label: string; sub: string }[] = [
    { id: "off", label: "Tắt", sub: "Không thu gì. App vẫn chạy đầy đủ." },
    { id: "basic", label: "Cơ bản", sub: "Tính năng nào được dùng, có lỗi không, loại máy." },
    { id: "detailed", label: "Chi tiết", sub: "Thêm thời gian từng việc, bước hay dừng lại, loại file, 👍/👎 câu trả lời AI." },
  ];
  const USE = [["study", "Học tập, luận văn"], ["office", "Công việc văn phòng"], ["accounting", "Kế toán, hoá đơn"], ["business", "Kinh doanh, cửa hàng"], ["family", "Giấy tờ gia đình, cá nhân"], ["research", "Nghiên cứu"]];
  const FOUND = [["zalo", "Zalo"], ["facebook", "Facebook"], ["tiktok", "TikTok"], ["friend", "Bạn bè, đồng nghiệp"], ["search", "Tìm trên Google"], ["other", "Khác"]];

  let show = $state(false);
  let note = $state("");
  let sending = $state(false);
  const fmt = (ms: number) => {
    const d = new Date(ms);
    const p = (n: number) => String(n).padStart(2, "0");
    return `${p(d.getDate())}/${p(d.getMonth() + 1)}/${d.getFullYear()} ${p(d.getHours())}:${p(d.getMinutes())}`;
  };
  async function sendNow() {
    sending = true;
    note = (await flush()) ? "Đã gửi. Cảm ơn bạn!" : "Chưa gửi được (không có mạng?) — app sẽ tự thử lại sau.";
    sending = false;
  }
  async function copyAll() {
    await copyPath(pendingJson());
    note = "Đã sao chép — dán vào Zalo/email gửi cho nhóm phát triển nếu bạn muốn.";
  }
  async function wipe() {
    await clearQueue();
    note = "Đã xoá dữ liệu đang chờ gửi.";
  }
  async function newId() {
    await resetId();
    note = "Đã tạo mã ẩn danh mới: dữ liệu sau này không nối được với dữ liệu trước.";
  }

  // Feedback.
  let fbCat = $state("idea");
  let fbText = $state("");
  let fbInfo = $state(true);
  let fbNote = $state("");
  async function sendFb() {
    if (!fbText.trim()) return;
    try {
      const r = await sendFeedback(fbCat, fbText, fbInfo);
      fbNote = r === "sent" ? "Đã gửi góp ý. Cảm ơn bạn rất nhiều!" : "Đã sao chép góp ý — dán vào Zalo/email để gửi cho nhóm phát triển.";
      fbText = "";
    } catch (e) {
      fbNote = `Chưa gửi được: ${String(e)}`;
    }
  }
</script>

<section class="block tele">
  <div class="block-head"><h2>Giúp cải thiện BIZZTALK</h2></div>
  <p class="disclaimer">Thống kê <b>ẩn danh</b> về cách dùng giúp nhóm phát triển biết nên làm gì tiếp cho người Việt. Không bắt buộc — chọn “Tắt” thì app vẫn chạy y hệt.</p>
  <div class="levels" role="radiogroup" aria-label="Mức thống kê">
    {#each LEVELS as l (l.id)}
      <label class="lv" class:on={$level === l.id}>
        <input type="radio" name="tlevel" checked={$level === l.id} onchange={() => setLevel(l.id)} />
        <span><b>{l.label}</b><small>{l.sub}</small></span>
      </label>
    {/each}
  </div>

  <details class="what">
    <summary>Thu thập gì, không thu thập gì</summary>
    <div class="cols">
      <div>
        <b>Cơ bản</b>
        <ul>{#each WHAT_WE_COLLECT.basic as x (x)}<li>{x}</li>{/each}</ul>
        <b>Chi tiết</b>
        <ul>{#each WHAT_WE_COLLECT.detailed as x (x)}<li>{x}</li>{/each}</ul>
      </div>
      <div>
        <b>Không bao giờ thu thập</b>
        <ul class="never">{#each NEVER_COLLECT as x (x)}<li>{x}</li>{/each}</ul>
        <p class="law">Theo Nghị định 13/2023/NĐ-CP, bạn có quyền đồng ý, rút lại đồng ý, xem và xoá dữ liệu bất cứ lúc nào — ngay tại đây. Mã ẩn danh là số ngẫu nhiên, không gắn với tên hay tài khoản nào.</p>
      </div>
    </div>
  </details>

  {#if $level !== "off" || $queue.length}
    <p class="status">
      {#if $hasEndpoint}
        Đang chờ gửi: <b>{$queue.length}</b> mục{#if $lastSent} · gửi lần gần nhất {fmt($lastSent)}{/if}
      {:else}
        Bản này không gửi đi đâu — dữ liệu chỉ nằm trên máy (<b>{$queue.length}</b> mục). Bạn có thể tự sao chép để gửi.
      {/if}
    </p>
    <div class="about-row">
      <button class="refresh big" onclick={() => (show = !show)}>{show ? "Ẩn dữ liệu" : "Xem dữ liệu sẽ gửi"}</button>
      {#if $hasEndpoint}<button class="refresh big" onclick={sendNow} disabled={sending || !$queue.length}>{sending ? "Đang gửi…" : "Gửi ngay"}</button>
      {:else}<button class="refresh big" onclick={copyAll} disabled={!$queue.length}>Sao chép để gửi</button>{/if}
      <button class="refresh big" onclick={wipe} disabled={!$queue.length}>Xoá dữ liệu chờ gửi</button>
      <button class="refresh big" onclick={newId}>Tạo mã ẩn danh mới</button>
    </div>
    {#if show}<pre class="dump">{pendingJson()}</pre>{/if}
  {/if}
  {#if note}<p class="note">{note}</p>{/if}

  {#if $level !== "off"}
    <div class="survey">
      <b>Hai câu hỏi nhanh (không bắt buộc)</b>
      <label>Bạn dùng BIZZTALK chủ yếu để
        <select value={$survey.use ?? ""} onchange={(e) => setSurvey("use", (e.currentTarget as HTMLSelectElement).value)}>
          <option value="" disabled>— chọn —</option>
          {#each USE as [v, l] (v)}<option value={v}>{l}</option>{/each}
        </select>
      </label>
      <label>Bạn biết BIZZTALK qua đâu
        <select value={$survey.found ?? ""} onchange={(e) => setSurvey("found", (e.currentTarget as HTMLSelectElement).value)}>
          <option value="" disabled>— chọn —</option>
          {#each FOUND as [v, l] (v)}<option value={v}>{l}</option>{/each}
        </select>
      </label>
    </div>
  {/if}

  <div class="feedback">
    <b>Góp ý cho nhóm phát triển</b>
    <div class="fb-row">
      <select bind:value={fbCat} aria-label="Loại góp ý">
        <option value="bug">Báo lỗi</option>
        <option value="idea">Muốn có tính năng</option>
        <option value="hard">Chỗ khó dùng</option>
        <option value="praise">Khen</option>
        <option value="other">Khác</option>
      </select>
    </div>
    <textarea bind:value={fbText} rows="3" maxlength="4000" placeholder="Ví dụ: Mình muốn app nhắc khi CCCD sắp hết hạn…"></textarea>
    <label class="fb-info"><input type="checkbox" bind:checked={fbInfo} /> Kèm phiên bản app và hệ điều hành (giúp sửa lỗi nhanh hơn)</label>
    <p class="fb-warn">Đừng viết số CCCD, số tài khoản hay mật khẩu vào góp ý.</p>
    <div class="about-row">
      <button class="psave" onclick={sendFb} disabled={!fbText.trim()}>{$hasEndpoint ? "Gửi góp ý" : "Sao chép góp ý"}</button>
      {#if fbNote}<span class="note">{fbNote}</span>{/if}
    </div>
  </div>
</section>

<style>
  /* Same look as the other Settings blocks (their styles are scoped to SettingsView). */
  .block { background: var(--panel); border: 1px solid var(--line); border-radius: var(--radius-lg); padding: 20px; margin-bottom: 16px; }
  .block-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 14px; }
  h2 { margin: 0; font-size: 15px; font-weight: 640; color: var(--ink); }
  .disclaimer { margin: 14px 0 0; padding-top: 14px; border-top: 1px solid var(--line); font-size: 11.5px; line-height: 1.55; color: var(--ink-faint); }
  .about-row { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; margin-top: 10px; }
  .refresh { height: 34px; padding: 0 16px; font-size: 13px; font-weight: 600; background: var(--bg); border: 1px solid var(--line-strong); border-radius: var(--radius-sm); color: var(--ink-soft); cursor: pointer; }
  .refresh:hover:not(:disabled) { color: var(--ink); }
  .refresh:disabled, .psave:disabled { opacity: 0.6; }
  .psave { height: 36px; padding: 0 18px; background: var(--accent); color: #fff; border: none; border-radius: 8px; font-size: 13px; font-weight: 600; cursor: pointer; }
  .levels { display: grid; grid-template-columns: repeat(auto-fit, minmax(170px, 1fr)); gap: 8px; margin-top: 10px; }
  .lv { display: flex; gap: 10px; align-items: flex-start; padding: 12px; border: 1px solid var(--line); border-radius: 12px; background: var(--bg); cursor: pointer; }
  .lv.on { border-color: var(--accent); background: var(--accent-tint); }
  .lv b { display: block; font-size: 14px; color: var(--ink); }
  .lv small { display: block; font-size: 12.5px; color: var(--ink-soft); line-height: 1.45; margin-top: 2px; }
  .what { margin-top: 12px; font-size: 13px; color: var(--ink-soft); }
  .what summary { cursor: pointer; color: var(--accent); }
  .cols { display: grid; grid-template-columns: repeat(auto-fit, minmax(240px, 1fr)); gap: 14px; margin-top: 8px; }
  .cols ul { margin: 4px 0 10px; padding-left: 18px; line-height: 1.5; }
  .never li::marker { content: "✕ "; color: var(--warn); }
  .law { font-size: 12.5px; line-height: 1.5; margin: 0; }
  .status { margin: 12px 0 0; font-size: 13px; color: var(--ink-soft); }
  .dump { max-height: 260px; overflow: auto; margin: 10px 0 0; padding: 10px; background: var(--bg); border: 1px solid var(--line); border-radius: 8px; font-size: 11.5px; color: var(--ink-soft); white-space: pre-wrap; word-break: break-all; }
  .note { margin: 8px 0 0; font-size: 13px; color: var(--accent); }
  .survey, .feedback { margin-top: 16px; display: flex; flex-direction: column; gap: 8px; font-size: 13.5px; color: var(--ink); }
  .survey label { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; color: var(--ink-soft); }
  select, textarea { background: var(--bg); color: var(--ink); border: 1px solid var(--line-strong); border-radius: 8px; padding: 6px 10px; font: inherit; font-size: 13.5px; }
  textarea { resize: vertical; min-height: 70px; }
  .fb-info { font-size: 12.5px; color: var(--ink-soft); display: flex; gap: 8px; align-items: center; }
  .fb-warn { margin: 0; font-size: 12px; color: var(--warn); }
</style>
