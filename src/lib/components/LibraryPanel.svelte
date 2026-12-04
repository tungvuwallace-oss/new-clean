<script lang="ts">
  // Local AI step 5: research library — every file's citation details, fixable
  // by hand, in APA 7 / IEEE / Vietnamese thesis style. Big text, plain words.
  import { sessionSources } from "../stores/session";
  import { library, libStyle, libraryOpen, metaFor, saveMeta, setStyle, loadLibrary, emptyMeta } from "../stores/library";
  import { STYLES, formatRef, inText, referenceList, missing, type Style } from "../cite";
  import { workExportDocx, openFilePath, type PaperMeta } from "../bridge";

  const KINDS: [string, string][] = [
    ["bai_bao", "Bài báo tạp chí / hội thảo"],
    ["sach", "Sách, giáo trình"],
    ["luan_van", "Luận văn, luận án, khoá luận"],
    ["bao_cao", "Báo cáo"],
    ["web", "Trang web"],
    ["khac", "Khác"],
  ];

  const docs = $derived($sessionSources.filter((s) => s.kind !== "audio" && s.kind !== "image"));
  let reading = $state<string | null>(null);
  let editPath = $state<string | null>(null);
  let form = $state<PaperMeta>(emptyMeta());
  let authorsText = $state("");
  let saved = $state("");
  let copied = $state("");
  let err = $state("");

  $effect(() => {
    if ($libraryOpen) void loadLibrary().then(readMissing);
  });

  const items = $derived(
    docs
      .filter((d) => $library[d.path])
      .map((d) => ({ key: d.path, meta: $library[d.path].meta, added: $library[d.path].added, name: d.name }))
      .sort((a, b) => a.added - b.added),
  );
  const list = $derived(referenceList(items, $libStyle));
  const unread = $derived(docs.filter((d) => !$library[d.path]));

  async function readMissing() {
    for (const d of docs.filter((x) => !$library[x.path])) {
      reading = d.name;
      await metaFor(d).catch(() => {});
    }
    reading = null;
  }
  async function reread(path: string) {
    const d = docs.find((x) => x.path === path);
    if (!d) return;
    reading = d.name;
    // A hand-corrected entry is replaced only on request: drop it first.
    library.update((l) => ({ ...l, [path]: { ...l[path], edited: false } }));
    const e = await metaFor(d, { refresh: true }).catch(() => null);
    reading = null;
    if (e && editPath === path) startEdit(path);
  }
  function startEdit(path: string) {
    editPath = path;
    form = { ...emptyMeta(), ...$library[path]?.meta };
    authorsText = form.authors.join("\n");
  }
  async function saveEdit() {
    if (!editPath) return;
    const meta: PaperMeta = {
      ...form,
      authors: authorsText.split(/\n|;/).map((a) => a.trim()).filter(Boolean),
      year: form.year.replace(/\D/g, "").slice(0, 4),
      doi: form.doi.trim().replace(/^https?:\/\/(dx\.)?doi\.org\//i, ""),
    };
    if (meta.doi && !meta.url) meta.url = `https://doi.org/${meta.doi}`;
    await saveMeta(editPath, meta);
    editPath = null;
  }
  const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  const html = (md: string) => esc(md).replace(/\*([^*]+)\*/g, "<i>$1</i>");
  const numberOf = (key: string) => list.ordered.findIndex((x) => x.key === key) + 1;

  async function copy(text: string, id: string) {
    try {
      await navigator.clipboard.writeText(text);
      copied = id;
      setTimeout(() => (copied = ""), 2000);
    } catch {
      err = "Máy không cho sao chép tự động — hãy lưu Word.";
    }
  }
  async function saveWord() {
    err = "";
    try {
      saved = await workExportDocx(`Tài liệu tham khảo ${new Date().toLocaleDateString("vi-VN").replace(/\//g, "-")}`, list.markdown);
    } catch (e) {
      err = String(e);
    }
  }
  function close() {
    libraryOpen.set(false);
    editPath = null;
  }
  function onKey(e: KeyboardEvent) {
    if ($libraryOpen && e.key === "Escape" && !editPath) close();
  }
</script>

<svelte:window onkeydown={onKey} />

{#if $libraryOpen}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="back" onclick={close}>
    <div class="panel" role="dialog" aria-modal="true" aria-label="Thư viện tài liệu tham khảo" tabindex="-1" onclick={(e) => e.stopPropagation()}>
      <div class="head">
        <div>
          <p class="eyebrow">Thư viện & trích dẫn</p>
          <h2>Tài liệu tham khảo trong không gian này</h2>
        </div>
        <button class="x" onclick={close} aria-label="Đóng">✕ Đóng</button>
      </div>

      <div class="styles" role="radiogroup" aria-label="Kiểu trích dẫn">
        {#each STYLES as s (s.id)}
          <button class="sty" class:on={$libStyle === s.id} role="radio" aria-checked={$libStyle === s.id} onclick={() => setStyle(s.id as Style)}>
            <b>{s.label}</b><span>{s.hint}</span>
          </button>
        {/each}
      </div>

      <div class="bar">
        <button class="btn primary" disabled={!items.length} onclick={saveWord}>💾 Lưu Word danh mục</button>
        <button class="btn" disabled={!items.length} onclick={() => copy(list.plain, "all")}>📋 {copied === "all" ? "Đã sao chép" : "Sao chép danh mục"}</button>
        {#if unread.length && !reading}<button class="btn" onclick={readMissing}>🔄 Đọc thông tin {unread.length} file còn lại</button>{/if}
        {#if reading}<span class="muted">Đang đọc “{reading}”…</span>{/if}
      </div>
      {#if saved}
        <p class="ok">Đã lưu: <span class="mono">{saved}</span> <button class="link" onclick={() => openFilePath(saved)}>Mở file</button></p>
      {/if}
      {#if err}<p class="warn">{err}</p>{/if}
      <p class="muted">Máy tự đọc tên bài, tác giả, năm, tạp chí, DOI từ trang đầu tài liệu{" "}— hãy kiểm tra lại trước khi nộp. Bấm “Sửa” để điền chỗ còn thiếu.</p>

      {#if !docs.length}
        <p class="muted">Chưa có tài liệu. Kéo thả các bài báo (PDF, Word) vào không gian này.</p>
      {/if}

      <ol class="refs">
        {#each list.ordered as it (it.key)}
          {@const m = it.meta}
          {@const miss = missing(m)}
          <li class="ref">
            <p class="cite">{@html html(formatRef(m, $libStyle, numberOf(it.key)))}</p>
            <div class="meta-row">
              <span class="intext">Trích trong bài: <b>{inText(m, $libStyle, numberOf(it.key))}</b></span>
              <button class="link" onclick={() => copy(inText(m, $libStyle, numberOf(it.key)), it.key)}>{copied === it.key ? "Đã chép" : "Chép"}</button>
              <span class="file">· {items.find((x) => x.key === it.key)?.name}</span>
            </div>
            {#if miss.length}<p class="warn small">Còn thiếu: {miss.join(", ")}</p>{/if}
            {#if editPath === it.key}
              <div class="form">
                <label>Loại tài liệu
                  <select bind:value={form.kind}>{#each KINDS as [k, l] (k)}<option value={k}>{l}</option>{/each}</select>
                </label>
                <label>Tên tài liệu<input type="text" bind:value={form.title} /></label>
                <label>Tác giả — mỗi dòng một người, viết đầy đủ họ tên
                  <textarea rows="3" bind:value={authorsText} placeholder={"Nguyễn Văn An\nJohn A. Smith"}></textarea>
                </label>
                <div class="grid">
                  <label>Năm<input type="text" inputmode="numeric" bind:value={form.year} placeholder="2024" /></label>
                  <label>Ngôn ngữ
                    <select bind:value={form.lang}><option value="vi">Tiếng Việt</option><option value="en">Tiếng nước ngoài</option></select>
                  </label>
                </div>
                {#if form.kind === "bai_bao" || form.kind === "bao_cao" || form.kind === "khac" || !form.kind}
                  <label>Tên tạp chí / kỷ yếu hội thảo<input type="text" bind:value={form.journal} /></label>
                  <div class="grid three">
                    <label>Tập<input type="text" bind:value={form.volume} /></label>
                    <label>Số<input type="text" bind:value={form.issue} /></label>
                    <label>Trang<input type="text" bind:value={form.pages} placeholder="15-27" /></label>
                  </div>
                {/if}
                {#if form.kind === "sach" || form.kind === "luan_van" || form.kind === "bao_cao"}
                  <div class="grid">
                    <label>{form.kind === "luan_van" ? "Trường" : "Nhà xuất bản / cơ quan"}<input type="text" bind:value={form.publisher} /></label>
                    <label>Nơi xuất bản<input type="text" bind:value={form.place} placeholder="Hà Nội" /></label>
                  </div>
                {/if}
                <label>DOI hoặc đường dẫn (nếu có)<input type="text" bind:value={form.doi} placeholder="10.1016/…" /></label>
                <div class="bar">
                  <button class="btn primary" onclick={saveEdit}>Lưu</button>
                  <button class="btn" onclick={() => (editPath = null)}>Huỷ</button>
                  <button class="btn" onclick={() => reread(it.key)}>Đọc lại tự động</button>
                </div>
              </div>
            {:else}
              <button class="link edit" onclick={() => startEdit(it.key)}>✏️ Sửa thông tin</button>
            {/if}
          </li>
        {/each}
      </ol>
    </div>
  </div>
{/if}

<style>
  .back { position: fixed; inset: 0; z-index: 900; background: rgba(5, 8, 18, 0.6); display: flex; align-items: flex-start; justify-content: center; padding: 5vh 16px 16px; }
  .panel { width: min(860px, 100%); max-height: 90vh; overflow-y: auto; background: var(--panel); border: 1px solid var(--line-strong); border-radius: 20px; padding: 22px 24px; display: flex; flex-direction: column; gap: 12px; box-shadow: 0 24px 60px rgba(0, 0, 0, 0.5); }
  .head { display: flex; justify-content: space-between; align-items: flex-start; gap: 12px; }
  .eyebrow { margin: 0; font-size: 12.5px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.04em; color: var(--accent-ink); }
  h2 { margin: 4px 0 0; font-size: 20px; color: var(--ink); }
  .x { min-height: 38px; padding: 0 14px; border-radius: 10px; border: 1px solid var(--line-strong); background: var(--bg); color: var(--ink-soft); font-size: 14px; white-space: nowrap; }
  .styles { display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr)); gap: 8px; }
  .sty { display: flex; flex-direction: column; gap: 4px; text-align: left; padding: 12px 14px; border-radius: 14px; border: 1px solid var(--line-strong); background: var(--bg); color: var(--ink); }
  .sty b { font-size: 15.5px; }
  .sty span { font-size: 12.5px; color: var(--ink-faint); line-height: 1.4; }
  .sty.on { border-color: var(--accent); box-shadow: 0 0 0 2px var(--accent) inset; }
  .bar { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
  .btn { min-height: 42px; padding: 0 16px; border-radius: 12px; border: 1px solid var(--line-strong); background: var(--bg); color: var(--ink); font-size: 15px; font-weight: 600; }
  .btn.primary { background: var(--accent); border-color: var(--accent); color: #fff; }
  .btn:disabled { opacity: 0.45; }
  .muted { margin: 0; font-size: 13.5px; color: var(--ink-faint); line-height: 1.5; }
  .warn { margin: 0; font-size: 14px; color: var(--warn); }
  .warn.small { font-size: 13px; }
  .ok { margin: 0; font-size: 14px; color: var(--ink); }
  .mono { font-family: ui-monospace, monospace; font-size: 12.5px; word-break: break-all; }
  .link { border: none; background: none; color: var(--accent-ink); font-size: 14px; padding: 2px 4px; text-decoration: underline; }
  .refs { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 10px; }
  .ref { padding: 14px 16px; border-radius: 14px; border: 1px solid var(--line); background: var(--bg); display: flex; flex-direction: column; gap: 6px; }
  .cite { margin: 0; font-size: 16px; line-height: 1.6; color: var(--ink); user-select: text; padding-left: 2em; text-indent: -2em; }
  .meta-row { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; font-size: 13.5px; color: var(--ink-soft); }
  .file { color: var(--ink-faint); }
  .edit { align-self: flex-start; }
  .form { display: flex; flex-direction: column; gap: 10px; padding-top: 8px; border-top: 1px dashed var(--line-strong); }
  .form label { display: flex; flex-direction: column; gap: 5px; font-size: 14px; font-weight: 600; color: var(--ink); }
  .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
  .grid.three { grid-template-columns: 1fr 1fr 1fr; }
  input, select, textarea { font: inherit; font-size: 15px; font-weight: 400; padding: 9px 11px; border-radius: 10px; border: 1px solid var(--line-strong); background: var(--panel); color: var(--ink); user-select: text; }
  textarea { resize: vertical; line-height: 1.5; }
</style>
