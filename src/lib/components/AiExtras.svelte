<script lang="ts">
  // Local AI step 6 (Settings → AI): the image-reading model picked for this
  // computer's RAM, and the optional advanced mode with the user's own API key.
  import { onMount } from "svelte";
  import { systemRamGb, ollamaPull, onOllamaPullProgress, cloudConfigSet, cloudConfigClear } from "../bridge";
  import { ollama, refreshOllama } from "../stores/settings";
  import { cloudCfg, cloudMode, loadCloud } from "../stores/cloud";
  import { picksFor, pickVisionModel } from "../models";

  let ram = $state(0);
  let pulling = $state<string | null>(null);
  let pct = $state(0);
  let pullErr = $state("");
  const picks = $derived(picksFor(ram));
  const haveVision = $derived(pickVisionModel($ollama.models));
  const haveText = $derived($ollama.models.includes(picks.text.id));

  // Advanced mode
  const PRESETS = [
    { id: "openai", label: "OpenAI (ChatGPT)", url: "https://api.openai.com/v1", model: "gpt-4o-mini" },
    { id: "gemini", label: "Google Gemini", url: "https://generativelanguage.googleapis.com/v1beta/openai", model: "gemini-2.5-flash" },
    { id: "anthropic", label: "Anthropic (Claude)", url: "https://api.anthropic.com/v1", model: "claude-sonnet-5-5" },
    { id: "local", label: "Máy chủ trên máy này (LM Studio…)", url: "http://localhost:1234/v1", model: "" },
    { id: "other", label: "Dịch vụ khác (tương thích OpenAI)", url: "", model: "" },
  ];
  let open = $state(false);
  let preset = $state("openai");
  let url = $state(PRESETS[0].url);
  let model = $state(PRESETS[0].model);
  let key = $state("");
  let msg = $state("");
  let err = $state("");

  onMount(() => {
    void systemRamGb().then((r) => (ram = r)).catch(() => {});
    void loadCloud().then(() => {
      if ($cloudCfg.base_url) {
        url = $cloudCfg.base_url;
        model = $cloudCfg.model;
        preset = PRESETS.find((p) => p.url === url)?.id ?? "other";
      }
    });
    let un: (() => void) | undefined;
    void onOllamaPullProgress((p) => {
      pct = p.total ? Math.round((p.completed / p.total) * 100) : pct;
    }).then((u) => (un = u)).catch(() => {});
    return () => un?.();
  });

  async function pull(id: string) {
    pulling = id;
    pct = 0;
    pullErr = "";
    try {
      await ollamaPull(id);
      await refreshOllama();
    } catch (e) {
      pullErr = String(e);
    } finally {
      pulling = null;
    }
  }
  function choosePreset(id: string) {
    preset = id;
    const p = PRESETS.find((x) => x.id === id)!;
    if (p.url) url = p.url;
    model = p.model;
  }
  async function save() {
    err = msg = "";
    try {
      cloudCfg.set(await cloudConfigSet(url, model, key));
      key = "";
      msg = $cloudCfg.configured ? `Đã lưu. Khoá được giữ riêng trên máy này cho ${$cloudCfg.host}.` : "Đã lưu địa chỉ — còn thiếu API key.";
    } catch (e) {
      err = String(e);
    }
  }
  async function remove() {
    await cloudConfigClear().catch(() => {});
    cloudMode.set(false);
    await loadCloud();
    key = "";
    msg = "Đã xoá API key khỏi máy.";
  }
</script>

