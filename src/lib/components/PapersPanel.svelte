<script lang="ts">
  // "Giấy tờ & hạn": keep a list of papers that expire and get reminded in time.
  // Add from a file (the app reads the date — PDF or photo, on this computer) or
  // type it in. Only kind, label, date and the file path are kept — no ID numbers.
  import { pickFilesOf, openFilePath, findSensitiveFiles, papersIcs, pickSavePath, transferStart, transferStop, type SensitiveFile, type TransferInfo } from "../bridge";
  import { track } from "../stores/telemetry";
  import { papers, notifyOn, initPapers, addPaper, updatePaper, removePaper, setNotify, readPaper } from "../stores/papers";
  import { KIND_LABEL, KIND_ICON, RENEW_HINT, PAPER_NAME, fold, statusOf, leftText, viDate, parseUserDate, todayVN, toIcs, type PaperKind, type Paper } from "../papers";
  import { onMount, onDestroy } from "svelte";

  let { file }: { file?: string } = $props();

  const KINDS = Object.keys(KIND_LABEL) as PaperKind[];
  const FILES = [{ name: "PDF & ảnh", extensions: ["pdf", "jpg", "jpeg", "png", "heic", "heif", "webp", "docx", "doc"] }];

  // The form (add or edit).
  let editing = $state<string | null>(null); // paper id, "new", or null
  let fKind = $state<PaperKind>("cccd");
  let fLabel = $state("");
  let fDate = $state("");
  let fNever = $state(false);
  let fPath = $state<string | undefined>(undefined);
  let fNote = $state("");
  let unsure = $state(false);
  let reading = $state(false);
  let formErr = $state("");
  let msg = $state("");

  let candidates = $state<SensitiveFile[] | null>(null);
  let scanning = $state(false);
  let openHint = $state<string | null>(null);

  const today = todayVN();
  const sorted = $derived(
    [...$papers].sort((a, b) => {
      if (!a.expires) return 1;
      if (!b.expires) return -1;
      return a.expires.localeCompare(b.expires);
    }),
  );

  onMount(() => void initPapers());

  // "Nhắc trên điện thoại": a calendar file the phone adds to its Calendar app.
  const dated = $derived($papers.filter((p) => p.expires).length);
  let phone = $state<TransferInfo | null>(null);
  let phoneBusy = $state(false);
  let phoneMsg = $state("");
  async function toPhone(): Promise<void> {
    phoneBusy = true;
    phoneMsg = "";
    try {
      const path = await papersIcs(toIcs($papers));
      phone = await transferStart([path]);
      track("feature", { name: "paper_calendar", how: "qr", n: dated });
    } catch (e) {
      phoneMsg = `Chưa mở được: ${e}`;
    } finally {
      phoneBusy = false;
    }
  }
  async function stopPhone(): Promise<void> {
    phone = null;
    await transferStop().catch(() => {});
  }
  async function saveIcs(): Promise<void> {
    phoneMsg = "";
    const dest = await pickSavePath("Lich-giay-to-BIZZTALK.ics", [{ name: "Lịch (.ics)", extensions: ["ics"] }]);
    if (!dest) return;
    try {
      await papersIcs(toIcs($papers), dest);
      phoneMsg = "Đã lưu file lịch. Gửi file này cho chính bạn (email, Zalo Cloud của tôi…) rồi mở trên điện thoại, hoặc nhập vào Google Lịch trên máy tính.";
      track("feature", { name: "paper_calendar", how: "file", n: dated });
    } catch (e) {
      phoneMsg = `Chưa lưu được: ${e}`;
    }
  }
  onDestroy(() => {
    if (phone) void transferStop().catch(() => {});
  });
  // Opened with a file (from Finder/Explorer "Mở bằng BIZZTALK" or the command box).
  let lastFile: string | undefined;
  $effect(() => {
    if (file && file !== lastFile) {
      lastFile = file;
      void fromFile(file);
    }
  });

  function resetForm(): void {
    fKind = "cccd";
    fLabel = "";
    fDate = "";
    fNever = false;
    fPath = undefined;
    fNote = "";
    unsure = false;
    formErr = "";
  }

  function startManual(): void {
    resetForm();
    msg = "";
    editing = "new";
  }

  async function fromFile(path?: string): Promise<void> {
    msg = "";
    const p = path ?? (await pickFilesOf(FILES, false))[0];
    if (!p) return;
    resetForm();
    fPath = p;
    editing = "new";
    reading = true;
    try {
      const d = await readPaper(p);
      if (d) {
        fKind = d.kind;
        fNever = d.noExpiry;
        fDate = d.expires ? viDate(d.expires) : "";
        unsure = !d.sure || !d.expires && !d.noExpiry;
      } else {
        unsure = true;
      }
      fLabel = KIND_LABEL[fKind];
    } finally {
      reading = false;
    }
  }

  function startEdit(p: Paper): void {
    msg = "";
    editing = p.id;
    fKind = p.kind;
    fLabel = p.label;
    fDate = p.expires ? viDate(p.expires) : "";
    fNever = !p.expires;
    fPath = p.path;
    fNote = p.note ?? "";
    unsure = false;
    formErr = "";
  }

  async function save(): Promise<void> {
    formErr = "";
    let expires: string | null = null;
    if (!fNever) {
      expires = parseUserDate(fDate);
      if (!expires) {
        formErr = "Ngày chưa đúng. Gõ theo kiểu ngày/tháng/năm, ví dụ 15/08/2031 — hoặc tích “Không thời hạn”.";
        return;
      }
    }
    const label = fLabel.trim() || KIND_LABEL[fKind];
    const data = { kind: fKind, label, expires, path: fPath, note: fNote.trim() || undefined };
    if (editing === "new") await addPaper(data);
    else if (editing) await updatePaper(editing, data);
    msg = `Đã lưu “${label}”.`;
    if (candidates && fPath) candidates = candidates.filter((c) => c.path !== fPath);
    editing = null;
  }

  async function remove(p: Paper): Promise<void> {
    if (!confirm(`Xoá “${p.label}” khỏi danh sách? (File gốc trên máy không bị xoá.)`)) return;
    await removePaper(p.id);
  }

  async function scan(): Promise<void> {
    scanning = true;
    try {
      const known = new Set($papers.map((p) => p.path).filter(Boolean));
      const all = await findSensitiveFiles();
      candidates = all.filter((f) => PAPER_NAME.test(fold(f.name)) && !known.has(f.path));
    } catch {
      candidates = [];
    } finally {
      scanning = false;
    }
  }

  const STATUS_TEXT = { expired: "Đã hết hạn", soon: "Sắp hết hạn", upcoming: "Sắp đến hạn", ok: "Còn hạn", never: "Không thời hạn" } as const;
