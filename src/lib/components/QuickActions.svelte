<script lang="ts">
  // Local AI step 3: "Việc nhanh" — one-tap office tasks on this workspace's
  // files. Big buttons, plain Vietnamese, every result can be saved as Word/Excel.
  import { sessionSources, activeSessionKind } from "../stores/session";
  import { ACTIONS, actionsFor, DRAFT_TEMPLATES, type ActionId } from "../stores/work";
  import { runSummary, runTable, runDiff, runDraft, type DocRef } from "../stores/worktasks";

  let { aiOn, onClose }: { aiOn: boolean; onClose: () => void } = $props();

  let act = $state<ActionId | null>(null);
  let picked = $state<string[]>([]);
  let oldPath = $state("");
  let newPath = $state("");
  let request = $state("");
  let notes = $state("");
  let tpl = $state("don_xin_nghi");

  const docs = $derived($sessionSources.map((s) => ({ path: s.path, name: s.name, kind: s.kind }) as DocRef));
  const list = $derived(actionsFor($activeSessionKind, aiOn));
  const byPath = (p: string) => docs.find((d) => d.path === p);

  function choose(a: ActionId) {
    act = a;
    picked = a === "tom_tat" ? docs.slice(0, 6).map((d) => d.path) : [];
    oldPath = docs[0]?.path ?? "";
    newPath = docs[1]?.path ?? "";
    request = "";
    notes = "";
    tpl = a === "bien_ban" ? "bien_ban_hop" : "don_xin_nghi";
  }
  function toggle(p: string) {
    picked = picked.includes(p) ? picked.filter((x) => x !== p) : [...picked, p];
  }
  const sel = () => picked.map(byPath).filter((d): d is DocRef => !!d);

  const ready = $derived(
    act === "tom_tat" ? picked.length > 0
    : act === "trich_bang" ? picked.length === 1
    : act === "so_sanh" ? !!oldPath && !!newPath && oldPath !== newPath
    : act === "bien_ban" ? notes.trim().length > 10 || picked.length > 0
    : act === "soan_van_ban" ? notes.trim().length > 5
    : false,
  );

  function run() {
    if (!act || !ready) return;
    const a = act;
    onClose();
    if (a === "tom_tat") void runSummary(sel());
    else if (a === "trich_bang") void runTable(sel()[0], request);
    else if (a === "so_sanh") void runDiff(byPath(oldPath)!, byPath(newPath)!);
    else if (a === "bien_ban") void runDraft("bien_ban_hop", notes, sel());
    else void runDraft(tpl, notes, sel());
  }
  const tplPh = $derived(DRAFT_TEMPLATES.find((t) => t.id === tpl)?.ph ?? "");
</script>