<div class="card">
  <h3>🧠 Mô hình hợp với máy này</h3>
  <p class="muted">{picks.note}</p>
  <div class="pick">
    <div><b>Trả lời câu hỏi:</b> {picks.text.id} <span class="muted">(~{picks.text.sizeGb} GB) — {picks.text.why}</span></div>
    {#if haveText}<span class="ok">✓ Đã có</span>{:else}<button class="btn" disabled={!!pulling || !$ollama.running} onclick={() => pull(picks.text.id)}>{pulling === picks.text.id ? `Đang tải ${pct}%` : "Tải về"}</button>{/if}
  </div>
  <div class="pick">
    <div>
      <b>Đọc ảnh, bản scan, chữ viết tay:</b>
      {#if haveVision}{haveVision}{:else if picks.vision}{picks.vision.id} <span class="muted">(~{picks.vision.sizeGb} GB) — {picks.vision.why}</span>{:else}<span class="muted">máy dưới 8 GB RAM — dùng OCR có sẵn</span>{/if}
    </div>
    {#if haveVision}<span class="ok">✓ Đã có</span>{:else if picks.vision}<button class="btn" disabled={!!pulling || !$ollama.running} onclick={() => pull(picks.vision!.id)}>{pulling === picks.vision.id ? `Đang tải ${pct}%` : "Tải về"}</button>{/if}
  </div>
  <p class="muted">Có mô hình đọc ảnh thì ảnh chụp giấy tờ, hoá đơn, PDF scan mà OCR không đọc được sẽ được AI đọc trên máy (không gửi đi đâu).</p>
  {#if !$ollama.running}<p class="muted">Cần bật Ollama (ở trên) để tải mô hình.</p>{/if}
  {#if pullErr}<p class="warn">{pullErr}</p>{/if}
</div>

<div class="card">
  <button class="head" onclick={() => (open = !open)} aria-expanded={open}>
    <h3>☁️ Chế độ nâng cao (không bắt buộc)</h3>
    <span class="muted">{$cloudCfg.configured ? `Đã cài: ${$cloudCfg.host}` : "Đang tắt"} {open ? "▲" : "▼"}</span>
  </button>
  {#if open}
    <p class="muted">Dùng mô hình AI mạnh trên mạng bằng <b>API key của chính bạn</b> (bạn tự đăng ký và trả phí với nhà cung cấp). Mặc định app chỉ dùng AI trên máy. Khi bật, <b>mỗi lần gửi</b> app đều hỏi lại và cho biết gửi gì, gửi tới đâu.</p>
    <label>Nhà cung cấp
      <select value={preset} onchange={(e) => choosePreset((e.target as HTMLSelectElement).value)}>
        {#each PRESETS as p (p.id)}<option value={p.id}>{p.label}</option>{/each}
      </select>
    </label>
    <label>Địa chỉ API<input type="text" bind:value={url} placeholder="https://…/v1" /></label>
    <label>Tên mô hình<input type="text" bind:value={model} placeholder="VD: gpt-4o-mini" /></label>
    <label>API key {#if $cloudCfg.configured}<span class="muted">(để trống = giữ khoá đã lưu)</span>{/if}
      <input type="password" bind:value={key} autocomplete="off" placeholder={$cloudCfg.configured ? "••••••••" : "Dán API key vào đây"} />
    </label>
    <div class="row">
      <button class="btn primary" onclick={save}>Lưu</button>
      {#if $cloudCfg.configured}<button class="btn" onclick={remove}>Xoá API key</button>{/if}
    </div>
    {#if msg}<p class="ok">{msg}</p>{/if}
    {#if err}<p class="warn">{err}</p>{/if}
    <p class="muted">Khoá chỉ lưu trên máy này (chỉ tài khoản của bạn đọc được) và không hiện lại. Sau khi lưu, bấm “☁️ AI nâng cao” dưới ô hỏi để bật cho từng phiên làm việc.</p>
  {/if}
</div>

<style>
  .card { border: 1px solid var(--line); border-radius: 14px; padding: 14px 16px; margin-top: 12px; display: flex; flex-direction: column; gap: 10px; background: var(--bg); }
  h3 { margin: 0; font-size: 15.5px; color: var(--ink); }
  .head { display: flex; justify-content: space-between; align-items: center; gap: 10px; background: none; border: none; padding: 0; text-align: left; color: inherit; }
  .muted { margin: 0; font-size: 13.5px; color: var(--ink-faint); line-height: 1.5; }
  .pick { display: flex; justify-content: space-between; align-items: center; gap: 12px; font-size: 14.5px; color: var(--ink); line-height: 1.5; }
  .ok { margin: 0; color: #3fb27f; font-size: 14px; font-weight: 600; white-space: nowrap; }
  .warn { margin: 0; color: var(--warn); font-size: 14px; }
  label { display: flex; flex-direction: column; gap: 5px; font-size: 14px; font-weight: 600; color: var(--ink); }
  input, select { font: inherit; font-size: 15px; font-weight: 400; padding: 9px 11px; border-radius: 10px; border: 1px solid var(--line-strong); background: var(--panel); color: var(--ink); }
  .row { display: flex; gap: 8px; }
  .btn { min-height: 40px; padding: 0 16px; border-radius: 10px; border: 1px solid var(--line-strong); background: var(--panel); color: var(--ink); font-size: 14.5px; font-weight: 600; white-space: nowrap; }
  .btn.primary { background: var(--accent); border-color: var(--accent); color: #fff; }
  .btn:disabled { opacity: 0.45; }
</style>