</script>

<section class="step">
  <p class="lead">
    Lưu ngày hết hạn của CCCD, hộ chiếu, bằng lái, bảo hiểm xe, đăng kiểm, thẻ BHYT, visa, hợp đồng… BIZZTALK sẽ <b>nhắc trước</b> để bạn kịp làm lại, không bị phạt hay lỡ việc.
  </p>
  <div class="acts">
    <button class="big" onclick={() => fromFile()} disabled={reading}>📂 Thêm từ file (app tự đọc ngày)</button>
    <button class="ghost" onclick={startManual}>✍️ Tự nhập</button>
  </div>
  <p class="hint">File PDF hoặc ảnh chụp giấy tờ đều được. App đọc ngay trên máy, không gửi đi đâu, và không lưu số CCCD hay họ tên.</p>
</section>

{#if msg}<div class="ok" role="status">{msg}</div>{/if}

{#if editing}
  <section class="step form" aria-label="Thông tin giấy tờ">
    <h3>{editing === "new" ? "Giấy tờ mới" : "Sửa giấy tờ"}</h3>
    {#if reading}
      <p class="hint">Đang đọc file… (ảnh chụp có thể mất vài giây)</p>
    {:else}
      {#if fPath}<p class="hint">File: {fPath.split(/[\\/]/).pop()}</p>{/if}
      {#if unsure}
        <div class="warn">App chưa chắc đã đọc đúng ngày hết hạn. Bạn xem lại trên giấy tờ và sửa nếu cần nhé.</div>
      {/if}
      <label class="field">
        Loại giấy tờ
        <select bind:value={fKind}>
          {#each KINDS as k (k)}<option value={k}>{KIND_ICON[k]} {KIND_LABEL[k]}</option>{/each}
        </select>
      </label>
      <label class="field">
        Tên gọi cho dễ nhớ
        <input bind:value={fLabel} placeholder="VD: CCCD của mẹ, Bảo hiểm xe Vision" maxlength="60" />
      </label>
      <label class="field">
        Ngày hết hạn (ngày/tháng/năm)
        <input bind:value={fDate} placeholder="VD: 15/08/2031" inputmode="numeric" disabled={fNever} />
      </label>
      <label class="check"><input type="checkbox" bind:checked={fNever} /> Không thời hạn (VD: CCCD của người từ 60 tuổi)</label>
      <label class="field">
        Ghi chú (không bắt buộc)
        <input bind:value={fNote} placeholder="VD: nộp ở công an phường" maxlength="120" />
      </label>
      {#if formErr}<div class="err">{formErr}</div>{/if}
      <div class="acts">
        <button class="big" onclick={save}>Lưu</button>
        <button class="ghost" onclick={() => (editing = null)}>Huỷ</button>
      </div>
    {/if}
  </section>
{/if}

<section class="step">
  <div class="bar">
    <h3>Giấy tờ của bạn ({$papers.length})</h3>
    <label class="check small"><input type="checkbox" checked={$notifyOn} onchange={(e) => setNotify(e.currentTarget.checked)} /> Hiện thông báo nhắc trên máy</label>
  </div>
  {#if !sorted.length}
    <p class="hint">Chưa có giấy tờ nào. Bấm “Thêm từ file” hoặc “Tự nhập” ở trên.</p>
  {:else}
    <ul class="papers">
      {#each sorted as p (p.id)}
        {@const st = statusOf(p, today)}
        <li class="paper st-{st}">
          <span class="ic" aria-hidden="true">{KIND_ICON[p.kind]}</span>
          <div class="info">
            <div class="name">{p.label}</div>
            <div class="sub">
              <span class="badge b-{st}">{STATUS_TEXT[st]}</span>
              {#if p.expires}<span>{leftText(p, today)} · hết hạn {viDate(p.expires)}{p.note ? ` · ${p.note}` : ""}</span>{:else if p.note}<span>{p.note}</span>{/if}
            </div>
            {#if openHint === p.id || st === "expired" || st === "soon"}
              <p class="renew">💡 {RENEW_HINT[p.kind]}</p>
            {/if}
          </div>
          <div class="row-acts">
            {#if p.path}<button class="ghost sm" onclick={() => openFilePath(p.path!)}>Mở file</button>{/if}
            <button class="ghost sm" onclick={() => (openHint = openHint === p.id ? null : p.id)}>Cách gia hạn</button>
            <button class="ghost sm" onclick={() => startEdit(p)}>Sửa</button>
            <button class="ghost sm danger-btn" onclick={() => remove(p)}>Xoá</button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</section>

{#if dated}
  <section class="step">
    <h3>📱 Nhắc trên điện thoại <span class="why">Đưa ngày hết hạn của {dated} giấy tờ vào ứng dụng Lịch của điện thoại — điện thoại tự nhắc lúc 9 giờ sáng, kể cả khi máy tính tắt.</span></h3>
    {#if !phone}
      <div class="acts">
        <button class="big" onclick={toPhone} disabled={phoneBusy}>{phoneBusy ? "Đang chuẩn bị…" : "Quét mã bằng điện thoại"}</button>
        <button class="ghost" onclick={saveIcs}>Lưu file lịch (.ics)…</button>
      </div>
    {:else}
      <div class="phone">
        <div class="qr" aria-label="Mã QR để mở trên điện thoại">{@html phone.qr_svg}</div>
        <ol class="howto">
          <li>Điện thoại và máy tính dùng <b>chung một Wi-Fi</b>.</li>
          <li>Mở <b>Camera</b> (iPhone) hoặc <b>Zalo → Quét mã QR</b> rồi quét mã bên cạnh, bấm mở trang.</li>
          <li>Bấm file <b>Lich-giay-to-BIZZTALK.ics</b>.</li>
          <li><b>iPhone:</b> bấm <b>Thêm tất cả</b>. <b>Android:</b> chọn mở bằng <b>Lịch</b> (Samsung, Xiaomi…). Nếu điện thoại chỉ có Google Lịch: dùng nút “Lưu file lịch” rồi nhập ở calendar.google.com trên máy tính.</li>
        </ol>
      </div>
      <p class="hint">Địa chỉ: {phone.url} · Chỉ dùng được trong Wi-Fi nhà bạn, tự tắt sau 15 phút.</p>
      <button class="ghost" onclick={stopPhone}>Xong, tắt chia sẻ</button>
    {/if}
    {#if phoneMsg}<p class="hint">{phoneMsg}</p>{/if}
    <p class="hint">Thêm giấy tờ mới hoặc đổi ngày thì làm lại bước này. Nếu trong Lịch hiện hai lần cùng một giấy tờ, xoá sự kiện cũ đi.</p>
  </section>
{/if}

<section class="step">
  <h3>Tìm giấy tờ có hạn trên máy <span class="why">Dựa vào tên file (CCCD, hộ chiếu, bằng lái, bảo hiểm…). Chỉ tìm, không đụng vào file.</span></h3>
  <button class="ghost" onclick={scan} disabled={scanning}>{scanning ? "Đang tìm…" : "🔎 Tìm ngay"}</button>
  {#if candidates}
    {#if !candidates.length}
      <p class="hint">Không thấy file nào mới.</p>
    {:else}
      <ul class="files">
        {#each candidates as c (c.path)}
          <li>
            <span class="nm" title={c.path}>{c.name}</span>
            <span class="kind">{c.kind}</span>
            <button class="ghost sm" onclick={() => fromFile(c.path)}>Thêm</button>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</section>

<style>
  .step { background: var(--panel); border: 1px solid var(--line); border-radius: 18px; padding: 20px 22px; margin-bottom: 14px; display: flex; flex-direction: column; gap: 14px; }
  .step h3 { margin: 0; font-size: 17px; }
  .why { display: block; font-size: 13px; color: var(--ink-faint); margin-top: 2px; font-weight: 400; }
  .lead { margin: 0; font-size: 15.5px; line-height: 1.55; color: var(--ink-soft); }
  .hint { margin: 0; font-size: 14px; color: var(--ink-faint); }
  .field { display: flex; flex-direction: column; gap: 6px; font-size: 15.5px; }
  .field input, .field select { height: 48px; padding: 0 14px; border: 1.5px solid var(--line-strong); border-radius: 12px; background: var(--bg); color: var(--ink); font-size: 17px; max-width: 420px; user-select: text; }
  .field input:disabled { opacity: 0.5; }
  .check { display: flex; gap: 10px; align-items: center; font-size: 15px; line-height: 1.45; }
  .check.small { font-size: 14px; }
  .check input { width: 20px; height: 20px; accent-color: var(--accent); flex-shrink: 0; }
  .big { align-self: flex-start; min-width: 200px; min-height: 52px; padding: 0 20px; border: none; border-radius: 14px; background: var(--accent); color: #fff; font-size: 17px; font-weight: 700; box-shadow: 0 0 14px var(--accent-glow); }
  .big:disabled { opacity: 0.5; box-shadow: none; }
  .ghost { align-self: flex-start; min-height: 42px; padding: 0 14px; border-radius: 10px; border: 1px solid var(--line-strong); background: var(--bg); color: var(--ink); font-size: 15px; }
  .ghost:disabled { opacity: 0.5; }
  .ghost.sm { min-height: 36px; font-size: 14px; padding: 0 10px; }
  .danger-btn { border-color: rgba(229, 72, 77, 0.6); color: #ff9c9c; }
  .bar { display: flex; justify-content: space-between; align-items: center; gap: 12px; flex-wrap: wrap; }
  .acts { display: flex; gap: 12px; align-items: center; flex-wrap: wrap; }
  .warn { padding: 12px 14px; border-radius: 12px; background: rgba(245, 184, 61, 0.12); border: 1px solid rgba(245, 184, 61, 0.45); color: #ffd983; font-size: 15px; line-height: 1.5; }
  .ok, .err { padding: 12px 14px; border-radius: 12px; font-size: 15px; margin-bottom: 12px; }
  .ok { background: rgba(59, 165, 92, 0.12); border: 1px solid rgba(59, 165, 92, 0.4); color: #9fe6b8; }
  .err { background: rgba(229, 72, 77, 0.12); border: 1px solid rgba(229, 72, 77, 0.4); color: #ff9c9c; margin: 0; }
  .papers { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 10px; }
  .paper { display: flex; gap: 14px; align-items: flex-start; padding: 14px; border-radius: 14px; border: 1px solid var(--line); background: var(--bg); flex-wrap: wrap; }
  .paper.st-expired { border-color: rgba(229, 72, 77, 0.6); }
  .paper.st-soon { border-color: rgba(245, 184, 61, 0.6); }
  .ic { font-size: 28px; line-height: 1; }
  .info { flex: 1; min-width: 200px; }
  .name { font-size: 17px; font-weight: 700; }
  .sub { font-size: 14.5px; color: var(--ink-soft); margin-top: 4px; display: flex; gap: 6px; flex-wrap: wrap; align-items: center; }
  .badge { font-size: 12.5px; font-weight: 700; padding: 2px 8px; border-radius: 8px; }
  .badge.b-expired { background: rgba(229, 72, 77, 0.18); color: #ff9c9c; }
  .badge.b-soon { background: rgba(245, 184, 61, 0.18); color: #ffd983; }
  .badge.b-upcoming { background: rgba(92, 162, 247, 0.16); color: #8ec0ff; }
  .badge.b-ok { background: rgba(59, 165, 92, 0.16); color: #9fe6b8; }
  .badge.b-never { background: rgba(160, 160, 170, 0.16); color: var(--ink-soft); }
  .renew { margin: 8px 0 0; font-size: 14px; line-height: 1.5; color: var(--ink-soft); }
  .row-acts { display: flex; gap: 8px; flex-wrap: wrap; }
  .phone { display: flex; gap: 20px; align-items: flex-start; flex-wrap: wrap; }
  .qr { width: 200px; height: 200px; background: #fff; border-radius: 14px; padding: 10px; flex-shrink: 0; }
  .qr :global(svg) { width: 100%; height: 100%; display: block; }
  .howto { margin: 0; padding-left: 22px; display: flex; flex-direction: column; gap: 8px; font-size: 15.5px; line-height: 1.5; flex: 1; min-width: 260px; }
  .files { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 4px; }
  .files li { display: flex; align-items: center; gap: 10px; padding: 8px 6px; border-bottom: 1px solid var(--line); font-size: 15px; }
  .nm { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .kind { font-size: 12.5px; font-weight: 700; padding: 2px 8px; border-radius: 8px; background: rgba(245, 184, 61, 0.16); color: #ffd983; }
</style>