<div class="qa" role="dialog" aria-label="Việc nhanh">
  <div class="head">
    {#if act}
      <button class="back" onclick={() => (act = null)}>‹ Quay lại</button>
      <strong>{ACTIONS[act].icon} {ACTIONS[act].label}</strong>
    {:else}
      <strong>Việc nhanh</strong>
      <span class="muted">Chọn việc cần làm với tài liệu trong không gian này</span>
    {/if}
    <button class="x" onclick={onClose} aria-label="Đóng">✕</button>
  </div>

  {#if !act}
    <div class="grid">
      {#each list as a (a)}
        <button class="act" onclick={() => choose(a)}>
          <span class="ic" aria-hidden="true">{ACTIONS[a].icon}</span>
          <span class="t">{ACTIONS[a].label}</span>
          <span class="d">{ACTIONS[a].desc}</span>
        </button>
      {/each}
    </div>
    {#if !aiOn}
      <p class="muted pad">Bật AI (Cài đặt → Trả lời AI) để dùng thêm: tóm tắt, trích bảng, biên bản họp, soạn văn bản.</p>
    {/if}
  {:else}
    <div class="form">
      {#if act === "so_sanh"}
        <label class="lbl">Bản cũ (trước khi sửa)
          <select bind:value={oldPath}>{#each docs as d (d.path)}<option value={d.path}>{d.name}</option>{/each}</select>
        </label>
        <label class="lbl">Bản mới (sau khi sửa)
          <select bind:value={newPath}>{#each docs as d (d.path)}<option value={d.path}>{d.name}</option>{/each}</select>
        </label>
        {#if oldPath && oldPath === newPath}<p class="warn">Hãy chọn hai file khác nhau.</p>{/if}
        <p class="muted">Máy so từng điều, từng câu — chính xác, không dùng AI. {aiOn ? "AI sẽ giải thích thêm ý nghĩa các thay đổi." : ""}</p>
      {:else}
        {#if act === "soan_van_ban"}
          <label class="lbl">Loại văn bản
            <select bind:value={tpl}>{#each DRAFT_TEMPLATES.filter((t) => t.id !== "bien_ban_hop") as t (t.id)}<option value={t.id}>{t.label}</option>{/each}</select>
          </label>
        {/if}
        {#if act === "soan_van_ban" || act === "bien_ban"}
          <label class="lbl">{act === "bien_ban" ? "Ghi chú cuộc họp (hoặc chọn file bản ghi bên dưới)" : "Nội dung chính bạn muốn viết"}
            <textarea rows="5" bind:value={notes} placeholder={act === "bien_ban" ? DRAFT_TEMPLATES.find((t) => t.id === "bien_ban_hop")?.ph : tplPh}></textarea>
          </label>
          <p class="muted">Thông tin nào chưa có, văn bản sẽ để chỗ trống […] để bạn điền — AI không tự bịa.</p>
        {/if}
        {#if act === "trich_bang"}
          <label class="lbl">Muốn lấy những gì? (để trống = số liệu chính)
            <input type="text" bind:value={request} placeholder="VD: các khoản tiền và hạn thanh toán; danh sách sinh viên và điểm" />
          </label>
        {/if}
        <div class="lbl">
          {act === "trich_bang" ? "Chọn 1 file" : act === "tom_tat" ? "Chọn file cần tóm tắt" : "Tài liệu tham khảo (không bắt buộc)"}
          <div class="files">
            {#each docs as d (d.path)}
              <label class="file">
                <input
                  type={act === "trich_bang" ? "radio" : "checkbox"}
                  name="qa-file"
                  checked={picked.includes(d.path)}
                  onchange={() => (act === "trich_bang" ? (picked = [d.path]) : toggle(d.path))}
                />
                <span>{d.name}</span>
              </label>
            {/each}
            {#if !docs.length}<p class="muted">Chưa có tài liệu trong không gian này.</p>{/if}
          </div>
        </div>
      {/if}
      <button class="run" disabled={!ready} onclick={run}>Bắt đầu</button>
    </div>
  {/if}
</div>

<style>
  .qa { border: 1px solid var(--line-strong); border-radius: 16px; background: var(--panel); box-shadow: var(--shadow-sm); margin-bottom: 10px; max-height: 60vh; overflow-y: auto; }
  .head { display: flex; align-items: center; gap: 10px; padding: 12px 14px; border-bottom: 1px solid var(--line); font-size: 16px; color: var(--ink); }
  .head .muted { flex: 1; }
  .head strong { flex: 1; }
  .head strong + .muted { flex: 2; }
  .back, .x { border: 1px solid var(--line-strong); background: var(--bg); color: var(--ink-soft); border-radius: 10px; min-height: 36px; padding: 0 12px; font-size: 14px; }
  .muted { font-size: 13.5px; color: var(--ink-faint); line-height: 1.5; margin: 0; }
  .pad { padding: 0 14px 14px; }
  .warn { margin: 0; font-size: 14px; color: var(--warn); }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(190px, 1fr)); gap: 10px; padding: 14px; }
  .act { display: grid; grid-template-columns: auto 1fr; grid-template-rows: auto auto; column-gap: 10px; text-align: left; padding: 14px; border-radius: 14px; border: 1px solid var(--line-strong); background: var(--bg); color: var(--ink); min-height: 72px; }
  .act:hover { border-color: var(--accent); }
  .act .ic { grid-row: 1 / 3; font-size: 26px; align-self: center; }
  .act .t { font-size: 16px; font-weight: 700; }
  .act .d { font-size: 13px; color: var(--ink-faint); line-height: 1.4; }
  .form { display: flex; flex-direction: column; gap: 12px; padding: 14px; }
  .lbl { display: flex; flex-direction: column; gap: 6px; font-size: 15px; font-weight: 600; color: var(--ink); }
  select, input[type="text"], textarea { font: inherit; font-size: 15px; font-weight: 400; padding: 10px 12px; border-radius: 10px; border: 1px solid var(--line-strong); background: var(--bg); color: var(--ink); user-select: text; }
  textarea { resize: vertical; line-height: 1.5; }
  .files { display: flex; flex-direction: column; gap: 4px; max-height: 180px; overflow-y: auto; font-weight: 400; }
  .file { display: flex; align-items: center; gap: 10px; font-size: 14.5px; padding: 6px 4px; }
  .file input { width: 18px; height: 18px; }
  .run { align-self: flex-start; min-height: 44px; padding: 0 22px; border-radius: 12px; border: none; background: var(--accent); color: #fff; font-size: 16px; font-weight: 700; }
  .run:disabled { opacity: 0.45; }
</style>
