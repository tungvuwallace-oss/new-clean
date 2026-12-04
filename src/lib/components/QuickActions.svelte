<script lang="ts">
  // Local AI step 3: "Việc nhanh" — one-tap office tasks on this workspace's
  // files. Big buttons, plain Vietnamese, every result can be saved as Word/Excel.
  import { onMount } from "svelte";
  import { sessionSources, activeSessionKind, session } from "../stores/session";
  import { rec, startRec, pauseRec, stopRec, fmtClock, canRecord } from "../stores/recording";
  import { voiceStatus, voiceDownload, onVoiceProgress, pickFilesOf, type VoiceStatus } from "../bridge";
  import { ACTIONS, actionsFor, DRAFT_TEMPLATES, type ActionId } from "../stores/work";
  import { runSummary, runTable, runDiff, runDraft, runOutline, runStudy, runTranscribe, runPaperSummary, runMatrix, type DocRef } from "../stores/worktasks";
  import { libraryOpen } from "../stores/library";

  let { aiOn, onClose, start = null }: { aiOn: boolean; onClose: () => void; start?: ActionId | null } = $props();

  let act = $state<ActionId | null>(null);
  let picked = $state<string[]>([]);
  let oldPath = $state("");
  let newPath = $state("");
  let request = $state("");
  let notes = $state("");
  let tpl = $state("don_xin_nghi");
  let count = $state(15);
  let recName = $state("");
  let audioPath = $state("");
  let extraAudio = $state<{ path: string; name: string }[]>([]);
  let after = $state<"" | "outline" | "minutes">("");
  let voice = $state<VoiceStatus | null>(null);
  let dl = $state<number | null>(null);
  let dlErr = $state("");

  const AUDIO_EXT = ["m4a", "mp3", "wav", "aac", "flac", "ogg", "mp4", "m4b"];
  // Recordings in this workspace (+ ones picked from disk, + the last one made here).
  const audios = $derived.by(() => {
    const out: { path: string; name: string }[] = [];
    const seen = new Set<string>();
    const add = (f: { path: string; name: string }) => {
      if (!seen.has(f.path)) {
        seen.add(f.path);
        out.push({ path: f.path, name: f.name });
      }
    };
    if ($rec.last) add($rec.last);
    const all = [...$session.looseFiles, ...$session.folders.flatMap((f) => f.files)];
    all.filter((f) => f.kind === "audio" || AUDIO_EXT.includes(f.ext)).forEach(add);
    extraAudio.forEach(add);
    return out;
  });
  const study = $derived($activeSessionKind === "mon_hoc" || $activeSessionKind === "luan_an");

  onMount(() => {
    if (start) choose(start);
    let un: (() => void) | undefined;
    void onVoiceProgress((p) => (dl = p.total ? Math.round((p.done / p.total) * 100) : 0)).then((u) => (un = u));
    return () => un?.();
  });

  async function checkVoice() {
    try {
      voice = await voiceStatus();
    } catch {
      voice = { available: false, model_ready: false, model_path: "", download_mb: 0 };
    }
  }
  async function download() {
    dl = 0;
    dlErr = "";
    try {
      await voiceDownload();
      await checkVoice();
    } catch (e) {
      dlErr = String(e);
    } finally {
      dl = null;
    }
  }
  async function pickAudio() {
    const ps = await pickFilesOf([{ name: "Ghi âm", extensions: AUDIO_EXT }], false).catch(() => [] as string[]);
    if (ps[0]) {
      const f = { path: ps[0], name: ps[0].split(/[\\/]/).pop() ?? ps[0] };
      extraAudio = [...extraAudio, f];
      audioPath = f.path;
    }
  }
  function today() {
    const d = new Date();
    return `${String(d.getDate()).padStart(2, "0")}-${String(d.getMonth() + 1).padStart(2, "0")}-${d.getFullYear()} ${String(d.getHours()).padStart(2, "0")}h${String(d.getMinutes()).padStart(2, "0")}`;
  }

  const docs = $derived($sessionSources.map((s) => ({ path: s.path, name: s.name, kind: s.kind }) as DocRef));
  const papers = $derived(docs.filter((d) => d.kind !== "audio" && d.kind !== "image"));
  const list = $derived(actionsFor($activeSessionKind, aiOn));
  const byPath = (p: string) => docs.find((d) => d.path === p);

  function choose(a: ActionId) {
    if (a === "thu_vien") {
      onClose();
      libraryOpen.set(true);
      return;
    }
    act = a;
    picked = a === "tom_tat" ? docs.slice(0, 6).map((d) => d.path) : [];
    oldPath = docs[0]?.path ?? "";
    newPath = docs[1]?.path ?? "";
    request = "";
    notes = "";
    tpl = a === "bien_ban" ? "bien_ban_hop" : "don_xin_nghi";
    if (a === "dan_y" || a === "the_nho" || a === "trac_nghiem") picked = docs.slice(0, 3).map((d) => d.path);
    if (a === "tom_tat_bai_bao") picked = docs.slice(0, 1).map((d) => d.path);
    if (a === "tong_quan") picked = papers.slice(0, 30).map((d) => d.path);
    count = a === "trac_nghiem" ? 10 : 15;
    recName = `${study ? "Bài giảng" : "Cuộc họp"} ${today()}`;
    audioPath = $rec.last?.path ?? audios[0]?.path ?? "";
    after = "";
    if (a === "chep_loi" || a === "ghi_am") void checkVoice();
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
    : act === "dan_y" || act === "the_nho" || act === "trac_nghiem" || act === "tom_tat_bai_bao" || act === "tong_quan" ? picked.length > 0
    : act === "chep_loi" ? !!audioPath && !!voice?.model_ready
    : false,
  );

  async function stopAndKeep() {
    const last = await stopRec();
    if (last) audioPath = last.path;
  }
  function transcribeLast(then: "" | "outline" | "minutes") {
    const l = $rec.last;
    if (!l) return;
    onClose();
    void runTranscribe(l, then || undefined);
  }

  function run() {
    if (!act || !ready) return;
    const a = act;
    onClose();
    if (a === "tom_tat") void runSummary(sel());
    else if (a === "trich_bang") void runTable(sel()[0], request);
    else if (a === "so_sanh") void runDiff(byPath(oldPath)!, byPath(newPath)!);
    else if (a === "bien_ban") void runDraft("bien_ban_hop", notes, sel());
    else if (a === "dan_y") void runOutline(sel());
    else if (a === "the_nho") void runStudy(sel(), "cards", count);
    else if (a === "trac_nghiem") void runStudy(sel(), "quiz", count);
    else if (a === "tom_tat_bai_bao") void runPaperSummary(sel());
    else if (a === "tong_quan") void runMatrix(sel());
    else if (a === "chep_loi") {
      const f = audios.find((x) => x.path === audioPath);
      if (f) void runTranscribe(f, after || undefined);
    } else void runDraft(tpl, notes, sel());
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
      {#if act === "ghi_am"}
        {#if !canRecord()}
          <p class="warn">Máy này không cho dùng micro trong app.</p>
        {:else if $rec.on}
          <div class="recbox">
            <span class="dot" class:paused={$rec.paused}></span>
            <span class="clock">{fmtClock($rec.secs)}</span>
            <span class="meter"><i style="width:{Math.round($rec.level * 100)}%"></i></span>
          </div>
          <p class="muted">Đang ghi “{$rec.name}”. Có thể đóng bảng này và dùng app bình thường — việc ghi vẫn tiếp tục.</p>
          <div class="row">
            <button class="run ghost" onclick={() => pauseRec(!$rec.paused)}>{$rec.paused ? "▶ Ghi tiếp" : "⏸ Tạm dừng"}</button>
            <button class="run stop" onclick={stopAndKeep}>⏹ Dừng và lưu</button>
          </div>
        {:else}
          <label class="lbl">Tên bản ghi
            <input type="text" bind:value={recName} />
          </label>
          <p class="muted">Đặt máy gần người nói. File lưu ngay trong Tài liệu/BIZZTALK/Ghi âm, không gửi đi đâu.</p>
          <button class="run rec" onclick={() => startRec(recName.trim() || `Ghi âm ${today()}`)}>🔴 Bắt đầu ghi âm</button>
          {#if $rec.last}
            <div class="done">
              <p>Đã lưu “{$rec.last.name}” ({fmtClock($rec.last.seconds)}).</p>
              {#if voice?.available && voice.model_ready}
                <div class="row">
                  <button class="run" onclick={() => transcribeLast("")}>🎙️ Chép lời ngay</button>
                  <button class="run ghost" onclick={() => transcribeLast(study ? "outline" : "minutes")}>{study ? "Chép lời + đề cương" : "Chép lời + biên bản họp"}</button>
                </div>
              {:else if voice?.available}
                <p class="muted">Muốn chép lời thành chữ: vào “Chép lời ghi âm” để tải mô hình giọng nói (một lần).</p>
              {:else}
                <p class="muted">Chép lời thành chữ có ở bản Full.</p>
              {/if}
            </div>
          {/if}
        {/if}
        {#if $rec.error}<p class="warn">{$rec.error}</p>{/if}
      {:else if act === "chep_loi"}
        {#if voice && !voice.available}
          <p class="warn">Chép lời ghi âm có ở bản Full (AI chạy trên máy).</p>
        {:else if voice && !voice.model_ready}
          <p class="muted">Cần tải mô hình giọng nói tiếng Việt một lần (~{voice.download_mb} MB). Sau đó chép lời hoàn toàn trên máy, không cần mạng.</p>
          <button class="run" disabled={dl !== null} onclick={download}>{dl !== null ? `Đang tải… ${dl}%` : "Tải mô hình giọng nói"}</button>
          {#if dlErr}<p class="warn">{dlErr}</p>{/if}
        {:else}
          <div class="lbl">Chọn file ghi âm
            <div class="files">
              {#each audios as a (a.path)}
                <label class="file"><input type="radio" name="qa-audio" checked={audioPath === a.path} onchange={() => (audioPath = a.path)} /><span>{a.name}</span></label>
              {/each}
              {#if !audios.length}<p class="muted">Chưa có file ghi âm trong không gian này.</p>{/if}
            </div>
          </div>
          <button class="back" onclick={pickAudio}>Chọn file ghi âm khác… (.m4a, .mp3, .wav)</button>
          <label class="lbl">Sau khi chép xong
            <select bind:value={after}>
              <option value="">Chỉ chép lời</option>
              <option value="outline">Lập đề cương ôn tập</option>
              <option value="minutes">Lập biên bản họp</option>
            </select>
          </label>
          <p class="muted">Máy chép khoảng 3–10 phút cho mỗi giờ ghi âm (tuỳ máy). Bản ghi có mốc [phút:giây], lưu thành file chữ và thêm vào không gian này.</p>
        {/if}
      {:else if act === "so_sanh"}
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
        {#if act === "the_nho" || act === "trac_nghiem"}
          <label class="lbl">Số {act === "the_nho" ? "thẻ" : "câu"}
            <select bind:value={count}>{#each [10, 15, 20, 30] as k (k)}<option value={k}>{k}</option>{/each}</select>
          </label>
          <p class="muted">Chỉ giữ thẻ/câu hỏi có câu trả lời nằm trong tài liệu — AI không tự thêm kiến thức ngoài.</p>
        {/if}
        {#if act === "tom_tat_bai_bao"}
          <p class="muted">Mỗi bài được tóm tắt theo 7 mục: vấn đề, mục tiêu, phương pháp, dữ liệu, kết quả, hạn chế, đóng góp — kèm số trang. Ý nào không khớp với bài gốc sẽ bị bỏ. Bài tiếng Anh được tóm tắt bằng tiếng Việt.</p>
        {/if}
        {#if act === "tong_quan"}
          <p class="muted">Mỗi tài liệu một dòng: tác giả (năm), tên, nơi công bố{aiOn ? ", mục tiêu, phương pháp, dữ liệu, kết quả, hạn chế" : ""} — dùng để viết chương tổng quan tình hình nghiên cứu.{aiOn ? " Mỗi bài mất khoảng 1–2 phút." : " Bật AI để điền thêm mục tiêu, phương pháp, kết quả."}</p>
        {/if}
        {#if act === "trich_bang"}
          <label class="lbl">Muốn lấy những gì? (để trống = số liệu chính)
            <input type="text" bind:value={request} placeholder="VD: các khoản tiền và hạn thanh toán; danh sách sinh viên và điểm" />
          </label>
        {/if}
        <div class="lbl">
          {act === "trich_bang" ? "Chọn 1 file" : act === "tom_tat" ? "Chọn file cần tóm tắt" : act === "tom_tat_bai_bao" || act === "tong_quan" ? "Chọn bài nghiên cứu" : act === "dan_y" || act === "the_nho" || act === "trac_nghiem" ? "Học liệu (giáo trình, bài giảng, bản ghi)" : "Tài liệu tham khảo (không bắt buộc)"}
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
      {#if act !== "ghi_am"}<button class="run" disabled={!ready} onclick={run}>Bắt đầu</button>{/if}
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
  .run.rec { background: #e5484d; }
  .run.stop { background: #e5484d; }
  .run.ghost { background: var(--bg); color: var(--ink); border: 1px solid var(--line-strong); }
  .row { display: flex; gap: 10px; flex-wrap: wrap; }
  .recbox { display: flex; align-items: center; gap: 14px; padding: 14px; border-radius: 14px; background: var(--bg); border: 1px solid var(--line); }
  .dot { width: 16px; height: 16px; border-radius: 50%; background: #e5484d; animation: blink 1.2s infinite; }
  .dot.paused { animation: none; background: var(--ink-faint); }
  @keyframes blink { 50% { opacity: 0.25; } }
  .clock { font-size: 30px; font-weight: 700; font-variant-numeric: tabular-nums; color: var(--ink); }
  .meter { flex: 1; height: 10px; border-radius: 6px; background: var(--line); overflow: hidden; }
  .meter i { display: block; height: 100%; background: #3fb27f; transition: width 0.2s; }
  .done { padding: 12px; border-radius: 12px; background: rgba(63, 178, 127, 0.1); display: flex; flex-direction: column; gap: 8px; font-size: 14.5px; color: var(--ink); }
  .done p { margin: 0; }
</style>
